// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The volumes a spacecraft gives its systems, and the game's rule that holds their sum to the hull volume
//! (checks/volumes.ts): AuScDesignProps::SumVolumeSliders and LimitVolumeSliders. Numbers in parentheses are lines of
//! OpenShoresMain@1c4a45c src/lib/designer/spacecraft/workflow/auscdesignprops.cpp.

use crate::checks::problem::{designer, format_game_number, Problem, Severity, M3};
use crate::checks::report::{is_bay, is_ftl_drive};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::HULL;
use crate::format::parts::{Part, PartBody, PartId};
use crate::format::props::{decode_props, Bay, DesignProps};
use crate::geometry::rays::face_list_extents;
use crate::js::jsnum::{fround, js_max, js_min};
use crate::vec3::Vec3;
use std::sync::Arc;
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Which stored volume: one of the design's own, or the bay or drive of a part (`bay:12`, `ftl:7`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum VolumeKey {
    Armor,
    Capacitor,
    Cryo,
    Fuel,
    Hold,
    LifeSupport,
    ManeuverDrive,
    PowerPlant,
    Sensors,
    Shields,
    Framework,
    Bay(PartId),
    Ftl(PartId),
}

impl VolumeKey {
    /// The ones that aren't a part's, by the name the TypeScript core gives each.
    const FIXED: [(VolumeKey, &'static str); 11] = [
        (VolumeKey::Armor, "armor"),
        (VolumeKey::Capacitor, "capacitor"),
        (VolumeKey::Cryo, "cryo"),
        (VolumeKey::Fuel, "fuel"),
        (VolumeKey::Hold, "hold"),
        (VolumeKey::LifeSupport, "lifeSupport"),
        (VolumeKey::ManeuverDrive, "maneuverDrive"),
        (VolumeKey::PowerPlant, "powerPlant"),
        (VolumeKey::Sensors, "sensors"),
        (VolumeKey::Shields, "shields"),
        (VolumeKey::Framework, "framework"),
    ];

    /// The key as text: "armor", "bay:12".
    pub fn text(self) -> String {
        match self {
            VolumeKey::Bay(id) => format!("bay:{id}"),
            VolumeKey::Ftl(id) => format!("ftl:{id}"),
            _ => Self::FIXED.iter().find(|k| k.0 == self).map_or("", |k| k.1).to_owned(),
        }
    }

    /// The key a text names, written as `text` writes it.
    pub fn from_text(s: &str) -> Option<VolumeKey> {
        let id = |n: &str| n.parse::<u16>().ok().filter(|x| x.to_string() == n).map(PartId);
        match s.split_once(':') {
            Some(("bay", n)) => id(n).map(VolumeKey::Bay),
            Some(("ftl", n)) => id(n).map(VolumeKey::Ftl),
            _ => Self::FIXED.iter().find(|k| k.1 == s).map(|k| k.0),
        }
    }
}

#[derive(Clone)]
pub struct Allocation {
    pub key: VolumeKey,
    /// Whole cubic meters.
    pub m3: f64,
}

#[derive(Clone)]
pub struct Rebalanced {
    pub allocations: Vec<Allocation>,
    /// What changed, in the same order: cubic meters gained, or lost when negative.
    pub moved: Vec<RebalancedMoved>,
}

#[derive(Clone)]
pub struct RebalancedMoved {
    pub key: VolumeKey,
    pub by: f64,
}

/// Above this excess the game takes shares; up to it, 1 m³ at a time (1098).
const SHARE_ABOVE_M3: f64 = 250.0;

/// A spacecraft's volumes in the order the rule visits them (1042-1062): armor, bays, capacitor, cryo berths, FTL drives, fuel,
/// hold, life support, maneuver drive, power plant, sensors, shields, framework. [] for a building and for properties that can't
/// be read.
///
/// Bays and drives are as SyncBaysAndFTLDrives leaves them (OpenShoresMain@1c4a45c
/// src/lib/data/designs/auscdesign.cpp:1873-1904): one for each bay or drive part that isn't omitted, 0 when the design stores
/// none, and stored volumes of parts that are gone dropped. The game keeps them in hashes with no fixed order; by part id is
/// Drydock's order.
///
/// Sensors and shields are always listed. The game leaves their sliders out when the design has no station for them (451, 480), so
/// a volume left behind escapes its sum; here it counts.
pub fn allocations(d: &Arc<Design>) -> Result<Vec<Allocation>, SohError> {
    let Some(DesignProps::Spacecraft(_, t)) = decode_props(&d.head)? else { return Ok(vec![]) };
    let index = d.parts.index();
    let live: Vec<&Arc<Part>> = d.parts.iter().enumerate().filter(|(i, _)| index.is_live(*i as u32)).map(|(_, p)| p).collect();
    let synced = |stored: &[Bay], key: fn(PartId) -> VolumeKey, member: &dyn Fn(&Arc<Part>) -> Result<bool, SohError>| -> Result<Vec<Allocation>, SohError> {
        let mut ids = vec![];
        for p in &live {
            if member(p)? {
                ids.push(p.id);
            }
        }
        ids.sort();
        // A repeated id keeps its last volume, as QHash::insert does.
        let m3 = |id: PartId| stored.iter().rev().find(|b| b.part_id == id.0).map_or(0.0, |b| f64::from(b.m3));
        Ok(ids.into_iter().map(|id| Allocation { key: key(id), m3: m3(id) }).collect())
    };
    let one = |key: VolumeKey, m3: u32| Allocation { key, m3: f64::from(m3) };
    let mut out = vec![one(VolumeKey::Armor, t.armor.unwrap_or(0))];
    out.extend(synced(&t.bays, VolumeKey::Bay, &|p| Ok(is_bay(p)))?);
    out.extend([one(VolumeKey::Capacitor, t.capacitor), one(VolumeKey::Cryo, t.cryo_berths)]);
    out.extend(synced(&t.ftl, VolumeKey::Ftl, &is_ftl_drive)?);
    out.extend([
        one(VolumeKey::Fuel, t.fuel),
        one(VolumeKey::Hold, t.hold),
        one(VolumeKey::LifeSupport, t.life_support),
        one(VolumeKey::ManeuverDrive, t.maneuver_drive),
        one(VolumeKey::PowerPlant, t.power_plant),
        one(VolumeKey::Sensors, t.sensors),
        one(VolumeKey::Shields, t.shields),
        one(VolumeKey::Framework, t.skeleton.unwrap_or(0)),
    ]);
    Ok(out)
}

/// The sum of the volumes (SumVolumeSliders, 1042-1062).
pub fn allocated_total(a: &[Allocation]) -> f64 {
    a.iter().fold(0.0, |sum, x| sum + x.m3)
}

fn total(v: &[f64]) -> f64 {
    v.iter().fold(0.0, |sum, x| sum + x)
}

/// The volumes after the designer's rule for a change to `held`, the slider the user moved (LimitVolumeSliders, 1064-1434); None
/// when none was. `a` holds whole numbers, in the order `allocations` gives, with the new value already in it. The result adds up
/// to `hull_volume` whenever `a` lists the framework.
///
/// Over the hull volume, the others give way: the framework alone when it holds enough, else shares of everything above an excess
/// of 250 m³, else 1 m³ at a time from the largest. Under it, the framework takes the spare, held or not, so a framework lowered
/// by hand springs back.
///
/// A hull volume of 0, or one that isn't computed, changes nothing: the caller says why. Two differences from the game: the sum
/// can't overflow a 32-bit int here, and see "Drydock's addition" below.
pub fn rebalance(a: &[Allocation], hull_volume: f64, held: Option<&VolumeKey>) -> Result<Rebalanced, SohError> {
    if !(hull_volume > 0.0 && hull_volume.is_finite()) {
        return Ok(Rebalanced { allocations: a.to_vec(), moved: vec![] });
    }
    // Every slider's range is 0 to the hull volume, and QSlider::setValue keeps a value inside it (244).
    let mut v: Vec<f64> = a.iter().map(|x| js_min(js_max(x.m3, 0.0), hull_volume)).collect();
    let is_held: Vec<bool> = a.iter().map(|x| Some(&x.key) == held).collect();
    let framework = a.iter().position(|x| x.key == VolumeKey::Framework);
    let remove = total(&v) - hull_volume;

    if remove > 0.0 {
        match framework {
            Some(f) if !is_held[f] && v[f] >= remove => v[f] -= remove, // 1093-1097
            _ => {
                if remove > SHARE_ABOVE_M3 {
                    take_shares(&mut v, &is_held, remove);
                }
                // 1307-1363. Drydock's addition: a total still over after the shares comes here too. The game stops there, and at
                // most logs it (1304-1305).
                let over = total(&v) - hull_volume;
                take_from_largest(&mut v, &is_held, over);
            }
        }
    } else if let (true, Some(f)) = (remove < 0.0, framework) {
        v[f] -= remove; // 1422-1431
    }

    let allocations: Vec<Allocation> = a.iter().zip(&v).map(|(x, m3)| Allocation { key: x.key, m3: *m3 }).collect();
    let moved = a.iter().zip(&v).map(|(x, m3)| RebalancedMoved { key: x.key, by: m3 - x.m3 }).filter(|x| x.by != 0.0).collect();
    Ok(Rebalanced { allocations, moved })
}

/// 1098-1306: each volume not held, in order, gives its share of `remove`, rounded up and capped at what is left to take. The
/// game's quirk: a float share can round to more than its slider holds; the slider stops at 0, but the whole share counts as taken,
/// so the total can end over.
fn take_shares(v: &mut [f64], is_held: &[bool], remove: f64) {
    let removable = fround(v.iter().zip(is_held).fold(0.0, |sum, (x, held)| if *held { sum } else { sum + x }));
    let mut removed = 0.0;
    for (value, held) in v.iter_mut().zip(is_held) {
        if removed >= remove {
            break;
        }
        if *held || *value == 0.0 {
            continue;
        }
        // float f = (float)v / (float)totalRemovable; int r = (int)ceilf(f * remove); (1137-1138)
        let f = fround(fround(*value) / removable);
        let mut r = fround(f * fround(remove)).ceil();
        if r == 0.0 {
            r = 1.0;
        } else if r + removed > remove {
            r = remove - removed;
        }
        *value = js_max(0.0, *value - r);
        removed += r;
    }
}

/// 1311-1362: 1 m³ at a time from the largest volume not held, the first in order on a tie, until `over` is taken.
fn take_from_largest(v: &mut [f64], is_held: &[bool], mut over: f64) {
    while over > 0.0 {
        let mut largest: Option<usize> = None;
        for i in 0..v.len() {
            if !is_held[i] && largest.is_none_or(|l| v[i] > v[l]) {
                largest = Some(i);
            }
        }
        let Some(l) = largest.filter(|l| v[*l] != 0.0) else { return };
        v[l] -= 1.0;
        over -= 1.0;
    }
}

/// The volumes made to add up to `hull_volume` with no slider held: what a changed hull asks for.
pub fn fit_to_hull(a: &[Allocation], hull_volume: f64) -> Result<Rebalanced, SohError> {
    rebalance(a, hull_volume, None)
}

/// Drydock's rule `volumes-over-hull`: the volumes add up to more than the hull volume measured now. Drydock's Finalize
/// refuses it. None when the total fits, and when there is
/// no measured hull volume to hold it to (no hull, or a hull past the size limit: their own checks say so).
pub fn volumes_over_hull(d: &Arc<Design>, hull_volume: Option<f64>) -> Result<Option<Problem>, SohError> {
    let Some(hull_volume) = hull_volume.filter(|v| *v > 0.0) else { return Ok(None) };
    let total = allocated_total(&allocations(d)?);
    if total <= hull_volume {
        return Ok(None);
    }
    let n = format_game_number;
    // Drawn on the hull: each Hull part, marked at the middle of its faces' box.
    let (mut hulls, mut points) = (vec![], vec![]);
    for p in d.parts.index().of_type(HULL).iter().filter_map(|i| d.parts.get(*i as usize)) {
        let PartBody::List { mesh, .. } = &p.body else { continue };
        if mesh.faces() > 0 {
            hulls.push(p.id);
            points.extend(face_list_extents(mesh).map(|e| -> Vec3 { std::array::from_fn(|k| (e.min[k] + e.max[k]) / 2.0) }));
        }
    }
    let problem = designer(
        "volumes-over-hull",
        Severity::Error,
        "Volumes over the hull volume.".into(),
        format!(
            "The volumes add up to {} {M3}, but the hull holds {} {M3}: {} {M3} too many. Drydock's Finalize refuses this.",
            n(total),
            n(hull_volume),
            n(total - hull_volume)
        ),
        "Fit the volumes to the hull volume: the game's rule takes the extra from the framework first, then from the others in proportion. Or make the hull bigger.".into(),
        &hulls,
    );
    Ok(Some(Problem { blocks_finalize: true, points: Some(points), ..problem }))
}
