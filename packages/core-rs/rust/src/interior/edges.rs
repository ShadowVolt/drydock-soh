// SPDX-License-Identifier: MIT
//! The edges of a walked space, and whether anything holds people at them. In the game the edge of a
//! void stops nobody: only barriers and solid hull do. Each edge is tried with the game's own step test, `path_blocked`
//! (geometry/movement.rs), doors shut, flying and landed.

use super::extent::refuse;
use super::given::RoomRef;
use super::make::{remake, remake_edges, Remake};
use super::openings::openings_of;
use super::platforms::{floats_at, held_edges, host_of, platform_of, platforms_in, with_held_edges};
use super::raise::Of;
use super::rim::{LIP_FT, LIP_PAST_FT};
use super::room_hull::walked_at_hull;
use super::runs::run_surfaces;
use super::shape::{listed, pieces_of, raise_pieces, walked_from, walked_record, MIDDLE_FT, ROUND_WALL_FT, SET_IN_FT};
use super::steps::feet_at;
use super::work::Work;
use crate::build::doorway::SIDE_REACH_FT;
use crate::build::hull::kernel::inside2;
use crate::build::room_owned::WantedPart;
use crate::build::shapes::faces_from_polygons;
use crate::companion::{Companion, DesignState, DoorsAre, GearIs, OwnedJob, RoomLinkKind, RoomRecord, RoomSurfaces, Run, Space, Text};
use crate::format::part_types::{BARRIER, HULL, WINDOW};
use crate::geometry::movement::{height_above_floor, path_blocker};
use crate::geometry::normals::Welder;
use crate::geometry::rasterise::{mesh_tris, tri_collapsed, tri_normal};
use crate::geometry::rays::find_nearest_face;
use crate::geometry::silhouette::point_on_segment;
use crate::geometry::state::flight_state;
use crate::geometry::voids::{void_containing, voids_of, VoidKind};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::model::index::Box3;
use crate::model::mat4::{apply_point, apply_vector, invert_affine, multiply, Mat4};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::transform::transform_faces;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::planned::Makers;
use crate::vec3::{add_scaled, cross, distance, dot, length, lerp, newell, scale, sub, unit_div_or_same, Bounds, Vec2, Vec3};
use std::collections::HashMap;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("setRoomEdge", |a, _| Ok(Arc::new(SetRoomEdge { room: a.typed(0, "setRoomEdge: room")?, edge: a.typed(1, "setRoomEdge: edge")?, open: a.typed(2, "setRoomEdge: open")? })));
}

/// An edge is tried every foot along it, at these heights over the floor, by a step from just inside to a foot outside.
pub const EVERY_FT: f64 = 1.0;
pub const HEIGHTS_FT: [f64; 3] = [1.65, 3.0, 4.5];
pub const FROM_INSIDE_FT: f64 = 0.1;
pub const TO_OUTSIDE_FT: f64 = 1.0;
/// An edge barrier is an upright sheet from the floor to this height, or to the top of the space if that is lower.
pub const EDGE_BARRIER_FT: f64 = 12.0;
/// A sheet smaller than this many square feet holds nobody.
const LEAST_SHEET_FT2: f64 = 1e-3;

/// The edges for which somebody chose what the room wouldn't have by itself, by their keys. A platform's edges are open until they are held; any other room's are held where people would fall
/// until they are left open.
pub(super) fn chosen_edges(r: &RoomRecord) -> Vec<Text> {
    if platform_of(r).is_some() { held_edges(r) } else { r.open_edges.clone() }
}

/// The record with these edges chosen in place of those it has.
pub(super) fn with_chosen_edges(r: &RoomRecord, edges: Vec<Text>) -> RoomRecord {
    if platform_of(r).is_some() {
        RoomRecord { extra: with_held_edges(r.extra.clone(), &edges), ..r.clone() }
    } else {
        RoomRecord { open_edges: edges, ..r.clone() }
    }
}

/// Which edges of a room are open on purpose.
struct Choice {
    platform: bool,
    chosen: Vec<Text>,
}

impl Choice {
    fn of(r: &RoomRecord) -> Choice {
        Choice { platform: platform_of(r).is_some(), chosen: chosen_edges(r) }
    }

    fn is_open(&self, key: &str) -> bool {
        self.chosen.iter().any(|k| *k == *key) != self.platform
    }
}

/// Leaves an edge open on purpose, or has Drydock hold it.
#[derive(Clone)]
pub struct SetRoomEdge {
    pub room: RoomRef,
    /// Its key, as `room_edges` gives it, or `ALL_EDGES`.
    pub edge: Text,
    pub open: bool,
}

/// Every edge of the room at once.
const ALL_EDGES: &str = "all";

impl Op for SetRoomEdge {
    fn label(&self) -> String {
        if self.edge == *ALL_EDGES { "Change all edges" } else { "Change an edge" }.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let key = w.key(&self.room)?;
        let r = w.room(&key)?;
        let all = self.edge == *ALL_EDGES;
        let mut chosen = chosen_edges(&r);
        chosen.retain(|k| !all && *k != self.edge);
        if self.open != platform_of(&r).is_some() {
            let mut known: Vec<String> = vec![];
            for e in room_edges(w.design(), w.companion(), &key)? {
                if !known.contains(&e.key) {
                    known.push(e.key);
                }
            }
            if all {
                chosen = known.into_iter().map(Text::from).collect();
            } else if known.iter().any(|k| self.edge == *k.as_str()) {
                chosen.push(self.edge.clone());
            } else {
                known.sort();
                return refuse(format!("{} has no edge {}; its edges are {}", r.name, self.edge, listed(&known)));
            }
        }
        w.set_room(&key, with_chosen_edges(&r, chosen));
        // A barrier somebody deleted comes back to an edge that is to be held.
        let back: Vec<String> = r.parts.iter().filter(|p| !self.open && p.job == OwnedJob::Edge && p.part.is_none() && (all || p.key == self.edge)).map(|p| p.key.to_string()).collect();
        if platform_of(&r).is_some() {
            // Its place in the room round it goes by which of its sides are held (inside.rs).
            remake(&mut w, &Remake { rooms: vec![key.clone()], bring_back: back, ..Remake::default() })?;
        } else {
            remake_edges(&mut w, &key, &back)?;
        }
        Ok(w.finish(before))
    }
}

named! {
    /// What stands behind an edge. `Goes on`: another walked space. `Open`: on purpose, and a platform's until it is held. `No`: nothing, so people fall out.
    pub enum Holds {
        Hull = "hull",
        Window = "window",
        Barrier = "barrier",
        GoesOn = "goes-on",
        Open = "open",
        No = "no",
    }
}

/// One side of a room's walked space, in the ship. Its key names the piece's side, as "p1.3".
#[derive(Clone)]
pub struct RoomEdge {
    pub key: String,
    pub holds: Holds,
    pub a: Vec3,
    pub b: Vec3,
    /// The part that holds it, when one does along its whole length.
    pub by: Option<PartId>,
}

/// The foot of a wall of the walked space, in the room's frame.
struct Foot {
    key: String,
    /// The wall's lowest line, and its highest over the same places.
    low: [Vec3; 2],
    high: [Vec3; 2],
    /// The floor under it: the wall itself starts higher where a lower space goes on beyond.
    floor: [Vec3; 2],
    /// Up out of the floor, and out of the room.
    up: Vec3,
    out: Vec3,
}

/// What a step over a part of an edge meets, worst last.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Met {
    Part(PartId),
    GoesOn,
    /// Told of a platform alone: whoever steps off floats.
    Floats,
    Nothing,
}

const SHUT: [DesignState; 2] = [
    DesignState { doors: DoorsAre::Closed, gear: GearIs::Retracted, can_unlock_doors: true, apart: None },
    DesignState { doors: DoorsAre::Closed, gear: GearIs::Extended, can_unlock_doors: true, apart: None },
];

/// The walls' feet as the record draws them; from the walked parts themselves where the user shaped one, a fit did, or the hull cut them.
fn feet(d: &Arc<Design>, c: &Arc<Companion>, key: &Text, r: &Arc<RoomRecord>) -> Result<Vec<Foot>, SohError> {
    let r = &walked_record(c, key, r)?;
    if walked_from(r).is_none() {
        return Ok(vec![]);
    }
    let walked = |users: bool| r.parts.iter().any(|p| p.job == OwnedJob::Walked && if users { p.users } else { p.part.is_some() });
    let drawn = if walked(true) { None } else { feet_drawn(r)? };
    match drawn {
        Some(l) if !(walked_at_hull(r) && walked(false)) => Ok(l),
        drawn => feet_walked(d, r, &drawn.unwrap_or_default()),
    }
}

/// None for a space that isn't drawn.
fn feet_drawn(r: &Arc<RoomRecord>) -> Result<Option<Vec<Foot>>, SohError> {
    let Some((space, o)) = walked_from(r) else { return Ok(Some(vec![])) };
    Ok(Some(match space {
        Space::Run(run) => {
            let by_ft = o.set_in_ft.unwrap_or(SET_IN_FT).min(run.width / 2.0 - 0.1).max(0.0);
            let s = run_surfaces(&Run { width: run.width - 2.0 * by_ft, ..run.clone() }, &RoomSurfaces { floor: true, walls: true, ceiling: false })?;
            let of: HashMap<u32, &String> = s.of.iter().flat_map(|(k, l)| l.iter().map(move |f| (*f, k))).collect();
            let key = |f: u32| of.get(&f).map_or("", |k| k.as_str());
            feet_of_mesh(&s.faces, true, &|f, _| key(f).starts_with("floor"), &|f, _| key(f).strip_prefix("wall ").map(str::to_owned))
        }
        Space::Fit { .. } | Space::Filled { .. } | Space::Body(_) => return Ok(None),
        s => {
            let pieces = pieces_of(s);
            if pieces.is_empty() {
                return Ok(Some(vec![]));
            }
            let mut out = vec![];
            for w in raise_pieces(pieces, &o, ROUND_WALL_FT, true)?.raised.bodies.iter().flat_map(|b| &b.walls) {
                let Of::Wall(piece, side) = w.of else { continue };
                let at = |z: [f64; 2]| [[w.a[0], w.a[1], z[0]], [w.b[0], w.b[1], z[1]]];
                let along = unit_div_or_same(&[w.b[0] - w.a[0], w.b[1] - w.a[1], 0.0]);
                out.push(Foot { key: format!("{}.{side}", pieces[piece].id), low: at(w.low), high: at(w.high), floor: at(w.floor), up: [0.0, 0.0, 1.0], out: [along[1], -along[0], 0.0] });
            }
            out
        }
    }))
}

/// Of the walked parts there are. A place names each, or the side of `drawn` that it lies on.
fn feet_walked(d: &Arc<Design>, r: &Arc<RoomRecord>, drawn: &[Foot]) -> Result<Vec<Foot>, SohError> {
    /// How far off a drawn side one may lie: a cut to the hull leaves it where it was.
    const ON_SIDE_FT: f64 = 0.05;
    let to_room = invert_affine(&r.frame)?;
    let mut out = vec![];
    for p in r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| d.parts.held(p.part?)) {
        let up = crate::checks::geometry_checks::room_void_gravity_up(d, p.id)?;
        let up = unit_div_or_same(&apply_vector(&to_room, &up));
        for m in p.meshes() {
            let m = transform_faces(m, &to_room)?;
            let named = |_: u32, at: &Vec3| Some(name_at(at));
            out.extend(feet_of_mesh(&m, false, &|_, n| dot(n, &up) > 0.5, &named));
        }
    }
    let mut ends = vec![];
    for mut e in out {
        if seam(d, r, &e)? {
            continue;
        }
        let middle = lerp(&e.low[0], &e.low[1], 0.5);
        if let Some(f) = drawn.iter().find(|f| dot(&f.out, &e.out) > 0.99 && distance(&middle, &point_on_segment(&middle, &f.floor[0], &f.floor[1])) < ON_SIDE_FT) {
            e.key = f.key.clone();
        }
        ends.push(e);
    }
    Ok(ends)
}

/// The name of an edge by its middle, in the room's frame.
pub(crate) fn name_at(at: &Vec3) -> String {
    format!("at {:.0},{:.0},{:.0}", at[0], at[1], at[2]).replace("-0", "0")
}

/// The companion of a ship scaled by `s`, with the edges its rooms have open, or a platform held, and that are named by their place (`name_at`) found again: whole feet of a place
/// don't scale. `was` is the ship before, `d` and `c` after.
pub(crate) fn open_after_scale(was: &State, d: &Arc<Design>, c: &Arc<Companion>, s: f64) -> Result<Arc<Companion>, SohError> {
    let (Some(old), Some(new)) = (was.companion().rooms.as_ref(), c.rooms.as_ref()) else { return Ok(c.clone()) };
    let by_place = |k: &Text| k.as_str().is_some_and(|k| k.starts_with("at "));
    let mut out = (**new).clone();
    let mut changed = false;
    for (key, r) in old.rooms.iter().filter(|(_, r)| chosen_edges(r).iter().any(by_place)) {
        let Some(after) = new.rooms.get(key) else { continue };
        let (before, now) = (feet(was.design(), was.companion(), key, r)?, feet(d, c, key, after)?);
        let middle = |f: &Foot| lerp(&f.low[0], &f.low[1], 0.5);
        let (had, mut open): (Vec<Text>, Vec<Text>) = (chosen_edges(after), vec![]);
        for k in &had {
            let named: Vec<Vec3> = before.iter().filter(|f| by_place(k) && *k == *f.key.as_str()).map(|f| scale(&middle(f), s)).collect();
            let found: Vec<Text> = named.iter().filter_map(|p| now.iter().find(|f| distance(&middle(f), p) < 0.05)).map(|f| f.key.clone().into()).collect();
            let found = if found.is_empty() { vec![k.clone()] } else { found };
            found.into_iter().for_each(|k| if !open.contains(&k) { open.push(k) });
        }
        if open != had {
            out.rooms.insert(key.clone(), Arc::new(with_chosen_edges(after, open)));
            changed = true;
        }
    }
    Ok(if changed { Arc::new(Companion { rooms: Some(Arc::new(out)), ..(**c).clone() }) } else { c.clone() })
}

/// Whether another walked part of the same room goes on past the whole of a wall, on a floor people step onto: where two patches meet, which is
/// no edge. A turned room has thousands of these and hardly any other.
fn seam(d: &Arc<Design>, r: &RoomRecord, e: &Foot) -> Result<bool, SohError> {
    let n = (distance(&e.low[0], &e.low[1]) / EVERY_FT).ceil().max(1.0);
    let up = apply_vector(&r.frame, &e.up);
    for i in 0..n as usize {
        let foot = lerp(&e.floor[0], &e.floor[1], (i as f64 + 0.5) / n);
        let at = apply_point(&r.frame, &add_scaled(&add_scaled(&foot, &e.up, MIDDLE_FT), &e.out, TO_OUTSIDE_FT));
        let on = void_containing(d, &at, flight_state(), Some(&[VoidKind::Room]), None)?;
        let own = on.is_some_and(|v| r.parts.iter().any(|p| p.job == OwnedJob::Walked && p.part == Some(v.id)));
        if !own || height_above_floor(d, &at, flight_state(), Some(&up))? > 2.0 * MIDDLE_FT {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The feet of walls in a mesh: the edges a floor shares with a steeper face. `inward`: the faces look into the room, as surfaces do, not out
/// of it as a shell's. `is_floor` is given a face and its normal into the room; `name` a wall's face and the middle of its foot.
fn feet_of_mesh(m: &Arc<Mesh>, inward: bool, is_floor: &dyn Fn(u32, &Vec3) -> bool, name: &dyn Fn(u32, &Vec3) -> Option<String>) -> Vec<Foot> {
    let mut w = Welder::new();
    let faces: Vec<u32> = (0..m.faces()).flat_map(|f| m.tris(f).map(move |_| f)).collect();
    let tris: Vec<([Vec3; 3], [u32; 3], Vec3, u32)> = mesh_tris(m)
        .zip(faces)
        .filter(|(t, _)| !tri_collapsed(t))
        .map(|(t, f)| (t, t.map(|p| w.id(&p)), scale(&tri_normal(&t), if inward { 1.0 } else { -1.0 }), f))
        .collect();
    let mut walls: HashMap<(u32, u32), usize> = HashMap::new();
    for (i, (_, ids, n, f)) in tris.iter().enumerate().filter(|(_, t)| !is_floor(t.3, &t.2)) {
        if name(*f, &[0.0; 3]).is_some() && n.iter().all(|x| x.is_finite()) {
            for k in 0..3 {
                let (a, b) = (ids[k], ids[(k + 1) % 3]);
                walls.insert((a.min(b), a.max(b)), i);
            }
        }
    }
    let mut out = vec![];
    for (t, ids, up, _) in tris.iter().filter(|t| is_floor(t.3, &t.2)) {
        for k in 0..3 {
            let (i, j) = (ids[k], ids[(k + 1) % 3]);
            let Some((_, _, n, f)) = walls.get(&(i.min(j), i.max(j))).map(|x| &tris[*x]) else { continue };
            let (mut a, mut b) = (t[k], t[(k + 1) % 3]);
            // Out of the room, square to the edge and to the floor's up.
            let level = |v: &Vec3| add_scaled(v, up, -dot(v, up));
            let far = scale(&unit_div_or_same(&level(n)), -1.0);
            if dot(n, up).abs() > 0.8 || distance(&a, &b) < 1e-3 {
                continue;
            }
            if dot(&cross(&sub(&b, &a), up), &far) < 0.0 {
                (a, b) = (b, a);
            }
            let tall = m.shape.pos.view().iter_of(m.corners(*f)).map(|p| dot(&sub(p, &a), up)).fold(0.0, f64::max);
            let mid = lerp(&a, &b, 0.5);
            let Some(key) = name(*f, &mid) else { continue };
            let high = [add_scaled(&a, up, tall), add_scaled(&b, up, tall)];
            out.push(Foot { key, low: [a, b], high, floor: [a, b], up: *up, out: far });
        }
    }
    out
}

/// A way through a room's side, in the room's frame: one of its own joints but a window, or of a platform's in it, whose joints are in the same walls. People go through it, whatever else is
/// behind it.
struct Way {
    at: Mat4,
    inv: Mat4,
    outline: Vec<Vec2>,
}

/// What the edges of a room are tried with beside the ship.
struct Trial {
    ways: Vec<Way>,
    /// Where flights meet the floor (steps.rs `feet_at`), in the room's frame: no edge is held across one.
    feet: Vec<[Vec3; 4]>,
    platform: bool,
    /// People float in the room, so wherever another walked space begins they go on: there is no floor to fall to.
    floats: bool,
}

impl Trial {
    fn of(c: &Companion, key: &Text, r: &RoomRecord) -> Result<Trial, SohError> {
        let Some(e) = &c.rooms else { return Ok(Trial { ways: vec![], feet: vec![], platform: false, floats: false }) };
        let is_window = |l: &Text| e.links.get(l).is_some_and(|l| l.kind == RoomLinkKind::Window);
        let to_room = invert_affine(&r.frame)?;
        let mut ways = vec![];
        for k in std::iter::once(key.clone()).chain(platforms_in(e, key)).chain(host_of(e, key)) {
            let Some(of) = e.rooms.get(&k) else { continue };
            let to = multiply(&to_room, &of.frame);
            for (_, o) in openings_of(c, &k)?.into_iter().filter(|(l, _)| !is_window(l)) {
                let at = multiply(&to, &o.at);
                ways.push(Way { at, inv: invert_affine(&at)?, outline: o.straight() });
            }
        }
        Ok(Trial { ways, feet: feet_at(e, key)?, platform: platform_of(r).is_some(), floats: !r.gravity.is_empty() && r.gravity.iter().all(|g| !g.on) })
    }
}

impl Trial {
    /// How far before or behind an edge a mouth may be to count as one in its wall: a room's may lean, and be that far from over its foot at the top of a barrier.
    fn reach_ft(&self) -> f64 {
        if self.platform { SIDE_REACH_FT } else { EDGE_BARRIER_FT }
    }
}

impl Way {
    /// Whether somebody at `p` who goes `out` of the room goes through it.
    fn takes(&self, p: &Vec3, out: &Vec3) -> bool {
        let (q, to) = (apply_point(&self.inv, p), apply_vector(&self.inv, out));
        // Its +z is into the room.
        if to[2] > -0.5 {
            return false;
        }
        let far = -q[2] / to[2];
        far.abs() <= SIDE_REACH_FT && inside2(&[q[0] + far * to[0], q[1] + far * to[1]], &self.outline)
    }

    /// Where a way that begins over the floor comes through an upright sheet over an edge: from and to along it, as shares, and how far over the floor it begins. As much more to either side as
    /// its mouth is before or behind the sheet, for whoever leaves it at a slant. None for one that leads elsewhere, or that people at the edge walk through (`met_at`).
    fn over(&self, e: &Foot, reach_ft: f64) -> Option<(f64, f64, f64)> {
        if apply_vector(&self.inv, &e.out)[2] > -0.5 {
            return None;
        }
        let line = sub(&e.floor[1], &e.floor[0]);
        let along = add_scaled(&line, &e.up, -dot(&line, &e.up));
        let long = length(&along);
        let l: Vec<Vec3> = self.outline.iter().map(|p| sub(&apply_point(&self.at, &[p[0], p[1], 0.0]), &e.floor[0])).collect();
        let far = l.iter().map(|p| dot(p, &e.out)).sum::<f64>() / l.len().max(1) as f64;
        if l.is_empty() || long < 1e-6 || far.abs() > reach_ft {
            return None;
        }
        let ends = |f: &dyn Fn(&Vec3) -> f64| l.iter().map(f).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
        let (from, to) = ends(&|p| dot(p, &along) / (long * long));
        let (low, high) = ends(&|p| dot(p, &e.up) - dot(&line, &e.up) * (dot(p, &along) / (long * long)));
        let more = far.abs() / long;
        (low > HEIGHTS_FT[0] && high > low).then_some((from - more, to + more, low))
    }
}

/// Whether people who come to `at` in another walked space find a floor there, `least` below them at most. Of spaces that share a place the game takes one by chance, so each is asked: over a
/// hall people would fall, but not where a doorway stands in it.
fn goes_on(d: &Arc<Design>, at: &Vec3, up: &Vec3, least: f64) -> Result<bool, SohError> {
    let s = flight_state();
    if void_containing(d, at, s, Some(&[VoidKind::Room]), None)?.is_none() {
        return Ok(false);
    }
    if height_above_floor(d, at, s, Some(up))? <= least {
        return Ok(true);
    }
    let down = scale(up, -1.0);
    for (_, _, v) in voids_of(d).meeting(&Box3::around(&Bounds { min: *at, max: *at })) {
        let near = |m: &Arc<Mesh>| find_nearest_face(m, at, &down).is_some_and(|f| distance(&f.loc, at) <= least);
        if v.kind() == VoidKind::Room && v.places(s).iter().any(near) && v.holds(d, at, s)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the hull stops whoever is a hair's breadth past an edge, whatever way they go on: `at` gives the place so far out of the room and so far along the edge. One long step square to the edge
/// doesn't tell. The game lets nobody step past the middle of a hull part's shape, which holds such a step over an edge that lies there and hardly any other; and it asks a picture of the hull with
/// pixels half a meter wide, so where a room ends at a slanting hull it stops people at one place and not at the next.
fn hull_holds(d: &Arc<Design>, s: &DesignState, at: &dyn Fn(f64, f64) -> Vec3) -> Result<bool, SohError> {
    /// From and to, out of the room and along the edge: two steps square to it, and two at a slant.
    const STEPS: [[[f64; 2]; 2]; 4] = [[[0.01, 0.0], [0.1, 0.0]], [[0.12, 0.0], [0.22, 0.0]], [[0.01, 0.0], [0.1, 0.12]], [[0.01, 0.0], [0.1, -0.12]]];
    for [from, to] in STEPS {
        let to = at(to[0], to[1]);
        // One that ends in another walked space leads nobody out.
        if path_blocker(d, &at(from[0], from[1]), &to, s)?.is_none() && void_containing(d, &to, s, None, None)?.is_none() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// What a step meets at share `t` of an edge, at every height a body's middle can have there. A place that one of the room's joints opens goes on.
fn met_at(d: &Arc<Design>, r: &RoomRecord, by: &Trial, e: &Foot, t: f64) -> Result<Met, SohError> {
    let met = stepped_at(d, r, by, e, t)?;
    let foot = lerp(&e.floor[0], &e.floor[1], t);
    let on_steps = |q: &[Vec3; 4]| (q[0][2] - foot[2]).abs() < MIDDLE_FT && inside2(&[foot[0], foot[1]], &q.map(|p| [p[0], p[1]]));
    // One that begins higher over the floor opens only the heights it takes people at (`stepped_at`).
    let opened = || by.feet.iter().any(on_steps) || by.ways.iter().filter(|w| w.over(e, by.reach_ft()).is_none()).any(|w| HEIGHTS_FT.iter().any(|h| w.takes(&add_scaled(&foot, &e.up, *h), &e.out)));
    Ok(if matches!(met, Met::Floats | Met::Nothing) && opened() { Met::GoesOn } else { met })
}

fn stepped_at(d: &Arc<Design>, r: &RoomRecord, by: &Trial, e: &Foot, t: f64) -> Result<Met, SohError> {
    let [low, high, floor] = [&e.low, &e.high, &e.floor].map(|l| lerp(&l[0], &l[1], t));
    let over = |p: &Vec3| dot(&sub(p, &floor), &e.up);
    let (from, to) = (over(&low), over(&high));
    let mut heights: Vec<f64> = HEIGHTS_FT.into_iter().filter(|h| *h > from && *h < to).collect();
    if heights.is_empty() {
        // A wall that starts over everyone's middle holds nobody.
        if from > HEIGHTS_FT[2] || to - from < 0.01 {
            return Ok(Met::GoesOn);
        }
        heights.push((from + to) / 2.0);
    }
    let up = apply_vector(&r.frame, &e.up);
    let along = unit_div_or_same(&sub(&e.low[1], &e.low[0]));
    let mut worst: Option<Met> = None;
    for h in heights {
        let at = |out: f64| apply_point(&r.frame, &add_scaled(&add_scaled(&floor, &e.up, h), &e.out, out));
        let (a, b) = (at(-FROM_INSIDE_FT), at(TO_OUTSIDE_FT));
        let near = |out: f64, on: f64| apply_point(&r.frame, &add_scaled(&add_scaled(&add_scaled(&floor, &e.up, h), &e.out, out), &along, on));
        // A hull part is the same whatever the gear does.
        let mut hull: Option<(PartId, bool)> = None;
        for s in &SHUT {
            let mut by_part = path_blocker(d, &a, &b, s)?;
            if let Some(id) = by_part.as_ref().filter(|x| x.part.ty == HULL).map(|x| x.part.id) {
                let holds = match hull.filter(|x| x.0 == id) {
                    Some(x) => x.1,
                    None => hull_holds(d, s, &near)?,
                };
                hull = Some((id, holds));
                by_part = by_part.filter(|_| holds);
            }
            let met = match by_part {
                Some(x) => Met::Part(x.part.id),
                None if by.ways.iter().any(|w| w.takes(&add_scaled(&floor, &e.up, h), &e.out)) => Met::GoesOn,
                None if by.platform && floats_at(d, &b)? => Met::Floats,
                None if goes_on(d, &b, &up, if by.floats { f64::INFINITY } else { h + MIDDLE_FT })? => Met::GoesOn,
                None => Met::Nothing,
            };
            worst = Some(match (worst, met) {
                (Some(Met::Nothing), _) | (_, Met::Nothing) => return Ok(Met::Nothing),
                (Some(Met::Floats), _) | (_, Met::Floats) => Met::Floats,
                (Some(Met::GoesOn), _) | (_, Met::GoesOn) => Met::GoesOn,
                (Some(first), _) => first,
                (None, first) => first,
            });
        }
    }
    Ok(worst.unwrap_or(Met::Nothing))
}

/// An edge in stretches of one answer: from and to, as shares of it.
fn met_along(d: &Arc<Design>, r: &RoomRecord, by: &Trial, e: &Foot) -> Result<Vec<(f64, f64, Met)>, SohError> {
    let long = distance(&e.low[0], &e.low[1]);
    let n = (long / EVERY_FT).ceil().max(1.0);
    let mut out: Vec<(f64, f64, Met)> = vec![];
    let mut before = 0.0;
    for i in 0..n as usize {
        let t = (i as f64 + 0.5) / n;
        let met = met_at(d, r, by, e, t)?;
        match out.last_mut() {
            Some(last) if last.2 == met => last.1 = t,
            Some(last) => {
                // Where the answer changes, to a twentieth of a foot: a doorway's side.
                let (mut a, mut b) = (before, t);
                while (b - a) * long > 0.05 {
                    let m = (a + b) / 2.0;
                    if met_at(d, r, by, e, m)? == last.2 { a = m } else { b = m }
                }
                last.1 = a;
                out.push((a, t, met));
            }
            None => out.push((0.0, t, met)),
        }
        before = t;
    }
    if let Some(last) = out.last_mut() {
        last.1 = 1.0;
    }
    Ok(out)
}

/// Whether the ship has a hull yet. The game asks what blocks a step only within the hull's box (movement.rs, `path_blocker`), so
/// before there is one nothing would hold anywhere, and nobody would be aboard: that says nothing of the rooms.
pub fn has_hull(d: &Design) -> bool {
    d.parts.iter().any(|p| p.ty == HULL)
}

/// Every edge of a room and what holds it. Before there is a hull, the edge's own barrier counts as holding: it will. A curved side gives one for each flat of its wall, under one key.
pub fn room_edges(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Vec<RoomEdge>, SohError> {
    let Some(r) = c.rooms.as_ref().and_then(|e| e.rooms.get(key)) else { return refuse(format!("there is no room {key} in this ship")) };
    let hull = has_hull(d);
    let (by, choice) = (Trial::of(c, key, r)?, Choice::of(r));
    let mut out = vec![];
    for e in feet(d, c, key, r)? {
        let all = met_along(d, r, &by, &e)?;
        let own = if hull { None } else { r.parts.iter().find(|p| p.job == OwnedJob::Edge && p.key.to_string() == e.key).and_then(|p| p.part) };
        let any = |m: Met| all.iter().any(|x| x.2 == m);
        let parts: Vec<PartId> = all.iter().filter_map(|x| if let Met::Part(id) = x.2 { Some(id) } else { None }).collect();
        let one = parts.first().copied().filter(|id| parts.len() == all.len() && parts.iter().all(|x| x == id));
        let loose = any(Met::Nothing) || any(Met::Floats);
        let holds = if loose && own.is_some() {
            Holds::Barrier
        } else if loose {
            // One of a platform's that is held and whose barrier was deleted is open as well.
            if by.platform || choice.is_open(&e.key) { Holds::Open } else { Holds::No }
        } else if any(Met::GoesOn) {
            Holds::GoesOn
        } else {
            // The weakest of what stands along it: a side that is part hull, part rail has a rail.
            let is = |ty: u8| parts.iter().any(|id| d.parts.held(*id).is_some_and(|p| p.ty == ty));
            if is(BARRIER) {
                Holds::Barrier
            } else if is(WINDOW) {
                Holds::Window
            } else {
                Holds::Hull
            }
        };
        out.push(RoomEdge { holds, a: apply_point(&r.frame, &e.low[0]), b: apply_point(&r.frame, &e.low[1]), by: one.or(own), key: e.key });
    }
    Ok(out)
}

/// A ring without the corners that lie on the one before them, the last held against the first as well: beside a flight a sheet's top meets its foot, and they may be the
/// two ends of the list.
fn thinned(ring: &[Vec3]) -> Vec<Vec3> {
    const SAME_FT: f64 = 1e-3;
    let mut out: Vec<Vec3> = vec![];
    for p in ring {
        if out.last().is_none_or(|q| distance(p, q) >= SAME_FT) {
            out.push(*p);
        }
    }
    while out.len() > 1 && distance(&out[0], &out[out.len() - 1]) < SAME_FT {
        out.pop();
    }
    out
}

/// How far inside its edge a sheet stands: more than the file's rounding, less than anybody sees.
const HAIR_FT: f64 = 0.005;
/// How far beyond an edge's sheet the picture of it goes on (`behind`). At 2.4 ft it is too short for sheets that stand askew in the ship: its pixels are half a meter wide.
const BEYOND_FT: f64 = 3.0;

/// A stretch of an edge that a sheet holds: its line, the sheet's top over the two ends, and whether the next side of the room is held as well where it ends at a corner that points out.
struct Sheet {
    low: [Vec3; 2],
    high: [Vec3; 2],
    corner: [bool; 2],
}

/// What makes an upright sheet hold everybody who steps out over it, whatever way and however fast. The game asks a coarse picture of a barrier before its faces, and of a sheet alone that lets one step
/// in three through (rim.rs says how). So a low lip lies beyond it and a cheek beside each end, past the ends: they make the picture deep from every side, and lie where nobody walks. Where people do
/// walk beside an end, as in a hallway next to it, the cheek stands at the end itself; and at a corner whose other side is held too, the sheet goes on past it in its own line, where that side's cheek
/// is anyway. All as tall as the sheet's taller end, for one that runs out to nothing has no height there to be seen from the side. In the frame of a room, `out` of which it is.
fn behind(d: &Arc<Design>, frame: &Mat4, sheet: &Sheet, up: &Vec3, out: &Vec3) -> Result<Vec<Vec<Vec3>>, SohError> {
    /// Places of a cheek, by how far out they are.
    const ASKED: [f64; 5] = [0.02, 0.25, 0.5, 0.75, 1.0];
    let Sheet { low, high, corner } = sheet;
    let along = unit_div_or_same(&sub(&low[1], &low[0]));
    let own = [0, 1].map(|i| distance(&low[i], &high[i]));
    let most = own[0].max(own[1]);
    let upright = |a: &Vec3, b: &Vec3, tall: f64| thinned(&[*a, *b, add_scaled(b, up, tall), add_scaled(a, up, tall)]);
    let mut polys = vec![];
    let mut lip = *low;
    for (i, way) in [-1.0, 1.0].into_iter().enumerate() {
        let on = |past: f64| add_scaled(&low[i], &along, way * past);
        let walked = |past: f64| -> Result<bool, SohError> {
            for h in (0..).map(|k| 0.5 + f64::from(k) * 1.5).take_while(|h| *h < most.max(1.0)) {
                for o in ASKED {
                    let at = apply_point(frame, &add_scaled(&add_scaled(&on(past), up, h), out, o * BEYOND_FT));
                    if void_containing(d, &at, flight_state(), None, None)?.is_some() {
                        return Ok(true);
                    }
                }
            }
            Ok(false)
        };
        let mut free = None;
        for past in [LIP_PAST_FT, 0.75 * LIP_PAST_FT, 0.5 * LIP_PAST_FT, 0.0] {
            if free.is_none() && !walked(past)? {
                free = Some(past);
            }
        }
        let cheek = on(free.unwrap_or(0.0));
        polys.push(upright(&cheek, &add_scaled(&cheek, out, BEYOND_FT), if free.is_some() { most } else { own[i] }));
        let end = if corner[i] && free.is_none_or(|past| past == 0.0) {
            polys.push(upright(&low[i], &on(LIP_PAST_FT), own[i]));
            on(LIP_PAST_FT)
        } else {
            cheek
        };
        lip[i] = add_scaled(&end, out, BEYOND_FT);
    }
    polys.push(upright(&lip[0], &lip[1], LIP_FT));
    polys.retain(|p| p.len() >= 3);
    Ok(polys)
}

/// The stretches of an edge that sheets are to hold, from `met_along`. What the hull holds between two of them, as it does here and there where a slanting hull ends with the room, is held along with them;
/// and each goes on a little way over what the hull holds beside it, which was asked a foot apart.
fn to_hold(d: &Design, all: &[(f64, f64, Met)], long: f64) -> Vec<(f64, f64)> {
    let over = (EVERY_FT / long).min(1.0);
    let is_hull = |m: &Met| matches!(m, Met::Part(id) if d.parts.held(*id).is_some_and(|p| p.ty == HULL));
    let mut out: Vec<(f64, f64)> = vec![];
    // Where the hull's stretch before this one begins, and whether nothing but hull lies between here and the last sheet.
    let (mut hull_from, mut only_hull) = (None, false);
    for (from, to, met) in all {
        if matches!(met, Met::Floats | Met::Nothing) {
            match out.last_mut() {
                Some(last) if only_hull && (from - last.1) * long < 2.0 * LIP_PAST_FT => last.1 = *to,
                _ => out.push((hull_from.map_or(*from, |h: f64| h.max(from - over)), *to)),
            }
            (hull_from, only_hull) = (None, true);
        } else if is_hull(met) {
            if let Some(last) = out.last_mut().filter(|x| x.1 == *from) {
                last.1 = to.min(from + over);
            }
            hull_from = hull_from.or(Some(*from));
        } else {
            (hull_from, only_hull) = (None, false);
        }
    }
    out
}

/// The edge barriers a room wants, in its frame: one a side that nothing solid holds without it. None where another walked space
/// goes on, where one of the room's joints opens the way, or where the edge is open on purpose, as a platform's are until somebody holds them. A slanting sheet blocks only where it stands,
/// so each follows its own side (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:25671-25680). Under a way that begins higher in the wall it ends where that begins.
pub fn edge_barriers(d: &Arc<Design>, c: &Arc<Companion>, key: &Text, r: &Arc<RoomRecord>) -> Result<Vec<WantedPart>, SohError> {
    // The ship without the ones it has now, or each would hold its own edge.
    let own: Vec<PartId> = r.parts.iter().filter(|p| p.job == OwnedJob::Edge && !p.users).filter_map(|p| p.part).collect();
    let bare = if own.is_empty() {
        d.clone()
    } else {
        let left: Vec<_> = d.parts.iter().filter(|p| !own.contains(&p.id)).cloned().collect();
        d.with_parts(d.parts.after(left.into()))
    };
    let (by, choice) = (Trial::of(c, key, r)?, Choice::of(r));
    // A platform's stands as high as its gravity goes.
    let most = if by.platform { f64::INFINITY } else { EDGE_BARRIER_FT };
    let mut sheets: JsMap<String, Vec<Vec<Vec3>>> = JsMap::new();
    let all = feet(d, c, key, r)?;
    // Whether the room turns in at an end of an edge, and people are held at the side beyond that corner as well.
    let corner = |e: &Foot, i: usize| -> Result<bool, SohError> {
        const SAME_FT: f64 = 0.05;
        let past = unit_div_or_same(&sub(&e.low[i], &e.low[1 - i]));
        for n in all.iter().filter(|n| !choice.is_open(&n.key) && dot(&n.out, &past) > 0.05) {
            for (k, t) in [0.02, 0.98].into_iter().enumerate() {
                if distance(&n.low[k], &e.low[i]) < SAME_FT && matches!(met_at(&bare, r, &by, n, t)?, Met::Floats | Met::Nothing) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    };
    for e in &all {
        if choice.is_open(&e.key) {
            continue;
        }
        let along = unit_div_or_same(&sub(&e.low[1], &e.low[0]));
        let mut held: Vec<Sheet> = vec![];
        let ways: Vec<(f64, f64, f64)> = by.ways.iter().filter_map(|w| w.over(e, by.reach_ft())).collect();
        for (from, to) in to_hold(&bare, &met_along(&bare, r, &by, e)?, distance(&e.low[0], &e.low[1])) {
            let mut ends: Vec<f64> = ways.iter().flat_map(|w| [w.0, w.1]).filter(|t| *t > from && *t < to).chain([from, to]).collect();
            ends.sort_by(f64::total_cmp);
            for s in ends.windows(2) {
                let (from, to) = (s[0], s[1]);
                let middle = (from + to) / 2.0;
                let top = ways.iter().filter(|w| w.0 < middle && middle < w.1).map(|w| w.2).fold(most, f64::min);
                if (to - from) * distance(&e.low[0], &e.low[1]) < 0.01 {
                    continue;
                }
                let at = |t: f64| {
                    let [low, high, floor] = [&e.low, &e.high, &e.floor].map(|l| lerp(&l[0], &l[1], t));
                    let tall = dot(&sub(&high, &low), &e.up).min(top + dot(&sub(&floor, &low), &e.up));
                    (low, add_scaled(&low, &e.up, tall.max(0.0)))
                };
                // A hair inside the room, and as much past the edge's own ends: beside the very line where the room ends somebody could stand past it and before the sheet, in no room.
                let hair = |(low, high): (Vec3, Vec3), past: f64| [low, high].map(|p| add_scaled(&add_scaled(&p, &e.out, -HAIR_FT), &along, past));
                let ([a, up_a], [b, up_b]) = (hair(at(from), if from == 0.0 { -HAIR_FT } else { 0.0 }), hair(at(to), if to == 1.0 { HAIR_FT } else { 0.0 }));
                let sheet = thinned(&[a, b, up_b, up_a]);
                if sheet.len() >= 3 && length(&newell(&sheet)) / 2.0 >= LEAST_SHEET_FT2 {
                    sheets.get_or_set(e.key.clone(), Vec::new).push(sheet);
                    // One that goes on from the last is one with it.
                    let last = to == 1.0 && corner(e, 1)?;
                    match held.last_mut() {
                        Some(l) if distance(&l.low[1], &a) < 1e-6 => (l.low[1], l.high[1], l.corner[1]) = (b, up_b, last),
                        _ => held.push(Sheet { low: [a, b], high: [up_a, up_b], corner: [from == 0.0 && corner(e, 0)?, last] }),
                    }
                }
            }
        }
        for sheet in &held {
            sheets.get_or_set(e.key.clone(), Vec::new).extend(behind(&bare, &r.frame, sheet, &e.up, &e.out)?);
        }
    }
    let group = r.light.first().map_or_else(|| r.name.to_string(), |l| l.group.to_string());
    let want = |(key, polys): (&String, &Vec<Vec<Vec3>>)| -> Result<WantedPart, SohError> {
        let faces = Some(faces_from_polygons(polys, Some("the edge's barrier"))?);
        Ok(WantedPart { job: OwnedJob::Edge, key: key.clone(), ty: BARRIER, faces, ends: None, facing: None, group: group.clone(), settings: JsMap::new(), surfaces: None })
    };
    sheets.iter().map(want).collect()
}
