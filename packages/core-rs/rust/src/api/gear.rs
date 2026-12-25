// SPDX-License-Identifier: MIT
//! Landing gear that folds (build/gear_builder.rs) as the api answers it. packages/core-rs/src/api/gear.ts has the names and the
//! shapes: a field changed here is changed there. The TypeScript core never had it, so the harness sees none of it.

use super::bind::u4c6;
use super::plain;
use super::plain_companion::companion;
use super::plain_in::{at, design_of, wrong, Res};
use super::plain_out::{plain, plain_names, Plain};
use crate::build::gear_builder::{self as gear, GearDefaults, GearHinge, GearInfo, GearPick, GearPose, GearSize, GearSkip, GearSpec, GearState, StateOf};
use crate::build::hull::elements::MeshElements;
use crate::checks::diagnostics_gear;
use crate::companion::folding::{self, Folding};
use crate::model::args::FromValue;
use crate::wire::Value;

plain_names!(StateOf);
plain! {
    GearState { state, of, faces, differs }
    GearSize { between, bytes }
    GearSkip { piece, index }
    GearInfo { folding, recorded, starts, hinges, states, bytes, sizes, lowest_landed, lowest_flying, skipped }
    GearHinge { at, axis }
    GearPick { part, lines, hinge }
    GearDefaults { picks, volume_before, volume_after, standing, unlinked, sizes }
    GearPose { starts, matrices }
}

/// As the companion has it.
impl Plain for Folding {
    fn out(&self) -> Value {
        folding::write_folding(self)
    }
    fn read(v: &Value) -> Res<Self> {
        folding::read_folding(v).or_else(|_| wrong("a record of folding gear"))
    }
}

pub fn gear_info(a: Vec<Value>) -> Res<Value> {
    Ok(gear::gear_info(&design_of(at(&a, 0))?, &companion(&a, 1)?, plain::id(at(&a, 2), "gearInfo: id")?)?.out())
}
pub fn gear_defaults(a: Vec<Value>) -> Res<Value> {
    Ok(gear::gear_defaults(&design_of(at(&a, 0))?, &companion(&a, 1)?, &plain::ids(at(&a, 2), "gearDefaults: ids")?)?.out())
}
pub fn gear_hinge(a: Vec<Value>) -> Res<Value> {
    let on = MeshElements::from_value(at(&a, 2), "can't find a hinge")?;
    Ok(gear::gear_hinge(&design_of(at(&a, 0))?, plain::id(at(&a, 1), "gearHinge: part")?, &on)?.out())
}
pub fn gear_pose(a: Vec<Value>) -> Res<Value> {
    let spec = match at(&a, 4) {
        Value::Undef | Value::Null => None,
        v => Some(GearSpec::from_value(v, "gearPose: spec")?),
    };
    let time = plain::number(at(&a, 3), "gearPose: at")?;
    Ok(gear::gear_pose(&design_of(at(&a, 0))?, &companion(&a, 1)?, plain::id(at(&a, 2), "gearPose: id")?, time, spec.as_ref())?.out())
}
pub fn gear_problems(a: Vec<Value>) -> Res<Value> {
    Ok(Value::List(diagnostics_gear::gear_record_problems(&design_of(at(&a, 0))?, &companion(&a, 1)?)?.iter().map(u4c6::problem).collect()))
}
/// The refusal of Finalize while something is out, or null.
pub fn gear_out_refusal(a: Vec<Value>) -> Res<Value> {
    Ok(folding::out_refusal(&*companion(&a, 0)?).out())
}
