// SPDX-License-Identifier: MIT
//! Checks of where rooms stand to each other: walked spaces that share a place, floors that touch or nearly touch another room's walked
//! space, and joints that came apart. By the parts as they are, so any ship is checked, whoever made it; look-only rooms have no walked
//! part and raise nothing.

use super::checks_shape::interior_problem;
use super::slabs::LEAST_SLAB_FT;
use super::extent::{grown, part_bounds};
use super::follow::gap_says;
use super::read::found_rooms;
use super::slabs::{each_line, walked_now, Slab, Walk, SHARED_FT};
use super::shape::long;
use crate::build::rooms::{group_text, is_tied, list_mesh, num_setting};
use crate::checks::problem::{Problem, Weight};
use crate::companion::drop::link_part_ids;
use crate::companion::{Companion, LinkEnd, Text};
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::geometry::movement::height_above_floor;
use crate::geometry::state::flight_state;
use crate::format::part_types::{BARRIER, ROOM_VOID};
use crate::format::parts::PartId;
use crate::geometry::rays::sight_hits;
use crate::model::index::Box3;
use crate::vec3::{add_scaled, distance, dot};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Floors this near another room's walked space touch it: someone on the one is in the other.
const TOUCHES_FT: f64 = 0.01;

/// Where the fall is asked from, over the floor that touches.
const FEET_OVER_FT: f64 = 0.5;
/// Falling no further than this is a step down (a choice): the game puts feet on the next floor whatever the height.
const STEP_DOWN_FT: f64 = 3.0;
/// The most places the fall between two rooms is asked at.
const MOST_FALLS: usize = 200;
/// Under this a slab lets the game's sight through more often than not: it looks in steps of up to 1 ft (a choice).
const SEEN_THROUGH_FT: f64 = 0.5;

/// Which room a walked part is of, with what a sentence calls it.
struct Of {
    room: usize,
    name: String,
    key: Option<Text>,
}

/// How two walked parts are too near each other, from the worst to the least.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Near {
    Shared,
    Touching,
    Thin,
}

pub fn place_problems(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<Problem>, SohError> {
    let mut of: BTreeMap<PartId, Of> = BTreeMap::new();
    let mut count = 0;
    for (k, r) in c.rooms.iter().flat_map(|e| e.rooms.iter()) {
        for id in walked_now(d, r) {
            of.insert(id, Of { room: count, name: r.name.to_string(), key: Some(k.clone()) });
        }
        count += 1;
    }
    for f in found_rooms(d, c).into_iter().filter(|f| !f.look_only) {
        for id in &f.parts {
            of.entry(*id).or_insert(Of { room: count, name: f.name.to_string(), key: None });
        }
        count += 1;
    }
    // A doorway's own space lies in both its rooms on purpose.
    let of_links: HashSet<PartId> = c.rooms.iter().flat_map(|e| e.links.values()).flat_map(|l| link_part_ids(l)).collect();
    of.retain(|id, _| !of_links.contains(id) && d.parts.held(*id).is_some_and(|p| p.ty == ROOM_VOID && !is_tied(p)));
    let e = c.rooms.clone().unwrap_or_default();
    let cut_out = |a: &Of, b: &Of| -> bool {
        let holds = |x: &Of, y: &Of| x.key.as_ref().and_then(|k| e.rooms.get(k)).zip(y.key.as_ref()).is_some_and(|(r, k)| r.inside.contains(k));
        holds(a, b) || holds(b, a)
    };

    let index = d.parts.index();
    let tree = index.parts(&d.parts);
    let mut walks: HashMap<PartId, Option<Walk>> = HashMap::new();
    let mut near = vec![];
    // The worst place of each pair of rooms, for each kind.
    let mut found: BTreeMap<(Near, usize, usize), (Slab, PartId, PartId, bool)> = BTreeMap::new();
    // Every place where the floor of one lies on the other, as what stands below can hold people up at one and not beside it.
    let mut lying: BTreeMap<(usize, usize), Vec<(Slab, PartId, PartId)>> = BTreeMap::new();
    for (id, a) in &of {
        let Some(b) = d.parts.held(*id).and_then(|p| part_bounds(p)) else { continue };
        near.clear();
        tree.meeting(&Box3::around(&grown(&b, LEAST_SLAB_FT)), &mut near);
        let mut others: Vec<PartId> = near.iter().filter_map(|i| d.parts.get(*i as usize)).map(|p| p.id).filter(|x| x > id).collect();
        others.sort_unstable();
        others.dedup();
        let others = others;
        for other in others {
            let Some(b) = of.get(&other) else { continue };
            if a.room == b.room {
                continue;
            }
            for x in [id, &other] {
                if !walks.contains_key(x) {
                    walks.insert(*x, Walk::of_void(d, *x)?);
                }
            }
            let (Some(Some(p)), Some(Some(q))) = (walks.get(id), walks.get(&other)) else { continue };
            let turned = dot(&p.up, &q.up);
            let mut worst: BTreeMap<Near, Slab> = BTreeMap::new();
            let mut barriers = None;
            let mut touching = vec![];
            for (x, y, first) in [(p, q, true), (q, p, false)].into_iter().take(if turned.abs() > 1.0 - 1e-9 { 1 } else { 2 }) {
                each_line(x, y, LEAST_SLAB_FT, &mut |s| {
                    let kind = if s.ft < -SHARED_FT {
                        Near::Shared
                    } else if s.ft <= TOUCHES_FT && turned.abs() > 0.7 {
                        Near::Touching
                    } else if s.ft < LEAST_SLAB_FT - 1e-6 {
                        Near::Thin
                    } else {
                        return;
                    };
                    let s = if first { s } else { Slab { over: !s.over, ..s } };
                    if kind == Near::Touching && turned > 0.0 {
                        touching.push((s, *id, other));
                    }
                    if worst.get(&kind).is_some_and(|w| w.ft <= s.ft) {
                        return;
                    }
                    if kind == Near::Thin {
                        // A barrier in the slab stops the sight the slab doesn't.
                        let all = barriers.get_or_insert_with(|| index.of_type(BARRIER).iter().filter_map(|i| list_mesh(d.parts.get(*i as usize)?).cloned()).collect::<Vec<_>>());
                        let reach = s.ft / 2.0 + 0.05;
                        let (lo, hi) = (add_scaled(&s.at, &x.up, -reach), add_scaled(&s.at, &x.up, reach));
                        if all.iter().any(|m| sight_hits(m, &lo, &hi)) {
                            return;
                        }
                    }
                    worst.insert(kind, s);
                })?;
            }
            // A place both are in says all there is to say.
            let Some((kind, s)) = worst.into_iter().next() else { continue };
            if kind != Near::Shared && cut_out(a, b) || kind == Near::Shared && !differ(d, *id, other)? {
                continue;
            }
            let (ka, kb) = (a.room.min(b.room), a.room.max(b.room));
            let now = (s, *id, other, turned < 0.0);
            if kind == Near::Touching {
                lying.entry((ka, kb)).or_default().append(&mut touching);
            }
            match found.get(&(kind, ka, kb)) {
                Some(w) if w.0.ft <= s.ft => {}
                _ => drop(found.insert((kind, ka, kb), now)),
            }
        }
    }

    let mut out = vec![];
    let name = |id: PartId| of.get(&id).map_or_else(String::new, |o| o.name.clone());
    for ((kind, ka, kb), (mut s, mut a, mut b, opposite)) in found {
        // How far someone who stands on the upper floor falls, by the game's own search for a floor, barriers and all: the furthest of all places.
        let mut fall = f64::INFINITY;
        if kind == Near::Touching && !opposite {
            fall = f64::NEG_INFINITY;
            for (at, p, q) in spread(lying.get(&(ka, kb)).map_or(&[], |l| l)) {
                let up = crate::checks::geometry_checks::room_void_gravity_up(d, if at.over { *q } else { *p })?;
                let from = add_scaled(&at.at, &up, FEET_OVER_FT);
                let ft = guarded(|| height_above_floor(d, &from, flight_state(), Some(&up)), f64::INFINITY)? - FEET_OVER_FT;
                // Of places as deep the first.
                if ft > fall + 0.01 {
                    (fall, s, a, b) = (ft, *at, *p, *q);
                }
                if fall == f64::INFINITY {
                    break;
                }
            }
        }
        // The first of the two is the lower one, by its own up.
        let (low, high) = if s.over { (a, b) } else { (b, a) };
        let (l, h) = (name(low), name(high));
        let weight = match kind {
            Near::Touching if fall <= STEP_DOWN_FT => Weight::Detail,
            Near::Shared => Weight::Shows,
            Near::Thin if s.ft >= SEEN_THROUGH_FT => Weight::Detail,
            _ => Weight::Breaks,
        };
        let found = match kind {
            Near::Shared => interior_problem(
                "rooms-overlap",
                format!("The walkable spaces of {l} and {h} share a place."),
                format!("It is {} deep there. The game takes someone in it to be in one of the two, by the order the parts are in, so the light, the gravity or who may enter can be the wrong room's.", long(-s.ft)),
                "Move one of them, or put the inner room inside the outer one, which is then cut round it.",
                vec![a, b],
                vec![s.at],
            ),
            Near::Touching => interior_problem(
                "floor-on-room-below",
                if opposite { format!("The walkable spaces of {l} and {h} touch, and their downs are opposite.") } else { format!("The floor of {h} lies on the walkable space of {l}.") },
                if opposite { "Someone jumping here can pass into the room above and fall the other way.".to_owned() } else { "With nothing between them, someone on the upper floor falls into the room below.".to_owned() },
                "Leave a slab of 1 ft (0.3 m) or more between the two walkable spaces.",
                vec![low, high],
                vec![s.at],
            ),
            Near::Thin => interior_problem(
                "floor-thin",
                format!("Only {} lies between {l} and {h}.", long(s.ft)),
                "The game looks for path joints in steps of up to 1 ft (0.3 m), so it can see through a slab thinner than that. Crew may choose a joint in the other room, which they can't get to from here.".to_owned(),
                "Make the slab 1 ft (0.3 m) or thicker, or lay a barrier floor in it.",
                vec![low, high],
                vec![s.at],
            ),
        };
        out.push(Problem { far: Some(if fall.is_finite() { fall.max(0.0) } else { s.ft.abs() }).filter(|x| *x > 0.0), ..found.weighing(weight) });
    }

    for l in e.links.values().filter(|l| !l.planned) {
        let Some(g) = &l.gap else { continue };
        let ends: Vec<String> = l
            .ends
            .iter()
            .map(|x| match x {
                LinkEnd::Room { room, .. } => e.rooms.get(room).map_or_else(|| "a room that is gone".to_owned(), |r| r.name.to_string()),
                LinkEnd::Outside { .. } => "the outside".to_owned(),
            })
            .collect();
        out.push(interior_problem(
            "rooms-gap",
            format!("The connection between {} is apart.", ends.join(" and ")),
            format!("It couldn't follow when a room moved: {}.", gap_says(&e, l, g.why)),
            "Move the room back, draw the hallway another way, or remove the connection.",
            link_part_ids(l).filter(|id| d.parts.held(*id).is_some()).collect(),
            vec![g.at],
        ));
    }
    Ok(out)
}

/// All of them, or MOST_FALLS spread over them. The lines run in rows, so a step that fits a row would give one column alone: these go by the golden ratio.
fn spread<T>(l: &[T]) -> impl Iterator<Item = &T> {
    let n = l.len();
    (0..n.min(MOST_FALLS)).map(move |i| &l[if n <= MOST_FALLS { i } else { (((i as f64 * 0.618_033_988_749_894_9) % 1.0) * n as f64) as usize }])
}

/// Whether it matters which of two walked parts the game takes someone to be in.
fn differ(d: &Arc<Design>, a: PartId, b: PartId) -> Result<bool, SohError> {
    let (Some(p), Some(q)) = (d.parts.held(a), d.parts.held(b)) else { return Ok(false) };
    let up = |id| crate::checks::geometry_checks::room_void_gravity_up(d, id);
    Ok(group_text(p) != group_text(q) || ["gravity", "access"].iter().any(|k| num_setting(p, k) != num_setting(q, k)) || distance(&up(a)?, &up(b)?) > 1e-6)
}
