// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The engineer's panel: the plant and the drive with the skews that wander, the FTL drives, the capacitor and the fuel (OpenShoresMain@063e763 src/lib/atom/parts/dpstationengineer.cpp: painting :325-841, controls :926-1241). It starts the
//! plant, so it is written before all others.

use super::hits::{area, Area, Hit};
use super::marks::Mark;
use super::{Desk, Panel};
use crate::checks::data::{is_warp_ftl_drive_module, is_wormhole_ftl_drive_module, sys};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::preview::crew::dice::Dice;
use crate::preview::works::{ftl, Drive, Ftl, FtlPower, SysId};
use crate::render::pane::{rounded, solid, Pane, Rect, Rgb8, Screen};

/// Its controls, by the game's names (CI_...).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    FtlOnOff,
    FtlSettingToggle,
    FtlCommit,
    FtlSelect,
    GravityDriveOnOffHold,
    /// These two are by key alone.
    GravityDriveOnOff,
    GravityDriveHold,
    TurnRateSkewNP,
    TurnRateSkewNN,
    TurnRateSkewPP,
    TurnRateSkewPN,
    TurnRateSkewHold,
    AccelSkewN,
    AccelSkewP,
    AccelSkewHold,
    PowerPlantOnOff,
    PowerPlantSkewP,
    PowerPlantSkewN,
    PowerPlantSkewHold,
}

/// OpenShoresMain@063e763 src/lib/atom/parts/dpstationengineer.cpp:1258-1281.
const AREAS: &[Area<Press>] = &[
    area(Press::FtlOnOff, [219, 108, 16, 16]),
    area(Press::FtlSettingToggle, [177, 108, 16, 16]),
    area(Press::FtlCommit, [177, 4, 11, 11]),
    area(Press::FtlSelect, [241, 4, 6, 10]),
    area(Press::GravityDriveOnOffHold, [156, 90, 16, 16]),
    area(Press::TurnRateSkewNP, [55, 116, 5, 5]),
    area(Press::TurnRateSkewNN, [55, 68, 5, 5]),
    area(Press::TurnRateSkewPP, [7, 116, 5, 5]),
    area(Press::TurnRateSkewPN, [7, 68, 5, 5]),
    area(Press::TurnRateSkewHold, [13, 74, 41, 41]),
    area(Press::AccelSkewN, [113, 65, 11, 3]),
    area(Press::AccelSkewP, [95, 65, 11, 3]),
    area(Press::AccelSkewHold, [68, 70, 83, 51]),
    area(Press::PowerPlantOnOff, [156, 13, 16, 16]),
    area(Press::PowerPlantSkewP, [5, 31, 5, 9]),
    area(Press::PowerPlantSkewN, [5, 11, 5, 9]),
    area(Press::PowerPlantSkewHold, [12, 7, 139, 34]),
];

/// How long a skew the engineer sets stays, in seconds, and by how much a press changes it.
const LASTS: u8 = 5;
const STEP: i8 = 4;

/// The graph of a skew, a place a step, **the newest first** (m_chLastAccelSkew, m_chLastPowerPlantSkew). The game moves it on by a pixel a picture.
#[derive(Clone, PartialEq, Debug)]
pub struct Graph<const N: usize> {
    at: [i8; N],
    begun: bool,
}

impl<const N: usize> Graph<N> {
    const EMPTY: Graph<N> = Graph { at: [0; N], begun: false };

    /// LogAccelSkew, LogPowerPlantSkew. The first fills the graph with a past of its own: by dice, up to 2 a place, within `most` (dpstationengineer.cpp:1287-1346).
    fn log(&mut self, skew: i8, most: i8, dice: &mut Dice) {
        self.at.copy_within(..N - 1, 1);
        self.at[0] = skew;
        if !self.begun {
            self.begun = true;
            for i in 1..N {
                self.at[i] = (i32::from(self.at[i - 1]) + dice.roll(1, 5, -3)).clamp(-i32::from(most), i32::from(most)) as i8;
            }
        }
    }
}

/// The panel of one station.
#[derive(Clone, Debug)]
pub struct Engineer {
    /// m_WhichFTL: the drive its FTL controls are for. It begins as the station itself, whose module may be a drive; None where that isn't one, and then its FTL half is blank.
    pub drive: Option<PartId>,
    acceleration: Graph<51>,
    plant: Graph<137>,
    /// The drive and its commit as the picture of the charge last had them: it is put anew when one of them changes and not when the drive's polarity does, so that shows a second later.
    charge: Option<(Option<PartId>, u8)>,
    /// For the graphs' past alone, so that a picture changes nothing in the ship.
    dice: Dice,
}

const WORM_UP: [&str; 6] = ["ec_WormPrecharge1.bmp", "ec_WormPrecharge2.bmp", "ec_WormPrecharge3.bmp", "ec_WormPrecharge4.bmp", "ec_WormPrecharge5.bmp", "ec_WormPrecharge6.bmp"];
const WORM_N_UP: [&str; 6] = ["ec_WormNPrecharge1.bmp", "ec_WormNPrecharge2.bmp", "ec_WormNPrecharge3.bmp", "ec_WormNPrecharge4.bmp", "ec_WormNPrecharge5.bmp", "ec_WormNPrecharge6.bmp"];
const WARP_UP: [&str; 6] = ["ec_WarpPrecharge1.bmp", "ec_WarpPrecharge2.bmp", "ec_WarpPrecharge3.bmp", "ec_WarpPrecharge4.bmp", "ec_WarpPrecharge5.bmp", "ec_WarpPrecharge6.bmp"];
const WORM_DOWN: [&str; 6] = ["ec_WormDischarge1.bmp", "ec_WormDischarge2.bmp", "ec_WormDischarge3.bmp", "ec_WormDischarge4.bmp", "ec_WormDischarge5.bmp", "ec_WormDischarge6.bmp"];
const WORM_N_DOWN: [&str; 6] = ["ec_WormNDischarge1.bmp", "ec_WormNDischarge2.bmp", "ec_WormNDischarge3.bmp", "ec_WormNDischarge4.bmp", "ec_WormNDischarge5.bmp", "ec_WormNDischarge6.bmp"];
const WARP_DOWN: [&str; 6] = ["ec_WarpDischarge1.bmp", "ec_WarpDischarge2.bmp", "ec_WarpDischarge3.bmp", "ec_WarpDischarge4.bmp", "ec_WarpDischarge5.bmp", "ec_WarpDischarge6.bmp"];

/// What a drive's charge is drawn with: at rest, as it charges, charged (by its commit's rest in 3) and as it discharges.
struct Charge {
    rest: &'static str,
    up: &'static [&'static str; 6],
    full: [&'static str; 3],
    down: &'static [&'static str; 6],
}
/// A wormhole drive's at polarity +, and at both others.
const WORM: Charge = Charge { rest: "ec_WormDormant.bmp", up: &WORM_UP, full: ["ec_WormCharged.bmp", "ec_WormCharged2.bmp", "ec_WormCharged3.bmp"], down: &WORM_DOWN };
const WORM_N: Charge = Charge { rest: "ec_WormDormant.bmp", up: &WORM_N_UP, full: ["ec_WormNCharged1.bmp", "ec_WormNCharged2.bmp", "ec_WormNCharged3.bmp"], down: &WORM_N_DOWN };
const WARP: Charge = Charge { rest: "ec_WarpDormant.bmp", up: &WARP_UP, full: ["ec_WarpCharged1.bmp", "ec_WarpCharged2.bmp", "ec_WarpCharged3.bmp"], down: &WARP_DOWN };

impl Charge {
    fn picture(&self, commit: u8) -> &'static str {
        match commit {
            ftl::DORMANT | ftl::DISCHARGED.. => self.rest,
            ..ftl::CHARGED_BEGIN => self.up[usize::from(commit) - 1],
            ftl::DISCHARGE_1.. => self.down[usize::from(commit - ftl::DISCHARGE_1)],
            _ => self.full[usize::from(commit % 3)],
        }
    }
}

/// The setting's button: polarity, or the warp factor, counted from 1.
fn setting_picture(module: u16, setting: u8) -> &'static str {
    const FACTORS: [&str; 9] = ["ec_Warp1.png", "ec_Warp2.png", "ec_Warp3.png", "ec_Warp4.png", "ec_Warp5.png", "ec_Warp6.png", "ec_Warp7.png", "ec_Warp8.png", "ec_Warp9.png"];
    if is_wormhole_ftl_drive_module(module) {
        ["ec_WormChargePositive.bmp", "ec_WormChargeNegative.bmp"].get(usize::from(setting)).copied().unwrap_or("ec_WormChargeNeutral.bmp")
    } else if is_warp_ftl_drive_module(module) {
        FACTORS.get(usize::from(setting)).copied().unwrap_or("ac_Blank16x16.bmp")
    } else {
        "ac_Blank16x16.bmp"
    }
}

/// The fuel's bar, `percent` of 56 pixels, rounded up: blue, yellow up to 16 of them, red up to 6.
pub(super) fn fuel_bar(percent: u8) -> Pane {
    const WIDE: i32 = 56;
    let mut p = Pane::new(WIDE, 4, [0; 3]);
    let to = (WIDE * i32::from(percent) + 99) / 100;
    let color: Rgb8 = match to {
        17.. => [84, 209, 255],
        7.. => [255, 245, 84],
        _ => [255, 72, 72],
    };
    p.fill(Rect::new(0, 0, to, 4), solid(color));
    p
}

/// The capacitor's bar, a pixel a percent, in the color of its trend, and what a jump takes under it in violet.
fn capacitor_bar(percent: u8, trend: i8, jump: i32) -> Pane {
    let mut p = Pane::new(100, 5, [0; 3]);
    p.fill(Rect::new(0, 2, jump, 3), solid([128, 0, 255]));
    let color = match trend {
        1.. => [0, 255, 0],
        0 => [255, 202, 0],
        _ => [255, 0, 0],
    };
    p.fill(Rect::new(0, 0, percent.into(), 3), solid(color));
    p
}

/// The turn rate's skew as a spot of 3 by 3 round its place (dpstationengineer.cpp:806-828): 28 pixels from the middle at 28 both ways.
fn turn_picture(skew: [i8; 2]) -> Pane {
    let mut p = Pane::of_picture("ec_TurnRateSkew.bmp");
    let [x, y] = skew.map(f64::from);
    let long = x.hypot(y);
    let longest = 39.597979746446661_f64;
    let share = if long > 0.0 { long / longest * 28.0 / long } else { 0.0 };
    let at = [28 + rounded(x * share), 28 + rounded(y * share)];
    for dy in -1..=1_i32 {
        for dx in -1..=1_i32 {
            let level = [255, 192, 128][(dx.abs() + dy.abs()) as usize];
            p.dot([at[0] + dx, at[1] + dy], [level, level, 0, 255]);
        }
    }
    p
}

impl Engineer {
    fn module(&self, d: &Desk<'_>) -> Option<u16> {
        self.drive.and_then(|which| d.ship.works.system_of(SysId { system: sys::FTL_DRIVE, which })).map(|s| s.module)
    }

    fn state(&self, d: &Desk<'_>) -> Ftl {
        self.drive.and_then(|id| d.ship.works.ftl.get(&id)).copied().unwrap_or_default()
    }

    /// The buttons, the charge and the selector of the FTL drive (dpstationengineer.cpp:422-742).
    fn paint_ftl(&mut self, d: &Desk<'_>, to: &mut Screen) {
        const BLANK: &str = "ac_Blank16x16.bmp";
        let (module, state) = (self.module(d), self.state(d));
        let [button, light] = match (module, state.power) {
            (None, _) => [BLANK; 2],
            (_, FtlPower::Off) => ["ec_PowerOff.bmp", "ec_StatusLightOff.bmp"],
            (_, FtlPower::Warming) => ["ec_PowerOn.bmp", if state.commit & 1 == 1 { "ec_StatusLightYellowDim.bmp" } else { "ec_StatusLightYellow.bmp" }],
            (_, FtlPower::On) => ["ec_PowerOn.bmp", "ec_StatusLightGreen.bmp"],
        };
        to.put_picture(219, 108, button);
        to.put_picture(237, 109, light);
        to.put_picture(177, 108, setting_picture(module.unwrap_or(0), state.setting));

        let ready = self.drive.is_some_and(|id| d.ship.can_engage(id, d.now));
        to.put_picture(177, 4, if ready { "ec_FTLFuelOn.bmp" } else { "ec_FTLFuelOff.bmp" });
        let of = &d.ship.works.of;
        to.put_picture(241, 4, if of.warp.is_some() && of.wormhole.is_some() { "ec_FTLSelect.png" } else { "ec_FTLSelectBlack.png" });

        let now = Some((self.drive, state.commit));
        if self.charge != now {
            self.charge = now;
            let look = match module {
                Some(m) if is_wormhole_ftl_drive_module(m) => Some(if state.setting == 0 { WORM } else { WORM_N }),
                Some(m) if is_warp_ftl_drive_module(m) => Some(WARP),
                _ => None,
            };
            let commit = if state.power == FtlPower::On { state.commit } else { ftl::DORMANT };
            to.put_picture(177, 18, look.map_or("ec_FTLBlank.png", |l| l.picture(commit)));
        }
    }
}

impl Panel for Engineer {
    type Press = Press;
    const BASE: &'static str = "ec_Console.bmp";

    fn new(d: &Desk<'_>) -> Engineer {
        // AttemptConsoleEntry answers the console's own part id, and that is `whichFTL` (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1484 on).
        // A command seat is none, and begins on the warp drive, or else on the one that makes wormholes (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:7137-7139).
        let of = &d.ship.works.of;
        let drive = Some(d.station).filter(|id| d.ship.works.ftl.contains_key(id)).or(of.warp.or(of.wormhole).filter(|_| d.is_command_seat()));
        Engineer { drive, acceleration: Graph::EMPTY, plant: Graph::EMPTY, charge: None, dice: Dice::seeded(d.station.0.into()) }
    }
    fn areas(&self) -> Vec<&'static [Area<Press>]> {
        vec![AREAS]
    }
    fn keys() -> &'static [(&'static str, Press)] {
        // dpstationengineer.cpp:31-108.
        &[
            ("ftlPower", Press::FtlOnOff),
            ("ftlSetting", Press::FtlSettingToggle),
            ("ftlEngage", Press::FtlCommit),
            ("ftlSelect", Press::FtlSelect),
            ("drive", Press::GravityDriveOnOff),
            ("driveHold", Press::GravityDriveHold),
            ("turnTuneUp", Press::TurnRateSkewPP),
            ("turnTuneDown", Press::TurnRateSkewNN),
            ("turnTuneLeft", Press::TurnRateSkewPN),
            ("turnTuneRight", Press::TurnRateSkewNP),
            ("turnTuneHold", Press::TurnRateSkewHold),
            ("accelerationTuneLeft", Press::AccelSkewP),
            ("accelerationTuneRight", Press::AccelSkewN),
            ("accelerationTuneHold", Press::AccelSkewHold),
            ("plant", Press::PowerPlantOnOff),
            ("plantTuneUp", Press::PowerPlantSkewP),
            ("plantTuneDown", Press::PowerPlantSkewN),
            ("plantTuneHold", Press::PowerPlantSkewHold),
        ]
    }

    fn press(&mut self, d: &mut Desk<'_>, hit: Hit<Press>) -> Result<(), SohError> {
        let ship = &mut *d.ship;
        // On a ship that is new the plant alone answers, and once it runs the drive's switch.
        let answers = match hit.does {
            Press::PowerPlantOnOff | Press::PowerPlantSkewP | Press::PowerPlantSkewN | Press::PowerPlantSkewHold => true,
            Press::GravityDriveOnOffHold | Press::GravityDriveOnOff => !ship.power.is_new || ship.power.plant_on,
            _ => !ship.power.is_new,
        };
        if !answers {
            return Ok(());
        }
        match hit.does {
            Press::PowerPlantOnOff => ship.turn_plant(!ship.power.plant_on),
            Press::GravityDriveOnOffHold => ship.set_drive(match ship.works.drive {
                Drive::Off => Drive::On,
                Drive::On if !ship.works.of.station => Drive::Hold,
                _ => Drive::Off,
            }),
            Press::GravityDriveOnOff => ship.set_drive(if ship.works.drive == Drive::Off { Drive::On } else { Drive::Off }),
            Press::GravityDriveHold => match ship.works.drive {
                Drive::On if !ship.works.of.station => ship.set_drive(Drive::Hold),
                Drive::Hold => ship.set_drive(Drive::On),
                _ => {}
            },
            Press::FtlSelect => {
                if let (Some(warp), Some(wormhole)) = (ship.works.of.warp, ship.works.of.wormhole) {
                    self.drive = Some(if self.drive == Some(warp) { wormhole } else { warp });
                }
            }
            Press::FtlCommit | Press::FtlSettingToggle | Press::FtlOnOff => {
                let Some(drive) = self.drive else { return Ok(()) };
                let state = ship.works.ftl.get(&drive).copied().unwrap_or_default();
                match hit.does {
                    Press::FtlCommit => ship.engage_ftl(drive, d.now),
                    // Past the most it can have it is 0 again.
                    Press::FtlSettingToggle => ship.set_ftl(drive, state.setting.wrapping_add(1)),
                    _ => ship.turn_ftl(drive, state.power == FtlPower::Off, d.now),
                }
            }
            // P lessens and N adds: P is the side it is drawn on.
            Press::TurnRateSkewPP => ship.skew_turns([-STEP, -STEP], LASTS),
            Press::TurnRateSkewPN => ship.skew_turns([-STEP, STEP], LASTS),
            Press::TurnRateSkewNP => ship.skew_turns([STEP, -STEP], LASTS),
            Press::TurnRateSkewNN => ship.skew_turns([STEP, STEP], LASTS),
            Press::TurnRateSkewHold => ship.skew_turns([0, 0], LASTS),
            Press::AccelSkewP => ship.skew_acceleration(-STEP, LASTS),
            Press::AccelSkewN => ship.skew_acceleration(STEP, LASTS),
            Press::AccelSkewHold => ship.skew_acceleration(0, LASTS),
            Press::PowerPlantSkewP => ship.skew_plant(-STEP, LASTS),
            Press::PowerPlantSkewN => ship.skew_plant(STEP, LASTS),
            Press::PowerPlantSkewHold => ship.skew_plant(0, LASTS),
        }
        Ok(())
    }

    fn paint(&mut self, d: &Desk<'_>, to: &mut Screen) -> Result<(), SohError> {
        let (power, w) = (&d.ship.power, &d.ship.works);
        let [button, light] = if power.plant_on { ["ec_PowerOn.bmp", "ec_StatusLightGreen.bmp"] } else { ["ec_PowerOff.bmp", "ec_StatusLightOff.bmp"] };
        to.put_picture(156, 13, button);
        to.put_picture(157, 32, light);
        let [button, light] = match w.drive {
            Drive::On => ["ec_PowerOn.bmp", "ec_StatusLightGreen.bmp"],
            Drive::Hold => ["ec_PowerPark.bmp", "ec_StatusLightPurple.bmp"],
            Drive::Off => ["ec_PowerOff.bmp", "ec_StatusLightOff.bmp"],
        };
        to.put_picture(156, 90, button);
        to.put_picture(157, 109, light);

        self.paint_ftl(d, to);

        to.put(6, 54, &fuel_bar(w.percent_of_fuel()));
        // Percent(quint32, quint32) of what the drive takes at its setting; a module that is no drive's has -1, which is nothing.
        let most = w.of.capacitor_max as u32;
        let jump = match self.drive {
            Some(id) if most > 0 => (w.power_to_engage(id, self.state(d).setting) as u32 as f32 / most as f32 * 100.0).round() as i32,
            _ => 0,
        };
        to.put(70, 53, &capacitor_bar(w.percent_of_capacitor(power.capacitor), w.trend, jump));

        // What is off keeps the graphs as they were.
        if w.drive != Drive::Off {
            self.acceleration.log(w.acceleration_skew.at, 40, &mut self.dice);
            to.put(5, 66, &turn_picture(w.turn_skew));
            let mut p = Pane::of_picture("ec_AccelSkew.bmp");
            self.acceleration.at.iter().enumerate().for_each(|(i, x)| p.dot([41 + i32::from(*x), 50 - i as i32], [0, 255, 0, 255]));
            to.put(68, 70, &p);
        }
        if power.plant_on {
            self.plant.log(w.plant_skew.at, 16, &mut self.dice);
            let mut p = Pane::of_picture("ec_VAccelSkew.bmp");
            self.plant.at.iter().enumerate().for_each(|(i, y)| p.dot([i as i32, 17 + i32::from(*y)], [255, 0, 0, 255]));
            to.put(13, 8, &p);
        }
        Ok(())
    }

    fn marks(&self, _d: &Desk<'_>) -> Vec<Mark> {
        vec![]
    }

    /// Another station may have painted the picture by the time this one is sat at again.
    fn left(&mut self) {
        self.charge = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bars_round_up_and_change_color_by_their_length() {
        let ends = |p: &Pane| (0..p.w()).take_while(|x| p.pixel([*x, 0]) != Some([0; 3])).count();
        let fuel = |x| (ends(&fuel_bar(x)), fuel_bar(x).pixel([0, 0]));
        assert_eq!([fuel(0), fuel(1), fuel(11)], [(0, Some([0; 3])), (1, Some([255, 72, 72])), (7, Some([255, 245, 84]))]);
        assert_eq!([fuel(29), fuel(100)], [(17, Some([84, 209, 255])), (56, Some([84, 209, 255]))]);
        // The jump shows two rows under the charge, and past its end in all three of its own.
        let p = capacitor_bar(40, -1, 60);
        assert_eq!([p.pixel([10, 2]), p.pixel([10, 3]), p.pixel([50, 1]), p.pixel([50, 2])], [Some([255, 0, 0]), Some([128, 0, 255]), Some([0; 3]), Some([128, 0, 255])]);
    }

    #[test]
    fn a_charge_goes_through_its_pictures() {
        let at = |commit| WARP.picture(commit);
        assert_eq!([at(0), at(1), at(6), at(7)], ["ec_WarpDormant.bmp", "ec_WarpPrecharge1.bmp", "ec_WarpPrecharge6.bmp", "ec_WarpCharged2.bmp"]);
        assert_eq!([at(56), at(57), at(62), at(63)], ["ec_WarpCharged3.bmp", "ec_WarpDischarge1.bmp", "ec_WarpDischarge6.bmp", "ec_WarpDormant.bmp"]);
    }

    #[test]
    fn a_graph_moves_on_by_one_and_begins_with_a_past() {
        let (mut g, mut dice) = (Graph::<4>::EMPTY, Dice::given(vec![2, 2, -1]));
        g.log(15, 16, &mut dice);
        assert_eq!(g.at, [15, 16, 16, 15]);
        g.log(3, 16, &mut dice);
        assert_eq!(g.at, [3, 15, 16, 16]);
    }

    /// Two engineer's stations share one picture, and each puts its drive's charge on it only when that is another than it put last.
    #[test]
    fn one_who_sits_down_again_has_the_charge_painted_anew() {
        let mut e = Engineer { drive: Some(PartId(7)), acceleration: Graph::EMPTY, plant: Graph::EMPTY, charge: Some((Some(PartId(7)), 0)), dice: Dice::seeded(7) };
        Panel::left(&mut e);
        assert_eq!(e.charge, None);
    }
}
