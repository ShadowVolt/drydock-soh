// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The helm: the flight instruments, throttle, lights, gear and drives (OpenShoresMain@063e763 src/lib/atom/parts/dpstationhelm.cpp: painting :515-1280, controls :1344-2364) and the head-up display (:2447-2456; RenderAircraftHud,
//! OpenShoresMain@063e763 src/lib/graphics/augleffects.cpp:2285-2700). Capturing a ship (:2464-2750) is left out. What steers while a key is held isn't here but in preview/helm.rs.

use super::hits::{area, Area, Hit};
use super::marks::{upright, Ends, From, Ink, Mark, Sign, What};
use super::{scope, Desk, Panel};
use crate::checks::data::{cid, is_warp_ftl_drive_module, is_wormhole_ftl_drive_module, sys};
use crate::checks::report::design_extents;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::js::jsmath::{cos, sin};
use crate::preview::crew::dice::Dice;
use crate::preview::given::{Ms, DEG2RAD};
use crate::preview::instruments::{arrives_in, instruments, plain};
use crate::preview::ship::Ship;
use crate::preview::works::{ftl, Drive, Ftl, FtlPower, SysId};
use crate::render::pane::{cut, solid, Pane, Rect, Rgb8, Screen};
use crate::render::sampler::game_image;
use crate::vec3::Vec3;
use std::f64::consts::PI;

/// Its controls, by the game's names (CI_...).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    HeadlightOnOff,
    NavLightsOnOff,
    BeaconsOnOff,
    StrobesOnOff,
    GearUpDown,
    PowerPlantOnOff,
    GravityDriveOnOffHold,
    MooringsOnOff,
    AllStop,
    /// CI_Throttle0 to 10 and CI_ThrottleNeg1 to 10.
    Throttle(i8),
    CloseHullDoors,
    ModeCycle,
    FtlEngage,
    FtlSelect,
    FtlSettingUp,
    FtlSettingDown,
    ThrottleUp,
    ThrottleDown,
    GravityDriveOnOff,
    GravityDriveHold,
    DoorRemote,
}

/// OpenShoresMain@063e763 src/lib/atom/parts/dpstationhelm.cpp:2380-2417.
const AREAS: &[Area<Press>] = &[
    area(Press::HeadlightOnOff, [146, 99, 16, 7]),
    area(Press::NavLightsOnOff, [146, 90, 16, 7]),
    area(Press::BeaconsOnOff, [164, 99, 16, 7]),
    area(Press::StrobesOnOff, [164, 90, 16, 7]),
    area(Press::GearUpDown, [236, 72, 16, 16]),
    area(Press::PowerPlantOnOff, [218, 90, 16, 16]),
    area(Press::GravityDriveOnOffHold, [236, 90, 16, 16]),
    area(Press::MooringsOnOff, [236, 108, 16, 16]),
    area(Press::AllStop, [4, 99, 8, 8]),
    area(Press::Throttle(0), [14, 100, 10, 3]),
    area(Press::Throttle(1), [14, 103, 10, 2]),
    area(Press::Throttle(2), [14, 105, 10, 2]),
    area(Press::Throttle(3), [14, 107, 10, 2]),
    area(Press::Throttle(4), [14, 109, 10, 2]),
    area(Press::Throttle(5), [14, 111, 10, 2]),
    area(Press::Throttle(6), [14, 113, 10, 2]),
    area(Press::Throttle(7), [14, 115, 10, 2]),
    area(Press::Throttle(8), [14, 117, 10, 2]),
    area(Press::Throttle(9), [14, 119, 10, 2]),
    area(Press::Throttle(10), [14, 121, 10, 2]),
    area(Press::Throttle(-1), [14, 98, 10, 2]),
    area(Press::Throttle(-2), [14, 96, 10, 2]),
    area(Press::Throttle(-3), [14, 94, 10, 2]),
    area(Press::Throttle(-4), [14, 92, 10, 2]),
    area(Press::Throttle(-5), [14, 90, 10, 2]),
    area(Press::Throttle(-6), [14, 88, 10, 2]),
    area(Press::Throttle(-7), [14, 86, 10, 2]),
    area(Press::Throttle(-8), [14, 84, 10, 2]),
    area(Press::Throttle(-9), [14, 82, 10, 2]),
    area(Press::Throttle(-10), [14, 80, 10, 2]),
    area(Press::CloseHullDoors, [182, 90, 16, 16]),
    area(Press::ModeCycle, [160, 68, 16, 16]),
    area(Press::FtlEngage, [211, 108, 16, 16]),
    area(Press::FtlSelect, [204, 111, 6, 10]),
    area(Press::FtlSettingUp, [227, 116, 8, 8]),
    area(Press::FtlSettingDown, [227, 108, 8, 8]),
];

// What the needles and the display show is worked out in preview/instruments.rs, by the reference this panel is set to.
pub use crate::preview::instruments::{Instruments, Reference};

/// The panel of one station.
#[derive(Clone, Debug)]
pub struct Helm {
    pub by: Reference,
    /// m_WhichFTL: the warp drive to begin with, else the one that makes wormholes.
    pub drive: Option<PartId>,
    /// As the needles were last drawn, which the head-up display shows too: a height by whole feet, pitch and roll together and the heading by steps of more than a degree (dpstationhelm.cpp:656, :751, :858). None until the
    /// first painting since the user sat down, and then every needle is drawn.
    pub shown: Option<Instruments>,
    /// The middle of the box round the ship.
    middle: Vec3,
    /// What the needles jump by without a reference.
    dice: Dice,
}

/// Every instrument with needles is so many pixels wide and high, and turns about this one.
const FACE_PX: i32 = 77;
const MIDDLE_PX: i32 = 38;

impl Helm {
    fn module(&self, ship: &Ship) -> u16 {
        self.drive.and_then(|which| ship.works.system_of(SysId { system: sys::FTL_DRIVE, which })).map_or(0, |s| s.module)
    }

    /// The needles as they stand after a step, and which of the three are drawn anew: height, attitude, compass.
    fn moved(&mut self, d: &Desk<'_>) -> (Instruments, [bool; 3]) {
        // What the constructor leaves in them: values that nothing is near (dpstationhelm.cpp:352-356).
        let before = self.shown.unwrap_or(Instruments { altitude: -123.456, pitch: 9999.0, roll: 9999.0, heading: 9999.0, ..Instruments::default() });
        let now = instruments(d.ship, d.outside, &self.middle, self.by).unwrap_or_else(|| {
            // They wander noticeably: by up to 1,230 ft and 10 degrees a step.
            let mut throw = || f64::from(self.dice.roll(1, 21, -11));
            Instruments {
                by: Reference::Sector,
                altitude: before.altitude + throw() * 123.0,
                pitch: before.pitch + throw() * DEG2RAD,
                roll: before.roll + throw() * DEG2RAD,
                heading: before.heading + throw() * DEG2RAD,
                ..plain(d.ship, d.outside)
            }
        });
        let apart = |a: f64, b: f64| (a - b).abs() / DEG2RAD > 1.0;
        let anew = [cut(now.altitude) != cut(before.altitude), apart(now.pitch, before.pitch) || apart(now.roll, before.roll), apart(now.heading, before.heading)];
        let mut shown = now;
        if !anew[0] {
            shown.altitude = before.altitude;
        }
        if !anew[1] {
            (shown.pitch, shown.roll) = (before.pitch, before.roll);
        }
        if !anew[2] {
            shown.heading = before.heading;
        }
        self.shown = Some(shown);
        (shown, anew)
    }

    /// The lights, switches, bars and the FTL drive's buttons (dpstationhelm.cpp:948-1274).
    fn paint_switches(&self, d: &Desk<'_>, to: &mut Screen) {
        let (ship, w) = (&*d.ship, &d.ship.works);
        let lights = &w.lights;
        for (x, y, on, [lit, dark]) in [
            (146, 99, lights.head, ["pc_LightOn.bmp", "pc_LightOff.bmp"]),
            (146, 90, lights.navigation, ["pc_NavLightOn.bmp", "pc_NavLightOff.bmp"]),
            (164, 99, lights.beacons, ["pc_BeaconOn.bmp", "pc_BeaconOff.bmp"]),
            (164, 90, lights.strobes, ["pc_StrobeOn.bmp", "pc_StrobeOff.bmp"]),
            (182, 90, ship.any_hull_door_open(), ["pc_HullDoorsUnlockedO.png", "pc_HullDoorsUnlocked.png"]),
            (218, 90, ship.power.plant_on, ["pc_PowerPlantOn.bmp", "pc_PowerPlantOff.bmp"]),
            (236, 108, w.moored, ["pc_Moored.bmp", "pc_Unmoored.bmp"]),
        ] {
            to.put_picture(x, y, if on { lit } else { dark });
        }
        to.put_picture(236, 90, match w.drive {
            Drive::On => "pc_ManeuverOn.bmp",
            Drive::Hold => "pc_ManeuverPark.bmp",
            Drive::Off => "pc_ManeuverOff.bmp",
        });
        to.put_picture(236, 72, match (ship.states.gear.is_empty(), ship.states.gear_down()) {
            (true, _) => "ac_Blank16x16.bmp",
            (_, true) => "pc_GearDown.png",
            (_, false) => "pc_GearUp.png",
        });

        let state = self.drive.and_then(|id| w.ftl.get(&id)).copied().unwrap_or_default();
        let jump = match self.drive {
            Some(id) if w.of.capacitor_max > 0.0 => (w.power_to_engage(id, state.setting) * CAPACITOR_PX as f32 / w.of.capacitor_max).ceil() as i32,
            _ => 0,
        };
        to.put(146, 110, &capacitor_bar(w.percent_of_capacitor(ship.power.capacitor), w.trend, jump));
        to.put(146, 120, &fuel_bar(w.percent_of_fuel()));

        let button = FtlButton::of(self.module(ship), &state);
        let mut p = Pane::of_picture(button.picture);
        if let Some(t) = button.over.and_then(game_image) {
            p.picture_in([0.0, 0.0, f64::from(p.w()), f64::from(p.h())], &t, false);
        }
        to.put(211, 108, &p);
        let works = self.drive.is_some_and(|id| ship.ftl_works(id));
        let [arrows, selector] = if !button.there {
            ["pc_FTLArrowsBlack.png", "pc_FTLSelectBlack.png"]
        } else {
            [
                if works && button.phase == Phase::Cold { "pc_FTLArrows.png" } else { "pc_FTLArrowsDim.png" },
                if works { "pc_FTLSelect.png" } else { "pc_FTLSelectOff.png" },
            ]
        };
        to.put_picture(227, 108, arrows);
        to.put_picture(204, 111, selector);
    }

    /// RenderAircraftHud (OpenShoresMain@063e763 src/lib/graphics/augleffects.cpp:2285-2777), in the middle of the view: only with charge in the capacitor, and at full strength, which the page takes down (`From::Hud`). It shows what
    /// the panel's needles stand at, and like them nothing before they were first drawn.
    fn hud(&self, d: &Desk<'_>) -> Vec<Mark> {
        match &self.shown {
            Some(i) if d.ship.power.on() => display(i, arrives_in(d.ship, d.outside)),
            _ => vec![],
        }
    }
}

/// How far an FTL drive is, as the helm is told of it (Tx and Rx, dpstationhelm.cpp:433-440, :478-485).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Cold,
    Charging,
    Hot,
    Discharging,
}

impl Phase {
    /// A drive that isn't on, or still warms up, is cold here.
    fn of(f: &Ftl) -> Phase {
        match f.commit {
            _ if f.power != FtlPower::On => Phase::Cold,
            ftl::DORMANT => Phase::Cold,
            ..ftl::CHARGED_BEGIN => Phase::Charging,
            ..=ftl::CHARGED_END => Phase::Hot,
            _ => Phase::Discharging,
        }
    }
}

struct FtlButton {
    phase: Phase,
    picture: &'static str,
    over: Option<&'static str>,
    /// Whether there are arrows and a selector beside it.
    there: bool,
}

impl FtlButton {
    /// Polarity or warp factor, lit while the drive is hot (dpstationhelm.cpp:1062-1213).
    fn of(module: u16, state: &Ftl) -> FtlButton {
        const LIT: [&str; 9] = ["pc_Warp1.png", "pc_Warp2.png", "pc_Warp3.png", "pc_Warp4.png", "pc_Warp5.png", "pc_Warp6.png", "pc_Warp7.png", "pc_Warp8.png", "pc_Warp9.png"];
        const DIM: [&str; 9] = ["ec_Warp1.png", "ec_Warp2.png", "ec_Warp3.png", "ec_Warp4.png", "ec_Warp5.png", "ec_Warp6.png", "ec_Warp7.png", "ec_Warp8.png", "ec_Warp9.png"];
        let phase = Phase::of(state);
        let (hot, k) = (phase == Phase::Hot, usize::from(state.setting));
        let picture = if is_wormhole_ftl_drive_module(module) {
            let of = if hot { ["pc_WormReady.bmp", "pc_WormNReady.bmp", "pc_WormIReady.bmp"] } else { ["pc_WormDormant.bmp", "pc_WormNDormant.bmp", "pc_WormIDormant.bmp"] };
            Some(of[k.min(2)])
        } else if is_warp_ftl_drive_module(module) {
            (if hot { LIT } else { DIM }).get(k).copied()
        } else {
            None
        };
        let over = match phase {
            Phase::Charging => Some("pc_FTLCharging.png"),
            Phase::Discharging => Some("pc_FTLDischarging.png"),
            _ => None,
        };
        FtlButton { phase, picture: picture.unwrap_or("ac_Blank16x16.bmp"), over, there: picture.is_some() || phase != Phase::Cold }
    }
}

const CAPACITOR_PX: i32 = 57;

/// The capacitor's charge in the color of its trend, and under it in violet what engaging the drive takes (dpstationhelm.cpp:1008-1047).
fn capacitor_bar(percent: u8, trend: i8, jump: i32) -> Pane {
    let mut p = Pane::new(CAPACITOR_PX, 5, [0; 3]);
    p.fill(Rect::new(0, 2, jump, 3), solid([128, 0, 255]));
    let color = match trend {
        1.. => [0, 255, 0],
        0 => [255, 202, 0],
        _ => [255, 0, 0],
    };
    p.fill(Rect::new(0, 0, (CAPACITOR_PX * i32::from(percent) + 99) / 100, 3), solid(color));
    p
}

/// dpstationhelm.cpp:1240-1262.
fn fuel_bar(percent: u8) -> Pane {
    const WIDE: i32 = 56;
    let mut p = Pane::new(WIDE, 3, [0; 3]);
    let to = (WIDE * i32::from(percent) + 99) / 100;
    let color: Rgb8 = match to {
        17.. => [84, 209, 255],
        7.. => [255, 245, 84],
        _ => [255, 72, 72],
    };
    p.fill(Rect::new(0, 0, to, 3), solid(color));
    p
}

/// The throttle's bug and the speed beside it, twice: above in lines for each step of 5,000 ft/s, below in finer ones up to 511 ft/s, each half as long as the one over it (dpstationhelm.cpp:547-654).
fn throttle(setting: i8, speed: f64) -> Pane {
    const COARSE: [i32; 19] = [105, 53, 27, 14, 7, 4, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1];
    const FINE: [i32; 9] = [103, 51, 26, 13, 7, 3, 2, 1, 1];
    let mut p = Pane::of_picture("pc_Throttle.bmp");
    p.game_picture([1, 20 - i32::from(setting) * 2], "pc_ThrottleBug.png");
    if speed != 0.0 {
        let mut row = |x: i32, y: i32, long: i32, most: i32| p.line([x, y], [x + long.min(most) - 1, y], 1, solid([0, 255, 0]));
        let long = cut((speed / 10_000.0 * 2.0).ceil());
        for (y, most) in (2..).step_by(2).zip(COARSE) {
            row(17, y, long, most);
        }
        let long = cut((speed / 10.0 * 2.0).ceil());
        for (k, most) in (0..).zip(FINE) {
            if speed <= f64::from((1 << (9 - k)) - 1) {
                row(20, 22 + k * 2, long, most);
            }
        }
    }
    p
}

/// Five needles, from millions of meters to hundreds, each once round in ten; blue below zero (dpstationhelm.cpp:656-748).
fn altimeter(altitude: f64) -> Pane {
    let mut p = Pane::of_picture("pc_Altimeter.bmp");
    let meters = altitude.abs() / FEET_PER_METER;
    // How many of the unit, less the whole ones of the units above it.
    let mut whole = 0.0;
    for (unit, long, width, light) in [(1e6, 10.0, 5, 55), (1e5, 10.0, 5, 105), (1e4, 15.0, 3, 155), (1e3, 25.0, 2, 205), (1e2, 35.0, 1, 255)] {
        let many = (meters - whole) / unit;
        whole += many.trunc() * unit;
        let angle = (90.0 - many / 10.0 * 360.0) * DEG2RAD;
        let color = if altitude < 0.0 { [0, light, light] } else { [light; 3] };
        p.line([MIDDLE_PX + cut(cos(angle) * long), MIDDLE_PX - cut(sin(angle) * long)], [MIDDLE_PX; 2], width, solid(color));
    }
    p
}

/// The attitude indicator: the sky, one triangle over a ground, its marks, and the face over it (dpstationhelm.cpp:751-855).
fn attitude(i: &Instruments) -> Pane {
    let mut p = Pane::of_picture("pc_AttitudeIndBase.bmp");
    let (c, s) = (cos(i.roll), sin(i.roll));
    let along = f64::from(cut(-sin(i.pitch) * 38.0));
    let [x, y] = [MIDDLE_PX + cut(-s * along), MIDDLE_PX + cut(c * along)];
    // The ground where the base's own isn't kept, then the horizon, the sky and the marks.
    let (ground, horizon, sky, marks): (Option<Rgb8>, Rgb8, Rgb8, Rgb8) = match i.by {
        Reference::Planet | Reference::Star => (None, [0; 3], [100, 200, 200], [192; 3]),
        Reference::System => (Some([50, 25, 0]), [0, 200, 200], [10, 10, 50], [0; 3]),
        _ => (Some([20, 0, 0]), [108, 0, 200], [0, 0, 20], [0, 0, 100]),
    };
    if let Some(ground) = ground {
        p.fill(Rect::new(0, 0, FACE_PX, FACE_PX), solid(ground));
    }
    let [rx, ry] = [cut(c * 150.0), cut(s * 150.0)];
    p.polygon(&[[x - rx, y - ry], [x + rx, y + ry], [x + ry, y - rx]], Some(solid(sky)), Some(solid(horizon)));
    let [hx, hy] = [ry / 10, rx / 10];
    for degrees in [10.0, 20.0, 30.0, 45.0, 90.0] {
        let far = sin(degrees * DEG2RAD) * 38.0;
        let [mx, my] = [cut(s * far), cut(c * far)];
        p.line([x - mx + hy, y + my + hx], [x - mx - hy, y + my - hx], 1, solid(marks));
        p.line([x + mx - hy, y - my - hx], [x + mx + hy, y - my + hx], 1, solid(marks));
    }
    p.game_picture([0, 0], "pc_AttitudeInd.png");
    p
}

/// A tick every 10 degrees, longer at every 30 and 90, and the needle, which points north (dpstationhelm.cpp:858-921).
fn compass(heading: f64) -> Pane {
    let mut p = Pane::of_picture("pc_Compass.bmp");
    let mut angle = heading;
    for tick in (0..360).step_by(10) {
        let at = |far: f64| [MIDDLE_PX + cut(cos(angle) * far), MIDDLE_PX - cut(sin(angle) * far)];
        let (to, light) = match tick {
            90 => ([MIDDLE_PX; 2], 255),
            t if t % 90 == 0 => (at(25.0), 255),
            t if t % 30 == 0 => (at(34.0), 255),
            _ => (at(35.0), 128),
        };
        p.line(at(38.0), to, 1, solid([light; 3]));
        angle += 10.0 * DEG2RAD;
    }
    p
}

// ------------------------------------------------------------------ the head-up display

/// Half its size, in half view heights: all else goes by it.
const HALF: f32 = 0.25;
/// The stress scale's place: its left edge, a tenth of `HALF` wide, and its two ends.
const STRESS_WIDE: f32 = HALF / 10.0;
const STRESS_LEFT: f32 = -HALF - STRESS_WIDE * 2.0;
const STRESS_LOW: f32 = STRESS_WIDE + 0.025;
const STRESS_HIGH: f32 = HALF + STRESS_WIDE;
/// The heading tape's height, and where its lower edge is.
const TAPE_HIGH: f32 = 0.06;
const TAPE_LOW: f32 = -HALF - 0.01 - TAPE_HIGH * 0.3;

/// All of it, in the order it is laid on. `arrives`: seconds, 0 for none.
fn display(i: &Instruments, arrives: u32) -> Vec<Mark> {
    let ink = Ink { from: From::Hud, color: [213.0 / 255.0, 246.0 / 255.0, 213.0 / 255.0, 1.0], glows: false };
    let mut out = vec![];
    // The brackets, and the scale of the stress, whose picture lies on its side.
    out.push(ink.item(upright([-HALF; 2], [HALF; 2]), [576.0, 4.0, 640.0, 63.0]));
    let mut scale = ink.item(upright([STRESS_LEFT, STRESS_LOW], [STRESS_LEFT + STRESS_WIDE, STRESS_HIGH]), [69.5, 0.5, 99.5, 6.5]);
    if let What::Piece { uv, .. } = &mut scale.what {
        let [low_left, low_right, high_right, high_left] = *uv;
        *uv = [high_left, low_left, low_right, high_right];
    }
    out.push(scale);
    if i.holding {
        let size = HALF * 5.0 / 16.0;
        let left = HALF - size * 0.75;
        // Its picture is upside down, there too.
        out.push(ink.item(upright([left, -size / 2.0], [left + size, size / 2.0]), [605.5, 8.5, 610.5, 3.5]));
    }

    let (c, s) = (cos(-i.roll) as f32, sin(-i.roll) as f32);
    let up = sin(i.pitch) as f32 * HALF;
    let ladder = upright([-HALF; 2], [HALF; 2]).map(|[x, y]| [c * x - s * (y + up), s * x + c * (y + up)]);
    out.push(ink.item(ladder, [640.5, 4.0, 703.5, 63.0]));
    tape(&ink, i.heading, &mut out);

    if let Some(stress) = i.stress {
        // Of the picture's 29 pixels the scale has 24, from the third on.
        let high = STRESS_HIGH - STRESS_LOW;
        let y = STRESS_LOW + high * 2.0 / 29.0 + (high - 5.0 / 29.0 * high) * stress.min(1.2) / 1.2;
        out.push(ink.item(upright([STRESS_LEFT, y - STRESS_WIDE / 3.0], [STRESS_LEFT + STRESS_WIDE, y + STRESS_WIDE / 3.0]), [0.5, 2.0, 47.5, 5.0]));
    }

    // The throttle's wedge, half turned round for backward.
    let high = HALF * 3.0 / 4.0;
    let wide = high / 3.0;
    let at = [HALF + 0.02 + wide / 2.0, -wide - high / 2.0];
    let way = if i.throttle < 0 { -1.0 } else { 1.0 };
    let left = 771.5 + f32::from(i.throttle.unsigned_abs()) * 23.0;
    out.push(ink.item(upright([-wide / 2.0, -high / 2.0], [wide / 2.0, high / 2.0]).map(|[x, y]| [at[0] + way * x, at[1] + way * y]), [left, 41.0, left + 22.0, 64.0]));

    // Meters, rounded up.
    let meters = |feet: f64| ((feet / FEET_PER_METER) as f32).ceil() as i32;
    let [_, right, climb] = i.speeds;
    ink.number(&mut out, meters(i.speed), [-HALF - 0.01, -0.015], 0.03, Ends::Ends, Sign::Minus);
    if right != 0.0 {
        ink.number(&mut out, meters(right), [-HALF - 0.02, -0.05], 0.025, Ends::Ends, Sign::Always);
    }
    ink.number(&mut out, meters(i.altitude), [HALF + 0.01, -0.015], 0.03, Ends::Begins, Sign::Minus);
    if climb != 0.0 {
        ink.number(&mut out, meters(climb), [HALF + 0.02, -0.05], 0.025, Ends::Begins, Sign::Always);
    }
    const SMALL: f32 = 0.025;
    if let Some([longitude, latitude]) = i.place {
        let base = TAPE_LOW - SMALL * 3.0 - 0.01;
        ink.number(&mut out, longitude.to_degrees().round() as i32, [-SMALL - 0.015, base], SMALL, Ends::Ends, Sign::EastWest);
        ink.number(&mut out, latitude.to_degrees().round() as i32, [0.005, base], SMALL, Ends::Begins, Sign::NorthSouth);
    }
    if arrives > 0 {
        let [hours, minutes, seconds] = [arrives / 3600, arrives / 60 % 60, arrives % 60].map(|n| n as i32);
        let mut x = match hours {
            100.. => -SMALL * 2.9,
            10.. => -SMALL * 2.6,
            1.. => -SMALL * 2.3,
            _ => -SMALL * 1.6,
        };
        // A leading zero for all but the first.
        for (n, two) in [(hours, false), (minutes, hours > 0), (seconds, true)].into_iter().skip(usize::from(hours == 0)) {
            if two && n < 10 {
                x += ink.number(&mut out, 0, [x, HALF + 0.01], SMALL, Ends::Begins, Sign::Minus);
            }
            x += ink.number(&mut out, n, [x, HALF + 0.01], SMALL, Ends::Begins, Sign::Minus) + SMALL / 2.0;
        }
    }
    out
}

/// The heading tape: a cylinder of 32 flat pieces, seen from 10 degrees above its side, of which those that face the viewer show; the heading is in the middle (augleffects.cpp:2316-2362, :2633-2645).
fn tape(ink: &Ink, heading: f64, out: &mut Vec<Mark>) {
    const PIECES: i32 = 32;
    let (c, s) = (cos(80.0 * DEG2RAD), sin(80.0 * DEG2RAD));
    // A place on its rim, and how far that is up on the view.
    let edge = |k: i32| {
        let a = f64::from(k) / f64::from(PIECES) * 2.0 * PI - heading - PI / 2.0;
        [(f64::from(HALF) * cos(a)) as f32, TAPE_LOW + (f64::from(HALF) * sin(a) * c) as f32]
    };
    let high = (f64::from(TAPE_HIGH) * s) as f32;
    let along = |k: i32| 273.0 + (453.0 - 273.0) * k as f32 / PIECES as f32;
    for k in 0..PIECES {
        let [[ax, ay], [bx, by]] = [edge(k), edge(k + 1)];
        if bx > ax {
            out.push(ink.item([[ax, ay], [bx, by], [bx, by + high], [ax, ay + high]], [along(k), 38.5, along(k + 1), 48.5]));
        }
    }
}

// ------------------------------------------------------------------ what it does to the ship

impl Ship {
    /// SetThrottle (davessel.h:4091-4111): -10 to 10. A ship at rest is woken by it at its next tick (`flight::wakes`).
    pub fn set_throttle(&mut self, to: i8, now: Ms) {
        let c = &mut self.works.controls;
        if to != c.throttle && (-10..=10).contains(&to) {
            (c.throttle, c.throttle_heard) = (to, now);
        }
    }

    /// DischargeFTLDrive, of a drive that is hot (CanDisengageFTLNow, davessel.cpp:17528-17531; dasc.cpp:4874-4892): a warp ends at once, and the ship stands still.
    pub fn disengage_ftl(&mut self, drive: PartId, now: Ms) {
        if !self.ftl_hot(drive) {
            return;
        }
        if self.works.system_of(SysId { system: sys::FTL_DRIVE, which: drive }).is_some_and(|s| is_warp_ftl_drive_module(s.module)) {
            self.works.stop(now);
        }
        if let Some(f) = self.works.ftl.get_mut(&drive) {
            f.commit = ftl::DISCHARGE_1;
        }
    }
}

impl Panel for Helm {
    type Press = Press;
    const BASE: &'static str = "pc_Console.bmp";

    fn new(d: &Desk<'_>) -> Helm {
        let of = &d.ship.works.of;
        // A design whose box can't be told has its origin for a middle.
        let middle = design_extents(d.design).ok().and_then(|e| e.model).map_or([0.0; 3], |b| [0, 1, 2].map(|k| (b.min[k] + b.max[k]) / 2.0));
        Helm { by: Reference::Auto, drive: of.warp.or(of.wormhole), shown: None, middle, dice: Dice::seeded(d.station.0.into()) }
    }
    fn areas(&self) -> Vec<&'static [Area<Press>]> {
        vec![AREAS]
    }
    fn keys() -> &'static [(&'static str, Press)] {
        // s_PilotConsoleDefaults, dpstationhelm.cpp:74-262.
        &[
            ("allStop", Press::AllStop),
            ("throttleUp", Press::ThrottleUp),
            ("throttleDown", Press::ThrottleDown),
            ("throttleFull", Press::Throttle(10)),
            ("throttleFullBack", Press::Throttle(-10)),
            ("moorings", Press::MooringsOnOff),
            ("headlight", Press::HeadlightOnOff),
            ("navigationLights", Press::NavLightsOnOff),
            ("beacons", Press::BeaconsOnOff),
            ("strobes", Press::StrobesOnOff),
            ("gear", Press::GearUpDown),
            ("drive", Press::GravityDriveOnOff),
            ("driveHold", Press::GravityDriveHold),
            ("plant", Press::PowerPlantOnOff),
            ("reference", Press::ModeCycle),
            ("closeHullDoors", Press::CloseHullDoors),
            ("hullDoor", Press::DoorRemote),
            ("ftlEngage", Press::FtlEngage),
            ("ftlSelect", Press::FtlSelect),
        ]
    }
    /// dpstationhelm.cpp:1344-2275.
    fn press(&mut self, d: &mut Desk<'_>, hit: Hit<Press>) -> Result<(), SohError> {
        let ship = &mut *d.ship;
        // On a ship that is new the moorings, the hull doors and the plant answer, and once that runs the drive's switch.
        let answers = match hit.does {
            Press::CloseHullDoors | Press::MooringsOnOff | Press::PowerPlantOnOff => true,
            Press::GravityDriveOnOff | Press::GravityDriveOnOffHold => !ship.power.is_new || ship.power.plant_on,
            _ => !ship.power.is_new,
        };
        if !answers {
            return Ok(());
        }
        let lights = &mut ship.works.lights;
        match hit.does {
            Press::HeadlightOnOff => lights.head = !lights.head,
            Press::NavLightsOnOff => lights.navigation = !lights.navigation,
            Press::BeaconsOnOff => lights.beacons = !lights.beacons,
            Press::StrobesOnOff => lights.strobes = !lights.strobes,
            Press::GearUpDown => {
                ship.states.gear_up_or_down();
            }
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
            Press::MooringsOnOff if ship.works.moored => ship.unmoor(),
            Press::MooringsOnOff => {
                // Whether it holds shows on the button, and in a line for as long as the user sits here (`Flying::moored`). The game says it once, on the intercom (davessel.cpp:4017-4024).
                ship.moor(d.outside, &d.hull);
            }
            Press::AllStop => ship.kill_throttles(),
            Press::Throttle(to) => ship.set_throttle(to, d.now),
            Press::ThrottleUp => ship.set_throttle(ship.works.controls.throttle + 1, d.now),
            Press::ThrottleDown => ship.set_throttle(ship.works.controls.throttle - 1, d.now),
            Press::CloseHullDoors => ship.close_hull_doors(),
            // The hull door of the nearest ship within 1,500 ft. There is none here: the one ship outside is a target.
            Press::DoorRemote => {}
            Press::ModeCycle => {
                self.by = match self.by {
                    Reference::Auto => Reference::Planet,
                    Reference::Planet => Reference::Star,
                    Reference::Star => Reference::System,
                    Reference::System => Reference::Sector,
                    Reference::Sector => Reference::Auto,
                }
            }
            Press::FtlSelect => {
                if let (Some(warp), Some(wormhole)) = (ship.works.of.warp, ship.works.of.wormhole) {
                    self.drive = Some(if self.drive == Some(warp) { wormhole } else { warp });
                }
            }
            Press::FtlEngage | Press::FtlSettingUp | Press::FtlSettingDown => {
                let Some(drive) = self.drive else { return Ok(()) };
                let setting = ship.works.ftl.get(&drive).map_or(0, |f| f.setting);
                match hit.does {
                    Press::FtlEngage if ship.can_engage(drive, d.now) => ship.engage_ftl(drive, d.now),
                    Press::FtlEngage => ship.disengage_ftl(drive, d.now),
                    // Past the most it can have it is 0 again.
                    Press::FtlSettingUp => ship.set_ftl(drive, setting.wrapping_add(1)),
                    // Below 0 it is the most its module has, and 0 again where the capacitor hasn't room for that.
                    _ => ship.set_ftl(drive, setting.checked_sub(1).unwrap_or_else(|| most_of(self.module(ship)))),
                }
            }
        }
        Ok(())
    }

    /// In the game's order, as the mode's button lies over the edge of the attitude indicator and the blank over the altimeter's.
    fn paint(&mut self, d: &Desk<'_>, to: &mut Screen) -> Result<(), SohError> {
        let (shown, [height, lies, turned]) = self.moved(d);
        to.put(14, 82, &throttle(shown.throttle, shown.speed));
        if height {
            to.put(7, 5, &altimeter(shown.altitude));
        }
        if lies {
            to.put(89, 5, &attitude(&shown));
        }
        if turned {
            to.put(171, 5, &compass(shown.heading));
        }
        // An enemy's reach would show here; nobody fires back.
        to.put_picture(78, 68, "ac_Blank16x16.bmp");
        to.put_picture(160, 68, match self.by {
            Reference::Auto => "pc_AutoMode.png",
            Reference::Planet => "pc_PlanetMode.png",
            Reference::Star => "pc_StarMode.png",
            Reference::System => "pc_SystemMode.png",
            Reference::Sector => "pc_SectorMode.png",
        });
        self.paint_switches(d, to);
        Ok(())
    }

    fn marks(&self, d: &Desk<'_>) -> Vec<Mark> {
        let mut out = if scope::target_seen(d.ship, d.sees, d.ship.works.sensor_range()) { super::marks::lock(d) } else { vec![] };
        out.extend(self.hud(d));
        out
    }

    /// Another helm may have painted the picture by the time this one is sat at again.
    fn left(&mut self) {
        self.shown = None;
    }
}

/// The highest setting of a drive's module (dpstationhelm.cpp:1709-1751); 0 for what is no drive's.
fn most_of(module: u16) -> u8 {
    match module {
        cid::WORMHOLE_PNFTL_DRIVE_MODULE => 1,
        cid::WORMHOLE_PNNFTL_DRIVE_MODULE => 2,
        cid::WARP2_FTL_DRIVE_MODULE..=cid::WARP9_FTL_DRIVE_MODULE => (module - cid::WARP2_FTL_DRIVE_MODULE + 1) as u8,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INK: Rgb8 = [255; 3];

    #[test]
    fn the_needles_of_the_height_and_the_compass() {
        // Nobody gives a native test the game's pictures.
        for name in ["pc_Altimeter.bmp", "pc_Compass.bmp"] {
            let bytes = std::fs::read(format!("{}/../../../assets/pictures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
            crate::render::library::give_file(crate::render::library::Bundled::Pictures, name, Some(bytes));
        }
        // 2,500 m: the hundreds half way round, down; the thousands a quarter.
        let p = altimeter(2_500.0 * FEET_PER_METER);
        assert_eq!([p.pixel([38, 72]), p.pixel([61, 38])], [Some(INK), Some([205; 3])]);
        // Under the sea they are blue.
        assert_eq!(altimeter(-2_500.0 * FEET_PER_METER).pixel([38, 72]), Some([0, 255, 255]));
        // North ahead: the needle is up. Heading east it points to the left.
        assert_eq!([compass(0.0).pixel([38, 20]), compass(PI / 2.0).pixel([20, 38])], [Some(INK); 2]);
    }

    #[test]
    fn a_drive_that_warms_up_is_cold_at_the_helm() {
        let at = |power, commit| Phase::of(&Ftl { power, commit, setting: 0 });
        assert_eq!(at(FtlPower::Warming, 20), Phase::Cold);
        assert_eq!([0, 1, 6, 7, 56, 57, 63].map(|c| at(FtlPower::On, c)), [Phase::Cold, Phase::Charging, Phase::Charging, Phase::Hot, Phase::Hot, Phase::Discharging, Phase::Discharging]);
        assert_eq!([cid::WARP1_FTL_DRIVE_MODULE, cid::WARP9_FTL_DRIVE_MODULE, cid::WORMHOLE_PFTL_DRIVE_MODULE, cid::WORMHOLE_PNNFTL_DRIVE_MODULE].map(most_of), [0, 8, 0, 2]);
    }

    /// Corners of the pieces whose picture begins between two of its pixels.
    fn pieces(all: &[Mark], from: f32, to: f32) -> Vec<[[f32; 2]; 4]> {
        all.iter().filter_map(|m| if let What::Piece { corners, uv, .. } = &m.what { (from..to).contains(&(uv[0][0] * 1024.0)).then_some(*corners) } else { None }).collect()
    }

    #[test]
    fn the_display_shows_its_items_and_leaves_out_what_is_not() {
        let level = Instruments { speed: 10.0 * FEET_PER_METER, ..Instruments::default() };
        let quiet = display(&level, 0).len();
        // Speed 10 and height 0 are three digits; brackets, scale, ladder and wedge four; 16 pieces of the tape.
        assert_eq!(quiet, 3 + 4 + 16);
        let more = |i: Instruments, s| display(&i, s).len() - quiet;
        assert_eq!([more(Instruments { holding: true, ..level }, 0), more(Instruments { stress: Some(0.5), ..level }, 0)], [1, 1]);
        // A nought and its sign; E and N with two digits and one; 1 05 09.
        assert_eq!(more(Instruments { speeds: [0.0, -3.0, 0.0], ..level }, 0), 2);
        assert_eq!(more(Instruments { place: Some([0.5, 0.1]), ..level }, 0), 5);
        assert_eq!([more(level, 3909), more(level, 69)], [5, 3]);
    }

    #[test]
    fn the_ladder_sinks_as_the_nose_rises_and_turns_against_the_roll() {
        let ladder = |pitch: f64, roll: f64| pieces(&display(&Instruments { pitch, roll, ..Instruments::default() }, 0), 640.0, 641.0)[0];
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5;
        // 30 degrees up, which the game has as minus 30.
        assert!(near(ladder(-PI / 6.0, 0.0)[0], [-0.25, -0.375]));
        // The right wing straight down is a roll of -90: the lower left corner comes to the lower right.
        assert!(near(ladder(0.0, -PI / 2.0)[0], [0.25, -0.25]));
    }

    #[test]
    fn the_tape_has_the_heading_in_the_middle() {
        for (heading, pixel) in [(PI / 2.0, 318.0), (1.5 * PI, 408.0)] {
            let mut all = vec![];
            tape(&Ink { from: From::Hud, color: [1.0; 4], glows: false }, heading, &mut all);
            let middle = pieces(&all, pixel - 0.1, pixel + 0.1);
            assert!(middle.len() == 1 && middle[0][0][0].abs() < 1e-6, "{middle:?}");
            assert!((middle[0][0][1] - (TAPE_LOW - 0.0434)).abs() < 1e-3);
        }
    }
}
