// SPDX-License-Identifier: MIT
//! Unit 5A-3's bindings (see harness.rs): the atlas, decals, materials, presets and screens.
//!
//! What gives an Image or a function has no `h:` op. It is drawn here by name, so that a test
//! can compare every pixel of it:
//! - `harness.pattern`: a material's pattern on a tile, its repeat, and the widths of its narrowest lines.
//! - `harness.material`: a material's color at points of a surface.
//! - `harness.preset`: a preset by its name. `harness.screen`: a screen, with where its lettering went.
//! - `harness.bake`: an atlas baked for faces already laid out. `harness.marking`: a marking layer.
//!
//! Pictures that marks or a material share are given once, in a list, and named by their place in it.

use super::common::{design, point};
use super::format::{at, each, field, floats, int, map, opt, word, wrong, Res};
use crate::api::plain_out::{arg, plain, plain_names, Plain};
use super::{num as number, vec3};
use crate::build::new_part::{add_part_of_type, NewPartOptions, PartGeometry};
use crate::companion::Axis;
use crate::format::part_types::DECAL;
use crate::format::view::{num, nums, object, text};
use crate::given::TypeOrName;
use crate::js::json::Map;
use crate::model::args::FromValue;
use crate::model::commands::FaceRef;
use crate::ops::Ops;
use crate::texture::atlas::{self, AtlasMark, BakeAtlasOpts, HullPlatingMaterialOpts, Material, MaterialFn, MaterialSpec, Mips};
use crate::texture::decal::{self, DecalFacesOpts, DecalFacesRegion, MarkingLayerAddDecal, MarkingLayerOpts, MarkingMark};
use crate::texture::font::OutlineCmd;
use crate::texture::image::{Image, Rgba};
use crate::texture::materials::index::{self as mt, *};
use crate::texture::presets::starfleet::{aztec_plating_material, starfleet_presets, AztecPlatingOptions};
use crate::texture::screens::draw::{self, BoxArea, Corner, ScreenPalette, TextTrace, TextTraceRole};
use crate::texture::screens::layouts::{render_screen_traced, RenderedScreen, ScreenLayoutName, ScreenOpts, ScreenOptsCorners, ScreenOutline};
use crate::texture::screens::shapes;
use crate::texture::screens::silhouette::silhouette_mask;
use crate::texture::screens::styles::{lcars::lcars_colors, lcars::lcars_style, model::model_style, plain::plain_style};
use crate::texture::uv::UvSelection;
use crate::wire::Value;
use std::sync::Arc;

plain_names!(AztecOptionsScale, AztecOptionsRun, BussardPatternOColor, DeflectorPatternOColor, Corner, TextTraceRole, ScreenLayoutName, ScreenOptsCorners);
plain! {
    EdgeLook { seam, lit, shade }
    PlatingOptions { panel_ft[?], panels[?], rows[?], seed[?], tone[?], rivets[?], hatches[?], weathering[?], tone_variation[?], seam_ft[?], bevel_ft[?], edge[?] }
    SmoothHullPatternO { seed[?], tone[?], panels[?], rows[?], panel_ft[?], weathering[?] }
    AztecOptions { seed[?], tone[?], cells[?], rows[?], cell_ft[?], scale[?], contrast[?], weathering[?], insets[?], run[?] }
    AztecPlatingOptions { seed[?], tone[?], cells[?], cell_ft[?], scale[?], contrast[?], run[?], size_px[?], height_px[?] }
    GratingPatternO { seed[?], tone[?], cells[?], rows[?], cell_ft[?], weathering[?] }
    NacelleGrillePatternO { slats[?], rows[?], slat_ft[?], glow[?], seed[?] }
    WindowOptions { seed[?], hull[?], glow[?], dark[?], windows[?], window_ft[?], lit[?], silhouettes[?], weathering[?] }
    DeckPatternO { seed[?], tone[?], tiles[?], rows[?], tile_ft[?], weathering[?] }
    WallPatternO { seed[?], wall[?], accent[?], kick[?], panels[?], panel_ft[?], wall_ft[?], floor_ft[?], weathering[?] }
    HullPlatingMaterialOpts { panel_ft[?], seed[?], tone[?] }
    BoxArea { x, y, w, h }
    ScreenPalette { background, accents, text, ink, dim }
    ScreenOutline { corners, polygon }
}

/// A field of an options object, as the type asked for.
fn of<T: Plain>(m: &Map, k: &str) -> Res<T> {
    T::read(field(m, k))
}

// ------------------------------------------------------------------ materials

/// A pattern by its name in the oracle's MATERIAL_PATTERNS; `window` is windowPattern with its own defaults.
fn pattern_of(name: &str, v: &Value) -> Res<Pattern<'static>> {
    let m = map(v)?;
    match name {
        "hullPlating" => plating_pattern(&Plain::read(v)?),
        "smoothHull" => smooth_hull_pattern(&Plain::read(v)?),
        "aztecPlating" => aztec_pattern(&Plain::read(v)?),
        "grating" => grating_pattern(&Plain::read(v)?),
        "nacelleGrille" => nacelle_grille_pattern(&Plain::read(v)?),
        "window" => window_pattern(&Plain::read(v)?),
        "windowRow" => {
            let (o, c) = (WindowOptions::read(v)?, |r, g, b| Some(Rgba { rgb: [r, g, b], a: None }));
            window_pattern(&WindowOptions { hull: o.hull.or(c(200.0, 203.0, 208.0)), glow: o.glow.or(c(255.0, 240.0, 205.0)), dark: o.dark.or(c(30.0, 36.0, 50.0)), lit: o.lit.or(Some(0.85)), ..o })
        }
        "escapePodHatch" => {
            // Null is no ring; left out, the default one.
            let accent = if *field(m, "accent") == Value::Undef { None } else { Some(of(m, "accent")?) };
            escape_pod_pattern(&HatchOptions { tone: of(m, "tone")?, width_ft: of(m, "widthFt")?, accent, weathering: of(m, "weathering")? })
        }
        "deckPlating" => deck_pattern(&Plain::read(v)?),
        "wallPanels" => wall_pattern(&Plain::read(v)?),
        "bussardGlow" => bussard_pattern(&BussardPatternO { color: of(m, "colour")?, diameter_ft: of(m, "diameterFt")? }),
        "deflectorGlow" => deflector_pattern(&DeflectorPatternO { color: of(m, "colour")?, diameter_ft: of(m, "diameterFt")? }),
        _ => wrong("a pattern"),
    }
}
fn pattern(a: &[Value]) -> Res<Value> {
    let (p, px) = (pattern_of(word(at(a, 0))?, at(a, 1))?, number(a, 2)?);
    let img = render_pattern(&p, px, arg(a, 3)?, arg(a, 4)?, arg(a, 5)?)?;
    let mut features = Map::new();
    (p.features)(px).iter().for_each(|(k, w)| drop(features.insert(k.clone(), num(*w))));
    Ok(object([("image", img.out()), ("periodFt", nums(&p.period_ft)), ("features", Value::Obj(features))]))
}

/// `{ pattern, options }`, `{ preset: 'aztecPlating' | 'hullPlating', options }` (the materials made by a function of their own),
/// `{ color }` or `{ image, tileFt, tint? }`.
fn material_of<'m>(v: &Value, images: &[Arc<Image>]) -> Res<MaterialFn<'m>> {
    let m = map(v)?;
    if let Some(name) = opt(field(m, "pattern"), word)? {
        return Ok(pattern_material(pattern_of(name, field(m, "options"))?));
    }
    if let Some(name) = opt(field(m, "preset"), word)? {
        return if name == "aztecPlating" { aztec_plating_material(&of(m, "options")?) } else { atlas::hull_plating_material(&of(m, "options")?) };
    }
    if let Some(c) = of::<Option<Rgba>>(m, "color")? {
        return Ok(Box::new(move |_, _, _| Material::Rgba(c)));
    }
    let spec = MaterialSpec { image: image_at(field(m, "image"), images)?, tile_ft: of(m, "tileFt")?, tint: of(m, "tint")? };
    Ok(Box::new(move |_, _, _| Material::MaterialSpec(spec.clone())))
}
fn material(a: &[Value]) -> Res<Value> {
    let f = material_of(at(a, 0), &[])?;
    let colors = each(at(a, 1), |v| {
        let m = map(v)?;
        match f(&point(field(m, "at"))?, &point(field(m, "normal"))?, of(m, "pxPerFt")?) {
            // A color with no alpha is opaque: the oracle's patterns give some with 255 and some without.
            Material::Rgba(c) => Ok(Rgba { a: Some(c.a.unwrap_or(255.0)), ..c }.out()),
            Material::MaterialSpec(_) => wrong("a color"),
        }
    })?;
    Ok(Value::List(colors))
}

// ------------------------------------------------------------------ atlas and markings

fn images_of(v: &Value) -> Res<Vec<Arc<Image>>> {
    each(v, |v| Image::read(v).map(Arc::new))
}
fn image_at(v: &Value, images: &[Arc<Image>]) -> Res<Arc<Image>> {
    images.get(int::<usize>(v)?).cloned().map_or_else(|| wrong("one of the pictures"), Ok)
}
fn mark(v: &Value, images: &[Arc<Image>]) -> Res<MarkingMark> {
    let m = map(v)?;
    Ok(MarkingMark {
        image: image_at(field(m, "image"), images)?,
        at: point(field(m, "at"))?,
        up: point(field(m, "up"))?,
        normal: point(field(m, "normal"))?,
        size_ft: floats(field(m, "sizeFt"))?,
        depth_ft: of(m, "depthFt")?,
        paint: of(m, "paint")?,
    })
}
/// `[design, faces, pictures, material, options]`.
fn bake(a: &[Value]) -> Res<Value> {
    let (d, sel, images) = (design(a, 0)?, Vec::<UvSelection>::from_value(at(a, 1), "faces")?, images_of(at(a, 2))?);
    let o = map(at(a, 4))?;
    let marks = opt(field(o, "marks"), |v| each(v, |v| mark(v, &images)))?
        .map(|l| l.into_iter().map(|m| AtlasMark { image: m.image, at: m.at, up: m.up, normal: m.normal, size_ft: m.size_ft, depth_ft: m.depth_ft }).collect());
    let opts = BakeAtlasOpts { image_px: of(o, "imagePx")?, material: material_of(at(a, 3), &images)?, marks, padding_px: of(o, "paddingPx")?, margin_px: of(o, "marginPx")?, translucent: of(o, "translucent")? };
    let b = atlas::bake_atlas(&d, &sel, &opts)?;
    Ok(object([("image", b.image.out()), ("notes", b.notes.out())]))
}
fn axis(v: &Value) -> Res<Axis> {
    Ok(match word(v)? {
        "x" => Axis::X,
        "y" => Axis::Y,
        "z" => Axis::Z,
        _ => return wrong("an axis"),
    })
}
/// `[design, pictures, marks, options]`; the Decal parts are added by addPartOfType, as the api adds them.
fn marking(a: &[Value]) -> Res<Value> {
    let (d, images, o) = (design(a, 0)?, images_of(at(a, 1))?, map(at(a, 3))?);
    let opts = MarkingLayerOpts {
        slot: of(o, "slot")?,
        image_px: of(o, "imagePx")?,
        offset_ft: of(o, "offsetFt")?,
        margin_px: of(o, "marginPx")?,
        opacity: of(o, "opacity")?,
        mirror: opt(field(o, "mirror"), axis)?,
        depth: of(o, "depth")?,
    };
    let l = decal::marking_layer(&d, &each(at(a, 2), |v| mark(v, &images))?, &opts, &mut |d, faces| {
        let (design, told) = add_part_of_type(d, &TypeOrName::Type(f64::from(DECAL)), &PartGeometry::Faces { faces: faces.clone() }, None, &NewPartOptions::default())?;
        match told.ids.as_ref().and_then(|i| i.added.first()) {
            Some(id) => Ok(MarkingLayerAddDecal { design, id: *id }),
            None => wrong("a part added"),
        }
    })?;
    let parts = l.parts.iter().map(|p| object([("over", p.over.out()), ("faces", p.faces.out())])).collect();
    Ok(object([("parts", Value::List(parts)), ("image", l.image.out()), ("pxPerFt", num(l.px_per_ft)), ("notes", l.notes.out()), ("regions", l.regions.map_or(Value::Undef, num))]))
}
fn decal_faces(a: &[Value]) -> Res<Value> {
    let (t, r, o) = (map(at(a, 1))?, map(at(a, 2))?, map(at(a, 3))?);
    let target = FaceRef { part: of(t, "part")?, state: of(t, "state")?, face: of(t, "face")? };
    let region = DecalFacesRegion { sheet_slot: of(r, "sheetSlot")?, uv: floats(field(r, "uv"))? };
    let opts = DecalFacesOpts { at: point(field(o, "at"))?, size_ft: floats(field(o, "sizeFt"))?, rotate_deg: of(o, "rotateDeg")?, offset_ft: of(o, "offsetFt")?, opacity: of(o, "opacity")? };
    Ok(decal::decal_faces(&design(a, 0)?, &target, &region, &opts)?.out())
}
fn sample_img(a: &mut [Value]) -> Res<Value> {
    let mut out: [f64; 4] = floats(at(a, 6))?;
    atlas::sample_img(&Mips::of(&arg(a, 0)?), number(a, 1)?, number(a, 2)?, number(a, 3)?, arg(a, 4)?, number(a, 5)?, &mut out);
    a[6] = nums(&out);
    Ok(Value::Undef)
}
fn sample_fitted(a: &mut [Value]) -> Res<Value> {
    let mut out: [f64; 4] = floats(at(a, 8))?;
    let n = |i| number(a, i);
    atlas::sample_fitted(&Mips::of(&arg(a, 0)?), [n(1)?, n(2)?], [n(3)?, n(4)?], [n(5)?, n(6)?], n(7)?, &mut out);
    a[8] = nums(&out);
    Ok(Value::Undef)
}
fn aztec(a: &[Value]) -> Res<Value> {
    let l = aztec_layout(arg(a, 0)?, number(a, 1)?, arg(a, 2)?);
    let whole = |x: &u32| i32::try_from(*x).or_else(|_| wrong("a plate's number"));
    Ok(object([
        ("side", l.side.out()),
        ("tall", l.tall.out()),
        ("id", Value::I32s(l.id.iter().map(whole).collect::<Res<Vec<_>>>()?.into())),
        ("sheen", l.sheen.out()),
        ("box", Value::List(l.box_.iter().map(|b| nums(&b.map(|x| x as f64))).collect())),
        ("strake", l.strake.out()),
    ]))
}

// ------------------------------------------------------------------ screens

fn commands(l: &[OutlineCmd]) -> Value {
    let one = |c: &OutlineCmd| match *c {
        OutlineCmd::M { x, y } => object([("op", text("M")), ("x", num(x)), ("y", num(y))]),
        OutlineCmd::L { x, y } => object([("op", text("L")), ("x", num(x)), ("y", num(y))]),
        OutlineCmd::Q { cx, cy, x, y } => object([("op", text("Q")), ("cx", num(cx)), ("cy", num(cy)), ("x", num(x)), ("y", num(y))]),
        OutlineCmd::C { c1x, c1y, c2x, c2y, x, y } => object([("op", text("C")), ("c1x", num(c1x)), ("c1y", num(c1y)), ("c2x", num(c2x)), ("c2y", num(c2y)), ("x", num(x)), ("y", num(y))]),
    };
    Value::List(l.iter().map(one).collect())
}
fn trace(t: &TextTrace) -> Value {
    object([
        ("text", t.text.out()),
        ("drawn", t.drawn.out()),
        ("cap", num(t.cap)),
        ("role", t.role.map_or(Value::Undef, |r| r.out())),
        ("ink", nums(&[t.ink_x, t.ink_y, t.ink.w, t.ink.h])),
        ("shape", nums(&[t.shape_x, t.shape_y, t.shape.w, t.shape.h])),
    ])
}
pub fn screen_opts(m: &Map, silhouette: Option<Image>) -> Res<ScreenOpts> {
    Ok(ScreenOpts {
        width: of(m, "width")?,
        height: of(m, "height")?,
        title: of(m, "title")?,
        labels: of(m, "labels")?,
        values: of(m, "values")?,
        palette: of(m, "palette")?,
        colors: of(m, "colours")?,
        font: of(m, "font")?,
        seed: of(m, "seed")?,
        silhouette,
        margin: of(m, "margin")?,
        corners: of(m, "corners")?,
        missing: of(m, "missing")?,
        panel_ft: of(m, "panelFt")?,
        distance_ft: of(m, "distanceFt")?,
        strict: of(m, "strict")?,
    })
}
/// `[layout, style, options]`: the style by its name, 'model' the how-to's, which no table lists.
fn screen(a: &[Value]) -> Res<Value> {
    let m = map(at(a, 2))?;
    let opts = screen_opts(m, of(m, "silhouette")?)?;
    let style = match word(at(a, 1))? {
        "model" => draw::StyleOrName::Style(model_style()),
        s => draw::StyleOrName::Name(s.to_owned()),
    };
    let (RenderedScreen { image, outline, flat, margin, notes }, traced) = render_screen_traced(arg(a, 0)?, &style, &opts)?;
    Ok(object([("image", image.out()), ("outline", outline.out()), ("flat", flat.out()), ("margin", num(margin)), ("notes", notes.out()), ("trace", Value::List(traced.iter().map(trace).collect()))]))
}
fn lcars_colors_value() -> Value {
    use lcars_colors::*;
    object([("orange", ORANGE), ("peach", PEACH), ("lilac", LILAC), ("blue", BLUE), ("tan", TAN), ("violet", VIOLET), ("red", RED), ("black", BLACK)].map(|(k, c)| (k, nums(&c))))
}
fn check_content(a: &[Value]) -> Res<Value> {
    draw::check_content(word(at(a, 0))?, &arg(a, 1)?, &arg(a, 2)?).map(|()| Value::Undef)
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "harness.pattern" => |a| pattern(a),
        "harness.material" => |a| material(a),
        "harness.preset" => |a| match starfleet_presets().get(&word(at(a, 0))?.to_owned()) {
            Some(f) => f(map(at(a, 1))?).map(|g| g.out()),
            None => wrong("a preset"),
        },
        "harness.screen" => |a| screen(a),
        "harness.bake" => |a| bake(a),
        "harness.marking" => |a| marking(a),

        "h:atlas.ATLAS_MARGIN_PX" => |_| Ok(num(atlas::ATLAS_MARGIN_PX)),
        "h:atlas.ATLAS_IMAGE_PX" => |_| Ok(num(atlas::ATLAS_IMAGE_PX)),
        "h:atlas.ATLAS_PADDING_PX" => |_| Ok(num(atlas::ATLAS_PADDING_PX)),
        "h:atlas.HULL_PLATING_PANEL_FT" => |_| Ok(num(atlas::HULL_PLATING_PANEL_FT)),
        "h:atlas.ATLAS_MARK_DEPTH_FT" => |_| Ok(num(atlas::ATLAS_MARK_DEPTH_FT)),
        "h:atlas.triplanar" => |a| Ok(nums(&atlas::triplanar(&vec3(a, 0)?, &vec3(a, 1)?))),
        "h:atlas.sampleImg" => sample_img,
        "h:atlas.sampleFitted" => sample_fitted,
        "h:decal.DECAL_OFFSET_FT" => |_| Ok(num(decal::DECAL_OFFSET_FT)),
        "h:decal.DECAL_OFFSET_RANGE_FT" => |_| Ok(nums(&decal::DECAL_OFFSET_RANGE_FT)),
        "h:decal.MARKING_OPACITY" => |_| Ok(num(decal::MARKING_OPACITY)),
        "h:decal.MARK_MARGIN_FT" => |_| Ok(num(decal::MARK_MARGIN_FT)),
        "h:decal.decalFaces" => |a| decal_faces(a),
        "h:index.hash3" => |a| Ok(num(mt::hash3(number(a, 0)?, number(a, 1)?, number(a, 2)?))),
        "h:index.RIVET_FT" => |_| Ok(num(mt::RIVET_FT)),
        "h:index.RIVET_PITCH_FT" => |_| Ok(num(mt::RIVET_PITCH_FT)),
        "h:index.AZTEC_SCALES" => |_| Ok(object([("fine", AztecOptionsScale::Fine), ("standard", AztecOptionsScale::Standard), ("broad", AztecOptionsScale::Broad)].map(|(k, s)| (k, num(aztec_scale_ft(s)))))),
        "h:index.aztecLayout" => |a| aztec(a),
        "h:starfleet.LCARS_COLOURS" => |_| Ok(lcars_colors_value()),
        "h:lcars.LCARS_COLOURS" => |_| Ok(lcars_colors_value()),
        "h:lcars.LCARS_PALETTES" => |_| Ok(by_name(lcars_style().palettes())),
        "h:plain.PLAIN_PALETTES" => |_| Ok(by_name(plain_style().palettes())),
        "h:shapes.roundRect" => |a| Ok(commands(&shapes::round_rect(number(a, 0)?, number(a, 1)?, number(a, 2)?, number(a, 3)?, &arg(a, 4)?))),
        "h:shapes.chamferRect" => |a| Ok(commands(&shapes::chamfer_rect(number(a, 0)?, number(a, 1)?, number(a, 2)?, number(a, 3)?, &arg(a, 4)?))),
        "h:shapes.elbow" => |a| Ok(commands(&shapes::elbow(number(a, 0)?, number(a, 1)?, number(a, 2)?, number(a, 3)?, number(a, 4)?, number(a, 5)?, number(a, 6)?, number(a, 7)?, arg(a, 8)?, arg(a, 9)?))),
        "h:silhouette.silhouetteMask" => |a| Ok(Value::Bytes(silhouette_mask(&arg(a, 0)?)?.into())),
        "h:draw.LEGIBLE_PX" => |_| Ok(num(draw::LEGIBLE_PX)),
        "h:draw.DISPLAY_PX_PER_RADIAN" => |_| Ok(num(draw::display_px_per_radian())),
        "h:draw.PANEL_FT" => |_| Ok(num(draw::PANEL_FT)),
        "h:draw.SEATED_FT" => |_| Ok(num(draw::SEATED_FT)),
        "h:draw.STANDING_FT" => |_| Ok(num(draw::STANDING_FT)),
        "h:draw.checkContent" => |a| check_content(a),
        "h:draw.mix" => |a| Ok(draw::mix(&arg(a, 0)?, &arg(a, 1)?, number(a, 2)?).out()),
        "h:draw.box" => |a| Ok(draw::box_(number(a, 0)?, number(a, 1)?, number(a, 2)?, number(a, 3)?).out()),
        "h:draw.inset" => |a| Ok(draw::inset(&arg(a, 0)?, number(a, 1)?, arg(a, 2)?).out()),
        "h:draw.displayPx" => |a| Ok(num(draw::display_px(number(a, 0)?, number(a, 1)?, number(a, 2)?, number(a, 3)?))),
        "h:draw.capToRead" => |a| Ok(num(draw::cap_to_read(number(a, 0)?, number(a, 1)?, number(a, 2)?))),
        // styles/index.ts gives draw.ts's again, by the same names.
        "h:index.LEGIBLE_PX" => |_| Ok(num(draw::LEGIBLE_PX)),
        "h:index.DISPLAY_PX_PER_RADIAN" => |_| Ok(num(draw::display_px_per_radian())),
        "h:index.PANEL_FT" => |_| Ok(num(draw::PANEL_FT)),
        "h:index.SEATED_FT" => |_| Ok(num(draw::SEATED_FT)),
        "h:index.STANDING_FT" => |_| Ok(num(draw::STANDING_FT)),
        "h:index.checkContent" => |a| check_content(a),
        "h:index.mix" => |a| Ok(draw::mix(&arg(a, 0)?, &arg(a, 1)?, number(a, 2)?).out()),
        "h:index.box" => |a| Ok(draw::box_(number(a, 0)?, number(a, 1)?, number(a, 2)?, number(a, 3)?).out()),
        "h:index.inset" => |a| Ok(draw::inset(&arg(a, 0)?, number(a, 1)?, arg(a, 2)?).out()),
        "h:index.displayPx" => |a| Ok(num(draw::display_px(number(a, 0)?, number(a, 1)?, number(a, 2)?, number(a, 3)?))),
        "h:index.capToRead" => |a| Ok(num(draw::cap_to_read(number(a, 0)?, number(a, 1)?, number(a, 2)?))),
    );
}

fn by_name(l: &crate::js::map::JsMap<String, ScreenPalette>) -> Value {
    let mut m = Map::new();
    l.iter().for_each(|(k, p)| drop(m.insert(k.clone(), p.out())));
    Value::Obj(m)
}
