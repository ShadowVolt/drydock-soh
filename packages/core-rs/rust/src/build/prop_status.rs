// SPDX-License-Identifier: MIT
//! Where each placed prop stands against its library, and a library's props' fingerprints (build/prop-status.ts).

use crate::build::kit::quoted_text;
use crate::build::place_props::{cached_prop_fingerprint, cached_prop_matches, prop_as_read, text_of, LibraryInput};
use crate::companion::placed_props::placed_props_of;
use crate::companion::prop_library::library_of;
use crate::companion::{Companion, Text};
use crate::format::errors::SohError;
use crate::js::map::JsMap;
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

named! {
    /// A placed prop's standing against its library.
    pub enum PropStatus {
        Current = "current",
        OutOfDate = "outOfDate",
        Missing = "missing",
        OtherLibrary = "otherLibrary",
        NotInLibrary = "notInLibrary",
    }
}

/// Refused for a library ref key the design doesn't hold.
pub fn no_library_ref_refusal(key: &str) -> String {
    format!("there is no library ref {}", quoted_text(key))
}

/// What refuses a status.
pub const PROP_STATUS_WHAT: &str = "can't tell the props' status";

/// Each placed prop of library ref `key`, by placed prop key: 'missing' when `lib` is null (no file read), 'otherLibrary'
/// when it isn't a prop library or its id differs from the ref's, 'notInLibrary' when the library has no prop by the
/// placed prop's key, 'outOfDate' when the prop as read now doesn't match the prop as this design last read it
/// (cachedPropMatches: its members, every byte of them in its frame with positions and normals within FUZZ, their slots'
/// contents and its door records by stable id), else 'current'. A rename of the library or the prop, a prop moved whole
/// in the library and a slot no member uses change nothing. Refused for a ref key the design doesn't hold.
pub fn prop_status(c: &Arc<Companion>, key: &str, lib: Option<&LibraryInput>) -> Result<JsMap<String, PropStatus>, SohError> {
    let props = placed_props_of(c);
    let key_text = Text::from(key);
    let held = props.libraries.get(&key_text).ok_or_else(|| SohError::new(format!("{PROP_STATUS_WHAT}: {}", no_library_ref_refusal(key))))?;
    let status_of = |prop: &Text| {
        let Some(lib) = lib else { return PropStatus::Missing };
        let Some(l) = library_of(&lib.companion).filter(|l| l.id == held.id) else { return PropStatus::OtherLibrary };
        if l.props.get(prop).is_none() {
            return PropStatus::NotInLibrary;
        }
        // A prop whose members' settings can't be read matches no cache.
        match (prop_as_read(lib, &text_of(prop)), held.cache.get(prop)) {
            (Ok(Some(now)), Some(was)) if cached_prop_matches(was, &now) => PropStatus::Current,
            _ => PropStatus::OutOfDate,
        }
    };
    let mut by_prop: JsMap<Text, PropStatus> = JsMap::new();
    let mut out = JsMap::new();
    for (k, placed) in props.placed.iter().filter(|(_, p)| p.library == key_text) {
        out.set(text_of(k), *by_prop.get_or_set(placed.prop.clone(), || status_of(&placed.prop)));
    }
    Ok(out)
}

/// A fingerprint of each prop of `lib` (prop key to text) as propStatus compares it (cachedPropFingerprint of the prop as
/// read now), so the page can tell which props changed since a tab last read the library. A prop whose member settings
/// can't be read gets 'unreadable'. Empty for a design that isn't a prop library.
pub fn prop_fingerprints(lib: &LibraryInput) -> JsMap<String, String> {
    let l = library_of(&lib.companion);
    let of = |key: &Text| match prop_as_read(lib, &text_of(key)) {
        Ok(Some(now)) => cached_prop_fingerprint(&now),
        _ => "unreadable".to_owned(),
    };
    l.iter().flat_map(|l| l.props.iter()).map(|(key, _)| (text_of(key), of(key))).collect()
}
