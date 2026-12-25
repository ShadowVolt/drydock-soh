// SPDX-License-Identifier: MIT
//! Paint stacks in the companion's `surface` entry (companion/surface-paint.ts): a texture painted in layers names a stack,
//! and the stack holds its size and its layers, bottom first. A paint or image layer's pixels, and a painted mask's, are a
//! PNG in the textures folder; in memory they are tiles (SurfaceEntry.pixels, by that file's name), which the entry's writer
//! never writes. Nothing read here is thrown away: a stack with anything this version can't use is kept whole, as read, and
//! its texture then shows its last committed sheet, and every edit of its layers is refused.

use super::given::{flag, list, num, num_list, obj, one_of, plain_num_list, record, rest, text, text_value, word, Out};
use super::layer_copy::quoted_key;
use super::shape_mask::{moved_mask, read_shape_mask, write_shape_mask};
use super::surface_sheets::{read_recipe, renamed_font, write_recipe, OwnScreenStyle, Recipe};
use super::surface_uv::{plain_nums, read_face, write_face};
use crate::companion::*;
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::js::json::{stringify, string_value, Key, Map};
use crate::js::jsnum::is_js_whitespace;
use crate::js::jsstr::{case_map_units, to_lower_case};
use crate::js::map::{JsMap, JsSet};
use crate::model::args::{is_int, quoted};
use crate::model::mat4::{apply_point, Mat4};
use crate::planned::Makers;
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A tile's side in texels.
pub const TILE_PX: f64 = 64.0;

pub(crate) const LAYER_KINDS: [(&str, LayerKind); 6] = [
    ("paint", LayerKind::Paint), ("fill", LayerKind::Fill), ("image", LayerKind::Image),
    ("strips", LayerKind::Strips), ("text", LayerKind::Text), ("screen", LayerKind::Screen),
];
pub(crate) const BLENDS: [(&str, Blend); 4] = [("normal", Blend::Normal), ("multiply", Blend::Multiply), ("screen", Blend::Screen), ("overlay", Blend::Overlay)];
const GRADIENTS: [(&str, bool); 2] = [("linear", false), ("radial", true)];

/// Whether Windows keeps this file name for a device (CON, NUL, COM1 and their like): by what comes before the first dot,
/// spaces before it too, as Win32 reads them, in any case.
pub fn is_device_name(name: &str) -> bool {
    let ends = |rest: &str| {
        let rest = rest.trim_start_matches(is_js_whitespace);
        rest.is_empty() || rest.starts_with('.')
    };
    let lower = name.to_ascii_lowercase();
    ["con", "prn", "aux", "nul", "conin$", "conout$", "clock$"].iter().any(|n| lower.strip_prefix(n).is_some_and(ends))
        || ["com", "lpt"].iter().any(|n| lower.strip_prefix(n).and_then(|r| r.strip_prefix(|c: char| c.is_ascii_digit() || matches!(c, '\u{b9}' | '\u{b2}' | '\u{b3}'))).is_some_and(ends))
}

/// Text with something besides spaces in it.
fn full_text(v: Option<&Value>) -> Option<Text> {
    text(v).filter(is_full)
}

fn is_full(t: &Text) -> bool {
    match t {
        Key::Str(s) => !s.chars().all(is_js_whitespace),
        // It has half a surrogate pair, which is no space.
        Key::Wtf16(_) => true,
    }
}

/// Letters of base64, then nothing but =.
pub(super) fn is_base64_text(s: &str) -> bool {
    let body = s.trim_end_matches('=');
    !body.is_empty() && body.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
}

/// Whether it names a PNG directly in the textures folder, by a plain name.
pub(super) fn is_plain_png(t: &Text) -> bool {
    t.to_string().ends_with(".png") && plain_file(t, &[".png"])
}

/// Whether it names a file directly in the textures folder, by a plain name with one of these ends (lower case, in any case there).
pub(super) fn plain_file(t: &Text, ends: &[&str]) -> bool {
    let s = t.to_string();
    let lower = s.to_ascii_lowercase();
    let end = ends.iter().find(|e| lower.ends_with(**e)).map_or(0, |e| e.len());
    let Some(stem) = s[..s.len() - end].strip_prefix("textures/").filter(|s| !s.is_empty() && end > 0) else { return false };
    let odd = |c: char| c < ' ' || matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*');
    !stem.contains(odd) && !stem.starts_with('.') && !stem.ends_with(['.', ' ']) && !stem.starts_with(is_js_whitespace) && !stem.ends_with(is_js_whitespace) && !is_device_name(stem)
}

/// Whether `v` names a PNG directly in the textures folder, by a plain name (no folder, drive, device name or leading dot).
pub fn is_layer_file(v: &Value) -> bool {
    text(Some(v)).is_some_and(|t| is_plain_png(&t))
}

/// A SHA-256 as lower-case hex.
pub(super) fn read_hash(v: Option<&Value>) -> Option<Text> {
    text(v).filter(|t| t.as_str().is_some_and(|s| s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))))
}

/// A file's name as Windows compares it: in lower case.
pub(crate) fn lower(t: &Text) -> Text {
    match t {
        Key::Str(s) => Key::Str(to_lower_case(s)),
        Key::Wtf16(u) => Key::from_units(&case_map_units(u, false)),
    }
}

#[derive(Clone)]
pub struct LayerRecordsResult {
    pub file: Text,
    pub sha256: Option<Text>,
}

#[derive(Clone)]
pub struct ReadStacksResult {
    pub stacks: Rec<Arc<PaintStack>>,
    pub kept: Option<Value>,
}

#[derive(Clone)]
pub struct ReadColorsResult {
    pub colors: Rec<[u8; 3]>,
    pub kept: Option<Value>,
}

#[derive(Clone)]
pub struct RenameLayerFilesFiles {
    pub file: Text,
    pub sha256: Option<Text>,
}

// ------------------------------------------------------------------ what a value must be

fn channels<const N: usize>(v: Option<&Value>) -> Option<[u8; N]> {
    let l = list(v).filter(|l| l.len() == N)?;
    let mut out = [0; N];
    for (o, x) in out.iter_mut().zip(l) {
        *o = is_int(Some(x), 0.0, 255.0)? as u8;
    }
    Some(out)
}

pub(crate) fn read_layer_color(v: Option<&Value>) -> Result<LayerColor, String> {
    let read = || {
        let m = obj(v?).filter(|m| m.len() == 1)?;
        match m.get("name") {
            Some(n) => full_text(Some(n)).map(LayerColor::Name),
            None => channels(m.get("rgba")).map(LayerColor::Rgba),
        }
    };
    read().ok_or_else(|| "a color is { name }, a design color, or { rgba }, four whole numbers from 0 to 255".to_owned())
}

/// Why `v` isn't a LayerColor, or null when it is one.
pub fn layer_color_problem(v: &Value) -> Option<String> {
    read_layer_color(Some(v)).err()
}

pub(crate) fn read_fill(v: Option<&Value>) -> Result<LayerFill, String> {
    let m = v.and_then(obj).ok_or("a fill is a color or a gradient")?;
    if m.get("kind").is_none() {
        return read_layer_color(v).map(LayerFill::Color);
    }
    let radial = one_of(m.get("kind"), &GRADIENTS).ok_or_else(|| format!("a gradient is 'linear' or 'radial', not {}", quoted(m.get("kind"))))?;
    if let Some((k, _)) = m.iter().find(|(k, _)| !["kind", "from", "to", "colors"].iter().any(|n| k == n)) {
        return Err(format!("a gradient is {{ kind, from, to, colors }}, with no {}", quoted_key(k)));
    }
    let (from, to) = plain_nums(m.get("from")).zip(plain_nums(m.get("to"))).ok_or("a gradient runs between two points, each [x, y, z] in feet")?;
    let Some([a, b]) = list(m.get("colors")) else { return Err("a gradient has two colors".to_owned()) };
    Ok(LayerFill::Gradient(Gradient { radial, from, to, colors: [read_layer_color(Some(a))?, read_layer_color(Some(b))?] }))
}

/// Why `v` isn't a fill (a LayerColor or a Gradient), or null when it is one.
pub fn fill_problem(v: &Value) -> Option<String> {
    read_fill(Some(v)).err()
}

pub(crate) fn read_mask(v: &Value) -> Result<LayerMask, String> {
    let what = || "a mask is { file, sha256? }, a PNG in the textures folder, { faces }, or { rules, noise?, faces? }".to_owned();
    let m = obj(v).ok_or_else(what)?;
    if m.get("rules").is_some() {
        return read_shape_mask(m).map(LayerMask::Shape);
    }
    if let Some(faces) = m.get("faces") {
        let faces = list(Some(faces)).filter(|_| m.len() == 1).ok_or_else(what)?;
        let read = |f: &Value| read_face(f).map_err(|why| format!("one of its mask's faces can't be read: {why}"));
        return Ok(LayerMask::Faces(faces.iter().map(read).collect::<Result<_, _>>()?));
    }
    let file = text(m.get("file")).filter(|f| is_plain_png(f) && !super::given::has_other_keys(m, &["file", "sha256"])).ok_or_else(what)?;
    Ok(LayerMask::File { file, sha256: read_hash_or_none(m.get("sha256")).ok_or_else(what)? })
}

/// A hash that may be left out; None for anything else.
fn read_hash_or_none(v: Option<&Value>) -> Option<Option<Text>> {
    match v {
        None | Some(Value::Undef) => Some(None),
        v => read_hash(v).map(Some),
    }
}

/// Why `v` isn't a LayerMask, or null when it is one.
pub fn mask_problem(v: &Value) -> Option<String> {
    read_mask(v).err()
}

const LAYER_KEYS: [&str; 13] = ["id", "name", "kind", "visible", "opacity", "blend", "mask", "file", "sha256", "fill", "strips", "text", "screen"];
const STACK_KEYS: [&str; 4] = ["size", "layers", "committed", "plannedBytes"];

/// A kind or a blend as a notice names it: by the name it has, in quotes, when that is text.
fn named_kind(what: &str, v: Option<&Value>) -> String {
    match full_text(v) {
        Some(t) => {
            let u = t.to_units();
            format!("its {what} is {}, which this version of Drydock doesn't know", stringify(&string_value(&u[..u.len().min(40)]), None))
        }
        None => format!("its {what} can't be read"),
    }
}

/// A layer this version can draw, or why it isn't one, as the user reads it. `size`: the stack's, when that can be read.
fn read_layer(v: &Value, size: Option<[u16; 2]>) -> Result<PaintLayer, String> {
    let m = obj(v).ok_or("nothing in it can be read")?;
    let id = full_text(m.get("id")).ok_or("it has no id")?;
    let name = text(m.get("name")).ok_or("its name can't be read")?;
    let kind = one_of(m.get("kind"), &LAYER_KINDS).ok_or_else(|| named_kind("kind", m.get("kind")))?;
    let visible = flag(m.get("visible")).ok_or("it doesn't say whether it is shown or hidden")?;
    let opacity = num(m.get("opacity")).filter(|x| (0.0..=1.0).contains(x)).ok_or("its opacity isn't a number from 0 to 1")? + 0.0;
    let blend = one_of(m.get("blend"), &BLENDS).ok_or_else(|| named_kind("blend", m.get("blend")))?;
    let mask = m.get("mask").map(read_mask).transpose().map_err(|_| "its mask is of a kind this version of Drydock doesn't know")?;
    let recipe = read_recipe(m, kind, size)?;
    let mut l = PaintLayer { id, name, kind, visible, opacity, blend, mask, file: None, sha256: None, fill: None, recipe, extra: rest(m, &LAYER_KEYS) };
    if l.recipe.is_some() {
        let drawn = ["file", "sha256", "fill"].iter().all(|k| m.get(k).is_none());
        return if drawn { Ok(l) } else { Err("it is drawn from its recipe, and names a picture or a fill as well".to_owned()) };
    }
    if kind == LayerKind::Fill {
        if m.get("file").is_some() || m.get("sha256").is_some() {
            return Err("a fill has no picture, and this one names one".to_owned());
        }
        l.fill = Some(read_fill(m.get("fill")).map_err(|_| "its fill is of a kind this version of Drydock doesn't know")?);
        return Ok(l);
    }
    if m.get("fill").is_some() {
        return Err(format!("{} layer has no fill, and this one does", if kind == LayerKind::Paint { "a paint" } else { "an image" }));
    }
    l.file = Some(text(m.get("file")).filter(is_plain_png).ok_or("its picture isn't a PNG file in the textures folder under a plain name")?);
    l.sha256 = read_hash_or_none(m.get("sha256")).ok_or("the checksum of its picture can't be read")?;
    Ok(l)
}

/// `v` with `f` run on every object in it, outermost first; None when `f` changes none.
pub(super) fn walk(v: &Value, f: &mut dyn FnMut(&Map) -> Option<Map>) -> Option<Value> {
    match v {
        Value::List(l) => {
            let new: Vec<Option<Value>> = l.iter().map(|x| walk(x, f)).collect();
            new.iter().any(Option::is_some).then(|| Value::List(new.into_iter().zip(l).map(|(n, x)| n.unwrap_or_else(|| x.clone())).collect()))
        }
        Value::Obj(m) => walk_map(m, f).map(Value::Obj),
        _ => None,
    }
}

fn walk_map(m: &Map, f: &mut dyn FnMut(&Map) -> Option<Map>) -> Option<Map> {
    let mut out = f(m);
    let inner: Vec<(Key, Value)> = out.as_ref().unwrap_or(m).iter().filter_map(|(k, x)| Some((k.clone(), walk(x, f)?))).collect();
    if !inner.is_empty() {
        let out = out.get_or_insert_with(|| m.clone());
        inner.into_iter().for_each(|(k, x)| drop(out.insert_key(k, x)));
    }
    out
}

/// The pictures a stack names, each once: its layers', those of trim strips, and its painted masks'. Of one kept as read, every plain PNG of the
/// textures folder a `file` names anywhere in it, so a copy of the design can take them along.
pub fn stack_files(s: &Arc<PaintStack>) -> Vec<Text> {
    let mut out = JsSet::new();
    if let Some(v) = &s.as_read {
        walk(v, &mut |o| {
            if let Some(file) = text(o.get("file")).filter(is_plain_png) {
                out.add(file);
            }
            None
        });
    }
    for l in &s.layers {
        named_by(l).for_each(|f| {
            out.add(f.clone());
        });
    }
    out.iter().cloned().collect()
}

/// The pictures a layer names; one that several of its strips show comes as often.
fn named_by(l: &PaintLayer) -> impl Iterator<Item = &Text> {
    l.file.iter().chain(l.recipe.iter().flat_map(Recipe::pictures).map(|p| &p.file)).chain(mask_file(l))
}

fn mask_file(l: &PaintLayer) -> Option<&Text> {
    match &l.mask {
        Some(LayerMask::File { file, .. }) => Some(file),
        _ => None,
    }
}

/// The picture file of a layer, or with `mask` of its painted mask.
pub fn layer_file_of(l: &PaintLayer, mask: bool) -> Option<Text> {
    if mask { mask_file(l).cloned() } else { l.file.clone() }
}

/// Each picture file the layers of `entry` name (those of trim strips and masks too), with the hash recorded for it: those of the stacks this version can use, each once.
pub fn layer_records(entry: Option<&Arc<SurfaceEntry>>) -> Vec<LayerRecordsResult> {
    let mut out = JsMap::new();
    let stacks = entry.and_then(|e| e.stacks.as_ref());
    for l in stacks.iter().flat_map(|s| s.values()).filter(|s| s.as_read.is_none()).flat_map(|s| &s.layers) {
        if let Some(f) = &l.file {
            out.set(f.clone(), l.sha256.clone());
        }
        for p in l.recipe.iter().flat_map(Recipe::pictures) {
            out.set(p.file.clone(), p.sha256.clone());
        }
        if let Some(LayerMask::File { file, sha256 }) = &l.mask {
            out.set(file.clone(), sha256.clone());
        }
    }
    out.into_entries().map(|(file, sha256)| LayerRecordsResult { file, sha256 }).collect()
}

/// The text the keys of a record make, one after another.
fn key_list(m: &Map) -> String {
    m.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>().join(", ")
}

/// Reads the `stacks` of a surface entry (`undefined` for none), saying in `notices` what it can't use. `named`: the files the
/// texture list names, in lower case; `name_of`: a stack's name for a notice. The whole value is in `kept` when it isn't a
/// set of stacks at all.
pub fn read_stacks(raw: &Value, named: &JsSet<Text>, name_of: &mut dyn FnMut(&Text) -> String, notices: &mut Vec<String>) -> ReadStacksResult {
    let mut stacks = Rec::new();
    if *raw == Value::Undef {
        return ReadStacksResult { stacks, kept: None };
    }
    let Some(raw_map) = obj(raw) else {
        notices.push("The design's paint layers can't be read. They are kept in the file as they are, and no texture can be edited in layers.".to_owned());
        return ReadStacksResult { stacks, kept: Some(raw.clone()) };
    };
    let mut taken: HashSet<Text> = named.iter().cloned().collect();
    for (id, v) in raw_map.iter() {
        let nothing = Map::new();
        let o = obj(v).unwrap_or(&nothing);
        let side = |x: &Value| is_int(Some(x), 1.0, f64::from(IMAGE_WRITE_LIMIT_PX)).map(|x| x as u16);
        let size = match list(o.get("size")) {
            Some([w, h]) => side(w).zip(side(h)).map(|(w, h)| [w, h]),
            _ => None,
        };
        let given = list(o.get("layers"));
        let committed = o.get("committed").map(|c| text(Some(c)));
        let planned_bytes = o.get("plannedBytes").map(|b| num(Some(b)).filter(|b| *b >= 0.0));
        let mut why = if obj(v).is_none() {
            Some("nothing in them can be read".to_owned())
        } else if size.is_none() {
            Some(format!("their size isn't a width and a height from 1 to {IMAGE_WRITE_LIMIT_PX} px"))
        } else if given.is_none() {
            Some("the list of layers can't be read".to_owned())
        } else if committed == Some(None) {
            Some("the mark of their last commit can't be read".to_owned())
        } else if planned_bytes == Some(None) {
            Some("the size planned for their sheet can't be read".to_owned())
        } else {
            None
        };
        let (mut layers, mut unused): (Vec<PaintLayer>, Vec<String>) = (vec![], vec![]);
        for (i, x) in given.unwrap_or(&[]).iter().enumerate() {
            let read = read_layer(x, size).and_then(|l| {
                // Several strips of one sheet may show one picture; no other two may.
                let strips: JsSet<&Text> = l.recipe.iter().flat_map(Recipe::pictures).map(|p| &p.file).collect();
                let files: Vec<&Text> = l.file.iter().chain(strips.iter().copied()).chain(mask_file(&l)).collect();
                let names: Vec<Text> = files.iter().map(|f| lower(f)).collect();
                if layers.iter().any(|e| e.id == l.id) {
                    return Err(format!("its id {} is used by an earlier one", quoted_key(&l.id)));
                }
                if let Some(k) = (0..files.len()).find(|k| taken.contains(&names[*k]) || names[..*k].contains(&names[*k])) {
                    return Err(format!("its file {} is used elsewhere on the texture list", files[k]));
                }
                taken.extend(names);
                Ok(l)
            });
            match read {
                Ok(l) => {
                    if let Some(extra) = &l.extra {
                        unused.push(format!("{}: {}", if l.name == "" { &l.id } else { &l.name }, key_list(extra)));
                    }
                    layers.push(l);
                }
                Err(bad) if why.is_none() => {
                    let name = obj(x).and_then(|x| full_text(x.get("name"))).map_or_else(String::new, |n| format!(" ({n})"));
                    why = Some(format!("layer {}{name} can't be used, as {bad}", i + 1));
                }
                Err(_) => {}
            }
        }
        let stack = if let Some(why) = why {
            notices.push(format!("The layers of {} can't be edited here: {why}. They are kept in the file as they are, and the texture shows its last committed sheet.", name_of(id)));
            PaintStack { size: size.unwrap_or([1, 1]), layers, committed: None, planned_bytes: None, as_read: Some(v.clone()), extra: None }
        } else {
            let extra = rest(o, &STACK_KEYS);
            if let Some(extra) = &extra {
                unused.insert(0, key_list(extra));
            }
            if !unused.is_empty() {
                notices.push(format!("The layers of {} have settings this version of Drydock doesn't use ({}). They are kept in the file as they are.", name_of(id), unused.join("; ")));
            }
            PaintStack { size: size.unwrap_or([1, 1]), layers, committed: committed.flatten(), planned_bytes: planned_bytes.flatten(), as_read: None, extra }
        };
        stacks.insert(id.clone(), Arc::new(stack));
    }
    ReadStacksResult { stacks, kept: None }
}

pub(crate) fn write_layer_color(c: &LayerColor) -> Value {
    match c {
        LayerColor::Name(n) => Out::new().put("name", text_value(n)).done(),
        LayerColor::Rgba(c) => Out::new().put("rgba", num_list(&c.map(f64::from))).done(),
    }
}

pub(crate) fn write_fill(f: &LayerFill) -> Value {
    match f {
        LayerFill::Color(c) => write_layer_color(c),
        LayerFill::Gradient(g) => {
            let colors = Value::List(g.colors.iter().map(write_layer_color).collect());
            Out::new().put("kind", word(g.radial, &GRADIENTS)).put("from", plain_num_list(&g.from)).put("to", plain_num_list(&g.to)).put("colors", colors).done()
        }
    }
}

pub(crate) fn write_mask(m: &LayerMask) -> Value {
    match m {
        LayerMask::File { file, sha256 } => Out::new().put("file", text_value(file)).maybe("sha256", sha256.as_ref().map(text_value)).done(),
        LayerMask::Faces(f) => Out::new().put("faces", Value::List(f.iter().map(write_face).collect())).done(),
        LayerMask::Shape(s) => write_shape_mask(s),
    }
}

/// A layer as the file keeps it.
pub(crate) fn write_layer(l: &PaintLayer) -> Value {
    let out = Out::over(&l.extra)
        .put("id", text_value(&l.id))
        .put("name", text_value(&l.name))
        .put("kind", word(l.kind, &LAYER_KINDS))
        .put("visible", Value::Bool(l.visible))
        .put("opacity", Value::Num(l.opacity + 0.0))
        .put("blend", word(l.blend, &BLENDS))
        .maybe("mask", l.mask.as_ref().map(write_mask))
        .maybe("file", l.file.as_ref().map(text_value))
        .maybe("sha256", l.sha256.as_ref().map(text_value))
        .maybe("fill", l.fill.as_ref().map(write_fill));
    match l.recipe.as_ref().map(write_recipe) {
        Some((k, v)) => out.put(k, v).done(),
        None => out.done(),
    }
}

/// A stack as the file keeps it: one that can't be used here as it was read.
pub fn write_stack(s: &Arc<PaintStack>) -> Value {
    if let Some(v) = &s.as_read {
        return v.clone();
    }
    Out::over(&s.extra)
        .put("size", num_list(&s.size.map(f64::from)))
        .put("layers", Value::List(s.layers.iter().map(write_layer).collect()))
        .maybe("committed", s.committed.as_ref().map(text_value))
        .maybe("plannedBytes", s.planned_bytes.map(Value::Num))
        .done()
}

/// Reads the design colors (`undefined` for none): the ones that are names to [r, g, b], each 0 to 255; the rest in `kept`, with a notice.
pub fn read_colors(raw: &Value, notices: &mut Vec<String>) -> ReadColorsResult {
    let mut colors = Rec::new();
    if *raw == Value::Undef {
        return ReadColorsResult { colors, kept: None };
    }
    let Some(m) = obj(raw) else {
        notices.push("The design colors can't be read. They are kept in the file as they are.".to_owned());
        return ReadColorsResult { colors, kept: Some(raw.clone()) };
    };
    let mut bad = Map::new();
    for (k, v) in m.iter() {
        match channels(Some(v)).filter(|_| is_full(k)) {
            Some(c) => colors.insert(k.clone(), c),
            None => drop(bad.insert_key(k.clone(), v.clone())),
        }
    }
    if bad.is_empty() {
        return ReadColorsResult { colors, kept: None };
    }
    let one = bad.len() == 1;
    let names = bad.iter().map(|(k, _)| quoted_key(k)).collect::<Vec<_>>().join(", ");
    let (what, are) = if one { ("A design color".to_owned(), "It is") } else { (format!("{} design colors", bad.len()), "They are") };
    notices.push(format!("{what} can't be used ({names}): each needs a red, a green and a blue, whole numbers from 0 to 255. {are} kept in the file as read."));
    ReadColorsResult { colors, kept: Some(Value::Obj(bad)) }
}

// ------------------------------------------------------------------ reading an entry

/// The stack of id `id`, or null.
pub fn stack_at(entry: &Arc<SurfaceEntry>, id: &Text) -> Option<Arc<PaintStack>> {
    entry.stacks.as_ref()?.get(id).cloned()
}

/// The stack texture `t` is painted in, or null for a texture with another source, or whose stack the list doesn't hold.
pub fn stack_of(entry: &Arc<SurfaceEntry>, t: &SurfaceTexture) -> Option<Arc<PaintStack>> {
    if let TextureSource::Stack(id) = &t.source { stack_at(entry, id) } else { None }
}

/// The pixels of layer file `file`, or null when they aren't loaded.
pub fn pixels_at(entry: &Arc<SurfaceEntry>, file: &Text) -> Option<Arc<Raster>> {
    entry.pixels.as_ref()?.get(file).cloned()
}

/// Why a new picture can't be kept in `files` (those left out aside), as a sentence, or null: one of them holds a layer or a mask of a texture of the list, as Windows compares names.
pub fn layer_file_taken(entry: &Arc<SurfaceEntry>, files: &[Option<Text>]) -> Option<Text> {
    let files: Vec<(&Text, Text)> = files.iter().flatten().map(|f| (f, lower(f))).collect();
    entry.textures.iter().find_map(|t| {
        let own: HashSet<Text> = stack_files(&stack_of(entry, t)?).iter().map(lower).collect();
        let (file, _) = files.iter().find(|(_, l)| own.contains(l))?;
        Some(format!("{file} holds a layer of {}, so a new picture can't use that name. Give its file another name.", t.name).into())
    })
}

/// Every picture file the entry names (sources, originals, unsaved images, layers, masks), in lower case, as Windows compares names.
pub fn files_named(entry: &Arc<SurfaceEntry>) -> JsSet<Text> {
    let mut out = JsSet::new();
    for t in entry.textures.iter() {
        if let TextureSource::File { file, original } = &t.source {
            [Some(file), original.as_ref()].into_iter().flatten().for_each(|f| {
                out.add(lower(f));
            });
        }
    }
    entry.unsaved.iter().flat_map(|u| u.iter()).for_each(|(f, _)| {
        out.add(lower(f));
    });
    entry.pixels.iter().flat_map(|p| p.iter()).for_each(|(f, _)| {
        out.add(lower(f));
    });
    entry.stacks.iter().flat_map(|s| s.values()).flat_map(stack_files).for_each(|f| {
        out.add(lower(&f));
    });
    out
}

/// A name for a new layer's file, '`<texture>`-layer-`<n>`.png', that `taken` (filesNamed) doesn't hold; it is added to `taken`.
pub fn new_layer_file(taken: &mut JsSet<String>, texture: &Text) -> Text {
    let odd = |c: char| c < ' ' || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*');
    let plain = texture.to_string().replace(odd, "_");
    let mut plain = plain.trim_start_matches(|c| c == '.' || is_js_whitespace(c));
    let without = plain.trim_end_matches(|c: char| c.is_ascii_digit());
    if without.len() < plain.len() {
        plain = without.strip_suffix("-layer-").unwrap_or(plain);
    }
    let name: String = plain.chars().take(80).collect();
    let name = name.trim_matches(is_js_whitespace);
    let name = if name.is_empty() { "texture" } else { name };
    // "Con.1-layer-1" is a Windows device too: it goes by what comes before the first dot.
    let base = if is_device_name(&format!("{name}-layer-1")) { format!("_{name}") } else { name.to_owned() };
    let mut n = 1u64;
    loop {
        let file = format!("textures/{base}-layer-{n}.png");
        if taken.add(to_lower_case(&file)) {
            return file.into();
        }
        n += 1;
    }
}

/// `entry` with stack `id` set to `s` and `pixels` added, and the pixels of files no stack names anymore let go.
pub fn with_stack(entry: &Arc<SurfaceEntry>, id: &Text, s: &Arc<PaintStack>, pixels: Option<&Rec<Arc<Raster>>>) -> Arc<SurfaceEntry> {
    let mut stacks = entry.stacks.as_deref().cloned().unwrap_or_default();
    stacks.insert(id.clone(), s.clone());
    let named: HashSet<Text> = stacks.values().flat_map(stack_files).collect();
    let kept: Rec<Arc<Raster>> = entry.pixels.iter().flat_map(|p| p.iter()).chain(pixels.into_iter().flat_map(|p| p.iter())).filter(|(f, _)| named.contains(f)).map(|(f, r)| (f.clone(), r.clone())).collect();
    Arc::new(SurfaceEntry { stacks: Some(Arc::new(stacks)), pixels: (!kept.is_empty()).then(|| Arc::new(kept)), ..(**entry).clone() })
}

/// `entry` with every layer `f` changes replaced, and of a stack kept as read the layers it was read with too, which are the
/// file's own values and go through `raw`; None when they change none.
fn map_layers(entry: &SurfaceEntry, f: &mut dyn FnMut(&PaintLayer) -> Option<PaintLayer>, raw: &mut dyn FnMut(&Map) -> Option<Map>) -> Option<SurfaceEntry> {
    let was = entry.stacks.as_ref()?;
    let mut stacks: Option<Rec<Arc<PaintStack>>> = None;
    for (id, s) in was.iter() {
        let layers: Vec<Option<PaintLayer>> = s.layers.iter().map(&mut *f).collect();
        let as_read = s.as_read.as_ref().and_then(obj).and_then(|o| {
            let read = list(o.get("layers"))?;
            let new: Vec<Option<Map>> = read.iter().map(|x| raw(obj(x)?)).collect();
            new.iter().any(Option::is_some).then(|| {
                let mut o = o.clone();
                o.insert("layers".to_owned(), Value::List(new.into_iter().zip(read).map(|(n, x)| n.map_or_else(|| x.clone(), Value::Obj)).collect()));
                Value::Obj(o)
            })
        });
        if as_read.is_none() && layers.iter().all(Option::is_none) {
            continue;
        }
        let layers = layers.into_iter().zip(&s.layers).map(|(n, l)| n.unwrap_or_else(|| l.clone())).collect();
        let new = PaintStack { layers, as_read: as_read.or_else(|| s.as_read.clone()), ..(**s).clone() };
        stacks.get_or_insert_with(|| (**was).clone()).insert(id.clone(), Arc::new(new));
    }
    stacks.map(|s| SurfaceEntry { stacks: Some(Arc::new(s)), ..entry.clone() })
}

/// `entry` with the layer and font files `files` names (old path to the new one, and the hash of what is on disk there when known) renamed in every stack and own screen style, and their pixels kept under the new name; `entry` itself when it names none of them.
pub fn rename_layer_files(entry: &Arc<SurfaceEntry>, files: &Rec<RenameLayerFilesFiles>) -> Arc<SurfaceEntry> {
    // The new file and hash, None when they are what it has.
    let renamed = |file: &Text, hash: Option<&Text>| -> Option<(Text, Option<Text>)> {
        let to = files.get(file)?;
        let same = to.file == *file && (to.sha256.is_none() || to.sha256.as_ref() == hash);
        (!same).then(|| (to.file.clone(), to.sha256.clone().or_else(|| hash.cloned())))
    };
    let mut own = |o: &Map| -> Option<Map> {
        let to = files.get(&text(o.get("file"))?)?;
        let hash = to.sha256.as_ref().map(text_value);
        if text(o.get("file")).as_ref() == Some(&to.file) && (hash.is_none() || hash.as_ref() == o.get("sha256")) {
            return None;
        }
        let mut o = o.clone();
        o.insert("file".to_owned(), text_value(&to.file));
        hash.into_iter().for_each(|h| drop(o.insert("sha256".to_owned(), h)));
        Some(o)
    };
    let mut own_extra = own;
    let mut layer = |l: &PaintLayer| -> Option<PaintLayer> {
        let picture = l.file.as_ref().and_then(|f| renamed(f, l.sha256.as_ref()));
        let mask = match &l.mask {
            Some(LayerMask::File { file, sha256 }) => renamed(file, sha256.as_ref()),
            _ => None,
        };
        let extra = l.extra.as_ref().and_then(|x| walk_map(x, &mut own_extra));
        let recipe = l.recipe.as_ref().and_then(|r| r.renamed(&renamed));
        if picture.is_none() && mask.is_none() && extra.is_none() && recipe.is_none() {
            return None;
        }
        let mut l = l.clone();
        if let Some((file, sha256)) = picture {
            (l.file, l.sha256) = (Some(file), sha256);
        }
        if let Some((file, sha256)) = mask {
            l.mask = Some(LayerMask::File { file, sha256 });
        }
        if let Some(x) = extra {
            l.extra = Some(Arc::new(x));
        }
        l.recipe = recipe.or(l.recipe);
        Some(l)
    };
    let next = map_layers(entry, &mut layer, &mut |l| walk_map(l, &mut own));
    // The fonts of own screen styles.
    let style = |s: &OwnScreenStyle| renamed_font(&s.font, &renamed).map(|font| OwnScreenStyle { font, ..s.clone() });
    let next = match &entry.screen_styles {
        Some(all) if all.values().any(|s| style(s).is_some()) => {
            let all = all.iter().map(|(k, s)| (k.clone(), style(s).unwrap_or_else(|| s.clone()))).collect();
            Some(SurfaceEntry { screen_styles: Some(Arc::new(all)), ..next.unwrap_or_else(|| (**entry).clone()) })
        }
        _ => next,
    };
    let moved = |f: &Text| files.get(f).is_some_and(|to| to.file != *f);
    let pixels = entry.pixels.as_ref().filter(|p| p.iter().any(|(f, _)| moved(f)));
    let Some(pixels) = pixels else { return next.map_or_else(|| entry.clone(), Arc::new) };
    let pixels = pixels.iter().map(|(f, r)| (files.get(f).map_or_else(|| f.clone(), |to| to.file.clone()), r.clone())).collect();
    Arc::new(SurfaceEntry { pixels: Some(Arc::new(pixels)), ..next.unwrap_or_else(|| (**entry).clone()) })
}

/// `entry` with every face of a face-set mask that `f` changes replaced, one of a stack kept as read too; `entry` itself when it changes none.
pub fn map_mask_faces(entry: &Arc<SurfaceEntry>, f: &mut dyn FnMut(&FaceOwn) -> FaceOwn) -> Arc<SurfaceEntry> {
    filter_mask_faces(entry, &mut |x| Some(f(x)))
}

/// The same, where a face `f` gives nothing for leaves its mask. A mask left with no face shows nowhere, as one whose faces are all gone does.
pub(crate) fn filter_mask_faces(entry: &Arc<SurfaceEntry>, f: &mut dyn FnMut(&FaceOwn) -> Option<FaceOwn>) -> Arc<SurfaceEntry> {
    let f = std::cell::RefCell::new(f);
    let mut layer = |l: &PaintLayer| {
        let mask = l.mask.as_ref()?;
        let was = mask.faces()?;
        let new: Vec<FaceOwn> = was.iter().filter_map(|x| (*f.borrow_mut())(x)).collect();
        (new != *was).then(|| PaintLayer { mask: Some(mask.with_faces(new)), ..l.clone() })
    };
    let mut raw = |l: &Map| {
        let m = obj(l.get("mask")?)?;
        let was = list(m.get("faces"))?;
        let mut changed = false;
        let mut new = Vec::with_capacity(was.len());
        for x in was {
            let Ok(face) = read_face(x) else {
                new.push(x.clone());
                continue;
            };
            let to = (*f.borrow_mut())(&face);
            let stays = to.as_ref() == Some(&face);
            changed |= !stays;
            new.extend(to.map(|to| if stays { x.clone() } else { write_face(&to) }));
        }
        changed.then(|| {
            let (mut l, mut m) = (l.clone(), m.clone());
            m.insert("faces".to_owned(), Value::List(new));
            l.insert("mask".to_owned(), Value::Obj(m));
            l
        })
    };
    map_layers(entry, &mut layer, &mut raw).map_or_else(|| entry.clone(), Arc::new)
}

/// `entry` with what its layers say in feet taken along when the whole ship goes by `m`: the two points of every gradient
/// fill, and the distances, heights and directions of the masks by shape; `entry` itself when it has none.
pub fn move_layers(entry: &Arc<SurfaceEntry>, m: &Mat4) -> Arc<SurfaceEntry> {
    let moved = |g: &Gradient| LayerFill::Gradient(Gradient { from: apply_point(m, &g.from), to: apply_point(m, &g.to), ..g.clone() });
    let mut layer = |l: &PaintLayer| {
        let fill = if let Some(LayerFill::Gradient(g)) = &l.fill { Some(moved(g)) } else { None };
        let mask = if let Some(LayerMask::Shape(s)) = &l.mask { Some(LayerMask::Shape(moved_mask(s, m))) } else { None };
        (fill.is_some() || mask.is_some()).then(|| PaintLayer { fill: fill.or_else(|| l.fill.clone()), mask: mask.or_else(|| l.mask.clone()), ..l.clone() })
    };
    let mut raw = |l: &Map| {
        let fill = if let Ok(LayerFill::Gradient(g)) = read_fill(l.get("fill")) { Some(write_fill(&moved(&g))) } else { None };
        let mask = if let Some(Ok(LayerMask::Shape(s))) = l.get("mask").map(read_mask) { Some(write_mask(&LayerMask::Shape(moved_mask(&s, m)))) } else { None };
        (fill.is_some() || mask.is_some()).then(|| {
            let mut l = l.clone();
            fill.into_iter().for_each(|f| drop(l.insert("fill".to_owned(), f)));
            mask.into_iter().for_each(|x| drop(l.insert("mask".to_owned(), x)));
            l
        })
    };
    map_layers(entry, &mut layer, &mut raw).map_or_else(|| entry.clone(), Arc::new)
}

/// The design colors as the file keeps them, over the ones that couldn't be used.
pub(super) fn write_colors(kept: Option<&Map>, colors: &Rec<[u8; 3]>) -> Value {
    Value::Obj(record(kept, colors, |c| num_list(&c.map(f64::from))))
}
