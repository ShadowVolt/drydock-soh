// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! How the game's crew find their way (geometry/paths.ts): the network the walk paths, ladder paths and lifts make in a
//! state of the doors and gear, the end of it a point sees, and the route from one point to another. Where a route runs
//! is the game's answer, quirks and all.
//!
//! Two ask: the checks, of a `DesignState` (`path_graph`, `route`), and a running ship, whose doors, gear and lifts change under way (preview/crew/route.rs).
//! What the way depends on besides the network comes by `Stands`, so there is one search for both.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::companion::{DesignState, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::errors::guarded;
use crate::format::part_types::{DOOR, LANDING_GEAR, LIFT, PATH_LADDER, PATH_WALK};
use crate::format::parts::{Part, PartId, PartKind, StateId};
use crate::format::props::{decode_props, DesignProps};
use crate::format::units::FEET_PER_METER;
use crate::geometry::movement::{hull_box, path_blocked, path_blocker_memo};
use crate::geometry::obstruction::{is_inside_hull, is_omitted, live, live_of, obstruction_model, ObstructionModel};
use crate::geometry::rasterise::{fuzzy_eq, lift_stop_meshes, state_mesh, FUZZ};
use crate::geometry::recent::once;
use crate::geometry::silhouette::is_inside_silhouette;
use crate::geometry::state::{
    compare_associated_door_state, compare_associated_gear_state, flight_state, PartStates, DOOR_LOCKED_CLOSED, DOOR_LOCKED_OPEN,
};
use crate::geometry::voids::{is_inside_stored_faces, tie_of};
use crate::js::jsmath::{acos, cos, sin};
use crate::mesh::Mesh;
use crate::model::bodies::{door_stop_name, is_decor_door, lift_stop_names, path_ends};
use crate::model::index::QuickMap;
use crate::model::state_parts::{DOOR_OPEN, LIFT_ROOM_VOID};
use crate::planned::Makers;
use crate::rev::Rev;
use crate::vec3::{add, distance, Bounds, Vec3};
use std::collections::{BTreeMap, HashSet};
use std::f64::consts::PI;
use std::ops::Deref;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A design's path network in a state (see pathGraph).
/// Shared: a copy costs nothing.
#[derive(Clone)]
pub struct PathGraph(Arc<PathNet>);

pub struct PathNet {
    net: Network,
    /// The part list and the state it is of.
    list: Rev,
    state: DesignState,
    seen: Seen,
}

/// The segments a walker may use and where they meet. It depends on nothing but which segments are open.
pub struct Network {
    pub nodes: Vec<PathNode>,
    pub segments: Vec<PathSegment>,
    /// The segments' ends and ties, as `segments`.
    pub(crate) segs: Vec<Seg>,
    /// The segments that meet each, itself too, ascending.
    adj: Vec<Vec<u32>>,
    grid: EndGrid,
    /// Every segment's ends, those closed off in the state too, each place once, with its node.
    ends: Vec<(Vec3, u32)>,
    /// Every walk and ladder path, closed off or not.
    paths: Vec<Seg>,
}

/// What was seen from the network as the ship stands: good for as long as nothing moves.
#[derive(Default)]
pub(crate) struct Seen {
    /// The ends of `Network::paths` outside the hull.
    exits: OnceLock<Vec<Vec3>>,
    /// The end each point asked for walks to, by its place in `Network::ends`.
    closest: Mutex<QuickMap<[u64; 3], Option<u32>>>,
}

impl Deref for PathGraph {
    type Target = Network;
    fn deref(&self) -> &Network {
        &self.0.net
    }
}

/// The ship as a route asks about it.
pub(crate) trait Stands {
    /// Its doors, gear and lifts.
    fn states(&self) -> &dyn PartStates;
    /// AuScParts::IsPathBlocked.
    fn blocked(&self, from: &Vec3, to: &Vec3) -> Result<bool, SohError>;
    /// The same of a move that others will ask for too.
    fn blocked_kept(&self, from: &Vec3, to: &Vec3) -> Result<bool, SohError> {
        self.blocked(from, to)
    }
    /// AuScParts::IsInsideObstructionModel with the states.
    fn in_solid(&self, p: &Vec3) -> Result<bool, SohError>;
    /// AuScParts::IsInsideHull.
    fn in_hull(&self, p: &Vec3) -> Result<bool, SohError>;
    /// HullExtents, by the margin larger.
    fn hull_box(&self) -> Result<Bounds, SohError>;
}

/// The checks' ship: a design in a state.
struct Designed<'a> {
    d: &'a Arc<Design>,
    s: &'a DesignState,
    model: OnceLock<ObstructionModel>,
}

impl<'a> Designed<'a> {
    fn new(d: &'a Arc<Design>, s: &'a DesignState) -> Designed<'a> {
        Designed { d, s, model: OnceLock::new() }
    }
    fn model(&self) -> Result<&ObstructionModel, SohError> {
        once(&self.model, || obstruction_model(self.d, self.s))
    }
}

impl Stands for Designed<'_> {
    fn states(&self) -> &dyn PartStates {
        self.s
    }
    fn blocked(&self, from: &Vec3, to: &Vec3) -> Result<bool, SohError> {
        path_blocked(self.d, from, to, self.s)
    }
    fn blocked_kept(&self, from: &Vec3, to: &Vec3) -> Result<bool, SohError> {
        Ok(path_blocker_memo(self.d, from, to, self.s)?.is_some())
    }
    fn in_solid(&self, p: &Vec3) -> Result<bool, SohError> {
        Ok(inside_obstruction(self.model()?, p))
    }
    fn in_hull(&self, p: &Vec3) -> Result<bool, SohError> {
        is_inside_hull(self.model()?, p)
    }
    fn hull_box(&self) -> Result<Bounds, SohError> {
        hull_box(self.d, self.s)
    }
}

/// A place where path segments meet: segment ends within FUZZ of each other on every axis.
#[derive(Clone)]
pub struct PathNode {
    /// Its index in the graph's nodes.
    pub id: u32,
    /// The first segment end (in segment order) that made the node.
    pub at: Vec3,
    /// The graph's segments (indices) with an end at this node.
    pub segments: Vec<u32>,
}

/// One path segment of the network.
#[derive(Clone)]
pub struct PathSegment {
    /// The walk or ladder path (73, 74), or the lift (9) for a segment between two of its stops.
    pub part_id: PartId,
    /// Node indices of the segment's first and second end (Loc1, Loc2).
    pub a: u32,
    pub b: u32,
    /// A ladder path (IsLadderPath, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:12302).
    pub ladder: bool,
    /// The part and state the path is tied to (AssociatedPartId / AssociatedPartState); null when it isn't tied.
    pub assoc: Option<PathSegmentAssoc>,
}

#[derive(Clone)]
pub struct PathSegmentAssoc {
    pub part_id: PartId,
    pub state: StateId,
}

/// A lift stop and whether AuScLift::Finalize linked it (see liftStops).
#[derive(Clone)]
pub struct LiftStop {
    pub lift_id: PartId,
    pub stop: String,
    pub linked: bool,
    /// Why the stop was dropped: no door named after it, or no path tied to that door's Open state ending in the lift.
    pub reason: Option<LiftStopReason>,
}

named! {
    /// A lift stop and whether AuScLift::Finalize linked it (see liftStops).
    pub enum LiftStopReason {
        NoDoor = "no-door",
        NoOpenPathIntoLift = "no-open-path-into-lift",
    }
}

named! {
    /// How route came to append a point that isn't a path segment's end: see RouteTrace.
    pub enum RouteStage {
        Direct = "direct",
        ToNetwork = "to-network",
        AroundHull = "around-hull",
        FromNetwork = "from-network",
    }
}

/// What route did, recorded as it goes (route's `trace` argument), for checks/diagnostics-pathing.ts explainRoute.
#[derive(Clone)]
pub struct RouteTrace {
    /// One per point route appended, in order: the index in pathGraph(d, s).segments of the segment RouteToNode walked to reach it, or the stage that appended it (the straight line to the target, the walk to the network, a step round ...
    pub steps: Vec<RouteTraceStep>,
    /// Whether each end is inside the obstruction model; null when the straight line wasn't blocked (route doesn't ask).
    pub from_inside: Option<bool>,
    pub to_inside: Option<bool>,
    /// The pathGraph nodes where the route joins and leaves the network (ClosestPathNode or the hull exit); null when it doesn't.
    pub from_node: Option<u32>,
    pub to_node: Option<u32>,
    /// The step route gave up at: no path end in sight of the start or the target (ClosestPathNode), no path end outside the hull (ClosestHullExitNode), or no way over the network from fromNode to toNode (RouteToNode); null when it ...
    pub failed: Option<RouteTraceFailed>,
}

/// What route did, recorded as it goes (route's `trace` argument), for checks/diagnostics-pathing.ts explainRoute.
#[derive(Clone)]
pub enum RouteTraceStep {
    Seg { seg: u32 },
    Stage { stage: RouteStage },
}

named! {
    /// What route did, recorded as it goes (route's `trace` argument), for checks/diagnostics-pathing.ts explainRoute.
    pub enum RouteTraceFailed {
        FromEnd = "from-end",
        ToEnd = "to-end",
        HullExit = "hull-exit",
        Network = "network",
    }
}

#[derive(Clone)]
pub struct RouteResult {
    pub ok: bool,
    pub points: Vec<Vec3>,
}

#[derive(Clone)]
pub struct SkippedPathsResult {
    pub part_id: PartId,
    pub a: u32,
    pub b: u32,
    pub tied_to: SkippedPathsResultTiedTo,
}

#[derive(Clone)]
pub struct SkippedPathsResultTiedTo {
    pub part_id: PartId,
    pub state: StateId,
}

/// An empty trace for route. @internal
pub fn new_route_trace() -> RouteTrace {
    RouteTrace { steps: vec![], from_inside: None, to_inside: None, from_node: None, to_node: None, failed: None }
}

/// A walk or ladder path's segment ends (PathSegment(0).m_Seg), or null when it isn't one or its body doesn't decode.
pub fn path_segment_ends(p: &Arc<Part>) -> Result<Option<[Vec3; 2]>, SohError> {
    Ok(seg_of(p).map(|s| s.ends))
}

/// Every stop of every lift that isn't omitted, in part order and, per lift, in stop-name order.
pub fn lift_stops(d: &Arc<Design>) -> Result<Vec<LiftStop>, SohError> {
    Ok(lift_links(d)?.stops.clone())
}

/// The path network of `d` in state `s`: - segments: every walk and ladder path that isn't omitted, and the lift-to-lift segments AuScLift::Finalize builds (see liftStops), in part order, except those RouteToNode skips in `s` ...
pub fn path_graph(d: &Arc<Design>, s: &DesignState) -> Result<PathGraph, SohError> {
    d.parts.memo().path_graphs.get_or_try(*s, || make_graph(d, s))
}

/// ClosestPathNode (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7608): the node of pathGraph(d, s) at the nearest path end that `from` can walk to in a straight line in state `s` (default FLIGHT_STATE; see closestEnd), ... (`s` is FLIGHT_STATE when left out.)
pub fn closest_path_node(d: &Arc<Design>, from: &Vec3, s: Option<&DesignState>) -> Result<Option<u32>, SohError> {
    let s = s.unwrap_or(flight_state());
    closest_path_node_in_graph(d, &path_graph(d, s)?, from, s)
}

/// closestPathNode for a caller that already holds the graph `g` (pathGraph(d, s)): the same answer. @internal For the checks, which hold the graph of each state they route in.
pub fn closest_path_node_in_graph(d: &Arc<Design>, g: &PathGraph, from: &Vec3, s: &DesignState) -> Result<Option<u32>, SohError> {
    let g = if g.0.list == d.parts.rev() && g.0.state == *s { g.clone() } else { path_graph(d, s)? };
    Ok(closest_end(&g.0.net, &g.0.seen, &Designed::new(d, s), from)?.map(|e| e.1))
}

/// AuScParts::IsInsideObstructionModel with the state hashes (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5157-5168): inside some solid's silhouette.
pub fn inside_obstruction(m: &ObstructionModel, p: &Vec3) -> bool {
    m.solids.iter().any(|x| is_inside_silhouette(&x.silhouette, p))
}

/// How an NPC gets from `from` to `to` in state `s`.
pub fn route(d: &Arc<Design>, from: &Vec3, to: &Vec3, s: &DesignState, trace: Option<&mut RouteTrace>) -> Result<RouteResult, SohError> {
    let mut spare = new_route_trace();
    let trace = trace.unwrap_or(&mut spare);
    let ship = Designed::new(d, s);
    if ship.blocked(from, to)? {
        let g = path_graph(d, s)?;
        return route_round(d, &g.0.net, &g.0.seen, &ship, from, to, trace);
    }
    trace.steps.push(RouteTraceStep::Stage { stage: RouteStage::Direct });
    Ok(RouteResult { ok: true, points: vec![*to] })
}

/// The route where the straight line is known to be blocked. `net` and `seen` are of the ship as `ship` has it.
pub(crate) fn route_round(d: &Design, net: &Network, seen: &Seen, ship: &dyn Stands, from: &Vec3, to: &Vec3, trace: &mut RouteTrace) -> Result<RouteResult, SohError> {
    let mut w = Way { points: vec![], trace };
    let Some(last) = way_round(d, net, seen, ship, from, to, &mut w)? else { return Ok(RouteResult { ok: false, points: w.points }) };
    if w.points.last().is_none_or(|p| p != to) {
        w.put(*to, last);
    }
    Ok(RouteResult { ok: true, points: w.points })
}

/// The walk and ladder paths (and lift segments) pathGraph(d, s) leaves out in `s` (the RouteToNode skip test, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7668-7690 as routeGateOpen ports it), in part order, each with ...
pub fn skipped_paths(d: &Arc<Design>, s: &DesignState) -> Result<Vec<SkippedPathsResult>, SohError> {
    let g = path_graph(d, s)?;
    let mut out = vec![];
    for sg in all_segs(d)? {
        if route_gate_open(d, sg.assoc, s, s.can_unlock_doors)? {
            continue;
        }
        if let (Some(a), Some(b)) = (node_at_point(&g, &sg.ends[0]), node_at_point(&g, &sg.ends[1])) {
            out.push(SkippedPathsResult { part_id: sg.part_id, a, b, tied_to: SkippedPathsResultTiedTo { part_id: sg.assoc.0, state: sg.assoc.1 } });
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ segments

/// A segment of the network, or of a path closed off.
#[derive(Clone)]
pub(crate) struct Seg {
    pub part_id: PartId,
    pub ends: [Vec3; 2],
    pub ladder: bool,
    /// The part and state it is tied to, part 0 for none.
    pub assoc: (PartId, StateId),
    /// The stops at its two ends, for one that a lift makes.
    pub stops: Option<[Text; 2]>,
}

fn seg_of(p: &Part) -> Option<Seg> {
    if p.ty != PATH_WALK && p.ty != PATH_LADDER || p.kind() != PartKind::Path {
        return None;
    }
    path_ends(p).map(|ends| Seg { part_id: p.id, ends: *ends, ladder: p.ty == PATH_LADDER, assoc: tie_of(p), stops: None })
}

/// The part a path is tied to, unless the game leaves it out.
fn tied_to(d: &Design, assoc: (PartId, StateId)) -> Option<&Arc<Part>> {
    if assoc.0 == PartId(0) { None } else { d.parts.held(assoc.0).filter(|a| !is_omitted(a) && a.kind() == PartKind::State) }
}

/// The skip test of RouteToNode (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7668-7690): a path tied to
/// landing gear counts in that gear's state, and one tied to a door only drops out at a locked door in another state that the
/// walker can't unlock.
fn route_gate_open(d: &Design, assoc: (PartId, StateId), s: &dyn PartStates, unlocks: bool) -> Result<bool, SohError> {
    let Some(a) = tied_to(d, assoc) else { return Ok(true) };
    if a.ty == LANDING_GEAR {
        return ladder_gate_open(d, assoc, s);
    }
    if !unlocks && a.ty == DOOR && !is_decor_door(a) {
        let st = guarded(|| s.door(a), DOOR_OPEN)?;
        return Ok(st != DOOR_LOCKED_CLOSED && st != DOOR_LOCKED_OPEN || compare_associated_door_state(assoc.1, st));
    }
    Ok(true)
}

fn ladder_gate_open(d: &Design, assoc: (PartId, StateId), s: &dyn PartStates) -> Result<bool, SohError> {
    match tied_to(d, assoc).filter(|a| a.ty == LANDING_GEAR) {
        None => Ok(true),
        Some(a) => Ok(compare_associated_gear_state(assoc.1, guarded(|| s.gear(a), StateId(0))?)),
    }
}

/// What AuScLift::Finalize makes of a part list's lifts: their stops, and the segments between the linked ones by the lift's
/// place in the list.
pub struct LiftLinks {
    stops: Vec<LiftStop>,
    segs: BTreeMap<u32, Vec<Seg>>,
}

fn lift_links(d: &Design) -> Result<&LiftLinks, SohError> {
    once(&d.parts.memo().lift_links, || make_lift_links(d))
}

fn make_lift_links(d: &Design) -> Result<LiftLinks, SohError> {
    let mut out = LiftLinks { stops: vec![], segs: BTreeMap::new() };
    let doors = live_of(d, &[DOOR]);
    let paths: Vec<Seg> = live_of(d, &[PATH_WALK, PATH_LADDER]).into_iter().filter_map(|p| seg_of(p)).collect();
    for (place, lift) in live(d).filter(|x| x.1.ty == LIFT) {
        if state_mesh(lift, LIFT_ROOM_VOID).is_none() {
            continue;
        }
        let meshes = lift_stop_meshes(lift, Some(LIFT_ROOM_VOID))?;
        // By name, in the order of its UTF-16 units; of a name that comes twice, the last stop.
        let by_name: BTreeMap<&[u16], Option<&Arc<Mesh>>> = lift_stop_names(lift).enumerate().map(|(i, n)| (&n[..], meshes.get(i))).collect();
        let mut linked: Vec<(Vec3, Text)> = vec![];
        for (stop, faces) in by_name {
            let mut say = |reason: Option<LiftStopReason>| out.stops.push(LiftStop { lift_id: lift.id, stop: String::from_utf16_lossy(stop), linked: reason.is_none(), reason });
            let Some(door) = doors.iter().find(|p| door_stop_name(p) == stop) else {
                say(Some(LiftStopReason::NoDoor));
                continue;
            };
            let inside = |sg: &Seg| faces.and_then(|m| sg.ends.iter().find(|p| is_inside_stored_faces(m, p)).copied());
            match paths.iter().filter(|sg| sg.assoc == (door.id, DOOR_OPEN)).find_map(inside) {
                None => say(Some(LiftStopReason::NoOpenPathIntoLift)),
                Some(loc) => {
                    say(None);
                    linked.push((loc, Text::from_units(stop)));
                }
            }
        }
        let mut segs: Vec<Seg> = vec![];
        for (i, (f, at)) in linked.iter().enumerate() {
            for (_, (t, other)) in linked.iter().enumerate().filter(|x| x.0 != i) {
                let same = segs.iter().any(|o| {
                    let [a, b] = &o.ends;
                    fuzzy_eq(a, f) && fuzzy_eq(b, t) || fuzzy_eq(a, t) && fuzzy_eq(b, f)
                });
                if !same && segs.len() < 0xffff {
                    segs.push(Seg { part_id: lift.id, ends: [*f, *t], ladder: false, assoc: (PartId(0), StateId(0)), stops: Some([at.clone(), other.clone()]) });
                }
            }
        }
        out.segs.insert(place, segs);
    }
    Ok(out)
}

/// Every segment there is, in part order.
pub(crate) fn all_segs(d: &Design) -> Result<Vec<Seg>, SohError> {
    let lifts = &lift_links(d)?.segs;
    let mut out = vec![];
    for (place, p) in live(d) {
        if p.ty == LIFT {
            out.extend(lifts.get(&place).into_iter().flatten().cloned());
        } else {
            out.extend(seg_of(p));
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ the network

/// Things by the cell of FUZZ they are in.
type EndGrid = QuickMap<[i64; 3], Vec<u32>>;

fn cell(p: &Vec3) -> [i64; 3] {
    p.map(|x| (x / FUZZ).floor() as i64)
}

/// What is in the cells round a point.
fn around<'g>(grid: &'g EndGrid, p: &Vec3) -> impl Iterator<Item = u32> + 'g {
    let c = cell(p);
    let steps = (-1..=1).flat_map(|i| (-1..=1).flat_map(move |j| (-1..=1).map(move |k| [i, j, k])));
    steps.filter_map(move |s| grid.get(&[c[0].saturating_add(s[0]), c[1].saturating_add(s[1]), c[2].saturating_add(s[2])])).flatten().copied()
}

fn make_graph(d: &Design, s: &DesignState) -> Result<PathGraph, SohError> {
    let all = all_segs(d)?;
    let net = network(d, &all, &open_segs(d, &all, s, s.can_unlock_doors)?);
    Ok(PathGraph(Arc::new(PathNet { net, list: d.parts.rev(), state: *s, seen: Seen::default() })))
}

/// Which of `all` RouteToNode uses, by their places. `unlocks`: the walker is of the crew, whom no locked door stops.
pub(crate) fn open_segs(d: &Design, all: &[Seg], s: &dyn PartStates, unlocks: bool) -> Result<Vec<bool>, SohError> {
    all.iter().map(|sg| route_gate_open(d, sg.assoc, s, unlocks)).collect()
}

/// The network of the segments that are `open`; `all` is `all_segs`.
pub(crate) fn network(d: &Design, all: &[Seg], open: &[bool]) -> Network {
    // A node takes every end within FUZZ of the first one that made it.
    let mut nodes: Vec<PathNode> = vec![];
    let mut node_grid = EndGrid::default();
    let mut node_of = |v: &Vec3| {
        if let Some(id) = around(&node_grid, v).filter(|id| fuzzy_eq(&nodes[*id as usize].at, v)).min() {
            return id;
        }
        let id = nodes.len() as u32;
        nodes.push(PathNode { id, at: *v, segments: vec![] });
        node_grid.entry(cell(v)).or_default().push(id);
        id
    };
    let all_nodes: Vec<[u32; 2]> = all.iter().map(|sg| [node_of(&sg.ends[0]), node_of(&sg.ends[1])]).collect();
    let mut seen = HashSet::new();
    let mut ends = vec![];
    for (loc, node) in all.iter().zip(&all_nodes).flat_map(|(sg, n)| sg.ends.iter().zip(n)) {
        if seen.insert(point_key(loc)) {
            ends.push((*loc, *node));
        }
    }
    let (mut segs, mut segments): (Vec<Seg>, Vec<PathSegment>) = (vec![], vec![]);
    let mut grid = EndGrid::default();
    for ((sg, &[a, b]), open) in all.iter().zip(&all_nodes).zip(open) {
        if !open {
            continue;
        }
        let i = segs.len() as u32;
        nodes[a as usize].segments.push(i);
        if b != a {
            nodes[b as usize].segments.push(i);
        }
        for v in &sg.ends {
            let list = grid.entry(cell(v)).or_default();
            if list.last() != Some(&i) {
                list.push(i);
            }
        }
        let assoc = (sg.assoc.0 != PartId(0)).then_some(PathSegmentAssoc { part_id: sg.assoc.0, state: sg.assoc.1 });
        segments.push(PathSegment { part_id: sg.part_id, a, b, ladder: sg.ladder, assoc });
        segs.push(sg.clone());
    }
    let adj = segs
        .iter()
        .map(|sg| {
            let mut l = segs_at(&grid, &segs, &sg.ends[0]);
            l.extend(segs_at(&grid, &segs, &sg.ends[1]));
            l.sort_unstable();
            l.dedup();
            l
        })
        .collect();
    let paths = live_of(d, &[PATH_WALK, PATH_LADDER]).into_iter().filter_map(|p| seg_of(p)).collect();
    Network { nodes, segments, segs, adj, grid, ends, paths }
}

impl Network {
    /// The end nearest to `p`, in sight or not; of two at one distance the later one.
    pub(crate) fn nearest_end(&self, p: &Vec3) -> Option<Vec3> {
        let far = |e: &Vec3| distance(p, e);
        self.ends.iter().map(|e| e.0).reduce(|a, b| if far(&b) <= far(&a) { b } else { a })
    }

    /// The segments that hang together with those that end at a node, by their places.
    pub(crate) fn piece_at(&self, node: u32) -> Vec<bool> {
        let mut held = vec![false; self.segs.len()];
        let mut todo = self.nodes.get(node as usize).map_or(vec![], |n| n.segments.clone());
        while let Some(i) = todo.pop() {
            if !std::mem::replace(&mut held[i as usize], true) {
                todo.extend(self.adj[i as usize].iter().filter(|k| !held[**k as usize]));
            }
        }
        held
    }
}

/// The segments with an end at a point, ascending.
fn segs_at(grid: &EndGrid, segs: &[Seg], p: &Vec3) -> Vec<u32> {
    let mut out: Vec<u32> = around(grid, p).filter(|i| segs[*i as usize].ends.iter().any(|e| fuzzy_eq(e, p))).collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn node_at_point(g: &Network, p: &Vec3) -> Option<u32> {
    g.nodes.iter().find(|n| fuzzy_eq(&n.at, p)).map(|n| n.id)
}

/// A point as the original's key of its text tells it from others: -0 is 0, as the game's `<` has it.
fn point_key(p: &Vec3) -> [u64; 3] {
    p.map(|x| (x + 0.0).to_bits())
}

/// The most points a network keeps the closest end of.
const CLOSEST_MAX: usize = 4096;

/// ClosestPathNode: the nearest path end that `from` can walk to in a straight line, with its node. The game sorts the ends by
/// the square of their distance in a QMap, so of two at one distance only the last counts.
fn closest_end(net: &Network, seen: &Seen, ship: &dyn Stands, from: &Vec3) -> Result<Option<(Vec3, u32)>, SohError> {
    let end = |i: u32| net.ends[i as usize];
    let key = point_key(from);
    if let Some(i) = seen.closest.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
        return Ok(i.map(end));
    }
    let far: Vec<f64> = net
        .ends
        .iter()
        .map(|(e, _)| {
            let [x, y, z] = crate::vec3::sub(from, e);
            x * x + y * y + z * z
        })
        .collect();
    // The next nearest is looked for as it is needed: the first is most often in sight.
    let mut past = f64::NEG_INFINITY;
    let found = loop {
        let mut next: Option<(f64, u32)> = None;
        for (i, x) in far.iter().enumerate() {
            if *x > past && next.is_none_or(|n| *x <= n.0) {
                next = Some((*x, i as u32));
            }
        }
        let Some((x, i)) = next else { break None };
        if !ship.blocked_kept(from, &end(i).0)? {
            break Some(i);
        }
        past = x;
    };
    let mut memo = seen.closest.lock().unwrap_or_else(PoisonError::into_inner);
    if memo.len() >= CLOSEST_MAX {
        memo.clear();
    }
    memo.insert(key, found);
    Ok(found.map(end))
}

// ------------------------------------------------------------------ routes

/// A route as it is made.
struct Way<'t> {
    points: Vec<Vec3>,
    trace: &'t mut RouteTrace,
}

impl Way<'_> {
    fn put(&mut self, p: Vec3, stage: RouteStage) {
        self.points.push(p);
        self.trace.steps.push(RouteTraceStep::Stage { stage });
    }

    fn fail<T>(&mut self, at: RouteTraceFailed) -> Option<T> {
        self.trace.failed = Some(at);
        None
    }
}

/// The route where the straight line is blocked; the stage that reaches the target, None when there is no way.
fn way_round(d: &Design, net: &Network, seen: &Seen, ship: &dyn Stands, from: &Vec3, to: &Vec3, w: &mut Way<'_>) -> Result<Option<RouteStage>, SohError> {
    let (from_inside, to_inside) = (ship.in_solid(from)?, ship.in_solid(to)?);
    w.trace.from_inside = Some(from_inside);
    w.trace.to_inside = Some(to_inside);
    match (from_inside, to_inside) {
        (false, false) => {
            route_around(ship, w, from, to)?;
            Ok(Some(RouteStage::AroundHull))
        }
        (true, false) => {
            let Some(start) = closest_end(net, seen, ship, from)? else { return Ok(w.fail(RouteTraceFailed::FromEnd)) };
            let Some(exit) = closest_hull_exit(d, net, seen, ship, to)? else { return Ok(w.fail(RouteTraceFailed::HullExit)) };
            w.trace.from_node = Some(start.1);
            w.trace.to_node = node_at_point(net, &exit);
            w.put(start.0, RouteStage::ToNetwork);
            if !route_to_node(net, w, &exit) {
                return Ok(None);
            }
            if ship.blocked(&exit, to)? {
                route_around(ship, w, &exit, to)?;
                return Ok(Some(RouteStage::AroundHull));
            }
            Ok(Some(RouteStage::FromNetwork))
        }
        (false, true) => {
            let Some(entrance) = closest_hull_exit(d, net, seen, ship, from)? else { return Ok(w.fail(RouteTraceFailed::HullExit)) };
            let Some(end) = closest_end(net, seen, ship, to)? else { return Ok(w.fail(RouteTraceFailed::ToEnd)) };
            w.trace.from_node = node_at_point(net, &entrance);
            w.trace.to_node = Some(end.1);
            if ship.blocked(from, &entrance)? {
                route_around(ship, w, from, &entrance)?;
            }
            w.put(entrance, RouteStage::ToNetwork);
            Ok(route_to_node(net, w, &end.0).then_some(RouteStage::FromNetwork))
        }
        (true, true) => {
            let Some(start) = closest_end(net, seen, ship, from)? else { return Ok(w.fail(RouteTraceFailed::FromEnd)) };
            let Some(end) = closest_end(net, seen, ship, to)? else { return Ok(w.fail(RouteTraceFailed::ToEnd)) };
            w.trace.from_node = Some(start.1);
            w.trace.to_node = Some(end.1);
            w.put(start.0, RouteStage::ToNetwork);
            Ok(route_to_node(net, w, &end.0).then_some(RouteStage::FromNetwork))
        }
    }
}

/// RouteToNode: the way over the network from the last point to `to_node`, by the fewest segments, and among those the
/// first in part order at each step.
fn route_to_node(net: &Network, w: &mut Way<'_>, to_node: &Vec3) -> bool {
    let Some(start) = w.points.last().copied() else { return false };
    if fuzzy_eq(&start, to_node) {
        return true;
    }
    let segs = &net.segs;
    let mut cost = vec![0u32; segs.len()];
    let mut at_start = vec![false; segs.len()];
    segs_at(&net.grid, segs, &start).iter().for_each(|i| at_start[*i as usize] = true);
    // Outward from the target, a segment further each time, until one touches the start.
    let mut first = None;
    let mut layer: Vec<u32> = vec![];
    for i in segs_at(&net.grid, segs, to_node) {
        cost[i as usize] = 1;
        layer.push(i);
        if at_start[i as usize] {
            first = Some(i);
            break;
        }
    }
    let mut cur = 1;
    while first.is_none() && !layer.is_empty() {
        let mut next = vec![];
        'layer: for si in &layer {
            for ai in &net.adj[*si as usize] {
                let i = *ai as usize;
                if cost[i] != 0 {
                    continue;
                }
                cost[i] = cur + 1;
                next.push(*ai);
                if at_start[i] {
                    first = Some(*ai);
                    break 'layer;
                }
            }
        }
        next.sort_unstable();
        layer = next;
        cur += 1;
    }
    let Some(first) = first else { return w.fail::<()>(RouteTraceFailed::Network).is_some() };
    let mut step = start;
    let mut go = |i: u32, step: &mut Vec3| {
        let [a, b] = &segs[i as usize].ends;
        *step = if fuzzy_eq(a, step) { *b } else { *a };
        w.points.push(*step);
        w.trace.steps.push(RouteTraceStep::Seg { seg: i });
    };
    go(first, &mut step);
    for c in (1..cost[first as usize]).rev() {
        if let Some(i) = segs_at(&net.grid, segs, &step).into_iter().find(|i| cost[*i as usize] == c) {
            go(i, &mut step);
        }
    }
    true
}

/// LORI_Tail: the ship lands on its tail, and y is up beside it.
const LORI_TAIL: u8 = 1;

/// Whether the ship lands on its tail, so that down is along -y.
pub(crate) fn lands_on_tail(d: &Design) -> Result<bool, SohError> {
    Ok(matches!(guarded(|| decode_props(&d.head), None)?, Some(DesignProps::Spacecraft(pre, _)) if pre.landing_orient == Some(LORI_TAIL)))
}

/// ClosestHullExitNode: the path end outside the hull nearest `loc`, and from there down the outside ladders to its height.
fn closest_hull_exit(d: &Design, net: &Network, seen: &Seen, ship: &dyn Stands, loc: &Vec3) -> Result<Option<Vec3>, SohError> {
    let exits = once(&seen.exits, || {
        let mut out = vec![];
        for e in net.paths.iter().flat_map(|sg| &sg.ends) {
            if !ship.in_hull(e)? {
                out.push(*e);
            }
        }
        Ok(out)
    })?;
    let mut best: Option<(Vec3, f64)> = None;
    for e in exits {
        let far = distance(loc, e);
        if best.is_none_or(|b| far < b.1) {
            best = Some((*e, far));
        }
    }
    let Some((mut at, _)) = best else { return Ok(None) };
    let axis = if lands_on_tail(d)? { 1 } else { 2 };
    let target = loc[axis];
    if at[axis] < target {
        return Ok(Some(at));
    }
    let mut used = vec![false; net.paths.len()];
    loop {
        let mut found = false;
        for (sg, used) in net.paths.iter().zip(&mut used) {
            if !sg.ladder || *used || !ladder_gate_open(d, sg.assoc, ship.states())? {
                continue;
            }
            let [a, b] = &sg.ends;
            let (top, bottom) = if a[axis] > b[axis] { (a, b) } else { (b, a) };
            if fuzzy_eq(&at, top) {
                at = *bottom;
                *used = true;
                found = true;
                break;
            }
        }
        if !(found && at[axis] > target) {
            return Ok(Some(at));
        }
    }
}

fn rotate_z(v: &Vec3, a: f64) -> Vec3 {
    let (c, s) = (cos(a), sin(a));
    [c * v[0] + -s * v[1], s * v[0] + c * v[1], v[2]]
}

/// A direction in the ground plane made unit, zeros for one of no length, and its length.
fn flat_unit(from: &Vec3, to: &Vec3) -> (Vec3, f64) {
    let v = [to[0] - from[0], to[1] - from[1]];
    let l = (v[0] * v[0] + v[1] * v[1]).sqrt();
    (if l != 0.0 { [v[0] / l, v[1] / l, 0.0 / l] } else { [0.0; 3] }, l)
}

/// RouteAround: points on a circle round the hull, from the start's side to the target's; float where the game has float.
fn route_around(ship: &dyn Stands, w: &mut Way<'_>, from: &Vec3, to: &Vec3) -> Result<(), SohError> {
    let b = ship.hull_box()?;
    let cen = crate::vec3::mid(&b.min, &b.max);
    let (rx, ry) = (b.max[0] - cen[0], b.max[1] - cen[1]);
    let rad = (rx * rx + ry * ry).sqrt() + FEET_PER_METER * 2.0;
    let (fvec, fd) = flat_unit(&cen, from);
    let (tvec, _) = flat_unit(&cen, to);
    let mut fvec = fvec.map(|x| x * rad);
    if fd < rad {
        w.put(add(&cen, &fvec), RouteStage::AroundHull);
    }
    if tvec[0] * fvec[0] + tvec[1] * fvec[1] > 0.0 {
        w.put(add(&cen, &tvec.map(|x| x * rad)), RouteStage::AroundHull);
        return Ok(());
    }
    let pvec = rotate_z(&flat_unit(from, to).0, PI / 2.0);
    let pd = (cen[0] - from[0]) * pvec[0] + (cen[1] - from[1]) * pvec[1];
    let c = pd as f32 / rad as f32;
    let a = acos(f64::from(c)) as f32;
    let sweep = (a * 2.0).abs();
    let raw = f64::from(sweep * 4.0) / PI + 1.0;
    let steps = if raw.is_nan() { f64::from(i32::MIN) } else { raw.trunc() };
    let step = f64::from((f64::from(sweep) / steps) as f32);
    let mut i = 0.0;
    while i < steps {
        fvec = rotate_z(&fvec, if pd > 0.0 { step } else { -step });
        w.put(add(&cen, &fvec), RouteStage::AroundHull);
        i += 1.0;
    }
    Ok(())
}
