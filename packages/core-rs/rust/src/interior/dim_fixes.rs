// SPDX-License-Identifier: MIT
//! What keeps a Dim room readable: its windows, and the people in its seats. All Drydock's own, resting on two of the game's rules. A
//! window glows by the light of the group it is named for (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:6840-6892), and a
//! person is lit by the walked part they stand in (src/lib/atom/entities/base/daatom.cpp:7513-7520). So a fix is a light area of the room
//! with a group and a walked space of its own (companion/types.rs `LightFix`), Bright and not sunlit:
//!
//! - **window:** the faces turned into the room become a part of that group. Its light is carried by a sealed walked space out of reach.
//!   The faces turned out stay as they are, so the ship looks the same from outside.
//! - **seat:** the place, and the way to it from the last path joint. A player is given a seat by the name of the room they are in, so the
//!   station, its screen and its seat join the group; and crew sit down only where the place and the last joint are in one part.
//!
//! None is made by itself: the app offers them. Each follows its room and its part (`settle_fixes`), and goes back without a trace.

use super::contents::{owners, RoomSpace};
use super::extent::refuse;
use super::given::RoomRef;
use super::make::{down_is_straight, free_group, remake, some_faces, Remake};
use super::work::Work;
use crate::build::crew_spots::{crew_spots, gravity_up_at, CrewSpot, CrewSpotKind};
use crate::build::room_owned::written_of;
use crate::build::rooms::{group_units, list_mesh};
use crate::build::station_sets::{station_sets, StationSet};
use crate::checks::memory::part_memory_usage;
use crate::companion::rooms::squared;
use crate::companion::{Companion, FixBox, FixGlass, InteriorLight, LightArea, LightFix, LightFixKind, OwnedJob, OwnedPart, PlacedProp, Regrouped, RoomRecord, Space, Text};
use crate::format::build::next_part_id;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{CONSOLE_TRANSPORTER, ROOM_VOID, STATION_TRANSPORTER, WINDOW};
use crate::format::parts::{Part, PartHeader, PartId};
use crate::geometry::obstruction::{is_inside_hull, obstruction_model};
use crate::geometry::paths::{closest_path_node, path_graph};
use crate::geometry::rays::face_normal;
use crate::geometry::state::flight_state;
use crate::geometry::voids::{void_containing, VoidKind};
use crate::mesh::Mesh;
use crate::model::body_common::describe_part;
use crate::model::change::ChangeEvent;
use crate::model::commands::{delete_part, replace_parts, write_mesh_faces, MeshFaces};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_point, invert_affine, multiply, translation, Mat4};
use crate::planned::Makers;
use crate::vec3::{add_scaled, box_of, cross, distance, dot, length, mid, sub, unit_div_or_x, unit_recip_or_zero, Vec3};
use std::collections::HashSet;
use std::sync::Arc;

/// How wide a seat's area is, how far it goes past the place, and how far before it where no path comes to it.
const SEAT_WIDE_FT: f64 = 3.0;
const PAST_SEAT_FT: f64 = 1.0;
const NO_PATH_FT: f64 = 4.0;
/// A window's walked space is this large each way, and stands no farther from the glass.
const CARRIER_FT: f64 = 0.2;
const CARRIER_WITHIN_FT: f64 = 3.0;
/// How far over and under the walked space a seat's area reaches, so that it cuts no top and no floor: less than any slab.
const OVER_FT: f64 = 0.45;
/// How far into the room from the glass the room is looked for: the depth of a window's reveal.
const REVEAL_FT: f64 = 4.0;
/// A place that moved less than this is where it was.
const SAME_PLACE_FT: f64 = 0.02;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("applyDimFixes", |a, _| Ok(Arc::new(ApplyDimFixes { room: a.typed(0, "applyDimFixes: room")?, keys: a.typed(1, "applyDimFixes: keys")? })));
    makers.own("removeDimFix", |a, _| Ok(Arc::new(RemoveDimFix { room: a.typed(0, "removeDimFix: room")?, key: a.typed(1, "removeDimFix: key")? })));
}

named! {
    pub enum FixKind {
        Window = "window",
        Seat = "seat",
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct FixCost {
    pub parts: f64,
    pub faces: f64,
    /// As the memory check counts them.
    pub bytes: f64,
}

/// A fix a Dim room can have, or has.
#[derive(Clone)]
pub struct DimFix {
    pub kind: FixKind,
    pub key: String,
    /// The window, or the stations.
    pub parts: Vec<PartId>,
    /// Lines to draw in the ship, two points each: round the glass, or round the area.
    pub outline: Vec<Vec3>,
    pub cost: FixCost,
    pub note: String,
    /// It is there already.
    pub made: bool,
}

/// Makes the fixes of a Dim room that `keys` names (`dim_fixes`), as one step.
#[derive(Clone)]
pub struct ApplyDimFixes {
    pub room: RoomRef,
    pub keys: Vec<String>,
}

/// Takes a fix away: its parts, groups and faces are as they were.
#[derive(Clone)]
pub struct RemoveDimFix {
    pub room: RoomRef,
    pub key: String,
}

/// A fix that can be made.
struct Plan {
    kind: LightFixKind,
    of: Vec<PartId>,
    boxes: Vec<FixBox>,
    /// The parts that take its group.
    join: Vec<PartId>,
    /// The faces of a window that become a part of their own.
    inner: Vec<u32>,
    outline: Vec<Vec3>,
    /// The group of the area it is cut from.
    from: Text,
}

fn key_of(kind: LightFixKind, of: &[PartId], group: &Text) -> String {
    let what = if kind == LightFixKind::Window { "window" } else { "seat" };
    of.first().map_or_else(|| format!("{what} {group}"), |id| format!("{what} {id}"))
}

fn kind_of(k: LightFixKind) -> FixKind {
    if k == LightFixKind::Window { FixKind::Window } else { FixKind::Seat }
}

fn room_of<'a>(c: &'a Companion, key: &Text) -> Option<&'a Arc<RoomRecord>> {
    c.rooms.as_ref()?.rooms.get(key)
}

fn group_is(p: &Part, g: &Text) -> bool {
    *group_units(p) == *g.to_units()
}

// ------------------------------------------------------------------ what can be made

/// The fixes a room has, then those it could have for each of its areas that is Dim, windows first, each with what it costs. A room whose
/// light is something else, and one with no window and no seat, has none to offer.
pub fn dim_fixes(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Vec<DimFix>, SohError> {
    let Some(r) = room_of(c, key) else { return Ok(vec![]) };
    let mut out = vec![];
    for l in &r.light {
        let Some(f) = &l.fix else { continue };
        let mine = |p: &&Arc<Part>| f.glass.as_ref().is_some_and(|g| g.part == p.id) || r.parts.iter().any(|o| o.part == Some(p.id) && group_is(p, &l.group));
        let mut cost = FixCost::default();
        for p in d.parts.iter().filter(mine) {
            cost.parts += 1.0;
            cost.faces += p.meshes().map(|m| f64::from(m.faces())).sum::<f64>();
            cost.bytes += part_memory_usage(p, None)?.map_or(0.0, |b| 2.0 + b);
        }
        let glass = f.glass.as_ref().map(|g| g.part).or(f.of.first().copied()).and_then(|id| list_mesh(d.parts.held(id)?));
        let outline = match (f.kind, glass) {
            (LightFixKind::Window, Some(m)) => round_faces(m, &(0..m.faces()).collect::<Vec<_>>()),
            (LightFixKind::Window, None) => vec![],
            (LightFixKind::Seat, _) => f.boxes.iter().flat_map(|b| edges_of(b, &r.frame)).collect(),
        };
        out.push(DimFix { kind: kind_of(f.kind), key: key_of(f.kind, &f.of, &l.group), parts: f.of.clone(), outline, cost, note: note_of(d, c, f.kind, &f.of), made: true });
    }
    let start = State::new(d.clone(), c.clone());
    let faces = |d: &Design| d.parts.iter().flat_map(|p| p.meshes()).map(|m| f64::from(m.faces())).sum::<f64>();
    let bytes = |d: &Design| -> Result<f64, SohError> { d.parts.iter().map(|p| Ok(part_memory_usage(p, None)?.map_or(0.0, |b| 2.0 + b))).sum() };
    let was = (d.parts.len() as f64, faces(d), bytes(d)?);
    for p in plans(d, c, key)? {
        // What it costs is what it does, so it is tried. One that can't be made isn't offered.
        let mut w = Work::reading(&start)?;
        if make(&mut w, key, &p).is_err() || done(&mut w, key).is_err() {
            continue;
        }
        let now = w.design();
        let cost = FixCost { parts: now.parts.len() as f64 - was.0, faces: faces(now) - was.1, bytes: bytes(now)? - was.2 };
        out.push(DimFix { kind: kind_of(p.kind), key: key_of(p.kind, &p.of, &p.from), note: note_of(d, c, p.kind, &p.of), parts: p.of, outline: p.outline, cost, made: false });
    }
    Ok(out)
}

/// A draft for the owner's text pass.
fn note_of(d: &Design, c: &Companion, kind: LightFixKind, of: &[PartId]) -> String {
    let name = |id: &PartId| c.names.get(id).map(ToString::to_string).or_else(|| d.parts.held(*id).map(|p| describe_part(p))).unwrap_or_else(|| format!("part {id}"));
    let names: Vec<String> = of.iter().map(name).collect();
    match kind {
        LightFixKind::Window => format!("The inner side of {} glows as in a Bright room. The outer side stays as it is.", super::shape::listed(&names)),
        LightFixKind::Seat => format!("Whoever uses {} is lit as in a Bright room, and so is anyone who stands there. Each station joins this area with its screen and seat.", super::shape::listed(&names)),
    }
}

fn plans(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Vec<Plan>, SohError> {
    let Some(r) = room_of(c, key) else { return Ok(vec![]) };
    let dim: Vec<&LightArea> = r.light.iter().filter(|l| l.fix.is_none() && l.light == InteriorLight::Dim).collect();
    if dim.is_empty() {
        return Ok(vec![]);
    }
    let has: HashSet<PartId> = r.light.iter().filter_map(|l| l.fix.as_ref()).flat_map(|f| f.parts()).collect();
    let mut out = window_plans(d, c, r, &dim, &has)?;
    out.extend(seat_plans(d, c, key, r, &dim, &has)?);
    Ok(out)
}

fn window_plans(d: &Arc<Design>, c: &Arc<Companion>, r: &RoomRecord, dim: &[&LightArea], has: &HashSet<PartId>) -> Result<Vec<Plan>, SohError> {
    let mut out = vec![];
    let space = RoomSpace::new(d, r)?;
    let mut all: Option<Vec<RoomSpace>> = None;
    for p in d.parts.iter().filter(|p| p.ty == WINDOW && !has.contains(&p.id)) {
        let (Some(l), Some(m)) = (dim.iter().find(|l| group_is(p, &l.group)), list_mesh(p)) else { continue };
        let inner = inner_faces(m, &space);
        // One a joint keeps is made again in the room's group.
        let kept = c.rooms.iter().flat_map(|e| e.links.values()).any(|l| l.parts.iter().any(|o| o.part == Some(p.id) && !o.users));
        if inner.is_empty() || (kept && inner.len() == m.faces() as usize) {
            continue;
        }
        if all.is_none() {
            all = Some(spaces(d, c)?);
        }
        let Some(at) = out_of_reach(d, all.as_deref().unwrap_or(&[]), m, &inner)? else { continue };
        let whole = inner.len() == m.faces() as usize;
        out.push(Plan {
            kind: LightFixKind::Window,
            of: vec![p.id],
            boxes: vec![carrier_at(r, &at)?],
            join: if whole { vec![p.id] } else { vec![] },
            outline: round_faces(m, &inner),
            inner: if whole { vec![] } else { inner },
            from: l.group.clone(),
        });
    }
    Ok(out)
}

fn spaces(d: &Arc<Design>, c: &Companion) -> Result<Vec<RoomSpace>, SohError> {
    c.rooms.iter().flat_map(|e| e.rooms.values()).map(|r| RoomSpace::new(d, r)).collect()
}

fn middle_of(m: &Mesh, f: u32) -> Vec3 {
    let c = m.corners(f);
    let n = f64::from(c.end - c.start).max(1.0);
    m.shape.pos.view().iter_of(c).fold([0.0; 3], |a, p| add_scaled(&a, p, 1.0 / n))
}

/// The faces of a window that look into the room: it is the first thing before them, within the depth of a reveal.
fn inner_faces(m: &Mesh, space: &RoomSpace) -> Vec<u32> {
    let looks_in = |f: &u32| {
        let (at, n) = (middle_of(m, *f), face_normal((m, *f)));
        (1..=(2.0 * REVEAL_FT) as u32).any(|k| space.holds(&add_scaled(&at, &n, f64::from(k) / 2.0)))
    };
    (0..m.faces()).filter(looks_in).collect()
}

fn carrier_at(r: &RoomRecord, at: &Vec3) -> Result<FixBox, SohError> {
    Ok(FixBox { at: translation(&apply_point(&invert_affine(&r.frame)?, at)), size: [CARRIER_FT; 3] })
}

/// Whether a window's walked space can be here: in no room and in no other void, itself and a little round it.
fn is_clear(d: &Arc<Design>, spaces: &[RoomSpace], at: &Vec3) -> Result<bool, SohError> {
    let half = CARRIER_FT / 2.0 * 1.8 + 0.05;
    let corner = |i: usize| -> Vec3 { std::array::from_fn(|k| at[k] + if i >> k & 1 == 1 { half } else { -half }) };
    for p in (0..8).map(corner).chain([*at]) {
        if spaces.iter().any(|s| s.holds(&p)) || void_containing(d, &p, flight_state(), None, None)?.is_some() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A place for a window's walked space: beside the glass, in the wall it stands in, by preference inside the hull.
fn out_of_reach(d: &Arc<Design>, spaces: &[RoomSpace], m: &Mesh, faces: &[u32]) -> Result<Option<Vec3>, SohError> {
    let k = faces.len().max(1) as f64;
    let at = faces.iter().fold([0.0; 3], |a, f| add_scaled(&a, &middle_of(m, *f), 1.0 / k));
    let n = unit_div_or_x(&faces.iter().fold([0.0; 3], |a, f| add_scaled(&a, &face_normal((m, *f)), 1.0)));
    let u = unit_div_or_x(&if n[2].abs() < 0.9 { cross(&[0.0, 0.0, 1.0], &n) } else { cross(&[0.0, 1.0, 0.0], &n) });
    let v = cross(&n, &u);
    let pos = m.shape.pos.view();
    let model = obstruction_model(d, flight_state())?;
    // The middle of a wall between two rooms, whose faces are looked for up to a foot from the glass: the one place for it where the wall is little thicker than it is.
    let wall = |way: f64| (0..=100).map(|k| f64::from(k) / 100.0 * way).find(|deep| spaces.iter().any(|s| s.holds(&add_scaled(&at, &n, *deep))));
    let middle = wall(1.0).zip(wall(-1.0)).map(|(a, b)| (a + b) / 2.0);
    let mut second = None;
    for past in [0.4, 0.8, 1.3, 2.0, CARRIER_WITHIN_FT] {
        // Over and under it first: beside a window often stands the next.
        for [a, b] in [[0.0, 1.0], [0.0, -1.0], [1.0, 0.0], [-1.0, 0.0], [0.7, 0.7], [-0.7, 0.7], [0.7, -0.7], [-0.7, -0.7]] {
            let way = unit_div_or_x(&add_scaled(&u.map(|x| x * a), &v, b));
            let edge = faces.iter().flat_map(|f| pos.iter_of(m.corners(*f))).map(|p| dot(&sub(p, &at), &way)).fold(0.0, f64::max);
            for deep in [0.0, -0.3, 0.3, -0.8, 0.8].into_iter().chain(middle) {
                let p = add_scaled(&add_scaled(&at, &way, edge + past), &n, deep);
                if !is_clear(d, spaces, &p)? {
                    continue;
                }
                if is_inside_hull(&model, &p)? {
                    return Ok(Some(p));
                }
                second = second.or(Some(p));
            }
        }
    }
    Ok(second)
}

/// The sides of some faces that only one of them has.
fn round_faces(m: &Mesh, faces: &[u32]) -> Vec<Vec3> {
    let pos = m.shape.pos.view();
    let mut sides: Vec<(Vec3, Vec3, bool)> = vec![];
    for t in faces.iter().flat_map(|f| pos.tris_of(m.tris(*f))) {
        for i in 0..3 {
            let (a, b) = (*t[i], *t[(i + 1) % 3]);
            let near = |p: &Vec3, q: &Vec3| distance(p, q) < 1e-4;
            match sides.iter_mut().find(|s| (near(&s.0, &b) && near(&s.1, &a)) || (near(&s.0, &a) && near(&s.1, &b))) {
                Some(s) => s.2 = false,
                None => sides.push((a, b, true)),
            }
        }
    }
    sides.into_iter().filter(|s| s.2).flat_map(|s| [s.0, s.1]).collect()
}

/// A box's twelve edges in the ship.
fn edges_of(b: &FixBox, frame: &Mat4) -> Vec<Vec3> {
    let at = multiply(frame, &b.at);
    let c = |i: usize| apply_point(&at, &std::array::from_fn(|k| if i >> k & 1 == 1 { b.size[k] / 2.0 } else { -b.size[k] / 2.0 }));
    (0..3).flat_map(|k| (0..8).filter(move |i| i >> k & 1 == 0).map(move |i| (i, i | 1 << k))).flat_map(|(a, b)| [c(a), c(b)]).collect()
}

// ------------------------------------------------------------------ seats

/// A seat of a room, with the last path joint before it.
struct Seat {
    set: StationSet,
    joint: Option<Vec3>,
}

/// Whether Drydock cuts this room's walked space by its light areas (gravity.rs `walked_parts`): one of the user's, or one fitted under a
/// turning down, can't be.
fn is_cut_by_light(r: &RoomRecord) -> bool {
    let fitted = matches!(super::extent::walked_space(r), Some(Space::Fit { .. } | Space::Filled { .. })) && !down_is_straight(r);
    !fitted && r.parts.iter().any(|p| p.job == OwnedJob::Walked && !p.users && p.part.is_some())
}

fn seat_plans(d: &Arc<Design>, c: &Arc<Companion>, key: &Text, r: &RoomRecord, dim: &[&LightArea], has: &HashSet<PartId>) -> Result<Vec<Plan>, SohError> {
    if !is_cut_by_light(r) {
        return Ok(vec![]);
    }
    let (owners, space) = (owners(d, c)?, RoomSpace::new(d, r)?);
    let mut seats: Vec<(Seat, FixBox, Text)> = vec![];
    for set in station_sets(d, Some(c))?.sets {
        if has.contains(&set.station) || owners.get(&set.station).is_none_or(|(k, _)| k != key) {
            continue;
        }
        // A transporter's operator serves only people in their own room, so a room void of their own would shut the pads off from them
        // (DaSentient::EnergizeTransporter, OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:22950).
        if d.parts.held(set.station).is_some_and(|p| matches!(p.ty, STATION_TRANSPORTER | CONSOLE_TRANSPORTER)) {
            continue;
        }
        let Some(spot) = set.spot.clone() else { continue };
        let Some(void) = room_void_at(d, &spot.at)? else { continue };
        let Some(l) = dim.iter().find(|l| group_is(&void, &l.group)) else { continue };
        let joint = joint_before(d, &space, &spot.at)?;
        let Some(b) = seat_box(d, &space, r, &spot, joint.as_ref())? else { continue };
        seats.push((Seat { set, joint }, b, l.group.clone()));
    }
    // Seats that share their last joint, and seats whose areas would run into one another, are one area.
    let mut left: Vec<usize> = (0..seats.len()).collect();
    let mut out = vec![];
    while !left.is_empty() {
        let mut some = vec![left.remove(0)];
        let mut i = 0;
        while i < some.len() {
            let a = some[i];
            let (with, rest): (Vec<usize>, Vec<usize>) = left.iter().partition(|b| seats[a].2 == seats[**b].2 && share(&seats[a], &seats[**b]));
            some.extend(with);
            left = rest;
            i += 1;
        }
        some.sort_unstable();
        let group = seats[some[0]].2.clone();
        // What is in the room's own group; a part of another keeps it.
        let join = some.iter().flat_map(|i| seats[*i].0.set.members.iter().copied()).filter(|id| d.parts.held(*id).is_some_and(|p| group_is(p, &group))).collect();
        out.push(Plan {
            kind: LightFixKind::Seat,
            of: some.iter().map(|i| seats[*i].0.set.station).collect(),
            boxes: some.iter().map(|i| seats[*i].1).collect(),
            join,
            inner: vec![],
            outline: some.iter().flat_map(|i| edges_of(&seats[*i].1, &r.frame)).collect(),
            from: group,
        });
    }
    Ok(out)
}

fn share(a: &(Seat, FixBox, Text), b: &(Seat, FixBox, Text)) -> bool {
    if let (Some(p), Some(q)) = (&a.0.joint, &b.0.joint) {
        if distance(p, q) < 1e-3 {
            return true;
        }
    }
    boxes_meet(&a.1, &b.1, super::light::LIGHT_OVERLAP_FT)
}

/// Whether two boxes come within `gap` of each other, along their own axes: the separating axis test on the faces' normals.
fn boxes_meet(a: &FixBox, b: &FixBox, gap: f64) -> bool {
    let axis = |x: &FixBox, k: usize| -> Vec3 { [x.at[k], x.at[4 + k], x.at[8 + k]] };
    let at = |x: &FixBox| -> Vec3 { [x.at[3], x.at[7], x.at[11]] };
    let reach = |x: &FixBox, n: &Vec3| (0..3).map(|k| (dot(&axis(x, k), n) * x.size[k] / 2.0).abs()).sum::<f64>();
    let apart = sub(&at(b), &at(a));
    [a, b].iter().flat_map(|x| (0..3).map(move |k| axis(x, k))).all(|n| dot(&apart, &n).abs() < reach(a, &n) + reach(b, &n) + gap)
}

/// The room void that a place is in, as the game finds a station's room: from half a foot over it.
fn room_void_at(d: &Arc<Design>, at: &Vec3) -> Result<Option<Arc<Part>>, SohError> {
    let up = unit_recip_or_zero(&gravity_up_at(d, at)?);
    void_containing(d, &add_scaled(at, &up, 0.5), flight_state(), Some(&[VoidKind::Room]), None)
}

/// The path joint crew come to a place from, when it is in the same room.
fn joint_before(d: &Arc<Design>, space: &RoomSpace, at: &Vec3) -> Result<Option<Vec3>, SohError> {
    let s = flight_state();
    let Some(n) = closest_path_node(d, at, Some(s))? else { return Ok(None) };
    let p = path_graph(d, s)?.nodes[n as usize].at;
    Ok(space.has(&p).then_some(p))
}

/// The box of a seat's area, in the room's frame: from the last joint to a foot past the place, as high as the walked space there. None
/// where nobody can stand.
fn seat_box(d: &Arc<Design>, space: &RoomSpace, r: &RoomRecord, spot: &CrewSpot, joint: Option<&Vec3>) -> Result<Option<FixBox>, SohError> {
    let up = unit_recip_or_zero(&gravity_up_at(d, &spot.at)?);
    let level = |v: &Vec3| add_scaled(v, &up, -dot(v, &up));
    let facing = unit_recip_or_zero(&level(&spot.facing));
    let from = joint.copied().unwrap_or_else(|| add_scaled(&spot.at, &facing, NO_PATH_FT));
    let mut way = level(&sub(&spot.at, &from));
    if length(&way) < 0.1 {
        // The joint is under the seat.
        way = facing.map(|x| -x);
    }
    let y = unit_recip_or_zero(&way);
    if length(&y) == 0.0 || length(&up) == 0.0 {
        return Ok(None);
    }
    let end = add_scaled(&spot.at, &y, PAST_SEAT_FT);
    let start = if joint.is_some() && length(&level(&sub(&spot.at, &from))) < 0.1 { add_scaled(&spot.at, &y, -PAST_SEAT_FT) } else { from };
    let mut high: Option<(f64, f64)> = None;
    for p in [&spot.at, &from] {
        if let Some((lo, hi)) = heights(space, p, &up) {
            high = Some(high.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
        }
    }
    let Some((lo, hi)) = high else { return Ok(None) };
    let (lo, hi) = (lo - OVER_FT, hi + OVER_FT);
    let x = cross(&y, &up);
    let middle = level(&mid(&start, &end));
    let c = add_scaled(&middle, &up, (lo + hi) / 2.0);
    let at = [x[0], y[0], up[0], c[0], x[1], y[1], up[1], c[1], x[2], y[2], up[2], c[2], 0.0, 0.0, 0.0, 1.0];
    let long = dot(&sub(&end, &start), &y);
    Ok(Some(FixBox { at: squared(&multiply(&space.to_room, &at)), size: [SEAT_WIDE_FT, long, hi - lo] })).map(|b| b.filter(|_| !r.light.is_empty()))
}

/// How far down and up along `up` the walked space goes on from a place, as heights along it.
fn heights(space: &RoomSpace, p: &Vec3, up: &Vec3) -> Option<(f64, f64)> {
    const STEP_FT: f64 = 0.25;
    const MOST_FT: f64 = 200.0;
    let base = dot(p, up);
    let inside = |h: f64| space.in_walked(&add_scaled(p, up, h));
    let from = [0.5, 1.0, 2.0].into_iter().find(|h| inside(*h))?;
    let end = |way: f64| {
        let mut h = from;
        while inside(h + way * STEP_FT) && (h - from).abs() < MOST_FT {
            h += way * STEP_FT;
        }
        // To where it ends, so that the same room gives the same height wherever it stands.
        let (mut a, mut b) = (h, h + way * STEP_FT);
        for _ in 0..24 {
            let m = (a + b) / 2.0;
            if inside(m) { a = m } else { b = m }
        }
        a
    };
    Some((base + end(-1.0), base + end(1.0)))
}

// ------------------------------------------------------------------ making and taking away

/// Adds a fix to the record, with the parts it moves; `done` makes its walked space.
fn make(w: &mut Work, key: &Text, p: &Plan) -> Result<(), SohError> {
    let what = if p.kind == LightFixKind::Window { "window" } else { "seat" };
    let group = Text::from(free_group(w, &Text::from(format!("{} {what}", p.from))));
    let regrouped = regroup(w, &p.join, &group)?;
    let glass = if p.inner.is_empty() { None } else { p.of.first().map(|id| split_glass(w, *id, &p.inner, &group)).transpose()? };
    let mut r = (*w.room(key)?).clone();
    let fix = LightFix { kind: p.kind, of: p.of.clone(), boxes: p.boxes.clone(), regrouped, glass };
    r.light.push(LightArea { group, light: InteriorLight::Bright, sunlit: false, pieces: Some(vec![]), fix: Some(fix) });
    w.set_room(key, r);
    Ok(())
}

/// Makes the room again with its fixes, and refuses when a seat didn't come out in its area.
fn done(w: &mut Work, key: &Text) -> Result<(), SohError> {
    remake(w, &Remake { rooms: vec![key.clone()], ..Remake::default() })?;
    for l in &w.room(key)?.light {
        for id in l.fix.iter().filter(|f| f.kind == LightFixKind::Seat).flat_map(|f| &f.of) {
            for s in seat_spots(w.design(), *id)? {
                if !room_void_at(w.design(), &s.at)?.is_some_and(|v| group_is(&v, &l.group)) {
                    return refuse(format!("the walkable space round part {id} couldn't be made a part of its own"));
                }
            }
        }
    }
    Ok(())
}

fn seat_spots(d: &Arc<Design>, id: PartId) -> Result<Vec<CrewSpot>, SohError> {
    Ok(crew_spots(d, Some(id))?.into_iter().filter(|s| matches!(s.kind, CrewSpotKind::Operator | CrewSpotKind::Console | CrewSpotKind::Gunner)).collect())
}

fn put_in_group(w: &mut Work, to: &[(PartId, Option<Text>)]) -> Result<(), SohError> {
    let next: Vec<Arc<Part>> = to
        .iter()
        .filter_map(|(id, g)| {
            let p = w.design().parts.held(*id)?;
            Some(Arc::new(p.with_header(PartHeader { group: g.as_ref().map(|g| g.to_units().into()), ..p.header.clone() })))
        })
        .collect();
    if next.is_empty() {
        return Ok(());
    }
    let ids = next.iter().map(|p| p.id).collect();
    let design = replace_parts(w.design(), &next);
    w.after(design, &ChangeEvent::parts(vec![], vec![], ids))
}

fn regroup(w: &mut Work, ids: &[PartId], group: &Text) -> Result<Vec<Regrouped>, SohError> {
    let had: Vec<Regrouped> = ids.iter().filter_map(|id| w.design().parts.held(*id)).map(|p| Regrouped { part: p.id, group: p.header.group.as_deref().map(Text::from_units) }).collect();
    put_in_group(w, &had.iter().map(|r| (r.part, Some(group.clone()))).collect::<Vec<_>>())?;
    Ok(had)
}

/// Puts these back in the group they had, those that are still in the fix's.
fn back_in_group(w: &mut Work, l: &LightArea, some: &dyn Fn(PartId) -> bool) -> Result<(), SohError> {
    let ours = |id: PartId| w.design().parts.held(id).is_some_and(|p| group_is(p, &l.group));
    let to: Vec<(PartId, Option<Text>)> = l.fix.iter().flat_map(|f| &f.regrouped).filter(|r| some(r.part) && ours(r.part)).map(|r| (r.part, r.group.clone())).collect();
    put_in_group(w, &to)
}

/// Gives a window other faces of the same glass. What it is tested as solid with stays: the glass is where it was.
pub(super) fn give_faces(w: &mut Work, id: PartId, faces: Arc<Mesh>) -> Result<(), SohError> {
    let r = write_mesh_faces(w.design(), &[MeshFaces { part: id, state: None, faces }])?;
    w.after(r.design, &r.change)?;
    // A joint's glass is still the joint's.
    let link = w.rooms().links.iter().find(|(_, l)| l.parts.iter().any(|o| o.part == Some(id) && !o.users)).map(|(k, _)| k.clone());
    let Some(key) = link else { return Ok(()) };
    let owner = w.owner(&key)?;
    let to_owner = invert_affine(&owner.frame)?;
    let written = w.design().parts.held(id).and_then(|p| list_mesh(p)).map(|m| Arc::new(written_of(m, &to_owner)));
    let parts = owner.parts.into_iter().map(|o| if o.part == Some(id) { OwnedPart { written: written.clone(), ..o } } else { o }).collect();
    w.set_owned(&key, parts);
    Ok(())
}

fn split_glass(w: &mut Work, id: PartId, inner: &[u32], group: &Text) -> Result<FixGlass, SohError> {
    let Some((p, m)) = w.design().parts.held(id).cloned().and_then(|p| Some((p.clone(), list_mesh(&p)?.clone()))) else { return refuse(format!("part {id} is no window with faces of its own")) };
    let outer: Vec<u32> = (0..m.faces()).filter(|f| inner.binary_search(f).is_err()).collect();
    give_faces(w, id, some_faces(&m, &outer))?;
    let new = PartId(u16::try_from(next_part_id(&w.design().parts)).map_err(|_| SohError::new("the ship has no number left for another part. Nothing was changed."))?);
    let header = PartHeader { group: Some(group.to_units().into()), ..p.header.clone() };
    let part = w.add(&Arc::new(Part { id: new, ..p.with_header(header) }))?;
    w.replace_faces(part, &some_faces(&m, inner))?;
    Ok(FixGlass { part, faces: inner.to_vec() })
}

/// A window's outer and inner faces as one mesh, the inner ones where they were; at the end when it has other faces now.
fn joined(outer: &Arc<Mesh>, inner: &Arc<Mesh>, faces: &[u32]) -> Arc<Mesh> {
    let (a, b) = (outer.faces(), inner.faces());
    let fits = b as usize == faces.len() && faces.last().is_none_or(|x| *x < a + b);
    let mut out = crate::mesh::MeshBuilder::new(0, 0);
    let (mut i, mut j) = (0, 0);
    while i + j < a + b {
        let from_inner = if fits { j < b && faces[j as usize] == i + j } else { i == a };
        if from_inner {
            out.copy_face(inner, j);
            j += 1;
        } else {
            out.copy_face(outer, i);
            i += 1;
        }
    }
    out.finish(Some(outer))
}

/// Puts a window's inner faces back among its own.
fn join_glass(w: &mut Work, window: Option<PartId>, g: &FixGlass, room: &Text) -> Result<(), SohError> {
    let mesh = |w: &Work, id: PartId| w.design().parts.held(id).and_then(|p| list_mesh(p)).cloned();
    let Some(inner) = mesh(w, g.part) else { return Ok(()) };
    let Some((id, outer)) = window.and_then(|id| Some((id, mesh(w, id)?))) else {
        // The window is gone: what is left of it is the room's.
        return put_in_group(w, &[(g.part, Some(room.clone()))]);
    };
    give_faces(w, id, joined(&outer, &inner, &g.faces))?;
    let (design, told) = delete_part(w.design(), g.part)?;
    w.after(design, &told)
}

/// Takes the fix that is area `at` of a room out of the record, and gives everything back. Its walked space goes when the room is made again.
fn undo(w: &mut Work, key: &Text, at: usize) -> Result<(), SohError> {
    let r = w.room(key)?;
    let l = r.light[at].clone();
    back_in_group(w, &l, &|_| true)?;
    if let Some((f, g)) = l.fix.as_ref().and_then(|f| Some((f, f.glass.as_ref()?))) {
        let room = r.light.first().map_or_else(|| r.name.clone(), |l| l.group.clone());
        join_glass(w, f.of.first().copied(), g, &room)?;
    }
    let mut r = (*w.room(key)?).clone();
    r.light.remove(at);
    w.set_room(key, r);
    Ok(())
}

// ------------------------------------------------------------------ following

/// Whether some room's fixes are about one of these parts, or its paths lead to one: the rooms to make again after a move of them.
pub(super) fn rooms_with_fixes_on(c: &Companion, moved: &HashSet<PartId>) -> Vec<Text> {
    let about = |r: &RoomRecord| r.light.iter().filter_map(|l| l.fix.as_ref()).any(|f| f.parts().any(|id| moved.contains(&id)));
    c.rooms.iter().flat_map(|e| e.rooms.iter()).filter(|(_, r)| about(r)).map(|(k, _)| k.clone()).collect()
}

/// Brings a room's fixes up to date before its parts are made again: a seat's area goes where the seat and its last joint are, a window's
/// walked space out of the way of rooms, and a fix whose window or seats are gone goes too. True when something of them changed.
pub(super) fn settle_fixes(w: &mut Work, key: &Text) -> Result<bool, SohError> {
    if w.room(key)?.light.iter().all(|l| l.fix.is_none()) {
        return Ok(false);
    }
    let mut changed = false;
    let mut at = 0;
    while at < w.room(key)?.light.len() {
        let r = w.room(key)?;
        let Some(f) = r.light[at].fix.clone() else {
            at += 1;
            continue;
        };
        let next = match f.kind {
            LightFixKind::Window => settled_window(w, &r, &f)?,
            LightFixKind::Seat => settled_seats(w, &r, &r.light[at], &f)?,
        };
        let Some(next) = next else {
            undo(w, key, at)?;
            w.note(format!("A fix for the dim light in {} went with the {} it was for.", r.name, if f.kind == LightFixKind::Window { "window" } else { "seat" }));
            changed = true;
            continue;
        };
        if next != f {
            let mut r = (*w.room(key)?).clone();
            r.light[at].fix = Some(next);
            w.set_room(key, r);
            changed = true;
        }
        at += 1;
    }
    Ok(changed)
}

fn settled_window(w: &Work, r: &RoomRecord, f: &LightFix) -> Result<Option<LightFix>, SohError> {
    let mesh = |id: PartId| w.design().parts.held(id).filter(|p| p.ty == WINDOW).and_then(|p| list_mesh(p));
    let lit = f.glass.as_ref().map(|g| g.part).or(f.regrouped.first().map(|r| r.part)).and_then(mesh);
    let (Some(_), Some(m), Some(b)) = (f.of.first().copied().and_then(mesh), lit, f.boxes.first()) else { return Ok(None) };
    let at = apply_point(&multiply(&r.frame, &b.at), &[0.0; 3]);
    let all = spaces(w.design(), w.companion())?;
    let faces: Vec<u32> = (0..m.faces()).collect();
    let near = box_of(m.shape.pos.view().iter()).is_some_and(|x| (0..3).all(|k| at[k] > x.min[k] - 2.0 * CARRIER_WITHIN_FT && at[k] < x.max[k] + 2.0 * CARRIER_WITHIN_FT));
    if near && !all.iter().any(|s| s.holds(&at)) {
        return Ok(Some(f.clone()));
    }
    // With no better place it stays: a light in the way is better than none.
    let boxes = match out_of_reach(w.design(), &all, m, &faces)? {
        Some(p) => vec![carrier_at(r, &p)?],
        None => f.boxes.clone(),
    };
    Ok(Some(LightFix { boxes, ..f.clone() }))
}

fn settled_seats(w: &mut Work, r: &RoomRecord, l: &LightArea, f: &LightFix) -> Result<Option<LightFix>, SohError> {
    let d = w.design().clone();
    let space = RoomSpace::new(&d, r)?;
    let (mut of, mut boxes, mut left) = (vec![], vec![], HashSet::new());
    for (i, id) in f.of.iter().enumerate() {
        let spot = if d.parts.held(*id).is_some() { seat_spots(&d, *id)?.into_iter().next() } else { None };
        let Some(spot) = spot.filter(|s| space.near(&s.at, 1.0)) else {
            left.insert(*id);
            continue;
        };
        let joint = joint_before(&d, &space, &spot.at)?;
        // Where nobody can stand just now, as while the room is being made anew, it stays where it was.
        let Some(b) = seat_box(&d, &space, r, &spot, joint.as_ref())?.or(f.boxes.get(i).copied()) else { continue };
        let was = f.boxes.get(i).filter(|_| f.boxes.len() == f.of.len());
        of.push(*id);
        boxes.push(was.filter(|a| same_box(a, &b)).copied().unwrap_or(b));
    }
    if of.is_empty() {
        return Ok(None);
    }
    if left.is_empty() {
        return Ok(Some(LightFix { of, boxes, ..f.clone() }));
    }
    // What came with a seat that left goes back to the group it had.
    let sets = station_sets(&d, Some(w.companion()))?.sets;
    let went: HashSet<PartId> = sets.iter().filter(|s| left.contains(&s.station)).flat_map(|s| s.members.iter().copied()).chain(left.iter().copied()).collect();
    back_in_group(w, l, &|id| went.contains(&id))?;
    let regrouped = f.regrouped.iter().filter(|r| !went.contains(&r.part)).cloned().collect();
    Ok(Some(LightFix { of, boxes, regrouped, ..f.clone() }))
}

fn same_box(a: &FixBox, b: &FixBox) -> bool {
    let c = |x: &FixBox, i: usize| apply_point(&x.at, &std::array::from_fn(|k| if i >> k & 1 == 1 { x.size[k] / 2.0 } else { -x.size[k] / 2.0 }));
    (0..8).all(|i| distance(&c(a, i), &c(b, i)) < SAME_PLACE_FT)
}

// ------------------------------------------------------------------ copies
//
// A copy is made of parts as they are without their fixes, and the record says which fixes there were: then a window is one part to the prop
// it belongs to, whichever of the library and the ship has the fix, and a part never keeps the group of an area that didn't come along.
// `lifted` is a whole ship so, `plain_part` one part of it, and `put_on` makes the fixes where the copy stands.

fn areas(c: &Companion) -> impl Iterator<Item = (&Text, &LightArea, &LightFix)> {
    c.rooms.iter().flat_map(|e| e.rooms.iter()).flat_map(|(k, r)| r.light.iter().filter_map(move |l| Some((k, l, l.fix.as_ref()?))))
}

/// Whether some room has a fix.
pub(crate) fn any(c: &Companion) -> bool {
    areas(c).next().is_some()
}

/// The window and the part that took its inner faces, of every fix that has one.
pub(crate) fn panes(c: &Companion) -> impl Iterator<Item = (PartId, PartId)> + '_ {
    areas(c).filter_map(|(_, _, f)| Some((*f.of.first()?, f.glass.as_ref()?.part))).filter(|x| x.0 != x.1)
}

/// Whether a part is the glass a fix made: it is nothing without its window, and is made again wherever that is copied.
pub(crate) fn is_glass(c: &Companion, id: PartId) -> bool {
    panes(c).any(|x| x.1 == id)
}

/// A part as it is without its fix: in the group it had, and a window with its inner faces. None for one that no fix changed.
pub(crate) fn plain_part(d: &Design, c: &Companion, id: PartId) -> Option<Arc<Part>> {
    let was = d.parts.held(id)?;
    let mut p = was.clone();
    for (_, l, f) in areas(c) {
        if let Some(r) = f.regrouped.iter().find(|r| r.part == id).filter(|_| group_is(&p, &l.group)) {
            p = Arc::new(p.with_header(PartHeader { group: r.group.as_ref().map(|g| g.to_units().into()), ..p.header.clone() }));
        }
        let Some(g) = f.glass.as_ref().filter(|g| g.part != id && f.of.first() == Some(&id)) else { continue };
        if let (Some(outer), Some(inner)) = (list_mesh(&p), d.parts.held(g.part).and_then(|p| list_mesh(p))) {
            let whole = joined(outer, inner, &g.faces);
            p = crate::build::prop_overrides::with_faces(&p, &whole);
        }
    }
    (!Arc::ptr_eq(&p, was)).then_some(p)
}

/// Takes every fix off a room, and gives them as they were, each window named as its own glass (`FixGlass`).
pub(super) fn lift(w: &mut Work, key: &Text) -> Result<Vec<LightArea>, SohError> {
    let mut out = vec![];
    while let Some(at) = w.room(key)?.light.iter().position(|l| l.fix.is_some()) {
        let mut l = w.room(key)?.light[at].clone();
        undo(w, key, at)?;
        let Some(f) = l.fix.as_mut().filter(|f| !f.of.is_empty()) else { continue };
        if let Some(g) = &mut f.glass {
            g.part = f.of[0];
        }
        out.push(l);
    }
    Ok(out)
}

/// A ship as copies are made of it: its parts without their fixes, and the fixes only described in its records. None when it has none.
pub(crate) fn lifted(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Option<(Arc<Design>, Arc<Companion>)>, SohError> {
    let mut keys: Vec<Text> = areas(c).map(|x| x.0.clone()).collect();
    keys.dedup();
    if keys.is_empty() {
        return Ok(None);
    }
    let mut w = Work::reading(&State::new(d.clone(), c.clone()))?;
    for k in &keys {
        let all = lift(&mut w, k)?;
        let mut r = (*w.room(k)?).clone();
        r.light.extend(all);
        w.set_room(k, r);
    }
    Ok(Some((w.design().clone(), w.companion().clone())))
}

/// The faces of a window that go into its fix: those that did, while they still look into the room, else those that do now.
fn faces_to_split(w: &Work, r: &RoomRecord, id: PartId, was: &[u32]) -> Result<Vec<u32>, SohError> {
    let Some(m) = w.design().parts.held(id).and_then(|p| list_mesh(p)) else { return Ok(vec![]) };
    let now = inner_faces(m, &RoomSpace::new(w.design(), r)?);
    let fits = !was.is_empty() && was.iter().all(|f| *f < m.faces());
    Ok(if fits && (now.is_empty() || was.iter().all(|f| now.contains(f))) { was.to_vec() } else { now })
}

/// Makes fixes that `lift` described in a room, for parts that are as they were without. Each has a group that is free. Their walked spaces
/// come when the room is made again. One that is about nothing here is left out.
pub(super) fn put_on(w: &mut Work, key: &Text, areas: &[LightArea]) -> Result<(), SohError> {
    for l in areas {
        let there = |id: PartId| w.design().parts.held(id).is_some().then_some(id);
        let Some(f) = l.fix.as_ref().and_then(|f| f.through(&there)) else { continue };
        let r = w.room(key)?;
        let mine = |id: &PartId| w.design().parts.held(*id).is_some_and(|p| r.light.iter().any(|x| x.fix.is_none() && group_is(p, &x.group)));
        let mut join: Vec<PartId> = f.regrouped.iter().map(|x| x.part).filter(mine).collect();
        let mut inner = vec![];
        if f.kind == LightFixKind::Window {
            let id = f.of[0];
            let all = list_mesh(match w.design().parts.held(id) { Some(p) => p, None => continue }).map_or(0, |m| m.faces()) as usize;
            if let Some(g) = &f.glass {
                inner = faces_to_split(w, &r, id, &g.faces)?;
            }
            if inner.len() == all && mine(&id) {
                (inner, join) = (vec![], vec![id]);
            }
            if inner.is_empty() && join.is_empty() {
                w.note(format!("The window in {} has no side that looks into the room now, so its fix for the dim light is gone.", r.name));
                continue;
            }
        }
        let regrouped = regroup(w, &join, &l.group)?;
        let glass = if inner.is_empty() { None } else { Some(split_glass(w, f.of[0], &inner, &l.group)?) };
        let mut r = (*w.room(key)?).clone();
        r.light.push(LightArea { fix: Some(LightFix { regrouped, glass, ..f }), ..l.clone() });
        w.set_room(key, r);
    }
    Ok(())
}

/// Takes a room's window fixes off that are for one of these parts, before those become another room's. Whether there were any. A seat's
/// goes by itself when the seat isn't in the room any more.
pub(super) fn leave(w: &mut Work, key: &Text, ids: &[PartId]) -> Result<bool, SohError> {
    let mut any = false;
    let theirs = |l: &LightArea| l.fix.as_ref().is_some_and(|f| f.kind == LightFixKind::Window && f.of.iter().any(|id| ids.contains(id)));
    while let Some(at) = w.room(key)?.light.iter().position(theirs) {
        undo(w, key, at)?;
        any = true;
    }
    Ok(any)
}

/// Has the fixes that name one of these parts go where those are now, with the rooms' walked spaces. Whether one did.
pub(crate) fn go_along(w: &mut Work, moved: &HashSet<PartId>) -> Result<bool, SohError> {
    let mut again = vec![];
    for k in rooms_with_fixes_on(w.companion(), moved) {
        if settle_fixes(w, &k)? {
            again.push(k);
        }
    }
    if again.is_empty() {
        return Ok(false);
    }
    remake(w, &Remake { rooms: again.clone(), quiet: again, ..Remake::default() })?;
    Ok(true)
}

/// The fixes taken off the rooms of some placed props while those are brought to another state, by room.
#[derive(Default)]
pub(crate) struct Lifted(Vec<(Text, Vec<LightArea>)>);

impl Lifted {
    /// Takes off the fixes in the rooms of these copies, and those that name a part of them.
    pub(crate) fn round(w: &mut Work, placed: &[PlacedProp]) -> Result<Lifted, SohError> {
        let parts: HashSet<PartId> = placed.iter().flat_map(|p| p.parts.iter().map(|x| x.id)).collect();
        let mut keys = rooms_with_fixes_on(w.companion(), &parts);
        keys.extend(placed.iter().filter_map(|p| p.room.as_ref()).flat_map(|r| r.rooms.values().cloned()));
        let mut out = vec![];
        for k in keys {
            if out.iter().any(|(x, _)| *x == k) || !areas(w.companion()).any(|x| *x.0 == k) {
                continue;
            }
            let all = lift(w, &k)?;
            out.push((k, all));
        }
        Ok(Lifted(out))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Those of a room, for the caller to put on again.
    pub(super) fn take(&mut self, key: &Text) -> Vec<LightArea> {
        self.0.iter().position(|x| x.0 == *key).map_or_else(Vec::new, |i| self.0.remove(i).1)
    }

    /// Makes those that nobody took again, where their rooms still are.
    pub(crate) fn put_back(self, w: &mut Work) -> Result<(), SohError> {
        let mut rooms = vec![];
        for (k, all) in self.0 {
            if w.room(&k).is_ok() {
                put_on(w, &k, &all)?;
                rooms.push(k);
            }
        }
        if rooms.is_empty() { Ok(()) } else { remake(w, &Remake { rooms: rooms.clone(), quiet: rooms, ..Remake::default() }) }
    }
}

/// The fixes a copy has after its library's room went from `was` to `now`, all described: `here` with what the library gave and took away
/// since. One made here stays, one taken off here stays off. Two are the same fix when they share a window or a seat.
pub(super) fn merged_fixes(here: &[LightArea], was: &[LightArea], now: &[LightArea]) -> Vec<LightArea> {
    let same = |a: &LightArea, b: &LightArea| a.fix.as_ref().zip(b.fix.as_ref()).is_some_and(|(a, b)| a.kind == b.kind && a.of.iter().any(|id| b.of.contains(id)));
    let find = |l: &[LightArea], x: &LightArea| l.iter().find(|y| same(x, y)).cloned();
    let of = |l: &LightArea| l.fix.as_ref().map(|f| f.of.clone());
    let mut out: Vec<LightArea> = vec![];
    for x in here {
        match (find(was, x), find(now, x)) {
            (Some(_), None) => {}
            // The library put other seats together since: its way, in the group this one has.
            (Some(a), Some(b)) if of(&a) != of(&b) => {
                if find(&out, &b).is_none() {
                    out.push(LightArea { group: x.group.clone(), ..b });
                }
            }
            _ => out.push(x.clone()),
        }
    }
    let new: Vec<LightArea> = now.iter().filter(|x| find(here, x).is_none() && find(was, x).is_none()).cloned().collect();
    out.extend(new);
    out
}

// ------------------------------------------------------------------ the edits

impl Op for ApplyDimFixes {
    fn label(&self) -> String {
        "Fix the dim light".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let key = w.key(&self.room)?;
        let r = w.room(&key)?;
        if self.keys.is_empty() {
            return refuse("name at least one fix: dimFixes lists them");
        }
        let all = plans(w.design(), w.companion(), &key)?;
        let made: HashSet<String> = r.light.iter().filter_map(|l| Some(key_of(l.fix.as_ref()?.kind, &l.fix.as_ref()?.of, &l.group))).collect();
        for (i, k) in self.keys.iter().enumerate() {
            if self.keys[..i].contains(k) || made.contains(k) {
                continue;
            }
            let Some(p) = all.iter().find(|p| key_of(p.kind, &p.of, &p.from) == *k) else {
                return refuse(format!("{} has no fix \"{k}\": dimFixes lists those it can have, for a room that is Dim", r.name));
            };
            make(&mut w, &key, p)?;
        }
        if w.room(&key)?.light.len() > r.light.len() {
            done(&mut w, &key)?;
            w.note("These places stay bright when the crew change the light in the room: each is a room of its own to the game.");
        }
        Ok(w.finish(before))
    }
}

impl Op for RemoveDimFix {
    fn label(&self) -> String {
        "Remove the fix".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let key = w.key(&self.room)?;
        let r = w.room(&key)?;
        let at = r.light.iter().position(|l| l.fix.as_ref().is_some_and(|f| key_of(f.kind, &f.of, &l.group) == self.key));
        let Some(at) = at else { return refuse(format!("{} has no fix \"{}\"", r.name, self.key)) };
        undo(&mut w, &key, at)?;
        remake(&mut w, &Remake { rooms: vec![key], ..Remake::default() })?;
        Ok(w.finish(before))
    }
}

// ------------------------------------------------------------------ in words

/// What a Dim room does to its windows and its people, with the way out of each; nothing for a room that isn't Dim, or that has its fixes.
/// Works for a room with no record too, by one of its parts. Drafts for the owner's text pass.
pub fn dim_room_notes(d: &Arc<Design>, c: &Arc<Companion>, rooms: &[RoomRef]) -> Result<Vec<String>, SohError> {
    let mut out: Vec<String> = vec![];
    let mut say = |s: String| if !out.contains(&s) { out.push(s) };
    for room in rooms {
        let place = super::room_light::lit_room(d, c, room)?;
        let dim: Vec<&Text> = place.groups.iter().filter(|g| super::room_light::stored_light(d, g) == InteriorLight::Dim).collect();
        if dim.is_empty() {
            continue;
        }
        let here = |p: &Part| dim.iter().any(|g| group_is(p, g));
        let of = |n: usize, one: &str| if n == 1 { format!("One {one}") } else { format!("{n} {one}s") };
        let mut windows = 0;
        for p in d.parts.iter().filter(|p| p.ty == WINDOW && here(p)) {
            // One with its inner side already in a group of its own has nothing left that looks in.
            let fixed = c.rooms.iter().flat_map(|e| e.rooms.values()).flat_map(|r| &r.light).filter_map(|l| l.fix.as_ref()).any(|f| f.of.contains(&p.id));
            windows += usize::from(!fixed);
        }
        if windows > 0 {
            say(format!("{} in {} glow{} only as much as the room, so the glass looks dark. Give the inner side of the glass a light of its own.", of(windows, "window"), place.name, if windows == 1 { "s" } else { "" }));
        }
        let mut seats = 0;
        for s in crew_spots(d, None)?.iter().filter(|s| matches!(s.kind, CrewSpotKind::Operator | CrewSpotKind::Console | CrewSpotKind::Gunner)) {
            seats += usize::from(room_void_at(d, &s.at)?.is_some_and(|v| here(&v)));
        }
        if seats > 0 {
            say(format!("{} in {} {} in the dim light, so whoever sits there is hard to see. Give each seat a light area of its own.", of(seats, "seat"), place.name, if seats == 1 { "is" } else { "are" }));
        }
        if super::room_light::is_baked(d, c, &place.parts) {
            say(format!("The light baked into {} stays on when the crew turn the room dark.", place.name));
        }
    }
    Ok(out)
}

/// The room voids that only carry a window's light: no room is missing round them (checks_shape.rs `unanswered`).
pub(super) fn carriers(d: &Design, c: &Companion) -> Vec<PartId> {
    let all = c.rooms.iter().flat_map(|e| e.rooms.values()).flat_map(|r| r.parts.iter());
    all.filter(|p| p.job == OwnedJob::Light).filter_map(|p| p.part).filter(|id| d.parts.held(*id).is_some_and(|p| p.ty == ROOM_VOID)).collect()
}
