// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The color the renderer gives each face before lighting, at one probe point (render/face-colours.ts): what a viewer's
//! parity check compares against. Made of the renderer's own pieces in the 'edit' look, as the game's designer draws a
//! design: an own-textured part's picture on its slot-0 faces only, every face's paint, opacity and glow kept
//! (OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:4382-4451, 5144-5148). The texel and paint mix in
//! stored values (OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.f.glsl:79-81), sampled at a level-0
//! texel's center, where GL_LINEAR gives the texel itself whatever the filtering.
//!
//! The shader's patternPaint and patternSurface round that mix (hull patterns and damage) change nothing in the designer
//! for a design read from a file: a face never stores the look id they go by (OpenShoresMain@ae5f268
//! src/lib/math/auscface.h:1435, OpenShoresMain@ae5f268 src/lib/math/auscface.cpp:1156-1251), and look id 0 leaves every pattern input zero
//! (OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/H_PatternVert.glsl:51-60).

use crate::build::door_motion::joined;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::header::shown_slot;
use crate::format::part_types::SKETCH;
use crate::format::parts::{Part, PartId};
use crate::js::jsnum::{fround, js_min, js_round};
use crate::mesh::Mesh;
use crate::model::commands::effect_intensity_of;
use crate::planned::Makers;
use crate::render::effect_clock::{effect_clock_start, effect_image, is_aerial_platform, EffectClock, EffectDesign, EffectState};
use crate::render::icon_parts::IconParts;
use crate::render::library::{bundled_pictures_source, bundled_textures_source};
use crate::render::lighting::{Look, DISCARD_ALPHA};
use crate::render::own_image::{own_picture, IconPartsOption, OwnPicture};
use crate::render::own_textures::{drawn_by_designer, is_own_textured, own_texture, ShownEmpire};
use crate::render::sampler::{sample_filtered, slot_textures, SlotSource, SlotTextures, Texture};
use crate::render::scene::{corner_glow, designer_state, draw_groups, effect_works, face_look, finite, sketch_shown, solid_faces, DoorsShown, DrawGroup, SketchShownResult};
use crate::render::theme::{face_paint, theme_rgb, ThemeColors};
use crate::vec3::{Vec2, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// What core's renderer gives one face before lighting, at its probe point (faceColours).
#[derive(Clone)]
pub struct FaceColor {
    /// The face's index in designerFaces(d, part).faces.
    pub face: u32,
    /// What it is drawn with: its slot's source (a custom image that doesn't decode or fit shows its library texture), or the part's own picture.
    pub source: FaceColorSource,
    /// The probe UV: storedUv moved to the center of the level-0 texel it falls in (a coordinate the texture clamps, outside 0 to 1, kept as is).
    pub uv: Vec2,
    /// The centroid of the stored UVs of the face's first drawable triangle.
    pub stored_uv: Vec2,
    /// The level-0 texture's width and height.
    pub size: Vec2,
    /// GL_LINEAR at level 0 at `uv`, with the texture's wrap; 0-255.
    pub texel: [f64; 4],
    /// False where the designer discards the fragment: the texel's alpha at or below 0.01 (SetGlowDiscard(0, 0, 0, .01f), OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:3189; OpenShoresMain@ae5f268 ...
    pub drawn: bool,
    /// The face's paint, [r, g, b, amount] 0-1, as facePaint gives it with DEFAULT_THEME (own faces too).
    pub paint: [f64; 4],
    /// round(texel.rgb + (paint.rgb·255 − texel.rgb)·paint.amount), 0-255: the mix in stored values.
    pub color: Vec3,
    /// The face's own opacity.
    pub opacity: f64,
    /// Its self-illumination, 0-1; 1 on every face of a part drawn whole at full self-illumination.
    pub glow: f64,
    /// The mean of the probe triangle's corners' glow colors (cornerGlow), [r, g, b] 0-1: what the game adds to the light there.
    pub vertex_glow: Vec3,
    /// The part's own picture, on the slot-0 faces it covers; their texel is the picture's.
    pub own: Option<OwnPicture>,
    /// 'uv': the probe UV isn't finite.
    pub skip: Option<FaceColorSkip>,
    /// The surface effect frame drawn over the face (effectImage, at the options' state, clock and time) and the probe triangle's mean corner effect intensity; null where the face shows no effect.
    pub effect: Option<FaceColorEffect>,
}

/// What core's renderer gives one face before lighting, at its probe point (faceColours).
#[derive(Clone)]
pub enum FaceColorSource {
    SlotSource(SlotSource),
    KindKey { kind: FaceColorSourceKind, key: String },
}

named! {
    /// What core's renderer gives one face before lighting, at its probe point (faceColours).
    pub enum FaceColorSourceKind {
        Own = "own",
    }
}

named! {
    /// What core's renderer gives one face before lighting, at its probe point (faceColours).
    pub enum FaceColorSkip {
        Uv = "uv",
    }
}

#[derive(Clone)]
pub struct FaceColorEffect {
    pub file: String,
    pub intensity: f64,
}

/// The faces the game's designer draws of a part (designerFaces): each face's palette slot, and whether the part's own picture covers it.
#[derive(Clone)]
pub struct DesignerFaces {
    pub faces: Arc<Mesh>,
    pub slots: Vec<u8>,
    pub own: Vec<bool>,
    /// Whether the face is drawn at full self-illumination whatever it stores: every face of a screen, panel or station (isBrightOwn) and a turret's stored gunner screen in its own pass (turretOwnPass).
    pub lit: Vec<bool>,
}

/// What faceColours is given beside the design.
#[derive(Clone, Default)]
pub struct FaceColorOptions {
    /// A Sketch part's image bytes, read by the caller from its sketchPath, as a render's sketchImages gives them.
    pub sketch: Option<Vec<u8>>,
    /// Which pictures icon parts show.
    pub icon_parts: Option<IconParts>,
    /// How surface effects show (default 'live'), as a render's `effects`.
    pub effects: Option<EffectState>,
    /// The effect clock the frames are read at (default the game's start, EFFECT_CLOCK_START), as a viewer's ticker holds it.
    pub effect_clock: Option<EffectClock>,
    /// The time in ms since the epoch the clock was stepped at, which says whether Live shows Low (an odd second); default 0.
    pub effect_ms: Option<f64>,
}

#[derive(Clone)]
pub struct LitFaceColorC {
    /// round(texel.rgb + (paint.rgb·255 − texel.rgb)·paint.amount), 0-255: the mix in stored values.
    pub color: Vec3,
    /// Its self-illumination, 0-1; 1 on every face of a part drawn whole at full self-illumination.
    pub glow: f64,
    /// The mean of the probe triangle's corners' glow colors (cornerGlow), [r, g, b] 0-1: what the game adds to the light there.
    pub vertex_glow: Vec3,
}

/// The design's slot textures, kept while the bundles read are the same.
fn slots_of(d: &Arc<Design>) -> Result<Arc<SlotTextures>, SohError> {
    let from = (bundled_textures_source(), bundled_pictures_source());
    d.memo.get_or_init(Box::default).slot_textures.get_or_try(from, || Ok(Arc::new(slot_textures(d, None))))
}

/// The center of the level-0 texel coordinate `x` falls in, along a side of `n` texels; `x` kept when it isn't finite, or
/// the side clamps and it is outside 0 to 1.
fn snap(x: f64, n: f64, clamp: bool) -> f64 {
    if !x.is_finite() || (clamp && !(0.0..=1.0).contains(&x)) {
        return x;
    }
    let i = x.floor();
    (((x - i) * n).floor() + 0.5) / n + i
}

/// What a part draws on its covered faces, and its picture.
struct Own {
    tex: Arc<Texture>,
    bright: bool,
    pic: OwnPicture,
}

/// What part `p` draws on its covered faces in the 'edit' look, and its picture's key; None for none.
fn own_of(d: &Arc<Design>, p: &Arc<Part>, opts: &FaceColorOptions) -> Result<Option<Own>, SohError> {
    if p.ty == SKETCH {
        let shown = sketch_shown(p, opts.sketch.as_deref(), None)?;
        let pic = own_picture(d, p.id, &IconPartsOption::default())?;
        return Ok(match (shown, pic) {
            (SketchShownResult::Texture(tex), Some(pic)) => Some(Own { tex, bright: false, pic }),
            _ => None,
        });
    }
    if !is_own_textured(p.ty, &Look::Edit) {
        return Ok(None);
    }
    let icons = opts.icon_parts.unwrap_or(IconParts::Drydock);
    let name = d.head.name.as_deref().map(String::from_utf16_lossy);
    let own = own_texture(p.ty, Look::Edit, name.as_deref(), &ShownEmpire::default(), Some(p), Some(icons))?;
    let pic = own_picture(d, p.id, &IconPartsOption { icon_parts: Some(icons) })?;
    Ok(own.zip(pic).map(|(o, pic)| Own { tex: o.tex, bright: o.bright, pic }))
}

/// The draw groups the designer draws of part `p`, in order; None when it draws none. The one list designer_faces and
/// face_colors share: each group's faces, one group after another.
fn designer_groups(p: &Arc<Part>) -> Result<Option<Vec<DrawGroup>>, SohError> {
    if !drawn_by_designer(p) {
        return Ok(None);
    }
    solid_faces(p, designer_state(), false, &DoorsShown::new())?.map(|faces| draw_groups(p, &faces, false)).transpose()
}

fn part_of<'a>(d: &'a Design, part: PartId, what: &str) -> Result<&'a Arc<Part>, SohError> {
    d.parts.held(part).ok_or_else(|| SohError::new(format!("{what}: there is no part {part} in this design")))
}

/// The game's clock as it starts.
pub(crate) const fn start_clock() -> EffectClock {
    EffectClock { step: effect_clock_start::STEP, rand: effect_clock_start::RAND }
}

/// The faces the game's designer draws of part `part` (by id), in the 'edit' look with doors and gear in their stored
/// state (DESIGNER_STATE), in the order it draws them, with each face's palette slot (shownSlot) and whether the part's
/// own picture covers it: its solid faces (a door's or gear's stored mesh, where a ship shows a locked door's mesh, gear
/// extended, or none), then a turret's own pass; icon parts, posts and Sketch parts too. None when the part draws nothing
/// or the designer leaves it out. face_colors goes by this list.
pub fn designer_faces(d: &Arc<Design>, part: PartId, opts: &FaceColorOptions) -> Result<Option<DesignerFaces>, SohError> {
    let p = part_of(d, part, "designerFaces")?;
    let Some(groups) = designer_groups(p)? else { return Ok(None) };
    let (mine, theme) = (own_of(d, p, opts)?, theme_rgb(None)?);
    let bright = mine.as_ref().is_some_and(|m| m.bright);
    let meshes: Vec<Arc<Mesh>> = groups.iter().map(|g| g.faces.clone()).collect();
    let mut out = DesignerFaces { faces: joined(&meshes), slots: vec![], own: vec![], lit: vec![] };
    for g in &groups {
        for f in 0..g.faces.faces() {
            let look = face_look((&g.faces, f), g, mine.is_some(), bright, false, &theme)?;
            out.slots.push(shown_slot(decode_face_attr(g.faces.attr(f))?.tex_index));
            out.own.push(look.as_ref().is_some_and(|l| l.own));
            out.lit.push(look.as_ref().is_some_and(|l| l.bright));
        }
    }
    Ok(Some(out))
}

/// Each face of designer_faces(d, part) and the color core's renderer gives it before lighting, at its probe point; None
/// where a face has no drawable triangle (finite positions) or isn't drawn (an opacity that isn't a number). None for the
/// whole when the part draws nothing, or the game's designer leaves it out (drawnInDesigner false).
pub fn face_colors(d: &Arc<Design>, part: PartId, opts: &FaceColorOptions) -> Result<Option<Vec<Option<FaceColor>>>, SohError> {
    let p = part_of(d, part, "faceColours")?;
    let Some(groups) = designer_groups(p)? else { return Ok(None) };
    let (tex, theme, mine) = (slots_of(d)?, theme_rgb(None)?, own_of(d, p, opts)?);
    let bright = mine.as_ref().is_some_and(|m| m.bright);
    let state = opts.effects.unwrap_or(EffectState::Live);
    let (clock, ms) = (opts.effect_clock.clone().unwrap_or(start_clock()), opts.effect_ms.unwrap_or(0.0));
    // The effect frame a face's effect shows, with the triangle's mean corner intensity, as the edit view draws it.
    let effect_of = |e: f64, m: &Mesh, t: u32| -> Result<Option<FaceColorEffect>, SohError> {
        if !effect_works(e, Look::Edit, Some(state)) {
            return Ok(None);
        }
        let file = effect_image(e, state, &clock, ms, &EffectDesign { aerial_platform: Some(is_aerial_platform(d)) });
        let sum = (3 * t..3 * t + 3).fold(0.0, |s, c| s + effect_intensity_of(m.trailer(c)));
        Ok(file.filter(|f| !f.is_empty()).map(|file| FaceColorEffect { file, intensity: sum / 3.0 }))
    };
    let mut out = vec![];
    for g in &groups {
        let (m, pos) = (&g.faces, g.faces.shape.pos.view());
        for f in 0..m.faces() {
            let face = out.len() as u32;
            let tri = m.tris(f).find(|t| pos.tri(*t).iter().all(|q| finite(&q[..])));
            let look = match tri {
                Some(_) => face_look((m, f), g, mine.is_some(), bright, false, &theme)?,
                None => None,
            };
            let (Some(tri), Some(look)) = (tri, look) else {
                out.push(None);
                continue;
            };
            let own = mine.as_ref().filter(|_| look.own);
            let t = own.map_or(&tex.slots[look.slot as usize], |o| &o.tex);
            let uvs = [0, 1, 2].map(|c| m.uv.at(3 * tri + c));
            let stored_uv = [0, 1].map(|k| (uvs[0][k] + uvs[1][k] + uvs[2][k]) / 3.0);
            let uv = [snap(stored_uv[0], f64::from(t.w), t.clamp_u), snap(stored_uv[1], f64::from(t.h), t.clamp_v)];
            let q = sample_filtered(t, uv[0], uv[1], 0.0);
            let texel = [0, 1, 2, 3].map(|k| js_round(q[k] * 255.0));
            let paint = look.paint;
            out.push(Some(FaceColor {
                face,
                source: own.map_or_else(|| FaceColorSource::SlotSource(tex.sources[look.slot as usize]), |o| FaceColorSource::KindKey { kind: FaceColorSourceKind::Own, key: o.pic.key.clone() }),
                uv,
                stored_uv,
                size: [t.w, t.h].map(f64::from),
                texel,
                drawn: q[3] > DISCARD_ALPHA,
                paint,
                color: [0, 1, 2].map(|k| js_round(texel[k] + (paint[k] * 255.0 - texel[k]) * paint[3])),
                opacity: look.opacity,
                glow: if look.bright { 1.0 } else { look.emit },
                vertex_glow: mean_glow(m, tri)?,
                effect: effect_of(look.effect, m, tri)?,
                own: own.map(|o| o.pic.clone()),
                skip: (!stored_uv.iter().all(|x| x.is_finite())).then_some(FaceColorSkip::Uv),
            }));
        }
    }
    Ok(Some(out))
}

/// The mean of a triangle's corners' glow colors. In doubles, where the GPU interpolates in floats: the difference is
/// around 1e-8 per channel.
fn mean_glow(m: &Mesh, tri: u32) -> Result<Vec3, SohError> {
    let mut out = [0.0; 3];
    for c in 3 * tri..3 * tri + 3 {
        let g = corner_glow(m.trailer(c))?;
        (0..3).for_each(|k| out[k] += g[k] / 3.0);
    }
    Ok(out)
}

/// One channel of the light the game multiplies a fragment's stored color by, in 32-bit floats as the GPU works it: the
/// light lifted toward white by the face's self-illumination (mix(light, 1, selfIllum)), the vertex's glow added, at most
/// 1 (OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.v.glsl:63-70, per pixel OpenShoresMain@ae5f268
/// src/lib/graphics/resources/shaders/Sc.f.glsl:86-89); render/lighting.rs's lit_channel in float.
pub fn lit_factor(light: f64, self_illum: f64, glow: f64) -> f64 {
    let (l, s) = (fround(light), fround(self_illum));
    let lifted = fround(fround(l * fround(1.0 - s)) + s);
    js_min(1.0, fround(lifted + fround(glow)))
}

/// Face `c`'s color under light factor `light` (0-1, each channel), 0-255: round(color × litFactor(light, glow,
/// vertexGlow[k])), at most 255. The stored mix multiplied by the light, then the draw's own glow added, which the
/// designer sets to black (OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.f.glsl:119-126;
/// OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:3189).
pub fn lit_face_color(c: &LitFaceColorC, light: f64) -> Vec3 {
    [0, 1, 2].map(|k| js_min(255.0, js_round(fround(fround(c.color[k]) * lit_factor(light, c.glow, c.vertex_glow[k])))))
}

/// facePaint from a face's attribute bytes alone, for a caller holding no whole face; DEFAULT_THEME for theme colors left out.
pub fn paint_of_attr(attr: &[u8], theme_colors: &ThemeColors) -> Result<[f64; 4], SohError> {
    let a = decode_face_attr(attr)?;
    Ok(face_paint(a.color_theme, a.paint.as_ref(), &theme_rgb(Some(theme_colors))?))
}
