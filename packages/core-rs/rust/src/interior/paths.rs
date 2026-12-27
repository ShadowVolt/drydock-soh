// SPDX-License-Identifier: MIT
//! Crew paths in few, long, straight legs: joints at the doors, then the fewest others where
//! door lines and center lines cross, a greedy connected cover, then pruning (path_plan.rs). Sight is the game's own `path_blocked`,
//! asked once for each pair; how people walk is walker.rs. The planner that build/paths.rs has stays the other method ("cover").
//!
//! Which paths a room's are laid round: every one with an end in its walked space that Drydock doesn't keep for a room. So a
//! link's, a ladder's and one laid or moved by hand are all joined where they end, whoever made them.

use super::given::RoomRef;
use super::openings::box2;
use super::passage::tied;
use super::path_plan::{is_square, plan, still_passes, Ask, Ground, Plan, Sees};
use super::rim::{holes_in_floor, Hole};
use super::runs::run_stations;
use super::walker::{all_get_over, room_of_place, shut_door, walk_toward, WalkEnd, PLACE_RISE_FT};
use super::work::Work;
use crate::build::clearances::clearances_ft::PATH_HEIGHT_FT;
use crate::build::hull::kernel::closest_on_tri;
use crate::build::room_owned::{owned_states, OwnedState, WantedPart};
use crate::build::rooms::{is_tied, list_mesh};
use crate::checks::crew_reach::{crew_reach, ReachHow};
use crate::checks::diagnostics_pathing::{path_network, runs_into, up_of};
use crate::checks::geometry_checks::{operator_loc, screen_center};
use crate::companion::{Companion, DesignState, OwnedJob, RoomRecord, RoomsEntry, Space, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::*;
use crate::format::parts::{part_type_name, Part, PartId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::movement::{height_above_floor, path_blocked};
use crate::geometry::obstruction::live_of;
use crate::geometry::paths::{closest_path_node, path_segment_ends, route};
use crate::geometry::rasterise::{mesh_tris, state_mesh, tri_normal};
use crate::geometry::rays::find_nearest_face;
use crate::geometry::state::{flight_state, landed_state};
use crate::geometry::voids::{is_inside_faces, is_inside_void, void_containing, VoidKind};
use crate::js::json::Map;
use crate::js::map::JsMap;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_point, apply_vector, identity, invert_affine, Mat4};
use crate::model::pads::read_pads;
use crate::model::settings::SettingValue;
use crate::model::state_parts::DOOR_CLOSED;
use crate::planned::Makers;
use crate::vec3::{add_scaled, box_of, cross, distance, dot, lerp, mid, sub, unit_across, unit_div_or_x, Vec2, Vec3};
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// A leg shorter than this is walked, not run.
pub const SHORT_LEG_FT: f64 = super::walker::RUN_FROM_FT;
/// A leg people are through before they have turned, since a joint counts as reached from this far: what a sample ship's 244
/// short legs were counted by (its interior fix 5, 2026-12).
pub const TINY_LEG_FT: f64 = super::walker::REACHED_FT;
/// A leg may pass over a floor this far below it: people step up as much as this, and drop it unhurt (shape.rs MIDDLE_FT).
const OVER_FLOOR_FT: f64 = PATH_HEIGHT_FT + super::shape::MIDDLE_FT;
/// How near the rim of an opening to space a joint or a leg is laid without the game's own walk being asked, and how far from it the lines beside one run that joints are tried on.
const NEAR_RIM_FT: f64 = 1.0;
const BESIDE_RIM_FT: [f64; 2] = [3.0, 1.5];
/// How often the floor under a leg is looked at.
const LOOK_EVERY_FT: f64 = 1.0;
/// A leg lies in one down: this many degrees between the downs along it, at most, but at its very ends.
const ONE_DOWN_DEG: f64 = 2.0;
const AT_THE_END_FT: f64 = 0.3;
/// Where a new joint may be is rounded to this in the room's own frame, so that paths laid again come out to the bit.
const STEP: f64 = 1024.0;
/// How near two joints are one (geometry/rasterise.rs FUZZ), with room for a turn there and back.
const SAME_FT: f64 = 1e-4;
/// The most places a joint is tried at, and the most places on the floor looked from.
const MOST_CANDIDATES: usize = 96;
const MOST_LINES: usize = 10;
const MOST_FLOOR: usize = 64;
/// How far in from a floor's side a joint at its end stands.
const END_IN_FT: f64 = 1.0;
const GRID_FT: f64 = 2.0 * FEET_PER_METER;
/// How high over the floor someone standing about is looked from: a body's middle.
const HIP_FT: f64 = 3.0;
/// Trips a ship's paths are judged by, at most, spread evenly.
const MOST_TRIPS: usize = 4000;
const GROUP: &str = "Crew paths";

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("layCrewPaths", |a, _| Ok(Arc::new(LayCrewPaths { opts: a.typed_or_default(0, "layCrewPaths: opts")? })));
    makers.own("keepCrewPaths", |a, _| Ok(Arc::new(KeepCrewPaths { on: a.typed(0, "keepCrewPaths: on")? })));
}

/// The key of the ship's rooms record that says `false` when its crew paths aren't kept up to date.
const KEPT_UP: &str = "keepCrewPaths";

/// Whether Drydock lays a ship's crew paths again when its rooms change. On unless the record says otherwise.
pub fn keeps_paths(e: &RoomsEntry) -> bool {
    e.extra.as_ref().and_then(|x| x.get(KEPT_UP)) != Some(&Value::Bool(false))
}

/// "Keep crew paths up to date", for the whole ship. Neither way lays or takes away a path by itself.
#[derive(Clone)]
pub struct KeepCrewPaths {
    pub on: bool,
}

impl Op for KeepCrewPaths {
    fn label(&self) -> String {
        if self.on { "Turn on automatic crew paths" } else { "Turn off automatic crew paths" }.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        if keeps_paths(&w.rooms()) != self.on {
            w.change_rooms(|e| {
                let mut extra = Map::new();
                for (k, x) in e.extra.iter().flat_map(|x| x.iter()).filter(|(k, _)| **k != *KEPT_UP) {
                    extra.insert_key(k.clone(), x.clone());
                }
                if !self.on {
                    extra.insert(KEPT_UP.to_owned(), Value::Bool(false));
                }
                e.extra = (!extra.is_empty()).then(|| Arc::new(extra));
            });
        }
        Ok(w.finish(before))
    }
}

bag! {
    #[derive(Default)]
    pub struct LayOpts {
        may {
            /// These rooms alone, one crew don't use or a weightless one too when it is named. Left out: every room crew use.
            rooms: Vec<RoomRef> = "rooms",
            /// Lay them all anew, not only where they no longer pass.
            replace: bool = "replace",
        }
    }
}

/// "Lay crew paths". A room's paths stay when they still pass and are at most one joint worse; ones laid by hand always stay.
#[derive(Clone)]
pub struct LayCrewPaths {
    pub opts: LayOpts,
}

impl Op for LayCrewPaths {
    fn label(&self) -> String {
        "Lay crew paths".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let replace = self.opts.replace == Some(true);
        let keys: Vec<Text> = match &self.opts.rooms {
            Some(l) => l.iter().map(|r| w.key(r)).collect::<Result<_, _>>()?,
            None => w.rooms().rooms.iter().filter(|(_, r)| crew_walk(r)).map(|(k, _)| k.clone()).collect(),
        };
        if keys.is_empty() {
            return Err(SohError::new("there is no room here for crew paths: none that Drydock keeps track of is used by crew. Nothing was changed."));
        }
        let old = trips_score(w.design(), flight_state(), &[])?;
        let had = keys.iter().filter_map(|k| w.room(k).ok()).any(|r| r.parts.iter().any(|p| p.job == OwnedJob::Path && p.part.is_some()));
        let mut count = 0;
        let mut laid: Vec<(Text, RoomPaths)> = vec![];
        for key in &keys {
            let r = w.room(key)?;
            let p = plan_laid(w.design(), w.companion(), key, replace)?;
            let wanted = as_wanted(w.design(), &p, &r.frame)?;
            // What was deleted by hand comes back when all are laid anew.
            let back: Vec<String> = if replace { wanted.iter().map(|x| x.key.clone()).collect() } else { vec![] };
            let kept = w.rebuild_jobs(key, &[OwnedJob::Path], &wanted, &back)?;
            if kept.iter().any(|k| k.state == OwnedState::Deleted) {
                w.note(format!("In {} a crew path you deleted stays deleted.", r.name));
            }
            count += wanted.len();
            laid.push((key.clone(), p));
        }
        let rooms = laid.iter().filter(|x| !x.1.legs.is_empty()).count();
        w.note(format!("{} in {}.", many(count, "leg"), many(rooms, "room")));
        let unserved: Vec<String> = laid.into_iter().flat_map(|(_, p)| p.unserved).collect();
        w.notes(unserved.clone());
        let new = trips_score(w.design(), flight_state(), &[])?;
        if had && new.unreached > old.unreached {
            // Paths that reach less never take the place of ones that reach more.
            let why = astray(w.design(), w.companion(), &keys)?.into_iter().chain(unserved).collect::<Vec<_>>().join(" ");
            return Err(SohError::new(format!("new paths would leave {} between berths and stations without a way, and now it is {}. {why} Nothing was changed.", many(new.unreached as usize, "trip"), old.unreached)));
        }
        if new.unreached > 0.0 {
            w.note(format!("{} between berths and stations still can't be walked.", many(new.unreached as usize, "trip")));
        }
        let lost = astray(w.design(), w.companion(), &keys)?;
        w.notes(lost);
        Ok(w.finish(before))
    }
}

fn many(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// The paths of one room, as segments between shared joints, in the ship.
#[derive(Clone, Default)]
pub struct RoomPaths {
    pub joints: Vec<Vec3>,
    pub legs: Vec<[u32; 2]>,
    /// Places no joint serves, in words, with the two places named.
    pub unserved: Vec<String>,
}

/// Whether paths are laid in a room unasked: crew use it, and it has a floor somewhere.
pub(super) fn crew_walk(r: &RoomRecord) -> bool {
    r.crew && r.walked != Walked::Nowhere && (r.gravity.is_empty() || r.gravity.iter().any(|g| g.on))
}

// ------------------------------------------------------------------ a room as its people find it

/// A walked part of the room and its up.
struct Floor {
    part: Arc<Part>,
    up: Vec3,
}

/// A room's walked parts with what stands in them, in the ship: read from the design, so a room made elsewhere will do.
pub struct Walks {
    floors: Vec<Floor>,
    frame: Mat4,
    /// Joints that can't move, each with its path's way.
    fixed: Vec<(Vec3, Vec3)>,
    laid: Vec<[u32; 2]>,
    spots: Vec<Vec3>,
    /// The room's own corners, for a corridor.
    corners: Vec<Vec3>,
    /// The openings to space in its floors: paths go round them, whether or not a barrier holds people at the rim.
    holes: Vec<Hole>,
}

/// The parts Drydock keeps as rooms' crew paths, as it laid them.
fn kept_paths(d: &Arc<Design>, c: &Arc<Companion>) -> Result<HashSet<PartId>, SohError> {
    let mut out = HashSet::new();
    for (k, r) in c.rooms.iter().flat_map(|e| e.rooms.iter()) {
        if r.parts.iter().any(|p| p.job == OwnedJob::Path) {
            out.extend(owned_states(d, c, &k.to_string())?.into_iter().filter(|s| s.job == OwnedJob::Path && s.state == OwnedState::Follows).filter_map(|s| s.part));
        }
    }
    Ok(out)
}

/// Where the ship's people sit, sleep and stand, as the game sends them there, with the part. A berth whose crew member sits at its
/// station at once is left out: nobody walks from it.
pub fn places(d: &Arc<Design>) -> Result<Vec<(PartId, Vec3)>, SohError> {
    let types: Vec<u8> = (STATION_COMMAND..=CONSOLE_TRANSPORTER).chain([STATION_DESIGNER, TURRET]).chain(BERTH_CAPT..=BERTH_TROOP).chain([TROOP_POST, CITIZEN_POST, LIVESTOCK_POST]).collect();
    let reach = crew_reach(d)?;
    let sits: HashSet<PartId> = reach.berths.iter().filter(|b| b.how == Some(ReachHow::Berth)).map(|b| b.berth).collect();
    let mut out = vec![];
    for p in live_of(d, &types).into_iter().filter(|p| !sits.contains(&p.id)) {
        let at = if matches!(p.ty, BERTH_CAPT..=BERTH_TROOP | TROOP_POST | CITIZEN_POST | LIVESTOCK_POST) { screen_center(p) } else { operator_loc(p)? };
        out.extend(at.into_iter().chain(read_pads(p)).filter(|l| l.iter().all(|x| x.is_finite())).map(|l| (p.id, l)));
    }
    Ok(out)
}

impl Walks {
    /// The room of some walked parts. `not` are the paths to lay anew.
    pub fn of(d: &Arc<Design>, voids: &[PartId], frame: &Mat4, corners: Vec<Vec3>, not: &HashSet<PartId>) -> Result<Walks, SohError> {
        let mut floors = vec![];
        for p in voids.iter().filter_map(|id| d.parts.held(*id)).filter(|p| p.ty == ROOM_VOID) {
            floors.push(Floor { part: p.clone(), up: unit_div_or_x(&up_of(p)?) });
        }
        let mut w = Walks { floors, frame: *frame, fixed: vec![], laid: vec![], spots: vec![], corners, holes: vec![] };
        for p in live_of(d, &[PATH_WALK, PATH_LADDER]).into_iter().filter(|p| !not.contains(&p.id)) {
            let Some(ends) = path_segment_ends(p)? else { continue };
            let mut inside = vec![];
            for e in ends {
                if w.holds(d, &e)? {
                    let i = w.fixed.iter().position(|f| distance(&f.0, &e) < SAME_FT).unwrap_or(w.fixed.len());
                    if i == w.fixed.len() {
                        w.fixed.push((e, sub(&ends[1], &ends[0])));
                    }
                    inside.push(i as u32);
                }
            }
            if let [a, b] = inside[..] {
                if a != b {
                    w.laid.push([a, b]);
                }
            }
        }
        for (_, at) in places(d)? {
            for f in &w.floors {
                if is_inside_void(d, &f.part, &add_scaled(&at, &f.up, PLACE_RISE_FT), flight_state())? {
                    w.spots.push(at);
                    break;
                }
            }
        }
        Ok(w)
    }

    fn floor_at(&self, d: &Arc<Design>, p: &Vec3) -> Result<Option<&Floor>, SohError> {
        for f in &self.floors {
            if is_inside_void(d, &f.part, p, flight_state())? {
                return Ok(Some(f));
            }
        }
        Ok(None)
    }

    fn over_a_hole(&self, p: &Vec3) -> bool {
        self.holes.iter().any(|h| h.is_under(p, NEAR_RIM_FT))
    }

    fn holds(&self, d: &Arc<Design>, p: &Vec3) -> Result<bool, SohError> {
        Ok(self.floor_at(d, p)?.is_some())
    }

    /// The place `rise` over the floor under a point, on the steps of the room's frame. None outside the walked space.
    fn over_floor(&self, d: &Arc<Design>, f: &Floor, p: &Vec3, rise: f64) -> Result<Option<Vec3>, SohError> {
        let down = f.up.map(|x| -x);
        let Some(hit) = list_mesh(&f.part).and_then(|m| find_nearest_face(m, p, &down)) else { return Ok(None) };
        // What people stand on there may be higher than the part's own floor: a barrier, or another void's floor.
        let game = if is_inside_void(d, &f.part, p, flight_state())? { height_above_floor(d, p, flight_state(), Some(&f.up))? } else { f64::INFINITY };
        let floor = if game < distance(p, &hit.loc) - 0.01 { add_scaled(p, &f.up, -game) } else { hit.loc };
        let local = apply_point(&invert_affine(&self.frame)?, &add_scaled(&floor, &f.up, rise)).map(|x| (x * STEP).round() / STEP);
        let q = apply_point(&self.frame, &local);
        if self.over_a_hole(&q) {
            return Ok(None);
        }
        Ok((is_inside_void(d, &f.part, &q, flight_state())? && !path_blocked(d, &q, &q, flight_state())? && !in_a_sheet(d, &q)).then_some(q))
    }

    /// Two directions along a floor: the room's own, or any two on a floor of another down.
    fn along(&self, f: &Floor) -> [Vec3; 2] {
        let x = apply_vector(&self.frame, &[1.0, 0.0, 0.0]);
        let flat = add_scaled(&x, &f.up, -dot(&x, &f.up));
        let e1 = if dot(&flat, &flat) > 0.01 { unit_div_or_x(&flat) } else { unit_across(&f.up) };
        [e1, cross(&f.up, &e1)]
    }

    /// Where a joint may go on one floor, the best first, and places people stand on. `all_over`: over the whole floor too, in a plain room as in an odd one.
    fn tries(&self, d: &Arc<Design>, f: &Floor, all_over: bool) -> Result<(Vec<Vec3>, Vec<Vec3>), SohError> {
        let Some(m) = list_mesh(&f.part) else { return Ok((vec![], vec![])) };
        let e = self.along(f);
        let flat = |p: &Vec3| -> Vec2 { [dot(p, &e[0]), dot(p, &e[1])] };
        let pos = m.shape.pos.view();
        // The walls' places along each direction; one that runs neither way makes the room an odd one.
        let mut walls: [Vec<f64>; 2] = [vec![], vec![]];
        let mut odd = false;
        for t in pos.tris() {
            let n = tri_normal(&t.map(|p| *p));
            let l = dot(&n, &n).sqrt();
            if l < 1e-6 || dot(&n, &f.up).abs() > 0.5 * l {
                continue;
            }
            match e.iter().position(|e| dot(&n, e).abs() > 0.999 * l) {
                Some(k) => walls[k].push(dot(t[0], &e[k])),
                None => odd = true,
            }
        }
        let Some(b) = box_of(pos.iter().map(|p| [dot(p, &e[0]), dot(p, &e[1]), dot(p, &f.up)]).collect::<Vec<_>>().iter()) else { return Ok((vec![], vec![])) };
        // Lines on the floor, each a point and a way, with what they are worth: a door's first, then center lines, then spots'.
        let mut lines: Vec<(Vec2, Vec2, usize)> = vec![];
        let mut mine = vec![];
        for (at, way) in &self.fixed {
            if !is_inside_void(d, &f.part, at, flight_state())? {
                continue;
            }
            mine.push(*at);
            let (p, w) = (flat(at), flat(way));
            let l = (w[0] * w[0] + w[1] * w[1]).sqrt();
            let w = if l > 0.1 { [w[0] / l, w[1] / l] } else { [1.0, 0.0] };
            lines.extend([(p, w, 0), (p, [-w[1], w[0]], 0)]);
        }
        lines.truncate(4 * MOST_LINES);
        for k in 0..2 {
            let way = if k == 0 { [0.0, 1.0] } else { [1.0, 0.0] };
            let at = |x: f64| if k == 0 { [x, 0.0] } else { [0.0, x] };
            walls[k].sort_by(f64::total_cmp);
            walls[k].dedup_by(|a, b| (*a - *b).abs() < 0.3);
            lines.push((at((b.min[k] + b.max[k]) / 2.0), way, 1));
            lines.extend(walls[k].windows(2).take(MOST_LINES).map(|w| (at((w[0] + w[1]) / 2.0), way, 1)));
            // On both sides of an opening to space.
            for h in self.holes.iter().take(MOST_LINES) {
                let [lo, hi] = box2(&h.outline.iter().map(|q| flat(&apply_point(&h.at, &[q[0], q[1], 0.0]))).collect::<Vec<_>>());
                for (i, off) in BESIDE_RIM_FT.iter().enumerate() {
                    lines.extend([lo[k] - off, hi[k] + off].into_iter().filter(|x| *x > b.min[k] && *x < b.max[k]).map(|x| (at(x), way, 1 + i)));
                }
            }
        }
        let near: Vec<Vec3> = self.spots.iter().filter(|s| (0..2).all(|k| flat(s)[k] >= b.min[k] && flat(s)[k] <= b.max[k])).copied().collect();
        for s in spread(&near, MOST_LINES) {
            lines.extend([(flat(&s), [1.0, 0.0], 3), (flat(&s), [0.0, 1.0], 3)]);
        }
        let mut at: Vec<(usize, Vec2)> = vec![];
        for (i, (p, v, x)) in lines.iter().enumerate() {
            for (q, w, y) in &lines[..i] {
                let c = v[0] * w[1] - v[1] * w[0];
                if c.abs() > 0.2 {
                    let t = ((q[0] - p[0]) * w[1] - (q[1] - p[1]) * w[0]) / c;
                    at.push((x + y, [p[0] + v[0] * t, p[1] + v[1] * t]));
                }
            }
        }
        // Over a spot itself: in a nook nothing else may see it.
        at.extend(spread(&near, MOST_LINES).iter().map(|s| (7, flat(s))));
        let grid = |step: f64| {
            let n = |k: usize| ((b.max[k] - b.min[k]) / step).ceil().max(1.0);
            let on = |k: usize, i: f64| b.min[k] + (b.max[k] - b.min[k]) * (i + 0.5) / n(k);
            (0..n(0) as usize).flat_map(move |i| (0..n(1) as usize).map(move |j| (i, j))).map(move |(i, j)| [on(0, i as f64), on(1, j as f64)]).collect::<Vec<Vec2>>()
        };
        let area = (b.max[0] - b.min[0]) * (b.max[1] - b.min[1]);
        if odd || all_over || walls.iter().any(|w| w.len() > 4) {
            at.extend(grid(GRID_FT.max((area / MOST_CANDIDATES as f64).sqrt())).into_iter().map(|p| (5, p)));
        }
        at.sort_by_key(|x| x.0);
        // Each at every height there is a floor, from the top down: one part may hold galleries.
        let drops = |p: &Vec2, rise: f64, out: &mut Vec<Vec3>| -> Result<(), SohError> {
            let mut from = b.max[2] + 1.0;
            for _ in 0..16 {
                let q = std::array::from_fn(|i| e[0][i] * p[0] + e[1][i] * p[1] + f.up[i] * from);
                let Some(hit) = find_nearest_face(m, &q, &f.up.map(|x| -x)) else { break };
                let h = dot(&hit.loc, &f.up);
                // From just under a ceiling, onto what stands over the floor.
                if let Some(q) = self.over_floor(d, f, &add_scaled(&hit.loc, &f.up, -0.1), rise)? {
                    if out.iter().all(|o| distance(o, &q) > 0.5) {
                        out.push(q);
                    }
                }
                if let Some(q) = self.over_floor(d, f, &add_scaled(&hit.loc, &f.up, rise), rise)? {
                    if out.iter().all(|o| distance(o, &q) > 0.5) {
                        out.push(q);
                    }
                }
                from = h - 0.01;
            }
            Ok(())
        };
        let (mut joints, mut floor) = (vec![], vec![]);
        for (_, p) in &at {
            if joints.len() >= MOST_CANDIDATES {
                break;
            }
            drops(p, PATH_HEIGHT_FT, &mut joints)?;
        }
        for p in grid((area / MOST_FLOOR as f64).sqrt().max(3.0)) {
            drops(&p, HIP_FT, &mut floor)?;
        }
        Ok((joints, floor))
    }

    /// The joint a room of several downs needs where one part ends and the next begins.
    fn seams(&self, d: &Arc<Design>) -> Result<Vec<Vec3>, SohError> {
        let middle = |f: &Floor| list_mesh(&f.part).and_then(|m| box_of(m.shape.pos.view().iter())).map(|b| (mid(&b.min, &b.max), b));
        let mut out = vec![];
        for (i, a) in self.floors.iter().enumerate() {
            for b in &self.floors[..i] {
                let (Some((ca, ba)), Some((cb, bb))) = (middle(a), middle(b)) else { continue };
                if (0..3).any(|k| ba.min[k] > bb.max[k] + 0.1 || bb.min[k] > ba.max[k] + 0.1) {
                    continue;
                }
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..40 {
                    let t = (lo + hi) / 2.0;
                    if is_inside_void(d, &a.part, &lerp(&ca, &cb, t), flight_state())? { lo = t } else { hi = t }
                }
                out.extend(self.over_floor(d, a, &lerp(&ca, &cb, lo), PATH_HEIGHT_FT)?);
            }
        }
        Ok(out)
    }

    /// Places at the middle of a floor's four sides, a step in: where a stair or a long floor begins and ends, and a leg on to the next
    /// one starts.
    fn ends(&self, d: &Arc<Design>, f: &Floor) -> Result<Vec<Vec3>, SohError> {
        let e = self.along(f);
        let Some(m) = list_mesh(&f.part) else { return Ok(vec![]) };
        let Some(b) = box_of(m.shape.pos.view().iter().map(|p| [dot(p, &e[0]), dot(p, &e[1]), dot(p, &f.up)]).collect::<Vec<_>>().iter()) else { return Ok(vec![]) };
        let c = mid(&b.min, &b.max);
        let mut out = vec![];
        for (k, side) in [(0, b.min[0]), (0, b.max[0]), (1, b.min[1]), (1, b.max[1])] {
            let mut q = c;
            q[k] = side + (c[k] - side).clamp(-END_IN_FT, END_IN_FT);
            let q = std::array::from_fn(|i| e[0][i] * q[0] + e[1][i] * q[1] + f.up[i] * q[2]);
            // The middle of the height may be over a sloping ceiling or under a sloping floor there.
            for h in [0.0, 0.25, -0.25, 0.4, -0.4].map(|x| x * (b.max[2] - b.min[2])) {
                let p = add_scaled(&q, &f.up, h);
                if is_inside_void(d, &f.part, &p, flight_state())? {
                    out.extend(self.over_floor(d, f, &p, PATH_HEIGHT_FT)?);
                    break;
                }
            }
        }
        Ok(out)
    }

    fn ask(&self, d: &Arc<Design>, all_over: bool) -> Result<Ask, SohError> {
        let mut ask = Ask { fixed: self.fixed.iter().map(|x| x.0).collect(), laid: self.laid.clone(), spots: self.spots.clone(), ..Ask::default() };
        for c in &self.corners {
            if let Some(f) = self.floor_at(d, c)? {
                ask.candidates.extend(self.over_floor(d, f, c, PATH_HEIGHT_FT)?);
            }
        }
        if self.corners.is_empty() && self.floors.len() > 1 {
            ask.candidates = self.seams(d)?;
            for f in &self.floors {
                ask.candidates.extend(self.ends(d, f)?);
            }
        }
        let (mut joints, mut floor) = (vec![], vec![]);
        for f in &self.floors {
            let (a, b) = self.tries(d, f, all_over)?;
            joints.push(a);
            floor.extend(b);
        }
        // Each floor's best first, in turn.
        for i in 0..joints.iter().map(Vec::len).max().unwrap_or(0) {
            ask.candidates.extend(joints.iter().filter_map(|l| l.get(i)));
        }
        ask.candidates.truncate(MOST_CANDIDATES.max(self.floors.len() * 12));
        ask.floor = spread(&floor, MOST_FLOOR.max(self.floors.len() * 2));
        Ok(ask)
    }
}

/// How thin what a step can end inside is, and how near a face counts as in it.
const SHEET_FT: f64 = 0.7;
const AT_A_FACE_FT: f64 = 0.05;

/// Whether a place is inside a thin barrier or a door's leaf, or right at its face. The game lets a step end inside something thinner than
/// what it looks ahead by, and the next one start there (AuScSilhouette3d::IsPathBlocked, OpenShoresMain@063e763
/// src/lib/math/auscsilhouette.cpp:114-148), so a joint in a thin wall would read as clear from both sides, and crew would seldom step so.
/// Beside one is no trouble, nor over one that is a platform, nor inside a shell round a whole room.
fn in_a_sheet(d: &Arc<Design>, p: &Vec3) -> bool {
    let near = |m: &Arc<crate::mesh::Mesh>| {
        let close = |b: &crate::vec3::Bounds| (0..3).all(|k| p[k] >= b.min[k] - SHEET_FT && p[k] <= b.max[k] + SHEET_FT);
        if !box_of(m.shape.pos.view().iter()).is_some_and(|b| close(&b)) {
            return false;
        }
        let far = mesh_tris(m).map(|t| distance(&closest_on_tri(p, &t), p)).fold(f64::INFINITY, f64::min);
        far < AT_A_FACE_FT || far < SHEET_FT / 2.0 && is_inside_faces(m, p)
    };
    live_of(d, &[BARRIER, DOOR]).iter().any(|x| if x.ty == DOOR { state_mesh(x, DOOR_CLOSED) } else { list_mesh(x) }.is_some_and(near))
}

/// At most `n` of these, spread evenly.
fn spread<X: Copy>(xs: &[X], n: usize) -> Vec<X> {
    if xs.len() <= n { xs.to_vec() } else { (0..n).map(|i| xs[i * xs.len() / n]).collect() }
}

struct OnFoot<'a> {
    d: &'a Arc<Design>,
    w: &'a Walks,
    states: Vec<&'static DesignState>,
    /// Whether a leg may go through a door crew find shut, tied to it.
    through: bool,
    /// Whether a leg whose line isn't clear has to be one people of every height walk, as the check `path-through-solid` asks. Else the default
    /// person's walk does.
    strict: bool,
}

impl OnFoot<'_> {
    fn clear(&self, a: &Vec3, b: &Vec3) -> Result<bool, SohError> {
        for s in &self.states {
            if path_blocked(self.d, a, b, s)? || path_blocked(self.d, b, a, s)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn gets_over(&self, a: &Vec3, b: &Vec3) -> Result<bool, SohError> {
        for s in &self.states {
            if !all_get_over(self.d, a, b, s)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Whether the game brings a walker from one end of a line to the other: asked where there isn't plain floor all along it, as over a
    /// stair's edges, through a doorway or a gap between voids. Off a gallery's edge it drops them, and they miss the joint.
    fn arrives(&self, a: &Vec3, b: &Vec3) -> Result<bool, SohError> {
        for s in &self.states {
            if walk_toward(self.d, a, b, s)? != WalkEnd::Arrives {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Whether there is plain floor all along a line, in this room and of one down: a quick yes. A no is the game's to say (`arrives`).
    fn on_floor(&self, a: &Vec3, b: &Vec3) -> Result<bool, SohError> {
        let long = distance(a, b);
        let n = (long / LOOK_EVERY_FT).ceil().max(1.0);
        let one = crate::js::jsmath::cos(ONE_DOWN_DEG.to_radians());
        let mut up: Option<Vec3> = None;
        for i in 0..=n as usize {
            let t = i as f64 / n;
            let p = lerp(a, b, t);
            // Between two parts of a room made elsewhere another room's may lie. One tied to a door is a doorway: its own path goes through.
            let other;
            let f = match self.w.floor_at(self.d, &p)? {
                Some(f) => f,
                None => match void_containing(self.d, &p, flight_state(), Some(&[VoidKind::Room]), None)?.filter(|v| v.ty == ROOM_VOID && !is_tied(v)) {
                    Some(v) => {
                        other = Floor { up: unit_div_or_x(&up_of(&v)?), part: v };
                        &other
                    }
                    None => return Ok(false),
                },
            };
            let hit = list_mesh(&f.part).and_then(|m| find_nearest_face(m, &p, &f.up.map(|x| -x)));
            if self.w.over_a_hole(&p) || hit.is_none_or(|h| distance(&h.loc, &p) > OVER_FLOOR_FT) {
                return Ok(false);
            }
            if t * long > AT_THE_END_FT && (1.0 - t) * long > AT_THE_END_FT {
                if up.is_some_and(|u| dot(&u, &f.up) < one) {
                    return Ok(false);
                }
                up = Some(f.up);
            }
        }
        Ok(true)
    }
}

impl Ground for OnFoot<'_> {
    fn leg(&mut self, a: &Vec3, b: &Vec3) -> Result<bool, SohError> {
        // Between two joints the game asks nothing of the line (RouteToNode, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7906-8075):
        // the crew's own steps decide, both ways. A clear line over plain floor is a quick yes.
        if shut_door(self.d, a, b)?.is_some_and(|x| !(self.through && x.by_tie)) {
            return Ok(false);
        }
        let clear = self.clear(a, b)?;
        if clear && self.on_floor(a, b)? {
            return Ok(true);
        }
        Ok(self.arrives(a, b)? && self.arrives(b, a)? && (clear || !self.strict || self.gets_over(a, b)?))
    }

    fn serves(&mut self, joint: &Vec3, spot: usize) -> Result<bool, SohError> {
        let to = &self.w.spots[spot];
        if path_blocked(self.d, joint, to, flight_state())? || path_blocked(self.d, to, joint, flight_state())? || shut_door(self.d, joint, to)?.is_some() {
            return Ok(false);
        }
        // They arrive only in the walked part the place itself is in.
        match room_of_place(self.d, to, flight_state())?.and_then(|id| self.d.parts.held(id)) {
            Some(v) => is_inside_void(self.d, v, joint, flight_state()),
            None => Ok(true),
        }
    }

    fn sees(&mut self, floor: &Vec3, joint: &Vec3) -> Result<Sees, SohError> {
        if path_blocked(self.d, floor, joint, flight_state())? {
            return Ok(Sees::No);
        }
        Ok(if self.on_floor(floor, joint)? || self.arrives(floor, joint)? { Sees::Walks } else { Sees::AcrossDrop })
    }
}

/// Places people stand on in a room, a body's middle over the floor, spread over all of it.
pub(in crate::interior) fn standing_places(d: &Arc<Design>, r: &RoomRecord) -> Result<Vec<Vec3>, SohError> {
    let w = Walks::of(d, &walked_ids(r), &r.frame, vec![], &HashSet::new())?;
    let mut out = vec![];
    for f in &w.floors {
        out.extend(w.tries(d, f, false)?.1);
    }
    Ok(out)
}

/// Why a leg there is wouldn't be laid here, for the tests: in the way, off the floor, or neither.
#[cfg(test)]
pub(super) fn leg_faults(d: &Arc<Design>, w: &Walks, a: &Vec3, b: &Vec3) -> (bool, bool) {
    let g = OnFoot { d, w, states: vec![flight_state(), landed_state()], through: true, strict: false };
    (!g.clear(a, b).unwrap(), !g.on_floor(a, b).unwrap())
}

/// Lays paths in a room read from its walked parts: what `plan_room` does for one Drydock keeps.
pub fn plan_walks(d: &Arc<Design>, w: &Walks) -> Result<(Plan, Ask), SohError> {
    let states = if d.parts.index().of_type(LANDING_GEAR).is_empty() { vec![flight_state()] } else { vec![flight_state(), landed_state()] };
    let on_foot = |through: bool, strict: bool| OnFoot { d, w, states: states.clone(), through, strict };
    let left = |p: &Plan| p.apart.len() + p.unserved.len();
    let laid = |ask: &Ask, strict: bool| -> Result<Plan, SohError> {
        let best = plan(&mut on_foot(false, strict), ask)?;
        // Where that leaves something unreached, through doors crew have to open, each such leg tied to its door (`tie_of_leg`).
        if left(&best) > 0 {
            let tied = plan(&mut on_foot(true, strict), ask)?;
            if left(&tied) < left(&best) {
                return Ok(tied);
            }
        }
        Ok(best)
    };
    let ask = w.ask(d, false)?;
    let first = laid(&ask, false)?;
    let g = on_foot(true, false);
    let mut good = true;
    for l in &first.legs {
        let [a, b] = l.map(|i| &first.joints[i as usize]);
        good = good && (g.clear(a, b)? || g.gets_over(a, b)?);
    }
    if good {
        return Ok((first, ask));
    }
    // One of them runs into something: without such legs, and where that leaves more unreached, with joints tried all over the floor, to go round it.
    // What is still left is said, never drawn through.
    let again = laid(&ask, true)?;
    if left(&again) > left(&first) {
        let wide = w.ask(d, true)?;
        let round = laid(&wide, true)?;
        if left(&round) < left(&again) {
            return Ok((round, wide));
        }
    }
    Ok((again, ask))
}

fn room_of<'c>(c: &'c Companion, key: &Text) -> Result<&'c Arc<RoomRecord>, SohError> {
    c.rooms.as_ref().and_then(|e| e.rooms.get(key)).ok_or_else(|| SohError::new(format!("there is no room {key} in this ship. Nothing was changed.")))
}

/// The room's walked parts, as the design holds them.
pub(super) fn walked_ids(r: &RoomRecord) -> Vec<PartId> {
    r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| p.part).collect()
}

fn walks_of(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Walks, SohError> {
    let r = room_of(c, key)?;
    let run = match (&r.walked, &r.seen) {
        (Walked::Space(s), _) => if let Space::Run(run) = &**s { Some(run) } else { None },
        (Walked::Seen, Space::Run(run)) => Some(run),
        _ => None,
    };
    let mut corners = vec![];
    if let Some(run) = run {
        // A little over the floor, so that the place is in the walked space.
        for p in run_stations(run)? {
            corners.push(apply_point(&r.frame, &apply_point(&p.frame, &[0.0, 0.0, PATH_HEIGHT_FT])));
        }
    }
    Ok(Walks { holes: holes_in_floor(d, c, key)?, ..Walks::of(d, &walked_ids(r), &r.frame, corners, &kept_paths(d, c)?)? })
}

/// Joints that can't move: a door's on both sides, a ladder's ends, a lift's car where crew ride it, the ends of paths laid by hand.
pub fn fixed_joints(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Vec<Vec3>, SohError> {
    Ok(walks_of(d, c, key)?.fixed.into_iter().map(|x| x.0).collect())
}

/// The spots that must see a joint: seats, berths, posts, stations, pads. A berth within 4 ft of its station needs none of its own.
pub fn needed_spots(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Vec<Vec3>, SohError> {
    Ok(walks_of(d, c, key)?.spots)
}

/// The fewest joints and legs that serve a room.
pub fn plan_room(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<RoomPaths, SohError> {
    plan_laid(d, c, key, true)
}

/// The same, but the paths Drydock laid there stay while they pass and have at most one joint more (`replace` false).
fn plan_laid(d: &Arc<Design>, c: &Arc<Companion>, key: &Text, replace: bool) -> Result<RoomPaths, SohError> {
    let r = room_of(c, key)?;
    let w = walks_of(d, c, key)?;
    let (new, ask) = plan_walks(d, &w)?;
    let place = |p: &Vec3| apply_point(&invert_affine(&r.frame).unwrap_or(identity()), p).map(|x| crate::js::jsnum::to_fixed(x / FEET_PER_METER, 1)).join(", ");
    let mut unserved: Vec<String> = new.unserved.iter().map(|s| format!("In {} no crew path can serve the place at {} m: nothing clear leads to it.", r.name, place(&ask.spots[*s]))).collect();
    unserved.extend(new.apart.iter().map(|[a, b]| format!("In {} crew can't walk from {} m to {} m: no straight legs join the two.", r.name, place(&ask.fixed[*a as usize]), place(&ask.fixed[*b as usize]))));
    let fresh = RoomPaths { joints: new.joints.clone(), legs: new.legs.clone(), unserved: unserved.clone() };
    if replace {
        return Ok(fresh);
    }
    // The old ones, their joints on the fixed ones where they meet, else on the frame's steps, so that they come out to the bit.
    let to_room = invert_affine(&r.frame)?;
    let mut old = RoomPaths { joints: ask.fixed.clone(), legs: vec![], unserved };
    for s in owned_states(d, c, &key.to_string())?.iter().filter(|s| s.job == OwnedJob::Path && s.state == OwnedState::Follows) {
        let Some(ends) = s.part.and_then(|id| d.parts.held(id)).map(path_segment_ends).transpose()?.flatten() else { continue };
        let at = ends.map(|p| {
            let i = old.joints.iter().position(|q| distance(&p, q) < SAME_FT).unwrap_or(old.joints.len());
            if i == old.joints.len() {
                old.joints.push(apply_point(&r.frame, &apply_point(&to_room, &p).map(|x| (x * STEP).round() / STEP)));
            }
            i as u32
        });
        old.legs.push(at);
    }
    let states = vec![flight_state()];
    let stays = !old.legs.is_empty() && old.joints.len() <= fresh.joints.len() + 1 && still_passes(&mut OnFoot { d, w: &w, states, through: true, strict: true }, &ask, &old.joints, &old.legs, &new)?;
    Ok(if stays { old } else { fresh })
}

/// What a leg is tied to: the door across it that crew have to open, as paths laid by hand are.
pub(super) fn tie_of_leg(d: &Arc<Design>, a: &Vec3, b: &Vec3) -> Result<JsMap<String, SettingValue>, SohError> {
    Ok(tied(shut_door(d, a, b)?.filter(|x| x.by_tie).map(|x| x.door)))
}

/// The key of a leg: where its ends are in the room, whichever way it goes.
pub(crate) fn name_of_leg(ends: &[Vec3; 2]) -> String {
    let mut names = ends.map(|p| p.map(|x| crate::js::jsnum::to_fixed(x + 0.0, 2)).join(","));
    names.sort();
    names.join(" to ")
}

/// A leg's key says where it is in the room, never which it is among others: a leg elsewhere is another.
fn as_wanted(d: &Arc<Design>, p: &RoomPaths, frame: &Mat4) -> Result<Vec<WantedPart>, SohError> {
    let to_room = invert_affine(frame)?;
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = vec![];
    for [a, b] in &p.legs {
        let ends = [a, b].map(|i| {
            let q = apply_point(&to_room, &p.joints[*i as usize]);
            let on = q.map(|x| (x * STEP).round() / STEP);
            if distance(&q, &on) < 1e-7 { on } else { q }
        });
        let key = name_of_leg(&ends);
        if seen.insert(key.clone()) {
            let settings = tie_of_leg(d, &p.joints[*a as usize], &p.joints[*b as usize])?;
            out.push(WantedPart { job: OwnedJob::Path, key, ty: PATH_WALK, faces: None, ends: Some(ends), facing: None, group: GROUP.to_owned(), settings, surfaces: None });
        }
    }
    Ok(out)
}

/// A room's paths as parts Drydock keeps, in its frame; none for a room crew don't use, unless it has some because it was named.
pub fn wanted_paths(w: &Work, key: &Text) -> Result<Vec<WantedPart>, SohError> {
    let r = w.room(key)?;
    // One the user changed is the user's, and no sign that Drydock lays any here.
    if !crew_walk(&r) && !r.parts.iter().any(|p| p.job == OwnedJob::Path && p.part.is_some() && !p.users) {
        return Ok(vec![]);
    }
    as_wanted(w.design(), &plan_laid(w.design(), w.companion(), key, false)?, &r.frame)
}

/// How many of the other places are tried from one, before it is said that none can be got to.
const MOST_OTHERS: usize = 16;

/// The places of some rooms from which crew get to none of the others, in words with the place and its joint named: they would head for the
/// nearest joint in sight, whatever it leads to. What the others are is the ship's places alone (`places`), by the game's own route, as the
/// Crew panel's trips are: which piece of the network has the hull's exit says nothing of them.
pub(super) fn astray(d: &Arc<Design>, c: &Arc<Companion>, keys: &[Text]) -> Result<Vec<String>, SohError> {
    let net = path_network(d, flight_state())?;
    let mut all: Vec<(PartId, Vec3, Option<u32>)> = vec![];
    for (id, at) in places(d)? {
        all.push((id, at, closest_path_node(d, &at, None)?));
    }
    let piece = |n: &Option<u32>| n.map(|n| net.piece_of[n as usize]);
    // Where most of them are: the first of equals.
    let mut count: Vec<(i32, usize)> = vec![];
    for p in all.iter().filter_map(|x| piece(&x.2)) {
        match count.iter_mut().find(|c| c.0 == p) {
            Some(c) => c.1 += 1,
            None => count.push((p, 1)),
        }
    }
    let Some(most) = count.iter().copied().reduce(|a, b| if b.1 > a.1 { b } else { a }).map(|x| x.0) else { return Ok(vec![]) };
    let others: Vec<Vec3> = all.iter().filter(|x| piece(&x.2) == Some(most)).map(|x| x.1).collect();
    let mut out = vec![];
    for key in keys {
        let r = room_of(c, key)?;
        let to_room = invert_affine(&r.frame)?;
        let place = |p: &Vec3| apply_point(&to_room, p).map(|x| crate::js::jsnum::to_fixed(x / FEET_PER_METER, 1)).join(", ");
        'spot: for s in walks_of(d, c, key)?.spots {
            let Some((id, _, Some(n))) = all.iter().find(|x| x.1 == s) else { continue };
            if net.piece_of[*n as usize] == most {
                continue;
            }
            for to in spread(&others, MOST_OTHERS) {
                if route(d, &s, &to, flight_state(), None)?.ok {
                    continue 'spot;
                }
            }
            let what = d.parts.held(*id).map_or_else(String::new, |p| super::uses::spaced(part_type_name(p.ty)).to_lowercase());
            out.push(format!("In {} the {what} at {} m has its nearest path end at {} m, and from there no path leads to the rest of the ship's places. Crew there go to it and stop.", r.name, place(&s), place(&net.g.nodes[*n as usize].at)));
            break;
        }
    }
    Ok(out)
}

/// How good a ship's paths are, compared field by field in this order, less being better but for right angles.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct PathScore {
    pub unreached: f64,
    /// The points a walker is sent to on a trip, the place itself included.
    pub mean_joints: f64,
    /// Legs under TINY_LEG_FT, over all trips.
    pub short_legs: f64,
    pub right_angles: f64,
    pub total_ft: f64,
    /// Trips over a path that runs into something, by the check `path-through-solid`: the game sends people that way all the same, so they aren't
    /// among `unreached`. No part of the order.
    pub stopped: f64,
}

/// How far a path's end may be from the network's joint for it.
const NODE_FT: f64 = 0.01;

/// The trips are those from every berth to every station, by the game's own route; on a very large ship some of them, spread evenly.
pub fn path_score(d: &Arc<Design>, _c: &Arc<Companion>, s: Option<&DesignState>) -> Result<PathScore, SohError> {
    let s = s.unwrap_or(flight_state());
    let mut bad = vec![];
    for p in live_of(d, &[PATH_WALK]) {
        if runs_into(d, p, s)?.is_some() {
            bad.extend(path_segment_ends(p)?);
        }
    }
    trips_score(d, s, &bad)
}

/// `path_score`, with the paths given that run into something.
fn trips_score(d: &Arc<Design>, s: &DesignState, bad: &[[Vec3; 2]]) -> Result<PathScore, SohError> {
    let (mut berths, mut stations) = (vec![], vec![]);
    for p in live_of(d, &(STATION_COMMAND..=CONSOLE_TRANSPORTER).chain([TURRET]).chain(BERTH_CAPT..=BERTH_TROOP).collect::<Vec<_>>()) {
        if matches!(p.ty, BERTH_CAPT..=BERTH_TROOP) {
            berths.extend(screen_center(p));
        } else {
            stations.extend(operator_loc(p)?);
        }
    }
    let trips: Vec<(Vec3, Vec3)> = berths.iter().flat_map(|b| stations.iter().map(|s| (*b, *s))).filter(|(a, b)| a.iter().chain(b).all(|x| x.is_finite())).collect();
    let mut out = PathScore::default();
    let mut walked = 0.0;
    for (from, to) in spread(&trips, MOST_TRIPS) {
        let r = route(d, &from, &to, s, None)?;
        if !r.ok {
            out.unreached += 1.0;
            continue;
        }
        walked += 1.0;
        out.mean_joints += r.points.len() as f64;
        let all: Vec<Vec3> = std::iter::once(from).chain(r.points).collect();
        let same = |a: &Vec3, b: &Vec3| distance(a, b) < NODE_FT;
        let into = |l: &[Vec3]| bad.iter().any(|[a, b]| same(a, &l[0]) && same(b, &l[1]) || same(a, &l[1]) && same(b, &l[0]));
        out.stopped += f64::from(u8::from(all.windows(2).any(into)));
        for l in all.windows(2) {
            let far = distance(&l[0], &l[1]);
            out.total_ft += far;
            out.short_legs += f64::from(u8::from(far < TINY_LEG_FT));
        }
        out.right_angles += all.windows(3).filter(|w| is_square(&sub(&w[1], &w[0]), &sub(&w[2], &w[1]))).count() as f64;
    }
    if walked > 0.0 {
        out.mean_joints /= walked;
    }
    Ok(out)
}
