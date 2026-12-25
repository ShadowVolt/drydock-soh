// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The transporter's panel (OpenShoresMain@063e763 src/lib/atom/parts/dpstationtransporter.cpp: painting :479-1102, controls :1182-1910): the scope, the transporter rooms to beam to, or a world. The world's map
//! and typed places are left out, so that mode has the plain dark screen the game shows without a world. Nobody is beamed anywhere.
//!
//! **Its blips** (OpenShoresMain@063e763 src/lib/atom/systems/ausensorblip.cpp:950-1230) are drawn as the other scopes' are, but the words of the chosen one stand in the corner. With the transporters' button
//! down it shows rooms alone, of this ship too: those that are switched on, by their first pad. With the sensors' button down it shows what is outside and never a room, and with the Aboard button the crew as well.

use super::hits::{area, Area, Hit};
use super::marks::Mark;
use super::scope::{self, put_switch, surroundings, Blip, Scan, Scope, Sort, View, Who, Words, DARK};
use super::{Desk, Panel};
use crate::build::crew_spots::suffix_of;
use crate::checks::calc::FEET_PER_MOON_ORBIT;
use crate::checks::data::{quality_boost_f, sys};
use crate::format::binary::Reader;
use crate::format::errors::SohError;
use crate::format::parts::{station_layout, PartId};
use crate::format::units::FEET_PER_METER;
use crate::model::body_common::body_version;
use crate::preview::crew::Role;
use crate::preview::turning::{place, place_out_of};
use crate::preview::works::{SysId, System};
use crate::render::pane::{Across, Down, Lies, Pane, Screen, Type};
use crate::vec3::{distance, Vec3};

/// Its controls, by the game's names (CI_...).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    PowerToggle,
    PlanetMode,
    TransporterMode,
    SensorMode,
    PadsDec,
    PadsInc,
    Center,
    RotateToTarget,
    RotateTopView,
    RotateUp,
    RotateDown,
    RotateLeft,
    RotateRight,
    ZoomIn,
    ZoomNormal,
    ZoomOut,
    ActivateTo,
    ActivateFrom,
    InputCoord,
    AboardToggle,
    EmpireToggle,
    NeutralToggle,
    FriendToggle,
    EnemyToggle,
    LifeToggle,
    ShipsToggle,
    StationsToggle,
    VehiclesToggle,
    CitiesToggle,
    PlanetsToggle,
    StarsToggle,
    DisplayScreen,
}

/// OpenShoresMain@063e763 src/lib/atom/parts/dpstationtransporter.cpp:1924-1964.
const AREAS: &[Area<Press>] = &[
    area(Press::PowerToggle, [7, 106, 16, 16]),
    area(Press::PlanetMode, [7, 68, 16, 16]),
    area(Press::TransporterMode, [7, 49, 16, 16]),
    area(Press::SensorMode, [7, 30, 16, 16]),
    area(Press::PadsDec, [3, 4, 9, 9]),
    area(Press::PadsInc, [3, 14, 9, 9]),
    area(Press::Center, [40, 14, 7, 7]),
    area(Press::RotateToTarget, [40, 5, 7, 7]),
    area(Press::RotateTopView, [55, 10, 5, 5]),
    area(Press::RotateUp, [55, 16, 5, 5]).repeats(),
    area(Press::RotateDown, [55, 4, 5, 5]).repeats(),
    area(Press::RotateLeft, [49, 10, 5, 5]).repeats(),
    area(Press::RotateRight, [61, 10, 5, 5]).repeats(),
    area(Press::ZoomIn, [68, 16, 5, 5]),
    area(Press::ZoomNormal, [68, 10, 5, 5]),
    area(Press::ZoomOut, [68, 4, 5, 5]),
    area(Press::ActivateTo, [162, 4, 16, 16]),
    area(Press::ActivateFrom, [78, 4, 16, 16]),
    area(Press::InputCoord, [183, 4, 16, 16]),
    area(Press::AboardToggle, [200, 4, 16, 16]),
    area(Press::EmpireToggle, [218, 13, 8, 7]),
    area(Press::NeutralToggle, [218, 4, 8, 7]),
    area(Press::FriendToggle, [227, 13, 8, 7]),
    area(Press::EnemyToggle, [227, 4, 8, 7]),
    area(Press::LifeToggle, [237, 108, 16, 16]),
    area(Press::ShipsToggle, [237, 91, 16, 16]),
    area(Press::StationsToggle, [237, 74, 16, 16]),
    area(Press::VehiclesToggle, [237, 57, 16, 16]),
    area(Press::CitiesToggle, [237, 40, 16, 16]),
    area(Press::PlanetsToggle, [237, 23, 16, 16]),
    area(Press::StarsToggle, [237, 6, 16, 16]),
    area(Press::DisplayScreen, [32, 25, 196, 96]).wants_place(),
];

/// MODE.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Planet,
    Sensor,
    Transporter,
}

/// The screen, and where it is put.
const SCREEN_PX: [i32; 2] = [196, 96];
const SCREEN_AT: [i32; 2] = [32, 25];

/// The panel of one station.
#[derive(Clone, PartialEq, Debug)]
pub struct Transporter {
    pub scope: Scope,
    pub mode: Mode,
    /// Pads to be used, 0 to all that work.
    pub pads: u32,
    pub life: bool,
    pub vehicles: bool,
    /// The people aboard are shown as well.
    pub aboard: bool,
}

fn system<'a>(d: &'a Desk<'_>) -> Option<&'a System> {
    d.ship.works.system_of(SysId { system: sys::TRANSPORTER, which: d.station })
}

/// TransporterRange: as far as the sensors reach, and 10,000 m at most by its quality (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.h:4823-4833).
fn range_ft(d: &Desk<'_>) -> f32 {
    let most = (10_000.0 * FEET_PER_METER * quality_boost_f(system(d).map_or(1.0, |s| s.quality.into()))) as f32;
    d.ship.works.sensor_range().min(most)
}

/// The first of a transporter's pads, in the ship's frame (PadLocs).
fn first_pad(d: &Desk<'_>, station: PartId) -> Option<Vec3> {
    let p = d.design.parts.held(station)?;
    let suffix = suffix_of(p);
    let at = *station_layout(p.ty, body_version(p), suffix)?.pads.first()?;
    Reader::new(suffix.get(at..)?).point().ok()
}

impl Transporter {
    /// PerformTransporterConsoleScan, with what the mode leaves out (DaSc::SensorScan, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:10147-10190; DaNpc::SensorScan, OpenShoresMain@063e763
    /// src/lib/atom/entities/actors/danpc.cpp:855-908).
    fn scan(&self, d: &Desk<'_>) -> Scan {
        let range_ft = range_ft(d);
        let mut blips: Vec<Blip> = vec![];
        if self.mode == Mode::Planet || !d.ship.sensors_work() {
            return Scan { range_ft, blips };
        }
        let ship = surroundings(d.ship);
        if self.mode == Mode::Transporter {
            let mut rooms = d.ship.works.transporters_on.clone();
            rooms.sort();
            let name = String::from_utf16_lossy(d.design.head.name.as_deref().unwrap_or(&[]));
            let (sort, picture) = if d.ship.works.of.station { (Sort::Station, "BlipTransporterStationEmpire.png") } else { (Sort::Ship, "BlipTransporterShipEmpire.png") };
            for id in rooms {
                if let Some(pad) = first_pad(d, id) {
                    blips.push(Blip { who: Who::Room(id), sort, at: place_out_of(&ship, &pad), picture, name: format!("{name} TR {}", id.0) });
                }
            }
        } else {
            blips.extend(scope::target(d, range_ft));
            for p in d.crew.people.iter().filter(|_| self.aboard && self.life) {
                let (picture, role) = match p.role {
                    Role::Officer => ("BlipCrewMateEmpire.png", "Officer"),
                    Role::Crew => ("BlipCrewMateEmpire.png", "Crew"),
                    Role::Troop => ("BlipTroopEmpire.png", "Troop"),
                    Role::Passenger => ("BlipPassengerEmpire.png", "Passenger"),
                };
                blips.push(Blip { who: Who::Person(p.berth), sort: Sort::Other, at: place_out_of(&ship, &place(&p.body.at)), picture, name: format!("{role} {}", p.number) });
            }
        }
        let origin = place(&ship);
        blips.retain(|b| distance(&b.at, &origin) < f64::from(range_ft));
        Scan { range_ft, blips }
    }

    /// To another mode. A world has a view of its own, so coming from it the scope begins anew.
    fn turn_to(&mut self, mode: Mode) {
        if self.mode == Mode::Planet && mode != Mode::Planet {
            self.scope.reach_ft = FEET_PER_MOON_ORBIT as f32;
            self.scope.turned = [0.0; 3];
        }
        self.mode = mode;
    }
}

impl Panel for Transporter {
    type Press = Press;
    const BASE: &'static str = "txConsoleTransporter.bmp";

    /// It begins with the world, where there is one, and else with the rooms, **a foot from the middle to the edge** until somebody zooms (the constructor's m_fScale, and Tick, :479-512). No pad is picked: the
    /// line that would pick one is never reached (:504-509).
    fn new(d: &Desk<'_>) -> Transporter {
        Transporter {
            scope: Scope { reach_ft: 1.0, normal_ft: FEET_PER_MOON_ORBIT, ..Scope::new() },
            mode: if d.outside.in_atmosphere { Mode::Planet } else { Mode::Transporter },
            pads: 0,
            life: true,
            vehicles: true,
            aboard: false,
        }
    }
    fn areas(&self) -> Vec<&'static [Area<Press>]> {
        vec![AREAS]
    }
    fn keys() -> &'static [(&'static str, Press)] {
        // s_TransporterConsoleDefaults, dpstationtransporter.cpp:36-168. Those the game leaves without a key have no name.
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
            ("transporterPower", Press::PowerToggle),
            ("transporterWorld", Press::PlanetMode),
            ("transporterRooms", Press::TransporterMode),
            ("transporterSensors", Press::SensorMode),
            ("padsFewer", Press::PadsDec),
            ("padsMore", Press::PadsInc),
            ("beamFrom", Press::ActivateFrom),
            ("beamTo", Press::ActivateTo),
            ("transporterCenter", Press::Center),
        ]
    }
    /// It answers on a ship that is new as well.
    fn press(&mut self, d: &mut Desk<'_>, hit: Hit<Press>) -> Result<(), SohError> {
        // TransporterPadsWorking.
        let working = system(d).map_or(0, |s| s.takes).min(255);
        let flip = |b: &mut bool| *b = !*b;
        let s = &mut self.scope;
        let look = match hit.does {
            Press::RotateToTarget => Some(View::ToTarget),
            Press::RotateTopView => Some(View::Top),
            Press::RotateUp => Some(View::Up),
            Press::RotateDown => Some(View::Down),
            Press::RotateLeft => Some(View::Left),
            Press::RotateRight => Some(View::Right),
            Press::ZoomIn => Some(View::ZoomIn),
            Press::ZoomNormal => Some(View::ZoomNormal),
            Press::ZoomOut => Some(View::ZoomOut),
            _ => None,
        };
        if let Some(how) = look {
            // On a world they move the map.
            if self.mode != Mode::Planet {
                s.look(d, how);
            }
            return Ok(());
        }
        match hit.does {
            Press::PowerToggle => {
                let on = d.ship.works.transporters_on.contains(&d.station);
                d.ship.turn_transporter(d.station, !on);
            }
            Press::PlanetMode => self.turn_to(Mode::Planet),
            Press::TransporterMode => self.turn_to(Mode::Transporter),
            Press::SensorMode => self.turn_to(Mode::Sensor),
            // Round and round, by way of none.
            Press::PadsDec => self.pads = self.pads.checked_sub(1).unwrap_or(working),
            Press::PadsInc => self.pads = if self.pads < working { self.pads + 1 } else { 0 },
            Press::AboardToggle => flip(&mut self.aboard),
            Press::EmpireToggle => flip(&mut s.empire),
            Press::NeutralToggle => flip(&mut s.neutrals),
            Press::FriendToggle => flip(&mut s.friends),
            Press::EnemyToggle => flip(&mut s.enemies),
            Press::LifeToggle => flip(&mut self.life),
            Press::ShipsToggle => flip(&mut s.ships),
            Press::StationsToggle => flip(&mut s.stations),
            Press::VehiclesToggle => flip(&mut self.vehicles),
            Press::CitiesToggle => flip(&mut s.cities),
            Press::PlanetsToggle => flip(&mut s.planets),
            Press::StarsToggle => flip(&mut s.stars),
            Press::DisplayScreen => {
                if let Some(at) = hit.place.filter(|_| self.mode != Mode::Planet) {
                    let scan = self.scan(d);
                    self.scope.choose(d, SCREEN_PX, &scan, at);
                }
            }
            // The map, a typed place and the beam itself are left out; the views are done.
            _ => {}
        }
        Ok(())
    }
    fn paint(&mut self, d: &Desk<'_>, to: &mut Screen) -> Result<(), SohError> {
        const BLANK: &str = "ac_Blank16x16.bmp";
        if self.scope.chosen.as_ref().is_some_and(|b| b.who == Who::Target) && d.sees.target.is_none() {
            self.scope.chosen = None;
        }
        let scan = self.scan(d);
        self.scope.keep_up(&scan);
        let s = &self.scope;
        // Purple while it beams, which it never does here.
        let on = d.ship.works.transporters_on.contains(&d.station);
        put_switch(to, [7, 106], on, ["ec_PowerOn.bmp", "ec_PowerOff.bmp"]);
        put_switch(to, [8, 89], on, ["ec_StatusLightGreen.bmp", "ec_StatusLightOff.bmp"]);

        put_switch(to, [7, 68], self.mode == Mode::Planet, ["tc_PlanetModeOn.bmp", "tc_PlanetModeOff.bmp"]);
        put_switch(to, [7, 49], self.mode == Mode::Transporter, ["tc_TransporterModeOn.bmp", "tc_TransporterModeOff.bmp"]);
        put_switch(to, [7, 30], self.mode == Mode::Sensor, ["tc_SensorModeOn.bmp", "tc_SensorModeOff.bmp"]);

        // Each filter where it means something, else a blank. It works all the same.
        let (rooms, sensors) = (self.mode == Mode::Transporter, self.mode == Mode::Sensor);
        let filters = [
            (108, sensors, self.life, ["sc_LifeOn.bmp", "sc_LifeOff.bmp"]),
            (91, sensors || rooms, s.ships, ["sc_ShipsOn.bmp", "sc_ShipsOff.bmp"]),
            (74, sensors || rooms, s.stations, ["sc_StarbasesOn.bmp", "sc_StarbasesOff.bmp"]),
            (57, sensors, self.vehicles, ["sc_VehiclesOn.bmp", "sc_VehiclesOff.bmp"]),
            (40, sensors || rooms, s.cities, ["sc_CitiesOn.bmp", "sc_CitiesOff.bmp"]),
            (23, sensors, s.planets, ["sc_PlanetsOn.bmp", "sc_PlanetsOff.bmp"]),
            (6, sensors, s.stars, ["sc_StarsOn.bmp", "sc_StarsOff.bmp"]),
        ];
        for (y, there, yes, files) in filters {
            put_switch(to, [237, y], yes, if there { files } else { [BLANK; 2] });
        }

        let mut pads = Pane::new(24, 16, [0; 3]);
        let lies = Lies { across: Across::Left, down: Down::Center, ..Lies::TOP_LEFT };
        pads.text(pads.all(), lies, &self.pads.to_string(), Type::points(10.0), [0, 64, 128]);
        to.put(14, 4, &pads);

        let mut screen = Pane::new(SCREEN_PX[0], SCREEN_PX[1], DARK);
        if self.mode != Mode::Planet {
            s.paint(d, &mut screen, &scan, Words::Corner);
        }
        to.put(SCREEN_AT[0], SCREEN_AT[1], &screen);
        if self.mode == Mode::Planet {
            to.put_picture(183, 4, "tc_LatLong.png");
            for x in [218, 219, 200] {
                to.put_picture(x, 4, BLANK);
            }
        } else {
            to.put_picture(183, 4, if rooms { BLANK } else { "tc_Coords.png" });
            put_switch(to, [200, 4], self.aboard, ["tc_IncludeShip.png", "tc_ExcludeShip.png"]);
            put_switch(to, [218, 13], s.empire, ["tc_EmpireOn.png", "tc_EmpireOff.png"]);
            put_switch(to, [227, 4], s.enemies, ["tc_EnemyOn.png", "tc_EnemyOff.png"]);
            put_switch(to, [227, 13], s.friends, ["tc_FriendOn.png", "tc_FriendOff.png"]);
            put_switch(to, [218, 4], s.neutrals, ["tc_NeutralOn.png", "tc_NeutralOff.png"]);
        }
        Ok(())
    }
    fn marks(&self, d: &Desk<'_>) -> Vec<Mark> {
        if scope::target_seen(d.ship, d.sees, range_ft(d)) { super::marks::lock(d) } else { vec![] }
    }
}
