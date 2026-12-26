// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What a design draws: which parts, each triangle's corners, attributes, textures and lights, and which of the game's
//! buffers it is drawn in, in the game's fixed order (DaSc::CreateDeviceObjects, RenderScShader and RenderScShaderBlend,
//! OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3109-3489, 17605-17931; the edit view's,
//! OpenShoresMain@5972fc2 src/lib/atom/entities/design/dadesigner.cpp:4285-4656).

use crate::build::crew_spots::{own_mesh, suffix_of};
use crate::build::door_motion::joined;
use crate::companion::types::{DoorsAre, GearIs};
use crate::companion::{DesignState, IdMap};
use crate::format::binary::QColor;
use crate::format::clamp::FaceOf;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::header::shown_slot;
use crate::format::part_types::{LIFT as LIFT_PART, *};
use crate::format::parts::{part_family, Family, Part, PartBody, PartId, PartKind, StateId, StateMesh};
use crate::format::units::FEET_PER_METER;
use crate::geometry::recent::Keyed;
use crate::geometry::state::{door_state_in, gear_state_in, DOOR_LOCKED_CLOSED, DOOR_LOCKED_OPEN, DOOR_STUCK_OPEN, GEAR_STUCK_EXTENDED};
use crate::js::json::stringify;
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::bodies::in_ship;
use crate::model::body_common::body_version;
use crate::model::commands::held_parts;
use crate::model::index::is_omitted;
use crate::model::mat4::{apply_vector, PointMap};
use crate::model::old_plan::plan_room_light;
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::{decode_state_meshes, DOOR_CLOSED, DOOR_OPEN, GEAR_EXTENDED, GEAR_RETRACTED, LIFT_CAR};
use crate::planned::Makers;
use crate::render::effect_clock::EffectState;
use crate::render::game_models::{game_models_of, model_picture, LOWER_CONSOLE_PICTURE, MODEL_AMBIENT_FLOOR};
use crate::render::game_screens::{alert_picture, lower_console_picture, mission_picture, Screens};
use crate::render::icon_parts::{drydock_icon_key, uses_drydock_icon, IconParts};
use crate::render::lighting::{self, facade_light, interior_ambient, interior_light, lights_of, window_glow, Lights, Look, PointLight, CARBON_ARC, HEADLIGHT_REACH};
use crate::render::own_image::{drawn_in_designer, name_of};
use crate::render::own_textures::{
    drawn_by_designer, file_picture, flag_scale, is_bright_own, is_own_textured, is_station, name_text, own_picture_file, own_texture, quad_corners, scaled_flag, sketch_file_path, sketch_note,
    sketch_texture, FileAs, OwnTexture, ShownEmpire, SketchTextureResult,
};
use crate::render::sampler::{game_image, sample, slot_textures, solid_texture, SlotTextures, Texture};
use crate::render::theme::{face_paint, qcolor_rgb, theme_rgb, ThemeColors, DEFAULT_CONTRAIL, THEMED_FACES_NOTE};
use crate::vec3::{distance_hypot, length_hypot, mid, sub, unit_div_over, Vec3};
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

// ------------------------------------------------------------------ which parts are drawn

/// Mesh-based parts the finished ship never shows: the jigs (cutting tools), the site and the build zone.
fn hidden_mesh(ty: u8) -> bool {
    matches!(ty, DOOR_JIG | WINDOW_JIG | LAUNCH_TUBE_JIG | CUTTING_JIG | DECAL_JIG | SITE | BUILD_ZONE)
}

/// Families with no solid in the finished ship. IsVisibleInFinalModel is false for AuScIcon (the consoles and posts derive
/// from it), AuScVoid, AuScPath and AuScBarrier (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:7290, 11637, 12095,
/// 12589). AuScFence (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:13181) keeps only a segment and has no faces.
/// IsVisibleInFinalModel is also false for landing gear and turrets (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.h:4933, 10141), but those are drawn: they move, so the game draws them on their own rather
/// than in the static model.
fn hidden_family(f: Family) -> bool {
    matches!(f, Family::Icon | Family::Console | Family::Post | Family::Void | Family::Path | Family::Fence | Family::Barrier)
}

/// Whether a finished ship shows any face of part `p`, by its type and its omit bit; its slot-0 faces may still be a picture of the game's
/// own (own_textures.rs `is_own_textured`).
pub(crate) fn on_a_ship(p: &Part) -> bool {
    !is_omitted(p) && !hidden_mesh(p.ty) && part_family(p.ty).is_some_and(|f| !hidden_family(f))
}

/// A state part's faces in state `st`, as AuScStatePart::RenderTriangles draws its current state's mesh
/// (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:10527-10534); the stored state's mesh when there is none for
/// `st` (or `st` is None). Read through decode_state_meshes, so every type with state meshes (turrets included) is read by
/// its own decoder; None when the body doesn't decode.
pub fn state_faces(p: &Part, st: Option<StateId>) -> Option<&Arc<Mesh>> {
    let m = decode_state_meshes(p).ok()??;
    let of = |st: StateId| m.meshes.iter().find(|x| x.state == st).map(|x| &x.mesh);
    st.and_then(of).or_else(|| of(m.current))
}

const DOOR_STUCK_CLOSED: StateId = StateId(11);
const GEAR_STUCK_RETRACTED: StateId = StateId(12);

/// Which of a door's meshes (`has`, their states) a ship shows in state `st`, None for none: its own; for a locked or stuck
/// one the Closed or Open one (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3589-3606,
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11847-11859); for a missing in-between one the nearest before
/// it; for a missing Open one nothing (RenderDoorVAOs, OpenShoresMain@5972fc2
/// src/lib/atom/entities/vehicles/dasc.cpp:13381-13401).
pub fn shown_door_state(has: &[StateId], st: StateId) -> Option<StateId> {
    if has.contains(&st) {
        Some(st)
    } else if [DOOR_OPEN, DOOR_LOCKED_OPEN, DOOR_STUCK_OPEN].contains(&st) {
        has.contains(&DOOR_OPEN).then_some(DOOR_OPEN)
    } else {
        lower(has, if st == DOOR_LOCKED_CLOSED || st == DOOR_STUCK_CLOSED { DOOR_CLOSED } else { st })
    }
}

/// The same of landing gear, whose last state is Retracted (OpenShoresMain@5972fc2
/// src/lib/atom/entities/vehicles/dasc.cpp:3686-3692, 13525-13539).
pub fn shown_gear_state(has: &[StateId], st: StateId) -> Option<StateId> {
    if has.contains(&st) {
        Some(st)
    } else if st == GEAR_RETRACTED || st == GEAR_STUCK_RETRACTED {
        has.contains(&GEAR_RETRACTED).then_some(GEAR_RETRACTED)
    } else {
        lower(has, if st == GEAR_STUCK_EXTENDED { GEAR_EXTENDED } else { st })
    }
}

fn lower(has: &[StateId], st: StateId) -> Option<StateId> {
    has.iter().filter(|x| **x <= st).max().copied()
}

/// AuScDoorState::SetLock (OpenShoresMain@5972fc2 src/lib/data/designs/auscreporthelpers.cpp:90-119): an initially locked
/// door starts LockedClosed or LockedOpen, whose own mesh, if it has one, is shown.
pub fn locked_door_state(st: StateId, locked: bool) -> StateId {
    match st {
        DOOR_CLOSED if locked => DOOR_LOCKED_CLOSED,
        DOOR_OPEN if locked => DOOR_LOCKED_OPEN,
        _ => st,
    }
}

/// A ship's mesh for a door or gear in state `st`; None when it shows none. An in-between state's mesh is there once its door
/// has moved, so a picture of one is of a door that has.
fn ship_state_faces(p: &Part, st: StateId, shown: fn(&[StateId], StateId) -> Option<StateId>) -> Option<&Arc<Mesh>> {
    let m = decode_state_meshes(p).ok()??;
    let has: Vec<StateId> = m.meshes.iter().filter(|x| x.mesh.faces() > 0).map(|x| x.state).collect();
    let at = shown(&has, st)?;
    m.meshes.iter().find(|x| x.state == at).map(|x| &x.mesh)
}

/// AuScDoor::STATES (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4501-4518) by the two names a picture is asked
/// for, or its number; LockedOpen, the last, is 14.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DoorShown {
    Open,
    Closed,
    State(StateId),
}

/// Single doors' states, by the door's part id.
pub type DoorsShown = IdMap<DoorShown>;

/// DoorsShown as a caller gives it, checked: each key a door's part id.
pub fn read_doors(d: &Arc<Design>, doors: &Value) -> Result<DoorsShown, SohError> {
    let mut out = DoorsShown::new();
    let m = match doors {
        Value::Undef => return Ok(out),
        Value::Obj(m) => m,
        _ => return Err(SohError::new("doors is an object: { partId: 'open', 'closed' or a state from 0 (closed) to 14 }")),
    };
    for (k, v) in m.iter() {
        let id = d.parts.iter().find(|p| p.ty == DOOR && *k == *p.id.to_string()).ok_or_else(|| no_door(k))?.id;
        let shown = match v {
            Value::Str(s) if s == "open" => DoorShown::Open,
            Value::Str(s) if s == "closed" => DoorShown::Closed,
            Value::Num(n) if n.fract() == 0.0 && (0.0..=f64::from(DOOR_LOCKED_OPEN.0)).contains(n) => DoorShown::State(StateId(*n as u8)),
            Value::Undef => return Err(bad_state(k, "undefined")),
            v => return Err(bad_state(k, &stringify(v, None))),
        };
        out.insert(id, shown);
    }
    Ok(out)
}

/// A record of doors read elsewhere, checked against the design.
pub fn check_doors(d: &Arc<Design>, doors: &DoorsShown) -> Result<(), SohError> {
    for (id, shown) in doors {
        if !d.parts.iter().any(|p| p.ty == DOOR && p.id == *id) {
            return Err(no_door(id));
        }
        if let DoorShown::State(st) = shown {
            if *st > DOOR_LOCKED_OPEN {
                return Err(bad_state(id, &st.to_string()));
            }
        }
    }
    Ok(())
}

fn no_door(id: impl std::fmt::Display) -> SohError {
    SohError::new(format!("doors: there is no door with part id {id}"))
}

fn bad_state(id: impl std::fmt::Display, given: &str) -> SohError {
    SohError::new(format!("doors: part {id} can be 'open', 'closed' or a state from 0 (closed) to {DOOR_LOCKED_OPEN}, not {given}"))
}

/// What a design's doors and gear start a Preview in: each door as its part is stored, the gear Extended (DaSc::SetDesign,
/// OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:13655-13661; AuScParts::DoorStates, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:6967-7034).
pub fn preview_state() -> &'static DesignState {
    &DesignState { doors: DoorsAre::Stored, gear: GearIs::Extended, can_unlock_doors: true, apart: None }
}

/// The state the game's designer draws a design in: every door and landing gear in its stored state, each the mesh it stores
/// for that state (AuScStatePart::RenderTriangles, OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:10530-10537,
/// which neither AuScDoor nor AuScLandingGear overrides, OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.h:4479-4721,
/// 4820-4993; the designer's draw calls it, OpenShoresMain@ae5f268
/// src/lib/atom/entities/design/dadesigner.cpp:4495-4499, on the design as loaded, OpenShoresMain@ae5f268
/// src/lib/atom/entities/design/dadesigner.cpp:1865-1868).
pub fn designer_state() -> &'static DesignState {
    &DesignState { doors: DoorsAre::Stored, gear: GearIs::Stored, can_unlock_doors: true, apart: None }
}

/// The faces a part shows as a solid in state `s`, where the ship has them, or None when it shows none. `ship` draws a door or gear as a ship does.
pub fn solid_faces(p: &Arc<Part>, s: &DesignState, ship: bool, doors: &DoorsShown) -> Result<Option<Arc<Mesh>>, SohError> {
    // A Sketch is always left out of the finished ship (is_omitted), but the designer draws it.
    if (is_omitted(p) && (ship || p.ty != SKETCH)) || hidden_mesh(p.ty) {
        return Ok(None);
    }
    let Some(family) = part_family(p.ty) else { return Ok(None) };
    // The designer draws icon parts, posts and Sketch parts too, but not old-style consoles nor a spot whose commodity has no
    // icon (drawn_by_designer); the finished ship draws none of them.
    let designer_only = matches!(family, Family::Icon | Family::Post) || p.ty == SKETCH;
    if if designer_only { ship || !drawn_by_designer(p) } else { hidden_family(family) } {
        return Ok(None);
    }
    if p.kind() != PartKind::State {
        return Ok(own_mesh(p).cloned());
    }
    let shown = match p.ty {
        DOOR => {
            let own = doors.get(&p.id);
            let st = match own {
                Some(DoorShown::Open) => DOOR_OPEN,
                Some(DoorShown::Closed) => DOOR_CLOSED,
                Some(DoorShown::State(st)) => *st,
                None => {
                    let locked = ship && s.doors == DoorsAre::Stored && setting_of(p, "door_locked") == Some(&SettingValue::Bool(true));
                    locked_door_state(door_state_in(p, s)?, locked)
                }
            };
            if ship || own.is_some() { ship_state_faces(p, st, shown_door_state) } else { state_faces(p, Some(st)) }
        }
        LANDING_GEAR if ship || s.gear != GearIs::Stored => ship_state_faces(p, gear_state_in(p, s)?, shown_gear_state),
        LANDING_GEAR => state_faces(p, Some(gear_state_in(p, s)?)),
        LIFT_PART => return Ok(state_faces(p, Some(LIFT_CAR)).map(|m| in_ship(p, m))),
        // The designer builds a turret's own pass apart from its Base and Gun (OpenShoresMain@1c4a45c
        // src/lib/atom/entities/design/dadesigner.cpp:4348-4406), so with neither mesh there it still draws that pass
        // (draw_groups).
        TURRET => return Ok(turret_faces(p).or_else(|| (!ship).then(no_faces))),
        _ => state_faces(p, None),
    };
    Ok(shown.cloned())
}

/// AuScTurret's states (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.h:9986-9988): Base, Gun, GunnerScreen; the
/// gun-fire and reload frames follow.
const TURRET_BASE: StateId = StateId(0);
const TURRET_GUN: StateId = StateId(1);
const TURRET_SCREEN: StateId = StateId(2);

/// The states a turret draws, in the order its faces are listed: base and gun, then its own pass (render/scene.rs
/// turret_own_pass): the state it is stored in, or for the gunner screen that and then every other.
pub(crate) fn turret_states(has: &[StateId], current: StateId) -> Vec<StateId> {
    let (base, gun, screen) = (StateId(0), StateId(1), StateId(2));
    let palette = |s: &StateId| *s == base || *s == gun;
    let mut out: Vec<StateId> = has.iter().copied().filter(palette).collect();
    out.extend(has.iter().copied().filter(|s| *s == current && !palette(s)));
    if current == screen {
        out.extend(has.iter().copied().filter(|s| *s != screen && !palette(s)));
    }
    out
}

/// The stored meshes the view draws of part `part` one after another, which is the order of the list `viewFaces` gives
/// (app/src/shared/view-faces.ts): the part's own, or its states'. Empty for a part that draws nothing.
pub(crate) fn drawn_meshes(d: &Arc<Design>, part: PartId) -> Result<Vec<(Option<StateId>, Arc<Mesh>)>, SohError> {
    let Some(p) = d.parts.held(part) else { return Ok(vec![]) };
    if !drawn_in_designer(d, part) {
        return Ok(vec![]);
    }
    // A turret, a door and landing gear draw as the designer draws them; any other part as a ship does, where one draws it.
    let whole = matches!(p.ty, TURRET | DOOR | LANDING_GEAR);
    let ship = if whole { None } else { solid_faces(p, preview_state(), true, &DoorsShown::new())? };
    let by_ship = ship.is_some();
    let Some(mesh) = ship.map_or_else(|| solid_faces(p, designer_state(), false, &DoorsShown::new()), |m| Ok(Some(m)))? else { return Ok(vec![]) };
    let PartBody::State(_) = &p.body else { return Ok(vec![(None, mesh)]) };
    let Some(body) = decode_state_meshes(p).ok().flatten() else { return Ok(vec![]) };
    let of = |s: StateId| body.meshes.iter().find(|m| m.state == s).map(|m| (Some(s), m.mesh.clone()));
    let out: Vec<_> = if p.ty == TURRET {
        let has: Vec<StateId> = body.meshes.iter().map(|m| m.state).collect();
        turret_states(&has, body.current).into_iter().filter_map(of).collect()
    } else {
        // Two states may share one mesh: the stored one is meant then.
        let is = |m: &&StateMesh| Arc::ptr_eq(&in_ship(p, &m.mesh), &mesh);
        let home = body.meshes.iter().filter(is).find(|m| m.state == body.current).or_else(|| body.meshes.iter().find(is));
        home.and_then(|m| of(m.state)).into_iter().collect()
    };
    // The designer's list with no triangle in it draws nothing.
    let any = by_ship || out.iter().any(|(_, m)| m.corners_len() > 0);
    Ok(if any { out } else { vec![] })
}

fn no_faces() -> Arc<Mesh> {
    static NONE: LazyLock<Arc<Mesh>> = LazyLock::new(|| MeshBuilder::new(0, 0).finish(None));
    NONE.clone()
}

/// The meshes of a turret's states that `wanted` takes, as one.
fn turret_meshes(p: &Part, wanted: impl Fn(StateId) -> bool) -> Arc<Mesh> {
    let of = decode_state_meshes(p).ok().flatten().map_or(&[][..], |m| &m.meshes);
    let some: Vec<Arc<Mesh>> = of.iter().filter(|x| wanted(x.state)).map(|x| x.mesh.clone()).collect();
    if some.is_empty() { no_faces() } else { joined(&some) }
}

/// What the game's designer draws of a turret with its own texture, txTurretConsole.bmp, after its base and gun with the
/// palette (OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:4349-4409): the part's RenderTriangles in its
/// stored state. Stored on its gunner screen, that is the screen, lit whole (RenderTrianglesState's SetSelfIllumination(1)
/// reaches only the triangles listed so far, OpenShoresMain@ae5f268 src/lib/math/auscface.h:1398-1402), and then every other
/// state's mesh, unlit (AuScTurret::RenderTriangles, OpenShoresMain@ae5f268
/// src/lib/data/designs/auscparts.cpp:20936-20962); stored in any other state, that state's mesh
/// (AuScStatePart::RenderTriangles, OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:10530-10537). The own pass is
/// drawn after the palette pass under GL_LESS (OpenShoresMain@ae5f268
/// src/lib/atom/entities/design/dadesigner.cpp:4612, 4637-4639), so its copies of the base and gun meshes lose to the
/// identical palette ones and are left out here.
fn turret_own_pass(p: &Part) -> DrawGroup {
    let current = decode_state_meshes(p).ok().flatten().map(|m| m.current);
    let shown = |st: StateId| st != TURRET_BASE && st != TURRET_GUN;
    if current != Some(TURRET_SCREEN) {
        return DrawGroup { faces: turret_meshes(p, |st| shown(st) && Some(st) == current), own: true, lit: JsSet::new() };
    }
    let screen = turret_meshes(p, |st| st == TURRET_SCREEN);
    let rest = turret_meshes(p, |st| st != TURRET_SCREEN && shown(st));
    let mut lit = JsSet::new();
    for f in 0..screen.faces() {
        lit.add(f);
    }
    DrawGroup { faces: joined(&[screen, rest]), own: true, lit }
}

/// A turret's Base and Gun meshes together, as the designer's Preview draws it (OpenShoresMain@5972fc2
/// src/lib/atom/entities/design/dadesigner.cpp:4346-4353: SetState Base, RenderTriangles, SetState Gun, RenderTriangles; the
/// game in flight does the same, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3753). Whatever state it is
/// stored in; the stored meshes are already in place, so no rotation is applied. The gunner screen and the gun-fire and
/// reload frames are not drawn. None when the body doesn't decode or neither mesh is there.
pub(crate) fn turret_faces(p: &Part) -> Option<Arc<Mesh>> {
    Some(turret_meshes(p, |st| st == TURRET_BASE || st == TURRET_GUN)).filter(|m| m.faces() > 0)
}

/// Faces drawn one way: with the part's own texture on their slot-0 faces (`own`) or the palette alone, `lit` (their numbers
/// in `faces`) drawn whole at full self-illumination.
#[derive(Clone)]
pub struct DrawGroup {
    pub faces: Arc<Mesh>,
    pub own: bool,
    pub lit: JsSet<u32>,
}

/// How part `p`'s solid faces (solid_faces) are drawn, in order. A turret in the edit look draws its base and gun with the
/// palette, then its own pass (turret_own_pass); every other part draws all its faces one way, with its own texture if it has
/// one.
pub fn draw_groups(p: &Arc<Part>, faces: &Arc<Mesh>, ship: bool) -> Result<Vec<DrawGroup>, SohError> {
    let all = |own: bool| DrawGroup { faces: faces.clone(), own, lit: JsSet::new() };
    Ok(if p.ty != TURRET || ship { vec![all(true)] } else { vec![all(false), turret_own_pass(p)] })
}

pub type SketchShownResult = SketchTextureResult;

/// What a Sketch part draws in the edit look: the image in `bytes` (read by the caller from the path the part stores), or why
/// its plain faces show instead: `miss` when the caller says why it has no bytes. A Sketch storing no path names no image,
/// whatever bytes come with it (own_picture gives it none either).
pub fn sketch_shown(p: &Arc<Part>, bytes: Option<&[u8]>, miss: Option<&str>) -> Result<SketchShownResult, SohError> {
    match bytes {
        _ if sketch_file_path(p).is_none() => Ok(SketchTextureResult::Text("it names no image".to_owned())),
        Some(b) => sketch_texture(b),
        None => Ok(SketchTextureResult::Text(miss.unwrap_or("its image wasn't given to the render (core reads no file a part names)").to_owned())),
    }
}

named! {
    pub enum SketchMissWhyWhy {
        Refused = "refused",
        Missing = "missing",
        TooLarge = "tooLarge",
    }
}

/// Why a Sketch's image wasn't read, in the words a render's note gives it (RenderOptions.sketchMisses): outside what may be
/// read, not there, or larger than the 64 MB a Sketch's image may be. The app's view says the same in its own text.
pub fn sketch_miss_why(why: SketchMissWhyWhy) -> String {
    match why {
        SketchMissWhyWhy::Refused => "its image is outside the folders Drydock may read (the project folder and the files the user allowed)",
        SketchMissWhyWhy::Missing => "its image file wasn't found",
        SketchMissWhyWhy::TooLarge => "its image is larger than 64 MB",
    }
    .to_owned()
}

/// How one face is drawn, before lighting (face_look).
#[derive(Clone)]
pub struct FaceLook {
    /// The palette slot the game shows it with (shown_slot).
    pub slot: u8,
    /// The part's own texture covers it instead of the slot's.
    pub own: bool,
    /// The color blended over its texture, [r, g, b, amount], 0..1 (face_paint).
    pub paint: [f64; 4],
    /// Its opacity as stored (a ship's bare station draws whole whatever it says).
    pub opacity: f64,
    /// Its self-illumination, 0..1.
    pub emit: f64,
    /// Drawn at full self-illumination whatever `emit` says.
    pub bright: bool,
    /// Its surface effect, 0 for none.
    pub effect: f64,
    /// Painted in a theme color.
    pub themed: bool,
    pub shine: f64,
    pub reflectivity: f64,
}

/// How face `f` of draw group `g` is drawn: its slot, whether the part's own texture covers it (SetSurfaceTexture(0, ...):
/// slot 0 only, OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:5144-5148; every face of a bare station),
/// its paint, opacity and self-illumination. `has_own`: the part has its own texture; `own_bright`: it draws all its faces at
/// full self-illumination; `bare`: a ship's station, drawn unpainted and whole. None for a face the game doesn't draw (its
/// opacity isn't a number).
pub fn face_look((m, f): FaceOf<'_>, g: &DrawGroup, has_own: bool, own_bright: bool, bare: bool, theme: &[Vec3]) -> Result<Option<FaceLook>, SohError> {
    let a = decode_face_attr(m.attr(f))?;
    let number = |x: Option<f32>, or: f64| x.map_or(or, f64::from);
    let opacity = number(a.opacity, 1.0);
    if opacity.is_nan() {
        return Ok(None);
    }
    let slot = shown_slot(a.tex_index);
    let paint = face_paint(a.color_theme, a.paint.as_ref().filter(|_| !bare), theme);
    Ok(Some(FaceLook {
        slot,
        own: has_own && g.own && (slot == 0 || bare),
        paint,
        opacity,
        emit: js_max(0.0, js_min(1.0, number(a.self_illumination, 0.0))),
        bright: (g.own && has_own && own_bright) || g.lit.has(&f),
        effect: if bare { 0.0 } else { f64::from(a.surface_effect.unwrap_or(0)) },
        themed: paint[3] > 0.0 && a.color_theme.is_some_and(|t| usize::from(t) < theme.len()),
        shine: number(a.shine, 0.0),
        reflectivity: number(a.reflectivity, 0.0),
    }))
}

struct VertexExtras {
    euv: [f32; 2],
    ei: f32,
    glow: Vec3,
}

const PLAIN: VertexExtras = VertexExtras { euv: [0.0; 2], ei: 1.0, glow: [0.0; 3] };

fn f32_at(b: &[u8], at: usize) -> Option<f32> {
    b.get(at..)?.first_chunk::<4>().map(|b| f32::from_be_bytes(*b))
}

/// The QColor at the front of some bytes, its last component aside, which no color uses.
fn color_at(b: &[u8]) -> Option<QColor> {
    let b = b.first_chunk::<9>()?;
    let at = |i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
    Some(QColor { spec: b[0] as i8, a: at(1), r: at(3), g: at(5), b: at(7), pad: 0 })
}

/// A vertex's effect UV, effect intensity and glow, from its has-what trailer (AuScPoint, OpenShoresMain@5972fc2
/// src/lib/math/auscface.h:505-532). Of a trailer cut short, what could be read stands.
fn vertex_extras(x: &[u8]) -> VertexExtras {
    let mut out = PLAIN;
    let Some((has, mut b)) = x.split_first() else { return out };
    if has & 0x02 != 0 {
        let Some(u) = f32_at(b, 0) else { return out };
        out.euv[0] = u;
        let Some(v) = f32_at(b, 4) else { return out };
        out.euv[1] = v;
        b = &b[8..];
    }
    if has & 0x04 != 0 {
        let Some(i) = f32_at(b, 0) else { return out };
        out.ei = i;
        b = &b[4..];
    }
    if has & 0x10 != 0 {
        if let Some(c) = color_at(b) {
            out.glow = qcolor_rgb(&c).unwrap_or([0.0; 3]);
        }
    }
    out
}

/// A corner's glow color from its extra bytes, [r, g, b] 0-1, as vertex_extras reads it: the QColor the game sends as the
/// vertex's glow (OpenShoresMain@ae5f268 src/lib/graphics/auglsl.cpp:311-313); black when the corner stores none.
pub fn corner_glow(extra: &[u8]) -> Result<Vec3, SohError> {
    Ok(vertex_extras(extra).glow)
}

/// Whether a point's three numbers are finite.
pub fn finite(p: &[f64]) -> bool {
    p.first_chunk::<3>().is_some_and(|p| p.iter().all(|x| x.is_finite()))
}

pub fn finite_tri(t: [&Vec3; 3]) -> bool {
    t.iter().all(|p| finite(&p[..]))
}

// ------------------------------------------------------------------ the scene

/// Dark textures are lifted toward mid gray in the flat picture so its shading still reads: color' = LIFT + (1 - LIFT) * color.
pub const LIFT: f64 = 0.24;

/// AuScFace's SURFACE_EFFECT count (OpenShoresMain@5972fc2 src/lib/math/auscface.h:66): CreateForSc makes a buffer of each
/// effect below it, so a face past it is never drawn (OpenShoresMain@5972fc2 src/lib/graphics/auglsl.cpp:831-843).
const EFFECT_COUNT: f64 = 32.0;

/// The game's buffers in the order it draws them, both passes (DaSc::RenderScShader and RenderScShaderBlend,
/// OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:17605-17931; at a distance the game also skips some of them,
/// m_FarMode, which the pictures here don't). A ship's merged hull is every part with no buffer of its own.
pub mod layers {
    pub const LIFT: f64 = 0.0;
    pub const ROOM: f64 = 1.0;
    pub const INTERIOR_ROOM: f64 = 2.0;
    pub const WINDOW: f64 = 3.0;
    pub const DOOR: f64 = 4.0;
    pub const HULL: f64 = 5.0;
    pub const GEAR: f64 = 6.0;
    pub const BEACON: f64 = 7.0;
    pub const HEADLIGHT: f64 = 8.0;
    pub const NAV_LIGHT: f64 = 9.0;
    pub const STROBE: f64 = 10.0;
    pub const TURRET: f64 = 11.0;
    pub const DECAL: f64 = 12.0;
    pub const OWN_DECAL: f64 = 13.0;
    /// The game's own models (game_models.rs), which are in no buffer of the ship's: drawn after its opaque ones. The
    /// TypeScript core never had it.
    pub const MODEL: f64 = 14.0;

    /// All but Model, by the name they have in the TypeScript core.
    pub const ALL: &[(&str, f64)] = &[("Lift", LIFT), ("Room", ROOM), ("InteriorRoom", INTERIOR_ROOM), ("Window", WINDOW), ("Door", DOOR), ("Hull", HULL), ("Gear", GEAR), ("Beacon", BEACON), ("Headlight", HEADLIGHT), ("NavLight", NAV_LIGHT), ("Strobe", STROBE), ("Turret", TURRET), ("Decal", DECAL), ("OwnDecal", OWN_DECAL)];
}

/// Not drawn by the game.
pub const NOT_DRAWN: f64 = 255.0;

#[derive(Clone)]
pub struct LightSet {
    pub lights: Lights,
    /// The same without the ship's own light, which never reaches the back of a face: for the back faces a cutaway shows.
    pub behind: Lights,
    /// The shader's uniform glow (a window's or a lit lens's).
    pub glow: Vec3,
}

named! {
    /// Which of the ship's lights a sprite is, by the switches at the helm; an engine's glow hangs on none of them.
    pub enum SpriteOf {
        Engine = "engine",
        Head = "head",
        Navigation = "navigation",
        Strobe = "strobe",
    }
}

/// A light sprite: an additive point sprite `size / (.2 (z + 3))` pixels wide (SpriteSize.v.glsl, SpriteSize.f.glsl).
#[derive(Clone)]
pub struct Sprite {
    pub of: SpriteOf,
    pub pos: Vec3,
    pub size: f64,
    pub color: Vec3,
    /// The game's picture it draws.
    pub file: String,
}

/// Every solid triangle, flat: corners (9 a triangle) and unit normals (9), its flat color (3: the texture's average with the
/// paint over it, lifted, for textures 'flat'), opacity, self-illumination, shine, reflectivity, part id, whether it belongs
/// to a room (rooms are always culled from behind, so a cutaway sees into them), and what per-pixel shading needs: the palette
/// slot (or its own texture), the corners' UVs (6), effect UVs (6), effect intensities (3) and glow (9), the paint (4), the
/// surface effect, its light set and its buffer. `order` lists the triangles as the game draws them. Kept with the design, by
/// the options.
#[derive(Default)]
pub struct Scene {
    pub n: f64,
    pub pos: Vec<f64>,
    /// The corners the view fits: those with an opacity worth seeing.
    pub fit: Vec<f64>,
    pub normal: Vec<f32>,
    pub col: Vec<f32>,
    pub opacity: Vec<f32>,
    pub emit: Vec<f32>,
    /// Drawn at full self-illumination whatever its face says (OwnTexture.bright).
    pub bright: Vec<u8>,
    pub shine: Vec<f32>,
    pub reflect: Vec<f32>,
    pub part: Vec<i32>,
    pub room: Vec<u8>,
    /// Whether it belongs to a room or is in one's group: what a cutaway lights for inspection.
    pub inside: Vec<u8>,
    pub slot: Vec<u8>,
    /// Its own texture's place in `own`, or -1.
    pub own_index: Vec<i16>,
    pub uv: Vec<f32>,
    pub euv: Vec<f32>,
    pub eint: Vec<f32>,
    pub glow: Vec<f32>,
    pub paint: Vec<f32>,
    pub effect: Vec<u8>,
    pub layer: Vec<u8>,
    pub light: Vec<u16>,
    pub lights: Vec<LightSet>,
    pub own: Vec<Arc<Texture>>,
    pub order: Vec<i32>,
    pub sprites: Vec<Sprite>,
    pub notes: Vec<String>,
    pub tex: SlotTextures,
}

#[derive(Clone)]
pub struct SceneOptions {
    pub look: Look,
    /// Rooms lit by their own lights, windows glowing with them.
    pub room_light: bool,
    /// The inside of the ship is drawn (RenderScShader's m_InsideVisible).
    pub inside: bool,
    /// The eye is aboard (in one of the rooms): doors take their room's light (RenderDoorVAOs, RenderInteriorDoorVAOs,
    /// OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:13313-13511).
    pub aboard: bool,
    pub theme: Option<ThemeColors>,
    pub empire: Option<ShownEmpire>,
    /// Single doors' states, by part id, whatever the rest are in.
    pub doors: Option<DoorsShown>,
    /// Each Sketch part's image, by part id, as the caller read it from the path the part stores (core never reads it).
    pub sketch_images: Option<JsMap<u32, Arc<[u8]>>>,
    /// Why a Sketch's image wasn't given, by part id, as the caller's file check found (sketch_miss_why); its note says so.
    pub sketch_misses: Option<JsMap<u32, String>>,
    /// Which pictures icon parts show in the 'edit' look: Drydock's icons (when left out) or the game designer's.
    pub icon_parts: Option<IconParts>,
    /// The tables, chairs and consoles the game draws and its designer doesn't, where a ship's inside is drawn.
    pub models: bool,
    /// What a ship's screens show with somebody aboard; at rest when left out.
    pub screens: Option<Screens>,
}

fn group(p: &Part) -> &[u16] {
    p.header.group.as_deref().unwrap_or(&[])
}

/// The group name "Hull", which is no room's.
const HULL_GROUP: [u16; 4] = [b'H' as u16, b'u' as u16, b'l' as u16, b'l' as u16];

/// A room's light and whether it is sunlit.
#[derive(Clone, Copy)]
pub(crate) struct RoomLight {
    pub light: f64,
    pub sunlit: bool,
}

/// A room's light byte (AuScRoom::operator<<, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:10048-10065); Bright
/// and sunlit before version 0x0C.
pub(crate) fn room_light_of(p: &Part) -> RoomLight {
    match suffix_of(p).last() {
        Some(b) if body_version(p) >= 0x0c => RoomLight { light: f64::from(b & 0x0f), sunlit: b & 0x80 != 0 },
        _ => RoomLight { light: interior_light::BRIGHT, sunlit: true },
    }
}

/// A lens's stored color at the start of its own bytes (AuScNavLightLens 19418, AuScLightLens 19302; a beacon's and strobe's
/// from version 0x0E), else the type's first one.
fn lens_color(p: &Part) -> Vec3 {
    let fallback = match p.ty {
        HEADLIGHT_LENS => return CARBON_ARC,
        ROTATING_BEACON_LENS | NAV_LIGHT_LENS => [1.0, 0.0, 0.0],
        _ => [1.0; 3],
    };
    if matches!(p.ty, ROTATING_BEACON_LENS | STROBE_LENS) && body_version(p) < 0x0e {
        return fallback;
    }
    color_at(suffix_of(p)).and_then(|c| qcolor_rgb(&c)).unwrap_or(fallback)
}

/// The middle of a mesh's extents (a lens's LightLoc, OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:19997-20002).
pub(crate) fn middle(m: &Mesh) -> Option<Vec3> {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in m.shape.pos.view().iter().filter(|p| finite(&p[..])) {
        for k in 0..3 {
            lo[k] = js_min(lo[k], p[k]);
            hi[k] = js_max(hi[k], p[k]);
        }
    }
    (lo[0] <= hi[0]).then(|| mid(&lo, &hi))
}

/// The ship's exterior light: a Light Bulb's (the last in the file; the game's is the last of its part hash's, and a design
/// may have one only: IsOnePerDesign, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:10814), read as AuScLightBulb
/// does (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21755-21770) and placed by its quad (LightLoc, LightDir,
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21919-21934); lighting::ship_light without one. The ship is
/// taken to be powered, as the light needs (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:9993): one with no
/// capacitor volume at all is dark in the game.
pub fn ship_light(d: &Design) -> PointLight {
    held_parts(d).filter(|p| p.ty == LIGHT_BULB && !is_omitted(p)).filter_map(|p| bulb_light(p)).last().unwrap_or_else(lighting::ship_light)
}

fn bulb_light(p: &Part) -> Option<PointLight> {
    let suffix = suffix_of(p).first_chunk::<27>()?;
    let m = own_mesh(p).filter(|m| m.faces() > 0)?;
    let v = quad_corners((m, 0)).filter(|v| v.iter().all(|q| finite(&q[..])))?;
    let number = |at: usize| f64::from(f32::from_be_bytes([suffix[at], suffix[at + 1], suffix[at + 2], suffix[at + 3]]));
    // Saved before version 0x0A these were broken, and are put right on reading.
    let old = body_version(p) <= 9;
    let [k_l, cos_inner, cos_outer] = if old { [0.005, 0.939692621, 0.5] } else { [number(11), number(19), number(23)] };
    let spot = cos_inner > -1.0 || cos_outer > -1.0;
    let (bottom, top) = (mid(&v[0], &v[3]), mid(&v[1], &v[2]));
    let up = sub(&top, &bottom);
    Some(PointLight {
        pos: if spot { bottom } else { mid(&v[0], &v[2]) },
        color: color_at(suffix).and_then(|c| qcolor_rgb(&c)).unwrap_or(CARBON_ARC),
        k_l,
        k_q: number(15),
        cos_outer,
        cos_inner,
        dir: unit_div_over(&up, length_hypot(&up), 0.0).unwrap_or([0.0; 3]),
    })
}

/// The picture of an engine's glow.
pub(crate) const ENGINE_GLOW: &str = "particle.bmp";

/// The sprites of a picture that stands still: a strobe is lit for five pictures in a second, so it has none.
pub(crate) fn still_sprites_of(d: &Design, contrail: Option<Vec3>) -> Vec<Sprite> {
    let mut all = sprites_of(d, contrail);
    all.retain(|s| s.of != SpriteOf::Strobe);
    all
}

/// The sprites of a ship whose lights are all lit and whose drive idles (DaSc::InitPreview; RenderLightSprites, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:16074-16199;
/// PsEngineTrail::Render).
pub(crate) fn sprites_of(d: &Design, contrail: Option<Vec3>) -> Vec<Sprite> {
    let mut out = vec![];
    let h = ship_light(d);
    let reach = if h.k_q > 0.0 { (1.0 / h.k_q).sqrt() } else { HEADLIGHT_REACH };
    let contrail = contrail.map_or(DEFAULT_CONTRAIL, |c| c.map(|x| x / 255.0));
    // All strobes have the color of one of them (:16176): in the game of the first in its hash, here of the first in part order.
    let mut strobes: Option<Vec3> = None;
    for p in held_parts(d).filter(|p| matches!(p.ty, LIGHT_LENS | HEADLIGHT_LENS | NAV_LIGHT_LENS | STROBE_LENS | CONTRAIL_EMITTER) && !is_omitted(p)) {
        let Some((m, at)) = own_mesh(p).and_then(|m| Some((m, middle(m)?))) else { continue };
        let (of, size, color, file) = match p.ty {
            NAV_LIGHT_LENS => (SpriteOf::Navigation, 3000.0, lens_color(p), "txLightOmni.png"),
            STROBE_LENS => (SpriteOf::Strobe, 4000.0, *strobes.get_or_insert_with(|| lens_color(p)), "txLightOmni.png"),
            CONTRAIL_EMITTER => {
                let (t, pos) = (m.corners(0), m.shape.pos.view());
                let end = if t.len() > 3 { 4 } else { 2 };
                // AuScContrailEmitter::EmitterDiameter (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19874):
                // ll to lr, at least a meter.
                let dia = js_max(FEET_PER_METER, distance_hypot(pos.at(t.start), pos.at(t.start + end)));
                // At rest every particle is at the emitter, so nothing but the glow is drawn: three sprites, each a fifth of
                // the particles' worth (35 / 5) twice over (psenginetrail.cpp, "Draw Engine effect").
                let k = ((2.0 * 7.0) / 35.0) * 3.0;
                (SpriteOf::Engine, 450.0 * dia, contrail.map(|c| c * k), ENGINE_GLOW)
            }
            _ => (SpriteOf::Head, 3000.0 + (reach / (250.0 * FEET_PER_METER)) * 3000.0, h.color, "txLightOmni.png"),
        };
        out.push(Sprite { of, pos: at, size, color, file: file.to_owned() });
    }
    out
}

/// A rotating beacon's light: two beams of `txLightHeadlight.png`, opposite each other, that go round `axis` once a second (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1112, :16201-16258).
pub(crate) struct Beacon {
    pub at: Vec3,
    /// As the part has it, of any length; a beacon of a part older than the axis turns about the way up (AuScRotatingBeaconLens, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:20492-20526).
    pub axis: Vec3,
    pub color: Vec3,
}

pub(crate) fn beacons_of(d: &Design) -> Vec<Beacon> {
    let axis = |p: &Part| {
        let at = match body_version(p) {
            0x0e.. => 11,
            0x0a.. => 0,
            _ => return None,
        };
        let b = suffix_of(p).get(at..)?.first_chunk::<24>()?;
        let v: Vec3 = std::array::from_fn(|k| f64::from_be_bytes(std::array::from_fn(|i| b[8 * k + i])));
        finite(&v).then_some(v)
    };
    let lenses = held_parts(d).filter(|p| p.ty == ROTATING_BEACON_LENS && !is_omitted(p));
    lenses.filter_map(|p| Some(Beacon { at: middle(own_mesh(p)?)?, axis: axis(p).unwrap_or([0.0, 0.0, 1.0]), color: lens_color(p) })).collect()
}

/// Whether a point is in one of the room voids: an odd number of faces above it (counted a hair to one side, so an edge two
/// faces share isn't counted twice).
pub fn in_room(d: &Arc<Design>, at: &Vec3) -> bool {
    let q = [at[0] + 1.3e-7, at[1] + 2.9e-7, at[2]];
    let above = |[a, b, c]: [&Vec3; 3]| {
        if !finite_tri([a, b, c]) {
            return false;
        }
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
        if area == 0.0 {
            return false;
        }
        let u = ((b[0] - q[0]) * (c[1] - q[1]) - (c[0] - q[0]) * (b[1] - q[1])) / area;
        let v = ((c[0] - q[0]) * (a[1] - q[1]) - (a[0] - q[0]) * (c[1] - q[1])) / area;
        !(u < 0.0 || v < 0.0 || u + v >= 1.0) && u * a[2] + v * b[2] + (1.0 - u - v) * c[2] > q[2]
    };
    let voids = held_parts(d).filter(|p| p.ty == ROOM_VOID && !is_omitted(p));
    voids.filter_map(|p| own_mesh(p)).any(|m| m.shape.pos.view().tris().filter(|t| above(*t)).count() % 2 == 1)
}

/// The buffer a part's faces are in and the light on them. `sub` orders rooms: each with its meshes after it.
#[derive(Clone, Copy)]
struct Place {
    layer: f64,
    light: u16,
    sub: u32,
}

/// What of the ship's lights is on in a light set, its ambient and its glow.
#[derive(Clone, Copy, PartialEq)]
struct LightKey {
    suns: bool,
    points: bool,
    ambient: Vec3,
    glow: Vec3,
}

/// Which light falls on which part.
struct Placer<'a> {
    d: &'a Arc<Design>,
    o: &'a SceneOptions,
    ship: bool,
    /// The rooms' own lights are on.
    lit: bool,
    /// The light outside: the look's suns, and in the Preview the ship's own light.
    outside: Lights,
    /// Whether what the eye enters by (doors, windows) has the ship's own light.
    entry_points: bool,
    void_names: HashSet<&'a [u16]>,
    /// Rooms by group name, the first of a name deciding its light, with their order.
    rooms: JsMap<&'a [u16], (RoomLight, u32)>,
    door_rooms: HashMap<PartId, &'a [u16]>,
    /// Of the headlight, beacon and strobe lenses, the last part of each buffer.
    last_of: HashMap<u8, &'a Arc<Part>>,
    window_ambient: Vec3,
    no_ship: u16,
    entry: u16,
    lights: Vec<LightSet>,
    keys: Vec<(LightKey, u16)>,
}

const NO_GLOW: Vec3 = [0.0; 3];

impl<'a> Placer<'a> {
    fn new(d: &'a Arc<Design>, o: &'a SceneOptions) -> Result<Placer<'a>, SohError> {
        let ship = o.look != Look::Edit;
        let lit = ship && o.room_light;
        // The ship's own light is on in the Preview (InitPreview, OpenShoresMain@5972fc2
        // src/lib/atom/entities/vehicles/dasc.cpp:14620). Rooms, their meshes and lifts are drawn with it off
        // (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:17622-17637, 17791-17807); windows and doors too
        // when the eye is aboard (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:17639-17657, 17809-17827).
        let mut outside = lights_of(o.look);
        if o.look == Look::Preview {
            outside.points = vec![ship_light(d)];
        }
        let mut at = Placer {
            d,
            o,
            ship,
            lit,
            entry_points: !(o.inside && o.aboard),
            void_names: HashSet::new(),
            rooms: JsMap::new(),
            door_rooms: HashMap::new(),
            last_of: HashMap::new(),
            window_ambient: outside.ambient,
            no_ship: 0,
            entry: 0,
            lights: vec![LightSet { behind: Lights { points: vec![], ..outside.clone() }, lights: outside.clone(), glow: NO_GLOW }],
            keys: vec![],
            outside,
        };
        at.look_round();
        at.window_ambient = at.last_room_ambient()?;
        // With the rooms' own lights left out (not the game's doing), what never has the ship's light has the suns.
        if o.look == Look::Preview {
            at.no_ship = at.light_id(LightKey { suns: true, points: false, ambient: at.outside.ambient, glow: NO_GLOW });
        }
        if !at.entry_points {
            at.entry = at.no_ship;
        }
        Ok(at)
    }

    /// What the lights go by, from every part. Rooms by group name (AuScParts::RoomLight); m_RoomLightStates holds only the
    /// names room voids have (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:13664-13673), so a Room with none
    /// of its name is Dark (DaSc::InteriorLight, OpenShoresMain@5972fc2
    /// src/lib/atom/entities/vehicles/dasc.cpp:6528-6536).
    fn look_round(&mut self) {
        let doors = self.lit && self.o.aboard;
        for p in held_parts(self.d).filter(|p| !is_omitted(p)) {
            let g = group(p);
            match p.ty {
                ROOM_VOID => {
                    if g != HULL_GROUP {
                        self.void_names.insert(g);
                    }
                    if doors {
                        self.add_door_room(p, g);
                    }
                }
                ROOM => {
                    let (l, ordinal) = (room_light_of(p), self.rooms.len() as u32);
                    self.rooms.get_or_set(g, || (l, ordinal)).0.sunlit |= l.sunlit;
                }
                // In the Preview the nav lights, headlight and beacons are on; a strobe is lit a few frames at a time, so it
                // is dark here (DaSc::InitPreview; OpenShoresMain@5972fc2
                // src/lib/atom/entities/vehicles/dasc.cpp:1104-1108). Headlight, beacon and strobe lenses are each one merged
                // buffer with one glow, its last part's (OpenShoresMain@5972fc2
                // src/lib/atom/entities/vehicles/dasc.cpp:3194-3229, 13595-13621): lenses of several colors all glow in one.
                LIGHT_LENS | HEADLIGHT_LENS => drop(self.last_of.insert(LIGHT_LENS, p)),
                ROTATING_BEACON_LENS => drop(self.last_of.insert(p.ty, p)),
                _ => {}
            }
        }
    }

    /// A door's room is the room void's that goes with its open state (m_DoorRooms, OpenShoresMain@5972fc2
    /// src/lib/atom/entities/vehicles/dasc.cpp:3136-3151).
    fn add_door_room(&mut self, p: &'a Part, g: &'a [u16]) {
        let number = |name: &str| match setting_of(p, name) {
            Some(SettingValue::Num(n)) => Some(*n),
            _ => None,
        };
        let door = number("assoc_part").filter(|n| *n != 0.0 && number("assoc_state") == Some(f64::from(DOOR_OPEN.0)));
        if let Some(door) = door {
            self.door_rooms.entry(PartId(door as u16)).or_insert(g);
        }
    }

    /// What an unexpanded compact Old Plan says of a room. It answers RoomLight and RoomIsSunlit for every name from its own
    /// lists (AuScParts::RoomLight and RoomIsSunlit, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:6049-6075). The
    /// game client expands the plan and takes the light from its generated rooms, which the lists were written from, so the
    /// answer is the same (model/old_plan.rs).
    fn planned(&self, g: &[u16]) -> Result<Option<RoomLight>, SohError> {
        Ok(plan_room_light(self.d, &String::from_utf16_lossy(g))?.map(|l| RoomLight { light: l.light, sunlit: l.sunlit }))
    }

    fn room_state(&self, g: &[u16]) -> Result<f64, SohError> {
        if !self.void_names.contains(g) {
            return Ok(interior_light::DARK);
        }
        Ok(self.planned(g)?.or(self.rooms.get(&g).map(|r| r.0)).map_or(interior_light::BRIGHT, |l| l.light))
    }

    fn sunlit_room(&self, g: &[u16]) -> Result<bool, SohError> {
        Ok(self.planned(g)?.or(self.rooms.get(&g).map(|r| r.0)).is_some_and(|l| l.sunlit))
    }

    fn room_ambient(&self, g: &[u16]) -> Result<Vec3, SohError> {
        Ok(interior_ambient(self.room_state(g)?, self.sunlit_room(g)?, &self.outside.ambient))
    }

    /// Windows are drawn after the rooms without setting the ambient back, so their base light is the last room's
    /// (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:17631-17667); which is last is the hash's, here the
    /// file's.
    fn last_room_ambient(&self) -> Result<Vec3, SohError> {
        let mut last = self.rooms.keys().last();
        for g in self.rooms.keys() {
            if !self.sunlit_room(g)? {
                last = Some(g);
            }
        }
        last.filter(|_| self.lit && self.o.inside).map_or(Ok(self.outside.ambient), |g| self.room_ambient(g))
    }

    fn light_id(&mut self, mut key: LightKey) -> u16 {
        key.points &= !self.outside.points.is_empty();
        if let Some((_, id)) = self.keys.iter().find(|(k, _)| *k == key) {
            return *id;
        }
        let id = self.lights.len() as u16;
        let o = &self.outside;
        let behind = Lights { suns: if key.suns { o.suns.clone() } else { vec![] }, points: vec![], ambient: key.ambient, up: o.up, up_is_eye: o.up_is_eye };
        let lights = Lights { points: if key.points { o.points.clone() } else { vec![] }, ..behind.clone() };
        self.keys.push((key, id));
        self.lights.push(LightSet { lights, behind, glow: key.glow });
        id
    }

    fn room_light(&mut self, g: &[u16], sunlit: bool, points: bool) -> Result<u16, SohError> {
        let ambient = self.room_ambient(g)?;
        Ok(self.light_id(LightKey { suns: sunlit, points, ambient, glow: NO_GLOW }))
    }

    fn window_light(&mut self, p: &Part) -> Result<u16, SohError> {
        if !self.lit {
            return Ok(self.entry);
        }
        let own: Vec<u16>;
        let name = match group(p) {
            g if !g.is_empty() && g != HULL_GROUP => g,
            _ => {
                own = format!("Window{}", p.id).encode_utf16().collect();
                &own
            }
        };
        let light = if self.void_names.contains(name) {
            self.room_state(name)?
        } else if self.rooms.has(&name) {
            interior_light::DARK
        } else {
            facade_light(name)
        };
        Ok(self.light_id(LightKey { suns: true, points: self.entry_points, ambient: self.window_ambient, glow: window_glow(light) }))
    }

    /// The ambient light of a model in room `g`.
    fn model_ambient(&self, g: &[u16]) -> Result<Vec3, SohError> {
        if self.lit { self.room_ambient(g) } else { Ok(self.outside.ambient) }
    }

    /// A light set for models whose ambient comes from `up`, `ambient` of it at most. Of the shader's
    /// mix(floor * ambient, ambient, t) it has the part that goes by t; the floor is the corners' glow (add_models). Every sun
    /// outside is on (game_models.rs), and the ship's own light is off.
    fn model_light(&mut self, ambient: &Vec3, up: &Vec3) -> u16 {
        let behind = Lights { suns: self.outside.suns.clone(), points: vec![], ambient: ambient.map(|a| a * (1.0 - MODEL_AMBIENT_FLOOR)), up: *up, up_is_eye: None };
        self.lights.push(LightSet { lights: behind.clone(), behind, glow: NO_GLOW });
        (self.lights.len() - 1) as u16
    }

    fn lens_light(&mut self, p: &Part) -> u16 {
        if self.o.look != Look::Preview {
            return 0;
        }
        let last = self.last_of.get(&if p.ty == HEADLIGHT_LENS { LIGHT_LENS } else { p.ty });
        let glow = last.map_or_else(|| lens_color(p), |last| lens_color(last));
        self.light_id(LightKey { suns: true, points: true, ambient: self.outside.ambient, glow })
    }

    fn door_light(&mut self, p: &Part) -> Result<u16, SohError> {
        if !self.lit || !self.o.aboard {
            return Ok(self.entry); // seen from outside, every door has the outside's light, the ship's own with it
        }
        let g = self.door_rooms.get(&p.id).copied().unwrap_or(&[]);
        let sunlit = self.sunlit_room(g)?;
        self.room_light(g, sunlit, self.entry_points)
    }

    fn place(&mut self, p: &Part) -> Result<Place, SohError> {
        use layers as l;
        let t = p.ty;
        let at = |layer: f64, light: u16| Ok(Place { layer, light, sub: 0 });
        let own = is_own_textured(t, &self.o.look);
        // The designer draws a turret's base and gun with the palette, its own pass after them (turret_own_pass). Every other
        // own-textured part is an AuScScreen, whose IsDecal is true (OpenShoresMain@ae5f268
        // src/lib/data/designs/auscparts.h:5452-5455), so the designer puts it in its own-decal buffers
        // (OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:4411-4437) and draws them blended with a polygon
        // offset of -1 and GL_LEQUAL, back faces culled (OpenShoresMain@ae5f268
        // src/lib/atom/entities/design/dadesigner.cpp:4642-4658): the OwnDecal layer. Only the turret's own pass goes in the
        // plain own buffers, drawn under GL_LESS with culling off (OpenShoresMain@ae5f268
        // src/lib/atom/entities/design/dadesigner.cpp:4638-4640): the Routine layer here (the Room layer's number), where the
        // edit look draws every back face anyway (game_draw.rs), tinted as DesignerShowBacks tints them, so a turret's screen
        // seen from behind shows that tint rather than its picture. The edit view's order is DaDesigner::RenderDesign's
        // (OpenShoresMain@5972fc2 src/lib/atom/entities/design/dadesigner.cpp:4552-4656): everything else, windows, decals,
        // own-texture decals.
        if !self.ship {
            return at(if t == WINDOW { l::WINDOW } else if own && t != TURRET { l::OWN_DECAL } else if t == DECAL { l::DECAL } else { l::ROOM }, 0);
        }
        // OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:28499-28502
        if t == BERTH_NAME && suffix_of(p).starts_with(&[0, 0]) {
            return at(NOT_DRAWN, 0);
        }
        match t {
            _ if own => at(l::OWN_DECAL, 0),
            DECAL => at(l::DECAL, 0),
            WINDOW => at(l::WINDOW, self.window_light(p)?),
            DOOR => at(l::DOOR, self.door_light(p)?),
            LANDING_GEAR => at(l::GEAR, 0),
            TURRET => at(l::TURRET, 0),
            LIGHT_LENS | HEADLIGHT_LENS => at(l::HEADLIGHT, self.lens_light(p)),
            NAV_LIGHT_LENS => at(l::NAV_LIGHT, self.lens_light(p)),
            ROTATING_BEACON_LENS => at(l::BEACON, self.lens_light(p)),
            STROBE_LENS => at(l::STROBE, 0),
            LIFT_PART if !self.o.inside => at(NOT_DRAWN, 0),
            LIFT_PART => at(l::LIFT, if self.lit { self.room_light(group(p), false, false)? } else { self.no_ship }),
            ROOM | MESH => self.place_in_room(p),
            _ => at(l::HULL, 0),
        }
    }

    /// A room's buffer also takes the plain meshes of its group (OpenShoresMain@5972fc2
    /// src/lib/atom/entities/vehicles/dasc.cpp:3350-3363). They are in the hull's too, which is drawn later at the same depth
    /// and so loses; past the distance that shows the inside, the hull's is all there is.
    fn place_in_room(&mut self, p: &Part) -> Result<Place, SohError> {
        let (g, is_room) = (group(p), p.ty == ROOM);
        let Some((r, ordinal)) = self.rooms.get(&g).copied().filter(|_| self.o.inside) else {
            return Ok(Place { layer: if is_room { NOT_DRAWN } else { layers::HULL }, light: 0, sub: 0 });
        };
        let sunlit = if is_room { room_light_of(p).sunlit } else { r.sunlit };
        Ok(Place {
            layer: if sunlit { layers::ROOM } else { layers::INTERIOR_ROOM },
            light: if self.lit { self.room_light(g, sunlit, false)? } else { self.no_ship },
            sub: 2 * ordinal + u32::from(!is_room),
        })
    }
}

/// What a scene goes by beside its design. A caller's files are told by what they hold: their bytes come anew with every call.
#[derive(PartialEq)]
pub(crate) struct SceneKey {
    state: DesignState,
    look: Look,
    /// room_light, inside, aboard; whether theme colors were given; the single-user empire; the game's pictures on icon parts;
    /// the game's models.
    flags: [bool; 7],
    screens: Option<Screens>,
    theme: Vec<Vec3>,
    name: Option<String>,
    contrail: Option<Vec3>,
    flag: Option<Arc<[u8]>>,
    doors: DoorsShown,
    images: Vec<(u32, Arc<[u8]>)>,
    misses: Vec<(u32, String)>,
}

/// The scenes of a design made last: a contact sheet's and a few cameras' options.
pub(crate) type ScenesMade = Keyed<SceneKey, Arc<Scene>, 8>;

pub fn build_scene(d: &Arc<Design>, s: &DesignState, o: &SceneOptions) -> Result<Arc<Scene>, SohError> {
    let empire = o.empire.clone().unwrap_or_default();
    let theme = theme_rgb(o.theme.as_ref())?;
    let key = SceneKey {
        state: *s,
        look: o.look,
        flags: [o.room_light, o.inside, o.aboard, o.theme.is_some(), empire.single_user == Some(true), o.icon_parts == Some(IconParts::Game), o.models],
        screens: o.screens,
        theme: theme.clone(),
        name: empire.name.clone(),
        contrail: empire.contrail,
        flag: empire.flag.clone(),
        doors: o.doors.clone().unwrap_or_default(),
        images: o.sketch_images.iter().flat_map(JsMap::iter).map(|(id, b)| (*id, b.clone())).collect(),
        misses: o.sketch_misses.iter().flat_map(JsMap::iter).map(|(id, why)| (*id, why.clone())).collect(),
    };
    d.memo.get_or_init(Box::default).scenes.get_or_try(key, || Ok(Arc::new(make_scene(d, s, o, &empire, &theme)?)))
}

/// The textures of a scene's own, and what they say.
struct OwnShown<'a> {
    o: &'a SceneOptions,
    empire: &'a ShownEmpire,
    name: Option<String>,
    /// One texture per picture: parts of a type may differ (a spot's commodity, a light bulb's cone).
    by_key: HashMap<String, Option<(OwnTexture, i16)>>,
    textures: Vec<Arc<Texture>>,
    notes: JsSet<String>,
}

impl OwnShown<'_> {
    fn add(&mut self, tex: &Arc<Texture>) -> i16 {
        self.textures.push(tex.clone());
        (self.textures.len() - 1) as i16
    }

    /// Part `p`'s own texture, with its place in `textures`.
    fn of(&mut self, p: &Arc<Part>) -> Result<Option<(OwnTexture, i16)>, SohError> {
        let look = self.o.look;
        let mut mine = None;
        if is_own_textured(p.ty, &look) {
            let key = if look == Look::Edit && self.o.icon_parts != Some(IconParts::Game) && uses_drydock_icon(p.ty) {
                drydock_icon_key(p)
            } else {
                let shown = own_picture_file(p.ty, look, Some(p)).map(str::to_owned);
                let shown = shown.or_else(|| name_text(p.ty, look, self.name.as_deref(), self.empire.name.as_deref()));
                format!("{}|{}", p.ty, shown.unwrap_or_default())
            };
            mine = match self.by_key.get(&key) {
                Some(known) => known.clone(),
                None => {
                    let t = match self.live(p.ty) {
                        Some(t) => Some(t),
                        None => own_texture(p.ty, look, self.name.as_deref(), self.empire, Some(p), self.o.icon_parts)?,
                    };
                    let made = t.map(|t| (t.clone(), self.add(&t.tex)));
                    self.by_key.insert(key, made.clone());
                    made
                }
            };
        }
        // A Sketch in the edit look draws the image the caller gave for it, or else its plain faces, with a note.
        if p.ty == SKETCH && look == Look::Edit {
            match self.sketch(p)? {
                SketchTextureResult::Text(why) => drop(self.notes.add(sketch_note(p.id, sketch_file_path(p).as_deref(), &why))),
                SketchTextureResult::Texture(tex) => {
                    let i = self.add(&tex);
                    mine = Some((OwnTexture { tex, placeholder: false, bright: false, note: None }, i));
                }
            }
        }
        if let Some(note) = mine.as_ref().and_then(|(o, _)| o.note.clone()) {
            self.notes.add(note);
        }
        Ok(mine)
    }

    /// What a ship's screen of type `ty` shows with somebody aboard; None for one that shows the same then, and where the
    /// screens are at rest.
    fn live(&self, ty: u8) -> Option<OwnTexture> {
        let s = self.o.screens.as_ref().filter(|_| self.o.look != Look::Edit)?;
        let tex = match ty {
            STATUS_ALERT => game_image(alert_picture(s))?.as_drawn(false, true),
            STATUS_MISSION => mission_picture(s)?,
            _ => return None,
        };
        Some(OwnTexture { tex, placeholder: false, bright: is_bright_own(ty), note: None })
    }

    fn sketch(&self, p: &Arc<Part>) -> Result<SketchShownResult, SohError> {
        let id = u32::from(p.id.0);
        match self.o.sketch_images.as_ref().and_then(|m| m.get(&id)) {
            Some(b) if sketch_file_path(p).is_some() => file_picture(FileAs::Sketch, b, || sketch_texture(b)),
            _ => sketch_shown(p, None, self.o.sketch_misses.as_ref().and_then(|m| m.get(&id)).map(String::as_str)),
        }
    }
}

/// What every triangle of a part has in common.
struct OfPart<'a> {
    id: i32,
    place: Place,
    room: bool,
    inside: bool,
    /// On a ship a station draws its picture by itself, unlit and whole (DpScCommand::RenderEmpty, OpenShoresMain@5972fc2
    /// src/lib/atom/parts/dpsccommand.cpp:100-135).
    bare: bool,
    own: Option<(bool, i16)>,
    theme: &'a [Vec3],
}

impl Scene {
    /// Adds the triangles of a draw group. True when one of its faces is painted in a theme color.
    fn add_group(&mut self, g: &DrawGroup, p: &OfPart<'_>, subs: &mut Vec<u32>) -> Result<bool, SohError> {
        let m = &g.faces;
        let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
        let mut themed = false;
        // The last face's attribute block, whether it was lit, and its look: neighbors mostly share both.
        let mut last: Option<(usize, bool, Option<FaceLook>)> = None;
        for f in 0..m.faces() {
            let of = (m.attrs.block_of(f), g.lit.has(&f));
            if last.as_ref().is_none_or(|l| (l.0, l.1) != of) {
                last = Some((of.0, of.1, face_look((m, f), g, p.own.is_some(), p.own.is_some_and(|o| o.0), p.bare, p.theme)?));
            }
            let Some((_, _, Some(look))) = &last else { continue };
            themed |= look.themed;
            for t in m.tris(f) {
                if finite_tri(pos.tri(t)) {
                    self.add_triangle(m, t, look, p);
                    for c in 3 * t..3 * t + 3 {
                        self.add_corner(m, c, pos.at(c), nrm.at(c), look.opacity > 0.003, p.bare);
                    }
                    subs.push(p.place.sub);
                }
            }
        }
        Ok(themed)
    }

    fn add_triangle(&mut self, m: &Mesh, t: u32, look: &FaceLook, p: &OfPart<'_>) {
        let slot = usize::from(look.slot);
        let tex = &self.tex.slots[slot];
        // The flat color: the texture's average (an atlas, Decals, sampled at the triangle's UV centroid), painted.
        let flat = if self.tex.atlas[slot] {
            let uv = [0, 1, 2].map(|c| m.uv.at(3 * t + c));
            let [u, v] = [0, 1].map(|k| (uv[0][k] + uv[1][k] + uv[2][k]) / 3.0);
            let [r, g, b, _] = sample(tex, u, v);
            [r, g, b]
        } else {
            tex.avg
        };
        let paint = &look.paint;
        self.col.extend([0, 1, 2].map(|k| (LIFT + (1.0 - LIFT) * (flat[k] + (paint[k] - flat[k]) * paint[3])) as f32));
        self.opacity.push(if p.bare { 1.0 } else { look.opacity as f32 });
        self.emit.push(look.emit as f32);
        self.bright.push(u8::from(look.bright));
        self.shine.push(look.shine as f32);
        self.reflect.push(look.reflectivity as f32);
        self.part.push(p.id);
        self.room.push(u8::from(p.room));
        self.inside.push(u8::from(p.inside));
        self.slot.push(look.slot);
        self.own_index.push(p.own.filter(|_| look.own).map_or(-1, |o| o.1));
        self.paint.extend(paint.map(|x| x as f32));
        self.effect.push(look.effect as u8);
        self.layer.push(if look.effect >= EFFECT_COUNT { NOT_DRAWN } else { p.place.layer } as u8);
        self.light.push(p.place.light);
    }

    fn add_corner(&mut self, m: &Mesh, c: u32, at: &Vec3, n: &Vec3, seen: bool, bare: bool) {
        self.pos.extend(at);
        if seen {
            self.fit.extend(at);
        }
        let l = length_hypot(n);
        self.normal.extend(if l > 0.0 && l.is_finite() { n.map(|x| (x / l) as f32) } else { [0.0; 3] });
        self.uv.extend(m.uv.at(c).map(|x| x as f32));
        let x = m.trail.as_ref().map_or(PLAIN, |t| vertex_extras(t.of(c)));
        self.euv.extend(x.euv);
        self.eint.push(x.ei);
        self.glow.extend(if bare { [0.0; 3] } else { x.glow.map(|x| x as f32) });
    }
}

/// Said where a model or its picture can't be read.
const NO_MODELS_NOTE: &str = "Drydock's copies of the game's tables and console seats couldn't all be read, so some are missing or plain";

/// A ship in the Preview, lit, its inside drawn, with the eye in one of its rooms or in none (`aboard`).
fn lit_options(aboard: bool) -> SceneOptions {
    SceneOptions {
        look: Look::Preview,
        room_light: true,
        inside: true,
        aboard,
        theme: None,
        empire: None,
        doors: None,
        sketch_images: None,
        sketch_misses: None,
        icon_parts: None,
        models: false,
        screens: None,
    }
}

/// The ambient light of a model in each of the rooms `of`, by their group names, in a lit ship at rest.
pub(crate) fn model_ambients<'a>(d: &Arc<Design>, of: impl IntoIterator<Item = &'a [u16]>) -> Result<Vec<Vec3>, SohError> {
    let o = lit_options(false);
    let at = Placer::new(d, &o)?;
    of.into_iter().map(|g| at.model_ambient(g)).collect()
}

/// Which light falls on each part a ship shows, for a view that draws the parts itself: the lights the scene of the Preview has,
/// and each part's place among them, in file order. A part that isn't here isn't seen in a ship. Doors and landing gear are there
/// in the state they are stored in.
pub(crate) fn lit_ship(d: &Arc<Design>, aboard: bool) -> Result<(Vec<LightSet>, Vec<(PartId, u16)>), SohError> {
    let (o, no_doors, mut parts) = (lit_options(aboard), DoorsShown::new(), vec![]);
    let mut at = Placer::new(d, &o)?;
    for p in held_parts(d) {
        if solid_faces(p, designer_state(), true, &no_doors)?.is_some() {
            let place = at.place(p)?;
            if place.layer != NOT_DRAWN {
                parts.push((p.id, place.light));
            }
        }
    }
    Ok((at.lights, parts))
}

/// Adds the game's own models, each triangle a face of the part it stands for.
fn add_models(out: &mut Scene, d: &Arc<Design>, at: &mut Placer<'_>, shown: &mut OwnShown<'_>, subs: &mut Vec<u32>) -> Result<(), SohError> {
    let models = game_models_of(d)?;
    let mut missing = models.missing;
    let mut pictures: HashMap<&str, i16> = HashMap::new();
    // The light sets made: the ambient and the way up of each.
    let mut lights: Vec<(Vec3, Vec3, u16)> = vec![];
    for p in &models.placed {
        let own = match pictures.get(p.picture.as_str()) {
            Some(i) => *i,
            None => {
                let live = shown.o.screens.as_ref().filter(|_| p.picture == LOWER_CONSOLE_PICTURE).and_then(lower_console_picture);
                let tex = live.or_else(|| model_picture(&p.picture));
                missing |= tex.is_none();
                let i = shown.add(&tex.unwrap_or_else(|| Arc::new(solid_texture(&[0.5; 3]))));
                pictures.insert(&p.picture, i);
                i
            }
        };
        let ambient = at.model_ambient(&p.room)?;
        let light = match lights.iter().find(|(a, up, _)| *a == ambient && *up == p.up) {
            Some((_, _, i)) => *i,
            None => {
                let i = at.model_light(&ambient, &p.up);
                lights.push((ambient, p.up, i));
                i
            }
        };
        let (m, place) = (&models.meshes[p.mesh], PointMap::new(&p.at));
        let avg = shown.textures[own as usize].avg;
        // A display is drawn as it is, so nothing is added to it.
        let floor = if p.unlit { [0.0; 3] } else { ambient.map(|a| (a * MODEL_AMBIENT_FLOOR) as f32) };
        for t in 0..m.tris.len() / 3 {
            let corners = [0, 1, 2].map(|k| place.at(&m.tris[3 * t + k]));
            if !finite_tri(corners.each_ref()) {
                continue;
            }
            for (k, c) in corners.iter().enumerate() {
                out.pos.extend(c);
                out.fit.extend(c);
                out.normal.extend(apply_vector(&p.at, &m.normals[3 * t + k]).map(|x| x as f32));
                out.uv.extend(m.uvs[3 * t + k]);
                out.glow.extend(floor);
            }
            out.euv.extend([0.0; 6]);
            out.eint.extend([1.0; 3]);
            out.col.extend(avg.map(|x| (LIFT + (1.0 - LIFT) * x) as f32));
            out.opacity.push(1.0);
            out.emit.push(0.0);
            out.bright.push(u8::from(p.unlit));
            out.shine.push(0.0);
            out.reflect.push(0.0);
            out.part.push(i32::from(p.part.0));
            out.room.push(0);
            out.inside.push(1);
            out.slot.push(0);
            out.own_index.push(own);
            out.paint.extend([0.0; 4]);
            out.effect.push(0);
            out.layer.push(layers::MODEL as u8);
            out.light.push(light);
            subs.push(0);
        }
    }
    if missing {
        shown.notes.add(NO_MODELS_NOTE.to_owned());
    }
    Ok(())
}

fn make_scene(d: &Arc<Design>, s: &DesignState, o: &SceneOptions, empire: &ShownEmpire, theme: &[Vec3]) -> Result<Scene, SohError> {
    let mut out = Scene { tex: slot_textures(d, None), ..Scene::default() };
    let mut at = Placer::new(d, o)?;
    let ship = at.ship;
    let mut shown = OwnShown { o, empire, name: name_of(d), by_key: HashMap::new(), textures: vec![], notes: JsSet::new() };
    let (no_doors, mut themed, mut subs) = (DoorsShown::new(), false, vec![]);
    for p in held_parts(d) {
        let Some(mut faces) = solid_faces(p, s, ship, o.doors.as_ref().unwrap_or(&no_doors))? else { continue };
        let mine = shown.of(p)?;
        if let Some((o, _)) = mine.as_ref().filter(|_| ship && p.ty == EMPIRE_FLAG) {
            let [sx, sy] = flag_scale(o.tex.w, o.tex.h);
            faces = scaled_flag(&faces, sx, sy);
        }
        let place = at.place(p)?;
        let g = group(p);
        let of = OfPart {
            id: i32::from(p.id.0),
            place,
            room: p.ty == ROOM,
            inside: p.ty == ROOM || p.ty == LIFT_PART || (p.ty != WINDOW && (at.rooms.has(&g) || at.void_names.contains(g))),
            bare: ship && is_station(p.ty),
            own: mine.map(|(o, i)| (o.bright, i)),
            theme,
        };
        for g in draw_groups(p, &faces, ship)? {
            themed |= out.add_group(&g, &of, &mut subs)?;
        }
    }
    if o.models && ship && o.inside {
        add_models(&mut out, d, &mut at, &mut shown, &mut subs)?;
    }
    out.n = out.part.len() as f64;
    // A buffer's triangles are drawn newest first (QMultiMap::insert, OpenShoresMain@5972fc2
    // src/lib/math/auscface.cpp:1078-1081 and OpenShoresMain@5972fc2 src/lib/math/auscface.h:1321), so the later of two that
    // tie wins. Which part's buffer comes first within a layer is the hash's; here the later part's.
    out.order = (0..out.part.len() as i32).filter(|i| f64::from(out.layer[*i as usize]) != NOT_DRAWN).collect();
    let place = |i: i32| (out.layer[i as usize], std::cmp::Reverse((subs[i as usize], i)));
    out.order.sort_unstable_by_key(|i| place(*i));
    if o.look == Look::Preview {
        out.sprites = still_sprites_of(d, empire.contrail);
    }
    if themed && o.theme.is_none() {
        shown.notes.add(THEMED_FACES_NOTE.to_owned());
    }
    out.notes = shown.notes.iter().cloned().collect();
    (out.lights, out.own) = (at.lights, shown.textures);
    Ok(out)
}

/// Which effects show in a look and effect state ('live' when left out): none when the state is 'off'; else all in the edit
/// view (DaDesigner::AnimateEffectTextures, OpenShoresMain@1c4a45c
/// src/lib/atom/entities/design/dadesigner.cpp:5876-5984), a powered ship's at rest otherwise (DaSc::AnimateEffectTextures,
/// OpenShoresMain@1c4a45c src/lib/atom/entities/vehicles/dasc.cpp:16131-16330): life support, the maneuver drive, the power
/// plant, sensors and the capacitor, but no FTL drive, shield, transporter or weapon. Which frame shows is effect_image's.
pub fn effect_works(effect: f64, look: Look, state: Option<EffectState>) -> bool {
    if state == Some(EffectState::Off) || effect < 1.0 || effect >= EFFECT_COUNT || effect == 31.0 {
        return false;
    }
    look == Look::Edit || (5.0..=8.0).contains(&effect) || effect == 30.0
}
