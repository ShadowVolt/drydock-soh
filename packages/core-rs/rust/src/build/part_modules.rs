// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The module a station, console or turret holds, what else fits it, and swapping it (build/part-modules.ts).

use crate::build::crew_spots::title_of;
use crate::build::rooms::{num_setting, settings};
use crate::checks::data::sys;
use crate::checks::modules::{module_info, modules_for};
use crate::checks::problem::M3;
use crate::checks::report::{counting_station, part_module_system};
use crate::checks::volumes::{allocations, VolumeKey};
use crate::format::parts::Part;
use crate::js::jsnum::to_js_string;
use crate::model::change::ChangeEvent;
use crate::model::commands::set_part_settings;
use crate::model::settings::SettingValue;
use crate::checks::data::ScSystem;
use crate::checks::modules::ModuleInfo;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("setPartModule", |a, _| Ok(Arc::new(SetPartModule { id: a.id(0)?, cid: a.number(1)? })));
}

/// A station's, console's or turret's module, and what else fits it.
#[derive(Clone)]
pub struct PartModule {
    pub part: PartId,
    /// The system the part's module drives (partModuleSystem).
    pub system: ScSystem,
    /// The module it stores, by commodity id.
    pub module: u16,
    /// The modules that fit it, by id: every module of its system.
    pub fits: Vec<ModuleInfo>,
    /// Whether the ship uses this part's module.
    pub counts: bool,
    /// For shields and sensors, the station whose module the ship uses; for any other system, the part itself.
    pub first: PartId,
}

/// Swaps the module of station, console or turret `id` for module `cid`, which must be of the part's system (partModule's `fits`).
#[derive(Clone)]
pub struct SetPartModule {
    pub id: PartId,
    pub cid: f64,
}

impl Op for SetPartModule {
    fn label(&self) -> String {
        match info_of(self.cid) {
            Some(info) => format!("Swap the module of part {} to {}", self.id, info.name),
            None => format!("Swap the module of part {}", self.id),
        }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, change) = set_part_module(before.design(), self.id, self.cid)?;
        Ok(Made::new(design, change))
    }
}

/// Part `id`'s module and what fits it; null when the part holds no module a user picks: a part of another type (a helm,
/// navigator, command or power relay station stores one the game sets itself), one saved by an old version with no place
/// for it (a turret before part version 1), and a part the design doesn't hold.
pub fn part_module(d: &Arc<Design>, id: PartId) -> Result<Option<PartModule>, SohError> {
    let Some(p) = d.parts.held(id) else { return Ok(None) };
    let system = part_module_system(p.ty);
    let Some(module) = num_setting(p, "module").filter(|_| system != sys::COUNT) else { return Ok(None) };
    let one = system == sys::SHIELD || system == sys::SENSOR;
    let first = if one { counting_station(d, system)?.unwrap_or(id) } else { id };
    Ok(Some(PartModule { part: id, system, module: module as u16, fits: modules_for(&system), counts: !one || first == id, first }))
}

/// Said at the end of every refusal here.
const NOTHING: &str = "Nothing was changed.";

/// The module a commodity's number names.
fn info_of(cid: f64) -> Option<ModuleInfo> {
    ((0.0..=65535.0).contains(&cid) && cid.fract() == 0.0).then(|| module_info(cid as u16)).flatten()
}

/// `SetPartModule` on a design.
pub fn set_part_module(d: &Arc<Design>, id: PartId, cid: f64) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let no = |s: String| SohError::new(format!("can't swap the module of part {id}: {s}. {NOTHING}"));
    let named = |p: &Part| format!("part {} ({})", p.id, title_of(p.ty));
    let p = d.parts.held(id).ok_or_else(|| no(format!("the design has no part {id}")))?;
    let system = part_module_system(p.ty);
    if system == sys::COUNT {
        return Err(no(format!("{} holds no module you can choose. Engineer, fire control, medic, sensor, shield and transporter stations and consoles take one, and so do turrets", named(p))));
    }
    if num_setting(p, "module").is_none() {
        return Err(no(format!("{} was saved by an old version of the game, which kept no module for it", named(p))));
    }
    let fits = modules_for(&system);
    let info = info_of(cid);
    if !info.as_ref().is_some_and(|i| fits.iter().any(|m| m.cid == i.cid)) {
        let number = to_js_string(cid);
        let it = info.map_or_else(|| format!("{number} isn't a ship module id"), |i| format!("{} ({number}) is a module of another system", i.name));
        let title = title_of(p.ty);
        let a = if title.starts_with(['A', 'E', 'I', 'O', 'U']) { "An" } else { "A" };
        let list: Vec<String> = fits.iter().map(|m| format!("{} ({})", m.name, m.cid)).collect();
        return Err(no(format!("{it}. {a} {title} takes {}", list.join(", "))));
    }
    let (design, change) = set_part_settings(d, id, &settings([("module", SettingValue::Num(cid))]))?;
    if design.rev == d.rev {
        return Ok((design, change));
    }
    let drive = |d: &Arc<Design>| Ok::<_, SohError>(allocations(d)?.into_iter().find(|a| a.key == VolumeKey::Ftl(id)).map(|a| a.m3));
    if drive(d)?.is_some() || drive(&design)? != Some(0.0) {
        return Ok((design, change));
    }
    Ok((design, change.with_notes([format!("FTL drive {id} starts with 0 {M3}. Give it volume, or the drive can't engage.")])))
}
