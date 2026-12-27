// SPDX-License-Identifier: MIT
//! Tune: other volumes and another quality for the ship while it runs. The game has nothing like it: a ship there has its design for good. So what the new figures are is the game's (`checks`, `works::systems_of` and `figures`),
//! and what becomes of the state is ours:
//!
//! - Place, way, controls, doors, lifts, air, crew, orders, target and turrets aren't touched, nor the switches, shunts, skews, FTL states and bays' settings, which hang on parts and not on volumes.
//! - What the capacitor, the tanks and the shield's sides hold, and what each system has lost, stay the same **share** of the new most. Fuel where there was no volume for any begins full.
//! - Links go by system, not by place: `Works::systems` has no entry for life support, drive, sensors or shields without a volume, and all behind it move up.
//!
//! **Tuned to the same volumes, nothing changes, to the bit,** and neither does it by a way there and back while nothing else happened. `Kept` is for that: it has what each thing was before the first of several tunings, and goes
//! by that for as long as the ship still has what the last one gave. So a slider dragged down to 1 m³ and up again costs no rounding, and a system that was away comes back with its links and its damage.

use super::fight::hit;
use super::fight::hurt::{Harmable, Hurt};
use super::fight::meet::Shape;
use super::fight::party::Hittable;
use super::flight::Hull;
use super::given::Ms;
use super::run::Run;
use super::vessel::Vessel;
use super::works::{figures, systems_of, SysId};
use crate::checks::calc::calculate;
use crate::checks::data::sys;
use crate::checks::report::{build_ship_report, BuildShipReportO, ShipReport};
use crate::checks::volumes::{allocations, Allocation, VolumeKey};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::{Header, Slot};
use crate::format::parts::PartId;
use crate::format::props::{decode_props, with_props, Bay, DesignProps, ScPre, ScTail};
use crate::geometry::volume::hull_volume_parts;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// What something holds of the most it can: `from` as it was before the first of several tunings, `gave` as the last one left it, each the most and what it held.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
struct Level {
    from: [f64; 2],
    gave: [f64; 2],
}

impl Level {
    /// What it has now. Another than the last tuning gave is what the next goes by.
    fn now(&mut self, most: f64, holds: f64) {
        if self.gave != [most, holds] {
            *self = Level { from: [most, holds], gave: [most, holds] };
        }
    }
    /// The same share of another most.
    fn of(&mut self, most: f64) -> f64 {
        let [was, held] = self.from;
        let holds = if most == was {
            held
        } else if was > 0.0 {
            (held / was).min(1.0) * most
        } else {
            0.0
        };
        self.gave = [most, holds];
        holds
    }
    /// The same for a tank. Nothing fills one in flight, so one there was no volume for begins full, as at a start.
    fn of_tank(&mut self, most: f64) -> f64 {
        if self.from[0] > 0.0 {
            return self.of(most);
        }
        self.gave = [most, most];
        most
    }
    fn of_float(&mut self, most: f32) -> f32 {
        let holds = self.of(most.into()) as f32;
        self.gave[1] = holds.into();
        holds
    }
}

/// The same share of damage in a system that has `most` whole. One that is wrecked stays so, and no other gets there by rounding, nor gets whole.
fn scaled(s: &Harmable, most: u32) -> Harmable {
    if most == s.most {
        return *s;
    }
    let by = f64::from(most) / f64::from(s.most.max(1));
    let share = (f64::from(s.hurt) * by).round() as u32;
    let hurt = if s.left() == 0 {
        share.max(most)
    } else if s.hurt == 0 {
        0
    } else {
        share.max(1).min(most.saturating_sub(1))
    };
    // Ten hits of `hurt` each.
    let burned = ((f64::from(s.burned) * by) as u32).min(hurt / 10);
    Harmable { most, hurt, burned, ..*s }
}

/// A system's setting at the power relay.
#[derive(Clone, Copy)]
struct Linked {
    feeds: Option<SysId>,
    overclocked: bool,
}

/// What a ship was before it was tuned, as far as the ship itself can't have it.
#[derive(Default)]
pub struct Kept {
    /// Of every system there ever was.
    links: BTreeMap<SysId, Linked>,
    /// By system, as in `Level`: before, and as the last tuning gave it.
    hurts: BTreeMap<SysId, [Harmable; 2]>,
    capacitor: Level,
    /// `Works::held`.
    held: Level,
    fuel: Level,
    sides: [Level; 6],
    /// The rounds' quality as the last tuning left it, and whether it goes by the ship's: until the user chose another.
    rounds: Option<(u8, bool)>,
    /// What it has taken, while its hit points can't be worked out: a shield's volume with no station for shields.
    away: Option<Hittable>,
}

impl Kept {
    /// The ship was made whole, and so is what is away.
    pub(super) fn mended(&mut self, now: Ms) {
        self.hurts.clear();
        if let Some(away) = &mut self.away {
            away.hurt.mend(now);
        }
        self.sides.iter_mut().for_each(|s| s.from[1] = s.from[0]);
    }

    fn hurt_now(&mut self, h: &Hurt) {
        for s in &h.systems {
            if self.hurts.get(&s.id).is_none_or(|k| k[1] != *s) {
                self.hurts.insert(s.id, [*s, *s]);
            }
        }
    }
    /// What a system has left of `whole`.
    fn left(&self, id: SysId, whole: u32) -> u32 {
        self.hurts.get(&id).map_or(whole, |k| scaled(&k[0], whole).left())
    }

    fn links_now(&mut self, ship: &super::ship::Ship) {
        let systems = &ship.works.systems;
        let there: BTreeSet<SysId> = systems.iter().map(|s| s.id).collect();
        for s in systems {
            let feeds = s.feeds.and_then(|k| systems.get(k)).map(|to| to.id);
            let to = self.links.entry(s.id).or_insert(Linked { feeds, overclocked: s.overclocked });
            to.overclocked = s.overclocked;
            // One that feeds nobody because the last tuning took the other away still waits for it.
            if feeds.is_some() || to.feeds.is_none_or(|t| there.contains(&t)) {
                to.feeds = feeds;
            }
        }
    }
}

impl Vessel {
    /// The figures of another report of the same parts under the state there is. Whoever calls tells the bodies when the pull has changed (`Run::tune`).
    fn tune(&mut self, r: Arc<ShipReport>) -> Result<(), SohError> {
        let whole = Hurt::whole(&r)?.ok();
        let quality = r.quality.clamp(1.0, 255.0) as u8;
        let designed = self.report.quality.clamp(1.0, 255.0) as u8;
        let kept = &mut self.kept;

        // What it has now.
        kept.links_now(&self.ship);
        let (works, power) = (&self.ship.works, &self.ship.power);
        let most: f64 = works.of.capacitor_max.into();
        kept.capacitor.now(most, power.capacitor.into());
        if let Some(held) = works.held {
            kept.held.now(most, held.into());
        }
        kept.fuel.now(works.of.fuel_max.into(), works.fuel);
        let units = works.shield_units();
        kept.sides.iter_mut().zip(works.shield_charge).for_each(|(s, charge)| s.now(units, charge));

        // The damage first, as the systems go by it.
        let old = self.can.take().or_else(|| kept.away.take());
        if let Some(c) = &old {
            kept.hurt_now(&c.hurt);
        }
        let mut changed = false;
        self.can = match (whole, old) {
            (Some(fresh), Some(c)) => {
                let mut hurt = Hurt { of: fresh.of, systems: fresh.systems, ..c.hurt.clone() };
                for s in &mut hurt.systems {
                    if let Some([from, gave]) = kept.hurts.get_mut(&s.id) {
                        *gave = scaled(from, s.most);
                        *s = *gave;
                    }
                }
                changed = hurt.systems != c.hurt.systems || hurt.structure() != c.hurt.structure();
                Some(Hittable { shape: Shape::of(&r, &hurt), hurt, harmed_at: c.harmed_at })
            }
            (Some(fresh), None) => {
                let shape = Shape::of(&r, &fresh);
                Some(Hittable::new(fresh, shape))
            }
            // As for a ship that begins like this: nothing hurts it.
            (None, old) => {
                kept.away = old;
                None
            }
        };

        // The systems, each with the settings it had.
        let mut systems = systems_of(&r);
        let ids: Vec<SysId> = systems.iter().map(|s| s.id).collect();
        for s in &mut systems {
            s.health = kept.left(s.id, s.hits);
            if let Some(k) = kept.links.get(&s.id) {
                s.feeds = k.feeds.and_then(|to| ids.iter().position(|id| *id == to));
                s.overclocked = k.overclocked;
            }
        }
        let ship = &mut self.ship;
        let mut of = figures(&r);
        // Those `Vessel::cold` puts there, which go by the parts.
        (of.lowest, of.hindmost) = (ship.works.of.lowest, ship.works.of.hindmost);
        of.plant_hits = kept.left(SysId { system: sys::POWER_PLANT, which: PartId(0) }, of.plant_hits);
        ship.works.of = of;
        ship.works.systems = systems;
        ship.works.fuel_quality = quality;
        ship.power_anew();

        // What they hold.
        let of = &ship.works.of;
        ship.power.capacitor = kept.capacitor.of_float(of.capacitor_max);
        if let Some(held) = &mut ship.works.held {
            *held = kept.held.of_float(of.capacitor_max);
        }
        ship.works.fuel = kept.fuel.of_tank(of.fuel_max.into());
        let units = ship.works.shield_units();
        for (charge, k) in ship.works.shield_charge.iter_mut().zip(&mut kept.sides) {
            *charge = k.of(units);
        }

        // The rounds in the hold are of the ship's quality until the user says otherwise.
        let loads = &mut self.guns.loads;
        let (gave, goes_along) = kept.rounds.unwrap_or((designed, true));
        let goes_along = if loads.quality == gave { goes_along } else { loads.quality == designed };
        if goes_along {
            loads.quality = quality;
        }
        kept.rounds = Some((loads.quality, goes_along));

        ship.mass = calculate(&r).mass_kg;
        self.shape = Hull::of(&r, self.shape.extents);
        if let Some(known) = &mut self.known {
            (known.quality, known.mass_kg) = (quality, ship.mass);
        }
        self.report = r;
        // The alert, and what is wrecked.
        if let Some(can) = self.can.as_ref().filter(|_| changed) {
            hit::carry(ship, &can.hurt)?;
        }
        Ok(())
    }
}

impl Run {
    /// Other volumes for the user's ship, all of them, and another quality, as it flies: how the state is carried over is at the top of this file. The enemy's instruments and gunners have the new ship at once.
    ///
    /// Refused in words for the user, with nothing changed, where the bays and FTL drives aren't those the ship has.
    pub fn tune(&mut self, volumes: &[Allocation], quality: Option<u8>) -> Result<(), SohError> {
        let report = report_of(&self.own.copy.design, volumes, quality)?;
        let Run { own, you, now, .. } = self;
        let pulled = own.ship.gravity(&own.outside);
        let was = own.ship.works.systems.iter().map(|s| s.id).collect::<Vec<_>>();
        own.tune(report)?;
        if own.ship.gravity(&own.outside) != pulled {
            own.pull_changed(Some(&mut you.body), *now);
        }
        let is = own.ship.works.systems.iter().map(|s| s.id).collect::<Vec<_>>();
        if is != was {
            self.panels.systems_moved(&was, &is);
        }
        self.look();
        Ok(())
    }
}

/// The report of the running copy with other volumes. **Its hull isn't measured again:** the parts are the same, so the answer kept on the copy goes along.
fn report_of(copy: &Arc<Design>, volumes: &[Allocation], quality: Option<u8>) -> Result<Arc<ShipReport>, SohError> {
    let unread = || SohError::new("The ship's properties can't be read.");
    let Some(DesignProps::Spacecraft(pre, tail)) = decode_props(&copy.head)? else { return Err(unread()) };
    let keys = |a: &[Allocation]| a.iter().map(|a| a.key.text()).collect::<BTreeSet<_>>();
    if keys(&allocations(copy)?) != keys(volumes) {
        // Draft for the owner's text pass.
        return Err(SohError::new("The ship's bays or FTL drives have changed. Start Preview again to fly with them."));
    }
    let d = with_props(copy, &DesignProps::Spacecraft(pre, with_volumes(tail, volumes)?))?;
    // A new design keeps no answers yet, so this one always goes in.
    let _ = d.memo.get_or_init(Box::default).hull_volume.set(hull_volume_parts(copy)?);
    build_ship_report(&d, &BuildShipReportO { quality: quality.map(f64::from) })?.ok_or_else(unread)
}

fn with_volumes(mut t: ScTail, volumes: &[Allocation]) -> Result<ScTail, SohError> {
    (t.bays, t.ftl) = (vec![], vec![]);
    for a in volumes {
        let m3 = a.m3 as u32;
        let since_version = |stored: &mut Option<u32>| match stored {
            Some(v) => {
                *v = m3;
                Ok(())
            }
            None if m3 == 0 => Ok(()),
            None => Err(SohError::arg(format!("this design's version stores no {} volume", a.key.text()))),
        };
        match a.key {
            VolumeKey::Armor => since_version(&mut t.armor)?,
            VolumeKey::Framework => since_version(&mut t.skeleton)?,
            VolumeKey::Capacitor => t.capacitor = m3,
            VolumeKey::Cryo => t.cryo_berths = m3,
            VolumeKey::Fuel => t.fuel = m3,
            VolumeKey::Hold => t.hold = m3,
            VolumeKey::LifeSupport => t.life_support = m3,
            VolumeKey::ManeuverDrive => t.maneuver_drive = m3,
            VolumeKey::PowerPlant => t.power_plant = m3,
            VolumeKey::Sensors => t.sensors = m3,
            VolumeKey::Shields => t.shields = m3,
            VolumeKey::Bay(id) => t.bays.push(Bay { part_id: id.0, m3 }),
            VolumeKey::Ftl(id) => t.ftl.push(Bay { part_id: id.0, m3 }),
        }
    }
    Ok(t)
}

/// Whether `Run::tune` makes a run of `was` into one of `now`: they have the very same parts, pictures, modules, type, streamlining and orientation. Volumes may differ, and what no ship flies by: names, description, thumbnail, the stored hull volume, the checklist, and
/// the minimum quality, as the quality flown at is given apart from it.
pub fn tunes(was: &Arc<Design>, now: &Arc<Design>) -> Result<bool, SohError> {
    let parts = was.parts.same(&now.parts) || (was.parts.len() == now.parts.len() && was.parts.iter().zip(now.parts.iter()).all(|(a, b)| a.rev == b.rev));
    if !parts || was.head.type_version != now.head.type_version || !same_pictures(&was.head.header, &now.head.header) {
        return Ok(false);
    }
    let (Some(DesignProps::Spacecraft(pre, tail)), Some(DesignProps::Spacecraft(new_pre, new_tail))) = (decode_props(&was.head)?, decode_props(&now.head)?) else { return Ok(false) };
    let flown = |pre: ScPre, t: ScTail| (pre.version, pre.landing_orient, pre.modules, t.station_orient, t.streamline, t.structure);
    Ok(flown(pre, tail) == flown(new_pre, new_tail))
}

fn same_pictures(a: &Header, b: &Header) -> bool {
    let image = |s: &Slot| s.image.as_ref().map(|i| (i.marker, i.png.rev));
    a.slots.iter().zip(&b.slots).all(|(s, t)| s.tex_lib_id == t.tex_lib_id && s.name == t.name && image(s) == image(t))
}

// Never run yet (wave 5's testing phase has them). The rule and each trap; what the figures are is held by the cases of `checks` and `works`.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::new_part::{new_part, PartGeometry};
    use crate::build::rooms::{add_room, RoomOptions, RoomSpec};
    use crate::format::build::box_faces;
    use crate::format::design::DesignType;
    use crate::format::new_design::new_design;
    use crate::given::TypeOrName;
    use crate::model::commands::add_part;
    use crate::preview::camera::{View, Views};
    use crate::preview::character::Character;
    use crate::preview::fight::enemy::Behaves;
    use crate::preview::fight::foe::Place;
    use crate::preview::fight::Other;
    use crate::preview::outside::Setting;
    use crate::preview::run::{Choices, Entry};
    use crate::preview::wish::{KeySet, Wish};

    const LIFE: SysId = SysId { system: sys::LIFE_SUPPORT, which: PartId(0) };
    const DRIVE: SysId = SysId { system: sys::MANEUVER_DRIVE, which: PartId(0) };
    const HULL: SysId = SysId { system: sys::HULL, which: PartId(0) };

    /// A hull with one room, of quality 100, with a volume for all that needs no station.
    fn design() -> Arc<Design> {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let hull = new_part(&d, &TypeOrName::Name("Hull".into()), &PartGeometry::Faces { faces: box_faces(&[-42.0, -92.0, -12.0], &[62.0, 108.0, 34.0]) }, None, &Default::default()).unwrap();
        let d = add_part(&d, &hull).unwrap().0;
        let bridge = RoomOptions { name: Some("Bridge".into()), ..RoomOptions::default() };
        let d = add_room(&d, Ok(&RoomSpec::Box { min: [0.0; 3], max: [20.0, 16.0, 12.0] }), &bridge).unwrap().design;
        let Some(DesignProps::Spacecraft(pre, tail)) = decode_props(&d.head).unwrap() else { panic!("no ship") };
        let tail = ScTail { min_quality: 100, armor: Some(300), skeleton: Some(500), capacitor: 400, fuel: 500, hold: 300, life_support: 200, maneuver_drive: 600, power_plant: 300, ..tail };
        with_props(&d, &DesignProps::Spacecraft(pre, tail)).unwrap()
    }
    fn started(d: &Arc<Design>, quality: Option<u8>) -> Run {
        let choices = Choices { setting: Setting::Space, power_on: false, view: View::First, views: Views::default(), body: Character::DEFAULT_HUMAN, keys: KeySet::Classic, starlight: None };
        Run::enter_at(d, &Default::default(), quality, choices, &Entry { eye: [6.0, 8.0, 6.0], toward: [1.0, 0.0, 0.0], looked_at: None, aboard: false }).unwrap().0
    }
    /// The volumes of `d`, some of them others.
    fn with(d: &Arc<Design>, others: &[(VolumeKey, f64)]) -> Vec<Allocation> {
        let other = |a: Allocation| others.iter().find(|o| o.0 == a.key).map_or(a.clone(), |o| Allocation { m3: o.1, ..a });
        allocations(d).unwrap().into_iter().map(other).collect()
    }
    fn harm(run: &mut Run, id: SysId, share: f64) {
        let can = run.own.can.as_mut().unwrap();
        let s = can.hurt.systems.iter_mut().find(|s| s.id == id).unwrap();
        s.hurt = (f64::from(s.most) * share).round() as u32;
        s.burned = s.hurt / 20;
        hit::carry(&mut run.own.ship, &can.hurt).unwrap();
    }
    fn place(run: &Run, id: SysId) -> Option<usize> {
        run.own.ship.works.systems.iter().position(|s| s.id == id)
    }
    /// All that tuning may touch.
    fn seen(run: &Run) -> String {
        let v = &run.own;
        let hurt = v.can.as_ref().map(|c| (c.hurt.systems.clone(), c.hurt.structure(), c.hurt.of.armor_level, c.shape));
        format!("{:?} {:?} {hurt:?} {:?} {:?}", v.ship, v.hull(), v.guns.loads, v.known)
    }
    /// One in the middle of things: half charged, linked, overclocked, damaged.
    fn busy() -> (Arc<Design>, Run) {
        let d = design();
        let mut run = started(&d, None);
        let ship = &mut run.own.ship;
        ship.ready();
        ship.power.capacitor *= 0.37;
        ship.works.fuel *= 0.61;
        ship.set_shunt(3, true);
        ship.skew_plant(5, 90);
        let (life, drive) = (place(&run, LIFE).unwrap(), place(&run, DRIVE).unwrap());
        run.own.ship.disconnect(drive);
        run.own.ship.connect(drive, life);
        run.own.ship.overclock(life, true);
        harm(&mut run, HULL, 0.3);
        harm(&mut run, DRIVE, 0.23);
        (0..250).for_each(|_| run.tick(&Wish::default()).unwrap());
        (d, run)
    }

    #[test]
    fn tuned_to_the_same_volumes_nothing_changes_nor_by_a_way_there_and_back() {
        let (d, mut run) = busy();
        let before = seen(&run);
        run.tune(&with(&d, &[]), None).unwrap();
        assert_eq!(seen(&run), before);
        let ways: [(&[(VolumeKey, f64)], u8); 4] = [
            (&[(VolumeKey::Capacitor, 7.0), (VolumeKey::ManeuverDrive, 1.0)], 100),
            (&[(VolumeKey::Fuel, 1_333.0), (VolumeKey::LifeSupport, 0.0), (VolumeKey::Armor, 0.0)], 255),
            (&[(VolumeKey::Capacitor, 0.0), (VolumeKey::Fuel, 0.0), (VolumeKey::ManeuverDrive, 0.0), (VolumeKey::LifeSupport, 0.0)], 1),
            (&[(VolumeKey::Hold, 900.0), (VolumeKey::Framework, 0.0), (VolumeKey::PowerPlant, 0.0)], 100),
        ];
        for (others, quality) in ways {
            run.tune(&with(&d, others), Some(quality)).unwrap();
            assert_ne!(seen(&run), before);
        }
        run.tune(&with(&d, &[]), Some(100)).unwrap();
        assert_eq!(seen(&run), before);
    }

    #[test]
    fn a_whole_ship_tuned_is_the_ship_a_new_start_gives() {
        let d = design();
        let others = with(&d, &[(VolumeKey::ManeuverDrive, 1_500.0), (VolumeKey::Capacitor, 90.0), (VolumeKey::Armor, 2_000.0), (VolumeKey::LifeSupport, 0.0)]);
        let mut run = started(&d, None);
        run.tune(&others, Some(200)).unwrap();
        let Some(DesignProps::Spacecraft(pre, tail)) = decode_props(&d.head).unwrap() else { panic!("no ship") };
        let new = with_props(&d, &DesignProps::Spacecraft(pre, with_volumes(tail, &others).unwrap())).unwrap();
        assert_eq!(seen(&run), seen(&started(&new, Some(200))));
    }

    #[test]
    fn links_go_by_system_through_a_volume_of_nothing() {
        let (d, mut run) = busy();
        let feeds = |run: &Run, id| run.own.ship.works.system_of(id).unwrap().feeds;
        run.tune(&with(&d, &[(VolumeKey::LifeSupport, 0.0)]), None).unwrap();
        // The drive has moved up, and whom it fed isn't there: not itself in place of it.
        assert_eq!((place(&run, LIFE), place(&run, DRIVE), feeds(&run, DRIVE)), (None, Some(0), None));
        assert!(!run.own.ship.power.life_support && run.own.ship.gravity(&run.own.outside) == 0.0);
        // Said for its volume, not for a module it has.
        let said = run.step(&[Wish::default()]).unwrap().said;
        assert!(said.contains(&crate::preview::prompts::Said::LifeSupportEmpty), "{said:?}");
        run.tune(&with(&d, &[(VolumeKey::LifeSupport, 80.0)]), None).unwrap();
        assert_eq!((feeds(&run, DRIVE), feeds(&run, LIFE)), (place(&run, LIFE), place(&run, LIFE)));
        assert!(run.own.ship.works.system_of(LIFE).unwrap().overclocked && run.own.ship.power.life_support);
        // One the user links anew meanwhile stays as they have it.
        run.tune(&with(&d, &[(VolumeKey::LifeSupport, 0.0)]), None).unwrap();
        run.own.ship.connect(0, 0);
        run.tune(&with(&d, &[]), None).unwrap();
        assert_eq!(feeds(&run, DRIVE), place(&run, DRIVE));
    }

    #[test]
    fn a_wrecked_system_stays_wrecked_and_no_other_gets_there() {
        let (d, mut run) = busy();
        harm(&mut run, LIFE, 1.4);
        for (drive, life) in [(3_000.0, 900.0), (1.0, 1.0), (0.0, 0.0), (600.0, 200.0)] {
            run.tune(&with(&d, &[(VolumeKey::ManeuverDrive, drive), (VolumeKey::LifeSupport, life)]), None).unwrap();
            let w = &run.own.ship.works;
            if life > 0.0 {
                assert!(w.system_of(LIFE).unwrap().health == 0 && !w.is_operational(LIFE), "{life}");
                assert!(w.system_of(DRIVE).unwrap().health > 0 && w.is_operational(DRIVE), "{drive}");
            }
        }
        // Mended while it is away, it comes back whole.
        run.tune(&with(&d, &[(VolumeKey::LifeSupport, 0.0)]), None).unwrap();
        run.own.mend(run.now).unwrap();
        run.tune(&with(&d, &[]), None).unwrap();
        let s = run.own.ship.works.system_of(LIFE).unwrap();
        assert!(s.health == s.hits && run.own.ship.works.is_operational(LIFE));
    }

    #[test]
    fn damage_keeps_its_share() {
        let s = |most, hurt, burned| Harmable { id: DRIVE, most, hurt, burned };
        assert_eq!(scaled(&s(1_000, 250, 10), 400), s(400, 100, 4));
        assert_eq!([scaled(&s(1_000, 1, 0), 10), scaled(&s(1_000, 999, 90), 10), scaled(&s(1_000, 500, 0), 1)], [s(10, 1, 0), s(10, 9, 0), s(1, 0, 0)]);
        assert_eq!(scaled(&s(100, 150, 0), 10), s(10, 15, 0));
    }

    #[test]
    fn a_level_keeps_its_share_and_goes_by_what_was_used_since() {
        let mut l = Level::default();
        l.now(300.0, 100.0);
        assert_eq!([l.of(0.0), l.of(900.0)], [0.0, 300.0]);
        l.now(900.0, 300.0);
        assert_eq!(l.of(300.0), 100.0);
        l.now(300.0, 60.0);
        assert_eq!([l.of(600.0), l.of(300.0)], [120.0, 60.0]);
        // Fuel where there was no volume for any: full, whatever the slider passes on its way, and what was used since is gone.
        let mut t = Level::default();
        t.now(0.0, 0.0);
        assert_eq!([t.of_tank(100.0), t.of_tank(0.0), t.of_tank(300.0)], [100.0, 0.0, 300.0]);
        t.now(300.0, 150.0);
        assert_eq!(t.of_tank(100.0), 50.0);
        // A full one is full.
        l.now(300.0, 300.0);
        assert_eq!(l.of(77.7), 77.7);
    }

    #[test]
    fn what_power_on_put_aside_goes_along() {
        let d = design();
        let mut run = started(&d, None);
        let most = run.own.ship.works.of.capacitor_max;
        run.own.ship.ready();
        run.own.ship.power.capacitor = most / 4.0;
        run.own.ship.power.assumed = true;
        (0..120).for_each(|_| run.tick(&Wish::default()).unwrap());
        assert_eq!(run.own.ship.works.held, Some(most / 4.0));
        run.tune(&with(&d, &[(VolumeKey::Capacitor, 1_000.0)]), None).unwrap();
        let new = run.own.ship.works.of.capacitor_max;
        assert!(new > most && run.own.ship.power.capacitor == new && run.own.ship.works.held == Some(new / 4.0));
    }

    #[test]
    fn an_enemy_sees_the_ship_as_it_is_now() {
        let d = design();
        let mut run = started(&d, None);
        run.pick_target(&d, "Other".into(), None, &Place { range_m: 1_000.0, bearing: 0.0 }, Behaves::FiresBack).unwrap().unwrap();
        let seen = |run: &Run| {
            let Some(Other::Crewed(e)) = &run.other else { panic!("no enemy") };
            e.vessel.sees.target.clone().unwrap()
        };
        let before = seen(&run);
        run.tune(&with(&d, &[(VolumeKey::Armor, 3_000.0)]), Some(200)).unwrap();
        let after = seen(&run);
        assert!(after.quality == 200 && after.mass_kg > before.mass_kg && after.hits_max > before.hits_max);
        assert_eq!((after.mass_kg, after.hits_max), (run.own.ship.mass, run.own.can.as_ref().unwrap().hurt.structure()));
    }

    #[test]
    fn the_rounds_go_along_until_the_user_chooses_their_quality() {
        let d = design();
        let mut run = started(&d, None);
        run.tune(&with(&d, &[]), Some(150)).unwrap();
        assert_eq!(run.own.guns.loads.quality, 150);
        run.own.guns.loads.quality = 200;
        for quality in [200, 100] {
            run.tune(&with(&d, &[]), Some(quality)).unwrap();
            assert_eq!(run.own.guns.loads.quality, 200);
        }
    }

    #[test]
    fn anything_but_volumes_needs_a_new_start() {
        let d = design();
        let mut run = started(&d, None);
        let before = seen(&run);
        let mut one_more = with(&d, &[]);
        one_more.push(Allocation { key: VolumeKey::Bay(PartId(77)), m3: 5.0 });
        assert!(run.tune(&one_more, None).is_err() && seen(&run) == before);

        let changed = |f: &dyn Fn(&mut ScPre, &mut ScTail)| {
            let Some(DesignProps::Spacecraft(mut pre, mut tail)) = decode_props(&d.head).unwrap() else { panic!("no ship") };
            f(&mut pre, &mut tail);
            with_props(&d, &DesignProps::Spacecraft(pre, tail)).unwrap()
        };
        assert!(tunes(&d, &changed(&|p, t| (p.hull_volume, t.fuel, t.min_quality) = (9, 1, 50))).unwrap());
        assert!(!tunes(&d, &changed(&|p, _| p.modules.power_plant += 1)).unwrap());
        assert!(!tunes(&d, &changed(&|_, t| t.streamline += 1)).unwrap());
        let more = add_room(&d, Ok(&RoomSpec::Box { min: [0.0, 20.0, 0.0], max: [20.0, 36.0, 12.0] }), &RoomOptions { name: Some("Hold".into()), ..RoomOptions::default() }).unwrap().design;
        assert!(!tunes(&d, &more).unwrap());
    }
}
