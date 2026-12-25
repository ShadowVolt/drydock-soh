// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What a fight takes from a ship, the user's own or the target, and what it has to take: hit points by system, the six sides of a shield, stun, fire and acid. Both ships have the same record, so
//! there is one hit (hit.rs) for both. Cites are OpenShoresMain@063e763 src/lib/: `dasc` and `davessel` in atom/entities/vehicles/, `audamage` in data/core/.
//!
//! Only hit.rs changes a `Hurt`, but for `Hurt::second` here.

use crate::checks::calc::calculate;
use crate::checks::combat::{combat_report, equipment_volume_hits, CombatValuesHitsKey as Key};
use crate::checks::data::{sc_module_system, sys};
use crate::checks::fight::{target_from, Target as Toughness};
use crate::checks::report::ShipReport;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::preview::given::Ms;
use crate::preview::works::{Side, SysId};
use crate::vec3::{sub, Vec3};

/// The sides of a shield, in the order of `Works::shield_charge`.
pub const SIDES: [Side; 6] = [Side::Front, Side::Back, Side::Left, Side::Right, Side::Top, Side::Bottom];
/// Fire and acid go on once in so many ms (DaUnit::TickConditions, atom/entities/units/daunit.cpp:1424-1437).
pub const CONDITIONS_MS: Ms = 10_000;

/// AuPoint::Direction (math/aupoint.h:161-184): the side of a place, by its longest axis from the middle of the design's hull box. Of two as long, z goes before y and y before x.
pub fn side_of(at: &Vec3, middle: &Vec3) -> Side {
    let [x, y, z] = sub(at, middle);
    if x.abs() > y.abs() && x.abs() > z.abs() {
        if x > 0.0 { Side::Right } else { Side::Left }
    } else if y.abs() > z.abs() {
        if y > 0.0 { Side::Front } else { Side::Back }
    } else if z > 0.0 {
        Side::Top
    } else {
        Side::Bottom
    }
}

/// The six sides as a shot meets them: a copy, worked out when it is asked. `None` in place of it: no shield is up at all.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sides {
    /// Units of the capacitor.
    pub charge: [f64; 6],
    /// Seconds for which a side stays scrambled (m_ShieldScram).
    pub down: [u8; 6],
}

impl Sides {
    /// Whether a side stops a shot (dasc.cpp:11433).
    pub fn holds(&self, side: Side) -> bool {
        self.charge[side as usize] as f32 > 2.0 && self.down[side as usize] == 0
    }
    /// ShieldsBlockWeapons (davessel.h:4293-4308): **while any side holds the bubble is there,** and what flies bursts on or in it, on whichever side it comes.
    pub fn any_holds(&self) -> bool {
        SIDES.into_iter().any(|s| self.holds(s))
    }
}

/// Something of the ship that can be damaged: one of what SystemIds lists (data/designs/auscreport.cpp:5827-5880).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Harmable {
    pub id: SysId,
    /// SystemHits (:5740-5818).
    pub most: u32,
    /// Hits of damage. **It can be more than `most`:** a hit goes whole into the system it is drawn for (audamage.cpp:171-197).
    pub hurt: u32,
    /// Of `hurt`, the parts that burned out, 10 hits each (AuDamage::m_Parts). The game keeps them apart from the plain hits, which stop at 2^32 - 1; the sum of both is a 32-bit one.
    pub burned: u32,
}

impl Harmable {
    pub fn left(&self) -> u32 {
        self.most.saturating_sub(self.hurt)
    }
}

/// m_StunEndMs and m_StunStartMs (davessel.h:1628-1656).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Stun {
    began: Ms,
    ends: Ms,
}

impl Stun {
    pub fn is_on(&self, now: Ms) -> bool {
        self.ends > now
    }
    /// AddStun: 3 s a hit and 6 in all, and then 10 s of peace. Whether it took.
    pub fn add(&mut self, seconds: f32, now: Ms) -> bool {
        const PER_HIT_S: f32 = 3.0;
        const IN_ALL_MS: Ms = 6_000;
        const IMMUNE_MS: Ms = 10_000;
        if self.ends > 0 && now >= self.ends && now < self.ends + IMMUNE_MS {
            return false;
        }
        if now >= self.ends {
            self.began = now;
        }
        let ends = now.max(self.ends) + (seconds.min(PER_HIT_S) * 1000.0) as Ms;
        self.ends = ends.min(self.began + IN_ALL_MS);
        true
    }
}

/// AuConAcid (atom/core/aucondition.h).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Acid {
    /// The damage it began with, as the game keeps it in a byte (AuConAcid's constructor).
    pub strength: u8,
    pub quality: u8,
    pub since: Ms,
}

/// Why it was destroyed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ended {
    /// "Structure buckled due to excess damage."
    Structure,
    /// No undamaged system was left for a hit that goes to one (DamageSystem, dasc.cpp:3148-3152).
    NoSystemLeft,
}

/// What a ship has to take, and what it has taken. The charge of its shield is not here: the user's ship has it in `Works`, the target in `Foe` (`hit::Struck` brings the two together).
#[derive(Clone)]
pub struct Hurt {
    /// The hull and the shield as a hit asks for them, the estimate's own record.
    pub of: Toughness,
    /// Hull, hold and fuel first, then the rest, each by system and part. In the game a hash orders them, and only the dice tell the two orders apart.
    pub systems: Vec<Harmable>,
    pub down: [u8; 6],
    pub stun: Stun,
    pub on_fire: bool,
    pub acid: Option<Acid>,
    /// When fire and acid go on next.
    pub conditions_at: Ms,
    /// The hit that would have destroyed it, and when. The target is gone then; **the user's own ship goes on,** and only the list says so.
    pub ended: Option<(Ended, Ms)>,
}

/// IsStructural (global/world/dbcommodity.h:1265).
pub fn is_structural(id: SysId) -> bool {
    matches!(id.system, sys::HULL | sys::HOLD | sys::FUEL)
}

impl Hurt {
    /// A whole ship, or why it can't be worked out, in words for the user.
    pub fn whole(r: &ShipReport) -> Result<Result<Hurt, String>, SohError> {
        Ok(target_from(r).map(|of| Hurt { of, systems: systems_of(r), down: [0; 6], stun: Stun::default(), on_fire: false, acid: None, conditions_at: CONDITIONS_MS, ended: None }))
    }

    /// HitsDamageStructural (audamage.cpp:199-212), a quint32 sum.
    ///
    /// A framework's hit points count in DesignHitsStructural and are no system's, as in the game (HullSystemHits, auscreport.cpp:5819-5825).
    /// `hit::drawn` goes by the systems that are left.
    pub fn structural(&self) -> u32 {
        self.systems.iter().filter(|s| is_structural(s.id)).fold(0_u32, |sum, s| sum.wrapping_add(s.hurt))
    }
    /// DesignHitsStructural.
    pub fn structure(&self) -> u32 {
        self.of.structure as u32
    }
    /// SystemHits of a kind the ship has one of.
    pub fn most_of(&self, system: u8) -> u32 {
        self.systems.iter().find(|s| s.id.system == system).map_or(0, |s| s.most)
    }
    pub fn left_of(&self, id: SysId) -> u32 {
        self.systems.iter().find(|s| s.id == id).map_or(0, Harmable::left)
    }
    /// IsSmoldering (davessel.cpp:18896-18905).
    pub fn smolders(&self) -> bool {
        self.structural() > self.structure() / 2
    }
    /// Whole again.
    pub fn mend(&mut self, now: Ms) {
        self.systems.iter_mut().for_each(|s| (s.hurt, s.burned) = (0, 0));
        (self.down, self.stun, self.on_fire, self.acid, self.ended) = ([0; 6], Stun::default(), false, None, None);
        self.conditions_at = now + CONDITIONS_MS;
    }
    /// ShieldStabilize (davessel.cpp:15024-15034), each second.
    pub fn stabilize(&mut self) {
        self.down.iter_mut().for_each(|s| *s = s.saturating_sub(1));
    }
}

/// SystemIds with SystemHits. What has no hits can't be drawn, so it is left out.
fn systems_of(r: &ShipReport) -> Vec<Harmable> {
    let hits = combat_report(r, &calculate(r)).hits;
    let all = |k: Key| hits.get(&k).copied().unwrap_or(0.0) as u32;
    let volume = |v: f64| equipment_volume_hits(v) as u32;
    let mut out = vec![];
    let mut add = |system: u8, which: PartId, most: u32| {
        if most > 0 {
            out.push(Harmable { id: SysId { system, which }, most, hurt: 0, burned: 0 });
        }
    };
    let one = PartId(0);
    for (system, key) in [(sys::HULL, Key::Hull), (sys::HOLD, Key::Hold), (sys::FUEL, Key::Fuel)] {
        add(system, one, all(key));
    }
    r.command_stations.keys().chain(r.crew_stations.keys()).for_each(|id| add(sys::COMMAND_AND_CONTROL, *id, 1));
    for (system, key) in [(sys::MANEUVER_DRIVE, Key::Maneuver), (sys::LIFE_SUPPORT, Key::LifeSupport), (sys::POWER_PLANT, Key::PowerPlant), (sys::SENSOR, Key::Sensor), (sys::SHIELD, Key::Shield), (sys::CAPACITOR, Key::Capacitor)] {
        add(system, one, all(key));
    }
    r.crew_stations.iter().filter(|(_, s)| sc_module_system(s.module) == sys::SURGERY_UNIT).for_each(|(id, _)| add(sys::SURGERY_UNIT, *id, 1));
    r.transporters.iter().for_each(|(id, t)| add(sys::TRANSPORTER, *id, t.pads as u32));
    r.turrets.keys().for_each(|id| add(sys::TURRET, *id, 1));
    r.bays.iter().for_each(|(id, b)| add(sys::WEAPON, *id, volume(b.volume)));
    r.ftl_drives.iter().for_each(|(id, d)| add(sys::FTL_DRIVE, *id, volume(d.volume)));
    // d_VehicleLandingSystemHits and d_VehicleLauncherHits (data/designs/auscreporthelpers.h:18-19).
    r.vehicle_landing_systems.iter().for_each(|id| add(sys::VEHICLE_LANDING, *id, 3));
    r.vehicle_launchers.iter().for_each(|id| add(sys::VEHICLE_LAUNCH, *id, 4));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_side_is_the_longest_axis_from_the_middle() {
        let middle = [0.0, 100.0, 0.0];
        assert_eq!(side_of(&[0.0, 0.0, 0.0], &middle), Side::Back);
        assert_eq!(side_of(&[30.0, 120.0, -10.0], &middle), Side::Right);
        assert_eq!(side_of(&[20.0, 120.0, -20.0], &middle), Side::Bottom);
    }

    #[test]
    fn one_side_is_enough_for_the_bubble() {
        let mut s = Sides { charge: [0.0; 6], down: [0; 6] };
        assert!(!s.any_holds());
        s.charge[Side::Top as usize] = 2.5;
        assert!(s.any_holds() && s.holds(Side::Top) && !s.holds(Side::Front));
        s.down[Side::Top as usize] = 1;
        assert!(!s.any_holds());
    }

    #[test]
    fn a_stun_lasts_six_seconds_at_most_and_then_ten_have_to_go_by() {
        let mut s = Stun::default();
        assert!(s.add(9.0, 1_000) && s.is_on(3_999) && !s.is_on(4_000));
        assert!(s.add(3.0, 2_000) && s.add(3.0, 3_000));
        assert!(s.is_on(6_999) && !s.is_on(7_000));
        assert!(!s.add(1.0, 16_999) && s.add(1.0, 17_000));
    }
}
