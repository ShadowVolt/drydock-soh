// SPDX-License-Identifier: MIT
//! Lane 1's checks: a room's walked parts, its edges, and what was changed by hand and no longer fits.

use super::checks::{or_say, INTERIOR_CHECKS};
use super::runs::{run_faults, FaultKind};
use super::shape::{ceiling_at, coinciding, floor_at, outline_holds, pieces_of, shells_of, straight_outline, walked_from, walked_record, MIDDLE_FT, ROUND_WALL_FT};
use super::extent::{joined, meets, part_bounds, walked_space};
use super::filled::{filled, refusal};
use super::gravity::places_together;
use super::kept::MeshKept;
use super::light::divided;
use super::paths::walked_ids;
use super::inside::whole_space;
use super::platforms::{platform_of, slab};
use super::room_hull::{at_hull, RoomHull};
use super::work::Work;
use super::theirs::outgrown_walked;
use super::surfaces::{hull_round, plain_surfaces};
use super::void_rules::stacked;
use super::winding::Winding;
use crate::build::room_owned::{owned_states, OwnedState};
use crate::build::rooms::f2;
use crate::checks::problem::{Problem, ProblemSource, Severity};
use crate::companion::{Companion, OwnedJob, Piece, RoomRecord, RoomSurfaces, Space, Text, Written};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, ROOM, ROOM_VOID};
use crate::format::parts::{Part, PartId};
use crate::geometry::rasterise::mesh_tris;
use crate::geometry::state::flight_state;
use crate::geometry::voids::{is_inside_stored_faces, is_inside_void, void_containing, VoidKind};
use crate::js::jsmath::hypot2;
use crate::model::body_common::describe_part;
use crate::model::edit::State;
use crate::model::mat4::apply_point;
use crate::vec3::{add, add_scaled, area_twice, box_of, mid, same_point, sub, unit_recip_or_zero, Bounds, Vec2, Vec3};
use std::sync::Arc;

/// A problem of the interior's list, with what is the same for all of them filled in.
pub fn interior_problem(id: &'static str, title: String, detail: String, fix: &str, parts: Vec<PartId>, points: Vec<Vec3>) -> Problem {
    let row = INTERIOR_CHECKS.iter().find(|c| c.id == id);
    Problem {
        id: id.to_owned(),
        severity: row.map_or(Severity::Warning, |c| c.severity),
        blocks_finalize: false,
        source: ProblemSource::Designer,
        shown_by_game: false,
        title,
        detail,
        fix: fix.to_owned(),
        parts,
        points: (!points.is_empty()).then_some(points),
        repair: row.and_then(|c| c.fix).map(str::to_owned),
        weight: None,
        far: None,
    }
}

pub fn shape_problems(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<Problem>, SohError> {
    let mut by_kind: [Vec<Problem>; 8] = Default::default();
    let w = Work::reading(&State::new(d.clone(), c.clone()))?;
    for (key, r) in c.rooms.iter().flat_map(|e| e.rooms.iter()) {
        let mut unchecked = vec![];
        or_say(Some(r), &mut unchecked, |_| shape_of_room(&w, key, r, &mut by_kind))?;
        by_kind[7].append(&mut unchecked);
    }
    Ok(by_kind.into_iter().flatten().collect())
}

fn shape_of_room(w: &Work, key: &Text, r: &Arc<RoomRecord>, by_kind: &mut [Vec<Problem>; 8]) -> Result<(), SohError> {
    let (d, c) = (w.design(), w.companion());
    let name = &r.name;
    for id in r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| p.part) {
        for m in d.parts.held(id).iter().flat_map(|p| p.meshes()) {
            let twice = coinciding(m);
            if let Some(f) = twice.first() {
                by_kind[0].push(interior_problem(
                    "walked-faces-coincide",
                    format!("Two faces of the walkable space of {name} lie on each other."),
                    "The game counts faces in one place once when it asks whether someone is inside, so people there can be taken to be outside the room.".to_owned(),
                    "Have the walkable space fitted to the room again, or pull the faces apart.",
                    vec![id],
                    vec![*m.shape.pos.view().at(m.corners(*f).start)],
                ));
            }
            if stacked(m) {
                by_kind[1].push(interior_problem(
                    "walked-stacked",
                    format!("The walkable space of {name} is several closed shapes in one part."),
                    "Where such shapes touch or overlap, the game's inside test goes wrong for the one above.".to_owned(),
                    "Have the walkable space fitted to the room again, or give each shape a part of its own.",
                    vec![id],
                    vec![],
                ));
            }
        }
    }
    let mut grown = outgrown(d, c, &key.to_string(), r)?;
    for p in outgrown_walked(d, r)? {
        let at = p.part.and_then(|id| part_bounds(d.parts.held(id)?));
        grown.extend(p.part.zip(at).map(|(id, b)| (p.key.to_string(), id, mid(&b.min, &b.max))));
    }
    if !grown.is_empty() {
        let keys: Vec<String> = grown.iter().map(|g| g.0.clone()).collect();
        let mut parts: Vec<PartId> = grown.iter().map(|g| g.1).collect();
        parts.dedup();
        by_kind[2].push(interior_problem(
            "room-outgrown",
            format!("{} of {name} no longer {} the room.", super::shape::listed(&keys), if keys.len() == 1 { "fits" } else { "fit" }),
            "It is a part of your own, or was changed by hand, so it stayed as it was when the room took another shape.".to_owned(),
            "Use Reset Manual Edit, make the room fit it (a walkable space), or change it by hand.",
            parts,
            grown.iter().map(|g| g.2).collect(),
        ));
    }
    by_kind[3].extend(corridor_folds(r)?);
    by_kind[4].extend(walked_short(d, c, key, r)?);
    by_kind[5].extend(trim_short(w, r)?);
    by_kind[6].extend(filled_kept(w, r));
    Ok(())
}

/// A corridor from before such a path was refused, or from another program: its walls lie across its own floor, or run out far past it.
fn corridor_folds(r: &RoomRecord) -> Result<Option<Problem>, SohError> {
    let run = match (&r.seen, walked_from(r).map(|w| w.0)) {
        (Space::Run(run), _) | (_, Some(Space::Run(run))) => run,
        _ => return Ok(None),
    };
    let faults = run_faults(run)?;
    let Some(first) = faults.first() else { return Ok(None) };
    let name = &r.name;
    let title = if first.kind == FaultKind::Cross { format!("{name} runs through itself.") } else { format!("{name} folds over itself.") };
    let said: Vec<String> = faults.iter().map(|f| format!("{}.", f.words)).collect();
    Ok(Some(interior_problem(
        "corridor-folds",
        title,
        format!("{} Until then its walls stand in the way there, and people can fall out of it.", said.join(" ")),
        "Select the hallway and move its corners, make it narrower, or draw it again.",
        r.parts.iter().filter(|p| matches!(p.job, OwnedJob::Walked | OwnedJob::Surfaces)).filter_map(|p| p.part).collect(),
        faults.iter().map(|f| apply_point(&r.frame, &f.at)).collect(),
    )))
}

/// Places in a room's pieces, in its frame: spread over each piece and in the middle of each of its sides, a little inside, at three heights.
fn places_in(pieces: &[Piece]) -> Vec<Vec3> {
    const ACROSS: f64 = 5.0;
    let mut out = vec![];
    for p in pieces {
        let l = straight_outline(&p.outline, ROUND_WALL_FT).0;
        let Some(b) = box_of(&l.iter().map(|q| [q[0], q[1], 0.0]).collect::<Vec<_>>()) else { continue };
        let count = [0, 1].map(|k| ((b.max[k] - b.min[k]) / 2.0).ceil().clamp(1.0, ACROSS));
        // Off the middle of each step, so as not to stand on a corner's line.
        let step = |k: usize, i: usize| b.min[k] + (i as f64 + [0.47, 0.53][k]) * (b.max[k] - b.min[k]) / count[k];
        let mut plan: Vec<Vec2> = (0..count[0] as usize).flat_map(|i| (0..count[1] as usize).map(move |j| (i, j))).map(|(i, j)| [step(0, i), step(1, j)]).collect();
        let turn = area_twice(&l).signum();
        for (i, a) in l.iter().enumerate() {
            let e = &l[(i + 1) % l.len()];
            let (x, y) = (e[0] - a[0], e[1] - a[1]);
            let long = hypot2(x, y).max(1e-9);
            plan.push([(a[0] + e[0]) / 2.0 - y / long * 0.02 * turn, (a[1] + e[1]) / 2.0 + x / long * 0.02 * turn]);
        }
        for at in plan.iter().filter(|q| outline_holds(&p.outline, q)) {
            let (lo, hi) = (floor_at(&p.floor, at), ceiling_at(p, at));
            let h = hi - lo;
            out.extend([lo + MIDDLE_FT.min(h / 2.0), (lo + hi) / 2.0, hi - 2.0f64.min(h / 3.0)].map(|z| [at[0], at[1], z]));
        }
    }
    out
}

/// The area of light and the one of gravity a walked part is of, by its key: "n2.a3.p1" (gravity.rs `cut_all`).
fn area_of_key(key: &str) -> [usize; 2] {
    let mut rest = key;
    ['n', 'a'].map(|letter| {
        let Some((n, after)) = rest.strip_prefix(letter).and_then(|x| x.split_once('.')).and_then(|(n, after)| Some((n.parse::<usize>().ok()?, after))) else { return 0 };
        rest = after;
        n.saturating_sub(1)
    })
}

/// A room with areas of light or gravity whose walked parts aren't what its record says: a place in none of them, or one in two areas well off
/// their border. A closed part can have that fault, so places are asked, not shells. An older Drydock divided a room with a platform in it so.
fn walked_short(d: &Arc<Design>, c: &Arc<Companion>, key: &Text, r: &Arc<RoomRecord>) -> Result<Option<Problem>, SohError> {
    if r.light.len() <= 1 && r.gravity.len() <= 1 {
        return Ok(None);
    }
    let mine: Vec<([usize; 2], &Arc<Part>)> = r.parts.iter().filter(|p| p.job == OwnedJob::Walked && !p.users).filter_map(|p| Some((area_of_key(&p.key.to_string()), d.parts.held(p.part?)?))).collect();
    // One of the user's, or changed by hand, is as they want it.
    if mine.is_empty() || owned_states(d, c, &key.to_string())?.iter().any(|s| s.job == OwnedJob::Walked && s.state != OwnedState::Follows) {
        return Ok(None);
    }
    let together = places_together(d, c, key)?;
    let Some(areas) = divided(r, &together) else { return Ok(None) };
    let walked = walked_record(c, key, r)?;
    let shells = shells_of(&walked)?.shells;
    let kept: Vec<Piece> = walked_space(&walked).map_or(&[][..], pieces_of).iter().filter(|p| walked_space(r).is_some_and(|s| pieces_of(s).iter().any(|q| q.id == p.id))).cloned().collect();
    // Well inside the room and one area: so are the places round it.
    const ROUND: [Vec3; 7] = [[0.0; 3], [0.3, 0.0, 0.0], [-0.3, 0.0, 0.0], [0.0, 0.3, 0.0], [0.0, -0.3, 0.0], [0.0, 0.0, 0.3], [0.0, 0.0, -0.3]];
    let trimmed = at_hull(r) == RoomHull::Trim;
    let (mut none, mut twice) = (vec![], vec![]);
    for p in places_in(&kept) {
        let Some(of) = areas.at(&p) else { continue };
        let at = apply_point(&r.frame, &p);
        let mut holding = vec![];
        for (area, part) in &mine {
            if is_inside_void(d, part, &at, flight_state())? {
                holding.push(*area);
            }
        }
        let wrong = holding.iter().any(|a| *a != of);
        if !wrong && !holding.is_empty() || !ROUND.iter().map(|x| add(&p, x)).all(|q| areas.at(&q) == Some(of) && shells.iter().any(|s| is_inside_stored_faces(&s.faces, &q))) {
            continue;
        }
        if wrong {
            twice.push(at);
        } else if !trimmed {
            // Not where another room was cut out, nor in the gap round it.
            let mut empty = true;
            for x in &ROUND {
                empty = empty && void_containing(d, &apply_point(&r.frame, &add(&p, x)), flight_state(), Some(&[VoidKind::Room]), None)?.is_none();
            }
            if empty {
                none.push(at);
            }
        }
    }
    let name = &r.name;
    let (title, detail, points) = match (none.first(), twice.first()) {
        (Some(p), _) => (format!("The walkable space of {name} leaves out part of the room."), format!("At {} ft nobody can be, though the room goes on there: people are stopped at it, or fall.", spot(p)), none),
        (None, Some(p)) => (format!("Two walkable spaces of {name} share a place."), format!("It is at {} ft. The game takes someone there to be in either of the two, so they can fall or float where the other holds them.", spot(p)), twice),
        (None, None) => return Ok(None),
    };
    let fix = "Have the walkable space fitted to the room again.";
    Ok(Some(interior_problem("walked-short", title, detail, fix, mine.iter().map(|x| x.1.id).collect(), points.into_iter().take(MOST_POINTS).collect())))
}

/// The most places a problem shows.
const MOST_POINTS: usize = 8;

fn spot(p: &Vec3) -> String {
    format!("({}, {}, {})", f2(p[0]), f2(p[1]), f2(p[2]))
}

/// What is inside a hull part, holes in it or not.
static HULLS: MeshKept<Arc<Winding>> = MeshKept::new(256);

/// A room trimmed to the hull whose people aren't: only its surfaces were trimmed once.
fn trim_short(w: &Work, r: &RoomRecord) -> Result<Option<Problem>, SohError> {
    let mine: Vec<&Arc<Part>> = r.parts.iter().filter(|p| p.job == OwnedJob::Walked && !p.users).filter_map(|p| w.design().parts.held(p.part?)).collect();
    if at_hull(r) != RoomHull::Trim || mine.is_empty() || hull_round(w, r)?.is_none() {
        return Ok(None);
    }
    let Some(round) = joined(mine.iter().filter_map(|p| part_bounds(p))) else { return Ok(None) };
    let mut hulls = vec![];
    for m in w.design().parts.iter().filter(|p| p.ty == HULL && part_bounds(p).is_some_and(|b| meets(&b, &round))).flat_map(|p| p.meshes()) {
        hulls.push(HULLS.get_or(m, 0, || Ok(Arc::new(Winding::new(mesh_tris(m).collect()))))?);
    }
    let mut out: Vec<Vec3> = vec![];
    for m in mine.iter().flat_map(|p| p.meshes()) {
        let Some(b) = box_of(m.shape.pos.view().iter()) else { continue };
        let middle = mid(&b.min, &b.max);
        for p in m.shape.pos.view().iter() {
            // A hair in, as one on the hull itself is inside it.
            let q = add_scaled(p, &unit_recip_or_zero(&sub(&middle, p)), 0.05);
            if !out.iter().any(|o| same_point(o, p)) && !hulls.iter().any(|h| h.at(&q).abs() > 0.5) {
                out.push(*p);
            }
        }
    }
    let Some(first) = out.first() else { return Ok(None) };
    Ok(Some(interior_problem(
        "trim-short",
        format!("The walkable space of {} goes on outside the hull.", r.name),
        format!("The room is trimmed to the hull, but its walkable space isn't: people walk on through the hull, as far as {} ft.", spot(first)),
        "Have the walkable space fitted to the room again. It is then trimmed too.",
        mine.iter().map(|p| p.id).collect(),
        out.into_iter().take(MOST_POINTS).collect(),
    )))
}

/// A room from a hull part that is gone or can't be filled any more, so that it has the space it had (keeps_to_part.rs).
fn filled_kept(w: &Work, r: &RoomRecord) -> Option<Problem> {
    let Some(Space::Filled { of, .. }) = walked_space(r) else { return None };
    let part = of.iter().find_map(|id| w.design().parts.held(*id));
    let (why, fix) = match part {
        None => ("The hull part it was made from is gone".to_owned(), "Make the room from another hull part, or draw it."),
        Some(p) => {
            let why = match filled(w, r) {
                Ok(Ok(_)) => return None,
                Ok(Err(why)) => refusal(&why, &describe_part(p)),
                Err(e) => e.message.trim_end_matches(" Nothing was changed.").trim_end_matches('.').to_owned(),
            };
            (why, "Mend the hull part, and the room is fitted to it again. Or draw the room.")
        }
    };
    Some(interior_problem(
        "filled-kept",
        format!("{} no longer follows its hull part.", r.name),
        format!("{why}. The room keeps the space it had, so people may stop short of the hull or walk through it."),
        fix,
        r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| p.part).chain(part.map(|p| p.id)).collect(),
        vec![apply_point(&r.frame, &[0.0; 3])],
    ))
}

/// The parts and surfaces changed by hand whose place in the room is another now than when Drydock last wrote them.
fn outgrown(d: &Arc<Design>, c: &Arc<Companion>, key: &str, r: &Arc<RoomRecord>) -> Result<Vec<(String, PartId, Vec3)>, SohError> {
    let edited: Vec<_> = owned_states(d, c, key)?.into_iter().filter(|s| s.state == OwnedState::Edited).collect();
    let mut out = vec![];
    if edited.is_empty() {
        return Ok(out);
    }
    let was = |w: &Written| {
        let all: Vec<Vec3> = w.iter().flatten().flat_map(|l| l.as_chunks::<3>().0).map(|q| q.map(|x| x / 1000.0)).collect();
        box_of(&all)
    };
    // Cut to the hull, a surface is smaller than the room draws it.
    let w = Work::begin(&State::new(d.clone(), c.clone()))?;
    let cut = at_hull(r) == RoomHull::Trim && hull_round(&w, r)?.is_some();
    let differs = |a: &Bounds, b: &Bounds, top: bool| {
        (0..3).any(|k| if cut { a.min[k] < b.min[k] - 0.02 || a.max[k] > b.max[k] + 0.02 } else { (a.min[k] - b.min[k]).abs() > 0.02 || ((k < 2 || top) && (a.max[k] - b.max[k]).abs() > 0.02) })
    };
    // One changed by hand stays when its kind is turned off, and may fit the room as well as ever: so as the room is with all of them on.
    let all = RoomSurfaces { floor: true, walls: true, ceiling: true };
    let whole = if r.surfaces == all { r.clone() } else { Arc::new(RoomRecord { surfaces: all, ..(**r).clone() }) };
    // One sees the slab of a platform, and is in its space as far as its room goes.
    let (plain, shells) = if platform_of(r).is_some() {
        let key = Text::from(key);
        (slab(&w, &key, &whole)?, whole_space(&w, &key, r, None)?.map_or(vec![], |s| s.shells))
    } else {
        (plain_surfaces(&whole)?, shells_of(r)?.shells)
    };
    let pos = plain.faces.shape.pos.view();
    for s in edited {
        let Some(part) = s.part else { continue };
        let owned = r.parts.iter().filter(|p| p.job == s.job && p.part == Some(part));
        let (then, now, top) = match s.job {
            OwnedJob::Surfaces => {
                let mark = owned.flat_map(|p| p.surfaces.iter().flat_map(|l| l.iter())).find(|m| m.key.to_string() == s.key);
                let faces = plain.of.get(&s.key).map(|l| l.iter().flat_map(|f| pos.iter_of(plain.faces.corners(*f))));
                (mark.and_then(|m| was(&m.written)), faces.and_then(box_of), true)
            }
            // The top may be held down for the room above, which isn't the room's own doing.
            OwnedJob::Walked => {
                let written = owned.filter_map(|p| p.written.as_ref()).next();
                let shell = shells.iter().find(|x| x.key == s.key);
                (written.and_then(|w| was(w)), shell.and_then(|x| box_of(x.faces.shape.pos.view().iter())), false)
            }
            _ => continue,
        };
        // Gone from the room altogether: outgrown too, but for a patch, whose key is another lane's to compare.
        let Some(then) = then else { continue };
        if now.is_some_and(|n| differs(&then, &n, top)) || (now.is_none() && s.job == OwnedJob::Surfaces) {
            out.push((s.key, part, apply_point(&r.frame, &mid(&then.min, &then.max))));
        }
    }
    Ok(out)
}

/// The problems of `check_design` that the record answers, taken out: a low ceiling in a crawlspace, a window's light or a platform's
/// space with no room round it, one measured against another room's walls, crew paths where crew don't go. What is left is shown with `interior_problems`.
pub fn unanswered(d: &Arc<Design>, c: &Arc<Companion>, found: Vec<Problem>) -> Result<Vec<Problem>, SohError> {
    let crawl: Vec<PartId> = c.rooms.iter().flat_map(|e| e.rooms.iter()).filter(|(_, r)| r.crawl).flat_map(|(_, r)| r.parts.iter().filter_map(|p| p.part)).collect();
    // Walked spaces that have no walls to be checked against: one that only carries a window's light, and a platform's, which lies over its slab.
    let mut unwalled = super::dim_fixes::carriers(d, c);
    let platforms = c.rooms.iter().flat_map(|e| e.rooms.values()).filter(|r| platform_of(r).is_some());
    unwalled.extend(platforms.flat_map(|r| r.parts.iter()).filter(|p| p.job == OwnedJob::Walked).filter_map(|p| p.part));
    let rooms = || c.rooms.iter().flat_map(|e| e.rooms.values());
    let is_a = |id: &PartId, ty: u8| d.parts.held(*id).is_some_and(|x| x.ty == ty);
    // The check takes the smallest Room part round a walked space for its walls. One that has none of its own is measured against a slab that hangs in it, or a hallway that reaches into it; and an
    // opening's own space goes out through the walls of the one room into the other, which is what it is for.
    let joints = || c.rooms.iter().flat_map(|e| e.links.values()).filter(|l| l.gap.is_none()).flat_map(|l| l.parts.iter());
    let other_walls = |p: &Problem| {
        let Some((void, walls)) = p.parts.split_first() else { return false };
        let opening = joints().any(|x| !x.users && x.part == Some(*void));
        let of = rooms().find(|r| !r.surfaces.walls && walked_ids(r).contains(void));
        let slab = |r: &RoomRecord| platform_of(r).is_some();
        let theirs = |id: &PartId| rooms().any(|r| (slab(r) || is_a(id, ROOM) && (opening || of.is_some_and(|o| !Arc::ptr_eq(r, o)))) && r.parts.iter().any(|x| x.part == Some(*id)));
        (opening || of.is_some()) && !walls.is_empty() && walls.iter().all(theirs)
    };
    // Drydock's own barriers at an edge or a rim reach past their room to a side where nobody walks, and nobody can move them.
    let own_edge = |id: &PartId| {
        let mut all = rooms().flat_map(|r| r.parts.iter()).chain(c.rooms.iter().flat_map(|e| e.links.values()).flat_map(|l| l.parts.iter()));
        all.any(|x| x.job == OwnedJob::Edge && !x.users && x.part == Some(*id))
    };
    let answered = |p: &Problem| {
        let voids: Vec<&PartId> = p.parts.iter().filter(|id| is_a(id, ROOM_VOID)).collect();
        match p.id.as_str() {
            "void-without-room" => !p.parts.is_empty() && p.parts.iter().all(|id| unwalled.contains(id)),
            "void-past-wall" => other_walls(p),
            "barrier-past-hull" => p.parts.iter().all(own_edge),
            "low-headroom" => !voids.is_empty() && voids.iter().all(|id| crawl.contains(id)),
            _ => false,
        }
    };
    let crew = super::checks_people::crew_answered(d, c, &found)?;
    Ok(found.into_iter().zip(crew).filter(|(p, of_crew)| !of_crew && !answered(p)).map(|x| x.0).collect())
}
