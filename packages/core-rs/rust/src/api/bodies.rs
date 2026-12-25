// SPDX-License-Identifier: MIT
//! Bodies, as the api answers of them: what the page draws, tries and reads (build/body). packages/core-rs/src/api/bodies.ts has the names and the shapes: a field changed
//! here is changed there. The TypeScript core never had them, so the harness sees none of it.

use super::plain;
use super::plain_companion::companion;
use super::plain_in::{at, design_of, list, word, wrong, Res};
use super::plain_out::{plain, Plain};
use crate::build::body::cutters::{self, BodyFaces, CutRow};
use crate::build::body::net::Net;
use crate::build::body::shapes::shape_body as shape_of_kind;
use crate::build::body::view::{self, BodyView, Reading, Said};
use crate::build::body::tools;
use crate::build::hull::elements::MeshElements;
use crate::companion::body::{BodyDrawing, Print};
use crate::companion::drawings::{write_drawing, Drawing};
use crate::format::errors::SohError;
use crate::js::json::Map;
use crate::model::args::FromValue;
use crate::model::edit::State;
use crate::wire::Value;

plain! {
    BodyView { positions, normals, area, point_ids, points, line_ids, ends, hard, curves, curve_from, area_ids, rings, ring_from }
    BodyFaces { area, cut, cut_area }
    CutRow { step, op, mode[?], open, fits }
    Reading { corner[?], straight[?], hard[?], steps[?], handles[?], shape[?], turns, turned[?], plain_lines, triangles }
}

/// The value itself, or 'mixed'.
impl<T: Plain> Plain for Said<T> {
    fn out(&self) -> Value {
        match self {
            Said::All(x) => x.out(),
            Said::Mixed => crate::format::view::text("mixed"),
        }
    }
    fn read(_: &Value) -> Res<Self> {
        wrong("anything Rust reads: what a pick is goes to the page alone")
    }
}

impl Plain for &'static str {
    fn out(&self) -> Value {
        crate::format::view::text(*self)
    }
    fn read(_: &Value) -> Res<Self> {
        wrong("anything Rust reads")
    }
}

/// A body as a caller has it: without steps and print, which are the core's alone.
pub(super) fn shape(b: BodyDrawing) -> Value {
    let mut out = Map::new();
    if let Value::Obj(m) = write_drawing(&Drawing::Body(BodyDrawing { steps: vec![], print: Print::None, ..b })) {
        m.iter().filter(|(k, _)| *k != "steps" && *k != "kind").for_each(|(k, v)| drop(out.insert_key(k.clone(), v.clone())));
    }
    Value::Obj(out)
}

pub fn shape_body(a: Vec<Value>) -> Res<Value> {
    Ok(shape(shape_of_kind(word(at(&a, 0))?, list(at(&a, 1))?)?))
}

pub fn body_view(a: Vec<Value>) -> Res<Value> {
    Ok(view::body_view(&BodyDrawing::from_value(at(&a, 0), "bodyView: shape")?)?.out())
}

pub fn body_after(a: Vec<Value>) -> Res<Value> {
    Ok(shape(tools::after(&BodyDrawing::from_value(at(&a, 0), "bodyAfter: shape")?, at(&a, 1).clone())?))
}

/// The ids of the lines that a line runs on into, itself among them, or of the areas that a ring through its middle crosses.
pub fn body_loop(a: Vec<Value>) -> Res<Value> {
    let b = BodyDrawing::from_value(at(&a, 0), "bodyLoop: shape")?;
    let net = Net::of(&b)?;
    let Value::Num(line) = *at(&a, 1) else { return wrong("a line's id") };
    let line = line as u32;
    if net.line_by(line).is_none() {
        return Err(SohError::new(format!("bodyLoop: the body has no line {line}")));
    }
    Ok(match word(at(&a, 2))? {
        "lines" => net.run_of(line).out(),
        "areas" => net.ring_from(line, 0.5).iter().map(|c| c.area).collect::<Vec<_>>().out(),
        _ => return wrong("'lines' or 'areas'"),
    })
}

pub fn body_reading(a: Vec<Value>) -> Res<Value> {
    let (d, c) = (design_of(at(&a, 0))?, companion(&a, 1)?);
    let part = plain::id(at(&a, 2), "bodyReading: part")?;
    let e = MeshElements::from_value(at(&a, 3), "bodyReading")?;
    let step = if let Value::Num(step) = *at(&a, 4) { Some(step as u32) } else { None };
    Ok(view::reading_of(&State::new(d, c), part, &e, step)?.out())
}

pub fn cuts_of(a: Vec<Value>) -> Res<Value> {
    Ok(cutters::cuts_of(&design_of(at(&a, 0))?, &companion(&a, 1)?, plain::id(at(&a, 2), "cutsOf: part")?)?.out())
}

pub fn cut_shape(a: Vec<Value>) -> Res<Value> {
    let part = plain::id(at(&a, 1), "cutShape: part")?;
    let Value::Num(step) = at(&a, 2) else { return wrong("a step's id") };
    Ok(cutters::shape_of(&*companion(&a, 0)?, part, *step as u32).map_or(Value::Null, shape))
}

pub fn body_faces(a: Vec<Value>) -> Res<Value> {
    Ok(cutters::body_faces(&design_of(at(&a, 0))?, &companion(&a, 1)?, plain::id(at(&a, 2), "bodyFaces: part")?)?.out())
}
