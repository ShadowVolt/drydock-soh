// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Draws a scene as the game's ship shader does, on the software rasterizer (render/game-draw.ts): the fixed order of
//! scene.rs, per-corner (or per-pixel) light, filtered textures, back faces culled, an opaque pass with GL_LESS, decals
//! blended with a polygon offset and GL_LEQUAL, light sprites added, then everything with an opacity other than 1 blended
//! in order with depth written (DaSc::RenderScShader, RenderScShaderBlend, RenderLightSprites,
//! OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:17605-17931, 15635-15741). What the game doesn't have is
//! kept where it is a way of seeing: a cutaway's back faces and the highlight's tint.

use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::jsmath::{hypot3, log2, tan};
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::{JsMap, JsSet};
use crate::planned::Makers;
use crate::render::cameras::{to_camera, Camera};
use crate::render::effect_clock::{EffectClock, EffectDesign, EffectState};
use crate::render::hull_states::{shield_strength, HullState, Shield, Streaks, SHIELD_COLOR, SHIELD_PICTURE, STREAK_PICTURE};
use crate::render::lighting::{compute_lighting, inspection_light, lights_for_eye, lit_channel, shade_fragment, Fragment, Lights, Look, DISCARD_ALPHA};
use crate::render::raster::{clip_project, scan_tri, ClipPlane, Frame, ScreenTri};
use crate::render::sampler::{decode_texture, effect_shows, effect_texture, game_image, lod_of, sample_filtered_f32, Texture};
use crate::render::scene::{effect_works, layers, Scene, Sprite, SpriteOf, ENGINE_GLOW, LIFT};
use crate::vec3::{add, cross, dot, each, sub, Vec3};
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub struct GameDrawOptions<'a> {
    pub look: Look,
    pub per_pixel: bool,
    pub cutaway: bool,
    /// A cutaway's rooms and what is in them are lit for inspection, not as the game lights them.
    pub inspect: bool,
    /// Highlighted parts, by id.
    pub highlight: JsSet<PartId>,
    pub highlight_color: Vec3,
    /// Buffer pixels a side of an image pixel.
    pub ss: f64,
    pub planes: Vec<ClipPlane>,
    /// Windows drawn solid: the inside of the ship isn't drawn (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:17835-17846).
    pub solid_windows: bool,
    /// Light sprites are drawn over the background too (a light one would only turn white).
    pub glow_on_background: bool,
    /// Field of view, degrees: what an orthographic view's sprites are sized as.
    pub fov_deg: f64,
    /// Runs when the opaque surfaces and their decals are drawn, before anything blended over them (the outlines): the frame and the normals.
    pub after_opaque: Box<dyn Fn(&mut Frame, &[f32]) + 'a>,
    /// How surface effects show, and the clock and time (ms) their frames are read at (render/effect-clock.ts).
    pub effects: EffectState,
    pub effect_clock: EffectClock,
    pub effect_ms: f64,
    /// The design is an aerial platform: its maneuver drive shows Low (render/effect-clock.ts effectImage).
    pub aerial_platform: Option<bool>,
    /// The state the hull is in, for a ship not at rest in the Preview; None draws it as the Preview does.
    pub hull: Option<HullDraw>,
}

/// What a ship's state adds to its picture (hull_states.rs).
pub struct HullDraw {
    /// Which frames the surface effects show, in place of the Preview's.
    pub state: HullState,
    /// The engines' glows, in place of the scene's own, and their streaks.
    pub streaks: Streaks,
    pub shield: Option<Shield>,
}

#[derive(Clone)]
pub struct GameDrawResult {
    /// Unit camera-space face normals of the triangles drawn, three a triangle, toward the eye (for the outlines).
    pub normals: Vec<f32>,
    /// Whether each triangle belongs to a highlighted part.
    pub is_hl: Vec<u8>,
    /// The nearest translucent triangle drawn at each pixel, in front of the opaque one in `f.id`; -1 for none.
    pub blend_top: Vec<i32>,
    pub notes: Vec<String>,
}

/// A reference picture to draw: its texture, center, right and up (unit), width in feet and opacity.
#[derive(Clone)]
pub struct DrawnReference<'a> {
    pub tex: &'a Texture,
    pub origin: Vec3,
    pub u: Vec3,
    pub v: Vec3,
    pub width_ft: f64,
    pub opacity: f64,
}

#[derive(Clone)]
pub struct DrawReferencesResult {
    pub on_cut: Vec<bool>,
}

/// The share a cutaway's back faces keep of their light, so an inside reads as one.
const INSIDE: f64 = 0.6;
/// The edit view adds this to back faces, which it shows (DesignerShowBacks, on by default: OpenShoresMain@5972fc2
/// src/lib/client/core/auclientglobal.cpp:309; DesignerDefaultBackColor, OpenShoresMain@5972fc2
/// src/lib/global/core/auglobal.cpp:1522-1525; OpenShoresMain@5972fc2
/// src/lib/atom/entities/design/dadesigner.cpp:5104-5128).
const BACK_GLOW: Vec3 = [128.0 / 255.0, 128.0 / 255.0, 0.0];
const HIGHLIGHT_MIX: f64 = 0.65;
/// A blended pixel at least this solid counts as a surface: outlines and overlays see it.
const SOLID: f64 = 0.5;
/// A 24-bit depth buffer's step with the near plane at 1 ft, in 1/t (the designer's; see polygon_offset).
const DEPTH_UNIT: f64 = 1.0 / 16_777_216.0;
/// The largest point sprite drawn, in such a window's pixels a side (GL_POINT_SIZE_RANGE's end is the driver's).
const SPRITE_MAX: f64 = 2048.0;

/// The game window that light sprites are sized for, in pixels from its eye to its picture plane: one 1440 pixels tall
/// with the default vertical field of view, 60 degrees (OpenShoresMain@5972fc2 src/lib/global/core/auglobal.cpp:178-180;
/// AuMatrix4x4::Perspective, OpenShoresMain@5972fc2 src/lib/math/aumatrix4x4.h:774-786). The game sizes a sprite in window
/// pixels whatever the window or field of view (gl_PointSize, OpenShoresMain@5972fc2
/// src/lib/graphics/resources/shaders/SpriteSize.v.glsl:18), so the taller the window, the smaller the glow against the
/// ship. Scaled by the picture's own focal length instead, a glow is against the ship what it is in that window, at any
/// image size. The source names no window size: the 1440 is a choice.
pub fn sprite_window_focal() -> f64 {
    720.0 / tan(PI / 6.0)
}

/// glPolygonOffset(factor, units) as an amount added to a depth key, for a triangle of the screen: the key is 1/t
/// (perspective) or -t (orthographic), larger nearer, and a window's depth is a linear function of it, so factor -1 is
/// the key's own steepest slope over an image pixel.
pub fn polygon_offset(t: &ScreenTri, factor: f64, units: f64, unit: f64, ss: f64) -> f64 {
    let ([x0, x1, x2], [y0, y1, y2], [k0, k1, k2]) = (t.x, t.y, t.k);
    let area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
    if area == 0.0 {
        return 0.0;
    }
    let dx = ((k1 - k0) * (y2 - y0) - (k2 - k0) * (y1 - y0)) / area;
    let dy = ((k2 - k0) * (x1 - x0) - (k1 - k0) * (x2 - x0)) / area;
    -factor * js_max(dx.abs(), dy.abs()) * ss - units * unit
}

/// SpriteSize.v.glsl: a point sprite's side in pixels at clip-space depth z.
pub fn sprite_size(size: f64, z: f64) -> f64 {
    js_min(size, js_max(0.0, size / (0.2 * (z + 3.0))))
}

/// How a triangle is seen.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Unseen,
    Front,
    /// From behind, in a cutaway.
    CutBack,
    /// From behind, in the edit view.
    EditBack,
}

fn or_1(x: f64) -> f64 {
    if x == 0.0 || x.is_nan() { 1.0 } else { x }
}

/// A surface effect's frame; `lit`: mixed into the surface before the light falls on it (hull_states.rs ShownEffect).
struct EffectFrame {
    tex: Arc<Texture>,
    lit: bool,
}

/// The frame effect `e` shows, None where it couldn't be read; None at all for an effect that doesn't show.
fn effect_frame(e: u8, o: &GameDrawOptions<'_>) -> Option<Option<EffectFrame>> {
    if let Some(h) = &o.hull {
        let shown = h.state.effect(e, &o.effect_clock).filter(|_| o.effects != EffectState::Off)?;
        return Some(game_image(&shown.file).map(|tex| EffectFrame { tex, lit: shown.lit }));
    }
    let design = EffectDesign { aerial_platform: Some(o.aerial_platform == Some(true)) };
    let frame = || effect_texture(f64::from(e), Some(o.effects), Some(&o.effect_clock), Some(o.effect_ms), &design);
    effect_works(f64::from(e), o.look, Some(o.effects)).then(|| frame().map(|tex| EffectFrame { tex, lit: false }))
}

/// What the pixels are shaded from, and the answers kept from one to the next.
struct Painter<'a> {
    scene: &'a Scene,
    cam: &'a Camera,
    o: &'a GameDrawOptions<'a>,
    n: usize,
    width: usize,
    /// Unit camera-space normals, and each triangle's corners in camera space.
    normals: Vec<f32>,
    cam_pos: Vec<f64>,
    side: Vec<Side>,
    is_hl: Vec<u8>,
    /// The way to the eye from every point of an orthographic view.
    back: Vec3,
    /// Each light set as this eye sees it, for the fronts and for a cutaway's backs: the edit look's ambient turns with the
    /// eye (lights_for_eye).
    eye_sets: Vec<[Lights; 2]>,
    /// For each triangle, the matrix that takes a pixel's ray to its barycentric coordinates, made when first needed.
    bary: Vec<Option<Box<[f64; 9]>>>,
    /// The pixel's coordinates b0, b1, b2, then their change over an image pixel right and one down.
    b: [f64; 9],
    step: f64,
    vertex_color: Vec<f32>,
    lit_done: Vec<bool>,
    /// The frame each working effect of the scene shows; None where it couldn't be read.
    effects: BTreeMap<u8, Option<EffectFrame>>,
    effects_unread: bool,
    texel: [f32; 4],
    color: [f32; 3],
    /// The pixel shaded: r, g, b, a.
    out: [f32; 4],
}

/// The filtered texel of `t` at the pixel located (`b`), by the corners' coordinates in `uv`.
fn texel_at(t: &Texture, b: &[f64; 9], i: usize, uv: &[f32], out: &mut [f32; 4]) {
    let j = 6 * i;
    let [u0, v0, u1, v1, u2, v2] = each([0, 1, 2, 3, 4, 5], |k| f64::from(uv[j + k]));
    let lod = lod_of(
        t,
        b[3] * u0 + b[4] * u1 + b[5] * u2,
        b[3] * v0 + b[4] * v1 + b[5] * v2,
        b[6] * u0 + b[7] * u1 + b[8] * u2,
        b[6] * v0 + b[7] * v1 + b[8] * v2,
    );
    *out = sample_filtered_f32(t, b[0] * u0 + b[1] * u1 + b[2] * u2, b[0] * v0 + b[1] * v1 + b[2] * v2, lod);
}

fn texture_of(scene: &Scene, i: usize) -> &Texture {
    match scene.own_index[i] {
        own @ 0.. => &scene.own[own as usize],
        _ => &scene.tex.slots[scene.slot[i] as usize],
    }
}

impl<'a> Painter<'a> {
    /// Every triangle in camera space and which way it is seen; and the span of the distances.
    fn new(scene: &'a Scene, cam: &'a Camera, o: &'a GameDrawOptions<'a>, width: usize) -> Result<(Painter<'a>, f64, f64), SohError> {
        let n = scene.n as usize;
        let mut normals = vec![0f32; 3 * n];
        let mut is_hl = vec![0u8; n];
        let mut side = vec![Side::Unseen; n];
        let mut cam_pos = Vec::with_capacity(9 * n);
        let (mut t_lo, mut t_hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for i in 0..n {
            for p in scene.pos[9 * i..9 * i + 9].as_chunks::<3>().0 {
                let q = to_camera(cam, p);
                if q[2] < t_lo {
                    t_lo = q[2];
                }
                if q[2] > t_hi {
                    t_hi = q[2];
                }
                cam_pos.extend(q);
            }
            // Outward normal: the game stores corners clockwise seen from outside, so in world space it is (c - a) × (b - a).
            // Camera space (right, up, forward) is left-handed, which flips a cross product: there it is (b - a) × (c - a).
            let c: &[f64] = &cam_pos[9 * i..];
            let e1 = [c[3] - c[0], c[4] - c[1], c[5] - c[2]];
            let e2 = [c[6] - c[0], c[7] - c[1], c[8] - c[2]];
            let m = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
            let len = hypot3(m[0], m[1], m[2]);
            if len.is_nan() || len <= 0.0 {
                continue;
            }
            let facing = if cam.ortho { m[2] < 0.0 } else { m[0] * c[0] + m[1] * c[1] + m[2] * c[2] < 0.0 };
            // glFrontFace(GL_CW), glCullFace(GL_BACK): OpenShoresMain@5972fc2 src/lib/designer/core/audesignerview.cpp:3299-3301.
            side[i] = match (facing, o.cutaway) {
                (true, _) => Side::Front,
                (false, true) if scene.room[i] != 0 => Side::Unseen,
                (false, true) => Side::CutBack,
                (false, false) if o.look == Look::Edit => Side::EditBack,
                (false, false) => Side::Unseen,
            };
            let k = (if facing { 1.0 } else { -1.0 }) / len;
            (0..3).for_each(|a| normals[3 * i + a] = (m[a] * k) as f32);
            is_hl[i] = u8::from(o.highlight.has(&PartId(scene.part[i] as u16)));
        }
        let back = cam.fwd.map(|x| -x);
        let mut effects = BTreeMap::new();
        for &e in &scene.effect {
            if e != 0 && !effects.contains_key(&e) {
                if let Some(frame) = effect_frame(e, o) {
                    effects.insert(e, frame);
                }
            }
        }
        let corners = if o.per_pixel { 0 } else { n };
        let painter = Painter {
            scene,
            cam,
            o,
            n,
            width,
            normals,
            cam_pos,
            side,
            is_hl,
            back,
            eye_sets: scene.lights.iter().map(|set| [lights_for_eye(&set.lights, &back), lights_for_eye(&set.behind, &back)]).collect(),
            bary: vec![None; n],
            b: [0.0; 9],
            step: o.ss / cam.scale,
            vertex_color: vec![0.0; 9 * corners],
            lit_done: vec![false; corners],
            effects,
            effects_unread: false,
            texel: [0.0; 4],
            color: [0.0; 3],
            out: [0.0; 4],
        };
        Ok((painter, t_lo, t_hi))
    }

    /// Triangle i's matrix (free of infinities only for a triangle seen from its side of the eye, which is all that covers
    /// pixels).
    fn bary_of(&mut self, i: usize) -> &[f64; 9] {
        let (v, persp) = (&self.cam_pos[9 * i..9 * i + 9], !self.cam.ortho);
        self.bary[i].get_or_insert_with(|| {
            let (a, b, c, d, e, g) = (v[0], v[3], v[6], v[1], v[4], v[7]);
            let [p, q, s] = if persp { [v[2], v[5], v[8]] } else { [1.0; 3] };
            let (m0, m3, m6) = (e * s - g * q, g * p - d * s, d * q - e * p);
            let k = 1.0 / (a * m0 + b * m3 + c * m6);
            Box::new([m0 * k, (c * q - b * s) * k, (b * g - c * e) * k, m3 * k, (a * s - c * p) * k, (c * d - a * g) * k, m6 * k, (b * p - a * q) * k, (a * e - b * d) * k])
        })
    }

    /// Works out where buffer pixel p is in triangle i.
    fn locate(&mut self, i: usize, p: usize) {
        let (cam, step) = (self.cam, self.step);
        let x = ((p % self.width) as f64 + 0.5 - cam.cx) / cam.scale;
        let y = (cam.cy - ((p / self.width) as f64 + 0.5)) / cam.scale;
        let m = *self.bary_of(i);
        let w = each([0, 3, 6], |r| m[r] * x + m[r + 1] * y + m[r + 2]);
        let b = &mut self.b;
        if cam.ortho {
            for k in 0..3 {
                b[k] = w[k];
                b[3 + k] = m[3 * k] * step;
                b[6 + k] = -m[3 * k + 1] * step;
            }
            return;
        }
        let s = 1.0 / (w[0] + w[1] + w[2]);
        let (sx, sy) = ((m[0] + m[3] + m[6]) * step, -(m[1] + m[4] + m[7]) * step);
        for k in 0..3 {
            b[k] = w[k] * s;
            b[3 + k] = (m[3 * k] * step - b[k] * sx) * s;
            b[6 + k] = (-m[3 * k + 1] * step - b[k] * sy) * s;
        }
    }

    fn emit(&self, i: usize) -> f64 {
        if self.scene.bright[i] != 0 { 1.0 } else { f64::from(self.scene.emit[i]) }
    }

    /// Sc.v.glsl: each corner's color, from its stored normal.
    fn light_corners(&mut self, i: usize) {
        if std::mem::replace(&mut self.lit_done[i], true) {
            return;
        }
        let (scene, em) = (self.scene, self.emit(i));
        let behind = self.side[i] == Side::CutBack;
        let (flip, share) = if behind { (-1.0, INSIDE) } else { (1.0, 1.0) };
        let l = &self.eye_sets[scene.light[i] as usize][usize::from(behind)];
        for c in 0..3 {
            let j = 9 * i + 3 * c;
            let p = [scene.pos[j], scene.pos[j + 1], scene.pos[j + 2]];
            let mut v = self.back;
            if !self.cam.ortho {
                v = each([0, 1, 2], |k| self.cam.origin[k] - p[k]);
                let d = or_1(hypot3(v[0], v[1], v[2]));
                v = each(v, |x| x / d);
            }
            let nrm = each([0, 1, 2], |k| f64::from(scene.normal[j + k]) * flip);
            let lit = compute_lighting(l, f64::from(scene.shine[i]), f64::from(scene.reflect[i]), &p, &nrm, &v);
            for k in 0..3 {
                self.vertex_color[j + k] = lit_channel(f64::from(lit[k] as f32) * share, em, f64::from(scene.glow[j + k])) as f32;
            }
        }
    }

    /// A corner value of triangle i (three a corner) at the pixel located.
    fn mixed(&self, of: &[f32], i: usize, k: usize) -> f64 {
        let (j, b) = (9 * i + k, &self.b);
        b[0] * f64::from(of[j]) + b[1] * f64::from(of[j + 3]) + b[2] * f64::from(of[j + 6])
    }

    /// A cut-open room's inspection light at the pixel located: the same from every side the eye is on.
    fn inspect_at(&mut self, i: usize) {
        let (j, nrm) = (9 * i, &self.normals);
        let mut v = [0.0, 0.0, -1.0];
        if !self.cam.ortho {
            for k in 0..3 {
                (0..3).for_each(|a| v[a] -= self.b[k] * self.cam_pos[j + 3 * k + a]);
            }
            v[2] += 1.0;
        }
        let facing = f64::from(nrm[3 * i]) * v[0] + f64::from(nrm[3 * i + 1]) * v[1] + f64::from(nrm[3 * i + 2]) * v[2];
        let light = inspection_light(facing / or_1(hypot3(v[0], v[1], v[2])));
        let em = self.emit(i);
        self.color = each([0, 1, 2], |k| lit_channel(light, em, self.mixed(&self.scene.glow, i, k)) as f32);
    }

    /// The vertex color at the pixel located, into `color`.
    fn color_at(&mut self, i: usize) {
        if !self.o.per_pixel {
            self.light_corners(i);
            self.color = each([0, 1, 2], |k| self.mixed(&self.vertex_color, i, k) as f32);
            return;
        }
        let (scene, j, b) = (self.scene, 9 * i, self.b);
        let behind = self.side[i] == Side::CutBack;
        let mut nrm = each([0, 1, 2], |k| self.mixed(&scene.normal, i, k));
        let l = (if behind { -1.0 } else { 1.0 }) / or_1(hypot3(nrm[0], nrm[1], nrm[2]));
        nrm = each(nrm, |x| x * l);
        let p = each([0, 1, 2], |k| b[0] * scene.pos[j + k] + b[1] * scene.pos[j + 3 + k] + b[2] * scene.pos[j + 6 + k]);
        let mut v = self.back;
        if !self.cam.ortho {
            v = each([0, 1, 2], |k| self.cam.origin[k] - p[k]);
            let d = or_1(hypot3(v[0], v[1], v[2]));
            v = each(v, |x| x / d);
        }
        let lit = compute_lighting(&self.eye_sets[scene.light[i] as usize][usize::from(behind)], f64::from(scene.shine[i]), f64::from(scene.reflect[i]), &p, &nrm, &v);
        let (em, share) = (self.emit(i), if behind { INSIDE } else { 1.0 });
        self.color = each([0, 1, 2], |k| lit_channel(f64::from(lit[k] as f32) * share, em, self.mixed(&scene.glow, i, k)) as f32);
    }

    /// Whether the surface texel of triangle i at buffer pixel p is there: the pixel located, and its texel read.
    fn covers(&mut self, i: usize, p: usize) -> bool {
        self.locate(i, p);
        texel_at(texture_of(self.scene, i), &self.b, i, &self.scene.uv, &mut self.texel);
        f64::from(self.texel[3]) > DISCARD_ALPHA || self.texel[3].is_nan()
    }

    /// Shades triangle i at buffer pixel p into `out`, the highlight's tint included; false when the pixel is cut out.
    fn shade(&mut self, i: usize, p: usize) -> bool {
        if !self.covers(i, p) {
            return false;
        }
        let scene = self.scene;
        let lifted = self.o.inspect && scene.inside[i] == 1;
        if lifted {
            self.inspect_at(i);
        } else {
            self.color_at(i);
        }
        let mut paint = each([0, 1, 2, 3], |k| f64::from(scene.paint[4 * i + k]));
        if lifted && scene.bright[i] == 0 {
            for k in 0..3 {
                self.texel[k] = (LIFT + (1.0 - LIFT) * f64::from(self.texel[k])) as f32;
                paint[k] = LIFT + (1.0 - LIFT) * paint[k];
            }
        }
        let mut frag = Fragment {
            texel: self.texel,
            paint,
            color: self.color,
            opacity: f64::from(scene.opacity[i]),
            glow: if self.side[i] == Side::EditBack { BACK_GLOW } else { scene.lights[scene.light[i] as usize].glow },
            effect: None,
            intensity: 1.0,
        };
        match self.effects.get(&scene.effect[i]) {
            // Damage: over the painted surface, by its own alpha alone, and lit with it (Sc.f.glsl's effectApply 1).
            Some(Some(t)) if t.lit => {
                let mut eff = [0f32; 4];
                texel_at(&t.tex, &self.b, i, &scene.euv, &mut eff);
                for k in 0..3 {
                    let was = f64::from(frag.texel[k]);
                    let painted = was + (frag.paint[k] - was) * frag.paint[3];
                    frag.texel[k] = (painted + (f64::from(eff[k]) - painted) * f64::from(eff[3])) as f32;
                }
                frag.paint[3] = 0.0;
            }
            Some(Some(t)) => {
                let mut eff = [0f32; 4];
                texel_at(&t.tex, &self.b, i, &scene.euv, &mut eff);
                frag.effect = Some(eff);
                let e = each([0, 1, 2], |k| f64::from(scene.eint[3 * i + k]));
                frag.intensity = self.b[0] * e[0] + self.b[1] * e[1] + self.b[2] * e[2];
            }
            Some(None) if !self.effects_unread => self.effects_unread = self.o.hull.is_some() || effect_shows(f64::from(scene.effect[i])),
            _ => {}
        }
        shade_fragment(&frag, &mut self.out);
        if self.is_hl[i] != 0 {
            let [r, g, b] = each(self.color, f64::from);
            let s = (r + g + b) / 3.0;
            for k in 0..3 {
                let was = f64::from(self.out[k]);
                self.out[k] = (was + (self.o.highlight_color[k] * s - was) * HIGHLIGHT_MIX) as f32;
            }
        }
        true
    }

    fn screen_tris(&self, i: usize) -> Vec<ScreenTri> {
        let c = self.cam_pos[9 * i..9 * i + 9].as_chunks::<3>().0;
        clip_project(self.cam, &c[0], &c[1], &c[2], &self.o.planes)
    }

    fn is_decal(&self, i: usize) -> bool {
        (layers::DECAL..=layers::OWN_DECAL).contains(&f64::from(self.scene.layer[i]))
    }

    /// One of the game's own models (game_models.rs).
    fn is_model(&self, i: usize) -> bool {
        f64::from(self.scene.layer[i]) == layers::MODEL
    }

    /// RenderTriangles' test (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:1079, 2272).
    fn is_opaque(&self, i: usize) -> bool {
        self.scene.opacity[i] == 1.0
    }

    /// The triangles `want` accepts in the order drawn. The edit view draws each buffer's back faces after its front ones
    /// (OpenShoresMain@5972fc2 src/lib/atom/entities/design/dadesigner.cpp:5104-5118).
    fn in_order(&self, want: impl Fn(usize) -> bool) -> Vec<usize> {
        let mut out = Vec::with_capacity(self.n);
        for buffer in self.scene.order.chunk_by(|a, b| self.scene.layer[*a as usize] == self.scene.layer[*b as usize]) {
            let of = |sides: &'static [Side]| buffer.iter().map(|i| *i as usize).filter(move |i| sides.contains(&self.side[*i]));
            out.extend(of(&[Side::Front, Side::CutBack]).filter(|i| want(*i)));
            if self.o.look == Look::Edit {
                out.extend(of(&[Side::EditBack]).filter(|i| want(*i)));
            }
        }
        out
    }

    /// Blends the pixel shaded over what is at p.
    fn blend(&self, rgb: &mut [f32], p: usize, a: f64) {
        for (to, from) in rgb[3 * p..3 * p + 3].iter_mut().zip(self.out) {
            let was = f64::from(*to);
            *to = (was + (f64::from(from) - was) * a) as f32;
        }
    }

    fn alpha(&self) -> f64 {
        js_max(0.0, js_min(1.0, f64::from(self.out[3])))
    }
}

/// Draws the scene into the frame.
pub fn draw_game(f: &mut Frame, scene: &Scene, cam: &Camera, o: &GameDrawOptions<'_>) -> Result<GameDrawResult, SohError> {
    let (w, h, size) = (f.w, f.h, f.w as usize * f.h as usize);
    let (mut at, t_lo, t_hi) = Painter::new(scene, cam, o, w as usize)?;
    let persp = !cam.ortho;
    let depth_unit = if persp { DEPTH_UNIT } else { js_max(1.0, t_hi - t_lo) * (1.0 / 1_048_576.0) };

    // ---------------------------------------------------------------- opaque surfaces (GL_LESS, no blending)
    for i in at.in_order(|i| at.is_opaque(i) && !at.is_decal(i) && !at.is_model(i)) {
        let cut = texture_of(scene, i).cut;
        for s in at.screen_tris(i) {
            scan_tri(w, h, &s, |p, k, _, _| {
                let k = k as f32;
                if k > f.depth[p] && (!cut || at.covers(i, p)) {
                    f.depth[p] = k;
                    f.id[p] = i as i32;
                }
            });
        }
    }
    for p in 0..size {
        if f.id[p] >= 0 {
            // A pixel cut out here keeps the color shaded before it, as in the original.
            at.shade(f.id[p] as usize, p);
            f.rgb[3 * p..3 * p + 3].copy_from_slice(&at.out[..3]);
        }
    }

    // ---------------------------------------------------------------- blended surfaces
    let units = if o.look == Look::Edit { -1.0 } else { 0.0 };
    // A decal's depth key passes GL_LEQUAL. One step is always let pass: in the game's 24-bit depth a decal on its own
    // surface comes out equal.
    let offset_of = |s: &ScreenTri| polygon_offset(s, -1.0, units, depth_unit, o.ss) + depth_unit;
    // Opaque decals, blended and written over the surfaces they lie on (OpenShoresMain@5972fc2
    // src/lib/atom/entities/vehicles/dasc.cpp:17726-17762).
    for i in at.in_order(|i| at.is_opaque(i) && at.is_decal(i)) {
        for s in at.screen_tris(i) {
            let off = offset_of(&s);
            scan_tri(w, h, &s, |p, k, _, _| {
                let k = (k + off) as f32;
                if k >= f.depth[p] && at.shade(i, p) {
                    let a = at.alpha();
                    at.blend(&mut f.rgb, p, a);
                    f.depth[p] = k;
                    if a >= SOLID {
                        f.id[p] = i as i32;
                    }
                }
            });
        }
    }
    // The game's own models, by themselves after the ship (DaSc::RenderEnvironmentObject, OpenShoresMain@063e763
    // src/lib/atom/entities/vehicles/dasc.cpp:9242-9573).
    if scene.layer.contains(&(layers::MODEL as u8)) {
        for i in at.in_order(|i| at.is_model(i)) {
            let cut = texture_of(scene, i).cut;
            // A display lies in the face of its console it was made from, so it is let win there.
            let step = if scene.bright[i] != 0 { depth_unit } else { 0.0 };
            for s in at.screen_tris(i) {
                scan_tri(w, h, &s, |p, k, _, _| {
                    let k = (k + step) as f32;
                    if k > f.depth[p] && (!cut || at.covers(i, p)) {
                        f.depth[p] = k;
                        f.id[p] = i as i32;
                    }
                });
            }
        }
        for p in 0..size {
            let Ok(i) = usize::try_from(f.id[p]) else { continue };
            if at.is_model(i) && at.shade(i, p) {
                f.rgb[3 * p..3 * p + 3].copy_from_slice(&at.out[..3]);
            }
        }
    }
    (o.after_opaque)(f, &at.normals);

    // Light sprites: added, tested against depth, not written (RenderLightSprites and contrails, before the blended parts).
    let mut notes = vec![];
    if o.inspect && scene.inside.contains(&1) {
        notes.push("cut-open rooms are lit for inspection, not as the game lights them (pass roomLight: true for its room light)".to_owned());
    }
    let unread = match &o.hull {
        None => draw_sprites(f, &scene.sprites, cam, o)?,
        Some(hull) => {
            let glow = |(pos, size, color): &(Vec3, f64, Vec3)| Sprite { of: SpriteOf::Engine, pos: *pos, size: *size, color: *color, file: ENGINE_GLOW.to_owned() };
            let sprites: Vec<Sprite> = scene.sprites.iter().filter(|s| s.file != ENGINE_GLOW).cloned().chain(hull.streaks.glows.iter().map(glow)).collect();
            // Both are read, whichever is missing.
            draw_streaks(f, &hull.streaks, cam, o) | draw_sprites(f, &sprites, cam, o)?
        }
    };
    if unread {
        notes.push("Drydock's copies of the game's light pictures couldn't be read, so engine glow and lights aren't drawn".to_owned());
    }

    // Everything not fully opaque, in order, depth written (RenderScShaderBlend). The overlays and outlines go by the
    // opaque surfaces, so this depth is its own.
    let mut depth2 = f.depth.clone();
    let mut first = vec![-1i32; size];
    let mut lost: JsMap<(i32, i32), f64> = JsMap::new();
    for i in at.in_order(|i| !at.is_opaque(i)) {
        let decal = at.is_decal(i);
        // Past where the inside is drawn, windows are drawn before blending is turned on (OpenShoresMain@5972fc2
        // src/lib/atom/entities/vehicles/dasc.cpp:17840-17846).
        let solid = o.solid_windows && f64::from(scene.layer[i]) == layers::WINDOW;
        for s in at.screen_tris(i) {
            let off = if decal { offset_of(&s) } else { 0.0 };
            scan_tri(w, h, &s, |p, k, _, _| {
                let k = (k + off) as f32;
                if !(k > depth2[p] || (decal && k == depth2[p])) {
                    // Behind something blended that was drawn first, in front of every opaque surface: lost, as in the game.
                    if first[p] >= 0 && k > f.depth[p] {
                        let (mine, by) = (scene.part[i], scene.part[first[p] as usize]);
                        if by != mine {
                            *lost.get_or_set((mine, by), || 0.0) += 1.0;
                        }
                    }
                    return;
                }
                if at.shade(i, p) {
                    at.blend(&mut f.rgb, p, if solid { 1.0 } else { at.alpha() });
                    depth2[p] = k;
                    first[p] = i as i32;
                }
            });
        }
    }
    if let Some(s) = o.hull.as_ref().and_then(|h| h.shield.as_ref()) {
        if draw_shield(f, s, cam, o, &depth2, &first) {
            notes.push("Drydock's copy of the game's shield picture couldn't be read, so the shield bubble isn't drawn".to_owned());
        }
    }
    let pixels = size as f64 / 1000.0;
    let mut worst: Vec<_> = lost.iter().filter(|(_, c)| **c > pixels).collect();
    worst.sort_by(|a, b| b.1.total_cmp(a.1));
    if !worst.is_empty() {
        let say: Vec<String> = worst.iter().take(3).map(|((a, b), _)| format!("part {a} behind part {b}")).collect();
        let more = if worst.len() > 3 { format!(" and {} more", worst.len() - 3) } else { String::new() };
        notes.push(format!("translucent faces hide others drawn after them, as in the game, which doesn't sort them: {}{more}. An opaque backing (opacity 1), or a Decal on one, always shows", say.join(", ")));
    }
    if at.effects_unread {
        notes.push("Drydock's copies of the game's effect frames couldn't be read, so surface effects aren't drawn".to_owned());
    }
    Ok(GameDrawResult { normals: at.normals, is_hl: at.is_hl, blend_top: first, notes })
}

/// Adds `light` to what is at p.
fn add_light(rgb: &mut [f32], p: usize, light: Vec3) {
    for (to, from) in rgb[3 * p..3 * p + 3].iter_mut().zip(light) {
        *to = js_min(1.0, f64::from(*to) + from) as f32;
    }
}

/// Adds the engines' streaks: tested against depth, not written, from both sides (PsEngineTrail::Render, OpenShoresMain@063e763
/// src/lib/global/effects/psenginetrail.cpp:147-172; the blend, OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/dasc.cpp:9636-9638). True when their picture couldn't be read.
fn draw_streaks(f: &mut Frame, s: &Streaks, cam: &Camera, o: &GameDrawOptions<'_>) -> bool {
    if s.corners.is_empty() {
        return false;
    }
    let Some(tex) = game_image(STREAK_PICTURE) else { return true };
    for [a, b, c] in s.corners.as_chunks::<3>().0 {
        let [p0, p1, p2] = [a, b, c].map(|v| to_camera(cam, &v.0));
        for t in clip_project(cam, &p0, &p1, &p2, &o.planes) {
            scan_tri(f.w, f.h, &t, |p, k, b0, b1| {
                if k > f64::from(f.depth[p]) && (f.id[p] >= 0 || o.glow_on_background) {
                    let b2 = 1.0 - b0 - b1;
                    let [u, v] = [0, 1].map(|n| b0 * a.1[n] + b1 * b.1[n] + b2 * c.1[n]);
                    let texel = sample_filtered_f32(&tex, u, v, 0.0).map(f64::from);
                    add_light(&mut f.rgb, p, [0, 1, 2].map(|n| texel[n] * s.color[n] * texel[3]));
                }
            });
        }
    }
    false
}

/// Adds the shield bubble, in the game's four passes over everything drawn (`depth`, and at each pixel the see-through triangle in
/// `first`): its outside, or from within all of it (DaVessel::RenderShieldBubble, OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/davessel.cpp:19041-19073). True when its picture couldn't be read.
fn draw_shield(f: &mut Frame, s: &Shield, cam: &Camera, o: &GameDrawOptions<'_>, depth: &[f32], first: &[i32]) -> bool {
    let Some(tex) = game_image(SHIELD_PICTURE) else { return true };
    let within = !cam.ortho && s.holds(&cam.origin);
    for [a, b, c] in s.mesh().as_chunks::<3>().0 {
        let [p0, p1, p2] = [a, b, c].map(|v| to_camera(cam, &add(&s.center, &v.0)));
        // Outward in camera space, as in Painter::new.
        let n = cross(&sub(&p1, &p0), &sub(&p2, &p0));
        let facing = if cam.ortho { n[2] < 0.0 } else { dot(&n, &p0) < 0.0 };
        if !facing && !within {
            continue;
        }
        for t in clip_project(cam, &p0, &p1, &p2, &o.planes) {
            scan_tri(f.w, f.h, &t, |p, k, b0, b1| {
                if k <= f64::from(depth[p]) || !(f.id[p] >= 0 || first[p] >= 0 || o.glow_on_background) {
                    return;
                }
                let b2 = 1.0 - b0 - b1;
                let bright = shield_strength(&[0, 1, 2].map(|n| b0 * a.0[n] + b1 * b.0[n] + b2 * c.0[n]));
                if bright <= 0.0 {
                    return;
                }
                let [u, v] = [0, 1].map(|n| b0 * a.1[n] + b1 * b.1[n] + b2 * c.1[n]);
                let mut light = [0.0; 3];
                for [du, dv] in s.offsets {
                    let texel = sample_filtered_f32(&tex, u + du, v + dv, 0.0);
                    (0..3).for_each(|n| light[n] += f64::from(texel[n]) * SHIELD_COLOR[n] * bright);
                }
                add_light(&mut f.rgb, p, light);
            });
        }
    }
    false
}

/// Adds the light sprites. True when a picture of one couldn't be read.
fn draw_sprites(f: &mut Frame, sprites: &[Sprite], cam: &Camera, o: &GameDrawOptions<'_>) -> Result<bool, SohError> {
    let persp = !cam.ortho;
    let (fw, fh) = (f64::from(f.w), f64::from(f.h));
    let window = sprite_window_focal();
    let mut pictures: HashMap<&str, Option<Arc<Texture>>> = HashMap::new();
    for sp in sprites {
        if !pictures.contains_key(sp.file.as_str()) {
            pictures.insert(&sp.file, game_image(&sp.file));
        }
        let Some(Some(t)) = pictures.get(sp.file.as_str()) else { continue };
        let [x, y, z] = to_camera(cam, &sp.pos);
        if (persp && z <= cam.near) || o.planes.iter().any(|q| q.n[0] * x + q.n[1] * y + q.n[2] * z < q.d) {
            continue;
        }
        // An orthographic view's scale is a camera's at the distance where it would be the same.
        let focal = fw / 2.0 / tan((o.fov_deg * PI) / 360.0);
        let far = if persp { z } else { focal / cam.scale };
        // Clip-space depth with a near plane at 1 ft: t - 2.
        let side2 = (js_min(SPRITE_MAX, sprite_size(sp.size, far - 2.0)) * (focal / window)) / 2.0;
        let cx = if persp { cam.cx + (x * cam.scale) / z } else { cam.cx + x * cam.scale };
        let cy = if persp { cam.cy - (y * cam.scale) / z } else { cam.cy - y * cam.scale };
        let key = if persp { 1.0 / z } else { -z };
        let span = |c: f64, n: f64| (js_max(0.0, (c - side2 - 0.5).ceil()), js_min(n - 1.0, (c + side2 - 0.5).floor()));
        let (mut py, y_end) = span(cy, fh);
        while py <= y_end {
            let (mut px, x_end) = span(cx, fw);
            while px <= x_end {
                let p = (py * fw + px) as usize;
                if key > f64::from(f.depth[p]) && (f.id[p] >= 0 || o.glow_on_background) {
                    let texel = sample_filtered_f32(t, (px + 0.5 - cx) / (2.0 * side2) + 0.5, 0.5 - (py + 0.5 - cy) / (2.0 * side2), 0.0);
                    for k in 0..3 {
                        let to = &mut f.rgb[3 * p + k];
                        *to = js_min(1.0, f64::from(*to) + f64::from(texel[k]) * sp.color[k] * f64::from(texel[3])) as f32;
                    }
                }
                px += 1.0;
            }
            py += 1.0;
        }
    }
    Ok(pictures.values().any(Option::is_none))
}

// ---------------------------------------------------------------- reference pictures

/// A reference picture's PNG decoded. The caller keeps it for as long as it draws with it.
pub fn reference_texture(png: &[u8]) -> Result<Texture, SohError> {
    decode_texture(png)
}

/// Draws reference pictures into `f` as two textured triangles each, with the rasterizer and the texture sampler the
/// blended surfaces use: unlit (the picture as it is), at the picture's opacity times its texel's alpha, from both sides
/// (from behind, the picture's right is on the left, as through glass), tested against the depth of the surfaces drawn and
/// writing none: a nearer part hides it, and it covers the parts behind it at its opacity, as the app draws it. `planes`
/// clip it (a perspective view's near plane), and so does `cut`, a cutaway's section, as it cuts the ship; a picture lying
/// on the cut is left whole, since either side of it would be a guess. `cover`, when given, gathers how much of each pixel
/// the pictures cover (0 to 1, each picture over the ones before). In the order given. Says which pictures lay on the cut.
pub fn draw_references(f: &mut Frame, cam: &Camera, refs: &[DrawnReference<'_>], planes: &[ClipPlane], cut: Option<&ClipPlane>, mut cover: Option<&mut [f32]>) -> DrawReferencesResult {
    // Corners' UVs: bottom left, bottom right, top right, top left; v up.
    const UV: [[f64; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let mut on_cut = vec![];
    for r in refs {
        let (hw, hh) = (r.width_ft / 2.0, (r.width_ft * f64::from(r.tex.h)) / f64::from(r.tex.w) / 2.0);
        let q = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(s, t)| to_camera(cam, &[0, 1, 2].map(|k| r.origin[k] + s * hw * r.u[k] + t * hh * r.v[k])));
        // On the cut: every corner within a thousandth of a foot of the section.
        let lies = cut.is_some_and(|cut| q.iter().all(|c| (cut.n[0] * c[0] + cut.n[1] * c[1] + cut.n[2] * c[2] - cut.d).abs() <= 1e-3));
        on_cut.push(lies);
        if r.opacity.is_nan() || r.opacity <= 0.0 {
            continue;
        }
        let clip: Vec<ClipPlane> = planes.iter().chain(cut.filter(|_| !lies)).cloned().collect();
        for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
            for st in clip_project(cam, &q[a], &q[b], &q[c], &clip) {
                scan_tri(f.w, f.h, &st, |p, k, b0, b1| {
                    if k as f32 <= f.depth[p] || k.is_nan() {
                        return;
                    }
                    let b2 = 1.0 - b0 - b1;
                    let [u, v] = [0, 1].map(|n| b0 * UV[a][n] + b1 * UV[b][n] + b2 * UV[c][n]);
                    // The level of detail from the picture's texels a buffer pixel: its width in buffer pixels at this depth.
                    let across = r.width_ft * cam.scale * if cam.ortho { 1.0 } else { k };
                    let lod = if across > 0.0 { js_max(0.0, log2(f64::from(r.tex.w) / across)) } else { 0.0 };
                    let texel = sample_filtered_f32(r.tex, js_min(1.0, js_max(0.0, u)), js_min(1.0, js_max(0.0, v)), lod);
                    let a2 = r.opacity * f64::from(texel[3]);
                    if a2.is_nan() || a2 <= 0.0 {
                        return;
                    }
                    for (to, from) in f.rgb[3 * p..3 * p + 3].iter_mut().zip(texel) {
                        let was = f64::from(*to);
                        *to = (was + (f64::from(from) - was) * a2) as f32;
                    }
                    if let Some(cover) = &mut cover {
                        let was = f64::from(cover[p]);
                        cover[p] = (was + (1.0 - was) * js_min(1.0, a2)) as f32;
                    }
                });
            }
        }
    }
    DrawReferencesResult { on_cut }
}
