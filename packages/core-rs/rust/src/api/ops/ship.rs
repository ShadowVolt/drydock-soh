// SPDX-License-Identifier: MIT
//! What the game's Design Properties dialog holds of a ship, for the Ship panel: its fields, what each structure would ask of
//! this ship, and what each streamlining costs it.

use super::{ops, On};
use crate::api::plain_in::units;
use crate::api::plain_out::{plain, plain_names};
use crate::checks::diagnostics_collision::live_of;
use crate::checks::diagnostics_play::ground_doors;
use crate::checks::diagnostics_streamline::{streamlining_figures, StreamliningFigures};
use crate::checks::report::{build_ship_report, BuildShipReportO, ShipReport};
use crate::format::design::Design;
use crate::format::design_fields::{design_fields, design_name_from, name_trouble as trouble_of, SPACECRAFT_STRUCTURES};
use crate::format::part_types::LANDING_GEAR;
use crate::js::json::string_value;
use crate::ops::Ops;
use crate::wire::{SohError, Value};
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops, "ship.page" => page, "ship.nameTrouble" => name_trouble, "ship.nameFrom" => name_from);
}

pub struct ShipAsk {
    pub on: On,
    /// The quality the hits are worked out at; None for the design's own Min Quality.
    pub quality: Option<f64>,
}

named! {
    /// Why a structure doesn't suit the ship as it is.
    pub enum Unfit {
        /// A Starship with no FTL drive at all: Finalize refuses it (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:571-580).
        NoFtlDrive = "noFtlDrive",
        /// The same with a drive that has no volume.
        NoFtlVolume = "noFtlVolume",
        /// A Spaceship with a working FTL drive: Finalize takes it, and the game calls it a ship without one.
        HasFtl = "hasFtl",
        /// A Station with landing gear or an entrance to the ground: it is built in orbit and stays there.
        Lands = "lands",
    }
}
plain_names!(Unfit);

/// One structure the dialog offers.
pub struct StructureChoice {
    pub name: String,
    pub value: f64,
    pub unfit: Option<Unfit>,
}

pub struct ShipPage {
    pub name: Value,
    /// As plain text.
    pub description: Value,
    /// The game's numbers, as stored: one the dialog can't show too.
    pub structure: f64,
    pub streamlining: f64,
    /// None in a design of a version that stores none.
    pub landing: Option<f64>,
    pub orbit: Option<f64>,
    pub structures: Vec<StructureChoice>,
    /// The structure that suits the ship when the one it has doesn't, or is none the dialog offers.
    pub instead: Option<f64>,
    pub streamlinings: Vec<StreamliningFigures>,
}

plain! {
    ShipAsk { on, quality }
    NameAsk { name }
    StructureChoice { name, value, unfit }
    StreamliningFigures { name, streamline, mass_hull_kg, mass_kg, structure_hits }
    ShipPage { name, description, structure, streamlining, landing, orbit, structures, instead, streamlinings }
}

pub struct NameAsk {
    pub name: Value,
}

/// Why the game wouldn't take a name, as typed so far; None for one it takes.
pub fn name_trouble(a: NameAsk) -> Result<Option<String>, SohError> {
    Ok(trouble_of(&units(&a.name)?))
}

/// A name the game takes, made from a file's; empty when nothing of it is left.
pub fn name_from(a: NameAsk) -> Result<Value, SohError> {
    Ok(string_value(&design_name_from(&units(&a.name)?)))
}

const STARSHIP: f64 = 1.0;
const SPACESHIP: f64 = 2.0;
const STATION: f64 = 4.0;

fn unfit(r: &ShipReport, lands: bool, structure: f64) -> Option<Unfit> {
    let ftl = r.ftl_drives.values().any(|f| f.volume > 0.0);
    match structure {
        s if s == STARSHIP && !ftl => Some(if r.ftl_drives.is_empty() { Unfit::NoFtlDrive } else { Unfit::NoFtlVolume }),
        s if s == SPACESHIP && ftl => Some(Unfit::HasFtl),
        s if s == STATION && lands => Some(Unfit::Lands),
        _ => None,
    }
}

/// None for a building, or a design whose properties can't be read.
pub fn page(a: ShipAsk) -> Result<Option<ShipPage>, SohError> {
    let d: &Arc<Design> = a.on.0.design();
    let Some(r) = build_ship_report(d, &BuildShipReportO { quality: a.quality })? else { return Ok(None) };
    let f = design_fields(d)?;
    let lands = !live_of(d, &[LANDING_GEAR]).is_empty() || !ground_doors(d)?.is_empty();
    let structures: Vec<StructureChoice> =
        SPACECRAFT_STRUCTURES.iter().map(|&(name, n)| StructureChoice { name: name.to_owned(), value: f64::from(n), unfit: unfit(&r, lands, f64::from(n)) }).collect();
    // A drive that only lacks its volume is one the user means to have.
    let fits = structures.iter().any(|s| s.value == r.structure && matches!(s.unfit, None | Some(Unfit::NoFtlVolume)));
    let instead = (!fits).then(|| if r.ftl_drives.is_empty() { SPACESHIP } else { STARSHIP });
    Ok(Some(ShipPage {
        name: string_value(&f.name),
        description: string_value(&f.description),
        structure: r.structure,
        streamlining: r.streamline,
        landing: r.landing_orient,
        orbit: r.station_orient,
        structures,
        instead,
        streamlinings: streamlining_figures(&r),
    }))
}
