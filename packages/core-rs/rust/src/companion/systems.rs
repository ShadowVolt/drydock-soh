// SPDX-License-Identifier: MIT
//! The quality the Systems workspace works its numbers out at (companion/systems.ts).

use super::given::{obj, rest};
use crate::companion::UnusedEntries;
use crate::js::json::stringify;
use crate::model::args::is_int;
use crate::companion::{Companion, SystemsEntry};
use crate::format::errors::SohError;
use crate::js::json::Map;
use crate::planned::Makers;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The quality a design with no entry is worked out at: the floor of the quality most players' parts have.
pub const DEFAULT_QUALITY: f64 = 125.0;

#[derive(Clone, Default)]
pub struct ReadSystemsResult {
    pub entry: Option<SystemsEntry>,
    pub problem: Option<String>,
}

/// Reads the top-level `systems` value: the entry, or null with the reason when it isn't one (the caller keeps the value as read then, so a write loses nothing, and the numbers use DEFAULT_QUALITY).
pub fn read_systems(raw: &Value) -> ReadSystemsResult {
    let read = match obj(raw) {
        None => Err("it must be an object: { quality }"),
        Some(m) => is_int(m.get("quality"), 1.0, 255.0).map(|q| SystemsEntry { quality: q as u8, extra: rest(m, &["quality"]) }).ok_or("its quality must be a whole number from 1 to 255"),
    };
    match read {
        Ok(e) => ReadSystemsResult { entry: Some(e), problem: None },
        Err(why) => ReadSystemsResult { entry: None, problem: Some(why.to_owned()) },
    }
}

/// The entry as the file holds it: its unknown keys as read, then the quality.
pub fn write_systems(e: &SystemsEntry) -> Map {
    let mut out = e.extra.as_ref().map_or_else(Map::new, |m| (**m).clone());
    out.insert("quality".to_owned(), Value::Num(f64::from(e.quality)));
    out
}

/// The chosen quality: the entry's, or DEFAULT_QUALITY when there is none (or the file's couldn't be used).
pub fn quality_of(c: &Arc<Companion>) -> f64 {
    c.systems.as_ref().map_or(DEFAULT_QUALITY, |s| f64::from(s.quality))
}

/// setQuality on `c`: the companion with the chosen quality `q`, or `c` itself when that is the quality it already uses.
pub fn apply_set_quality(c: &Arc<Companion>, q: f64) -> Result<Arc<Companion>, SohError> {
    let v = Value::Num(q);
    let Some(quality) = is_int(Some(&v), 1.0, 255.0) else {
        return Err(SohError::new(format!("the quality must be a whole number from 1 to 255, not {}. Nothing was changed.", stringify(&v, None))));
    };
    let kept = c.unused.as_ref().and_then(|u| u.systems_value.as_ref());
    if kept.is_none() && q == quality_of(c) {
        return Ok(c.clone());
    }
    let extra = c.systems.as_ref().and_then(|s| s.extra.clone()).or_else(|| kept.and_then(obj).and_then(|m| rest(m, &["quality"])));
    let unused = match &c.unused {
        Some(u) if kept.is_some() => Some(Arc::new(UnusedEntries { systems_value: None, ..(**u).clone() })),
        u => u.clone(),
    };
    Ok(Arc::new(Companion { systems: Some(Arc::new(SystemsEntry { quality: quality as u8, extra })), unused, ..(**c).clone() }))
}
