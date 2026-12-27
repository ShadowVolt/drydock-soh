// SPDX-License-Identifier: MIT
//! A hallway parted at its legs, where one of them is to be bent up or down: each part is a room of its own, where it was. As when a room is split (moves.rs), each keeps what the whole
//! had: paint and what somebody changed of its walls, its note, who may go in, its lights, its joints and what stands in it.

use super::along::Way;
use crate::build::path_frames::col;
use crate::companion::rooms::with_new_room;
use crate::companion::{Belongs, GravityArea, LightArea, LinkEnd, LinkOn, OwnedPart, RoomLink, RoomRecord, Run, Space, Text};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::interior::contents::{own_parts, reference_point, room_contents, Why};
use crate::interior::extent::{middle_of, part_bounds, refuse};
use crate::interior::looks::{hand_on, in_group, retie, without, worn};
use crate::interior::make::{free_group, free_name, remake, walked_back, Remake};
use crate::interior::moves::{down_by, listed, touch};
use crate::interior::platforms::{held_edges, with_held_edges};
use crate::interior::runs::shape_of_legs;
use crate::interior::theirs::{is_users, users_walked};
use crate::interior::work::Work;
use crate::model::mat4::{apply_point, multiply, translation, Mat4};
use crate::vec3::{add, scale, Vec3};
use std::collections::HashSet;
use std::sync::Arc;

/// Makes rooms of their own of these stretches of a hallway's path, each told in the room's frame; the room keeps the legs that are in none. Their keys, in that order.
pub(super) fn part_off(w: &mut Work, key: &Text, rest: &[&Run]) -> Result<Vec<Text>, SohError> {
    if !users_walked(w, key)?.is_empty() {
        // One part of the user's over all the legs can't be parted by them.
        walked_back(w, key)?;
    }
    let (r, start) = (w.room(key)?, w.state());
    let Space::Run(run) = &r.seen else { return refuse(format!("{} is not a hallway", r.name)) };
    let had = worn(w, std::slice::from_ref(key))?;
    // Which of the rooms a leg and a place in the ship are in: 0 is the room itself.
    let of_leg = |leg: &Text| rest.iter().position(|x| x.legs.iter().any(|l| l.id == *leg)).map_or(0, |i| i + 1);
    let way = Way::new(run, &r.frame)?;
    let at = |p: &Vec3| way.section(p).ok().flatten().map_or(0, |(leg, _)| of_leg(&leg));
    let of_part = |id: PartId| -> usize {
        let Some(p) = start.design().parts.held(id) else { return 0 };
        reference_point(start.design(), p).ok().flatten().or_else(|| part_bounds(p).map(|b| middle_of(&b))).map_or(0, |q| at(&q))
    };
    let own: HashSet<PartId> = own_parts(&r).into_iter().collect();
    // What the user or a group gave the room stays with its leg: said outright, since the rooms share the group now.
    let given: Vec<PartId> = room_contents(start.design(), start.companion(), key)?.into_iter().filter(|b| !own.contains(&b.part) && matches!(b.why, Why::Added | Why::Group)).map(|b| b.part).collect();
    let parts = without(&r.parts, &had);
    let e = w.rooms();

    let i = run.legs.iter().position(|l| of_leg(&l.id) == 0).ok_or_else(|| SohError::new("the hallway has no such leg any more. Nothing was changed."))?;
    let count = run.legs.iter().filter(|l| of_leg(&l.id) == 0).count();
    let stays = Run { shape: shape_of_legs(run, i, i + count)?, start: if i == 0 { run.start } else { run.legs[i - 1].to }, legs: run.legs.iter().filter(|l| of_leg(&l.id) == 0).cloned().collect(), ..run.clone() };
    let of = |n: usize, seen: Run, frame: Mat4, by: &Mat4| -> RoomRecord {
        // An area of some legs covers those of them that are here; the first covers what the others don't.
        let here = |legs: &Option<Vec<Text>>| -> Option<Option<Vec<Text>>> {
            let Some(l) = legs else { return Some(None) };
            let l: Vec<Text> = l.iter().filter(|k| of_leg(k) == n).cloned().collect();
            (!l.is_empty()).then_some(Some(l))
        };
        let light = r.light.iter().enumerate().filter_map(|(k, l)| match &l.fix {
            // A Dim-room fix goes with the leg it stands by, under the name it has.
            Some(f) => f.boxes.first().is_none_or(|b| at(&apply_point(&r.frame, &col(&b.at, 3))) == n).then(|| LightArea { fix: Some(f.moved(by)), ..l.clone() }),
            None if k == 0 => Some(l.clone()),
            None => Some(LightArea { pieces: here(&l.pieces)?, ..l.clone() }),
        });
        let gravity = r.gravity.iter().enumerate().filter_map(|(k, g)| {
            let pieces = if k == 0 { g.pieces.clone() } else { here(&g.pieces)? };
            Some(GravityArea { down: down_by(&g.down, by), pieces, ..g.clone() })
        });
        // The sides of a leg are named by it.
        let mine = |k: &&Text| of_leg(&k.to_string().split('.').next().unwrap_or_default().into()) == n;
        RoomRecord {
            frame,
            seen: Space::Run(seen),
            light: light.collect(),
            gravity: gravity.collect(),
            inside: r.inside.iter().filter(|k| e.rooms.get(k).map_or(0, |x| at(&col(&x.frame, 3))) == n).cloned().collect(),
            belongs: Belongs { add: given.iter().copied().filter(|id| of_part(*id) == n).collect(), remove: r.belongs.remove.clone() },
            open_edges: r.open_edges.iter().filter(mine).cloned().collect(),
            extra: with_held_edges(r.extra.clone(), &held_edges(&r).iter().filter(mine).cloned().collect::<Vec<_>>()),
            uses: r.uses.iter().filter(|u| of_part(u.part) == n).cloned().collect(),
            parts: parts.iter().filter(|p| if is_users(p) { p.part.map_or(0, of_part) == n } else { n == 0 }).cloned().collect::<Vec<OwnedPart>>(),
            ..(*r).clone()
        }
    };
    let id = translation(&[0.0; 3]);
    w.set_room(key, of(0, stays, r.frame, &id));
    let (mut keys, mut names, mut groups, mut shifts) = (vec![key.clone()], vec![], vec![None], vec![id]);
    for (n, x) in rest.iter().enumerate() {
        // A hallway's frame stands where it starts.
        let from = scale(&x.start, -1.0);
        let mut seen = (*x).clone();
        seen.start = [0.0; 3];
        seen.legs.iter_mut().for_each(|l| l.to = add(&l.to, &from));
        let by = translation(&from);
        let mut one = of(n + 1, seen, multiply(&r.frame, &translation(&x.start)), &by);
        one.name = free_name(w, &r.name);
        let group: Text = free_group(w, &one.name).into();
        for (k, l) in one.light.iter_mut().enumerate().filter(|(_, l)| l.fix.is_none()) {
            l.group = if k == 0 { group.clone() } else { format!("{group} {}", k + 1).into() };
        }
        let theirs: Vec<PartId> = one.parts.iter().filter_map(|p| p.part).collect();
        names.push(one.name.to_string());
        let (e, new) = with_new_room(&w.rooms(), one);
        w.set_rooms(e);
        // Two rooms of one name are one to the game.
        theirs.into_iter().try_for_each(|id| in_group(w, id, &group))?;
        w.room_as(key, &new);
        keys.push(new);
        groups.push(Some(group));
        shifts.push(by);
    }
    // A room it was cut out of is cut by all of them now.
    w.change_rooms(|e| {
        let round: Vec<(Text, Arc<RoomRecord>)> = e.rooms.iter().filter(|(_, o)| o.inside.contains(key)).map(|(k, o)| (k.clone(), o.clone())).collect();
        for (k, o) in round {
            let inside = o.inside.iter().chain(&keys[1..]).cloned().collect();
            e.rooms.insert(k, Arc::new(RoomRecord { inside, ..(*o).clone() }));
        }
    });
    for (k, l) in w.rooms().links.iter() {
        let end = |x: &LinkEnd| match x {
            LinkEnd::Room { room, at: place, on } if room == key => {
                let n = on.as_ref().and_then(|o: &LinkOn| o.leg.as_ref()).map_or_else(|| at(&apply_point(&r.frame, &col(place, 3))), of_leg);
                LinkEnd::Room { room: keys[n].clone(), at: multiply(&shifts[n], place), on: on.clone() }
            }
            x => x.clone(),
        };
        let ends: Vec<LinkEnd> = l.ends.iter().map(end).collect();
        if ends != l.ends {
            w.set_link(k, RoomLink { ends, ..(**l).clone() });
        }
    }
    let left = hand_on(w, &had, &keys, &at, &groups)?;
    let mut what = Remake { rooms: keys.clone(), ..Remake::default() };
    touch(w, &start, key, &mut what)?;
    remake(w, &what)?;
    retie(w, left, &keys)?;
    w.note(format!("Only one leg of {} is bent. The others are hallways of their own now: {}.", r.name, listed(&names)));
    Ok(keys.split_off(1))
}
