// SPDX-License-Identifier: MIT
//! Lane 1's checks: a room's walked parts, its edges, and what was changed by hand and no longer fits.

use super::checks::INTERIOR_CHECKS;
use super::edges::{room_edges, Holds};
use super::runs::{run_faults, FaultKind};
use super::shape::{coinciding, shells_of, walked_from};
use super::extent::part_bounds;
use super::work::Work;
use super::theirs::outgrown_walked;
use super::surfaces::{hull_round, plain_surfaces};
use super::void_rules::stacked;
use crate::build::room_owned::{owned_states, OwnedState};
use crate::checks::problem::{Problem, ProblemSource, Severity};
use crate::companion::{Companion, OwnedJob, RoomRecord, RoomSurfaces, Space, Written};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::ROOM_VOID;
use crate::format::parts::PartId;
use crate::model::edit::State;
use crate::model::mat4::apply_point;
use crate::vec3::{box_of, mid, Bounds, Vec3};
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
    let mut by_kind: [Vec<Problem>; 5] = Default::default();
    for (key, r) in c.rooms.iter().flat_map(|e| e.rooms.iter()) {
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
        let open: Vec<_> = room_edges(d, c, key)?.into_iter().filter(|e| e.holds == Holds::No).collect();
        if !open.is_empty() {
            let mut keys: Vec<String> = open.iter().map(|e| e.key.clone()).collect();
            keys.sort();
            keys.dedup();
            by_kind[2].push(interior_problem(
                "room-edge-open",
                format!("Nothing holds people at {} of {name}.", if keys.len() == 1 { format!("edge {}", keys[0]) } else { format!("{} edges", keys.len()) }),
                format!("People can walk out of the room at {}. Neither the hull nor a barrier stands there.", super::shape::listed(&keys)),
                "Let Drydock hold the edge, or leave it open on purpose.",
                r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| p.part).collect(),
                open.iter().map(|e| mid(&e.a, &e.b)).collect(),
            ));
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
            by_kind[3].push(interior_problem(
                "room-outgrown",
                format!("{} of {name} no longer {} the room.", super::shape::listed(&keys), if keys.len() == 1 { "fits" } else { "fit" }),
                "It is a part of your own, or was changed by hand, so it stayed as it was when the room took another shape.".to_owned(),
                "Use Reset Manual Edit, make the room fit it (a walkable space), or change it by hand.",
                parts,
                grown.iter().map(|g| g.2).collect(),
            ));
        }
        by_kind[4].extend(corridor_folds(r)?);
    }
    Ok(by_kind.into_iter().flatten().collect())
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
    let cut = super::room_hull::at_hull(r) == super::room_hull::RoomHull::Trim && hull_round(&w, r)?.is_some();
    let differs = |a: &Bounds, b: &Bounds, top: bool| {
        (0..3).any(|k| if cut { a.min[k] < b.min[k] - 0.02 || a.max[k] > b.max[k] + 0.02 } else { (a.min[k] - b.min[k]).abs() > 0.02 || ((k < 2 || top) && (a.max[k] - b.max[k]).abs() > 0.02) })
    };
    // One changed by hand stays when its kind is turned off, and may fit the room as well as ever: so as the room is with all of them on.
    let all = RoomSurfaces { floor: true, walls: true, ceiling: true };
    let plain = plain_surfaces(&if r.surfaces == all { r.clone() } else { Arc::new(RoomRecord { surfaces: all, ..(**r).clone() }) })?;
    let shells = shells_of(r)?.shells;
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

/// The problems of `check_design` that the record answers, taken out: a low ceiling in a crawlspace, a window's light with no room round it. What is left is shown with
/// `interior_problems`.
pub fn unanswered(d: &Arc<Design>, c: &Arc<Companion>, found: Vec<Problem>) -> Vec<Problem> {
    let crawl: Vec<PartId> = c.rooms.iter().flat_map(|e| e.rooms.iter()).filter(|(_, r)| r.crawl).flat_map(|(_, r)| r.parts.iter().filter_map(|p| p.part)).collect();
    let carriers = super::dim_fixes::carriers(d, c);
    let answered = |p: &Problem| {
        // The walked space that only carries a window's light has no walls to be checked against.
        if p.id == "void-without-room" && !p.parts.is_empty() && p.parts.iter().all(|id| carriers.contains(id)) {
            return true;
        }
        let voids: Vec<&PartId> = p.parts.iter().filter(|id| d.parts.held(**id).is_some_and(|x| x.ty == ROOM_VOID)).collect();
        p.id == "low-headroom" && !voids.is_empty() && voids.iter().all(|id| crawl.contains(id))
    };
    found.into_iter().filter(|p| !answered(p)).collect()
}
