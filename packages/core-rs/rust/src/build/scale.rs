// SPDX-License-Identifier: MIT
//! Scaling a whole ship: its parts and the volume allocations that go with them, in one undoable step.

use crate::companion::links::MovedWhole;
use crate::companion::references::follow_references;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::props::{decode_props, DesignProps};
use crate::format::view;
use crate::interior::edges::open_after_scale;
use crate::js::json::Map;
use crate::js::jsmath::pow;
use crate::js::jsnum::to_js_string;
use crate::model::change::ChangeEvent;
use crate::model::commands::{motions_by_place, set_design_properties, transform_design, PropsChange, SetDesignPropertiesPatch};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::scaling;
use crate::model::old_plan::plans_only_shift;
use crate::model::symmetry_follow::follow_parts;
use crate::planned::Makers;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("scaleShip", |a, _| Ok(Arc::new(ScaleShip { s: a.number(0)? })));
}

/// The spacecraft's volumes in m³, in the order they are written: the FTL and bay entries, armor and skeleton, and the
/// allocations.
const VOLUMES: [&str; 12] = ["ftl", "bays", "armor", "skeleton", "capacitor", "fuel", "hold", "lifeSupport", "maneuverDrive", "powerPlant", "sensors", "shields"];

/// The allocations of a spacecraft whose parts are scaled by `s`: every volume (the allocations, each FTL drive and bay,
/// armor and skeleton) times s³, rounded up. The allocations are design properties in m³ that don't scale with the parts,
/// so a bigger hull without them fails Finalize. As a change of the design's properties, by field.
pub fn scaled_allocations(props: &DesignProps, s: f64) -> Map {
    let cubed = pow(s, 3.0);
    let up = |v: &Value| if let Value::Num(x) = v { Value::Num((x * cubed).ceil()) } else { v.clone() };
    let entry = |v: &Value| match v {
        Value::Obj(b) => {
            let mut b = b.clone();
            if let Some(m3) = b.get("m3").map(up) {
                b.insert("m3".to_owned(), m3);
            }
            Value::Obj(b)
        }
        v => v.clone(),
    };
    let mut patch = Map::new();
    let Value::Obj(all) = view::props(props) else { return patch };
    for k in VOLUMES {
        let Some(v) = all.get(k) else { continue };
        let v = if let Value::List(l) = v { Value::List(l.iter().map(entry).collect()) } else { up(v) };
        patch.insert(k.to_owned(), v);
    }
    patch
}

/// Scales the whole ship by `s` about the origin, in one undoable step: the parts with transformDesign, and every volume
/// allocation by s³ (`scaled_allocations`). Only spacecraft, whose properties can be read and edited. A scale of 1 is no
/// change. Every part's live symmetry plane moves with it, in the same step, and so do the reference pictures.
#[derive(Clone)]
pub struct ScaleShip {
    pub s: f64,
}

impl Op for ScaleShip {
    fn label(&self) -> String {
        format!("Scale the ship ×{}", to_js_string(self.s))
    }

    fn moves_whole(&self) -> MovedWhole {
        MovedWhole::All
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, s) = (before.design(), self.s);
        let no = |why: &str| SohError::new(format!("can't scale the ship by {}: {why}", to_js_string(s)));
        if !(s.is_finite() && s > 0.0) {
            return Err(no("the scale must be a number greater than 0"));
        }
        let props = decode_props(&d.head)?;
        let Some(props @ DesignProps::Spacecraft(..)) = &props else {
            let building = if props.is_some() { " (this is a building)" } else { "" };
            return Err(no(&format!("only a spacecraft design whose properties can be read can be scaled{building}")));
        };
        if s == 1.0 {
            return Ok(Made::unchanged(before));
        }
        let m = scaling(&[s; 3]);
        plans_only_shift(d.parts.iter(), &m).map_err(|e| no(&e.message))?;
        let (moved, told) = transform_design(d, &m).map_err(|e| no(&e.message))?;
        let patch = SetDesignPropertiesPatch { props: Some(PropsChange::Fields(scaled_allocations(props, s))), ..SetDesignPropertiesPatch::default() };
        let (design, _) = set_design_properties(&moved, &patch).map_err(|e| no(&e.message))?;
        let changed = told.ids.map(|i| i.changed).unwrap_or_default();
        let told = ChangeEvent { props: true, ..ChangeEvent::parts(vec![], vec![], changed) };
        let motions = motions_by_place(d, &design, false);
        Ok(Made::new(design, told).moving(motions).recording(move |c, d| {
            let ids: Vec<PartId> = d.parts.iter().map(|p| p.id).collect();
            let c = follow_references(&follow_parts(&c, &ids, &m)?, &m)?;
            open_after_scale(before, d, &c, s)
        }))
    }
}
