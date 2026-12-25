// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Walk paths made for a whole design (build/paths.ts): one joined network at path height, grown room by room from the paths
//! there are, so that every spot of every room sees a node of it, every operator, berth and post has one, and it goes through
//! every door that has no path of its own.
//! 
//! The design doesn't change while the network grows, so what sees what is asked once and remembered (`Planner::sees`,
//! `Planner::segment`): the same paths, for a half to two thirds of the walks.

use crate::build::clearances::clearances_ft::PATH_HEIGHT_FT;
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::build::rooms::{group_text, list_mesh, settings, InTurnResult};
use crate::checks::diagnostics_collision::room_void_samples;
use crate::checks::diagnostics_pathing::{past_bound, path_network, room_void_present, segment_hits_tri, tie_of, up_of, COVER_TRIES, NEAR_MISS_FT, TILTED_UP_Z};
use crate::checks::geometry_checks::{operator_loc, screen_center};
use crate::companion::DesignState;
use crate::format::errors::guarded;
use crate::format::part_types::{BERTH_CAPT, BERTH_TROOP, CITIZEN_POST, CONSOLE_TRANSPORTER, DOOR, LANDING_GEAR, LIVESTOCK_POST, PATH_LADDER, PATH_WALK, ROOM_VOID, STATION_COMMAND, STATION_DESIGNER, TROOP_POST, TURRET};
use crate::format::parts::{Part, PartId, PartKind};
use crate::geometry::movement::path_blocked;
use crate::geometry::obstruction::{is_inside_hull, live_parts, obstruction_model};
use crate::geometry::paths::{path_graph, path_segment_ends};
use crate::geometry::rasterise::state_faces;
use crate::geometry::rays::{face_list_extents, find_nearest_face};
use crate::geometry::state::{flight_state, landed_state};
use crate::geometry::voids::{is_inside_void, void_containing, VoidKind};
use crate::given::TypeOrName;
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::{JsMap, JsSet};
use crate::model::bodies::door_stop_name;
use crate::model::change::merge_changes;
use crate::model::commands::{add_part, delete_part};
use crate::model::settings::SettingValue;
use crate::model::state_parts::{DOOR_CLOSED, DOOR_OPEN};
use crate::vec3::{box_of, Bounds, Vec3};
use std::collections::{BTreeMap, HashMap, HashSet};
use crate::model::args::FromValue;
use crate::wire::Value;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("generateWalkPaths", |a, _| Ok(Arc::new(GenerateWalkPaths { opts: a.typed_or_default(0, "opts")? })));
}

/// The group name every generated walk path is put under, so a later run with `replace` knows them (a generated path through a door is tied to it, and may end outside the rooms, so it can't be told by its shape).
pub const GENERATED_PATH_GROUP: &str = "Generated walk paths";

#[derive(Clone, Default)]
pub struct GenerateWalkPathsOpts {
    pub replace: Option<bool>,
}

/// Builds one joined walk-path network for the design, as one undoable step: - a node at path height
/// (CLEARANCES.pathHeightFt above the floor) in each room void; - more nodes, from the coverage check's own spots, until
/// every spot sees first a node on the main network (the   room-uncovered and room-node-dead-end checks), while the room
/// holds fewer than MAX_ROOM_NODES nodes (the cap   limits these coverage nodes only); - a segment to every door path
/// end, station operator position, berth and post (a node over each, in sight of it),   and to every other piece of the
/// network in a room, so the network is one piece; - every end snapped exactly: a new end is an existing node's position
/// or more than NEAR_MISS_FT from every end; - no segment blocked either way in flight (or landed, with landing gear),
/// and a segment through a door tied to the   door's Open state (one through a lift stop's door, through a door that has
/// a path of its own, or through two   doors, isn't made: a door's own path is joined at its ends instead). Every path it
/// makes is under GENERATED_PATH_GROUP. It only ever grows the main network (the checks' choice: the piece with a hull
/// exit, or the transporters' piece on a ship with no landing gear), so nothing the checks found reachable becomes
/// unreachable. A room with no line of sight to the main network (a deck reached only by a lift or ladder that isn't
/// wired, a room with no door) is left as it is, and the checks report it. Ladders and lifts are not built. With
/// `replace`, the walk paths in rooms (roomWalkPaths: those it made, and untied ones with both ends in room voids) are
/// removed first; otherwise they are kept and joined. Door paths, ladders and anything tied are always kept. Running it
/// again changes nothing. Throws SohError for bad options.
#[derive(Clone)]
pub struct GenerateWalkPaths {
    pub opts: GenerateWalkPathsOpts,
}

impl Op for GenerateWalkPaths {
    fn label(&self) -> String {
        "Generate walk paths".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, change) = generate_walk_paths(before.design(), &self.opts)?;
        Ok(Made::new(design, change))
    }
}

/// `GenerateWalkPaths` on a design, for the edits that build on it.
pub fn generate_walk_paths(d: &Arc<Design>, opts: &GenerateWalkPathsOpts) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let mut r = InTurnResult::start(d);
    if opts.replace == Some(true) {
        for p in room_walk_paths(d)? {
            r = r.step(|d| delete_part(d, p.id))?;
        }
    }
    let mut made = InTurnResult::start(&r.design);
    for s in plan(&r.design)? {
        let set = s.tie.map_or_else(JsMap::new, |id| settings([("assoc_part", SettingValue::Num(f64::from(id.0))), ("assoc_state", SettingValue::Num(f64::from(DOOR_OPEN.0)))]));
        let opts = NewPartOptions { group: Some(GENERATED_PATH_GROUP.to_owned()), ..NewPartOptions::default() };
        let geom = PartGeometry::FromTo { from: s.a, to: s.b, facing: None };
        made = made.step(|d| add_part(d, &new_part(d, &TypeOrName::Type(f64::from(PATH_WALK)), &geom, Some(&set), &opts)?))?;
    }
    Ok((made.design, merge_changes(&r.change, &made.change)))
}

impl FromValue for GenerateWalkPathsOpts {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let _ = place;
        let what = "can't generate walk paths";
        let Value::Obj(m) = v else { return Err(SohError::new(format!("{what}: options must be an object"))) };
        match m.get("replace") {
            None | Some(Value::Undef) => Ok(GenerateWalkPathsOpts::default()),
            Some(Value::Bool(b)) => Ok(GenerateWalkPathsOpts { replace: Some(*b) }),
            _ => Err(SohError::new(format!("{what}: replace must be true or false"))),
        }
    }
}

/// The most nodes the coverage search gives one room (the brief's cap): it adds coverage nodes only while the room holds
/// fewer than this, counting every node of the network inside the room's voids, so a room the archive already fills with
/// paths gets none. It limits coverage nodes only: a void's own node, the nodes over stations, berths and posts, and
/// joins to other pieces of the network are made whatever the count.
pub const MAX_ROOM_NODES: usize = 64;
/// How many coverage candidates are weighed for each node added, the nearest to what is still uncovered.
const WEIGH: usize = 48;
/// How many uncovered spots each candidate is weighed against, spread evenly.
const WEIGH_SPOTS: usize = 64;
/// How many network nodes, nearest first, a point tries to join.
const JOIN_TRIES: usize = 16;

/// The square of the distance between two points.
fn gap2(a: &Vec3, b: &Vec3) -> f64 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

/// At most `n` of `xs`, spread evenly.
fn spread<X: Copy>(xs: &[X], n: usize) -> Vec<X> {
    if xs.len() <= n { xs.to_vec() } else { (0..n).map(|i| xs[i * xs.len() / n]).collect() }
}

/// The walk paths a fresh generation replaces, of those that aren't omitted: every one the generator made (under
/// GENERATED_PATH_GROUP), and every other walk path tied to nothing (a door's path is tied to its Open state, a gear
/// ramp's to the gear) with both ends inside room voids (type 72) in flight.
pub fn room_walk_paths(d: &Arc<Design>) -> Result<Vec<Arc<Part>>, SohError> {
    let mut out = vec![];
    for p in live_parts(d).into_iter().filter(|p| p.ty == PATH_WALK) {
        let mut ours = group_text(&p) == GENERATED_PATH_GROUP;
        if !ours && tie_of(&p)?.part.0 == 0 {
            if let Some(ends) = path_segment_ends(&p)? {
                ours = true;
                for e in &ends {
                    ours = ours && void_containing(d, e, flight_state(), Some(&[VoidKind::Room]), None)?.is_some_and(|v| v.ty == ROOM_VOID);
                }
            }
        }
        if ours {
            out.push(p);
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ the network as it grows

struct Door {
    id: PartId,
    lift: bool,
    /// A walk or ladder path is tied to it already whose ends the rooms can join: the network goes through the door on that
    /// path, and not across its slab anywhere else.
    has_path: bool,
    around: Bounds,
    tris: Vec<[Vec3; 3]>,
}

struct Room {
    voids: Vec<Arc<Part>>,
    around: Bounds,
    /// Coverage spots: room_void_samples of each void, as the coverage check takes them.
    spots: Vec<Vec3>,
    /// Where a node may go: each spot's column at path height above its void's floor, inside the void.
    candidates: Vec<Vec3>,
    /// Per void, the candidate nearest the middle of its box: the void's own node, when it has none.
    hubs: Vec<(Arc<Part>, Vec3)>,
}

/// A segment to add, its ends exactly the nodes' positions; `tie`: the door whose Open state it passes through.
struct NewSegment {
    a: Vec3,
    b: Vec3,
    tie: Option<PartId>,
}

/// Two points by their bits, in the order asked.
type Pair = [[u64; 3]; 2];

fn pair(a: &Vec3, b: &Vec3) -> Pair {
    [a.map(f64::to_bits), b.map(f64::to_bits)]
}

/// Whether a segment would do, and the door it is tied to.
type Fits = Option<Option<PartId>>;

struct Planner<'a> {
    d: &'a Arc<Design>,
    states: Vec<&'static DesignState>,
    /// Node positions: the network's own (each node's first end, exactly) and then the new ones.
    at: Vec<Vec3>,
    /// Union-find over nodes.
    parent: Vec<usize>,
    /// How many segments end at each node, the design's and the new.
    segs: Vec<usize>,
    /// A node of the main network, or None while there is none.
    main: Option<usize>,
    out: Vec<NewSegment>,
    grid: HashMap<[i64; 3], Vec<usize>>,
    doors: Vec<Door>,
    /// The nodes at the ends of door paths.
    door_ends: JsSet<usize>,
    seen: HashMap<Pair, bool>,
    fits: HashMap<Pair, Fits>,
}

impl<'a> Planner<'a> {
    fn new(d: &'a Arc<Design>, rooms: &[Room]) -> Result<Planner<'a>, SohError> {
        let live = live_parts(d);
        let flight = flight_state();
        let states = if live.iter().any(|p| p.ty == LANDING_GEAR) { vec![flight, landed_state()] } else { vec![flight] };
        let mut pl = Planner {
            d,
            states,
            at: vec![],
            parent: vec![],
            segs: vec![],
            main: None,
            out: vec![],
            grid: HashMap::new(),
            doors: vec![],
            door_ends: JsSet::new(),
            seen: HashMap::new(),
            fits: HashMap::new(),
        };
        let g = path_graph(d, flight)?;
        for n in &g.nodes {
            pl.node(n.at);
        }
        for s in &g.segments {
            pl.union(s.a as usize, s.b as usize);
            pl.segs[s.a as usize] += 1;
            pl.segs[s.b as usize] += 1;
        }
        // The main piece as the checks choose it (diagnostics_pathing.rs path_network, their tie-breaks included).
        let net = path_network(d, flight)?;
        pl.main = if net.main >= 0.0 { net.pieces[net.main as usize].nodes.first().map(|n| *n as usize) } else { None };
        // The ends of the paths through doors (walk paths tied to a door, as addDoorBetween makes them). A door's own path counts
        // only when the rooms can join it: each end inside a void the rooms grow through (not only in a doorway void, which no
        // room grows through), or outside the hull (a hull door's way out). A door whose own paths all fail that (Atlantis's door
        // 456, whose path ends only in its doorway void, or 439, whose path ends outside every room) may be crossed by a tied
        // path of the generator's, as a door with no path is. Which ends count depends only on the design's own parts, never on
        // what the generator made, so replace stays idempotent.
        let is_door = |id: PartId| d.parts.held(id).is_some_and(|p| p.ty == DOOR && !crate::model::index::is_omitted(p));
        let hull = obstruction_model(d, flight)?;
        let mut pathed: HashSet<PartId> = HashSet::new();
        for p in live.iter().filter(|p| (p.ty == PATH_WALK || p.ty == PATH_LADDER) && group_text(p) != GENERATED_PATH_GROUP) {
            let door = tie_of(p)?.part;
            let Some(ends) = (if is_door(door) { path_segment_ends(p)? } else { None }) else { continue };
            let mut joinable = true;
            for e in &ends {
                joinable = joinable && (in_voids(d, rooms.iter().flat_map(|r| &r.voids), e)? || !guarded(|| is_inside_hull(&hull, e), true)?);
            }
            if joinable {
                pathed.insert(door);
            }
        }
        for s in &g.segments {
            if let Some(p) = d.parts.held(s.part_id).filter(|p| p.ty == PATH_WALK) {
                if is_door(tie_of(p)?.part) {
                    pl.door_ends.add(s.a as usize);
                    pl.door_ends.add(s.b as usize);
                }
            }
        }
        for p in live.iter().filter(|p| p.ty == DOOR && p.kind() == PartKind::State) {
            let Some(m) = guarded(|| state_faces(p, DOOR_CLOSED), None)? else { continue };
            let Some(b) = box_of(m.shape.pos.view().iter()) else { continue };
            let around = Bounds { min: b.min.map(|x| x - 1e-3), max: b.max.map(|x| x + 1e-3) };
            let tris = m.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect();
            pl.doors.push(Door { id: p.id, lift: !door_stop_name(p).is_empty(), has_path: pathed.contains(&p.id), around, tris });
        }
        Ok(pl)
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        self.parent[a] = b;
    }

    fn is_main(&mut self, i: usize) -> bool {
        self.main.is_some_and(|m| self.find(i) == self.find(m))
    }

    fn mains(&mut self, among: &[usize]) -> Vec<usize> {
        among.iter().copied().filter(|i| self.is_main(*i)).collect()
    }

    /// Adds a node at exactly `p`.
    fn node(&mut self, p: Vec3) -> usize {
        let i = self.at.len();
        self.at.push(p);
        self.parent.push(i);
        self.segs.push(0);
        self.grid.entry(p.map(|x| x.floor() as i64)).or_default().push(i);
        i
    }

    /// The node nearest `p` within NEAR_MISS_FT: a new end any nearer would be a near miss, so it is that node.
    fn near(&self, p: &Vec3) -> Option<usize> {
        let k = p.map(|x| x.floor() as i64);
        let (mut best, mut bd) = (None, NEAR_MISS_FT * NEAR_MISS_FT);
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    for &i in self.grid.get(&[k[0] + x, k[1] + y, k[2] + z]).into_iter().flatten() {
                        let dd = gap2(&self.at[i], p);
                        if dd <= bd {
                            (best, bd) = (Some(i), dd);
                        }
                    }
                }
            }
        }
        best
    }

    /// The `k` nodes of `among` nearest `p`, nearest first (of two as near, the lower id first).
    fn nearest(&self, p: &Vec3, k: usize, among: &[usize]) -> Vec<usize> {
        let mut all: Vec<(f64, usize)> = among.iter().map(|i| (gap2(&self.at[*i], p), *i)).collect();
        let order = |a: &(f64, usize), b: &(f64, usize)| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
        if all.len() > k {
            all.select_nth_unstable_by(k, order);
            all.truncate(k);
        }
        all.sort_unstable_by(order);
        all.into_iter().map(|x| x.1).collect()
    }

    /// Whether someone at `from` sees `to`: the straight walk isn't blocked in flight (ClosestPathNode's test).
    fn sees(&mut self, from: &Vec3, to: &Vec3) -> Result<bool, SohError> {
        let key = pair(from, to);
        if let Some(x) = self.seen.get(&key) {
            return Ok(*x);
        }
        let x = !guarded(|| path_blocked(self.d, from, to, flight_state()), true)?;
        self.seen.insert(key, x);
        Ok(x)
    }

    /// Whether a walk path from `a` to `b` would do: the walk isn't blocked either way in any state the checks walk it in
    /// (path-through-solid), and it passes through no door, or through one door that is neither a lift stop's nor one
    /// with a path of its own (then it is tied to that door's Open state, so crew open the door on the way; a door with
    /// its own path is crossed on that path, whose ends the rooms' networks join). The door it passes through, 0 for
    /// none; null when it won't do.
    fn segment(&mut self, a: &Vec3, b: &Vec3) -> Result<Fits, SohError> {
        let key = pair(a, b);
        if let Some(x) = self.fits.get(&key) {
            return Ok(*x);
        }
        let x = self.work_out(a, b)?;
        self.fits.insert(key, x);
        Ok(x)
    }

    fn work_out(&self, a: &Vec3, b: &Vec3) -> Result<Fits, SohError> {
        for s in &self.states {
            if guarded(|| Ok(path_blocked(self.d, a, b, s)? || path_blocked(self.d, b, a, s)?), true)? {
                return Ok(None);
            }
        }
        let mut tie = None;
        for door in &self.doors {
            let skip = (0..3).any(|k| js_max(a[k], b[k]) < door.around.min[k] || js_min(a[k], b[k]) > door.around.max[k]);
            if skip || !door.tris.iter().any(|t| segment_hits_tri(a, b, t).is_some()) {
                continue;
            }
            if tie.is_some() || door.lift || door.has_path {
                return Ok(None);
            }
            tie = Some(door.id);
        }
        Ok(Some(tie))
    }

    /// Adds a segment between nodes i and j, joining them.
    fn join(&mut self, i: usize, j: usize, tie: Option<PartId>) {
        self.out.push(NewSegment { a: self.at[i], b: self.at[j], tie });
        self.segs[i] += 1;
        self.segs[j] += 1;
        self.union(i, j);
    }
}

// ------------------------------------------------------------------ rooms

fn in_voids<'v>(d: &Arc<Design>, voids: impl IntoIterator<Item = &'v Arc<Part>>, p: &Vec3) -> Result<bool, SohError> {
    for v in voids {
        if is_inside_void(d, v, p, flight_state())? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Path height above the floor of `v` under `p` (the void's own faces, straight down), or None outside it.
fn path_point(d: &Arc<Design>, v: &Arc<Part>, p: &Vec3) -> Result<Option<Vec3>, SohError> {
    let Some(hit) = list_mesh(v).and_then(|m| find_nearest_face(m, p, &[0.0, 0.0, -1.0])) else { return Ok(None) };
    let q = [p[0], p[1], hit.loc[2] + PATH_HEIGHT_FT];
    Ok(is_inside_void(d, v, &q, flight_state())?.then_some(q))
}

/// The design's rooms as the coverage check takes them (diagnostics-pathing.ts rooms): room voids that aren't omitted, by
/// group name (or alone, without one), leaving out doorway voids (tied to a door), voids not there in flight, past the
/// size bound or with tilted gravity. Known limitation: rooms are covered in flight only. The coverage check also
/// samples, landed, the room voids tied to the landing gear; those voids are grown here as they are in flight (gear
/// retracted), not as they are landed.
fn rooms_of(d: &Arc<Design>) -> Result<Vec<Room>, SohError> {
    let live = live_parts(d);
    let doors: HashSet<PartId> = live.iter().filter(|p| p.ty == DOOR).map(|p| p.id).collect();
    let mut by_name: JsMap<String, Vec<Arc<Part>>> = JsMap::new();
    for v in live.iter().filter(|v| v.ty == ROOM_VOID && list_mesh(v).is_some_and(|m| m.faces() > 0)) {
        if doors.contains(&tie_of(v)?.part) || !room_void_present(d, v, flight_state())? || past_bound(v) {
            continue;
        }
        let up = up_of(v)?[2];
        if up.is_nan() || up <= TILTED_UP_Z {
            continue;
        }
        let group = group_text(v);
        by_name.get_or_set(if group.is_empty() { format!("room void {}", v.id) } else { group }, Vec::new).push(v.clone());
    }
    let mut out = vec![];
    for (_, voids) in by_name.into_entries() {
        let mut room = Room { voids, around: Bounds { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] }, spots: vec![], candidates: vec![], hubs: vec![] };
        for v in &room.voids {
            let Some(e) = list_mesh(v).and_then(face_list_extents) else { continue };
            for k in 0..3 {
                room.around.min[k] = js_min(room.around.min[k], e.min[k]);
                room.around.max[k] = js_max(room.around.max[k], e.max[k]);
            }
            let own = guarded(|| Ok(room_void_samples(d, v, flight_state())?.points), vec![])?;
            let mid: Vec3 = std::array::from_fn(|k| (e.min[k] + e.max[k]) / 2.0);
            let mut hub: Option<Vec3> = None;
            for s in &own {
                let Some(q) = path_point(d, v, s)? else { continue };
                if hub.is_none_or(|b| gap2(&q, &mid) < gap2(&b, &mid)) {
                    hub = Some(q);
                }
                room.candidates.push(q);
            }
            room.spots.extend(own);
            room.hubs.extend(hub.map(|at| (v.clone(), at)));
        }
        if !room.candidates.is_empty() {
            out.push(room);
        }
    }
    Ok(out)
}

/// Where a station's operator, a berth or a post wants its node: straight above its place, at path height over the floor
/// of the room void there (a node 0.5 m over the place is the nearest end crew walking there can see).
fn target_points(d: &Arc<Design>) -> Result<Vec<Vec3>, SohError> {
    let mut out = vec![];
    for p in live_parts(d) {
        let loc = match p.ty {
            STATION_COMMAND..=CONSOLE_TRANSPORTER | STATION_DESIGNER | TURRET => operator_loc(&p)?,
            BERTH_CAPT..=BERTH_TROOP | TROOP_POST | CITIZEN_POST | LIVESTOCK_POST => screen_center(&p),
            _ => None,
        };
        let Some(loc) = loc.filter(|l| l.iter().all(|x| x.is_finite())) else { continue };
        let probe = [loc[0], loc[1], loc[2] + 0.5];
        // A turret's gunner outside the rooms, say: the checks report it.
        let Some(v) = void_containing(d, &probe, flight_state(), Some(&[VoidKind::Room]), None)?.filter(|v| v.ty == ROOM_VOID) else { continue };
        if let Some(q) = path_point(d, &v, &probe)? {
            if !guarded(|| path_blocked(d, &loc, &q, flight_state()), true)? {
                out.push(q);
            }
        }
    }
    Ok(out)
}

/// A coverage spot: whether what it sees first (the node an NPC there walks to) is on the main network, and how far.
struct Spot {
    p: Vec3,
    /// Squared distance to the first node it sees (infinite: none).
    dist: f64,
    ok: bool,
}

/// A point to bring onto the main network: an existing node, or a place for a new one (made when it joins).
#[derive(Clone, Copy)]
struct Want {
    node: Option<usize>,
    at: Vec3,
}

/// One room as the network grows through it.
struct Growing<'p, 'a, 'r> {
    pl: &'p mut Planner<'a>,
    room: &'r Room,
    /// Every node of the network, as the coverage check walks them (path_graph's nodes, then the new ones).
    all: Vec<usize>,
    /// The network's nodes in the room; every node made here is in it.
    local: Vec<usize>,
    spots: Vec<Spot>,
}

impl Growing<'_, '_, '_> {
    fn in_room(&self, p: &Vec3) -> Result<bool, SohError> {
        let b = &self.room.around;
        Ok((0..3).all(|k| p[k] >= b.min[k] - 1e-6 && p[k] <= b.max[k] + 1e-6) && in_voids(self.pl.d, &self.room.voids, p)?)
    }

    fn make(&mut self, p: Vec3) -> usize {
        let n = self.pl.node(p);
        self.local.push(n);
        self.all.push(n);
        n
    }

    fn tree(&mut self) -> Vec<usize> {
        self.pl.mains(&self.local)
    }

    fn want(&self, p: &Vec3) -> Want {
        let node = self.pl.near(p);
        Want { node, at: node.map_or(*p, |n| self.pl.at[n]) }
    }

    /// The nearest of `among` that a segment from `p` can join, and the door it goes through.
    fn first_fit(&mut self, p: &Vec3, k: usize, among: &[usize]) -> Result<Option<(usize, Option<PartId>)>, SohError> {
        for m in self.pl.nearest(p, k, among) {
            let to = self.pl.at[m];
            if let Some(tie) = self.pl.segment(p, &to)? {
                return Ok(Some((m, tie)));
            }
        }
        Ok(None)
    }

    /// Joins `w` to the nearest of `among` in sight; whether it is on the main network now.
    fn attach(&mut self, w: &mut Want, among: &[usize]) -> Result<bool, SohError> {
        if w.node.is_none() {
            // A place made a node meanwhile (a berth stacked over another) is that node.
            *w = self.want(&w.at);
        }
        if w.node.is_some_and(|n| self.pl.is_main(n)) {
            return Ok(true);
        }
        // Its own node is among the tries, and never joined.
        for m in self.pl.nearest(&w.at, JOIN_TRIES, among) {
            let to = self.pl.at[m];
            if w.node == Some(m) {
                continue;
            }
            if let Some(tie) = self.pl.segment(&w.at, &to)? {
                let n = w.node.unwrap_or_else(|| self.make(w.at));
                w.node = Some(n);
                self.pl.join(n, m, tie);
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The wants still not on the main network after each was tried against `among`, or against the room's main nodes.
    fn still_open(&mut self, wants: Vec<Want>, among: Option<usize>) -> Result<Vec<Want>, SohError> {
        let mut open = vec![];
        for mut w in wants {
            let to = among.map_or_else(|| self.tree(), |n| vec![n]);
            if !self.attach(&mut w, &to)? {
                open.push(w);
            }
        }
        Ok(open)
    }

    /// The room's foothold on the main network. With no network at all, this room starts it at its first void's node.
    fn foothold(&mut self, targets: &[Vec3]) -> Result<bool, SohError> {
        if self.pl.main.is_none() {
            let n = self.make(self.room.hubs[0].1);
            self.pl.main = Some(n);
        }
        if !self.tree().is_empty() {
            return Ok(true);
        }
        let everything: Vec<usize> = (0..self.pl.at.len()).collect();
        let main = self.pl.mains(&everything);
        let mut from: Vec<Vec3> = self.room.hubs.iter().map(|h| h.1).collect();
        from.extend(targets);
        from.extend(spread(&self.room.candidates, 24));
        let mut best: Option<(Want, usize, f64, Option<PartId>)> = None;
        for p in from {
            let w = self.want(&p);
            for m in self.pl.nearest(&w.at, 8, &main) {
                let to = self.pl.at[m];
                let dd = gap2(&w.at, &to);
                if best.as_ref().is_some_and(|b| dd >= b.2) {
                    break;
                }
                if let Some(tie) = self.pl.segment(&w.at, &to)? {
                    best = Some((w, m, dd, tie));
                    break;
                }
            }
        }
        let Some((w, m, _, tie)) = best else { return Ok(false) };
        let n = w.node.unwrap_or_else(|| self.make(w.at));
        self.pl.join(n, m, tie);
        Ok(true)
    }

    /// Coverage, as the check takes it (diagnostics_pathing.rs coverage): spot by spot in order, the first node in sight among
    /// the COVER_TRIES nearest, nearest first, or else the first in sight of the nodes earlier spots of the room saw; a spot
    /// is fine when that node is on the main network.
    fn survey(&mut self) -> Result<(), SohError> {
        let mut seen: Vec<usize> = vec![];
        for i in 0..self.spots.len() {
            let p = self.spots[i].p;
            let mut tried = self.pl.nearest(&p, COVER_TRIES as usize, &self.all);
            tried.extend(seen.iter().copied().filter(|n| !tried.contains(n)).collect::<Vec<_>>());
            let mut node = None;
            for n in tried {
                let to = self.pl.at[n];
                if self.pl.sees(&p, &to)? {
                    node = Some((n, gap2(&p, &to)));
                    break;
                }
            }
            if let Some((n, _)) = node {
                if !seen.contains(&n) {
                    seen.push(n);
                }
            }
            let s = &mut self.spots[i];
            (s.dist, s.ok) = match node {
                Some((n, dist)) => (dist, self.pl.is_main(n)),
                None => (f64::INFINITY, false),
            };
        }
        Ok(())
    }
}

/// Grows the main network through one room, adding only segments that join it; returns whether it added any. 1. The
/// room's nodes on the main network; with none, a link from the room to the nearest main node in sight. 2. What must
/// join: one node of each other piece of the network in the room, a node in each void that has none (the    candidate
/// nearest its middle), and a node over each station's operator, berth and post in the room. Each joins    the nearest of
/// the room's main nodes in sight. 3. Coverage: each spot (as the check takes them) must see, first, a node on the main
/// network. While some doesn't,    and the room has fewer than MAX_ROOM_NODES nodes (all of the network's nodes in the
/// room count, the design's    own and those made in 2), the candidate joined to the room's main nodes that fixes the
/// most spots is added,    joined to the nearest main node it sees; bringing in something from 2 that hasn't joined
/// counts above any number    of spots, and is done past the cap too. The cap limits coverage nodes only: what 2 brings
/// in never waits on it.
fn grow_room(pl: &mut Planner, room: &Room, targets: &[Vec3]) -> Result<bool, SohError> {
    let before = pl.out.len();
    let all: Vec<usize> = (0..pl.at.len()).collect();
    let spots = room.spots.iter().map(|p| Spot { p: *p, dist: f64::INFINITY, ok: false }).collect();
    let mut g = Growing { pl, room, all, local: vec![], spots };
    for i in 0..g.all.len() {
        if g.in_room(&g.pl.at[i])? {
            g.local.push(i);
        }
    }
    let mut own_targets = vec![];
    for t in targets {
        if g.in_room(t)? {
            own_targets.push(*t);
        }
    }
    // 1. The room's foothold on the main network.
    if !g.foothold(&own_targets)? {
        return Ok(false);
    }
    // 2. What must join: of each other piece, its node nearest the room's main nodes; each void with no node; each target.
    let mut pieces: JsMap<usize, Vec<usize>> = JsMap::new();
    for i in g.local.clone() {
        if !g.pl.is_main(i) {
            pieces.get_or_set(g.pl.find(i), Vec::new).push(i);
        }
    }
    let main0 = g.tree();
    let mut wants: Vec<Want> = vec![];
    for nodes in pieces.values() {
        let gap = |i: usize| main0.iter().fold(f64::INFINITY, |m, j| js_min(m, gap2(&g.pl.at[i], &g.pl.at[*j])));
        if let Some(pick) = nodes.iter().copied().reduce(|a, b| if gap(b) < gap(a) { b } else { a }) {
            wants.push(Want { node: Some(pick), at: g.pl.at[pick] });
        }
    }
    for (v, at) in &room.hubs {
        let mut has = false;
        for i in &g.local {
            has = has || is_inside_void(g.pl.d, v, &g.pl.at[*i], flight_state())?;
        }
        if !has {
            wants.push(g.want(at));
        }
    }
    wants.extend(own_targets.iter().map(|t| g.want(t)));
    let mut open = g.still_open(wants, None)?;
    // A door path's end in the room that nothing else meets yet joins the room's network too, so crew coming through the door
    // walk on into the room rather than round by other rooms.
    for e in g.pl.door_ends.iter().copied().collect::<Vec<_>>() {
        if !g.local.contains(&e) || !g.pl.is_main(e) || g.pl.segs[e] > 1 {
            continue;
        }
        let from = g.pl.at[e];
        let tree = g.tree();
        for m in g.pl.nearest(&from, JOIN_TRIES, &tree) {
            let to = g.pl.at[m];
            if m == e {
                continue;
            }
            if let Some(tie) = g.pl.segment(&from, &to)? {
                g.pl.join(e, m, tie);
                break;
            }
        }
    }
    // 3. Coverage.
    g.survey()?;
    // Each candidate's link, worked out when first wanted: the nearest of the room's main nodes it can join, by its place.
    let mut link: BTreeMap<usize, Option<(usize, Option<PartId>)>> = BTreeMap::new();
    loop {
        let bad: Vec<(Vec3, f64)> = g.spots.iter().filter(|s| !s.ok).map(|s| (s.p, s.dist)).collect();
        let full = g.local.len() >= MAX_ROOM_NODES;
        if open.is_empty() && (bad.is_empty() || full) {
            break;
        }
        let weighed = if full { vec![] } else { spread(&bad, WEIGH_SPOTS) };
        let goals: Vec<Vec3> = weighed.iter().map(|s| s.0).chain(open.iter().map(|w| w.at)).collect();
        let to_goal = |c: &Vec3| goals.iter().fold(f64::INFINITY, |m, q| js_min(m, gap2(q, c)));
        let mut order: Vec<(usize, f64)> = room.candidates.iter().enumerate().filter(|(_, c)| g.pl.near(c).is_none()).map(|(i, c)| (i, to_goal(c))).collect();
        order.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut eligible = vec![];
        for (i, _) in order {
            let l = match link.get(&i) {
                Some(l) => *l,
                None => {
                    let tree = g.tree();
                    let l = g.first_fit(&room.candidates[i], 8, &tree)?;
                    link.insert(i, l);
                    l
                }
            };
            if l.is_some() {
                eligible.push(i);
            }
            if eligible.len() >= WEIGH {
                break;
            }
        }
        let mut best: Option<(usize, usize)> = None;
        for i in eligible {
            let c = &room.candidates[i];
            let mut score = 0;
            for w in &open {
                score += if g.pl.segment(c, &w.at)?.is_some() { 1000 * WEIGH_SPOTS } else { 0 };
            }
            for (p, dist) in &weighed {
                score += usize::from(gap2(p, c) < *dist && g.pl.sees(p, c)?);
            }
            if score > 0 && best.is_none_or(|b| score > b.1) {
                best = Some((i, score));
            }
        }
        let Some((i, (m, tie))) = best.and_then(|(i, _)| Some((i, link.get(&i).copied()??))) else { break };
        let n = g.make(room.candidates[i]);
        g.pl.join(n, m, tie);
        open = g.still_open(open, Some(n))?;
        g.survey()?;
        // A candidate with no link may join the new node.
        link.retain(|_, l| l.is_some());
    }
    // A network still one node (a room alone, with nothing to join): a segment to the candidate in sight furthest from it, so
    // that it is a path.
    if let Some(m) = g.pl.main.filter(|m| g.pl.segs[*m] == 0 && g.local.contains(m)) {
        let to = g.pl.at[m];
        let mut far = room.candidates.clone();
        far.sort_by(|a, b| gap2(b, &to).total_cmp(&gap2(a, &to)));
        for c in far {
            if g.pl.near(&c).is_some() {
                continue;
            }
            if let Some(tie) = g.pl.segment(&c, &to)? {
                let n = g.make(c);
                g.pl.join(n, m, tie);
                break;
            }
        }
    }
    Ok(g.pl.out.len() > before)
}

/// The segments that grow the design's network through its rooms (see generate_walk_paths).
fn plan(d: &Arc<Design>) -> Result<Vec<NewSegment>, SohError> {
    let rooms = rooms_of(d)?;
    if rooms.is_empty() {
        return Ok(vec![]);
    }
    let mut pl = Planner::new(d, &rooms)?;
    let targets = target_points(d)?;
    // Rooms in part order, again and again until nothing changes: a room with no foothold on the main network may get one once
    // a room beside it has been grown.
    for _ in 0..=rooms.len() + 1 {
        let mut changed = false;
        for r in &rooms {
            changed = grow_room(&mut pl, r, &targets)? || changed;
        }
        if !changed {
            break;
        }
    }
    Ok(pl.out)
}
