// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The ship as it runs: what a DaSc holds of itself that stage 1 needs, and its start.

use super::doors::{close_automatic, doors_of, Aboard, Door};
use super::given::{Ms, GRAVITY};
use super::lifts::{lifts_of, run_calls, stops_stored, Call, Called, Lift};
use super::outside::Outside;
use super::panels::Kind;
use super::states::ShipStates;
use super::stations;
use super::works::{self, Drive, Works};
use crate::checks::calc::calculate;
use crate::checks::data::cid;
use crate::checks::report::{group_name_of, live, ShipReport};
use crate::companion::{InteriorLight, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{LANDING_GEAR, LIFT, ROOM, ROOM_VOID};
use crate::format::parts::{Part, PartId};
use crate::geometry::state::GEAR_EXTENDED;
use crate::render::scene::room_light_of;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Ship {
    pub states: ShipStates,
    pub lifts: Vec<Lift>,
    /// m_LiftCalls, in the order they came: one for each stop called.
    pub calls: Vec<Call>,
    /// m_LiftChg: when a lift last moved, or the ship was made.
    pub lifts_moved: Ms,
    /// By room name (m_RoomLightStates): what each room's switch stands at. Shows only with power (light.rs).
    pub lights: BTreeMap<Text, InteriorLight>,
    /// By room name (m_AirPressures), 0 to 200: 100 is the standard half pressure. `works::balance_air` balances it.
    pub air: BTreeMap<Text, u8>,
    pub power: Power,
    /// The systems and all that works aboard (stage 3).
    pub works: Works,
    /// The station the user sits at: the crew keep off its kind.
    pub user_at: Option<PartId>,
    /// What the command seat they sit in has become for them (stations.rs `become_station`); None: any other station, or a command seat as it is.
    pub user_as: Option<Kind>,
    /// kg, from the report: only a bounce off a barrier asks for it.
    pub mass: f64,
    /// When the ship's next second is due.
    pub next_second: Ms,
}

/// What makes a ship cold or not.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Power {
    /// m_CapacitorLevel. 0 at the start. While it is 0 no light of the ship shows.
    pub capacitor: f32,
    /// m_bPowerPlantOn.
    pub plant_on: bool,
    /// m_New: moored since it was built, never used.
    pub is_new: bool,
    /// Drydock's own switch, off unless the user turns it on: the ship counts as powered with no fuel and nobody at a station, until stage 3
    /// makes bringing the ship up what turns it on. Everything asks `Power::on`, never this.
    ///
    /// Once the stations work, it is a full capacitor: `works::second` fills it at each second's end while this is on, so all that draws on it goes on.
    pub assumed: bool,
    /// GetPowerConsumption(SYS_LifeSupport) isn't 0: there is life support, and it isn't shot to pieces. It works without power
    /// (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:14293-14305, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:4251-4257).
    pub life_support: bool,
    /// Its module is the one with gravity (CID_LifeSupportGravityModule).
    pub gravity_module: bool,
}

impl Power {
    /// Whether the ship's own lights and screens have power.
    pub fn on(&self) -> bool {
        self.assumed || self.capacitor > 0.0
    }
}

impl Ship {
    /// A ship as the game makes one on a world: SetDesign, InitSystems, Unmoor (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:14072-14154, :13405-13435; OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldll.cpp:7763-7834).
    /// So every door is closed, keeping its lock (`Door::close`); gear Extended, whatever the design stores; each lift at its stored stop; lights as the rooms have
    /// them; air at 100; plant off, capacitor empty; not new, as Unmoor ends that.
    pub fn cold(copy: &Arc<Design>, report: &ShipReport) -> Result<Ship, SohError> {
        let mut doors = doors_of(copy)?;
        // CloseAllDoors, OpenShoresMain@063e763 src/lib/data/designs/auscreporthelpers.cpp:430-440.
        doors.values_mut().filter(|d| d.is_open()).for_each(Door::close);
        let lifts = lifts_of(copy)?;
        let gear = live(copy).filter(|p| p.ty == LANDING_GEAR).map(|p| (p.id, GEAR_EXTENDED)).collect();
        let rooms = room_names(copy);
        let power = Power {
            capacitor: 0.0,
            plant_on: false,
            is_new: false,
            assumed: false,
            // Made whole, so it consumes as many units as it has (OpenShoresMain@063e763 src/lib/atom/systems/aushipsystem.cpp:453-479).
            life_support: report.life_support.volume > 0.0,
            gravity_module: report.life_support.module == cid::LIFE_SUPPORT_GRAVITY_MODULE,
        };
        let mut ship = Ship {
            states: ShipStates { doors, gear, lifts: stops_stored(copy, &lifts), changes: 0 },
            lifts,
            calls: vec![],
            lifts_moved: 0,
            lights: rooms.iter().map(|r| (r.clone(), room_light(copy, r))).collect(),
            air: rooms.into_iter().map(|r| (r, 100)).collect(),
            power,
            works: Works::cold(copy, report)?,
            user_at: None,
            user_as: None,
            mass: calculate(report).mass_kg,
            next_second: 0,
        };
        ship.next_second = ship.second_ms();
        Ok(ship)
    }

    /// A ship ready to fight, as the arena makes one (SetupArena, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:10484-10510): the capacitor full, plant and drive on, fuel full, every side of the shield charged, unmoored.
    ///
    /// **Its shields aren't up by it, nor its sensors on:** in the game both are left to who sits at their consoles, and a ship with nobody there fights without.
    pub fn ready(&mut self) {
        self.power.capacitor = self.works.of.capacitor_max;
        self.turn_plant(true);
        self.set_drive(Drive::On);
        self.works.fuel = self.works.of.fuel_max.into();
        self.works.shield_charge = [self.works.shield_units(); 6];
        self.power.is_new = false;
        self.works.moored = false;
    }

    /// How much the ground may rise under the ship before it meets the hull, ft: as far as its gear holds it up; 0 without gear.
    pub fn gear_takes(&self) -> f64 {
        let [out, up] = self.works.of.lowest;
        out.zip(up).map_or(0.0, |(out, up)| (up - out).max(0.0))
    }

    /// The pull inside, ft/s²: the standard one in an atmosphere, or with a working life support that has the gravity module, else none
    /// (DaSc::Gravity, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5620-5641).
    pub fn gravity(&self, o: &Outside) -> f64 {
        if o.in_atmosphere || (self.power.life_support && self.power.gravity_module) { GRAVITY } else { 0.0 }
    }

    /// How long until the ship's next second: 1 s, or for one still new with its plant off 10 s, 3 s while a lift call waits
    /// (DaVessel::IsTocker, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:14979-15022; DaSc::IsTocker, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:11568-11587).
    pub fn second_ms(&self) -> Ms {
        if !self.power.is_new || self.power.plant_on {
            1_000
        } else if self.calls.is_empty() {
            10_000
        } else {
            3_000
        }
    }

    /// The ship's second: doors, the power and what hangs on it (works.rs), then lift calls (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:15066, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:11640-11667). The power goes between them (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:15079-15082).
    /// A lift that comes takes people along, so `people` can come back moved. What came of the calls that waited.
    pub fn second(&mut self, people: &mut [Aboard], outside: &Outside, now: Ms) -> Result<Vec<(PartId, Called)>, SohError> {
        close_automatic(self, people, now)?;
        if stations::OPEN {
            works::second(self, outside, now)?;
        }
        run_calls(self, people, now)
    }
}

/// The hull's own group, which is no room (d_GroupHull, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:38).
const HULL_GROUP: &str = "Hull";

/// AuScParts::RoomVoidNames, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7257-7280: the groups of the room voids, a lift's car among them, each once.
fn room_names(copy: &Arc<Design>) -> Vec<Text> {
    let mut out: Vec<Text> = vec![];
    for p in live(copy).filter(|p| matches!(p.ty, ROOM_VOID | LIFT)) {
        let name = group_of(p);
        if name != HULL_GROUP && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

fn group_of(p: &Part) -> Text {
    group_name_of(p).map_or_else(|| "".into(), |n| Text::from_units(&n))
}

/// AuScParts::RoomLight, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:6277-6293: of the first room mesh of that group; bright without one.
fn room_light(copy: &Arc<Design>, room: &Text) -> InteriorLight {
    let mesh = live(copy).find(|p| p.ty == ROOM && group_of(p) == *room);
    // INTERIOR_LIGHT, OpenShoresMain@063e763 src/lib/util/audef.h:428-434. Any other number goes brighter and darker as Dim does (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:5185-5253).
    match mesh.map(|p| room_light_of(p).light) {
        None => InteriorLight::Bright,
        Some(0.0) => InteriorLight::Dark,
        Some(1.0) => InteriorLight::Bright,
        Some(_) => InteriorLight::Dim,
    }
}
