// SPDX-License-Identifier: MIT
//! The hole of a door, a window or a hallway goes with the wall it is in, whatever tool moved that. Drydock closes a hole where its record says that it is (cuts.rs). A tool that moves the points of a
//! hull part (Edit Mode, Push/Pull, sliding, scaling) knows nothing of the record: with the wall 2 ft on, the hole was found nowhere, stayed open for good, and the room of that part stopped following.
//! So the record goes to where the tool says the rim's points went (model/hull_motion.rs), right after the edit and in the same step (model/edit.rs `run_on`). What follows a hull finds it there:
//! outer.rs closes it and cuts it anew before its door, keeps_to_part.rs fills the closed part.
//!
//! A door to the outside of a room that is the part's own inside stands in that wall, so it goes in or out with it. One of a drawn room stays in the room's wall, and has the hole cut anew before it.
//!
//! The part's faces are left alone here. Tools that work on whole walls (`with_walls_whole`) have the hole cut again already, and a part without holes isn't asked at all. Who moves the points of a hole
//! alone, and nothing of the wall round it, has shaped the hole: that stays theirs.

use super::cuts::{closed, closed_or_healed, holes_in};
use super::extent::walked_space;
use super::keep::{made_of, CutMade};
use super::links::{change_made, end_on, parts_from};
use super::openings::{on_rim, straight_corners, to_segment};
use super::passage::frame_of;
use super::theirs::is_theirs;
use super::work::{rooms_locked, Work};
use crate::build::hull::overlay_follow::motion_by_points;
use crate::build::path_frames::col;
use crate::build::rooms::list_mesh;
use crate::companion::rooms::link_frame;
use crate::companion::{LinkEnd, RoomLink, Space, Text};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::mesh::Mesh;
use crate::model::edit::{Cx, Done, Made, Op, State};
use crate::model::hull_motion::HullMotion;
use crate::model::mat4::{apply_point, invert_affine, multiply, translation};
use crate::vec3::{add, add_scaled, cross, distance, dot, length, newell, sub, unit_div_over, Vec2, Vec3};
use std::sync::Arc;

/// Two places nearer each other than this are one.
const SAME_FT: f64 = 1e-6;

/// Where the points of a part went: each from, to.
type Moves = (PartId, Vec<[Vec3; 2]>);

pub struct HolesFollow {
    /// The ship before the edit that this follows.
    before: State,
    moves: Vec<Moves>,
}

/// The hole of a link in a part, as its record has it.
fn cut_in(l: &RoomLink, part: PartId) -> Option<CutMade> {
    made_of(l).cuts.into_iter().find(|c| c.part == part)
}

impl HolesFollow {
    /// What is to follow an edit: None unless it moved points of a part that has such a hole.
    pub fn asked(before: &State, done: &Done) -> Option<HolesFollow> {
        let e = done.state.companion().rooms.as_ref()?;
        if e.links.is_empty() || rooms_locked(done.state.companion()).is_some() {
            return None;
        }
        let holed = |part: PartId| e.links.values().any(|l| cut_in(l, part).is_some());
        let by_points = |m: &HullMotion| match m {
            // A part moved whole takes its links along, or has them cut again (cuts.rs `moved_with_holes`).
            HullMotion::Rigid { .. } => None,
            m if !holed(m.part()) => None,
            m => match motion_by_points(m, before.design(), done.state.design()) {
                HullMotion::Moved { part, points } | HullMotion::Reseat { part, points: Some(points) } if !points.is_empty() => Some((part, points)),
                _ => None,
            },
        };
        let moves: Vec<Moves> = done.motions.iter().filter_map(by_points).collect();
        (!moves.is_empty()).then(|| HolesFollow { before: before.clone(), moves })
    }
}

impl Op for HolesFollow {
    fn label(&self) -> String {
        "Keep the holes in their wall".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let was = Work::reading(&self.before)?;
        let mut w = Work::begin(before)?;
        for (part, points) in &self.moves {
            let mesh = |s: &State| s.design().parts.held(*part).and_then(|p| list_mesh(p)).cloned();
            let (Some(old), Some(now)) = (mesh(&self.before), mesh(before)) else { continue };
            for h in holes_in(&was, *part)? {
                let there = |w: &Work| w.rooms().links.get(&h.link).and_then(|l| cut_in(l, *part));
                // One that the edit cut again itself is where it says.
                if there(&w).is_none_or(|c| Some(c) != there(&was)) || closed(&now, &h.cut)?.is_some() {
                    continue;
                }
                if let Some((cut, by)) = gone_along(&old, &now, &h.cut, points)? {
                    change_made(&mut w, &h.link, |m| m.cuts.iter_mut().filter(|c| c.part == *part).for_each(|c| *c = cut.clone()))?;
                    with_its_wall(&mut w, &h.link, *part, &by)?;
                }
            }
        }
        Ok(w.finish(before))
    }
}

/// Has a door, window or opening to the outside go in or out with its wall, by as much of `by` as goes along its axis, where that wall is the very hull part its room is the inside of.
fn with_its_wall(w: &mut Work, key: &Text, part: PartId, by: &Vec3) -> Result<(), SohError> {
    let (e, l) = (w.rooms(), w.link(key)?);
    let [LinkEnd::Room { room, .. }, LinkEnd::Outside { .. }] = &l.ends[..] else { return Ok(()) };
    let inside = e.rooms.get(room).is_some_and(|r| matches!(walked_space(r), Some(Space::Filled { of, .. }) if of.contains(&part)));
    let Some(at) = link_frame(&e, &l).filter(|_| inside && !is_theirs(&l)) else { return Ok(()) };
    let z = col(&at, 2);
    let far = dot(by, &z);
    if far.abs() < SAME_FT {
        return Ok(());
    }
    let to = multiply(&translation(&z.map(|x| x * far)), &at);
    let mut next = RoomLink { ends: vec![end_on(&e, room, &to)?, LinkEnd::Outside { at: to }], ..(*l).clone() };
    next.parts = parts_from(&e, &l, &next)?;
    w.set_link(key, next);
    Ok(())
}

/// How far round a rim a place on it is, in sides.
fn round(rim: &[Vec2], p: &Vec2) -> f64 {
    let n = rim.len();
    let mut best = (f64::INFINITY, 0.0);
    for i in 0..n {
        let (a, b) = (&rim[i], &rim[(i + 1) % n]);
        let (far, on) = to_segment(p, a, b);
        let whole = distance(&[a[0], a[1], 0.0], &[b[0], b[1], 0.0]).max(1e-9);
        let t = distance(&[a[0], a[1], 0.0], &[on[0], on[1], 0.0]) / whole;
        if far < best.0 - 1e-9 {
            best = (far, i as f64 + t);
        }
    }
    // The end of the last side is where the first begins.
    if best.1 > n as f64 - 1e-3 { 0.0 } else { best.1 }
}

/// A hole where the points of its rim went, with what closes it there, and how far it went. None where they stayed, and where somebody changed the hole itself.
fn gone_along(old: &Arc<Mesh>, now: &Arc<Mesh>, cut: &CutMade, points: &[[Vec3; 2]]) -> Result<Option<(CutMade, Vec3)>, SohError> {
    let inv = invert_affine(&cut.at)?;
    let rim: Vec<Vec2> = cut.rim.iter().map(|c| c.at).collect();
    let went = |p: &Vec3| points.iter().find(|x| distance(&x[0], p) < SAME_FT).map_or(*p, |x| x[1]);
    // The points on the rim: how far round it, and where they were and are.
    let mut on: Vec<(f64, Vec3, Vec3)> = vec![];
    for p in old.shape.pos.view().iter() {
        let q = apply_point(&inv, p);
        let flat = [q[0], q[1]];
        if q[2] < cut.range[0] - 1.0 || q[2] > cut.range[1] + 1.0 || !on_rim(&rim, &flat) || on.iter().any(|x| distance(&x.1, p) < SAME_FT) {
            continue;
        }
        on.push((round(&rim, &flat), *p, went(p)));
    }
    if on.iter().all(|x| distance(&x.1, &x.2) < SAME_FT) {
        return Ok(None);
    }
    let pos = old.shape.pos.view();
    let of_rim = |p: &Vec3| on.iter().any(|x| distance(&x.1, p) < SAME_FT);
    let beside = (0..old.faces()).filter(|f| pos.iter_of(old.corners(*f)).any(|p| of_rim(p)));
    if !beside.flat_map(|f| pos.iter_of(old.corners(f))).any(|p| !of_rim(p) && distance(p, &went(p)) >= SAME_FT) {
        return Ok(None);
    }
    let share = 1.0 / on.len() as f64;
    let mean = on.iter().fold([0.0; 3], |m, x| add_scaled(&m, &sub(&x.2, &x.1), share));
    let closes = |c: CutMade| Ok::<_, SohError>(closed_or_healed(now, &c)?.is_some().then_some((c, mean)));
    let by = sub(&on[0].2, &on[0].1);
    if on.iter().all(|x| distance(&add(&x.1, &by), &x.2) < SAME_FT) {
        // All of it by the same way: the very faces it went through close it, if they came along whole.
        let here = CutMade { at: multiply(&translation(&by), &cut.at), ..cut.clone() };
        return Ok(match closes(here.clone())? {
            Some(c) => Some(c),
            None => closes(CutMade { whole: vec![], ..here })?,
        });
    }
    // Turned, scaled or bent: its rim as it is now, seen along its axis, or along its own way where the wall turned away from that. A lined hole has a second rim behind the first.
    on.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut ring: Vec<&(f64, Vec3, Vec3)> = vec![];
    for x in &on {
        if ring.last().is_none_or(|y| x.0 - y.0 > 1e-3) {
            ring.push(x);
        }
    }
    if ring.len() < 3 {
        return Ok(None);
    }
    let [x0, y0, z0] = [0, 1, 2].map(|k| col(&cut.at, k));
    let [was, is] = [newell(&ring.iter().map(|x| x.1).collect::<Vec<_>>()), newell(&ring.iter().map(|x| x.2).collect::<Vec<_>>())];
    let Some(n) = unit_div_over(&is, length(&is), 1e-6) else { return Ok(None) };
    let n = if dot(&was, &z0) < 0.0 { n.map(|x| -x) } else { n };
    let z = if dot(&n, &z0) > 0.5 { z0 } else { n };
    let level = |v: &Vec3| { let a = add_scaled(v, &z, -dot(v, &z)); unit_div_over(&a, length(&a), 0.1) };
    let Some(y) = level(&y0).or_else(|| level(&x0)) else { return Ok(None) };
    let at = frame_of(&cross(&y, &z), &y, &z, &add(&col(&cut.at, 3), &mean));
    let to = invert_affine(&at)?;
    let ends = |l: &mut dyn Iterator<Item = f64>| l.fold([f64::INFINITY, f64::NEG_INFINITY], |m, z| [m[0].min(z), m[1].max(z)]);
    let (a, b) = (ends(&mut on.iter().map(|x| apply_point(&inv, &x.1)[2])), ends(&mut on.iter().map(|x| apply_point(&to, &x.2)[2])));
    let line: Vec<Vec2> = ring.iter().map(|x| apply_point(&to, &x.2)).map(|p| [p[0], p[1]]).collect();
    closes(CutMade { at, rim: straight_corners(&line), range: [cut.range[0] + b[0] - a[0], cut.range[1] + b[1] - a[1]], whole: vec![], ..cut.clone() })
}
