// SPDX-License-Identifier: MIT
//! Rooms made from a hull part go with it when it is reshaped, cut up, joined to another or deleted, or when a hull part that reaches into their space changed. Asked once a step, as
//! outer.rs `follow_hull` is, and not in previews; a part that is moved, turned or stretched takes its room along in follow.rs `after_transform`, and here a stretched one's space is
//! made again.
//!
//! A room is made again when its part has another shape, seen from the room and without the holes Drydock cut. When the part is gone, or was cut in two and the other half has the room's
//! place, the hull part this step made or changed that holds the place takes over. With none the room keeps the parts it had, as the user's; with one that can't be filled it keeps the
//! space it had until the part can be filled again. A note says either. Whatever becomes of the room, the step in Model stands.

use super::costs::hull_inset_ft;
use super::cuts::whole_for_rooms;
use super::extent::{is_filled, meets, part_bounds, walked_space};
use super::filled::{filled, refusal, NoSpace};
use super::follow::{beside, wall_notes};
use super::keep::made_of;
use super::links::{change_made, rooms_of};
use super::make::{down_is_straight, is_lining_painted, lining_is_custom, relined, remake, Remake};
use super::platforms::host_of;
use super::room_hull::open_walls_at_windows;
use super::twins::take;
use super::work::{rooms_locked, Work};
use crate::build::hull::kernel::signed_volume;
use crate::build::room_owned::{owned_states, OwnedState};
use crate::build::rooms::list_mesh;
use crate::companion::drop::solid_object;
use crate::companion::{OwnedJob, OwnedPart, RoomRecord, Space, Text, Walked};
use crate::format::errors::SohError;
use crate::format::part_types::HULL;
use crate::format::parts::PartId;
use crate::geometry::walls::{skin_of_faces, skin_winding};
use crate::mesh::Mesh;
use crate::model::body_common::describe_part;
use crate::model::change::merge_changes;
use crate::model::edit::{run, Cx, Done, Edit, Made, Op, State};
use crate::model::mat4::{apply_point, invert_affine, Mat4};
use crate::vec3::Vec3;
use std::collections::HashSet;
use std::sync::Arc;

/// The step with the rooms from hull parts brought up to date, as part of it. `before` is the state before the step.
pub fn follow_parts_filled(before: &State, mut done: Done) -> Result<Done, SohError> {
    let any = done.state.companion().rooms.as_ref().is_some_and(|e| e.rooms.values().any(|r| is_filled(r)));
    if !any || before.design().parts.same(&done.state.design().parts) || rooms_locked(done.state.companion()).is_some() {
        return Ok(done);
    }
    let mut all = to_do(before, &done.state)?;
    // Those without a part first, since the others are made round them.
    all.sort_by_key(|x| !x.of.is_empty());
    for x in all {
        let name = x.name.clone();
        match run(&Edit::internal(Arc::new(x)), &done.state, &mut Cx::default()) {
            // A room that keeps the space it had is no other state, and the reason has to be said all the same.
            Ok(x) if x.state.same(&done.state) => done.told = merge_changes(&done.told, &x.told),
            Ok(x) => take(&mut done, x),
            Err(why) => done.told.notes.push(format!("The walkable space of {name} couldn't be made again, so it stays as it was: {}", why.message.trim_end_matches(" Nothing was changed."))),
        }
    }
    Ok(done)
}

/// The hull parts a room's walked space is made from.
fn parts_of(r: &RoomRecord) -> Option<&[PartId]> {
    if let Some(Space::Filled { of, .. }) = walked_space(r) { Some(of) } else { None }
}

/// Whether two shapes are one, the first seen from one frame and the second from another.
fn seen_alike(a: Option<&Arc<Mesh>>, to_a: &Mat4, b: Option<&Arc<Mesh>>, to_b: &Mat4) -> bool {
    const SAME_FT: f64 = 1e-6;
    let (Some(a), Some(b)) = (a, b) else { return a.is_none() && b.is_none() };
    let near = |p: &Vec3, q: &Vec3| {
        let (p, q) = (apply_point(to_a, p), apply_point(to_b, q));
        (0..3).all(|k| (p[k] - q[k]).abs() < SAME_FT)
    };
    Arc::ptr_eq(a, b) && to_a == to_b || a.corners_len() == b.corners_len() && a.shape.pos.view().iter().zip(b.shape.pos.view().iter()).all(|(p, q)| near(p, q))
}

/// What stopped people at hull parts that are gone, made one with another or deleted, and still stands in the room: nobody would see what holds them there. Without what somebody changed.
fn left_standing(before: &State, after: &State, key: &Text, r: &RoomRecord) -> Result<Vec<PartId>, SohError> {
    let hull = |s: &State, id: PartId| s.design().parts.held(id).is_some_and(|p| p.ty == HULL);
    let gone = |p: &OwnedPart| solid_object(p).is_some_and(|id| hull(before, id) && !hull(after, id));
    let there: Vec<PartId> = r.parts.iter().filter(|p| !p.users && gone(p)).filter_map(|p| p.part).filter(|id| after.design().parts.held(*id).is_some()).collect();
    if there.is_empty() {
        return Ok(there);
    }
    let states = owned_states(before.design(), before.companion(), &key.to_string())?;
    Ok(there.into_iter().filter(|id| states.iter().any(|x| x.part == Some(*id) && x.state == OwnedState::Follows)).collect())
}

/// The rooms this step has something to do for, each with the hull parts it is made from now.
fn to_do(before: &State, after: &State) -> Result<Vec<KeepToPart>, SohError> {
    let (a, b) = (Work::reading(before)?, Work::reading(after)?);
    let (was, now) = (before.design(), after.design());
    let (old, e) = (a.rooms(), b.rooms());
    let held = |w: &Work, id: PartId| w.design().parts.held(id).filter(|p| p.ty == HULL).cloned();
    // The hull parts that are other parts than before, by whatever was done to them, and those that are gone.
    let mut touched: Vec<PartId> = now.parts.iter().filter(|p| p.ty == HULL && !was.parts.held(p.id).is_some_and(|q| Arc::ptr_eq(p, q))).map(|p| p.id).collect();
    touched.extend(was.parts.iter().filter(|p| p.ty == HULL && held(&b, p.id).is_none()).map(|p| p.id));
    if touched.is_empty() {
        return Ok(vec![]);
    }
    // No two rooms are made from one part.
    let mut taken: HashSet<PartId> = e.rooms.values().filter_map(|r| parts_of(r)).flatten().copied().collect();
    let mut out = vec![];
    for (key, r) in e.rooms.iter() {
        // One made in this step is right already, and so is one that an edit gave another part.
        let (Some(r0), Some(of)) = (old.rooms.get(key), parts_of(r)) else { continue };
        let Some(of0) = parts_of(r0).filter(|l| of.iter().all(|id| l.contains(id))) else { continue };
        let (to0, to1) = (invert_affine(&r0.frame)?, invert_affine(&r.frame)?);
        let alike = |id: PartId| seen_alike(held(&a, id).as_deref().and_then(list_mesh), &to0, held(&b, id).as_deref().and_then(list_mesh), &to1);
        let gone: Vec<PartId> = of0.iter().copied().filter(|id| !of.contains(id) || held(&b, *id).is_none()).collect();
        let stay: Vec<PartId> = of.iter().copied().filter(|id| !gone.contains(id)).collect();
        let mut reshaped = false;
        for id in stay.iter().filter(|id| touched.contains(id)) {
            // A hole of Drydock's in it is no other shape.
            reshaped = reshaped || !alike(*id) && !seen_alike(whole_for_rooms(&a, *id)?.as_ref(), &to0, whole_for_rooms(&b, *id)?.as_ref(), &to1);
        }
        let mut next = stay.clone();
        if reshaped || !gone.is_empty() {
            let at = match &r0.seen {
                Space::Hull { .. } => if let Space::Hull { at, .. } = &r.seen { Some(*at) } else { None },
                _ => filled(&a, r0)?.ok().map(|f| f.at),
            };
            let place = at.map(|p| apply_point(&r.frame, &p));
            let holds = |id: PartId| -> Result<Option<f64>, SohError> {
                let (Some(m), Some(p)) = (whole_for_rooms(&b, id)?, &place) else { return Ok(None) };
                Ok(skin_of_faces(&m).filter(|s| skin_winding(s, p, false).abs() > 0.5).map(|_| signed_volume(&m).abs()))
            };
            let mut lost = true;
            for id in stay.iter().filter(|_| gone.is_empty()) {
                lost = lost && holds(*id)?.is_none();
            }
            if lost {
                // A part that is still there gives way only to one this step made, such as the other half of a cut.
                let mut best: Option<(f64, PartId)> = None;
                for id in touched.iter().copied().filter(|id| !taken.contains(id) && held(&b, *id).is_some() && if gone.is_empty() { held(&a, *id).is_none() } else { !alike(*id) }) {
                    if let Some(size) = holds(id)?.filter(|x| best.is_none_or(|b| *x < b.0)) {
                        best = Some((size, id));
                    }
                }
                if let Some((_, id)) = best {
                    taken.insert(id);
                    if gone.is_empty() {
                        next.retain(|x| !touched.contains(x));
                    }
                    next.push(id);
                }
            }
        } else {
            // What sticks into the room, or a room beside it that it gives way to.
            let box_in = |w: &Work, id: PartId| held(w, id).and_then(|p| part_bounds(&p));
            let near = |w: &Work, id: PartId| box_in(w, id).is_some_and(|x| of.iter().filter_map(|own| box_in(w, *own)).any(|own| meets(&x, &own)));
            if !touched.iter().any(|id| !of.contains(id) && (near(&a, *id) || near(&b, *id)) && !alike(*id)) {
                continue;
            }
        }
        // A copy of the hull's faces that stayed as it was while the hull changed.
        let lining = match &r.seen {
            Space::Parts(ids) => !ids.is_empty() && (reshaped || next != of0) && ids.iter().all(|id| {
                let mesh = |w: &Work| w.design().parts.held(*id).and_then(|p| list_mesh(p)).cloned();
                seen_alike(mesh(&a).as_ref(), &to0, mesh(&b).as_ref(), &to1)
            }),
            _ => false,
        };
        let names = gone.iter().filter_map(|id| was.parts.held(*id)).map(|p| describe_part(p)).collect::<Vec<_>>();
        out.push(KeepToPart { room: key.clone(), name: r.name.to_string(), of: next, gone: super::shape::listed(&names), own: reshaped || !gone.is_empty(), lining, stray: left_standing(before, after, key, r0)? });
    }
    Ok(out)
}

/// Brings one room up to date with its hull part.
struct KeepToPart {
    room: Text,
    name: String,
    /// The hull parts it is made from, from now on. None where its own is gone and no other has its place.
    of: Vec<PartId>,
    /// The parts it was made from that are gone, in words.
    gone: String,
    /// Its own part is what changed, not one beside it.
    own: bool,
    /// It has inner walls, and they have the shape the part had before.
    lining: bool,
    /// What stopped people at hull parts that are gone.
    stray: Vec<PartId>,
}

impl Op for KeepToPart {
    fn label(&self) -> String {
        "Keep to the hull part".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let start = w.rooms();
        if !self.stray.is_empty() {
            let left = w.room(&self.room)?.parts.iter().filter(|p| !p.part.is_some_and(|id| self.stray.contains(&id))).cloned().collect();
            w.set_owned(&self.room, left);
            for id in &self.stray {
                w.delete(*id)?;
            }
        }
        let r = w.room(&self.room)?;
        let Some(Space::Filled { of, inset_ft }) = walked_space(&r) else { return Ok(w.finish(before)) };
        if self.of.is_empty() {
            keep_as_users(&mut w, &self.room, &r);
            w.note(format!("The hull part {} was made from is gone ({}). {} keeps the walkable space it had, as parts of your own.", r.name, self.gone, r.name));
            return Ok(w.finish(before));
        }
        if *of != self.of {
            let seen = if let Space::Hull { at, .. } = &r.seen { Space::Hull { ids: self.of.clone(), at: *at } } else { r.seen.clone() };
            let walked = Walked::Space(Box::new(Space::Filled { of: self.of.clone(), inset_ft: *inset_ft }));
            w.set_room(&self.room, RoomRecord { seen, walked, ..(*r).clone() });
            let names: Vec<String> = self.of.iter().filter(|id| !of.contains(id)).filter_map(|id| w.design().parts.held(*id)).map(|p| describe_part(p)).collect();
            w.note(format!("{} is the inside of {} now, and goes with it.", r.name, super::shape::listed(&names)));
        }
        let mut r = w.room(&self.room)?;
        let custom_walked = super::inside::has_custom_walked(&w, &self.room, &r)?;
        // Under a down that turns, a fit makes the space, which has its own refusals.
        if custom_walked {
            let custom_lining = lining_is_custom(w.design(), w.companion(), &self.room);
            if self.own {
                w.note(if self.lining && !custom_lining {
                    format!("{} keeps its custom walkable space while inner walls update.", r.name)
                } else {
                    format!("{} keeps its custom walkable space.", r.name)
                });
            }
        } else if down_is_straight(&r) {
            let mut space = filled(&w, &r)?;
            if let Err(NoSpace::Narrow { wide_ft }) = &space {
                // In a part made small people come nearer the hull, where that leaves them room.
                let nearer = with_inset(&r, hull_inset_ft(*wide_ft));
                let again = nearer.as_ref().map(|r| filled(&w, r)).transpose()?;
                if let (Some(nearer), Some(Ok(f))) = (nearer, again) {
                    w.set_room(&self.room, nearer);
                    (r, space) = (w.room(&self.room)?, Ok(f));
                }
            }
            match space {
                Ok(f) => {
                    if let Space::Hull { ids, at } = &r.seen {
                        if (0..3).any(|k| (at[k] - f.at[k]).abs() > 1e-6) {
                            w.set_room(&self.room, RoomRecord { seen: Space::Hull { ids: ids.clone(), at: f.at }, ..(*r).clone() });
                        }
                    }
                }
                // Said when it came to be so.
                Err(_) if !self.own => return Ok(w.finish(before)),
                Err(why) => {
                    let part = self.of.first().and_then(|id| w.design().parts.held(*id)).map_or_else(|| r.name.to_string(), |p| describe_part(p));
                    w.note(format!("{} keeps the walkable space it had, which may not fit the hull any more: {}.", r.name, refusal(&why, &part)));
                    if !self.lining {
                        return Ok(w.finish(before));
                    }
                    let links = line_again(&mut w, &self.room)?;
                    if !links.is_empty() {
                        remake(&mut w, &Remake { quiet: vec![self.room.clone()], links, ..Remake::default() })?;
                    }
                    return Ok(w.finish(before));
                }
            }
        }
        let links = if self.lining { line_again(&mut w, &self.room)? } else { vec![] };
        // All of them quiet: what a step in Model leaves in one another's way is for the check to name, and no reason to refuse the step.
        let mut rooms = vec![self.room.clone()];
        beside(&start, &w.rooms(), &w.design().clone(), &mut rooms);
        remake(&mut w, &Remake { quiet: rooms.clone(), rooms, links, ..Remake::default() })?;
        // What opens onto a platform is in the walls of its room.
        let here = |k: &Text| *k == self.room || host_of(&start, k).as_ref() == Some(&self.room);
        let own: Vec<Text> = start.links.iter().filter(|(_, l)| rooms_of(l).iter().any(here)).map(|x| x.0.clone()).collect();
        wall_notes(&mut w, &own, &start)?;
        Ok(w.finish(before))
    }
}

/// The room with people nearer its hull; None for one where they are as near already.
fn with_inset(r: &RoomRecord, ft: f64) -> Option<RoomRecord> {
    let Some(Space::Filled { of, inset_ft }) = walked_space(r) else { return None };
    (ft < *inset_ft).then(|| RoomRecord { walked: Walked::Space(Box::new(Space::Filled { of: of.clone(), inset_ft: ft })), ..r.clone() })
}

/// Has the inner walls of a room copied from its hull part as that is now. The joints to be made again, whose holes went with the walls that were there.
fn line_again(w: &mut Work, key: &Text) -> Result<Vec<Text>, SohError> {
    let r = w.room(key)?;
    let Space::Parts(walls) = &r.seen else { return Ok(vec![]) };
    if lining_is_custom(w.design(), w.companion(), key) {
        w.note(format!("The inner walls of {} were left as you changed them. Use Regenerate Inner Walls to copy them from the hull again.", r.name));
        return Ok(vec![]);
    }
    let through: Vec<Text> = w.rooms().links.iter().filter(|(_, l)| made_of(l).cuts.iter().any(|c| walls.contains(&c.part))).map(|(k, _)| k.clone()).collect();
    let painted = is_lining_painted(w.design(), &r);
    let mut links = relined(w, key)?;
    for k in through {
        change_made(w, &k, |m| m.cuts.retain(|c| !walls.contains(&c.part)))?;
        if !links.contains(&k) {
            links.push(k);
        }
    }
    links.extend(open_walls_at_windows(w, key)?);
    if painted {
        w.warn(
            format!("The inner walls of {} were copied from the hull again, and the paint on them is gone. Undo brings it back.", r.name),
            format!("The paint on the inner walls of {} is gone. Undo brings it back.", r.name),
        );
    } else {
        w.note(format!("The inner walls of {} were copied from the hull again, so anything changed on them by hand is gone. Undo brings it back.", r.name));
    }
    Ok(links)
}

/// Gives a room without a hull part its walked parts, and what stops people at the hulls that stick into it, as parts of the user's: a room of parts, as one is that was found in a ship.
fn keep_as_users(w: &mut Work, key: &Text, r: &RoomRecord) {
    let d = w.design().clone();
    let there = |p: &OwnedPart| p.part.filter(|id| d.parts.held(*id).is_some());
    let ids: Vec<PartId> = r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(there).collect();
    let at_hull = |p: &OwnedPart| solid_object(p).and_then(|id| d.parts.held(id)).is_some_and(|p| p.ty == HULL);
    let parts = r.parts.iter().filter_map(|p| {
        if p.job != OwnedJob::Walked && !at_hull(p) {
            return Some(p.clone());
        }
        let id = there(p)?;
        Some(OwnedPart { key: format!("yours {id}").into(), users: true, written: None, settings: Text::from(""), surfaces: None, ..p.clone() })
    });
    let parts = parts.collect();
    let seen = if matches!(r.seen, Space::Hull { .. }) { Space::Parts(ids.clone()) } else { r.seen.clone() };
    let walked = if ids.is_empty() { Walked::Nowhere } else { Walked::Space(Box::new(Space::Parts(ids))) };
    w.set_room(key, RoomRecord { seen, walked, parts, ..r.clone() });
}
