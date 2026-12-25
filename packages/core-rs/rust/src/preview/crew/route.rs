// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The way, joint by joint (AuScParts::Route and RouteToNode, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7655-7830, :7990-8080). Where it runs is geometry/paths.rs's
//! answer, the same as the checks give; here are the doors, ladders and lifts along it, and what is kept while the ship changes.
//!
//! **What is kept.** The network depends on which segments are open alone: the gear's state, and for passengers the locks. That is asked at each search and compared, so a door that opens
//! costs no new network. What was *seen* from it, which end is in sight of a place, goes with every change of the ship.

use super::walk::Joint;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::HULL;
use crate::format::parts::PartId;
use crate::geometry::movement::{hull_box, path_blocker_in, solids_at};
use crate::geometry::obstruction::{cut_from_hull_in, live_of, obstruction_model, ObstructionModel};
use crate::geometry::paths::{all_segs, network, new_route_trace, open_segs, route_round, Network, RouteTrace, RouteTraceFailed, RouteTraceStep, Seen, Seg, Stands};
use crate::geometry::rasterise::fuzzy_eq;
use crate::geometry::state::PartStates;
use crate::geometry::voids::void_containing;
use crate::preview::asks::{is_there, ALL_SHUT, GEAR_UP};
use crate::preview::states::ShipStates;
use crate::vec3::{add_scaled, distance, sub, Bounds, Vec3};
use std::sync::Arc;

pub enum Found {
    /// Never empty: its last joint is the place asked for.
    Way(Vec<Joint>),
    /// Another has searched in this tick: ask again at the next.
    Later,
    /// `near`: what is in the way of the nearest path end, the path that ends before a gap, or the gear or door that shuts the path across it.
    None { near: Option<PartId> },
}

pub struct Ways {
    pub design: Arc<Design>,
    /// Whether this tick's one full search is done. A straight line that is free costs none.
    pub searched: bool,
    /// Every search in the tick it is asked for, as in the game: for the comparison with its crews alone.
    #[cfg(test)]
    pub at_once: bool,
    /// Every segment there is, open or not; made at the first search.
    segs: Option<Vec<Seg>>,
    /// For the crew and for passengers, whom a locked door stops.
    kept: [Option<Kept>; 2],
}

struct Kept {
    open: Vec<bool>,
    net: Network,
    /// `ShipStates::changes` as `seen` was begun.
    changes: u64,
    seen: Seen,
}

impl Ways {
    pub fn new(copy: &Arc<Design>) -> Ways {
        Ways { design: copy.clone(), searched: false, #[cfg(test)] at_once: false, segs: None, kept: [None, None] }
    }
    pub fn new_tick(&mut self) {
        self.searched = false;
    }

    /// The way from one place to another as the ship stands now. `unlocks`: for one of the crew, whom no locked door stops (IsCrewOrTroop); not for passengers.
    pub fn route(&mut self, s: &ShipStates, from: &Vec3, to: &Vec3, unlocks: bool) -> Result<Found, SohError> {
        let d = self.design.clone();
        let ship = Running { d: &d, s, model: obstruction_model(&d, if s.gear_down() { &ALL_SHUT } else { &GEAR_UP })?, bare: live_of(&d, &[HULL]).is_empty() };
        if !ship.blocked(from, to)? {
            return Ok(Found::Way(vec![Joint::at(*to)]));
        }
        #[cfg(test)]
        let first = self.at_once;
        #[cfg(not(test))]
        let first = false;
        if std::mem::replace(&mut self.searched, true) && !first {
            return Ok(Found::Later);
        }

        let all = match &mut self.segs {
            Some(x) => x,
            none => none.insert(all_segs(&d)?),
        };
        let open = open_segs(&d, all, s, unlocks)?;
        let kept = &mut self.kept[usize::from(!unlocks)];
        if kept.as_ref().is_none_or(|k| k.open != open) {
            *kept = Some(Kept { net: network(&d, all, &open), open, changes: s.changes, seen: Seen::default() });
        }
        let Some(k) = kept else { return Ok(Found::None { near: None }) };
        if k.changes != s.changes {
            (k.changes, k.seen) = (s.changes, Seen::default());
        }

        let mut trace = new_route_trace();
        let found = route_round(&d, &k.net, &k.seen, &ship, from, to, &mut trace)?;
        if found.ok {
            return Ok(Found::Way(joints(s, &k.net, &found.points, &trace)));
        }
        let near = match trace.failed {
            Some(RouteTraceFailed::FromEnd) => ship.before_nearest_end(&k.net, from)?,
            Some(RouteTraceFailed::ToEnd) => ship.before_nearest_end(&k.net, to)?,
            Some(RouteTraceFailed::Network) => gap(&k.net, all, &k.open, &trace),
            Some(RouteTraceFailed::HullExit) | None => None,
        };
        Ok(Found::None { near })
    }
}

/// The points of a route with what begins at each: RouteToNode sets the ladder, the lift and the door of a segment on the point before it.
fn joints(s: &ShipStates, net: &Network, points: &[Vec3], trace: &RouteTrace) -> Vec<Joint> {
    let mut out: Vec<Joint> = vec![];
    for (at, step) in points.iter().zip(&trace.steps) {
        if let (RouteTraceStep::Seg { seg }, Some(before)) = (step, out.last_mut()) {
            let sg = &net.segs[*seg as usize];
            before.ladder |= sg.ladder;
            if let Some([one, two]) = &sg.stops {
                // PathStepLoc, OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:242-263.
                before.lift = Some((sg.part_id, if fuzzy_eq(&sg.ends[0], &before.at) { two } else { one }.clone()));
            }
            if s.doors.get(&sg.assoc.0).is_some_and(|d| !d.decor) {
                before.door = Some(sg.assoc.0);
            }
        }
        out.push(Joint::at(*at));
    }
    out
}

/// Where the network comes apart between the two nodes of a search that failed. First a closed segment that would join the two pieces: what it is tied to, which is the gear or the door
/// that shuts it. Else, of the piece round the place they want to go to, the path that comes nearest to the piece they are on.
fn gap(net: &Network, all: &[Seg], open: &[bool], trace: &RouteTrace) -> Option<PartId> {
    let (from, to) = (trace.from_node?, trace.to_node?);
    let ends_of = |node: u32| {
        let piece = net.piece_at(node);
        let mut ends: Vec<(Vec3, Option<PartId>)> = net.segs.iter().zip(piece).filter(|x| x.1).flat_map(|(sg, _)| sg.ends.map(|e| (e, Some(sg.part_id)))).collect();
        // A node may have none but closed segments.
        ends.push((net.nodes[node as usize].at, None));
        ends
    };
    let (mine, theirs) = (ends_of(from), ends_of(to));
    let in_piece = |piece: &[(Vec3, Option<PartId>)], p: &Vec3| piece.iter().any(|(e, _)| fuzzy_eq(e, p));
    let shut = all.iter().zip(open).filter(|x| !x.1).map(|x| x.0);
    let joins = |sg: &&Seg| {
        let [a, b] = &sg.ends;
        (in_piece(&mine, a) && in_piece(&theirs, b)) || (in_piece(&mine, b) && in_piece(&theirs, a))
    };
    if let Some(sg) = shut.clone().find(joins) {
        return Some(sg.assoc.0);
    }
    if theirs.len() == 1 {
        // Nothing open leads there at all.
        return shut.clone().find(|sg| sg.ends.iter().any(|e| in_piece(&theirs, e))).map(|sg| sg.assoc.0);
    }
    let mut best: Option<(f64, PartId)> = None;
    for (p, part) in &theirs {
        let Some(part) = part else { continue };
        let far = mine.iter().map(|(q, _)| distance(p, q)).fold(f64::INFINITY, f64::min);
        if best.is_none_or(|b| far < b.0) {
            best = Some((far, *part));
        }
    }
    best.map(|b| b.1)
}

/// The running ship as geometry/paths.rs asks about it: as `ShipAsks` has it, with one model for all the ways the doors can stand.
struct Running<'a> {
    d: &'a Arc<Design>,
    s: &'a ShipStates,
    model: ObstructionModel,
    /// No hull yet: the rooms are the ship (`ShipAsks::bare`), so a straight line that leaves them isn't free, and the paths are used.
    bare: bool,
}

impl Running<'_> {
    fn in_room(&self, p: &Vec3) -> Result<bool, SohError> {
        Ok(void_containing(self.d, p, self.s, None, None)?.is_some())
    }
    fn blocker(&self, from: &Vec3, to: &Vec3) -> Result<Option<PartId>, SohError> {
        Ok(path_blocker_in(&self.model, from, to, self.s, &|x| is_there(x, self.s))?.map(|b| b.part.id))
    }
    /// What stands between a place and the path end nearest to it.
    fn before_nearest_end(&self, net: &Network, p: &Vec3) -> Result<Option<PartId>, SohError> {
        net.nearest_end(p).map_or(Ok(None), |end| self.blocker(p, &end))
    }
}

impl Stands for Running<'_> {
    fn states(&self) -> &dyn PartStates {
        self.s
    }
    fn blocked(&self, from: &Vec3, to: &Vec3) -> Result<bool, SohError> {
        if self.blocker(from, to)?.is_some() {
            return Ok(true);
        }
        if self.bare && self.in_room(from)? {
            let feet = distance(from, to).ceil().max(1.0);
            let step = sub(to, from).map(|x| x / feet);
            let mut i = 1.0;
            while i <= feet {
                if !self.in_room(&add_scaled(from, &step, i))? {
                    return Ok(true);
                }
                i += 1.0;
            }
        }
        Ok(false)
    }
    fn in_solid(&self, p: &Vec3) -> Result<bool, SohError> {
        if self.bare {
            return self.in_room(p);
        }
        for x in solids_at(&self.model, p)? {
            if is_there(x, self.s)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn in_hull(&self, p: &Vec3) -> Result<bool, SohError> {
        if self.bare {
            return self.in_room(p);
        }
        Ok(self.in_solid(p)? && !cut_from_hull_in(&self.model, p, self.s)?)
    }
    fn hull_box(&self) -> Result<Bounds, SohError> {
        hull_box(self.d, &self.model.state)
    }
}
