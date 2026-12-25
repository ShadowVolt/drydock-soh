// SPDX-License-Identifier: MIT
//! What parts were drawn with, as the api answers it: a form's sections and what stands on it (build/hull/forms.rs, bodies.rs). packages/core-rs/src/api/forms.ts has the names and the shapes: a field changed here is changed there. The
//! TypeScript core never had it, so the harness sees none of it.

use super::plain;
use super::plain_companion::companion;
use super::plain_in::{at, design_of, wrong, Res};
use super::plain_out::{plain, plain_names, Plain};
use crate::build::hull::bodies::{self, StandsOnForm};
use crate::build::hull::forms::{self, FormState};
use crate::companion::drawings::{self, Drawing, DrawingOf, FormDrawing};
use crate::model::args::FromValue;
use crate::wire::Value;
use std::sync::Arc;

plain_names!(FormState);
plain! {
    StandsOnForm { plates, ribs, others, parts }
    DrawingOf { part, drawing, matrix }
}

/// As the companion has it.
impl Plain for Arc<Drawing> {
    fn out(&self) -> Value {
        drawings::write_drawing(self)
    }
    fn read(v: &Value) -> Res<Self> {
        drawings::read_drawing(v).map(Arc::new).or_else(|_| wrong("a drawing"))
    }
}

pub fn drawing_of(a: Vec<Value>) -> Res<Value> {
    Ok(drawings::drawing_of(&*companion(&a, 0)?, plain::id(at(&a, 1), "drawingOf: part")?).out())
}
pub fn form_state(a: Vec<Value>) -> Res<Value> {
    Ok(forms::form_state(&design_of(at(&a, 0))?, &companion(&a, 1)?, plain::id(at(&a, 2), "formState: part")?)?.out())
}
pub fn form_faces(a: Vec<Value>) -> Res<Value> {
    Ok(forms::form_faces(&FormDrawing::from_value(at(&a, 0), "formFaces: shape")?)?.out())
}
pub fn stands_on(a: Vec<Value>) -> Res<Value> {
    Ok(bodies::stands_on_form(&design_of(at(&a, 0))?, &companion(&a, 1)?, plain::id(at(&a, 2), "standsOn: form")?)?.out())
}
