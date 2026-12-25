// SPDX-License-Identifier: MIT
//! Unit 4D's bindings (see harness.rs): what the api adds round the core.

use super::Bindings;
use super::common::{bounds, design, vec};
use crate::api::plain_companion::{arg, arg_opt, obj, Js};
use super::format::{at, word, Res};
use super::u1c1::out;
use crate::api::live_symmetry as ls;
use crate::api::measure::{measure_design, MeasureFacts};
use crate::api::option_bags::{self as ob, Field, Kind, OneOf};
use crate::api::texture_specs::{self as ts, AtlasMaterial};
use crate::format::view::{num, object, or_null, or_undef, text};
use crate::ops::Ops;
use crate::texture::image::Rgba;
use crate::wire::{SohError, Value};

/// A table's field as the TypeScript core has it.
fn field_value(f: &Field) -> Value {
    let kind = match f.kind {
        Kind::Choice(of) => Value::List(of.iter().map(|c| match c {
            OneOf::Text(s) => text(*s),
            OneOf::Whole(n) => num(*n),
        }).collect()),
        k => text(match k {
            Kind::Number => "number",
            Kind::WholeNumber => "whole",
            Kind::AnyText => "text",
            Kind::Boolean => "boolean",
            Kind::Color => "colour",
            Kind::ColorOrNull => "colourOrNull",
            Kind::Colors => "colours",
            Kind::Rgbs => "rgbs",
            Kind::Numbers => "numbers",
            Kind::Texts => "texts",
            Kind::Font => "font",
            Kind::ScreenFont => "screenFont",
            Kind::Bytes => "bytes",
            Kind::Shadow => "shadow",
            Kind::Point => "point",
            Kind::Pair => "pair",
            Kind::Choice(_) => unreachable!(),
        }),
    };
    object([("kind", kind)].into_iter().chain(f.required.then_some(("required", Value::Bool(true)))).chain([("description", text(f.description))]))
}
fn fields_value(l: &[Field]) -> Value {
    object(l.iter().map(|f| (f.name, field_value(f))))
}
/// The table that argument `i` is: Rust's are its own, and one is told by all that is in it.
fn table(a: &[Value], i: usize) -> Res<&'static [Field]> {
    let all = ob::TEXTURE_OPTION_FIELDS.iter().map(|t| t.1).chain([ob::SCREEN_OPTION_FIELDS, ts::atlas_material_fields(), ts::atlas_mark_fields()]);
    let given = at(a, i);
    all.into_iter().find(|l| fields_value(l) == *given).ok_or_else(|| SohError::arg("not one of the option tables, as Rust has them"))
}
fn color(c: &Rgba) -> Value {
    Value::List(c.rgb.iter().chain(&c.a).map(|x| Value::Num(*x)).collect())
}
fn facts(f: &MeasureFacts) -> Value {
    let part = or_undef(f.part.as_ref(), |p| object([("id", p.id.js()), ("type", text(p.ty)), ("box", or_null(p.bounds.as_ref(), bounds))]));
    let distance = or_undef(f.distance.as_ref(), |x| object([("from", vec(&x.from)), ("to", vec(&x.to)), ("ft", num(x.ft)), ("dx", num(x.d[0])), ("dy", num(x.d[1])), ("dz", num(x.d[2]))]));
    let angle = or_undef(f.angle.as_ref(), |x| object([("corner", vec(&x.corner)), ("deg", num(x.deg))]));
    let stands = or_undef(f.at.as_ref(), |x| {
        let v = x.void.as_ref();
        object([("point", vec(&x.point)), ("void", or_null(v, |v| v.id.js())), ("aboveFloorFt", or_null(v, |v| num(v.above_floor_ft))), ("ceilingFt", or_null(v, |v| num(v.ceiling_ft)))])
    });
    let whole = or_undef(f.bounds.as_ref(), |x| object([("hull", or_null(x.hull.as_ref(), bounds)), ("model", or_null(x.model.as_ref(), bounds))]));
    object([("part", part), ("distance", distance), ("angle", angle), ("at", stands), ("bounds", whole)])
}
fn checked(r: Result<(), SohError>) -> Res<Value> {
    r.map(|()| Value::Undef)
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:live-symmetry.LIVE_SYMMETRY_OPS" => |_| Ok(Value::List(ls::LIVE_SYMMETRY_OPS.map(text).to_vec())),
        "h:live-symmetry.liveSymmetryEdits" => |a| out(ls::live_symmetry_edits(arg(a, 0)?, &arg(a, 1)?)?),
        "h:live-symmetry.liveSymmetrySkipped" => |a| out(ls::live_symmetry_skipped(&arg::<Vec<Value>>(a, 0)?, &arg(a, 1)?)),
        "h:measure.measureDesign" => |a| Ok(facts(&measure_design(&design(a, 0)?, at(a, 1))?)),
        "h:texture-specs.ATLAS_DEFAULTS" => |_| Ok(ts::atlas_defaults()),
        "h:texture-specs.PLANNER_DEFAULTS" => |_| Ok(ts::planner_defaults()),
        "h:texture-specs.ATLAS_MATERIAL_SCHEMA" => |_| Ok(ts::atlas_material_schema()),
        "h:texture-specs.ATLAS_MARK_SCHEMA" => |_| Ok(ts::atlas_mark_schema()),
        "h:texture-specs.TEXTURE_REQUEST_SCHEMA" => |_| Ok(ts::texture_request_schema()),
        "h:texture-specs.atlasMaterial" => |a| {
            Ok(match ts::atlas_material(at(a, 0), arg_opt::<String>(a, 1)?.as_deref())? {
                AtlasMaterial::Color(c) => color(&c),
                AtlasMaterial::Pattern(o) => {
                    object([("pattern", text("hullPlating")), ("panelFt", or_undef(o.panel_ft, num)), ("seed", or_undef(o.seed, num)), ("tone", or_undef(o.tone.as_ref(), color))])
                }
                AtlasMaterial::Image { image, tile_ft, tint } => object([("image", Value::Bytes(image)), ("tileFt", num(tile_ft)), ("tint", or_undef(tint.as_ref(), color))]),
            })
        },
        "h:texture-specs.atlasMark" => |a| {
            let m = ts::atlas_mark(at(a, 0), arg_opt::<String>(a, 1)?.as_deref())?;
            Ok(object([
                ("image", Value::Bytes(m.image)), ("at", vec(&m.at)), ("up", vec(&m.up)), ("normal", vec(&m.normal)), ("sizeFt", m.size_ft.js()), ("depthFt", or_undef(m.depth_ft, num)),
            ]))
        },
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:option-bags.FONT_NAMES" => |_| Ok(Value::List(ob::FONT_NAMES.map(text).to_vec())),
        "h:option-bags.TEXTURE_OPTION_FIELDS" => |_| Ok(object(ob::TEXTURE_OPTION_FIELDS.iter().map(|(k, f)| (*k, fields_value(f))))),
        "h:option-bags.SCREEN_OPTION_FIELDS" => |_| Ok(fields_value(ob::SCREEN_OPTION_FIELDS)),
        "h:option-bags.checkBag" => |a| checked(ob::check_bag(word(at(a, 0))?, word(at(a, 1))?, table(a, 2)?, obj(at(a, 3))?)),
        "h:option-bags.checkFields" => |a| checked(ob::check_fields(word(at(a, 0))?, word(at(a, 1))?, table(a, 2)?, obj(at(a, 3))?)),
        "h:option-bags.bagSchema" => |a| Ok(ob::bag_schema(table(a, 0)?, word(at(a, 1))?)),
        "h:texture-specs.ATLAS_MATERIAL_FIELDS" => |_| Ok(fields_value(ts::atlas_material_fields())),
        "h:texture-specs.ATLAS_MARK_FIELDS" => |_| Ok(fields_value(ts::atlas_mark_fields())),
    );
}
