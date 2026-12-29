// SPDX-License-Identifier: MIT
//! Bake room light: glow on the corners of a room's faces, which the game adds to its light (H_SunLight.glsl has the light, Sc.v.glsl the
//! glow: render/lighting.rs `lit_channel`). It never touches paint or a sheet's pixels. Two sources:
//!
//! - **the room's light faces,** which the game draws bright and which light nothing. Drydock's own sum, after radiosity's form factor with
//!   the area in it, so that a near light stays finite: for a corner with normal n, a face of area A and strength s, r feet off, with normal
//!   m, in direction d, `s·A·w·c / (π·r² + A)`, `w = 0.15 + 0.85·max(0, n·d)`, `c = max(0, -m·d)`. A blocked ray keeps a quarter, which stands
//!   in for light off the walls, and faces that look down get a little of what comes off the floor.
//! - **the fill,** for a room whose down isn't the ship's. The game's room light is `ambient · (n·up + 1)/2` with the ship's own up
//!   (OpenShoresMain@063e763 src/lib/graphics/resources/shaders/H_SunLight.glsl:371; src/lib/atom/entities/vehicles/dasc.cpp:13508-13509).
//!   What that would be with the room's up is known exactly, so the difference is added, with no rays.
//!
//! What a bake changed is in the companion (companion/baked_light.rs): baking again takes the last one off first, and so does Clear.

use super::display_tags::split_room_and_mod_tags;
use super::extent::refuse;
use super::given::RoomRef;
use super::kept::Print;
use super::make::{remake, Remake};
use super::work::{room_key, Work};
use crate::api::plain::{self, must_be};
use crate::build::rooms::{group_units, num_setting};
use crate::checks::geometry_checks::room_void_gravity_up;
use crate::checks::report::live;
use crate::companion::baked_light::{corners_of, pack, BakedCorner, BakedCorners, GlowBytes};
use crate::companion::surface::{surface_of, write_surface};
use crate::companion::{BakedLight, BakedMesh, Companion, Dimmed, InteriorLight, LightArea, RoomRecord, SurfaceEntry, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::part_types::{LIFT, MESH, ROOM, ROOM_VOID};
use crate::format::parts::{Part, PartId, StateId, StateMesh};
use crate::geometry::ray_index::{build_ray_index, first_hits, RayIndex};
use crate::geometry::rays::face_normal;
use crate::geometry::voids::is_inside_stored_faces;
use crate::js::jsmath::pow;
use crate::js::map::JsMap;
use crate::mesh::{Columns, Mesh};
use crate::model::args::FromValue;
use crate::model::body_common::describe_part;
use crate::model::change::ChangeEvent;
use crate::model::commands::{glow_bytes_of, glow_of, set_part_settings, with_glow, with_glow_bytes, write_mesh_faces, MeshFaces};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::settings::SettingValue;
use crate::model::state_parts::G_ARTIFICIAL;
use crate::model::transform::reversed;
use crate::planned::Makers;
use crate::render::preview_bridge::lit_by;
use crate::render::face_colours::{face_colors, FaceColorOptions};
use crate::render::lighting::{interior_ambient, interior_light};
use crate::render::scene::room_light_of;
use crate::texture::looks::all_faces;
use crate::texture::uv::{given_selection, resolve_selection, UvSelection};
use crate::vec3::{add_scaled, box_of, cross, distance, dot, length, sub, unit_recip_or_zero, Bounds, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

/// A face this self-lit is a light.
pub const LIGHT_FROM: f64 = 0.5;
/// Nothing comes from farther off, and nothing fainter counts.
const REACH_FT: f64 = 20.0;
const LEAST: f64 = 0.004;
/// What is left of a light behind something.
const BEHIND: f64 = 0.25;
/// What comes off the floor onto faces that look straight down.
const BOUNCE: f64 = 0.22;
/// A ray starts this far off its face and along its way, or it would meet the face itself or the wall that stands on its corner; and it ends
/// this far before the light.
const OFF_FT: f64 = 0.06;
const SHORT_OF_FT: f64 = 0.08;
/// A face less opaque than this blocks no light.
const SOLID_FROM: f32 = 0.99;
/// How many places one slice works out.
const SLICE: usize = 2000;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("bakeRoomLight", |a, _| Ok(Arc::new(BakeRoomLight { on: a.typed(0, "bakeRoomLight: on")?, opts: a.typed_or_default(1, "bakeRoomLight: opts")? })));
    makers.own("clearBakedLight", |a, _| Ok(Arc::new(ClearBakedLight { on: a.typed(0, "clearBakedLight: on")? })));
}

/// What to bake or clear: whole rooms, or faces.
#[derive(Clone)]
pub enum BakeOn {
    Rooms(Vec<RoomRef>),
    Faces(Vec<UvSelection>),
}

impl FromValue for BakeOn {
    fn from_value(v: &Value, place: &str) -> Result<BakeOn, SohError> {
        match v {
            Value::List(l) if matches!(l.first(), Some(Value::Obj(_))) => Ok(BakeOn::Faces(given_selection(Some(v.clone())))),
            Value::List(l) if !l.is_empty() => l.iter().enumerate().map(|(i, x)| RoomRef::from_value(x, &format!("{place}[{i}]"))).collect::<Result<_, _>>().map(BakeOn::Rooms),
            _ => Err(must_be(place, "a list of rooms, each by its key or one of its parts, or of faces, each { part, faces? }")),
        }
    }
}

/// How to bake; what is left out is as `Default` says it at the field.
#[derive(Clone, Default)]
pub struct BakeOptions {
    /// The faces that give light. Left out: those of the rooms whose self-illumination is `LIGHT_FROM` or more.
    pub lights: Option<Vec<UvSelection>>,
    /// 1 when left out.
    pub strength: Option<f64>,
    /// On when left out.
    pub bounce: Option<bool>,
    /// Also set the rooms to Dim. Off when left out.
    pub dim: Option<bool>,
    /// The fill for a room whose down isn't the ship's. On when left out.
    pub turned: Option<bool>,
}

impl FromValue for BakeOptions {
    fn from_value(v: &Value, place: &str) -> Result<BakeOptions, SohError> {
        let m = plain::object(v, place)?;
        super::given::only_fields(m, &["lights", "strength", "bounce", "dim", "turned"], place)?;
        let there = |k: &str| m.get(k).filter(|v| !matches!(v, Value::Undef | Value::Null));
        let flag = |k: &str| crate::model::args::read_field::<bool>(m, k, place);
        let strength = crate::model::args::read_field::<f64>(m, "strength", place)?;
        if strength.is_some_and(|s| !(0.0..=10.0).contains(&s)) {
            return Err(must_be(&format!("{place}.strength"), "a number from 0 to 10"));
        }
        Ok(BakeOptions { lights: there("lights").map(|v| given_selection(Some(v.clone()))), strength, bounce: flag("bounce")?, dim: flag("dim")?, turned: flag("turned")? })
    }
}

/// Bakes the light of some rooms, or onto some faces, into their corners, in place of the last bake there.
#[derive(Clone)]
pub struct BakeRoomLight {
    pub on: BakeOn,
    pub opts: BakeOptions,
}

/// Takes baked light off again. What the glow brush did since stays.
#[derive(Clone)]
pub struct ClearBakedLight {
    pub on: BakeOn,
}

/// The faces of one part.
#[derive(Clone, PartialEq, Debug)]
pub struct FacesOf {
    pub part: PartId,
    pub faces: Vec<u32>,
}

// ------------------------------------------------------------------ which faces are a room's

/// A room as the game lights it: the groups whose light is its light, and the parts drawn by them.
pub(super) struct LitRoom {
    pub name: String,
    pub key: Option<Text>,
    pub groups: Vec<Text>,
    /// Its Room parts and the plain Mesh parts of their groups.
    pub parts: Vec<PartId>,
}

fn group_of(p: &Part) -> Text {
    let raw = group_units(p);
    if !raw.contains(&u16::from(b'#')) {
        return Text::from_units(raw);
    }
    let s = String::from_utf16_lossy(raw);
    Text::from(split_room_and_mod_tags(&s).0)
}

/// The Room and Mesh parts that take a room's light, by the room's group: the game's own sorting (preview/light.rs `lit_by`).
fn drawn_in_rooms(d: &Arc<Design>) -> Result<BTreeMap<PartId, Text>, SohError> {
    let of_room = |id: &PartId| d.parts.held(*id).is_some_and(|p| matches!(p.ty, ROOM | MESH));
    Ok(lit_by(d)?.into_iter().filter(|(id, g)| of_room(id) && *g != *"").collect())
}

pub(super) fn lit_room(d: &Arc<Design>, c: &Arc<Companion>, room: &RoomRef) -> Result<LitRoom, SohError> {
    lit_room_in(d, c, room, &drawn_in_rooms(d)?)
}

fn lit_room_in(d: &Arc<Design>, c: &Arc<Companion>, room: &RoomRef, drawn: &BTreeMap<PartId, Text>) -> Result<LitRoom, SohError> {
    let (name, key, groups) = match (room_key(c, room), room) {
        (Ok(key), _) => {
            let r = c.rooms.as_ref().and_then(|e| e.rooms.get(&key));
            let groups = r.iter().flat_map(|r| r.light.iter().map(|l| l.group.clone())).collect();
            (r.map_or_else(|| key.to_string(), |r| r.name.to_string()), Some(key), groups)
        }
        // A room of a ship with no record is the parts of one name.
        (Err(e), RoomRef::Part(id)) => match d.parts.held(*id).filter(|p| matches!(p.ty, ROOM | MESH | ROOM_VOID) && !group_of(p).to_units().is_empty()) {
            Some(p) => {
                let g = group_of(p);
                (g.to_string(), None, vec![g])
            }
            None => return Err(e),
        },
        (Err(e), _) => return Err(e),
    };
    let parts = drawn.iter().filter(|(_, g)| groups.contains(g)).map(|(id, _)| *id).collect();
    Ok(LitRoom { name, key, groups, parts })
}

/// The light a group has when the ship is made: its first Room part's, Bright with none, and Dark where no room void or lift has the name
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:6279-6296; src/lib/atom/entities/vehicles/dasc.cpp:14103-14112).
pub(super) fn stored_light(d: &Design, group: &Text) -> InteriorLight {
    let of = |p: &&Arc<Part>| *group_of(p).to_units() == *group.to_units();
    if !live(d).any(|p| matches!(p.ty, ROOM_VOID | LIFT) && of(&p)) {
        return InteriorLight::Dark;
    }
    match live(d).find(|p| p.ty == ROOM && of(p)).map(|p| room_light_of(p).light) {
        None => InteriorLight::Bright,
        Some(x) if x == interior_light::BRIGHT => InteriorLight::Bright,
        Some(x) if x == interior_light::DIM => InteriorLight::Dim,
        Some(_) => InteriorLight::Dark,
    }
}

pub(super) fn ambient_of(l: InteriorLight) -> Vec3 {
    let light = match l {
        InteriorLight::Dark => interior_light::DARK,
        InteriorLight::Bright => interior_light::BRIGHT,
        InteriorLight::Dim => interior_light::DIM,
    };
    // Without what a sunlit room gets from outside, which a design doesn't say.
    interior_ambient(light, false, &[0.0; 3])
}

/// One mesh to bake onto, and which of its faces; None for all.
struct Target {
    part: PartId,
    state: Option<StateId>,
    mesh: Arc<Mesh>,
    faces: Option<BTreeSet<u32>>,
    group: Option<Text>,
}

/// What a bake is about.
struct Scope {
    targets: Vec<Target>,
    /// The groups of the rooms, and the Room and Mesh parts in them: what gives light and what stands in its way.
    groups: Vec<Text>,
    round: Vec<PartId>,
    rooms: Vec<LitRoom>,
}

const BAKE: &str = "can't bake room light";

fn own_mesh(d: &Design, id: PartId) -> Option<&Arc<Mesh>> {
    d.parts.held(id).and_then(|p| p.meshes().next())
}

fn scope_of(d: &Arc<Design>, c: &Arc<Companion>, on: &BakeOn) -> Result<Scope, SohError> {
    let drawn = drawn_in_rooms(d)?;
    let (mut targets, mut rooms) = (vec![], vec![]);
    let groups: Vec<Text> = match on {
        BakeOn::Rooms(l) => {
            for r in l {
                rooms.push(lit_room_in(d, c, r, &drawn)?);
            }
            let parts: BTreeSet<PartId> = rooms.iter().flat_map(|r| r.parts.iter().copied()).collect();
            targets.extend(parts.into_iter().filter_map(|id| Some(Target { part: id, state: None, mesh: own_mesh(d, id)?.clone(), faces: None, group: drawn.get(&id).cloned() })));
            rooms.iter().flat_map(|r| r.groups.iter().cloned()).collect()
        }
        BakeOn::Faces(sel) => {
            for m in resolve_selection(d, &all_faces(sel), BAKE)? {
                targets.push(Target { part: m.part, state: m.state, mesh: m.faces.clone(), faces: Some(m.picked.iter().copied().collect()), group: drawn.get(&m.part).cloned() });
            }
            targets.iter().filter_map(|t| t.group.clone()).collect()
        }
    };
    let mut groups = groups;
    groups.sort_by_key(Text::to_units);
    groups.dedup();
    let round = drawn.iter().filter(|(_, g)| groups.contains(g)).map(|(id, _)| *id).collect();
    Ok(Scope { targets, groups, round, rooms })
}

fn emits(m: &Mesh, f: u32) -> f64 {
    decode_face_attr(m.attr(f)).ok().and_then(|a| a.self_illumination).map_or(0.0, |s| f64::from(s).clamp(0.0, 1.0))
}

/// The faces a bake takes for lights when none are named, by part.
pub fn light_faces(d: &Arc<Design>, c: &Arc<Companion>, on: &BakeOn) -> Result<Vec<FacesOf>, SohError> {
    Ok(lights_round(d, &scope_of(d, c, on)?.round))
}

fn lights_round(d: &Design, round: &[PartId]) -> Vec<FacesOf> {
    let of = |id: &PartId| {
        let m = own_mesh(d, *id)?;
        let faces: Vec<u32> = (0..m.faces()).filter(|f| emits(m, *f) >= LIGHT_FROM).collect();
        (!faces.is_empty()).then_some(FacesOf { part: *id, faces })
    };
    round.iter().filter_map(of).collect()
}

/// Whether a room has faces its light falls on: more than the triangle that only carries it.
pub(super) fn lit_faces_of(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<bool, SohError> {
    let room = lit_room(d, c, &RoomRef::Key(key.clone()))?;
    Ok(room.parts.iter().filter_map(|id| own_mesh(d, *id)).map(|m| m.faces()).sum::<u32>() > room.groups.len() as u32)
}

fn baked(c: &Companion) -> Option<&Arc<BakedLight>> {
    c.surface.as_ref()?.baked_light.as_ref()
}

/// Whether some part still has the light a bake gave it: a wall made again when its room changed shape has lost it.
fn still_lit(d: &Design, id: PartId, meshes: &[BakedMesh]) -> bool {
    let of = |b: &BakedMesh| d.parts.held(id).and_then(|p| mesh_in(p, b.state)).is_some_and(|m| (0..m.corners_len() as u32).any(|c| glow_bytes_of(m.trailer(c)).is_some()));
    meshes.iter().any(of)
}

pub(super) fn is_baked(d: &Design, c: &Companion, parts: &[PartId]) -> bool {
    baked(c).is_some_and(|b| parts.iter().any(|id| b.parts.get(id).is_some_and(|m| still_lit(d, *id, m))))
}

/// Those of some rooms that something else than a ceiling's own glow lights for the eye: a face in it that shines, looks down and isn't
/// one of `but`, or light that was baked.
pub(super) fn lit_from_above(d: &Arc<Design>, c: &Arc<Companion>, rooms: &[Text], but: &HashMap<PartId, HashSet<u32>>) -> Result<Vec<Text>, SohError> {
    if rooms.is_empty() {
        return Ok(vec![]);
    }
    let drawn = drawn_in_rooms(d)?;
    let mut out = vec![];
    for k in rooms {
        let room = lit_room_in(d, c, &RoomRef::Key(k.clone()), &drawn)?;
        let up = c.rooms.as_ref().and_then(|e| e.rooms.get(k)).map_or([0.0, 0.0, 1.0], |r| [r.frame[2], r.frame[6], r.frame[10]]);
        let shines = |l: &FacesOf| {
            let Some(m) = own_mesh(d, l.part) else { return false };
            l.faces.iter().any(|f| !but.get(&l.part).is_some_and(|x| x.contains(f)) && dot(&face_normal((&**m, *f)), &up) < -0.5)
        };
        if lights_round(d, &room.parts).iter().any(shines) || is_baked(d, c, &room.parts) {
            out.push(k.clone());
        }
    }
    Ok(out)
}

/// Whether a room was baked with the fill for its own down.
pub(super) fn has_turned_fill(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<bool, SohError> {
    let Some(b) = baked(c) else { return Ok(false) };
    let room = lit_room(d, c, &RoomRef::Key(key.clone()))?;
    Ok(room.parts.iter().any(|id| b.parts.get(id).is_some_and(|m| m.iter().any(|x| x.turned) && still_lit(d, *id, m))))
}

// ------------------------------------------------------------------ the light

struct Light {
    at: Vec3,
    normal: Vec3,
    area: f64,
    /// Its strength in each channel.
    power: Vec3,
}

fn lights_in(d: &Arc<Design>, faces: &[FacesOf], strength: f64) -> Result<Vec<Light>, SohError> {
    let mut out = vec![];
    for l in faces {
        let Some(m) = own_mesh(d, l.part) else { continue };
        let shown = face_colors(d, l.part, &FaceColorOptions::default())?.filter(|x| x.len() == m.faces() as usize);
        let pos = m.shape.pos.view();
        for f in &l.faces {
            let (mut area, mut at) = (0.0, [0.0; 3]);
            for [a, b, c] in pos.tris_of(m.tris(*f)) {
                let x = length(&cross(&sub(b, a), &sub(c, a))) / 2.0;
                area += x;
                [a, b, c].iter().for_each(|p| at = add_scaled(&at, p, x / 3.0));
            }
            if !(area > 1e-9 && area.is_finite()) {
                continue;
            }
            let color = shown.as_ref().and_then(|s| s[*f as usize].as_ref()).map_or([1.0; 3], |c| c.color.map(|x| x / 255.0));
            // A face named as a light gives what a full one does when it isn't lit itself.
            let s = Some(emits(m, *f)).filter(|s| *s > 0.0).unwrap_or(1.0) * strength;
            out.push(Light { at: at.map(|x| x / area), normal: face_normal((&**m, *f)), area, power: color.map(|c| c * s) });
        }
    }
    Ok(out)
}

/// A corner to light: where it is and how it is turned. Corners that agree in both are one.
#[derive(Clone, Copy)]
struct Spot {
    at: Vec3,
    n: Vec3,
}

struct Shine {
    spots: Vec<Spot>,
    lights: Vec<Light>,
    round: RayIndex,
    print: u64,
}

/// What a light gives a spot with nothing in the way, before its color; 0 where it doesn't count.
fn reaches(l: &Light, s: &Spot) -> f64 {
    let to = sub(&l.at, &s.at);
    let r2 = dot(&to, &to);
    if r2 > REACH_FT * REACH_FT {
        return 0.0;
    }
    let r = r2.sqrt();
    let way = if r > 1e-6 { to.map(|x| x / r) } else { l.normal.map(|x| -x) };
    let w = 0.15 + 0.85 * dot(&s.n, &way).max(0.0);
    let c = (-dot(&l.normal, &way)).max(0.0);
    l.area * w * c / (std::f64::consts::PI * r2 + l.area)
}

/// The light on some spots, from the lights alone.
fn light_on(w: &Shine, spots: &[Spot]) -> Vec<Vec3> {
    let mut out = vec![[0.0; 3]; spots.len()];
    let (mut from, mut to, mut of) = (vec![], vec![], vec![]);
    for (i, s) in spots.iter().enumerate() {
        for l in &w.lights {
            let k = reaches(l, s);
            let power = l.power.map(|p| p * k);
            if power.iter().fold(0.0, |a: f64, b| a.max(*b)) < LEAST {
                continue;
            }
            let way = sub(&l.at, &s.at);
            let r = length(&way);
            if r > 2.0 * (OFF_FT + SHORT_OF_FT) {
                let way = way.map(|x| x / r);
                from.extend(add_scaled(&add_scaled(&s.at, &s.n, OFF_FT), &way, OFF_FT));
                to.extend(add_scaled(&l.at, &way, -SHORT_OF_FT));
                of.push((i, power));
            } else {
                out[i] = add_scaled(&out[i], &power, 1.0);
            }
        }
    }
    let (mut hit, mut at) = (vec![], vec![]);
    first_hits(&w.round, &from, &to, &mut hit, &mut at);
    for ((i, power), h) in of.iter().zip(&hit) {
        out[*i] = add_scaled(&out[*i], power, if *h >= 0 { BEHIND } else { 1.0 });
    }
    out
}

/// What is worked out so far of the last few bakes asked for, by what each is made from.
type Begun = Vec<(u64, Vec<Vec3>)>;
static BEGUN: Mutex<Begun> = Mutex::new(vec![]);

/// The light on every spot of `w`, or on one slice more when `one`: what was worked out before is not worked out again.
fn worked_out(w: &Shine, one: bool) -> Vec<Vec3> {
    let held = || BEGUN.lock().unwrap_or_else(PoisonError::into_inner);
    let mut done = held().iter().find(|x| x.0 == w.print).map_or_else(Vec::new, |x| x.1.clone());
    while done.len() < w.spots.len() {
        let end = w.spots.len().min(done.len() + SLICE);
        done.extend(light_on(w, &w.spots[done.len()..end]));
        if one {
            break;
        }
    }
    let mut all = held();
    all.retain(|x| x.0 != w.print);
    if all.len() >= 2 {
        all.remove(0);
    }
    all.push((w.print, done.clone()));
    done
}

/// The way up in some rooms, patch by patch.
struct Ups {
    patches: Vec<(Arc<Mesh>, Bounds, Vec3)>,
}

impl Ups {
    /// None when every floor's up is the ship's: then the game's light is right.
    fn of(d: &Arc<Design>, groups: &[Text]) -> Result<Option<Ups>, SohError> {
        let mut patches = vec![];
        let units: Vec<Vec<u16>> = groups.iter().map(Text::to_units).collect();
        for p in live(d).filter(|p| p.ty == ROOM_VOID && units.iter().any(|g| **g == *group_of(p).to_units())) {
            if num_setting(p, "gravity") != Some(f64::from(G_ARTIFICIAL)) {
                continue;
            }
            let Some(m) = p.meshes().next() else { continue };
            let Some(b) = box_of(m.shape.pos.view().iter()) else { continue };
            patches.push((m.clone(), b, unit_recip_or_zero(&room_void_gravity_up(d, p.id)?)));
        }
        let turned = patches.iter().any(|p| p.2[2] < 1.0 - 1e-9);
        Ok(turned.then_some(Ups { patches }))
    }

    /// The up of the patch before a corner: looked for from its face into the room, since a walked space stands off the walls and ends
    /// under the ceiling; else that of the nearest patch.
    fn at(&self, p: &Vec3, n: &Vec3) -> Vec3 {
        for off in [0.3, 1.0, 2.0, 4.0, 7.0] {
            let q = add_scaled(p, n, off);
            let holds = |x: &&(Arc<Mesh>, Bounds, Vec3)| (0..3).all(|k| q[k] >= x.1.min[k] && q[k] <= x.1.max[k]) && is_inside_stored_faces(&x.0, &q);
            if let Some(x) = self.patches.iter().find(holds) {
                return x.2;
            }
        }
        let far = |b: &Bounds| {
            let out: Vec3 = std::array::from_fn(|k| (b.min[k] - p[k]).max(p[k] - b.max[k]).max(0.0));
            (length(&out), distance(p, &crate::vec3::mid(&b.min, &b.max)))
        };
        let near = self.patches.iter().map(|x| (far(&x.1), x.2)).min_by(|a, b| a.0.0.total_cmp(&b.0.0).then(a.0.1.total_cmp(&b.0.1)));
        near.map_or([0.0, 0.0, 1.0], |x| x.1)
    }
}

/// The spots of the targets, each with the number of its place in the list, and what lights them.
struct Plan {
    work: Shine,
    /// By target: each corner to light, its spot, its face, its up when that isn't the ship's.
    corners: Vec<Vec<(u32, u32, u32, Option<Vec3>)>>,
}

fn plan_of(d: &Arc<Design>, scope: &Scope, o: &BakeOptions) -> Result<Plan, SohError> {
    let faces = match &o.lights {
        None => lights_round(d, &scope.round),
        Some(sel) => resolve_selection(d, &all_faces(sel), &format!("{BAKE}: lights"))?.into_iter().map(|m| {
            let mut faces = m.picked.clone();
            faces.sort_unstable();
            FacesOf { part: m.part, faces }
        }).collect(),
    };
    let lights = lights_in(d, &faces, o.strength.unwrap_or(1.0))?;
    let is_light: HashSet<(PartId, u32)> = faces.iter().flat_map(|l| l.faces.iter().map(|f| (l.part, *f))).collect();
    let ups = if o.turned == Some(false) { None } else { Ups::of(d, &scope.groups)? };
    let mut spots: Vec<Spot> = vec![];
    let mut known: HashMap<[u64; 6], u32> = HashMap::new();
    let mut corners = vec![];
    for t in &scope.targets {
        let m = &t.mesh;
        let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
        let mut mine = vec![];
        for f in (0..m.faces()).filter(|f| t.faces.as_ref().is_none_or(|s| s.contains(f)) && !is_light.contains(&(t.part, *f)) && emits(m, *f) < LIGHT_FROM) {
            let own = face_normal((&**m, f));
            let c = m.corners(f);
            let count = f64::from(c.end - c.start).max(1.0);
            let mid = pos.iter_of(c.clone()).fold([0.0; 3], |a, p| add_scaled(&a, p, 1.0 / count));
            for i in c {
                let p = *pos.at(i);
                if !p.iter().all(|x| x.is_finite()) {
                    continue;
                }
                // The game lights by the normals a ship stores.
                let n = *nrm.at(i);
                let l = length(&n);
                let n = if l > 1e-6 && l.is_finite() { n.map(|x| x / l) } else { own };
                let under = std::array::from_fn(|k| (if k < 3 { p[k] } else { n[k - 3] } + 0.0).to_bits());
                let spot = *known.entry(under).or_insert_with(|| {
                    spots.push(Spot { at: p, n });
                    spots.len() as u32 - 1
                });
                let up = ups.as_ref().filter(|_| t.group.is_some()).map(|u| u.at(&add_scaled(&p, &sub(&mid, &p), 0.05), &own));
                mine.push((i, spot, f, up));
            }
        }
        corners.push(mine);
    }
    let mut tris = vec![];
    for m in scope.round.iter().filter_map(|id| own_mesh(d, *id)) {
        let pos = m.shape.pos.view();
        let solid = |f: &u32| decode_face_attr(m.attr(*f)).ok().and_then(|a| a.opacity).is_none_or(|o| o >= SOLID_FROM);
        tris.extend((0..m.faces()).filter(solid).flat_map(|f| pos.tris_of(m.tris(f))).flat_map(|t| t.into_iter().flatten().copied()));
    }
    let mut print = Print::new();
    tris.iter().for_each(|x| print.put(*x));
    spots.iter().for_each(|s| s.at.iter().chain(&s.n).for_each(|x| print.put(*x)));
    lights.iter().for_each(|l| l.at.iter().chain(&l.normal).chain(&l.power).chain([&l.area]).for_each(|x| print.put(*x)));
    let owner = vec![0; tris.len() / 9];
    Ok(Plan { work: Shine { round: build_ray_index(&tris, &owner), spots, lights, print: print.0 }, corners })
}

/// Works out one slice of a bake, and gives how many of its places are done, of how many. A host that must stay responsive asks until they
/// all are, and the edit then finds them; one that stops asking has stopped the bake.
pub fn bake_slice(d: &Arc<Design>, c: &Arc<Companion>, on: &BakeOn, o: &BakeOptions) -> Result<(f64, f64), SohError> {
    let p = plan_of(d, &scope_of(d, c, on)?, o)?;
    if p.work.lights.is_empty() {
        return Ok((1.0, 1.0));
    }
    Ok((worked_out(&p.work, true).len() as f64, p.work.spots.len() as f64))
}

// ------------------------------------------------------------------ taking it off

fn mesh_in(p: &Arc<Part>, state: Option<StateId>) -> Option<&Arc<Mesh>> {
    match (&p.body, state) {
        (crate::format::parts::PartBody::State(s), Some(state)) => s.meshes.iter().find(|m| m.state == state).map(|m| &m.mesh),
        (crate::format::parts::PartBody::State(_), None) | (_, Some(_)) => None,
        _ => p.meshes().next(),
    }
}

/// A number for each face that a move, a turn and a scale leave as it is, and another shape or a mirrored one doesn't: the share its first
/// side has of its first triangle's.
fn shape_of(m: &Mesh) -> Vec<u8> {
    let pos = m.shape.pos.view();
    let share = |f: u32| {
        let c = m.corners(f);
        let count = (c.end - c.start) as u8;
        let of = pos.tris_of(m.tris(f)).next().map_or(0.0, |[a, b, c]| {
            let (x, y, z) = (distance(a, b), distance(b, c), distance(c, a));
            x / (x + y + z).max(1e-12)
        });
        // Half at most, so this leaves room for the corners in the same byte's change.
        ((of * 200.0).round() as u8).wrapping_add(count.wrapping_mul(16))
    };
    (0..m.faces()).map(share).collect()
}

fn same_shape(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.abs_diff(*y) <= 1 || x.abs_diff(*y) == 255)
}

fn channels(b: &GlowBytes) -> [u16; 3] {
    [0, 1, 2].map(|k| u16::from_be_bytes([b[3 + 2 * k], b[4 + 2 * k]]))
}

/// A corner's trailer without a bake's light: its old glow where it is as the bake left it, else what is there now less what was added.
fn without_light(trailer: &[u8], b: &BakedCorner) -> Vec<u8> {
    let now = glow_bytes_of(trailer);
    if now.as_ref().map(channels) == Some(b.after) {
        return with_glow_bytes(trailer, b.before.as_ref());
    }
    let (now, was) = (glow_of(trailer), b.before.as_ref().map_or([0; 3], channels));
    let rgb = [0, 1, 2].map(|k| (now[k] - (f64::from(b.after[k]) - f64::from(was[k])).max(0.0) / 65535.0).clamp(0.0, 1.0));
    with_glow(trailer, &rgb).unwrap_or_else(|| trailer.to_vec())
}

struct Cleared {
    design: Arc<Design>,
    left: BakedLight,
    /// Parts of another shape now that still have light which may be the bake's.
    kept: Vec<PartId>,
    changed: bool,
}

/// A mesh without the light a bake gave it (all of it, or on some faces), the corners of the record that stay, and whether some glow is left
/// that may be the bake's. A mesh whose faces are others now has no corner under its old number, so the light is known by its very color there:
/// 48 bits that nothing else comes to. `whole`: this is the only record of the mesh.
fn taken_off(m: &Arc<Mesh>, rec: &BakedCorners, whole: bool, faces: Option<&BTreeSet<u32>>) -> (Arc<Mesh>, Vec<BakedCorner>, bool) {
    let mut trailers: Vec<(u32, Vec<u8>)> = vec![];
    // Two corners with one color now and two before can't be told apart, and stay.
    let mut before: HashMap<[u16; 3], Option<Option<GlowBytes>>> = HashMap::new();
    for c in &rec.corners {
        before.entry(c.after).and_modify(|b| if *b != Some(c.before) { *b = None }).or_insert(Some(c.before));
    }
    // A corner that a bake left, wherever it is among the others by now.
    let known = |t: &[u8]| glow_bytes_of(t).and_then(|now| *before.get(&channels(&now))?);
    let (mut rest, mut left) = (vec![], false);
    if whole && same_shape(&rec.shape, &shape_of(m)) && rec.corners.last().is_none_or(|c| (c.corner as usize) < m.corners_len()) {
        let picked = |c: u32| faces.is_none_or(|f| f.contains(&face_at(m, c)));
        let (go, stay): (Vec<BakedCorner>, Vec<BakedCorner>) = rec.corners.iter().partition(|c| picked(c.corner));
        trailers.extend(go.iter().map(|c| {
            let t = m.trailer(c.corner);
            let as_left = glow_bytes_of(t).as_ref().map(channels) == Some(c.after);
            // Its room made again may have put its faces in another order.
            let moved = known(t).filter(|_| !as_left);
            (c.corner, moved.map_or_else(|| without_light(t, c), |b| with_glow_bytes(t, b.as_ref())))
        }));
        rest = stay;
    } else {
        for c in (0..m.corners_len() as u32).filter(|c| glow_bytes_of(m.trailer(*c)).is_some()) {
            match known(m.trailer(c)) {
                Some(b) => trailers.push((c, with_glow_bytes(m.trailer(c), b.as_ref()))),
                None => left = true,
            }
        }
    }
    (with_trailers(m, &trailers), rest, left)
}

fn with_trailers(m: &Arc<Mesh>, trailers: &[(u32, Vec<u8>)]) -> Arc<Mesh> {
    let mut new = Columns::of(m);
    new.set_trailers(trailers.iter().map(|(c, t)| (*c, &t[..])));
    new.finish(Some(m))
}

/// The ship without the light baked into some corners, and the record of what stays.
fn cleared(d: &Arc<Design>, was: &BakedLight, of: &dyn Fn(PartId, Option<StateId>) -> Option<Option<BTreeSet<u32>>>) -> Result<Cleared, SohError> {
    let mut out = Cleared { design: d.clone(), left: was.clone(), kept: vec![], changed: false };
    let mut writes = vec![];
    for (id, meshes) in &was.parts {
        let mut stay: Vec<BakedMesh> = vec![];
        // By state: two records of one mesh are those of parts that were joined.
        let mut done: Vec<(Option<StateId>, Arc<Mesh>)> = vec![];
        for b in meshes {
            let Some(faces) = of(*id, b.state) else {
                stay.push(b.clone());
                continue;
            };
            out.changed = true;
            let at = done.iter().position(|x| x.0 == b.state);
            let mesh = at.map(|i| done[i].1.clone()).or_else(|| d.parts.held(*id).and_then(|p| mesh_in(p, b.state)).cloned());
            let (Some(m), Some(rec)) = (mesh, corners_of(&b.corners)) else { continue };
            let whole = meshes.iter().filter(|x| x.state == b.state).count() == 1;
            let (new, rest, left) = taken_off(&m, &rec, whole, faces.as_ref());
            if !rest.is_empty() {
                stay.push(BakedMesh { corners: pack(&BakedCorners { shape: rec.shape, corners: rest }).into(), ..b.clone() });
            }
            if left && !out.kept.contains(id) {
                out.kept.push(*id);
            }
            match at {
                Some(i) => done[i].1 = new,
                None => done.push((b.state, new)),
            }
        }
        writes.extend(done.into_iter().map(|(state, faces)| MeshFaces { part: *id, state, faces }));
        if stay.is_empty() { drop(out.left.parts.remove(id)) } else { drop(out.left.parts.insert(*id, stay)) }
    }
    out.design = write_mesh_faces(d, &writes)?.design;
    Ok(out)
}

/// The face a corner is of.
fn face_at(m: &Mesh, corner: u32) -> u32 {
    let (mut a, mut b) = (0, m.faces());
    while b - a > 1 {
        let mid = a + (b - a) / 2;
        if m.corners(mid).start <= corner { a = mid } else { b = mid }
    }
    a
}

/// What of the record is about these: whole meshes for rooms, faces for faces.
fn picks(scope: &Scope) -> impl Fn(PartId, Option<StateId>) -> Option<Option<BTreeSet<u32>>> + '_ {
    |id, state| scope.targets.iter().find(|t| t.part == id && t.state == state).map(|t| t.faces.clone())
}

fn kept_note(d: &Design, kept: &[PartId]) -> Option<String> {
    let names: Vec<String> = kept.iter().filter_map(|id| d.parts.held(*id)).map(|p| describe_part(p)).collect();
    let (has, its) = if names.len() == 1 { ("has", "its") } else { ("have", "their") };
    (!names.is_empty()).then(|| format!("{} {has} another shape than when the light was baked. Where {its} glow can't be told from your own, it was left.", super::shape::listed(&names)))
}

// ------------------------------------------------------------------ the record

/// The companion with this record of baked light. One that ends with nothing in it but what every ship's list says goes, so that Clear
/// leaves the companion as it was.
fn with_record(d: &Arc<Design>, c: &Arc<Companion>, b: BakedLight) -> Result<Arc<Companion>, SohError> {
    let is_empty = b.parts.is_empty() && b.dimmed.is_empty();
    if is_empty && baked(c).is_none() {
        return Ok(c.clone());
    }
    let had = match &c.surface {
        Some(s) => s.clone(),
        None => surface_of(d, c)?,
    };
    let now = Arc::new(SurfaceEntry { baked_light: (!is_empty).then(|| Arc::new(b)), ..(*had).clone() });
    let bare = Arc::new(Companion { surface: None, ..(**c).clone() });
    if is_empty && now.pixels.is_none() && now.unsaved.is_none() && write_surface(&now, None, None, None) == write_surface(&surface_of(d, &bare)?, None, None, None) {
        return Ok(bare);
    }
    Ok(Arc::new(Companion { surface: Some(now), ..(**c).clone() }))
}

// ------------------------------------------------------------------ copies
//
// A copy of a lit part has the light on it, so it needs the record as well, or the next bake would add to it. Which part a new one is a
// copy or a piece of isn't asked of every edit that makes one: the light says so, by its exact colors.

pub(crate) fn baked_in(c: &Companion) -> Option<&BakedLight> {
    baked(c).map(|b| &**b)
}

/// What the record says of some parts and rooms, for a prop to take along.
pub(crate) fn baked_of(c: &Companion, part: &dyn Fn(PartId) -> bool, rooms: &[Text]) -> Option<Arc<BakedLight>> {
    let b = baked(c)?;
    let parts = b.parts.iter().filter(|(id, _)| part(**id)).map(|(id, m)| (*id, m.clone())).collect();
    let out = BakedLight { parts, dimmed: b.dimmed.iter().filter(|x| x.room.as_ref().is_some_and(|k| rooms.contains(k))).cloned().collect() };
    (!out.parts.is_empty() || !out.dimmed.is_empty()).then(|| Arc::new(out))
}

/// Says of rooms just copied that a bake dimmed them.
pub(super) fn also_dimmed(w: &mut Work, more: Vec<Dimmed>) -> Result<(), SohError> {
    if more.is_empty() {
        return Ok(());
    }
    let mut b = baked(w.companion()).map(|b| (**b).clone()).unwrap_or_default();
    b.dimmed.extend(more);
    let c = with_record(w.design(), w.companion(), b)?;
    w.change_companion(|x| x.surface = c.surface.clone());
    Ok(())
}

/// A color that says nothing of where it is from: a full glow is as often somebody's own.
fn is_plain(c: &[u16; 3]) -> bool {
    c.iter().all(|x| *x == 0 || *x == u16::MAX)
}

/// One mesh of a record, read, with the colors its bake left.
struct Known<'a> {
    of: &'a BakedMesh,
    rec: BakedCorners,
    colors: HashSet<[u16; 3]>,
}

fn known(b: &BakedMesh) -> Option<Known<'_>> {
    let rec = corners_of(&b.corners)?;
    let colors = rec.corners.iter().map(|c| c.after).filter(|c| !is_plain(c)).collect();
    Some(Known { of: b, rec, colors })
}

/// The record `k` as it is true of mesh `m`, a copy: its corners' numbers, or the other ones of a mirrored copy, or for a mesh with other
/// faces none, and then Clear goes by the colors. A quad part's one face is turned another way in a mirror, so it goes by them too.
fn on_copy(k: &Known, m: &Mesh, quad: bool) -> (usize, BakedMesh) {
    let lit = |c: u32| ((c as usize) < m.corners_len()).then(|| glow_bytes_of(m.trailer(c))).flatten().as_ref().map(channels);
    let fits = |to: &dyn Fn(u32) -> u32| k.rec.corners.iter().filter(|c| lit(to(c.corner)) == Some(c.after)).count();
    let (same, other) = (fits(&|c| c), if quad { 0 } else { fits(&reversed) });
    if same >= other && same > 0 {
        return (same, k.of.clone());
    }
    let mut rec = k.rec.clone();
    if other > 0 {
        rec.corners.iter_mut().for_each(|c| c.corner = reversed(c.corner));
        rec.corners.sort_by_key(|c| c.corner);
        rec.shape = shape_of(m);
    } else {
        rec.shape = vec![];
    }
    (other, BakedMesh { corners: pack(&rec).into(), ..k.of.clone() })
}

/// The companion with the light that is on some parts told of them too, from the records of what they were copied from. `new` have no record
/// yet; `again` may have taken their faces from somewhere else since theirs was written.
pub(crate) fn told_of_copies(d: &Arc<Design>, c: &Arc<Companion>, from: &[&BakedLight], new: &[PartId], again: &[PartId]) -> Result<Arc<Companion>, SohError> {
    if from.iter().all(|b| b.parts.is_empty()) {
        return Ok(c.clone());
    }
    let mut all: Option<Vec<Known>> = None;
    let mut now = baked(c).map(|b| (**b).clone()).unwrap_or_default();
    let mut changed = false;
    let new = new.iter().filter(|id| baked(c).is_none_or(|b| !b.parts.contains_key(id)));
    for (id, first) in new.map(|id| (*id, true)).chain(again.iter().map(|id| (*id, false))) {
        let Some(p) = d.parts.held(id) else { continue };
        let meshes = meshes_of(p);
        let quad = matches!(p.body, crate::format::parts::PartBody::Quad { .. });
        let had = if first { vec![] } else { now.parts.get(&id).cloned().unwrap_or_default() };
        let mut list = vec![];
        for (state, m) in meshes {
            let mine: Vec<BakedMesh> = had.iter().filter(|b| b.state == state).cloned().collect();
            let glows: Vec<[u16; 3]> = (0..m.corners_len() as u32).filter_map(|c| glow_bytes_of(m.trailer(c))).map(|b| channels(&b)).filter(|c| !is_plain(c)).collect();
            if glows.is_empty() {
                // Nothing here to go by: what was known of it stays while it has a glow at all.
                if (0..m.corners_len() as u32).any(|c| glow_bytes_of(m.trailer(c)).is_some()) {
                    list.extend(mine);
                }
                continue;
            }
            let all = all.get_or_insert_with(|| from.iter().flat_map(|b| b.parts.values().flatten()).filter_map(known).collect());
            let score = |k: &Known| glows.iter().filter(|g| k.colors.contains(*g)).count();
            let own = mine.iter().filter_map(known).map(|k| score(&k)).max().unwrap_or(0);
            let most = all.iter().filter(|k| k.of.state == state).map(score).max().unwrap_or(0);
            if most <= own {
                list.extend(mine);
                continue;
            }
            // Of several that know as many of its colors, the one whose corners are its corners.
            let best = all.iter().filter(|k| k.of.state == state && score(k) == most).map(|k| on_copy(k, m, quad)).reduce(|a, b| if b.0 > a.0 { b } else { a });
            list.extend(best.map(|b| b.1));
        }
        if list != had {
            changed = true;
            if list.is_empty() { drop(now.parts.remove(&id)) } else { drop(now.parts.insert(id, list)) }
        }
    }
    if changed { with_record(d, c, now) } else { Ok(c.clone()) }
}

// ------------------------------------------------------------------ a copy and its library
//
// Light baked into a placed copy is no paint of the user's: it is compared, and brought up to the library, without it, and is put over what
// came. All of this goes by the record. A stroke of the glow brush is paint as any other.

/// A part's meshes, each with its state, None for a part that has one alone.
fn meshes_of(p: &Part) -> Vec<(Option<StateId>, &Arc<Mesh>)> {
    match &p.body {
        crate::format::parts::PartBody::State(s) => s.meshes.iter().map(|m| (Some(m.state), &m.mesh)).collect(),
        _ => p.meshes().map(|m| (None, m)).collect(),
    }
}

/// A part with other faces in the place of its own, mesh by mesh as `meshes_of` lists them.
fn with_meshes(p: &Arc<Part>, new: Vec<Arc<Mesh>>) -> Result<Arc<Part>, SohError> {
    if meshes_of(p).iter().zip(&new).all(|(a, b)| Arc::ptr_eq(a.1, b)) {
        return Ok(p.clone());
    }
    Ok(match &p.body {
        crate::format::parts::PartBody::State(s) => {
            let all = s.meshes.iter().zip(new).map(|(m, mesh)| StateMesh { state: m.state, mesh }).collect();
            Arc::new(crate::model::state_parts::with_state_meshes(p, all, &[])?)
        }
        _ => new.first().map_or_else(|| p.clone(), |m| crate::build::prop_overrides::with_faces(p, m)),
    })
}

/// A part without the light its record `b` says was baked into it; the part itself where that is none.
pub(crate) fn unlit(p: &Arc<Part>, b: Option<&Vec<BakedMesh>>) -> Result<Arc<Part>, SohError> {
    let Some(b) = b else { return Ok(p.clone()) };
    let one = |(state, m): (Option<StateId>, &Arc<Mesh>)| {
        let mine: Vec<&BakedMesh> = b.iter().filter(|x| x.state == state).collect();
        mine.iter().filter_map(|x| corners_of(&x.corners)).fold(m.clone(), |m, rec| taken_off(&m, &rec, mine.len() == 1, None).0)
    };
    with_meshes(p, meshes_of(p).into_iter().map(one).collect())
}

/// The ship without the light baked into some parts, for looking at their paint.
pub(crate) fn unlit_parts(d: &Arc<Design>, b: Option<&BakedLight>, of: &dyn Fn(PartId) -> bool) -> Result<Arc<Design>, SohError> {
    let parts: BTreeMap<_, _> = b.iter().flat_map(|b| &b.parts).filter(|(id, _)| of(**id) && d.parts.held(**id).is_some()).map(|(id, m)| (*id, m.clone())).collect();
    if parts.is_empty() {
        return Ok(d.clone());
    }
    Ok(cleared(d, &BakedLight { parts: parts.into_iter().collect(), dimmed: vec![] }, &|_, _| Some(None))?.design)
}

/// A part as it is, and without its baked light.
pub(crate) struct Lit {
    pub part: Arc<Part>,
    pub bare: Arc<Part>,
}

/// The corners a bake lit in one mesh of a part, for its record.
#[derive(Clone)]
pub(crate) struct LitCorners {
    state: Option<StateId>,
    turned: bool,
    corners: Vec<BakedCorner>,
}

/// What becomes of the light of a copy's part that takes its library's faces.
pub(crate) enum LightHere {
    /// It is the library's, and follows it.
    Theirs,
    /// Baked, or cleared, in this copy: the library's part with that light in the place of its own.
    Own(Arc<Part>, Vec<LitCorners>),
    /// Baked in this copy, onto faces the library's part doesn't have.
    Lost,
}

/// Whether two parts have the same faces and corners, mesh by mesh, wherever they are.
fn alike(a: &Part, b: &Part) -> bool {
    let (x, y) = (meshes_of(a), meshes_of(b));
    x.len() == y.len() && x.iter().zip(&y).all(|(a, b)| a.0 == b.0 && a.1.shape.topo.kind == b.1.shape.topo.kind && a.1.shape.topo.start == b.1.shape.topo.start)
}

/// What baked light adds at a corner, in 65535ths.
fn added_at(lit: &Mesh, bare: &Mesh, c: u32) -> [i32; 3] {
    let of = |m: &Mesh| glow_bytes_of(m.trailer(c)).as_ref().map_or([0; 3], channels).map(i32::from);
    let (a, b) = (of(lit), of(bare));
    std::array::from_fn(|k| a[k] - b[k])
}

fn same_light(a: &Lit, b: &Lit) -> bool {
    alike(&a.part, &b.part)
        && meshes_of(&a.part).iter().zip(meshes_of(&a.bare)).zip(meshes_of(&b.part).iter().zip(meshes_of(&b.bare))).all(|((x, x0), (y, y0))| (0..x.1.corners_len() as u32).all(|c| added_at(x.1, x0.1, c) == added_at(y.1, y0.1, c)))
}

/// The light of a copy's part `mine`, which its library had as `was` when it was last read and has as `now`, both as placed here. `b`: the
/// record of `mine`.
pub(crate) fn light_here(mine: &Lit, b: Option<&Vec<BakedMesh>>, was: &Lit, now: &Lit) -> Result<LightHere, SohError> {
    let is_lit = |x: &Lit| !Arc::ptr_eq(&x.part, &x.bare);
    if !(is_lit(mine) || is_lit(was)) || same_light(mine, was) {
        return Ok(LightHere::Theirs);
    }
    if !alike(&mine.part, &now.part) {
        return Ok(if is_lit(mine) && !is_lit(now) { LightHere::Lost } else { LightHere::Theirs });
    }
    let (mut meshes, mut lit) = (vec![], vec![]);
    for (((state, m), (_, bare)), (_, new)) in meshes_of(&mine.part).into_iter().zip(meshes_of(&mine.bare)).zip(meshes_of(&now.bare)) {
        let (mut trailers, mut corners) = (vec![], vec![]);
        for c in 0..m.corners_len() as u32 {
            let add = added_at(m, bare, c);
            if add == [0; 3] {
                continue;
            }
            let t = new.trailer(c);
            let before = glow_bytes_of(t);
            // Over the glow it was baked over, to the byte what it was.
            let next = if before == glow_bytes_of(bare.trailer(c)) {
                with_glow_bytes(t, glow_bytes_of(m.trailer(c)).as_ref())
            } else {
                let own = glow_of(t);
                match with_glow(t, &std::array::from_fn(|k| (own[k] + f64::from(add[k]) / 65535.0).clamp(0.0, 1.0))) {
                    Some(next) => next,
                    None => continue,
                }
            };
            if let Some(after) = glow_bytes_of(&next) {
                corners.push(BakedCorner { corner: c, before, after: channels(&after) });
                trailers.push((c, next));
            }
        }
        meshes.push(if trailers.is_empty() { new.clone() } else { with_trailers(new, &trailers) });
        if !corners.is_empty() {
            lit.push(LitCorners { state, turned: b.into_iter().flatten().any(|x| x.state == state && x.turned), corners });
        }
    }
    Ok(LightHere::Own(with_meshes(&now.bare, meshes)?, lit))
}

/// The companion with these as the records of light of some parts, each as the part is now.
pub(crate) fn with_lit(d: &Arc<Design>, c: &Arc<Companion>, lit: &[(PartId, Vec<LitCorners>)]) -> Result<Arc<Companion>, SohError> {
    if lit.is_empty() {
        return Ok(c.clone());
    }
    let mut now = baked(c).map(|b| (**b).clone()).unwrap_or_default();
    for (id, all) in lit {
        let Some(p) = d.parts.held(*id) else { continue };
        let one = |x: &LitCorners| {
            let m = mesh_in(p, x.state)?;
            Some(BakedMesh { state: x.state, turned: x.turned, corners: pack(&BakedCorners { shape: shape_of(m), corners: x.corners.clone() }).into() })
        };
        let list: Vec<BakedMesh> = all.iter().filter_map(one).collect();
        if list.is_empty() { drop(now.parts.remove(id)) } else { drop(now.parts.insert(*id, list)) }
    }
    with_record(d, c, now)
}

/// Gives rooms a light, those of the record through it and the others on their Room parts.
fn relit(w: &mut Work, to: &[(Option<Text>, Option<PartId>, Text, InteriorLight)]) -> Result<(), SohError> {
    let mut rooms: Vec<Text> = vec![];
    for (room, part, group, light) in to {
        if let Some(id) = part.filter(|id| w.design().parts.held(*id).is_some_and(|p| p.ty == ROOM)) {
            let values: JsMap<String, SettingValue> = [("light".to_owned(), SettingValue::Num(match light {
                InteriorLight::Dark => 0.0,
                InteriorLight::Bright => 1.0,
                InteriorLight::Dim => 2.0,
            }))].into_iter().collect();
            let (design, told) = set_part_settings(w.design(), id, &values)?;
            w.after(design, &told)?;
        }
        let Some((key, r)) = room.as_ref().and_then(|k| Some((k, w.room(k).ok()?))) else { continue };
        let at = r.light.iter().position(|l| l.group == *group).or((r.light.len() == 1).then_some(0));
        if let Some(at) = at.filter(|i| r.light[*i].light != *light) {
            let mut light_now: Vec<LightArea> = r.light.clone();
            light_now[at].light = *light;
            w.set_room(key, RoomRecord { light: light_now, ..(*r).clone() });
            if !rooms.contains(key) {
                rooms.push(key.clone());
            }
        }
    }
    if !rooms.is_empty() {
        remake(w, &Remake { rooms: rooms.clone(), quiet: rooms, ..Remake::default() })?;
    }
    Ok(())
}

/// The lights to set for `dim`: every area of the rooms that isn't Dim and isn't a fix, with the light it has.
fn to_dim(d: &Design, c: &Companion, rooms: &[LitRoom]) -> Vec<Dimmed> {
    let mut out: Vec<Dimmed> = vec![];
    for r in rooms {
        match r.key.as_ref().and_then(|k| Some((k, c.rooms.as_ref()?.rooms.get(k)?))) {
            Some((k, rec)) => {
                let some = rec.light.iter().filter(|l| l.fix.is_none() && l.light != InteriorLight::Dim);
                out.extend(some.map(|l| Dimmed { room: Some(k.clone()), group: l.group.clone(), part: None, light: l.light }));
            }
            None => {
                for p in live(d).filter(|p| p.ty == ROOM && r.groups.contains(&group_of(p))) {
                    let light = match room_light_of(p).light {
                        x if x == interior_light::BRIGHT => InteriorLight::Bright,
                        x if x == interior_light::DIM => continue,
                        _ => InteriorLight::Dark,
                    };
                    out.push(Dimmed { room: None, group: group_of(p), part: Some(p.id), light });
                }
            }
        }
    }
    out.dedup();
    out
}

/// Ends an edit: through the rooms' own work when their light changed, else on the design and the companion alone, so that a ship with no
/// rooms record gets none.
fn made<'a>(design: Arc<Design>, changed: Vec<PartId>, companion: Arc<Companion>, notes: Vec<String>) -> Made<'a> {
    let told = if changed.is_empty() { ChangeEvent::companion(vec![]) } else { ChangeEvent::parts(vec![], vec![], changed) };
    Made::new(design, told.with_notes(notes)).recording(move |_, _| Ok(companion))
}

/// Whether two designs' parts are the same but for these: what an edit's answer names.
fn changed_parts(a: &Design, b: &Design) -> Vec<PartId> {
    b.parts.iter().filter(|p| a.parts.held(p.id).is_none_or(|q| q.rev != p.rev)).map(|p| p.id).collect()
}

// ------------------------------------------------------------------ the edits

impl Op for BakeRoomLight {
    fn label(&self) -> String {
        "Bake room light".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let o = &self.opts;
        let dim = o.dim == Some(true);
        if dim && matches!(self.on, BakeOn::Faces(_)) {
            return refuse("faces have no light of their own to set to Dim: select their rooms");
        }
        let start = scope_of(before.design(), before.companion(), &self.on)?;
        if start.targets.is_empty() {
            return refuse("there is nothing here the room's light falls on: no walls, floor or ceiling, and no objects");
        }
        // The lights are looked at as the ship stands, so a slice worked out before the edit is this edit's.
        let plan = plan_of(before.design(), &start, o)?;
        let turned = plan.corners.iter().flatten().any(|c| c.3.is_some());
        if plan.work.lights.is_empty() && !turned {
            return refuse("there is no light to bake: no face of these rooms has self-illumination of 0.5 or more. Give a lamp or a panel some first, or name the faces that shine");
        }
        // 1. The rooms' light, which the fill goes by.
        let mut w = None;
        let dimmed = if dim { to_dim(before.design(), before.companion(), &start.rooms) } else { vec![] };
        if !dimmed.is_empty() {
            let mut x = Work::begin(before)?;
            relit(&mut x, &dimmed.iter().map(|x| (x.room.clone(), x.part, x.group.clone(), InteriorLight::Dim)).collect::<Vec<_>>())?;
            w = Some(x);
        }
        let (lit, companion) = w.as_ref().map_or((before.design(), before.companion()), |w| (w.design(), w.companion()));
        let ambient: HashMap<Vec<u16>, Vec3> = start.groups.iter().map(|g| (g.to_units(), ambient_of(stored_light(lit, g)))).collect();
        // 2. The last bake goes.
        let was = baked(companion).map(|b| (**b).clone()).unwrap_or_default();
        let gone = cleared(lit, &was, &picks(&start))?;
        // 3. The new one.
        let light = if plan.work.lights.is_empty() { vec![] } else { worked_out(&plan.work, false) };
        let bounce = o.bounce != Some(false) && !plan.work.lights.is_empty();
        let (mut writes, mut left) = (vec![], gone.left);
        for (t, corners) in start.targets.iter().zip(&plan.corners) {
            // The room's own parts are the same after its light changed, but for that.
            let Some(m) = gone.design.parts.held(t.part).and_then(|p| mesh_in(p, t.state)).filter(|m| m.corners_len() == t.mesh.corners_len()).cloned() else { continue };
            let a = t.group.as_ref().and_then(|g| ambient.get(&g.to_units())).copied().unwrap_or([0.0; 3]);
            let (mut new, mut rec) = (vec![], vec![]);
            for (c, spot, f, up) in corners {
                let n = &plan.work.spots[*spot as usize].n;
                let mut sum = light.get(*spot as usize).copied().unwrap_or([0.0; 3]);
                let u = up.unwrap_or([0.0, 0.0, 1.0]);
                if bounce {
                    let k = BOUNCE * pow(((1.0 - dot(n, &u)) / 2.0).max(0.0), 1.5);
                    sum = sum.map(|x| x + k);
                }
                if up.is_some() {
                    // Self-illumination takes the light's place in part, before the glow is added (render/lighting.rs `lit_channel`).
                    let k = ((dot(n, &u) - n[2]) / 2.0).max(0.0) * (1.0 - emits(&m, *f));
                    sum = std::array::from_fn(|i| sum[i] + a[i] * k);
                }
                let trailer = m.trailer(*c);
                let own = glow_of(trailer);
                let Some(next) = with_glow(trailer, &std::array::from_fn(|i| (own[i] + sum[i]).clamp(0.0, 1.0))) else { continue };
                let Some(after) = glow_bytes_of(&next) else { continue };
                rec.push(BakedCorner { corner: *c, before: glow_bytes_of(trailer), after: channels(&after) });
                new.push((*c, next));
            }
            if rec.is_empty() {
                continue;
            }
            let mut cols = Columns::of(&m);
            cols.set_trailers(new.iter().map(|(c, t)| (*c, &t[..])));
            writes.push(MeshFaces { part: t.part, state: t.state, faces: cols.finish(Some(&m)) });
            // Beside what is left of an earlier bake on other faces of it.
            let list = left.parts.entry(t.part).or_default();
            let old = list.iter().position(|b| b.state == t.state).map(|i| list.remove(i));
            if let Some(more) = old.as_ref().and_then(|b| corners_of(&b.corners)) {
                rec.extend(more.corners);
                rec.sort_by_key(|c| c.corner);
                rec.dedup_by_key(|c| c.corner);
            }
            let fill = corners.iter().any(|c| c.3.is_some()) || old.is_some_and(|b| b.turned);
            list.push(BakedMesh { state: t.state, turned: fill, corners: pack(&BakedCorners { shape: shape_of(&m), corners: rec }).into() });
            list.sort_by_key(|b| b.state);
        }
        // A room that was Dim already keeps the light it had before the first bake that dimmed it.
        left.dimmed.extend(dimmed);
        let count = writes.len();
        let design = write_mesh_faces(&gone.design, &writes)?.design;
        let companion = with_record(&design, companion, left)?;

        let mut notes = vec![];
        let shining = plan.work.lights.len();
        let many = |n: usize, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
        notes.push(match (count, shining) {
            (0, _) => "No corner got any light: the lights are too far off or face away.".to_owned(),
            (n, 0) => format!("Light for the room's own up was baked into {}. No face of these rooms shines, so that is all there is.", many(n, "part")),
            (n, l) => format!("Light from {} was baked into {}.", many(l, "face"), many(n, "part")),
        });
        notes.push("Baked light stays on when the crew turn the room dark.".to_owned());
        notes.extend(kept_note(&design, &gone.kept));
        if let BakeOn::Rooms(l) = &self.on {
            notes.extend(super::dim_fixes::dim_room_notes(&design, &companion, l)?.into_iter().filter(|n| !n.starts_with("The light baked")));
        }
        let changed = changed_parts(lit, &design);
        finish(w, before, design, changed, companion, notes)
    }
}

/// `made`, or the end of a work whose rooms changed.
fn finish<'a>(w: Option<Work>, before: &State, design: Arc<Design>, changed: Vec<PartId>, companion: Arc<Companion>, notes: Vec<String>) -> Result<Made<'a>, SohError> {
    let Some(mut w) = w else { return Ok(made(design, changed, companion, notes)) };
    w.after(design, &ChangeEvent::parts(vec![], vec![], changed))?;
    w.change_companion(|c| c.surface = companion.surface.clone());
    w.notes(notes);
    Ok(w.finish(before))
}

impl Op for ClearBakedLight {
    fn label(&self) -> String {
        "Clear baked light".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let scope = scope_of(before.design(), before.companion(), &self.on)?;
        let was = baked(before.companion()).map(|b| (**b).clone()).unwrap_or_default();
        let gone = cleared(before.design(), &was, &picks(&scope))?;
        // The rooms the bake set to Dim have their own light again, where nobody gave them another since.
        let of = |x: &Dimmed| scope.rooms.iter().any(|r| if x.room.is_some() { r.key == x.room } else { r.groups.contains(&x.group) });
        let (back, stay): (Vec<Dimmed>, Vec<Dimmed>) = gone.left.dimmed.iter().cloned().partition(of);
        if !gone.changed && back.is_empty() {
            return Ok(Made::new(before.design().clone(), ChangeEvent::nothing().with_notes(vec!["There is no baked light here.".to_owned()])));
        }
        let left = BakedLight { dimmed: stay, ..gone.left };
        let c = before.companion();
        let still_dim = |x: &Dimmed| match &x.room {
            Some(k) => c.rooms.as_ref().and_then(|e| e.rooms.get(k)).is_some_and(|r| r.light.iter().any(|l| (l.group == x.group || r.light.len() == 1) && l.light == InteriorLight::Dim)),
            None => x.part.and_then(|id| before.design().parts.held(id)).is_some_and(|p| p.ty == ROOM && room_light_of(p).light == interior_light::DIM),
        };
        let back: Vec<_> = back.into_iter().filter(still_dim).map(|x| (x.room, x.part, x.group, x.light)).collect();
        let notes: Vec<String> = kept_note(before.design(), &gone.kept).into_iter().collect();
        if back.is_empty() {
            let companion = with_record(&gone.design, c, left)?;
            let changed = changed_parts(before.design(), &gone.design);
            return Ok(made(gone.design, changed, companion, notes));
        }
        let mut w = Work::begin(before)?;
        let changed = changed_parts(before.design(), &gone.design);
        w.after(gone.design, &ChangeEvent::parts(vec![], vec![], changed))?;
        relit(&mut w, &back)?;
        let companion = with_record(w.design(), w.companion(), left)?;
        w.change_companion(|c| c.surface = companion.surface.clone());
        w.notes(notes);
        Ok(w.finish(before))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A panel of 4 sq ft that looks down from 8 ft, and what stands under it.
    fn under_a_panel(round: &[f64]) -> Shine {
        let light = Light { at: [0.0, 0.0, 8.0], normal: [0.0, 0.0, -1.0], area: 4.0, power: [0.5, 0.25, 0.0] };
        let spots = vec![Spot { at: [0.0; 3], n: [0.0, 0.0, 1.0] }, Spot { at: [6.0, 0.0, 0.0], n: [0.0, 0.0, 1.0] }, Spot { at: [30.0, 0.0, 0.0], n: [0.0, 0.0, 1.0] }, Spot { at: [0.0, 0.0, 9.0], n: [0.0, 0.0, -1.0] }];
        Shine { spots, lights: vec![light], round: build_ray_index(round, &vec![0; round.len() / 9]), print: round.len() as u64 + 1 }
    }

    #[test]
    fn a_panel_gives_what_the_sum_says_and_a_quarter_behind_a_wall() {
        let w = under_a_panel(&[]);
        let got = light_on(&w, &w.spots);
        let sum = |r2: f64, cos: f64| 4.0 * (0.15 + 0.85 * cos) * cos / (std::f64::consts::PI * r2 + 4.0);
        // Straight under it; 6 ft aside, 10 ft off at a cosine of 0.8; past 20 ft; and behind the panel.
        for (i, k) in [sum(64.0, 1.0), sum(100.0, 0.8), 0.0, 0.0].into_iter().enumerate() {
            assert!((got[i][0] - 0.5 * k).abs() < 1e-6 && (got[i][1] - 0.25 * k).abs() < 1e-6 && got[i][2] == 0.0, "{i}: {:?}, {k}", got[i]);
        }
        let shade = under_a_panel(&[-1.0, -1.0, 4.0, 1.0, -1.0, 4.0, 0.0, 2.0, 4.0]);
        let shaded = light_on(&shade, &shade.spots);
        assert!((shaded[0][0] - got[0][0] * BEHIND).abs() < 1e-12 && shaded[1] == got[1]);
        // In slices it is the same.
        assert_eq!(worked_out(&w, true), got);
    }

    #[test]
    fn a_corner_loses_the_bakes_light_and_no_more() {
        let before = with_glow(&[0], &[0.1, 0.0, 0.0]).unwrap();
        let baked = with_glow(&before, &[0.4, 0.2, 0.0]).unwrap();
        let c = BakedCorner { corner: 0, before: glow_bytes_of(&before), after: channels(&glow_bytes_of(&baked).unwrap()) };
        assert_eq!(without_light(&baked, &c), before);
        // Brushed since: the stroke's 0.3 of blue stays, and the glow from before.
        let brushed = with_glow(&baked, &[0.4, 0.2, 0.3]).unwrap();
        let left = glow_of(&without_light(&brushed, &c));
        assert!((0..3).all(|k| (left[k] - [0.1, 0.0, 0.3][k]).abs() < 1e-4), "{left:?}");
    }
}
