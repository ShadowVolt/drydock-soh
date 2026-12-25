// SPDX-License-Identifier: MIT
//! The option bags of generateTexture and renderScreen, each as one table that gives the check the api runs on it (an unknown
//! name or a value of the wrong kind is refused, naming the function and the field) and a JSON schema for a caller that only
//! sees JSON (api/option-bags.ts). The names are the ones the generators read. Ranges stay the generators' own checks; these
//! tables only say what kind of value each name takes.

use crate::api::plain::{is_text, must_be};
use crate::format::errors::SohError;
use crate::format::view::{num, object, text};
use crate::js::json::Map;
use crate::wire::Value;

/// One of a choice.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum OneOf {
    Text(&'static str),
    Whole(u8),
}
use OneOf::{Text, Whole};

/// The kinds of value an option takes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Number,
    WholeNumber,
    AnyText,
    Boolean,
    Color,
    ColorOrNull,
    Colors,
    Rgbs,
    Numbers,
    Texts,
    /// One of FONT_NAMES, or a TrueType or CFF font's bytes. Never a path: the api reads no file a caller names. A host with
    /// a font file reads it and passes the bytes.
    Font,
    /// The same without 'pixel': screens take the outline fonts only.
    ScreenFont,
    Bytes,
    Shadow,
    Point,
    Pair,
    Choice(&'static [OneOf]),
}
use Kind::*;

#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub name: &'static str,
    pub kind: Kind,
    pub required: bool,
    pub description: &'static str,
}
/// A bag's fields, in the order the refusals and the schema list them.
pub type Fields = &'static [Field];

/// The font names the api takes: 'sans' and 'lcars' are bundled, 'pixel' is the 5x7 font.
pub const FONT_NAMES: [&str; 3] = ["sans", "lcars", "pixel"];
const SCREEN_FONT_NAMES: [&str; 2] = ["sans", "lcars"];

pub(super) const fn may(name: &'static str, kind: Kind, description: &'static str) -> Field {
    Field { name, kind, required: false, description }
}
pub(super) const fn need(name: &'static str, kind: Kind, description: &'static str) -> Field {
    Field { name, kind, required: true, description }
}

// ------------------------------------------------------------------ the check

fn is_num(v: &Value) -> bool {
    matches!(v, Value::Num(x) if x.is_finite())
}

fn all(v: &Value, good: impl Fn(&Value) -> bool) -> bool {
    matches!(v, Value::List(l) if l.iter().all(good))
}

fn some_numbers(v: &Value, n: usize) -> bool {
    matches!(v, Value::List(l) if l.len() == n) && all(v, is_num)
}

fn is_color(v: &Value, most: usize) -> bool {
    matches!(v, Value::List(l) if l.len() == 3 || l.len() == most) && all(v, |x| matches!(x, Value::Num(x) if (0.0..=255.0).contains(x)))
}

/// What a kind of value must be, in words, for a refusal.
fn wanted(k: Kind) -> String {
    match k {
        Choice(of) => {
            let names: Vec<String> = of
                .iter()
                .map(|c| match c {
                    Text(s) => format!("\"{s}\""),
                    Whole(n) => n.to_string(),
                })
                .collect();
            return format!("one of {}", names.join(", "));
        }
        Number => "a finite number",
        WholeNumber => "a whole number",
        AnyText => "text",
        Boolean => "true or false",
        Color => "a color [r, g, b] or [r, g, b, a], each 0 to 255",
        ColorOrNull => "a color [r, g, b] or [r, g, b, a] (each 0 to 255), or null",
        Colors => "a list of colors [r, g, b] or [r, g, b, a], each 0 to 255",
        Rgbs => "a list of colors [r, g, b], each 0 to 255",
        Numbers => "a list of finite numbers",
        Texts => "a list of texts",
        Font => "a font: 'sans', 'lcars', 'pixel' or its bytes (a Uint8Array); a font file's path isn't read, so read the file and pass its bytes",
        ScreenFont => "a font: 'sans', 'lcars' or its bytes (a Uint8Array); a font file's path isn't read, so read the file and pass its bytes",
        Bytes => "a PNG image's bytes (a Uint8Array)",
        Shadow => "a shadow { colour, dx, dy } or null",
        Point => "a point [x, y, z] of finite numbers",
        Pair => "a pair [a, b] of finite numbers",
    }
    .to_owned()
}

fn is_font(v: &Value, names: &[&str]) -> bool {
    match v {
        Value::Str(s) => names.contains(&s.as_str()),
        Value::Bytes(_) => true,
        _ => false,
    }
}

fn fits(k: Kind, v: &Value) -> bool {
    match k {
        Choice(of) => of.iter().any(|c| match (c, v) {
            (Text(s), Value::Str(v)) => s == v,
            (Whole(n), Value::Num(v)) => f64::from(*n) == *v,
            _ => false,
        }),
        Number => is_num(v),
        WholeNumber => matches!(v, Value::Num(x) if x.is_finite() && x.fract() == 0.0),
        AnyText => is_text(v),
        Boolean => matches!(v, Value::Bool(_)),
        Color => is_color(v, 4),
        ColorOrNull => *v == Value::Null || is_color(v, 4),
        Colors => all(v, |x| is_color(x, 4)),
        Rgbs => all(v, |x| is_color(x, 3)),
        Numbers => all(v, is_num),
        Texts => all(v, is_text),
        Font => is_font(v, &FONT_NAMES),
        ScreenFont => is_font(v, &SCREEN_FONT_NAMES),
        Bytes => matches!(v, Value::Bytes(_)),
        Point => some_numbers(v, 3),
        Pair => some_numbers(v, 2),
        Shadow => match v {
            Value::Null => true,
            Value::Obj(m) => {
                m.iter().all(|(k, _)| *k == "colour" || *k == "dx" || *k == "dy") && m.get("colour").is_some_and(|c| is_color(c, 4)) && ["dx", "dy"].iter().all(|k| m.get(k).is_some_and(is_num))
            }
            _ => false,
        },
    }
}

/// Refuses `opts` when it has a name `fields` doesn't list, lacks a required one, or holds a value of the wrong kind, naming
/// `f` and the field: "generateTexture: opts.seed must be a whole number". `what` says whose options these are, for an unknown
/// name ("hullPlating").
pub fn check_bag(f: &str, what: &str, fields: &[Field], opts: &Map) -> Result<(), SohError> {
    check_fields(&format!("{f}: opts"), what, fields, opts)
}

/// check_bag for any caller: refuses `o` the same way, each field named from `place` ("bake_textures: material" gives
/// "bake_textures: material.colour must be ...").
pub fn check_fields(place: &str, what: &str, fields: &[Field], o: &Map) -> Result<(), SohError> {
    if let Some((k, _)) = o.iter().find(|(k, _)| !fields.iter().any(|f| **k == f.name)) {
        let names: Vec<&str> = fields.iter().map(|f| f.name).collect();
        return Err(SohError::new(format!("{place}.{k} is not an option of {what}; its options are {}", names.join(", "))));
    }
    for f in fields {
        match o.get(f.name) {
            None | Some(Value::Undef) if f.required => return Err(SohError::new(format!("{place}.{} is needed: {what} takes {}", f.name, f.description))),
            None | Some(Value::Undef) => {}
            Some(v) if fits(f.kind, v) => {}
            Some(_) => return Err(must_be(&format!("{place}.{}", f.name), &wanted(f.kind))),
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ JSON schemas

type Entries = Vec<(&'static str, Value)>;

fn of_type(t: &str) -> Entries {
    vec![("type", text(t))]
}

fn color_schema(most: u8) -> Entries {
    let channel = object([("type", text("number")), ("minimum", num(0)), ("maximum", num(255))]);
    vec![("type", text("array")), ("items", channel), ("minItems", num(3)), ("maxItems", num(most))]
}

fn list_of(items: Entries) -> Entries {
    vec![("type", text("array")), ("items", object(items))]
}

fn numbers_schema(n: u8) -> Entries {
    let mut s = list_of(of_type("number"));
    s.extend([("minItems", num(n)), ("maxItems", num(n))]);
    s
}

fn names_schema(names: &[&str]) -> Entries {
    vec![("type", text("string")), ("enum", Value::List(names.iter().map(|n| text(*n)).collect()))]
}

fn or_null(s: Entries) -> Entries {
    vec![("anyOf", Value::List(vec![object(s), object(of_type("null"))]))]
}

fn schema_of(f: &Field) -> Value {
    let mut s = match f.kind {
        Choice(of) => vec![("enum", Value::List(of.iter().map(|c| match c {
            Text(s) => text(*s),
            Whole(n) => num(*n),
        }).collect()))],
        Number => of_type("number"),
        WholeNumber => of_type("integer"),
        AnyText => of_type("string"),
        Boolean => of_type("boolean"),
        Color => color_schema(4),
        ColorOrNull => or_null(color_schema(4)),
        Colors => list_of(color_schema(4)),
        Rgbs => list_of(color_schema(3)),
        Numbers => list_of(of_type("number")),
        Texts => list_of(of_type("string")),
        Point => numbers_schema(3),
        Pair => numbers_schema(2),
        Font => names_schema(&FONT_NAMES),
        ScreenFont => names_schema(&SCREEN_FONT_NAMES),
        Bytes => return object([("description", text(format!("{} (bytes, a Uint8Array; JSON can't carry them)", f.description)))]),
        Shadow => {
            let properties = object([("colour", object(color_schema(4))), ("dx", object(of_type("number"))), ("dy", object(of_type("number")))]);
            let required = Value::List(["colour", "dx", "dy"].map(text).to_vec());
            or_null(vec![("type", text("object")), ("properties", properties), ("required", required), ("additionalProperties", Value::Bool(false))])
        }
    };
    s.push(("description", text(f.description)));
    object(s)
}

/// The JSON schema of a table's bag: closed, as check_bag refuses other names.
pub fn bag_schema(fields: &[Field], description: &str) -> Value {
    let mut s = of_type("object");
    s.push(("properties", object(fields.iter().map(|f| (f.name, schema_of(f))))));
    let required: Vec<Value> = fields.iter().filter(|f| f.required).map(|f| text(f.name)).collect();
    if !required.is_empty() {
        s.push(("required", Value::List(required)));
    }
    s.extend([("additionalProperties", Value::Bool(false)), ("description", text(description))]);
    object(s)
}

// ------------------------------------------------------------------ the tables

/// The options of a texture kind that generateTexture draws, or None for a kind it doesn't.
pub fn texture_option_fields(kind: &str) -> Option<Fields> {
    TEXTURE_OPTION_FIELDS.iter().find(|(k, _)| *k == kind).map(|(_, f)| *f)
}

/// Each generateTexture kind's options.
pub static TEXTURE_OPTION_FIELDS: &[(&str, Fields)] = &[
    (
        "hullPlating",
        &[
            may("panelFt", Number, "a panel side in feet"),
            may("seed", WholeNumber, "the seed: the same seed draws the same texture"),
            may("tone", Color, "the base color [r, g, b] or [r, g, b, a], 0-255"),
            may("panels", WholeNumber, "panels across one repeat"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
            may("heightPx", WholeNumber, "the image height in pixels, 1 to 2048, a whole number of panels: as high as it is wide when left out"),
        ],
    ),
    (
        "grating",
        &[
            may("seed", WholeNumber, "the seed: the same seed draws the same texture"),
            may("tone", Color, "the base color [r, g, b] or [r, g, b, a], 0-255"),
            may("cells", WholeNumber, "cells across one repeat (default 4)"),
            may("cellFt", Number, "a cell side in feet (default 0.5)"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
            may("heightPx", WholeNumber, "the image height in pixels, 1 to 2048, a whole number of cells: as high as it is wide when left out"),
        ],
    ),
    (
        "windowStrip",
        &[
            may("seed", WholeNumber, "the seed: the same seed draws the same texture"),
            may("hull", Color, "the hull color"),
            may("glow", Color, "the lit windows' color"),
            may("dark", Color, "the dark glass color"),
            may("windows", WholeNumber, "windows across one repeat"),
            may("lit", Number, "the share of windows lit, 0 to 1"),
            may("windowFt", Number, "a window's spacing in feet"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
            may("heightPx", WholeNumber, "the image height in pixels, 1 to 2048: a quarter of its width when left out"),
        ],
    ),
    (
        "stripes",
        &[
            need("colours", Colors, "the colors in turn, at least two"),
            may("widths", Numbers, "each color's relative width (equal by default)"),
            may("direction", Choice(&[Text("diagonal"), Text("horizontal"), Text("vertical")]), "which way the stripes run (diagonal by default)"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
            may("heightPx", WholeNumber, "the image height in pixels, 1 to 2048: as wide as it is high when left out"),
            may("tileFt", Number, "feet across one repeat (default 4)"),
        ],
    ),
    (
        "lettering",
        &[
            need("text", AnyText, "the text"),
            may("font", Font, "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)"),
            may("colour", Color, "the text color"),
            may("background", Color, "the background color"),
            may("outline", ColorOrNull, "an outline color, or null for none"),
            may("outlinePx", Number, "the outline width in pixels"),
            may("shadow", Shadow, "a shadow { colour, dx, dy } in pixels, or null for none"),
            may("sizePx", Number, "the capital letters' height in pixels (default 48)"),
            may("sizeFt", Number, "the capital letters' height in feet (default 1.5)"),
            may("tracking", Number, "ems of extra space between letters"),
            may("weight", Number, "bolder strokes above 1"),
            may("antialias", Boolean, "false gives two flat colors"),
            may("upper", Boolean, "upper-case the text"),
            may("paddingPx", Number, "padding round the text in pixels"),
            may("heightFt", Number, "the image's height in feet (instead of sizeFt)"),
            may("scale", Number, "pixel font: pixels a dot"),
            may("smooth", Boolean, "pixel font: rounded, antialiased dots"),
        ],
    ),
    (
        "aztecPlating",
        &[
            may("seed", WholeNumber, "the seed: the same seed draws the same texture"),
            may("tone", Color, "the base color [r, g, b] or [r, g, b, a], 0-255"),
            may("cells", WholeNumber, "cells across one repeat (default 32)"),
            may("cellFt", Number, "a cell side in feet (instead of scale)"),
            may("scale", Choice(&[Text("fine"), Text("standard"), Text("broad")]), "1, 1.5 or 3 ft cells"),
            may("contrast", Number, "0 to 3 (default 1)"),
            may("run", Choice(&[Text("across"), Text("up")]), "which way the strakes run"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
            may("heightPx", WholeNumber, "the image height in pixels, 1 to 2048, a whole number of cells: as high as it is wide when left out"),
        ],
    ),
    (
        "smoothHullPlating",
        &[
            may("seed", WholeNumber, "the seed: the same seed draws the same texture"),
            may("tone", Color, "the base color [r, g, b] or [r, g, b, a], 0-255"),
            may("panels", WholeNumber, "panels across one repeat"),
            may("panelFt", Number, "a panel side in feet"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
            may("heightPx", WholeNumber, "the image height in pixels, 1 to 2048, a whole number of panels: as high as it is wide when left out"),
        ],
    ),
    (
        "lcarsPanel",
        &[
            may("rows", WholeNumber, "rows of buttons"),
            may("labels", Texts, "the button labels"),
            may("title", AnyText, "the title"),
            may("font", Font, "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)"),
            may("seed", WholeNumber, "the seed: the same seed draws the same texture"),
            may("widthPx", WholeNumber, "width in pixels"),
            may("heightPx", WholeNumber, "height in pixels"),
            may("widthFt", Number, "width in feet"),
        ],
    ),
    (
        "lcarsLabel",
        &[
            need("text", AnyText, "the text"),
            may("colour", Color, "the label color"),
            may("font", Font, "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)"),
            may("heightPx", WholeNumber, "height in pixels"),
            may("heightFt", Number, "height in feet"),
            may("widthPx", WholeNumber, "width in pixels"),
        ],
    ),
    (
        "windowRow",
        &[
            may("seed", WholeNumber, "the seed: the same seed draws the same texture"),
            may("windows", WholeNumber, "windows across one repeat"),
            may("lit", Number, "the share lit, 0 to 1"),
            may("windowFt", Number, "a window's spacing in feet"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
            may("heightPx", WholeNumber, "the image height in pixels, 1 to 2048: a quarter of its width when left out"),
            may("hull", Color, "the hull color"),
            may("glow", Color, "the lit windows' color"),
        ],
    ),
    (
        "nacelleGrille",
        &[
            may("slats", WholeNumber, "slats across one repeat"),
            may("slatFt", Number, "a slat's spacing in feet"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
            may("heightPx", WholeNumber, "the image height in pixels, 1 to 2048, a whole number of slats: as high as it is wide when left out"),
            may("glow", Color, "the glow color"),
        ],
    ),
    (
        "bussardGlow",
        &[
            may("colour", Choice(&[Text("red"), Text("orange")]), "the glow"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
            may("heightPx", WholeNumber, "the image height in pixels, 1 to 2048: as wide as it is high when left out"),
            may("diameterFt", Number, "the diameter in feet"),
        ],
    ),
    (
        "deflectorGlow",
        &[
            may("colour", Choice(&[Text("blue"), Text("amber")]), "the glow"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
            may("heightPx", WholeNumber, "the image height in pixels, 1 to 2048: as wide as it is high when left out"),
            may("diameterFt", Number, "the diameter in feet"),
        ],
    ),
    (
        "escapePodHatch",
        &[
            may("number", AnyText, "the hatch number"),
            may("tone", Color, "the base color [r, g, b] or [r, g, b, a], 0-255"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
            may("heightPx", WholeNumber, "the image height in pixels, 1 to 2048: as wide as it is high when left out"),
            may("widthFt", Number, "width in feet"),
            may("font", Font, "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)"),
        ],
    ),
    (
        "deckPlating",
        &[
            may("seed", WholeNumber, "the seed: the same seed draws the same texture"),
            may("tone", Color, "the base color [r, g, b] or [r, g, b, a], 0-255"),
            may("tiles", WholeNumber, "tiles across one repeat"),
            may("tileFt", Number, "a tile side in feet"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
            may("heightPx", WholeNumber, "the image height in pixels, 1 to 2048, a whole number of tiles: as high as it is wide when left out"),
        ],
    ),
    (
        "wallPanels",
        &[
            may("seed", WholeNumber, "the seed: the same seed draws the same texture"),
            may("wall", Color, "the wall color"),
            may("accent", Color, "the accent color"),
            may("panels", WholeNumber, "panels across one repeat"),
            may("panelFt", Number, "a panel width in feet"),
            may("wallFt", Number, "the wall height in feet"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
        ],
    ),
    (
        "registry",
        &[
            need("text", AnyText, "the text"),
            may("font", Font, "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)"),
            may("colour", Color, "the text color"),
            may("shadow", Color, "the shadow color"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
            may("sizeFt", Number, "the letters' height in feet"),
        ],
    ),
    (
        "deckLabel",
        &[
            need("text", AnyText, "the text"),
            may("font", Font, "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)"),
            may("colour", Color, "the text color"),
            may("plate", Color, "the plate color"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
            may("sizeFt", Number, "the letters' height in feet"),
            may("depth", Choice(&[Whole(1), Whole(8)]), "the image depth: 1 (two colors) or 8 (indexed)"),
        ],
    ),
    (
        "warningSign",
        &[
            need("text", AnyText, "the text"),
            may("font", Font, "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)"),
            may("sizePx", WholeNumber, "the image width in pixels, 1 to 2048"),
            may("widthFt", Number, "width in feet"),
            may("depth", Choice(&[Whole(1), Whole(8)]), "the image depth: 1 (two colors) or 8 (indexed)"),
        ],
    ),
];

/// renderScreen's options.
pub static SCREEN_OPTION_FIELDS: Fields = &[
    need("width", WholeNumber, "width in pixels"),
    need("height", WholeNumber, "height in pixels"),
    may("title", AnyText, "the title"),
    may("labels", Texts, "labels to show"),
    may("values", Texts, "values to show"),
    may("palette", AnyText, "one of the style's palettes (LCARS: 'classic', 'blue', 'red')"),
    may("colours", Rgbs, "accent colors [r, g, b] in place of the palette's"),
    may("font", ScreenFont, "'sans' or 'lcars' (bundled), or a font's bytes (a font file read by the host; never its path)"),
    may("seed", WholeNumber, "the seed: the same seed draws the same texture"),
    may("silhouette", Bytes, "the schematic layout's ship: PNG bytes"),
    may("margin", Number, "pixels of background kept round the art"),
    may("corners", Choice(&[Text("filled"), Text("transparent")]), "'transparent' clears what is outside the outline"),
    may("missing", AnyText, "what to put in place of a character the font lacks ('' leaves it out)"),
    may("panelFt", Number, "the panel's shorter side in feet (0.75)"),
    may("distanceFt", Number, "how far it is read from, in feet (3.5)"),
    may("strict", Boolean, "refuse the screen where text given is not shown, shortened or too small"),
];
