// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The sensors' panel: the scope with an info pane (OpenShoresMain@063e763 src/lib/atom/parts/dpstationsensor.cpp: painting :380-705, controls :784-1266).

use super::hits::{area, in_screen, Area, Hit};
use super::marks::Mark;
use super::scope::{self, put_stances, put_switch, Scan, Scope, View, Words, DARK, SCREEN_AT, SCREEN_PX};
use super::{Desk, Panel};
use crate::format::errors::SohError;
use crate::render::pane::{Lies, Pane, Rect, Screen, Type};

/// Its controls, by the game's names (CI_...).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    CloseInfoPane,
    FontLarger,
    FontSmaller,
    ScrollDown,
    ScrollUp,
    LockOn,
    UnlockAll,
    Scan,
    PowerToggle,
    ShipsToggle,
    StationsToggle,
    VehiclesToggle,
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
    DisplayScreen,
}

/// OpenShoresMain@063e763 src/lib/atom/parts/dpstationsensor.cpp:1285-1321.
const INFO_UP: &[Area<Press>] = &[
    area(Press::CloseInfoPane, [218, 116, 7, 7]),
    area(Press::FontLarger, [218, 105, 7, 7]),
    area(Press::FontSmaller, [218, 97, 7, 7]),
    area(Press::ScrollDown, [218, 79, 7, 7]),
    area(Press::ScrollUp, [218, 71, 7, 7]),
    area(Press::LockOn, [242, 115, 9, 9]),
    area(Press::UnlockAll, [242, 104, 9, 9]),
    area(Press::Scan, [231, 115, 9, 9]),
    area(Press::PowerToggle, [4, 4, 16, 16]),
    area(Press::ShipsToggle, [4, 107, 16, 16]),
    area(Press::StationsToggle, [4, 90, 16, 16]),
    area(Press::VehiclesToggle, [4, 73, 16, 16]),
    area(Press::CitiesToggle, [4, 56, 16, 16]),
    area(Press::PlanetsToggle, [4, 39, 16, 16]),
    area(Press::StarsToggle, [4, 22, 16, 16]),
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
];
/// OpenShoresMain@063e763 src/lib/atom/parts/dpstationsensor.cpp:1331-1367.
const INFO_DOWN: &[Area<Press>] = &[
    area(Press::CloseInfoPane, [218, 59, 7, 7]),
    area(Press::FontLarger, [218, 48, 7, 7]),
    area(Press::FontSmaller, [218, 40, 7, 7]),
    area(Press::ScrollDown, [218, 22, 7, 7]),
    area(Press::ScrollUp, [218, 14, 7, 7]),
    area(Press::LockOn, [242, 115, 9, 9]),
    area(Press::UnlockAll, [242, 104, 9, 9]),
    area(Press::Scan, [231, 115, 9, 9]),
    area(Press::PowerToggle, [4, 4, 16, 16]),
    area(Press::ShipsToggle, [4, 107, 16, 16]),
    area(Press::StationsToggle, [4, 90, 16, 16]),
    area(Press::VehiclesToggle, [4, 73, 16, 16]),
    area(Press::CitiesToggle, [4, 56, 16, 16]),
    area(Press::PlanetsToggle, [4, 39, 16, 16]),
    area(Press::StarsToggle, [4, 22, 16, 16]),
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
];
/// OpenShoresMain@063e763 src/lib/atom/parts/dpstationsensor.cpp:1377-1410.
const NO_INFO: &[Area<Press>] = &[
    area(Press::LockOn, [242, 115, 9, 9]),
    area(Press::UnlockAll, [242, 104, 9, 9]),
    area(Press::Scan, [231, 115, 9, 9]),
    area(Press::PowerToggle, [4, 4, 16, 16]),
    area(Press::ShipsToggle, [4, 107, 16, 16]),
    area(Press::StationsToggle, [4, 90, 16, 16]),
    area(Press::VehiclesToggle, [4, 73, 16, 16]),
    area(Press::CitiesToggle, [4, 56, 16, 16]),
    area(Press::PlanetsToggle, [4, 39, 16, 16]),
    area(Press::StarsToggle, [4, 22, 16, 16]),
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
    area(Press::DisplayScreen, [24, 5, 227, 119]).wants_place(),
];

/// Which half the info pane was in when last painted (m_InfoPane): the areas go by that.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Info {
    #[default]
    None,
    Upper,
    Lower,
}

/// The panel of one station.
#[derive(Clone, PartialEq, Debug)]
pub struct Sensors {
    pub scope: Scope,
    pub vehicles: bool,
    /// m_bShowScan: what is known of the chosen blip is to be shown.
    pub scanned: bool,
    pub info: Info,
    /// Points, and lines from the top.
    pub font: u8,
    pub scroll: u8,
}

/// The size of the letters at first, and again once somebody makes them as small as nothing.
const FONT: u8 = 7;
/// The info pane's size (sc_ScanInfoBase.png).
const INFO_PX: [i32; 2] = [188, 54];

impl Sensors {
    fn scan(d: &Desk<'_>) -> Scan {
        let range_ft = d.ship.works.sensor_range();
        Scan { range_ft, blips: scope::target(d, range_ft).into_iter().collect() }
    }

    /// The info pane with its lower or upper left corner as the half says, and DrawInfo's words on it (OpenShoresMain@063e763 src/lib/atom/parts/dpstation.cpp:597-629).
    fn paint_info(&mut self, d: &Desk<'_>, on: &mut Pane) {
        let y = if self.info == Info::Upper { 0 } else { on.h() - (INFO_PX[1] + 8) };
        on.game_picture([14, y], "sc_ScanInfoBase.png");
        let lines = d.sees.target.as_ref().map_or(vec![], |t| t.lines());
        // The last line rather than nothing.
        self.scroll = self.scroll.min(lines.len().saturating_sub(1) as u8);
        // Two pixels free all round, and eight more on the right for the buttons.
        let r = Rect::new(14 + 2, y + 2, INFO_PX[0] - 13, INFO_PX[1] - 4);
        on.text(r, Lies::TOP_LEFT.wrapped(), &lines[usize::from(self.scroll)..].join("\n"), Type::points(self.font.into()), [192; 3]);
    }
}

impl Panel for Sensors {
    type Press = Press;
    const BASE: &'static str = "sc_Console.bmp";

    fn new(_d: &Desk<'_>) -> Sensors {
        Sensors { scope: Scope::new(), vehicles: true, scanned: false, info: Info::None, font: FONT, scroll: 0 }
    }
    fn areas(&self) -> Vec<&'static [Area<Press>]> {
        match self.info {
            Info::Upper => vec![INFO_UP],
            Info::Lower => vec![INFO_DOWN],
            Info::None => vec![NO_INFO],
        }
    }
    fn keys() -> &'static [(&'static str, Press)] {
        // s_SensorConsoleDefaults, dpstationsensor.cpp:36-171. Those the game leaves without a key have no name.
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
            ("sensorsPower", Press::PowerToggle),
            ("lockOn", Press::LockOn),
            ("unlock", Press::UnlockAll),
            ("scan", Press::Scan),
        ]
    }
    fn press(&mut self, d: &mut Desk<'_>, hit: Hit<Press>) -> Result<(), SohError> {
        if d.ship.power.is_new {
            return Ok(());
        }
        let s = &mut self.scope;
        let flip = |b: &mut bool| *b = !*b;
        match hit.does {
            Press::CloseInfoPane => self.scanned = false,
            Press::FontLarger => self.font = self.font.wrapping_add(1),
            Press::FontSmaller => self.font = self.font.wrapping_sub(1),
            Press::ScrollUp => self.scroll = self.scroll.wrapping_add(1),
            Press::ScrollDown => self.scroll = self.scroll.saturating_sub(1),
            Press::LockOn => {
                if s.chosen.is_some() {
                    d.ship.lock_on(true);
                }
            }
            Press::UnlockAll => {
                if d.ship.works.locked {
                    d.ship.unlock();
                    s.chosen = None;
                }
            }
            Press::Scan => self.scanned ^= s.chosen.is_some(),
            Press::PowerToggle => {
                let on = d.ship.works.sensors_on;
                d.ship.turn_sensors(!on);
            }
            Press::ShipsToggle => flip(&mut s.ships),
            Press::StationsToggle => flip(&mut s.stations),
            Press::VehiclesToggle => flip(&mut self.vehicles),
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
            Press::DisplayScreen => {
                if let Some(at) = hit.place.filter(|at| in_screen(*at)) {
                    s.choose(d, SCREEN_PX, &Sensors::scan(d), at);
                    self.scanned = false;
                }
            }
        }
        Ok(())
    }
    fn paint(&mut self, d: &Desk<'_>, to: &mut Screen) -> Result<(), SohError> {
        if self.font == 0 {
            self.font = FONT;
        }
        if d.sees.target.is_none() {
            // In the game it stays chosen; here the user took the ship away.
            self.scope.chosen = None;
        }
        self.scope.keep_up(&Sensors::scan(d));
        let s = &self.scope;
        put_switch(to, [4, 107], s.ships, ["sc_ShipsOn.bmp", "sc_ShipsOff.bmp"]);
        put_switch(to, [4, 90], s.stations, ["sc_StarbasesOn.bmp", "sc_StarbasesOff.bmp"]);
        put_switch(to, [4, 73], self.vehicles, ["sc_VehiclesOn.bmp", "sc_VehiclesOff.bmp"]);
        put_switch(to, [4, 56], s.cities, ["sc_CitiesOn.bmp", "sc_CitiesOff.bmp"]);
        put_switch(to, [4, 39], s.planets, ["sc_PlanetsOn.bmp", "sc_PlanetsOff.bmp"]);
        put_switch(to, [4, 22], s.stars, ["sc_StarsOn.bmp", "sc_StarsOff.bmp"]);
        let on = d.ship.works.sensors_on;
        put_switch(to, [4, 4], on, ["ec_PowerOn.bmp", "ec_PowerOff.bmp"]);

        let mut screen = Pane::new(SCREEN_PX[0], SCREEN_PX[1], DARK);
        let chosen_at = s.paint(d, &mut screen, &Sensors::scan(d), Words::Beside(None));
        screen.game_picture([0, 0], "sc_ScreenFrame.png");
        self.info = Info::None;
        if s.chosen.is_some() {
            screen.game_picture([218, 0], "sc_LockOn.bmp");
            screen.game_picture([207, 0], "sc_Scan.bmp");
            if self.scanned {
                // In the half the blip isn't in. One that isn't drawn counts as in the upper.
                self.info = if chosen_at.is_some_and(|p| p[1] >= SCREEN_PX[1] / 2) { Info::Upper } else { Info::Lower };
                self.paint_info(d, &mut screen);
            }
        }
        if scope::locked(d) {
            screen.game_picture([218, 11], "sc_UnlockAll.bmp");
        }
        to.put(SCREEN_AT[0], SCREEN_AT[1], &screen);

        // Over the screen's corner, so after it.
        put_switch(to, [22, 4], on, ["ec_StatusLightGreen.bmp", "ec_StatusLightOff.bmp"]);
        if self.info != Info::Upper {
            put_stances(to, &self.scope);
        }
        Ok(())
    }
    fn marks(&self, d: &Desk<'_>) -> Vec<Mark> {
        if scope::target_seen(d.ship, d.sees, d.ship.works.sensor_range()) { super::marks::lock(d) } else { vec![] }
    }
}
