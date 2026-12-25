// SPDX-License-Identifier: MIT
//! The barrier laid in a slab between two stacked rooms that is too thin to stop the game's sight test. Kept by the upper room.

use super::extent::{meets, refuse};
use super::given::RoomRef;
use super::read::{found_key, found_part, found_rooms};
use super::slabs::{each_line, measure_frame, walked_now, Walk, LEAST_SLAB_FT, SHARED_FT};
use super::solids::{barrier, solid_barriers};
use super::work::Work;
use crate::build::room_owned::WantedPart;
use crate::build::shapes::faces_from_polygons;
use crate::companion::{OwnedJob, RoomRecord, Text};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::rasterise::{mesh_tris, tri_normal};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_point, invert_affine};
use crate::planned::Makers;
use crate::vec3::{area_twice, cross2, dot, Vec2, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("layBarrierFloor", |a, _| Ok(Arc::new(LayBarrierFloor { lower: a.typed(0, "layBarrierFloor: lower")?, upper: a.typed(1, "layBarrierFloor: upper")? })));
}

/// Lays a barrier in the slab between two stacked rooms, for one too thin to stop the game's sight test. Kept by the upper room.
#[derive(Clone)]
pub struct LayBarrierFloor {
    pub lower: RoomRef,
    pub upper: RoomRef,
}

/// What a slab's barrier is kept under, before the other room.
const SLAB: &str = "slab.";

/// The walked parts of a room as a barrier's key names it, each as it is now.
fn walks_of(w: &Work, room: &Text) -> Result<Vec<Walk>, SohError> {
    let ids: Vec<PartId> = match (w.rooms().rooms.get(room), found_part(room)) {
        (Some(r), _) => walked_now(w.design(), r),
        (None, Some(id)) => found_rooms(w.design(), w.companion()).into_iter().find(|f| f.parts.contains(&id)).map_or_else(|| vec![id], |f| f.parts),
        _ => vec![],
    };
    Ok(ids.into_iter().map(|id| Walk::of_void(w.design(), id)).collect::<Result<Vec<_>, _>>()?.into_iter().flatten().collect())
}

/// What is left of a polygon inside a triangle, both counterclockwise.
fn clipped(p: &[Vec2], t: &[Vec2; 3]) -> Vec<Vec2> {
    let mut l = p.to_vec();
    for i in 0..3 {
        let (a, b) = (t[i], t[(i + 1) % 3]);
        let side = |q: &Vec2| cross2(&[b[0] - a[0], b[1] - a[1]], &[q[0] - a[0], q[1] - a[1]]);
        let from = std::mem::take(&mut l);
        for k in 0..from.len() {
            let (p, q) = (from[k], from[(k + 1) % from.len()]);
            let (x, y) = (side(&p), side(&q));
            if x >= 0.0 {
                l.push(p);
            }
            if (x > 0.0 && y < 0.0) || (x < 0.0 && y > 0.0) {
                l.push([p[0] + (q[0] - p[0]) * x / (x - y), p[1] + (q[1] - p[1]) * x / (x - y)]);
            }
        }
    }
    l
}

/// The sheet halfway through the slab between two walked spaces wherever it is too thin, as polygons in the ship.
fn sheet(a: &Walk, b: &Walk) -> Result<Vec<Vec<Vec3>>, SohError> {
    let mut least: Option<(f64, bool)> = None;
    each_line(a, b, LEAST_SLAB_FT, &mut |s| {
        if s.ft > -SHARED_FT && least.is_none_or(|x| s.ft < x.0) {
            least = Some((s.ft, s.over));
        }
    })?;
    let Some((_, over)) = least.filter(|x| x.0 < LEAST_SLAB_FT - 1e-6) else { return Ok(vec![]) };
    // From the first to the second.
    let to_ship = measure_frame(&if over { a.up } else { a.up.map(|x| -x) });
    let to = invert_affine(&to_ship)?;
    // The faces on one side: each triangle in plan, counterclockwise, with its plane's height there.
    type Flat = ([Vec2; 3], [f64; 3]);
    let faces = |w: &Walk, top: bool| -> Vec<Flat> {
        let tris = w.shells.iter().flat_map(|m| mesh_tris(m).collect::<Vec<_>>()).map(|t| t.map(|p| apply_point(&to, &p)));
        tris.filter(|t| if top { tri_normal(t)[2] > 0.5 } else { tri_normal(t)[2] < -0.5 })
            .map(|t| {
                let n = tri_normal(&t);
                let mut plan = t.map(|p| [p[0], p[1]]);
                if area_twice(&plan) < 0.0 {
                    plan.swap(1, 2);
                }
                (plan, [dot(&n, &t[0]) / n[2], -n[0] / n[2], -n[1] / n[2]])
            })
            .collect()
    };
    let height = |f: &[f64; 3], p: &Vec2| f[0] + f[1] * p[0] + f[2] * p[1];
    let mut out = vec![];
    let floors = faces(b, false);
    for (t, zt) in faces(a, true) {
        for (f, zf) in &floors {
            let p = clipped(&t, f);
            let mut p: Vec<Vec2> = p.iter().enumerate().filter(|(i, q)| { let n = p[(i + 1) % p.len()]; (n[0] - q[0]).abs().max((n[1] - q[1]).abs()) > 0.01 }).map(|x| *x.1).collect();
            if p.len() < 3 || area_twice(&p).abs() < 0.01 {
                continue;
            }
            let gaps: Vec<f64> = p.iter().map(|q| height(zf, q) - height(&zt, q)).collect();
            if gaps.iter().all(|g| *g >= LEAST_SLAB_FT - 1e-6) || gaps.iter().any(|g| *g < -SHARED_FT) {
                continue;
            }
            p.dedup();
            out.push(p.iter().map(|q| apply_point(&to_ship, &[q[0], q[1], (height(zf, q) + height(&zt, q)) / 2.0])).collect());
        }
    }
    Ok(out)
}

/// The barrier between a room and another, in the room's frame; None where no slab between them is too thin.
fn slab_barrier(w: &Work, r: &RoomRecord, own: &[Walk], other: &Text) -> Result<Option<WantedPart>, SohError> {
    let to_room = invert_affine(&r.frame)?;
    let mut polys: Vec<Vec<Vec3>> = vec![];
    for a in walks_of(w, other)? {
        for b in own.iter().filter(|b| meets(&super::extent::grown(&a.bounds, LEAST_SLAB_FT), &b.bounds)) {
            polys.extend(sheet(&a, b)?.into_iter().map(|p| p.iter().map(|q| apply_point(&to_room, q)).collect()));
        }
    }
    if polys.is_empty() {
        return Ok(None);
    }
    Ok(Some(barrier(OwnedJob::Solid, format!("{SLAB}{other}"), faces_from_polygons(&polys, Some("the slab's barrier"))?)))
}

/// The barriers a room keeps in the slabs under or over it, laid again where the slab is now.
pub(super) fn slab_barriers(w: &Work, r: &RoomRecord) -> Result<Vec<WantedPart>, SohError> {
    let others: Vec<Text> = r.parts.iter().filter(|p| p.job == OwnedJob::Solid).filter_map(|p| p.key.as_str()?.strip_prefix(SLAB).map(Into::into)).collect();
    if others.is_empty() {
        return Ok(vec![]);
    }
    let own: Vec<Walk> = walked_now(w.design(), r).into_iter().map(|id| Walk::of_void(w.design(), id)).collect::<Result<Vec<_>, _>>()?.into_iter().flatten().collect();
    Ok(others.iter().map(|k| slab_barrier(w, r, &own, k)).collect::<Result<Vec<_>, _>>()?.into_iter().flatten().collect())
}

impl Op for LayBarrierFloor {
    fn label(&self) -> String {
        "Lay a barrier floor".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        // A room nobody keeps track of goes by its lowest part.
        let named = |w: &Work, r: &RoomRef| -> Result<(Text, bool), SohError> {
            match (w.key(r), r) {
                (Ok(k), _) => Ok((k, true)),
                (Err(why), RoomRef::Part(id)) => found_rooms(w.design(), w.companion()).into_iter().find(|f| f.parts.contains(id)).map(|f| (found_key(f.parts[0]), false)).ok_or(why),
                (Err(why), _) => Err(why),
            }
        };
        let (lower, upper) = (named(&w, &self.lower)?, named(&w, &self.upper)?);
        if lower.0 == upper.0 {
            return refuse("layBarrierFloor: name two rooms, one over the other");
        }
        let (keeper, other) = match (&lower, &upper) {
            (l, (u, true)) => (u.clone(), l.0.clone()),
            ((l, true), u) => (l.clone(), u.0.clone()),
            _ => return refuse("Drydock keeps track of neither room, so it has nowhere to keep the barrier. Keep track of the upper one first"),
        };
        let r = w.room(&keeper)?;
        let own = walks_of(&w, &keeper)?;
        let Some(made) = slab_barrier(&w, &r, &own, &other)? else { return refuse(format!("no slab between {} and the other room is under 1 ft (0.3 m)", r.name)) };
        let mut wanted = solid_barriers(&w, &keeper)?;
        wanted.retain(|x| x.key != made.key);
        let back = [made.key.clone()];
        wanted.push(made);
        w.rebuild_jobs(&keeper, &[OwnedJob::Solid], &wanted, &back)?;
        Ok(w.finish(before))
    }
}
