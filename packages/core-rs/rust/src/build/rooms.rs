// SPDX-License-Identifier: MIT
//! Rooms built as a movie set (build/rooms.ts): a Room part with inner faces only, its visible walls, floor and ceiling
//! seen from inside, and a RoomVoid set in from its walls, the space people walk in, both under the room's group name. A
//! room is a prism: a footprint polygon (convex or not) on a flat floor, its ceiling at any height over each corner, so
//! it can slope under a wedge nose. Units are feet; z is up.
//! 
//! Every face is flat: walls are upright, so each is a flat quad whatever the ceiling does; a floor or ceiling of more
//! than four corners, or a ceiling that isn't flat, is cut into triangles. The void is built from the room's faces, not
//! from the spec, so generateRoomVoid rebuilds exactly the void addRoom made, and the void follows the ceiling as the
//! room's faces hold it.

pub(crate) use crate::geometry::rasterise::mesh_tris as triangles_of;
use crate::build::clearances::clearances_ft::{VOID_CEILING_INSET_FT, VOID_FLOOR_INSET_FT, VOID_INSET_FT, VOID_OVERLAP_FT};
use crate::build::new_part::{new_part, void_faces, NewPartOptions, PartGeometry};
use crate::build::shapes::{cross2, faces_from_polygons, reverse_facing, signed_area, triangulate_profile, MAX_PROFILE_POINTS, MIN_EDGE_FT};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, PATH_WALK, ROOM, ROOM_VOID};
use crate::format::parts::{Part, PartBody, PartId, PartKind, StateId};
use crate::geometry::rasterise::tri_normal;
use crate::geometry::state::flight_state;
use crate::geometry::voids::{is_inside_void, non_planar_faces, open_edges};
use crate::geometry::walls::{mesh_walls, shell_of, void_walls};
use crate::given::TypeOrName;
use crate::interior::make::{self, kept_room, refit_walked, remove_room, reshape_room, RemoveRoomOpts};
use crate::js::jsmath::{hypot2, hypot3};
use crate::js::jsnum::{js_max, js_min, js_round, to_fixed, to_js_string};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::args::{quoted, FromValue};
use crate::model::bodies::path_ends;
use crate::model::change::{merge_changes, ChangeEvent};
use crate::model::commands::{ReplaceGeometryOpts, add_part, delete_part, motions_with_reseats, replace_geometry};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::settings::{setting_of, SettingValue, CHOICES};
use crate::planned::Makers;
use crate::vec3::{add_scaled, dot, sub, Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("addRoom", |a, _| {
        let spec = given_spec(a.value(0)?, ADD_WHAT)?;
        Ok(Arc::new(AddRoom { spec, opts: a.typed_or_default(1, "opts")? }))
    });
    makers.add("generateRoomVoid", |a, _| Ok(Arc::new(GenerateRoomVoid { room_id: a.id(0)? })));
    makers.add("editRoom", |a, _| {
        let room_id = a.id(0)?;
        Ok(Arc::new(EditRoom { room_id, spec: given_spec(a.value(1)?, &format!("can't edit room {room_id}"))? }))
    });
    makers.add("deleteRoom", |a, _| Ok(Arc::new(DeleteRoom { room_id: a.id(0)? })));
}

/// A room's shape: a box, or an outline seen from above with its floor's height and its ceiling.
#[derive(Clone)]
pub enum RoomSpec {
    Box { min: Vec3, max: Vec3 },
    Footprint { footprint: Vec<Vec2>, floor: f64, ceiling: RoomCeiling },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum RoomCeiling {
    Flat(f64),
    /// The height z + slope_x·x + slope_y·y (the TypeScript core has a function here, which the api makes of these three).
    Sloped { z: f64, slope_x: f64, slope_y: f64 },
}

impl RoomCeiling {
    fn at(&self, x: f64, y: f64) -> f64 {
        match *self {
            RoomCeiling::Flat(h) => h,
            RoomCeiling::Sloped { z, slope_x, slope_y } => z + slope_x * x + slope_y * y,
        }
    }
}

#[derive(Clone, Default)]
pub struct RoomOptions {
    /// The room's group name, which its void shares.
    pub name: Option<String>,
    /// The room's light when the ship starts, its Room part's m_InitLight: 'Bright' (the game's default, AuScRoom's
    /// constructor, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:10021-10024), 'Dim' or 'Dark'
    /// (INTERIOR_LIGHT, OpenShoresMain@5972fc2 src/lib/util/audef.h:428-434). The game seeds each room void name's light
    /// from the Room part of that group (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:13663-13672;
    /// AuScParts::RoomLight, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:6067-6083) and lights the room
    /// with a fixed ambient from it, with the ship powered (DaSc::InteriorAmbientLight, OpenShoresMain@5972fc2
    /// src/lib/atom/entities/vehicles/dasc.cpp:6455-6492): Bright 0.7 of the daylight tube color, Dim 0.2 of the cool
    /// white tube, Dark 12/256 (OpenShoresMain@5972fc2 src/lib/graphics/augllight.h:165-169, 195-204; colors
    /// OpenShoresMain@5972fc2 src/lib/graphics/augllight.cpp:61-71). The ambient comes from above, ship +z
    /// (OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/H_SunLight.glsl:369-370; OpenShoresMain@5972fc2
    /// src/lib/atom/entities/vehicles/dasc.cpp:17625): floors get all of it, walls half and ceilings none. The crew's
    /// light switch changes it in play.
    pub light: Option<RoomOptionsLight>,
    /// The same as `light`, any case; the older name, kept.
    pub lighting: Option<String>,
    /// Whether the suns reach the room, m_IsSunlit: true is the game's default (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:10024).
    pub sunlit: Option<bool>,
    /// 'none': no visible walls, floor or ceiling, for a room whose look comes from kit pieces (Mesh parts in its group).
    pub walls: Option<RoomOptionsWalls>,
    /// The void's gravity: 'Natural' (the game's default), 'Artificial' or 'Zero' (GRAVITY).
    pub gravity: Option<String>,
}

named! {
    pub enum RoomOptionsLight {
        Bright = "Bright",
        Dim = "Dim",
        Dark = "Dark",
    }
}

named! {
    pub enum RoomOptionsWalls {
        None = "none",
    }
}

/// One upright wall face of a room: its index in the Room part's faces, a point on its plane and its inward normal.
#[derive(Clone)]
pub struct RoomWall {
    /// The part the wall face is in: the Room part, or one of a Mesh-walled room's walls.
    pub part: PartId,
    pub face: u32,
    pub plane: Vec3,
    pub normal: Vec3,
}

#[derive(Clone)]
pub struct InTurnResult {
    pub design: Arc<Design>,
    pub change: ChangeEvent,
}

#[derive(Clone)]
pub struct RoomShellResult {
    pub walls: Vec<RoomWall>,
}

/// Adds a room as one undoable step: a Room part with inner faces only (its visible sides, the stored normals, point into
/// the room) and its room void, set in by CLEARANCES.voidInsetFt from its walls, voidFloorInsetFt above its floor and
/// voidCeilingInsetFt below its ceiling, all under the room's group name. A box, or any convex room under a flat ceiling,
/// gets one RoomVoid; a concave footprint or a bent ceiling gets one per convex, flat-topped piece (see voidFaceSets),
/// side by side. The room is `{ box: [min, max] }`, or `{ footprint, floor, ceiling }`: a polygon of (x, y) corners in
/// either winding (convex or not, e.g. an L), the floor's height, and the ceiling's height, or a function of (x, y)
/// giving it at each corner, so the ceiling can slope under a wedge nose. Between corners the ceiling is flat pieces: one
/// flat top when the corners' heights lie on a plane (a box, a wedge), the footprint's triangles otherwise. Every face is
/// flat, and every void a closed, flat-faced shell. Throws SohError, adding nothing, for a bad spec or option and for a
/// room too small or too low for its void (naming the shortfall).
#[derive(Clone)]
pub struct AddRoom {
    /// The shape, or why it is none: refused when the edit runs, after its options.
    pub spec: Result<RoomSpec, SohError>,
    pub opts: RoomOptions,
}

impl Op for AddRoom {
    fn label(&self) -> String {
        match self.opts.name.as_deref() {
            Some(n) if !n.is_empty() => format!("Add room {n}"),
            _ => "Add room".to_owned(),
        }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let r = add_room(before.design(), self.spec.as_ref(), &self.opts)?;
        Ok(Made::new(r.design, r.change))
    }
}

/// Replaces the room's void with a fresh one, set in as addRoom sets it, as one undoable step.
#[derive(Clone)]
pub struct GenerateRoomVoid {
    pub room_id: PartId,
}

impl Op for GenerateRoomVoid {
    fn label(&self) -> String {
        format!("Generate the room void of room {}", self.room_id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        if let Some(room) = kept_room(before.companion(), self.room_id) {
            return refit_walked(before, &room);
        }
        let (design, change) = generate_room_void(before.design(), self.room_id)?;
        Ok(Made::new(design, change))
    }
}

/// Reshapes a room with its voids as one undoable step: the Room part keeps its id, group and settings and takes the shell addRoom would make for `spec`.
#[derive(Clone)]
pub struct EditRoom {
    pub room_id: PartId,
    /// Its new shape, or why it is none: a room that isn't there is refused before it.
    pub spec: Result<RoomSpec, SohError>,
}

impl Op for EditRoom {
    fn label(&self) -> String {
        format!("Edit room {}", self.room_id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        if let Some(room) = kept_room(before.companion(), self.room_id) {
            return reshape_room(before, &room, &make::RoomShape::Old(self.spec.clone()?), &make::NewShapeOpts::default());
        }
        let r = edit_room(before.design(), self.room_id, &self.spec)?;
        let motions = motions_with_reseats(before.design(), &r.design, vec![]);
        Ok(Made::new(r.design, r.change).moving(motions))
    }
}

/// Deletes a room and its own room voids (roomVoidsOf; for a walls: 'none' room, whose Room part has no shell to read, the room voids under its group) as one undoable step.
#[derive(Clone)]
pub struct DeleteRoom {
    pub room_id: PartId,
}

impl Op for DeleteRoom {
    fn label(&self) -> String {
        format!("Delete room {}", self.room_id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        if let Some(room) = kept_room(before.companion(), self.room_id) {
            return remove_room(before, &room, &RemoveRoomOpts::default());
        }
        let r = delete_room(before.design(), self.room_id)?;
        let motions = motions_with_reseats(before.design(), &r.design, vec![]);
        Ok(Made::new(r.design, r.change).moving(motions))
    }
}

/// Runs commands one after another as one step, each made from the design the one before left; `c`, the companion before the step, is handed to each (Command.run). @internal Exported for the builders (build/doors.ts).
pub fn in_turn<'a>(d: &Arc<Design>, steps: impl IntoIterator<Item = Step<'a>>) -> Result<InTurnResult, SohError> {
    steps.into_iter().try_fold(InTurnResult::start(d), |r, step| r.step(step))
}

/// One step of `in_turn`: an edit's work on the design the one before left.
pub type Step<'a> = Box<dyn FnOnce(&Arc<Design>) -> Result<(Arc<Design>, ChangeEvent), SohError> + 'a>;

impl InTurnResult {
    /// The design before any step.
    pub fn start(d: &Arc<Design>) -> InTurnResult {
        InTurnResult { design: d.clone(), change: ChangeEvent::nothing() }
    }

    /// The same after one more step.
    pub fn step(self, f: impl FnOnce(&Arc<Design>) -> Result<(Arc<Design>, ChangeEvent), SohError>) -> Result<InTurnResult, SohError> {
        let (design, change) = f(&self.design)?;
        Ok(InTurnResult { design, change: merge_changes(&self.change, &change) })
    }

    /// The same with a note, when there is one and it isn't there yet.
    pub(crate) fn with_note(mut self, note: Option<String>) -> InTurnResult {
        if let Some(n) = note {
            self.change = merge_changes(&self.change, &ChangeEvent::nothing().with_notes([n]));
        }
        self
    }
}

/// The room's own room voids (see roomVoids), lowest id first: what generateRoomVoid replaces. @internal Exported for the tests.
pub fn room_voids_of(d: &Arc<Design>, room_id: PartId) -> Result<Vec<Arc<Part>>, SohError> {
    let what = format!("can't find the voids of room {room_id}");
    let room = room_part(d, room_id, &what)?;
    Ok(room_voids(d, &room, &shape_of(&room, &what)?))
}

/// `GenerateRoomVoid` on a design, for the edits that build on it.
pub fn generate_room_void(d: &Arc<Design>, room_id: PartId) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let r = regenerate(d, room_id, None)?;
    let gone = r.change.ids.as_ref().map_or_else(Vec::new, |i| i.removed.clone());
    let r = r.with_note(also_removed_note(&gone));
    Ok((r.design, r.change))
}

/// A room's upright walls, for cutting doors (build/doors.ts): each wall face's part and index in that part's faces, a point on its plane, and its unit normal pointing into the room.
pub fn room_shell(d: &Arc<Design>, room_id: PartId) -> Result<RoomShellResult, SohError> {
    let what = format!("can't read the walls of room {room_id}");
    let no = |s: String| Err(SohError::new(format!("{what}: {s}")));
    if let Some(p) = d.parts.held(room_id).filter(|p| p.ty == ROOM_VOID) {
        let Some(v) = shell_of(p) else { return no(format!("room void {room_id} has no faces")) };
        let found = void_walls(d, room_id)?;
        if let [one] = found.parts[..] {
            if d.parts.held(one).is_some_and(|r| r.ty == ROOM) {
                return room_shell(d, one);
            }
        }
        let Some(m) = mesh_walls(d, &v) else { return no(format!("room void {room_id} has no walls (no Room part, and no Mesh parts wall it in)")) };
        let mut walls = vec![];
        for w in &m.part_faces {
            for (f, &face) in (0..).zip(&w.of) {
                let Some((plane, mut n)) = upright(&w.faces, f) else { continue };
                let c = &v.centroid;
                if n[0] * (c[0] - plane[0]) + n[1] * (c[1] - plane[1]) + n[2] * (c[2] - plane[2]) < 0.0 {
                    n = n.map(|x| -x + 0.0);
                }
                walls.push(RoomWall { part: w.part.id, face, plane, normal: n });
            }
        }
        return Ok(RoomShellResult { walls });
    }
    let room = room_part(d, room_id, &what)?;
    let Some(m) = list_mesh(&room) else { return no(format!("room {room_id} has no faces")) };
    let walls = (0..m.faces()).filter_map(|face| upright(m, face).map(|(plane, normal)| RoomWall { part: room.id, face, plane, normal }));
    Ok(RoomShellResult { walls: walls.collect() })
}

impl FromValue for RoomSpec {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        read_spec(v, place)
    }
}

impl FromValue for RoomOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else { return Err(SohError::new(format!("{ADD_WHAT}: options must be an object"))) };
        let _ = place;
        let given = |k: &str| m.get(k).filter(|v| **v != Value::Undef);
        let no = |s: String| SohError::new(format!("{ADD_WHAT}: {s}"));
        let text = |k: &str| match given(k) {
            None => Ok(None),
            Some(v) => text_of_value(v).map(Some).ok_or(v),
        };
        let name = text("name").ok().filter(|n| n.as_deref() != Some("")).ok_or_else(|| no("name must be non-empty text".to_owned()))?;
        let light = match given("light") {
            None => None,
            Some(v) => Some(text_of_value(v).and_then(|s| RoomOptionsLight::from_name(&s)).ok_or_else(|| no(format!("light must be 'Bright', 'Dim' or 'Dark', not {}", quoted(Some(v)))))?),
        };
        let lighting = text("lighting").map_err(|v| bad_choice("light", v, ADD_WHAT))?;
        let sunlit = match given("sunlit") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            Some(v) => return Err(no(format!("sunlit must be true or false, not {}", quoted(Some(v))))),
        };
        let walls = match given("walls") {
            None => None,
            Some(Value::Str(s)) if s == "none" => Some(RoomOptionsWalls::None),
            Some(v) => return Err(no(format!("walls must be 'none' or left out, not {}", quoted(Some(v))))),
        };
        let gravity = text("gravity").map_err(|v| bad_choice("gravity", v, ADD_WHAT))?;
        Ok(RoomOptions { name, light, lighting, sunlit, walls, gravity })
    }
}

const ADD_WHAT: &str = "can't add the room";

/// Where walls: 'none' puts its Room part: a right triangle this long on each leg (a choice, well over MIN_EDGE_FT).
pub(crate) const LIGHT_TRI_FT: f64 = 0.5;

/// How close two heights or coordinates are to count as the same, in feet: a tenth of the game's FUZZ.
const EPS: f64 = 1e-6;
/// A floor face's normal has z above this; a ceiling face's below its negative; a wall's within WALL_Z of 0.
const LEVEL_Z: f64 = 1.0 - 1e-9;
const WALL_Z: f64 = 1e-9;

// ------------------------------------------------------------------ small readers the builders share

/// A text as a caller gave it.
pub(crate) fn text_of_value(v: &Value) -> Option<String> {
    match v {
        Value::Str(s) => Some(s.clone()),
        Value::Wtf16(u) => Some(String::from_utf16_lossy(u)),
        _ => None,
    }
}

/// A part's group name; empty when it has none.
pub(crate) fn group_units(p: &Part) -> &[u16] {
    p.header.group.as_deref().unwrap_or(&[])
}

/// The same as text.
pub(crate) fn group_text(p: &Part) -> String {
    String::from_utf16_lossy(group_units(p))
}

/// The part with another group name.
pub(crate) fn in_group(p: &Part, group: &str) -> Arc<Part> {
    let mut header = p.header.clone();
    header.group = Some(group.encode_utf16().collect());
    Arc::new(p.with_header(header))
}

/// A number among a part's settings; None when it has no such number.
pub(crate) fn num_setting(p: &Part, name: &str) -> Option<f64> {
    match setting_of(p, name) {
        Some(SettingValue::Num(x)) => Some(*x),
        _ => None,
    }
}

/// Whether a part names another in its assoc_part.
pub(crate) fn is_tied(p: &Part) -> bool {
    num_setting(p, "assoc_part").is_some_and(|x| x != 0.0)
}

/// A list part's faces.
pub(crate) fn list_mesh(p: &Part) -> Option<&Arc<Mesh>> {
    match &p.body {
        PartBody::List { mesh, .. } => Some(mesh),
        _ => None,
    }
}

/// Settings by name, in the order given.
pub(crate) fn settings<const N: usize>(given: [(&str, SettingValue); N]) -> JsMap<String, SettingValue> {
    given.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

/// A new part of `ty` from faces, under a group.
pub(crate) fn part_of_faces(d: &Arc<Design>, ty: u8, faces: &Arc<Mesh>, set: &JsMap<String, SettingValue>, group: Option<&str>) -> Result<Arc<Part>, SohError> {
    let opts = NewPartOptions { group: group.map(str::to_owned), ..NewPartOptions::default() };
    new_part(d, &TypeOrName::Type(f64::from(ty)), &PartGeometry::Faces { faces: faces.clone() }, Some(set), &opts)
}

// ------------------------------------------------------------------ 2D

pub(crate) fn f2(x: f64) -> String {
    if x.abs() < 0.005 { "0".to_owned() } else { to_fixed(x, 2) }
}

fn at2(p: &Vec2) -> String {
    format!("({}, {})", f2(p[0]), f2(p[1]))
}

/// The distance from `p` to segment ab.
fn seg_gap(p: &Vec2, a: &Vec2, b: &Vec2) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { js_max(0.0, js_min(1.0, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2)) } else { 0.0 };
    hypot2(p[0] - a[0] - t * dx, p[1] - a[1] - t * dy)
}

/// The edges of a polygon.
fn sides(p: &[Vec2]) -> impl Iterator<Item = (&Vec2, &Vec2)> + Clone {
    p.iter().enumerate().map(|(i, a)| (a, &p[(i + 1) % p.len()]))
}

/// Whether `p` is strictly inside the polygon (crossing count).
fn in_polygon(poly: &[Vec2], p: &Vec2) -> bool {
    let mut inside = false;
    let mut j = poly.len().wrapping_sub(1);
    for (i, a) in poly.iter().enumerate() {
        let b = &poly[j];
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < ((b[0] - a[0]) * (p[1] - a[1])) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// The counter-clockwise polygon `p` with every edge moved `d` inward and the corners mitered (each new corner where its
/// two edges' offset lines meet), or None when that isn't a room-void floor: an edge vanishes or turns round, the outline
/// crosses itself, or a corner comes nearer than `d` to a wall it isn't beside (a narrow neck).
fn inset_polygon(p: &[Vec2], d: f64) -> Option<Vec<Vec2>> {
    let n = p.len();
    let normals: Vec<Vec2> = sides(p)
        .map(|(a, b)| {
            let l = hypot2(b[0] - a[0], b[1] - a[1]);
            [-(b[1] - a[1]) / l, (b[0] - a[0]) / l]
        })
        .collect();
    let q: Vec<Vec2> = p
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let n0 = normals[(i + n - 1) % n];
            let n1 = normals[i];
            let k = d / (1.0 + n0[0] * n1[0] + n0[1] * n1[1]);
            [a[0] + k * (n0[0] + n1[0]), a[1] + k * (n0[1] + n1[1])]
        })
        .collect();
    for ((a, b), (qa, qb)) in sides(p).zip(sides(&q)) {
        // The edge keeps its way and a length the game keeps.
        let along = ((qb[0] - qa[0]) * (b[0] - a[0]) + (qb[1] - qa[1]) * (b[1] - a[1])) / hypot2(b[0] - a[0], b[1] - a[1]);
        if along.is_nan() || along < MIN_EDGE_FT {
            return None;
        }
    }
    triangulate_profile("inset", &q).ok()?;
    let area = signed_area(&q);
    if area.is_nan() || area <= 0.0 {
        return None;
    }
    let good = q.iter().all(|c| in_polygon(p, c) && !sides(p).any(|(a, b)| seg_gap(c, a, b) < d - EPS));
    good.then_some(q)
}

/// The largest inset (to within a thousandth of a foot) inset_polygon accepts for `p`, up to `d`.
fn largest_inset(p: &[Vec2], d: f64) -> f64 {
    let (mut lo, mut hi) = (0.0, d);
    while hi - lo > 1e-3 {
        let mid = (lo + hi) / 2.0;
        if inset_polygon(p, mid).is_some() {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

// ------------------------------------------------------------------ the room

/// A footprint with its floor and its ceiling's height over each corner, as checked.
struct Prism {
    /// Counter-clockwise, as triangulate_profile returns it.
    footprint: Vec<Vec2>,
    floor: f64,
    heights: Vec<f64>,
}

/// The room a caller gave; `what` starts its refusals.
const SLOPED: &str = "addRoom: a sloped ceiling is { z, slopeX, slopeY }: three finite numbers, the height z + slopeX·x + slopeY·y";

/// A room's shape as the caller gave it, or why it is none, for the run to refuse in its turn; a sloped ceiling that isn't
/// one is refused at once.
fn given_spec(v: Option<Value>, what: &str) -> Result<Result<RoomSpec, SohError>, SohError> {
    match read_spec(&v.unwrap_or(Value::Undef), what) {
        Err(e) if e.message == SLOPED => Err(e),
        r => Ok(r),
    }
}

fn read_spec(v: &Value, what: &str) -> Result<RoomSpec, SohError> {
    let no = |s: String| Err(SohError::new(format!("{what}: {s}")));
    let neither = "the room must be { box } or { footprint, floor, ceiling }";
    let Value::Obj(m) = v else { return no(neither.to_owned()) };
    let finite = |v: Option<&Value>| match v {
        Some(Value::Num(x)) if x.is_finite() => Some(*x),
        _ => None,
    };
    fn row<const N: usize>(v: &Value) -> Option<[f64; N]> {
        let Value::List(l) = v else { return None };
        let l: Vec<f64> = l.iter().map(|x| if let Value::Num(x) = x { Some(*x).filter(|x| x.is_finite()) } else { None }).collect::<Option<_>>()?;
        l.try_into().ok()
    }
    let sloped = match (m.get("footprint"), m.get("ceiling")) {
        (Some(_), Some(Value::Obj(c))) => match (finite(c.get("z")), finite(c.get("slopeX")), finite(c.get("slopeY"))) {
            (Some(z), Some(slope_x), Some(slope_y)) => Some(RoomCeiling::Sloped { z, slope_x, slope_y }),
            _ => return Err(SohError::new(SLOPED)),
        },
        _ => None,
    };
    if let Some(b) = m.get("box") {
        return match b {
            Value::List(l) if l.len() == 2 => row(&l[0]).zip(row(&l[1])),
            _ => None,
        }
        .map(|(min, max)| RoomSpec::Box { min, max })
        .ok_or_else(|| SohError::new(format!("{what}: box must be [min, max], two points [x, y, z] of finite numbers")));
    }
    let Some(foot) = m.get("footprint") else { return no(neither.to_owned()) };
    let Some(floor) = finite(m.get("floor")) else { return no("floor must be a finite number".to_owned()) };
    let points: &[Value] = if let Value::List(l) = foot { l } else { &[] };
    // A room of too many points is refused when the edit runs (prism_of), as the original does, whatever its points are.
    let too_many = points.len() as f64 > MAX_PROFILE_POINTS;
    if points.len() < 3 {
        return no(format!("a profile needs at least 3 points, got {}", points.len()));
    }
    let footprint = points
        .iter()
        .enumerate()
        .map(|(i, q)| row(q).or(too_many.then_some([f64::NAN; 2])).ok_or_else(|| SohError::new(format!("{what}: profile point {i} must be two finite numbers"))))
        .collect::<Result<_, _>>()?;
    let Some(ceiling) = sloped.or_else(|| finite(m.get("ceiling")).map(RoomCeiling::Flat)) else {
        return no("ceiling must be a height, or a function of (x, y) giving one".to_owned());
    };
    Ok(RoomSpec::Footprint { footprint, floor, ceiling })
}

/// Ear clipping, in a room's floor and in its void, grows with the square of the corners: held to extrude's cap.
fn check_points(n: usize, what: &str) -> Result<(), SohError> {
    if n as f64 > MAX_PROFILE_POINTS {
        return Err(SohError::new(format!("{what}: a footprint may have at most {} points, got {n}", to_js_string(MAX_PROFILE_POINTS))));
    }
    Ok(())
}

fn prism_of(spec: &RoomSpec, what: &str) -> Result<Prism, SohError> {
    let no = |s: String| Err(SohError::new(format!("{what}: {s}")));
    match spec {
        RoomSpec::Box { min: lo, max: hi } => {
            if !lo.iter().chain(hi).all(|x| x.is_finite()) {
                return no("box must be [min, max], two points [x, y, z] of finite numbers".to_owned());
            }
            for (i, axis) in ["x", "y", "z"].into_iter().enumerate() {
                if hi[i] - lo[i] < MIN_EDGE_FT {
                    return no(format!("the box's max must be above its min on every axis ({axis})"));
                }
            }
            Ok(Prism { footprint: vec![[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]], floor: lo[2], heights: vec![hi[2]; 4] })
        }
        RoomSpec::Footprint { footprint, floor, ceiling } => {
            if !floor.is_finite() {
                return no("floor must be a finite number".to_owned());
            }
            check_points(footprint.len(), what)?;
            let profile = triangulate_profile(what, footprint)?.profile;
            if matches!(ceiling, RoomCeiling::Flat(h) if !h.is_finite()) {
                return no("ceiling must be a height, or a function of (x, y) giving one".to_owned());
            }
            let mut heights = Vec::with_capacity(profile.len());
            for c in &profile {
                let h = ceiling.at(c[0], c[1]);
                if !h.is_finite() {
                    return no(format!("the ceiling at {} is {}, not a finite height", at2(c), to_js_string(h)));
                }
                if h - floor < MIN_EDGE_FT {
                    return no(format!("the ceiling at {} ({} ft) must be above the floor ({} ft)", at2(c), f2(h), f2(*floor)));
                }
                heights.push(h);
            }
            Ok(Prism { footprint: profile, floor: *floor, heights })
        }
    }
}

/// Whether the points are on one plane, to within EPS.
fn on_one_plane(ps: &[Vec3]) -> bool {
    let [a, b, c, _, ..] = ps else { return true };
    let u = sub(b, a);
    let v = sub(c, a);
    let n = crate::vec3::cross(&u, &v);
    let l = hypot3(n[0], n[1], n[2]);
    l > 0.0 && ps.iter().all(|p| (((p[0] - a[0]) * n[0] + (p[1] - a[1]) * n[1] + (p[2] - a[2]) * n[2]) / l).abs() <= EPS)
}

/// The polygons of a closed prism over the counter-clockwise footprint, each counter-clockwise seen from outside: the
/// floor at `floor`, the top at `heights` over each corner, and an upright quad along each edge. A floor or top of 3
/// corners, or of 4 when the footprint is convex (and, for the top, flat), is one polygon; any other is the footprint's
/// ear-clipped triangles, so a concave footprint (a dart) is cut through its reflex corner.
fn prism_polygons(footprint: &[Vec2], floor: f64, heights: &[f64], what: &str) -> Result<Vec<Vec<Vec3>>, SohError> {
    let n = footprint.len();
    let lo: Vec<Vec3> = footprint.iter().map(|c| [c[0], c[1], floor]).collect();
    let hi: Vec<Vec3> = footprint.iter().zip(heights).map(|(c, h)| [c[0], c[1], *h]).collect();
    let mut polys: Vec<Vec<Vec3>> = (0..n).map(|i| vec![lo[i], lo[(i + 1) % n], hi[(i + 1) % n], hi[i]]).collect();
    let convex = (0..n).all(|i| cross2(&footprint[(i + n - 1) % n], &footprint[i], &footprint[(i + 1) % n]) > 0.0);
    let whole = n == 3 || (n == 4 && convex);
    let whole_top = n == 3 || (n == 4 && convex && on_one_plane(&hi));
    let tris = if whole && whole_top { vec![] } else { triangulate_profile(what, footprint)?.tris };
    let at = |ps: &[Vec3], t: [u32; 3]| t.map(|i| ps[i as usize]).to_vec();
    if whole {
        polys.push(lo.iter().rev().copied().collect());
    } else {
        polys.extend(tris.iter().map(|[a, b, c]| at(&lo, [*a, *c, *b])));
    }
    if whole_top {
        polys.push(hi);
    } else {
        polys.extend(tris.iter().map(|t| at(&hi, *t)));
    }
    Ok(polys)
}

/// The Room part's faces: the closed prism's faces turned inward as the game turns a face, so only their inner sides show.
fn room_faces(p: &Prism, what: &str) -> Result<Arc<Mesh>, SohError> {
    Ok(reverse_facing(&faces_from_polygons(&prism_polygons(&p.footprint, p.floor, &p.heights, what)?, Some(what))?))
}

// ------------------------------------------------------------------ reading a room back

struct RoomShape {
    footprint: Vec<Vec2>,
    floor: f64,
    /// The ceiling's triangles, as the room's faces hold them.
    ceiling: Vec<[Vec3; 3]>,
}

type Key2 = [u64; 2];

/// Where a corner is seen from above, to EPS.
fn key2(x: f64, y: f64) -> Key2 {
    // A -0 is written as 0.
    [x, y].map(|c| (js_round(c / EPS) + 0.0).to_bits())
}

/// A Room part's prism, read from its faces: the floor (every face whose visible side looks straight up, all at one
/// height), its outline traced from the floor triangles' unshared edges, and the ceiling (faces looking down). Refuses a
/// room that isn't one: no flat floor, a floor in pieces or with a hole.
fn shape_of(room: &Part, what: &str) -> Result<RoomShape, SohError> {
    let id = room.id;
    let no = |s: &str| Err(SohError::new(format!("{what}: room {id}{s}")));
    let Some(m) = list_mesh(room).filter(|m| m.faces() > 0) else { return no(" has no faces") };
    let mut floor_tris: Vec<[Vec3; 3]> = vec![];
    let mut ceiling = vec![];
    for t in triangles_of(m) {
        let n = tri_normal(&t);
        if n[2] > LEVEL_Z {
            floor_tris.push(t);
        } else if n[2] < -WALL_Z {
            ceiling.push(t);
        }
    }
    let Some(first) = floor_tris.first() else { return no(" has no level floor facing in") };
    let floor = first[0][2];
    if !floor_tris.iter().flatten().all(|p| (p[2] - floor).abs() <= EPS) {
        return no("'s floor is not all at one height");
    }
    // The outline: floor edges used once, walked into one loop. Each floor triangle is counter-clockwise seen from above
    // (its visible side is up), so its edges run counter-clockwise round the floor.
    let edges = || floor_tris.iter().flat_map(|[a, b, c]| [(a, c), (c, b), (b, a)]);
    let used: std::collections::HashSet<(Key2, Key2)> = edges().map(|(p, q)| (key2(p[0], p[1]), key2(q[0], q[1]))).collect();
    let mut next: JsMap<Key2, Vec2> = JsMap::new();
    for (p, q) in edges() {
        let from = key2(p[0], p[1]);
        if !used.contains(&(key2(q[0], q[1]), from)) {
            next.set(from, [q[0], q[1]]); // not shared with a neighboring triangle
        }
    }
    let Some(start) = next.keys().next().copied() else { return no("'s floor has no outline") };
    let mut ring: Vec<Vec2> = vec![];
    let mut k = start;
    loop {
        let Some(q) = next.get(&k).filter(|_| ring.len() <= next.len()) else { return no("'s floor outline is not one loop") };
        ring.push(*q);
        k = key2(q[0], q[1]);
        if k == start {
            break;
        }
    }
    if ring.len() != next.len() {
        return no("'s floor is in pieces or has a hole");
    }
    // Corners on a straight edge (a wall split for a door) are dropped.
    let n = ring.len();
    let footprint: Vec<Vec2> = (0..n)
        .filter(|i| {
            let (a, b) = (&ring[(i + n - 1) % n], &ring[(i + 1) % n]);
            cross2(a, &ring[*i], b).abs() > EPS * hypot2(b[0] - a[0], b[1] - a[1])
        })
        .map(|i| ring[i])
        .collect();
    let area = signed_area(&footprint);
    if area.is_nan() || area <= 0.0 {
        return no("'s floor faces don't face in");
    }
    if ceiling.is_empty() {
        return no(" has no ceiling facing in");
    }
    Ok(RoomShape { footprint, floor, ceiling })
}

// ------------------------------------------------------------------ the void

/// Convex pieces of a simple counter-clockwise polygon: its ear-clipped triangles merged across their shared diagonals
/// while each stays convex (Hertel and Mehlhorn), as index lists, each counter-clockwise.
fn convex_pieces(p: &[Vec2], what: &str) -> Result<Vec<Vec<u32>>, SohError> {
    let mut pieces: Vec<Vec<u32>> = triangulate_profile(what, p)?.tris.iter().map(|t| t.to_vec()).collect();
    let most = p.iter().fold(1.0, |m, q| js_max(m, js_max(q[0].abs(), q[1].abs())));
    let tol = 1e-9 * (most * most);
    let at = |i: u32| &p[i as usize];
    let convex = |ix: &[u32]| {
        let n = ix.len();
        (0..n).all(|k| cross2(at(ix[(k + n - 1) % n]), at(ix[k]), at(ix[(k + 1) % n])) >= -tol)
    };
    while let Some((i, j, c)) = first_join(&pieces, &convex) {
        pieces[i] = c;
        pieces.remove(j);
    }
    Ok(pieces)
}

/// The first two pieces that share an edge and are convex together, and the two as one.
fn first_join(pieces: &[Vec<u32>], convex: &dyn Fn(&[u32]) -> bool) -> Option<(usize, usize, Vec<u32>)> {
    for (i, a) in pieces.iter().enumerate() {
        for (j, b) in pieces.iter().enumerate().skip(i + 1) {
            // A shared edge: a runs u -> w where b runs w -> u.
            for k in 0..a.len() {
                let (u, w) = (a[k], a[(k + 1) % a.len()]);
                let Some(m) = (0..b.len()).find(|n| b[*n] == w && b[(n + 1) % b.len()] == u) else { continue };
                // a from w round to u, then b's corners after u and before w.
                let c: Vec<u32> = a[k + 1..].iter().chain(&a[..=k]).copied().chain((0..b.len() - 2).map(|t| b[(m + 2 + t) % b.len()])).collect();
                if convex(&c) {
                    return Some((i, j, c));
                }
            }
        }
    }
    None
}

/// The polygon's part where `side` is 0 or more, cut at the crossings.
fn cut_by(poly: &[Vec2], side: impl Fn(&Vec2) -> f64) -> Vec<Vec2> {
    let mut out = Vec::with_capacity(poly.len() + 1);
    for (p, q) in sides(poly) {
        let (sp, sq) = (side(p), side(q));
        if sp >= 0.0 {
            out.push(*p);
        }
        if (sp >= 0.0) != (sq >= 0.0) {
            let k = sp / (sp - sq);
            out.push([p[0] + k * (q[0] - p[0]), p[1] + k * (q[1] - p[1])]);
        }
    }
    out
}

/// The part of the convex counter-clockwise polygon inside the counter-clockwise triangle `t` (Sutherland and Hodgman).
fn clip_to_triangle(poly: &[Vec2], t: &[Vec2; 3]) -> Vec<Vec2> {
    let mut out = poly.to_vec();
    for e in 0..3 {
        out = cut_by(&out, |p| cross2(&t[e], &t[(e + 1) % 3], p));
    }
    out
}

/// The polygon without corners nearer the one before than `gap` or on a straight run; None when fewer than 3 are left or
/// it has next to no area (a sliver where a ceiling edge passes a void corner).
fn tidy(poly: &[Vec2], gap: f64) -> Option<Vec<Vec2>> {
    let mut q: Vec<Vec2> = vec![];
    for p in poly {
        if q.last().is_none_or(|l| hypot2(p[0] - l[0], p[1] - l[1]) >= gap) {
            q.push(*p);
        }
    }
    while q.len() > 1 && hypot2(q[0][0] - q[q.len() - 1][0], q[0][1] - q[q.len() - 1][1]) < gap {
        q.pop();
    }
    let n = q.len();
    let q: Vec<Vec2> = (0..n).filter(|i| cross2(&q[(i + n - 1) % n], &q[*i], &q[(i + 1) % n]).abs() > EPS * gap).map(|i| q[i]).collect();
    (q.len() >= 3 && signed_area(&q) > gap * gap).then_some(q)
}

/// The plane through a triangle, as its height over (x, y).
#[derive(Clone, Copy)]
struct Plane {
    p: Vec3,
    a: f64,
    b: f64,
}

impl Plane {
    /// None when the triangle stands upright.
    fn of([p, q, r]: &[Vec3; 3]) -> Option<Plane> {
        let den = (q[0] - p[0]) * (r[1] - p[1]) - (r[0] - p[0]) * (q[1] - p[1]);
        if den.abs() < 1e-12 {
            return None;
        }
        let a = ((q[2] - p[2]) * (r[1] - p[1]) - (r[2] - p[2]) * (q[1] - p[1])) / den;
        let b = ((r[2] - p[2]) * (q[0] - p[0]) - (q[2] - p[2]) * (r[0] - p[0])) / den;
        Some(Plane { p: *p, a, b })
    }

    fn z(&self, x: f64, y: f64) -> f64 {
        self.p[2] + self.a * (x - self.p[0]) + self.b * (y - self.p[1])
    }
}

/// The part of convex `poly` on the inner (left) side of the line a -> b moved `o` outward, as a ccw polygon.
fn clip_half(poly: &[Vec2], a: &Vec2, b: &Vec2, o: f64) -> Vec<Vec2> {
    let l = hypot2(b[0] - a[0], b[1] - a[1]);
    cut_by(poly, |p| cross2(a, b, p) / l + o)
}

/// Whether the convex polygon `c` lies inside the simple polygon `outline` (on its edges counts).
fn within(c: &[Vec2], outline: &[Vec2]) -> bool {
    if c.len() < 3 {
        return false;
    }
    let on = |p: &Vec2| sides(outline).any(|(a, b)| seg_gap(p, a, b) <= 1e-7);
    if !c.iter().all(|p| on(p) || in_polygon(outline, p)) {
        return false;
    }
    // With every corner inside, a convex polygon pokes out of the outline only round one of the outline's corners.
    !outline.iter().any(|p| sides(c).all(|(a, b)| cross2(a, b, p) / hypot2(b[0] - a[0], b[1] - a[1]) > 1e-7))
}

/// How far a void piece's flat plane may stray from the room's ceiling over it, above or below, so the piece can reach
/// across a fold in the ceiling: 0.04 ft. Lowered by its rise, a piece's top is then never more than twice this (0.08 ft)
/// below where the ceiling inset would put it, anywhere it reaches.
const FOLD_DROP_FT: f64 = 0.04;

/// How finely a piece's reach across a cut is searched, in feet. Beside a sliver of ceiling a fold allows only a tiny
/// reach (as little as 2e-5 ft), and any reach above 0 keeps the seam itself inside a void.
const REACH_STEP_FT: f64 = 1e-7;

/// A piece reaching across its cuts, as `overlapped` searches it.
struct Reaching<'a> {
    p: &'a [Vec2],
    outline: &'a [Vec2],
    bounding: Vec<(&'a Vec2, &'a Vec2)>,
    /// A box round the outline, for the clips to start from.
    big: [Vec2; 4],
    reach: Vec<f64>,
    stray: &'a dyn Fn(&[Vec2]) -> f64,
}

impl Reaching<'_> {
    fn build(&self) -> Vec<Vec2> {
        let mut c = self.big.to_vec();
        for ((a, b), o) in sides(self.p).zip(&self.reach) {
            c = clip_half(&c, a, b, *o);
        }
        for (a, b) in &self.bounding {
            c = clip_half(&c, a, b, 0.0);
        }
        c
    }

    fn fits(&self) -> bool {
        let c = self.build();
        within(&c, self.outline) && (self.stray)(&c) <= FOLD_DROP_FT
    }

    /// The largest reach for cut k between lo (which fits) and hi, the others held, to REACH_STEP_FT.
    fn most(&mut self, k: usize, mut lo: f64, mut hi: f64) -> f64 {
        self.reach[k] = hi;
        if self.fits() {
            return hi;
        }
        while hi - lo > REACH_STEP_FT {
            self.reach[k] = (lo + hi) / 2.0;
            if self.fits() {
                lo = self.reach[k];
            } else {
                hi = self.reach[k];
            }
        }
        self.reach[k] = lo;
        lo
    }

    fn share(&mut self, t: f64, cuts: &[usize], own: &[f64]) -> bool {
        for &k in cuts {
            self.reach[k] = t * own[k];
        }
        self.fits()
    }
}

/// The convex piece `p` of the inset outline reaching up to VOID_OVERLAP_FT across each of its cuts (edges not on the
/// outline) into its neighbors: bounded by its own edges (the cut ones moved out), and by the outline's edges whose lines
/// don't cross it. Each cut reaches as far as it can (by bisection, to REACH_STEP_FT) while the piece stays inside the
/// outline and its plane strays no more than FOLD_DROP_FT above or below the room's ceiling over it (`stray`): a cut
/// across a fold in the ceiling, or meeting one at a sharp angle, reaches only as far as the fold allows.
fn overlapped(p: &[Vec2], outline: &[Vec2], stray: &dyn Fn(&[Vec2]) -> f64) -> Vec<Vec2> {
    let on_outline = |a: &Vec2, b: &Vec2| sides(outline).any(|(u, v)| seg_gap(a, u, v) <= 1e-7 && seg_gap(b, u, v) <= 1e-7);
    let bounding = sides(outline).filter(|(a, b)| p.iter().all(|q| cross2(a, b, q) / hypot2(b[0] - a[0], b[1] - a[1]) >= -1e-9)).collect();
    let most = |k: usize| outline.iter().fold(f64::NEG_INFINITY, |m, q| js_max(m, q[k]));
    let least = |k: usize| outline.iter().fold(f64::INFINITY, |m, q| js_min(m, q[k]));
    let (x0, x1, y0, y1) = (least(0), most(0), least(1), most(1));
    let pad = 1.0 + x1 - x0 + y1 - y0;
    let big = [[x0 - pad, y0 - pad], [x1 + pad, y0 - pad], [x1 + pad, y1 + pad], [x0 - pad, y1 + pad]];
    let mut r = Reaching { p, outline, bounding, big, reach: vec![0.0; p.len()], stray };
    // The cuts are settled together, so one can't use up the stray allowance at a corner it shares with another and leave
    // that one none: first each cut's own most with the others held at 0, then the largest share t of those that all cuts
    // can take at once (t > 0, as the piece itself fits), then each grown on as far as the others allow.
    let cuts: Vec<usize> = sides(p).enumerate().filter(|(_, (a, b))| !on_outline(a, b)).map(|(k, _)| k).collect();
    let mut own = vec![0.0; p.len()];
    for &k in &cuts {
        own[k] = r.most(k, 0.0, VOID_OVERLAP_FT);
        r.reach[k] = 0.0;
    }
    if !r.share(1.0, &cuts, &own) {
        let (mut lo, mut hi) = (0.0, 1.0);
        while hi - lo > REACH_STEP_FT {
            let t = (lo + hi) / 2.0;
            if r.share(t, &cuts, &own) {
                lo = t;
            } else {
                hi = t;
            }
        }
        r.share(lo, &cuts, &own);
        for &k in &cuts {
            r.most(k, r.reach[k], own[k]);
        }
    }
    if r.reach.iter().any(|x| *x > 0.0) { tidy(&r.build(), 10.0 * MIN_EDGE_FT).unwrap_or_else(|| p.to_vec()) } else { p.to_vec() }
}

/// Where segments ab and cd cross (strictly inside both).
fn crossing(a: &Vec2, b: &Vec2, c: &Vec2, d: &Vec2) -> Option<Vec2> {
    let r = [b[0] - a[0], b[1] - a[1]];
    let s = [d[0] - c[0], d[1] - c[1]];
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1e-12 {
        return None;
    }
    let t = ((c[0] - a[0]) * s[1] - (c[1] - a[1]) * s[0]) / den;
    let u = ((c[0] - a[0]) * r[1] - (c[1] - a[1]) * r[0]) / den;
    (t > 0.0 && t < 1.0 && u > 0.0 && u < 1.0).then(|| [a[0] + t * r[0], a[1] + t * r[1]])
}

/// The room's ceiling height over (x, y): the lowest ceiling triangle over it, or None where none is.
fn ceiling_at(tris: &[[Vec3; 3]], x: f64, y: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    for [a, b, c] in tris {
        let den = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
        if den.abs() < 1e-12 {
            continue;
        }
        let l1 = ((b[1] - c[1]) * (x - c[0]) + (c[0] - b[0]) * (y - c[1])) / den;
        let l2 = ((c[1] - a[1]) * (x - c[0]) + (a[0] - c[0]) * (y - c[1])) / den;
        let l3 = 1.0 - l1 - l2;
        if l1 < -1e-9 || l2 < -1e-9 || l3 < -1e-9 {
            continue;
        }
        let z = l1 * a[2] + l2 * b[2] + l3 * c[2];
        if best.is_none_or(|b| z < b) {
            best = Some(z);
        }
    }
    best
}

/// How far the plane `z` rises above the room's ceiling anywhere over the convex polygon `poly`, and how far it falls
/// below it, each 0 or more. Both are flat pieces over it, so the most is at a corner of one over the other, or where
/// their edges cross seen from above.
fn stray_from(z: &Plane, poly: &[Vec2], ceiling: &[[Vec3; 3]]) -> (f64, f64) {
    let inside = |q: &Vec2| sides(poly).all(|(a, b)| cross2(a, b, q) >= -1e-9);
    let mut probes = poly.to_vec();
    probes.extend(ceiling.iter().flatten().map(|q| [q[0], q[1]]).filter(inside));
    for t in ceiling {
        for e in 0..3 {
            let (u, v) = (&t[e], &t[(e + 1) % 3]);
            probes.extend(sides(poly).filter_map(|(a, b)| crossing(&[u[0], u[1]], &[v[0], v[1]], a, b)));
        }
    }
    let (mut above, mut below) = (0.0, 0.0);
    for q in probes {
        if let Some(h) = ceiling_at(ceiling, q[0], q[1]) {
            above = js_max(above, z.z(q[0], q[1]) - h);
            below = js_max(below, h - z.z(q[0], q[1]));
        }
    }
    (above, below)
}

/// The room voids for a room's faces, each a closed prism: the footprint set in VOID_INSET_FT from the walls, the floor
/// VOID_FLOOR_INSET_FT above the room's, and the top VOID_CEILING_INSET_FT straight below the room's ceiling. One void for
/// a convex footprint under a flat ceiling (a box, a wedge). A concave footprint (an L) is cut into convex pieces, one
/// void each, so each void's middle is inside the room (the checks match a void to its room by its middle). Under a
/// ceiling that isn't one plane, each piece is cut again along the ceiling's triangles, so each void's top is one flat
/// piece following the ceiling. Pieces reach VOID_OVERLAP_FT into each other across every cut (see overlapped), never
/// nearer a wall than the inset; across a fold in the ceiling a piece reaches only as far as keeps its plane within
/// FOLD_DROP_FT of the ceiling, and is lowered by its rise (that little at most) to stay the inset under the ceiling beyond
/// the fold. Refuses, naming the shortfall, when the room is too small or too low for that.
fn void_face_sets(room: &Part, what: &str) -> Result<Vec<Arc<Mesh>>, SohError> {
    let s = shape_of(room, what)?;
    let no = |t: String| Err(SohError::new(format!("{what}: {t}")));
    // A room read from a design may have any outline; the work below grows with the square of its corners. In the community
    // samples and the archive's designs, the rooms read this far have at most 12 floor triangles; the longest room outline
    // there (425 corners, in the Regalia) is on a floor that isn't at one height, refused above.
    if s.footprint.len() as f64 > MAX_PROFILE_POINTS {
        return no(format!(
            "room {}'s floor outline has {} corners, and a room's void is worked out for at most {}; give the room fewer corners",
            room.id,
            s.footprint.len(),
            to_js_string(MAX_PROFILE_POINTS)
        ));
    }
    let d = VOID_INSET_FT;
    let Some(foot) = inset_polygon(&s.footprint, d) else {
        let most = largest_inset(&s.footprint, d);
        return no(format!(
            "the room is too small for its void: setting the void {} ft in from the walls (voidInsetFt) leaves no floor; the footprint allows at most {} ft, {} ft short (it needs to be about {} ft wider where it is narrowest)",
            f2(d),
            f2(most),
            f2(d - most),
            f2(2.0 * (d - most))
        ));
    };
    let bottom = s.floor + VOID_FLOOR_INSET_FT;
    let need = VOID_FLOOR_INSET_FT + VOID_CEILING_INSET_FT + MIN_EDGE_FT;
    let top_at = |c: &Vec2, z: &Plane, lower: f64| {
        let h = z.z(c[0], c[1]) - lower;
        let room = h - VOID_CEILING_INSET_FT - bottom;
        if room.is_nan() || room < MIN_EDGE_FT {
            return Err(SohError::new(format!(
                "{what}: the room is too low for its void at {}: the ceiling is {} ft above the floor there, and the void needs more than {} ft ({} ft below the ceiling, voidCeilingInsetFt), {} ft short",
                at2(c),
                f2(h - s.floor),
                f2(need),
                f2(VOID_CEILING_INSET_FT),
                f2(need - (h - s.floor))
            )));
        }
        Ok(h - VOID_CEILING_INSET_FT)
    };
    // The ceiling's planes; one when every ceiling corner is on the first triangle's plane.
    let planes: Vec<(&[Vec3; 3], Plane)> = s.ceiling.iter().filter_map(|t| Plane::of(t).map(|z| (t, z))).collect();
    let Some((_, first)) = planes.first() else { return no(format!("room {}'s ceiling has no level extent", room.id)) };
    let flat = s.ceiling.iter().flatten().all(|p| (first.z(p[0], p[1]) - p[2]).abs() <= EPS);
    let mut pieces: Vec<(Vec<Vec2>, Plane)> = vec![];
    for ix in convex_pieces(&foot, what)? {
        let poly: Vec<Vec2> = ix.iter().map(|i| foot[*i as usize]).collect();
        if flat {
            pieces.push((poly, *first));
            continue;
        }
        for (t, z) in &planes {
            let [a, b, c] = t.map(|p| [p[0], p[1]]);
            let ccw = if cross2(&a, &b, &c) > 0.0 { [a, b, c] } else { [a, c, b] };
            if let Some(part) = tidy(&clip_to_triangle(&poly, &ccw), 10.0 * MIN_EDGE_FT) {
                pieces.push((part, *z));
            }
        }
    }
    pieces
        .iter()
        .map(|(poly, z)| {
            let off = |q: &[Vec2]| if flat { (0.0, 0.0) } else { stray_from(z, q, &s.ceiling) };
            let stray = |q: &[Vec2]| {
                let (above, below) = off(q);
                js_max(above, below)
            };
            let reach = if pieces.len() > 1 { overlapped(poly, &foot, &stray) } else { poly.clone() };
            let lower = off(&reach).0;
            let tops = reach.iter().map(|c| top_at(c, z, lower)).collect::<Result<Vec<_>, _>>()?;
            let faces = faces_from_polygons(&prism_polygons(&reach, bottom, &tops, what)?, Some(what))?;
            if !open_edges(&faces).is_empty() || !non_planar_faces(&faces).is_empty() {
                return Err(SohError::new(format!("{what}: a void would not be a closed, flat-faced shell")));
            }
            Ok(faces)
        })
        .collect()
}

// ------------------------------------------------------------------ parts

fn choice_names(setting: &str) -> &'static [&'static str] {
    CHOICES.iter().find(|(n, _)| *n == setting).map_or(&[], |(_, c)| c)
}

fn bad_choice(setting: &str, given: &Value, what: &str) -> SohError {
    let names: Vec<String> = choice_names(setting).iter().map(|n| format!("'{n}'")).collect();
    SohError::new(format!("{what}: {} must be {}, not {}", if setting == "light" { "lighting" } else { "gravity" }, names.join(", "), quoted(Some(given))))
}

fn choice(setting: &str, name: Option<&str>, what: &str) -> Result<Option<f64>, SohError> {
    use crate::js::jsstr::to_lower_case;
    let Some(name) = name else { return Ok(None) };
    let i = choice_names(setting).iter().position(|n| to_lower_case(n) == to_lower_case(name));
    i.map(|i| Some(i as f64)).ok_or_else(|| bad_choice(setting, &Value::Str(name.to_owned()), what))
}

/// The Room part of a walls: 'none' room: one triangle on the room's floor, facing down so the room never shows it. It is
/// the room's largest floor triangle shrunk about its middle to legs of at most LIGHT_TRI_FT, so it lies inside the
/// footprint (and, with the room, inside the hull).
fn light_triangle(faces: &Mesh, what: &str) -> Result<Arc<Mesh>, SohError> {
    let mut best: Option<[Vec3; 3]> = None;
    let mut best_area = 0.0;
    for t in triangles_of(faces) {
        if tri_normal(&t)[2] > LEVEL_Z {
            let area = ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0])).abs() / 2.0;
            if area > best_area {
                (best, best_area) = (Some(t), area);
            }
        }
    }
    let Some(best) = best else { return Err(SohError::new(format!("{what}: the room has no floor to put its light part on"))) };
    let c: Vec3 = std::array::from_fn(|i| (best[0][i] + best[1][i] + best[2][i]) / 3.0);
    let longest = (0..3).fold(f64::NEG_INFINITY, |m, i| {
        let e = sub(&best[(i + 1) % 3], &best[i]);
        js_max(m, hypot3(e[0], e[1], e[2]))
    });
    let k = js_min(1.0, LIGHT_TRI_FT / longest);
    let tri = best.map(|p| [c[0] + k * (p[0] - c[0]), c[1] + k * (p[1] - c[1]), p[2]]);
    // Turned to face down, whichever way faces_from_polygons wound it.
    let made = faces_from_polygons(&[tri.to_vec()], Some(what))?;
    let up = triangles_of(&made).next().is_some_and(|t| tri_normal(&t)[2] > 0.0);
    Ok(if up { reverse_facing(&made) } else { made })
}

/// `AddRoom` on a design.
pub fn add_room(d: &Arc<Design>, spec: Result<&RoomSpec, &SohError>, opts: &RoomOptions) -> Result<InTurnResult, SohError> {
    let what = ADD_WHAT;
    if opts.name.as_deref() == Some("") {
        return Err(SohError::new(format!("{what}: name must be non-empty text")));
    }
    let light = choice("light", opts.light.map(RoomOptionsLight::name).or(opts.lighting.as_deref()), what)?;
    if let (Some(a), Some(b)) = (opts.light, &opts.lighting) {
        if choice("light", Some(b), what)? != light {
            let q = |s: &str| quoted(Some(&Value::Str(s.to_owned())));
            return Err(SohError::new(format!("{what}: light {} and lighting {} disagree; give one", q(a.name()), q(b))));
        }
    }
    let gravity = choice("gravity", opts.gravity.as_deref(), what)?;
    let faces = room_faces(&prism_of(spec.map_err(Clone::clone)?, what)?, what)?;
    let mut lit = JsMap::new();
    if let Some(x) = light {
        lit.set("light".to_owned(), SettingValue::Num(x));
    }
    if let Some(x) = opts.sunlit {
        lit.set("sunlit".to_owned(), SettingValue::Bool(x));
    }
    let room = part_of_faces(d, ROOM, &faces, &lit, None)?;
    let group = opts.name.clone().unwrap_or_else(|| {
        let used = |g: &str| d.parts.iter().any(|p| group_units(p).iter().copied().eq(g.encode_utf16()));
        let first = format!("Room {}", room.id);
        std::iter::once(first.clone()).chain((2..).map(|k| format!("{first}-{k}"))).find(|g| !used(g)).unwrap_or(first)
    });
    let room = in_group(&room, &group);
    let sets = void_face_sets(&room, what)?;
    let set = gravity.map_or_else(JsMap::new, |g| settings([("gravity", SettingValue::Num(g))]));
    // walls: 'none' keeps the void made from the full room and swaps the Room part's faces for the light triangle.
    let kept = if opts.walls.is_some() { part_of_faces(d, ROOM, &light_triangle(&faces, what)?, &lit, Some(&group))? } else { room };
    let r = InTurnResult::start(d).step(|d| add_part(d, &kept))?;
    sets.iter().try_fold(r, |r, vf| r.step(|d| add_part(d, &part_of_faces(d, ROOM_VOID, vf, &set, Some(&group))?)))
}

fn room_part(d: &Arc<Design>, room_id: PartId, what: &str) -> Result<Arc<Part>, SohError> {
    match d.parts.held(room_id) {
        None => Err(SohError::new(format!("{what}: there is no part {room_id}"))),
        Some(p) if p.ty != ROOM => Err(SohError::new(format!("{what}: part {room_id} is not a Room (type {})", p.ty))),
        Some(p) => Ok(p.clone()),
    }
}

/// A mesh's lowest and highest corner, along the up that every room has (a room's floor is level: shape_of).
fn heights(m: &Mesh) -> (f64, f64) {
    m.shape.pos.view().iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (js_min(lo, p[2]), js_max(hi, p[2])))
}

/// Whether a void takes up some of the height between a room's floor and its highest ceiling; one that only touches it is
/// the next deck's. (The TypeScript core looks from above only, and took the void of the room over or under.)
fn at_height(void: &Mesh, floor: f64, top: f64) -> bool {
    let (lo, hi) = heights(void);
    lo < top - 1e-6 && hi > floor + 1e-6
}

/// The voids under the name of a room whose shape can't be read (a light part alone, say): of the rooms of that name, each
/// void is with the one that has its floor nearest under the void's middle. A void under all of them is with the lowest.
fn voids_by_floor(d: &Design, room: &Part) -> Vec<Arc<Part>> {
    let floor = |p: &Part| list_mesh(p).map_or(f64::NEG_INFINITY, |m| heights(m).0);
    let floors: Vec<f64> = d.parts.iter().filter(|p| p.ty == ROOM && p.header.group == room.header.group).map(|p| floor(p)).collect();
    let lowest = floors.iter().copied().fold(f64::INFINITY, js_min);
    let is_with = |v: &Part| {
        let Some(m) = list_mesh(v).filter(|m| m.corners_len() > 0) else { return true };
        let (lo, hi) = heights(m);
        let under = floors.iter().copied().filter(|f| *f <= (lo + hi) / 2.0).fold(lowest, js_max);
        floor(room) == under
    };
    d.parts.iter().filter(|v| shares_group(v, room) && is_with(v)).cloned().collect()
}

/// The room's own room voids, lowest id first: untied room voids (tied to no door or landing-gear state) that are
/// - under its group name, at its height (`at_height`: a room of the same name on another deck keeps its own), with any
///   corner, or their middle (the mean of their corners), over its floor: an old single void over an L, its middle in the
///   notch, is found by its corners; or
/// - under no group name, and wholly inside the room: every corner over its floor or on its outline, and between its floor
///   and its highest ceiling.
///
/// A doorway void, tied to its door, is not one.
fn room_voids(d: &Arc<Design>, room: &Part, s: &RoomShape) -> Vec<Arc<Part>> {
    let on_outline = |q: &Vec2| sides(&s.footprint).any(|(a, b)| seg_gap(q, a, b) <= 1e-6);
    let top = s.ceiling.iter().flatten().fold(f64::NEG_INFINITY, |m, p| js_max(m, p[2]));
    let own = |v: &Part| {
        let Some(m) = list_mesh(v).filter(|_| v.ty == ROOM_VOID && !is_tied(v)) else { return false };
        let ps = m.shape.pos.view();
        let g = group_units(v);
        if !g.is_empty() && g == group_units(room) {
            if m.corners_len() == 0 {
                return true;
            }
            let n = m.corners_len() as f64;
            let mean = |k: usize| ps.iter().fold(0.0, |t, p| t + p[k]) / n;
            return at_height(m, s.floor, top) && (in_polygon(&s.footprint, &[mean(0), mean(1)]) || ps.iter().any(|p| in_polygon(&s.footprint, &[p[0], p[1]])));
        }
        g.is_empty()
            && m.corners_len() > 0
            && ps.iter().all(|p| {
                let q = [p[0], p[1]];
                (in_polygon(&s.footprint, &q) || on_outline(&q)) && p[2] >= s.floor - 1e-6 && p[2] <= top + 1e-6
            })
    };
    let mut found: Vec<Arc<Part>> = d.parts.iter().filter(|v| own(v)).cloned().collect();
    found.sort_by_key(|v| v.id);
    found
}

/// generateRoomVoid, optionally told which void ids are the room's own (editRoom takes them from the shell as it was before
/// the edit). Without `own_ids` the voids are found against the room's current shell, as generateRoomVoid does.
fn regenerate(d: &Arc<Design>, room_id: PartId, own_ids: Option<&[PartId]>) -> Result<InTurnResult, SohError> {
    let what = format!("can't generate the void of room {room_id}");
    let room = room_part(d, room_id, &what)?;
    if group_units(&room).is_empty() {
        return Err(SohError::new(format!("{what}: the room has no group name to share with its void")));
    }
    let group = group_text(&room);
    let sets = void_face_sets(&room, &what)?;
    let found = match own_ids {
        Some(ids) => ids.iter().filter_map(|id| d.parts.held(*id).cloned()).collect(),
        None => room_voids(d, &room, &shape_of(&room, &what)?),
    };
    // Only voids under the group keep their ids; an ungrouped one is deleted, as reusing it would leave it ungrouped.
    let (own, stray): (Vec<_>, Vec<_>) = found.into_iter().partition(|v| !group_units(v).is_empty());
    let set: JsMap<String, SettingValue> = own.first().map_or_else(JsMap::new, |v| {
        ["gravity", "gravity_up"].iter().filter_map(|k| setting_of(v, k).map(|x| ((*k).to_owned(), x.clone()))).collect()
    });
    let mut r = InTurnResult::start(d);
    for (i, vf) in sets.iter().enumerate() {
        r = r.step(|d| match own.get(i) {
            Some(v) => replace_geometry(d, v.id, &void_faces(vf)?, &ReplaceGeometryOpts::default()),
            None => add_part(d, &part_of_faces(d, ROOM_VOID, vf, &set, Some(&group))?),
        })?;
    }
    own.iter().skip(sets.len()).chain(&stray).try_fold(r, |r, v| r.step(|d| delete_part(d, v.id)))
}

/// A door whose middle is within this many feet of a deleted void's faces ended in the room. A door cut in the wall has its
/// middle VOID_INSET_FT (the gap between wall and void) from those faces, so the reach is that plus a quarter foot.
const DOOR_REACH_FT: f64 = VOID_INSET_FT + 0.25;

/// Whether a part is an untied room void under this room's group name.
fn shares_group(v: &Part, room: &Part) -> bool {
    v.ty == ROOM_VOID && v.header.group == room.header.group && !is_tied(v)
}

/// The room voids under the room's group that are not `found`: left alone by an edit or delete, and named in its notes.
fn others_in_group(d: &Design, room: &Part, found: &[Arc<Part>]) -> Vec<PartId> {
    if group_units(room).is_empty() {
        return vec![];
    }
    d.parts.iter().filter(|v| shares_group(v, room) && !found.iter().any(|f| f.id == v.id)).map(|v| v.id).collect()
}

fn others_note(others: &[PartId]) -> Option<String> {
    let many = others.len() > 1;
    (!others.is_empty()).then(|| {
        format!(
            "{} {} under this room's group name but not part of its shape, and {}.",
            id_list("Room void", others),
            if many { "are" } else { "is" },
            if many { "were left as they were" } else { "was left as it was" }
        )
    })
}

/// The voids taken away beside those made anew.
fn also_removed_note(gone: &[PartId]) -> Option<String> {
    let were = if gone.len() > 1 { "were" } else { "was" };
    (!gone.is_empty()).then(|| format!("{} {were} also under this room and {were} removed.", id_list("Room void", gone)))
}

/// `EditRoom` on a design.
pub fn edit_room(d: &Arc<Design>, room_id: PartId, spec: &Result<RoomSpec, SohError>) -> Result<InTurnResult, SohError> {
    let what = format!("can't edit room {room_id}");
    let room = room_part(d, room_id, &what)?;
    if list_mesh(&room).is_some_and(|m| m.corners_len() <= 3) {
        return Err(SohError::new(format!("room {room_id} has no walls to reshape: delete it and add it again")));
    }
    if group_units(&room).is_empty() {
        return Err(SohError::new(format!("{what}: the room has no group name to share with its void")));
    }
    let faces = room_faces(&prism_of(spec.as_ref().map_err(Clone::clone)?, &what)?, &what)?;
    let own = room_voids(d, &room, &shape_of(&room, &what)?);
    let ids: Vec<PartId> = own.iter().map(|v| v.id).collect();
    let r = InTurnResult::start(d).step(|d| replace_geometry(d, room_id, &faces, &ReplaceGeometryOpts::default()))?.step(|d| {
        let r = regenerate(d, room_id, Some(&ids))?;
        Ok((r.design, r.change))
    })?;
    // One void (one per piece of an L) is regenerated; any other void of its own is deleted or replaced, and named.
    let gone: Vec<PartId> = ids.iter().copied().filter(|id| r.change.ids.as_ref().is_some_and(|i| i.removed.contains(id))).collect();
    Ok(r.with_note(also_removed_note(&gone)).with_note(others_note(&others_in_group(d, &room, &own))))
}

/// "Door 41", "Doors 41 and 42", "Doors 1, 2 and 3".
pub(crate) fn id_list(noun: &str, ids: &[PartId]) -> String {
    match ids {
        [] => format!("{noun} "),
        [one] => format!("{noun} {one}"),
        [first @ .., last] => format!("{noun}s {} and {last}", first.iter().map(PartId::to_string).collect::<Vec<_>>().join(", ")),
    }
}

/// Where a door stands: the mean of its Closed state's corners (the others move away from the opening), else of every
/// state's.
fn door_middle(p: &Part) -> Option<Vec3> {
    let PartBody::State(s) = &p.body else { return None };
    let closed = |m: &crate::format::parts::StateMesh| m.state == StateId(0);
    let has_closed = s.meshes.iter().any(|m| closed(m) && m.mesh.faces() > 0);
    let stand = || s.meshes.iter().filter(|m| !has_closed || closed(m)).flat_map(|m| m.mesh.shape.pos.view().iter());
    let n = stand().count();
    (n > 0).then(|| std::array::from_fn(|i| stand().fold(0.0, |t, q| t + q[i]) / n as f64))
}

/// `DeleteRoom` on a design. The notes also name the doors and walk paths left with an end in a deleted void: a walk path
/// with an end inside one, a door whose middle is within DOOR_REACH_FT of one of its faces (the wall it stands in).
pub fn delete_room(d: &Arc<Design>, room_id: PartId) -> Result<InTurnResult, SohError> {
    let what = format!("can't delete room {room_id}");
    let room = room_part(d, room_id, &what)?;
    let (found, others) = match shape_of(&room, &what) {
        Ok(s) => {
            let found = room_voids(d, &room, &s);
            let others = others_in_group(d, &room, &found);
            (found, others)
        }
        Err(e) if group_units(&room).is_empty() => return Err(e),
        Err(_) => {
            let found = voids_by_floor(d, &room);
            let others = others_in_group(d, &room, &found);
            (found, others)
        }
    };
    let r = InTurnResult::start(d).step(|d| delete_part(d, room_id))?;
    let r = found.iter().try_fold(r, |r, v| r.step(|d| delete_part(d, v.id)))?;
    let near = |p: &Vec3| found.iter().flat_map(|v| v.meshes()).any(|m| triangles_of(m).any(|[a, b, c]| point_tri_gap(p, &a, &b, &c) <= DOOR_REACH_FT));
    let doors: Vec<PartId> = d.parts.iter().filter(|p| p.ty == DOOR && p.kind() == PartKind::State && door_middle(p).is_some_and(|c| near(&c))).map(|p| p.id).collect();
    let mut walks = vec![];
    for p in d.parts.iter().filter(|p| p.ty == PATH_WALK) {
        let mut inside = false;
        for e in path_ends(p).into_iter().flatten() {
            for v in &found {
                inside = inside || is_inside_void(d, v, e, flight_state())?;
            }
        }
        if inside {
            walks.push(p.id);
        }
    }
    let r = r.with_note(removed_note(&found));
    let others = others_note(&others);
    if doors.is_empty() && walks.is_empty() {
        return Ok(r.with_note(others));
    }
    let mut parts = vec![];
    if !doors.is_empty() {
        parts.push(id_list("Door", &doors));
    }
    if !walks.is_empty() {
        parts.push(id_list(if doors.is_empty() { "Walk path" } else { "walk path" }, &walks));
    }
    let left = if doors.len() + walks.len() > 1 { "were left as they were" } else { "was left as it was" };
    Ok(r.with_note(Some(format!("{} ended in this room and {left}.", parts.join(" and ")))).with_note(others))
}

/// "Removed room voids 12 and 14 (Cargo).": the voids a delete took, by group; None when there were none.
fn removed_note(found: &[Arc<Part>]) -> Option<String> {
    if found.is_empty() {
        return None;
    }
    let groups: JsSet<&[u16]> = found.iter().map(|v| group_units(v)).collect();
    let parts: Vec<String> = groups
        .iter()
        .map(|g| {
            let ids: Vec<PartId> = found.iter().filter(|v| group_units(v) == *g).map(|v| v.id).collect();
            let list = id_list("room void", &ids);
            if g.is_empty() { list } else { format!("{list} ({})", String::from_utf16_lossy(g)) }
        })
        .collect();
    Some(format!("Removed {}.", parts.join(" and ")))
}

/// Distance from a point to a triangle (closest point on it; Ericson, Real-Time Collision Detection 5.1.5), rounded as
/// this file's own in the TypeScript core, which is not walls.ts's.
fn point_tri_gap(p: &Vec3, a: &Vec3, b: &Vec3, c: &Vec3) -> f64 {
    let (ab, ac, ap, bp, cp) = (sub(b, a), sub(c, a), sub(p, a), sub(p, b), sub(p, c));
    let (d1, d2, d3, d4, d5, d6) = (dot(&ab, &ap), dot(&ac, &ap), dot(&ab, &bp), dot(&ac, &bp), dot(&ab, &cp), dot(&ac, &cp));
    let (vc, vb, va) = (d1 * d4 - d3 * d2, d5 * d2 - d1 * d6, d3 * d6 - d5 * d4);
    let q = if d1 <= 0.0 && d2 <= 0.0 {
        *a
    } else if d3 >= 0.0 && d4 <= d3 {
        *b
    } else if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        add_scaled(a, &ab, d1 / (d1 - d3))
    } else if d6 >= 0.0 && d5 <= d6 {
        *c
    } else if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        add_scaled(a, &ac, d2 / (d2 - d6))
    } else if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        add_scaled(b, &sub(c, b), (d4 - d3) / (d4 - d3 + (d5 - d6)))
    } else {
        let den = 1.0 / (va + vb + vc);
        add_scaled(&add_scaled(a, &ab, vb * den), &ac, vc * den)
    };
    crate::vec3::length_hypot(&sub(p, &q))
}

/// A face's first corner and its first triangle's normal, when it stands upright.
fn upright(m: &Mesh, face: u32) -> Option<(Vec3, Vec3)> {
    let [a, b, c] = m.shape.pos.view().tris_of(m.tris(face)).next()?;
    let n = tri_normal(&[*a, *b, *c]);
    (n[2].abs() <= WALL_Z && (n[0] != 0.0 || n[1] != 0.0)).then_some((*a, n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::design::DesignType;
    use crate::format::new_design::new_design;

    /// Two rooms of one name, one over the other: the design, then each room with its void.
    fn decks(walls: Option<RoomOptionsWalls>) -> (Arc<Design>, [(PartId, PartId); 2]) {
        let o = RoomOptions { name: Some("Corridor".to_owned()), walls, ..Default::default() };
        let mut d = new_design(DesignType::Spacecraft, None).unwrap();
        let made = [0.0, 10.0].map(|z| {
            d = add_room(&d, Ok(&RoomSpec::Box { min: [0.0, 0.0, z], max: [20.0, 12.0, z + 9.0] }), &o).unwrap().design;
            let new = |ty: u8| d.parts.iter().filter(|p| p.ty == ty).map(|p| p.id).max().unwrap();
            (new(ROOM), new(ROOM_VOID))
        });
        (d, made)
    }
    fn mesh(d: &Design, id: PartId) -> Arc<Mesh> {
        list_mesh(d.parts.held(id).unwrap()).unwrap().clone()
    }

    #[test]
    fn a_room_leaves_the_void_of_its_namesake_on_another_deck() {
        let (d, made) = decks(None);
        for (i, (room, void)) in made.into_iter().enumerate() {
            let (other_room, other) = made[1 - i];
            let was = mesh(&d, other);
            assert_eq!(room_voids_of(&d, room).unwrap().iter().map(|v| v.id).collect::<Vec<_>>(), [void]);
            let z = i as f64 * 10.0;
            let spec = Ok(RoomSpec::Box { min: [0.0, 0.0, z], max: [16.0, 12.0, z + 9.0] });
            let edited = edit_room(&d, room, &spec).unwrap();
            for after in [&generate_room_void(&d, room).unwrap().0, &edited.design, &delete_room(&d, room).unwrap().design] {
                assert!(Arc::ptr_eq(&mesh(after, other), &was) && after.parts.held(other_room).is_some());
            }
            assert_eq!(heights(&mesh(&edited.design, void)), heights(&mesh(&d, void)));
            assert!(delete_room(&d, room).unwrap().design.parts.held(void).is_none());
        }
    }

    #[test]
    fn a_room_of_its_light_part_alone_takes_its_own_void_with_it() {
        let (d, made) = decks(Some(RoomOptionsWalls::None));
        for (i, (room, void)) in made.into_iter().enumerate() {
            let after = delete_room(&d, room).unwrap().design;
            assert!(after.parts.held(void).is_none() && after.parts.held(made[1 - i].1).is_some());
        }
    }

    #[test]
    fn a_new_void_says_which_old_ones_it_took_away() {
        let (d, [(room, void), _]) = decks(None);
        let second = part_of_faces(&d, ROOM_VOID, &mesh(&d, void), &JsMap::new(), Some("Corridor")).unwrap();
        let d = add_part(&d, &second).unwrap().0;
        let (after, told) = generate_room_void(&d, room).unwrap();
        assert!(after.parts.held(second.id).is_none());
        assert!(told.notes.contains(&format!("Room void {} was also under this room and was removed.", second.id)), "{:?}", told.notes);
    }
}
