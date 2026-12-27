// SPDX-License-Identifier: MIT
//! Unit 5B-2's bindings (see harness.rs).

use super::Bindings;
use super::common::state_of;
use super::format::{floats, raw};
use super::u4c2::*;
use crate::fit::outline::{self, DesignMaskO, DesignMaskOParts, Mask, MaskFromImageO, MaskView, Outline, ScaleMaskAxis, SilhouetteScoreResult};
use crate::companion::Axis;
use crate::fit::mismatch::Mismatch;
use crate::fit::reference::{self, FitParts, FitReferenceO, FitReferenceRef, FitSize, FitView, ReferenceViewFit, ViewFit, ViewFitOther};
use crate::format::view::{bytes, num, nums, object, or_null, or_undef, text};
use crate::model::args::FromValue;
use crate::format::parts::PartId;
use crate::js::map::JsMap;
use crate::ops::Ops;
use crate::render::scene::read_doors;
use crate::render::cameras::{self, Camera, CustomView, ViewExtentsResult, ViewName};
use crate::render::face_colours::{self as fc, LitFaceColorC};
use crate::render::index::{self as pictures, RenderOptions, RenderOptionsView};
use crate::render::sampler::SlotSource;
use crate::render::raster::{self, ClipPlane, ScreenTri};
use crate::render::theme::ThemeColors;
use crate::render::{game_draw, labels, pixel_owners, sight};
use crate::vec3::Vec3;
use crate::wire::Value;

fn one<T>(v: &Value, of: fn(&str) -> Option<T>) -> Res<T> {
    let named = if let Value::Str(s) = v { of(s) } else { None };
    named.map_or_else(|| wrong("a name of its list"), Ok)
}
fn flag(v: &Value) -> bool {
    *v == Value::Bool(true)
}
fn outline_of(v: &Value) -> Res<Outline> {
    let m = map(v)?;
    Ok(Outline { width: int(field(m, "width"))?, height: int(field(m, "height"))?, bits: raw(field(m, "bits"))?.to_vec() })
}
fn mask_of(v: &Value) -> Res<Mask> {
    Ok(Mask { outline: outline_of(v)?, ft_per_px: float(field(map(v)?, "ftPerPx"))? })
}
fn outline_value(o: &Outline, ft_per_px: Option<f64>) -> Value {
    object([("width", num(o.width)), ("height", num(o.height)), ("ftPerPx", or_undef(ft_per_px, num)), ("bits", bytes(&o.bits))])
}
fn mask(m: &Mask) -> Value {
    outline_value(&m.outline, Some(m.ft_per_px))
}
fn design_mask(a: &mut [Value]) -> Res<Value> {
    let mut o = DesignMaskO::default();
    if let Value::Obj(m) = at(a, 2) {
        o.ft_per_px = opt(field(m, "ftPerPx"), float)?;
        o.parts = opt(field(m, "parts"), |v| one(v, DesignMaskOParts::from_name))?;
    }
    Ok(mask(&outline::design_mask(&design(a, 0)?, one(at(a, 1), MaskView::from_name)?, &o)?))
}
fn mask_from_image(a: &mut [Value]) -> Res<Value> {
    let mut o = MaskFromImageO::default();
    if let Value::Obj(m) = at(a, 1) {
        o.threshold = opt(field(m, "threshold"), float)?;
        o.flip_x = Some(flag(field(m, "flipX")));
    }
    Ok(outline_value(&outline::mask_from_image(raw(at(a, 0))?, &o)?, None))
}
fn fill_triangle(a: &mut [Value]) -> Res<Value> {
    let mut m = Outline { width: int(at(a, 1))?, height: int(at(a, 2))?, bits: raw(at(a, 0))?.to_vec() };
    outline::fill_triangle(&mut m, &[number(a, 3)?, number(a, 4)?, number(a, 5)?, number(a, 6)?, number(a, 7)?, number(a, 8)?]);
    a[0] = Value::Bytes(m.bits.into());
    Ok(Value::Undef)
}
fn camera_of(v: &Value) -> Res<Camera> {
    let m = map(v)?;
    let (p, x) = (|k: &str| floats::<3>(field(m, k)), |k: &str| float(field(m, k)));
    Ok(Camera { ortho: flag(field(m, "ortho")), origin: p("origin")?, right: p("right")?, up: p("up")?, fwd: p("fwd")?, scale: x("scale")?, cx: x("cx")?, cy: x("cy")?, near: x("near")?, width: x("width")?, height: x("height")? })
}
fn camera(c: &Camera) -> Value {
    object([
        ("ortho", Value::Bool(c.ortho)),
        ("origin", point(&c.origin)),
        ("right", point(&c.right)),
        ("up", point(&c.up)),
        ("fwd", point(&c.fwd)),
        ("scale", num(c.scale)),
        ("cx", num(c.cx)),
        ("cy", num(c.cy)),
        ("near", num(c.near)),
        ("width", num(c.width)),
        ("height", num(c.height)),
    ])
}
fn custom(v: &Value) -> Res<CustomView> {
    let mut m = crate::js::json::Map::new();
    m.insert("view".to_owned(), v.clone());
    match RenderOptions::from_value(&Value::Obj(m), "options")?.view {
        Some(RenderOptionsView::CustomView(v)) => Ok(v),
        _ => wrong("a camera"),
    }
}
fn extents_of(v: &Value) -> Res<Option<ViewExtentsResult>> {
    opt(v, |v| {
        let m = map(v)?;
        let x = |k: &str| float(field(m, k));
        Ok(ViewExtentsResult { x0: x("x0")?, x1: x("x1")?, y0: x("y0")?, y1: x("y1")? })
    })
}
fn view_extents(a: &mut [Value]) -> Res<Value> {
    let Value::F64s(l) = at(a, 1) else { return wrong("a Float64Array") };
    let e = cameras::view_extents(one(at(a, 0), ViewName::from_name)?, l);
    Ok(or_null(e, |e| object([("x0", num(e.x0)), ("x1", num(e.x1)), ("y0", num(e.y0)), ("y1", num(e.y1))])))
}
fn tri_of(v: &Value) -> Res<ScreenTri> {
    let m = map(v)?;
    Ok(ScreenTri { x: floats(field(m, "x"))?, y: floats(field(m, "y"))?, k: floats(field(m, "k"))?, b: opt(field(m, "b"), floats::<6>)?, persp: flag(field(m, "persp")) })
}
fn tri(t: &ScreenTri) -> Value {
    object([("x", nums(&t.x)), ("y", nums(&t.y)), ("k", nums(&t.k)), ("b", or_undef(t.b.as_ref(), |b| nums(b))), ("persp", Value::Bool(t.persp))])
}
fn clip_project(a: &mut [Value]) -> Res<Value> {
    let planes = each(at(a, 4), |v| Ok(ClipPlane { n: floats(field(map(v)?, "n"))?, d: float(field(map(v)?, "d"))? }))?;
    Ok(all(&raster::clip_project(&camera_of(at(a, 0))?, &vec3(a, 1)?, &vec3(a, 2)?, &vec3(a, 3)?, &planes), tri))
}
fn pixel_owners(a: &mut [Value]) -> Res<Value> {
    let Value::I32s(l) = at(a, 0) else { return wrong("an Int32Array") };
    Ok(all(&pixel_owners::pixel_owners(l, int(at(a, 1))?, int(at(a, 2))?), |x| num(*x)))
}
fn draw_text(a: &mut [Value]) -> Res<Value> {
    let mut img = raw(at(a, 0))?.to_vec();
    let panel = opt(at(a, 8), floats::<3>)?;
    raster::draw_text(&mut img, int(at(a, 1))?, int(at(a, 2))?, number(a, 3)?, number(a, 4)?, &string(a, 5)?, number(a, 6)?, &vec3(a, 7)?, panel.as_ref());
    a[0] = Value::Bytes(img.into());
    Ok(Value::Undef)
}
fn fill_rect(a: &mut [Value]) -> Res<Value> {
    let mut img = raw(at(a, 0))?.to_vec();
    raster::fill_rect(&mut img, int(at(a, 1))?, int(at(a, 2))?, number(a, 3)?, number(a, 4)?, number(a, 5)?, number(a, 6)?, &vec3(a, 7)?);
    a[0] = Value::Bytes(img.into());
    Ok(Value::Undef)
}
fn options(a: &[Value], i: usize) -> Res<RenderOptions> {
    RenderOptions::from_value(at(a, i), "options")
}
fn views(a: &[Value]) -> Res<Vec<ViewName>> {
    Vec::from_value(at(a, 1), "views")
}
fn noted(png: &[u8], notes: &[String]) -> Value {
    object([("png", bytes(png)), ("notes", texts(notes))])
}
fn described(png: &[u8], description: &str) -> Value {
    object([("png", bytes(png)), ("description", text(description))])
}
pub fn lit_face_color(a: &mut [Value]) -> Res<Value> {
    let m = map(at(a, 0))?;
    let c = LitFaceColorC { color: floats(field(m, "colour"))?, glow: float(field(m, "glow"))?, vertex_glow: floats(field(m, "vertexGlow"))? };
    Ok(point(&fc::lit_face_color(&c, number(a, 1)?)))
}
fn axes(r: &Vec3, u: &Vec3, f: &Vec3) -> Value {
    object([("right", point(r)), ("up", point(u)), ("fwd", point(f))])
}

fn size_of(v: &Value) -> Res<FitSize> {
    let m = map(v)?;
    Ok(FitSize { length_ft: float(field(m, "lengthFt"))?, beam_ft: opt(field(m, "beamFt"), float)? })
}
fn score(s: &SilhouetteScoreResult) -> Value {
    object([("iou", num(s.iou)), ("aOnly", num(s.a_only)), ("bOnly", num(s.b_only))])
}
fn view_fit(f: &ViewFit) -> Value {
    object([
        ("view", text(f.view.name())),
        ("image", outline_value(&f.image, None)),
        ("ref", mask(&f.ref_)),
        ("design", mask(&f.design)),
        ("score", score(&f.score)),
        ("flipped", Value::Bool(f.flipped)),
        ("other", or_null(f.other.as_ref(), |o| object([("flipped", Value::Bool(o.flipped)), ("iou", num(o.iou))]))),
        ("fill", num(f.fill)),
    ])
}
fn view_fit_of(v: &Value) -> Res<ViewFit> {
    let m = map(v)?;
    let s = map(field(m, "score"))?;
    let other = |v: &Value| Ok(ViewFitOther { flipped: flag(field(map(v)?, "flipped")), iou: float(field(map(v)?, "iou"))? });
    Ok(ViewFit {
        view: one(field(m, "view"), FitView::from_name)?,
        image: outline_of(field(m, "image"))?,
        ref_: mask_of(field(m, "ref"))?,
        design: mask_of(field(m, "design"))?,
        score: SilhouetteScoreResult { iou: float(field(s, "iou"))?, a_only: float(field(s, "aOnly"))?, b_only: float(field(s, "bOnly"))? },
        flipped: flag(field(m, "flipped")),
        other: opt(field(m, "other"), other)?,
        fill: float(field(m, "fill"))?,
    })
}
pub fn fit_reference(a: &mut [Value]) -> Res<Value> {
    let one_ref = |v: &Value| {
        let m = map(v)?;
        Ok(FitReferenceRef { view: one(field(m, "view"), FitView::from_name)?, png: raw(field(m, "png"))?.to_vec(), ft_per_px: opt(field(m, "ftPerPx"), float)?, origin: opt(field(m, "origin"), floats::<3>)? })
    };
    let m = map(at(a, 2))?;
    let x = |k: &str| opt(field(m, k), float);
    let o = FitReferenceO { length_ft: x("lengthFt")?, beam_ft: x("beamFt")?, height_ft: x("heightFt")?, parts: opt(field(m, "parts"), |v| one(v, FitParts::from_name))?, only: opt(field(m, "only"), |v| each(v, |x| int(x).map(PartId)))?, by_place: flag(field(m, "byPlace")), background: opt(field(m, "background"), floats::<2>)?, contrast: x("contrast")? };
    let r = reference::fit_reference(&design(a, 0)?, &each(at(a, 1), one_ref)?, &o)?;
    let check = |c: &reference::ReferenceViewFitSizeCheck| object([("what", text(c.what.name())), ("scaledFt", num(c.scaled_ft)), ("givenFt", num(c.given_ft)), ("offPercent", num(c.off_percent))]);
    let axis = |a: Axis| text(match a { Axis::X => "x", Axis::Y => "y", Axis::Z => "z" });
    let off = |m: &Mismatch| object([("along", axis(m.along)), ("from", num(m.from)), ("to", num(m.to)), ("off", axis(m.off)), ("byFt", num(m.by_ft)), ("upper", Value::Bool(m.upper))]);
    let view = |f: &ReferenceViewFit| {
        object([
            ("view", text(f.view.name())),
            ("iou", num(f.iou)),
            ("referenceOnly", num(f.reference_only)),
            ("designOnly", num(f.design_only)),
            ("flipped", Value::Bool(f.flipped)),
            ("otherFacingIou", or_null(f.other_facing_iou, num)),
            ("referenceFt", nums(&f.reference_ft)),
            ("designFt", or_null(f.design_ft.as_ref(), |p| nums(p))),
            ("referencePieces", nums(&f.reference_pieces)),
            ("designPieces", num(f.design_pieces)),
            ("sizeCheck", or_null(f.size_check.as_ref(), check)),
            ("warnings", texts(&f.warnings)),
            ("off", all(&f.off, off)),
            ("laid", or_null(f.laid.as_deref(), text)),
            ("overlay", bytes(&f.overlay)),
            ("description", text(&*f.description)),
        ])
    };
    Ok(object([("ftPerPx", num(r.ft_per_px)), ("views", all(&r.views, view)), ("meanIou", num(r.mean_iou)), ("description", text(&*r.description))]))
}
fn window_sight(a: &mut [Value]) -> Res<Value> {
    let rays = opt(at(a, 2), |v| float(field(map(v)?, "rays")))?;
    let r = sight::window_sight(&design(a, 0)?, &vec3(a, 1)?, &sight::SightOptions { rays, ..Default::default() })?;
    let through = |t: &sight::SightThrough| object([("part", id_value(t.part)), ("isWindow", Value::Bool(t.is_window)), ("rays", num(t.rays)), ("clear", num(t.clear)), ("bothWays", num(t.both_ways))]);
    Ok(object([("outside", Value::Bool(r.outside)), ("bothWays", Value::Bool(r.both_ways)), ("through", all(&r.through, through))]))
}
fn view_cone(a: &mut [Value]) -> Res<Value> {
    let aim = opt(at(a, 2), |v| floats::<3>(field(map(v)?, "aim")))?;
    let c = sight::view_cone(&design(a, 0)?, &vec3(a, 1)?, &sight::ViewConeOptions { aim, ..Default::default() })?;
    let four = |l: f64, r: f64, u: f64, d: f64| [("left", num(l)), ("right", num(r)), ("up", num(u)), ("down", num(d))];
    let f = &c.farthest;
    let farthest = object(four(f.left, f.right, f.up, f.down));
    Ok(object([("ahead", Value::Bool(c.ahead)), ("right", num(c.right)), ("up", num(c.up)), ("left", num(c.left)), ("down", num(c.down)), ("farthest", farthest), ("share", num(c.share))]))
}
fn positions(a: &[Value]) -> Res<&[f64]> {
    if let Value::F64s(l) = at(a, 0) { Ok(l) } else { wrong("a Float64Array") }
}
fn source(s: &SlotSource) -> Value {
    let library = |id: u16, plate: bool| object([("kind", text("library")), ("id", num(id)), ("plate", Value::Bool(plate))]);
    match s {
        SlotSource::Image { slot, fallback } => object([("kind", text("image")), ("slot", num(*slot)), ("fallback", library(fallback.id, fallback.plate))]),
        SlotSource::Library(l) => library(l.id, l.plate),
        SlotSource::None => object([("kind", text("none"))]),
    }
}
pub fn face_color(c: &fc::FaceColor) -> Value {
    let from = match &c.source {
        fc::FaceColorSource::SlotSource(s) => source(s),
        fc::FaceColorSource::KindKey { kind, key } => object([("kind", text(kind.name())), ("key", text(&**key))]),
    };
    object([
        ("face", num(c.face)),
        ("source", from),
        ("uv", nums(&c.uv)),
        ("storedUv", nums(&c.stored_uv)),
        ("size", nums(&c.size)),
        ("texel", nums(&c.texel)),
        ("drawn", Value::Bool(c.drawn)),
        ("paint", nums(&c.paint)),
        ("colour", nums(&c.color)),
        ("opacity", num(c.opacity)),
        ("glow", num(c.glow)),
        ("vertexGlow", nums(&c.vertex_glow)),
        ("effect", or_null(c.effect.as_ref(), |e| object([("file", text(&*e.file)), ("intensity", num(e.intensity))]))),
        ("own", or_undef(c.own.as_ref(), |o| object([("key", text(&*o.key)), ("bright", Value::Bool(o.bright))]))),
        ("skip", or_undef(c.skip, |s| text(s.name()))),
    ])
}
fn designer_faces(a: &mut [Value]) -> Res<Value> {
    fc::designer_faces(&design(a, 0)?, id(a, 1)?, &fc::FaceColorOptions::default()).map(designer_faces_value)
}
pub fn designer_faces_value(r: Option<fc::DesignerFaces>) -> Value {
    let yes = |l: &[bool]| all(l, |b| Value::Bool(*b));
    or_null(r, |f| object([("faces", faces(&f.faces)), ("slots", all(&f.slots, |s| num(*s))), ("own", yes(&f.own)), ("lit", yes(&f.lit))]))
}

fn drawn_triangles(a: &[Value]) -> Res<JsMap<PartId, f64>> {
    let d = design(a, 0)?;
    let doors = opt(at(a, 2), |v| read_doors(&d, v))?;
    pictures::drawn_triangles(&d, opt(at(a, 1), state_of)?, doors)
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:cameras.VIEW_NAMES" => |_| Ok(all(cameras::VIEW_NAMES, |v| text(*v))),
        "h:index.render" => |a| Ok(bytes(&pictures::render(&design(a, 0)?, &options(a, 1)?)?)),
        "h:index.renderWithNotes" => |a| { let r = pictures::render_with_notes(&design(a, 0)?, &options(a, 1)?)?; Ok(noted(&r.png, &r.notes)) },
        "h:index.renderWithDescription" => |a| { let r = pictures::render_with_description(&design(a, 0)?, &options(a, 1)?)?; Ok(described(&r.png, &r.description)) },
        "h:index.contactSheet" => |a| Ok(bytes(&pictures::contact_sheet(&design(a, 0)?, &views(a)?, &options(a, 2)?)?)),
        "h:index.contactSheetWithNotes" => |a| { let r = pictures::contact_sheet_with_notes(&design(a, 0)?, &views(a)?, &options(a, 2)?)?; Ok(noted(&r.png, &r.notes)) },
        "h:index.contactSheetWithDescription" => |a| { let r = pictures::contact_sheet_with_description(&design(a, 0)?, &views(a)?, &options(a, 2)?)?; Ok(described(&r.png, &r.description)) },
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:face-colours.designerFaces" => designer_faces,
        "h:face-colours.faceColours" => |a| Ok(or_null(fc::face_colors(&design(a, 0)?, id(a, 1)?, &Default::default())?, |l| all(&l, |c| or_null(c.as_ref(), face_color)))),
        "h:face-colours.litFaceColour" => lit_face_color,
        "h:face-colours.paintOfAttr" => |a| Ok(nums(&fc::paint_of_attr(raw(at(a, 0))?, &ThemeColors::default())?)),
        "h:outline.MAX_MASK_PIXELS" => |_| Ok(num(outline::MAX_MASK_PIXELS)),
        "h:outline.MASK_FT_PER_PX" => |_| Ok(num(outline::MASK_FT_PER_PX)),
        "h:outline.MASK_THRESHOLD" => |_| Ok(num(outline::MASK_THRESHOLD)),
        "h:outline.KEEP_PIECE_DIVISOR" => |_| Ok(num(outline::KEEP_PIECE_DIVISOR as f64)),
        "h:reference.FIT_VIEWS" => |_| Ok(all(reference::FIT_VIEWS, |v| text(*v))),
        "h:reference.OUTLINE_FILL" => |_| Ok(num(reference::OUTLINE_FILL)),
        "h:reference.SMALL_PIECE_SHARE" => |_| Ok(num(reference::SMALL_PIECE_SHARE)),
        "h:reference.FIT_MAX_SIDE_PX" => |_| Ok(num(reference::FIT_MAX_SIDE_PX)),
        "h:reference.FIT_MIN_FT" => |_| Ok(num(reference::FIT_MIN_FT)),
        "h:reference.FIT_MAX_FT" => |_| Ok(num(reference::FIT_MAX_FT)),
        "h:cameras.VIEW_CAPTIONS" => |_| Ok(object(cameras::view_captions::ALL.iter().map(|(k, v)| (*k, text(*v))))),
        "h:cameras.FOV_DEG" => |_| Ok(num(cameras::FOV_DEG)),
        "h:cameras.FIT_MARGIN" => |_| Ok(num(cameras::FIT_MARGIN)),
        "h:labels.MIN_LABEL_SIZE" => |_| Ok(num(labels::MIN_LABEL_SIZE)),
        "h:sight.SEE_THROUGH_MAX" => |_| Ok(num(sight::SEE_THROUGH_MAX)),
        "h:game-draw.SPRITE_WINDOW_FOCAL" => |_| Ok(num(game_draw::sprite_window_focal())),
        "h:outline.designMask" => design_mask,
        "h:outline.maskFromImage" => mask_from_image,
        "h:outline.fillTriangle" => fill_triangle,
        "h:outline.pieceSizes" => |a| Ok(nums(&outline::piece_sizes(&outline_of(at(a, 0))?)?)),
        "h:outline.scaleMask" => |a| Ok(mask(&outline::scale_mask(&outline_of(at(a, 0))?, number(a, 1)?, one(at(a, 2), ScaleMaskAxis::from_name)?, number(a, 3)?)?)),
        "h:outline.silhouetteScore" => |a| {
            let s = outline::silhouette_score(&mask_of(at(a, 0))?, &mask_of(at(a, 1))?)?;
            Ok(object([("iou", num(s.iou)), ("aOnly", num(s.a_only)), ("bOnly", num(s.b_only))]))
        },
        "h:outline.mismatchGrid" => |a| {
            let g = outline::mismatch_grid(&mask_of(at(a, 0))?, &mask_of(at(a, 1))?, opt(at(a, 2), int)?)?;
            Ok(object([("aOnly", all(&g.a_only, |l| nums(l))), ("bOnly", all(&g.b_only, |l| nums(l)))]))
        },
        "h:outline.overlayPng" => |a| Ok(bytes(&outline::overlay_png(&mask_of(at(a, 0))?, &mask_of(at(a, 1))?)?)),
        "h:reference.mirrorMask" => |a| Ok(mask(&reference::mirror_mask(&mask_of(at(a, 0))?))),
        "h:reference.fitResolution" => |a| Ok(num(reference::fit_resolution(&design(a, 0)?, &each(at(a, 1), float)?, one(at(a, 2), FitParts::from_name)?))),
        "h:reference.fitView" => |a| Ok(view_fit(&reference::fit_view(&design(a, 0)?, one(at(a, 1), FitView::from_name)?, &outline_of(at(a, 2))?, &size_of(at(a, 3))?, number(a, 4)?, one(at(a, 5), FitParts::from_name)?)?)),
        "h:reference.fitWarnings" => |a| Ok(texts(&reference::fit_warnings(&view_fit_of(at(a, 0))?)?)),
        "h:reference.fitReference" => fit_reference,
        "h:sight.hit" => |a| Ok(num(sight::hit(positions(a)?, number(a, 1)? as usize, &vec3(a, 2)?, &vec3(a, 3)?))),
        "h:sight.pointsOn" => |a| Ok(all(&sight::points_on(positions(a)?, &each(at(a, 1), int::<usize>)?, int(at(a, 2))?), point)),
        "h:sight.windowSight" => window_sight,
        "h:sight.viewCone" => view_cone,
        "h:cameras.isViewName" => |a| Ok(Value::Bool(cameras::is_view_name(at(a, 0)))),
        "h:cameras.viewBasis" => |a| { let b = cameras::view_basis(one(at(a, 0), ViewName::from_name)?); Ok(axes(&b.right, &b.up, &b.fwd)) },
        "h:cameras.viewExtents" => view_extents,
        "h:cameras.fitScale" => |a| Ok(num(cameras::fit_scale(extents_of(at(a, 0))?.as_ref(), number(a, 1)?))),
        "h:cameras.orthoCamera" => |a| Ok(camera(&cameras::ortho_camera(one(at(a, 0), ViewName::from_name)?, extents_of(at(a, 1))?.as_ref(), number(a, 2)?, number(a, 3)?))),
        "h:cameras.isOrthoView" => |a| Ok(Value::Bool(cameras::is_ortho_view(&custom(at(a, 0))?))),
        "h:cameras.viewFov" => |a| Ok(num(cameras::view_fov(&custom(at(a, 0))?))),
        "h:cameras.customCamera" => |a| Ok(camera(&cameras::custom_camera(&custom(at(a, 0))?, number(a, 1)?)?)),
        "h:cameras.toCamera" => |a| Ok(point(&cameras::to_camera(&camera_of(at(a, 0))?, &vec3(a, 1)?))),
        "h:face-colours.litFactor" => |a| Ok(num(fc::lit_factor(number(a, 0)?, number(a, 1)?, number(a, 2)?))),
        "h:game-draw.polygonOffset" => |a| Ok(num(game_draw::polygon_offset(&tri_of(at(a, 0))?, number(a, 1)?, number(a, 2)?, number(a, 3)?, number(a, 4)?))),
        "h:game-draw.spriteSize" => |a| Ok(num(game_draw::sprite_size(number(a, 0)?, number(a, 1)?))),
        "h:labels.formatNumber" => |a| Ok(text(labels::format_number(number(a, 0)?))),
        "h:labels.fitText" => |a| Ok(or_null(labels::fit_text(&string(a, 0)?, number(a, 1)?, number(a, 2)?), |(s, k)| object([("text", text(s)), ("scale", num(k))]))),
        "h:pixel-owners.pixelOwners" => pixel_owners,
        "h:raster.clipProject" => clip_project,
        "h:raster.depthSlack" => |a| Ok(num(raster::depth_slack(&tri_of(at(a, 0))?))),
        "h:raster.drawText" => draw_text,
        "h:raster.fillRect" => fill_rect,
        "h:index.VIEW_NAMES" => |_| Ok(all(cameras::VIEW_NAMES, |v| text(*v))),
        "h:index.SEE_THROUGH_MAX" => |_| Ok(num(sight::SEE_THROUGH_MAX)),
        "h:index.THEMED_FACES_NOTE" => |_| Ok(text(crate::render::theme::THEMED_FACES_NOTE)),
        "h:index.THEME_NAMES" => |_| Ok(all(crate::render::theme::THEME_NAMES, |v| text(*v))),
        "h:index.windowSight" => window_sight,
        "h:index.viewCone" => view_cone,
        "h:index.encodePng" => |a| Ok(bytes(&crate::geometry::png_encode::encode_png(int(at(a, 0))?, int(at(a, 1))?, raw(at(a, 2))?)?)),
        "h:index.drawnTriangles" => |a| Ok(Value::Map(drawn_triangles(a)?.iter().map(|(k, v)| (id_value(*k), num(*v))).collect())),
    );
    // Exports of 5B-1's files under a second name: the same ops.
    for (name, from) in [("h:index.DEFAULT_THEME", "h:theme.DEFAULT_THEME"), ("h:index.PREVIEW_STATE", "h:scene.PREVIEW_STATE"), ("h:index.qcolorRgb", "h:theme.qcolorRgb"), ("h:game-draw.referenceTexture", "h:sampler.decodeTexture")] {
        ops.add(name, ops.get(from).unwrap_or_else(|| panic!("no op {from}")));
    }
}
