// SPDX-License-Identifier: MIT
//! Faces alike by their paint, their palette slot or every setting (build/hull/similar.ts), and which slots a part uses.

use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::{decode_face_attr, FaceAttr};
use crate::format::header::{shown_slot, PALETTE_SIZE};
use crate::format::parts::{Part, PartBody, PartId};
use crate::js::jsnum::to_js_string;
use crate::mesh::Mesh;
use crate::model::args::quoted;
use crate::model::state_parts::decode_state_meshes;
use crate::planned::Makers;
use crate::wire::Value;
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

named! {
    /// How faces are alike. 'paint': the color blended over the texture; 'material': the palette slot the face shows; 'attributes': every setting the game stores on a face.
    pub enum SimilarBy {
        Paint = "paint",
        Material = "material",
        Attributes = "attributes",
    }
}

/// The color theme of a face with none: its own paint shows.
const NO_THEME: u8 = 6;
const LAST_SLOT: u32 = PALETTE_SIZE as u32 - 1;

/// A whole number from 0.
pub(crate) fn whole_from_0(v: &Value) -> Option<f64> {
    match v {
        Value::Num(x) if x.is_finite() && x.fract() == 0.0 && *x >= 0.0 => Some(*x),
        _ => None,
    }
}

/// `by` checked as a SimilarBy; refused, with `what` first, otherwise.
pub fn check_similar_by(by: &Value, what: &str) -> Result<SimilarBy, SohError> {
    let known = if let Value::Str(s) = by { SimilarBy::from_name(s) } else { None };
    known.ok_or_else(|| SohError::new(format!("{what}: by must be 'paint', 'material' or 'attributes', got {}", quoted(Some(by)))))
}

/// `like` checked as a face index or a non-empty list of them (whole numbers from 0), as a list.
pub fn check_like(like: &Value, what: &str) -> Result<Vec<u32>, SohError> {
    let list = if let Value::List(l) = like { &l[..] } else { std::slice::from_ref(like) };
    let read: Option<Vec<u32>> = list.iter().map(|v| whole_from_0(v).map(|x| x as u32)).collect();
    read.filter(|l| !l.is_empty())
        .ok_or_else(|| SohError::new(format!("{what}: like must be a face number or a list of them (whole numbers from 0, at least one), got {}", quoted(Some(like)))))
}

/// What makes the paint of two faces the same: none, a theme and how strong it is, or a color.
#[derive(PartialEq, Eq, Hash)]
enum Paint {
    None,
    Theme(u8, u16),
    Color(u16, i8, [u16; 4]),
}

#[derive(PartialEq, Eq, Hash)]
enum Key {
    Paint(Paint),
    Slot(u8),
    All { paint: Paint, theme: u8, slot: u8, numbers: [u64; 4], effect: u8 },
}

fn paint_key(a: &FaceAttr) -> Paint {
    let Some(p) = a.paint.filter(|p| p.a != 0) else { return Paint::None };
    match a.color_theme.unwrap_or(NO_THEME) {
        t if t < NO_THEME => Paint::Theme(t, p.a),
        _ => Paint::Color(p.a, p.spec, [p.r, p.g, p.b, p.pad]),
    }
}

fn key_of(attr: &[u8], by: SimilarBy) -> Result<Key, SohError> {
    let a = decode_face_attr(attr)?;
    // As their texts compare: -0 as 0, every NaN as one.
    let number = |x: Option<f32>, none: f32| {
        let x = f64::from(x.unwrap_or(none)) + 0.0;
        if x.is_nan() { f64::NAN.to_bits() } else { x.to_bits() }
    };
    Ok(match by {
        SimilarBy::Paint => Key::Paint(paint_key(&a)),
        SimilarBy::Material => Key::Slot(shown_slot(a.tex_index)),
        SimilarBy::Attributes => Key::All {
            paint: paint_key(&a),
            theme: a.color_theme.unwrap_or(NO_THEME),
            slot: a.tex_index.unwrap_or(0) & 0x0f,
            numbers: [number(a.opacity, 1.0), number(a.reflectivity, 0.0), number(a.self_illumination, 0.0), number(a.shine, 0.0)],
            effect: a.surface_effect.unwrap_or(0),
        },
    })
}

/// similarFaces with its seeds already checked as face indices (all but their range, which this refuses).
pub fn similar_in(faces: &Arc<Mesh>, seeds: &[u32], by: SimilarBy, what: &str) -> Result<Vec<u32>, SohError> {
    let n = faces.faces();
    if let Some(s) = seeds.iter().find(|s| **s >= n) {
        return Err(SohError::new(format!("{what}: face {s} isn't one of the part's faces (0 to {})", f64::from(n) - 1.0)));
    }
    // Faces share their attribute blocks, so each block is read once.
    let mut keys: Vec<Option<Key>> = (0..faces.attrs.blocks()).map(|_| None).collect();
    for f in 0..n {
        let b = faces.attrs.block_of(f);
        if keys[b].is_none() {
            keys[b] = Some(key_of(faces.attr(f), by)?);
        }
    }
    let wanted: HashSet<&Key> = seeds.iter().filter_map(|s| keys[faces.attrs.block_of(*s)].as_ref()).collect();
    let picked: Vec<bool> = keys.iter().map(|k| k.as_ref().is_some_and(|k| wanted.contains(k))).collect();
    Ok((0..n).filter(|f| picked[faces.attrs.block_of(*f)]).collect())
}

/// The indices of `faces` alike to any of `seeds` by `by`, ascending, the seeds included. (`what` is "can't find alike faces" when left out.)
pub fn similar_faces(faces: &Arc<Mesh>, seeds: &[u32], by: SimilarBy, what: Option<&str>) -> Result<Vec<u32>, SohError> {
    let what = what.unwrap_or("can't find alike faces");
    if seeds.is_empty() {
        check_like(&Value::List(vec![]), what)?;
    }
    similar_in(faces, seeds, by, what)
}

/// The slots a part's faces show, every state's.
fn slots_of(p: &Part) -> Result<BTreeSet<u8>, SohError> {
    let mut out = BTreeSet::new();
    let mut add = |m: &Mesh| -> Result<(), SohError> {
        let mut read = vec![false; m.attrs.blocks()];
        for f in 0..m.faces() {
            if !std::mem::replace(&mut read[m.attrs.block_of(f)], true) {
                out.insert(shown_slot(decode_face_attr(m.attr(f))?.tex_index));
            }
        }
        Ok(())
    };
    match &p.body {
        PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => add(mesh)?,
        PartBody::Path(_) => {}
        PartBody::State(_) => {
            if let Ok(Some(b)) = decode_state_meshes(p) {
                b.meshes.iter().try_for_each(|m| add(&m.mesh))?;
            }
        }
    }
    Ok(out)
}

/// The shown palette slots part `id`'s faces use (every state's faces, as slotReport counts them), ascending.
pub fn slots_of_part(d: &Arc<Design>, id: PartId) -> Result<Vec<u8>, SohError> {
    let p = d.parts.iter().find(|p| p.id == id).ok_or_else(|| SohError::new(format!("slotsOfPart: there is no part {id} in this design")))?;
    Ok(slots_of(p)?.into_iter().collect())
}

/// The ids of the design's parts with at least one face (any state's) on one of `slots`, ascending.
pub fn parts_on_slots(d: &Arc<Design>, slots: &[u32]) -> Result<Vec<PartId>, SohError> {
    if slots.is_empty() {
        return Err(SohError::new("partsOnSlots: give at least one palette slot, got []"));
    }
    if let Some(s) = slots.iter().find(|s| **s > LAST_SLOT) {
        return Err(SohError::new(format!("partsOnSlots: a palette slot is a whole number from 0 to {LAST_SLOT}, got {}", to_js_string(f64::from(*s)))));
    }
    let mut out = vec![];
    for p in d.parts.iter() {
        if slots_of(p)?.iter().any(|s| slots.contains(&u32::from(*s))) {
            out.push(p.id);
        }
    }
    out.sort();
    Ok(out)
}
