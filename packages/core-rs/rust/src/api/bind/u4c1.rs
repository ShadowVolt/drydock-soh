// SPDX-License-Identifier: MIT
//! Unit 4C-1's bindings (see harness.rs): the shape builders, cleaning, new parts and their reference, the texture
//! library and the image limits. Its edits run through `harness.edit` too, which gives an edit's whole outcome
//! without a document.
//!
//! The builders a caller names in `{ shape, args }` are bound through `builder_faces`, which reads the plain arguments
//! as given (null is not "left out") and puts no name before a refusal, as the original's builders alone.

use super::Bindings;
use super::common::{design, faces, maybe, mesh, mesh_value, part_value, yes};
use crate::api::plain_companion::{absent, arg, arg_opt, get, obj, Js};
use super::format::{at, props_of, word, Res};
use super::u1c1::out;
use crate::build::clean::clean_faces;
use crate::build::new_part::{new_part, quad_axes, void_faces, NewPartOptions, OperatorOptions, PartGeometry};
use crate::build::scale::scaled_allocations;
use crate::build::shape_args::builder_faces;
use crate::build::shapes as sh;
use crate::companion::Axis;
use crate::format::view::{bytes, num, nums, object, or_null, or_undef, text};
use crate::given::TypeOrName;
use crate::js::json::Map;
use crate::js::map::JsMap;
use crate::knowledge::eye_height::DEFAULT_EYE_FT;
use crate::knowledge::fresh_part::{self as fp, TurretPoints};
use crate::knowledge::images::IMAGE_LIMITS;
use crate::knowledge::parts::{part_reference, part_references, PartReference};
use crate::knowledge::textures as tx;
use crate::mesh::Mesh;
use crate::model::args::FromValue;
use crate::model::settings::SettingValue;
use crate::ops::Ops;
use crate::vec3::Vec3;
use crate::wire::{SohError, Value};
use std::sync::Arc;

/// The library textures the original lists apart from the newer client's (LIBRARY_TEXTURE_NAMES).
const NAMED_APART: usize = 122;

fn made(m: Result<Arc<Mesh>, SohError>) -> Res<Value> {
    m.map(|m| mesh_value(&m))
}
fn shape(name: &str, a: &[Value]) -> Res<Value> {
    made(builder_faces(name, a))
}
/// A field that may be left out.
fn some<T: Js>(m: &Map, k: &str) -> Res<Option<T>> {
    let v = get(m, k);
    if absent(v) { Ok(None) } else { T::of(v).map(Some) }
}
fn point_or_zero(a: &[Value], i: usize) -> Res<Vec3> {
    Ok(arg_opt(a, i)?.unwrap_or([0.0; 3]))
}
fn texts(l: &[String]) -> Value {
    Value::List(l.iter().map(text).collect())
}
/// An object whose keys aren't known here.
fn by_name(l: impl IntoIterator<Item = (String, Value)>) -> Value {
    let mut m = Map::new();
    for (k, v) in l {
        m.insert(k, v);
    }
    Value::Obj(m)
}

fn turret(a: &[Value]) -> Res<TurretPoints> {
    if absent(at(a, 0)) {
        return Ok(TurretPoints::default());
    }
    let m = obj(at(a, 0))?;
    let (p, x) = (|k: &str| Vec3::of(get(m, k)), |k: &str| f64::of(get(m, k)));
    Ok(TurretPoints {
        base_axis: p("baseAxis")?,
        base_pivot: p("basePivot")?,
        base_pivot_max: x("basePivotMax")?,
        base_pivot_min: x("basePivotMin")?,
        gun_axis: p("gunAxis")?,
        gun_emit_loc: p("gunEmitLoc")?,
        gun_emit_vec: p("gunEmitVec")?,
        gunner_location: p("gunnerLocation")?,
        gun_pivot: p("gunPivot")?,
        gun_pivot_max: x("gunPivotMax")?,
        gun_pivot_min: x("gunPivotMin")?,
    })
}
/// A part type as the caller gave it: the api's reader refuses some before the core has them.
fn type_or_name(v: &Value) -> Res<TypeOrName> {
    Ok(match v {
        Value::Num(x) => TypeOrName::Type(*x),
        v => TypeOrName::Name(word(v)?.to_owned()),
    })
}
fn geometry(v: &Value) -> Res<PartGeometry> {
    let m = obj(v)?;
    let p = |k: &str| Vec3::of(get(m, k));
    Ok(if !absent(get(m, "faces")) {
        PartGeometry::Faces { faces: mesh(get(m, "faces"))? }
    } else if !absent(get(m, "at")) {
        PartGeometry::AtFacing { at: p("at")?, facing: p("facing")?, size: some(m, "size")?, up: some(m, "up")? }
    } else {
        PartGeometry::FromTo { from: p("from")?, to: p("to")?, facing: some(m, "facing")? }
    })
}
fn part_options(v: &Value) -> Res<NewPartOptions> {
    let m = obj(v)?;
    let operator = get(m, "operator");
    let operator = if absent(operator) {
        None
    } else {
        let o = obj(operator)?;
        Some(OperatorOptions { distance: some(o, "distance")?, height: some(o, "height")?, at: some(o, "at")?, facing: some(o, "facing")? })
    };
    Ok(NewPartOptions { group: some(m, "group")?, operator })
}

fn reference(r: &PartReference) -> Value {
    let states = or_undef(r.states.as_ref(), |l| Value::List(l.iter().map(|s| object([("id", s.id.js()), ("name", text(&s.name))])).collect()));
    let settings = r.settings.iter().map(|s| {
        object([("name", text(&s.name)), ("kind", text(&s.kind)), ("choices", or_undef(s.choices.as_ref(), |l| texts(l))), ("default", s.default.clone()), ("meaning", text(&s.meaning))])
    });
    object([
        ("type", num(r.ty)),
        ("name", text(&r.name)),
        ("title", text(&r.title)),
        ("family", text(r.family.name())),
        ("purpose", text(&r.purpose)),
        ("requires", texts(&r.requires)),
        ("placement", text(r.placement.name())),
        ("states", states),
        ("settings", Value::List(settings.collect())),
        ("source", text(&r.source)),
    ])
}
fn library(t: &tx::LibraryTexture) -> Value {
    object([
        ("id", t.id.js()),
        ("name", text(&t.name)),
        ("label", text(&t.label)),
        ("file", text(&t.file)),
        ("size", nums(&t.size)),
        ("role", text(&t.role)),
        ("tiles", t.tiles.js()),
        ("rotatable", t.rotatable.js()),
        ("clientOnly", or_undef(t.client_only, |b| b.js())),
    ])
}
fn look(l: &tx::Look) -> Value {
    object([
        ("opacity", or_undef(l.opacity, num)),
        ("surfaceEffect", or_undef(l.surface_effect, num)),
        ("selfIllumination", or_undef(l.self_illumination, num)),
        ("effectUV", or_undef(l.effect_uv, |x| text(x.name()))),
        ("surfaceUV", or_undef(l.surface_uv, |x| text(x.name()))),
        ("paintAlpha", or_undef(l.paint_alpha, num)),
    ])
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:shapes.DEFAULT_SEGMENTS" => |_| out(sh::DEFAULT_SEGMENTS),
        "h:shapes.MIN_SEGMENTS" => |_| out(sh::MIN_SEGMENTS),
        "h:shapes.DEFAULT_RINGS" => |_| out(sh::DEFAULT_RINGS),
        "h:shapes.MIN_RINGS" => |_| out(sh::MIN_RINGS),
        "h:shapes.MAX_SEGMENTS" => |_| out(sh::MAX_SEGMENTS),
        "h:shapes.MAX_RINGS" => |_| out(sh::MAX_RINGS),
        "h:shapes.MAX_SIDES" => |_| out(sh::MAX_SIDES),
        "h:shapes.MAX_REVOLVE_POINTS" => |_| out(sh::MAX_REVOLVE_POINTS),
        "h:shapes.MAX_PROFILE_POINTS" => |_| out(sh::MAX_PROFILE_POINTS),
        "h:shapes.MAX_LOFT_POINTS" => |_| out(sh::MAX_LOFT_POINTS),
        "h:shapes.MAX_ARRAY_COUNT" => |_| out(sh::MAX_ARRAY_COUNT),
        "h:shapes.box" => |a| shape("box", a),
        "h:shapes.wedge" => |a| shape("wedge", a),
        "h:shapes.cylinder" => |a| shape("cylinder", a),
        "h:shapes.cone" => |a| shape("cone", a),
        "h:shapes.sphere" => |a| shape("sphere", a),
        "h:shapes.capsule" => |a| shape("capsule", a),
        "h:shapes.torus" => |a| shape("torus", a),
        "h:shapes.extrude" => |a| shape("extrude", a),
        "h:shapes.loft" => |a| shape("loft", a),
        "h:shapes.revolve" => |a| shape("revolve", a),
        "h:shapes.mesh" => |a| shape("mesh", a),
        "h:shapes.mirror" => |a| made(sh::mirror(&faces(a, 0)?, &arg::<Axis>(a, 1)?, arg_opt(a, 2)?)),
        "h:shapes.reverseFacing" => |a| Ok(mesh_value(&sh::reverse_facing(&faces(a, 0)?))),
        "h:shapes.array" => |a| made(sh::array(&faces(a, 0)?, arg(a, 1)?, &arg(a, 2)?)),
        "h:parts.PART_REFERENCE" => |_| Ok(by_name(part_references().iter().map(|(t, r)| (t.to_string(), reference(r))))),
        "h:parts.partReference" => |a| Ok(reference(&part_reference(&type_or_name(at(a, 0))?)?)),
        "h:textures.TEXTURE_LIBRARY" => |_| Ok(Value::List(tx::texture_library().iter().map(library).collect())),
        "h:textures.TEXTURE_TECHNIQUES" => |_| {
            Ok(Value::List(tx::texture_techniques().iter().map(|t| object([("name", text(&t.name)), ("seenIn", texts(&t.seen_in)), ("how", text(&t.how))])).collect()))
        },
        "h:textures.LOOKS" => |_| Ok(by_name(tx::looks().iter().map(|(k, l)| (k.name().to_owned(), look(l))))),
        "h:eye-height.DEFAULT_EYE_FT" => |_| out(DEFAULT_EYE_FT),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:shapes.MIN_EDGE_FT" => |_| out(sh::MIN_EDGE_FT),
        "h:shapes.isGoodQuad" => |a| yes(sh::is_good_quad(&arg::<[Vec3; 4]>(a, 0)?, &arg(a, 1)?)),
        "h:shapes.facesFromPolygons" => |a| made(sh::faces_from_polygons(&arg::<Vec<Vec<Vec3>>>(a, 0)?, maybe(a, 1, word)?)),
        "h:shapes.cross2" => |a| out(sh::cross2(&arg(a, 0)?, &arg(a, 1)?, &arg(a, 2)?)),
        "h:shapes.signedArea" => |a| out(sh::signed_area(&arg::<Vec<_>>(a, 0)?)),
        "h:shapes.checkProfile" => |a| out(sh::check_profile(word(at(a, 0))?, &arg::<Vec<_>>(a, 1)?)?),
        "h:shapes.triangulateProfile" => |a| {
            let r = sh::triangulate_profile(word(at(a, 0))?, &arg::<Vec<_>>(a, 1)?)?;
            Ok(object([("profile", r.profile.js()), ("tris", r.tris.js())]))
        },
        "h:shapes.copyFacesExact" => |a| Ok(mesh_value(&sh::copy_faces_exact(&faces(a, 0)?))),

        "h:clean.cleanFaces" => |a| {
            let c = clean_faces(&faces(a, 0)?);
            Ok(object([
                ("faces", mesh_value(&c.faces)), ("dropped", num(c.dropped)), ("splitQuads", num(c.split_quads)), ("flippedNormals", num(c.flipped_normals)), ("zeroNormals", num(c.zero_normals)),
            ]))
        },

        "h:new-part.quadAxes" => |a| {
            let r = quad_axes(arg(a, 0)?, &arg(a, 1)?, arg_opt(a, 2)?.as_ref(), word(at(a, 3))?)?;
            Ok(object([("up", nums(&r.up)), ("right", nums(&r.right))]))
        },
        "h:new-part.voidFaces" => |a| made(void_faces(&faces(a, 0)?)),
        "h:new-part.newPart" => |a| {
            let settings = maybe(a, 3, |v| JsMap::<String, SettingValue>::from_value(v, "settings"))?;
            let opts = maybe(a, 4, part_options)?.unwrap_or_default();
            part_value(&new_part(&design(a, 0)?, &type_or_name(at(a, 1))?, &geometry(at(a, 2))?, settings.as_ref(), &opts)?)
        },

        "h:scale.scaledAllocations" => |a| Ok(Value::Obj(scaled_allocations(&props_of(at(a, 0))?, arg(a, 1)?))),

        "h:fresh-part.LIGHT_COLORS" => |_| {
            let c = &fp::LIGHT_COLORS;
            Ok(object([("sodiumVapor", c.sodium_vapor.js()), ("carbonArc", c.carbon_arc.js()), ("xenonStrobe", c.xenon_strobe.js()), ("red", c.red.js())]))
        },
        "h:fresh-part.LIGHT_BULB_FADE" => |_| {
            let f = fp::light_bulb_fade();
            Ok(object([("linear", num(f.linear)), ("square", num(f.square))]))
        },
        "h:fresh-part.turretFields" => |a| Ok(bytes(&fp::turret_fields(&turret(a)?))),
        "h:fresh-part.pathBody" => |a| Ok(bytes(&fp::path_body(arg(a, 0)?, &point_or_zero(a, 1)?, &point_or_zero(a, 2)?, &point_or_zero(a, 3)?))),
        "h:fresh-part.fenceBody" => |a| Ok(bytes(&fp::fence_body(&point_or_zero(a, 0)?, &point_or_zero(a, 1)?))),
        "h:fresh-part.freshPart" => |a| part_value(&fp::fresh_part(arg(a, 0)?, arg_opt(a, 1)?)?),

        "h:textures.LIBRARY_TEXTURE_NAMES" => |_| Ok(Value::List(tx::texture_library().iter().take(NAMED_APART).map(|t| text(&t.name)).collect())),
        "h:textures.libraryTextureName" => |a| out(tx::library_texture_name(arg(a, 0)?)),
        "h:textures.libraryTextureId" => |a| Ok(or_null(tx::library_texture_id(word(at(a, 0))?), num)),
        "h:textures.EFFECT_CAPACITOR" => |_| out(tx::EFFECT_CAPACITOR),
        "h:textures.SURFACE_EFFECT_COUNT" => |_| out(tx::SURFACE_EFFECT_COUNT),
        "h:textures.SIGN_BACKING_GAP_FT" => |_| out(tx::SIGN_BACKING_GAP_FT),

        "h:images.IMAGE_LIMITS" => |_| Ok(Value::List(IMAGE_LIMITS.iter().map(|l| object([("where", text(l.where_)), ("limit", text(l.limit)), ("source", text(l.source))])).collect())),
    );
}
