// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Fire control: the scope, a bay and its power (OpenShoresMain@063e763 src/lib/atom/parts/dpstationweapon.cpp: painting :445-1015, controls :1093-1810, marks :2035-2462). What a bay is and what its trigger does is in fight/bays.rs.
//! The goods and yields of harvester bays are left out (:811-900).

use super::hits::{area, in_screen, Area, Hit};
use super::marks::{From, Mark, What};
use super::scope::{self, put_stances, put_switch, surroundings, OnTarget, Scan, Scope, View, Words, DARK, SCREEN_AT, SCREEN_PX};
use super::{Desk, Panel};
use crate::build::kit::grouped;
use crate::checks::data::{cid, quality_boost_f, sys};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::preview::fight::arms::{sort_of, Sort};
use crate::preview::fight::bays::{self, harvests, range_ft, salvo, share, system_of, FULL_POWER};
use crate::preview::fight::told::{By, Why};
use crate::preview::fight;
use crate::preview::ship::Ship;
use crate::preview::turning::place_into;
use crate::preview::works::System;
use crate::render::pane::{solid, Lies, Pane, Screen, Type};
use crate::vec3::distance;

/// Its controls, by the game's names (CI_...).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    ShipsToggle,
    StationsToggle,
    CitiesToggle,
    PlanetsToggle,
    StarsToggle,
    EmpireToggle,
    EnemyToggle,
    FriendToggle,
    NeutralToggle,
    RotateUp,
    RotateDown,
    RotateLeft,
    RotateRight,
    ZoomOut,
    ZoomIn,
    ZoomNormal,
    RotateTopView,
    RotateToTarget,
    PreviousBay,
    NextBay,
    Fire,
    /// CI_PowerSetting0 to 40.
    Power(u8),
    /// By keys alone.
    PowerDecrease,
    PowerIncrease,
    DisplayScreen,
}

/// OpenShoresMain@063e763 src/lib/atom/parts/dpstationweapon.cpp:1934-2007.
const AREAS: &[Area<Press>] = &[
    area(Press::ShipsToggle, [4, 107, 16, 16]),
    area(Press::StationsToggle, [4, 90, 16, 16]),
    area(Press::CitiesToggle, [4, 73, 16, 16]),
    area(Press::PlanetsToggle, [4, 56, 16, 16]),
    area(Press::StarsToggle, [4, 39, 16, 16]),
    area(Press::EmpireToggle, [75, 120, 8, 4]),
    area(Press::EnemyToggle, [47, 109, 8, 4]),
    area(Press::FriendToggle, [65, 117, 8, 4]),
    area(Press::NeutralToggle, [56, 113, 8, 4]),
    area(Press::RotateUp, [238, 20, 3, 3]).repeats(),
    area(Press::RotateDown, [238, 8, 3, 3]).repeats(),
    area(Press::RotateLeft, [232, 14, 3, 3]).repeats(),
    area(Press::RotateRight, [244, 14, 3, 3]).repeats(),
    area(Press::ZoomOut, [211, 8, 3, 3]),
    area(Press::ZoomIn, [223, 8, 3, 3]),
    area(Press::ZoomNormal, [217, 8, 3, 3]),
    area(Press::RotateTopView, [238, 14, 3, 3]),
    area(Press::RotateToTarget, [245, 28, 7, 7]),
    area(Press::PreviousBay, [4, 4, 9, 9]),
    area(Press::NextBay, [4, 14, 9, 9]),
    area(Press::Fire, [239, 92, 14, 14]),
    area(Press::Power(0), [210, 106, 2, 14]),
    area(Press::Power(1), [212, 106, 1, 14]),
    area(Press::Power(2), [213, 106, 1, 14]),
    area(Press::Power(3), [214, 106, 1, 14]),
    area(Press::Power(4), [215, 106, 1, 14]),
    area(Press::Power(5), [216, 106, 1, 14]),
    area(Press::Power(6), [217, 106, 1, 14]),
    area(Press::Power(7), [218, 106, 1, 14]),
    area(Press::Power(8), [219, 106, 1, 14]),
    area(Press::Power(9), [220, 106, 1, 14]),
    area(Press::Power(10), [221, 106, 1, 14]),
    area(Press::Power(11), [222, 106, 1, 14]),
    area(Press::Power(12), [223, 106, 1, 14]),
    area(Press::Power(13), [224, 106, 1, 14]),
    area(Press::Power(14), [225, 106, 1, 14]),
    area(Press::Power(15), [226, 106, 1, 14]),
    area(Press::Power(16), [227, 106, 1, 14]),
    area(Press::Power(17), [228, 106, 1, 14]),
    area(Press::Power(18), [229, 106, 1, 14]),
    area(Press::Power(19), [230, 106, 1, 14]),
    area(Press::Power(20), [231, 106, 1, 14]),
    area(Press::Power(21), [232, 106, 1, 14]),
    area(Press::Power(22), [233, 106, 1, 14]),
    area(Press::Power(23), [234, 106, 1, 14]),
    area(Press::Power(24), [235, 106, 1, 14]),
    area(Press::Power(25), [236, 106, 1, 14]),
    area(Press::Power(26), [237, 106, 1, 14]),
    area(Press::Power(27), [238, 106, 1, 14]),
    area(Press::Power(28), [239, 106, 1, 14]),
    area(Press::Power(29), [240, 106, 1, 14]),
    area(Press::Power(30), [241, 106, 1, 14]),
    area(Press::Power(31), [242, 106, 1, 14]),
    area(Press::Power(32), [243, 106, 1, 14]),
    area(Press::Power(33), [244, 106, 1, 14]),
    area(Press::Power(34), [245, 106, 1, 14]),
    area(Press::Power(35), [246, 106, 1, 14]),
    area(Press::Power(36), [247, 106, 1, 14]),
    area(Press::Power(37), [248, 106, 1, 14]),
    area(Press::Power(38), [249, 106, 1, 14]),
    area(Press::Power(39), [250, 106, 1, 14]),
    area(Press::Power(40), [251, 106, 2, 14]),
    area(Press::DisplayScreen, [24, 5, 227, 119]).wants_place(),
];

/// What a tractor beam and a harvester fire with, whatever is set: all their units.
const ALL_UNITS: u32 = 41;

/// The panel of one station.
#[derive(Clone, PartialEq, Debug)]
pub struct FireControl {
    pub scope: Scope,
    /// m_WhichWeapon: the bay it works. The station's own at first, which needn't be one.
    pub bay: PartId,
}

impl FireControl {
    fn weapon<'a>(&self, d: &'a Desk<'_>) -> Option<&'a System> {
        system_of(d.ship, self.bay)
    }

    fn scan(d: &Desk<'_>) -> Scan {
        let range_ft = d.ship.works.sensor_range();
        Scan { range_ft, blips: scope::target(d, range_ft).into_iter().collect() }
    }

    /// The bay's target is chosen on its scope for as long as it is seen (TickT, :2123-2132).
    fn follow(&mut self, d: &Desk<'_>, scan: &Scan) {
        self.scope.chosen = scan.blips.first().filter(|_| d.ship.is_aimed(self.bay)).cloned();
    }

    /// The next bay by part id or the one before, round and round (WeaponBayNextId, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:12023-12047; the game's own order is that of a hash).
    fn step(&mut self, d: &Desk<'_>, on: bool) {
        let mut bays: Vec<PartId> = d.ship.works.systems.iter().filter(|s| s.id.system == sys::WEAPON).map(|s| s.id.which).collect();
        bays.sort();
        let Some(last) = bays.len().checked_sub(1) else { return };
        let at = bays.iter().position(|b| *b == self.bay);
        self.bay = bays[match (at, on) {
            (Some(i), true) if i < last => i + 1,
            (_, true) => 0,
            (Some(i), false) if i > 0 => i - 1,
            (_, false) => last,
        }];
    }

    /// How many the bay fires now at its setting: no more beams than the capacitor has units. None while nothing is loaded.
    fn salvo(&self, d: &Desk<'_>) -> Option<u32> {
        d.gunnery.guns.loads.rounds.get(&self.bay)?;
        let beams = self.weapon(d)?.module == cid::ENERGY_WEAPON_BAY_MODULE;
        Some(salvo(d.ship, self.bay)?.min(if beams { d.ship.power.capacitor as u32 } else { u32::MAX }))
    }

    /// A launcher has rockets in it, and not missiles.
    fn has_rockets(&self, d: &Desk<'_>) -> bool {
        d.gunnery.guns.loads.rounds.get(&self.bay).and_then(|c| sort_of(*c)).is_some_and(Sort::is_rocket)
    }

    /// What reaches the target, beside its blip (:586-757).
    fn on_target(&self, d: &Desk<'_>) -> Option<OnTarget> {
        let (bay, target) = (self.weapon(d)?, self.scope.chosen.as_ref()?);
        let near = distance(&place_into(&surroundings(d.ship), &target.at), &d.at) < range_ft(d.ship, self.bay);
        if bay.module == cid::TRACTOR_BEAM_BAY_MODULE {
            return Some(OnTarget::Tractor { in_range: near });
        }
        let n = self.salvo(d).filter(|_| near)?;
        Some(match bay.module {
            cid::ENERGY_WEAPON_BAY_MODULE => OnTarget::Beams(n),
            cid::BALLISTIC_WEAPON_BAY_MODULE => OnTarget::Rounds(n),
            cid::WEAPON_DEPLOYMENT_BAY_MODULE => OnTarget::Bombs(n),
            _ if self.has_rockets(d) => OnTarget::Rockets(n),
            _ => OnTarget::Missiles(n),
        })
    }

    /// The words beside the ring: how far, and what gets there (:2166-2375).
    fn words(&self, d: &Desk<'_>, bay: Option<&System>, far_ft: f64) -> String {
        let meters = |ft: f64| grouped((ft / FEET_PER_METER).round() as usize);
        let far = meters(far_ft);
        let Some(bay) = bay else { return format!("{far}m") };
        let range = range_ft(d.ship, self.bay);
        let near = far_ft < range;
        let too_far = || format!("{far}m\nToo Far\nRange {}m", meters(range));
        match bay.module {
            // The acceleration it would give the target is on a line of its own there; that wants the target's mass.
            cid::TRACTOR_BEAM_BAY_MODULE if near => format!("{far}m In Range"),
            cid::TRACTOR_BEAM_BAY_MODULE => format!("{far}m Too Far\nRange {}m", meters(range)),
            m if harvests(m) && near => {
                // Ten units of energy bring one of goods, and each unit of the bay gives ten; less and less with the distance.
                let power = (f64::from(bay.takes.max(1)) * 10.0 * quality_boost_f(bay.quality.into())) as f32;
                let drop = (1.0 - far_ft / range) as f32;
                format!("{far}m {}u", grouped(((power * drop).round() / 10.0) as usize))
            }
            m if harvests(m) => too_far(),
            m => match (self.salvo(d), near) {
                (None, _) => format!("{far}m"),
                (Some(_), false) => too_far(),
                (Some(n), true) => {
                    let what = match m {
                        cid::ENERGY_WEAPON_BAY_MODULE => "beams",
                        cid::BALLISTIC_WEAPON_BAY_MODULE => "rounds",
                        cid::WEAPON_DEPLOYMENT_BAY_MODULE => "bombs",
                        _ if self.has_rockets(d) => "rockets",
                        _ => "missiles",
                    };
                    format!("{far}m {} {what}", grouped(n as usize))
                }
            },
        }
    }

    /// RenderTarget (:2147-2462): a ring round the bay's target, how far it is, and what gets there. Behind the viewer it is another picture, smaller, with orange words nearer to it:
    /// a set of marks for each side, of which one shows.
    fn aims(&self, d: &Desk<'_>) -> Vec<Mark> {
        // The picture, the whole side of its square and, from its middle, where the words begin, in half view heights, and their color: before the viewer and behind.
        const RINGS: [(&str, f32, f32, [f32; 4]); 2] = [("txTargetLockOn.png", 0.1, 0.06, [0.2, 1.0, 1.0, 1.0]), ("txTargetLockOnBehind.png", 0.08, 0.05, [1.0, 0.5, 0.2, 1.0])];
        // The player's own font, some ten points: this is that on a view 1,080 pixels high, digits and line.
        const DIGITS: f32 = 0.018;
        const LINE: f32 = 0.028;
        let Some(target) = scope::target(d, d.ship.works.sensor_range()).filter(|_| d.ship.is_aimed(self.bay)) else { return vec![] };
        let at = place_into(&surroundings(d.ship), &target.at);
        let from = From::Place { at, edge: 0.98 };
        let words = self.words(d, self.weapon(d), distance(&at, &d.at));
        // All the lines together are centered on the ring.
        let first = (words.lines().count() as f32 - 1.0) / 2.0 * LINE - DIGITS / 2.0;
        let mut out = vec![];
        for ((picture, side, words_at, color), [ahead, behind]) in RINGS.into_iter().zip([[1.0, 0.0], [0.0, 1.0]]) {
            let r = side / 2.0;
            let mark = |what, color, glows| Mark { from, what, color, glows, ahead, behind };
            out.push(mark(What::Piece { picture, corners: [[-r, -r], [r, -r], [r, r], [-r, r]], uv: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]] }, [1.0; 4], true));
            for (i, line) in words.lines().enumerate() {
                out.push(mark(What::Text { words: line.to_owned(), at: [words_at, first - i as f32 * LINE], high: DIGITS }, color, false));
            }
        }
        out
    }

    /// The capacitor's gauge: its level above, in the color of its trend, and what one shot takes below (:905-965).
    fn gauge(&self, d: &Desk<'_>) -> Pane {
        const WIDE: u32 = 64;
        let works = &d.ship.works;
        let mut p = Pane::new(WIDE as i32, 5, [0; 3]);
        let bar = |y: i32, w: u32, h: i32| crate::render::pane::Rect::new(0, y, w.min(WIDE) as i32, h);
        let max = works.of.capacitor_max as u32;
        let takes = self.weapon(d).and_then(|bay| match bay.module {
            cid::ENERGY_WEAPON_BAY_MODULE => salvo(d.ship, self.bay),
            m if harvests(m) || m == cid::TRACTOR_BEAM_BAY_MODULE => Some(share(bay.takes, ALL_UNITS)),
            _ => None,
        });
        if let Some(units) = takes.filter(|_| max > 0) {
            let px = (units.saturating_mul(WIDE) as f32 / max as f32).ceil() as u32;
            p.fill(bar(2, px.max(1), 3), solid([128, 128, 255]));
        }
        let level = u32::from(works.percent_of_capacitor(d.ship.power.capacitor));
        if level > 0 {
            let color = match works.trend {
                1.. => [0, 255, 0],
                0 => [255, 202, 0],
                _ => [255, 0, 0],
            };
            p.fill(bar(0, (WIDE * level).div_ceil(100), 2), solid(color));
        }
        p
    }
}

/// The first of the ship's weapon bays by part id; the game's is the first of a hash.
pub fn first_bay(ship: &Ship) -> Option<PartId> {
    ship.works.systems.iter().filter(|s| s.id.system == sys::WEAPON).map(|s| s.id.which).min()
}

impl Panel for FireControl {
    type Press = Press;
    const BASE: &'static str = "txConsoleWeapon.bmp";

    fn new(d: &Desk<'_>) -> FireControl {
        // The station is its own bay. A command seat is none, and begins on the first (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:7366-7368).
        let bay = if d.is_command_seat() { first_bay(d.ship).unwrap_or(d.station) } else { d.station };
        FireControl { scope: Scope { empire: false, friends: false, ..Scope::new() }, bay }
    }
    fn areas(&self) -> Vec<&'static [Area<Press>]> {
        vec![AREAS]
    }
    fn keys() -> &'static [(&'static str, Press)] {
        // s_WeaponConsoleDefaults, dpstationweapon.cpp:33-160. Those the game leaves without a key have no name.
        &[
            ("scopeUp", Press::RotateUp),
            ("scopeDown", Press::RotateDown),
            ("scopeLeft", Press::RotateLeft),
            ("scopeRight", Press::RotateRight),
            ("scopeTop", Press::RotateTopView),
            ("scopeToTarget", Press::RotateToTarget),
            ("scopeZoomIn", Press::ZoomIn),
            ("scopeZoomOut", Press::ZoomOut),
            ("scopeZoomNormal", Press::ZoomNormal),
            ("bayNext", Press::NextBay),
            ("bayBefore", Press::PreviousBay),
            ("bayPowerLeast", Press::Power(0)),
            ("bayPowerMost", Press::Power(40)),
            ("bayPowerLess", Press::PowerDecrease),
            ("bayPowerMore", Press::PowerIncrease),
            ("fire", Press::Fire),
        ]
    }
    fn press(&mut self, d: &mut Desk<'_>, hit: Hit<Press>) -> Result<(), SohError> {
        if d.ship.power.is_new {
            return Ok(());
        }
        let scan = FireControl::scan(d);
        self.follow(d, &scan);
        let s = &mut self.scope;
        let flip = |b: &mut bool| *b = !*b;
        match hit.does {
            Press::ShipsToggle => flip(&mut s.ships),
            Press::StationsToggle => flip(&mut s.stations),
            Press::CitiesToggle => flip(&mut s.cities),
            Press::PlanetsToggle => flip(&mut s.planets),
            Press::StarsToggle => flip(&mut s.stars),
            Press::EmpireToggle => flip(&mut s.empire),
            Press::EnemyToggle => flip(&mut s.enemies),
            Press::FriendToggle => flip(&mut s.friends),
            Press::NeutralToggle => flip(&mut s.neutrals),
            Press::RotateUp => s.look(d, View::Up),
            Press::RotateDown => s.look(d, View::Down),
            Press::RotateLeft => s.look(d, View::Left),
            Press::RotateRight => s.look(d, View::Right),
            Press::ZoomOut => s.look(d, View::ZoomOut),
            Press::ZoomIn => s.look(d, View::ZoomIn),
            Press::ZoomNormal => s.look(d, View::ZoomNormal),
            Press::RotateTopView => s.look(d, View::Top),
            Press::RotateToTarget => s.look(d, View::ToTarget),
            Press::PreviousBay => self.step(d, false),
            Press::NextBay => self.step(d, true),
            Press::Fire => {
                if fight::OPEN {
                    // The game's asks for a target that is seen, too (:1147-1172).
                    let pulled = if s.chosen.is_some() { bays::pull(&mut d.gunnery, d.ship, self.bay, By::User, d.now)? } else { Err(Why::NoTarget) };
                    if let Err(why) = pulled {
                        d.gunnery.fight.told.refused(self.bay, why, d.now);
                    }
                }
            }
            Press::Power(_) | Press::PowerDecrease | Press::PowerIncrease => {
                // A tractor beam has no setting, and a harvester's is which goods it brings: left out.
                let module = self.weapon(d).map(|b| b.module);
                if module.is_some_and(|m| m != cid::TRACTOR_BEAM_BAY_MODULE && !harvests(m)) {
                    let now = d.ship.bay_power(self.bay);
                    let to = match hit.does {
                        Press::Power(to) => to,
                        Press::PowerDecrease => now.saturating_sub(1),
                        _ => (now + 1).min(FULL_POWER),
                    };
                    d.ship.set_bay_power(self.bay, to);
                }
            }
            Press::DisplayScreen => {
                if let Some(at) = hit.place.filter(|at| in_screen(*at)) {
                    s.choose(d, SCREEN_PX, &scan, at);
                    d.ship.aim_bay(self.bay, s.chosen.is_some());
                }
            }
        }
        Ok(())
    }
    fn paint(&mut self, d: &Desk<'_>, to: &mut Screen) -> Result<(), SohError> {
        let scan = FireControl::scan(d);
        self.follow(d, &scan);
        let s = &self.scope;
        put_switch(to, [4, 107], s.ships, ["sc_ShipsOn.bmp", "sc_ShipsOff.bmp"]);
        put_switch(to, [4, 90], s.stations, ["sc_StarbasesOn.bmp", "sc_StarbasesOff.bmp"]);
        put_switch(to, [4, 73], s.cities, ["sc_CitiesOn.bmp", "sc_CitiesOff.bmp"]);
        put_switch(to, [4, 56], s.planets, ["sc_PlanetsOn.bmp", "sc_PlanetsOff.bmp"]);
        put_switch(to, [4, 39], s.stars, ["sc_StarsOn.bmp", "sc_StarsOff.bmp"]);

        let mut screen = Pane::new(SCREEN_PX[0], SCREEN_PX[1], DARK);
        s.paint(d, &mut screen, &scan, Words::Beside(self.on_target(d)));
        screen.game_picture([0, 0], "sc_ScreenFrame.png");
        to.put(SCREEN_AT[0], SCREEN_AT[1], &screen);

        // All that follows lies over the screen's corners.
        let module = self.weapon(d).map_or(cid::INVALID, |b| b.module);
        if module == cid::TRACTOR_BEAM_BAY_MODULE {
            to.put_picture(239, 92, "wc_Tow.bmp");
            to.put_picture(210, 106, "wc_Tractor.bmp");
        } else {
            to.put_picture(239, 92, "wc_Fire.bmp");
            if harvests(module) {
                to.put_picture(210, 106, "wc_HarvestSel.bmp");
            } else {
                let mut slider = Pane::of_picture("wc_FirePower.bmp");
                slider.game_picture([d.ship.bay_power(self.bay).into(), 1], "wc_FirePowerBug.png");
                to.put(210, 106, &slider);
            }
        }
        to.put(189, 120, &self.gauge(d));
        put_stances(to, s);

        // One more than the part's id, as the game counts bays.
        let mut number = Pane::new(48, 16, [0; 3]);
        number.text(number.all(), Lies::TOP_LEFT, &(u32::from(self.bay.0) + 1).to_string(), Type::points(10.0), [0, 64, 128]);
        to.put(14, 3, &number);
        Ok(())
    }
    fn marks(&self, d: &Desk<'_>) -> Vec<Mark> {
        // The target's first, and the ring of the lock over it (:2035-2050).
        let mut out = self.aims(d);
        if scope::target_seen(d.ship, d.sees, d.ship.works.sensor_range()) {
            out.extend(super::marks::lock(d));
        }
        out
    }
}
