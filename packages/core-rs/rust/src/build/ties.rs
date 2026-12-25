// SPDX-License-Identifier: MIT
//! What becomes of the part references a copied part stores (build/ties.ts), one rule for every tool that copies parts.

use crate::format::parts::part_type_name;
use crate::model::settings::{part_refs, refs_readable};
use crate::format::errors::SohError;
use crate::format::parts::{Part, PartId};
use crate::js::map::JsMap;
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Why tiedRefs refuses a part, after the part's name: its stored references don't decode.
pub const TIES_UNREADABLE: &str = "has part references in its settings, and they can't be read";

#[derive(Clone)]
pub struct TiedRefsResult {
    pub values: JsMap<String, f64>,
    pub cleared: Vec<TiedRefsResultCleared>,
}

#[derive(Clone)]
pub struct TiedRefsResultCleared {
    pub name: String,
    pub was: f64,
}

/// The one ties-inside rule: part `p`'s references set for its copy under `newId`, each naming another copied part
/// renumbered by `map` (old id to new id), one naming `p` itself set to `newId`; one naming a part not copied cleared to
/// 0 and listed in `cleared` with the id it named. References already 0 are left out. Returns data only: the caller words
/// its notes. Throws SohError (TIES_UNREADABLE) for a part whose references can't be read.
pub fn tied_refs(p: &Arc<Part>, new_id: PartId, map: &JsMap<u32, u32>) -> Result<TiedRefsResult, SohError> {
    if !refs_readable(p) {
        return Err(SohError::new(format!("part {} ({}) {TIES_UNREADABLE}", p.id, part_type_name(p.ty))));
    }
    let mut out = TiedRefsResult { values: JsMap::new(), cleared: vec![] };
    for (name, id) in part_refs(p) {
        let to = map.get(&u32::from(id.0)).copied().or((id == p.id).then_some(u32::from(new_id.0)));
        if to.is_none() {
            out.cleared.push(TiedRefsResultCleared { name: name.to_owned(), was: f64::from(id.0) });
        }
        out.values.set(name.to_owned(), f64::from(to.unwrap_or(0)));
    }
    Ok(out)
}
