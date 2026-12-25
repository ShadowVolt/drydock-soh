// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What the ship's own displays say, live: the lower display of every console (DpConsole::AnimateDeviceObjects, OpenShoresMain@063e763 src/lib/atom/parts/dpconsole.cpp:259-625) and every Mission Status on a
//! wall (DaSc::AnimateMissionStatus, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:15444-15763). Both say the same but for the air, so it is worked out once; `render/game_screens.rs` paints them,
//! with the same panes as on a ship that doesn't run. The hull and the worst system are by what the fight has done to the ship; nothing repairs it a second at a time, so the game's "Repairing" is never shown.

use super::Desk;
use crate::checks::data::sys;
use crate::companion::Text;
use crate::format::parts::PartId;
use crate::preview::asks::Where;
use crate::preview::fight::hurt::{is_structural, Harmable};
use crate::preview::orders::{arrives, at_globe, belongs, Arrives};
use crate::preview::outside::Outside;
use crate::preview::ship::Ship;
use crate::preview::world::Goal;
use crate::render::game_screens::{Aboard, Alert, Screens, Whereabouts};

/// ScSystemName (OpenShoresMain@063e763 src/lib/global/world/dbcommodity.h:1138-1166), by the numbers of `sys`.
const NAMES: [&str; sys::COUNT as usize] = [
    "Control Station", "Fuel Cell", "Maneuver Drive", "Hold", "Hull", "Space Vehicle Launcher", "Life Support", "Power Plant", "Sensor", "Shield", "Medical Unit", "Transporter", "Turret", "Weapon",
    "FTL Drive", "Capacitor", "Runway",
];

/// IsInsideAirBreathable (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:7336-7350) and the environment's EB_Breathable: 0.15 to 0.85.
const BREATHABLE: std::ops::RangeInclusive<u8> = 30..=170;

/// The most damaged system and its damage in percent (DamageReportPercent and MostDamagedSystem, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:18975-19011). Of two with the same, the
/// first; the game's hash gives either. Hull, hold and fuel aren't among them: they are the structure.
fn worst_of(systems: &[Harmable]) -> Option<(&'static str, i32)> {
    let mut worst = None;
    for s in systems.iter().filter(|s| !is_structural(s.id) && s.left() < s.most) {
        let left = s.left();
        let gone = s.most - left;
        // Percent. Less than whole and more than nothing are never rounded to either.
        let percent = if left == 0 { 100 } else { ((gone as f32 / s.most as f32 * 100.0).round() as i32).clamp(1, 99) };
        if worst.is_none_or(|(_, most)| percent > most) {
            worst = Some((NAMES.get(usize::from(s.id.system)).copied().unwrap_or(""), percent));
        }
    }
    worst
}

/// Where the ship is and goes: the star it belongs to, the globe whose zone it is in, the next waypoint and the time to it.
fn whereabouts(ship: &Ship, outside: &Outside) -> Whereabouts<'static> {
    let w = &outside.world;
    let name = |a: &Arrives| match a.to {
        _ if a.nav_point && !a.elsewhere => "Nav Point",
        Goal::Star(k) => w.stars[k].name,
        Goal::Globe(k) => w.globes[k].name,
        Goal::Start => "",
    };
    let to = arrives(ship, outside);
    Whereabouts {
        system: w.stars[belongs(ship, outside)].name,
        world: at_globe(outside).map_or("", |k| w.globes[k].name),
        dest: to.as_ref().map(|a| (name(a), a.elsewhere)),
        seconds: to.map_or(0, |a| a.seconds),
    }
}

/// What they say now.
pub(super) fn said(d: &Desk<'_>) -> (Screens, Aboard<'static>) {
    let ship = &*d.ship;
    let own = d.gunnery.can.as_ref().map(|o| &o.hurt);
    // Bad air in every room comes before any damage (WorstDamagedSystem, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:20638-20670).
    let worst = if ship.air.values().any(|p| BREATHABLE.contains(p)) { own.and_then(|h| worst_of(&h.systems)) } else { Some(("Air Pressure", 100)) };
    // AlertConditionOfSystems, davessel.cpp:11494-11513.
    let systems = match worst {
        Some((_, 100..)) => Alert::Red,
        Some((_, 51..)) => Alert::Yellow,
        _ => Alert::Green,
    };
    // By the room's name, and now: what the user's surroundings have of it is as old as their last move.
    let (air, breathable) = match &d.around.place {
        Where::Room { name, .. } => {
            let p = ship.air.iter().find(|(k, _)| *k == name).map_or(0, |(_, p)| (*p).min(200));
            ((f32::from(p) / 200.0 * 200.0) as i32, BREATHABLE.contains(&p))
        }
        // Outside, and in the hull between two rooms, there is no room to read; whether they can breathe is asked of where they are.
        _ => (0, (0.15..=0.85).contains(&d.around.air_density)),
    };
    let (name, gone) = worst.unwrap_or(("Systems", 0));
    let damage = own.filter(|h| h.structure() > 0).map_or(0.0, |h| f64::from(h.structural()) / f64::from(h.structure()));
    let screens = Screens { alert: Alert::Green, damage, odd: d.odd() };
    let aboard = Aboard { systems, worst: name, left: 100 - gone, air, breathable, burns: ship.works.harm.burns_or_corrodes, place: whereabouts(ship, d.outside) };
    // What blinks nowhere is the same in an odd second as in an even one.
    (Screens { odd: screens.odd && aboard.blinks(&screens), ..screens }, aboard)
}

/// What a Life Support Status shows: a tile of LifeSupportStatusIndicators.png, 6 across and 5 up, laid over its own picture (DaSc::Render, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:9694-9790).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Reading {
    pub display: PartId,
    /// 0 without life support, 5 while there is no power for it; else 1, and the page goes through 1 to 4 in each second.
    pub column: u8,
    /// By the pressure in the display's room, from the bottom.
    pub row: u8,
}

pub fn readings(ship: &Ship) -> Vec<Reading> {
    let column = match (ship.works.takes(sys::LIFE_SUPPORT) > 0, ship.power.capacitor > 0.0) {
        (false, _) => 0,
        (true, true) => 1,
        (true, false) => 5,
    };
    let row = |room: &Text| match ship.air.get(room).map_or(0, |p| (*p).min(200)) {
        // Of 200: under .15, .45 and .55, and up to .85.
        ..30 => 0,
        30..90 => 1,
        90..110 => 2,
        110..=170 => 3,
        _ => 4,
    };
    ship.works.air_displays.iter().map(|(id, room)| Reading { display: *id, column, row: row(room) }).collect()
}
