// SPDX-License-Identifier: MIT
//! Unit 5A-2's bindings (see harness.rs): pictures, fonts and the generators. What TypeScript has as an Image or a font, both
//! instances of classes, or gives a function, has no `h:` op: those are the `harness.tool.` ops, which take a picture as its
//! plain fields, a font as its name or bytes, and a function as what it is made from.

use super::Bindings;
use super::format::{at, each, field, float, int, list, map, opt, raw, slot, word, wrong, Res};
use crate::api::plain_out::{arg, plain, plain_names, Plain};
use super::num as number;
use super::u5a1::by_number;
use crate::companion::{SurfaceTexture};
use crate::format::design::Design;
use crate::format::parts::{PartId, StateId};
use crate::format::view::{bytes, num, object, or_null, text};
use crate::geometry::picture::{self, OutlineOptions, OutlineStation, Outlined, PictureEdge, PictureOutline};
use crate::js::json::Map;
use crate::js::map::JsMap;
use crate::ops::Ops;
use crate::texture::density::{self, DensityOptions, DensityOptionsRef, FaceDensity};
use crate::texture::font::{self, Coverage, Edge, LayoutTextResult, LayoutTextResultGlyph, OutlineCmd, TextEdges, TextEdgesThin};
use crate::texture::generators::{self as gen, DecalBox, DecalMark, Generated, LetteringOptionsShadow, TextMasksResult, TileCellsResult};
use crate::texture::image::{self, ColorError, Image, PngOptions, QuantiseTogetherOpts, Rgba};
use crate::texture::image_size;
use crate::texture::materials::index as materials;
use crate::texture::draw;
use crate::texture::noise;
use crate::render::library::GivenFile;
use crate::texture::palette::{self, LibraryLookup, SlotReportOpts, SlotRow, SlotRowKind};
use crate::texture::presets::starfleet;
use crate::texture::preview::{self, GuessKindResult, PreviewImageOpts, PreviewImageSrc, ReduceColorsMethod, VisibleErrorResult};
use crate::texture::source_crop::{self, Found, Part, RepackedPlaces};
use crate::vec3::Vec2;
use crate::wire::Value;
use std::sync::Arc;

plain_names!(SlotRowKind, GuessKindResult, ReduceColorsMethod, gen::StripesOptsDirection);
plain! {
    ColorError { worst, mean }
    Part { size, rect }
    VisibleErrorResult { score, visible, smooth_gradients }
    TileCellsResult { across, up }
    Edge { x0, y0, x1, y1, dir }
    TextEdgesThin { c, from, to }
    TextEdges { edges, w, h, top, bottom, x0, x1, baseline, text_width, thin }
    LayoutTextResultGlyph { g, x }
    LayoutTextResult { glyphs, width }
    TextMasksResult { fill, ring, baseline, advance, left }
    PictureEdge { at, along, before, after }
    OutlineStation { at, spans, faint }
    PictureOutline { background, unsure, stations }
    FaceDensity { part, face, state[?], slot, major, minor, stretch, area, at }
    SlotRow {
        slot, kind, lib_id[?], faces, over_designer_limit, over_write_limit, duplicate_of_library[?], note[?], size[?], bytes[?], memory_bytes[?], memory_share[?],
        compressed_share[?]
    }
}

/// A picture is its fields: width, height, data, and wrap when it is on.
impl Plain for Coverage {
    fn out(&self) -> Value {
        object([("w", num(self.w)), ("h", num(self.h)), ("a", Value::F32s(self.a.as_slice().into()))])
    }
    fn read(v: &Value) -> Res<Self> {
        let m = map(v)?;
        let Value::F32s(a) = field(m, "a") else { return wrong("a mask") };
        Ok(Coverage { w: get(m, "w")?, h: get(m, "h")?, a: a.to_vec() })
    }
}
impl Plain for OutlineCmd {
    fn out(&self) -> Value {
        let n = |x: &f64| num(*x);
        match self {
            OutlineCmd::M { x, y } => object([("op", text("M")), ("x", n(x)), ("y", n(y))]),
            OutlineCmd::L { x, y } => object([("op", text("L")), ("x", n(x)), ("y", n(y))]),
            OutlineCmd::Q { cx, cy, x, y } => object([("op", text("Q")), ("cx", n(cx)), ("cy", n(cy)), ("x", n(x)), ("y", n(y))]),
            OutlineCmd::C { c1x, c1y, c2x, c2y, x, y } => {
                object([("op", text("C")), ("c1x", n(c1x)), ("c1y", n(c1y)), ("c2x", n(c2x)), ("c2y", n(c2y)), ("x", n(x)), ("y", n(y))])
            }
        }
    }
    fn read(v: &Value) -> Res<Self> {
        let m = map(v)?;
        let n = |k: &str| float(field(m, k));
        let (x, y) = (n("x")?, n("y")?);
        Ok(match word(field(m, "op"))? {
            "M" => OutlineCmd::M { x, y },
            "L" => OutlineCmd::L { x, y },
            "Q" => OutlineCmd::Q { cx: n("cx")?, cy: n("cy")?, x, y },
            _ => OutlineCmd::C { c1x: n("c1x")?, c1y: n("c1y")?, c2x: n("c2x")?, c2y: n("c2y")?, x, y },
        })
    }
}
fn found(f: Option<Found>) -> Value {
    match f {
        None => Value::Null,
        Some(Found::Several) => text("several"),
        Some(Found::F644(r)) => r.out(),
    }
}

// ------------------------------------------------------------------ options

fn get<T: Plain>(m: &Map, k: &str) -> Res<T> {
    T::read(field(m, k))
}
/// An options object, empty when it is left out.
fn bag(a: &[Value], i: usize) -> Res<Map> {
    match at(a, i) {
        Value::Undef => Ok(Map::new()),
        v => map(v).cloned(),
    }
}
/// A field that may be left out, or null for none.
fn nullable<T: Plain>(m: &Map, k: &str) -> Res<Option<Option<T>>> {
    match field(m, k) {
        Value::Undef => Ok(None),
        v => opt(v, T::read).map(Some),
    }
}

// ------------------------------------------------------------------ pictures

/// A picture drawn on by a list of calls, `[name, ...arguments]`, with what those that read it give.
fn draw(a: &[Value]) -> Res<Value> {
    let mut img = Image::new(number(a, 0)?, number(a, 1)?, None)?;
    img.wrap = arg(a, 2)?;
    if let Value::Bytes(b) = at(a, 3) {
        img.data = b.to_vec();
    }
    let mut got = vec![];
    for call in list(at(a, 4))? {
        let c = list(call)?;
        let n = |i: usize| number(c, i);
        match word(at(c, 0))? {
            "fill" => drop(img.fill(&arg(c, 1)?)),
            "rect" => drop(img.rect(n(1)?, n(2)?, n(3)?, n(4)?, &arg(c, 5)?)),
            "line" => drop(img.line([n(1)?, n(2)?], [n(3)?, n(4)?], &arg(c, 5)?, arg(c, 6)?)),
            "poly" => drop(img.poly(&arg::<Vec<Vec2>>(c, 1)?, &arg(c, 2)?)),
            "gradient" => drop(img.gradient(arg(c, 1)?, arg(c, 2)?, &arg(c, 3)?, &arg(c, 4)?, arg(c, 5)?)),
            "noise" => drop(img.noise(n(1)?, n(2)?)),
            "text" => drop(img.text(word(at(c, 1))?, n(2)?, n(3)?, &arg(c, 4)?, arg(c, 5)?)),
            "get" => got.push(img.get(n(1)?, n(2)?).out()),
            _ => got.push(img.color_count().out()),
        }
    }
    img.refused()?;
    Ok(object([("image", img.out()), ("got", Value::List(got))]))
}
fn to_png(a: &[Value]) -> Res<Value> {
    let o = bag(a, 1)?;
    Ok(bytes(&arg::<Image>(a, 0)?.to_png(&PngOptions { depth: get(&o, "depth")?, quantise: get(&o, "quantise")?, dither: get(&o, "dither")? })?))
}
fn quantise_together(a: &[Value]) -> Res<Value> {
    let o = QuantiseTogetherOpts { dither: get(&bag(a, 2)?, "dither")? };
    Ok(image::quantise_together(&arg::<Vec<Image>>(a, 0)?, number(a, 1)?, &o)?.out())
}
fn quantised_png(a: &[Value]) -> Res<Value> {
    let r = image::quantised_png(&arg(a, 0)?, arg(a, 1)?, arg::<Option<String>>(a, 2)?.as_deref())?;
    Ok(object([("png", bytes(&r.png)), ("notes", r.notes.out())]))
}
fn area_resize(a: &[Value]) -> Res<Value> {
    let img = arg::<Image>(a, 0)?;
    let mut read = |x: u32, y: u32| {
        let i = (y * img.width + x) as usize * 4;
        [0, 1, 2, 3].map(|k| f64::from(img.data[i + k]) / 255.0)
    };
    Ok(image::area_resize(img.width, img.height, &mut read, number(a, 1)?, number(a, 2)?)?.out())
}
fn resize_to_limit(a: &[Value]) -> Res<Value> {
    let r = image::resize_to_limit(raw(at(a, 0))?, arg(a, 1)?)?;
    Ok(object([("png", bytes(&r.png)), ("from", r.from.out()), ("to", r.to.out())]))
}
/// An options object, empty when it is left out or null, as a script's undefined comes.
fn options(a: &[Value], i: usize) -> Res<Map> {
    if let Value::Null = at(a, i) { Ok(Map::new()) } else { bag(a, i) }
}
fn read_picture(a: &[Value]) -> Res<Value> {
    let o = options(a, 1)?;
    let p = picture::read_picture(raw(at(a, 0))?, get(&o, "region")?, get(&o, "maxSide")?)?;
    Ok(object([("width", num(p.width)), ("height", num(p.height)), ("pixels", Value::Bytes(p.pixels.into()))]))
}
fn picture_outline(a: &[Value]) -> Res<Value> {
    let o = bag(a, 1)?;
    let columns = match field(&o, "along") {
        Value::Str(s) if s == "rows" => false,
        Value::Str(s) if s == "columns" => true,
        _ => return Err(crate::format::errors::SohError::new("along is rows or columns")),
    };
    let o = OutlineOptions { columns, stations: get(&o, "stations")?, every: get(&o, "every")?, range: get(&o, "range")?, background: get(&o, "background")?, contrast: get(&o, "contrast")? };
    Ok(match picture::picture_outline(raw(at(a, 0))?, &o)? {
        Outlined::Clear(r) => r.out(),
        Outlined::Unclear(why) => object([("unclear", text(why))]),
    })
}
/// A budget's calls, PNGs by their numbers in the pool, so one given twice is the same one; its count after each.
fn budget(a: &[Value]) -> Res<Value> {
    let mut b = image::ImageBudget::new(word(at(a, 0))?, arg(a, 1)?);
    let pool = each(at(a, 2), raw_owned)?;
    let mut counts = vec![];
    for call in list(at(a, 3))? {
        let c = list(call)?;
        match word(at(c, 0))? {
            "pngs" => b.pngs(&arg::<Vec<usize>>(c, 1)?.iter().map(|i| &*pool[*i]).collect::<Vec<_>>())?,
            "sheets" => b.sheets(number(c, 1)?, number(c, 2)?)?,
            "draw" => b.draw(word(at(c, 1))?, number(c, 2)?)?,
            _ => b.drawn(word(at(c, 1))?, number(c, 2)?, number(c, 3)?)?,
        }
        counts.push(b.pixels().out());
    }
    Ok(Value::List(counts))
}
fn raw_owned(v: &Value) -> Res<Vec<u8>> {
    raw(v).map(<[u8]>::to_vec)
}
fn histogram(a: &[Value]) -> Res<Value> {
    let r = image::color_histogram(&arg::<Vec<Image>>(a, 0)?)?;
    Ok(object([("keys", Value::U32s(r.keys.into())), ("counts", Value::F64s(r.counts.into()))]))
}
/// An image's import preview, with the image itself or without.
pub fn preview_image(a: &[Value], with_image: bool) -> Res<Value> {
    let src = match at(a, 0) {
        Value::Bytes(b) => PreviewImageSrc::U8s(b.to_vec()),
        v => {
            let m = map(v)?;
            PreviewImageSrc::WH { w: get(m, "w")?, h: get(m, "h")?, rgba: raw_owned(field(m, "rgba"))? }
        }
    };
    let o = bag(a, 1)?;
    let p = preview::preview_image(&src, Some(&PreviewImageOpts { depth: get(&o, "depth")?, dither: get(&o, "dither")?, max_px: get(&o, "maxPx")?, compress: None }))?;
    let rest = [
        ("png", bytes(&p.png)),
        ("size", object([("from", p.size.from.out()), ("to", p.size.to.out())])),
        ("colours", object([("before", num(p.colors.before)), ("after", num(p.colors.after))])),
        ("error", object([("mean", num(p.error.mean)), ("worst", num(p.error.worst))])),
        ("visible", p.visible.out()),
        ("smoothGradients", p.smooth_gradients.out()),
        ("decodedBytes", num(p.decoded_bytes)),
        ("pngBytes", num(p.png_bytes)),
        ("compressedBytes", num(p.compressed_bytes)),
        ("twoTone", p.two_tone.out()),
        ("kind", text(p.kind.name())),
        ("defaultDepth", num(p.default_depth)),
        ("suggestFull", or_null(p.suggest_full, |s| object([("colours", num(s.colors)), ("worst", num(s.worst)), ("note", text(s.note))]))),
        ("notes", p.notes.out()),
    ];
    Ok(object(with_image.then(|| ("image", p.image.out())).into_iter().chain(rest)))
}
fn paint_coverage(a: &mut [Value]) -> Res<Value> {
    let mut img = arg::<Image>(a, 0)?;
    gen::paint_coverage(&mut img, &arg(a, 1)?, number(a, 2)?, number(a, 3)?, &arg(a, 4)?)?;
    let mut m = map(at(a, 0))?.clone();
    m.insert("data".to_owned(), bytes(&img.data));
    a[0] = Value::Obj(m);
    Ok(Value::Undef)
}
fn repacked(a: &[Value]) -> Res<Value> {
    let Value::Map(l) = at(a, 1) else { return wrong("a map of places") };
    let place = |v: &Value| opt(v, |v| Ok(RepackedPlaces { slot: get(map(v)?, "slot")?, rect: get(map(v)?, "rect")? }));
    let places = l.iter().map(|(k, v)| Ok((word(k)?.to_owned(), place(v)?))).collect::<Res<JsMap<_, _>>>()?;
    Ok(source_crop::repacked(&arg::<Vec<SurfaceTexture>>(a, 0)?, &places, &by_number(at(a, 2))?).out())
}

// ------------------------------------------------------------------ fonts

/// A font as far as its numbers tell, and what it has for each code point.
fn read_font(a: &[Value]) -> Res<Value> {
    let f = font::load_font(&arg(a, 0)?)?;
    let glyphs = each(at(a, 1), |c| {
        let g = f.glyph_index(int(c)?);
        Ok(object([("g", num(g)), ("advance", num(f.advance(g))), ("outline", f.outline(g)?.out())]))
    })?;
    Ok(object([("unitsPerEm", num(f.units_per_em)), ("ascender", num(f.ascender)), ("descender", num(f.descender)), ("capHeight", num(f.cap_height)), ("glyphs", Value::List(glyphs))]))
}
fn text_edges(a: &[Value]) -> Res<Value> {
    let o = bag(a, 2)?;
    let o = font::TextEdgesOpts { em_px: get(&o, "emPx")?, pad: get(&o, "pad")?, track_em: get(&o, "trackEm")?, draws: get(&o, "draws")? };
    Ok(font::text_edges(&font::load_font(&arg(a, 0)?)?, word(at(a, 1))?, &o)?.out())
}
fn rasterise_text(a: &[Value]) -> Res<Value> {
    let o = bag(a, 2)?;
    let o = font::RasteriseTextOpts { em_px: get(&o, "emPx")?, pad: get(&o, "pad")?, track_em: get(&o, "trackEm")? };
    let r = font::rasterise_text(&font::load_font(&arg(a, 0)?)?, word(at(a, 1))?, &o)?;
    Ok(object([("w", num(r.w)), ("h", num(r.h)), ("a", Value::F32s(r.a.into())), ("baseline", num(r.baseline)), ("textWidth", num(r.text_width))]))
}
fn rasterise_glyph(a: &[Value]) -> Res<Value> {
    let (c, baseline) = font::rasterise_glyph(&*font::load_font(&arg(a, 0)?)?, arg(a, 1)?, number(a, 2)?)?;
    Ok(object([("w", num(c.w)), ("h", num(c.h)), ("a", Value::F32s(c.a.into())), ("baseline", num(baseline))]))
}

// ------------------------------------------------------------------ generators

fn tile_cells(a: &[Value]) -> Res<Value> {
    let o = bag(a, 1)?;
    let least: f64 = get(&o, "least")?;
    let even: bool = get(&o, "even")?;
    let ok = move |px: f64| px >= least && (!even || px % 2.0 == 0.0);
    let o = gen::TileCellsO { size: get(&o, "size")?, height_px: get(&o, "heightPx")?, given: get(&o, "given")?, dflt: get(&o, "dflt")?, name: get(&o, "name")?, cell: get(&o, "cell")?, ok: Box::new(ok) };
    Ok(gen::tile_cells(word(at(a, 0))?, &o)?.out())
}
pub fn hull_plating(a: &[Value]) -> Res<Generated> {
    let o = bag(a, 0)?;
    let o = gen::HullPlatingOpts { panel_ft: get(&o, "panelFt")?, seed: get(&o, "seed")?, tone: get(&o, "tone")?, panels: get(&o, "panels")?, size_px: get(&o, "sizePx")?, height_px: get(&o, "heightPx")? };
    gen::hull_plating(&o)
}
pub fn grating(a: &[Value]) -> Res<Generated> {
    let o = bag(a, 0)?;
    let o = gen::GratingOpts { seed: get(&o, "seed")?, tone: get(&o, "tone")?, cells: get(&o, "cells")?, cell_ft: get(&o, "cellFt")?, size_px: get(&o, "sizePx")?, height_px: get(&o, "heightPx")? };
    gen::grating(&o)
}
pub fn window_strip(a: &[Value]) -> Res<Generated> {
    let o = bag(a, 0)?;
    let o = gen::WindowStripOpts {
        seed: get(&o, "seed")?,
        hull: get(&o, "hull")?,
        glow: get(&o, "glow")?,
        dark: get(&o, "dark")?,
        windows: get(&o, "windows")?,
        lit: get(&o, "lit")?,
        window_ft: get(&o, "windowFt")?,
        size_px: get(&o, "sizePx")?,
        height_px: get(&o, "heightPx")?,
    };
    gen::window_strip(&o)
}
pub fn stripes(a: &[Value]) -> Res<Generated> {
    let o = bag(a, 0)?;
    let o = gen::StripesOpts { colors: get(&o, "colours")?, widths: get(&o, "widths")?, direction: get(&o, "direction")?, size_px: get(&o, "sizePx")?, height_px: get(&o, "heightPx")?, tile_ft: get(&o, "tileFt")? };
    gen::stripes(&o)
}
impl Plain for LetteringOptionsShadow {
    fn out(&self) -> Value {
        Value::Undef
    }
    fn read(v: &Value) -> Res<Self> {
        let m = map(v)?;
        Ok(LetteringOptionsShadow { color: get(m, "colour")?, dx: get(m, "dx")?, dy: get(m, "dy")? })
    }
}
pub fn lettering(a: &[Value]) -> Res<Generated> {
    let o = bag(a, 1)?;
    let o = gen::LetteringOptions {
        font: get(&o, "font")?,
        color: get(&o, "colour")?,
        background: get(&o, "background")?,
        outline: nullable(&o, "outline")?,
        outline_px: get(&o, "outlinePx")?,
        shadow: nullable(&o, "shadow")?,
        size_px: get(&o, "sizePx")?,
        size_ft: get(&o, "sizeFt")?,
        tracking: get(&o, "tracking")?,
        antialias: get(&o, "antialias")?,
        upper: get(&o, "upper")?,
        padding_px: get(&o, "paddingPx")?,
        height_ft: get(&o, "heightFt")?,
        scale: get(&o, "scale")?,
        smooth: get(&o, "smooth")?,
        weight: get(&o, "weight")?,
    };
    gen::lettering(word(at(a, 0))?, &o)
}
fn text_masks(a: &[Value]) -> Res<Value> {
    let o = bag(a, 2)?;
    let o = gen::TextMasksO {
        cap_px: get(&o, "capPx")?,
        pad: get(&o, "pad")?,
        tracking: get(&o, "tracking")?,
        weight: get(&o, "weight")?,
        outline_px: get(&o, "outlinePx")?,
        outline: get(&o, "outline")?,
        antialias: get(&o, "antialias")?,
        max_width_px: get(&o, "maxWidthPx")?,
        max_height_px: get(&o, "maxHeightPx")?,
    };
    Ok(gen::text_masks(word(at(a, 0))?, &font::load_font(&arg(a, 1)?)?, &o)?.out())
}
/// Marks given as a name, a color and how far in from its cell the mark is a rectangle.
fn decal_sheet(a: &[Value]) -> Res<Value> {
    let mut marks = each(at(a, 0), |v| {
        let m = map(v)?;
        let (color, inset): (Rgba, f64) = (get(m, "colour")?, get(m, "inset")?);
        let draw = move |img: &mut Image, b: &DecalBox| {
            img.rect(b.x + inset, b.y + inset, b.w - 2.0 * inset, b.h - 2.0 * inset, &color);
            Ok(())
        };
        Ok(DecalMark { name: get(m, "name")?, draw: Box::new(draw) })
    })?;
    let o = bag(a, 1)?;
    let r = gen::decal_sheet(&mut marks, &gen::DecalSheetOpts { cell_px: get(&o, "cellPx")?, columns: get(&o, "columns")?, background: get(&o, "background")? })?;
    let mut regions = Map::new();
    r.regions.iter().for_each(|(k, v)| drop(regions.insert(k.clone(), v.out())));
    Ok(object([("image", r.image.out()), ("regions", Value::Obj(regions))]))
}
/// A material drawn at so many pixels a foot, as `renderPattern(MATERIAL_PATTERNS[name]({ seed }), px, w, h)` does.
fn material(a: &[Value]) -> Res<Value> {
    use materials::*;
    let seed = Some(number(a, 1)?);
    let rgb = |r, g, b| Some(Rgba { rgb: [r, g, b], a: None });
    let p = match word(at(a, 0))? {
        "hullPlating" => plating_pattern(&PlatingOptions { seed, ..Default::default() }),
        "smoothHull" => smooth_hull_pattern(&SmoothHullPatternO { seed, ..Default::default() }),
        "aztecPlating" => aztec_pattern(&AztecOptions { seed, ..Default::default() }),
        "grating" => grating_pattern(&GratingPatternO { seed, ..Default::default() }),
        "nacelleGrille" => nacelle_grille_pattern(&NacelleGrillePatternO { seed, ..Default::default() }),
        "windowRow" => window_pattern(&WindowOptions { hull: rgb(200.0, 203.0, 208.0), glow: rgb(255.0, 240.0, 205.0), dark: rgb(30.0, 36.0, 50.0), lit: Some(0.85), seed, ..Default::default() }),
        "escapePodHatch" => escape_pod_pattern(&HatchOptions::default()),
        "deckPlating" => deck_pattern(&DeckPatternO { seed, ..Default::default() }),
        "wallPanels" => wall_pattern(&WallPatternO { seed, ..Default::default() }),
        "bussardGlow" => bussard_pattern(&BussardPatternO::default()),
        "deflectorGlow" => deflector_pattern(&DeflectorPatternO::default()),
        _ => return wrong("a material"),
    }?;
    Ok(render_pattern(&p, number(a, 2)?, arg(a, 3)?, arg(a, 4)?, None)?.out())
}
pub fn preset(a: &[Value]) -> Res<Generated> {
    let Some(make) = starfleet::starfleet_presets().get(&arg::<String>(a, 0)?) else { return wrong("a preset") };
    make(&bag(a, 1)?)
}

// ------------------------------------------------------------------ designs

/// slotReport with the library's textures given as a Map by id, null for a library that couldn't be read, or left out.
fn slot_report(a: &[Value]) -> Res<Value> {
    let library = match at(a, 1) {
        Value::Undef => None,
        Value::Null => Some(None),
        v => {
            let files = v;
            let Value::Map(l) = files else { return wrong("a map of textures") };
            let files = l.iter().map(|(k, b)| Ok((int::<u16>(k)?, Arc::new(GivenFile::new(raw_owned(b)?.into()))))).collect::<Res<JsMap<_, _>>>()?;
            let of: LibraryLookup = Box::new(move |id| files.get(&id.0).cloned());
            Some(Some(of))
        }
    };
    Ok(palette::slot_report(&arg::<Arc<Design>>(a, 0)?, Some(&SlotReportOpts { library }))?.out())
}
/// texelDensity with the size a repeat covers given by slot, null for a slot left out, and the parts asked by id.
fn texel_density(a: &[Value]) -> Res<Value> {
    let sizes = arg::<Vec<Option<Vec2>>>(a, 1)?;
    let ids = arg::<Option<Vec<PartId>>>(a, 2)?;
    let tile_ft = |r: &DensityOptionsRef| {
        let turned = u32::from(r.state.map_or(0, |s: StateId| s.0)) + r.face;
        let [w, h] = sizes.get(usize::from(r.slot)).copied().flatten()?;
        Some(if turned % 2 == 1 { [h, w] } else { [w, h] })
    };
    let o = DensityOptions { parts: ids.map(|l| -> Box<dyn Fn(&Arc<crate::format::parts::Part>) -> bool> { Box::new(move |p| l.contains(&p.id)) }), tile_ft: Box::new(tile_ft) };
    Ok(density::texel_density(&*arg::<Arc<Design>>(a, 0)?, &o).out())
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:image.PLANNER_CALL_PIXELS" => |_| Ok(num(image::PLANNER_CALL_PIXELS)),
        "h:image.pngSize" => |a| Ok(image::png_size(raw(at(a, 0))?)?.out()),
        "h:image.resizeToLimit" => |a| resize_to_limit(a),
        "h:image.pixelsPng" => |a| Ok(bytes(&image::pixels_png(number(a, 0)?, number(a, 1)?, raw(at(a, 2))?, opt(at(a, 3), raw)?)?)),
        "h:picture.pictureSize" => |a| Ok(picture::picture_size(raw(at(a, 0))?)?.out()),
        "h:picture.readPicture" => |a| read_picture(a),
        "h:picture.pictureZoom" => |a| Ok(bytes(&picture::picture_zoom(raw(at(a, 0))?, arg(a, 1)?, get(&options(a, 2)?, "maxSide")?)?)),
        "h:picture.pictureEdges" => |a| Ok(picture::picture_edges(raw(at(a, 0))?, arg(a, 1)?, arg(a, 2)?, get(&options(a, 3)?, "contrast")?)?.out()),
        "h:picture.pictureOutline" => |a| picture_outline(a),
        "h:noise.tileNoise" => |a| {
            let (w, h) = (number(a, 0)?, number(a, 1)?);
            let (cells, o) = noise::read_tile_noise(w, h, at(a, 2), at(a, 3))?;
            Ok(bytes(&noise::tile_noise(w, h, cells, &o)?))
        },
        "h:draw.drawPicture" => |a| {
            let preview = match at(a, 1) {
                Value::Obj(m) => match field(m, "preview") {
                    Value::Undef | Value::Null => None,
                    Value::Num(x) => Some(*x),
                    // Refused in drawPicture's words, as a number that doesn't do is.
                    _ => Some(f64::NAN),
                },
                _ => None,
            };
            let d = draw::draw_picture(at(a, 0), preview)?;
            let small = d.preview.map(|(whole, piece)| {
                let mut m = Map::new();
                drop(m.insert("whole".to_owned(), bytes(&whole)));
                if let Some(p) = piece {
                    drop(m.insert("piece".to_owned(), bytes(&p)));
                }
                Value::Obj(m)
            });
            let size = Value::List(d.size.iter().map(|n| num(*n)).collect());
            let answer = [("png", bytes(&d.png)), ("size", size), ("colors", num(d.colors as f64)), ("bytes", num(d.bytes)), ("notes", d.notes.out())];
            Ok(object(answer.into_iter().chain(small.map(|s| ("preview", s)))))
        },
        "h:image-size.imageSizeOf" => |a| Ok(image_size::image_size_of(&arg(a, 0)?, arg(a, 1)?)?.out()),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:palette.slotReport" => |a| {
            let library = nullable::<bool>(&bag(a, 1)?, "library")?.map(|_| None);
            Ok(palette::slot_report(&arg::<Arc<Design>>(a, 0)?, Some(&SlotReportOpts { library }))?.out())
        },
        "h:preview.visibleError" => |a| Ok(preview::visible_error(&arg(a, 0)?, &arg(a, 1)?)?.out()),
        "h:preview.guessKind" => |a| Ok(preview::guess_kind(&arg(a, 0)?)?.out()),
        "h:image.IMAGE_CALL_PIXELS" => |_| Ok(num(image::IMAGE_CALL_PIXELS)),
        "h:image.RESIZE_SOURCE_LIMIT_PX" => |_| Ok(num(image::RESIZE_SOURCE_LIMIT_PX)),
        "h:image.RESIZE_LIMIT_MAX_PX" => |_| Ok(num(image::RESIZE_LIMIT_MAX_PX)),
        "h:image.colourError" => |a| Ok(image::color_error(&arg::<Vec<[Image; 2]>>(a, 0)?)?.out()),
        "h:image.colourHistogram" => |a| histogram(a),
        "h:image.pngPixels" => |a| Ok(image::png_pixels(raw(at(a, 0))?).out()),
        "h:image.isUniform" => |a| Ok(image::is_uniform(&arg(a, 0)?)?.out()),
        "h:font.GLYPHS" => |_| {
            let mut m = Map::new();
            font::glyphs().iter().for_each(|(k, v)| drop(m.insert(k.clone(), v.out())));
            Ok(Value::Obj(m))
        },
        "h:font.ADVANCE" => |_| Ok(num(font::ADVANCE)),
        "h:font.TEXT_HEIGHT" => |_| Ok(num(font::TEXT_HEIGHT)),
        "h:font.MAX_MASK_PX" => |_| Ok(num(font::MAX_MASK_PX)),
        "h:font.BUNDLED_FONTS" => |_| Ok(object(font::BUNDLED_FONTS.map(|(k, file)| (k, text(file))))),
        "h:font.FONT_REFUSAL" => |_| Ok(text(font::FONT_REFUSAL)),
        "h:font.bundledFontBytes" => |a| Ok(bytes(&font::bundled_font_bytes(&arg(a, 0)?)?)),
        "h:font.drawnText" => |a| Ok(font::drawn_text(word(at(a, 0))?).out()),
        "h:font.textWidth" => |a| Ok(num(font::text_width(word(at(a, 0))?, number(a, 1)?))),
        "h:font.excerpt" => |a| Ok(font::excerpt(word(at(a, 0))?).out()),
        "h:font.fillPaths" => |a| Ok(font::fill_paths(&arg::<Vec<OutlineCmd>>(a, 0)?, number(a, 1)?, number(a, 2)?)?.out()),
        "h:font.fillTextRows" => |a| Ok(font::fill_text_rows(&arg(a, 0)?, arg(a, 1)?, arg(a, 2)?)?.out()),
        "h:font.requireInk" => |a| font::require_ink(&arg(a, 0)?).map(|()| Value::Undef),
        "h:image-size.librarySize" => |a| Ok(image_size::library_size(arg(a, 0)?).out()),
        "h:image-size.storedSize" => |a| Ok(image_size::stored_size(raw(at(a, 0))?).out()),
        "h:image-size.shownSize" => |a| Ok(image_size::shown_size(opt(at(a, 0), slot)?.as_ref(), arg(a, 1)?).out()),
        "h:image-size.texelShape" => |a| Ok(image_size::texel_shape(&arg(a, 0)?).out()),
        "h:image-size.aspectOf" => |a| Ok(num(image_size::aspect_of(&arg(a, 0)?))),
        "h:source-crop.cropBox" => |a| Ok(source_crop::crop_box(&arg(a, 0)?, arg(a, 1)?, arg(a, 2)?).out()),
        "h:source-crop.recordedPart" => |a| Ok(source_crop::recorded_part(&arg(a, 0)?, arg(a, 1)?, arg(a, 2)?).out()),
        "h:source-crop.partAt" => |a| Ok(source_crop::part_at(&arg(a, 0)?, arg(a, 1)?, arg(a, 2)?).out()),
        "h:source-crop.wholePart" => |a| Ok(source_crop::whole_part(arg(a, 0)?, arg(a, 1)?).out()),
        "h:source-crop.isCropped" => |a| Ok(source_crop::is_cropped(&arg(a, 0)?).out()),
        "h:source-crop.withPart" => |a| Ok(source_crop::with_part(&arg(a, 0)?, arg::<Option<Part>>(a, 1)?.as_ref()).out()),
        "h:source-crop.repacked" => |a| repacked(a),
        "h:source-crop.findPiece" => |a| Ok(found(source_crop::find_piece(&arg(a, 0)?, &arg(a, 1)?)?)),
        "h:palette.LIBRARY_TEXTURE_COUNT" => |_| Ok(crate::format::header::LIBRARY_TEXTURE_COUNT.out()),
        "h:preview.PREVIEW_ZSTD_LEVEL" => |_| Ok(num(preview::PREVIEW_ZSTD_LEVEL)),
        "h:preview.SHOWN_ALPHA" => |_| Ok(num(preview::SHOWN_ALPHA)),
        "h:preview.GRADIENT_WEIGHT" => |_| Ok(num(preview::GRADIENT_WEIGHT)),
        "h:preview.VISIBLE_SCORE" => |_| Ok(num(preview::VISIBLE_SCORE)),
        "h:preview.VISIBLE_SHARE" => |_| Ok(num(preview::VISIBLE_SHARE)),
        "h:preview.VISIBLE_OFF" => |_| Ok(num(preview::VISIBLE_OFF)),
        "h:preview.PREVIEW_DITHER" => |_| Ok(preview::PREVIEW_DITHER.out()),
        "h:preview.gradientMask" => |a| Ok(bytes(&preview::gradient_mask(&arg(a, 0)?)?)),
        "h:preview.isTwoTone" => |a| Ok(preview::is_two_tone(&arg(a, 0)?).out()),
        "h:preview.orderedOffset" => |a| Ok(num(preview::ordered_offset(arg(a, 0)?, arg(a, 1)?))),
        "h:generators.PLAIN_DILATE_TAPS" => |_| Ok(num(gen::PLAIN_DILATE_TAPS)),
        "h:generators.sizeOk" => |a| gen::size_ok(number(a, 0)?, word(at(a, 1))?, arg(a, 2)?).map(|()| Value::Undef),
        "h:generators.dilate" => |a| Ok(gen::dilate(arg(a, 0)?, number(a, 1)?)?.out()),
        "h:generators.paintCoverage" => paint_coverage,

        "harness.tool.rng" => |a| {
            let mut next = image::rng(number(a, 0)?);
            Ok(Value::List((0..arg::<u32>(a, 1)?).map(|_| num(next())).collect()))
        },
        "harness.tool.draw" => |a| draw(a),
        "harness.tool.fromPng" => |a| Ok(Image::from_png(raw(at(a, 0))?)?.out()),
        "harness.tool.toPng" => |a| to_png(a),
        "harness.tool.quantised" => |a| Ok(arg::<Image>(a, 0)?.quantised(number(a, 1)?, get(&bag(a, 2)?, "dither")?)?.out()),
        "harness.tool.quantiseTogether" => |a| quantise_together(a),
        "harness.tool.quantisedPng" => |a| quantised_png(a),
        "harness.tool.areaResize" => |a| area_resize(a),
        "harness.tool.ImageBudget" => |a| budget(a),
        "harness.tool.loadFont" => |a| read_font(a),
        "harness.tool.layoutText" => |a| Ok(font::layout_text(&font::load_font(&arg(a, 0)?)?, word(at(a, 1))?, number(a, 2)?, arg(a, 3)?)?.out()),
        "harness.tool.requireGlyphs" => |a| font::require_glyphs(&font::load_font(&arg(a, 0)?)?, word(at(a, 1))?).map(|()| Value::Undef),
        "harness.tool.textEdges" => |a| text_edges(a),
        "harness.tool.rasteriseText" => |a| rasterise_text(a),
        "harness.tool.rasteriseGlyph" => |a| rasterise_glyph(a),
        "harness.tool.cut" => |a| Ok(source_crop::cut(&arg(a, 0)?, &arg(a, 1)?)?.out()),
        "harness.tool.slotReport" => |a| slot_report(a),
        "harness.tool.reduceColours" => |a| Ok(preview::reduce_colors(&arg(a, 0)?, number(a, 1)?, arg(a, 2)?, arg(a, 3)?)?.out()),
        "harness.tool.storedImage" => |a| Ok(preview::stored_image(&arg(a, 0)?, arg(a, 1)?, arg(a, 2)?)?.out()),
        "harness.tool.previewImage" => |a| preview_image(a, true),
        "harness.tool.tileCells" => |a| tile_cells(a),
        "harness.tool.hullPlating" => |a| hull_plating(a).map(|g| g.out()),
        "harness.tool.grating" => |a| grating(a).map(|g| g.out()),
        "harness.tool.windowStrip" => |a| window_strip(a).map(|g| g.out()),
        "harness.tool.stripes" => |a| stripes(a).map(|g| g.out()),
        "harness.tool.lettering" => |a| lettering(a).map(|g| g.out()),
        "harness.tool.textMasks" => |a| text_masks(a),
        "harness.tool.decalSheet" => |a| decal_sheet(a),
        "harness.tool.material" => |a| material(a),
        "harness.tool.preset" => |a| preset(a).map(|g| g.out()),
        "harness.tool.texelDensity" => |a| texel_density(a),
    );
}
