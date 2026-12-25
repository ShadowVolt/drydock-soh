// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The Systems workspace's edits (build/systems-edits.ts): the volumes, set by the game designer's rule (checks/volumes.rs),
//! and the six modules a spacecraft holds in its properties; and what each save settles, the measured hull volume.

use crate::api::plain::{must_be, whole_number};
use crate::checks::modules::{module_info, modules, ModuleInfo, ModuleSlot};
use crate::checks::problem::{format_game_number, M3};
use crate::checks::volumes::{allocated_total, allocations, fit_to_hull, rebalance, Allocation, VolumeKey};
use crate::format::design::{Design, DesignType};
use crate::format::errors::SohError;
use crate::format::props::{decode_props, with_props, Bay, DesignProps, ScModules, ScPre, ScTail};
use crate::geometry::volume::{hull_volume, hull_volume_parts};
use crate::js::json::Map;
use crate::model::args::{quoted, FromValue};
use crate::model::change::{ChangeEvent, PartIds};
use crate::model::commands::{set_design_properties, PropsChange, SetDesignPropertiesPatch};
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("setVolumes", |a, _| {
        let set: VolumeSets = a.typed(0, "setVolumes: set")?;
        Ok(Arc::new(SetVolumes { set: set.0, o: a.object(1)? }))
    });
    makers.add("fitVolumes", |_, _| Ok(Arc::new(FitVolumes)));
    makers.add("setModule", |a, _| Ok(Arc::new(SetModule { slot: a.typed(0, "slot")?, cid: a.number(1)? })));
}

/// Said at the end of every refusal here.
const NOTHING: &str = "Nothing was changed.";

fn refusal(what: &str, why: &str) -> SohError {
    SohError::new(format!("{what}: {why}. {NOTHING}"))
}

named! {
    /// The six modules a spacecraft holds in its properties (ScModules), by the name its slot has in the module list.
    pub enum DesignModuleSlot {
        Cnc = "cnc",
        Hull = "hull",
        LifeSupport = "lifeSupport",
        ManeuverDrive = "maneuverDrive",
        PowerPlant = "powerPlant",
        Capacitor = "capacitor",
    }
}

/// The six slots' names, in the game's order.
pub const DESIGN_MODULE_SLOTS: &[&str] = &["cnc", "hull", "lifeSupport", "maneuverDrive", "powerPlant", "capacitor"];

impl DesignModuleSlot {
    /// Its name in words, as a refusal or a note says it.
    fn words(self) -> &'static str {
        match self {
            DesignModuleSlot::Cnc => "command and control",
            DesignModuleSlot::Hull => "hull",
            DesignModuleSlot::LifeSupport => "life support",
            DesignModuleSlot::ManeuverDrive => "maneuver drive",
            DesignModuleSlot::PowerPlant => "power plant",
            DesignModuleSlot::Capacitor => "capacitor",
        }
    }

    fn in_modules(self) -> ModuleSlot {
        match self {
            DesignModuleSlot::Cnc => ModuleSlot::Cnc,
            DesignModuleSlot::Hull => ModuleSlot::Hull,
            DesignModuleSlot::LifeSupport => ModuleSlot::LifeSupport,
            DesignModuleSlot::ManeuverDrive => ModuleSlot::ManeuverDrive,
            DesignModuleSlot::PowerPlant => ModuleSlot::PowerPlant,
            DesignModuleSlot::Capacitor => ModuleSlot::Capacitor,
        }
    }

    /// The module the slot holds; None when the design's version stores none.
    fn held(self, m: &ScModules) -> Option<u16> {
        match self {
            DesignModuleSlot::Cnc => Some(m.cnc),
            DesignModuleSlot::Hull => Some(m.hull),
            DesignModuleSlot::LifeSupport => Some(m.life_support),
            DesignModuleSlot::ManeuverDrive => Some(m.maneuver_drive),
            DesignModuleSlot::PowerPlant => Some(m.power_plant),
            DesignModuleSlot::Capacitor => m.capacitor,
        }
    }

    fn put(self, m: &mut ScModules, cid: u16) {
        match self {
            DesignModuleSlot::Cnc => m.cnc = cid,
            DesignModuleSlot::Hull => m.hull = cid,
            DesignModuleSlot::LifeSupport => m.life_support = cid,
            DesignModuleSlot::ManeuverDrive => m.maneuver_drive = cid,
            DesignModuleSlot::PowerPlant => m.power_plant = cid,
            DesignModuleSlot::Capacitor => m.capacitor = Some(cid),
        }
    }
}

/// A volume's name, in the game dialog's words: "Armor", "Bay 263", "FTL drive 12".
pub fn volume_name(key: &VolumeKey) -> String {
    match key {
        VolumeKey::Armor => "Armor".to_owned(),
        VolumeKey::Capacitor => "Capacitor".to_owned(),
        VolumeKey::Cryo => "Cryo berths".to_owned(),
        VolumeKey::Fuel => "Fuel".to_owned(),
        VolumeKey::Hold => "Hold".to_owned(),
        VolumeKey::LifeSupport => "Life support".to_owned(),
        VolumeKey::ManeuverDrive => "Maneuver drive".to_owned(),
        VolumeKey::PowerPlant => "Power plant".to_owned(),
        VolumeKey::Sensors => "Sensors".to_owned(),
        VolumeKey::Shields => "Shields".to_owned(),
        VolumeKey::Framework => "Framework".to_owned(),
        VolumeKey::Bay(id) => format!("Bay {id}"),
        VolumeKey::Ftl(id) => format!("FTL drive {id}"),
    }
}

/// The spacecraft's properties, or a refusal naming `what`.
fn spacecraft(d: &Design, what: &str) -> Result<(ScPre, ScTail), SohError> {
    let building = match decode_props(&d.head)? {
        Some(DesignProps::Spacecraft(pre, tail)) => return Ok((pre, tail)),
        Some(DesignProps::Building(..)) => " (this is a building)",
        None => "",
    };
    Err(refusal(what, &format!("only a spacecraft whose properties can be read has volumes and modules{building}")))
}

/// The hull volume measured now, or a refusal naming `what` and why there is none.
fn measured(d: &Arc<Design>, what: &str) -> Result<f64, SohError> {
    let parts = hull_volume_parts(d)?;
    match parts.volume {
        None => {
            let reach = match &parts.out_of_bounds[..] {
                [id] => format!("part {id} reaches"),
                ids => format!("parts {} reach", ids.iter().map(|id| id.to_string()).collect::<Vec<_>>().join(", ")),
            };
            Err(refusal(what, &format!("the hull volume isn't measured, because hull {reach} more than 800 m from the origin, past the game's size limit. Bring the hull inside it first")))
        }
        Some(0.0) => Err(refusal(what, "the design has no hull volume to share. Add Hull parts first")),
        Some(v) => Ok(v),
    }
}

/// One volume to set: its key and whole cubic meters.
#[derive(Clone)]
pub struct VolumeSet {
    /// As the caller wrote it: a design's own volume, or one of its bays or drives, which only the design can tell.
    pub key: String,
    pub m3: f64,
}

/// setVolumes's list, checked for shape: one or more { key, m3 }.
struct VolumeSets(Vec<VolumeSet>);

impl FromValue for VolumeSets {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        const WHAT: &str = "a list of one or more { key, m3 }: key 'armor', 'framework', ... or 'bay:<part id>' or 'ftl:<part id>', m3 a whole number of cubic meters";
        match v {
            Value::List(l) if !l.is_empty() => l.iter().enumerate().map(|(i, x)| VolumeSet::read(x, &format!("{place}[{i}]"), WHAT)).collect::<Result<_, _>>().map(VolumeSets),
            _ => Err(must_be(place, WHAT)),
        }
    }
}

impl VolumeSet {
    fn read(v: &Value, place: &str, what: &str) -> Result<VolumeSet, SohError> {
        let Value::Obj(m) = v else { return Err(must_be(place, what)) };
        if m.iter().any(|(k, _)| k != "key" && k != "m3") {
            return Err(must_be(place, what));
        }
        let key = match m.get("key") {
            Some(Value::Str(s)) => s.clone(),
            Some(Value::Wtf16(u)) => String::from_utf16_lossy(u),
            _ => return Err(must_be(&format!("{place}.key"), "a volume's key, like 'armor' or 'bay:263'")),
        };
        let m3 = whole_number(m.get("m3").unwrap_or(&Value::Undef), &format!("{place}.m3"))?;
        Ok(VolumeSet { key, m3 })
    }
}

fn m3_of(a: &[Allocation], k: VolumeKey) -> f64 {
    a.iter().rev().find(|x| x.key == k).map_or(0.0, |x| x.m3)
}

/// The properties that store `alloc`: the fixed volumes by the game's field names, and the bay and FTL lists with each part's
/// entry changed in place (a part with none gets one at the end). A volume this version of the format doesn't store (armor and
/// framework before version 3) is refused unless it stays 0.
fn tail_of(t: &ScTail, before: &[Allocation], alloc: &[Allocation], what: &str) -> Result<ScTail, SohError> {
    let get = |k: VolumeKey| m3_of(alloc, k) as u32;
    let nullable = |stored: Option<u32>, k: VolumeKey, name: &str| match (stored, get(k)) {
        (Some(_), v) => Ok(Some(v)),
        (None, 0) => Ok(None),
        (None, _) => Err(refusal(what, &format!("this design's version stores no {name} volume"))),
    };
    // Only the entries whose volume changed: a list the game wrote keeps the rest as it stored them.
    let list = |stored: &[Bay], id_of: fn(VolumeKey) -> Option<u16>| -> Vec<Bay> {
        let mine: Vec<Bay> = alloc.iter().filter(|a| m3_of(before, a.key) != a.m3).filter_map(|a| Some(Bay { part_id: id_of(a.key)?, m3: a.m3 as u32 })).collect();
        let given = |b: &Bay| mine.iter().find(|m| m.part_id == b.part_id).copied();
        let new = mine.iter().filter(|m| !stored.iter().any(|b| b.part_id == m.part_id));
        stored.iter().map(|b| given(b).unwrap_or(*b)).chain(new.copied()).collect()
    };
    Ok(ScTail {
        armor: nullable(t.armor, VolumeKey::Armor, "armor")?,
        skeleton: nullable(t.skeleton, VolumeKey::Framework, "framework")?,
        bays: list(&t.bays, |k| if let VolumeKey::Bay(id) = k { Some(id.0) } else { None }),
        ftl: list(&t.ftl, |k| if let VolumeKey::Ftl(id) = k { Some(id.0) } else { None }),
        capacitor: get(VolumeKey::Capacitor),
        cryo_berths: get(VolumeKey::Cryo),
        fuel: get(VolumeKey::Fuel),
        hold: get(VolumeKey::Hold),
        life_support: get(VolumeKey::LifeSupport),
        maneuver_drive: get(VolumeKey::ManeuverDrive),
        power_plant: get(VolumeKey::PowerPlant),
        sensors: get(VolumeKey::Sensors),
        shields: get(VolumeKey::Shields),
        ..t.clone()
    })
}

/// What changed between two lists of volumes, as one note: "Armor: 1,000 to 5,000 m³; Framework: 9,000 to 5,000 m³, by the
/// game's rule".
fn moved_note(before: &[Allocation], after: &[Allocation], given: &[VolumeKey]) -> Option<String> {
    let n = format_game_number;
    let parts: Vec<String> = after
        .iter()
        .filter(|a| m3_of(before, a.key) != a.m3)
        .map(|a| {
            let by = if given.contains(&a.key) { "" } else { ", by the game's rule" };
            format!("{}: {} to {} {M3}{by}", volume_name(&a.key), n(m3_of(before, a.key)), n(a.m3))
        })
        .collect();
    (!parts.is_empty()).then(|| format!("{}.", parts.join("; ")))
}

fn unchanged(d: &Arc<Design>) -> (Arc<Design>, ChangeEvent) {
    (d.clone(), ChangeEvent::design(PartIds::default()))
}

fn with_changed_props(d: &Arc<Design>, pre: ScPre, tail: ScTail) -> Result<Arc<Design>, SohError> {
    let props = Some(PropsChange::Whole(Box::new(DesignProps::Spacecraft(pre, tail))));
    Ok(set_design_properties(d, &SetDesignPropertiesPatch { props, ..SetDesignPropertiesPatch::default() })?.0)
}

/// The design with `after` stored, and the note saying what moved; the design itself when nothing did.
fn stored(d: &Arc<Design>, (pre, tail): (ScPre, ScTail), before: &[Allocation], after: &[Allocation], given: &[VolumeKey], what: &str) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let Some(note) = moved_note(before, after, given) else { return Ok(unchanged(d)) };
    let tail = tail_of(&tail, before, after, what)?;
    Ok((with_changed_props(d, pre, tail)?, ChangeEvent { notes: vec![note], ..ChangeEvent::design(PartIds::default()) }))
}

/// Sets the volumes in `set`, in order, as the game's Spacecraft Design Properties dialog would take each slider
/// (LimitVolumeSliders after each, checks/volumes.rs rebalance): over the hull volume the others give way, framework first;
/// under it the framework takes the spare. A value is held to 0 through the hull volume, as the slider holds it. Without
/// `by_rule` the values are stored as given, and a total over the hull volume is refused. Its note says what moved. Refused,
/// changing nothing, on a design whose hull volume isn't measured.
pub fn set_volumes(d: &Arc<Design>, set: &[VolumeSet], by_rule: bool) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    const WHAT: &str = "can't set the volumes";
    let n = format_game_number;
    let props = spacecraft(d, WHAT)?;
    let hull = measured(d, WHAT)?;
    let before = allocations(d)?;
    let mut now = before.clone();
    let mut given = vec![];
    for (i, s) in set.iter().enumerate() {
        let Some(key) = VolumeKey::from_text(&s.key).filter(|k| before.iter().any(|a| a.key == *k)) else {
            let keys = before.iter().map(|a| a.key.text()).collect::<Vec<_>>().join(", ");
            return Err(refusal(WHAT, &format!("volume {}'s key {} isn't one of this design's: {keys}", i + 1, quoted(Some(&Value::Str(s.key.clone()))))));
        };
        if s.m3.fract() != 0.0 || !(s.m3 >= 0.0 && s.m3.is_finite()) {
            return Err(refusal(WHAT, &format!("{} must be a whole number of cubic meters from 0, not {}", volume_name(&key), quoted(Some(&Value::Num(s.m3))))));
        }
        now.iter_mut().filter(|a| a.key == key).for_each(|a| a.m3 = s.m3);
        if by_rule {
            now = rebalance(&now, hull, Some(&key))?.allocations;
        }
        given.push(key);
    }
    if !by_rule {
        let total = allocated_total(&now);
        if total > hull {
            let why = format!("the volumes would add up to {} {M3}, {} {M3} more than the hull's {} {M3}. Lower some, or let the game's rule rebalance them", n(total), n(total - hull), n(hull));
            return Err(refusal(WHAT, &why));
        }
    }
    stored(d, props, &before, &now, &given, WHAT)
}

/// `set_volumes` as an edit: one undo step. The one option is `rebalance`, true when left out.
#[derive(Clone)]
pub struct SetVolumes {
    pub set: Vec<VolumeSet>,
    /// As the caller gave them: a wrong one is refused when the edit runs.
    pub o: Map,
}

impl Op for SetVolumes {
    fn label(&self) -> String {
        match &self.set[..] {
            [s] => VolumeKey::from_text(&s.key).map(|k| format!("Set {} volume", volume_name(&k))),
            _ => None,
        }
        .unwrap_or_else(|| "Set volumes".to_owned())
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        const WHAT: &str = "can't set the volumes";
        if let Some((k, _)) = self.o.iter().find(|(k, _)| *k != "rebalance") {
            return Err(refusal(WHAT, &format!("there is no option \"{k}\"; the one option is rebalance, true (the game's rule, the default) or false")));
        }
        let by_rule = match self.o.get("rebalance") {
            None | Some(Value::Undef) => true,
            Some(Value::Bool(b)) => *b,
            _ => return Err(refusal(WHAT, "rebalance must be true or false")),
        };
        let (design, told) = set_volumes(before.design(), &self.set, by_rule)?;
        Ok(Made::new(design, told))
    }
}

/// Fits the volumes to the hull volume measured now, by the game's rule with no slider held (fit_to_hull): the extra is taken
/// from the framework first, or the spare goes into it. What the game's dialog does when it opens. The same design when they
/// already fit; refused, changing nothing, on a design whose hull volume isn't measured.
pub fn fit_volumes(d: &Arc<Design>) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    const WHAT: &str = "can't fit the volumes to the hull";
    let props = spacecraft(d, WHAT)?;
    let hull = measured(d, WHAT)?;
    let before = allocations(d)?;
    stored(d, props, &before, &fit_to_hull(&before, hull)?.allocations, &[], WHAT)
}

/// `fit_volumes` as an edit: one undo step.
#[derive(Clone)]
pub struct FitVolumes;

impl Op for FitVolumes {
    fn label(&self) -> String {
        "Fit volumes to the hull".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, told) = fit_volumes(before.design())?;
        Ok(Made::new(design, told))
    }
}

/// The modules a design-level slot takes, from the catalog (checks/modules.rs).
pub fn modules_of_slot(slot: DesignModuleSlot) -> Vec<ModuleInfo> {
    modules().iter().filter(|m| m.slot == slot.in_modules()).cloned().collect()
}

/// Swaps the module in one of the six slots a spacecraft holds in its properties for the module `cid`, which must be one of
/// that slot's (modules_of_slot). Volumes, parts and every other setting stay. Refused, changing nothing, for a module of
/// another system (the refusal lists the ones that fit) and for a slot the design's version doesn't store.
#[derive(Clone)]
pub struct SetModule {
    /// As the caller wrote it.
    pub slot: String,
    pub cid: f64,
}

impl SetModule {
    fn info(&self) -> Option<ModuleInfo> {
        Some(self.cid).filter(|c| c.fract() == 0.0 && (0.0..=65535.0).contains(c)).and_then(|c| module_info(c as u16))
    }
}

impl Op for SetModule {
    fn label(&self) -> String {
        match (self.info(), DesignModuleSlot::from_name(&self.slot)) {
            (Some(info), Some(slot)) => format!("Swap the {} module to {}", slot.words(), info.name),
            _ => "Swap a module".to_owned(),
        }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        const WHAT: &str = "can't swap the module";
        let d = before.design();
        let Some(slot) = DesignModuleSlot::from_name(&self.slot) else {
            let it = quoted(Some(&Value::Str(self.slot.clone())));
            return Err(refusal(WHAT, &format!("the slot {it} isn't one of {}; stations and turrets take their modules with setPartSettings", DESIGN_MODULE_SLOTS.join(", "))));
        };
        let info = self.info();
        let Some(cid) = info.as_ref().filter(|m| m.slot == slot.in_modules()).map(|m| m.cid) else {
            let cid = quoted(Some(&Value::Num(self.cid)));
            let it = info.map_or_else(|| format!("{cid} isn't a ship module id"), |m| format!("{} ({cid}) is a module of another system", m.name));
            let fits = modules_of_slot(slot).iter().map(|m| format!("{} ({})", m.name, m.cid)).collect::<Vec<_>>().join(", ");
            return Err(refusal(WHAT, &format!("{it}. The {} modules are {fits}", slot.words())));
        };
        let (mut pre, tail) = spacecraft(d, WHAT)?;
        let (design, told) = match slot.held(&pre.modules) {
            None => return Err(refusal(WHAT, &format!("this design's version stores no {} module", slot.words()))),
            Some(now) if now == cid => unchanged(d),
            Some(_) => {
                slot.put(&mut pre.modules, cid);
                (with_changed_props(d, pre, tail)?, ChangeEvent::design(PartIds::default()))
            }
        };
        Ok(Made::new(design, told))
    }
}

/// The design with the hull volume measured now (hull_volume_parts) in its stored figure, which the game's report shows beside
/// the measured one. Not an edit: the two real saves settle it (the host's save for disk, the tools' save_design), so a saved
/// file holds the figure its hull gives. The same design when the stored figure is right, when the volume isn't measured (a
/// hull past the size limit keeps its stored figure), and for anything but a spacecraft whose properties can be written.
pub fn store_hull_volume(d: &Arc<Design>) -> Result<Arc<Design>, SohError> {
    if d.head.design_type != DesignType::Spacecraft {
        return Ok(d.clone());
    }
    let Some(DesignProps::Spacecraft(pre, tail)) = decode_props(&d.head)? else { return Ok(d.clone()) };
    match hull_volume(d)? {
        Some(v) if f64::from(pre.hull_volume) != v => {
            let props = DesignProps::Spacecraft(ScPre { hull_volume: v as u32, ..pre }, tail);
            Ok(with_props(d, &props).unwrap_or_else(|_| d.clone()))
        }
        _ => Ok(d.clone()),
    }
}

/// store_hull_volume as a step of the core's own, for the document's settle: no undo step, redo kept.
#[derive(Clone)]
pub struct SettleHullVolume;

impl Op for SettleHullVolume {
    fn label(&self) -> String {
        "Store the measured hull volume".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        Ok(Made::new(store_hull_volume(before.design())?, ChangeEvent::design(PartIds::default())))
    }
}
