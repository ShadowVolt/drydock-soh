// SPDX-License-Identifier: MIT
//! The names the user gave parts (companion/part-names.ts).

use super::given::{any_char, chars, is_line_break, is_untrimmed, text};
use crate::js::jsnum::is_js_whitespace;
use crate::companion::{Companion, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::planned::Makers;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The longest part name, in characters after trimming.
pub const PART_NAME_MAX: f64 = 64.0;

/// Why `v` can't be a stored part name, or null when it can: text, 1 to 64 characters, no line break, nothing to trim.
pub fn part_name_problem(v: &Value) -> Option<String> {
    let Some(t) = text(Some(v)) else { return Some("a part name is text".to_owned()) };
    if any_char(&t, is_line_break) {
        Some("a part name has no line break".to_owned())
    } else if is_untrimmed(&t) {
        Some("a part name has no space at either end and is not empty".to_owned())
    } else if chars(&t) as f64 > PART_NAME_MAX {
        Some(format!("a part name is at most {PART_NAME_MAX} characters"))
    } else {
        None
    }
}

/// The display name of part `id`, or null when it has none.
pub fn part_name(c: &Arc<Companion>, id: PartId) -> Option<Text> {
    c.names.get(&id).cloned()
}

/// setPartName: names part `id` (trimmed), or takes its name away when `name` is null or blank.
pub fn set_part_name(c: &Arc<Companion>, d: &Arc<Design>, id: PartId, name: Option<&Text>) -> Result<Arc<Companion>, SohError> {
    let next = trimmed_part_name(name)?;
    if next.is_some() && d.parts.held(id).is_none() {
        return Err(SohError::new(format!("there is no part {id} to name")));
    }
    if c.names.get(&id) == next.as_ref() {
        return Ok(c.clone());
    }
    let mut names = (*c.names).clone();
    match next {
        Some(t) => names.insert(id, t),
        None => names.remove(&id),
    };
    Ok(Arc::new(Companion { names: Arc::new(names), ..(**c).clone() }))
}

/// The undo step's name for setPartName.
pub fn part_name_label(name: &Value) -> String {
    let named = text(Some(name)).is_some_and(|t| any_char(&t, |c| !is_js_whitespace(c)));
    if named { "Rename Part" } else { "Clear Part Name" }.to_owned()
}

/// A name as it is stored: without the spaces at its ends, None for none.
pub fn trimmed_part_name(name: Option<&Text>) -> Result<Option<Text>, SohError> {
    let Some(name) = name else { return Ok(None) };
    let units = name.to_units();
    let is_space = |u: &u16| char::from_u32(u32::from(*u)).is_some_and(is_js_whitespace);
    let Some(from) = units.iter().position(|u| !is_space(u)) else { return Ok(None) };
    let to = units.iter().rposition(|u| !is_space(u)).map_or(0, |i| i + 1);
    let t = Text::from_units(&units[from..to]);
    if any_char(&t, is_line_break) {
        return Err(SohError::new("a part name can't have a line break"));
    }
    if chars(&t) as f64 > PART_NAME_MAX {
        return Err(SohError::new(format!("a part name is at most {PART_NAME_MAX} characters; this one has {}", chars(&t))));
    }
    Ok(Some(t))
}
