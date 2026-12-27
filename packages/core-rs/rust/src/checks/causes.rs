// SPDX-License-Identifier: MIT
//! Causes: what the checks found, put together as a person would say it. The checks speak part by part, and that is what repairs, Claude and
//! the tests take. Someone who asks "will this ship work?" wants one line a cause: what is wrong, where, how bad, and where to mend it.
//!
//! `FAMILIES` is the table: which findings come from one cause, and what each does to the ship when its check didn't measure it
//! (`Problem.weight`). A finding nobody would notice is a `Detail`: it is kept apart, and told on asking. The words are the app's
//! (packages/app/src/shared/text.ts, `causes`), by the id of the finding a cause is named by.
//!
//! What the user ignores (companion/ignored.rs) is parted from the rest here and nowhere else: whoever lists, counts or marks problems reads
//! `causes`, and has the ignored ones apart.

use crate::checks::problem::{Problem, Severity, Weight};
use crate::companion::ignored::{place_parts, IgnoreMark};
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::{DOOR, CONSOLE_TRANSPORTER, LANDING_GEAR, ROOM, ROOM_VOID, STATION_TRANSPORTER, TURRET};
use crate::format::parts::{PartBody, PartId};
use crate::geometry::obstruction::live_of;
use crate::geometry::state::flight_state;
use crate::geometry::voids::{tie_of, void_containing, VoidKind};
use crate::planned::Makers;
use crate::vec3::Vec3;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

named! {
    /// Where in the app a cause is worked on.
    pub enum Area {
        Shape = "shape",
        Rooms = "rooms",
        Look = "look",
        Systems = "systems",
    }
}

named! {
    /// What a cause is about: a topic with none is fine, and is said so in one line.
    pub enum Topic {
        Size = "size",
        Hull = "hull",
        Systems = "systems",
        Rooms = "rooms",
        Doors = "doors",
        Crew = "crew",
        Gear = "gear",
        Turrets = "turrets",
        Look = "look",
    }
}

/// Findings of one cause: the first of them that is there names it.
struct Family {
    topic: Topic,
    area: Area,
    ids: &'static [(&'static str, Weight)],
}

const fn family(topic: Topic, area: Area, ids: &'static [(&'static str, Weight)]) -> Family {
    Family { topic, area, ids }
}

use Weight::{Breaks, Detail, Shows, Stops};

/// Every finding there is, each in one family (a test compares them with the catalogue and the interior's list). One that isn't here stands
/// for itself, by its severity.
const FAMILIES: &[Family] = &[
    // The blueprint
    family(Topic::Systems, Area::Systems, &[("name-blank", Stops), ("name-invalid", Stops)]),
    family(
        Topic::Size,
        Area::Look,
        &[
            ("memory-size-exceeded", Stops),
            ("compressed-size-exceeded", Stops),
            ("compressed-size-near-limit", Breaks),
            ("memory-size-high", Detail),
            ("compressed-size-high", Detail),
            ("memory-size", Detail),
            ("compressed-size", Detail),
            ("triangle-budget", Detail),
        ],
    ),
    family(Topic::Size, Area::Shape, &[("ground-spawn-all", Detail), ("ground-spawn-sides", Detail)]),
    family(Topic::Systems, Area::Shape, &[("skipping-remainder-of-analysis", Detail), ("skipping-detailed-analysis", Detail), ("success", Detail)]),
    // The hull
    family(Topic::Hull, Area::Shape, &[("no-hull", Stops), ("no-hull-parts", Stops)]),
    family(
        Topic::Hull,
        Area::Shape,
        &[
            ("hull-too-big", Stops),
            ("hull-out-of-bounds-port", Stops),
            ("hull-out-of-bounds-starboard", Stops),
            ("hull-out-of-bounds-aft", Stops),
            ("hull-out-of-bounds-forward", Stops),
            ("hull-out-of-bounds-below", Stops),
            ("hull-out-of-bounds-aloft", Stops),
            ("model-out-of-bounds-port", Stops),
            ("model-out-of-bounds-starboard", Stops),
            ("model-out-of-bounds-aft", Stops),
            ("model-out-of-bounds-forward", Stops),
            ("model-out-of-bounds-below", Stops),
            ("model-out-of-bounds-aloft", Stops),
        ],
    ),
    family(
        Topic::Hull,
        Area::Shape,
        &[
            ("cg-outside-port", Stops),
            ("cg-outside-starboard", Stops),
            ("cg-outside-aft", Stops),
            ("cg-outside-forward", Stops),
            ("cg-outside-below", Stops),
            ("cg-outside-aloft", Stops),
        ],
    ),
    family(Topic::Hull, Area::Shape, &[("hull-separate", Stops)]),
    family(
        Topic::Hull,
        Area::Shape,
        &[("outside-hull", Stops), ("mesh-outside-hull", Stops), ("loose-part-outside-hull", Stops), ("lift-outside-hull-older-clients", Detail)],
    ),
    family(Topic::Hull, Area::Shape, &[("duplicate-part", Stops), ("duplicate-berth-or-path", Detail)]),
    family(Topic::Hull, Area::Shape, &[("associated-part-missing", Stops), ("service-panel-unassociated", Stops)]),
    family(Topic::Hull, Area::Systems, &[("hull-unstreamlined", Breaks)]),
    family(Topic::Hull, Area::Shape, &[("piece-inside-out", Shows)]),
    family(Topic::Hull, Area::Shape, &[("degenerate-faces", Detail), ("hull-t-junctions", Detail), ("sliver-faces", Detail)]),
    // Systems
    family(Topic::Systems, Area::Systems, &[("volumes-over-hull", Stops)]),
    family(Topic::Systems, Area::Systems, &[("no-maneuver-drive", Stops)]),
    family(Topic::Systems, Area::Systems, &[("no-power-plant", Stops)]),
    family(Topic::Systems, Area::Systems, &[("no-capacitor", Stops)]),
    family(Topic::Systems, Area::Systems, &[("no-fuel", Stops)]),
    family(Topic::Systems, Area::Systems, &[("no-life-support", Stops), ("life-support-inadequate", Stops)]),
    family(Topic::Systems, Area::Systems, &[("no-gravity", Breaks), ("hangar-no-gravity", Breaks)]),
    family(Topic::Systems, Area::Rooms, &[("no-helm", Stops)]),
    family(Topic::Systems, Area::Systems, &[("starship-no-ftl", Stops), ("ftl-drive-inadequate", Stops), ("ftl-drive-barely-adequate", Detail)]),
    family(Topic::Systems, Area::Rooms, &[("multiple-wormhole-drives", Stops), ("multiple-warp-drives", Stops)]),
    family(
        Topic::Systems,
        Area::Systems,
        &[
            ("ftl-capacitor-inadequate", Stops),
            ("energy-bay-capacitor-inadequate", Stops),
            ("harvester-bay-capacitor-inadequate", Stops),
            ("tractor-beam-capacitor-inadequate", Stops),
            ("capacitor-inadequate", Breaks),
            ("energy-bay-capacitor-once", Breaks),
            ("harvester-bay-capacitor-once", Breaks),
        ],
    ),
    family(Topic::Systems, Area::Systems, &[("power-plant-inadequate", Breaks)]),
    family(Topic::Systems, Area::Systems, &[("warp-not-sustained", Breaks)]),
    family(Topic::Systems, Area::Systems, &[("vertical-acceleration-weak", Breaks)]),
    family(Topic::Systems, Area::Rooms, &[("engineer-needed", Breaks)]),
    family(Topic::Systems, Area::Rooms, &[("sensor-no-station", Stops), ("sensor-no-volume", Breaks)]),
    family(Topic::Systems, Area::Rooms, &[("shield-no-station", Stops), ("shield-no-volume", Breaks)]),
    family(Topic::Systems, Area::Rooms, &[("bay-needs-sensor", Stops)]),
    family(Topic::Systems, Area::Systems, &[("weapon-bay-no-volume", Stops)]),
    family(Topic::Systems, Area::Rooms, &[("too-many-command-stations", Stops), ("too-many-transporters", Stops), ("too-many-stations-of-type", Stops), ("too-many-turrets", Stops)]),
    family(Topic::Systems, Area::Rooms, &[("transporters-share-room", Stops)]),
    family(Topic::Systems, Area::Rooms, &[("transporter-not-working", Breaks)]),
    family(Topic::Systems, Area::Rooms, &[("transporter-pad-no-room", Breaks)]),
    family(Topic::Crew, Area::Rooms, &[("laid-on-edge", Breaks)]),
    family(Topic::Systems, Area::Rooms, &[("hold-no-access", Breaks)]),
    family(Topic::Systems, Area::Rooms, &[("no-mission-status", Detail)]),
    // Rooms
    family(Topic::Rooms, Area::Rooms, &[("no-room-voids", Stops), ("room-not-walked", Breaks)]),
    family(
        Topic::Rooms,
        Area::Rooms,
        &[
            ("void-not-closed", Breaks),
            ("void-not-planar", Breaks),
            ("walked-faces-coincide", Breaks),
            ("walked-stacked", Breaks),
            ("patch-gap", Breaks),
            ("walked-short", Breaks),
            ("void-shell-open", Detail),
            ("void-faces-not-planar", Detail),
        ],
    ),
    family(Topic::Rooms, Area::Rooms, &[("environment-void", Detail)]),
    family(Topic::Rooms, Area::Rooms, &[("void-past-wall", Shows), ("void-without-room", Detail)]),
    family(Topic::Rooms, Area::Rooms, &[("room-edge-open", Breaks), ("walked-off-ship", Breaks)]),
    family(Topic::Rooms, Area::Rooms, &[("floor-on-room-below", Breaks), ("floor-thin", Breaks)]),
    family(Topic::Rooms, Area::Rooms, &[("rooms-gap", Breaks)]),
    family(Topic::Rooms, Area::Rooms, &[("rooms-apart", Breaks)]),
    family(Topic::Rooms, Area::Rooms, &[("trim-short", Breaks)]),
    family(Topic::Rooms, Area::Rooms, &[("room-not-checked", Shows)]),
    family(Topic::Rooms, Area::Rooms, &[("filled-kept", Shows)]),
    family(Topic::Rooms, Area::Rooms, &[("platform-outside", Shows)]),
    family(Topic::Rooms, Area::Rooms, &[("rooms-overlap", Shows)]),
    family(Topic::Rooms, Area::Rooms, &[("corridor-folds", Breaks)]),
    family(Topic::Rooms, Area::Rooms, &[("steps-not-walked", Breaks)]),
    family(Topic::Rooms, Area::Rooms, &[("barrier-tied", Breaks), ("barrier-past-hull", Breaks)]),
    // Its own, as it breaks play where a station is in the room (ship_parts.rs seats_in).
    family(Topic::Rooms, Area::Rooms, &[("room-void-no-group", Shows)]),
    family(Topic::Rooms, Area::Rooms, &[("room-mesh-no-group", Shows), ("lift-no-group", Shows), ("window-no-group", Shows)]),
    family(Topic::Rooms, Area::Rooms, &[("room-named-hull", Shows)]),
    family(Topic::Rooms, Area::Rooms, &[("kit-unlit", Shows)]),
    family(Topic::Rooms, Area::Rooms, &[("room-turned-unlit", Shows)]),
    family(Topic::Rooms, Area::Rooms, &[("room-outgrown", Shows)]),
    family(Topic::Rooms, Area::Rooms, &[("room-no-way-in", Breaks)]),
    family(Topic::Rooms, Area::Rooms, &[("room-dark-ceiling", Shows)]),
    family(Topic::Rooms, Area::Rooms, &[("pieces-cross", Shows)]),
    family(Topic::Rooms, Area::Rooms, &[("wall-gap", Shows)]),
    family(Topic::Rooms, Area::Rooms, &[("face-turned", Shows)]),
    family(Topic::Rooms, Area::Rooms, &[("floor-not-meant", Shows)]),
    family(Topic::Rooms, Area::Rooms, &[("void-state-only", Detail)]),
    family(Topic::Rooms, Area::Rooms, &[("launcher-exit-inside", Breaks), ("launcher-door-shared", Breaks)]),
    family(Topic::Rooms, Area::Rooms, &[("runway-no-spot", Breaks), ("parking-not-in-room", Breaks)]),
    // Doors and lifts
    family(Topic::Doors, Area::Rooms, &[("void-gap", Breaks), ("door-open-no-room-void", Detail)]),
    family(Topic::Doors, Area::Rooms, &[("door-no-open-state", Breaks), ("no-doors", Detail)]),
    family(Topic::Doors, Area::Rooms, &[("hull-door-open-no-hull-void", Breaks), ("hull-door-outside", Breaks), ("hull-door-not-boardable", Breaks)]),
    family(Topic::Doors, Area::Rooms, &[("door-no-collision", Breaks), ("door-shut-void-passes", Breaks)]),
    family(Topic::Doors, Area::Rooms, &[("door-switch-origin", Breaks), ("door-switch-unset", Breaks), ("door-switch-unreachable", Breaks), ("door-switch-far", Breaks)]),
    family(Topic::Doors, Area::Rooms, &[("remote-door-no-inside-path", Breaks)]),
    family(Topic::Doors, Area::Rooms, &[("door-leaf-hits", Shows)]),
    family(Topic::Doors, Area::Rooms, &[("door-wall-uncut", Shows)]),
    family(Topic::Doors, Area::Rooms, &[("door-state-empty", Shows), ("door-states-missing", Detail), ("door-leaf-outside-wall", Detail)]),
    family(Topic::Doors, Area::Rooms, &[("doorway-low", Shows), ("door-low", Shows), ("low-headroom", Shows), ("door-narrow", Detail)]),
    family(Topic::Doors, Area::Rooms, &[("ramp-side-step", Shows), ("ramp-boarding-snap", Shows), ("ramp-boarding-air", Detail)]),
    family(Topic::Doors, Area::Rooms, &[("lift-no-stops", Stops), ("lift-stop-no-door", Stops), ("lift-door-no-stop", Stops), ("lift-stop-name-twice", Breaks)]),
    family(Topic::Doors, Area::Rooms, &[("lift-doorway-in-car", Breaks), ("lift-doorway-idle", Breaks)]),
    // Crew
    family(Topic::Crew, Area::Rooms, &[("no-paths", Breaks)]),
    family(Topic::Crew, Area::Rooms, &[("path-blocked-both-ends", Stops), ("path-end-blocked", Stops)]),
    family(
        Topic::Crew,
        Area::Rooms,
        &[
            ("network-split", Breaks),
            ("room-node-dead-end", Breaks),
            ("room-no-crossing", Breaks),
            ("lift-stop-dropped", Breaks),
            ("station-unreachable", Breaks),
            ("berth-unreachable", Breaks),
            ("post-unreachable", Breaks),
            ("path-near-miss", Detail),
        ],
    ),
    family(Topic::Crew, Area::Rooms, &[("room-uncovered", Breaks), ("room-coverage-unchecked", Detail)]),
    family(Topic::Crew, Area::Rooms, &[("path-through-solid", Breaks), ("door-path-end-in-door-void", Breaks), ("hatch-crossed-open", Breaks)]),
    family(Topic::Crew, Area::Rooms, &[("door-path-untied", Breaks), ("decor-door-blocks-path", Breaks)]),
    family(Topic::Crew, Area::Rooms, &[("door-no-path", Breaks), ("door-unused", Detail)]),
    family(Topic::Crew, Area::Rooms, &[("exit-unreachable", Breaks), ("no-hull-doors", Breaks), ("no-walk-exit", Detail)]),
    family(Topic::Crew, Area::Rooms, &[("ladder-points-down", Shows)]),
    family(Topic::Crew, Area::Rooms, &[("weightless-climb", Breaks)]),
    family(Topic::Crew, Area::Rooms, &[("seat-arrival", Breaks)]),
    family(Topic::Crew, Area::Rooms, &[("lift-no-backup", Detail)]),
    family(Topic::Crew, Area::Rooms, &[("no-captain-berth", Breaks), ("no-officer-berth", Breaks), ("crew-berths-short", Breaks), ("troop-berths-short", Breaks)]),
    family(Topic::Crew, Area::Rooms, &[("too-many-citizen-posts", Stops), ("too-many-troop-posts", Stops), ("too-many-livestock-posts", Stops), ("livestock-posts-random", Detail)]),
    family(
        Topic::Crew,
        Area::Rooms,
        &[
            ("operator-in-wall", Shows),
            ("operator-seated-at-floor", Shows),
            ("operator-no-seat", Shows),
            ("operator-off-floor", Shows),
            ("operator-faces-away", Shows),
            ("operator-screen-hidden", Shows),
            ("operator-below-screen", Shows),
            ("operator-below-window", Shows),
        ],
    ),
    // Landing gear
    family(Topic::Gear, Area::Shape, &[("gear-out", Stops)]),
    family(Topic::Gear, Area::Shape, &[("gear-refused", Stops)]),
    family(Topic::Gear, Area::Shape, &[("gear-blocks-way", Breaks)]),
    family(Topic::Gear, Area::Shape, &[("gear-no-obstruction", Breaks)]),
    family(Topic::Gear, Area::Shape, &[("gear-below-hull", Shows), ("gear-uneven", Shows)]),
    family(
        Topic::Gear,
        Area::Shape,
        &[("gear-flying-apart", Shows), ("gear-covers-opening", Shows), ("gear-through-hull", Shows), ("gear-pieces-cross", Shows), ("gear-step-old", Shows)],
    ),
    // Turrets
    family(Topic::Turrets, Area::Shape, &[("turret-no-module", Stops)]),
    family(Topic::Turrets, Area::Shape, &[("turret-no-screen", Breaks)]),
    family(Topic::Turrets, Area::Shape, &[("turret-shots-unknown", Breaks)]),
    family(Topic::Turrets, Area::Shape, &[("turret-view-turned", Breaks)]),
    family(Topic::Turrets, Area::Shape, &[("turret-piece-out", Shows), ("turret-unused-frames", Detail)]),
    // The look
    family(Topic::Look, Area::Look, &[("face-empty-slot", Shows), ("texture-library-unknown", Shows)]),
    family(Topic::Look, Area::Look, &[("image-over-designer-limit", Shows), ("image-over-write-limit", Shows)]),
    family(Topic::Look, Area::Look, &[("effect-unknown", Shows)]),
    family(Topic::Look, Area::Look, &[("image-undecodable", Detail), ("texture-state-unreadable", Detail)]),
    family(Topic::Look, Area::Shape, &[("normal-against-facing", Shows), ("normals-stale", Shows), ("inconsistent-winding", Shows)]),
    family(Topic::Look, Area::Shape, &[("ragged-seam", Shows)]),
    family(Topic::Look, Area::Shape, &[("thin-wedges", Shows)]),
    family(Topic::Look, Area::Shape, &[("flat-bands", Shows)]),
    family(Topic::Look, Area::Shape, &[("light-breaks", Shows)]),
];

/// These are notes when nobody loses anything by them: a turret that may be decor, a hull not made to land, a porch on the hull.
const NOTE_IS_DETAIL: &[&str] = &["turret-no-screen", "hull-unstreamlined", "walked-off-ship", "door-state-empty"];

/// Each finding with the topic, the place to mend it, and its weight where no check measures it.
pub fn weights() -> impl Iterator<Item = (&'static str, Weight)> {
    FAMILIES.iter().flat_map(|f| f.ids.iter().copied())
}

/// How a cause can be mended by Drydock.
#[derive(Clone)]
pub struct Mend {
    /// The repair's id, or for the interior's checks the edit's.
    pub name: String,
    /// Whether it mends every finding of the cause.
    pub all: bool,
}

#[derive(Clone)]
pub struct Cause {
    /// The finding it is named by, whose words tell it.
    pub id: String,
    pub weight: Weight,
    pub topic: Topic,
    pub area: Area,
    /// The findings it stands for, by their places in the list given, the worst first.
    pub problems: Vec<u32>,
    /// The rooms it is in, by name, in the order found.
    pub rooms: Vec<String>,
    pub parts: Vec<PartId>,
    pub points: Vec<Vec3>,
    /// The largest distance its findings measured, in feet.
    pub far: Option<f64>,
    pub mend: Option<Mend>,
    pub ignore: Ignore,
}

/// The marks that ignore a cause; none of what stops the ship, nor of what is ignored already.
#[derive(Clone, Default)]
pub struct Ignore {
    /// For the whole kind: one for each check that found something of it.
    pub all: Vec<IgnoreMark>,
    /// For each of the cause's findings alone, in their order; its `count` tells how many findings are the same place and go together.
    pub each: Vec<Option<IgnoreMark>>,
}

/// Something the user ignores that is there now.
#[derive(Clone)]
pub struct Ignored {
    pub cause: Cause,
    /// Whether the kind is ignored, or this place alone.
    pub kind: bool,
    /// How many of its findings are details, which the list counts apart from the rest.
    pub details: u32,
    /// The marks to take off to have it shown again.
    pub marks: Vec<IgnoreMark>,
}

#[derive(Clone)]
pub struct Causes {
    /// What stops the ship, then what breaks in play, then what only shows; the details last. Nothing that is ignored.
    pub causes: Vec<Cause>,
    /// What is ignored, in the same order: a kind as one, a place as one.
    pub ignored: Vec<Ignored>,
    /// The topics the ship has with nothing but details; one with something ignored that is more isn't among them.
    pub fine: Vec<Topic>,
}

fn place_of(id: &str) -> Option<(usize, usize)> {
    FAMILIES.iter().enumerate().find_map(|(f, x)| x.ids.iter().position(|(i, _)| *i == id).map(|i| (f, i)))
}

/// What the ship has, where a finding's weight hangs on it.
struct Ship {
    rooms: usize,
    transporter: bool,
    cut_off: bool,
}

/// A finding's weight: what blocks Finalize stops the ship; else what its check measured; else the table's.
fn weight_of(p: &Problem, at: Option<(usize, usize)>, ship: &Ship) -> Weight {
    if p.blocks_finalize {
        return Stops;
    }
    if let Some(w) = p.weight {
        return w;
    }
    if p.severity == Severity::Note && NOTE_IS_DETAIL.contains(&p.id.as_str()) {
        return Detail;
    }
    match p.id.as_str() {
        // In a ship of one room crew walk straight to where they go (AuScParts::Route, OpenShoresMain@063e763
        // src/lib/data/designs/auscparts.cpp:7656-7821).
        "no-paths" if ship.rooms <= 1 => Detail,
        "no-hull-doors" if ship.transporter => Detail,
        // Two path ends that nearly meet matter where the paths are in pieces.
        "path-near-miss" if ship.cut_off => Breaks,
        _ => match (at, p.severity) {
            (Some((f, i)), _) => FAMILIES[f].ids[i].1,
            (None, Severity::Error | Severity::Warning) => Breaks,
            (None, Severity::Note) => Detail,
        },
    }
}

/// The room a finding is in: the name its rooms' parts have, else the room its first point is in.
fn rooms_of(d: &Arc<Design>, p: &Problem) -> Vec<String> {
    let name = |id: &PartId| {
        let q = d.parts.held(*id).filter(|q| matches!(q.ty, ROOM | ROOM_VOID))?;
        q.header.group.as_deref().map(String::from_utf16_lossy).filter(|n| !n.is_empty() && n != "Hull")
    };
    let mut out: Vec<String> = vec![];
    for n in p.parts.iter().filter_map(name) {
        if !out.contains(&n) {
            out.push(n);
        }
    }
    if out.is_empty() {
        for at in p.points.iter().flatten().take(4) {
            let held = guarded(|| void_containing(d, at, flight_state(), Some(&[VoidKind::Room]), None), None).unwrap_or(None);
            if let Some(n) = held.and_then(|v| name(&v.id)) {
                return vec![n];
            }
        }
    }
    out
}

/// A finding with what the table and the ship make of it.
struct Finding {
    n: usize,
    weight: Weight,
    at: Option<(usize, usize)>,
}

/// The findings that stand together: a family's that are listed, and its details, by the family; one of no family by its id.
type Kin<'a> = (Option<usize>, &'a str);

fn kin<'a>(x: &Finding, found: &'a [Problem]) -> Kin<'a> {
    (x.at.map(|a| a.0), if x.at.is_some() { "" } else { &found[x.n].id })
}

/// What is ignored of what: nothing, the kind, or by a place's mark (its number).
#[derive(Clone, Copy, PartialEq)]
enum By {
    Kind,
    Place(usize),
}

/// The cause of findings that stand together, its marks left out.
fn cause_of(d: &Arc<Design>, found: &[Problem], of: &mut [&Finding]) -> Option<Cause> {
    of.sort_by_key(|x| (x.weight.order(), x.at.map_or(0, |a| a.1), x.n));
    let of_cause = || of.iter().map(|x| &found[x.n]);
    let (first, worst) = (of_cause().next()?, of.first()?);
    let (topic, area) = worst.at.map_or((Topic::Hull, Area::Shape), |(f, _)| (FAMILIES[f].topic, FAMILIES[f].area));
    let mut rooms: Vec<String> = vec![];
    if matches!(topic, Topic::Rooms | Topic::Doors | Topic::Crew) {
        for n in of_cause().flat_map(|p| rooms_of(d, p)) {
            if !rooms.contains(&n) {
                rooms.push(n);
            }
        }
    }
    let mut seen = HashSet::new();
    let parts = of_cause().flat_map(|p| p.parts.iter().copied()).filter(|id| seen.insert(*id)).collect();
    let name = of_cause().find_map(|p| p.repair.clone());
    let mend = name.map(|name| Mend { all: of_cause().all(|p| p.repair.as_ref() == Some(&name)), name });
    Some(Cause {
        id: first.id.clone(),
        weight: worst.weight,
        topic,
        area,
        rooms,
        parts,
        points: of_cause().flat_map(|p| p.points.iter().flatten().copied()).collect(),
        far: of_cause().filter(|p| p.id == first.id).filter_map(|p| p.far).reduce(f64::max),
        mend,
        problems: of.iter().map(|x| x.n as u32).collect(),
        ignore: Ignore::default(),
    })
}

/// Puts each of `all` with those of its key, in the order found.
fn grouped<'a, K: PartialEq>(all: impl Iterator<Item = (K, &'a Finding)>) -> Vec<(K, Vec<&'a Finding>)> {
    let mut by: Vec<(K, Vec<&Finding>)> = vec![];
    for (key, x) in all {
        match by.iter_mut().find(|g| g.0 == key) {
            Some(g) => g.1.push(x),
            None => by.push((key, vec![x])),
        }
    }
    by
}

/// The causes of what the checks found in `d`: `found` is check_design's list, with what the interior's checks and the gear's record add.
/// What `c` has the user ignore is apart.
pub fn causes_of(d: &Arc<Design>, c: &Companion, found: &[Problem]) -> Result<Causes, SohError> {
    let rooms: HashSet<Vec<u16>> = live_of(d, &[ROOM_VOID]).into_iter().filter(|v| tie_of(v).0 == PartId(0)).map(|v| v.header.group.as_deref().unwrap_or_default().to_vec()).collect();
    let is = |ids: &[&str]| found.iter().any(|p| ids.contains(&p.id.as_str()));
    let ship = Ship { rooms: rooms.len(), transporter: !live_of(d, &[STATION_TRANSPORTER, CONSOLE_TRANSPORTER]).is_empty(), cut_off: is(&["network-split", "room-node-dead-end", "room-no-crossing"]) };

    let findings: Vec<Finding> = found
        .iter()
        .enumerate()
        .filter(|(_, p)| p.id != "success")
        .map(|(n, p)| {
            let at = place_of(&p.id);
            Finding { n, weight: weight_of(p, at, &ship), at }
        })
        .collect();

    // The mark of each place: how many findings it is for, and the worst of them.
    let place = |x: &Finding| (found[x.n].id.as_str(), place_parts(&found[x.n].parts));
    let mut places: HashMap<(&str, Vec<PartId>), (u32, Weight)> = HashMap::new();
    for x in findings.iter().filter(|x| x.weight != Stops) {
        let of = places.entry(place(x)).or_insert((0, x.weight));
        *of = (of.0 + 1, if x.weight.order() < of.1.order() { x.weight } else { of.1 });
    }
    let marks: &[IgnoreMark] = c.ignored.as_ref().map_or(&[], |l| l);
    let ignored_by = |x: &Finding| -> Option<By> {
        let mut own = marks.iter().enumerate().filter(|(_, m)| m.check == found[x.n].id && m.holds(x.weight)).peekable();
        own.peek()?;
        let key = place(x);
        let mut by = None;
        for (i, m) in own {
            match &m.parts {
                None => return Some(By::Kind),
                Some(parts) if *parts == key.1 && places.get(&key).is_some_and(|n| n.0 <= m.count) => by = by.or(Some(By::Place(i))),
                Some(_) => {}
            }
        }
        by
    };
    let (hidden, shown): (Vec<_>, Vec<_>) = findings.iter().map(|x| (ignored_by(x), x)).partition(|(by, _)| by.is_some());

    let mut causes: Vec<Cause> = vec![];
    for (_, mut of) in grouped(shown.into_iter().map(|(_, x)| ((kin(x, found), x.weight == Detail), x))) {
        let Some(cause) = cause_of(d, found, &mut of) else { continue };
        let each = of.iter().map(|x| {
            let (check, parts) = place(x);
            let (count, weight) = *places.get(&(check, parts.clone())).filter(|_| x.weight != Stops)?;
            Some(IgnoreMark { check: check.to_owned(), parts: Some(parts), count, weight, extra: None })
        });
        let mut all: Vec<IgnoreMark> = vec![];
        for x in of.iter().filter(|_| cause.weight != Stops) {
            // The worst comes first.
            if !all.iter().any(|m| m.check == found[x.n].id) {
                all.push(IgnoreMark { check: found[x.n].id.clone(), parts: None, count: 1, weight: x.weight, extra: None });
            }
        }
        causes.push(Cause { ignore: Ignore { all, each: each.collect() }, ..cause });
    }
    let mut ignored: Vec<Ignored> = vec![];
    for ((_, by), mut of) in grouped(hidden.into_iter().filter_map(|(by, x)| Some(((kin(x, found), by?), x)))) {
        let Some(cause) = cause_of(d, found, &mut of) else { continue };
        let theirs = match by {
            By::Place(i) => vec![marks[i].clone()],
            By::Kind => marks.iter().filter(|m| m.parts.is_none() && of.iter().any(|x| found[x.n].id == m.check)).cloned().collect(),
        };
        let details = of.iter().filter(|x| x.weight == Detail).count() as u32;
        ignored.push(Ignored { details, cause, kind: by == By::Kind, marks: theirs });
    }
    // Within a weight, the cause with the most findings doesn't come first: the table's order does, from the hull to the look.
    let rank = |c: &Cause| (c.weight.order(), place_of(&c.id).unwrap_or((usize::MAX, 0)));
    causes.sort_by_key(rank);
    ignored.sort_by_key(|x| rank(&x.cause));

    let has = |t: Topic| match t {
        Topic::Doors => !live_of(d, &[DOOR]).is_empty(),
        Topic::Gear => !live_of(d, &[LANDING_GEAR]).is_empty(),
        Topic::Turrets => !live_of(d, &[TURRET]).is_empty(),
        Topic::Rooms | Topic::Crew => !rooms.is_empty(),
        Topic::Hull => d.parts.iter().any(|p| matches!(&p.body, PartBody::List { mesh, .. } if mesh.faces() > 0)),
        Topic::Size | Topic::Systems | Topic::Look => true,
    };
    let fine = Topic::ALL.iter().copied().filter(|t| has(*t) && !causes.iter().chain(ignored.iter().map(|x| &x.cause)).any(|c| c.topic == *t && c.weight != Detail)).collect();
    Ok(Causes { causes, ignored, fine })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::catalogue::problem_ids;
    use crate::checks::operators::OPERATOR_NOTE_IDS;
    use crate::checks::problem::designer;
    use crate::companion::{empty_companion, ignored::apply_set_ignored};
    use crate::format::{design::DesignType, new_design::new_design};
    use crate::interior::checks::INTERIOR_CHECKS;

    /// Each check's finding stands in the table once, and the table has no other; what blocks Finalize stops the ship there too.
    #[test]
    fn every_finding_has_its_place() {
        let mut table: Vec<&str> = weights().map(|x| x.0).collect();
        let known = problem_ids();
        let mut ids: Vec<&str> = known.keys().map(String::as_str).chain(INTERIOR_CHECKS.iter().map(|c| c.id)).chain(OPERATOR_NOTE_IDS.iter().copied()).collect();
        table.sort_unstable();
        ids.sort_unstable();
        assert_eq!(table, ids);
        for (id, w) in weights() {
            assert!(known.get(&id.to_owned()).is_none_or(|x| !x.blocks_finalize || w == Stops), "{id}");
        }
    }

    /// Many findings of one cause are one line with all their parts; one nobody would notice stands apart; what isn't there is fine.
    #[test]
    fn findings_of_one_cause_are_one() {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let one = |id: &str, severity, part: u16| designer(id, severity, String::new(), String::new(), String::new(), &[PartId(part)]);
        let found = [
            one("success", Severity::Note, 1),
            one("post-unreachable", Severity::Warning, 2),
            one("network-split", Severity::Warning, 3),
            one("door-leaf-hits", Severity::Warning, 4).weighing(Shows).by(0.3),
            one("door-leaf-hits", Severity::Note, 5).weighing(Detail),
            one("door-leaf-hits", Severity::Warning, 6).weighing(Shows).by(0.5),
            Problem { blocks_finalize: true, ..one("no-helm", Severity::Error, 7) },
        ];
        let got = causes_of(&d, &empty_companion(), &found).unwrap();
        let seen: Vec<_> = got.causes.iter().map(|c| (c.id.as_str(), c.weight, c.problems.clone(), c.far)).collect();
        assert_eq!(
            seen,
            [
                ("no-helm", Stops, vec![6], None),
                ("network-split", Breaks, vec![2, 1], None),
                ("door-leaf-hits", Shows, vec![3, 5], Some(0.5)),
                ("door-leaf-hits", Detail, vec![4], None),
            ]
        );
        assert!(got.fine.contains(&Topic::Size) && !got.fine.contains(&Topic::Systems));
    }

    /// A place ignored leaves the others; a kind takes the later ones too; one more finding at a place, a worse one, or one that stops the
    /// ship shows again.
    #[test]
    fn what_is_ignored_stands_apart() {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let one = |id: &str, weight, parts: &[u16]| {
            let parts: Vec<PartId> = parts.iter().map(|id| PartId(*id)).collect();
            designer(id, Severity::Warning, String::new(), String::new(), String::new(), &parts).weighing(weight)
        };
        let of = |c: &Arc<Companion>, found: &[Problem]| {
            let got = causes_of(&d, c, found).unwrap();
            let shown: Vec<Vec<u32>> = got.causes.iter().map(|c| c.problems.clone()).collect();
            (shown, got.ignored.iter().map(|x| (x.kind, x.cause.problems.clone())).collect::<Vec<_>>(), got)
        };
        let none = empty_companion();
        let found = [one("door-leaf-hits", Shows, &[7, 4]), one("door-leaf-hits", Shows, &[5]), one("door-leaf-hits", Detail, &[6])];
        let (_, _, got) = of(&none, &found);

        // One place: known by its parts in any order, wherever it is and whatever it says.
        let place = got.causes[0].ignore.each[0].clone().unwrap();
        let c = apply_set_ignored(&none, &[place], true).unwrap();
        let moved = Problem { title: "other".into(), points: Some(vec![[1.0, 2.0, 3.0]]), ..one("door-leaf-hits", Shows, &[4, 7]) };
        let (shown, ignored, got) = of(&c, &[found[1].clone(), moved.clone()]);
        assert_eq!((shown, ignored), (vec![vec![0]], vec![(false, vec![1])]));
        assert!(!got.fine.contains(&Topic::Doors));
        // One more there, or a worse one: nobody ignored that.
        assert_eq!(of(&c, &[moved.clone(), moved]).0, [[0, 1]]);
        assert_eq!(of(&c, &[one("door-leaf-hits", Breaks, &[4, 7])]).0, [[0]]);
        // Both of a place are ignored together.
        let twice = [found[1].clone(), found[1].clone(), found[0].clone()];
        let both = of(&none, &twice).2.causes[0].ignore.each[0].clone().unwrap();
        assert_eq!(both.count, 2);
        assert_eq!(of(&apply_set_ignored(&none, &[both], true).unwrap(), &twice).0, [[2]]);

        // The kind: the later ones and the details too, and all of it comes back at once.
        let c = apply_set_ignored(&c, &of(&none, &found).2.causes[0].ignore.all, true).unwrap();
        let more = [&found[..], &[one("door-leaf-hits", Shows, &[9])]].concat();
        let (shown, ignored, got) = of(&c, &more);
        assert_eq!((shown.len(), ignored), (0, vec![(true, vec![0, 1, 3, 2])]));
        // Counted as the list did: three places, and a detail.
        assert_eq!(got.ignored[0].details, 1);
        let back = apply_set_ignored(&c, &got.ignored[0].marks, false).unwrap();
        assert!(back.ignored.is_none());
        // Ignored as a detail, it isn't ignored where it shows.
        let details = of(&none, &found).2.causes[1].ignore.all.clone();
        assert_eq!(of(&apply_set_ignored(&none, &details, true).unwrap(), &found).0, [[0, 1]]);

        // What stops the ship has no mark, and none holds for it.
        let stops = Problem { blocks_finalize: true, ..one("door-leaf-hits", Shows, &[5]) };
        let (shown, _, got) = of(&c, &[stops]);
        assert_eq!(shown, [[0]]);
        assert!(got.causes[0].ignore.all.is_empty() && got.causes[0].ignore.each[0].is_none());
    }
}
