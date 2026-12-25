// SPDX-License-Identifier: MIT
//! The measure tool's facts as data: a part's box, the distance between two points, the angle at a corner, the floor and
//! ceiling at a point, and with nothing asked the design's bounds. Claude's measure tool and the app's measuring both read
//! this, so their numbers can't drift apart.

use crate::checks::report::design_extents;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{part_type_name, PartId};
use crate::geometry::movement::{height_above_floor, height_of_ceiling};
use crate::geometry::rasterise::FUZZ;
use crate::geometry::state::flight_state;
use crate::geometry::voids::void_containing;
use crate::js::jsmath::{atan2, hypot3};
use crate::model::args::js_text;
use crate::model::bodies::in_ship;
use crate::model::commands::faces_of;
use crate::vec3::{box_of, cross, dot, sub, Bounds, Vec3};
use crate::wire::Value;
use std::f64::consts::PI;
use std::sync::Arc;

/// What a measurement found; each field only when it was asked for.
#[derive(Clone, Default)]
pub struct MeasureFacts {
    pub part: Option<PartMeasured>,
    pub distance: Option<Distance>,
    pub angle: Option<Angle>,
    pub at: Option<Standing>,
    /// The design's hull and model bounds: only when nothing else was asked.
    pub bounds: Option<DesignBounds>,
}

/// The part's box round its faces (as stored, its state's for a door or gear), None when it has none.
#[derive(Clone)]
pub struct PartMeasured {
    pub id: PartId,
    pub ty: &'static str,
    pub bounds: Option<Bounds>,
}

#[derive(Clone)]
pub struct Distance {
    pub from: Vec3,
    pub to: Vec3,
    pub ft: f64,
    /// Along each axis, from `from` to `to`.
    pub d: Vec3,
}

/// At `corner`, between corner to from and corner to to, 0 to 180 degrees.
#[derive(Clone)]
pub struct Angle {
    pub corner: Vec3,
    pub deg: f64,
}

/// The void holding the point, and with one the height above its floor and of its ceiling.
#[derive(Clone)]
pub struct Standing {
    pub point: Vec3,
    pub void: Option<InVoid>,
}

#[derive(Clone)]
pub struct InVoid {
    pub id: PartId,
    pub above_floor_ft: f64,
    pub ceiling_ft: f64,
}

#[derive(Clone)]
pub struct DesignBounds {
    pub hull: Option<Bounds>,
    pub model: Option<Bounds>,
}

const QUERY_KEYS: [&str; 5] = ["part", "from", "to", "corner", "at"];

fn refuse<T>(why: &str) -> Result<T, SohError> {
    Err(SohError::new(format!("measureDesign: {why}")))
}

fn point_of(v: Option<&Value>, name: &str) -> Result<Option<Vec3>, SohError> {
    let Some(v) = v else { return Ok(None) };
    let three = if let Value::List(l) = v { if let [Value::Num(x), Value::Num(y), Value::Num(z)] = l[..] { Some([x, y, z]) } else { None } } else { None };
    match three.filter(|p| p.iter().all(|x| x.is_finite())) {
        Some(p) => Ok(Some(p)),
        None => refuse(&format!("{name} must be three numbers, [x, y, z] in feet")),
    }
}

/// The facts a query `{ part?, from?, to?, corner?, at? }` asks for.
pub fn measure_design(d: &Arc<Design>, q: &Value) -> Result<MeasureFacts, SohError> {
    let Value::Obj(q) = q else { return refuse("the query must be an object: { part?, from?, to?, corner?, at? }") };
    if let Some((k, _)) = q.iter().find(|(k, _)| !QUERY_KEYS.iter().any(|n| **k == **n)) {
        return refuse(&format!("there is no field \"{k}\"; the fields are {}", QUERY_KEYS.join(", ")));
    }
    let given = |k: &str| q.get(k).filter(|v| !matches!(v, Value::Null | Value::Undef));
    if given("from").is_some() != given("to").is_some() {
        return refuse("give both from and to for a distance, or neither");
    }
    if given("corner").is_some() && given("from").is_none() {
        return refuse("an angle needs from and to as well as the corner");
    }
    let from = point_of(given("from"), "from")?;
    let to = point_of(given("to"), "to")?;
    let corner = point_of(given("corner"), "corner")?;
    let at = point_of(given("at"), "at")?;
    let mut out = MeasureFacts::default();
    if let Some(id) = given("part") {
        let whole = if let Value::Num(x) = id { Some(*x).filter(|x| x.is_finite() && x.trunc() == *x && *x >= 0.0) } else { None };
        let Some(whole) = whole else { return refuse("part must be a part id, a whole number from 0") };
        let held = (whole <= f64::from(u16::MAX)).then(|| d.parts.held(PartId(whole as u16))).flatten();
        let Some(p) = held else { return refuse(&format!("the design has no part {}", js_text(Some(id)))) };
        out.part = Some(PartMeasured { id: p.id, ty: part_type_name(p.ty), bounds: box_of(in_ship(p, &faces_of(d, p.id, None)?).shape.pos.view().iter()) });
    }
    if let (Some(from), Some(to)) = (from, to) {
        let along = sub(&to, &from);
        out.distance = Some(Distance { from, to, ft: hypot3(along[0], along[1], along[2]), d: along });
        if let Some(corner) = corner {
            let (a, b) = (sub(&from, &corner), sub(&to, &corner));
            let apart = |v: &Vec3| hypot3(v[0], v[1], v[2]) > FUZZ;
            if !apart(&a) || !apart(&b) {
                return refuse("the corner must be apart from both ends to make an angle");
            }
            // atan2 of the cross product's length and the dot product: steady near 0 and 180, where acos isn't.
            let c = cross(&a, &b);
            out.angle = Some(Angle { corner, deg: (atan2(hypot3(c[0], c[1], c[2]), dot(&a, &b)) * 180.0) / PI });
        }
    }
    if let Some(point) = at {
        let state = flight_state();
        let void = match void_containing(d, &point, state, None, None)? {
            Some(v) => Some(InVoid { id: v.id, above_floor_ft: height_above_floor(d, &point, state, None)?, ceiling_ft: height_of_ceiling(d, &point, state, None)? }),
            None => None,
        };
        out.at = Some(Standing { point, void });
    }
    if out.part.is_none() && from.is_none() && at.is_none() {
        let e = design_extents(d)?;
        out.bounds = Some(DesignBounds { hull: e.hull, model: e.model });
    }
    Ok(out)
}
