// SPDX-License-Identifier: MIT
//! The texture list, whole companions and files read by a host, from the plain values the oracle has them as and back; and
//! texture edits on a design with its companion.
//!
//! - `harness.surfaceEdit`: `[design, companion, { op, args }]`, the edit applied to a document of the two: the design, what
//!   it says changed, its name in the history, the companion's text, and the layers' pixels, which no text holds. The op
//!   `commitSheets` is the core's own, which the host runs after an edit.
//!
//! These are functions of their own, not `Plain` impls: api/bind/u5a5.rs has those of the texture list for its unit.

use super::common::design;
use crate::api::plain_companion::Js;
use super::format::{at, field, map, raw, word, wrong, Res};
use super::common::event;
use crate::companion::text::write_companion;
use crate::companion::{PaintStack, Raster, Rec, SurfaceEntry, SurfaceTexture};
use crate::format::view::{object, or_undef, text, whole_design};
use crate::js::map::JsMap;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Budget, Command, Cx, Edit};
use crate::model::op_table::Side;
use crate::ops::Ops;
use crate::texture::paint::commit::CommitSheets;
use crate::texture::surface_state::SurfaceSources;
use crate::wire::Value;
use std::sync::Arc;

type Pixels = Rec<Arc<Raster>>;

pub(super) fn pixels_value(p: &Pixels) -> Value {
    p.js()
}

/// A texture list as the oracle holds it in memory, both ways. Not by the core's reader of files: an edit can leave a mark
/// there that a file's reader turns away (a face whose corners are on two places), and -0, which no file keeps.
pub(super) fn entry_of(v: &Value) -> Res<Arc<SurfaceEntry>> {
    Js::of(v)
}
pub(super) fn entry_value(e: &Arc<SurfaceEntry>) -> Value {
    e.js()
}
/// A texture of the list, by the one given whole.
pub(super) fn texture_of(e: &SurfaceEntry, v: &Value) -> Res<SurfaceTexture> {
    let id = word(field(map(v)?, "id"))?;
    e.textures.iter().find(|t| t.id.to_units() == *id.encode_utf16().collect::<Vec<_>>()).cloned().map_or_else(|| wrong("a texture of the list"), Ok)
}
/// The stack that a texture is painted in.
pub(super) fn stack_of(e: &SurfaceEntry, id: &str) -> Res<Arc<PaintStack>> {
    let s = e.stacks.as_ref().and_then(|s| s.iter().find(|(k, _)| k.as_str() == Some(id)).map(|(_, s)| s.clone()));
    s.map_or_else(|| wrong("a stack of the list"), Ok)
}

pub(super) use crate::api::plain_companion::companion;

/// Files a host read, by the texture's id: a Map, or nothing.
pub(super) fn sources_of(v: &Value) -> Res<SurfaceSources> {
    match v {
        Value::Undef => Ok(JsMap::default()),
        Value::Map(l) => l.iter().map(|(k, b)| Ok((word(k)?.to_owned(), raw(b)?.to_vec()))).collect(),
        _ => wrong("a map of files"),
    }
}

fn surface_edit(a: &[Value]) -> Res<Value> {
    let given = at(a, 2);
    let e = if word(field(map(given)?, "op"))? == "commitSheets" { Edit::internal(Arc::new(CommitSheets { only: None })) } else { Edit::read(given.clone(), Side::Design, &mut Budget::default())? };
    let mut doc = DesignDocument::new(design(a, 0)?, Some(companion(a, 1)?))?;
    let told = doc.apply(&Command::one(e), Who::USER, &mut Cx::default())?.event;
    let c = doc.companion();
    Ok(object([
        ("design", whole_design(doc.design())?),
        ("change", event(&told)),
        ("label", or_undef(doc.undo_label(), |l| text(&**l))),
        ("companionText", write_companion(c)?.js()),
        ("pixels", c.surface.as_ref().and_then(|s| s.pixels.as_ref()).map_or(Value::Undef, |p| pixels_value(p))),
        ("unsaved", c.surface.as_ref().map_or(Value::Undef, |s| field_of(&entry_value(s), "unsaved"))),
    ]))
}
fn field_of(v: &Value, k: &str) -> Value {
    if let Value::Obj(m) = v { field(m, k).clone() } else { Value::Undef }
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops, "harness.surfaceEdit" => |a| surface_edit(a));
}
