// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The clock of the surface effects' frames, as the game's designer runs it, and the frame file each effect shows. Live
//! alternates Low and High by the second as in the game, but which seconds are odd is Drydock's choice (odd_second): the
//! game counts them on its monotonic timer, whose phase against the frame clock depends on when the machine booted. The
//! caller passes the time and the dice, so the renderer and the app's view show the same frame for the same clock.

use crate::format::design::{Design, DesignType};
use crate::format::errors::SohError;
use crate::format::props::{decode_props, DesignProps};
use crate::js::jsnum::{fround, js_min, to_js_string};
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Frames a second: the sequential frame is (int)(CurrentSecCycle() * 6) (OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesigner.cpp:5896-5897).
pub const EFFECT_FRAMES_PER_SEC: f64 = 6.0;

/// Where the game's designer starts: m_EffectFrame and m_EffectRandFrame are 0 (OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesigner.cpp:191-192).
pub mod effect_clock_start {
    pub const STEP: f64 = 0.0;
    pub const RAND: f64 = 0.0;

    /// All of them by the name they have in the TypeScript core.
    pub const ALL: &[(&str, f64)] = &[("step", STEP), ("rand", RAND)];
}

named! {
    /// How the effects are shown: 'live' as the game's designer shows them, the FTL drives, the maneuver drive and transporter pads at Low on odd seconds and High on even ones (lowHigh, OpenShoresMain@1c4a45c ...
    pub enum EffectState {
        Live = "live",
        Off = "off",
        Low = "low",
        High = "high",
    }
}

/// The clock: the last sequential frame (0-5) and the random frame (0-5).
#[derive(Clone)]
pub struct EffectClock {
    pub step: f64,
    pub rand: f64,
}

/// What effectImage needs of the design: whether it is an aerial platform (isAerialPlatform).
#[derive(Clone, Default)]
pub struct EffectDesign {
    pub aerial_platform: Option<bool>,
}

#[derive(Clone)]
pub struct EffectClockAtResult {
    pub clock: EffectClock,
    pub ms: f64,
}

/// Where the game's designer starts, as a clock.
pub const EFFECT_CLOCK_START: EffectClock = EffectClock { step: effect_clock_start::STEP, rand: effect_clock_start::RAND };

/// The sequential frame at `ms` (ms since the epoch): the fraction of the second as a 32-bit float,
/// (float)(fmod(ms, 1000) / 1000) (AuTime::CurrentCycle, OpenShoresMain@1c4a45c src/lib/util/autime.h:116-119, 230-233),
/// times 6 in float, truncated (OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesigner.cpp:5896-5897).
pub fn effect_step(ms: f64) -> f64 {
    fround(fround((ms % 1000.0) / 1000.0) * EFFECT_FRAMES_PER_SEC).trunc()
}

/// Live's odd second, as Drydock aligns it: the whole Unix seconds of `ms`, odd ones Low, so the switch falls on the
/// sequential frame clock's frame 1. The game alternates on the same one-second beat, but counts its seconds on the
/// monotonic timer (AuElapsedTimer::CurrentSecIsOdd, OpenShoresMain@1c4a45c src/lib/util/auelapsedtimer.h:93-98, 281-284),
/// while the frames read the wall clock (OpenShoresMain@1c4a45c src/lib/util/autime.h:209-212): in game the switch falls at
/// a phase within the second set by when the machine booted; this is one such phase, chosen so a given time always shows
/// the same set.
pub fn odd_second(ms: f64) -> bool {
    ((ms / 1000.0).trunc() % 2.0).abs() == 1.0
}

/// The clock at `ms` (ms since the epoch): a new random frame, from roll() (0-5, the game's Roll(1,6,-1)) until it differs
/// from the last, only when the step changes (OpenShoresMain@1c4a45c
/// src/lib/atom/entities/design/dadesigner.cpp:5898-5908).
pub fn step_effect_clock(c: &EffectClock, ms: f64, roll: &mut dyn FnMut() -> f64) -> Result<EffectClock, SohError> {
    let step = effect_step(ms);
    if step == c.step {
        return Ok(c.clone());
    }
    loop {
        let rand = roll();
        if rand.fract() != 0.0 || !(0.0..=5.0).contains(&rand) {
            return Err(SohError::arg(format!("the effect clock's roll must give a whole number from 0 to 5, not {}", to_js_string(rand))));
        }
        if rand != c.rand {
            return Ok(EffectClock { step, rand });
        }
    }
}

/// An effect's frames: its file stem, its Low set's stem (None where the game has none) and whether it follows the
/// sequential frame (else the random one).
struct Frames {
    stem: &'static str,
    low: Option<&'static str>,
    by_step: bool,
}

/// EFF_Maneuver (AuScFace SURFACE_EFFECT, OpenShoresMain@1c4a45c src/lib/math/auscface.h:30-66).
const MANEUVER: f64 = 6.0;

/// The frames effect `effect` draws (EffectTextureItem, OpenShoresMain@1c4a45c src/lib/graphics/augleffects.cpp:728-811:
/// each effect's first frame, plus the frame index), the Low sets the designer loads in their own rows
/// (OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesigner.cpp:617-647: EFF_Count the maneuver drive, +1
/// transporter pads, +3 FTL drives) and the frame each follows (OpenShoresMain@1c4a45c
/// src/lib/atom/entities/design/dadesigner.cpp:5910-5970). None for EFF_None, EFF_Hull (31: the designer's hull is never
/// FTL-hot, ftlHullHot 0, so it shows EFF_None, OpenShoresMain@1c4a45c
/// src/lib/atom/entities/design/dadesigner.cpp:5880, 5972-5981) and numbers past the game's.
fn frames_of(effect: f64) -> Option<Frames> {
    let (stem, low, by_step) = match effect {
        1.0..=4.0 => ("EffFTL", Some("EffFTLLow"), false),
        5.0 => ("EffLifeSupport", None, true),
        MANEUVER => ("EffManeuver", Some("EffManeuverLow"), false),
        7.0 => ("EffPowerPlant", None, true),
        8.0 => ("EffSensor", None, false),
        9.0 => ("EffShield", None, false),
        10.0..=19.0 => ("EffTransporter", Some("EffTransporterLow"), true),
        20.0..=29.0 => ("EffWeapon", None, false),
        30.0 => ("EffCapacitor", None, true),
        _ => return None,
    };
    Some(Frames { stem, low, by_step })
}

/// BD_AerialPlatform, the building structure of a flying platform (OpenShoresMain@1c4a45c src/lib/util/audef.h:147).
pub const BD_AERIAL_PLATFORM: u8 = 6;

/// Whether `d` is an aerial platform: a building whose structure is BD_AerialPlatform. DaDesigner::BuildingStructure() is
/// BD_Invalid for any other design (OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesigner.cpp:6044-6055). A
/// building whose properties don't decode is none.
pub fn is_aerial_platform(d: &Arc<Design>) -> bool {
    d.head.design_type == DesignType::Building && matches!(decode_props(&d.head), Ok(Some(DesignProps::Building(_, tail))) if tail.structure == BD_AERIAL_PLATFORM)
}

/// The frame file effect `effect` shows at clock `c` and time `ms` in state `state`: 'EffManeuver3.png', 'EffFTLLow1.png',
/// or None (off, no effect, or one the designer never shows). Live alternates Low and High by the second as the designer
/// does; an effect with no Low set shows its own frames in Low. On an aerial platform the maneuver drive never shows High:
/// the designer sets maneuverWorking from 2 to 1 there (OpenShoresMain@1c4a45c
/// src/lib/atom/entities/design/dadesigner.cpp:5886-5887); Drydock's High holds it at Low too.
pub fn effect_image(effect: f64, state: EffectState, c: &EffectClock, ms: f64, design: &EffectDesign) -> Option<String> {
    if state == EffectState::Off {
        return None;
    }
    let f = frames_of(effect)?;
    let low = state == EffectState::Low || (state == EffectState::Live && odd_second(ms)) || (effect == MANEUVER && design.aerial_platform == Some(true));
    let frame = if f.by_step { c.step } else { c.rand };
    Some(format!("{}{}.png", f.low.filter(|_| low).unwrap_or(f.stem), to_js_string(frame + 1.0)))
}

/// The clock a render draws at `seconds` on the game's clock (its effect time): the steps of that second replayed in order
/// from one before its first, each drawing its random frame as the game does, with dice seeded by the whole second
/// (texture/image.rs rng), so the same time always draws the same frames. Gives the clock and the time in ms, which says
/// whether the second is odd.
pub fn effect_clock_at(seconds: f64, rng: &mut dyn FnMut(f64) -> Box<dyn FnMut() -> f64>) -> Result<EffectClockAtResult, SohError> {
    let ms = seconds * 1000.0;
    let mut r = rng(seconds.floor());
    let mut roll = || js_min(5.0, (r() * EFFECT_FRAMES_PER_SEC).floor());
    let base = seconds.floor() * 1000.0;
    let mut clock = EffectClock { step: -1.0, rand: -1.0 };
    let mut k = 0.0;
    while k <= effect_step(ms) {
        clock = step_effect_clock(&clock, base + ((k * 1000.0) / EFFECT_FRAMES_PER_SEC).ceil(), &mut roll)?;
        k += 1.0;
    }
    Ok(EffectClockAtResult { clock, ms })
}
