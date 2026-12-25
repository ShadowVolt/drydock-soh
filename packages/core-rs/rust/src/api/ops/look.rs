// SPDX-License-Identifier: MIT
//! The ship as the game lights and draws it, for the app's look "As in game": which parts are seen, the light on each, what they
//! show, and the light sprites. render/scene.rs lights a render of the Preview by the same functions. The game's models, the
//! frames of its effects, the streaks and the shield are game.rs'.

use super::draw::{arrays, points_of, DrawArrays, OnShip, Shown};
use super::{ops, On};
use crate::api::plain_out::{plain, plain_names};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::part_types::{EMPIRE_FLAG, STATUS_ALERT, STATUS_MISSION, TURRET};
use crate::format::parts::{Part, PartId};
use crate::ops::Ops;
use crate::render::hull_states::HULL_EFFECT;
use crate::render::lighting::Look;
use crate::render::own_image::{name_of, OwnTextureImageWrap};
use crate::render::own_textures::{flag_scale, is_bright_own, is_own_textured, is_station, name_text, own_picture_file, own_texture, scaled_flag, OwnTexture, ShownEmpire};
use crate::render::scene::{beacons_of, designer_state, in_room, lit_ship, ship_light, solid_faces, sprites_of, still_sprites_of, DoorsShown, SpriteOf};
use crate::vec3::{unit_recip_or_zero, Vec3};
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops, "look.ship" => ship, "look.part" => part, "look.toPoint" => to_point, "look.picture" => picture, "look.aboard" => aboard, "look.lamps" => lamps);
}

pub struct ShipAsk {
    pub on: On,
}
/// A light parts are lit by: the ambient comes from the ship's up; `suns`, whether the designer's three suns reach it, and `lamp`,
/// whether the ship's own light does. `glow` is added over the lit color.
pub struct LightOut {
    pub ambient: Vec3,
    pub suns: bool,
    pub lamp: bool,
    pub glow: Vec3,
}
/// The ship's own light: 1 / (kL d + kQ d²), within a cone when either cosine is over -1.
pub struct LampOut {
    pub at: Vec3,
    pub color: Vec3,
    pub k_l: f64,
    pub k_q: f64,
    pub cos_inner: f64,
    pub cos_outer: f64,
    pub toward: Vec3,
}
named! {
    /// A screen that shows something else with somebody aboard (`game.screens`).
    pub enum LiveScreen {
        Alert = "alert",
        Mission = "mission",
    }
}
/// A picture of a part's own, by its key: the same key, the same picture.
pub struct PictureOf {
    pub part: PartId,
    pub key: String,
    pub live: Option<LiveScreen>,
}
pub struct SpriteOut {
    pub at: Vec3,
    pub size: f64,
    pub color: Vec3,
    pub file: String,
}
/// `parts`: every part a ship shows, in file order; `outside` and `aboard`: its light, by place in `lights`, for an eye outside
/// the rooms and for one in a room. `other`: those that `look.part` draws and `draw.part` doesn't, or draws otherwise.
pub struct ShipOut {
    pub lights: Vec<LightOut>,
    pub parts: Arc<[u32]>,
    pub outside: Arc<[u32]>,
    pub aboard: Arc<[u32]>,
    pub lamp: LampOut,
    pub pictures: Vec<PictureOf>,
    pub other: Arc<[u32]>,
    pub sprites: Vec<SpriteOut>,
}
/// A light outside the ship, by the switch that lights it.
pub struct LampSprite {
    pub of: SpriteOf,
    pub at: Vec3,
    pub size: f64,
    pub color: Vec3,
    pub file: String,
}
/// A rotating beacon: what it turns about, of length 1; zeros for a part that has none.
pub struct BeaconOut {
    pub at: Vec3,
    pub axis: Vec3,
    pub color: Vec3,
}
pub struct LampsOut {
    pub sprites: Vec<LampSprite>,
    pub beacons: Vec<BeaconOut>,
}
pub struct PartAsk {
    pub on: On,
    pub part: PartId,
}
/// RGBA, top row first.
pub struct ImageOut {
    pub key: String,
    pub w: u32,
    pub h: u32,
    pub px: Arc<[u8]>,
    pub wrap_u: OwnTextureImageWrap,
    pub wrap_v: OwnTextureImageWrap,
    pub mipmaps: bool,
}
pub struct AboardAsk {
    pub on: On,
    pub eye: Vec3,
}
plain_names!(LiveScreen, OwnTextureImageWrap, SpriteOf);
plain! {
    ShipAsk { on }
    LightOut { ambient, suns, lamp, glow }
    LampOut { at, color, k_l, k_q, cos_inner, cos_outer, toward }
    PictureOf { part, key, live }
    SpriteOut { at, size, color, file }
    ShipOut { lights, parts, outside, aboard, lamp, pictures, other, sprites }
    LampSprite { of, at, size, color, file }
    BeaconOut { at, axis, color }
    LampsOut { sprites, beacons }
    PartAsk { on, part }
    ImageOut { key, w, h, px, wrap_u, wrap_v, mipmaps }
    AboardAsk { on, eye }
}

fn ship(a: ShipAsk) -> Result<ShipOut, SohError> {
    let d = a.on.0.design();
    let ((mut lights, seen), (within, seen_within)) = (lit_ship(d, false)?, lit_ship(d, true)?);
    let first = lights.len() as u32;
    lights.extend(within);
    let held = || seen.iter().filter_map(|(id, _)| d.parts.held(*id));
    let mut other = vec![];
    for p in held() {
        if matches!(p.ty, TURRET | EMPIRE_FLAG) || is_station(p.ty) || shows_the_hull(p)? {
            other.push(u32::from(p.id.0));
        }
    }
    let l = ship_light(d);
    Ok(ShipOut {
        lights: lights.iter().map(|l| LightOut { ambient: l.lights.ambient, suns: !l.lights.suns.is_empty(), lamp: !l.lights.points.is_empty(), glow: l.glow }).collect(),
        parts: seen.iter().map(|(id, _)| u32::from(id.0)).collect(),
        outside: seen.iter().map(|(_, l)| u32::from(*l)).collect(),
        // The two lists are of the same parts: where the eye is moves the light alone.
        aboard: seen_within.iter().map(|(_, l)| first + u32::from(*l)).collect(),
        lamp: LampOut { at: l.pos, color: l.color, k_l: l.k_l, k_q: l.k_q, cos_inner: l.cos_inner, cos_outer: l.cos_outer, toward: l.dir },
        pictures: held().filter_map(|p| Some(PictureOf { part: p.id, key: key_of(d, p)?, live: live_of(p.ty) })).collect(),
        other: other.into(),
        sprites: still_sprites_of(d, None).into_iter().map(|s| SpriteOut { at: s.pos, size: s.size, color: s.color, file: s.file }).collect(),
    })
}

/// The ship's lamps outside, as they are when lit: the headlight's, the navigation lights', the strobes' and the beacons'. Which are lit is the run's to say (`preview::helm::Shows`).
fn lamps(a: ShipAsk) -> Result<LampsOut, SohError> {
    let d = a.on.0.design();
    let lit = sprites_of(d, None).into_iter().filter(|s| s.of != SpriteOf::Engine);
    Ok(LampsOut {
        sprites: lit.map(|s| LampSprite { of: s.of, at: s.pos, size: s.size, color: s.color, file: s.file }).collect(),
        beacons: beacons_of(d).into_iter().map(|b| BeaconOut { at: b.at, axis: unit_recip_or_zero(&b.axis), color: b.color }).collect(),
    })
}

/// Whether a face of `p` has the effect that shows what befalls the hull, which the designer never draws.
fn shows_the_hull(p: &Arc<Part>) -> Result<bool, SohError> {
    let Some(m) = solid_faces(p, designer_state(), true, &DoorsShown::new())? else { return Ok(false) };
    for b in 0..m.attrs.blocks() {
        if decode_face_attr(m.attrs.block(b))?.surface_effect == Some(HULL_EFFECT) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn live_of(ty: u8) -> Option<LiveScreen> {
    match ty {
        STATUS_ALERT => Some(LiveScreen::Alert),
        STATUS_MISSION => Some(LiveScreen::Mission),
        _ => None,
    }
}

/// The key of the picture `p` shows on a ship; None for a part with none of its own. They begin with `ship:`, as the designer's own
/// (own_image.rs) don't: some pictures have the same file and not the same pixels.
fn key_of(d: &Design, p: &Arc<Part>) -> Option<String> {
    if !is_own_textured(p.ty, &Look::Preview) {
        return None;
    }
    let shown = own_picture_file(p.ty, Look::Preview, Some(p)).map(|f| format!("ship:picture:{f}"));
    let shown = shown.or_else(|| name_text(p.ty, Look::Preview, name_of(d).as_deref(), None).map(|t| format!("ship:name:{t}")));
    Some(shown.unwrap_or_else(|| "ship:flag".to_owned()))
}

/// The empire is nobody's: its flag and its name are the plain ones a render shows when none are given.
fn texture_of(d: &Design, p: &Arc<Part>) -> Result<Option<OwnTexture>, SohError> {
    own_texture(p.ty, Look::Preview, name_of(d).as_deref(), &ShownEmpire::default(), Some(p), None)
}

/// A part's faces as a ship draws them; None for one it doesn't show.
fn shown(a: &PartAsk) -> Result<Option<Shown>, SohError> {
    let d = a.on.0.design();
    let Some(p) = d.parts.held(a.part) else { return Ok(None) };
    let Some(mut faces) = solid_faces(p, designer_state(), true, &DoorsShown::new())? else { return Ok(None) };
    if p.ty == EMPIRE_FLAG {
        if let Some(flag) = texture_of(d, p)? {
            let [sx, sy] = flag_scale(flag.tex.w, flag.tex.h);
            faces = scaled_flag(&faces, sx, sy);
        }
    }
    let own = is_own_textured(p.ty, &Look::Preview);
    Ok(Some(Shown::on_ship(faces, OnShip { own, bright: is_bright_own(p.ty), bare: is_station(p.ty) })))
}

fn part(a: PartAsk) -> Result<Option<DrawArrays>, SohError> {
    shown(&a)?.map(|s| arrays(&s)).transpose()
}

/// By corner of `look.part`'s drawing, its welded point.
fn to_point(a: PartAsk) -> Result<Option<Arc<[i32]>>, SohError> {
    shown(&a)?.map(|s| points_of(&s)).transpose()
}

/// None for a part with no picture of its own on a ship, and where the picture's file can't be read.
fn picture(a: PartAsk) -> Result<Option<ImageOut>, SohError> {
    let d = a.on.0.design();
    let Some((p, key)) = d.parts.held(a.part).and_then(|p| Some((p, key_of(d, p)?))) else { return Ok(None) };
    // The plain flag stands for an empire's, not for a file.
    let Some(t) = texture_of(d, p)?.filter(|t| !t.placeholder || p.ty == EMPIRE_FLAG) else { return Ok(None) };
    let wrap = |clamp: bool| if clamp { OwnTextureImageWrap::Clamp } else { OwnTextureImageWrap::Repeat };
    Ok(Some(ImageOut { key, w: t.tex.w, h: t.tex.h, px: t.tex.px.clone(), wrap_u: wrap(t.tex.clamp_u), wrap_v: wrap(t.tex.clamp_v), mipmaps: !t.tex.no_mips }))
}

/// Whether an eye is in one of the ship's rooms: doors and windows have another light then.
fn aboard(a: AboardAsk) -> Result<bool, SohError> {
    Ok(in_room(a.on.0.design(), &a.eye))
}
