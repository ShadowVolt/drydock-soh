// SPDX-License-Identifier: MIT
//! The type Shift+A last added (companion/new-part-type.ts).

use super::given::one_of;
use crate::companion::UnusedEntries;
use crate::model::args::quoted;
use crate::companion::{Companion, NewPartType};
use crate::format::errors::SohError;
use crate::planned::Makers;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone, Default)]
pub struct ReadNewPartTypeResult {
    pub ty: Option<NewPartType>,
    pub problem: Option<String>,
}

/// Reads the top-level `newPartType` value: the type, or null with the reason when it is neither 'Hull' nor 'Mesh' (the caller keeps the value as read then, so a write loses nothing, and newPartTypeOf gives null).
pub fn read_new_part_type(raw: &Value) -> ReadNewPartTypeResult {
    let ty = one_of(Some(raw), &NEW_PART_TYPES);
    ReadNewPartTypeResult { ty, problem: ty.is_none().then(|| format!("it must be \"Hull\" or \"Mesh\", not {}", quoted(Some(raw)))) }
}

/// The remembered part type, or null when none was chosen (or the file's couldn't be used).
pub fn new_part_type_of(c: &Arc<Companion>) -> Option<NewPartType> {
    c.new_part_type
}

/// setNewPartType on `c`: the companion remembering `t`, or `c` itself when it already does.
pub fn apply_set_new_part_type(c: &Arc<Companion>, t: &NewPartType) -> Result<Arc<Companion>, SohError> {
    let kept = c.unused.as_ref().filter(|u| u.new_part_type_value.is_some());
    if kept.is_none() && c.new_part_type == Some(*t) {
        return Ok(c.clone());
    }
    let unused = kept.map(|u| Arc::new(UnusedEntries { new_part_type_value: None, ..(**u).clone() })).or_else(|| c.unused.clone());
    Ok(Arc::new(Companion { new_part_type: Some(*t), unused, ..(**c).clone() }))
}

/// The types by the names the file has.
pub(super) const NEW_PART_TYPES: [(&str, NewPartType); 2] = [("Hull", NewPartType::Hull), ("Mesh", NewPartType::Mesh)];
