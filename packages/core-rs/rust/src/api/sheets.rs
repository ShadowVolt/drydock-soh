// SPDX-License-Identifier: MIT
//! The questions on sheets, marks and panel lines (texture/sheets/SHEETS.md) as the api answers them. packages/core-rs/src/api/sheets.ts
//! has the names and the shapes: a field changed here is changed there. The TypeScript core never had them, so the harness sees none.

use super::bind::u5a7::selected;
use super::plain_companion::{companion, Js};
use super::plain_in::{at, design_of, Res};
use super::plain_out::{plain, plain_names, Plain};
use crate::build::marks::{self, MarkSpec, MarkSpot, MarkWhy};
use crate::build::panel_lines::{self, LineLook, LinesPreview};
use crate::companion::surface_paint::stack_of;
use crate::companion::surface_sheets::{font_files as files_of, only, write_ship_outline, FontFile, OutlineView};
use crate::companion::surface_trim::write_trim_bands;
use crate::companion::{Depth, Text};
use crate::format::errors::SohError;
use crate::format::view::bytes;
use crate::model::args::{field, FromValue};
use crate::texture::image::PngOptions;
use crate::texture::paint::stamp;
use crate::texture::sheets::given::{read_line_input, read_line_look, LINE_LOOK_KEYS};
use crate::texture::sheets::bands::{self, OnStrips, Placement, TrimInfo, TrimKind, TrimStripInfo};
use crate::texture::sheets::best::{self, BestOptions, BestStrips, StripUse};
use crate::texture::sheets::map_strip::{self, Lay, MapStripOptions, StripScale, TooTall};
use crate::texture::sheets::propose::{self, ProposedFrom};
use crate::texture::sheets::trim_use::{self, FaceKind, KindArea, Laid, PlaceUse, RoomArea, TrimUse, UseFrom};
use crate::texture::sheets::{new_sheet, render_texture};
use crate::texture::surface_state::{option_sources, SurfaceSources};
use crate::texture::uv::{given_selection, UvSelection};
use crate::wire::Value;

impl Plain for UvSelection {
    fn out(&self) -> Value {
        selected(self)
    }
    fn read(v: &Value) -> Res<Self> {
        Self::from_value(v, "faces")
    }
}
plain_names!(MarkWhy, TrimKind, ProposedFrom, Lay, FaceKind, UseFrom);
plain! {
    MarkSpot { why, corners, faces, fits_ft, stretch, over }
    LinesPreview { runs, problem }
    FontFile { file, sha256 }
    TrimStripInfo { id, name, kind, rect, height_ft, width_ft, faces, off }
    TrimInfo { drawn, size, px_per_ft, strips, problem }
    OnStrips { faces, texture, strip }
    StripScale { along, across, up }
    Placement { texture, strip, lay, flip, turn, scale }
    TooTall { strip_ft, tallest_ft, faces }
    StripUse { strip, faces }
    BestStrips { faces, strips, none, textured, pinned, others }
    KindArea { kind, area }
    RoomArea { room, area }
    Laid { true_size, even, stretched }
    PlaceUse { id, name, kind, rect, faces, parts, doors, area, kinds, rooms, laid, across, flat, scale }
    TrimUse { from, sheet, drawn, size, px_per_ft, faces, parts, area, places, rooms, unused, problem, face_rows, stored_rows, edge_at, edge_uv, edge_of }
}

/// A reason as a refusal; api.call puts the function's name before it.
fn refused(why: impl std::fmt::Display) -> SohError {
    SohError::new(format!("{why}."))
}

/// An options object's fields, none when it is left out.
fn options<'a>(v: &'a Value, keys: &[&str], form: &str) -> Res<Option<&'a crate::js::json::Map>> {
    if matches!(v, Value::Undef | Value::Null) { Ok(None) } else { only(v, keys, form).map(Some).map_err(refused) }
}

pub fn ship_outline(a: Vec<Value>) -> Res<Value> {
    let view = if let Value::Str(s) = at(&a, 1) { OutlineView::from_name(s) } else { None };
    let view = view.ok_or_else(|| refused("the view is 'top', 'side' or 'front'"))?;
    Ok(write_ship_outline(&new_sheet::ship_outline(&design_of(at(&a, 0))?, view)?))
}

/// Null for a texture or a layer that isn't there, and for a texture without layers this version can use.
pub fn layer_stamp(a: Vec<Value>) -> Res<Value> {
    let c = companion(&a, 0)?;
    let (texture, layer) = (Text::of(at(&a, 1))?, Text::of(at(&a, 2))?);
    let Some(entry) = &c.surface else { return Ok(Value::Null) };
    let stack = entry.textures.iter().find(|t| t.id == texture).and_then(|t| stack_of(entry, t));
    let Some(s) = stack.filter(|s| s.as_read.is_none()) else { return Ok(Value::Null) };
    s.layers.iter().find(|l| l.id == layer).map_or(Ok(Value::Null), |l| Ok(stamp::layer_stamp(entry, &s, l)?.out()))
}

pub fn render_texture(a: Vec<Value>) -> Res<Value> {
    let o = options(at(&a, 3), &["as", "layers"], "the options are { as?, layers? }")?;
    let field = |k: &str| o.and_then(|m| m.get(k)).filter(|v| !matches!(v, Value::Undef | Value::Null));
    let game = match field("as") {
        None => false,
        Some(Value::Str(s)) if s == "source" => false,
        Some(Value::Str(s)) if s == "game" => true,
        Some(_) => return Err(refused("as is 'source' or 'game'")),
    };
    let layers = field("layers").map(Vec::<Text>::read).transpose().map_err(|_| refused("layers is a list of layer ids, like layer-2"))?;
    if game && layers.is_some() {
        return Err(refused("the game's own sheet has no layers, so give layers only with as: 'source'"));
    }
    let img = render_texture::render_texture(&design_of(at(&a, 0))?, &companion(&a, 1)?, &Text::of(at(&a, 2))?, game, layers.as_deref())?;
    Ok(bytes(&img.to_png(&PngOptions { depth: Some(Depth::ThirtyTwo), ..PngOptions::default() })?))
}

fn mark(v: &Value) -> Res<(MarkSpec, Option<SurfaceSources>)> {
    marks::read_mark(v).map_err(refused)
}
pub fn mark_spot(a: Vec<Value>) -> Res<Value> {
    let (m, sources) = mark(at(&a, 2))?;
    Ok(marks::mark_spot(&design_of(at(&a, 0))?, &companion(&a, 1)?, &m, sources.as_ref())?.out())
}
pub fn flat_areas(a: Vec<Value>) -> Res<Value> {
    let (m, sources) = mark(at(&a, 2))?;
    Ok(marks::flat_areas(&design_of(at(&a, 0))?, &companion(&a, 1)?, &m, sources.as_ref())?.out())
}

pub fn preview_panel_lines(a: Vec<Value>) -> Res<Value> {
    let lines = read_line_input(at(&a, 2)).map_err(refused)?;
    let look = options(at(&a, 3), &LINE_LOOK_KEYS, "the options are { inkFt?, opacity?, color?, mirror? }")?;
    let look = look.map_or_else(|| Ok(LineLook::default()), |m| read_line_look(m).map_err(refused))?;
    Ok(panel_lines::preview_panel_lines(&design_of(at(&a, 0))?, &companion(&a, 1)?, &lines, &look)?.out())
}

pub fn font_files(a: Vec<Value>) -> Res<Value> {
    Ok(companion(&a, 0)?.surface.as_ref().map_or_else(Vec::new, |e| files_of(e)).out())
}

/// Faces as an edit takes them.
fn faces_in(v: &Value) -> Vec<UvSelection> {
    given_selection(Some(v.clone()))
}
fn typed<T: FromValue + Default>(v: &Value, name: &str) -> Res<T> {
    if matches!(v, Value::Undef | Value::Null) { Ok(T::default()) } else { T::from_value(v, name) }
}

pub fn trim_of(a: Vec<Value>) -> Res<Value> {
    Ok(bands::trim_of(&design_of(at(&a, 0))?, &companion(&a, 1)?, &Text::of(at(&a, 2))?)?.out())
}
pub fn strips_of_faces(a: Vec<Value>) -> Res<Value> {
    Ok(bands::strips_of_faces(&design_of(at(&a, 0))?, &companion(&a, 1)?, &faces_in(at(&a, 2)))?.out())
}
pub fn propose_trim(a: Vec<Value>) -> Res<Value> {
    let o = options(at(&a, 3), &["from", "sources"], "the options are { from?, sources? }")?;
    let from = match o.and_then(|m| field(m, "from")) {
        None => None,
        Some(Value::Str(s)) => Some(ProposedFrom::from_name(s).ok_or_else(|| refused("from is 'faces' or 'picture'"))?),
        Some(_) => return Err(refused("from is 'faces' or 'picture'")),
    };
    let sources = o.map(|m| option_sources(m, "opts")).transpose()?.flatten().unwrap_or_default();
    let p = propose::propose_trim(&design_of(at(&a, 0))?, &companion(&a, 1)?, &Text::of(at(&a, 2))?, from, &sources)?;
    let mut m = crate::js::json::Map::new();
    m.insert("from".to_owned(), p.from.out());
    m.insert("bands".to_owned(), write_trim_bands(&p.bands));
    for (k, n) in [("faces", p.faces), ("used", p.used), ("across", p.across), ("tiled", p.tiled)] {
        m.insert(k.to_owned(), n.out());
    }
    Ok(Value::Obj(m))
}
pub fn trim_use(a: Vec<Value>) -> Res<Value> {
    Ok(trim_use::trim_use(&design_of(at(&a, 0))?, &companion(&a, 1)?, &Text::of(at(&a, 2))?)?.out())
}
pub fn strip_run(a: Vec<Value>) -> Res<Value> {
    Ok(best::strip_run(&design_of(at(&a, 0))?, &companion(&a, 1)?, &faces_in(at(&a, 2)))?.out())
}
pub fn too_tall(a: Vec<Value>) -> Res<Value> {
    let o: MapStripOptions = typed(at(&a, 5), "opts")?;
    Ok(map_strip::too_tall(&design_of(at(&a, 0))?, &companion(&a, 1)?, &faces_in(at(&a, 2)), &Text::of(at(&a, 3))?, &Text::of(at(&a, 4))?, &o)?.out())
}
pub fn best_strips(a: Vec<Value>) -> Res<Value> {
    let o: BestOptions = typed(at(&a, 4), "opts")?;
    Ok(best::best_strips(&design_of(at(&a, 0))?, &companion(&a, 1)?, &faces_in(at(&a, 2)), &Text::of(at(&a, 3))?, &o)?.out())
}
pub fn placement_of(a: Vec<Value>) -> Res<Value> {
    Ok(bands::placement_of(&design_of(at(&a, 0))?, &companion(&a, 1)?, &UvSelection::from_value(at(&a, 2), "face")?)?.out())
}
