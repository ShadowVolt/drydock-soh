// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! How a ship's hull looks under way, in warp or a wormhole, damaged, and with its shields up: the frames its surface effects
//! show (DaSc::AnimateEffectTextures, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:16264-16466), the shield
//! bubble (DaVessel::RenderShieldBubble, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:18967-19073) and
//! the engines' streaks (PsEngineTrail::Render, OpenShoresMain@063e763 src/lib/global/effects/psenginetrail.cpp:55-240).
//!
//! What a state means where the game has more to say: `Rest` is a powered ship whose drive holds it in place; in every other
//! state the drive is on. In warp and in a wormhole the first drive of that kind, by part id, is the hot one. Shields are full
//! on every side. A ship under way is drawn at a moment and speed of Drydock's own choosing (`trail`), as a design has none.
//! Not drawn: a tractor beam, which needs something to hold, and the smoke and fire of a ship damaged past half
//! (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:9654-9688).

use crate::build::crew_spots::own_mesh;
use crate::checks::data::{is_warp_ftl_drive_module, is_wormhole_ftl_drive_module, sys};
use crate::checks::geometry_checks::number_setting;
use crate::checks::report::{design_extents, live, part_module_system};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::CONTRAIL_EMITTER;
use crate::format::parts::Part;
use crate::format::props::{decode_props, DesignProps};
use crate::format::units::FEET_PER_METER;
use crate::js::jsmath::{cos, sin};
use crate::js::jsnum::{js_max, js_round};
use crate::planned::Makers;
use crate::render::effect_clock::{effect_image, EffectClock, EffectDesign, EffectState};
use crate::render::scene::middle;
use crate::render::theme::DEFAULT_CONTRAIL;
use crate::vec3::{add, add_scaled, cross, distance_hypot, dot, mid, scale, sub, unit_div_or_x, unit_recip_or_zero, Bounds, Vec3};
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

named! {
    pub enum ShipState {
        Rest = "rest",
        Flight = "flight",
        Warp = "warp",
        WormholePositive = "wormhole+",
        WormholeNegative = "wormhole-",
        WormholeNeutral = "wormhole0",
        Damaged = "damaged",
        Shields = "shields",
    }
}

impl ShipState {
    fn wormhole(self) -> bool {
        matches!(self, ShipState::WormholePositive | ShipState::WormholeNegative | ShipState::WormholeNeutral)
    }

    /// Whether its engines leave streaks. In warp the game shows none while the tunnel is there (OpenShoresMain@063e763
    /// src/lib/atom/entities/vehicles/dasc.cpp:9631-9633).
    pub fn has_streaks(self) -> bool {
        self == ShipState::Flight || self.wormhole()
    }

    /// Whether its engines glow at all: with the drive on, and not in warp.
    pub fn has_glow(self) -> bool {
        !matches!(self, ShipState::Rest | ShipState::Warp)
    }
}

/// What is lost of a hull drawn as damaged when nobody says: enough for a frame in the middle of the game's nine.
pub const DAMAGED: f64 = 0.5;

/// EFF_Hull, the effect of faces that show what befalls the whole hull.
pub const HULL_EFFECT: u8 = 31;

/// A frame a surface effect shows. `lit`: mixed into the surface before the light falls on it, as damage is, by the frame's
/// own alpha; else after it, by the corner's intensity too (effectApply 1 and 2, OpenShoresMain@063e763
/// src/lib/graphics/resources/shaders/Sc.f.glsl:88-125).
#[derive(Clone, PartialEq, Debug)]
pub struct ShownEffect {
    pub file: String,
    pub lit: bool,
}

/// The state of a design's hull, and what of the design it goes by.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct HullState {
    pub state: ShipState,
    /// The share of the hull's hits that are gone, 0 to 1.
    pub damage: f64,
    /// The FTL effect, 1 to 4, of the drive that is hot.
    pub hot: Option<u8>,
}

/// The share of the hull's hits that are gone in state `state`, where nobody says otherwise.
pub fn lost_in(state: Option<ShipState>, damage: Option<f64>) -> f64 {
    damage.unwrap_or(if state == Some(ShipState::Damaged) { DAMAGED } else { 0.0 })
}

impl HullState {
    pub fn new(d: &Design, state: ShipState, damage: Option<f64>) -> HullState {
        HullState { state, damage: lost_in(Some(state), damage), hot: hot_drive(d, state) }
    }

    /// What effect `effect` (AuScFace SURFACE_EFFECT) shows now; None for nothing. A weapon's shows for the two seconds after it
    /// fires, and a transporter's while its operator has it on: in none of these states.
    pub fn effect(&self, effect: u8, c: &EffectClock) -> Option<ShownEffect> {
        let glows = |file: String| Some(ShownEffect { file, lit: false });
        let frame = |of: EffectState| effect_image(f64::from(effect), of, c, 0.0, &EffectDesign::default()).and_then(glows);
        match effect {
            1..=4 if self.hot == Some(effect) => frame(EffectState::High),
            6 => frame(if self.state == ShipState::Rest { EffectState::Low } else { EffectState::High }),
            5 | 7 | 8 | 30 => frame(EffectState::High),
            9 if self.state == ShipState::Shields => frame(EffectState::High),
            HULL_EFFECT => {
                let step = c.step.clamp(0.0, 5.0) as u8 + 1;
                match self.state {
                    ShipState::Warp => glows(format!("EffWarp{step}.png")),
                    ShipState::WormholePositive => glows(format!("EffWormPos{step}.png")),
                    ShipState::WormholeNegative => glows(format!("EffWormNeg{step}.png")),
                    ShipState::WormholeNeutral => glows(format!("EffWormNeu{step}.png")),
                    _ => damage_frame(self.damage).map(|n| ShownEffect { file: format!("EffDamage{n}.png"), lit: true }),
                }
            }
            _ => None,
        }
    }
}

/// Which of the nine frames of damage shows, by tenths of the hull's hits (OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/dasc.cpp:16440-16463): none under a tenth.
pub fn damage_frame(damage: f64) -> Option<u8> {
    // In whole hits of a million, so that 0.3 is three tenths and not a hair under.
    let tenths = (js_round(damage.clamp(0.0, 1.0) * 1e6) * 10.0 / 1e6).floor() as u8;
    Some(tenths.min(9)).filter(|n| *n > 0)
}

/// The effect of the drive that takes the ship there: its console's own (ConsoleEffectWhich, OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/dasc.cpp:16469-16479).
fn hot_drive(d: &Design, state: ShipState) -> Option<u8> {
    let takes: fn(u16) -> bool = match state {
        ShipState::Warp => is_warp_ftl_drive_module,
        s if s.wormhole() => is_wormhole_ftl_drive_module,
        _ => return None,
    };
    let module = |p: &Part| number_setting(p, "module").unwrap_or(0.0) as u16;
    let drive = live(d).filter(|p| part_module_system(p.ty) == sys::FTL_DRIVE && takes(module(p))).min_by_key(|p| p.id)?;
    let which = number_setting(drive, "effect").unwrap_or(0.0);
    (0.0..4.0).contains(&which).then_some(which as u8 + 1)
}

// ------------------------------------------------------------------ the shield bubble

/// The bubble: a ball of 16 by 16 pieces, stretched. Its shape is in the ship, its color worked out at each point.
#[derive(Clone)]
pub struct Shield {
    /// The middle of the design's box.
    pub center: Vec3,
    /// As the game has them, the box's whole sides, so the bubble is twice the ship each way (ShieldRadii, OpenShoresMain@063e763
    /// src/lib/atom/entities/vehicles/dasc.cpp:11383-11390).
    pub radii: Vec3,
    /// How far its picture is moved in each of the four passes, u and v.
    pub offsets: [[f64; 2]; 4],
}

/// The bubble's picture, by its own name in the game's files, and the color it is dimmed by: an undisturbed shield's
/// (fDivisor 20).
pub const SHIELD_PICTURE: &str = "TerNoise.png";
pub const SHIELD_COLOR: Vec3 = [0.145 / 20.0, 0.145 / 20.0, 0.4325 / 20.0];
/// A full side: its capacitor over what the shield holds, times 10.
pub const SHIELD_SIDE: f64 = 10.0;
/// Within this of a side's direction, as a cosine, it shows.
pub const SHIELD_EDGE: f64 = 0.6;

/// The bubble round `d` at `seconds`; None for a design with nothing in it.
pub fn shield_of(d: &Arc<Design>, seconds: f64) -> Result<Option<Shield>, SohError> {
    let Some(b) = design_extents(d)?.model else { return Ok(None) };
    // m_fShieldTexOffset: .0015 a millisecond, over again at 920.
    let o = (seconds * 1000.0 * 0.0015) % 920.0;
    let offsets = [[0.0, 0.0], [o / 20.0, 0.0], [0.0, o / 23.0], [-o / 40.0, -o / 23.0]];
    Ok(Some(Shield { center: mid(&b.min, &b.max), radii: sub(&b.max, &b.min), offsets }))
}

impl Shield {
    /// The ball's triangles, corners before the center is added, each with its u and v (AuGLEffects::RenderShieldBubble,
    /// OpenShoresMain@063e763 src/lib/graphics/augleffects.cpp:3659-3712).
    pub fn mesh(&self) -> Vec<(Vec3, [f64; 2])> {
        const N: usize = 16;
        let at = |i: f64, j: f64| {
            let (lat, lng) = (PI * (-0.5 + i / N as f64), 2.0 * PI * j / N as f64);
            [cos(lng) * cos(lat) * self.radii[0], sin(lng) * cos(lat) * self.radii[1], sin(lat) * self.radii[2]]
        };
        let mut out = Vec::with_capacity(N * N * 6);
        for i in 1..=N {
            let (low, high) = (i as f64 - 1.0, i as f64);
            let (t0, t1) = (i as f64 / (N + 1) as f64, (i + 1) as f64 / (N + 1) as f64);
            for j in 1..=N {
                let (was, now) = (j as f64 - 2.0, j as f64 - 1.0);
                let (s0, s1) = ((j - 1) as f64 / N as f64, j as f64 / N as f64);
                let (p0, p1, v0, v1) = ((at(low, was), [s0, t0]), (at(high, was), [s0, t1]), (at(low, now), [s1, t0]), (at(high, now), [s1, t1]));
                out.extend([p0, p1, v1, v1, v0, p0]);
            }
        }
        out
    }

    /// Whether the eye is in it, so that its inside shows: measured from the ship's origin, not the bubble's middle, as in the
    /// game (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:19050-19058).
    pub fn holds(&self, eye: &Vec3) -> bool {
        (0..3).map(|k| eye[k] / self.radii[k]).map(|x| x * x).sum::<f64>() <= 1.01
    }
}

/// How bright the bubble is at `p`, measured from its center: the picture there is multiplied by this and SHIELD_COLOR, and
/// added to what is behind (Shield.f.glsl, OpenShoresMain@063e763 src/lib/graphics/resources/shaders/Shield.f.glsl:27-133).
/// Each side shows about its own direction only.
pub fn shield_strength(p: &Vec3) -> f64 {
    let n = unit_recip_or_zero(p);
    n.iter().map(|x| js_max(0.0, (x.abs() - SHIELD_EDGE) / (1.0 - SHIELD_EDGE)) * SHIELD_SIDE).sum()
}

// ------------------------------------------------------------------ the engines' streaks

/// The streaks' picture (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:4083).
pub const STREAK_PICTURE: &str = "EngineStreak.png";
/// The most particles an emitter has out, and how long each lasts, in seconds (OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/dasc.cpp:4090-4096).
const PARTICLES: usize = 35;
const LIFE: f64 = 1.0;
/// Drydock's own: a particle leaves with each frame, here 60 a second, and the moment drawn is that of the last one there is
/// room for.
const FRAMES_A_SECOND: f64 = 60.0;
/// Drydock's own: a ship goes its own length each second, and this far at least.
const SLOWEST_FT: f64 = 60.0;
/// The size a sprite is drawn at for each foot across, and the share of it that is half a streak's width.
const SIZE_A_FOOT: f64 = 450.0;
const HALF_WIDTH: f64 = 1.0 / 900.0;
/// Particles nearer than this to the last corner make none, feet squared.
const NEAR2: f64 = 0.5 * 0.5;

/// An engine's mouth: where, and how wide.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Emitter {
    pub at: Vec3,
    pub across: f64,
}

/// Every contrail emitter with a mouth (AuScContrailEmitter::SoundEmitLoc and EmitterDiameter).
pub fn emitters(d: &Design) -> Vec<Emitter> {
    let of = |p: &Arc<Part>| {
        let m = own_mesh(p)?;
        let (t, pos) = (m.corners(0), m.shape.pos.view());
        let end = if t.len() > 3 { 4 } else { 2 };
        Some(Emitter { at: middle(m)?, across: js_max(FEET_PER_METER, distance_hypot(pos.at(t.start), pos.at(t.start + end))) })
    };
    live(d).filter(|p| p.ty == CONTRAIL_EMITTER).filter_map(of).collect()
}

/// Which way, and how fast, what the engines leave falls behind the ship, in feet a second. A station's goes down
/// (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1114-1120); a ship flies toward +y.
fn wake(d: &Arc<Design>) -> Result<Vec3, SohError> {
    let station = matches!(decode_props(&d.head), Ok(Some(DesignProps::Spacecraft(_, tail))) if tail.structure == SC_STATION);
    if station {
        return Ok([0.0, 0.0, -25.0]);
    }
    let length = design_extents(d)?.model.map_or(0.0, |b: Bounds| b.max[1] - b.min[1]);
    Ok([0.0, -js_max(SLOWEST_FT, length), 0.0])
}

/// SC_Station (OpenShoresMain@063e763 src/lib/util/audef.h:735).
const SC_STATION: u8 = 4;

/// The streaks of a ship under way, seen along `toward`.
#[derive(Clone, Default)]
pub struct Streaks {
    /// Three corners a triangle, with u and v; from both sides.
    pub corners: Vec<(Vec3, [f64; 2])>,
    /// The empire's, 0 to 1.
    pub color: Vec3,
    /// The glow at each emitter: where, a sprite's size and its color (above 1 where it adds up).
    pub glows: Vec<(Vec3, f64, Vec3)>,
}

/// An engine's glow with `drawn` pieces of streak behind it (psenginetrail.cpp, "Draw Engine effect"): three sprites, each
/// twice that share of the most there can be.
fn glow_of(e: &Emitter, drawn: usize, color: &Vec3) -> (Vec3, f64, Vec3) {
    let k = 3.0 * 2.0 * drawn.max(PARTICLES / 5) as f64 / PARTICLES as f64;
    (e.at, SIZE_A_FOOT * e.across, scale(color, k))
}

/// One emitter's streak: a ribbon through its particles, turned to face the eye and narrowing with their age. How many pieces
/// the game counts is given back.
fn streak(e: &Emitter, wake: &Vec3, toward: &Vec3, out: &mut Vec<(Vec3, [f64; 2])>) -> usize {
    let at = |i: usize| add_scaled(&e.at, wake, i as f64 / FRAMES_A_SECOND);
    let facing = scale(toward, -1.0);
    let (mut from, mut last, mut flip, mut drawn) = (e.at, None::<[Vec3; 2]>, false, 0);
    for i in 0..PARTICLES - 1 {
        let next = at(i + 1);
        let way = sub(&from, &next);
        if dot(&way, &way) <= NEAR2 {
            continue;
        }
        drawn += 1;
        let half = SIZE_A_FOOT * e.across * HALF_WIDTH * (1.0 - i as f64 / FRAMES_A_SECOND / LIFE);
        let mut side = unit_div_or_x(&cross(&facing, &way));
        if side[1] < 0.0 {
            side = scale(&side, -1.0);
        }
        let ends = [add_scaled(&from, &side, -half), add_scaled(&from, &side, half)];
        if let Some([p0, p1]) = last {
            let (a, b) = if flip { (0.0, 1.0) } else { (1.0, 0.0) };
            out.extend([(p0, [a, 0.0]), (p1, [a, 1.0]), (ends[1], [b, 1.0]), (ends[1], [b, 1.0]), (ends[0], [b, 0.0]), (p0, [a, 0.0])]);
            flip = !flip;
        }
        (from, last) = (next, Some(ends));
    }
    drawn
}

/// What the engines of `d` show in state `state` to an eye looking along `toward`, in the empire's contrail color (0 to 255).
pub fn streaks_of(d: &Arc<Design>, state: ShipState, toward: &Vec3, contrail: Option<Vec3>) -> Result<Streaks, SohError> {
    let mut out = Streaks { color: contrail.map_or(DEFAULT_CONTRAIL, |c| c.map(|x| x / 255.0)), ..Streaks::default() };
    if !state.has_glow() {
        return Ok(out);
    }
    let wake = wake(d)?;
    for e in emitters(d) {
        let drawn = if state.has_streaks() { streak(&e, &wake, toward, &mut out.corners) } else { 0 };
        out.glows.push(glow_of(&e, drawn, &out.color));
    }
    Ok(out)
}

/// The bubble's corners in the ship.
pub fn shield_corners(s: &Shield) -> Vec<(Vec3, [f64; 2])> {
    s.mesh().into_iter().map(|(p, uv)| (add(&s.center, &p), uv)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::effect_clock::EFFECT_CLOCK_START;

    #[test]
    fn the_hull_shows_the_games_frames() {
        let of = |state, damage| HullState { state, damage, hot: Some(2) }.effect(HULL_EFFECT, &EffectClock { step: 3.0, rand: 5.0 }).map(|e| (e.file, e.lit));
        let glow = |f: &str| Some((f.to_owned(), false));
        assert_eq!(of(ShipState::Warp, 0.9), glow("EffWarp4.png"));
        assert_eq!(of(ShipState::WormholePositive, 0.0), glow("EffWormPos4.png"));
        assert_eq!(of(ShipState::WormholeNegative, 0.0), glow("EffWormNeg4.png"));
        assert_eq!(of(ShipState::WormholeNeutral, 0.0), glow("EffWormNeu4.png"));
        assert_eq!(of(ShipState::Damaged, 0.35), Some(("EffDamage3.png".to_owned(), true)));
        assert_eq!(of(ShipState::Rest, 0.0), None);
        assert_eq!([0.09, 0.1, 0.3, 1.0].map(damage_frame), [None, Some(1), Some(3), Some(9)]);
        let drive = |n| HullState { state: ShipState::Warp, damage: 0.0, hot: Some(2) }.effect(n, &EFFECT_CLOCK_START).map(|e| e.file);
        assert_eq!([drive(1), drive(2), drive(9)], [None, Some("EffFTL1.png".to_owned()), None]);
    }

    /// Seen from outside its triangles are clockwise, as the game's fronts are; and a side shows only about its direction.
    #[test]
    fn the_bubble_faces_out() {
        let s = Shield { center: [0.0; 3], radii: [30.0, 80.0, 20.0], offsets: [[0.0; 2]; 4] };
        for t in s.mesh().chunks_exact(3) {
            let n = cross(&sub(&t[2].0, &t[0].0), &sub(&t[1].0, &t[0].0));
            assert!(dot(&n, &t[1].0) > -1e-6);
        }
        assert_eq!(shield_strength(&[0.0, 5.0, 0.0]), 10.0);
        assert_eq!(shield_strength(&[1.0, 1.0, 1.0]), 0.0);
    }

    /// 34 pieces at 1 ft apart; the ribbon starts as wide as the mouth and runs behind the ship.
    #[test]
    fn a_streak_narrows_behind_its_engine() {
        let mut out = vec![];
        let drawn = streak(&Emitter { at: [0.0; 3], across: 4.0 }, &[0.0, -60.0, 0.0], &[0.0, 0.0, -1.0], &mut out);
        assert_eq!((drawn, out.len()), (34, 33 * 6));
        let wide = |a: &Vec3, b: &Vec3| distance_hypot(a, b);
        assert!((wide(&out[0].0, &out[1].0) - 4.0).abs() < 1e-9);
        let end = &out[out.len() - 3..];
        assert!(end[0].0[1] < -30.0 && wide(&end[0].0, &end[1].0) < 2.0);
    }
}
