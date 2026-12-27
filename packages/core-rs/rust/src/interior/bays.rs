// SPDX-License-Identifier: MIT
//! Whether a ship or a vehicle fits a bay, by two rules side by side. The game's: the pivot steps
//! from outside the hull into a room along a line nothing blocks (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1930-2007) and
//! rests on its lowest point (:5643-5655). Drydock's, stricter: the whole hull is clear at rest and all the way in. Nothing is changed.
//!
//! **Where it is tried.** With nothing said, on the floor's middle behind the door. Where that doesn't do, and always where the way in goes up through the
//! floor or down through the ceiling, places all over the floor are tried, the nearest to the opening first and those beside it before those over it, with the way from the
//! opening to each: through it where the craft has room, over the barrier at its rim (rim.rs) where there is one, aside, and down. That is its middle, but an L's
//! middle is a corner of it: then the place where the craft is furthest from the opening's edge comes first, and others after it where that one is blocked.
//!
//! Prior art: engines' sweep tests cast a whole shape along a line. Pitfall: testing the two ends alone misses the wing that crosses
//! the door's frame between them.

use super::extent::{grown, joined, meets, middle_of, part_bounds, refuse, turned};
use super::openings::{box2, middle2, to_segment, Opening};
use super::passage::HATCH;
use super::paths::walked_ids;
use super::rim::RIM;
use crate::build::hull::kernel::inside2;
use crate::build::path_frames::col;
use crate::checks::report::launch_line;
use crate::companion::{Companion, DesignState, DoorsAre, GearIs, LinkEnd, OwnedJob, RoomLink, RoomLinkKind, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::new_design::LIFE_SUPPORT_GRAVITY_MODULE;
use crate::format::part_types::{DOOR, HULL, LANDING_GEAR, SPACE_VEHICLE_LAUNCHER, WINDOW};
use crate::format::parts::{Part, PartBody, PartId};
use crate::format::props::{decode_props, DesignProps};
use crate::format::units::FEET_PER_METER;
use crate::geometry::ground::lowest_hull_point;
use crate::geometry::movement::{height_above_floor, path_blocked, path_blocker};
use crate::geometry::obstruction::{is_inside_hull, live_of, obstruction_model, solid_silhouette};
use crate::geometry::rasterise::state_mesh;
use crate::geometry::silhouette::silhouette_path_blocked;
use crate::geometry::state::{door_state_in, flight_state, gear_state_in, DOOR_OPEN};
use crate::geometry::voids::{is_inside_void, void_containing, VoidKind};
use crate::geometry::walls::{point_tri_distance, segment_tri_hit, SegmentTriRule};
use crate::js::jsnum::js_min;
use crate::model::bodies::{door_stop_name, is_decor_door};
use crate::model::index::{Box3, BoxTree};
use crate::model::mat4::{apply_point, apply_vector, invert_affine, multiply, Mat4};
use crate::vec3::{add, add_scaled, box_of, clamp01, cross, distance, dot, lerp, sub, unit_div_or_x, Bounds, Vec2, Vec3};
use std::sync::Arc;

/// Drydock's rule keeps this far from every solid face, tried this often along the way in.
pub const CLEARANCE_FT: f64 = 1.0;
pub const SWEEP_EVERY_FT: f64 = 1.0;
/// A vehicle parks within this of a spot of its kind, its middle over it by no more than the second
/// (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2617-2628).
pub const PARKS_WITHIN_FT: f64 = 7.0 * FEET_PER_METER;
pub const PARKS_OVER_FT: f64 = 3.5 * FEET_PER_METER;

named! {
    pub enum VehicleKind { Ground = "ground", Water = "water", Space = "space", Rocket = "rocket" }
}
by_name!(VehicleKind);

/// A vehicle's length and width until the real ones are measured: its parking spot's drawing. Always said to be a stand-in.
pub fn stand_in_size(kind: VehicleKind) -> [f64; 2] {
    let meters = match kind {
        VehicleKind::Space => [17.0, 12.0],
        VehicleKind::Ground => [12.0, 6.0],
        VehicleKind::Rocket => [10.0, 10.0],
        VehicleKind::Water => [24.0, 12.0],
    };
    meters.map(|x| x * FEET_PER_METER)
}

/// How high over the floor a vehicle's stand-in is tried: 2 m, less than any of them is.
const VEHICLE_TRIED_FT: f64 = 2.0 * FEET_PER_METER;

/// What is tried in a bay. A ship is a design read on its own: it never enters the document, its undo or its companion.
#[derive(Clone)]
pub enum Craft {
    Ship { design: Arc<Design>, gear: GearIs },
    Box(Vec3),
    Vehicle(VehicleKind),
}

named! {
    pub enum GameWhy {
        PivotNotInRoom = "pivot-not-in-room",
        NoFloor = "no-floor",
        StartsInsideHull = "starts-inside-hull",
        DoorShutOnLine = "door-shut-on-line",
        LineBlocked = "line-blocked",
        /// A vehicle's: where its pivot rests, and whether its top clears, aren't judged. Said, not counted against it.
        HeightNotKnown = "height-not-known",
    }
}

#[derive(Clone, Default)]
pub struct GameRule {
    pub joins: bool,
    pub rests: bool,
    /// None with no gravity module: an atmosphere still gives gravity.
    pub moors: Option<bool>,
    pub why: Vec<GameWhy>,
    /// The pivot's height over the floor.
    pub pivot_ft: Option<f64>,
}

#[derive(Clone, Default)]
pub struct WholeHullRule {
    pub clear: bool,
    pub tightest_ft: f64,
    pub at: Option<Vec3>,
    /// The carrier's parts it meets or comes too near.
    pub hits: Vec<PartId>,
    /// How far along the way in the first hit is; None for none, or only at rest.
    pub along_ft: Option<f64>,
}

#[derive(Clone, Default)]
pub struct BayFit {
    pub game: GameRule,
    pub hull: WholeHullRule,
    /// The size tried: how wide, long and high, in its own frame. A vehicle's height is the one it is tried at, less than its own.
    pub size: Vec3,
    /// Where it was tried at rest, and the way in. A vehicle's are its stand-in's: the game parks it by its spot.
    pub rest: Option<Mat4>,
    pub way: Option<Vec<Vec3>>,
    pub door: Option<PartId>,
    /// A launcher's line through its own door: whether it is clear, for a bay with launchers.
    pub launch_clear: Vec<(PartId, bool)>,
    /// How many places on the floor were tried. More than one with no clear answer: none of them does.
    pub tried: u32,
}

#[derive(Clone, Default)]
pub struct BayTry {
    pub rest: Option<Mat4>,
    pub way: Option<Vec<Vec3>>,
}

/// How far a place that is tried stands off the walls of the walked space and off the opening, and how many are tried along each side of the floor beside those.
const OFF_WALL_FT: f64 = 0.05;
const PLACES_ALONG: usize = 7;
/// The most places whose way in is followed, for each way the craft can face.
const MOST_FOLLOWED: usize = 40;
/// How far over a rim's barrier a pivot goes.
const OVER_RIM_FT: f64 = 0.5;
/// How many places are looked at along each side of the box round an opening in a floor or a ceiling, and the most a way in is tried through.
const LOOKED_AT_ALONG: usize = 13;
const MOST_THROUGH: usize = 6;

/// The way into a bay.
struct WayIn {
    part: Option<PartId>,
    /// In the ship: a point on it, in a floor or a ceiling well inside its outline, and the way out of the room.
    at: Vec3,
    out: Vec3,
    /// Its own frame and outline.
    frame: Mat4,
    line: Vec<Vec2>,
    /// It is in a floor or a ceiling.
    level: bool,
    /// How far out along the axis the hull ends.
    deep: f64,
    /// How high up the room the pivot has to go over the barrier at its rim.
    over: Option<f64>,
}

/// A craft in its own frame, the room it is tried in, and the ship's solids round it.
struct Bay<'a> {
    d: &'a Arc<Design>,
    walked: Vec<Arc<Part>>,
    up: Vec3,
    tris: Vec<[Vec3; 3]>,
    own: Bounds,
    /// Its corners that reach furthest, whichever way.
    ends: Vec<Vec3>,
    /// The pivot over its lowest point.
    under: f64,
    vehicle: bool,
    solids: Vec<([Vec3; 3], PartId)>,
    index: BoxTree,
}

/// Tries a craft in a room. Left out, it rests on the floor's middle, facing out of the door, and comes in straight along the door's axis
/// from one length outside; the file's head says where else it is tried.
pub fn bay_fit(d: &Arc<Design>, c: &Arc<Companion>, key: &Text, craft: &Craft, o: &BayTry) -> Result<BayFit, SohError> {
    let Some(r) = c.rooms.as_ref().and_then(|e| e.rooms.get(key)) else { return refuse(format!("there is no room {key} in this ship")) };
    let open = flight_state();
    // The craft in its own frame: its solids (a box's or a vehicle's is one), its box, and its lowest point under the pivot.
    let (tris, under) = match craft {
        Craft::Ship { design, gear } => {
            let s = DesignState { doors: DoorsAre::Closed, gear: *gear, ..*open };
            (solid_tris(design, &s)?, lowest_hull_point(design, *gear).map_or(0.0, |z| -z))
        }
        Craft::Box(size) => (box_tris(size)?, size[2] / 2.0),
        // Only the spots' length and width are known: walls and posts are tried up to a person's height, and no ceiling.
        Craft::Vehicle(k) => {
            let [long, wide] = stand_in_size(*k);
            let size = [wide, long, VEHICLE_TRIED_FT];
            (box_tris(&size)?, size[2] / 2.0)
        }
    };
    let Some(own) = box_of(tris.iter().flatten()) else { return refuse("the ship to try has no hull") };
    let long = own.max[1] - own.min[1];
    let walked: Vec<Arc<Part>> = walked_ids(r).iter().filter_map(|id| d.parts.held(*id)).cloned().collect();
    let up = apply_vector(&r.frame, &[0.0, 0.0, 1.0]);
    let floors: Vec<Vec3> = walked.iter().filter_map(|p| part_bounds(p)).map(|b| middle_of(&b)).collect();
    let middle = if floors.is_empty() { apply_point(&r.frame, &[0.0; 3]) } else { floors.iter().fold([0.0; 3], |m, p| add_scaled(&m, p, 1.0 / floors.len() as f64)) };
    // With no door known it faces along the room's longer side.
    let ahead = {
        let to_room = invert_affine(&r.frame)?;
        let own: Vec<Vec3> = walked.iter().flat_map(|p| p.meshes()).flat_map(|m| m.shape.pos.view().iter().map(|p| apply_point(&to_room, p)).collect::<Vec<_>>()).collect();
        let across = box_of(&own).is_some_and(|b| b.max[0] - b.min[0] > b.max[1] - b.min[1] + 0.01);
        apply_vector(&r.frame, if across { &[1.0, 0.0, 0.0] } else { &[0.0, 1.0, 0.0] })
    };
    let door = way_in(d, c, key, &r.frame, &up, &middle)?;
    let vehicle = matches!(craft, Craft::Vehicle(_));
    let ends = furthest(&tris);
    let mut bay = Bay { d, walked, up, tris, own, ends, under, vehicle, solids: vec![], index: BoxTree::new(vec![]) };

    let searches = o.rest.is_none() && o.way.is_none();
    let round = door.as_ref().filter(|w| w.level || w.over.is_some());
    let mut fit = if let Some(w) = door.as_ref().filter(|w| searches && w.level) {
        bay.search(w)?.1
    } else {
        let rest = match o.rest {
            Some(m) => m,
            None => {
                // On the floor under the middle, +y out of the door.
                let h = height_above_floor(d, &middle, open, Some(&up))?;
                let way = door.as_ref().map_or(ahead, |w| w.out);
                let y = add_scaled(&way, &up, -dot(&way, &up));
                let y = if dot(&y, &y) > 1e-6 { unit_div_or_x(&y) } else { ahead };
                bay.standing(&y, &add_scaled(&middle, &up, under - h))
            }
        };
        let pivot = col(&rest, 3);
        let way = match &o.way {
            Some(w) => Some(w.clone()),
            None if vehicle => None,
            None => match (round, &door) {
                (Some(w), _) => Some(bay.route(w, &bay.through(w, &rest)?.0[0], &pivot)),
                // Straight in along the door's axis, from a length outside it, at the height it rests at.
                (None, Some(w)) => Some(vec![add_scaled(&pivot, &w.out, dot(&sub(&w.at, &pivot), &w.out) + long), pivot]),
                (None, None) => None,
            },
        };
        let first = bay.judged(&rest, way)?;
        match door.as_ref().filter(|_| searches && !vehicle && !works(&first)) {
            Some(w) => match bay.search(w)? {
                (true, found) => found,
                (false, found) => BayFit { tried: found.tried + 1, ..first },
            },
            None => first,
        }
    };

    fit.door = door.and_then(|w| w.part);
    // A gravity module makes the floor hold it; an atmosphere does too, which a design can't say.
    let gravity = matches!(decode_props(&d.head)?, Some(DesignProps::Spacecraft(pre, _)) if pre.modules.life_support == LIFE_SUPPORT_GRAVITY_MODULE);
    fit.game.moors = gravity.then_some(fit.game.joins && fit.game.rests);
    for l in live_of(d, &[SPACE_VEHICLE_LAUNCHER]) {
        if let Some([pad, exit]) = launch_line(l) {
            if void_containing(d, &add_scaled(&pad, &up, 1.0), open, Some(&[VoidKind::Room]), None)?.is_some_and(|v| bay.walked.iter().any(|p| p.id == v.id)) {
                fit.launch_clear.push((l.id, !path_blocked(d, &pad, &exit, open)?));
            }
        }
    }
    Ok(fit)
}

fn works(f: &BayFit) -> bool {
    f.game.joins && f.game.rests && f.hull.clear
}

/// The way into a room: its largest one to the outside, else its largest door.
fn way_in(d: &Arc<Design>, c: &Companion, key: &Text, frame: &Mat4, up: &Vec3, middle: &Vec3) -> Result<Option<WayIn>, SohError> {
    let mut best: Option<((bool, f64), &Arc<RoomLink>, Mat4)> = None;
    for l in c.rooms.iter().flat_map(|e| e.links.values()).filter(|l| matches!(l.kind, RoomLinkKind::Entrance | RoomLinkKind::Door | RoomLinkKind::Opening)) {
        let Some(LinkEnd::Room { at, .. }) = l.ends.iter().find(|e| matches!(e, LinkEnd::Room { room, .. } if room == key)) else { continue };
        let outside = l.ends.iter().any(|e| matches!(e, LinkEnd::Outside { .. }));
        let size = box_of(l.outline.iter().map(|c| [c.at[0], c.at[1], 0.0]).collect::<Vec<_>>().iter()).map_or(0.0, |b| (b.max[0] - b.min[0]) * (b.max[1] - b.min[1]));
        if best.as_ref().is_none_or(|b| (outside && !b.0.0) || (outside == b.0.0 && size > b.0.1)) {
            best = Some(((outside, size), l, multiply(frame, at)));
        }
    }
    let Some((_, l, at)) = best else { return Ok(None) };
    let line = Opening { at, outline: l.outline.clone() }.straight();
    let z = unit_div_or_x(&col(&at, 2));
    let place = col(&at, 3);
    let out = if dot(&z, &sub(middle, &place)) > 0.0 { z.map(|x| -x) } else { z };
    let level = dot(&out, up).abs() > HATCH;
    let part = |job: OwnedJob, key: &str| l.parts.iter().find(|p| p.job == job && p.key == *key).and_then(|p| d.parts.held(p.part?));
    let reach = |p: &Arc<Part>, way: &Vec3| p.meshes().flat_map(|m| m.shape.pos.view().iter().map(|q| dot(q, way)).collect::<Vec<_>>()).fold(f64::NEG_INFINITY, f64::max);
    let deep = part(OwnedJob::Doorway, "outside").map_or(0.0, |p| (reach(p, &out) - dot(&place, &out)).max(0.0));
    let over = part(OwnedJob::Edge, RIM).map(|p| reach(p, up) + OVER_RIM_FT);
    // Through a wall it comes at the height it rests at, whatever the door's.
    let within = if level { places_in(&line, &[[0.0; 2]]).first().map_or(place, |q| on_plane(&at, q)) } else { place };
    Ok(Some(WayIn { part: l.part, at: within, out, frame: at, line, level, deep, over }))
}

fn on_plane(frame: &Mat4, q: &Vec2) -> Vec3 {
    apply_point(frame, &[q[0], q[1], 0.0])
}

/// How far a flat shape, moved by `by`, stays inside an outline: its point nearest to the edge or furthest out, with how far in that one is. Under 0 it is out.
fn room_in(line: &[Vec2], shape: &[Vec2], by: &Vec2) -> (usize, f64) {
    let n = line.len();
    let mut least = (0, f64::INFINITY);
    for (i, s) in shape.iter().enumerate() {
        let q = [s[0] + by[0], s[1] + by[1]];
        let off = (0..n).fold(f64::INFINITY, |m, k| js_min(m, to_segment(&q, &line[k], &line[(k + 1) % n]).0));
        let far = if inside2(&q, line) { off } else { -off };
        if far < least.1 {
            least = (i, far);
        }
    }
    least
}

/// Where a flat shape goes through an outline, the best first and not two close together: the middle of the box round it where there is room for it, then where it has
/// the most, and others with room. The place with the most alone when there is room nowhere.
fn places_in(line: &[Vec2], shape: &[Vec2]) -> Vec<Vec2> {
    let has = |q: &Vec2| room_in(line, shape, q).1;
    let ([lo, hi], middle) = (box2(line), middle2(line));
    let step = [0, 1].map(|k| (hi[k] - lo[k]) / (LOOKED_AT_ALONG - 1) as f64);
    let mut all: Vec<(f64, Vec2)> = (0..LOOKED_AT_ALONG * LOOKED_AT_ALONG)
        .map(|i| [lo[0] + step[0] * (i % LOOKED_AT_ALONG) as f64, lo[1] + step[1] * (i / LOOKED_AT_ALONG) as f64])
        .map(|q| (has(&q), q))
        .collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    // From the best of them on to the place itself, by smaller and smaller steps.
    let mut best = (has(&middle), middle);
    if let Some(first) = all.first().filter(|f| f.0 > best.0 + 1e-6) {
        best = *first;
    }
    let mut part = 0.5;
    for _ in 0..100 {
        let round = (0..9).map(|i| [best.1[0] + step[0] * part * (f64::from(i % 3) - 1.0), best.1[1] + step[1] * part * (f64::from(i / 3) - 1.0)]).map(|q| (has(&q), q));
        match round.max_by(|a, b| a.0.total_cmp(&b.0)).filter(|q| q.0 > best.0 + 1e-6) {
            Some(q) => best = q,
            None => part /= 2.0,
        }
    }
    let mut out: Vec<Vec2> = vec![];
    for (_, q) in std::iter::once((has(&middle), middle)).chain([best]).chain(all).filter(|x| x.0 >= CLEARANCE_FT) {
        let apart = |p: &Vec2| (0..2).any(|k| (p[k] - q[k]).abs() >= 2.0 * step[k]);
        if out.len() < MOST_THROUGH && out.iter().all(apart) {
            out.push(q);
        }
    }
    if out.is_empty() {
        out.push(best.1);
    }
    out
}

/// The corners of a craft that reach furthest, each of 26 ways.
fn furthest(tris: &[[Vec3; 3]]) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = vec![];
    for n in 0..27 {
        let way = [n % 3, n / 3 % 3, n / 9].map(|k| f64::from(k) - 1.0);
        let far = tris.iter().flatten().max_by(|a, b| dot(a, &way).total_cmp(&dot(b, &way)));
        out.extend(far.filter(|p| !out.contains(p)));
    }
    out
}

impl Bay<'_> {
    /// The craft at a place, facing `y`, on the room's up.
    fn standing(&self, y: &Vec3, at: &Vec3) -> Mat4 {
        let (x, up) = (cross(y, &self.up), &self.up);
        [x[0], y[0], up[0], at[0], x[1], y[1], up[1], at[1], x[2], y[2], up[2], at[2], 0.0, 0.0, 0.0, 1.0]
    }

    fn high(&self, p: &Vec3) -> f64 {
        dot(p, &self.up)
    }

    fn at_height(&self, p: &Vec3, high: f64) -> Vec3 {
        add_scaled(p, &self.up, high - self.high(p))
    }

    /// From outside the hull through the opening at `by`, over its rim, aside and down to where the pivot rests.
    fn route(&self, w: &WayIn, by: &Vec3, pivot: &Vec3) -> Vec<Vec3> {
        const SPARE_FT: f64 = 2.0;
        let high = w.over.unwrap_or(f64::NEG_INFINITY).max(self.high(pivot));
        let over = self.at_height(pivot, high);
        let k = if w.level { 2 } else { 1 };
        let start = w.deep + self.own.max[k] - self.own.min[k] + SPARE_FT;
        let (from, inside) = if w.level {
            (*by, add_scaled(by, &w.out, (high - self.high(by)) / dot(&w.out, &self.up)))
        } else {
            let door = self.at_height(by, high);
            (door, add_scaled(&door, &w.out, dot(&sub(&over, &door), &w.out)))
        };
        let mut out = vec![add_scaled(&from, &w.out, start)];
        for p in [inside, over, *pivot] {
            if out.last().is_none_or(|q| distance(q, &p) > 0.01) {
                out.push(p);
            }
        }
        out
    }

    /// The ship's solid faces that a craft may meet while its pivot is in this box.
    fn look_round(&mut self, pivots: &Bounds) -> Result<(), SohError> {
        // As far as it reaches from its pivot, whichever way it faces.
        let far = self.ends.iter().map(|p| dot(p, p).sqrt()).fold(0.0, f64::max) + CLEARANCE_FT;
        let reach = grown(pivots, far);
        self.solids.clear();
        for p in live_of(self.d, &[HULL, WINDOW, DOOR, LANDING_GEAR]) {
            for t in part_tris(p, flight_state())? {
                if box_of(t.iter()).is_some_and(|b| meets(&b, &reach)) {
                    self.solids.push((t, p.id));
                }
            }
        }
        self.index = BoxTree::new(self.solids.iter().enumerate().filter_map(|(i, s)| Some((Box3::around(&box_of(s.0.iter())?), i as u32))).collect());
        Ok(())
    }

    /// Drydock's rule along a line of the pivot's: every solid face of the craft against every one of the ship's, a foot at a time. `first`: no further than the first it meets.
    fn swept(&self, rest: &Mat4, line: &[Vec3], first: bool) -> WholeHullRule {
        let mut out = WholeHullRule { clear: true, tightest_ft: CLEARANCE_FT, ..WholeHullRule::default() };
        let placed: Vec<[Vec3; 3]> = self.tris.iter().map(|t| t.map(|p| turned(rest, &p))).collect();
        let Some(about) = box_of(placed.iter().flatten()) else { return out };
        let mut tightest = f64::INFINITY;
        let total: f64 = line.windows(2).map(|l| distance(&l[0], &l[1])).sum();
        let steps = (total / SWEEP_EVERY_FT).ceil().max(0.0) as usize;
        for i in 0..=steps {
            let along = if steps == 0 { total } else { total * i as f64 / steps as f64 };
            let at = if steps == 0 { line[line.len() - 1] } else { place_along(line, along) };
            let mut near = vec![];
            let q = Bounds { min: std::array::from_fn(|k| at[k] + about.min[k] - CLEARANCE_FT), max: std::array::from_fn(|k| at[k] + about.max[k] + CLEARANCE_FT) };
            self.index.meeting(&Box3::around(&q), &mut near);
            if near.is_empty() {
                continue;
            }
            let mut least: Option<(f64, Vec3)> = None;
            for t in &placed {
                let t = t.map(|p| add(&p, &at));
                let Some(b) = box_of(t.iter()).map(|b| grown(&b, CLEARANCE_FT)) else { continue };
                for (s, part) in near.iter().map(|i| &self.solids[*i as usize]) {
                    if !box_of(s.iter()).is_some_and(|x| meets(&x, &b)) {
                        continue;
                    }
                    let (far, place) = tri_gap(&t, s);
                    // What it stands on or slides in over is no fault: a floor, a door's sill. `place` may be the craft's own nearest
                    // point, so what it is near lies up to `far` lower.
                    if far >= CLEARANCE_FT || dot(&sub(&place, &at), &self.up) - far < 0.1 - self.under {
                        continue;
                    }
                    if !out.hits.contains(part) {
                        out.hits.push(*part);
                    }
                    if least.is_none_or(|l| far < l.0) {
                        least = Some((far, place));
                    }
                }
            }
            if let Some((far, place)) = least {
                out.clear = false;
                if out.along_ft.is_none() && i < steps {
                    out.along_ft = Some(along);
                }
                if far < tightest {
                    tightest = far;
                    (out.tightest_ft, out.at) = (far, Some(place));
                }
                if first {
                    break;
                }
            }
        }
        out.hits.sort_unstable();
        out
    }

    /// Both rules for a craft at a place that comes in by a way.
    fn judged(&mut self, rest: &Mat4, way: Option<Vec<Vec3>>) -> Result<BayFit, SohError> {
        let (d, open) = (self.d, flight_state());
        let mut out = BayFit { size: sub(&self.own.max, &self.own.min), tried: 1, ..BayFit::default() };
        let pivot = col(rest, 3);
        // The game's rule: the pivot alone (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1930-2007).
        let room = void_containing(d, &pivot, open, Some(&[VoidKind::Room]), None)?;
        if room.is_none() {
            out.game.why.push(GameWhy::PivotNotInRoom);
        } else {
            let h = height_above_floor(d, &pivot, open, Some(&self.up))?;
            out.game.pivot_ft = Some(h);
            out.game.rests = (h - self.under).abs() <= 0.25;
            if !out.game.rests {
                out.game.why.push(GameWhy::NoFloor);
            }
        }
        if let Some(w) = &way {
            let model = obstruction_model(d, open)?;
            if w.first().is_some_and(|p| is_inside_hull(&model, p).unwrap_or(false) || void_containing(d, p, open, Some(&[VoidKind::Room]), None).is_ok_and(|v| v.is_some())) {
                out.game.why.push(GameWhy::StartsInsideHull);
            }
            let shut = DesignState { doors: DoorsAre::Closed, ..*open };
            for l in w.windows(2) {
                if path_blocked(d, &l[0], &l[1], open)? {
                    out.game.why.push(GameWhy::LineBlocked);
                    break;
                }
                // Said, not counted against it: the door has to be opened first.
                let hit = path_blocker(d, &l[0], &l[1], &shut)?;
                if hit.is_some_and(|b| b.part.ty == DOOR) && !out.game.why.contains(&GameWhy::DoorShutOnLine) {
                    out.game.why.push(GameWhy::DoorShutOnLine);
                }
            }
        }
        out.game.joins = room.is_some() && !out.game.why.iter().any(|w| matches!(w, GameWhy::StartsInsideHull | GameWhy::LineBlocked));
        if self.vehicle {
            out.game.pivot_ft = None;
            out.game.why.push(GameWhy::HeightNotKnown);
        }
        let line = way.clone().unwrap_or_else(|| vec![pivot]);
        if let Some(b) = box_of(line.iter()) {
            self.look_round(&b)?;
        }
        out.hull = self.swept(rest, &line, false);
        (out.rest, out.way) = (Some(*rest), way);
        Ok(out)
    }

    /// The first corner of the craft that is out of the room's walked space, with the pivot at a place.
    fn sticks_out(&self, rest: &Mat4, pivot: &Vec3) -> Result<Option<Vec3>, SohError> {
        const OFF_FLOOR_FT: f64 = 0.15;
        for e in &self.ends {
            // Its feet stand on the floor's own face.
            let e = [e[0], e[1], e[2].max(OFF_FLOOR_FT - self.under)];
            let p = add(&turned(rest, &e), pivot);
            let mut held = false;
            for v in &self.walked {
                held = held || is_inside_void(self.d, v, &p, flight_state())?;
            }
            if !held {
                return Ok(Some(p));
            }
        }
        Ok(None)
    }

    /// Where the craft, facing as `rest` has it, comes through the opening, the best place first and never none; and where it has room for it nowhere, its corner that is
    /// furthest over the edge at the best one. Of a vehicle too little is known, and through a wall it comes by the opening's own middle.
    fn through(&self, w: &WayIn, rest: &Mat4) -> Result<(Vec<Vec3>, Option<Vec3>), SohError> {
        if !w.level || self.vehicle {
            return Ok((vec![w.at], None));
        }
        let to = invert_affine(&w.frame)?;
        let ends: Vec<Vec3> = self.ends.iter().map(|e| turned(rest, e)).collect();
        let shape: Vec<Vec2> = ends.iter().map(|e| turned(&to, e)).map(|q| [q[0], q[1]]).collect();
        let places = places_in(&w.line, &shape);
        let (i, far) = room_in(&w.line, &shape, &places[0]);
        let by: Vec<Vec3> = places.iter().map(|q| on_plane(&w.frame, q)).collect();
        let tight = (far < CLEARANCE_FT).then(|| add(&ends[i], &by[0]));
        Ok((by, tight))
    }

    /// The pivot at rest over a place in plan, on the floor of the walked space that the way in comes to first. None where nobody walks.
    fn rests_over(&self, w: &WayIn, plan: &Vec3, middle: f64) -> Result<Option<Vec3>, SohError> {
        const LOOK_FROM_FT: f64 = 3.0;
        let from_door = Some(self.high(&w.at) + LOOK_FROM_FT).filter(|_| !w.level || dot(&w.out, &self.up) < 0.0);
        for high in from_door.into_iter().chain([middle]) {
            let p = self.at_height(plan, high);
            for v in &self.walked {
                if is_inside_void(self.d, v, &p, flight_state())? {
                    let h = height_above_floor(self.d, &p, flight_state(), Some(&self.up))?;
                    let rest = add_scaled(&p, &self.up, self.under - h);
                    // Over the opening it would fall out.
                    return Ok(if is_inside_void(self.d, v, &rest, flight_state())? { Some(rest) } else { None });
                }
            }
        }
        Ok(None)
    }

    /// Tries places all over the floor, the nearest to the way in first, and gives the first that does, by both rules and with the whole craft in the room. False with the one
    /// that comes nearest to it when none does.
    fn search(&mut self, w: &WayIn) -> Result<(bool, BayFit), SohError> {
        let Some(room) = joined(self.walked.iter().filter_map(|p| part_bounds(p))) else { return Ok((false, BayFit { size: sub(&self.own.max, &self.own.min), ..BayFit::default() })) };
        let middle = self.high(&middle_of(&room));
        let flat = |v: &Vec3| add_scaled(v, &self.up, -dot(v, &self.up));
        let facing: Vec<Vec3> = if w.level {
            // Along the opening's longer side, or across.
            let [lo, hi] = box2(&w.line);
            let [x, y] = [0, 1].map(|k| unit_div_or_x(&flat(&col(&w.frame, k))));
            if hi[0] - lo[0] > hi[1] - lo[1] { vec![x, y] } else { vec![y, x] }
        } else {
            vec![unit_div_or_x(&flat(&w.out))]
        };
        let mut tried = 0;
        // How far the best of them came, its way in, and where the craft was out of the room or against the opening's edge.
        let mut best: Option<(u8, Vec<Vec3>, Mat4, Option<Vec3>)> = None;
        let corners: Vec<Vec3> = self.walked.iter().flat_map(|p| p.meshes()).flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect();
        for y in facing {
            let axes = [cross(&y, &self.up), y];
            let turn = self.standing(&y, &[0.0; 3]);
            let on = |p: &Vec3| -> Vec2 { [dot(p, &axes[0]), dot(p, &axes[1])] };
            let [lo, hi] = box2(&corners.iter().map(on).collect::<Vec<_>>());
            let [open_lo, open_hi] = box2(&w.line.iter().map(|q| on(&apply_point(&w.frame, &[q[0], q[1], 0.0]))).collect::<Vec<_>>());
            // Against the walls, beside the opening, before its middle, and evenly between the walls.
            let along = [0, 1].map(|k| {
                let (from, to) = (lo[k] - self.own.min[k] + OFF_WALL_FT, hi[k] - self.own.max[k] - OFF_WALL_FT);
                if from > to {
                    return vec![(from + to) / 2.0];
                }
                let mut l = vec![open_lo[k] - self.own.max[k] - CLEARANCE_FT, open_hi[k] - self.own.min[k] + CLEARANCE_FT, on(&w.at)[k]];
                l.extend((0..PLACES_ALONG).map(|i| from + (to - from) * i as f64 / (PLACES_ALONG - 1) as f64));
                l.retain(|x| *x >= from && *x <= to);
                l.sort_by(f64::total_cmp);
                l.dedup_by(|a, b| (*a - *b).abs() < 0.1);
                l
            });
            let mid = on(&w.at);
            let mut places: Vec<(bool, f64, Vec2)> = vec![];
            for a in &along[0] {
                for b in &along[1] {
                    let q = [*a, *b];
                    let over = w.level && (0..2).all(|k| q[k] + self.own.min[k] < open_hi[k] && q[k] + self.own.max[k] > open_lo[k]);
                    let off = [q[0] - mid[0], q[1] - mid[1]];
                    places.push((over, off[0] * off[0] + off[1] * off[1], q));
                }
            }
            places.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
            let mut rests: Vec<Vec3> = vec![];
            for (.., q) in &places {
                tried += 1;
                let plan = add_scaled(&axes[0].map(|x| x * q[0]), &axes[1], q[1]);
                rests.extend(self.rests_over(w, &plan, middle)?);
            }
            // All of it that any of these ways can come by.
            let (by, tight) = self.through(w, &turn)?;
            let ways: Vec<Vec3> = rests.iter().flat_map(|p| by.iter().flat_map(|b| self.route(w, b, p))).collect();
            let Some(all) = box_of(&ways) else { continue };
            self.look_round(&all)?;
            let mut seen = |far: u8, way: Vec<Vec3>, rest: Mat4, at: Option<Vec3>| if best.as_ref().is_none_or(|b| far > b.0) { best = Some((far, way, rest, at)) };
            // How high the pivot went, and the place where the way up to there is free.
            let mut through: Option<(f64, Option<Vec3>)> = None;
            let mut followed = 0;
            for p in &rests {
                let rest = self.standing(&y, p);
                let mut way = self.route(w, &by[0], p);
                if let Some(at) = self.sticks_out(&turn, p)? {
                    seen(0, way, rest, Some(at));
                    continue;
                }
                if followed >= MOST_FOLLOWED {
                    break;
                }
                followed += 1;
                if !self.swept(&turn, &[*p], true).clear {
                    seen(1, way, rest, None);
                    continue;
                }
                if self.vehicle {
                    return Ok((true, BayFit { tried, ..self.judged(&rest, None)? }));
                }
                // Through the opening it is the same for all of them that lie as high.
                if w.level {
                    let high = self.high(&way[1]);
                    let free = match through.filter(|t| (t.0 - high).abs() < 0.01) {
                        Some(t) => t.1,
                        None => {
                            let mut free = None;
                            for b in by.iter().filter(|_| tight.is_none()) {
                                let up = self.route(w, b, p);
                                if self.swept(&turn, &up[..2], true).clear && !path_blocked(self.d, &up[0], &up[1], flight_state())? {
                                    free = Some(*b);
                                    break;
                                }
                            }
                            free
                        }
                    };
                    through = Some((high, free));
                    let Some(b) = free else {
                        seen(2, way, rest, tight);
                        continue;
                    };
                    way = self.route(w, &b, p);
                }
                let mut out = None;
                for q in &way[1..way.len() - 1] {
                    out = match out { None => self.sticks_out(&turn, q)?, x => x };
                }
                if out.is_some() {
                    seen(3, way, rest, out);
                    continue;
                }
                if self.swept(&turn, if w.level { &way[1..] } else { &way }, true).clear {
                    let fit = BayFit { tried, ..self.judged(&rest, Some(way.clone()))? };
                    if works(&fit) {
                        return Ok((true, fit));
                    }
                    self.look_round(&all)?;
                }
                seen(4, way, rest, None);
            }
        }
        let Some((_, way, rest, at)) = best else { return Ok((false, BayFit { size: sub(&self.own.max, &self.own.min), tried, game: GameRule { why: vec![GameWhy::NoFloor], ..GameRule::default() }, ..BayFit::default() })) };
        let mut fit = BayFit { tried, ..self.judged(&rest, Some(way).filter(|_| !self.vehicle))? };
        if fit.hull.clear && at.is_some() {
            // Nothing solid is there: it goes through the room's own wall, floor or ceiling.
            (fit.hull.clear, fit.hull.tightest_ft, fit.hull.at) = (false, 0.0, at);
        }
        Ok((false, fit))
    }
}

fn place_along(line: &[Vec3], along: f64) -> Vec3 {
    let mut left = along;
    for l in line.windows(2) {
        let far = distance(&l[0], &l[1]);
        if left <= far && far > 0.0 {
            return lerp(&l[0], &l[1], left / far);
        }
        left -= far;
    }
    line[line.len() - 1]
}

fn box_tris(size: &Vec3) -> Result<Vec<[Vec3; 3]>, SohError> {
    let half = size.map(|x| x / 2.0);
    let m = crate::build::shapes::box_(&half.map(|x| -x), &half)?;
    Ok(m.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect())
}

/// A solid part's faces as it stands in a state; none for a door standing open.
fn part_tris(p: &Arc<Part>, s: &DesignState) -> Result<Vec<[Vec3; 3]>, SohError> {
    let mesh = match (&p.body, p.ty) {
        (PartBody::List { mesh, .. }, _) => Some(mesh),
        (PartBody::State(_), DOOR) => match door_state_in(p, s)? {
            DOOR_OPEN => None,
            st => state_mesh(p, st),
        },
        (PartBody::State(_), LANDING_GEAR) => state_mesh(p, gear_state_in(p, s)?),
        _ => None,
    };
    Ok(mesh.map_or_else(Vec::new, |m| m.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect()))
}

fn solid_tris(d: &Arc<Design>, s: &DesignState) -> Result<Vec<[Vec3; 3]>, SohError> {
    let mut out = vec![];
    for p in live_of(d, &[HULL, WINDOW, DOOR, LANDING_GEAR]) {
        out.extend(part_tris(p, s)?);
    }
    Ok(out)
}

/// How near two triangles come, and where: 0 where they cross. The least is at a corner of one, or between an edge of each.
fn tri_gap(a: &[Vec3; 3], b: &[Vec3; 3]) -> (f64, Vec3) {
    let edges = |t: &[Vec3; 3]| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]];
    for (x, y) in [(a, b), (b, a)] {
        for [p, q] in edges(x) {
            if let Some(t) = segment_tri_hit(&p, &q, y, Some(SegmentTriRule::Closed)) {
                return (0.0, lerp(&p, &q, t));
            }
        }
    }
    let mut best = (f64::INFINITY, a[0]);
    for (x, y) in [(a, b), (b, a)] {
        for p in x {
            let far = point_tri_distance(p, &y[0], &y[1], &y[2]);
            if far < best.0 {
                best = (far, *p);
            }
        }
    }
    for [p, q] in edges(a) {
        for [u, v] in edges(b) {
            // The nearest places of two lines, held to the segments, once each way round.
            let (d1, d2, w) = (sub(&q, &p), sub(&v, &u), sub(&p, &u));
            let (aa, bb, cc, dd, ee) = (dot(&d1, &d1), dot(&d1, &d2), dot(&d2, &d2), dot(&d1, &w), dot(&d2, &w));
            let k = aa * cc - bb * bb;
            let s = if k > 1e-12 { clamp01((bb * ee - cc * dd) / k) } else { 0.0 };
            let t = clamp01((bb * s + ee) / cc.max(1e-12));
            let s = clamp01((bb * t - dd) / aa.max(1e-12));
            let (m, n) = (add_scaled(&p, &d1, s), add_scaled(&u, &d2, t));
            let far = distance(&m, &n);
            if far < best.0 {
                best = (far, m);
            }
        }
    }
    best
}

/// The launcher whose line a door's closed state blocks, every one of them: the game takes the first in an order that isn't fixed
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7153-7174), so more than one is a warning.
pub fn launchers_for_door(d: &Arc<Design>, door: PartId) -> Result<Vec<PartId>, SohError> {
    let Some(p) = d.parts.held(door).filter(|p| p.ty == DOOR && !is_decor_door(p) && door_stop_name(p).is_empty()) else { return Ok(vec![]) };
    let shut = DesignState { doors: DoorsAre::Closed, ..*flight_state() };
    let Some(sil) = solid_silhouette(d, p, &shut)? else { return Ok(vec![]) };
    let all = live_of(d, &[SPACE_VEHICLE_LAUNCHER]);
    Ok(all.into_iter().filter(|l| launch_line(l).is_some_and(|[pad, exit]| silhouette_path_blocked(&sil, &pad, &exit))).map(|l| l.id).collect())
}
