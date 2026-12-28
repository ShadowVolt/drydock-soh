// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Designer pathing diagnostics (checks/diagnostics-pathing.ts; spec §5.5b: "Crew stuck in a room", "Walking into walls", "Never reaching their station",
//! "Lost at lifts", "(all)") and the door-wiring group ("Door wiring"). None of these is a game check: every problem is source 'designer', shownByGame false
//! and never blocks finalize.
//!
//! How the checks see the network, once per state (flight, and landed when the design has landing gear):
//! - path_graph gives the nodes and the segments usable in the state; its pieces are the connected sets of segments (a node of only state-skipped segments
//!   belongs to no piece);
//! - the main piece is the one with a hull exit (a walk or ladder path end outside the hull), the largest such when there are several, or else the largest
//!   piece; except on a design with no landing gear and a transporter (crew arrive by transporter), where it is the piece holding the most transporters'
//!   nearest nodes, the larger on a tie;
//! - "reachable" means: the node ClosestPathNode picks from the place is on the main piece. One closest_path_node per place, no routing of pairs.
//!
//! Units are feet; z is up.

use crate::checks::crew_reach::{crew_reach, ReachHow};
use crate::checks::diagnostics_collision::{
    at, door_of, f1, f2, live_of, once_each, room_void_samples, s_of, spread, state_key, states_of, told, void_gap_ranges, DoorInfo, GapRanges, MAX_POINTS,
};
use crate::checks::diagnostics_door_motion::DOOR_MIN_HEIGHT_FT;
use crate::checks::diagnostics_turret::has_no_place;
use crate::checks::geometry_checks::{number_setting, operator_loc, screen_center};
use crate::checks::kept::{changed, Kept, ALWAYS, WHOLE};
use crate::checks::problem::{designer, Problem, Severity, Weight};
use crate::checks::report::text;
use crate::companion::types::{DoorsAre, GearIs};
use crate::companion::DesignState;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::*;
use crate::format::parts::{part_type_name, Part, PartBody, PartId, StateId};
use crate::format::units::{FEET_PER_METER, HULL_SIZE_LIMIT_FT};
use crate::geometry::movement::{
    height_above_floor, height_of_ceiling, max_move_ft, path_blocker, path_blocker_memo, path_deps, path_ever_unobstructed, same_path_deps, PathBlock, PathDeps,
};
use crate::geometry::obstruction::{is_inside_hull, is_solid_in_model, obstruction_model, solid_silhouette, ObstructionModel};
use crate::geometry::paths::{
    closest_path_node_in_graph, lift_stops, new_route_trace, path_graph, path_segment_ends, route, skipped_paths, LiftStop, LiftStopReason, PathGraph, RouteTrace, RouteTraceFailed, RouteTraceStep,
};
use crate::geometry::rays::face_list_extents;
use crate::geometry::rasterise::{fuzzy_eq, lift_stop_meshes, state_faces, FUZZ};
use crate::geometry::silhouette::is_inside_silhouette;
use crate::geometry::state::{compare_associated_door_state, door_state_in, flight_state, gear_state_in, stored_state, DOOR_LOCKED_CLOSED, DOOR_LOCKED_OPEN, GEAR_STUCK_EXTENDED};
use crate::geometry::voids::{is_inside_stored_faces, is_inside_void, void_containing, VoidKind};
use crate::geometry::walls::{in_box, segment_tri_hit, SegmentTriRule};
use crate::interior::walker::all_get_over;
use crate::js::jsmath::{cos, hypot3, pow, sin};
use crate::js::jsnum::{js_max, js_min, to_fixed};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::bodies::{door_fields, door_stop_name, lift_stop_names};
use crate::model::index::Kind;
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::{decode_door, decode_state_meshes, is_decor_access, DOOR_CLOSED, DOOR_OPEN, GEAR_EXTENDED, LIFT_ROOM_VOID};
use crate::planned::Makers;
use crate::rev::Rev;
use crate::vec3::{box_of, distance, lerp, mid, Bounds, Vec3};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Every id this file emits.
pub const PATHING_DIAGNOSTIC_IDS: &[&str] = &[
    "room-uncovered",
    "room-node-dead-end",
    "room-coverage-unchecked",
    "room-no-crossing",
    "network-split",
    "path-through-solid",
    "station-unreachable",
    "berth-unreachable",
    "post-unreachable",
    "exit-unreachable",
    "no-walk-exit",
    "lift-stop-dropped",
    "path-near-miss",
    "low-headroom",
    "lift-no-backup",
    "door-no-path",
    "door-unused",
    "door-path-untied",
    "decor-door-blocks-path",
    "hatch-crossed-open",
    "door-path-end-in-door-void",
    "door-switch-unreachable",
    "hull-door-outside",
    "door-no-collision",
    "ladder-points-down",
    "weightless-climb",
];

/// Path ends closer than this that don't join (they are more than FUZZ apart) are a near miss (spec §5.5b).
pub const NEAR_MISS_FT: f64 = 0.25;

/// A walk path that climbs more than this in weightlessness strands the crew on it. They reach a node from 2 ft under their feet to 2 ft over a
/// point 1 m above their middle (OpenShoresMain@5972fc2 src/lib/data/designs/auscroute.cpp:41-49), so about 5 ft over their middle.
const WEIGHTLESS_CLIMB_FT: f64 = 5.0;
/// GRAVITY's G_Zero (OpenShoresMain@5972fc2 src/lib/util/audef.h:376-382).
const G_ZERO: f64 = 2.0;

/// The wiki's ceiling guidance (SD): rooms at least 3 m high, voids inset about 0.1 m from the floor.
pub const HEADROOM_VOID_FT: f64 = 2.8 * FEET_PER_METER;

/// A room with no more spots to stand on than this, 2 ft apart, is a nook: a window's space, a duct, a cupboard (a choice).
const NOOK_SPOTS: usize = 4;
/// Spots out of sight of every node matter once they are this share of a room: crew come to one only when something draws them off their path
/// (a choice).
const UNSEEN_SHARE: f64 = 0.25;

/// A room void whose up vector is tilted further than this from straight up (z below it) isn't sampled for coverage.
pub const TILTED_UP_Z: f64 = 0.99;

/// Coverage: how many of the nearest path nodes each sample point tries, nearest first, before it counts as uncovered (nodes already seen from elsewhere in the same room are tried too).
pub const COVER_TRIES: f64 = 32.0;

/// How far from a switch someone can use it: the game shows and works door switches within 3 m (OpenShoresMain@5972fc2 src/lib/atom/entities/structures/dabd.cpp:5585).
pub const SWITCH_REACH_FT: f64 = 3.0 * FEET_PER_METER;

#[derive(Clone)]
pub struct TieOfResult {
    pub part: PartId,
    pub state: StateId,
}

#[derive(Clone)]
pub struct Piece {
    pub id: PartId,
    pub nodes: Vec<u32>,
    pub segments: Vec<u32>,
    /// The paths and lifts its segments come from.
    pub parts: Vec<PartId>,
    /// Its nodes that are walk or ladder path ends outside the hull.
    pub exits: Vec<u32>,
}

/// A path network with its state's name, "in flight" or "landed".
#[derive(Clone)]
pub struct Net {
    pub name: &'static str,
    pub net: PathNetworkResult,
}

impl std::ops::Deref for Net {
    type Target = PathNetworkResult;
    fn deref(&self) -> &PathNetworkResult {
        &self.net
    }
}

#[derive(Clone)]
pub struct PathNetworkResult {
    pub state: DesignState,
    pub g: PathGraph,
    /// Per node, its piece (-1: a node of only skipped segments).
    pub piece_of: Vec<i32>,
    pub pieces: Vec<Piece>,
    /// The main piece's id, -1 when there are no segments.
    pub main: f64,
    /// The transporters (part ids) whose nearest node is on the main piece, when the main piece was chosen by them: a design with no landing gear and a
    /// transporter station or console, whose crew arrive by transporter (Task 9 ruling). Empty otherwise.
    pub main_transporters: Vec<PartId>,
}

named! {
    /// How a leg of a route was walked: see RouteLeg.
    pub enum RouteLegKind {
        Direct = "direct",
        ToNetwork = "to-network",
        Walk = "walk",
        Ladder = "ladder",
        Lift = "lift",
        AroundHull = "around-hull",
        FromNetwork = "from-network",
    }
}

/// One leg of a route, from the point before (or the start) to the next point.
#[derive(Clone)]
pub struct RouteLeg {
    pub from: Vec3,
    pub to: Vec3,
    pub kind: RouteLegKind,
    pub part_id: Option<PartId>,
    pub length_ft: f64,
    pub climb_ft: f64,
}

/// Why route gave up (see explainRoute), with the facts in `text`.
#[derive(Clone)]
pub enum RouteFailure {
    NoPathEndInSight { end: RouteFailureEnd, tried: Vec<RouteFailureTried>, text: String },
    NoHullExit { text: String },
    SeparatePieces { from_piece: f64, to_piece: f64, gap: RouteFailureGap, switched_off: Vec<RouteFailureSwitchedOff>, dropped_stops: Vec<LiftStop>, text: String },
}

named! {
    /// Why route gave up (see explainRoute), with the facts in `text`.
    pub enum RouteFailureEnd {
        From = "from",
        To = "to",
    }
}

#[derive(Clone)]
pub struct RouteFailureTried {
    pub node: u32,
    pub at: Vec3,
    pub blocked_by: Option<PathBlock>,
}

#[derive(Clone)]
pub struct RouteFailureGap {
    pub a: Vec3,
    pub b: Vec3,
    pub length_ft: f64,
}

#[derive(Clone)]
pub struct RouteFailureSwitchedOff {
    pub part_id: PartId,
    pub tied_to: RouteFailureSwitchedOffTiedTo,
}

#[derive(Clone)]
pub struct RouteFailureSwitchedOffTiedTo {
    pub part_id: PartId,
    pub state: StateId,
}

/// A route with its legs, and why it fails when it does (see explainRoute).
#[derive(Clone)]
pub struct RouteExplanation {
    pub ok: bool,
    pub points: Vec<Vec3>,
    pub legs: Vec<RouteLeg>,
    pub from_inside: bool,
    pub to_inside: bool,
    pub from_node: Option<u32>,
    pub to_node: Option<u32>,
    pub failure: Option<RouteFailure>,
}

/// Segment a-b against triangle t, edges, corners and ends included (geometry/walls.ts segmentTriHit, rule 'closed'): where they meet, or None.
pub fn segment_hits_tri(a: &Vec3, b: &Vec3, t: &[Vec3; 3]) -> Option<Vec3> {
    segment_tri_hit(a, b, t, Some(SegmentTriRule::Closed)).map(|k| lerp(a, b, k))
}

/// The part and state `p` is tied to (settings assoc_part, assoc_state), 0 and 0 when it isn't.
pub fn tie_of(p: &Arc<Part>) -> Result<TieOfResult, SohError> {
    let set = |name| number_setting(p, name).unwrap_or(0.0);
    Ok(TieOfResult { part: PartId(set("assoc_part") as u16), state: StateId(set("assoc_state") as u8) })
}

// ------------------------------------------------------------------ words

/// "a, b and c".
fn list(xs: &[String]) -> String {
    match xs {
        [rest @ .., last] if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => xs.concat(),
    }
}

/// Up to `most` ids as a list, with ", ..." when there are more.
fn some_ids(ids: &[PartId], most: usize) -> String {
    list(&ids.iter().take(most).map(PartId::to_string).collect::<Vec<_>>()) + if ids.len() > most { ", ..." } else { "" }
}

/// "3 paths", "1 path".
fn count_of(n: usize, one: &str) -> String {
    format!("{n} {one}{}", s_of(n))
}

/// "helm station", "helm console", "crew berth", ...
pub(crate) fn kind_name(ty: u8) -> String {
    let known = match ty {
        HULL => "hull",
        ROOM => "room",
        DOOR => "door",
        WINDOW => "window",
        LANDING_GEAR => "landing gear",
        LIFT => "lift",
        ENVIRONMENT_VOID => "environment void",
        TROOP_POST => "troop post",
        BERTH_CAPT => "captain's berth",
        BERTH_CREW => "crew berth",
        BERTH_OFFICER => "officer's berth",
        BERTH_PASSENGER => "passenger berth",
        BERTH_TROOP => "troop berth",
        TURRET => "turret",
        HULL_VOID => "hull void",
        ROOM_VOID => "room void",
        PATH_WALK => "walk path",
        PATH_LADDER => "ladder path",
        BARRIER => "barrier",
        CITIZEN_POST => "citizen post",
        LIVESTOCK_POST => "livestock post",
        STATION_DESIGNER => "designer station",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_owned();
    }
    let words = |s: &str| {
        let mut out = String::new();
        let mut small = false;
        for c in s.chars() {
            if small && c.is_ascii_uppercase() {
                out.push(' ');
            }
            small = c.is_ascii_lowercase();
            out.push(c.to_ascii_lowercase());
        }
        out
    };
    let name = part_type_name(ty);
    if let Some(rest) = name.strip_prefix("Station") {
        return format!("{} station", words(rest));
    }
    name.strip_prefix("Console").map_or_else(|| words(name), |rest| format!("{} console", words(rest)))
}

/// How a part is named in text.
fn name_of(p: &Part) -> String {
    let group = text(p.header.group.as_ref()).filter(|g| !g.is_empty()).map_or_else(String::new, |g| format!(" (\"{g}\")"));
    format!("{} {}{group}", kind_name(p.ty), p.id)
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |first| first.to_ascii_uppercase().to_string() + c.as_str())
}

/// Feet as meters to 0.1 m, for the text.
fn meters(ft: f64) -> String {
    format!("{} m", to_fixed(ft / FEET_PER_METER, 1))
}

// ------------------------------------------------------------------ the design's parts

/// A lift's room void at each stop.
fn lift_meshes(p: &Arc<Part>) -> Result<Vec<Arc<Mesh>>, SohError> {
    if p.ty != LIFT || !matches!(p.body, PartBody::State(_)) {
        return Ok(vec![]);
    }
    guarded(|| lift_stop_meshes(p, Some(LIFT_ROOM_VOID)), vec![])
}

struct Room {
    /// The room's name: its voids' group, or "room void N" for a void with no group.
    name: String,
    voids: Vec<Arc<Part>>,
}

/// A walk or ladder path with its ends and its tie.
struct PathLine {
    part: Arc<Part>,
    a: Vec3,
    b: Vec3,
    tie: TieOfResult,
}

struct Scene<'d> {
    d: &'d Arc<Design>,
    has_gear: bool,
    /// Room voids (72) that aren't omitted, by room (group name), in part order.
    rooms: Vec<Room>,
    /// The room each room void belongs to, by its place.
    room_of_void: HashMap<Rev, usize>,
    /// Walk and ladder paths that aren't omitted, with their ends.
    paths: Vec<PathLine>,
    doors: Vec<DoorFacts>,
    lift_stops: Vec<LiftStop>,
}

struct DoorFacts {
    part: Arc<Part>,
    info: Option<DoorInfo>,
    /// The closed mesh's triangles.
    closed: Vec<[Vec3; 3]>,
    /// Has an Open state: a door that opens and closes (one without is decorative, door-no-open-state).
    closable: bool,
    /// m_Access as the game holds it (door_fields: from DOOR_ACCESS_Count up, Standard).
    access: u8,
    /// StopName(): '' for a decor door (door_stop_name).
    stop: String,
    /// Its switches, m_OpLoc1 and m_OpLoc2, when stored (not zero).
    switches: Vec<Vec3>,
    /// The places in Scene.paths of the paths through it (paths_through).
    through: OnceCell<Vec<usize>>,
}

/// AuScDoor::DOOR_ACCESS (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4482-4492).
const DOOR_HULL_LIFT: u8 = 3;
const DOOR_HULL: u8 = 4;

/// A door's switch locations, m_OpLoc1 and m_OpLoc2 (AuScDoor::operator<<, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11263-11372), as
/// decode_door reads them in every layout that stores them (part version 0x04 and later); a zero or non-finite location is none.
fn door_switches(p: &Part) -> Result<Vec<Vec3>, SohError> {
    let set = |q: &Vec3| *q != [0.0; 3] && q.iter().all(|x| x.is_finite());
    guarded(|| Ok(decode_door(p)?.switches.into_iter().flatten().filter(set).collect()), vec![])
}

fn door_facts(p: &Arc<Part>) -> Result<DoorFacts, SohError> {
    let closed = guarded(|| state_faces(p, DOOR_CLOSED), None)?;
    Ok(DoorFacts {
        info: door_of(p)?,
        closed: closed.map_or_else(Vec::new, |m| m.shape.pos.view().tris().map(|t| t.map(|v| *v)).collect()),
        closable: guarded(|| decode_state_meshes(p), None)?.is_some_and(|b| b.meshes.iter().any(|m| m.state == DOOR_OPEN)),
        access: door_fields(p).1,
        stop: String::from_utf16_lossy(door_stop_name(p)),
        switches: door_switches(p)?,
        part: p.clone(),
        through: OnceCell::new(),
    })
}

impl<'d> Scene<'d> {
    fn of(d: &'d Arc<Design>) -> Result<Scene<'d>, SohError> {
        let mut by_name: JsMap<String, Vec<Arc<Part>>> = JsMap::new();
        for v in live_of(d, &[ROOM_VOID]) {
            if matches!(&v.body, PartBody::List { mesh, .. } if mesh.faces() > 0) {
                let name = text(v.header.group.as_ref()).filter(|g| !g.is_empty()).unwrap_or_else(|| format!("room void {}", v.id));
                by_name.get_or_set(name, Vec::new).push(v.clone());
            }
        }
        let rooms: Vec<Room> = by_name.into_entries().map(|(name, voids)| Room { name, voids }).collect();
        let mut paths = vec![];
        for p in live_of(d, &[PATH_WALK, PATH_LADDER]) {
            if let Some([a, b]) = path_segment_ends(p)? {
                paths.push(PathLine { part: p.clone(), a, b, tie: tie_of(p)? });
            }
        }
        Ok(Scene {
            d,
            has_gear: has(d, &[LANDING_GEAR]),
            room_of_void: rooms.iter().enumerate().flat_map(|(i, r)| r.voids.iter().map(move |v| (v.rev, i))).collect(),
            rooms,
            paths,
            doors: live_of(d, &[DOOR]).into_iter().filter(|p| matches!(p.body, PartBody::State(_))).map(door_facts).collect::<Result<_, _>>()?,
            lift_stops: lift_stops(d)?,
        })
    }

    /// The room (group) of the room void holding `p` in state `s`, or None.
    fn room_at(&self, p: &Vec3, s: &DesignState) -> Result<Option<&Room>, SohError> {
        let v = void_containing(self.d, p, s, Some(&[VoidKind::Room]), None)?;
        Ok(v.and_then(|v| self.room_of_void.get(&v.rev)).map(|i| &self.rooms[*i]))
    }

    /// The walk and ladder paths through a door: crossing its closed mesh, or tied to it.
    fn paths_through<'a>(&'a self, door: &'a DoorFacts) -> impl Iterator<Item = &'a PathLine> + Clone {
        let crosses = |x: &PathLine| {
            if x.tie.part == door.part.id {
                return true;
            }
            let Some(b) = door.info.as_ref().map(|i| &i.box_).filter(|_| !door.closed.is_empty()) else { return false };
            let beside = |k: usize| js_max(x.a[k], x.b[k]) < b.min[k] - 1e-3 || js_min(x.a[k], x.b[k]) > b.max[k] + 1e-3;
            !(0..3).any(beside) && door.closed.iter().any(|t| segment_hits_tri(&x.a, &x.b, t).is_some())
        };
        let places = door.through.get_or_init(|| self.paths.iter().enumerate().filter(|(_, x)| crosses(x)).map(|(i, _)| i).collect());
        places.iter().map(|i| &self.paths[*i])
    }
}

/// Whether the design has a live part of one of these types.
fn has(d: &Design, types: &[u8]) -> bool {
    types.iter().any(|t| !d.parts.index().of_type(*t).is_empty())
}

/// A path point this close to its void's floor or ceiling is on the surface, and isn't measured for headroom.
const ON_SURFACE_FT: f64 = 0.25;
/// Walk paths are sampled this far apart for headroom.
const HEADROOM_STEP_FT: f64 = 2.0;

const TRANSPORTERS: [u8; 2] = [STATION_TRANSPORTER, CONSOLE_TRANSPORTER];

// ------------------------------------------------------------------ the network in a state

/// ClosestPathNode for a station's place.
fn place_node(d: &Arc<Design>, g: &PathGraph, loc: &Vec3, s: &DesignState) -> Result<Option<usize>, SohError> {
    Ok(guarded(|| closest_path_node_in_graph(d, g, loc, s), None)?.map(|n| n as usize))
}

/// The node that stands for the set `x` is in, the links on the way shortened.
fn root_of(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

/// The first of equals under `more`: the one kept while going through them in order.
fn first_best<'a>(pieces: impl Iterator<Item = &'a Piece>, more: impl Fn(&Piece, &Piece) -> bool) -> Option<&'a Piece> {
    pieces.reduce(|a, b| if more(b, a) { b } else { a })
}

/// The path network in state `s` as these checks see it: path_graph's nodes and segments, their pieces (connected sets of segments; a node of only
/// state-skipped segments is in none, -1), each piece's hull exits, and the main piece (see the file comment): on a design with no landing gear and a
/// transporter station or console, the piece holding the most transporters' nearest nodes, the larger on a tie (the first on a further tie); otherwise the
/// largest piece with a hull exit, or else the largest piece (the first of equals). The builders grow the main piece this picks. `_sc` isn't read: the part
/// list's index has what it held.
pub fn path_network(d: &Arc<Design>, s: &DesignState) -> Result<PathNetworkResult, SohError> {
    let g = path_graph(d, s)?;
    let mut parent: Vec<usize> = (0..g.nodes.len()).collect();
    for sg in g.segments.iter() {
        let from = root_of(&mut parent, sg.a as usize);
        parent[from] = root_of(&mut parent, sg.b as usize);
    }
    let m = obstruction_model(d, s)?;
    let mut roots: JsMap<usize, (Vec<u32>, Vec<u32>)> = JsMap::new();
    for (i, _) in g.nodes.iter().enumerate().filter(|(_, n)| !n.segments.is_empty()) {
        roots.get_or_set(root_of(&mut parent, i), Default::default).0.push(i as u32);
    }
    for (i, sg) in g.segments.iter().enumerate() {
        if let Some(r) = roots.get_mut(&root_of(&mut parent, sg.a as usize)) {
            r.1.push(i as u32);
        }
    }
    let mut piece_of = vec![-1; g.nodes.len()];
    let mut pieces: Vec<Piece> = vec![];
    for (nodes, segments) in roots.values() {
        // A piece's id is its place, not a part's.
        let id = pieces.len();
        nodes.iter().for_each(|n| piece_of[*n as usize] = id as i32);
        let of = || segments.iter().map(|i| &g.segments[*i as usize]);
        // A hull exit is a walk or ladder path's end outside the hull (ClosestHullExitNode, OpenShoresMain@5972fc2
        // src/lib/data/designs/auscparts.cpp:7565).
        let path_nodes: HashSet<usize> = of().filter(|sg| d.parts.held(sg.part_id).is_none_or(|p| p.ty != LIFT)).flat_map(|sg| [sg.a as usize, sg.b as usize]).collect();
        let mut exits = vec![];
        for n in nodes.iter().filter(|n| path_nodes.contains(&(**n as usize))) {
            if !guarded(|| is_inside_hull(&m, &g.nodes[*n as usize].at), true)? {
                exits.push(*n);
            }
        }
        pieces.push(Piece { id: PartId(id as u16), nodes: nodes.clone(), segments: segments.clone(), parts: once_each(of().map(|sg| sg.part_id)), exits });
    }
    // A ship with no landing gear and a transporter is boarded by transporter, so the main network
    // is where its transporters are: the piece holding the most transporters' nearest nodes (ClosestPathNode from the operator's place, as for a station), the
    // larger piece on a tie.
    let mut by_piece: Vec<Vec<PartId>> = vec![vec![]; pieces.len()];
    if !has(d, &[LANDING_GEAR]) {
        for t in live_of(d, &TRANSPORTERS) {
            let Some(loc) = operator_loc(t)?.filter(|l| l.iter().all(|x| x.is_finite())) else { continue };
            if let Some(piece) = place_node(d, &g, &loc, s)?.and_then(|n| usize::try_from(piece_of[n]).ok()) {
                by_piece[piece].push(t.id);
            }
        }
    }
    let size = |p: &Piece| p.nodes.len();
    let held = |p: &Piece| by_piece[usize::from(p.id.0)].len();
    let by_transporter = by_piece.iter().any(|ids| !ids.is_empty());
    let main = if by_transporter {
        first_best(pieces.iter(), |b, a| (held(b), size(b)) > (held(a), size(a)))
    } else {
        first_best(pieces.iter().filter(|p| !p.exits.is_empty()), |b, a| size(b) > size(a)).or_else(|| first_best(pieces.iter(), |b, a| size(b) > size(a)))
    };
    let main = main.map(|p| usize::from(p.id.0));
    let main_transporters = main.filter(|_| by_transporter).map_or_else(Vec::new, |m| by_piece[m].clone());
    Ok(PathNetworkResult { state: *s, g, piece_of, pieces, main: main.map_or(-1.0, |m| m as f64), main_transporters })
}

impl PathNetworkResult {
    fn main_piece(&self) -> Option<&Piece> {
        if self.main < 0.0 { None } else { self.pieces.get(self.main as usize) }
    }

    fn piece_at(&self, node: usize) -> Option<&Piece> {
        self.pieces.get(usize::try_from(self.piece_of[node]).ok()?)
    }

    fn on_main(&self, node: Option<usize>) -> bool {
        self.main >= 0.0 && node.is_some_and(|n| f64::from(self.piece_of[n]) == self.main)
    }

    fn node_at(&self, node: u32) -> Vec3 {
        self.g.nodes[node as usize].at
    }

    fn ats(&self, nodes: &[u32]) -> Vec<Vec3> {
        nodes.iter().map(|n| self.node_at(*n)).collect()
    }
}

// ------------------------------------------------------------------ a route, explained

/// The door or gear state a switched-off path's part is in, in words.
fn state_words(d: &Design, part: PartId, s: &DesignState) -> Result<&'static str, SohError> {
    let p = d.parts.held(part);
    if let Some(p) = p.filter(|p| p.ty == LANDING_GEAR) {
        let st = guarded(|| gear_state_in(p, s), GEAR_EXTENDED)?;
        return Ok(if matches!(st, GEAR_EXTENDED | GEAR_STUCK_EXTENDED) { "the gear down" } else { "the gear up" });
    }
    Ok(match p.map_or(Ok(DOOR_OPEN), |p| guarded(|| door_state_in(p, s), DOOR_OPEN))? {
        DOOR_LOCKED_CLOSED | DOOR_LOCKED_OPEN => "the doors locked",
        DOOR_CLOSED => "the doors closed",
        _ => "the doors open",
    })
}

/// How an NPC gets from `from` to `to` in state `s` (default flight), explained: route(d, from, to, s)'s own `ok` and `points`, a leg per point naming the
/// path part (or stage) route appended it by, recorded inside route's steps, and, when it fails, the step route gave up at (AuScParts::Route,
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7398-7563):
/// - no path end in a clear straight line from the start or the target (ClosestPathNode): the 4 nearest nodes with usable segments and what blocks the line to
///   each;
/// - no walk or ladder path end outside the hull (ClosestHullExitNode, 7320);
/// - no way over the network (RouteToNode, 7403): the pieces (path_network) of the two ends, the nearest pair of nodes between them (the first in node order on
///   a tie), the paths skipped in `s` with an end on each piece (tied to gear not in its state, or to a locked door the crew can't unlock: RouteToNode's skip
///   test, 7403-7445), and the lift stops AuScLift::Finalize drops (13023-13110) on a lift with a segment on either piece or with a node of either piece inside
///   its room void at a stop. On a route into or out of the ship the text names the hull exit, since the network walk runs to or from it (7203, 7259).
///
/// `text` gives the facts one sentence each, distances in meters.
pub fn explain_route(d: &Arc<Design>, from: &Vec3, to: &Vec3, s: Option<&DesignState>) -> Result<RouteExplanation, SohError> {
    let s = s.unwrap_or(flight_state());
    let mut trace = new_route_trace();
    let r = route(d, from, to, s, Some(&mut trace))?;
    let g = path_graph(d, s)?;
    let mut legs = vec![];
    let mut prev = *from;
    for (p, step) in r.points.iter().zip(&trace.steps) {
        let (kind, part_id) = match step {
            RouteTraceStep::Seg { seg } => {
                let sg = &g.segments[*seg as usize];
                let lift = d.parts.held(sg.part_id).is_some_and(|p| p.ty == LIFT);
                (if sg.ladder { RouteLegKind::Ladder } else if lift { RouteLegKind::Lift } else { RouteLegKind::Walk }, Some(sg.part_id))
            }
            // Each stage is a kind of leg, by the same name.
            RouteTraceStep::Stage { stage } => (RouteLegKind::from_name(stage.name()).unwrap_or(RouteLegKind::Direct), None),
        };
        legs.push(RouteLeg { from: prev, to: *p, kind, part_id, length_ft: distance(&prev, p), climb_ft: p[2] - prev[2] });
        prev = *p;
    }
    let (from_inside, to_inside) = match (trace.from_inside, trace.to_inside) {
        (Some(a), Some(b)) => (a, b),
        // The straight line wasn't blocked, so route didn't ask: ask as it would have (insideObstruction).
        _ => {
            let m = obstruction_model(d, s)?;
            let inside = |p: &Vec3| m.solids.iter().any(|x| is_inside_silhouette(&x.silhouette, p));
            (inside(from), inside(to))
        }
    };
    let failure = if r.ok { None } else { route_failure(d, s, &g, &trace, from, to)? };
    Ok(RouteExplanation { ok: r.ok, points: r.points, legs, from_inside, to_inside, from_node: trace.from_node, to_node: trace.to_node, failure })
}

fn route_failure(d: &Arc<Design>, s: &DesignState, g: &PathGraph, trace: &RouteTrace, from: &Vec3, to: &Vec3) -> Result<Option<RouteFailure>, SohError> {
    let (end, p, word) = match trace.failed {
        Some(RouteTraceFailed::FromEnd) => (RouteFailureEnd::From, from, "start"),
        Some(RouteTraceFailed::ToEnd) => (RouteFailureEnd::To, to, "target"),
        Some(RouteTraceFailed::HullExit) => {
            let way = if trace.from_inside == Some(true) { "out to the target" } else { "in from the start" };
            return Ok(Some(RouteFailure::NoHullExit { text: format!("No walk path leads outside the hull, so there is no way {way}.") }));
        }
        Some(RouteTraceFailed::Network) => return separate_pieces(d, s, g, trace),
        None => return Ok(None),
    };
    let mut near: Vec<(f64, u32, Vec3)> = g.nodes.iter().enumerate().filter(|(_, n)| !n.segments.is_empty()).map(|(i, n)| (distance(p, &n.at), i as u32, n.at)).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut tried = vec![];
    for (_, node, at) in near.into_iter().take(4) {
        tried.push(RouteFailureTried { node, at, blocked_by: guarded(|| path_blocker(d, p, &at, s), None)? });
    }
    Ok(Some(RouteFailure::NoPathEndInSight { end, tried, text: format!("No walk path end is in a clear straight line from the {word}.") }))
}

fn separate_pieces(d: &Arc<Design>, s: &DesignState, g: &PathGraph, trace: &RouteTrace) -> Result<Option<RouteFailure>, SohError> {
    let (Some(from_node), Some(to_node)) = (trace.from_node, trace.to_node) else { return Ok(None) };
    let net = path_network(d, s)?;
    // A node on no usable segment is a piece of its own here.
    let side = |node: u32| {
        let piece = net.piece_at(node as usize);
        (piece.map_or_else(|| vec![node], |p| p.nodes.clone()), piece.map_or(&[][..], |p| &p.parts[..]))
    };
    let ((a_nodes, a_parts), (b_nodes, b_parts)) = (side(from_node), side(to_node));
    let Some(gap) = first_nearest(g, &a_nodes, &b_nodes) else { return Ok(None) };
    let (a_set, b_set): (HashSet<u32>, HashSet<u32>) = (a_nodes.iter().copied().collect(), b_nodes.iter().copied().collect());
    let joins = |a: u32, b: u32| a_set.contains(&a) && b_set.contains(&b);
    let switched: Vec<_> = skipped_paths(d, s)?.into_iter().filter(|x| joins(x.a, x.b) || joins(x.b, x.a)).collect();
    // A dropped stop's lift counts when it has a segment on either piece, or when a node of either piece is inside its room void at one of its stops.
    // AuScLift::Finalize (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:13398-13407) builds segments only between stops it linked (13358-13395), so a
    // lift with fewer than two linked stops has none; its stops are still where the pieces' paths end.
    let ats: Vec<Vec3> = a_nodes.iter().chain(&b_nodes).map(|n| g.nodes[*n as usize].at).collect();
    let mut dropped_stops = vec![];
    for x in lift_stops(d)?.into_iter().filter(|x| !x.linked) {
        let reached = a_parts.contains(&x.lift_id)
            || b_parts.contains(&x.lift_id)
            || match d.parts.held(x.lift_id) {
                Some(lift) => lift_meshes(lift)?.iter().any(|f| f.faces() > 0 && ats.iter().any(|at| is_inside_stored_faces(f, at))),
                None => false,
            };
        if reached {
            dropped_stops.push(x);
        }
    }
    // On a route into or out of the ship the game walks the network between one end and the hull exit nearest the other (AuScParts::Route,
    // OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7448, 7504), so that exit is what the network doesn't reach.
    let ends = match (trace.from_inside, trace.to_inside) {
        (Some(true), Some(false)) => "The start and the hull exit nearest the target",
        (Some(false), Some(true)) => "The hull exit nearest the start and the target",
        _ => "The start and the target",
    };
    let mut text = vec![format!("{ends} are on separate parts of the walk-path network. The nearest gap between them is {}.", meters(gap.length_ft))];
    // The switched-off paths, grouped by the state that switches them off, in the order they first come.
    let mut by_words: JsMap<&str, Vec<PartId>> = JsMap::new();
    for x in &switched {
        let ids = by_words.get_or_set(state_words(d, x.tied_to.part_id, s)?, Vec::new);
        if !ids.contains(&x.part_id) {
            ids.push(x.part_id);
        }
    }
    for (w, ids) in by_words.iter() {
        text.push(match &ids[..] {
            [id] => format!("Path {id} would join them, but it is switched off with {w}."),
            _ => format!("Paths {} would join them, but they are switched off with {w}.", some_ids(ids, usize::MAX)),
        });
    }
    for x in &dropped_stops {
        let why = if x.reason == Some(LiftStopReason::NoDoor) { "no door is named after it" } else { "no path tied to its door's Open state ends in the lift" };
        text.push(format!("Lift {} stop \"{}\" is dropped by the game: {why}.", x.lift_id, x.stop));
    }
    Ok(Some(RouteFailure::SeparatePieces {
        from_piece: f64::from(net.piece_of[from_node as usize]),
        to_piece: f64::from(net.piece_of[to_node as usize]),
        gap,
        switched_off: switched
            .iter()
            .map(|x| RouteFailureSwitchedOff { part_id: x.part_id, tied_to: RouteFailureSwitchedOffTiedTo { part_id: x.tied_to.part_id, state: x.tied_to.state } })
            .collect(),
        dropped_stops,
        text: text.join(" "),
    }))
}

/// The nearest pair of nodes, one from each list, the first in node order on a tie. Both lists rise.
fn first_nearest(g: &PathGraph, a: &[u32], b: &[u32]) -> Option<RouteFailureGap> {
    let mut best: Option<RouteFailureGap> = None;
    for i in a {
        let from = g.nodes[*i as usize].at;
        for j in b {
            let to = g.nodes[*j as usize].at;
            let length_ft = distance(&from, &to);
            if best.as_ref().is_none_or(|b| length_ft < b.length_ft) {
                best = Some(RouteFailureGap { a: from, b: to, length_ft });
            }
        }
    }
    best
}

// ------------------------------------------------------------------ the checks

struct Ctx<'d> {
    sc: Scene<'d>,
    /// Flight first, then landed when the design has landing gear: the state hull exits must be reachable in is the last.
    nets: Vec<Net>,
    out: Vec<Problem>,
}

const ROUTE_RULE: &str = "NPCs walk in a straight line to the nearest walk-path node they can see, follow the joined-up path network, then walk straight to \
                          where they are going.";

impl Ctx<'_> {
    fn add(&mut self, id: &str, severity: Severity, title: String, detail: String, fix: impl Into<String>, parts: &[PartId], points: Vec<Vec3>) {
        self.out.push(told(id, severity, title, detail, fix, &once_each(parts.iter().copied()), points));
    }

    /// The rooms (by name) holding a piece's nodes, in order of how many they hold.
    fn pieces_rooms(&self, net: &Net, piece: &Piece) -> Result<Vec<String>, SohError> {
        let mut count: JsMap<&str, usize> = JsMap::new();
        for n in &piece.nodes {
            if let Some(r) = self.sc.room_at(&net.node_at(*n), &net.state)? {
                *count.get_or_set(&r.name, || 0) += 1;
            }
        }
        let mut all: Vec<(&str, usize)> = count.iter().map(|(n, c)| (*n, *c)).collect();
        all.sort_by_key(|a| std::cmp::Reverse(a.1));
        Ok(all.into_iter().map(|x| x.0.to_owned()).collect())
    }

    /// The first dropped lift stop that touches a piece: the stop's door has a path through it with a node on the piece.
    fn drop_touching(&self, net: &Net, piece: &Piece) -> Option<&LiftStop> {
        self.sc.lift_stops.iter().filter(|st| !st.linked).find(|st| {
            let Some(door) = self.sc.doors.iter().find(|x| x.stop == st.stop) else { return false };
            let through: Vec<PartId> = self.sc.paths_through(door).map(|x| x.part.id).collect();
            let on = |sg: &u32| through.contains(&net.g.segments[*sg as usize].part_id);
            piece.segments.iter().any(on)
        })
    }

    /// " This piece was cut off where lift 631 skips its "Flight Deck" stop (...)." for the first drop touching the pieces, or ''.
    fn drop_sentence<'a>(&self, net: &Net, pieces: impl IntoIterator<Item = &'a Piece>, what: &str) -> String {
        pieces.into_iter().find_map(|p| self.drop_touching(net, p)).map_or_else(String::new, |x| {
            format!(" {what} was cut off where lift {} skips its \"{}\" stop (see the lift-stop-dropped warning).", x.lift_id, x.stop)
        })
    }

    fn network_split(&mut self) -> Result<(), SohError> {
        let mut seen: HashSet<Vec<PartId>> = HashSet::new();
        for (which, net) in self.nets.clone().iter().enumerate() {
            let Some(main) = net.main_piece() else { continue };
            for piece in net.pieces.iter().filter(|p| p.id != main.id) {
                let mut key = piece.parts.clone();
                key.sort_unstable();
                if !seen.insert(key) {
                    continue;
                }
                let rooms = self.pieces_rooms(net, piece)?;
                let more = if rooms.len() > 4 { format!(" and {} more rooms", rooms.len() - 4) } else { String::new() };
                let place = if rooms.is_empty() { "part of the ship".into() } else { list(&rooms[..rooms.len().min(4)]) + &more };
                let state = if which > 0 { " (landed)" } else { "" };
                let gap = first_nearest(&net.g, &piece.nodes, &main.nodes).map_or_else(String::new, |x| {
                    format!(" Its nearest node to the main network is {} ft from one, at {}.", f2(x.length_ft), at(&x.a))
                });
                let n = piece.parts.len();
                let ts = &net.main_transporters;
                // "transporter console 50 is", "transporter consoles 51 and 52 are", or each by its own kind when they differ.
                let kinds: Vec<String> = ts.iter().map(|id| self.sc.d.parts.held(*id).map_or_else(String::new, |p| kind_name(p.ty))).collect();
                let main_what = if let Some(kind) = kinds.first() {
                    let which = if ts.len() == 1 {
                        format!("{kind} {} is", ts[0])
                    } else if kinds.iter().all(|k| k == kind) {
                        format!("{kind}s {} are", some_ids(ts, usize::MAX))
                    } else {
                        format!("{} are", list(&ts.iter().zip(&kinds).map(|(id, k)| format!("{k} {id}")).collect::<Vec<_>>()))
                    };
                    format!("the piece {which} on (the ship has no landing gear, so crew arrive by transporter)")
                } else if main.exits.is_empty() {
                    "the largest network".into()
                } else {
                    "the network with the hull exit".into()
                };
                let count = if ts.is_empty() { String::new() } else { format!(" The path network is in {} separate pieces.", net.pieces.len()) };
                let cut_off = self.drop_sentence(net, [piece], "This piece");
                self.add(
                    "network-split",
                    Severity::Warning,
                    format!(
                        "Crew in {place} can't reach the rest of the ship{state}: {} there {} joined to the main network.",
                        count_of(n, "path"),
                        if n == 1 { "isn't" } else { "aren't" }
                    ),
                    format!(
                        "{ROUTE_RULE} Paths join only where their ends meet within 0.00001 ft. {} ({}) form{} a separate piece that doesn't join {main_what}, so \
                         crew on one can't walk to the other.{count}{gap}{cut_off}",
                        if n == 1 { "One path".into() } else { format!("These {n} paths") },
                        some_ids(&piece.parts, 8),
                        if n == 1 { "s" } else { "" }
                    ),
                    "Join the piece to the rest: make a path end meet another path end exactly (snap the ends together), or add a walk path between the two networks.",
                    &piece.parts,
                    spread(&net.ats(&piece.nodes), MAX_POINTS),
                );
            }
        }
        Ok(())
    }

    fn lift_drops(&mut self) -> Result<(), SohError> {
        let mut found = vec![];
        let sc = &self.sc;
        // Lift doors whose stop names match no stop of any lift: the game's own lift-door-no-stop check, and a likely typo.
        let strays: Vec<&DoorFacts> = sc.doors.iter().filter(|x| !x.stop.is_empty() && !sc.lift_stops.iter().any(|st| st.stop == x.stop)).collect();
        for st in sc.lift_stops.iter().filter(|st| !st.linked) {
            // A lift no stop of which has a path into the car is for players, who pick stops from its menu: that is no fault
            // (Drydock's rule since the interior; the original says it of every stop).
            if !sc.lift_stops.iter().any(|x| x.lift_id == st.lift_id && x.linked) {
                continue;
            }
            let Some(lift) = sc.d.parts.held(st.lift_id) else { continue };
            let place = lift_stop_names(lift).enumerate().filter(|(_, n)| String::from_utf16_lossy(n) == st.stop).last();
            let faces = place.and_then(|(i, _)| lift_meshes(lift).map(|m| m.get(i).cloned()).transpose()).transpose()?;
            let corners = || faces.iter().flat_map(|m| m.shape.pos.view().iter());
            let n = corners().count() as f64;
            let center: Option<Vec3> = (n > 0.0).then(|| std::array::from_fn(|k| corners().fold(0.0, |s, v| s + v[k]) / n));
            let (id, stop) = (st.lift_id, &st.stop);
            let title = format!("Lift {id} skips its \"{stop}\" stop, so crew can't use the lift to or from there.");
            if st.reason == Some(LiftStopReason::NoDoor) {
                let stray = match strays.len() {
                    0 => String::new(),
                    n => format!(
                        " Door{} {} {} that match{} no lift stop (the game reports this too): is one of them meant to be this stop?",
                        s_of(n),
                        list(&strays.iter().map(|x| format!("{} (\"{}\")", x.part.id, x.stop)).collect::<Vec<_>>()),
                        if n == 1 { "has a stop name" } else { "have stop names" },
                        if n == 1 { "es" } else { "" }
                    ),
                };
                found.push((
                    title,
                    format!(
                        "When it finalizes, the game links a lift stop only when a door is named after it, and drops any other stop without a warning. No door is \
                         named \"{stop}\".{stray}"
                    ),
                    format!("Set the stop name of the door at the \"{stop}\" stop to \"{stop}\" exactly, or remove the stop from lift {id}."),
                    [id].into_iter().chain(strays.iter().map(|x| x.part.id)).collect::<Vec<_>>(),
                    center.into_iter().chain(strays.iter().flat_map(|x| door_marks(x))).collect::<Vec<_>>(),
                ));
                continue;
            }
            // no-open-path-into-lift: the first door named after the stop (AuScLift::Finalize's choice), and the paths that do end inside the lift at the stop.
            let Some(door) = sc.doors.iter().find(|x| x.stop == *stop) else { continue };
            let ends_in = |e: &Vec3| faces.as_ref().is_some_and(|f| f.faces() > 0 && is_inside_stored_faces(f, e));
            let into: Vec<&PathLine> = sc.paths.iter().filter(|x| ends_in(&x.a) || ends_in(&x.b)).collect();
            let tie_text = |x: &PathLine| {
                let t = &x.tie;
                if t.part == PartId(0) {
                    return "isn't tied to anything".into();
                }
                let other = sc.d.parts.held(t.part);
                let what = other.map_or_else(|| format!("part {}, which is missing", t.part), |p| format!("{} {}", kind_name(p.ty), t.part));
                let state = match (other.is_some_and(|p| p.ty == DOOR), t.state) {
                    (true, DOOR_OPEN) => "'s Open state".into(),
                    (true, DOOR_CLOSED) => "'s Closed state".into(),
                    (true, state) => format!(" in state {state}"),
                    (false, StateId(0)) => String::new(),
                    (false, state) => format!(" (state {state})"),
                };
                format!("is tied to {what}{state}")
            };
            let own = door.part.id;
            let named = |word: &str| list(&into.iter().map(|x| format!("{word} {}", x.part.id)).collect::<Vec<_>>());
            let (why, fix) = if into.is_empty() {
                (
                    " No walk path ends inside the lift's room void at this stop.".into(),
                    format!(
                        "Add a walk path from the room, through door {own}, ending inside the lift's room void at the \"{stop}\" stop, and tie it to door {own} in its \
                         Open state."
                    ),
                )
            } else {
                (
                    format!(
                        " {} {} inside the lift at this stop, but {}, not to door {own}'s Open state.",
                        named("Walk path"),
                        if into.len() == 1 { "ends" } else { "end" },
                        list(&into.iter().map(|x| format!("path {} {}", x.part.id, tie_text(x))).collect::<Vec<_>>())
                    ),
                    format!("Tie {} to door {own} in its Open state (associated part {own}, state Open).", named("walk path")),
                )
            };
            let inside = into.iter().flat_map(|x| [x.a, x.b]).filter(ends_in);
            found.push((
                title,
                format!(
                    "When it finalizes, the game links a lift stop only when a walk path tied to the stop's door's Open state ends inside the lift at that stop, and \
                     drops any other stop without a warning. The stop's door is door {own}.{why}"
                ),
                fix,
                [id, own].into_iter().chain(into.iter().map(|x| x.part.id)).collect(),
                center.into_iter().chain(door_marks(door)).chain(inside).collect(),
            ));
        }
        for (title, detail, fix, parts, points) in found {
            self.add("lift-stop-dropped", Severity::Warning, title, detail, fix, &parts, points);
        }
        Ok(())
    }

    fn through_solid(&mut self) -> Result<(), SohError> {
        let d = self.sc.d;
        let mut done: HashSet<PartId> = HashSet::new();
        let gaps = void_gap_ranges(d)?;
        // Gear changes the obstruction: landed, recheck the paths near some landing gear and those usable only then.
        let mut corners = vec![];
        for p in live_of(d, &[LANDING_GEAR]) {
            if let Some(b) = guarded(|| decode_state_meshes(p), None)? {
                corners.extend(b.meshes.iter().filter_map(|m| box_of(m.mesh.shape.pos.view().iter())).flat_map(|b| [b.min, b.max]));
            }
        }
        let gear = box_of(&corners);
        let by_gear = |e: &Vec3| gear.as_ref().is_some_and(|b| (0..3).all(|k| e[k] >= b.min[k] - 4.0 && e[k] <= b.max[k] + 4.0));
        let nets = self.nets.clone();
        let in_flight: HashSet<PartId> = nets[0].g.segments.iter().map(|sg| sg.part_id).collect();
        for (which, net) in nets.iter().enumerate() {
            for sg in net.g.segments.iter() {
                let Some(part) = d.parts.held(sg.part_id).filter(|p| p.ty == PATH_WALK && !done.contains(&p.id)) else { continue };
                let Some([a, b]) = path_segment_ends(part)? else { continue };
                if which > 0 && in_flight.contains(&part.id) && !by_gear(&a) && !by_gear(&b) {
                    continue;
                }
                let Some(blk) = blocked_on(d, part.id, &a, &b, &net.state, &gaps)? else { continue };
                done.insert(part.id);
                let what = format!("{} {}", kind_name(blk.part.ty), blk.part.id);
                let state = if self.sc.has_gear { format!(" ({})", net.name) } else { String::new() };
                let (id, place) = (part.id, at(&blk.at));
                let hull = if blk.part.ty == HULL { " (where no void carves out walkable space)" } else { "" };
                self.add(
                    "path-through-solid",
                    Severity::Warning,
                    format!("Walk path {id} runs into {what} at {place}{state}: crew walking it bump into it and stop."),
                    format!(
                        "Crew follow walk paths in straight lines, and the game only checks a path's ends, not the line between them. Walking from one end of path {id} to \
                         the other, the way is blocked at {place} by {what}{hull}."
                    ),
                    "Move the path, or its ends, so the straight line between them stays inside voids and clear of barriers; or split it into two paths that go around the \
                     obstacle. Where a hull is in the way, a room void over the place opens it; cutting the hull back may not, as the game blocks up to about 2 ft \
                     beyond what is seen.",
                    &[id, blk.part.id],
                    vec![blk.at, a, b],
                );
            }
        }
        Ok(())
    }

    fn targets(&mut self) -> Result<(), SohError> {
        let net = self.nets[0].clone();
        if net.main < 0.0 {
            return Ok(()); // no paths at all: the game's own no-paths warning
        }
        let d = self.sc.d;
        // The game seats some crew with no path node (crew_reach.rs): a berth's occupant close enough to its station sits down where it starts, and one with a
        // clear straight line walks it. Their station needs no node, and nor does their berth: they start there, and the same straight line leads back.
        let reach = crew_reach(d)?;
        let seated: HashSet<PartId> = reach.berths.iter().filter(|b| matches!(b.how, Some(ReachHow::Berth | ReachHow::Line))).map(|b| b.berth).collect();
        // By the target's kind and the piece its nearest node is on: None with no node in sight, -1 for a node on no piece.
        let mut groups: JsMap<(TargetKind, Option<i32>), Vec<Target>> = JsMap::new();
        for t in targets_of(d)? {
            let skip = match t.kind {
                TargetKind::Station => reach.stations.has(&t.part.id),
                TargetKind::Berth => seated.contains(&t.part.id),
                TargetKind::Post => false,
            };
            if skip {
                continue;
            }
            let node = place_node(d, &net.g, &t.loc, &net.state)?;
            if !net.on_main(node) {
                groups.get_or_set((t.kind, node.map(|n| net.piece_of[n])), Vec::new).push(t);
            }
        }
        for ((kind, piece), ts) in groups.iter() {
            let (id, word) = match kind {
                TargetKind::Station => ("station-unreachable", "station"),
                TargetKind::Berth => ("berth-unreachable", "berth"),
                TargetKind::Post => ("post-unreachable", "post"),
            };
            let mut rooms: Vec<String> = vec![];
            for t in ts {
                if let Some(r) = self.sc.room_at(&t.loc, &net.state)?.filter(|r| !rooms.contains(&r.name)) {
                    rooms.push(r.name.clone());
                }
            }
            let more = if rooms.len() > 6 { " and more" } else { "" };
            let place = if rooms.is_empty() { String::new() } else { format!(" in {}{more}", list(&rooms[..rooms.len().min(6)])) };
            let n = ts.len();
            let names: Vec<String> = ts.iter().take(8).map(|t| format!("{} {}", kind_name(t.part.ty), t.part.id)).collect();
            let named = list(&names) + if n > 8 { ", ..." } else { "" };
            let which = if n == 1 { named.clone() } else { format!("{n} {word}s") };
            // For a station: why no crew get there without paths either (crew_reach.rs).
            let seat = if *kind == TargetKind::Station {
                " No crew member starts close enough to sit down there, or has a clear straight line to it from their berth."
            } else {
                ""
            };
            let (it, each) = if n == 1 { ("it", "it") } else { ("them", "each of them") };
            let (title, detail, fix) = match piece {
                None => (
                    format!("Crew can't reach {which}{place}: no walk-path node is in sight of {it}."),
                    format!(
                        "{ROUTE_RULE} No walk-path node is in sight of {named}: every one is hidden behind a wall, a barrier or furniture, so the game finds no way there (in \
                         flight, with every door open).{seat}"
                    ),
                    format!("Add a walk-path node with a clear straight line to {each}, joined to the rest of the network."),
                ),
                Some(piece) => {
                    // A node of only skipped paths (tied to landing gear in its other state, say) belongs to no piece.
                    let piece = usize::try_from(*piece).ok().and_then(|i| net.pieces.get(i));
                    let on = piece.map_or_else(
                        || "the end of a path that can’t be used in flight (it is tied to the landing gear or a locked door), so it joins nothing".into(),
                        |p| format!("on a piece of the path network ({}: {}) that doesn't join the main network", count_of(p.parts.len(), "path"), some_ids(&p.parts, 6)),
                    );
                    (
                        format!("Crew can't reach {which}{place}: the nearest walk path there isn't joined to the rest of the ship."),
                        format!(
                            "{ROUTE_RULE} The nearest node in sight of {named} is {on}, so crew from the rest of the ship never get there (in flight).{}{seat}",
                            self.drop_sentence(&net, piece, "That piece")
                        ),
                        "Join that piece of the path network to the rest (see the network-split warning), or give each one a node in sight on the main network.".into(),
                    )
                }
            };
            let points: Vec<Vec3> = ts.iter().map(|t| t.loc).collect();
            self.add(id, Severity::Warning, title, detail, fix, &ts.iter().map(|t| t.part.id).collect::<Vec<_>>(), spread(&points, MAX_POINTS));
        }
        Ok(())
    }

    /// A ladder whose end 2 is lower than its end 1. The game's climber goes from end 1 to end 2: the designer makes a ladder with path.MakePath(m_Bottom, m_Top)
    /// (OpenShoresMain@5972fc2 src/lib/designer/commands/spacecraft/interiors/ddscladderpath.cpp:212-236), and AuScPathLadder::FindLadder builds the climber's up as
    /// unit(Loc2 - Loc1) (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:24636-24651). So end 1 is the bottom, and a ladder given top first climbs down. The
    /// game doesn't check this; it is a designer warning. A level ladder isn't flagged.
    fn ladder_direction(&mut self) {
        let down: Vec<Problem> = self
            .sc
            .paths
            .iter()
            .filter(|x| x.part.ty == PATH_LADDER && x.b[2] < x.a[2] - 1e-9)
            .map(|x| {
                told(
                    "ladder-points-down",
                    Severity::Warning,
                    "Ladder points down".into(),
                    format!(
                        "{} climbs from end 1 to end 2, and end 2 is lower (end 1 is {} ft up, end 2 is {} ft up), so crew climb it upside down.",
                        capital(&name_of(&x.part)),
                        f1(x.a[2]),
                        f1(x.b[2])
                    ),
                    "Swap the ladder's ends so end 1 is at the bottom.",
                    &[x.part.id],
                    vec![x.a, x.b],
                )
            })
            .collect();
        self.out.extend(down);
    }

    /// Walk paths that climb through a weightless room. Crew following a walk path only push themselves level (OpenShoresMain@5972fc2
    /// src/lib/atom/entities/actors/daperson.cpp:14822-14830, src/lib/atom/entities/actors/dasentient.cpp:4175) and nothing pulls them down there
    /// (OpenShoresMain@5972fc2 src/lib/atom/entities/base/daatom.cpp:4010-4016); on a ladder they do go up and down
    /// (OpenShoresMain@5972fc2 src/lib/atom/entities/actors/dasentient.cpp:4178-4193). A place that a room with gravity holds too isn't counted: which
    /// of the two the game takes there isn't fixed. One warning a ship.
    fn weightless_climbs(&mut self) {
        const STEPS: u32 = 32;
        let (zero, others): (Vec<&Arc<Part>>, Vec<&Arc<Part>>) = live_of(self.sc.d, &[ROOM_VOID]).into_iter().partition(|v| number_setting(v, "gravity") == Some(G_ZERO));
        if zero.is_empty() {
            return;
        }
        let within = |l: &[&Arc<Part>], q: &Vec3| l.iter().any(|v| matches!(&v.body, PartBody::List { mesh, .. } if is_inside_stored_faces(mesh, q)));
        let climbs = |x: &&PathLine| {
            let rise = (x.b[2] - x.a[2]).abs();
            if x.part.ty != PATH_WALK || rise <= WEIGHTLESS_CLIMB_FT {
                return false;
            }
            let n = (0..STEPS).map(|i| lerp(&x.a, &x.b, (f64::from(i) + 0.5) / f64::from(STEPS))).filter(|q| within(&zero, q) && !within(&others, q)).count();
            rise * n as f64 / f64::from(STEPS) > WEIGHTLESS_CLIMB_FT
        };
        let found: Vec<&PathLine> = self.sc.paths.iter().filter(climbs).collect();
        if found.is_empty() {
            return;
        }
        let ids: Vec<PartId> = found.iter().map(|x| x.part.id).collect();
        let points: Vec<Vec3> = found.iter().map(|x| mid(&x.a, &x.b)).collect();
        let (title, they) = match ids.len() {
            1 => (format!("Crew can't follow walk path {} through a weightless room.", ids[0]), "It climbs"),
            n => (format!("Crew can't follow {n} walk paths through weightless rooms."), "They climb"),
        };
        self.add(
            "weightless-climb",
            Severity::Warning,
            title,
            format!("{they} more than {} ft where there is no gravity ({}). Crew on a walk path only push themselves level, so they float there and never get up or down. On a ladder they do.", f1(WEIGHTLESS_CLIMB_FT), some_ids(&ids, 6)),
            "Lay a ladder path over the full height in place of the walk path, with both ends in rooms that have gravity, or give the room gravity.",
            &ids,
            spread(&points, MAX_POINTS),
        );
    }

    /// exit-unreachable, or no-walk-exit on a ship with no landing gear and no transporter.
    fn no_exit(&mut self, title: String, detail: String, fix: &str, parts: &[PartId], points: &[Vec3]) {
        let points = spread(points, MAX_POINTS);
        if self.sc.has_gear {
            self.add("exit-unreachable", Severity::Warning, title, detail, fix, parts, points);
        } else {
            let detail = format!("{detail} The ship has no landing gear and no transporter, so the only way off is by vehicle or docking.");
            self.add("no-walk-exit", Severity::Note, title, detail, fix, parts, points);
        }
    }

    fn exits(&mut self) {
        let has_gear = self.sc.has_gear;
        let landed = if has_gear { " when landed" } else { "" };
        // A ship without landing gear is usually boarded by transporter (larger ships are designed for it; the owner, 2026-11-22): with a transporter station or
        // console, walking off doesn't matter; without one, it is advice.
        if !has_gear && has(self.sc.d, &TRANSPORTERS) {
            return;
        }
        let nets = self.nets.clone();
        let Some((net, others)) = nets.split_last() else { return };
        if net.pieces.iter().all(|p| p.exits.is_empty()) {
            // Without any exit, there is nothing to reach. Say so when the ship plainly means to have one: a hull door, or a path out in another state.
            let other_state: Vec<Vec3> = others.iter().flat_map(|x| x.pieces.iter().flat_map(|p| x.ats(&p.exits))).collect();
            let hull_doors: Vec<&DoorFacts> = self.sc.doors.iter().filter(|x| matches!(x.access, DOOR_HULL | DOOR_HULL_LIFT)).collect();
            if other_state.is_empty() && hull_doors.is_empty() {
                return;
            }
            let outside: Vec<&PathLine> = self.sc.paths.iter().filter(|x| other_state.iter().any(|p| fuzzy_eq(p, &x.a) || fuzzy_eq(p, &x.b))).collect();
            let one = outside.len() == 1;
            let why = if outside.is_empty() {
                format!(
                    "The ship has {}, but no path goes out through {}.",
                    count_of(hull_doors.len(), "hull door"),
                    if hull_doors.len() == 1 { "it" } else { "them" }
                )
            } else {
                format!(
                    "{} {} out {} but can't be used{landed}: check what {} tied to.",
                    list(&outside.iter().map(|x| format!("Path {}", x.part.id)).collect::<Vec<_>>()),
                    if one { "leads" } else { "lead" },
                    if has_gear { "in flight" } else { "in another state" },
                    if one { "it is" } else { "they are" }
                )
            };
            let title = if has_gear {
                format!("No walk path leads out of the ship{landed}, so crew and passengers can't get off it.")
            } else {
                "No walk path leads out of the ship: crew and passengers can’t walk off it.".into()
            };
            let (fix, points): (_, Vec<Vec3>) = if outside.is_empty() {
                (
                    "Add a walk path from inside, through a hull door, to a point outside the hull (and a ladder or ramp down to the ground if needed).",
                    hull_doors.iter().flat_map(|x| door_marks(x)).collect(),
                )
            } else {
                (
                    "Tie the path out to the landing gear in its Extended state (or to nothing), so it can be used when landed.",
                    outside.iter().flat_map(|x| [x.a, x.b]).collect(),
                )
            };
            let parts: Vec<PartId> = outside.iter().map(|x| x.part.id).chain(hull_doors.iter().map(|x| x.part.id)).collect();
            self.no_exit(title, format!("NPCs leave a ship by walking to a walk or ladder path end outside the hull. {why}"), fix, &parts, &points);
            return;
        }
        for piece in net.pieces.iter().filter(|p| f64::from(p.id.0) != net.main && !p.exits.is_empty()) {
            let n = piece.exits.len();
            let ats = net.ats(&piece.exits);
            self.no_exit(
                format!("{} can't be reached from inside the ship{landed}.", count_of(n, "hull exit")),
                format!(
                    "NPCs leave a ship by walking to a walk or ladder path end outside the hull. The path end{} outside the hull at {} {} on a piece of the path network that \
                     doesn't join the main one, so crew can't leave that way.",
                    s_of(n),
                    list(&ats.iter().take(3).map(at).collect::<Vec<_>>()),
                    if n == 1 { "is" } else { "are" }
                ),
                "Join this piece of the network to the rest (see the network-split warning).",
                &piece.parts,
                &ats,
            );
        }
    }
}

/// A door's marks for the app: its opening and its switches.
fn door_marks(door: &DoorFacts) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = vec![];
    for p in door.info.iter().filter_map(|i| i.opening.as_ref()).map(|o| &o.middle).chain(&door.switches) {
        if !out.iter().any(|q| fuzzy_eq(q, p)) {
            out.push(*p);
        }
    }
    out
}

/// What path-through-solid finds on a path from a to b: where it is blocked, but for the stretches void-gap reports, and for one with an end inside
/// solid, which is the game's own path-end-blocked error, and what people of every height get over (interior/walker.rs).
fn blocked_on(d: &Arc<Design>, path: PartId, a: &Vec3, b: &Vec3, s: &DesignState, gaps: &GapRanges) -> Result<Option<PathBlock>, SohError> {
    if !path_ever_unobstructed(d, a)? || !path_ever_unobstructed(d, b)? {
        return Ok(None);
    }
    let hit = block_outside_gaps(d, a, b, s, gaps.get(&path).map_or(&[], |g| &g[..]))?;
    // The line is low, and people step up: what all of them get over stops nobody.
    Ok(if hit.is_some() && guarded(|| all_get_over(d, a, b, s), false)? { None } else { hit })
}

/// What a walk path runs into by the check path-through-solid, with the gear as `s` has it and the doors as the check takes them: the one rule for
/// everything that says whether crew get along a path.
pub fn runs_into(d: &Arc<Design>, path: &Arc<Part>, s: &DesignState) -> Result<Option<PathBlock>, SohError> {
    if path.ty != PATH_WALK {
        return Ok(None);
    }
    let Some([a, b]) = path_segment_ends(path)? else { return Ok(None) };
    blocked_on(d, path.id, &a, &b, &DesignState { gear: s.gear, ..*flight_state() }, &*void_gap_ranges(d)?)
}

/// The stretches of a path outside the void-gap ranges (fractions from a to b), each with at least this length in feet.
const MIN_PIECE_FT: f64 = 0.5;

/// The first place the walk from a to b (or back) is blocked, outside the stretches void-gap already reports on this path: one flaw, one warning (Task 9
/// ruling). With no gap the whole path is tested; otherwise each piece between the gaps is tested on its own (IsPathBlocked from the piece's start, 1 ft steps),
/// so a solid elsewhere on the path is still found.
fn block_outside_gaps(d: &Arc<Design>, a: &Vec3, b: &Vec3, s: &DesignState, gaps: &[[f64; 2]]) -> Result<Option<PathBlock>, SohError> {
    let test = |p: &Vec3, q: &Vec3| {
        let both = || Ok(match path_blocker(d, p, q, s)? {
            None => path_blocker(d, q, p, s)?,
            hit => hit,
        });
        guarded(both, None)
    };
    if gaps.is_empty() {
        return test(a, b);
    }
    let l = distance(a, b);
    let along = |t: f64| std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
    let mut sorted = gaps.to_vec();
    sorted.sort_by(|x, y| x[0].total_cmp(&y[0]));
    let mut from = 0.0;
    for [g0, g1] in sorted.into_iter().chain([[1.0, 1.0]]) {
        if g0 > from && (g0 - from) * l >= MIN_PIECE_FT {
            if let Some(hit) = test(&along(from), &along(g0))? {
                return Ok(Some(hit));
            }
        }
        from = js_max(from, g1);
    }
    Ok(None)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum TargetKind {
    Station,
    Berth,
    Post,
}

/// A place crew go to.
struct Target {
    kind: TargetKind,
    part: Arc<Part>,
    loc: Vec3,
}

/// The places crew have to get to. A turret without a gunner screen has none: turret-no-screen says so, and a path to it would mend nothing.
fn targets_of(d: &Design) -> Result<Vec<Target>, SohError> {
    let types: Vec<u8> = (STATION_COMMAND..=CONSOLE_TRANSPORTER).chain([STATION_DESIGNER, TURRET]).chain(BERTH_CAPT..=BERTH_TROOP).chain([TROOP_POST, CITIZEN_POST, LIVESTOCK_POST]).collect();
    let mut out = vec![];
    for p in live_of(d, &types).into_iter().filter(|p| p.ty != TURRET || !has_no_place(p)) {
        let (kind, loc) = match p.ty {
            // AuScBerth::BerthLocation: m_Face.FaceLocation() (18532)
            BERTH_CAPT..=BERTH_TROOP => (TargetKind::Berth, screen_center(p)),
            // GuardLoc: m_Face.FaceLocation() (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:8329)
            TROOP_POST | CITIZEN_POST | LIVESTOCK_POST => (TargetKind::Post, screen_center(p)),
            _ => (TargetKind::Station, operator_loc(p)?),
        };
        if let Some(loc) = loc.filter(|l| l.iter().all(|x| x.is_finite())) {
            out.push(Target { kind, part: p.clone(), loc });
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ rooms

/// Every node, by distance from the middle of a set of points, for `nearest` from those points.
struct NodesNear<'a> {
    g: &'a PathGraph,
    center: Vec3,
    /// The nodes by distance from the center, with those distances.
    order: Vec<(f64, u32)>,
}

impl<'a> NodesNear<'a> {
    fn of(g: &'a PathGraph, points: &[Vec3]) -> Self {
        let mut center = [0.0; 3];
        for p in points {
            for k in 0..3 {
                center[k] += p[k] / js_max(1.0, points.len() as f64);
            }
        }
        let mut order: Vec<(f64, u32)> = g.nodes.iter().enumerate().map(|(i, n)| (distance(&n.at, &center), i as u32)).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        NodesNear { g, center, order }
    }

    /// The `k` nearest nodes to `p`, nearest first. Nodes are walked out from the center, and the walk stops once a node can't be nearer than the k-th found
    /// (it is at least its distance from the center less p's distance from the center away), so the nodes are the full search's.
    fn nearest(&self, p: &Vec3, k: usize) -> Vec<u32> {
        let mut found: Vec<(f64, u32)> = Vec::with_capacity(k + 1);
        let lead = distance(p, &self.center);
        for (far, node) in &self.order {
            let last = if found.len() == k { found[k - 1].0 } else { f64::INFINITY };
            if found.len() == k && far - lead > last.sqrt() {
                break;
            }
            let dd = distance_2(&self.g.nodes[*node as usize].at, p);
            if found.len() == k && dd >= last {
                continue;
            }
            found.truncate(k - 1);
            let place = found.iter().rposition(|x| x.0 <= dd).map_or(0, |i| i + 1);
            found.insert(place, (dd, *node));
        }
        found.into_iter().map(|x| x.1).collect()
    }
}

fn distance_2(a: &Vec3, b: &Vec3) -> f64 {
    pow(a[0] - b[0], 2.0) + pow(a[1] - b[1], 2.0) + pow(a[2] - b[2], 2.0)
}

/// Per sample point of a room: the node it sees (nearest first among COVER_TRIES, then the room's others), or None.
type Coverage = Arc<Vec<(Vec3, Option<u32>)>>;

/// A coverage with what it was made from.
struct Covered {
    voids: Vec<Rev>,
    present: Vec<Rev>,
    nodes: Vec<Vec3>,
    samples: Vec<Vec<Vec3>>,
    /// The box of every move tried, and what a move in it depends on.
    lo: Vec3,
    hi: Vec3,
    deps: PathDeps,
    out: Coverage,
}

/// A room's coverage in a state: each of its voids' sample points (room_void_samples: a 2 ft grid at hip height, at most 200 per void) with the node it sees. A
/// point tries its COVER_TRIES nearest nodes, nearest first, as ClosestPathNode does (the first one not blocked is the one an NPC there walks to), then any node
/// already seen from another point of the room.
///
/// Kept while the room's voids, their samples and the graph's nodes are the same, and so is everything path_blocker reads in the box of every move tried
/// (path_deps): an edit away from the room keeps its coverage.
fn coverage(d: &Arc<Design>, voids: &[&Arc<Part>], net: &Net) -> Result<Coverage, SohError> {
    static KEPT: Kept<Arc<Covered>, (Rev, u64)> = Kept::new(2048);
    let s = &net.state;
    let (mut present, mut samples) = (vec![], vec![]);
    for v in voids {
        if room_void_present(d, v, s)? {
            present.push(v.rev);
            samples.push(room_void_samples(d, v, s)?.points);
        }
    }
    let all: Vec<Rev> = voids.iter().map(|v| v.rev).collect();
    let nodes: Vec<Vec3> = net.g.nodes.iter().map(|n| n.at).collect();
    let key = (all[0], state_key(s));
    if let Some(x) = KEPT.get(key, ALWAYS) {
        if x.voids == all && x.present == present && x.nodes == nodes && x.samples == samples && same_path_deps(&x.deps, &path_deps(d, s, &x.lo, &x.hi)?) {
            return Ok(x.out.clone());
        }
    }
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let mut grow = |p: &Vec3| {
        for k in 0..3 {
            if p[k] < lo[k] {
                lo[k] = p[k];
            }
            if p[k] > hi[k] {
                hi[k] = p[k];
            }
        }
    };
    // The voids' boxes too: room_void_present tests a corner of each void.
    for b in voids.iter().filter_map(|v| void_box(v)) {
        grow(&b.min);
        grow(&b.max);
    }
    let mut blocked = |p: &Vec3, n: u32| {
        let to = &nodes[n as usize];
        grow(p);
        grow(to);
        guarded(|| Ok(path_blocker_memo(d, p, to, s)?.is_some()), true)
    };
    let mut seen: Vec<u32> = vec![];
    let mut out = vec![];
    for points in &samples {
        let near = NodesNear::of(&net.g, points);
        for p in points {
            let tried = near.nearest(p, COVER_TRIES as usize);
            let mut node = None;
            for n in tried.iter().chain(seen.iter().filter(|n| !tried.contains(n))) {
                if !blocked(p, *n)? {
                    node = Some(*n);
                    break;
                }
            }
            seen.extend(node.filter(|n| !seen.contains(n)));
            out.push((*p, node));
        }
    }
    let out = Arc::new(out);
    if lo[0] <= hi[0] {
        let deps = path_deps(d, s, &lo, &hi)?;
        KEPT.put(key, ALWAYS, Arc::new(Covered { voids: all, present, nodes, samples, lo, hi, deps, out: out.clone() }));
    }
    Ok(out)
}

fn faces_of(p: &Part) -> Option<&Arc<Mesh>> {
    match &p.body {
        PartBody::List { mesh, .. } if mesh.faces() > 0 => Some(mesh),
        _ => None,
    }
}

fn void_box(v: &Part) -> Option<Bounds> {
    face_list_extents(faces_of(v)?)
}

/// The middle of a void's box.
fn void_middle(v: &Part) -> Vec3 {
    void_box(v).map_or([f64::NAN; 3], |b| mid(&b.min, &b.max))
}

/// Whether a room void counts in `s` at all: its tie, if any, holds (a corner is on its surface, so inside when it does).
pub fn room_void_present(d: &Arc<Design>, v: &Arc<Part>, s: &DesignState) -> Result<bool, SohError> {
    let Some(m) = faces_of(v).filter(|m| !m.corners(0).is_empty()) else { return Ok(false) };
    is_inside_void(d, v, m.shape.pos.view().at(m.corners(0).start), s)
}

/// Whether a void's faces reach past HULL_SIZE_LIMIT_FT on some axis: past the game's size bound.
pub fn past_bound(v: &Arc<Part>) -> bool {
    void_box(v).is_some_and(|e| (0..3).any(|a| !(e.min[a] >= -HULL_SIZE_LIMIT_FT && e.max[a] <= HULL_SIZE_LIMIT_FT)))
}

/// A room void's up: its gravity-up vector with artificial gravity (G_Artificial, OpenShoresMain@5972fc2 src/lib/util/audef.h:379), else straight up.
pub fn up_of(v: &Arc<Part>) -> Result<Vec3, SohError> {
    let up = match setting_of(v, "gravity_up") {
        Some(SettingValue::Vec3(g)) if number_setting(v, "gravity") == Some(1.0) => {
            let n = hypot3(g[0], g[1], g[2]);
            (n > 0.0 && n.is_finite()).then(|| g.map(|x| x / n))
        }
        _ => None,
    };
    Ok(up.unwrap_or([0.0, 0.0, 1.0]))
}

/// The type of the part a void is tied to.
fn tied_type(d: &Design, v: &Arc<Part>) -> Result<Option<u8>, SohError> {
    Ok(d.parts.held(tie_of(v)?.part).map(|p| p.ty))
}

impl Ctx<'_> {
    fn rooms(&mut self) -> Result<(), SohError> {
        let d = self.sc.d;
        let nets = self.nets.clone();
        if nets[0].main < 0.0 {
            return Ok(()); // no paths at all: the game's own no-paths warning
        }
        let mut found: Vec<Problem> = vec![];
        // The rooms left out for the way their down goes, told of once for the ship: it is nothing anybody can mend, and a turned room has many voids.
        let mut turned: Vec<String> = vec![];
        let places = targets_of(d)?;
        // Whether a room is one that nobody goes to: hardly room to stand, no path into it, no place in it. The game may still put a passenger
        // in one that is 2 ft or more each way (AuScRoomVoid::RandomVoidLocation, OpenShoresMain@063e763
        // src/lib/data/designs/auscparts.cpp:23965-23993), once in as many arrivals as the ship has room voids.
        let nook = |voids: &[&Arc<Part>], spots: usize, net: &Net| -> Result<bool, SohError> {
            if spots > NOOK_SPOTS {
                return Ok(false);
            }
            for p in self.sc.paths.iter().flat_map(|x| [&x.a, &x.b]).chain(places.iter().map(|t| &t.loc)) {
                for v in voids {
                    if is_inside_void(d, v, p, &net.state)? {
                        return Ok(false);
                    }
                }
            }
            Ok(true)
        };
        for (which, net) in nets.iter().enumerate() {
            for room in &self.sc.rooms {
                // In flight every room; landed only the voids that exist just then (tied to the landing gear). A void tied to a door is a doorway, where nobody
                // stays. Sampling is on a level grid at hip height above a floor straight down, so a void whose artificial gravity tilts its floor (Atlantis's
                // domes, on a curved deck) isn't sampled: its spots would be off the walkable floor.
                let mut in_state = vec![];
                for v in &room.voids {
                    let tied = tied_type(d, v)?;
                    if tied != Some(DOOR) && (which == 0 || tied == Some(LANDING_GEAR)) {
                        in_state.push(v);
                    }
                }
                let (past, inside): (Vec<_>, Vec<_>) = in_state.into_iter().partition(|v| past_bound(v));
                for v in past {
                    found.push(told(
                        "room-coverage-unchecked",
                        Severity::Note,
                        format!("Coverage not checked: {} reaches past the game's size limit.", name_of(v)),
                        format!(
                            "Room void {} reaches more than 800 m from the origin, past the game's size limit, so the game won't finalize the design until it fits, and \
                             its coverage wasn't sampled.",
                            v.id
                        ),
                        "Move or shrink the void (and the parts around it) so the design fits within 800 m of the origin.",
                        &[v.id],
                        vec![void_middle(v)],
                    ));
                }
                let mut voids: Vec<&Arc<Part>> = vec![];
                for v in inside {
                    let up = up_of(v)?;
                    if up[2] > TILTED_UP_Z {
                        voids.push(v);
                        continue;
                    }
                    if !turned.contains(&room.name) {
                        turned.push(room.name.clone());
                    }
                }
                if voids.is_empty() {
                    continue;
                }
                let cov = coverage(d, &voids, net)?;
                let total = cov.len();
                let state = if which > 0 { " (landed)" } else { "" };
                let name = &room.name;
                let ids: Vec<PartId> = voids.iter().map(|v| v.id).collect();
                let uncovered: Vec<Vec3> = cov.iter().filter(|x| x.1.is_none()).map(|x| x.0).collect();
                if let Some(first) = uncovered.first() {
                    let n = uncovered.len();
                    let all = n == total;
                    let nobody = all && nook(&voids, total, net)?;
                    let slight = nobody || !all && (n as f64) < UNSEEN_SHARE * total as f64;
                    let spots = if all { "any of the spots checked in the room".into() } else { format!("{} in the room, starting at {}", count_of(n, "spot"), at(first)) };
                    found.push(told(
                        "room-uncovered",
                        if slight { Severity::Note } else { Severity::Warning },
                        if nobody {
                            format!("No crew path is in sight of {name}, a space too small to be a room for crew.")
                        } else if all {
                            format!("Crew in {name} are stuck{state}: no walk-path node is in sight anywhere in the room.")
                        } else {
                            format!("Crew in parts of {name} are stuck{state}: {n} of {total} spots checked have no walk-path node in sight.")
                        },
                        format!(
                            "{ROUTE_RULE} Standing at hip height at {spots}, none of the {} nearest nodes can be seen in a straight line (walls, barriers or furniture are in \
                             the way), so an NPC there has no way out of the room. Spots were checked on a 2 ft grid, at most 200 per room void.",
                            COVER_TRIES as u32
                        ),
                        if all {
                            "Add a walk path into the room with a node that can be seen from everywhere NPCs stand, joined to the rest of the network."
                        } else {
                            "Add a node where it can be seen from the marked spots (a convex room needs one just inside each entrance), or move what blocks the view."
                        },
                        &ids,
                        spread(&uncovered, MAX_POINTS),
                    )
                    .weighing(if slight { Weight::Detail } else { Weight::Breaks }));
                }
                let dead: Vec<(Vec3, usize)> = cov.iter().filter_map(|x| Some((x.0, x.1? as usize))).filter(|x| !net.on_main(Some(x.1))).collect();
                if dead.is_empty() {
                    continue;
                }
                let nodes: JsSet<usize> = dead.iter().map(|x| x.1).collect();
                let on = nodes.iter().flat_map(|n| &net.g.nodes[*n].segments).map(|i| net.g.segments[*i as usize].part_id);
                let piece_parts = once_each(on);
                let one = piece_parts.len() == 1;
                let from = if dead.len() == total { "everywhere in the room".into() } else { format!("{} of {total} in the room", count_of(dead.len(), "spot")) };
                let paths = if piece_parts.is_empty() {
                    "a path that is unusable now, so it is not".into()
                } else {
                    let few = &piece_parts[..piece_parts.len().min(6)];
                    format!("path{} {}, which {}", s_of(piece_parts.len()), some_ids(few, 6), if one { "isn't" } else { "aren't" })
                };
                let ats: Vec<String> = nodes.iter().take(3).map(|n| at(&net.g.nodes[*n].at)).collect();
                found.push(told(
                    "room-node-dead-end",
                    Severity::Warning,
                    format!("Crew in {name} can't reach the rest of the ship{state}: the nearest walk-path node they can see isn't on the main network."),
                    format!(
                        "{ROUTE_RULE} From {from}, the nearest node in sight (at {}) is on {paths} joined to the main network: NPCs there walk to that node and get no \
                         further.{}",
                        list(&ats),
                        self.drop_sentence(net, nodes.iter().filter_map(|n| net.piece_at(*n)), "That piece")
                    ),
                    "Join that path to the rest of the network, or give the room a node on the main network that is nearer to where NPCs stand.",
                    &once_each(ids.iter().chain(&piece_parts).copied()),
                    spread(&dead.iter().map(|x| x.0).collect::<Vec<_>>(), MAX_POINTS),
                ));
            }
        }
        if !turned.is_empty() {
            let many = turned.len() > 4;
            let names = if many { format!("{} and {} more", turned[..3].join(", "), turned.len() - 3) } else { list(&turned) };
            // Without parts or places, which change whenever a room is made again: it stays the same finding from step to step.
            found.push(designer(
                "room-coverage-unchecked",
                Severity::Note,
                format!("Coverage not checked: {names} {} turned gravity.", if turned.len() == 1 { "has" } else { "have" }),
                format!(
                    "Down in {} isn't the ship's own, so the floors there aren't level. Coverage is sampled on a level grid at hip height above a floor straight below, \
                     which would put the spots off their walkable floor, so whether NPCs there can see a walk-path node wasn't checked.",
                    list(&turned)
                ),
                "Nothing to do unless NPCs get stuck there: check in game that a walk-path node can be seen from where they stand.".to_owned(),
                &[],
            ));
        }
        self.out.extend(found);
        Ok(())
    }

    /// room-no-crossing: per room, the nodes where paths through its doors end in it must be linked within the room.
    fn crossings(&mut self) -> Result<(), SohError> {
        let net = self.nets[0].clone();
        let (d, g) = (self.sc.d, &net.g);
        if net.main < 0.0 {
            return Ok(());
        }
        let node_at = |p: &Vec3| {
            let mut best = (f64::INFINITY, 0);
            for (i, n) in g.nodes.iter().enumerate() {
                let dd = distance_2(&n.at, p);
                if dd < best.0 {
                    best = (dd, i);
                }
            }
            (best.0 <= 3.0 * FUZZ * FUZZ).then_some(best.1)
        };
        let mut found = vec![];
        for room in &self.sc.rooms {
            let mut voids = vec![];
            for v in &room.voids {
                if tied_type(d, v)? != Some(DOOR) {
                    voids.push((v, void_box(v)));
                }
            }
            // A void holds nothing outside its box.
            let in_room = |p: &Vec3| -> Result<bool, SohError> {
                for (v, b) in &voids {
                    if b.is_some_and(|b| in_box(b, p, Some(1.0))) && is_inside_void(d, v, p, &net.state)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            };
            // Each door's in-room node: the end, inside the room, of a path through the door.
            let mut door_nodes: Vec<(&DoorFacts, usize)> = vec![];
            for door in self.sc.doors.iter().filter(|x| x.closable && !voids.is_empty()) {
                for e in self.sc.paths_through(door).flat_map(|x| [&x.a, &x.b]) {
                    if in_room(e)? {
                        if let Some(n) = node_at(e).filter(|n| !g.nodes[*n].segments.is_empty()) {
                            door_nodes.push((door, n));
                            break;
                        }
                    }
                }
            }
            if door_nodes.len() < 2 {
                continue;
            }
            // Pieces of the network using only the segments that lie in the room (both ends and the middle in its voids).
            let mut parent: Vec<usize> = (0..g.nodes.len()).collect();
            for sg in g.segments.iter() {
                let (a, b) = (g.nodes[sg.a as usize].at, g.nodes[sg.b as usize].at);
                if in_room(&a)? && in_room(&b)? && in_room(&lerp(&a, &b, 0.5))? {
                    let from = root_of(&mut parent, sg.a as usize);
                    parent[from] = root_of(&mut parent, sg.b as usize);
                }
            }
            let mut groups: JsMap<usize, Vec<PartId>> = JsMap::new();
            for (door, node) in &door_nodes {
                groups.get_or_set(root_of(&mut parent, *node), Vec::new).push(door.part.id);
            }
            // Joined the long way round, through other rooms, crew still get through.
            let pieces: HashSet<i32> = door_nodes.iter().map(|x| net.piece_of[x.1]).collect();
            if groups.len() < 2 || pieces.len() < 2 {
                continue;
            }
            let sets: Vec<&Vec<PartId>> = groups.values().collect();
            let doors_text = |ids: &[PartId]| list(&ids.iter().map(|id| format!("door {id}")).collect::<Vec<_>>());
            let ats: Vec<Vec3> = door_nodes.iter().map(|x| g.nodes[x.1].at).collect();
            let name = &room.name;
            let rest: Vec<PartId> = sets[1..].iter().flat_map(|x| x.iter().copied()).collect();
            found.push(told(
                "room-no-crossing",
                Severity::Warning,
                format!("Crew can't cross {name} from one door to another: no walk path across the room links {} with {}.", doors_text(sets[0]), doors_text(&rest)),
                format!(
                    "{ROUTE_RULE} The paths through the room's doors end in it at {}, but no path inside the room joins {} of door ends, and nothing else joins them either, so \
                     NPCs can't get from one side to the other. This is the most common reason NPCs can't get anywhere (the OpenShores wiki).",
                    list(&ats.iter().map(at).collect::<Vec<_>>()),
                    if sets.len() == 2 { "the two groups" } else { "these groups" }
                ),
                format!("Add a walk path across {name} that joins the ends of the door paths."),
                &once_each(voids.iter().map(|v| v.0.id).chain(door_nodes.iter().map(|x| x.0.part.id))),
                ats,
            ));
        }
        self.out.extend(found);
        Ok(())
    }

    // -------------------------------------------------------------- advice (notes)

    fn near_misses(&mut self) {
        let ends: Vec<(Vec3, PartId)> = self.sc.paths.iter().flat_map(|x| [(x.a, x.part.id), (x.b, x.part.id)]).collect();
        let cell = |p: &Vec3| p.map(|v| (v / NEAR_MISS_FT).floor() as i64);
        let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
        for (i, e) in ends.iter().enumerate() {
            grid.entry(cell(&e.0)).or_default().push(i);
        }
        let mut reported: HashSet<(PartId, PartId)> = HashSet::new();
        for (i, (p, part)) in ends.iter().enumerate() {
            let c = cell(p);
            for n in 0..27 {
                let k = [c[0].saturating_add(n / 9 - 1), c[1].saturating_add(n / 3 % 3 - 1), c[2].saturating_add(n % 3 - 1)];
                for (q, other) in grid.get(&k).into_iter().flatten().filter(|j| **j > i).map(|j| &ends[*j]) {
                    let dd = distance(q, p);
                    // An end that already joins the other path elsewhere (within FUZZ) is no miss.
                    if other == part || fuzzy_eq(q, p) || dd > NEAR_MISS_FT || ends.iter().any(|x| x.1 == *other && fuzzy_eq(&x.0, p)) {
                        continue;
                    }
                    if !reported.insert((*part.min(other), *part.max(other))) {
                        continue;
                    }
                    let gap = if dd < 0.005 { format!("{} in", to_fixed(dd * 12.0, 3)) } else { format!("{} ft", f2(dd)) };
                    self.out.push(told(
                        "path-near-miss",
                        Severity::Note,
                        format!("Walk paths {part} and {other} nearly meet but don't join: their ends are {gap} apart."),
                        format!(
                            "Path ends join into the network only when they are within 0.00001 ft of each other on every axis. These ends, at {} and {}, miss by {gap}, so NPCs \
                             can't walk from one path onto the other there. The game accepts this without a word.",
                            at(p),
                            at(q)
                        ),
                        "Snap the two ends together (give them exactly the same position).",
                        &[*part, *other],
                        vec![*p, *q],
                    ));
                }
            }
        }
    }

    fn headroom(&mut self) -> Result<(), SohError> {
        struct Low {
            p: Vec3,
            h: f64,
            path: PartId,
            void: PartId,
        }
        let (d, s) = (self.sc.d, flight_state());
        // Low points along walk paths, by room. Doorway voids (tied to a door) are skipped: a door frame is lower than the room by design.
        let mut by_room: JsMap<String, Vec<Low>> = JsMap::new();
        for x in self.sc.paths.iter().filter(|x| x.part.ty == PATH_WALK) {
            let l = distance(&x.a, &x.b);
            if l.is_nan() || l > max_move_ft() {
                continue; // an end past the game's size bound: not sampled (it would never end)
            }
            let n = js_max(1.0, (l / HEADROOM_STEP_FT).ceil());
            for k in 0..=n as u32 {
                let p = lerp(&x.a, &x.b, f64::from(k) / n);
                let Some(v) = void_containing(d, &p, s, Some(&[VoidKind::Room]), None)?.filter(|v| v.ty == ROOM_VOID) else { continue };
                if tied_type(d, &v)? == Some(DOOR) {
                    continue;
                }
                // Measured along the void's own up: a void with artificial gravity (a dome on a curved deck) may tilt it.
                let g = up_of(&v)?;
                let up = guarded(|| height_of_ceiling(d, &p, s, Some(&g)), 0.0)?;
                let down = guarded(|| height_above_floor(d, &p, s, Some(&g)), 0.0)?;
                let h = down + up;
                // A point on the void's surface (a path end on its face) measures nothing.
                if up > ON_SURFACE_FT && down > ON_SURFACE_FT && h < DOOR_MIN_HEIGHT_FT - 1e-6 {
                    let room = self.sc.room_of_void.get(&v.rev).map_or_else(|| format!("room void {}", v.id), |i| self.sc.rooms[*i].name.clone());
                    by_room.get_or_set(room, Vec::new).push(Low { p, h, path: x.part.id, void: v.id });
                }
            }
        }
        for (room, low) in by_room.iter() {
            let least = low.iter().fold(&low[0], |m, q| if q.h < m.h { q } else { m });
            let paths = once_each(low.iter().map(|q| q.path));
            let named: Vec<String> = paths.iter().take(6).map(|id| format!("walk path {id}")).collect();
            let limit = f1(DOOR_MIN_HEIGHT_FT);
            let under = if low.len() > 1 { format!(" (under {limit} ft at {} checked)", count_of(low.len(), "point")) } else { String::new() };
            self.out.push(told(
                "low-headroom",
                Severity::Note,
                format!("The ceiling in {room} is {} ft above the floor where crew walk.", f1(least.h)),
                format!(
                    "Along {}{}, the room void is {} ft from floor to ceiling at {}{under}. Nothing in the game stops a head at a ceiling, so people walk \
                     on with their eyes near it or in it.",
                    list(&named),
                    if paths.len() > 6 { " and more" } else { "" },
                    f1(least.h),
                    at(&least.p)
                ),
                "Raise the room's ceiling and its room void's top to 2 m (6.6 ft) over the floor or more, unless the room is meant for crawling.",
                &once_each(low.iter().map(|q| q.void).chain(paths.iter().copied())),
                spread(&low.iter().map(|q| q.p).collect::<Vec<_>>(), MAX_POINTS),
            ).by(least.h));
        }
        Ok(())
    }

    fn lift_backups(&mut self) {
        let net = self.nets[0].clone();
        let g = &net.g;
        let lifts = once_each(g.segments.iter().map(|sg| sg.part_id).filter(|id| self.sc.d.parts.held(*id).is_some_and(|p| p.ty == LIFT)));
        for id in lifts {
            let mut parent: Vec<usize> = (0..g.nodes.len()).collect();
            for sg in g.segments.iter().filter(|sg| sg.part_id != id) {
                let from = root_of(&mut parent, sg.a as usize);
                parent[from] = root_of(&mut parent, sg.b as usize);
            }
            let stop_nodes: JsSet<usize> = g.segments.iter().filter(|sg| sg.part_id == id).flat_map(|sg| [sg.a as usize, sg.b as usize]).collect();
            let groups: HashSet<usize> = stop_nodes.iter().map(|n| root_of(&mut parent, *n)).collect();
            if groups.len() < 2 {
                continue;
            }
            let stops: Vec<String> = self.sc.lift_stops.iter().filter(|x| x.lift_id == id && x.linked).map(|x| format!("\"{}\"", x.stop)).collect();
            self.out.push(told(
                "lift-no-backup",
                Severity::Note,
                format!("Lift {id} is the only way between some of its stops: there is no walk route between them."),
                format!(
                    "With the lift left out, its stops ({}) fall into {} parts of the path network that no walk or ladder path joins. The OpenShores wiki calls lifts unreliable \
                     and advises a backup corridor: if the lift fails, crew can’t get between those stops.",
                    list(&stops),
                    groups.len()
                ),
                "Add a hallway or ladder between the stops, with walk or ladder paths joined into the network.",
                &[id],
                stop_nodes.iter().map(|n| g.nodes[*n].at).collect(),
            ));
        }
    }
}

/// The designer pathing and door-wiring diagnostics for `d`, in this order: lift-stop-dropped, network-split, station-, berth- and post-unreachable (in flight),
/// exit-unreachable (landed, or in flight without landing gear), path-through-solid, room-uncovered and room-node-dead-end (in flight; landed for voids tied to
/// the gear), room-no-crossing, the door-wiring group, then the notes: path-near-miss, low-headroom, lift-no-backup.
///
/// Kept until something but a look-only mesh or a light changes: neither is solid, holds a point or is a place to be.
pub fn pathing_diagnostics(d: &Arc<Design>) -> Result<Vec<Problem>, SohError> {
    static KEPT: Kept<Arc<Vec<Problem>>> = Kept::new(4);
    let made = KEPT.get_or(WHOLE, changed(d, &[Kind::Mesh, Kind::Light]), || {
        let sc = Scene::of(d)?;
        let mut nets = vec![];
        for (s, name) in states_of(sc.has_gear) {
            nets.push(Net { name, net: path_network(d, s())? });
        }
        let mut ctx = Ctx { sc, nets, out: vec![] };
        ctx.lift_drops()?;
        ctx.network_split()?;
        ctx.targets()?;
        ctx.exits();
        ctx.ladder_direction();
        ctx.weightless_climbs();
        ctx.through_solid()?;
        ctx.rooms()?;
        ctx.crossings()?;
        ctx.door_wiring()?;
        ctx.near_misses();
        ctx.headroom()?;
        ctx.lift_backups();
        Ok(Arc::new(ctx.out))
    })?;
    Ok(made.to_vec())
}

// ------------------------------------------------------------------ door wiring

const DOOR_AUTOMATIC: u8 = 0;
const DOOR_DECOR: u8 = 5;
const DOOR_DECOR_AUTOMATIC: u8 = 6;
const VOIDS: [u8; 3] = [ENVIRONMENT_VOID, HULL_VOID, ROOM_VOID];

/// The doors shut in flight.
const SHUT: DesignState = DesignState { doors: DoorsAre::Closed, gear: GearIs::Extended, can_unlock_doors: true, apart: None };

/// A void's faces, or a lift's room void at one of its stops.
struct Hollow {
    part: Arc<Part>,
    faces: Arc<Mesh>,
    bounds: Bounds,
    tie: TieOfResult,
}

impl Hollow {
    /// Whether it holds a point, whatever its tie; it holds none outside its box.
    fn holds(&self, p: &Vec3) -> bool {
        in_box(self.bounds, p, Some(1.0)) && is_inside_stored_faces(&self.faces, p)
    }
}

/// Every live void and lift stop of a design, in part order, once for all its doors.
fn hollows(d: &Design) -> Result<Vec<Hollow>, SohError> {
    let mut out = vec![];
    for p in live_of(d, &[ENVIRONMENT_VOID, HULL_VOID, ROOM_VOID, LIFT]) {
        let meshes = if p.ty == LIFT { lift_meshes(p)? } else { faces_of(p).cloned().into_iter().collect() };
        for faces in meshes {
            if let Some(bounds) = face_list_extents(&faces) {
                out.push(Hollow { part: p.clone(), faces, bounds, tie: tie_of(p)? });
            }
        }
    }
    Ok(out)
}

/// Where a path crosses a door's closed mesh, or the door's middle.
fn crossing(door: &DoorFacts, x: &PathLine) -> Vec3 {
    let middle = || door.info.as_ref().and_then(|i| i.opening.as_ref()).map_or(x.a, |o| o.middle);
    door.closed.iter().find_map(|t| segment_hits_tri(&x.a, &x.b, t)).unwrap_or_else(middle)
}

/// A door set in a floor or ceiling: its largest face lies closer to level than to upright, the test door_of uses to tell a hatch from a wall door
/// (diagnostics_collision.rs).
fn is_floor_hatch(door: &DoorFacts) -> bool {
    door.info.as_ref().and_then(|i| i.opening.as_ref()).is_some_and(|o| o.normal[2].abs() >= 0.7)
}

/// Where walk path `x` passes over the hatch: the middle of the stretch of it inside the hatch's box, from the box's bottom up to a room's height
/// (HEADROOM_VOID_FT, Drydock's choice) above its top; None when it doesn't.
fn across_hatch(door: &DoorFacts, x: &PathLine) -> Option<Vec3> {
    let Bounds { min: lo, max: mut hi } = door.info.as_ref()?.box_;
    hi[2] += HEADROOM_VOID_FT;
    let (mut t0, mut t1) = (0.0, 1.0);
    for k in 0..3 {
        let a = x.a[k];
        let d = x.b[k] - a;
        if d.abs() < 1e-12 {
            if a < lo[k] || a > hi[k] {
                return None;
            }
            continue;
        }
        let (u, v) = ((lo[k] - a) / d, (hi[k] - a) / d);
        t0 = js_max(t0, js_min(u, v));
        t1 = js_min(t1, js_max(u, v));
        if t0 > t1 {
            return None;
        }
    }
    // Touching the box's edge isn't crossing it.
    (t1 - t0 >= 1e-9).then(|| lerp(&x.a, &x.b, (t0 + t1) / 2.0))
}

/// Whether a door stands between two room voids: probe points 1 to 4 ft out from the middle of its closed slab, along its normal, on each side, and a room void (or
/// a lift's room void at a stop) holding a probe on one side and another holding a probe on the other, where neither holds any probe of the other side. One void
/// spanning the door (a door in the middle of a room) doesn't count. Voids tied to any door's state are doorways and are left out.
fn separates_rooms(d: &Design, all: &[Hollow], door: &DoorFacts) -> bool {
    let Some(o) = door.info.as_ref().and_then(|i| i.opening.as_ref()) else { return false };
    let probes = |sign: f64| [1.0, 2.0, 3.0, 4.0].map(|k| -> Vec3 { std::array::from_fn(|a| o.middle[a] + sign * k * o.normal[a]) });
    let (plus, minus) = (probes(1.0), probes(-1.0));
    let (mut a, mut b) = (false, false);
    for f in all.iter().filter(|f| f.part.ty == LIFT || f.part.ty == ROOM_VOID && d.parts.held(f.tie.part).is_none_or(|p| p.ty != DOOR)) {
        match (plus.iter().any(|p| f.holds(p)), minus.iter().any(|p| f.holds(p))) {
            (true, false) => a = true,
            (false, true) => b = true,
            _ => {}
        }
    }
    a && b
}

/// What switch_reach finds: how many spots were inside a void, whether a node was in sight from one but none on the main network, and the pieces those are on.
struct Reach {
    ok: bool,
    spots: usize,
    cut_off: bool,
    pieces: Vec<usize>,
}

/// Whether someone can be routed to within reach of a door switch: the switch itself, or a spot around it (1.5, 4 and 8 ft out level with it in eight directions,
/// then the same 2 ft lower), inside a void, whose nearest node in sight (ClosestPathNode) is on the main network.
fn switch_reach(d: &Arc<Design>, net: &Net, sw: &Vec3) -> Result<Reach, SohError> {
    let mut spots = vec![*sw];
    for dz in [0.0, -2.0] {
        for r in [1.5, 4.0, 8.0] {
            spots.extend((0..8).map(|k| {
                let a = (f64::from(k) * PI) / 4.0;
                [sw[0] + r * cos(a), sw[1] + r * sin(a), sw[2] + dz]
            }));
        }
    }
    let mut out = Reach { ok: false, spots: 0, cut_off: false, pieces: vec![] };
    for q in &spots {
        if void_containing(d, q, &net.state, None, None)?.is_none() {
            continue;
        }
        out.spots += 1;
        let node = place_node(d, &net.g, q, &net.state)?;
        if net.on_main(node) {
            out.ok = true;
            return Ok(out);
        }
        out.cut_off |= node.is_some();
        out.pieces.extend(node.and_then(|n| usize::try_from(net.piece_of[n]).ok()).filter(|p| !out.pieces.contains(p)));
    }
    Ok(out)
}

impl Ctx<'_> {
    fn door_wiring(&mut self) -> Result<(), SohError> {
        let all = hollows(self.sc.d)?;
        let models = [obstruction_model(self.sc.d, flight_state())?, obstruction_model(self.sc.d, &SHUT)?];
        let mut found = vec![];
        for door in self.sc.doors.iter().filter(|x| x.closable) {
            self.wire_door(door, &all, &models, &mut found)?;
        }
        self.out.extend(found);
        Ok(())
    }

    fn wire_door(&self, door: &DoorFacts, all: &[Hollow], [flight, shut]: &[ObstructionModel; 2], out: &mut Vec<Problem>) -> Result<(), SohError> {
        use Severity::{Note, Warning};
        let (d, net) = (self.sc.d, &self.nets[0]);
        // NPCs never work a decor door: the game never puts its id on a route step (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7786, 7808) nor picks
        // it as the closest door (OpenShoresMain@5972fc2 src/lib/data/designs/auscreporthelpers.cpp:602, 629, 658, 685). So tying a path to one, a hatch's tie and
        // its switches' reach mean nothing, and those checks skip it; a decor door is often there for looks, so a missing path isn't reported either. It is still in
        // the door state hash (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7003-7006), so a void tied to it is live only in that state, and its shut
        // state still blocks: those checks apply.
        let decor = is_decor_access(door.access);
        let id = door.part.id;
        let name = name_of(&door.part);
        let marks = door_marks(door);
        let through: Vec<&PathLine> = self.sc.paths_through(door).collect();
        let is_hull = matches!(door.access, DOOR_HULL | DOOR_HULL_LIFT);
        let tied_open = |types: &[u8]| all.iter().any(|v| types.contains(&v.part.ty) && v.tie.part == id && v.tie.state == DOOR_OPEN);
        let any_point = || door.closed.first().map_or([0.0; 3], |t| t[0]);
        let with_marks = |first: Vec<Vec3>| first.into_iter().chain(marks.iter().copied()).collect::<Vec<_>>();
        let crossings = |xs: &[&PathLine]| marks.iter().copied().chain(xs.iter().map(|x| crossing(door, x))).collect::<Vec<_>>();
        let parts_of = |xs: &[&PathLine]| once_each([id].into_iter().chain(xs.iter().map(|x| x.part.id)));

        // A plain Decor door is manual (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7004-7006), never on a route step (7786, 7808) and never automatic
        // (OpenShoresMain@5972fc2 src/lib/data/designs/auscreporthelpers.cpp:75-78), so NPCs never open it. A Decor Automatic door opens by itself
        // (OpenShoresMain@5972fc2 src/lib/data/designs/auscreporthelpers.cpp:723-748), but only while it is open or unlocked (IsAutomaticDoor, :75-78). Built with its
        // locked setting it starts locked (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7031): LockedClosed from a stored Closed state, LockedOpen from
        // an Open one (SetLock, OpenShoresMain@5972fc2 src/lib/data/designs/auscreporthelpers.cpp:90-104; a door not all the way Open is Closed once finalized,
        // OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11627-11639). Locked shut, it blocks NPCs as a plain Decor door does.
        let locked = matches!(setting_of(&door.part, "door_locked"), Some(SettingValue::Bool(true)));
        let locked_shut = door.access == DOOR_DECOR_AUTOMATIC && locked && stored_state(&door.part)? != Some(DOOR_OPEN);
        if (door.access == DOOR_DECOR || locked_shut) && !through.is_empty() {
            // Ladder paths are among them too, so each is named by its kind.
            let kind = |x: &PathLine| if x.part.ty == PATH_LADDER { "ladder path" } else { "walk path" };
            let first = kind(through[0]);
            let (paths, are) = match through.len() {
                1 => (format!("{first} {}", through[0].part.id), "is"),
                n if through.iter().all(|x| kind(x) == first) => (format!("{n} {first}s"), "are"),
                n => (format!("{n} paths"), "are"),
            };
            let named = list(&through.iter().map(|x| format!("{} {}", kind(x), x.part.id)).collect::<Vec<_>>());
            let (why, fix) = if locked_shut {
                (
                    "Decor Automatic access, but it starts locked. The game leaves a Decor door off NPC routes, and a locked one doesn't open by itself.",
                    "clear its locked setting so it opens by itself.",
                )
            } else {
                (
                    "Decor access. The game never opens a Decor door for NPCs: it leaves the door off their routes, and the door doesn't open by itself.",
                    "give it Decor Automatic access so it opens by itself, or Standard access with the paths tied to its Open state.",
                )
            };
            out.push(told(
                "decor-door-blocks-path",
                Warning,
                format!("Crew can't open {name}, so {paths} through it {are} blocked while the door is shut."),
                format!("Door {id} has {why} While it is shut, NPCs on {named} stop at it."),
                format!("If crew should pass door {id}, {fix} Otherwise run the paths another way."),
                &parts_of(&through),
                crossings(&through),
            ));
        }

        if through.is_empty() && !decor {
            // A warning only for a door between two rooms that the game says nothing about; a bay, vehicle or "void" door (no room void on one side of it, or one the
            // game already warns about: OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1546-1575) gets a note.
            let between = separates_rooms(d, all, door);
            let game_warns = !tied_open(&[ROOM_VOID]) || (is_hull && !tied_open(&[HULL_VOID, ENVIRONMENT_VOID]));
            let detail = "NPCs only go where walk paths lead. To pass a door that can close, they follow a path through it that is tied to the door's Open state, which makes \
                          them open the door on the way.";
            let fix = format!(
                "dd a walk path through door {id}, from a room void on one side to a room void (or, for a hull door, the outside) on the other, and tie it to door {id}'s Open \
                 state."
            );
            let points = if marks.is_empty() { vec![any_point()] } else { marks.clone() };
            out.push(if between && !game_warns {
                let title = format!("No walk path goes through {name}, so crew never use it to get between the rooms on either side.");
                told("door-no-path", Warning, title, detail.into(), format!("A{fix}"), &[id], points)
            } else {
                let why = if between {
                    "The game also warns about this door."
                } else {
                    "It doesn’t stand between two room voids, so it may be a bay, vehicle or decorative door that crew aren’t meant to walk through."
                };
                let title = format!("No walk path goes through {name}, so crew never use it.");
                told("door-unused", Note, title, format!("{detail} {why}"), format!("If crew should use it: a{fix}"), &[id], points)
            });
        }

        // Paths through a door that doesn't open by itself must be tied to it for NPCs to open it. A path tied to the door in any state gives the route step before it
        // the door's id (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7785-7787, 7807-7809), and the walker opens that door when it gets there
        // (OpenShoresMain@5972fc2 src/lib/atom/entities/actors/dasentient.cpp:4273-4281); RouteToNode drops a path tied to a locked door's other state only for someone
        // who can't unlock doors (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7668-7690; never for a decor door, 7683). So only a path not tied to this
        // door leaves it shut.
        let untied: Vec<&PathLine> = through.iter().copied().filter(|x| !decor && door.access != DOOR_AUTOMATIC && x.tie.part != id).collect();
        if !untied.is_empty() {
            let how = |x: &&PathLine| match (x.tie.part, d.parts.held(x.tie.part)) {
                (PartId(0), _) => format!("path {} isn't tied to anything", x.part.id),
                (part, Some(o)) => format!("path {} is tied to {} {part}", x.part.id, kind_name(o.ty)),
                (part, None) => format!("path {} is tied to missing part {part}", x.part.id),
            };
            let lift = if door.stop.is_empty() {
                String::new()
            } else {
                format!(" Door {id} is the \"{}\" lift stop's door: until a path into the lift is tied to its Open state, the lift skips that stop.", door.stop)
            };
            let one = untied.len() == 1;
            let which = if one { format!("Walk path {}", untied[0].part.id) } else { format!("{} walk paths", untied.len()) };
            out.push(told(
                "door-path-untied",
                Warning,
                format!("{which} through {name} {} tied to the door, so crew won't open the door.", if one { "isn't" } else { "aren't" }),
                format!(
                    "NPCs open a door only when the path they are walking is tied to that door; door {id} ({} access) doesn't open by itself. {}, so while the door is shut NPCs \
                     walking {} stop at it.{lift}",
                    ["automatic", "standard", "lift", "hull lift", "hull"].get(usize::from(door.access)).unwrap_or(&"non-automatic"),
                    capital(&list(&untied.iter().map(how).collect::<Vec<_>>())),
                    if one { "it" } else { "them" }
                ),
                format!(
                    "Tie {} to door {id} in its Open state (associated part {id}, state Open).",
                    list(&untied.iter().map(|x| format!("walk path {}", x.part.id)).collect::<Vec<_>>())
                ),
                &parts_of(&untied),
                crossings(&untied),
            ));
        }

        // A floor hatch with a walk path across it tied to the hatch in a state other than Open: the path still carries the hatch's id, so crew open the hatch for it
        // (see above) and then walk on across the hole.
        for x in through.iter().filter(|x| !decor && is_floor_hatch(door) && x.part.ty == PATH_WALK && x.tie.part == id && x.tie.state != DOOR_OPEN) {
            let Some(over) = across_hatch(door, x) else { continue };
            let state = if x.tie.state == DOOR_CLOSED { "Closed state".into() } else { format!("state {}", x.tie.state) };
            let path = x.part.id;
            out.push(told(
                "hatch-crossed-open",
                Warning,
                format!("Walk path {path} runs across {name}, a hatch in the floor, and is tied to its {state}, so crew open the hatch and then walk over the hole."),
                format!(
                    "NPCs open a door when the path they are about to walk is tied to it, whatever state the tie names. Walk path {path} is tied to door {id}'s {state}, so an \
                     NPC who comes to it opens hatch {id} first, then follows the path across the open hatch at {}.",
                    at(&over)
                ),
                format!("Run walk path {path} around hatch {id}, or untie it from the hatch (associated part 0) so crew don't open the hatch to walk it."),
                &[id, path],
                with_marks(vec![over]),
            ));
        }

        // A path end through the door that is only inside voids tied to the door can't be reached while it is shut. That stops nobody where every
        // path that meets there is tied to the door and it leads on, as at the top of a ramp Drydock makes: each step a tied path begins at has the
        // door's id, on the way out and on the way in (AuScParts::RouteToNode, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:8043-8069);
        // the walker keeps to that step while the door is shut (AuScRoute::Update, OpenShoresMain@063e763 src/lib/data/designs/auscroute.cpp:90-97)
        // and opens the door within 1 m of it (OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:4273-4291). So it is open before
        // they set out for the end inside it. Where a path there isn't tied, whoever comes by it meets a shut door; where none leads on, nobody gets
        // through from the other side.
        let tied_through = |e: &Vec3| {
            let meet = || self.sc.paths.iter().filter(|x| fuzzy_eq(&x.a, e) || fuzzy_eq(&x.b, e));
            let far = |x: &PathLine| if fuzzy_eq(&x.a, e) { x.b } else { x.a };
            let first = meet().next().map(far);
            !decor && meet().all(|x| x.tie.part == id) && first.is_some_and(|to| meet().any(|x| !fuzzy_eq(&far(x), &to)))
        };
        let ends = || through.iter().flat_map(|x| [(x.part.id, x.a), (x.part.id, x.b)]);
        for (path, e) in ends() {
            if is_hull && !guarded(|| is_inside_hull(flight, &e), true)? {
                continue; // the outside end: hull-door-outside
            }
            let holders: Vec<&Hollow> = all.iter().filter(|v| v.holds(&e)).collect();
            // A void tied to the door counts only while the door is in its state (AuScVoid::IsInsideVoid, OpenShoresMain@5972fc2
            // src/lib/data/designs/auscparts.cpp:23312-23339, with CompareAssociatedDoorState, 614-624): one tied to a state the shut door is in (Closed, say: a ramp's
            // shut-state hull void) holds the end while it is shut, so the spot isn't solid then.
            let only_open = |v: &&Hollow| VOIDS.contains(&v.part.ty) && v.tie.part == id && !compare_associated_door_state(v.tie.state, DOOR_CLOSED);
            if holders.is_empty() || !holders.iter().all(only_open) || tied_through(&e) {
                continue;
            }
            let place = at(&e);
            out.push(told(
                "door-path-end-in-door-void",
                Warning,
                format!("Walk path {path}'s end at {place} is only inside a void tied to {name}: with the door shut, nobody can stand there."),
                format!(
                    "The end at {place} is inside {}, which {} only while door {id} is open. While it is shut that spot is solid. NPCs pass such a spot only if every path \
                     that meets there is tied to the door, so that they open it first, and one of them leads on. Here that isn't so: they stop at the shut door, or find no way through.",
                    list(&holders.iter().map(|v| format!("{} {}", kind_name(v.part.ty), v.part.id)).collect::<Vec<_>>()),
                    if holders.len() == 1 { "exists" } else { "exist" }
                ),
                format!("Move the end into a room void that isn't tied to door {id}. Or tie every path that meets there to door {id}'s Open state, with one that leads on to the other side."),
                &once_each([id, path].into_iter().chain(holders.iter().map(|v| v.part.id))),
                with_marks(vec![e]),
            ));
        }

        // Switches nobody can get to. A switch sits on a wall, so what counts is a spot within reach of it (in a void, up to SWITCH_REACH_FT away) from which an NPC can
        // be routed: one that sees a node on the main network.
        for sw in door.switches.iter().filter(|_| !decor && net.main >= 0.0) {
            let reach = switch_reach(d, net, sw)?;
            if reach.ok {
                continue;
            }
            let (place, far) = (at(sw), f1(SWITCH_REACH_FT));
            let (title, why, fix) = if reach.cut_off {
                (
                    "the walk paths near it are cut off from the rest of the ship",
                    format!(
                        "Near the switch at {place}, the nodes in sight are on a piece of the network that doesn't join the rest, so crew from the rest of the ship never get \
                         there.{}",
                        self.drop_sentence(net, reach.pieces.iter().map(|i| &net.pieces[*i]), "That piece")
                    ),
                    "Join the paths near the switch to the rest of the network (see the network-split warning).",
                )
            } else {
                let hidden = if reach.spots > 0 { "every node is hidden by walls, barriers or furniture" } else { "none: no void reaches it" };
                (
                    "no walk-path node is in sight of anywhere within reach of it",
                    format!("From every spot checked within {far} ft of the switch at {place} that is inside a void, {hidden}, so nobody can be routed to it."),
                    "Move the switch next to a room void where a walk-path node can be seen (the wiki puts a node on each side of a door, standing distance from the switch).",
                )
            };
            out.push(told(
                "door-switch-unreachable",
                Warning,
                format!("A switch for {name} at {place} can't be reached: {title}."),
                format!(
                    "To use a switch, someone stands within {far} ft (3 m) of it. NPCs get to a place by walking straight to a walk-path node they can see and following the \
                     network. {why}"
                ),
                fix,
                &[id],
                [*sw].into_iter().chain(marks.iter().copied().filter(|m| !fuzzy_eq(m, sw))).collect(),
            )
            // Crew open the door their path is tied to and never go to a switch (OpenShoresMain@063e763
            // src/lib/atom/entities/actors/dasentient.cpp:4273-4291); a player needs a place to stand within reach.
            .weighing(if reach.spots > 0 { Weight::Detail } else { Weight::Breaks }));
        }

        // Hull doors: a hull void tied to the Open state, and an outside end that stays clear with the door shut.
        if is_hull {
            let no_void = !tied_open(&[HULL_VOID, ENVIRONMENT_VOID]);
            let mut stuck: Vec<(PartId, Vec3)> = vec![];
            for (path, e) in ends() {
                if !guarded(|| is_inside_hull(flight, &e), true)? && guarded(|| is_solid_in_model(shut, &e), false)? {
                    stuck.push((path, e));
                }
            }
            // With no path through the door, the game's own hull-door-open-no-hull-void warning says all there is to say.
            if (no_void && !through.is_empty()) || !stuck.is_empty() {
                let mut why = vec![];
                if no_void {
                    why.push(format!(
                        "no hull void is tied to door {id}'s Open state, so with the door open nothing carves a way through the hull's collision shape (the game warns about this \
                         too)"
                    ));
                }
                let paths = once_each(stuck.iter().map(|s| s.0));
                if !stuck.is_empty() {
                    why.push(format!(
                        "the outside end{} of {} at {} {} inside the hull's collision shape while the door is shut, so NPCs outside can't get to the door",
                        s_of(stuck.len()),
                        list(&paths.iter().map(|p| format!("path {p}")).collect::<Vec<_>>()),
                        list(&stuck.iter().map(|s| at(&s.1)).collect::<Vec<_>>()),
                        if stuck.len() == 1 { "is" } else { "are" }
                    ));
                }
                let title = if stuck.is_empty() { "no hull void opens a way through it" } else { "its outside path end is blocked while the door is shut" };
                let points = with_marks(stuck.iter().map(|s| s.1).collect());
                out.push(told(
                    "hull-door-outside",
                    Warning,
                    // name_of starts with "door 12".
                    format!("Hull {name} can't be used from outside: {title}."),
                    format!(
                        "A hull door needs a hull void tied to its Open state that reaches out through the door, and a walk path whose outside end can be reached whether the door \
                         is open or shut. Here {}.",
                        list(&why)
                    ),
                    if stuck.is_empty() {
                        format!("Add a hull void through the doorway, out past the hull, and tie it to door {id}'s Open state.")
                    } else {
                        "Move the outside end of the path clear of the hull (more than 2 ft out), or add a hull void just outside the door that is not tied to it, as the wiki \
                         suggests for the door switch."
                            .into()
                    },
                    &once_each([id].into_iter().chain(paths)),
                    if points.is_empty() { vec![any_point()] } else { points },
                ));
            }
        }

        // The closed door's collision shape. Not covered: no silhouette, or fewer than half the closed mesh's triangle middles inside it (a stored silhouette left behind
        // when the door moved). A door needn't be a rectangle, so its own triangles are what is tested.
        let sil = guarded(|| solid_silhouette(d, &door.part, &SHUT), None)?;
        let centers: Vec<Vec3> = door.closed.iter().map(|t| std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0)).collect();
        let outside: Vec<Vec3> = centers.iter().copied().filter(|c| sil.as_ref().is_none_or(|s| !is_inside_silhouette(s, c))).collect();
        if sil.is_none() || outside.len() * 2 > centers.len() {
            let (why, fix) = match outside.first() {
                Some(first) => (
                    format!(
                        "Door {id}'s stored collision shape doesn't cover its Closed state mesh ({} of its {} triangles lie outside it, at {} for one), so the shut door doesn't \
                         block there. The game keeps a stored collision shape until it is rebuilt.",
                        outside.len(),
                        centers.len(),
                        at(first)
                    ),
                    format!("Refresh door {id}'s collision shape (in the game's designer: Blueprint, Refresh Obstructions), or nudge the door so it is rebuilt."),
                ),
                None => (
                    format!(
                        "Door {id} has an Open state but no Closed state mesh, and a door's collision shape is built from its Closed state, so it has none."
                    ),
                    format!("Give door {id} a Closed state mesh that fills the doorway."),
                ),
            };
            let points = match (outside.is_empty(), marks.is_empty()) {
                (false, _) => spread(&outside, MAX_POINTS),
                (true, false) => marks,
                (true, true) => vec![[0.0; 3]],
            };
            let title = format!("{} doesn't block anything when shut: players walk straight through it.", capital(&name));
            out.push(told("door-no-collision", Warning, title, why, fix, &[id], points));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::turret_builder::{GunnerChange, MakeTurret, MakeTurretOpts, SetTurretGunner};
    use crate::format::build::box_faces;
    use crate::model::edit::{run, Edit, Op, State};
    use crate::model::testing::{design, plain};

    /// A turret is a place for crew to get to only with a gunner screen: without one, turret-no-screen alone tells of it.
    #[test]
    fn a_turret_without_a_screen_is_no_place_to_get_to() {
        let then = |s: &State, op: Arc<dyn Op>| run(&Edit::internal(op), s, &mut Default::default()).unwrap_or_else(|e| panic!("{}", e.message)).state;
        let base = plain(1, MESH, 0, PartBody::List { mesh: box_faces(&[-1.0, -1.0, 0.0], &[1.0, 1.0, 1.0]), suffix: Arc::default() });
        let made = then(&State::new(design(vec![Arc::new(base)]), Arc::default()), Arc::new(MakeTurret { base: vec![PartId(1)], opts: MakeTurretOpts::default() }));
        let id = made.design().parts.iter().find(|p| p.ty == TURRET).unwrap().id;
        let gunner = GunnerChange { on: Some([0.0, 0.0, -10.0]), at: None, facing: None, posture: None, screen: None };
        let manned = then(&made, Arc::new(SetTurretGunner { id, gunner }));
        assert_eq!([&made, &manned].map(|s| targets_of(s.design()).unwrap().len()), [0, 1]);
    }
}
