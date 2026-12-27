// SPDX-License-Identifier: MIT
//! What is between two walked spaces, measured square to their floors: the slab over one and under the other, or the place they share.
//! Any two downs: it is measured along each room's own up, and the thinner of the two is what counts.
//!
//! The game's floor search and its sight test both go along lines (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:5030-5090), so
//! this does too: upright lines every foot over the area the two have in common, and at every corner of either, just inside it.

use super::extent::{grown, joined, meets, rough_outline, slope_at, walked_bounds, walked_space};
use super::platforms::platform_of;
use super::shape::{pieces_of, shells_of, CREW_CRAWL_FT, PLAYER_CRAWL_FT};
use super::work::Work;
use crate::build::path_frames::{col, frame_of, square_to};
use crate::checks::diagnostics_pathing::HEADROOM_VOID_FT;
use crate::companion::{Companion, OwnedJob, RoomRecord, Space, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::ROOM_VOID;
use crate::format::parts::PartId;
use crate::build::rooms::list_mesh;
use crate::geometry::voids::vertical_crossings;
use crate::js::jsmath::hypot2;
use crate::mesh::Mesh;
use crate::model::mat4::{apply_point, invert_affine, Mat4};
use crate::model::transform::transform_faces;
use crate::vec3::{box_of, cross, dot, unit_div_hypot, Bounds, Vec2, Vec3};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

/// The least slab between two walked spaces of different rooms, whatever their downs: the game's sight test steps at most a foot
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:5036-5051), so it can't see through this.
pub const LEAST_SLAB_FT: f64 = 1.0;
/// Two spaces share a place when they do so for more than this along a line: patches of one room overlap by less, and faces that only
/// touch don't count.
pub const SHARED_FT: f64 = 0.06;
/// How far in from a corner its line runs.
const CORNER_IN_FT: f64 = 0.03;
/// The most lines along one side of the area.
const MOST_LINES: f64 = 48.0;

/// A walked space in the ship, with its up.
#[derive(Clone)]
pub struct Walk {
    pub shells: Vec<Arc<Mesh>>,
    pub up: Vec3,
    pub bounds: Bounds,
}

impl Walk {
    pub fn new(shells: Vec<Arc<Mesh>>, up: Vec3) -> Option<Walk> {
        let bounds = joined(shells.iter().filter_map(|m| box_of(m.shape.pos.view().iter())))?;
        Some(Walk { shells, up: unit_div_hypot(&up), bounds })
    }

    /// A room's walked space as its record has it, nothing held down and nothing cut out. None for a platform: it lies in its room, so nothing has to be between the two or between it and
    /// another one there, and its record goes on past the hull.
    pub fn of_record(r: &Arc<RoomRecord>) -> Result<Option<Walk>, SohError> {
        if platform_of(r).is_some() {
            return Ok(None);
        }
        let shells = shells_of(r)?.shells.iter().map(|s| transform_faces(&s.faces, &r.frame)).collect::<Result<Vec<_>, _>>()?;
        Ok(Walk::new(shells, col(&r.frame, 2)))
    }

    /// One room void as it is.
    pub fn of_void(d: &Arc<Design>, id: PartId) -> Result<Option<Walk>, SohError> {
        let Some(m) = d.parts.held(id).filter(|p| p.ty == ROOM_VOID).and_then(|p| list_mesh(p)) else { return Ok(None) };
        Ok(Walk::new(vec![m.clone()], crate::checks::geometry_checks::room_void_gravity_up(d, id)?))
    }
}

/// The slab between two spaces where it is thinnest.
#[derive(Clone, Copy, Debug)]
pub struct Slab {
    /// Its thickness; under 0 where they share a place, by how much.
    pub ft: f64,
    /// A place in it, in the ship.
    pub at: Vec3,
    /// Whether the second is over the first, along the first's up.
    pub over: bool,
    /// The height of its near side in the first one's measuring frame (`measure_frame`).
    pub from_z: f64,
}

/// The frame a space is measured in: +z its up, its origin the ship's.
pub fn measure_frame(up: &Vec3) -> Mat4 {
    let x = square_to(&if up[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }, up);
    frame_of(&[0.0; 3], &x, &cross(up, &x), up)
}

/// The thinnest slab between two spaces along the first one's up, of at most `reach` feet; None where no line meets both within it.
/// Where they share a place that place is given.
pub fn slab_along(a: &Walk, b: &Walk, reach: f64) -> Result<Option<Slab>, SohError> {
    let mut best: Option<Slab> = None;
    each_line(a, b, reach, &mut |s| {
        if best.is_none_or(|x| s.ft < x.ft) {
            best = Some(s);
        }
    })?;
    Ok(best)
}

/// The same along either one's up, whichever finds less.
pub fn slab_between(a: &Walk, b: &Walk, reach: f64) -> Result<Option<Slab>, SohError> {
    let x = slab_along(a, b, reach)?;
    if dot(&a.up, &b.up).abs() > 1.0 - 1e-9 {
        return Ok(x);
    }
    let y = slab_along(b, a, reach)?.map(|s| Slab { over: !s.over, ..s });
    Ok(match (x, y) {
        (Some(x), Some(y)) => Some(if y.ft < x.ft { y } else { x }),
        (x, y) => x.or(y),
    })
}

/// Every slab the lines find, one a line and pair of spaces that face each other over it.
pub fn each_line(a: &Walk, b: &Walk, reach: f64, found: &mut dyn FnMut(Slab)) -> Result<(), SohError> {
    if !meets(&grown(&a.bounds, reach), &b.bounds) {
        return Ok(());
    }
    let to_ship = measure_frame(&a.up);
    let to = invert_affine(&to_ship)?;
    let seen = |w: &Walk| w.shells.iter().map(|m| transform_faces(m, &to)).collect::<Result<Vec<_>, _>>();
    let (sa, sb) = (seen(a)?, seen(b)?);
    let corners = |l: &[Arc<Mesh>]| -> Vec<Vec3> { l.iter().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect() };
    let (pa, pb) = (corners(&sa), corners(&sb));
    let (Some(ba), Some(bb)) = (box_of(&pa), box_of(&pb)) else { return Ok(()) };
    let (lo, hi): (Vec2, Vec2) = (std::array::from_fn(|k| ba.min[k].max(bb.min[k])), std::array::from_fn(|k| ba.max[k].min(bb.max[k])));
    if lo[0] >= hi[0] || lo[1] >= hi[1] || ba.min[2] - reach > bb.max[2] || bb.min[2] - reach > ba.max[2] {
        return Ok(());
    }
    let mut at: Vec<Vec2> = vec![];
    let n = [0, 1].map(|k| (hi[k] - lo[k]).ceil().clamp(1.0, MOST_LINES));
    for i in 0..n[0] as usize {
        for j in 0..n[1] as usize {
            at.push([lo[0] + (hi[0] - lo[0]) * (i as f64 + 0.5) / n[0], lo[1] + (hi[1] - lo[1]) * (j as f64 + 0.5) / n[1]]);
        }
    }
    // A corner's own line runs along walls; one a hair into a floor or ceiling triangle of that corner doesn't, however the space lies. So the
    // corner of a corridor that leans into a room is met, however small the piece of it in there.
    for l in [&sa, &sb] {
        let mut met: HashSet<[i64; 2]> = HashSet::new();
        for t in l.iter().flat_map(|m| m.shape.pos.view().tris()) {
            let [p, q, r] = t.map(|p| [p[0], p[1]]);
            // Upright triangles have no inside in plan.
            if ((q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])).abs() < 1e-6 {
                continue;
            }
            let mid = [0, 1].map(|k| (p[k] + q[k] + r[k]) / 3.0);
            for c in [p, q, r] {
                let far = hypot2(mid[0] - c[0], mid[1] - c[1]);
                let into: Vec2 = [0, 1].map(|k| c[k] + (mid[k] - c[k]) * (CORNER_IN_FT / far).min(0.5));
                if (0..2).all(|k| into[k] > lo[k] && into[k] < hi[k]) && met.insert(c.map(|x| (x * 100.0).round() as i64)) {
                    at.push(into);
                }
            }
        }
    }
    let spans = |l: &[Arc<Mesh>], q: &Vec2| -> Vec<Vec2> { l.iter().flat_map(|m| vertical_crossings(m, q[0], q[1]).as_chunks::<2>().0.to_vec()).collect() };
    for q in &at {
        let ys = spans(&sb, q);
        if ys.is_empty() {
            continue;
        }
        for x in spans(&sa, q) {
            for y in &ys {
                let (up, down) = (y[0] - x[1], x[0] - y[1]);
                let (ft, over, from_z) = if up >= down { (up, true, x[1]) } else { (down, false, x[0]) };
                if ft <= reach {
                    // The middle of what is between them, or of what they share.
                    let z = if ft < 0.0 { (x[0].max(y[0]) + x[1].min(y[1])) / 2.0 } else if over { x[1] + ft / 2.0 } else { x[0] - ft / 2.0 };
                    found(Slab { ft, at: apply_point(&to_ship, &[q[0], q[1], z]), over, from_z });
                }
            }
        }
    }
    Ok(())
}

/// A room as the slab rules see it: one kept track of by its key, or a room void nobody keeps.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Who {
    Room(Text),
    Void(PartId),
}

/// Room voids no record knows: neither a room's nor a link's, and not a door's own.
pub fn found_voids(d: &Arc<Design>, c: &Companion) -> Vec<PartId> {
    let known: HashSet<PartId> = c.rooms.iter().flat_map(|e| e.rooms.values().flat_map(|r| super::contents::own_parts(r)).chain(e.links.values().flat_map(|l| crate::companion::drop::link_part_ids(l).collect::<Vec<_>>()))).collect();
    let index = d.parts.index();
    index.of_type(ROOM_VOID).iter().filter_map(|i| d.parts.get(*i as usize)).filter(|p| !known.contains(&p.id) && !crate::build::rooms::is_tied(p)).map(|p| p.id).collect()
}

/// The rooms and found voids whose walked space may lie within `reach` of a box.
pub fn walks_near(d: &Arc<Design>, c: &Companion, near: &Bounds, reach: f64) -> Result<Vec<(Who, Walk)>, SohError> {
    let q = grown(near, reach);
    let mut out = vec![];
    for (k, r) in c.rooms.iter().flat_map(|e| e.rooms.iter()) {
        if walked_bounds(Some(d), r).is_some_and(|b| meets(&b, &q)) {
            out.extend(Walk::of_record(r)?.map(|w| (Who::Room(k.clone()), w)));
        }
    }
    for id in found_voids(d, c) {
        if d.parts.held(id).and_then(|p| super::extent::part_bounds(p)).is_some_and(|b| meets(&b, &q)) {
            out.extend(Walk::of_void(d, id)?.map(|w| (Who::Void(id), w)));
        }
    }
    Ok(out)
}

/// The walked parts a room has now, whoever made them.
pub fn walked_now(d: &Design, r: &RoomRecord) -> Vec<PartId> {
    let of_space = match super::extent::walked_space(r) {
        Some(crate::companion::Space::Parts(ids)) => ids.clone(),
        _ => vec![],
    };
    let mut ids: Vec<PartId> = r.parts.iter().filter(|p| matches!(p.job, OwnedJob::Walked)).filter_map(|p| p.part).chain(of_space).filter(|id| d.parts.held(*id).is_some_and(|p| p.ty == ROOM_VOID)).collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// Keeps the least slab for a room just made or moved: the lower room's walked top is lowered, each along its own up, where Drydock
/// keeps it and the headroom stays. The height in its own frame that each room's top is held down to (shape.rs `shells_held`), this
/// room's first when it is among them. Rooms head to head give way by half each; one Drydock doesn't keep gives way by nothing, so
/// the other does it all.
pub fn lowered_tops(w: &Work, room: &Text) -> Result<Vec<(Text, f64)>, SohError> {
    let (e, r) = (w.rooms(), w.room(room)?);
    let Some(own) = Walk::of_record(&r)? else { return Ok(vec![]) };
    let mut tops: BTreeMap<String, (Text, f64)> = BTreeMap::new();
    // A room that is cut out of another is over and under it by design.
    let apart = |k: &Text, x: &RoomRecord| !x.inside.contains(room) && !r.inside.contains(k);
    // Everything near this room, and near the rooms it holds down: a neighbor may be held lower still by a third.
    let near = walks_near(w.design(), w.companion(), &own.bounds, LEAST_SLAB_FT)?;
    let mut hold = |k: &Text, x: &Arc<RoomRecord>, low: &Walk, up: &Walk, other_kept: bool| -> Result<(), SohError> {
        let heads = dot(&low.up, &up.up) < 0.0;
        let mut top = f64::INFINITY;
        each_line(low, up, LEAST_SLAB_FT, &mut |s| {
            if s.over && s.ft > -LEAST_SLAB_FT {
                let give = LEAST_SLAB_FT - s.ft;
                top = top.min(s.from_z - if heads && other_kept { give / 2.0 } else { give });
            }
        })?;
        if top.is_finite() {
            // The measuring frame has the room's up and the ship's origin.
            let z = top - dot(&col(&x.frame, 3), &col(&x.frame, 2));
            let least = if x.crawl { if x.crew { CREW_CRAWL_FT } else { PLAYER_CRAWL_FT } } else { HEADROOM_VOID_FT * crate::interior::players::largest(w.companion()) };
            if z - highest_floor(x) >= least - 1e-9 {
                let t = tops.entry(k.to_string()).or_insert((k.clone(), z));
                t.1 = t.1.min(z);
            }
        }
        Ok(())
    };
    for (who, walk) in &near {
        match who {
            Who::Room(k) => {
                let Some(x) = e.rooms.get(k).filter(|x| k != room && apart(k, x)) else { continue };
                hold(room, &r, &own, walk, true)?;
                hold(k, x, walk, &own, true)?;
                for (other, over) in walks_near(w.design(), w.companion(), &walk.bounds, LEAST_SLAB_FT)? {
                    match &other {
                        Who::Room(o) if o == k || o == room => {}
                        Who::Room(o) => {
                            if e.rooms.get(o).is_some_and(|y| !y.inside.contains(k) && !x.inside.contains(o)) {
                                hold(k, x, walk, &over, true)?;
                            }
                        }
                        Who::Void(_) => hold(k, x, walk, &over, false)?,
                    }
                }
            }
            Who::Void(_) => hold(room, &r, &own, walk, false)?,
        }
    }
    let mut out: Vec<(Text, f64)> = tops.into_values().collect();
    out.sort_by_key(|(k, _)| k != room);
    Ok(out)
}

/// The highest place of a room's walked floor, in its frame: what headroom is counted from.
fn highest_floor(r: &RoomRecord) -> f64 {
    let Some(s) = walked_space(r) else { return 0.0 };
    match s {
        Space::Run(run) => run.legs.iter().map(|l| l.to[2]).fold(run.start[2], f64::max),
        Space::Body(b) => super::body_room::highest_floor(r, b),
        s => pieces_of(s).iter().flat_map(|p| rough_outline(&p.outline).into_iter().map(move |at| slope_at(&p.floor, &at))).reduce(f64::max).unwrap_or(0.0),
    }
}
