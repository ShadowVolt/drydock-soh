// SPDX-License-Identifier: MIT
//! The api's functions on textures painted in layers (core/src/api/index.ts, from `whyNoLayers` on): each reads its arguments
//! and asks the companion's texture list. The table in ops/call.rs has checked the design and the companion.

use super::bind::u5a5::{laid_value, layer_bytes, layers_read};
use super::plain_companion::{companion, Js};
use super::plain_in::{at, design_of, field, float, list, map, word, Res};
use super::plain_out::Plain;
use crate::companion::surface::misplaced_stacks;
use crate::companion::surface_paint::{self, read_mask, stack_files};
use crate::companion::surface_uv::mark_of;
use crate::companion::{MeshRef, SurfaceEntry, SurfaceTexture, Text, TextureSource};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::format::view::{num, object, text};
use crate::js::map::{JsMap, JsSet};
use crate::model::args::is_int;
use crate::texture::looks::all_faces;
use crate::texture::paint::commit::due_commits;
use crate::texture::paint::files::{older_sheets as older, read_layers, ReadLayersO, ReadLayersOf};
use crate::texture::paint::flatten::{self, laid_layers, layer_trouble, LaidAsIf};
use crate::texture::paint::stamp::{needs_commit, warm_stamps};
use crate::texture::surface_state::gutter_box;
use crate::texture::uv::{given_selection, resolve_selection};
use crate::wire::Value;
use std::sync::Arc;

type List = Option<Arc<SurfaceEntry>>;

/// The texture list of the companion at argument `i`.
fn list_of(a: &[Value], i: usize) -> Res<List> {
    Ok(companion(a, i)?.surface.clone())
}
/// The texture of the list that argument `i` names; None for one it doesn't have.
fn texture<'e>(e: &'e List, a: &[Value], i: usize) -> Option<(&'e Arc<SurfaceEntry>, &'e SurfaceTexture)> {
    let (e, id) = (e.as_ref()?, Text::of(at(a, i)).ok()?);
    e.textures.iter().find(|t| t.id == id).map(|t| (e, t))
}

pub fn layer_files(a: Vec<Value>) -> Res<Value> {
    let entry = list_of(&a, 0)?;
    let stacks = entry.iter().flat_map(|e| &e.stacks).flat_map(|s| s.values());
    let files: JsSet<Text> = stacks.flat_map(stack_files).collect();
    Ok(Value::List(files.iter().map(Js::js).collect()))
}

/// The ids of the textures whose sheet is out of date with its layers.
fn uncommitted(d: &Arc<Design>, entry: &List) -> Res<Vec<Text>> {
    let Some(e) = entry.as_ref().filter(|e| e.stacks.is_some()) else { return Ok(vec![]) };
    let mut out = vec![];
    for t in e.textures.iter() {
        if needs_commit(d, e, t)? {
            out.push(t.id.clone());
        }
    }
    Ok(out)
}
pub fn uncommitted_textures(a: Vec<Value>) -> Res<Value> {
    Ok(Value::List(uncommitted(&design_of(&a[0])?, &list_of(&a, 1)?)?.iter().map(Js::js).collect()))
}
/// Whether any sheet is out of date with its layers, one that can't be committed too.
pub fn any_uncommitted(d: &Arc<Design>, entry: Option<&Arc<SurfaceEntry>>) -> Res<bool> {
    let Some(e) = entry.filter(|e| e.stacks.is_some()) else { return Ok(false) };
    for t in e.textures.iter() {
        if needs_commit(d, e, t)? {
            return Ok(true);
        }
    }
    Ok(false)
}
pub fn has_uncommitted(a: Vec<Value>) -> Res<Value> {
    any_uncommitted(&design_of(&a[0])?, list_of(&a, 1)?.as_ref()).map(Value::Bool)
}
pub fn commit_due(a: Vec<Value>) -> Res<Value> {
    let (d, entry) = (design_of(&a[0])?, list_of(&a, 1)?);
    Ok(Value::Bool(match texture(&entry, &a, 2) {
        Some((e, t)) if e.stacks.is_some() => needs_commit(&d, e, t)?,
        _ => false,
    }))
}
/// The one edit that commits every sheet that is due, or none.
pub fn commit_all(a: Vec<Value>) -> Res<Value> {
    let due = due_commits(&design_of(&a[0])?, &*companion(&a, 1)?)?;
    Ok(Value::List(if due.is_empty() { vec![] } else { vec![object([("op", text("commitTextures")), ("args", Value::List(vec![]))])] }))
}
pub fn warm_commit_check(a: Vec<Value>) -> Res<Value> {
    let tiles = float(&a[1])?;
    Ok(Value::Bool(list_of(&a, 0)?.is_none_or(|e| warm_stamps(&e, tiles))))
}

pub fn gutter(a: Vec<Value>) -> Res<Value> {
    Ok(texture(&list_of(&a, 0)?, &a, 1).and_then(|(e, t)| gutter_box(e, t)).out())
}
pub fn troubled_layers(a: Vec<Value>) -> Res<Value> {
    let trouble = texture(&list_of(&a, 0)?, &a, 1).and_then(|(e, t)| if let TextureSource::Stack(id) = &t.source { layer_trouble(e, &id.to_string()) } else { None });
    Ok(trouble.out())
}
pub fn laid(a: Vec<Value>) -> Res<Value> {
    let have: Option<String> = Plain::read(at(&a, 3))?;
    let (d, entry) = (design_of(&a[0])?, list_of(&a, 1)?);
    let Some((e, t)) = texture(&entry, &a, 2) else { return Ok(Value::Null) };
    Ok(laid_value(laid_layers(e, &d, t, have.as_deref(), as_if(at(&a, 4))?.as_ref())?.as_ref()))
}
/// `{ layer, mask, size? }`: a mask as if it were set.
fn as_if(v: &Value) -> Res<Option<LaidAsIf>> {
    let Value::Obj(m) = v else { return Ok(None) };
    let refuse = |why: String| SohError::new(format!("the mask to lay out: {why}"));
    let mask = match field(m, "mask") {
        Value::Undef | Value::Null => None,
        v => Some(read_mask(v).map_err(refuse)?),
    };
    let size = match field(m, "size") {
        Value::Undef | Value::Null => None,
        v => {
            let side = |v: &Value| is_int(Some(v), 1.0, f64::from(IMAGE_WRITE_LIMIT_PX)).map(|x| x as u32);
            let size = if let Value::List(l) = v { if let [w, h] = &l[..] { side(w).zip(side(h)) } else { None } } else { None };
            Some(size.map(|(w, h)| [w, h]).ok_or_else(|| refuse(format!("its size is [width, height], from 1 to {IMAGE_WRITE_LIMIT_PX} px")))?)
        }
    };
    Ok(Some(LaidAsIf { layer: Text::of(field(m, "layer"))?, mask, size }))
}
/// Faces as the companion names them, by their corners: for the `faces` of a mask.
pub fn face_marks(a: Vec<Value>) -> Res<Value> {
    let d = design_of(&a[0])?;
    let mut out = vec![];
    for m in resolve_selection(&d, &all_faces(&given_selection(Some(at(&a, 1).clone()))), "faceMarks")? {
        // A sliver the file can't name is left out: it has no area to show anything on.
        out.extend(m.picked.iter().filter_map(|f| mark_of(MeshRef { part: m.part, state: m.state }, (&m.faces, *f))));
    }
    Ok(out.js())
}
pub fn lay_step(a: Vec<Value>) -> Res<Value> {
    let mask = as_if(at(&a, 3))?;
    let (d, entry) = (design_of(&a[0])?, list_of(&a, 1)?);
    let (done, of) = texture(&entry, &a, 2).map_or(Ok((1.0, 1.0)), |(e, t)| flatten::lay_step(e, &d, t, mask.as_ref()))?;
    Ok(object([("done", num(done)), ("of", num(of))]))
}
pub fn misplaced_layers(a: Vec<Value>) -> Res<Value> {
    let (d, entry) = (design_of(&a[0])?, list_of(&a, 1)?);
    let found = entry.map_or(Ok(vec![]), |e| misplaced_stacks(&d, &e))?;
    Ok(Value::List(found.iter().map(|x| object([("texture", x.texture.js()), ("name", x.name.js()), ("slot", num(x.slot)), ("why", x.why.out())])).collect()))
}

pub fn layer_records(a: Vec<Value>) -> Res<Value> {
    Ok(surface_paint::layer_records(list_of(&a, 0)?.as_ref()).js())
}
/// The companion, or those of every state of a history, with what the host read of each file.
pub fn read_layer_files(a: Vec<Value>) -> Res<Value> {
    let all = if let Value::List(l) = at(&a, 0) { &l[..] } else { &a[..1.min(a.len())] };
    let of = (0..all.len()).map(|i| list_of(all, i)).collect::<Res<Vec<_>>>()?;
    let files: JsMap<String, _> = map(at(&a, 1))?.iter().map(|(k, v)| Ok((k.to_string(), layer_bytes(v)?))).collect::<Res<_>>()?;
    Ok(layers_read(&read_layers(Some(&ReadLayersOf::Options(of)), &files, &ReadLayersO::default())?))
}
/// `changed` is a set of files, or a list of them.
pub fn older_sheets(a: Vec<Value>) -> Res<Value> {
    let changed = match at(&a, 3) {
        Value::Set(l) => &l[..],
        v => list(v)?,
    };
    let changed: JsSet<String> = changed.iter().map(|f| word(f).map(str::to_owned)).collect::<Res<_>>()?;
    let loaded: Vec<String> = Plain::read(at(&a, 2))?;
    Ok(older(&design_of(&a[0])?, list_of(&a, 1)?.as_ref(), &loaded, &changed)?.out())
}
