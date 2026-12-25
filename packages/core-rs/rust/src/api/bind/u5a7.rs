// SPDX-License-Identifier: MIT
//! Unit 5A-7's bindings (see harness.rs): the texture list's edits, the finish, projections by hand, unwrap and render-uv.
//!
//! An edit has no `h:` op: `harness.surfaceEdit` runs one on a design with its companion. Beside it are here:
//! - `harness.unwrapChain`: `[design, companion, [{ op, args }, ..]]`, edits one after another on one document, so that what
//!   an edit keeps beside a design (a face's mapping hint, which no file holds) is there for the next. Each edit's outcome
//!   is given: the design, what changed, the name in the history, the companion's text and pixels; or its refusal, after
//!   which the next edit runs on the document as it was.
//! - `harness.renderUV` and `harness.uvLayoutImage`: the two pictures, pixel for pixel.

use super::Bindings;
use super::common::{design, face, faces, maybe, named, option, point};
use super::format::{at, each, field, flag, float, floats, int, list, map, mesh, opt, raw, word, wrong, Res};
use crate::api::plain_out::{arg, plain, plain_names, Plain};
use super::common::event;
use super::surface::{companion, entry_value, pixels_value};
use super::num as number;
use super::u5a4::laid_out;
use crate::companion::surface_uv::{self, DetailOfS, OwnsTexelsS};
use crate::companion::text::write_companion;
use crate::companion::{FaceDetail, FaceOwn, MeshRef, Text, UvLayer};
use crate::format::parts::{PartId, StateId};
use crate::format::view::{num, nums, object, or_undef, text, whole_design};
use crate::given::{FacesOrAll, MeshFace, StateOrAll};
use crate::js::json::string_value;
use crate::model::args::FromValue;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Budget, Command, Cx, Edit};
use crate::model::op_table::Side;
use crate::ops::Ops;
use crate::texture::auto_density::DensityRole;
use crate::texture::face_figures::{density_target, face_figures, face_textures, FaceFigures, FaceFiguresAgainst, FaceTexture};
use crate::texture::finish::{self, faces_where, FacesWhere};
use crate::texture::pack_islands::FIT_PINNED_MIN;
use crate::texture::project_hand::{grid_of, hand_frame};
use crate::texture::render_uv::{self as ru, BackgroundSlotO, RenderUVO, RenderUVOFrame, UvLayoutImageO};
use crate::texture::strip_uv::{strip_layout, StripUVOpts};
use crate::texture::surface_state::FaceAt;
use crate::texture::textures::facing_by_mesh;
use crate::texture::uv::UvSelection;
use crate::vec3::Vec2;
use crate::wire::Value;

plain_names!(FaceFiguresAgainst);
plain! {
    FaceFigures { part, state[?], face, px_per_ft, stretch, max_stretch, target, against }
}

// ------------------------------------------------------------------ arguments

fn selection(a: &[Value], i: usize) -> Res<Vec<UvSelection>> {
    Vec::from_value(at(a, i), "faces")
}
fn layer(v: &Value) -> Res<UvLayer> {
    match word(v)? {
        "base" => Ok(UvLayer::Base),
        "effect" => Ok(UvLayer::Effect),
        _ => wrong("a layer"),
    }
}
/// Faces with the places they are at: `{ part, state?, face, f }` each.
fn faces_at(v: &Value) -> Res<Vec<FaceAt>> {
    let all = list(v)?;
    let m = mesh(&Value::List(each(v, |x| Ok(field(map(x)?, "f").clone()))?))?;
    let one = |(i, x): (usize, &Value)| {
        let x = map(x)?;
        Ok(FaceAt { part: int(field(x, "part")).map(PartId)?, state: opt(field(x, "state"), int)?.map(StateId), face: int(field(x, "face"))?, f: MeshFace { mesh: m.clone(), face: i as u32 } })
    };
    all.iter().enumerate().map(one).collect()
}
/// A mark on a face: its mesh and its corners' places.
fn mark(v: &Value) -> Res<FaceOwn> {
    let m = map(v)?;
    Ok(FaceOwn { on_mesh: MeshRef { part: int(field(m, "part")).map(PartId)?, state: opt(field(m, "state"), int)?.map(StateId) }, at: each(field(m, "at"), point)? })
}
fn detail(v: &Value) -> Res<FaceDetail> {
    Ok(FaceDetail { face: mark(v)?, high: word(field(map(v)?, "weight"))? == "high" })
}

// ------------------------------------------------------------------ results

fn name(t: &Text) -> Value {
    string_value(&t.to_units())
}
fn uvs(l: &[Vec<Vec2>]) -> Value {
    Value::List(l.iter().map(|f| Value::List(f.iter().map(|p| nums(p)).collect())).collect())
}
fn color(c: &[u8; 4]) -> Value {
    nums(&c.map(f64::from))
}
fn face_texture(t: &FaceTexture) -> Value {
    object([("id", name(&t.id)), ("name", name(&t.name)), ("picture", t.picture.out()), ("size", nums(&t.size)), ("held", t.held.out()), ("authored", t.authored.out()), ("faces", t.faces.out()), ("area", t.area.out())])
}
pub fn selected(s: &UvSelection) -> Value {
    let faces = match &s.faces {
        FacesOrAll::All => text("all"),
        FacesOrAll::These(l) => l.out(),
    };
    let state = or_undef(s.state.as_ref(), |s| match s {
        StateOrAll::All => text("all"),
        StateOrAll::One(id) => id.out(),
    });
    object([("part", s.part.out()), ("state", state), ("faces", faces), ("include", or_undef(s.include, |i| text(i.name())))])
}

// ------------------------------------------------------------------ edits in a row

fn chain(a: &[Value]) -> Res<Value> {
    let mut doc = DesignDocument::new(design(a, 0)?, Some(companion(a, 1)?))?;
    let mut run = |given: &Value| -> Res<Value> {
        let e = Edit::read(given.clone(), Side::Design, &mut Budget::default())?;
        let told = doc.apply(&Command::one(e), Who::USER, &mut Cx::default())?.event;
        let c = doc.companion();
        let unsaved = c.surface.as_ref().map_or(Ok(Value::Undef), |s| map(&entry_value(s)).map(|m| field(m, "unsaved").clone()))?;
        Ok(object([
            ("design", whole_design(doc.design())?),
            ("change", event(&told)),
            ("label", or_undef(doc.undo_label(), |l| text(&**l))),
            ("companionText", write_companion(c)?.out()),
            ("pixels", c.surface.as_ref().and_then(|s| s.pixels.as_ref()).map_or(Value::Undef, |p| pixels_value(p))),
            ("unsaved", unsaved),
        ]))
    };
    let one = |given: &Value| match run(given) {
        // Only the core's own refusals: an edit not ported, or an argument no edit takes, fails the call.
        Err(e) if e.kind == "SohError" => Ok(object([("refusal", text(e.message))])),
        done => done,
    };
    each(at(a, 2), one).map(Value::List)
}

// ------------------------------------------------------------------ pictures

fn render(a: &[Value]) -> Res<Value> {
    let frame = |v: &Value| {
        let m = map(v)?;
        Ok(RenderUVOFrame { w: float(field(m, "w"))?, h: float(field(m, "h"))?, px: raw(field(m, "px"))?.to_vec() })
    };
    let o = RenderUVO { layer: option(a, 3, "layer", layer)?, checker: option(a, 3, "checker", flag)?, size: option(a, 3, "size", float)?, sources: None, frame: option(a, 3, "frame", frame)?.map(Some) };
    Ok(ru::render_uv(&design(a, 0)?, &companion(a, 1)?, &selection(a, 2)?, &o)?.out())
}
fn layout(a: &[Value]) -> Res<Value> {
    let o = UvLayoutImageO { lines: option(a, 3, "lines", flag)?, picture: option(a, 3, "picture", flag)? };
    Ok(ru::uv_layout_image(&design(a, 0)?, &companion(a, 1)?, word(at(a, 2))?, &o)?.out())
}

// ------------------------------------------------------------------ functions

fn strip(a: &[Value]) -> Res<Value> {
    let (m, s) = (faces(a, 0)?, map(at(a, 1))?);
    let all: Vec<u32> = (0..m.faces()).collect();
    let o = StripUVOpts { flip: option(a, 2, "flip", flag)?.unwrap_or(false), along: option(a, 2, "along", point)? };
    Ok(uvs(&strip_layout(&m, &all, &floats(field(s, "v"))?, float(field(s, "repeatFt"))?, &o)))
}
fn frame(a: &[Value]) -> Res<Value> {
    let [x, y, z] = hand_frame(&point(at(a, 0))?, maybe(a, 1, point)?.as_ref(), word(at(a, 2))?)?;
    Ok(object([("X", nums(&x)), ("Y", nums(&y)), ("Z", nums(&z))]))
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:finish.facesWhere" => |a| Ok(Value::List(faces_where(&design(a, 0)?, &companion(a, 1)?, &FacesWhere::from_value(at(a, 2), "by")?)?.iter().map(selected).collect())),
        "h:face-figures.faceFigures" => |a| Ok(face_figures(&design(a, 0)?, &companion(a, 1)?, &selection(a, 2)?, maybe(a, 3, layer)?.unwrap_or(UvLayer::Base))?.out()),
        "h:face-figures.faceTextures" => |a| Ok(Value::List(face_textures(&design(a, 0)?, &companion(a, 1)?, &selection(a, 2)?)?.iter().map(face_texture).collect())),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:face-figures.densityTarget" => |a| Ok(num(density_target(named(at(a, 0), DensityRole::from_name)?))),
        "harness.unwrapChain" => |a| chain(a),
        "harness.renderUV" => |a| render(a),
        "harness.uvLayoutImage" => |a| layout(a),

        "h:textures.facingByMesh" => |a| { let picked = faces_at(at(a, 0))?; Ok(laid_out(picked.iter().map(|x| (&*x.f.mesh, x.f.face)), &facing_by_mesh(&picked, number(a, 1)?)?)) },
        "h:finish.CORNER_AT_FT" => |_| Ok(num(finish::CORNER_AT_FT)),
        "h:finish.DIM_OWN_GLOW" => |_| Ok(num(finish::DIM_OWN_GLOW)),
        "h:project-hand.gridOf" => |a| Ok(nums(&grid_of(&point(at(a, 0))?, &point(at(a, 1))?, &point(at(a, 2))?, &point(at(a, 3))?))),
        "h:project-hand.handFrame" => |a| frame(a),
        "h:paint-unwrap.DETAIL_WEIGHT" => |_| Ok(object(surface_uv::detail_weight::ALL.iter().map(|(k, w)| (*k, num(*w))))),
        "h:paint-unwrap.detailOf" => |a| {
            let f = face(a, 3)?;
            let s = DetailOfS { detail: option(a, 0, "detail", |v| each(v, detail))? };
            Ok(num(surface_uv::detail_of(&s, arg(a, 1)?, arg(a, 2)?, (&f, 0))))
        },
        "h:paint-unwrap.ownsTexels" => |a| {
            let f = face(a, 3)?;
            let s = OwnsTexelsS { own_texels: option(a, 0, "ownTexels", |v| each(v, mark))? };
            Ok(Value::Bool(surface_uv::owns_texels(&s, arg(a, 1)?, arg(a, 2)?, (&f, 0))))
        },
        "h:unwrap.FIT_PINNED_MIN" => |_| Ok(num(FIT_PINNED_MIN)),
        "h:render-uv.UV_ISLAND_EDGE" => |_| Ok(color(&ru::UV_ISLAND_EDGE)),
        "h:render-uv.UV_FACE_EDGE" => |_| Ok(color(&ru::UV_FACE_EDGE)),
        "h:render-uv.UV_PIN" => |_| Ok(color(&ru::UV_PIN)),
        "h:render-uv.UV_CHECKER" => |_| Ok(Value::List(ru::UV_CHECKER.iter().map(color).collect())),
        "h:render-uv.pickedSlots" => |a| Ok(ru::picked_slots(&design(a, 0)?, &selection(a, 1)?, maybe(a, 2, layer)?)?.out()),
        "h:render-uv.backgroundSlot" => |a| {
            let o = BackgroundSlotO { layer: option(a, 2, "layer", layer)?, checker: option(a, 2, "checker", flag)? };
            Ok(ru::background_slot(&design(a, 0)?, &selection(a, 1)?, &o)?.out())
        },
        "h:render-uv.firstEffect" => |a| Ok(ru::first_effect(&design(a, 0)?, &selection(a, 1)?)?.out()),
        "h:strip-uv.stripLayout" => |a| strip(a),
    );
}
