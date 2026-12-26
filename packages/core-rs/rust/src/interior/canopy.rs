// SPDX-License-Identifier: MIT
//! 3D canopy and freeform window creation: turns an existing Hull or Mesh part into a Window part, optionally tied to a
//! room's group and cutting an opening through the enclosing hull.

use crate::build::hull::slice::json_text;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::interior::given::RoomRef;
use crate::js::json::Map;
use crate::model::args::FromValue;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::names::check_options;
use crate::planned::Makers;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("makeWindowFromPart", |a, _| {
        let part = a.id(0)?;
        let what = format!("can't make part {part} into a window");
        Ok(Arc::new(MakeWindowFromPart { part, opts: a.typed_or_default(1, &what)? }))
    });
}

fn refuse(message: &str) -> SohError {
    SohError::new(message)
}

/// Options for converting a part into a 3D Window part.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct MakeWindowOptions {
    /// Optional room whose group and lighting the new Window part joins.
    pub room: Option<RoomRef>,
    /// Glass opacity from 0 to 1.
    pub opacity: Option<f64>,
    /// Whether to cut a matching opening in the enclosing hull.
    pub cut_hull: Option<bool>,
    /// Whether to keep the source part instead of replacing it with the Window part.
    pub keep_source: Option<bool>,
}

/// Converts Hull or Mesh part `part` into a Window part.
#[derive(Clone)]
pub struct MakeWindowFromPart {
    pub part: PartId,
    pub opts: MakeWindowOptions,
}

impl Op for MakeWindowFromPart {
    fn label(&self) -> String {
        "Make Window".to_owned()
    }

    fn run<'a>(&'a self, _: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        Err(refuse("makeWindowFromPart: not yet implemented"))
    }
}

fn given<'v>(o: &'v Map, k: &str) -> Option<&'v Value> {
    o.get(k).filter(|v| !matches!(v, Value::Null | Value::Undef))
}

impl FromValue for MakeWindowOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        check_options(Some(v), &["room", "opacity", "cutHull", "keepSource"], "the options", place, &[], None)?;
        let Value::Obj(o) = v else {
            return Ok(MakeWindowOptions::default());
        };
        let room = given(o, "room").map(|r| RoomRef::from_value(r, &format!("{place}: room"))).transpose()?;
        let opacity = match given(o, "opacity") {
            None => None,
            Some(Value::Num(x)) if x.is_finite() && (0.0..=1.0).contains(x) => Some(*x),
            v => return Err(SohError::new(format!("{place}: opacity must be a number from 0 to 1, got {}", json_text(v)))),
        };
        let cut_hull = match given(o, "cutHull") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            v => return Err(SohError::new(format!("{place}: cutHull must be true or false, got {}", json_text(v)))),
        };
        let keep_source = match given(o, "keepSource") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            v => return Err(SohError::new(format!("{place}: keepSource must be true or false, got {}", json_text(v)))),
        };
        Ok(MakeWindowOptions { room, opacity, cut_hull, keep_source })
    }
}
