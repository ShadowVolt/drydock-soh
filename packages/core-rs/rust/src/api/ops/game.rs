// SPDX-License-Identifier: MIT
//! What the game draws of a ship and its designer doesn't, for a view that draws it itself: the game's own models, the frames of
//! the surface effects in each state of the hull, the shield bubble, the engines' streaks, the screens with somebody aboard and
//! a door's buttons. render/index.rs draws the same from the same functions.

use super::{ops, On};
use crate::api::plain_out::{plain, plain_names};
use crate::format::parts::PartId;
use crate::model::mat4::Mat4;
use crate::ops::Ops;
use crate::render::effect_clock::EffectClock;
use crate::render::game_models::{game_models_with, model_picture, ModelKind, MODEL_AMBIENT_FLOOR};
use crate::render::game_screens::{alert_picture, buttons_near, lower_console_picture, mission_picture, Alert, Screens};
use crate::render::hull_states::{shield_corners, shield_of, streaks_of, HullState, ShipState, HULL_EFFECT, SHIELD_COLOR, SHIELD_EDGE, SHIELD_PICTURE, SHIELD_SIDE, STREAK_PICTURE};
use crate::render::sampler::{game_image, Texture};
use crate::render::scene::{model_ambients, ENGINE_GLOW};
use crate::vec3::{Vec2, Vec3};
use crate::wire::SohError;
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops,
        "game.models" => models,
        "game.effects" => effects,
        "game.shield" => shield,
        "game.streaks" => streaks,
        "game.screens" => screens,
        "game.buttons" => buttons,
        "game.picture" => picture,
    );
}

plain_names!(ModelKind, ShipState, Alert);

pub struct ModelsAsk {
    pub on: On,
    /// With the screens of the command consoles, for Preview (`game_models_with`).
    pub command_screens: Option<bool>,
}
/// Three numbers a corner, three corners a triangle, clockwise seen from its front; `uv` two a corner, v up.
pub struct MeshOut {
    pub name: ModelKind,
    pub position: Arc<[f32]>,
    pub normal: Arc<[f32]>,
    pub uv: Arc<[f32]>,
}
/// `mesh`: its place in `meshes`. `at`: column by column, from the mesh's space to the ship's.
pub struct PlacedOut {
    pub mesh: usize,
    pub part: PartId,
    pub kind: ModelKind,
    pub at: Vec<f64>,
    pub picture: String,
    pub up: Vec3,
    pub unlit: bool,
    pub room: String,
    pub ambient: Vec3,
}
pub struct ModelsOut {
    pub meshes: Vec<MeshOut>,
    pub placed: Vec<PlacedOut>,
    pub floor: f64,
    pub missing: bool,
}
pub struct EffectsAsk {
    pub on: On,
    pub state: ShipState,
    pub damage: Option<f64>,
    pub step: f64,
    pub rand: f64,
}
pub struct EffectOut {
    pub effect: u8,
    pub file: String,
    pub lit: bool,
}
pub struct ShieldAsk {
    pub on: On,
    pub seconds: f64,
}
/// `offsets`: u and v of each pass. `side` and `edge`: hull_states.rs `shield_strength`.
pub struct ShieldOut {
    pub center: Vec3,
    pub radii: Vec3,
    pub position: Arc<[f32]>,
    pub uv: Arc<[f32]>,
    pub color: Vec3,
    pub offsets: [Vec2; 4],
    pub side: f64,
    pub edge: f64,
    pub picture: String,
}
/// `contrail`: the empire's color, 0 to 255; the game's first one when None.
pub struct StreaksAsk {
    pub on: On,
    pub state: ShipState,
    pub toward: Vec3,
    pub contrail: Option<Vec3>,
}
pub struct GlowOut {
    pub at: Vec3,
    pub size: f64,
    pub color: Vec3,
}
pub struct StreaksOut {
    pub position: Arc<[f32]>,
    pub uv: Arc<[f32]>,
    pub color: Vec3,
    pub picture: String,
    pub glow: Vec<GlowOut>,
    pub glow_picture: String,
}
pub struct ScreensAsk {
    pub alert: Option<Alert>,
    pub damage: f64,
    pub seconds: f64,
}
/// RGBA, top row first.
pub struct PixelsOut {
    pub w: u32,
    pub h: u32,
    pub px: Arc<[u8]>,
}
pub struct ScreensOut {
    pub alert: String,
    pub mission: Option<PixelsOut>,
    pub lower: Option<PixelsOut>,
}
pub struct ButtonsAsk {
    pub on: On,
    pub at: Vec3,
}
pub struct ButtonsOut {
    pub door: PartId,
    pub at: Vec3,
    pub pictures: Vec<String>,
}
pub struct PictureAsk {
    pub file: String,
}
pub struct PictureOut {
    pub w: u32,
    pub h: u32,
    pub px: Arc<[u8]>,
    pub repeat: bool,
    pub mipmaps: bool,
}
plain! {
    ModelsAsk { on, command_screens }
    MeshOut { name, position, normal, uv }
    PlacedOut { mesh, part, kind, at, picture, up, unlit, room, ambient }
    ModelsOut { meshes, placed, floor, missing }
    EffectsAsk { on, state, damage, step, rand }
    EffectOut { effect, file, lit }
    ShieldAsk { on, seconds }
    ShieldOut { center, radii, position, uv, color, offsets, side, edge, picture }
    StreaksAsk { on, state, toward, contrail }
    GlowOut { at, size, color }
    StreaksOut { position, uv, color, picture, glow, glow_picture }
    ScreensAsk { alert, damage, seconds }
    PixelsOut { w, h, px }
    ScreensOut { alert, mission, lower }
    ButtonsAsk { on, at }
    ButtonsOut { door, at, pictures }
    PictureAsk { file }
    PictureOut { w, h, px, repeat, mipmaps }
}

fn check_share(damage: f64) -> Result<(), SohError> {
    if (0.0..=1.0).contains(&damage) { Ok(()) } else { Err(SohError::arg("damage is the share of the hull that is lost, from 0 to 1")) }
}

fn check_seconds(s: f64) -> Result<(), SohError> {
    if s.is_finite() && s >= 0.0 { Ok(()) } else { Err(SohError::arg("seconds is a number of seconds, 0 or more")) }
}

fn floats<const N: usize>(l: impl Iterator<Item = [f64; N]>) -> Arc<[f32]> {
    l.flatten().map(|x| x as f32).collect()
}

/// A matrix as WebGL takes it.
fn by_columns(m: &Mat4) -> Vec<f64> {
    (0..16).map(|i| m[4 * (i % 4) + i / 4]).collect()
}

fn models(a: ModelsAsk) -> Result<ModelsOut, SohError> {
    let d = a.on.0.design();
    let made = game_models_with(d, a.command_screens == Some(true))?;
    let ambients = model_ambients(d, made.placed.iter().map(|p| &p.room[..]))?;
    let mesh = |m: &crate::render::game_models::ModelMesh| MeshOut {
        name: m.kind,
        position: floats(m.tris.iter().copied()),
        normal: floats(m.normals.iter().copied()),
        uv: m.uvs.iter().flatten().copied().collect(),
    };
    let placed = made.placed.iter().zip(ambients).map(|(p, ambient)| PlacedOut {
        mesh: p.mesh,
        part: p.part,
        kind: made.meshes[p.mesh].kind,
        at: by_columns(&p.at),
        picture: p.picture.clone(),
        up: p.up,
        unlit: p.unlit,
        room: String::from_utf16_lossy(&p.room),
        ambient,
    });
    Ok(ModelsOut { placed: placed.collect(), meshes: made.meshes.iter().map(mesh).collect(), floor: MODEL_AMBIENT_FLOOR, missing: made.missing })
}

/// Every effect that shows in the state asked for, whether or not the design has a face with it.
fn effects(a: EffectsAsk) -> Result<Vec<EffectOut>, SohError> {
    a.damage.map_or(Ok(()), check_share)?;
    let whole = |x: f64| x.fract() == 0.0 && (0.0..=5.0).contains(&x);
    if !whole(a.step) || !whole(a.rand) {
        return Err(SohError::arg("step and rand are frames, whole numbers from 0 to 5"));
    }
    let hull = HullState::new(a.on.0.design(), a.state, a.damage);
    let clock = EffectClock { step: a.step, rand: a.rand };
    Ok((1..=HULL_EFFECT).filter_map(|effect| hull.effect(effect, &clock).map(|e| EffectOut { effect, file: e.file, lit: e.lit })).collect())
}

fn shield(a: ShieldAsk) -> Result<Option<ShieldOut>, SohError> {
    check_seconds(a.seconds)?;
    let Some(s) = shield_of(a.on.0.design(), a.seconds)? else { return Ok(None) };
    let corners = shield_corners(&s);
    Ok(Some(ShieldOut {
        center: s.center,
        radii: s.radii,
        position: floats(corners.iter().map(|c| c.0)),
        uv: floats(corners.iter().map(|c| c.1)),
        color: SHIELD_COLOR,
        offsets: s.offsets,
        side: SHIELD_SIDE,
        edge: SHIELD_EDGE,
        picture: SHIELD_PICTURE.to_owned(),
    }))
}

/// None for a ship whose engines show nothing: it has none, or none that glow in that state.
fn streaks(a: StreaksAsk) -> Result<Option<StreaksOut>, SohError> {
    if !a.toward.iter().all(|x| x.is_finite()) || a.toward == [0.0; 3] {
        return Err(SohError::arg("toward is a direction: three finite numbers, not all 0"));
    }
    let s = streaks_of(a.on.0.design(), a.state, &a.toward, a.contrail)?;
    Ok((!s.glows.is_empty()).then(|| StreaksOut {
        position: floats(s.corners.iter().map(|c| c.0)),
        uv: floats(s.corners.iter().map(|c| c.1)),
        color: s.color,
        picture: STREAK_PICTURE.to_owned(),
        glow: s.glows.iter().map(|(at, size, color)| GlowOut { at: *at, size: *size, color: *color }).collect(),
        glow_picture: ENGINE_GLOW.to_owned(),
    }))
}

fn screens(a: ScreensAsk) -> Result<ScreensOut, SohError> {
    check_share(a.damage)?;
    check_seconds(a.seconds)?;
    let s = Screens::new(a.alert, a.damage, a.seconds * 1000.0);
    let pixels = |t: Arc<Texture>| PixelsOut { w: t.w, h: t.h, px: t.px.clone() };
    Ok(ScreensOut { alert: alert_picture(&s).to_owned(), mission: mission_picture(&s).map(pixels), lower: lower_console_picture(&s).map(pixels) })
}

fn buttons(a: ButtonsAsk) -> Result<Vec<ButtonsOut>, SohError> {
    let l = buttons_near(a.on.0.design(), &a.at)?;
    Ok(l.into_iter().map(|b| ButtonsOut { door: b.door, at: b.at, pictures: b.pictures.iter().map(|p| (*p).to_owned()).collect() }).collect())
}

/// A picture named in the answers above, and how the game samples it: the effects' frames alone have mip levels.
fn picture(a: PictureAsk) -> Result<Option<PictureOut>, SohError> {
    let tex = if a.file.starts_with("Eff") { game_image(&a.file) } else { model_picture(&a.file) };
    Ok(tex.map(|t| PictureOut { w: t.w, h: t.h, px: t.px.clone(), repeat: !(t.clamp_u || t.clamp_v), mipmaps: !t.no_mips }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::mat4::translation;

    #[test]
    fn a_matrix_goes_out_by_columns() {
        let m = by_columns(&translation(&[1.0, 2.0, 3.0]));
        assert_eq!(m[12..], [1.0, 2.0, 3.0, 1.0]);
        assert_eq!([m[3], m[7], m[11]], [0.0; 3]);
    }
}
