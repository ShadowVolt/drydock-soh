// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The ship shader's arithmetic, apart from the rasteriser: the lights of the designer (auatom/dadesignbase.cpp,
//! auatom/daatom.cpp), the light of a point (augl/glsl/H_SunLight.glsl), what Sc.v.glsl makes of it at a corner and what
//! Sc.f.glsl makes of a texel, room light and window glow (auatom/dasc.cpp). Positions are in design space (feet); the
//! shader works in eye space, where only distances and angles between the same vectors enter, so the numbers are the same.

use crate::format::units::FEET_PER_METER;
use crate::js::jsmath;
use crate::js::jsnum::{js_max, js_min};
use crate::planned::Makers;
use crate::vec3::{dot, length, length_hypot, Vec3};
use std::sync::OnceLock;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Carbon Arc (OpenShoresMain@5972fc2 src/lib/graphics/augllight.cpp:39).
pub const CARBON_ARC: Vec3 = [1.0, 250.0 / 255.0, 244.0 / 255.0];

/// d_SpacecraftLight (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:209).
pub const HEADLIGHT_REACH: f64 = 200.0 * FEET_PER_METER;

/// A ship's exterior light when the design has no Light Bulb (DaSc's constructor, OpenShoresMain@5972fc2
/// src/lib/atom/entities/vehicles/dasc.cpp:282-288; m_HPos isn't set there, so it is AuPoint()'s 0, 0, 0, the ship's own
/// origin): every way, the AuGLLight of 9348 (both cosines -2).
pub fn ship_light() -> PointLight {
    PointLight { pos: [0.0; 3], color: CARBON_ARC, k_l: 0.005, k_q: 1.0 / jsmath::pow(HEADLIGHT_REACH, 2.0), cos_outer: -2.0, cos_inner: -2.0, dir: [0.0, 1.0, 0.0] }
}

/// Texels with alpha at or below this are discarded (OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:75-76; glowDiscard.a is .01f, OpenShoresMain@5972fc2 src/lib/atom/entities/design/dadesigner.cpp:3183, ...
pub const DISCARD_ALPHA: f64 = 0.01;

/// INTERIOR_LIGHT (OpenShoresMain@5972fc2 src/lib/util/audef.h:430-433).
pub mod interior_light {
    pub const DARK: f64 = 0.0;
    pub const BRIGHT: f64 = 1.0;
    pub const DIM: f64 = 2.0;

    /// All of them by the name they have in the TypeScript core.
    pub const ALL: &[(&str, f64)] = &[("Dark", DARK), ("Bright", BRIGHT), ("Dim", DIM)];
}

named! {
    /// How the ship is drawn: as the designer's Preview shows it, as its plain edit view does, under way in the game, or in the app's Form look, one gray with lines where
    /// it bends (form_look.rs).
    pub enum Look {
        Preview = "preview",
        Edit = "edit",
        Flight = "flight",
        Form = "form",
    }
}

#[derive(Clone)]
pub struct Lights {
    pub suns: Vec<Sun>,
    /// The ship's own exterior light, where it shines.
    pub points: Vec<PointLight>,
    pub ambient: Vec3,
    pub up: Vec3,
    /// The ambient's up is the eye's back (toward the viewer), whatever `up` says: the designer passes (0, 0, 1) as an eye-space vector with no matrix applied (OpenShoresMain@1c4a45c ...
    pub up_is_eye: Option<bool>,
}

#[derive(Clone)]
pub struct Sun {
    pub pos: Vec3,
    pub color: Vec3,
    /// 1 / distance^2 that gives the sun its full strength at the origin (OpenShoresMain@5972fc2 src/lib/atom/entities/design/dadesignbase.cpp:80-81).
    pub attenuation: f64,
    pub radius: f64,
}

/// A lamp (AuGLLight, augl/augllight.h): its light falls as 1 / (kL d + kQ d^2), within a cone when either cosine is above -1 (full inside the inner one, none past the outer).
#[derive(Clone)]
pub struct PointLight {
    pub pos: Vec3,
    pub color: Vec3,
    pub k_l: f64,
    pub k_q: f64,
    pub cos_outer: f64,
    pub cos_inner: f64,
    pub dir: Vec3,
}

pub type Rgb = Vec3;

const SUN_DISTANCE: f64 = 10000.0;

fn sun(v: &Vec3, gray: f64) -> Sun {
    let (k, c) = (SUN_DISTANCE / length_hypot(v), gray / 255.0);
    Sun { pos: v.map(|x| x * k), color: [c; 3], attenuation: 1.0 / (SUN_DISTANCE * SUN_DISTANCE), radius: 1.0 }
}

/// The designer's three suns, there when it has no star (DaDesignBase::GetRenderLightsRecursive, OpenShoresMain@1c4a45c
/// src/lib/atom/entities/design/dadesignbase.cpp:73-98).
pub fn designer_suns() -> &'static [Sun; 3] {
    static SUNS: OnceLock<[Sun; 3]> = OnceLock::new();
    SUNS.get_or_init(|| [sun(&[0.0, 0.0, SUN_DISTANCE], 220.0), sun(&[-669.0, -743.0, -1.0], 192.0), sun(&[697.0, 627.0, -348.0], 160.0)])
}

/// AuGLLight::MaxAmbientStarlight (OpenShoresMain@1c4a45c src/lib/graphics/augllight.h:245-248): the edit view's ambient
/// (OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesigner.cpp:4551-4557).
pub const EDIT_AMBIENT: f64 = 0.25;
/// The ambient of a ship with no solar system round it, as the Preview's is (DaAtom::SceneRenderParameters,
/// OpenShoresMain@5972fc2 src/lib/atom/entities/base/daatom.cpp:6883-6890; DaDesignBase::FindParentSolarSystemInEnv is null,
/// OpenShoresMain@5972fc2 src/lib/atom/entities/design/dadesignbase.cpp:157-165).
pub const PREVIEW_AMBIENT: f64 = 0.2;

/// What Sc.f.glsl takes for one pixel.
#[derive(Clone, Default)]
pub struct Fragment {
    /// The surface texel: r, g, b, a.
    pub texel: [f32; 4],
    /// Paint r, g, b and its blend amount.
    pub paint: [f64; 4],
    /// The interpolated vertex color.
    pub color: [f32; 3],
    /// The face's opacity (the vertex color's alpha).
    pub opacity: f64,
    /// The uniform glow: a window's or a lit lens's (and the edit view's tint on back faces).
    pub glow: Vec3,
    /// The effect texel and its intensity, for a face whose effect is working; None otherwise.
    pub effect: Option<[f32; 4]>,
    pub intensity: f64,
}

/// A look's exterior lights, the ship's own aside (scene.rs adds it). In flight the suns are the stars of the place, which
/// a design doesn't say: the first designer sun stands in. The edit look's ambient turns with the eye (up_is_eye).
pub fn lights_of(look: Look) -> Lights {
    let edit = look == Look::Edit;
    let suns = &designer_suns()[..if look == Look::Flight { 1 } else { 3 }];
    Lights { suns: suns.to_vec(), points: vec![], ambient: [if edit { EDIT_AMBIENT } else { PREVIEW_AMBIENT }; 3], up: [0.0, 0.0, 1.0], up_is_eye: edit.then_some(true) }
}

/// Lights `l` seen by an eye whose back (unit, toward the viewer, design space) is `back`: the ambient's up set to it where
/// it turns with the eye (up_is_eye).
pub fn lights_for_eye(l: &Lights, back: &Vec3) -> Lights {
    Lights { up: if l.up_is_eye == Some(true) { *back } else { l.up }, ..l.clone() }
}

/// What a cut-open room is lit by in a cutaway, in place of the game's light: a lamp at the eye, so every face turned to it
/// is bright and one seen edge on is still at INSPECTION_FLOOR. Not the game's: it is for seeing what is there.
pub const INSPECTION_FLOOR: f64 = 0.45;

pub fn inspection_light(facing: f64) -> f64 {
    INSPECTION_FLOOR + (1.0 - INSPECTION_FLOOR) * js_min(1.0, facing.abs())
}

/// A light's channel from 0 to 1; 0 for one that is no number, as the shader's clamp gives it.
fn channel(x: f64) -> f64 {
    if x > 0.0 { js_min(x, 1.0) } else { 0.0 }
}

/// The specular share of a light at unit vector `l` (H_SunLight.glsl): the half vector's cosine to the shine.
fn specular(l: &Vec3, n: &Vec3, v: &Vec3, shine: f64, reflectivity: f64) -> f64 {
    let h: Vec3 = std::array::from_fn(|k| l[k] + v[k]);
    let len = length_hypot(&h);
    let nh = if len > 0.0 { dot(n, &h) / len } else { 0.0 };
    jsmath::pow(js_max(0.0, nh), shine) * reflectivity
}

/// computeLighting (OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/H_SunLight.glsl:301-382, computeSunLight,
/// OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/H_SunLight.glsl:218-272) at point p with unit normal n, seen
/// along unit vector v (from p to the eye): the spherical ambient, then each sun's diffuse (over its disk's angle, with its
/// attenuation) and specular (reflectivity times (N.H)^shine, for shine >= 1 and a lit side), then each lamp's, clamped to
/// 0..1. The game's shadows (with per-pixel lighting and its Shadows setting) are not drawn. Whoever keeps the answer keeps
/// it as 32-bit floats, as the shader does.
pub fn compute_lighting(l: &Lights, shine: f64, reflectivity: f64, p: &Vec3, n: &Vec3, v: &Vec3) -> Vec3 {
    let amb = (dot(n, &l.up) + 1.0) / 2.0;
    let mut out = l.ambient.map(|a| a * amb);
    let shiny = shine >= 1.0 && reflectivity != 0.0;
    for s in &l.suns {
        let to: Vec3 = std::array::from_fn(|k| s.pos[k] - p[k]);
        let d2 = dot(&to, &to);
        let d = d2.sqrt();
        let at = to.map(|x| x / d);
        let nl = dot(n, &at);
        let attenuation = 1.0 / (s.attenuation * d2);
        let disk = jsmath::atan2(s.radius, d);
        let ang = jsmath::acos(js_max(-1.0, js_min(1.0, nl)));
        let nl = js_max(js_max(nl, jsmath::cos(ang + disk)), jsmath::cos(ang - disk));
        if nl.is_nan() || nl <= 0.0 {
            continue;
        }
        let mut k = nl;
        if shiny {
            k += specular(&at, n, v, shine, reflectivity);
        }
        k *= attenuation;
        for (o, c) in out.iter_mut().zip(&s.color) {
            *o += c * k;
        }
    }
    for s in &l.points {
        // computePointLight and the spotlight (OpenShoresMain@5972fc2
        // src/lib/graphics/resources/shaders/H_SunLight.glsl:273-303, 347-355).
        let to: Vec3 = std::array::from_fn(|k| s.pos[k] - p[k]);
        let d = length(&to);
        if d.is_nan() || d <= 0.0 {
            continue; // at the lamp itself: no direction (undefined in the shader)
        }
        let at = to.map(|x| x / d);
        let nl = dot(n, &at);
        if nl.is_nan() || nl <= 0.0 {
            continue;
        }
        let mut k = nl;
        if shiny {
            k += specular(&at, n, v, shine, reflectivity);
        }
        k /= s.k_l * d + s.k_q * d * d;
        if s.cos_outer > -1.0 || s.cos_inner > -1.0 {
            let t = channel((-dot(&at, &s.dir) - s.cos_outer) / (s.cos_inner - s.cos_outer));
            k *= t * t * (3.0 - 2.0 * t);
        }
        if k.is_nan() {
            continue; // a bulb's own nonsense
        }
        for (o, c) in out.iter_mut().zip(&s.color) {
            *o += c * k;
        }
    }
    out.map(channel)
}

/// OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.v.glsl:66-70 (per pixel, OpenShoresMain@5972fc2
/// src/lib/graphics/resources/shaders/Sc.f.glsl:88-89): a lit channel mixed toward white by self-illumination, then the
/// corner's glow added, at most 1. Through patGlow, which gives a face with no look its own self-illumination and glow
/// (OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/H_PatternVert.glsl:84-91).
pub fn lit_channel(lit: f64, self_illumination: f64, glow: f64) -> f64 {
    js_min(1.0, lit + (1.0 - lit) * self_illumination + glow)
}

/// OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:75-126 for effect applications 0 and 2: writes r, g,
/// b, a into `out`; false when discarded. Left out: the pattern a face with a look gets, the cloak and the dither noise
/// (OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:80-81, 77, 127-129).
pub fn shade_fragment(f: &Fragment, out: &mut [f32; 4]) -> bool {
    let texel = f.texel.map(f64::from);
    if texel[3] <= DISCARD_ALPHA {
        return false;
    }
    let mut a = texel[3] * f.opacity;
    for k in 0..3 {
        let t = texel[k];
        out[k] = js_min(1.0, (t + (f.paint[k] - t) * f.paint[3]) * f64::from(f.color[k]) + f.glow[k]) as f32;
    }
    if let Some(effect) = f.effect.map(|e| e.map(f64::from)) {
        let ea = effect[3] * f.intensity;
        for k in 0..3 {
            let o = f64::from(out[k]);
            out[k] = (o + (effect[k] * f.intensity - o) * ea) as f32;
        }
        a = js_max(ea, a);
    }
    out[3] = a as f32;
    true
}

// ------------------------------------------------------------------ rooms and windows

/// Fluorescent Tube Daylight and Cool White (OpenShoresMain@5972fc2 src/lib/graphics/augllight.cpp:41, 45).
const DAYLIGHT: Vec3 = [249.0 / 255.0, 251.0 / 255.0, 1.0];
const COOL_WHITE: Vec3 = [1.0, 249.0 / 255.0, 230.0 / 255.0];
/// AmbientLitInterior, AmbientLitInteriorDim, AmbientDarkInterior (OpenShoresMain@5972fc2
/// src/lib/graphics/augllight.h:151-221).
const LIT: f64 = 0.7;
const LIT_DIM: f64 = 0.2;
const DARK_INTERIOR: f64 = 12.0 / 256.0;
/// The share of the outside's ambient a sunlit room gets (OpenShoresMain@5972fc2
/// src/lib/atom/entities/vehicles/dasc.cpp:6504-6506).
const SUNLIT_SHARE: f64 = 0.85;

/// A room's lamps, or `dark` when they are off.
fn lamps(light: f64, dark: f64) -> Vec3 {
    if light == interior_light::BRIGHT {
        DAYLIGHT.map(|c| c * LIT)
    } else if light == interior_light::DIM {
        COOL_WHITE.map(|c| c * LIT_DIM)
    } else {
        [dark; 3]
    }
}

/// DaSc::InteriorAmbientLight (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:6455-6523), the ship powered:
/// a room's ambient, with .85 of the outside's when it is sunlit.
pub fn interior_ambient(light: f64, sunlit: bool, outside: &Vec3) -> Vec3 {
    let (c, s) = (lamps(light, DARK_INTERIOR), if sunlit { SUNLIT_SHARE } else { 0.0 });
    std::array::from_fn(|k| channel(c[k] + outside[k] * s))
}

/// DaSc::WindowSurfaceGlow (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:6402-6453), the ship powered:
/// what its room's light adds to a window.
pub fn window_glow(light: f64) -> Vec3 {
    lamps(light, 0.0)
}

/// The light of a facade window (one whose name is no room's): the game rolls 60% Bright, 15% Dim, 25% Dark when it makes
/// the ship's buffers (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3505-3515). Here the roll comes from
/// the name (its UTF-16 units), so a picture repeats.
pub fn facade_light(name: &[u16]) -> f64 {
    let mut h = name.iter().fold(0x811c_9dc5_u32, |h, c| (h ^ u32::from(*c)).wrapping_mul(0x0100_0193));
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    match h % 100 + 1 {
        ..=60 => interior_light::BRIGHT,
        61..=75 => interior_light::DIM,
        _ => interior_light::DARK,
    }
}
