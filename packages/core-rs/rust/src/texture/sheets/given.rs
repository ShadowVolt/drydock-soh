// SPDX-License-Identifier: MIT
//! Marks and panel lines as a caller gives them (core-rs/src/api/sheets.ts), read for the questions (api/sheets.rs) and for the edits of
//! build/marks.rs and build/panel_lines.rs alike, so that a preview and its edit take the same. A refusal is the reason alone, without
//! a full stop: who asks puts "can't ...: " before it. A field that is null is one left out.

use crate::build::marks::{MarkSpec, MarkWhat};
use crate::build::panel_lines::{LineInput, LineLook};
use crate::companion::surface_sheets::{between, full, only, read_font, read_line_of_text, read_plane, rgb, FontName, MAX_LINE_POINTS};
use crate::js::json::Map;
use crate::vec3::Vec3;
use crate::wire::Value;

fn field<'a>(m: &'a Map, k: &str) -> Option<&'a Value> {
    m.get(k).filter(|v| !matches!(v, Value::Undef | Value::Null))
}

/// A field that may be left out.
fn may<T>(m: &Map, k: &str, read: impl FnOnce(&Value) -> Result<T, String>) -> Result<Option<T>, String> {
    field(m, k).map(read).transpose()
}

fn point(v: &Value) -> Option<Vec3> {
    let Value::List(l) = v else { return None };
    let [Value::Num(x), Value::Num(y), Value::Num(z)] = l[..] else { return None };
    Some([x, y, z]).filter(|p| p.iter().all(|x| x.is_finite()))
}

/// A direction of any length but 0.
fn direction(v: &Value, name: &str) -> Result<Vec3, String> {
    point(v).filter(|p| p.iter().any(|x| *x != 0.0)).ok_or_else(|| format!("its {name} is a direction [x, y, z], not all 0"))
}

fn color(v: &Value) -> Result<[u8; 3], String> {
    rgb(Some(v)).ok_or_else(|| "its color is [r, g, b], whole numbers from 0 to 255".to_owned())
}

const MARK_KEYS: [&str; 9] = ["what", "at", "normal", "up", "heightFt", "color", "mirror", "offsetFt", "overBends"];

/// How high a mark's capitals or its picture may be, as the record holds it.
pub fn read_mark_height(v: Option<&Value>) -> Result<f64, String> {
    between(v, 0.001, 1000.0).ok_or_else(|| "its heightFt is feet from 0.001 to 1000".to_owned())
}

fn read_mark_what(v: Option<&Value>) -> Result<MarkWhat, String> {
    const WHAT: &str = "what it shows is { text, font? } or { texture }";
    let m = only(v.unwrap_or(&Value::Undef), &["text", "font", "texture"], WHAT)?;
    match (field(m, "text"), field(m, "texture")) {
        (Some(t), None) => Ok(MarkWhat::Text { text: read_line_of_text(Some(t))?, font: may(m, "font", |v| read_font(Some(v)))?.unwrap_or(FontName::Sans) }),
        (None, Some(t)) if field(m, "font").is_none() => full(Some(t)).map(MarkWhat::Texture).ok_or_else(|| "its texture is the id of a texture of the list, like tex-3".to_owned()),
        _ => Err(WHAT.to_owned()),
    }
}

/// `MarkSpec` of sheets.ts. A font left out is `sans`. Whether the texture is there, and whether `offset_ft` is one an overlay can have,
/// is for build/marks.rs to say.
pub fn read_mark_spec(v: &Value) -> Result<MarkSpec, String> {
    let m = only(v, &MARK_KEYS, "a mark is { what, at, heightFt, normal?, up?, color?, mirror?, offsetFt?, overBends? }")?;
    Ok(MarkSpec {
        what: read_mark_what(field(m, "what"))?,
        at: field(m, "at").and_then(point).ok_or("its at is a point on the hull, [x, y, z] in feet")?,
        normal: may(m, "normal", |v| direction(v, "normal"))?,
        up: may(m, "up", |v| direction(v, "up"))?,
        height_ft: read_mark_height(field(m, "heightFt"))?,
        color: may(m, "color", color)?,
        mirror: may(m, "mirror", read_plane)?,
        offset_ft: may(m, "offsetFt", |v| if let Value::Num(x) = v { Ok(*x) } else { Err("its offsetFt is feet off the hull".to_owned()) })?,
        over_bends: may(m, "overBends", |v| if let Value::Bool(b) = v { Ok(*b) } else { Err("its overBends is true or false".to_owned()) })?.unwrap_or(false),
    })
}

/// `LineInput` of sheets.ts: at least one line, each of two points or more.
pub fn read_line_input(v: &Value) -> Result<LineInput, String> {
    const WHAT: &str = "the lines are { points: [[p, p, ...], ...] }, each two or more points [x, y, z] in feet, or { edges: [[a, b], ...] }";
    let m = only(v, &["points", "edges"], WHAT)?;
    let run = |v: &Value| if let Value::List(l) = v { l.iter().map(point).collect::<Option<Vec<Vec3>>>() } else { None };
    let some = |v: &Value| if let Value::List(l) = v { l.iter().map(run).collect::<Option<Vec<_>>>().filter(|l| !l.is_empty()) } else { None };
    let (runs, edges) = match (field(m, "points"), field(m, "edges")) {
        (Some(p), None) => (some(p), false),
        (None, Some(e)) => (some(e), true),
        _ => (None, false),
    };
    let runs = runs.filter(|l| l.iter().all(|r| if edges { r.len() == 2 } else { r.len() >= 2 })).ok_or(WHAT)?;
    let n: usize = runs.iter().map(Vec::len).sum();
    if n > MAX_LINE_POINTS {
        return Err(format!("the lines have {n} points; {MAX_LINE_POINTS} is the most"));
    }
    Ok(if edges { LineInput::Edges(runs.iter().map(|r| [r[0], r[1]]).collect()) } else { LineInput::Points(runs) })
}

/// The keys `read_line_look` reads. An edit's object has some of its own beside them, and the edit refuses what is in neither.
pub const LINE_LOOK_KEYS: [&str; 4] = ["inkFt", "opacity", "color", "mirror"];

/// `LineLook` of sheets.ts, and the mirror plane beside it. Other keys are passed over.
pub fn read_line_look(m: &Map) -> Result<LineLook, String> {
    Ok(LineLook {
        ink_ft: may(m, "inkFt", |v| between(Some(v), 0.0001, 100.0).ok_or_else(|| "the ink's width, inkFt, is feet from 0.0001 to 100".to_owned()))?,
        opacity: may(m, "opacity", |v| between(Some(v), 0.0, 1.0).ok_or_else(|| "the opacity is a number from 0 to 1".to_owned()))?,
        color: may(m, "color", color)?,
        mirror: may(m, "mirror", read_plane)?,
    })
}
