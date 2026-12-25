// SPDX-License-Identifier: MIT
//! Whether a ship or a vehicle fits a bay, by two rules side by side. The game's: the pivot steps
//! from outside the hull into a room along a line nothing blocks (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1930-2007) and
//! rests on its lowest point (:5643-5655). Drydock's, stricter: the whole hull is clear at rest and all the way in. Nothing is changed.
//!
//! Prior art: engines' sweep tests cast a whole shape along a line. Pitfall: testing the two ends alone misses the wing that crosses
//! the door's frame between them.

use super::extent::{grown, meets, middle_of, part_bounds, refuse, turned};
use super::paths::walked_ids;
use crate::checks::report::launch_line;
use crate::companion::{Companion, DesignState, DoorsAre, GearIs, LinkEnd, RoomLinkKind, Text};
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
use crate::geometry::voids::{void_containing, VoidKind};
use crate::geometry::walls::{point_tri_distance, segment_tri_hit, SegmentTriRule};
use crate::model::bodies::{door_stop_name, is_decor_door};
use crate::model::index::{Box3, BoxTree};
use crate::model::mat4::{apply_point, apply_vector, invert_affine, multiply, Mat4};
use crate::vec3::{add, add_scaled, box_of, clamp01, cross, distance, dot, lerp, sub, unit_div_or_x, Bounds, Vec3};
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
}

#[derive(Clone, Default)]
pub struct BayTry {
    pub rest: Option<Mat4>,
    pub way: Option<Vec<Vec3>>,
}

/// Tries a craft in a room. Left out, it rests on the floor's middle, facing out of the door, and comes in straight along the door's axis
/// from one length outside.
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
    let mut out = BayFit { size: sub(&own.max, &own.min), ..BayFit::default() };

    // The way out: the room's largest entrance, else its largest door.
    let mut ways: Vec<(bool, f64, Option<PartId>, Mat4)> = vec![];
    for l in c.rooms.iter().flat_map(|e| e.links.values()).filter(|l| matches!(l.kind, RoomLinkKind::Entrance | RoomLinkKind::Door | RoomLinkKind::Opening)) {
        let Some(LinkEnd::Room { at, .. }) = l.ends.iter().find(|e| matches!(e, LinkEnd::Room { room, .. } if room == key)) else { continue };
        let outside = l.ends.iter().any(|e| matches!(e, LinkEnd::Outside { .. }));
        let size = box_of(l.outline.iter().map(|c| [c.at[0], c.at[1], 0.0]).collect::<Vec<_>>().iter()).map_or(0.0, |b| (b.max[0] - b.min[0]) * (b.max[1] - b.min[1]));
        // Its middle, +z along the way in or out; which of the two is told from the room's middle below.
        ways.push((outside, size, l.part, multiply(&r.frame, at)));
    }
    ways.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)));
    let floors: Vec<Vec3> = walked_ids(r).iter().filter_map(|id| d.parts.held(*id)).filter_map(|p| part_bounds(p)).map(|b| middle_of(&b)).collect();
    let up = apply_vector(&r.frame, &[0.0, 0.0, 1.0]);
    let middle = if floors.is_empty() { apply_point(&r.frame, &[0.0; 3]) } else { floors.iter().fold([0.0; 3], |m, p| add_scaled(&m, p, 1.0 / floors.len() as f64)) };
    // With no door known it faces along the room's longer side.
    let ahead = {
        let to_room = invert_affine(&r.frame)?;
        let own: Vec<Vec3> = walked_ids(r).iter().filter_map(|id| d.parts.held(*id)).flat_map(|p| p.meshes()).flat_map(|m| m.shape.pos.view().iter().map(|p| apply_point(&to_room, p)).collect::<Vec<_>>()).collect();
        let across = box_of(&own).is_some_and(|b| b.max[0] - b.min[0] > b.max[1] - b.min[1] + 0.01);
        apply_vector(&r.frame, if across { &[1.0, 0.0, 0.0] } else { &[0.0, 1.0, 0.0] })
    };
    let door = ways.first();
    out.door = door.and_then(|w| w.2);
    let axis = door.map(|w| {
        let z = unit_div_or_x(&apply_vector(&w.3, &[0.0, 0.0, 1.0]));
        let at = apply_point(&w.3, &[0.0; 3]);
        (at, if dot(&z, &sub(&middle, &at)) > 0.0 { z.map(|x| -x) } else { z })
    });

    let rest = match o.rest {
        Some(m) => m,
        None => {
            // On the floor under the middle, +y out of the door.
            let h = height_above_floor(d, &middle, open, Some(&up))?;
            let at = add_scaled(&middle, &up, under - h);
            let way = axis.map_or(ahead, |a| a.1);
            let y = add_scaled(&way, &up, -dot(&way, &up));
            let y = if dot(&y, &y) > 1e-6 { unit_div_or_x(&y) } else { ahead };
            let x = cross(&y, &up);
            [x[0], y[0], up[0], at[0], x[1], y[1], up[1], at[1], x[2], y[2], up[2], at[2], 0.0, 0.0, 0.0, 1.0]
        }
    };
    let pivot = apply_point(&rest, &[0.0; 3]);
    let way = match (&o.way, craft) {
        (Some(w), _) => Some(w.clone()),
        (None, Craft::Vehicle(_)) => None,
        // Straight in along the door's axis, from a length outside it, at the height it rests at.
        (None, _) => axis.map(|(at, z)| vec![add_scaled(&pivot, &z, dot(&sub(&at, &pivot), &z) + long), pivot]),
    };

    // The game's rule: the pivot alone (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1930-2007).
    let room = void_containing(d, &pivot, open, Some(&[VoidKind::Room]), None)?;
    if room.is_none() {
        out.game.why.push(GameWhy::PivotNotInRoom);
    } else {
        let h = height_above_floor(d, &pivot, open, Some(&up))?;
        out.game.pivot_ft = Some(h);
        out.game.rests = (h - under).abs() <= 0.25;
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
    if matches!(craft, Craft::Vehicle(_)) {
        out.game.pivot_ft = None;
        out.game.why.push(GameWhy::HeightNotKnown);
    }
    // A gravity module makes the floor hold it; an atmosphere does too, which a design can't say.
    let gravity = matches!(decode_props(&d.head)?, Some(DesignProps::Spacecraft(pre, _)) if pre.modules.life_support == LIFE_SUPPORT_GRAVITY_MODULE);
    out.game.moors = gravity.then_some(out.game.joins && out.game.rests);

    // Drydock's rule: every solid face of the craft against every one of the ship's, a foot at a time from outside to rest.
    let mut solids: Vec<([Vec3; 3], PartId)> = vec![];
    let turn = |v: &Vec3| turned(&rest, v);
    let placed: Vec<[Vec3; 3]> = tris.iter().map(|t| t.map(|p| turn(&p))).collect();
    let Some(about) = box_of(placed.iter().flatten()) else { return Ok(out) };
    let line = way.clone().unwrap_or_else(|| vec![pivot]);
    let Some(swept) = box_of(line.iter()) else { return Ok(out) };
    let reach = Bounds { min: std::array::from_fn(|k| swept.min[k] + about.min[k] - CLEARANCE_FT), max: std::array::from_fn(|k| swept.max[k] + about.max[k] + CLEARANCE_FT) };
    for p in live_of(d, &[HULL, WINDOW, DOOR, LANDING_GEAR]) {
        for t in part_tris(p, open)? {
            if box_of(t.iter()).is_some_and(|b| meets(&b, &reach)) {
                solids.push((t, p.id));
            }
        }
    }
    out.hull = WholeHullRule { clear: true, tightest_ft: f64::INFINITY, ..WholeHullRule::default() };
    let index = BoxTree::new(solids.iter().enumerate().filter_map(|(i, s)| Some((Box3::around(&box_of(s.0.iter())?), i as u32))).collect());
    let total: f64 = line.windows(2).map(|l| distance(&l[0], &l[1])).sum();
    let steps = (total / SWEEP_EVERY_FT).ceil().max(0.0) as usize;
    for i in 0..=steps {
        let along = if steps == 0 { total } else { total * i as f64 / steps as f64 };
        let at = if steps == 0 { pivot } else { place_along(&line, along) };
        let mut near = vec![];
        let q = Bounds { min: std::array::from_fn(|k| at[k] + about.min[k] - CLEARANCE_FT), max: std::array::from_fn(|k| at[k] + about.max[k] + CLEARANCE_FT) };
        index.meeting(&Box3::around(&q), &mut near);
        let mut least: Option<(f64, Vec3)> = None;
        for t in &placed {
            let t = t.map(|p| add(&p, &at));
            let Some(b) = box_of(t.iter()).map(|b| grown(&b, CLEARANCE_FT)) else { continue };
            for (s, part) in near.iter().map(|i| &solids[*i as usize]) {
                if !box_of(s.iter()).is_some_and(|x| meets(&x, &b)) {
                    continue;
                }
                let (far, place) = tri_gap(&t, s);
                // What it stands on or slides in over is no fault: a floor, a door's sill. `place` may be the craft's own nearest
                // point, so what it is near lies up to `far` lower.
                if far >= CLEARANCE_FT || dot(&sub(&place, &at), &up) - far < 0.1 - under {
                    continue;
                }
                if !out.hull.hits.contains(part) {
                    out.hull.hits.push(*part);
                }
                if least.is_none_or(|l| far < l.0) {
                    least = Some((far, place));
                }
            }
        }
        if let Some((far, place)) = least {
            out.hull.clear = false;
            if out.hull.along_ft.is_none() && i < steps {
                out.hull.along_ft = Some(along);
            }
            if far < out.hull.tightest_ft {
                (out.hull.tightest_ft, out.hull.at) = (far, Some(place));
            }
        }
    }
    if out.hull.clear {
        out.hull.tightest_ft = CLEARANCE_FT;
    }
    out.hull.hits.sort_unstable();
    for l in live_of(d, &[SPACE_VEHICLE_LAUNCHER]) {
        if let Some([pad, exit]) = launch_line(l) {
            if void_containing(d, &add_scaled(&pad, &up, 1.0), open, Some(&[VoidKind::Room]), None)?.is_some_and(|v| walked_ids(r).contains(&v.id)) {
                out.launch_clear.push((l.id, !path_blocked(d, &pad, &exit, open)?));
            }
        }
    }
    (out.rest, out.way) = (Some(rest), way);
    Ok(out)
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
