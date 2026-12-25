// SPDX-License-Identifier: MIT
//! The companion file's rules that need the design read as station sets and crew spots (build/companion-rules.ts):
//! which of its entries are stale, all kinds together (what dropStaleEntries removes), and where a saved probe's end is.

use crate::build::crew_spots::crew_spots;
use crate::build::station_sets::station_sets;
use crate::companion::index::{stale_entries, StaleEntryWhere};
use crate::companion::index::StaleEntry;
use crate::companion::{Companion, ProbeEnd};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::planned::Makers;
use crate::vec3::Vec3;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Every companion entry the readers report as stale, in the order station sets, probes, live
/// symmetry, links, sketches, part names, hidden faces, door records, props, placed props, the rooms record:
/// stationSets().stale (an override naming a part the design doesn't hold, or one that can't be applied), and the probes,
/// live symmetry, linked groups, sketches, part names and hidden faces staleEntries reports (a part end, a symmetric
/// part, a linked copy or a named part the design doesn't hold, a picture the companion doesn't, a hidden face matching
/// none of its part's faces, a prop member or a placed prop's part the design doesn't hold, a part a room or link names
/// that the design doesn't hold). This is what dropStaleEntries removes.
pub fn companion_stale_entries(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<StaleEntry>, SohError> {
    use StaleEntryWhere::StationSets;
    let mut out = station_sets(d, Some(c))?.stale;
    out.extend(stale_entries(d, c)?.into_iter().filter(|e| e.where_ != StationSets));
    Ok(out)
}

/// Where a saved probe's end is: an `at` end's point, or a `part` end's first crew spot (crewSpots order: a station's operator before a medic station's patient).
pub fn probe_end_place(d: &Arc<Design>, end: &ProbeEnd) -> Result<Option<Vec3>, SohError> {
    Ok(match end {
        ProbeEnd::At(at) => Some(*at),
        ProbeEnd::Part(id) => crew_spots(d, Some(*id))?.first().map(|s| s.at),
    })
}
