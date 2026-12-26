// SPDX-License-Identifier: MIT
//! Conforming a part's faces onto a target surface: projects picked faces (or the whole part) onto another part's
//! surface with an optional offset, thickness, projection direction, and maximum projection distance.

use crate::build::hull::select::{point_arg, FaceSelector};
use crate::build::hull::slice::json_text;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::json::Map;
use crate::model::args::FromValue;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::names::check_options;
use crate::planned::Makers;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("conformToSurface", |a, _| {
        let part = a.id(0)?;
        let target = a.id(1)?;
        let what = format!("can't conform part {part} to part {target}");
        let (faces, opts) = read_conform_args(&a.value(2)?.unwrap_or(Value::Undef), &what)?;
        Ok(Arc::new(ConformToSurface { part, target, faces, opts }))
    });
}

fn refuse(message: &str) -> SohError {
    SohError::new(message)
}

/// Options for conforming a part onto a target surface.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct ConformOptions {
    /// Distance in feet to stand off from the target surface along its outward normal.
    pub offset: Option<f64>,
    /// Optional shell thickness in feet for the conformed surface.
    pub thickness: Option<f64>,
    /// Direction along which to project points onto the target surface; default uses nearest surface point / vertex normals.
    pub direction: Option<Vec3>,
    /// Maximum projection distance in feet; points beyond this are refused or left unchanged.
    pub max_distance: Option<f64>,
}

/// Conforms `part` (or its selected `faces`) onto `target`'s surface.
#[derive(Clone)]
pub struct ConformToSurface {
    pub part: PartId,
    pub target: PartId,
    pub faces: Option<FaceSelector>,
    pub opts: ConformOptions,
}

impl Op for ConformToSurface {
    fn label(&self) -> String {
        format!("Conform part {} to part {}", self.part, self.target)
    }

    fn run<'a>(&'a self, _: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        Err(refuse("conformToSurface: not yet implemented"))
    }
}

fn given<'v>(o: &'v Map, k: &str) -> Option<&'v Value> {
    o.get(k).filter(|v| !matches!(v, Value::Null | Value::Undef))
}

fn read_options_fields(o: &Map, place: &str) -> Result<ConformOptions, SohError> {
    let offset = match given(o, "offset") {
        None => None,
        Some(Value::Num(x)) if x.is_finite() => Some(*x),
        v => return Err(SohError::new(format!("{place}: offset must be a finite number of feet, got {}", json_text(v)))),
    };
    let thickness = match given(o, "thickness") {
        None => None,
        Some(Value::Num(x)) if x.is_finite() && *x > 0.0 => Some(*x),
        v => return Err(SohError::new(format!("{place}: thickness must be a number of feet above 0, got {}", json_text(v)))),
    };
    let direction = match given(o, "direction") {
        None => None,
        Some(v) => match point_arg(v, "direction", place)? {
            [x, y, z] if x == 0.0 && y == 0.0 && z == 0.0 => {
                return Err(SohError::new(format!("{place}: direction must be non-zero, got [0, 0, 0]")));
            }
            d => Some(d),
        },
    };
    let max_distance = match given(o, "maxDistance") {
        None => None,
        Some(Value::Num(x)) if x.is_finite() && *x > 0.0 => Some(*x),
        v => return Err(SohError::new(format!("{place}: maxDistance must be a number of feet above 0, got {}", json_text(v)))),
    };
    Ok(ConformOptions { offset, thickness, direction, max_distance })
}

fn read_conform_args(v: &Value, place: &str) -> Result<(Option<FaceSelector>, ConformOptions), SohError> {
    check_options(Some(v), &["faces", "offset", "thickness", "direction", "maxDistance"], "the options", place, &[], None)?;
    let Value::Obj(o) = v else {
        return Ok((None, ConformOptions::default()));
    };
    let faces = given(o, "faces").map(|f| FaceSelector::from_value(f, place)).transpose()?;
    let opts = read_options_fields(o, place)?;
    Ok((faces, opts))
}

impl FromValue for ConformOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        check_options(Some(v), &["offset", "thickness", "direction", "maxDistance"], "the options", place, &[], None)?;
        let Value::Obj(o) = v else {
            return Ok(ConformOptions::default());
        };
        read_options_fields(o, place)
    }
}
