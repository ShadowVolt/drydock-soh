// SPDX-License-Identifier: MIT
//! The api's functions that take or give pictures (core/src/api/index.ts, from `planAtlas` on), and those on how a face shows:
//! PNG bytes in and out, an image never crosses. Each checks its options in the original's words, then goes to the core, by
//! the readers and writers of the bindings (api/bind) where they have them.
//!
//! - A PNG given twice in one call counts once against the call's pixels. The original tells two apart by which object they
//!   are; the wire copies each, so here they are told apart by their bytes.
//! - `bakeAtlas` takes its material as a value, or a caller's function in two calls (see "Material source" below).

use super::ask::{given, layer_at, whole};
use super::bind::core;
use super::bind::u5a2 as made;
use super::bind::u5a3::screen_opts;
use super::bind::u5a6::{plan_value, report_value};
use super::bind::u5b1::{color, sun, theme_at};
use super::bind::u5b2::{designer_faces_value, face_color, fit_reference, lit_face_color as lit};
use super::option_bags::{check_bag, texture_option_fields, SCREEN_OPTION_FIELDS};
use super::edits_in::read_edits;
use super::plain::{self, must_be};
use super::plain_companion::companion;
use super::plain_in::{at, design_of, field, flag, float, floats, list, map, mesh, opt, raw, word, wrong, Res};
use super::plain_out::Plain;
use crate::build::new_part::{add_part_of_type, NewPartOptions, PartGeometry};
use crate::companion::{Axis, Depth, UvLayer};
use crate::fit::reference::{FIT_MAX_FT, FIT_MIN_FT, FIT_VIEWS};
use crate::format::geometry::decode_face_attr;
use crate::format::part_types::DECAL;
use crate::format::parts::PartId;
use crate::format::view::{self, bytes, num, nums, object, or_null, or_undef, text};
use crate::given::TypeOrName;
use crate::interior::lent::slots_kept;
use crate::js::jsnum::to_js_string;
use crate::js::json::Map;
use crate::js::map::JsMap;
use crate::js::jsstr::cmp_utf16;
use crate::model::args::FromValue;
use crate::model::commands::{effect_intensity_of, effect_uv_of, FaceRef};
use crate::model::edit::{Budget, State};
use crate::render::commodity_icons::commodity_icon;
use crate::render::effect_clock::{effect_image, EffectClock, EffectDesign, EffectState, EFFECT_CLOCK_START};
use crate::render::face_colours::{self as fc, FaceColorOptions};
use crate::render::icon_parts::IconParts;
use crate::render::library::{bundled_library_texture, bundled_textures_readable, library_texture_rule as rule_of};
use crate::render::lighting::{compute_lighting, lights_for_eye, lights_of, Look};
use crate::render::sampler::{self, game_image};
use crate::render::scene::{self, SketchMissWhyWhy};
use crate::render::theme::{face_paint as paint_of, theme_rgb};
use crate::texture::atlas::{self, AtlasMark, BakeAtlasOpts, HullPlatingMaterialOpts, Material, MaterialFn, MaterialSpec, ATLAS_IMAGE_PX};
use crate::texture::atlas_sheet::{self, AtlasOptions, AtlasTexturesTarget};
use crate::texture::auto_density::DensityRole;
use crate::texture::decal::{self, DecalFacesOpts, DecalFacesRegion, MarkingLayerAddDecal, MarkingLayerOpts, MarkingMark};
use crate::texture::face_figures;
use crate::texture::image::{quantised_png, Image, ImageBudget, PngOptions, Rgba};
use crate::texture::pack::{self, PackPaletteOpts};
use crate::texture::palette::{self, LibraryLookup, SlotReportOpts};
use crate::texture::planner::{self, PlanInternals, PlanOptions, PlannedEdit};
use crate::texture::preview;
use crate::texture::render_uv::{self as ru, BackgroundSlotO, RenderUVO, RenderUVOFrame, UvLayoutImageO};
use crate::texture::room_offers::{self, Choice};
use crate::texture::screens::draw::StyleOrName;
use crate::texture::screens::layouts::{render_screen as draw_screen, screen_layouts, ScreenLayoutName};
use crate::texture::surface_state::{slot_of_face, SurfaceSources};
use crate::texture::uv::UvSelection;
use crate::texture::visibility;
use crate::wire::{SohError, Value};
use std::cell::RefCell;
use std::sync::Arc;

// ------------------------------------------------------------------ reading

/// An options object, empty when it is left out.
fn bag(v: &Value) -> Res<Map> {
    if given(v) { map(v).cloned() } else { Ok(Map::new()) }
}
/// A field that may be left out, or null.
fn of<T: Plain>(m: &Map, k: &str) -> Res<Option<T>> {
    opt(field(m, k), T::read)
}
/// A number of the options, which the core checks: what isn't a number is one that no check passes.
fn number(m: &Map, k: &str) -> Option<f64> {
    given(field(m, k)).then(|| number_of(field(m, k)))
}
fn number_of(v: &Value) -> f64 {
    if let Value::Num(x) = v { *x } else { f64::NAN }
}
/// As many numbers, or ones that no check passes.
fn numbers<const N: usize>(v: &Value) -> [f64; N] {
    floats(v).unwrap_or([f64::NAN; N])
}
/// A palette slot, or a number past them all.
fn slot_or_none(v: &Value) -> u8 {
    whole(v).filter(|x| (0.0..=14.0).contains(x)).map_or(u8::MAX, |x| x as u8)
}
/// A list of names, or of nothing.
fn one_of<'a>(l: impl IntoIterator<Item = &'a str>) -> String {
    format!("one of {}", l.into_iter().collect::<Vec<_>>().join(", "))
}
fn selection(v: &Value) -> Res<Vec<UvSelection>> {
    Vec::from_value(v, "faces")
}
fn png_at(a: &[Value], i: usize) -> Res<Image> {
    Image::from_png(raw(at(a, i))?)
}
/// The source PNGs by texture id: an object or a Map.
fn sources(v: &Value, place: &str) -> Res<Option<SurfaceSources>> {
    let entries: Vec<(Option<String>, &Value)> = match v {
        v if !given(v) => return Ok(None),
        Value::Map(l) => l.iter().map(|(k, b)| (word(k).ok().map(str::to_owned), b)).collect(),
        Value::Obj(m) => m.iter().map(|(k, b)| (Some(k.to_string()), b)).collect(),
        _ => vec![(None, v)],
    };
    let read = |(k, b): (Option<String>, &Value)| Some((k?, raw(b).ok()?.to_vec()));
    let read: Option<JsMap<String, Vec<u8>>> = entries.into_iter().map(read).collect();
    read.map(Some).ok_or_else(|| must_be(place, "the source PNGs by texture id: { 'tex-3': bytes, ... }"))
}

// ------------------------------------------------------------------ pictures made

/// A picture as the PNG of a palette image, the fewest colors it has: `{ png, notes }` of the original's quantisedPng.
fn quantised(img: &Image, depth: Option<Depth>, what: Option<&str>) -> Res<(Value, Vec<String>)> {
    let q = quantised_png(img, depth, what)?;
    Ok((bytes(&q.png), q.notes))
}
fn full_color(img: &Image) -> Res<Value> {
    img.to_png(&PngOptions { depth: Some(Depth::ThirtyTwo), ..Default::default() }).map(|b| bytes(&b))
}
fn auto_png(img: &Image) -> Res<Value> {
    img.to_png(&PngOptions { depth: Some(Depth::Auto), ..Default::default() }).map(|b| bytes(&b))
}
fn size_of(img: &Image) -> Value {
    nums(&[f64::from(img.width), f64::from(img.height)])
}

// ------------------------------------------------------------------ the texture list's pictures

pub fn plan_atlas(a: Vec<Value>) -> Res<Value> {
    let mut o = bag(&a[3])?;
    let given_sources = sources(field(&o, "sources"), "planAtlas: opts.sources")?;
    o.insert("sources".to_owned(), Value::Undef);
    // The options and the target are the edit's own, read in its words.
    let planned = |e: SohError| SohError { message: e.message.replacen("can't atlas the textures", "can't plan the atlas", 1), ..e };
    let opts = AtlasOptions { sources: given_sources, ..AtlasOptions::from_value(&Value::Obj(o), "opts").map_err(planned)? };
    let target = AtlasTexturesTarget::from_value(&a[2], "target").map_err(planned)?;
    let (p, sheet) = atlas_sheet::plan_atlas(&design_of(&a[0])?, &companion(&a, 1)?, &target, &opts)?;
    Ok(plan_value(&p, ("png", full_color(&sheet)?)))
}
pub fn seen_faces(a: Vec<Value>) -> Res<Value> {
    let mut seen: Vec<String> = visibility::seen_faces(&design_of(&a[0])?, &Vec::from_value(at(&a, 1), "seenFaces")?)?.iter().cloned().collect();
    seen.sort_by(|a, b| cmp_utf16(a, b));
    Ok(seen.out())
}
pub fn render_uv(a: Vec<Value>) -> Res<Value> {
    let (d, sel, o) = (design_of(&a[0])?, selection(&a[2])?, bag(&a[3])?);
    let on = opt(field(&o, "layer"), |v| layer_at(v, "can't draw the UVs"))?;
    let checker = opt(field(&o, "checker"), flag)?;
    // On the Effects layer, the first picked face's effect frame as the view shows it paused in Live, as the editor's own.
    let mut frame = None;
    if on == Some(UvLayer::Effect) && checker != Some(true) {
        let file = ru::first_effect(&d, &sel)?.and_then(|e| effect_image(e, EffectState::Live, &EFFECT_CLOCK_START, 0.0, &EffectDesign::default()));
        frame = file.and_then(|f| game_image(&f).map(|t| (f, t)));
    }
    let shown = frame.as_ref().map(|(_, t)| RenderUVOFrame { w: f64::from(t.w), h: f64::from(t.h), px: t.px.to_vec() });
    let img = ru::render_uv(&d, &companion(&a, 1)?, &sel, &RenderUVO { layer: on, checker, size: number(&o, "size"), sources: None, frame: Some(shown) })?;
    Ok(object([
        ("png", full_color(&img)?),
        ("slots", ru::picked_slots(&d, &sel, on)?.out()),
        ("background", ru::background_slot(&d, &sel, &BackgroundSlotO { layer: on, checker })?.out()),
        ("frame", or_null(frame, |(f, _)| text(f))),
    ]))
}
pub fn uv_layout_image(a: Vec<Value>) -> Res<Value> {
    let o = bag(&a[3])?;
    let o = UvLayoutImageO { lines: of(&o, "lines")?, picture: of(&o, "picture")? };
    let img = ru::uv_layout_image(&design_of(&a[0])?, &companion(&a, 1)?, word(&a[2])?, &o)?;
    Ok(object([("png", full_color(&img)?), ("size", size_of(&img))]))
}
/// An edit a plan makes, as the api's builders give it.
fn planned(e: &PlannedEdit) -> Value {
    let state = |s: &Option<crate::format::parts::StateId>| or_undef(*s, |s| s.out());
    let (op, args) = match e {
        PlannedEdit::SetPaletteSlot { index, slot } => ("setPaletteSlot", vec![index.out(), view::slot(slot)]),
        PlannedEdit::SetFaceAttributes { part, faces, tex_index, state: s } => {
            let on = s.map(|_| object([("state", state(s))]));
            ("setFaceAttributes", [part.out(), faces.out(), object([("texIndex", tex_index.out())])].into_iter().chain(on).collect())
        }
        PlannedEdit::SetUvs { face, uvs } => ("setUVs", vec![object([("part", face.part.out()), ("state", state(&face.state)), ("face", face.face.out())]), uvs.out()]),
    };
    object([("op", text(op)), ("args", Value::List(args))])
}
fn all_planned(l: &[PlannedEdit]) -> Value {
    Value::List(l.iter().map(planned).collect())
}
pub fn plan_pack(a: Vec<Value>) -> Res<Value> {
    let given_sources = sources(&a[2], "planPack: sources")?.unwrap_or_default();
    let opts = PackPaletteOpts::from_value(&Value::Obj(bag(&a[3])?), "opts")?.pack;
    let p = pack::plan_pack(&design_of(&a[0])?, &companion(&a, 1)?, &given_sources, &opts)?;
    let mut sheets = vec![];
    for s in &p.sheets {
        let pieces = s.pieces.iter().map(|x| object([("id", x.id.out()), ("rect", nums(&x.rect))])).collect();
        sheets.push(object([("slot", s.slot.out()), ("png", auto_png(&s.image)?), ("pieces", Value::List(pieces))]));
    }
    Ok(object([
        ("edits", all_planned(&p.edits)),
        ("before", report_value(&p.before)),
        ("after", report_value(&p.after)),
        ("freed", p.freed.out()),
        ("sheets", Value::List(sheets)),
        ("reductions", Value::List(p.reductions.iter().map(|r| object([("ids", r.ids.out()), ("error", r.error.out())])).collect())),
        ("apart", Value::List(p.apart.iter().map(|x| object([("ids", x.ids.out()), ("why", x.why.out())])).collect())),
        ("notes", p.notes.out()),
    ]))
}
pub fn plan_palette(a: Vec<Value>) -> Res<Value> {
    let Value::List(requests) = at(&a, 1) else { return Err(must_be("planPalette: requests", "a list of { name, image, tiles, faces, uvRegion?, depth?, shareColours?, library? }")) };
    if given(at(&a, 2)) {
        plain::object(&a[2], "planPalette: opts")?;
    }
    for (i, r) in requests.iter().enumerate() {
        let m = plain::object(r, &format!("planPalette: request {i}"))?;
        if !matches!(field(m, "image"), Value::Bytes(_)) {
            return Err(must_be(&format!("planPalette: request {i} image"), "a PNG image's bytes (a Uint8Array)"));
        }
    }
    let opts = PlanOptions::from_value(&Value::Obj(bag(at(&a, 2))?), "opts")?;
    let (d, requests) = (design_of(&a[0])?, planner::read_requests(&a[1])?);
    let (p, tidied) = if given(at(&a, 3)) {
        room_offers::plan_with_room(&State::new(d, companion(&a, 3)?), &requests, &opts)?
    } else {
        (planner::plan_palette(&d, &requests, &opts, None, &PlanInternals::default())?, false)
    };
    let mut edits = all_planned(&p.edits);
    if let (true, Value::List(l)) = (tidied, &mut edits) {
        l.insert(0, object([("op", text("clearSlots")), ("args", Value::List(vec![Value::List(vec![text(Choice::Tidy.name())])]))]));
    }
    let slots = p.slots.iter().map(|s| {
        object([
            ("slot", s.slot.out()),
            ("kind", text(s.kind.name())),
            ("contents", s.contents.out()),
            ("depth", s.depth.out()),
            ("size", nums(&s.size)),
            ("memoryBytes", num(s.memory_bytes)),
            ("libId", or_undef(s.lib_id, num)),
        ])
    });
    Ok(object([
        ("edits", edits),
        ("slots", Value::List(slots.collect())),
        ("usedSlots", num(p.used_slots)),
        ("memoryShare", num(p.memory_share)),
        ("designMemoryShare", p.design_memory_share.out()),
        ("compressedShare", num(p.compressed_share)),
        ("notes", p.notes.out()),
    ]))
}
/// What a clip or a kit's library brings of the game's textures (companion/game_textures.rs), as text, or null: of a design with its
/// companion, or of a file's bytes.
pub fn clip_sheets(a: Vec<Value>) -> Res<Value> {
    let ids: Vec<crate::format::parts::PartId> = crate::api::plain::ids(at(&a, 2), "clipSheets: ids")?;
    Ok(or_null(crate::build::paste::clip_sheets(&design_of(&a[0])?, &companion(&a, 1)?, &ids)?, text))
}
pub fn game_textures_of(a: Vec<Value>) -> Res<Value> {
    use crate::companion::game_textures::{text_of_design, text_of_file};
    let said = if let Value::Bytes(b) = at(&a, 0) { text_of_file(b)? } else { text_of_design(&*design_of(&a[0])?, &*companion(&a, 1)?) };
    Ok(or_null(said, text))
}
/// The faces of some parts whose default tiles keep their size in a resize (build/tiles_kept.rs), by part.
pub fn tiled_faces(a: Vec<Value>) -> Res<Value> {
    let ids: Vec<PartId> = crate::api::plain::ids(at(&a, 2), "tiledFaces: ids")?;
    let of = crate::build::tiles_kept::tiled_faces(&*design_of(&a[0])?, &*companion(&a, 1)?, &ids, matches!(at(&a, 3), Value::Bool(true)));
    Ok(Value::List(of.iter().map(|(id, faces)| object([("part", num(id.0)), ("faces", nums(&faces.iter().map(|f| f64::from(*f)).collect::<Vec<_>>()))])).collect()))
}
/// What can make room for some edits, or null where they need none (texture/room_offers.rs).
pub fn offers_of_room(a: Vec<Value>) -> Res<Value> {
    let Value::List(edits) = at(&a, 2) else { return Err(must_be("roomOffers: edits", "a list of edits")) };
    let edits = read_edits(edits, &mut Budget::default())?;
    let before = State::new(design_of(&a[0])?, companion(&a, 1)?);
    Ok(room_offers::room_offers(&before, &edits)?.map_or(Value::Null, |r| r.value()))
}
pub fn preview_image(a: Vec<Value>) -> Res<Value> {
    let a = [at(&a, 0).clone(), Value::Obj(bag(at(&a, 1))?)];
    let (src, o) = (at(&a, 0), map(&a[1])?);
    if given(field(o, "depth")) && of::<Depth>(o, "depth").is_err() {
        return Err(SohError::new("previewImage: depth is 'auto', 1, 8 or 32"));
    }
    let most = f64::from(crate::format::header::IMAGE_WRITE_LIMIT_PX);
    if given(field(o, "maxPx")) && !whole(field(o, "maxPx")).is_some_and(|x| (1.0..=most).contains(&x)) {
        return Err(SohError::new(format!("previewImage: maxPx is a whole number of pixels from 1 to {most}")));
    }
    let side = |m: &Map, k: &str| whole(field(m, k)).is_some_and(|x| (0.0..=f64::from(u32::MAX)).contains(&x));
    if !matches!(src, Value::Bytes(_)) && !matches!(src, Value::Obj(m) if side(m, "w") && side(m, "h") && matches!(field(m, "rgba"), Value::Bytes(_))) {
        return Err(SohError::new("previewImage: the image is a PNG (bytes) or { w, h, rgba } with rgba w x h x 4 bytes"));
    }
    made::preview_image(&a, false)
}
pub fn visible_error(a: Vec<Value>) -> Res<Value> {
    Ok(preview::visible_error(&png_at(&a, 0)?, &png_at(&a, 1)?)?.out())
}
pub fn guess_kind(a: Vec<Value>) -> Res<Value> {
    Ok(preview::guess_kind(&png_at(&a, 0)?)?.out())
}
pub fn density_target(a: Vec<Value>) -> Res<Value> {
    let role = if let Value::Str(s) = at(&a, 0) { DensityRole::from_name(s) } else { None };
    role.map_or_else(|| Err(SohError::new("densityTarget: role is 'hull' or 'kit'")), |r| Ok(num(face_figures::density_target(r))))
}

// ------------------------------------------------------------------ the palette and the library

pub fn slot_report(a: Vec<Value>) -> Res<Value> {
    let library: Option<LibraryLookup> = if bundled_textures_readable() { Some(Box::new(|id| bundled_library_texture(id.0))) } else { None };
    Ok(palette::slot_report(&design_of(&a[0])?, Some(&SlotReportOpts { library: Some(library) }))?.out())
}
pub fn slots_used(a: Vec<Value>) -> Res<Value> {
    let c = if matches!(a.get(1), None | Some(Value::Undef | Value::Null)) { None } else { Some(companion(&a, 1)?) };
    Ok(or_null(slots_kept(&design_of(&a[0])?, c.as_ref())?, |n| num(n as f64)))
}
/// The library's texture for any number: one that is no id shows item 0's.
fn library_id(v: &Value) -> u16 {
    whole(v).filter(|x| (0.0..=65535.0).contains(x)).map_or(u16::MAX, |x| x as u16)
}
pub fn library_texture_rule(a: Vec<Value>) -> Res<Value> {
    core("h:library.libraryTextureRule", vec![num(library_id(&a[0]))])
}
pub fn library_texture_png(a: Vec<Value>) -> Res<Value> {
    Ok(or_null(bundled_library_texture(rule_of(library_id(&a[0])).shown_id), |f| Value::Bytes(f.bytes.clone())))
}
pub fn library_texture_image(mut a: Vec<Value>) -> Res<Value> {
    if matches!(a[2], Value::Num(x) if x < 1.0) {
        return Err(must_be("libraryTextureImage: maxSize", "a size of 1 pixel or more"));
    }
    let id = std::mem::replace(&mut a[0], Value::Undef);
    a[0] = num(library_id(&id));
    let Value::Obj(mut m) = core("h:sampler.libraryTextureImage", a)? else { return Ok(Value::Null) };
    m.insert("id".to_owned(), id);
    Ok(Value::Obj(m))
}
pub fn module_icon_file(a: Vec<Value>) -> Res<Value> {
    let cid = float(&a[0])?;
    let known = (0.0..=65535.0).contains(&cid) && crate::checks::modules::module_info(cid as u16).is_some();
    Ok(or_null(known.then(|| commodity_icon(cid)).flatten(), text))
}

// ------------------------------------------------------------------ how a face shows

fn picture_options(v: &Value) -> Res<FaceColorOptions> {
    let o = bag(v)?;
    let icons = of::<IconParts>(&o, "iconParts")?;
    Ok(FaceColorOptions { sketch: opt(field(&o, "sketch"), |b| raw(b).map(<[u8]>::to_vec))?, icon_parts: Some(icons.unwrap_or(IconParts::Drydock)), ..Default::default() })
}
/// The part a number names; refused where no part can have it.
fn part_number(v: &Value) -> Res<PartId> {
    Plain::read(v).map_err(|_| SohError::new(format!("there is no part {} in this design", crate::model::args::js_text(Some(v)))))
}
pub fn designer_faces(a: Vec<Value>) -> Res<Value> {
    fc::designer_faces(&design_of(&a[0])?, part_number(&a[1])?, &picture_options(&a[2])?).map(designer_faces_value)
}
pub fn face_colors(a: Vec<Value>) -> Res<Value> {
    let (o, mut opts) = (bag(&a[2])?, picture_options(&a[2])?);
    if *field(&o, "effects") != Value::Undef {
        let state = if let Value::Str(s) = field(&o, "effects") { EffectState::from_name(s) } else { None };
        opts.effects = Some(state.ok_or_else(|| must_be("faceColours: opts.effects", "'live', 'off', 'low' or 'high'"))?);
    }
    if *field(&o, "effectClock") != Value::Undef {
        let clock = if let Value::Obj(c) = field(&o, "effectClock") {
            let frame = |k: &str| whole(field(c, k)).is_some_and(|x| (0.0..=5.0).contains(&x));
            if frame("step") && frame("rand") { Some(EffectClock::read(field(&o, "effectClock"))?) } else { None }
        } else {
            None
        };
        opts.effect_clock = Some(clock.ok_or_else(|| must_be("faceColours: opts.effectClock", "{ step, rand }, each a whole number from 0 to 5"))?);
    }
    match field(&o, "effectMs") {
        Value::Undef => {}
        Value::Num(x) if x.is_finite() => opts.effect_ms = Some(*x),
        _ => return Err(must_be("faceColours: opts.effectMs", "a time in ms")),
    }
    let r = fc::face_colors(&design_of(&a[0])?, part_number(&a[1])?, &opts)?;
    Ok(or_null(r, |l| Value::List(l.iter().map(|c| or_null(c.as_ref(), face_color)).collect())))
}
pub fn lit_face_color(mut a: Vec<Value>) -> Res<Value> {
    if !(0.0..=1.0).contains(&float(&a[1])?) {
        return Err(must_be("litFaceColour: light", "a number from 0 to 1"));
    }
    lit(&mut a)
}
/// The pictures an effect's frames are of, by the name between `Eff` and the frame's number.
const EFFECT_FRAMES: [&str; 12] =
    ["FTL", "FTLLow", "LifeSupport", "Maneuver", "ManeuverLow", "PowerPlant", "Sensor", "Shield", "Transporter", "TransporterLow", "Weapon", "Capacitor"];
pub fn effect_frame_image(a: Vec<Value>) -> Res<Value> {
    let is_frame = |f: &&str| {
        let stem = f.strip_prefix("Eff").and_then(|f| f.strip_suffix(".png"));
        stem.and_then(|s| s.strip_suffix(|c: char| ('1'..='6').contains(&c))).is_some_and(|s| EFFECT_FRAMES.contains(&s))
    };
    let Some(file) = word(at(&a, 0)).ok().filter(is_frame) else { return Err(must_be("effectFrameImage: file", "an effect frame's file name as effectImage gives it, as 'EffManeuver3.png'")) };
    Ok(or_null(game_image(file), |t: Arc<sampler::Texture>| object([("w", num(t.w)), ("h", num(t.h)), ("px", bytes(&t.px))])))
}
pub fn corner_effect(a: Vec<Value>) -> Res<Value> {
    let extra = raw(&a[0])?;
    Ok(object([("uv", nums(&effect_uv_of(extra))), ("intensity", num(effect_intensity_of(extra)))]))
}
pub fn sketch_miss_why(a: Vec<Value>) -> Res<Value> {
    let why = if let Value::Str(s) = at(&a, 0) { SketchMissWhyWhy::from_name(s) } else { None };
    why.map_or_else(|| Err(must_be("sketchMissWhy: why", "'refused', 'missing' or 'tooLarge'")), |w| Ok(text(scene::sketch_miss_why(w))))
}
pub fn edit_lights(_: Vec<Value>) -> Res<Value> {
    let l = lights_of(Look::Edit);
    Ok(object([("suns", Value::List(l.suns.iter().map(sun).collect())), ("ambient", color(&l.ambient))]))
}
pub fn edit_light(a: Vec<Value>) -> Res<Value> {
    let o = map(&a[0])?;
    let mut points = [[0.0; 3]; 4];
    for (p, k) in points.iter_mut().zip(["point", "normal", "toEye", "eyeBack"]) {
        *p = plain::point(field(o, k), &format!("editLight: o.{k}"))?;
    }
    let part = |k: &str| match field(o, k) {
        Value::Undef => Ok(0.0),
        v => plain::number(v, &format!("editLight: o.{k}")),
    };
    let (shine, reflectivity, [p, n, v, back]) = (part("shine")?, part("reflectivity")?, points);
    Ok(nums(&compute_lighting(&lights_for_eye(&lights_of(Look::Edit), &back), shine, reflectivity, &p, &n, &v)))
}
fn theme(v: &Value) -> Res<Vec<crate::vec3::Vec3>> {
    theme_rgb(theme_at(if given(v) { v } else { &Value::Undef })?.as_ref())
}
/// A face's paint, from its attribute's bytes.
fn painted(attr: &[u8], colors: &Value) -> Res<Value> {
    let f = decode_face_attr(attr)?;
    Ok(nums(&paint_of(f.color_theme, f.paint.as_ref(), &theme(colors)?)))
}
pub fn paint_of_attr(a: Vec<Value>) -> Res<Value> {
    painted(raw(&a[0])?, at(&a, 1))
}
pub fn face_paint(a: Vec<Value>) -> Res<Value> {
    painted(raw(field(map(&a[0])?, "attr"))?, at(&a, 1))
}
pub fn face_attributes(a: Vec<Value>) -> Res<Value> {
    Ok(view::face_attr(&decode_face_attr(raw(field(map(&a[0])?, "attr"))?)?))
}
pub fn face_slot(a: Vec<Value>) -> Res<Value> {
    let m = mesh(&Value::List(vec![at(&a, 0).clone()]))?;
    Ok(num(slot_of_face((&*m, 0))?))
}

// ------------------------------------------------------------------ textures drawn

/// The kinds of generateTexture, in the order it lists them, each with the size it has when its sizePx is left out.
const TEXTURE_KINDS: [(&str, f64); 19] = [
    ("hullPlating", 256.0),
    ("grating", 128.0),
    ("windowStrip", 256.0),
    ("stripes", 128.0),
    ("lettering", 64.0),
    ("aztecPlating", 512.0),
    ("smoothHullPlating", 256.0),
    ("lcarsPanel", 512.0),
    ("lcarsLabel", 48.0),
    ("windowRow", 256.0),
    ("nacelleGrille", 128.0),
    ("bussardGlow", 128.0),
    ("deflectorGlow", 128.0),
    ("escapePodHatch", 128.0),
    ("deckPlating", 256.0),
    ("wallPanels", 320.0),
    ("registry", 64.0),
    ("deckLabel", 64.0),
    ("warningSign", 48.0),
];
/// The kind a call names and its options.
fn texture_kind(f: &str, a: &[Value]) -> Res<(&'static str, f64, Map)> {
    let kind = if let Value::Str(s) = at(a, 0) { TEXTURE_KINDS.iter().find(|k| k.0 == s) } else { None };
    let Some((kind, px)) = kind else { return Err(must_be(&format!("{f}: kind"), &one_of(TEXTURE_KINDS.iter().map(|k| k.0)))) };
    if given(at(a, 1)) {
        plain::object(&a[1], &format!("{f}: opts"))?;
    }
    Ok((kind, *px, bag(at(a, 1))?))
}
pub fn generate_texture(a: Vec<Value>) -> Res<Value> {
    let (kind, _, o) = texture_kind("generateTexture", &a)?;
    check_bag("generateTexture", kind, texture_option_fields(kind).unwrap_or(&[]), &o)?;
    let words = match field(&o, "text") {
        v @ (Value::Str(_) | Value::Wtf16(_)) => Some(v.clone()),
        _ => None,
    };
    let no_text = |what: String| must_be("generateTexture: opts.text", &what);
    let lettered = matches!(kind, "lcarsLabel" | "registry" | "deckLabel" | "warningSign");
    let o = Value::Obj(o);
    let t = match kind {
        "hullPlating" => made::hull_plating(&[o]),
        "grating" => made::grating(&[o]),
        "windowStrip" => made::window_strip(&[o]),
        "stripes" => made::stripes(&[o]),
        "lettering" => made::lettering(&[words.ok_or_else(|| no_text("the text to letter".to_owned()))?, o]),
        _ if lettered && words.is_none() => Err(no_text(format!("the text of the {kind}"))),
        _ => made::preset(&[text(if kind == "smoothHullPlating" { "hullPlating" } else { kind }), o]),
    }?;
    let (png, notes) = quantised(&t.image, None, None)?;
    Ok(object([("png", png), ("notes", notes.out()), ("size", size_of(&t.image)), ("tileFt", num(t.tile_ft))]))
}
pub fn texture_pixels(a: Vec<Value>) -> Res<Value> {
    use crate::format::header::IMAGE_WRITE_LIMIT_PX;
    let (kind, default, o) = texture_kind("texturePixels", &a)?;
    let px = |k: &str, default: f64| number(&o, k).filter(|x| x.is_finite() && *x > 0.0).unwrap_or(default);
    let letters = match field(&o, "text") {
        Value::Str(s) => s.chars().count() as f64,
        Value::Wtf16(u) => String::from_utf16_lossy(u).chars().count() as f64,
        _ => 8.0,
    };
    let most = f64::from(IMAGE_WRITE_LIMIT_PX);
    Ok(num(match kind {
        "lcarsPanel" => px("widthPx", 512.0) * px("heightPx", 320.0),
        "lcarsLabel" => {
            let h = px("heightPx", 48.0);
            px("widthPx", most.min(h * (letters + 1.0))) * h
        }
        "lettering" | "registry" | "deckLabel" => {
            let h = px("sizePx", 64.0);
            most.min(h * (letters + 2.0)) * 2.0 * h
        }
        // About 4 by 3 times its sizePx (1,987 x 1,510 at 512).
        "warningSign" => {
            let s = px("sizePx", 48.0);
            12.0 * (s * s)
        }
        "windowStrip" | "windowRow" => {
            let w = px("sizePx", 256.0);
            w * px("heightPx", (w / 4.0 + 0.5).floor().max(8.0))
        }
        _ => {
            let w = px("sizePx", default);
            w * px("heightPx", w)
        }
    }))
}
pub fn render_screen(a: Vec<Value>) -> Res<Value> {
    let o = map(&a[2])?;
    check_bag("renderScreen", "renderScreen", SCREEN_OPTION_FIELDS, o)?;
    let silhouette = match field(o, "silhouette") {
        v if !given(v) => None,
        Value::Bytes(b) => Some(Image::from_png(b)?),
        _ => return Err(must_be("renderScreen: opts.silhouette", "a PNG image's bytes (a Uint8Array)")),
    };
    let layout = word(&a[0]).ok().and_then(ScreenLayoutName::from_name);
    let Some(layout) = layout else { return Err(SohError::new(format!("renderScreen: layout is {}", one_of(screen_layouts().keys().copied())))) };
    let s = draw_screen(layout, &StyleOrName::Name(String::read(&a[1])?), &screen_opts(o, silhouette)?)?;
    let (png, notes) = quantised(&s.image, Some(Depth::Auto), Some("the screen"))?;
    Ok(object([
        ("png", png),
        ("size", size_of(&s.image)),
        ("outline", s.outline.out()),
        ("flat", s.flat.out()),
        ("margin", num(s.margin)),
        ("notes", s.notes.iter().cloned().chain(notes).collect::<Vec<_>>().out()),
    ]))
}

// ------------------------------------------------------------------ atlas sheets and markings

/// The images of a call: one of the same bytes is one image, decoded once.
#[derive(Default)]
struct Images {
    all: Vec<(Arc<[u8]>, Option<Arc<Image>>)>,
}
impl Images {
    fn place(&mut self, png: &Arc<[u8]>) -> usize {
        self.all.iter().position(|(b, _)| Arc::ptr_eq(b, png) || b == png).unwrap_or_else(|| {
            self.all.push((png.clone(), None));
            self.all.len() - 1
        })
    }
    /// The bytes these images are counted by.
    fn count(&mut self, budget: &mut ImageBudget, pngs: &[&Value]) -> Res<()> {
        let mut places = vec![];
        for v in pngs {
            if let Value::Bytes(b) = v {
                places.push(self.place(b));
            }
        }
        budget.pngs(&places.iter().map(|i| &*self.all[*i].0).collect::<Vec<_>>())
    }
    fn image(&mut self, v: &Value, place: &str) -> Res<Arc<Image>> {
        let Value::Bytes(b) = v else { return Err(must_be(place, "a PNG image's bytes (a Uint8Array)")) };
        let i = self.place(b);
        if self.all[i].1.is_none() {
            self.all[i].1 = Some(Arc::new(Image::from_png(b)?));
        }
        Ok(self.all[i].1.clone().unwrap_or_else(|| unreachable!()))
    }
}
/// A sheet's side as an option gives it; the default for one the call will refuse.
fn sheet_side(o: &Map) -> f64 {
    whole(field(o, "imagePx")).filter(|x| (1.0..=f64::from(crate::format::header::IMAGE_WRITE_LIMIT_PX)).contains(x)).unwrap_or(ATLAS_IMAGE_PX)
}
fn image_of(mark: &Value) -> &Value {
    if let Value::Obj(m) = mark { field(m, "image") } else { &Value::Undef }
}
/// A mark, whose numbers the core checks.
fn mark(v: &Value, image: Arc<Image>) -> Res<MarkingMark> {
    let m = map(v)?;
    let paint = match field(m, "paint") {
        Value::Undef => None,
        v => Some(Rgba::read(v).unwrap_or(Rgba { rgb: [f64::NAN; 3], a: None })),
    };
    let depth_ft = number(m, "depthFt");
    Ok(MarkingMark { image, at: numbers(field(m, "at")), up: numbers(field(m, "up")), normal: numbers(field(m, "normal")), size_ft: numbers(field(m, "sizeFt")), depth_ft, paint })
}

// ---- Material source: how `bakeAtlas` is given its `material`.
//
// The original takes a function `(worldPos, normal, pxPerFt) => value`, which can't be called from in here. What it may give
// is `[r, g, b, a?]`, `{ pattern: 'hullPlating', panelFt?, seed?, tone? }` or `{ image, tileFt, tint? }`. So `opts.material` is:
// - such a value: the same everywhere.
// - `{ ask: true }`: nothing is drawn, and the answer is `{ texels }`, a Float64Array of the points the function is asked at,
//   seven numbers each: x, y, z, the normal's three, and the px per ft.
// - `{ answers, at }`: the function's values, and a Uint32Array with the place in them of each texel's, in the same order.
// The second call goes over the same texels in the same order, as nothing it draws depends on a material's answer.
enum Source<'a> {
    Same(&'a Value),
    Ask(Vec<f64>),
    Answers { all: &'a [Value], at: &'a [u32], next: usize },
}
/// What a value of the material comes to.
enum Answer {
    Color(Rgba),
    Pattern(MaterialFn<'static>),
    Image(MaterialSpec),
}
struct Materials<'a> {
    source: Source<'a>,
    made: Vec<Option<Answer>>,
    images: Images,
    budget: ImageBudget,
    /// The first value that was no material: the whole call's refusal.
    wrong: Option<SohError>,
}

fn color_of(v: &Value, place: &str) -> Res<Rgba> {
    let l = list(v)?;
    if l.len() != 3 && l.len() != 4 {
        return Err(must_be(place, &format!("[r, g, b] or [r, g, b, a]; it has {} numbers", l.len())));
    }
    if !l.iter().all(|x| matches!(x, Value::Num(x) if x.is_finite())) {
        return Err(must_be(place, "finite numbers, 0 to 255"));
    }
    Rgba::read(v)
}
impl Materials<'_> {
    fn read(&mut self, v: &Value) -> Res<Answer> {
        if let Value::List(_) = v {
            return color_of(v, "bakeAtlas: material color").map(Answer::Color);
        }
        let Value::Obj(m) = v else { return Err(must_be("bakeAtlas: material", "a color [r, g, b, a?], { pattern } or { image, tileFt, tint? }")) };
        if let Some(p) = m.get("pattern") {
            if !matches!(p, Value::Str(s) if s == "hullPlating") {
                return Err(must_be("bakeAtlas: material pattern", "'hullPlating'"));
            }
            let tone = opt(field(m, "tone"), |t| color_of(t, "bakeAtlas: material tone"))?;
            return atlas::hull_plating_material(&HullPlatingMaterialOpts { panel_ft: number(m, "panelFt"), seed: number(m, "seed"), tone }).map(Answer::Pattern);
        }
        let tile_ft = number(m, "tileFt").filter(|x| x.is_finite() && *x > 0.0).ok_or_else(|| must_be("bakeAtlas: material tileFt", "feet above 0"))?;
        self.images.count(&mut self.budget, &[field(m, "image")])?;
        let image = self.images.image(field(m, "image"), "bakeAtlas: material image")?;
        let tint = opt(field(m, "tint"), |t| color_of(t, "bakeAtlas: material tint"))?;
        Ok(Answer::Image(MaterialSpec { image, tile_ft, tint }))
    }
    fn at(&mut self, p: &[f64; 3], n: &[f64; 3], px_per_ft: f64) -> Res<Material> {
        let (i, v) = match &mut self.source {
            Source::Ask(texels) => {
                texels.extend(p.iter().chain(n));
                texels.push(px_per_ft);
                return Ok(NOTHING);
            }
            Source::Same(v) => (0, *v),
            Source::Answers { all, at, next } => {
                let i = at.get(*next).map(|i| *i as usize);
                *next += 1;
                match i.and_then(|i| Some((i, all.get(i)?))) {
                    Some(x) => x,
                    None => return Err(SohError::arg("bakeAtlas: a texel with no answer: ask again with the same design, faces and options")),
                }
            }
        };
        if self.made.len() <= i {
            self.made.resize_with(i + 1, || None);
        }
        if self.made[i].is_none() {
            self.made[i] = Some(self.read(v)?);
        }
        Ok(match self.made[i].as_ref() {
            Some(Answer::Color(c)) => Material::Rgba(*c),
            Some(Answer::Pattern(f)) => f(p, n, px_per_ft),
            Some(Answer::Image(s)) => Material::MaterialSpec(s.clone()),
            None => NOTHING,
        })
    }
}
const NOTHING: Material = Material::Rgba(Rgba { rgb: [0.0; 3], a: None });

pub fn bake_atlas(a: Vec<Value>) -> Res<Value> {
    let o = map(&a[2])?;
    let no_material = || must_be("bakeAtlas: opts.material", "a function (worldPos, normal, pxPerFt) => color, { pattern } or { image, tileFt, tint? }");
    let source = match field(o, "material") {
        v @ Value::List(_) => Source::Same(v),
        v @ Value::Obj(m) => match (field(m, "ask"), field(m, "answers"), field(m, "at")) {
            (Value::Bool(true), ..) => Source::Ask(vec![]),
            (_, Value::List(all), Value::U32s(at)) => Source::Answers { all, at, next: 0 },
            _ => Source::Same(v),
        },
        _ => return Err(no_material()),
    };
    // The marks and the sheet before anything is decoded; a material's image when it is first met, before it is decoded.
    let (mut budget, mut images) = (ImageBudget::new("bakeAtlas", None), Images::default());
    let marks = match field(o, "marks") {
        Value::List(l) => &l[..],
        Value::Undef | Value::Null => &[],
        _ => return wrong("a list of marks"),
    };
    images.count(&mut budget, &marks.iter().map(image_of).collect::<Vec<_>>())?;
    let side = sheet_side(o);
    budget.sheets(1.0, side * side)?;
    let marks = marks.iter().enumerate().map(|(i, v)| {
        let m = mark(v, images.image(image_of(v), &format!("bakeAtlas: mark {i} image"))?)?;
        Ok(AtlasMark { image: m.image, at: m.at, up: m.up, normal: m.normal, size_ft: m.size_ft, depth_ft: m.depth_ft })
    });
    let marks = marks.collect::<Res<Vec<_>>>()?;
    let asking = RefCell::new(Materials { source, made: vec![], images, budget, wrong: None });
    let material: MaterialFn = Box::new(|p, n, px_per_ft| {
        let mut m = asking.borrow_mut();
        if m.wrong.is_some() {
            return NOTHING;
        }
        m.at(p, n, px_per_ft).unwrap_or_else(|e| {
            m.wrong = Some(e);
            NOTHING
        })
    });
    let opts = BakeAtlasOpts {
        image_px: number(o, "imagePx"),
        material,
        marks: Some(marks),
        padding_px: number(o, "paddingPx"),
        margin_px: number(o, "marginPx"),
        translucent: Some(*field(o, "translucent") == Value::Bool(true)),
    };
    let baked = atlas::bake_atlas(&design_of(&a[0])?, &selection(at(&a, 1))?, &opts);
    drop(opts);
    let asked = asking.into_inner();
    // The material's fault comes first: the original stops at the texel that met it.
    if let Some(e) = asked.wrong {
        return Err(e);
    }
    let r = baked?;
    if let Source::Ask(texels) = asked.source {
        return Ok(object([("texels", Value::F64s(texels.into()))]));
    }
    Ok(object([("png", auto_png(&r.image)?), ("size", size_of(&r.image)), ("notes", r.notes.out())]))
}

/// The edit that adds a Decal part of these faces.
fn add_decal(faces: Value) -> Value {
    object([("op", text("addPartOfType")), ("args", Value::List(vec![text("Decal"), object([("faces", faces)])]))])
}
pub fn decal(a: Vec<Value>) -> Res<Value> {
    let (t, r) = (map(at(&a, 1))?, bag(at(&a, 2))?);
    // Options that are no object have no place either, and are refused for that.
    let o = if let Value::Obj(o) = at(&a, 3) { o.clone() } else { Map::new() };
    let target = FaceRef { part: Plain::read(field(t, "part"))?, state: of(t, "state")?, face: Plain::read(field(t, "face"))? };
    let region = DecalFacesRegion { sheet_slot: slot_or_none(field(&r, "sheetSlot")), uv: numbers(field(&r, "uv")) };
    let opts = DecalFacesOpts { at: numbers(field(&o, "at")), size_ft: numbers(field(&o, "sizeFt")), rotate_deg: number(&o, "rotateDeg"), offset_ft: number(&o, "offsetFt"), opacity: number(&o, "opacity") };
    Ok(add_decal(decal::decal_faces(&design_of(&a[0])?, &target, &region, &opts)?.out()))
}
pub fn marking_layer(a: Vec<Value>) -> Res<Value> {
    let (d, o) = (design_of(&a[0])?, map(&a[2])?);
    // Every mark's image by its header, and the sheet, before anything is decoded or the options are read further.
    let (mut budget, mut images) = (ImageBudget::new("markingLayer", None), Images::default());
    let marks = if let Value::List(l) = &a[1] { &l[..] } else { &[] };
    images.count(&mut budget, &marks.iter().map(image_of).collect::<Vec<_>>())?;
    let side = sheet_side(o);
    budget.sheets(1.0, side * side)?;
    let marks = marks.iter().enumerate().map(|(i, v)| mark(v, images.image(image_of(v), &format!("markingLayer: mark {i} image"))?));
    let marks = marks.collect::<Res<Vec<_>>>()?;
    let refuse = |m: &str| SohError::new(format!("can't make the marking layer: {m}"));
    let mirror = match field(o, "mirror") {
        Value::Undef => None,
        Value::Str(s) if s == "x" => Some(Axis::X),
        Value::Str(s) if s == "y" => Some(Axis::Y),
        Value::Str(s) if s == "z" => Some(Axis::Z),
        _ => return Err(refuse("mirror must be 'x', 'y' or 'z'")),
    };
    let depth = of::<Depth>(o, "depth").map_err(|_| refuse("depth must be 'auto', 1, 8 or 32"))?;
    let opts = MarkingLayerOpts {
        slot: slot_or_none(field(o, "slot")),
        image_px: number(o, "imagePx"),
        offset_ft: number(o, "offsetFt"),
        margin_px: number(o, "marginPx"),
        opacity: number(o, "opacity"),
        mirror,
        depth,
    };
    let r = decal::marking_layer(&d, &marks, &opts, &mut |d, faces| {
        let (design, told) = add_part_of_type(d, &TypeOrName::Type(f64::from(DECAL)), &PartGeometry::Faces { faces: faces.clone() }, None, &NewPartOptions::default())?;
        let id = told.ids.as_ref().and_then(|i| i.added.first()).copied();
        id.map(|id| MarkingLayerAddDecal { design, id }).ok_or_else(|| SohError::arg("no part was added"))
    })?;
    let (png, notes) = quantised(&r.image, Some(depth.unwrap_or(Depth::Auto)), Some("the marking sheet"))?;
    Ok(object([
        ("edits", Value::List(r.parts.iter().map(|p| add_decal(p.faces.out())).collect())),
        ("png", png),
        ("pxPerFt", num(r.px_per_ft)),
        ("notes", r.notes.iter().cloned().chain(notes).collect::<Vec<_>>().out()),
        ("regions", or_undef(r.regions, num)),
    ]))
}

// ------------------------------------------------------------------ models and drawings

pub fn export_mesh(a: Vec<Value>) -> Res<Value> {
    let o = map(&a[2])?;
    if !matches!(field(o, "format"), Value::Str(s) if s == "obj" || s == "glb") {
        return Err(must_be("exportMesh: opts.format", "'obj' or 'glb'"));
    }
    if !matches!(field(o, "unitsToFeet"), Value::Num(x) if x.is_finite() && *x > 0.0) {
        return Err(must_be("exportMesh: opts.unitsToFeet", "a finite number above 0 (feet per file unit)"));
    }
    if !matches!(field(o, "upAxis"), Value::Str(s) if s == "y" || s == "z") {
        return Err(must_be("exportMesh: opts.upAxis", "'y' or 'z'"));
    }
    core("h:mesh.exportMesh", a)
}

/// A list of `n` finite numbers.
fn is_place(v: &Value, n: usize) -> bool {
    matches!(v, Value::List(l) if l.len() == n && l.iter().all(|x| matches!(x, Value::Num(x) if x.is_finite())))
}

fn is_id(v: &Value) -> bool {
    matches!(v, Value::Num(x) if x.trunc() == *x && (0.0..=65535.0).contains(x))
}

const FIT_OPTIONS: [&str; 8] = ["lengthFt", "beamFt", "heightFt", "parts", "only", "byPlace", "background", "contrast"];
pub fn fit_to_reference(mut a: Vec<Value>) -> Res<Value> {
    a.resize(3, Value::Undef);
    let refs = match &a[1] {
        Value::List(l) if !l.is_empty() => l,
        _ => return Err(must_be("fitToReference: refs", "a list of one or more { view, png }")),
    };
    let o = plain::object(&a[2], "fitToReference: opts")?;
    if let Some((k, _)) = o.iter().find(|(k, _)| !FIT_OPTIONS.iter().any(|n| **k == **n)) {
        return Err(SohError::new(format!("fitToReference: opts.{k} is not an option; the options are {}", FIT_OPTIONS.join(", "))));
    }
    let feet = |k: &str, needed: bool| {
        let v = field(o, k);
        if (*v == Value::Undef && !needed) || matches!(v, Value::Num(x) if (FIT_MIN_FT..=FIT_MAX_FT).contains(x)) {
            return Ok(());
        }
        Err(must_be(&format!("fitToReference: opts.{k}"), &format!("feet from {} to {}", to_js_string(FIT_MIN_FT), crate::js::jsnum::to_locale_en_us(FIT_MAX_FT, 0, 3))))
    };
    // A drawing with a scale of its own needs no stated size; the length is needed only when some drawing has none.
    let own_scale = |r: &Value| matches!(r, Value::Obj(m) if *field(m, "ftPerPx") != Value::Undef);
    feet("lengthFt", refs.iter().any(|r| !own_scale(r)))?;
    feet("beamFt", false)?;
    feet("heightFt", false)?;
    if !matches!(field(o, "parts"), Value::Undef) && !matches!(field(o, "parts"), Value::Str(s) if s == "hull" || s == "hull+mesh") {
        return Err(must_be("fitToReference: opts.parts", "'hull' or 'hull+mesh'"));
    }
    if !matches!(field(o, "only"), Value::Undef) && !matches!(field(o, "only"), Value::List(l) if !l.is_empty() && l.iter().all(|x| is_id(x))) {
        return Err(must_be("fitToReference: opts.only", "a list of one part id or more"));
    }
    if !matches!(field(o, "byPlace"), Value::Undef | Value::Bool(_)) {
        return Err(must_be("fitToReference: opts.byPlace", "true or false"));
    }
    if !matches!(field(o, "background"), Value::Undef) && !(is_place(field(o, "background"), 2) && refs.len() == 1) {
        return Err(must_be("fitToReference: opts.background", "a pixel [x, y], with one reference alone"));
    }
    if !matches!(field(o, "contrast"), Value::Undef) && !matches!(field(o, "contrast"), Value::Num(x) if (1.0..=441.0).contains(x)) {
        return Err(must_be("fitToReference: opts.contrast", "a number from 1 to 441"));
    }
    let by_place = matches!(field(o, "byPlace"), Value::Bool(true));
    let mut seen: Vec<&str> = vec![];
    let (mut images, mut pngs) = (Images::default(), vec![]);
    for (i, r) in refs.iter().enumerate() {
        let place = |k: &str| format!("fitToReference: refs[{i}]{k}");
        let m = plain::object(r, &place(""))?;
        let view = word(field(m, "view")).ok().filter(|v| FIT_VIEWS.contains(v)).ok_or_else(|| must_be(&place(".view"), &one_of(FIT_VIEWS.iter().copied())))?;
        if seen.contains(&view) {
            return Err(must_be(&place(".view"), &format!("a view not given before; {view} is given twice")));
        }
        seen.push(view);
        if !matches!(field(m, "png"), Value::Bytes(_)) {
            return Err(must_be(&place(".png"), "a PNG image's bytes (a Uint8Array)"));
        }
        pngs.push(field(m, "png"));
        let own = field(m, "ftPerPx");
        if *own != Value::Undef && !matches!(own, Value::Num(x) if x.is_finite() && *x > 0.0) {
            return Err(must_be(&place(".ftPerPx"), "feet a pixel, a number above 0"));
        }
        if by_place && (*own == Value::Undef || !is_place(field(m, "origin"), 3)) {
            return Err(must_be(&place(""), "given with ftPerPx and origin, the picture's center in feet, as byPlace is true"));
        }
        if matches!(view, "front" | "back") && *own == Value::Undef && *field(o, "beamFt") == Value::Undef {
            return Err(must_be("fitToReference: opts.beamFt", &format!("given for the {view} view, which is scaled to the ship's width")));
        }
    }
    images.count(&mut ImageBudget::new("fitToReference", None), &pngs)?;
    fit_reference(&mut a)
}
