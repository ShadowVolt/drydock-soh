// SPDX-License-Identifier: MIT
//! Arranging what stands in a room (the I2 plan's Task 1): put on a surface, in a row or a ring, mirrored, lined up, spaced evenly. The
//! rules are Drydock's own. contact.rs has the geometry; this says what goes together, which way is up, and keeps the records right.
//!
//! What a caller names brings its whole set along (`whole_set`), and a set moves as one and is never scaled. Places are in the ship;
//! directions are in the frame named, the room's where nothing was said.

use super::contact::{axes, face_of, hit, kind_of, level, nearest, rest, Body, Kind, Spot, Tri};
use super::contents::{owners, own_parts, Owners, RoomSpace};
use super::dim_fixes::{is_glass, panes, plain_part};
use super::extent::{middle_of, refuse, turned};
use super::given::{needed, only_fields, RoomRef};
use super::make::{remake, Remake};
use super::runs::run_surfaces;
use super::shape::{pieces_hold, pieces_of};
use super::solids::{keep_solid, solidity_of, Solidity};
use super::surfaces::piece_surfaces;
use super::work::Work;
use crate::api::plain::{self, must_be};
use crate::build::crew_spots::gravity_up_at;
use crate::build::path_frames::col;
use crate::build::hull::array::{checked_array, ArraySpec, ArraySpecLine, ArraySpecRadial};
use crate::build::kit::{check_copied, check_part_room, triangles_in, with_added, NewIds};
use crate::build::paste::{ties_of, with_ties, ONE_PER_DESIGN};
use crate::build::place_props::{first_free, placed_record, put_placed_props, unused_placed};
use crate::build::rooms::{group_units, settings};
use crate::build::station_sets::station_sets;
use crate::checks::geometry_checks::operator_loc;
use crate::companion::doors::{door_record_of, with_door_record};
use crate::companion::drop::link_part_ids;
use crate::companion::links::MovedWhole;
use crate::companion::placed_props::{foot_of, placed_of, placed_props_of};
use crate::companion::prop_library::prop_of_part;
use crate::companion::{Axis, Companion, DoorRecord, PlacedPart, PlacedProp, RoomRecord, RoomSurfaces, RoomUse, Space, StationSet, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::*;
use crate::format::parts::{Part, PartBody, PartHeader, PartId};
use crate::geometry::rasterise::mesh_tris;
use crate::geometry::voids::is_inside_stored_faces;
use crate::given::AxisOrDirection;
use crate::js::json::Map;
use crate::js::jsnum::to_js_string;
use crate::js::map::JsMap;
use crate::model::args::{field, in_front, read_field, FromValue};
use crate::model::body_common::describe_part;
use crate::model::change::ChangeEvent;
use crate::model::commands::{check_part_round_trip, copy_part_as, faces_of, replace_parts, set_part_settings};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::index::Box3;
use crate::model::mat4::{apply_point, identity, invert_affine, multiply, translation, Mat4};
use crate::model::settings::{setting_of, SettingValue, CHOICES};
use crate::planned::Makers;
use crate::vec3::{add_scaled, box_of, cross, dot, length, scale, sub, Bounds, Vec3};
use crate::wire::Value;
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("placeOn", |a, _| Ok(Arc::new(PlaceOn { ids: a.ids(0)?, on: a.typed(1, "placeOn: on")?, opts: a.typed_or_default(2, "placeOn: opts")? })));
    makers.own("arrayContents", |a, _| Ok(Arc::new(ArrayContents { ids: a.ids(0)?, spec: a.typed(1, "arrayContents: spec")? })));
    makers.own("mirrorContents", |a, _| Ok(Arc::new(MirrorContents { ids: a.ids(0)?, plane: a.typed(1, "mirrorContents: plane")? })));
    makers.own("alignContents", |a, _| {
        let frame = a.typed_or_none(4, "alignContents: frame")?.unwrap_or(Frame::Room);
        Ok(Arc::new(AlignContents { ids: a.ids(0)?, axis: a.typed(1, "alignContents: axis")?, to: a.typed(2, "alignContents: to")?, stays: a.typed_or_none(3, "alignContents: ref")?, frame }))
    });
    makers.own("spaceContents", |a, _| Ok(Arc::new(SpaceContents { ids: a.ids(0)?, axis: a.typed(1, "spaceContents: axis")?, opts: a.typed_or_default(2, "spaceContents: opts")? })));
}

// ------------------------------------------------------------------ what a caller gives

/// A surface to put things on or run a row along.
#[derive(Clone, PartialEq, Debug)]
pub enum Surface {
    /// A place on a face of a part: the middle of the base goes there.
    Face { part: PartId, face: u32, at: Vec3 },
    /// A room's "floor" under the thing, its "ceiling" over it, or the nearest place of a wall by its key, such as "p1.3". With `at` it is the
    /// place under, over or nearest that instead: where the pointer is on a wall that isn't drawn.
    Side { room: RoomRef, side: Text, at: Option<Vec3> },
}

impl FromValue for Surface {
    fn from_value(v: &Value, place: &str) -> Result<Surface, SohError> {
        let m = plain::object(v, place)?;
        if field(m, "room").is_some() {
            only_fields(m, &["room", "side", "at"], place)?;
            return Ok(Surface::Side { room: needed(m, "room", place)?, side: needed(m, "side", place)?, at: read_field(m, "at", place)? });
        }
        only_fields(m, &["part", "face", "at"], place)?;
        Ok(Surface::Face { part: needed(m, "part", place)?, face: needed(m, "face", place)?, at: needed(m, "at", place)? })
    }
}

named! {
    /// Whose axes a direction is along.
    pub enum Frame { Room = "room", Ship = "ship" }
}
named! {
    pub enum AxisName { X = "x", Y = "y", Z = "z" }
}
named! {
    pub enum AlignTo { Min = "min", Mid = "mid", Max = "max" }
}
by_name!(Frame, AxisName, AlignTo);

bag! {
    #[derive(Default)]
    pub struct PlaceOnOpts {
        may {
            /// Move it there and turn nothing.
            keep_turn: bool = "keepTurn",
        }
    }
}

bag! {
    #[derive(Default)]
    pub struct SpaceOpts {
        may { gap_ft: f64 = "gapFt", frame: Frame = "frame" }
    }
}

/// A row or a ring, as arrayPart has them, with whose axes its directions are along and the wall a row runs along.
#[derive(Clone)]
pub struct ContentsArray {
    pub spec: ArraySpec,
    pub frame: Frame,
    pub along: Option<Surface>,
}

impl FromValue for ContentsArray {
    fn from_value(v: &Value, place: &str) -> Result<ContentsArray, SohError> {
        let m = plain::object(v, place)?;
        only_fields(m, &["line", "radial", "frame", "along"], place)?;
        let mut form = Map::new();
        for k in ["line", "radial"] {
            if let Some(x) = field(m, k) {
                let mut x = x.clone();
                // A ring turns about the room's up unless it says otherwise.
                if let (Value::Obj(o), "radial") = (&mut x, k) {
                    if field(o, "axis").is_none() {
                        o.insert("axis".to_owned(), Value::Str("z".into()));
                    }
                }
                form.insert(k.to_owned(), x);
            }
        }
        let out = ContentsArray { spec: ArraySpec::from_value(&Value::Obj(form), place)?, frame: read_field(m, "frame", place)?.unwrap_or(Frame::Room), along: read_field(m, "along", place)? };
        match &out.spec {
            ArraySpec::Radial { .. } if out.along.is_some() => Err(SohError::new(format!("{place}: only a row runs along a wall, not a ring"))),
            ArraySpec::Radial { radial } if radial.through.is_none() => Err(SohError::new(format!("{place}: say where the middle of the ring is: through"))),
            _ => Ok(out),
        }
    }
}

/// The plane a set is flipped across.
#[derive(Clone)]
pub enum MirrorPlane {
    At { at: Vec3, normal: Vec3 },
    /// Through the middle of a room, square to one of its own axes.
    Room { room: RoomRef, axis: AxisName },
}

impl FromValue for MirrorPlane {
    fn from_value(v: &Value, place: &str) -> Result<MirrorPlane, SohError> {
        let m = plain::object(v, place)?;
        if field(m, "room").is_some() {
            only_fields(m, &["room", "axis"], place)?;
            let axis = needed(m, "axis", place)?;
            if axis == AxisName::Z {
                return Err(must_be(&format!("{place}.axis"), "'x' or 'y'"));
            }
            return Ok(MirrorPlane::Room { room: needed(m, "room", place)?, axis });
        }
        only_fields(m, &["at", "normal"], place)?;
        let normal: Vec3 = needed(m, "normal", place)?;
        if length(&normal) < 1e-9 {
            return Err(must_be(&format!("{place}.normal"), "a direction, not all zeros"));
        }
        Ok(MirrorPlane::At { at: needed(m, "at", place)?, normal })
    }
}

/// Puts a set on a surface, standing, hanging or by its back as the surface asks.
#[derive(Clone)]
pub struct PlaceOn {
    pub ids: Vec<PartId>,
    pub on: Surface,
    pub opts: PlaceOnOpts,
}

/// Copies of a set in a row or a ring; the first is the set itself.
#[derive(Clone)]
pub struct ArrayContents {
    pub ids: Vec<PartId>,
    pub spec: ContentsArray,
}

/// Flips a set across a plane.
#[derive(Clone)]
pub struct MirrorContents {
    pub ids: Vec<PartId>,
    pub plane: MirrorPlane,
}

/// Lines things up with the one that stays: `stays`, or the first.
#[derive(Clone)]
pub struct AlignContents {
    pub ids: Vec<PartId>,
    pub axis: AxisName,
    pub to: AlignTo,
    pub stays: Option<PartId>,
    pub frame: Frame,
}

/// Makes the gaps between things equal. Those at the two ends stay, or with a gap given, the first named.
#[derive(Clone)]
pub struct SpaceContents {
    pub ids: Vec<PartId>,
    pub axis: AxisName,
    pub opts: SpaceOpts,
}

// ------------------------------------------------------------------ what goes together

/// The parts that go with some: a prop's parts, a station's set, what is attached to any of them. By id. The furniture of a placed copy of a
/// saved room is no such set: it stands in its room, a piece by itself. A room's walls and hidden parts, and
/// those of joints, are no contents: naming one is refused, and none comes along.
pub fn whole_set(d: &Arc<Design>, c: &Arc<Companion>, ids: &[PartId]) -> Result<Vec<PartId>, SohError> {
    if ids.is_empty() {
        return refuse("name the parts to arrange");
    }
    let entry = c.rooms.clone().unwrap_or_default();
    let walls = |id: PartId| entry.rooms.values().find(|r| own_parts(r).contains(&id)).map(|r| r.name.to_string());
    let of_link = |id: PartId| entry.links.values().any(|l| link_part_ids(l).any(|x| x == id));
    for id in ids {
        let Some(p) = d.parts.held(*id) else { return refuse(format!("there is no part {id} in this ship")) };
        if let Some(room) = walls(*id) {
            return refuse(format!("{} is part of {room} itself, not something that stands in it. Move or change the room instead", describe_part(p)));
        }
        if of_link(*id) {
            return refuse(format!("{} belongs to a connection between rooms. Move the connection instead", describe_part(p)));
        }
    }
    let kept: HashSet<PartId> = entry.rooms.values().flat_map(|r| own_parts(r)).chain(entry.links.values().flat_map(|l| link_part_ids(l).collect::<Vec<_>>())).collect();
    let sets = station_sets(d, Some(c))?.sets;
    let props = placed_props_of(c);
    let mut all: BTreeSet<PartId> = ids.iter().copied().collect();
    loop {
        let before = all.len();
        for pp in props.placed.values().filter(|pp| pp.room.is_none()) {
            if !pp.parts.iter().any(|x| all.contains(&x.id)) {
                continue;
            }
            if let Some(x) = pp.parts.iter().find(|x| kept.contains(&x.id)) {
                return refuse(format!("part {} of the same prop is part of a room itself. Move or change the room instead", x.id));
            }
            all.extend(pp.parts.iter().map(|x| x.id));
        }
        for s in sets.iter().filter(|s| all.contains(&s.station)).collect::<Vec<_>>() {
            all.extend(&s.members);
        }
        let hung: Vec<PartId> = entry.rooms.values().flat_map(|r| &r.uses).filter(|u| all.contains(&u.to)).map(|u| u.part).collect();
        all.extend(hung);
        // A window and its inner side, where that has a light of its own.
        for (a, b) in panes(c).filter(|(a, b)| all.contains(a) || all.contains(b)).collect::<Vec<_>>() {
            all.extend([a, b]);
        }
        all.retain(|id| !kept.contains(id) && d.parts.held(*id).is_some());
        if all.len() == before {
            return Ok(all.into_iter().collect());
        }
    }
}

/// The things a caller's list names, each a whole set, in its order. Two that go together anyway are one.
fn things(d: &Arc<Design>, c: &Arc<Companion>, ids: &[PartId]) -> Result<Vec<Vec<PartId>>, SohError> {
    let mut out: Vec<Vec<PartId>> = vec![];
    for id in ids {
        if out.iter().any(|s| s.contains(id)) {
            continue;
        }
        let mut set = whole_set(d, c, &[*id])?;
        // One that brings some before it along takes their place in the order.
        match out.iter().position(|s| s.iter().any(|x| set.contains(x))) {
            Some(at) => {
                let (apart, joined): (Vec<_>, Vec<_>) = out.into_iter().partition(|s| !s.iter().any(|x| set.contains(x)));
                set.extend(joined.into_iter().flatten());
                set.sort_unstable();
                set.dedup();
                out = apart;
                out.insert(at.min(out.len()), set);
            }
            None => out.push(set),
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ how a set looks to the geometry

/// Parts nobody sees aboard: marks, voids, barriers, paths.
fn unseen(ty: u8) -> bool {
    matches!(ty, DOOR_JIG | WINDOW_JIG | CONSOLE_COMMAND..=CONSOLE_TRANSPORTER | ENVIRONMENT_VOID | CAMERA | TROOP_POST..=BERTH_TROOP | CONTRAIL_EMITTER | POD_BAY..=LIGHT_BULB | DECAL_JIG..=PATH_LADDER | WATER_VEHICLE_PARKING_SPOT..=SITE | FENCE..=SPACECRAFT_PARKING_SPOT | BUILD_ZONE..=OLD_PLAN)
}

#[derive(Default)]
struct Look {
    points: Vec<Vec3>,
    tris: Vec<Tri>,
    back: Option<Vec3>,
    /// Where someone at a station with nothing round it has their feet.
    feet: Vec<Vec3>,
}

/// What a set takes up: the parts one sees that have a body; for a set of screens and marks alone, those.
fn look_of(d: &Arc<Design>, ids: &[PartId]) -> Result<Look, SohError> {
    let parts: Vec<&Arc<Part>> = ids.iter().filter_map(|id| d.parts.held(*id)).collect();
    let is_quad = |p: &Part| matches!(p.body, PartBody::Quad { .. });
    let has_body = parts.iter().any(|p| !unseen(p.ty) && !is_quad(p));
    let mut out = Look::default();
    let mut screens: Vec3 = [0.0; 3];
    let mut area = 0.0;
    for p in &parts {
        let tris: Vec<Tri> = p.meshes().flat_map(|m| mesh_tris(m).collect::<Vec<_>>()).collect();
        // A deck of cards or a rug is flat too: only what someone looks at tells front from back.
        if matches!(p.ty, STATUS_ALERT..=CONSOLE_TRANSPORTER | STATUS_WORLD_MAP | PANEL_CAPACITOR | STATION_DESIGNER) {
            for (n, a) in tris.iter().filter_map(face_of) {
                screens = add_scaled(&screens, &n, a);
                area += a;
            }
        }
        if !has_body {
            out.feet.extend(operator_loc(p)?);
        }
        if !has_body || !unseen(p.ty) {
            out.points.extend(tris.iter().flatten());
            out.tris.extend(tris);
        }
    }
    out.back = (area > 0.0).then(|| scale(&screens, -1.0 / area));
    Ok(out)
}

/// The points that say what a set takes up: of what one sees of it, else where its people have their feet, else where it is.
pub(super) fn points_of(d: &Arc<Design>, ids: &[PartId]) -> Result<Vec<Vec3>, SohError> {
    let look = look_of(d, ids)?;
    if !look.points.is_empty() {
        return Ok(look.points);
    }
    if !look.feet.is_empty() {
        return Ok(look.feet);
    }
    Ok(ids.iter().filter_map(|id| d.parts.held(*id)).map(|p| super::contents::reference_point(d, p)).collect::<Result<Vec<_>, _>>()?.into_iter().flatten().collect())
}

/// The frame a set says it stands by: the foot of the prop it is, a library's own or a placed copy. None for a set with more in it, since
/// the foot then says nothing of what is lowest.
fn stated_foot(c: &Arc<Companion>, set: &[PartId]) -> Option<Mat4> {
    let foot = foot_of(c, *set.first()?)?;
    let of = |id: PartId| prop_of_part(c, id).map(|p| (true, p.key)).or_else(|| placed_of(c, id).map(|p| (false, p.key)));
    let first = of(set[0])?;
    set.iter().all(|id| of(*id).as_ref() == Some(&first) || is_glass(c, *id)).then_some(foot)
}

// ------------------------------------------------------------------ which way is up

/// The up people have at a place: that of the walked part of the room that holds it, or is nearest where none does (a wall stands a
/// little outside); by the record's rule in a room nobody walks in; and in no room as the game finds it.
pub fn up_at(d: &Arc<Design>, c: &Arc<Companion>, room: Option<&Text>, at: &Vec3) -> Result<Vec3, SohError> {
    let Some(r) = room.and_then(|k| c.rooms.as_ref()?.rooms.get(k)) else { return gravity_up_at(d, at) };
    let own = col(&r.frame, 2);
    // The game's gravity up. A weightless part pulls no way, so there the room's own floor says.
    let up_of = |p: &Part| match (setting_of(p, "gravity_up"), setting_of(p, "gravity")) {
        (_, Some(SettingValue::Num(g))) if CHOICES.iter().find(|x| x.0 == "gravity").and_then(|x| x.1.get(*g as usize)) == Some(&"Zero") => own,
        (Some(SettingValue::Vec3(u)), _) if length(u) > 1e-6 => scale(u, 1.0 / length(u)),
        _ => [0.0, 0.0, 1.0],
    };
    let walked: Vec<(&Arc<Part>, Vec3)> = super::paths::walked_ids(r).iter().filter_map(|id| d.parts.held(*id)).filter(|p| p.meshes().next().is_some()).map(|p| (p, up_of(p))).collect();
    // The page asks at each move of the pointer, and in most rooms up is one way: then it doesn't matter which part is nearest.
    let one = walked.first().map(|x| x.1).filter(|u| walked.iter().all(|x| x.1 == *u));
    let mut best: Option<(f64, Vec3)> = None;
    for (p, up) in walked.iter().filter(|_| one.is_none()) {
        for m in p.meshes() {
            let far = if is_inside_stored_faces(m, at) { -1.0 } else { nearest(&mesh_tris(m).collect::<Vec<_>>(), at).map_or(f64::INFINITY, |s| length(&sub(&s.at, at))) };
            if best.is_none_or(|b| far < b.0) {
                best = Some((far, *up));
            }
        }
    }
    let up = match one.or(best.map(|b| b.1)) {
        Some(up) => up,
        None => {
            let q = apply_point(&invert_affine(&r.frame)?, at);
            let over = |l: &Vec<Text>| pieces_hold(&pieces_of(&r.seen).iter().filter(|p| l.contains(&p.id)).cloned().collect::<Vec<_>>(), &q);
            let area = r.gravity.iter().find(|g| g.pieces.as_ref().is_some_and(over)).or_else(|| r.gravity.iter().find(|g| g.pieces.is_none()));
            area.and_then(|g| super::gravity::down_at(&g.down, &[0.0, 0.0, 1.0], &q)).map_or(own, |v| turned(&r.frame, &scale(&v, -1.0)))
        }
    };
    // The room's own but for rounding is exactly that.
    Ok(if length(&sub(&up, &own)) < 1e-6 { own } else { up })
}

/// `up_at` for a room as a caller names it: one that Drydock doesn't keep has what the game finds at the place, as no room at all has.
pub fn up_there(d: &Arc<Design>, c: &Arc<Companion>, room: Option<&RoomRef>, at: &Vec3) -> Result<Vec3, SohError> {
    let key = room.and_then(|r| super::work::room_key(c, r).ok());
    up_at(d, c, key.as_ref(), at)
}

/// The three axes directions are given along, at a place.
fn axes_at(d: &Arc<Design>, c: &Arc<Companion>, room: Option<&Text>, at: &Vec3, frame: Frame) -> Result<[Vec3; 3], SohError> {
    let ship = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    if frame == Frame::Ship {
        return Ok(ship);
    }
    let up = up_at(d, c, room, at)?;
    let Some(r) = room.and_then(|k| c.rooms.as_ref()?.rooms.get(k)) else { return Ok(if up == ship[2] { ship } else { axes(&up, &ship[0]) }) };
    let own: [Vec3; 3] = std::array::from_fn(|k| col(&r.frame, k));
    if up == own[2] {
        return Ok(own);
    }
    // Where the room's x is upright, y says which way it lies.
    Ok(if dot(&own[0], &up).abs() < 0.9 { axes(&up, &own[0]) } else { axes(&up, &cross(&own[1], &up)) })
}

// ------------------------------------------------------------------ surfaces

/// A room's side, in the ship, facing into the room.
fn side_faces(d: &Arc<Design>, r: &Arc<RoomRecord>, side: &Text) -> Result<Vec<Tri>, SohError> {
    let name = side.to_string();
    let name = name.strip_prefix("wall ").unwrap_or(&name);
    let (floor, ceiling) = (name == "floor", name == "ceiling");
    let on = RoomSurfaces { floor, walls: !floor && !ceiling, ceiling };
    let drawn = match &r.seen {
        Space::Run(run) => run_surfaces(run, &on)?,
        Space::Pieces(l) => piece_surfaces(l, &on)?,
        Space::Body(b) => super::body_room::body_surfaces(r, b, &on)?,
        // A model's floor is what of it faces up; its walls have no names.
        Space::Parts(ids) | Space::Hull { ids, .. } | Space::Fit { of: ids, .. } | Space::Filled { of: ids, .. } => {
            if on.walls {
                return refuse(format!("the walls of {} are a model and have no keys. Name a face of it instead", r.name));
            }
            let up = col(&r.frame, 2);
            let want = if floor { Kind::Floor } else { Kind::Ceiling };
            let faces = |t: &Tri| face_of(t).is_some_and(|(n, _)| kind_of(&n, &up) == want);
            return Ok(ids.iter().filter_map(|id| d.parts.held(*id)).flat_map(|p| p.meshes().flat_map(|m| mesh_tris(m).collect::<Vec<_>>()).collect::<Vec<_>>()).filter(faces).collect());
        }
    };
    let mut out = vec![];
    for (key, faces) in drawn.of.iter() {
        if on.walls && key.strip_prefix("wall ") != Some(name) {
            continue;
        }
        let pos = drawn.faces.shape.pos.view();
        out.extend(faces.iter().flat_map(|f| pos.tris_of(drawn.faces.tris(*f)).map(|t| t.map(|p| apply_point(&r.frame, p)))));
    }
    if out.is_empty() && on.walls {
        return refuse(format!("{} has no side {side}; a side is \"floor\", \"ceiling\" or a wall's key, such as \"p1.2\"", r.name));
    }
    Ok(out)
}

/// One side of a room, as `Surface::Side` names it: its triangles in the ship, right-handed as one sees them from inside the room.
pub struct SideTris {
    pub side: String,
    pub tris: Vec<Tri>,
}

/// Every side of a room by its record, whether it is drawn or not, before anything is cut from it. None for a room of a model or of the hull's inside, whose sides are parts.
pub fn room_sides(r: &RoomRecord) -> Result<Vec<SideTris>, SohError> {
    let on = RoomSurfaces { floor: true, walls: true, ceiling: true };
    let drawn = match &r.seen {
        Space::Run(run) => run_surfaces(run, &on)?,
        Space::Pieces(l) | Space::Fit { pieces: l, .. } => piece_surfaces(l, &on)?,
        Space::Body(b) => super::body_room::body_surfaces(r, b, &on)?,
        Space::Parts(_) | Space::Hull { .. } | Space::Filled { .. } => return Ok(vec![]),
    };
    let pos = drawn.faces.shape.pos.view();
    let side = |key: &str| match key.split_once(' ') {
        Some(("wall", w)) => w.to_owned(),
        Some((level, _)) => level.to_owned(),
        None => key.to_owned(),
    };
    // Stored clockwise as one looks at their front (contact.rs `face_of`).
    let seen = |t: [&Vec3; 3]| [t[0], t[2], t[1]].map(|p| apply_point(&r.frame, p));
    Ok(drawn.of.iter().map(|(key, faces)| SideTris { side: side(key), tris: faces.iter().flat_map(|f| pos.tris_of(drawn.faces.tris(*f)).map(seen).collect::<Vec<_>>()).collect() }).collect())
}

/// The smallest room that holds a place.
fn room_at(d: &Arc<Design>, c: &Arc<Companion>, at: &Vec3) -> Result<Option<Text>, SohError> {
    let mut best: Option<(f64, Text)> = None;
    for (k, r) in c.rooms.iter().flat_map(|e| e.rooms.iter()) {
        let s = RoomSpace::new(d, r)?;
        if s.has(at) && best.as_ref().is_none_or(|b| s.size < b.0) {
            best = Some((s.size, k.clone()));
        }
    }
    Ok(best.map(|b| b.1))
}

/// A surface found: the place on it, whose room it is, and its faces where the room is drawn without them.
struct Found {
    spot: Spot,
    room: Option<Text>,
    faces: Vec<Tri>,
}

/// How far off a place on a floor or ceiling the line to it starts, so that its rounding doesn't put it on the far side.
const OFF_PLACE_FT: f64 = 0.1;

/// The place a surface means for something with its middle at `from`. None when nothing of it is there.
fn find_surface(d: &Arc<Design>, c: &Arc<Companion>, on: &Surface, from: &Vec3, moving: &[PartId]) -> Result<Option<Found>, SohError> {
    match on {
        Surface::Face { part, face, at } => {
            let Some(p) = d.parts.held(*part) else { return refuse(format!("there is no part {part} in this ship")) };
            if moving.contains(part) {
                return refuse(format!("{} is one of the parts that go there, so they can't be put on it", describe_part(p)));
            }
            let m = faces_of(d, *part, None)?;
            if *face >= m.faces() {
                return refuse(format!("{} has no face {face}", describe_part(p)));
            }
            let tris: Vec<Tri> = m.shape.pos.view().tris_of(m.tris(*face)).map(|t| t.map(|p| *p)).collect();
            let Some(spot) = nearest(&tris, at) else { return refuse(format!("face {face} of {} has no size, so nothing can be put on it", describe_part(p))) };
            // The room it is in, or for a hull, which is no room's, the one it faces there.
            let room = match owners(d, c)?.get(part) {
                Some(x) => Some(x.0.clone()),
                None => room_at(d, c, &add_scaled(&spot.at, &spot.normal, 0.25))?,
            };
            Ok(Some(Found { spot, room, faces: vec![] }))
        }
        Surface::Side { room, side, at } => {
            let key = super::work::room_key(c, room)?;
            let Some(r) = c.rooms.as_ref().and_then(|e| e.rooms.get(&key)) else { return Ok(None) };
            let faces = side_faces(d, r, side)?;
            let level = |way: Vec3| match at {
                Some(at) => hit(&faces, &add_scaled(at, &way, -OFF_PLACE_FT), &way),
                None => hit(&faces, from, &way),
            };
            let from = at.as_ref().unwrap_or(from);
            let spot = match &*side.to_string() {
                "floor" => level(scale(&up_at(d, c, Some(&key), from)?, -1.0)),
                "ceiling" => level(up_at(d, c, Some(&key), from)?),
                _ => nearest(&faces, from),
            };
            Ok(spot.map(|spot| Found { spot, room: Some(key), faces }))
        }
    }
}

named! {
    /// What told where the base is: the prop's own foot, or the box round it.
    pub enum Base { Stated = "stated", Box = "box" }
}

/// What putting something on a surface does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Contact {
    /// Ship to ship: a turn and a move.
    pub matrix: Mat4,
    /// The room's up there.
    pub up: Vec3,
    pub base: Base,
    /// How far over the place named its base comes to be, where something beside that rises under it.
    pub gap_ft: f64,
}

/// What `placeOn` would do with some parts. None when there is nothing under them there.
pub fn contact_on(d: &Arc<Design>, c: &Arc<Companion>, ids: &[PartId], on: &Surface, opts: &PlaceOnOpts) -> Result<Option<Contact>, SohError> {
    let set = whole_set(d, c, ids)?;
    Ok(contact(d, c, &set, ids[0], on, opts)?.map(|x| x.0))
}

/// The same for a whole set, with the room it comes to be in. `first` says which room it is in now.
fn contact(d: &Arc<Design>, c: &Arc<Companion>, set: &[PartId], first: PartId, on: &Surface, opts: &PlaceOnOpts) -> Result<Option<(Contact, Option<Text>)>, SohError> {
    let mut look = look_of(d, set)?;
    let Some(size) = box_of(&look.points) else { return refuse("these parts have no shape, so nothing says how they would stand") };
    let middle = middle_of(&size);
    let Some(found) = find_surface(d, c, on, &middle, set)? else { return Ok(None) };
    let now = owners(d, c)?.get(&first).map(|x| x.0.clone());
    let up_now = up_at(d, c, now.as_ref(), &middle)?;
    // A little off the surface, where the thing will be.
    let up = up_at(d, c, found.room.as_ref(), &add_scaled(&found.spot.at, &found.spot.normal, 0.5))?;
    if kind_of(&found.spot.normal, &up) == Kind::Floor {
        look.points.append(&mut look.feet);
    }
    let foot = stated_foot(c, set);
    let body = Body { points: &look.points, tris: &look.tris, up: up_now, back: look.back, foot };
    let tree = d.parts.index().parts(&d.parts);
    let round = |b: &Bounds| -> Vec<Tri> {
        let mut near = vec![];
        tree.meeting(&Box3::around(b), &mut near);
        let others = near.iter().filter_map(|i| d.parts.get(*i as usize)).filter(|p| !unseen(p.ty) && set.binary_search(&p.id).is_err());
        let there = |t: &Tri| (0..3).all(|k| t.iter().any(|p| p[k] <= b.max[k]) && t.iter().any(|p| p[k] >= b.min[k]));
        others.flat_map(|p| p.meshes().flat_map(|m| mesh_tris(m).collect::<Vec<_>>()).collect::<Vec<_>>()).chain(found.faces.iter().copied()).filter(there).collect()
    };
    let Some(at) = rest(&body, &found.spot, &up, opts.keep_turn == Some(true), &round) else { return Ok(None) };
    let base = if body.foot.is_some() { Base::Stated } else { Base::Box };
    Ok(Some((Contact { matrix: at.matrix, up, base, gap_ft: at.gap_ft }, found.room)))
}

// ------------------------------------------------------------------ moving sets, with their records

/// A move too small to be one: what is there already keeps its bytes.
fn is_still(m: &Mat4) -> bool {
    m.iter().zip(identity()).all(|(a, b)| (a - b).abs() < 1e-9)
}

/// Moves sets, each by its own matrix. What is attached keeps its place on what it is attached to, and what stops people at a thing goes
/// with it, and so does a light area made for it. Whether anything moved.
pub(super) fn carry_sets(w: &mut Work, start: &State, moves: &[(Vec<PartId>, Mat4)]) -> Result<bool, SohError> {
    let mut moved: HashSet<PartId> = HashSet::new();
    for (ids, m) in moves.iter().filter(|x| !is_still(&x.1)) {
        w.move_parts(ids, m)?;
        moved.extend(ids);
    }
    if moved.is_empty() {
        return Ok(false);
    }
    super::follow::attached_go_along(w, start, &mut moved)?;
    super::solids::go_along(w, &moved, &[])?;
    super::dim_fixes::go_along(w, &moved)?;
    Ok(true)
}

/// The group a room's things have at a place: its light's.
pub(super) fn group_at(r: &RoomRecord, at: &Vec3) -> Result<Option<Text>, SohError> {
    let q = apply_point(&invert_affine(&r.frame)?, at);
    let over = |l: &Vec<Text>| pieces_hold(&pieces_of(&r.seen).iter().filter(|p| l.contains(&p.id)).cloned().collect::<Vec<_>>(), &q);
    Ok(r.light.iter().find(|l| l.pieces.as_ref().is_some_and(over)).or(r.light.first()).map(|l| l.group.clone()))
}

/// Gives a set that was put in another room to that room: what the old one's record says of it, and the group that lights it and lets
/// people take its seats. A group that isn't the old room's stays, since somebody chose it.
pub(super) fn hand_over(w: &mut Work, was: &Owners, start: &State, set: &[PartId], to: &Text, at: &Vec3) -> Result<(), SohError> {
    let from: Vec<(PartId, Text)> = set.iter().filter_map(|id| was.get(id).filter(|x| x.0 != *to).map(|x| (*id, x.0.clone()))).collect();
    if from.is_empty() {
        return Ok(());
    }
    let mut left: Vec<Text> = vec![];
    for k in from.iter().map(|x| x.1.clone()).collect::<Vec<_>>() {
        if super::dim_fixes::leave(w, &k, set)? {
            left.push(k);
        }
    }
    if !left.is_empty() {
        remake(w, &Remake { rooms: left.clone(), quiet: left, ..Remake::default() })?;
    }
    let mut new = (*w.room(to)?).clone();
    let solid: Vec<(PartId, Solidity)> = from.iter().map(|(id, _)| Ok((*id, solidity_of(start.design(), start.companion(), *id)?))).collect::<Result<_, SohError>>()?;
    let mut old_groups: Vec<Vec<u16>> = vec![];
    let keys: BTreeSet<String> = from.iter().map(|x| x.1.to_string()).collect();
    for k in keys.iter().map(|k| Text::from(&**k)) {
        let mine = |id: &PartId| from.iter().any(|x| x.0 == *id && x.1 == k);
        let gone: Vec<(PartId, Solidity)> = solid.iter().filter(|x| mine(&x.0) && x.1 != Solidity::Through).map(|x| (x.0, Solidity::Through)).collect();
        if !gone.is_empty() {
            keep_solid(w, &k, &gone)?;
        }
        let mut old = (*w.room(&k)?).clone();
        old_groups.extend(old.light.iter().map(|l| l.group.to_units()));
        new.belongs.add.extend(old.belongs.add.iter().filter(|id| mine(id)));
        old.belongs.add.retain(|id| !mine(id));
        new.uses.extend(old.uses.iter().filter(|u| mine(&u.part)).cloned());
        old.uses.retain(|u| !mine(&u.part));
        w.set_room(&k, old);
    }
    new.belongs.remove.retain(|id| !set.contains(id));
    w.set_room(to, new.clone());
    let solid: Vec<(PartId, Solidity)> = solid.into_iter().filter(|x| x.1 != Solidity::Through).collect();
    if !solid.is_empty() {
        keep_solid(w, to, &solid)?;
    }
    let Some(group) = group_at(&new, at)? else { return Ok(()) };
    let theirs = |p: &&Arc<Part>| p.header.group.is_some() && old_groups.iter().any(|g| !g.is_empty() && g[..] == *group_units(p)) && *group_units(p) != group.to_units()[..];
    let next: Vec<Arc<Part>> = from.iter().filter_map(|x| w.design().parts.held(x.0)).filter(theirs).map(|p| Arc::new(p.with_header(PartHeader { group: Some(group.to_units().into()), ..p.header.clone() }))).collect();
    if !next.is_empty() {
        let changed = next.iter().map(|p| p.id).collect();
        let design = replace_parts(w.design(), &next);
        w.after(design, &ChangeEvent::parts(vec![], vec![], changed))?;
    }
    w.note(format!("Now in {}, with its light.", new.name));
    Ok(())
}

impl Op for PlaceOn {
    fn label(&self) -> String {
        "Put on a surface".to_owned()
    }

    fn moves_whole(&self) -> MovedWhole {
        MovedWhole::These(self.ids.iter().copied().collect())
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let start = w.state();
        let set = whole_set(start.design(), start.companion(), &self.ids)?;
        let Some((to, room)) = contact(start.design(), start.companion(), &set, self.ids[0], &self.on, &self.opts)? else {
            let what = match &self.on {
                Surface::Side { side, .. } if *side == *"ceiling" => "no ceiling of that room over it",
                _ => "nothing of that surface under it",
            };
            return refuse(format!("there is {what}. Move it into the room first, or name a face to put it on"));
        };
        let was = owners(start.design(), start.companion())?;
        let went = carry_sets(&mut w, &start, &[(set.clone(), to.matrix)])?;
        let elsewhere = room.as_ref().is_some_and(|k| set.iter().any(|id| was.get(id).is_some_and(|x| x.0 != *k)));
        if !went && !elsewhere {
            return Ok(Made::unchanged(before));
        }
        if let Some(k) = room.filter(|_| elsewhere) {
            let look = look_of(w.design(), &set)?;
            let at = box_of(&look.points).map_or([0.0; 3], |b| middle_of(&b));
            hand_over(&mut w, &was, &start, &set, &k, &at)?;
        }
        Ok(w.finish(before))
    }
}

// ------------------------------------------------------------------ rows and rings

/// The next free name of a kind, ignoring case: "Bunk", "Bunk 2", "Bunk 3"; "Bunk 1" goes on with "Bunk 2".
fn next_name(name: &str, taken: &mut HashSet<String>) -> String {
    let base = name.rsplit_once(' ').filter(|(a, n)| !a.is_empty() && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).map_or(name, |x| x.0);
    let free = (2u32..).map(|k| format!("{base} {k}")).find(|n| !taken.contains(&n.to_lowercase())).unwrap_or_default();
    taken.insert(free.to_lowercase());
    free
}

/// Copies of a whole set, one for each matrix. The ties among its parts are renumbered to the copies', placed props stay linked to their
/// library (a piece of a saved room's furniture doesn't: its library knows it as part of the room), and what the companion says of the set (its station's own parts, what is attached, what stops people, names) is said of
/// each copy.
/// Gives the copies' numbers, a list for each matrix, by those they were made of.
pub(super) fn copy_set(w: &mut Work, set: &[PartId], places: &[Mat4]) -> Result<Vec<JsMap<u32, u32>>, SohError> {
    let what = "can't copy these";
    let (d, c) = (w.design().clone(), w.companion().clone());
    // A copy has no fix of its room's light, so it is made of the parts as they are without.
    let all: Vec<Arc<Part>> = set.iter().filter(|id| !is_glass(&c, **id)).filter_map(|id| plain_part(&d, &c, *id).or_else(|| d.parts.held(*id).cloned())).collect();
    let all: Vec<&Arc<Part>> = all.iter().collect();
    if let Some(p) = all.iter().find(|p| p.ty == LIFT) {
        return refuse(format!("{} is a lift, and every stop of a lift needs a name and a door of its own. Add another lift instead", describe_part(p)));
    }
    let (once, parts): (Vec<&Arc<Part>>, Vec<&Arc<Part>>) = all.into_iter().partition(|p| ONE_PER_DESIGN.contains(&p.ty));
    if parts.is_empty() {
        return refuse(format!("a ship has only one {}", once.iter().map(|p| describe_part(p)).collect::<Vec<_>>().join(", ")));
    }
    if !once.is_empty() {
        w.note(format!("Not copied, since a ship has only one: {}.", once.iter().map(|p| describe_part(p)).collect::<Vec<_>>().join(", ")));
    }
    check_part_room(&d, parts.len() * places.len(), what, "the copies add", " parts")?;
    check_copied(parts.iter().map(|p| triangles_in(p)).sum::<f64>() * places.len() as f64, what, "the copies hold", ". Make fewer copies in one step. Nothing was changed.")?;
    let mut ids = NewIds::of(&d);
    let mut copies: Vec<Arc<Part>> = vec![];
    let mut records: Vec<(PartId, DoorRecord)> = vec![];
    let mut maps: Vec<JsMap<u32, u32>> = vec![];
    for m in places {
        let mut map: JsMap<u32, u32> = JsMap::new();
        for p in &parts {
            map.set(u32::from(p.id.0), u32::from(ids.next(what)?.0));
        }
        for p in &parts {
            let at = format!("{what}: {}", describe_part(p));
            let to = to_copy(&map, p.id).unwrap_or(p.id);
            let ties = ties_of(p, to, &map, &at)?;
            let copy = with_ties(copy_part_as(p, to, &at, Some(m))?, &ties).map_err(|e| in_front(&at, e))?;
            check_part_round_trip(&copy).map_err(|e| in_front(&at, e))?;
            copies.push(copy);
            if let Some(r) = door_record_of(&c, p.id).filter(|_| p.ty == DOOR) {
                records.push((to, placed_record(&r, p.id, m, &map)?));
            }
        }
        maps.push(map);
    }
    let told = ChangeEvent::parts(copies.iter().map(|p| p.id).collect(), vec![], vec![]);
    w.after(with_added(&d, &copies), &told)?;
    for (m, map) in places.iter().zip(&maps) {
        parts.iter().filter_map(|p| Some((to_copy(map, p.id)?, p.id))).for_each(|(new, of)| w.made_from(new, of, m));
    }
    // A lift opens the first door of the ship with its stop's name, by number, and a copy may well have the lower one
    // (AuScParts::TurboLiftStops, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7319-7347). So a copy is a door of its own.
    let at_lifts: Vec<PartId> = copies.iter().filter(|p| p.ty == DOOR && matches!(setting_of(p, "door_stop"), Some(SettingValue::Text(t)) if *t != "")).map(|p| p.id).collect();
    for id in &at_lifts {
        let (d, told) = set_part_settings(w.design(), *id, &settings([("door_stop", SettingValue::Text(Text::from("")))]))?;
        w.after(d, &told)?;
    }
    if !at_lifts.is_empty() {
        w.note(if at_lifts.len() == 1 { "The copied door belongs to no lift: a lift opens one door at each stop.".to_owned() } else { "The copied doors belong to no lift: a lift opens one door at each stop.".to_owned() });
    }

    // What the companion says of them.
    let mut next = c.clone();
    for (id, r) in &records {
        next = with_door_record(&next, *id, Some(r))?;
    }
    let props = placed_props_of(&next);
    let whole: Vec<PlacedProp> = props.placed.values().filter(|pp| pp.room.is_none() && pp.parts.iter().any(|x| set.contains(&x.id))).cloned().collect();
    if !whole.is_empty() {
        let mut out = (*props).clone();
        let mut k = first_free(props.placed.iter().map(|(k, _)| k).chain(unused_placed(&next)), "placed-");
        for (m, map) in places.iter().zip(&maps) {
            for pp in &whole {
                let parts = pp.parts.iter().filter_map(|x| Some(PlacedPart { id: to_copy(map, x.id)?, from: x.from.clone(), matrix: multiply(m, &x.matrix) })).collect();
                let mut removed = pp.removed.clone();
                removed.extend(pp.parts.iter().filter(|x| to_copy(map, x.id).is_none()).map(|x| x.from.clone()));
                out.placed.insert(Text::from(format!("placed-{}", to_js_string(k))), PlacedProp { frame: multiply(m, &pp.frame), parts, removed, ..pp.clone() });
                k += 1.0;
            }
        }
        next = put_placed_props(&next, out, what)?;
    }
    let mut taken: HashSet<String> = next.names.values().map(|n| n.to_string().to_lowercase()).collect();
    let mut names = (*next.names).clone();
    let mut sets = (*next.station_sets).clone();
    for map in &maps {
        for p in &parts {
            let Some(to) = to_copy(map, p.id) else { continue };
            if let Some(n) = c.names.get(&p.id) {
                names.insert(to, Text::from(next_name(&n.to_string(), &mut taken)));
            }
            if let Some(s) = c.station_sets.get(&p.id) {
                let of = |l: &[PartId]| -> Vec<PartId> { l.iter().filter_map(|id| to_copy(map, *id)).collect() };
                let s = StationSet { add: of(&s.add), remove: of(&s.remove), extra: s.extra.clone() };
                if !s.add.is_empty() || !s.remove.is_empty() {
                    sets.insert(to, s);
                }
            }
        }
    }
    w.change_companion(|x| *x = Companion { names: Arc::new(names), station_sets: Arc::new(sets), ..(*next).clone() });
    let entry = w.rooms();
    for (k, r) in entry.rooms.iter() {
        let mut r = (**r).clone();
        let (adds, uses) = (r.belongs.add.clone(), r.uses.clone());
        for map in &maps {
            r.belongs.add.extend(adds.iter().filter_map(|id| to_copy(map, *id)));
            r.uses.extend(uses.iter().filter_map(|u| Some(RoomUse { part: to_copy(map, u.part)?, to: to_copy(map, u.to)?, at: u.at })));
        }
        let solid: Vec<(PartId, Solidity)> = set.iter().filter_map(|id| Some((*id, super::solids::solidity_in(&r, *id)?))).collect();
        if r.belongs.add.len() > adds.len() || r.uses.len() > uses.len() {
            w.set_room(k, r);
        }
        let solid: Vec<(PartId, Solidity)> = maps.iter().flat_map(|map| solid.iter().filter_map(|(id, how)| Some((to_copy(map, *id)?, *how)))).collect();
        if !solid.is_empty() {
            keep_solid(w, k, &solid)?;
        }
    }
    Ok(maps)
}

pub(super) fn to_copy(map: &JsMap<u32, u32>, id: PartId) -> Option<PartId> {
    map.get(&u32::from(id.0)).map(|x| PartId(*x as u16))
}

/// Where each of a row or a ring goes from where the first is, that one with it. `room`: whose axes it goes by; `middle`: of what is copied.
pub(super) fn places_of(d: &Arc<Design>, c: &Arc<Companion>, of: &ContentsArray, room: Option<&Text>, middle: &Vec3) -> Result<Vec<Mat4>, SohError> {
    let in_ship = |e: &[Vec3; 3], v: &Vec3| -> Vec3 { std::array::from_fn(|k| e[0][k] * v[0] + e[1][k] * v[1] + e[2][k] * v[2]) };
    let spec = match &of.spec {
        ArraySpec::Line { line } => {
            let e = match &of.along {
                None => axes_at(d, c, room, middle, of.frame)?,
                Some(on) => {
                    let Some(found) = find_surface(d, c, on, middle, &[])? else { return refuse("there is no wall there for the row to run along") };
                    let up = up_at(d, c, found.room.as_ref().or(room), middle)?;
                    let into = level(&scale(&found.spot.normal, -1.0), &up).filter(|_| kind_of(&found.spot.normal, &up) == Kind::Wall);
                    let Some(into) = into else { return refuse("a row runs along a wall, and that surface is a floor or a ceiling") };
                    [cross(&into, &up), into, up]
                }
            };
            ArraySpec::Line { line: ArraySpecLine { count: line.count, step: in_ship(&e, &line.step) } }
        }
        ArraySpec::Radial { radial } => {
            let e = axes_at(d, c, room, &radial.through.unwrap_or(*middle), of.frame)?;
            let own = match &radial.axis {
                AxisOrDirection::Axis(Axis::X) => [1.0, 0.0, 0.0],
                AxisOrDirection::Axis(Axis::Y) => [0.0, 1.0, 0.0],
                AxisOrDirection::Axis(Axis::Z) => [0.0, 0.0, 1.0],
                AxisOrDirection::Direction(v) => *v,
            };
            ArraySpec::Radial { radial: ArraySpecRadial { axis: AxisOrDirection::Direction(in_ship(&e, &own)), ..radial.clone() } }
        }
    };
    Ok(checked_array(&spec, "can't copy these")?.matrices)
}

impl Op for ArrayContents {
    fn label(&self) -> String {
        match self.spec.spec {
            ArraySpec::Line { .. } => "Make a row",
            ArraySpec::Radial { .. } => "Make a ring",
        }
        .to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let (d, c) = (w.design().clone(), w.companion().clone());
        let set = whole_set(&d, &c, &self.ids)?;
        let look = look_of(&d, &set)?;
        let middle = box_of(&look.points).map_or([0.0; 3], |b| middle_of(&b));
        let room = owners(&d, &c)?.get(&self.ids[0]).map(|x| x.0.clone());
        let places = places_of(&d, &c, &self.spec, room.as_ref(), &middle)?;
        copy_set(&mut w, &set, &places[1..])?;
        Ok(w.finish(before))
    }
}

// ------------------------------------------------------------------ mirror

impl Op for MirrorContents {
    fn label(&self) -> String {
        "Mirror".to_owned()
    }

    fn moves_whole(&self) -> MovedWhole {
        MovedWhole::These(self.ids.iter().copied().collect())
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let start = w.state();
        let set = whole_set(start.design(), start.companion(), &self.ids)?;
        let (at, n) = match &self.plane {
            MirrorPlane::At { at, normal } => (*at, scale(normal, 1.0 / length(normal))),
            MirrorPlane::Room { room, axis } => {
                let key = w.key(room)?;
                let r = w.room(&key)?;
                let own = RoomSpace::new(w.design(), &r)?.own.map_or([0.0; 3], |b| middle_of(&b));
                (apply_point(&r.frame, &own), col(&r.frame, *axis as usize))
            }
        };
        let mut m = identity();
        for i in 0..3 {
            for j in 0..3 {
                m[4 * i + j] = f64::from(u8::from(i == j)) - 2.0 * n[i] * n[j] + 0.0;
            }
            m[4 * i + 3] = 2.0 * dot(&n, &at) * n[i] + 0.0;
        }
        carry_sets(&mut w, &start, &[(set, m)])?;
        Ok(w.finish(before))
    }
}

// ------------------------------------------------------------------ line up, space evenly

/// Where each thing begins and ends along an axis of the frame at one of them, and that axis.
fn spans(d: &Arc<Design>, c: &Arc<Companion>, things: &[Vec<PartId>], at: usize, of: PartId, axis: AxisName, frame: Frame) -> Result<(Vec3, Vec<[f64; 2]>), SohError> {
    let looks = things.iter().map(|s| look_of(d, s)).collect::<Result<Vec<_>, _>>()?;
    if let Some(i) = looks.iter().position(|l| l.points.is_empty()) {
        return refuse(format!("part {} has no shape to go by", things[i][0]));
    }
    let middle = box_of(&looks[at].points).map_or([0.0; 3], |b| middle_of(&b));
    let room = owners(d, c)?.get(&of).map(|x| x.0.clone());
    let v = axes_at(d, c, room.as_ref(), &middle, frame)?[axis as usize];
    let span = |l: &Look| l.points.iter().map(|p| dot(p, &v)).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], x| [a.min(x), b.max(x)]);
    Ok((v, looks.iter().map(span).collect()))
}

impl Op for AlignContents {
    fn label(&self) -> String {
        "Line up".to_owned()
    }

    fn moves_whole(&self) -> MovedWhole {
        MovedWhole::These(self.ids.iter().copied().collect())
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let start = w.state();
        let (d, c) = (start.design(), start.companion());
        let all = things(d, c, &self.ids)?;
        if all.len() < 2 {
            return refuse("name two things or more to line up; parts that always go together are one");
        }
        let of = self.stays.unwrap_or(self.ids[0]);
        let Some(stays) = all.iter().position(|s| s.contains(&of)) else { return refuse(format!("part {of}, which is to stay, is none of the things to line up")) };
        let (v, spans) = spans(d, c, &all, stays, of, self.axis, self.frame)?;
        let place = |[a, b]: [f64; 2]| match self.to {
            AlignTo::Min => a,
            AlignTo::Mid => (a + b) / 2.0,
            AlignTo::Max => b,
        };
        let to = place(spans[stays]);
        let moves: Vec<(Vec<PartId>, Mat4)> = all.into_iter().zip(&spans).enumerate().filter(|(i, _)| *i != stays).map(|(_, (s, x))| (s, translation(&scale(&v, to - place(*x))))).collect();
        if !carry_sets(&mut w, &start, &moves)? {
            return Ok(Made::unchanged(before));
        }
        Ok(w.finish(before))
    }
}

/// How far each goes so that the gaps are equal: by `gap` from the one that stays, or evenly between the two at the ends. The gap with it.
fn spaced(spans: &[[f64; 2]], stays: usize, gap: Option<f64>) -> (Vec<f64>, f64) {
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by(|a, b| (spans[*a][0] + spans[*a][1]).total_cmp(&(spans[*b][0] + spans[*b][1])));
    let (first, last) = (order[0], order[order.len() - 1]);
    let held: f64 = order[1..order.len() - 1].iter().map(|i| spans[*i][1] - spans[*i][0]).sum();
    let gap_ft = gap.unwrap_or((spans[last][0] - spans[first][1] - held) / (spans.len() - 1) as f64);
    let from = if gap.is_some() { order.iter().position(|i| *i == stays).unwrap_or(0) } else { 0 };
    let mut by = vec![0.0; spans.len()];
    let mut end = spans[order[from]][1];
    // Evenly, the last is where it was but for rounding, and stays.
    let upto = if gap.is_some() { order.len() } else { order.len() - 1 };
    for i in &order[from + 1..upto] {
        by[*i] = end + gap_ft - spans[*i][0];
        end = spans[*i][1] + by[*i];
    }
    let mut begin = spans[order[from]][0];
    for i in order[..from].iter().rev() {
        by[*i] = begin - gap_ft - spans[*i][1];
        begin = spans[*i][0] + by[*i];
    }
    (by, gap_ft)
}

impl Op for SpaceContents {
    fn label(&self) -> String {
        "Space evenly".to_owned()
    }

    fn moves_whole(&self) -> MovedWhole {
        MovedWhole::These(self.ids.iter().copied().collect())
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let start = w.state();
        let (d, c) = (start.design(), start.companion());
        let all = things(d, c, &self.ids)?;
        let least = if self.opts.gap_ft.is_some() { 2 } else { 3 };
        if all.len() < least {
            if self.ids.iter().collect::<HashSet<_>>().len() >= least {
                return refuse("some of these go together and count as one, as a station does with what belongs to it. Name more things that stand by themselves, or give the gap to space two");
            }
            return refuse(if least == 2 { "name two things or more to space" } else { "name three things or more, or give the gap: the two at the ends stay where they are" });
        }
        let first = all.iter().position(|s| s.contains(&self.ids[0])).unwrap_or(0);
        let (v, spans) = spans(d, c, &all, first, self.ids[0], self.axis, self.opts.frame.unwrap_or(Frame::Room))?;
        let (by, gap) = spaced(&spans, first, self.opts.gap_ft);
        let moves: Vec<(Vec<PartId>, Mat4)> = all.into_iter().zip(by).map(|(s, x)| (s, translation(&scale(&v, x)))).collect();
        if !carry_sets(&mut w, &start, &moves)? {
            return Ok(Made::unchanged(before));
        }
        if gap < -1e-6 {
            w.note(format!("They overlap by {} each: there isn't room for them all.", super::shape::long(-gap)));
        }
        Ok(w.finish(before))
    }
}
