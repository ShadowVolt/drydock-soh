// SPDX-License-Identifier: MIT
//! bakeAtlas's material and markings and planPalette's texture request as plain fields, for a caller that only sees JSON (the
//! tools; api/texture-specs.ts). The material and the marking are one table each, option_bags.rs's way: the table gives the
//! check and the JSON schema. The request's schema is held to the planner's own list of names (texture/planner.rs
//! REQUEST_NAMES), and the planner does the checking. The defaults the descriptions quote are the constants the bake and the
//! planner use, and are given as data too. Ranges stay the bake's and the planner's own checks.

use super::option_bags::{bag_schema, check_fields, may, need, Field, Kind::*, OneOf::Text};
use crate::format::errors::SohError;
use crate::format::header::{IMAGE_WRITE_LIMIT_PX, LIBRARY_TEXTURE_COUNT};
use crate::format::view::{num, object, text};
use crate::js::json::Map;
use crate::js::jsnum::to_js_string;
use crate::model::names::by_fields;
use crate::texture::atlas::{HullPlatingMaterialOpts, ATLAS_IMAGE_PX, ATLAS_MARGIN_PX, ATLAS_MARK_DEPTH_FT, ATLAS_PADDING_PX, HULL_PLATING_PANEL_FT};
use crate::texture::image::Rgba;
use crate::texture::planner::{PLANNER_SHEET_PX, REQUEST_NAMES};
use crate::vec3::{Vec2, Vec3};
use crate::wire::Value;
use std::sync::{Arc, OnceLock};

/// The defaults and limits of atlasUV and bakeAtlas: sheet size and its most, island margin and padding, a marking's reach, a
/// plate's side.
pub fn atlas_defaults() -> Value {
    object([
        ("imagePx", num(ATLAS_IMAGE_PX)),
        ("maxImagePx", num(IMAGE_WRITE_LIMIT_PX)),
        ("marginPx", num(ATLAS_MARGIN_PX)),
        ("paddingPx", num(ATLAS_PADDING_PX)),
        ("markDepthFt", num(ATLAS_MARK_DEPTH_FT)),
        ("platingPanelFt", num(HULL_PLATING_PANEL_FT)),
    ])
}

/// planPalette's shared-sheet side: its default and its most.
pub fn planner_defaults() -> Value {
    object([("maxSheetPx", num(PLANNER_SHEET_PX)), ("maxSheetPxLimit", num(IMAGE_WRITE_LIMIT_PX))])
}

/// Text made once, for a table's description.
fn kept(at: &'static OnceLock<String>, make: impl FnOnce() -> String) -> &'static str {
    at.get_or_init(make)
}

fn object_at<'a>(place: &str, v: &'a Value) -> Result<&'a Map, SohError> {
    let Value::Obj(m) = v else { return Err(SohError::new(format!("{place} must be an object"))) };
    Ok(m)
}

/// A number the table has checked, or None when it is left out.
fn number(m: &Map, k: &str) -> Option<f64> {
    if let Some(Value::Num(x)) = m.get(k) { Some(*x) } else { None }
}

/// Numbers the table has checked.
fn numbers(m: &Map, k: &str) -> Option<Vec<f64>> {
    let Some(Value::List(l)) = m.get(k) else { return None };
    Some(l.iter().filter_map(|x| if let Value::Num(x) = x { Some(*x) } else { None }).collect())
}

/// `N` numbers the table has checked.
fn exactly<const N: usize>(m: &Map, k: &str) -> [f64; N] {
    numbers(m, k).and_then(|l| l.try_into().ok()).expect("the table asks for them")
}

fn image(m: &Map) -> Option<Arc<[u8]>> {
    if let Some(Value::Bytes(b)) = m.get("image") { Some(b.clone()) } else { None }
}

/// The three or four numbers of a color.
fn rgba(l: &[f64]) -> Rgba {
    Rgba { rgb: [l[0], l[1], l[2]], a: l.get(3).copied() }
}

// ------------------------------------------------------------------ the material

/// A bake material's fields: { colour }, { pattern, panelFt?, seed?, tone? } or { image, tileFt, tint? }.
pub fn atlas_material_fields() -> &'static [Field] {
    static PANEL: OnceLock<String> = OnceLock::new();
    static FIELDS: OnceLock<Vec<Field>> = OnceLock::new();
    FIELDS.get_or_init(|| {
        vec![
            may("colour", Color, "one flat color [r, g, b] or [r, g, b, a], 0-255"),
            may("pattern", Choice(&[Text("hullPlating")]), "'hullPlating': plates drawn at the sheet's own resolution, so they stay crisp"),
            may("panelFt", Number, kept(&PANEL, || format!("hullPlating: a plate side in feet ({} by default)", to_js_string(HULL_PLATING_PANEL_FT)))),
            may("seed", WholeNumber, "hullPlating: the seed"),
            may("tone", Color, "hullPlating: the base color [r, g, b] or [r, g, b, a], 0-255"),
            may("image", Bytes, "a tiling image's PNG bytes"),
            may("tileFt", Number, "the feet one repeat of the image covers"),
            may("tint", Color, "a tint over the image [r, g, b] or [r, g, b, a], 0-255"),
        ]
    })
}

/// A bake material given as fields.
#[derive(Clone)]
pub enum AtlasMaterial {
    Color(Rgba),
    /// 'hullPlating', the one pattern there is.
    Pattern(HullPlatingMaterialOpts),
    /// PNG bytes, read by the bake.
    Image { image: Arc<[u8]>, tile_ft: f64, tint: Option<Rgba> },
}

/// Reads a bake material given as fields. Refuses a name it doesn't take, a value of the wrong kind, none or more than one of
/// colour, pattern and image, and an image without tileFt, naming each field from `place` (default "atlasMaterial: spec").
pub fn atlas_material(spec: &Value, place: Option<&str>) -> Result<AtlasMaterial, SohError> {
    let place = place.unwrap_or("atlasMaterial: spec");
    let spec = by_fields(spec);
    let o = object_at(place, &spec)?;
    check_fields(place, "a bake material", atlas_material_fields(), o)?;
    let color = |k: &str| numbers(o, k).map(|l| rgba(&l));
    let flat = color("colour");
    let (pattern, image) = (o.get("pattern").is_some_and(|v| *v != Value::Undef), image(o));
    if usize::from(flat.is_some()) + usize::from(pattern) + usize::from(image.is_some()) != 1 {
        return Err(SohError::new(format!("{place} needs exactly one of colour, pattern and image")));
    }
    if let Some(c) = flat {
        return Ok(AtlasMaterial::Color(c));
    }
    let Some(image) = image else {
        return Ok(AtlasMaterial::Pattern(HullPlatingMaterialOpts { panel_ft: number(o, "panelFt"), seed: number(o, "seed"), tone: color("tone") }));
    };
    let tile_ft = number(o, "tileFt").ok_or_else(|| SohError::new(format!("{place}.tileFt is needed: an image takes the feet one repeat covers")))?;
    Ok(AtlasMaterial::Image { image, tile_ft, tint: color("tint") })
}

/// The bake material's JSON schema (closed: other names are refused). The image is bytes, which JSON can't carry.
pub fn atlas_material_schema() -> Value {
    bag_schema(atlas_material_fields(), "what to paint: { colour }, { pattern: \"hullPlating\", panelFt?, seed?, tone? }, or a tiling image { image, tileFt, tint? }")
}

// ------------------------------------------------------------------ the marking

/// A bake marking's fields.
pub fn atlas_mark_fields() -> &'static [Field] {
    static DEPTH: OnceLock<String> = OnceLock::new();
    static FIELDS: OnceLock<Vec<Field>> = OnceLock::new();
    FIELDS.get_or_init(|| {
        vec![
            need("image", Bytes, "the marking's PNG bytes"),
            need("at", Point, "its center on the ship [x, y, z], feet"),
            need("up", Point, "the way its top points [x, y, z]"),
            need("normal", Point, "the way it faces out [x, y, z]"),
            need("sizeFt", Pair, "[width, height] in feet"),
            may("depthFt", Number, kept(&DEPTH, || format!("how far along the normal it reaches surfaces, in feet ({} by default)", to_js_string(ATLAS_MARK_DEPTH_FT)))),
        ]
    })
}

/// A bake marking given as fields: texture/atlas.rs AtlasMark with its image still PNG bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct AtlasMarkSpec {
    pub image: Arc<[u8]>,
    pub at: Vec3,
    pub up: Vec3,
    pub normal: Vec3,
    pub size_ft: Vec2,
    pub depth_ft: Option<f64>,
}

/// Reads a bake marking given as fields. Refuses a name it doesn't take, a missing one and a value of the wrong kind, naming
/// each field from `place` (default "atlasMark: spec").
pub fn atlas_mark(spec: &Value, place: Option<&str>) -> Result<AtlasMarkSpec, SohError> {
    let place = place.unwrap_or("atlasMark: spec");
    let spec = by_fields(spec);
    let o = object_at(place, &spec)?;
    check_fields(place, "a bake marking", atlas_mark_fields(), o)?;
    Ok(AtlasMarkSpec {
        image: image(o).expect("the table asks for it"),
        at: exactly(o, "at"),
        up: exactly(o, "up"),
        normal: exactly(o, "normal"),
        size_ft: exactly(o, "sizeFt"),
        depth_ft: number(o, "depthFt"),
    })
}

/// The bake marking's JSON schema (closed). The image is bytes, which JSON can't carry.
pub fn atlas_mark_schema() -> Value {
    bag_schema(atlas_mark_fields(), "a marking (registry, stripe) placed on the ship in world space")
}

// ------------------------------------------------------------------ the texture request

/// A property of a schema: its type, its limits, and its description last.
fn property(t: &'static str, limits: &[(&'static str, f64)], description: &'static str) -> Value {
    let limits = limits.iter().map(|(k, x)| (*k, num(*x)));
    object([("type", text(t))].into_iter().chain(limits).chain([("description", text(description))]))
}

fn open(properties: Value, required: &[&str], description: &'static str) -> Value {
    object([
        ("type", text("object")),
        ("properties", properties),
        ("required", Value::List(required.iter().map(|k| text(*k)).collect())),
        ("description", text(description)),
    ])
}

/// The same, refusing other names.
fn closed(properties: Value, required: &[&str], description: &'static str) -> Value {
    object([
        ("type", text("object")),
        ("properties", properties),
        ("required", Value::List(required.iter().map(|k| text(*k)).collect())),
        ("additionalProperties", Value::Bool(false)),
        ("description", text(description)),
    ])
}

/// One entry of the `faces` an op of the UV tools takes (api/edit-docs.ts UV_SELECTION, which says nothing of other names).
fn uv_selection() -> Value {
    let whole = |most: Option<f64>| object([("type", text("integer")), ("minimum", num(0))].into_iter().chain(most.map(|m| ("maximum", num(m)))));
    let all = || object([("const", text("all"))]);
    let choice = |of: [Value; 2], description: &str| object([("anyOf", Value::List(of.to_vec())), ("description", text(description))]);
    let list = object([("type", text("array")), ("items", whole(None))]);
    open(
        object([
            ("part", property("integer", &[("minimum", 0.0), ("maximum", 65535.0)], "the part id")),
            ("faces", choice([all(), list], "'all' (the default) or face numbers; a number takes the whole face")),
            ("state", choice([whole(Some(255.0)), all()], "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)")),
            ("include", object([("enum", Value::List(["default", "all"].map(text).to_vec())), ("description", text("'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips"))])),
        ]),
        &["part"],
        "one part's faces to lay out",
    )
}

fn face_ref() -> Value {
    closed(
        object([
            ("part", property("integer", &[("minimum", 0.0), ("maximum", 65535.0)], "the part id")),
            ("face", property("integer", &[("minimum", 0.0)], "the face's index")),
            ("state", property("integer", &[("minimum", 0.0), ("maximum", 255.0)], "a door's, gear's, lift's or turret's state")),
        ]),
        &["part", "face"],
        "one face",
    )
}

/// A name planPalette takes in a request, described. The planner's list is the source: a name added there is added here.
fn request_property(name: &str) -> Value {
    match name {
        "name" => property("string", &[], "the texture's name, as the plan reports it; each request's own"),
        "image" => object([("description", text("the texture's PNG bytes (bytes, a Uint8Array; JSON can't carry them)"))]),
        "tiles" => property("boolean", &[], "true for a tiling texture, which takes a slot of its own; false packs it into a shared sheet"),
        "faces" => object([
            ("type", text("array")),
            ("items", object([("anyOf", Value::List(vec![uv_selection(), face_ref()]))])),
            ("description", text("the faces that use it: UV selections ({ part, faces? }) or single faces ({ part, face })")),
        ]),
        "uvRegion" => object([
            ("type", text("array")),
            ("items", object([("type", text("number")), ("minimum", num(0)), ("maximum", num(1))])),
            ("minItems", num(4)),
            ("maxItems", num(4)),
            ("description", text("the part of the image [u0, v0, u1, v1] the faces use now; the whole image by default")),
        ]),
        "depth" => object([("enum", Value::List(vec![text("auto"), num(1), num(8), num(32)])), ("description", text("'auto' (the default) keeps every color; 1 or 8 quantize"))]),
        "shareColours" => property("string", &[], "a group name: images of one group may share an indexed sheet"),
        "library" => property("integer", &[("minimum", 0.0), ("maximum", f64::from(LIBRARY_TEXTURE_COUNT) - 1.0)], "a library texture id to use instead of the image (the image is still needed)"),
        _ => unreachable!("planPalette's request has a name with no description: {name}"),
    }
}

/// One planPalette request's JSON schema (closed: the planner refuses other names). The image is bytes.
pub fn texture_request_schema() -> Value {
    closed(object(REQUEST_NAMES.iter().map(|n| (*n, request_property(n)))), &["name", "image", "tiles", "faces"], "one texture for the palette plan")
}
