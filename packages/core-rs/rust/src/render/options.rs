// SPDX-License-Identifier: MIT
//! A render's options as a caller gives them (render/index.ts checkOptions, checkReferences and checkEmpire): what each must
//! be, refused in the original's words. What needs the design, or only the numbers, is checked as the picture is drawn
//! (index.rs).

use crate::api::plain;
use crate::companion::text::read_apart;
use crate::companion::types::{DesignState, DoorsAre, GearIs};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::json::{stringify, Map};
use crate::js::map::JsMap;
use crate::model::args::{field, is_int, js_text, read_field, FromValue};
use crate::render::cameras::{CustomView, ViewName};
use crate::render::game_screens::Alert;
use crate::render::hull_states::ShipState;
use crate::render::icon_parts::check_icon_parts;
use crate::render::index::{DoorsGiven, Overlay, RenderClip, RenderOptions, RenderOptionsBackground, RenderOptionsDisplay, RenderOptionsEmpire, RenderOptionsTextures, RenderOptionsView, RenderReference};
use crate::render::own_textures::EmpireOptions;
use crate::vec3::Vec3;
use crate::wire::Value;

fn refused<T>(why: impl Into<String>) -> Result<T, SohError> {
    Err(SohError::new(why))
}

fn shown(v: &Value) -> String {
    stringify(v, None)
}

/// Three numbers, one that isn't finite or no number as NaN, for the check that comes later; None for no list of three.
fn three(v: Option<&Value>) -> Option<Vec3> {
    let Some(Value::List(l)) = v else { return None };
    let number = |x: &Value| if let Value::Num(x) = x { *x } else { f64::NAN };
    (l.len() == 3).then(|| [0, 1, 2].map(|k| number(&l[k])))
}

fn number(v: Option<&Value>) -> f64 {
    if let Some(Value::Num(x)) = v { *x } else { f64::NAN }
}

/// One of an enum's names, or the refusal: "unknown textures 'x' (full, flat)".
fn one_of<T: Copy>(m: &Map, k: &str, all: &[T], name: impl Fn(T) -> &'static str) -> Result<Option<T>, SohError> {
    let Some(v) = field(m, k) else { return Ok(None) };
    if let Some(t) = all.iter().find(|t| matches!(v, Value::Str(s) if s == name(**t))) {
        return Ok(Some(*t));
    }
    refused(format!("unknown {k} '{}' ({})", js_text(Some(v)), all.iter().map(|t| name(*t)).collect::<Vec<_>>().join(", ")))
}

fn yes_or_no(m: &Map, k: &str) -> Result<Option<bool>, SohError> {
    match field(m, k) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(v) => refused(format!("{k} is true or false, not {}", shown(v))),
    }
}

/// A named view, or a camera of the caller's own.
fn read_view(v: &Value) -> Result<RenderOptionsView, SohError> {
    let Value::Obj(m) = v else { return ViewName::from_value(v, "view").map(RenderOptionsView::ViewName) };
    let points = three(field(m, "eye")).zip(three(field(m, "target"))).zip(field(m, "up").map_or(Some(None), |up| three(Some(up)).map(Some)));
    let Some(((eye, target), up)) = points else { return refused("a camera needs finite eye, target and up points") };
    for (k, what) in [("fovDeg", "the vertical field of view in degrees, from 1 to 170"), ("orthoHeight", "the height the picture shows, in feet above 0")] {
        if let Some(x) = field(m, k).filter(|x| !matches!(x, Value::Num(_))) {
            return refused(format!("{k} is {what}, not {}", js_text(Some(x))));
        }
    }
    let of = |k: &str| field(m, k).map(|x| number(Some(x)));
    Ok(RenderOptionsView::CustomView(CustomView { eye, target, up, fov_deg: of("fovDeg"), ortho_height: of("orthoHeight") }))
}

impl FromValue for ViewName {
    fn from_value(v: &Value, _: &str) -> Result<ViewName, SohError> {
        let named = if let Value::Str(s) = v { ViewName::from_name(s) } else { None };
        named.ok_or_else(|| SohError::new(format!("unknown view '{}'", js_text(Some(v)))))
    }
}

impl FromValue for DesignState {
    fn from_value(v: &Value, place: &str) -> Result<DesignState, SohError> {
        plain::check_state(v, place)?;
        let m = plain::object(v, place)?;
        let text = |k: &str| if let Some(Value::Str(s)) = m.get(k) { s.as_str() } else { "" };
        Ok(DesignState {
            doors: match text("doors") {
                "closed" => DoorsAre::Closed,
                "open" => DoorsAre::Open,
                _ => DoorsAre::Stored,
            },
            gear: match text("gear") {
                "retracted" => GearIs::Retracted,
                "extended" => GearIs::Extended,
                _ => GearIs::Stored,
            },
            can_unlock_doors: m.get("canUnlockDoors") == Some(&Value::Bool(true)),
            apart: read_apart(m).map_err(|why| SohError::new(format!("{place}: {why}")))?,
        })
    }
}

fn read_empire(v: &Value) -> Result<RenderOptionsEmpire, SohError> {
    let m = match v {
        Value::Str(s) if s == "single-user" => return Ok(RenderOptionsEmpire::SingleUser),
        Value::Obj(m) => m,
        _ => return refused("empire is 'single-user' or an object: { name, flag, contrail }"),
    };
    let name = match field(m, "name") {
        None => None,
        Some(v @ (Value::Str(_) | Value::Wtf16(_))) => Some(js_text(Some(v))),
        Some(_) => return refused("empire.name is text"),
    };
    let flag = match field(m, "flag") {
        None => None,
        Some(Value::Bytes(b)) => Some(b[..].into()),
        Some(_) => return refused("empire.flag is a PNG's bytes"),
    };
    let contrail = match field(m, "contrail") {
        None => None,
        // A number out of range is refused where the options are checked.
        c => Some(three(c).ok_or_else(|| SohError::new("empire.contrail is [r, g, b], each from 0 to 255"))?),
    };
    Ok(RenderOptionsEmpire::EmpireOptions(EmpireOptions { name, flag, contrail }))
}

/// A JavaScript Map from a Sketch part's id.
fn by_sketch<T>(m: &Map, k: &str, what: &str, read: impl Fn(&Value) -> Option<T>) -> Result<Option<JsMap<u32, T>>, SohError> {
    let entries = match field(m, k) {
        None => return Ok(None),
        Some(Value::Map(l)) => l.iter().map(|(id, x)| Some((is_int(Some(id), 0.0, 65535.0)? as u32, read(x)?))).collect::<Option<JsMap<_, _>>>(),
        Some(_) => None,
    };
    entries.map(Some).ok_or_else(|| SohError::new(format!("{k} is a Map from a Sketch part's id to {what}")))
}

fn read_references(v: &Value) -> Result<Vec<RenderReference>, SohError> {
    let Value::List(l) = v else { return refused("references is a list of { png, origin, u, v, widthFt, opacity }") };
    let read = |(i, r): (usize, &Value)| {
        let at = format!("references[{i}]");
        let Value::Obj(m) = r else { return refused(format!("{at} is {{ png, origin, u, v, widthFt, opacity }}")) };
        let name = match field(m, "name") {
            None => None,
            Some(v @ (Value::Str(_) | Value::Wtf16(_))) => Some(js_text(Some(v))),
            Some(_) => return refused(format!("{at}.name is text")),
        };
        let Some(Value::Bytes(png)) = field(m, "png") else { return refused(format!("{at}.png is a PNG's bytes")) };
        let point = |k: &str| three(field(m, k)).ok_or_else(|| SohError::new(format!("{at}.{k} is [x, y, z]: three finite numbers")));
        Ok(RenderReference { png: png.to_vec(), origin: point("origin")?, u: point("u")?, v: point("v")?, width_ft: number(field(m, "widthFt")), opacity: number(field(m, "opacity")), name })
    };
    l.iter().enumerate().map(read).collect()
}

fn read_clip(v: &Value) -> Option<Vec<RenderClip>> {
    let Value::List(l) = v else { return None };
    let one = |c: &Value| if let Value::Obj(m) = c { Some(RenderClip { normal: three(field(m, "normal"))?, offset: number(field(m, "offset")) }) } else { None };
    l.iter().map(one).collect()
}

fn read_sketches(v: &Value) -> Option<Vec<Vec<Vec3>>> {
    let Value::List(l) = v else { return None };
    let stroke = |s: &Value| if let Value::List(s) = s { s.iter().map(|p| three(Some(p))).collect() } else { None };
    l.iter().map(stroke).collect()
}

fn part_ids(m: &Map, k: &str) -> Result<Option<Vec<PartId>>, SohError> {
    let Some(l) = field(m, k) else { return Ok(None) };
    let ids = if let Value::List(l) = l { l.iter().map(|x| is_int(Some(x), 0.0, 65535.0).map(|x| PartId(x as u16))).collect() } else { None };
    ids.map(Some).ok_or_else(|| SohError::new(format!("{k} is a list of part ids, each a whole number from 0 to 65535")))
}

fn read_overlays(m: &Map) -> Result<Option<Vec<Overlay>>, SohError> {
    let l = match field(m, "overlays") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::List(l)) => l,
        Some(_) => return Err(plain::must_be("overlays", "a list")),
    };
    let one = |v: &Value| {
        let named = if let Value::Str(s) = v { Overlay::from_name(s) } else { None };
        named.ok_or_else(|| SohError::new(format!("unknown overlay '{}' (voids, paths, problems, sketches)", js_text(Some(v)))))
    };
    l.iter().map(one).collect::<Result<_, _>>().map(Some)
}

impl FromValue for RenderOptions {
    fn from_value(v: &Value, place: &str) -> Result<RenderOptions, SohError> {
        use crate::render::{effect_clock::EffectState, lighting::Look};
        let m = plain::object(v, place)?;
        let mut o = RenderOptions { view: field(m, "view").map(read_view).transpose()?, overlays: read_overlays(m)?, ..RenderOptions::default() };
        if let Some(s) = field(m, "sketches") {
            o.sketches = Some(read_sketches(s).ok_or_else(|| SohError::new("sketches is a list of strokes, each a list of points [x, y, z] in feet"))?);
        }
        o.textures = one_of(m, "textures", RenderOptionsTextures::ALL, RenderOptionsTextures::name)?;
        o.look = one_of(m, "look", Look::ALL, Look::name)?;
        o.effects = one_of(m, "effects", EffectState::ALL, EffectState::name)?;
        o.effect_time = match field(m, "effectTime") {
            None => None,
            Some(Value::Num(x)) => Some(*x),
            Some(v) => return refused(format!("effectTime is a number of seconds, 0 or more, not {}", shown(v))),
        };
        o.background = one_of(m, "background", RenderOptionsBackground::ALL, RenderOptionsBackground::name)?;
        o.display = one_of(m, "display", RenderOptionsDisplay::ALL, RenderOptionsDisplay::name)?;
        o.cutaway = yes_or_no(m, "cutaway")?;
        o.labels = yes_or_no(m, "labels")?;
        o.room_light = yes_or_no(m, "roomLight")?;
        o.per_pixel_lighting = yes_or_no(m, "perPixelLighting")?;
        o.outlines = yes_or_no(m, "outlines")?;
        o.empire = field(m, "empire").map(read_empire).transpose()?;
        o.sketch_images = by_sketch(m, "sketchImages", "its image's bytes (a Uint8Array)", |v| if let Value::Bytes(b) = v { Some(b[..].into()) } else { None })?;
        o.sketch_misses = by_sketch(m, "sketchMisses", "why its image wasn't read (text)", |v| matches!(v, Value::Str(_) | Value::Wtf16(_)).then(|| js_text(Some(v))))?;
        o.icon_parts = field(m, "iconParts").map(|v| check_icon_parts(v, "iconParts")).transpose()?;
        o.models = yes_or_no(m, "models")?;
        o.alert = one_of(m, "alert", Alert::ALL, Alert::name)?;
        o.ship_state = one_of(m, "shipState", ShipState::ALL, ShipState::name)?;
        o.damage = match field(m, "damage") {
            None => None,
            Some(Value::Num(x)) => Some(*x),
            Some(v) => return refused(format!("damage is the share of the hull that is lost, from 0 to 1, not {}", shown(v))),
        };
        o.references = field(m, "references").map(read_references).transpose()?;
        if let Some(c) = field(m, "clip") {
            o.clip = Some(read_clip(c).ok_or_else(|| SohError::new("clip is a list of planes, each { normal: [x, y, z] (not all 0), offset } in feet, keeping normal·p ≤ offset"))?);
        }
        o.leave_out = part_ids(m, "leaveOut")?;
        o.color_parts = part_ids(m, "colorParts")?;
        o.only = part_ids(m, "only")?;
        o.mark = part_ids(m, "mark")?;
        if let Some(l) = field(m, "markLines") {
            o.mark_lines = Some(read_sketches(l).ok_or_else(|| SohError::new("markLines is a list of lines, each a list of points [x, y, z] in feet"))?);
        }
        o.ruler = yes_or_no(m, "ruler")?;
        o.size = field(m, "size").map(|v| number(Some(v)));
        o.highlight = read_field(m, "highlight", place)?;
        o.state = read_field(m, "state", place)?;
        o.problems = read_field(m, "problems", place)?;
        o.theme_colors = read_field(m, "themeColors", place)?;
        o.doors = field(m, "doors").map(|v| DoorsGiven::Asked(v.clone()));
        Ok(o)
    }
}
