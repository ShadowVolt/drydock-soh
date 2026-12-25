// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The ship's per-part checks (checks/ship-parts.ts): AuScReport::OkToManufacture (OpenShoresMain@5972fc2
//! src/lib/data/designs/auscreport.cpp:1059-1670), from the part loop to the closing path and door warnings, ported in source
//! order. Each check site has a stable id and cites its lines in that file. Decor doors (DOOR_Decor, DOOR_DecorAutomatic) are
//! skipped where the game skips them. A design with an Old Plan (type 94) follows the game's rules for one
//! (model/old_plan.rs; see the notes at those checks). Messages copy the game's tr() strings with the HTML stripped and the
//! placeholders filled as the game's .arg() calls fill them; the title is the message's first sentence and the detail the rest.
//! Only messages that set isOk = false block finalize. The geometric checks (planar voids, parts outside the hull, blocked path
//! ends, hull continuity and two transporters in one room) ask the collision model through geometry_checks.rs, as the design is
//! once Parts::Finalize has run.
//!
//! The game walks the parts in AuScParts's order, and AuScParts is a QHash keyed by part id (OpenShoresMain@5972fc2
//! src/lib/data/designs/auscparts.h:337), so its order is the hash's, seeded per process. This port walks them in ascending id
//! order, one fixed order that the game can produce, and only while isOk holds: the first error in the part loop (1077-1316)
//! stops it after that part, and the flags and counts it gathers then cover only the parts it has visited. The checks after the
//! loop still run, some of them only while isOk holds. Every problem here is reported for the whole design; `shown_by_game` says
//! whether the game would show it.
//!
//! The game runs these checks after Parts::Finalize has deleted the parts it doesn't keep (every omitted part, and a lift with no
//! room void state; see kept_at_finalize), so only the kept parts are checked or can be referred to here.

use crate::checks::data::{game_type_name, spot_type_name, DOOR_TYPE_NAMES, FENCE_STYLE_NAMES};
use crate::checks::geometry_checks::*;
use crate::checks::problem::{game_problem, Problem, ProblemSource, Severity, Weight};
use crate::checks::qt_text::tr;
use crate::checks::report::{group_text, ShipReport};
use crate::format::binary::Writer;
use crate::format::design::{Design, Encoded};
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::part_types::*;
use crate::format::parts::{part_type_name, write_part, Part, PartBody, PartId, StateId};
use crate::geometry::movement::path_ever_unobstructed;
use crate::model::bodies::{door_fields, kept_at_finalize, lift_stop_names, path_ends};
use crate::model::index::is_omitted;
use crate::model::old_plan::{compact_old_plan, old_plan_of};
use crate::model::state_parts::{is_decor_access, DOOR_OPEN, LIFT_ROOM_VOID};
use crate::js::jsnum::to_js_string;
use crate::vec3::Vec3;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Default)]
pub struct PartCheckOptions<'a> {
    /// The design as encode_design_with_parts gives it; the parts are written here when absent.
    pub encoded: Option<&'a Encoded>,
}

#[derive(Clone)]
pub struct CheckShipPartsResult {
    pub problems: Vec<Problem>,
}

// ------------------------------------------------------------------ part facts

/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4482-4492 (DOOR_ACCESS)
const DOOR_HULL_LIFT: u8 = 3;
const DOOR_HULL: u8 = 4;

/// IsLooselyAttachedToHull: the light lenses (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9511, 9603, 9698, 9797, 9915).
fn is_loose(ty: u8) -> bool {
    matches!(ty, HEADLIGHT_LENS | NAV_LIGHT_LENS | ROTATING_BEACON_LENS | STROBE_LENS | LIGHT_LENS)
}

/// IsMesh: every AuScMeshBase part (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:3561); the part loop asks it only of
/// those no earlier branch took.
fn is_mesh(ty: u8) -> bool {
    is_loose(ty) || matches!(ty, MESH | DOOR_JIG | WINDOW_JIG | HULL | ROOM | WINDOW | LAUNCH_TUBE_JIG | CUTTING_JIG | DECAL | DECAL_JIG | SITE | BUILD_ZONE)
}

/// Station and console types whose PartName adds the effect number (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:15981, 16113, 16846, 17229, 17354, 18037).
fn is_numbered(ty: u8) -> bool {
    matches!(ty, STATION_ENGINEER | STATION_FIRE_CONTROL | STATION_TRANSPORTER | CONSOLE_ENGINEER | CONSOLE_FIRE_CONTROL | CONSOLE_TRANSPORTER)
}

/// Whether a state part has a mesh for a state (HasState, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4320).
fn has_state(p: &Part, state: StateId) -> bool {
    matches!(&p.body, PartBody::State(s) if s.meshes.iter().any(|m| m.state == state))
}

/// AuScWindow::Opacity (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12088-12093): the first face's opacity, 1 when it
/// has none.
fn window_opacity(p: &Part) -> f64 {
    let first = p.meshes().next().filter(|m| m.faces() > 0);
    first.and_then(|m| decode_face_attr(m.attr(0)).ok()?.opacity).map_or(1.0, f64::from)
}

#[derive(Clone, Copy, PartialEq)]
enum Post {
    Citizen,
    Guard,
    Livestock,
}

/// What the checks ask of one part (the AuScPart predicates they call).
struct Facts {
    id: PartId,
    ty: u8,
    part: Arc<Part>,
    /// AssociatedPartId / AssociatedPartState (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:1478-1486 and the
    /// overrides: StatusLifeSupport, PanelFTLDrive, PanelWeapon, the voids, the paths, Barrier and BerthName, 5672, 5871, 6298,
    /// 11503, 11991, 12451, 13831); 0 for none.
    assoc: PartId,
    assoc_state: f64,
    is_hull_door: bool,
    /// IsDecorDoor: access Decor or Decor Automatic (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4589-4592).
    is_decor_door: bool,
    /// A RoomVoid, or a lift with a room void state (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:5151-5154).
    is_room_void: bool,
    post: Option<Post>,
    group_name: String,
    /// A lift's StopNames: the keys of its QMap of stops, so sorted and unique (OpenShoresMain@5972fc2
    /// src/lib/data/designs/auscparts.cpp:13306-13309).
    stops: Vec<Vec<u16>>,
    /// StopName(): empty for a decor door, whatever it stores (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4680-4685).
    door_stop: Vec<u16>,
    /// PartName (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:2738, with the door and numbered-station overrides).
    name: String,
}

impl Facts {
    fn of(p: &Arc<Part>) -> Result<Facts, SohError> {
        let (t, set) = (p.ty, |name: &str| number_setting(p, name).unwrap_or(0.0));
        let (stored_stop, access) = door_fields(p);
        let is_decor_door = t == DOOR && is_decor_access(access);
        let mut name = match t {
            DOOR => DOOR_TYPE_NAMES.get(access as usize).copied().unwrap_or(part_type_name(t)).to_owned(),
            FENCE => FENCE_STYLE_NAMES.get(set("fence_style") as usize).copied().unwrap_or("").to_owned(),
            ITEM_SPOT | VEHICLE_SPOT => spot_type_name(t, set("commodity") as u16),
            _ => game_type_name(t).unwrap_or(part_type_name(t)).to_owned(),
        };
        // PartName shows the stored m_StopName, a decor door's too (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11996-12001).
        if t == DOOR && !stored_stop.is_empty() {
            name = crate::checks::qt_text::qt_arg("%1 %2", &[(&name).into(), (&String::from_utf16_lossy(stored_stop)).into()]);
        }
        if is_numbered(t) {
            name = crate::checks::qt_text::qt_arg("%1 %2", &[(&name).into(), (set("effect") + 1.0).into()]);
        }
        let mut stops: Vec<Vec<u16>> = if t == LIFT { lift_stop_names(p).map(|n| n.to_vec()).collect() } else { vec![] };
        stops.sort();
        stops.dedup();
        Ok(Facts {
            id: p.id,
            ty: t,
            part: p.clone(),
            assoc: PartId(set("assoc_part") as u16),
            assoc_state: set("assoc_state"),
            is_hull_door: t == DOOR && matches!(access, DOOR_HULL | DOOR_HULL_LIFT),
            is_decor_door,
            is_room_void: t == ROOM_VOID || t == LIFT && has_state(p, LIFT_ROOM_VOID),
            post: match t {
                CITIZEN_POST => Some(Post::Citizen),
                TROOP_POST => Some(Post::Guard),
                LIVESTOCK_POST => Some(Post::Livestock),
                _ => None,
            },
            group_name: group_text(p),
            stops,
            door_stop: if is_decor_door { vec![] } else { stored_stop.to_vec() },
            name,
        })
    }

    fn is_door(&self) -> bool {
        self.ty == DOOR
    }
    /// IsTurboLiftDoor: a door with a stop name that isn't a decor door (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4636-4639).
    fn is_lift_door(&self) -> bool {
        !self.door_stop.is_empty()
    }
    fn is_hull_or_gear(&self) -> bool {
        matches!(self.ty, HULL | LANDING_GEAR)
    }
    /// HullVoid and EnvironmentVoid (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:11796, 13939).
    fn is_hull_void(&self) -> bool {
        matches!(self.ty, HULL_VOID | ENVIRONMENT_VOID)
    }
    fn is_path(&self) -> bool {
        matches!(self.ty, PATH_WALK | PATH_LADDER)
    }
    /// The parts that need a vertex inside the hull and a group: a lift, a room void, a room or a window.
    fn is_inside_part(&self) -> bool {
        self.is_room_void || matches!(self.ty, LIFT | ROOM | WINDOW)
    }
    fn is_panel(&self) -> bool {
        matches!(self.ty, PANEL_FTL_DRIVE | PANEL_WEAPON)
    }
}

/// For each part, the parts (itself included, in id order) whose bytes equal its own: the only ones the duplicate check can match.
/// The bytes are the part's type, header and body, not its id. The game compares fields (operator==) instead, so the two can
/// disagree. Known gap: a part read at an old part version and a newly built part (PART_WRITE_VERSION) with the same content are
/// equal to the game but have different bytes here, so they are not reported as duplicates.
fn group_same_bytes(d: &Design, parts: &[Facts], encoded: Option<&Encoded>) -> HashMap<PartId, Arc<Vec<usize>>> {
    let written = |p: &Part| {
        let mut w = Writer::new();
        w.u8(p.ty);
        write_part(&mut w, p).ok().map(|()| w.buf)
    };
    let mut groups: HashMap<Cow<[u8]>, Vec<usize>> = HashMap::new();
    for (i, f) in parts.iter().enumerate() {
        let place = d.parts.place_of(f.id);
        let bytes = match (encoded, place) {
            (Some(e), Some(at)) => Some(Cow::Borrowed(&e.payload[e.parts[at as usize].clone()])),
            _ => written(&f.part).map(Cow::Owned),
        };
        if let Some(b) = bytes {
            groups.entry(b).or_default().push(i);
        }
    }
    let same = groups.into_values().filter(|g| g.len() > 1).map(Arc::new);
    same.flat_map(|g| (0..g.len()).map(move |k| (g[k], g.clone())).collect::<Vec<_>>()).map(|(i, g)| (parts[i].id, g)).collect()
}

// ------------------------------------------------------------------ the checks

/// What the part loop gathers (1061-1076).
#[derive(Default)]
struct Gathered {
    rooms: HashSet<String>,
    has_assoc: bool,
    has_door: bool,
    has_hull_door: bool,
    has_lift: bool,
    has_lift_door: bool,
    has_path: bool,
    has_service_panel: bool,
    hull_and_gear: usize,
    /// biggestHull and biggestSize (1071-1072, 1115-1126): the first hull part with the largest extents.
    biggest: Option<usize>,
    biggest_size: f64,
    env_voids: Vec<PartId>,
    citizen_posts: Vec<PartId>,
    guard_posts: Vec<PartId>,
    livestock_posts: Vec<PartId>,
}

/// The flags and counts of lines 1082-1102 and 1115-1190 for one part; `size` is its hull extents'.
fn gather(g: &mut Gathered, at: usize, f: &Facts, size: f64) {
    g.has_assoc |= f.assoc != PartId(0);
    g.has_lift |= f.ty == LIFT;
    g.has_lift_door |= f.is_lift_door();
    if f.ty == ENVIRONMENT_VOID {
        g.env_voids.push(f.id);
    }
    match f.post {
        Some(Post::Citizen) => g.citizen_posts.push(f.id),
        Some(Post::Guard) => g.guard_posts.push(f.id),
        Some(Post::Livestock) => g.livestock_posts.push(f.id),
        None => {}
    }
    g.has_service_panel |= f.is_panel();
    if f.is_hull_or_gear() {
        g.hull_and_gear += 1;
        if size > g.biggest_size {
            g.biggest = Some(at);
            g.biggest_size = size;
        }
    } else if f.is_inside_part() {
        if f.is_room_void {
            g.rooms.insert(f.group_name.clone());
        }
    } else if f.is_hull_door {
        g.has_hull_door = true;
    } else if f.is_door() {
        // 1185-1186: a decor door sets neither flag.
        g.has_door |= !f.is_decor_door;
    } else if f.is_path() {
        g.has_path = true;
    }
}

/// A room void without a name. Its table weight is that it only shows; with a station in it, it breaks play.
pub const NAMELESS_ROOM: &str = "room-void-no-group";

/// Where the stations and turrets of room void `room` are worked from. A player who wants to sit down has to be in the room of that name, and a room
/// without one is passed over (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1513-1629); the crew sit down by how near they are
/// (OpenShoresMain@063e763 src/lib/atom/entities/actors/danpc.cpp:3364-3384, 3580-3594).
fn seats_in(d: &Design, r: &ShipReport, room: PartId) -> Result<Vec<Vec3>, SohError> {
    let stations = r.command_stations.iter().chain(&r.crew_stations).map(|(id, s)| (*id, s.room_id));
    let all = stations.chain(r.transporters.iter().map(|(id, s)| (*id, s.room_id))).chain(r.turrets.iter().map(|(id, s)| (*id, s.room_id)));
    let mut out = vec![];
    for (id, _) in all.filter(|x| x.1 == room) {
        out.extend(d.parts.held(id).map(operator_loc).transpose()?.flatten());
    }
    Ok(out)
}

struct Out(Vec<Problem>);

impl Out {
    fn add(&mut self, shown: bool, id: &str, severity: Severity, blocks: bool, text: [String; 2], fix: impl AsRef<str>, parts: &[PartId]) -> &mut Problem {
        let p = game_problem(id, severity, blocks, &text[0], &text[1], fix.as_ref(), Some(parts), None);
        self.0.push(Problem { shown_by_game: shown, ..p });
        let last = self.0.len() - 1;
        &mut self.0[last]
    }
}

/// Ports AuScReport::OkToManufacture lines 1059-1665 for a spacecraft: every check, the geometric ones on the collision model.
/// `game_reaches_here` is false when an earlier check raised an error, so the game skips this pass; every problem is still
/// reported, with `shown_by_game` false. The design is only read.
pub fn check_ship_parts(d: &Arc<Design>, r: &ShipReport, game_reaches_here: bool, opts: &PartCheckOptions) -> Result<CheckShipPartsResult, SohError> {
    use Severity::{Error, Note, Warning};
    let mut out = Out(vec![]);
    if !game_reaches_here {
        // 1666-1667: the game's else branch when an earlier error left isOk false.
        out.add(
            true,
            "skipping-detailed-analysis",
            Warning,
            false,
            tr!("Skipping detailed analysis due to error, to save time.", ""),
            "Nothing to do for this message: fix the errors above. This tool still checks the parts, and marks the problems the game won't show until then.",
            &[],
        );
    }
    // AuScParts is a QHash keyed by part id: one part per id, the last in the file (QHash::insert replaces, OpenShoresMain@5972fc2
    // src/lib/data/designs/auscparts.cpp:810), walked here in ascending id order (see the header); then Finalize deletes what it
    // doesn't keep.
    let by_id: BTreeMap<PartId, &Arc<Part>> = d.parts.iter().map(|p| (p.id, p)).collect();
    let live = by_id.values().filter(|p| kept_at_finalize(p)).map(|p| Facts::of(p)).collect::<Result<Vec<_>, _>>()?;

    // --- The part loop (1077-1316) ---
    let mut full = Gathered::default();
    let mut game = Gathered::default(); // what the game gathers before its loop stops
    // The design's Old Plan (AuScParts::OldPlan; model/old_plan.rs): with one, the game takes every path end as clear (1195-1197),
    // skips the door checks (1508) and the no-paths warning (1656), and counts the rooms of the old design it carries (1420-1426); a
    // compact one stands in for the hulls (1410-1411).
    let plan = old_plan_of(d)?;
    let mut loop_running = game_reaches_here;
    let same_as = group_same_bytes(d, &live, opts.encoded);
    let mut dups: HashSet<PartId> = HashSet::new();
    for (at, f) in live.iter().enumerate() {
        let shown = loop_running;
        let mut stop_here = false;
        let size = if f.is_hull_or_gear() { hull_extents_size(&f.part) } else { 0.0 };
        gather(&mut full, at, f, size);
        if shown {
            gather(&mut game, at, f, size);
        }

        // 1104-1113: CheckVoidFacesPlanar. Error text, but isOk is left alone (the game commented out isOk = false).
        if !void_faces_planar(&f.part)? {
            out.add(
                shown,
                "void-faces-not-planar",
                Error,
                false,
                tr!(
                    "%1 %2 has one or more faces that are not planar.",
                    "Faces of voids must not be bent. Fracture the bent face(s) into triangles or reshape them so they are not bent. ",
                    &f.name,
                    f.id
                ),
                "Fracture the bent faces of this void into triangles, or reshape them so each face is flat: a void with a bent face can wrongly count points as inside or outside it.",
                &[f.id],
            );
        }

        if f.is_hull_or_gear() {
            // 1115-1126: counted, with the biggest hull, in gather.
        } else if f.is_inside_part() {
            // 1134-1157: at least one vertex inside the hull obstruction model. A lift also passes at any of its stops since
            // OpenShoresMain@6d747b4 src/lib/data/designs/auscreport.cpp:1150-1162; clients up to 2.0.9.1 were built before that and
            // refuse it, so Drydock warns.
            let inside = any_vertex_inside_model(d, &f.part)?;
            if !inside && f.ty == LIFT && any_vertex_inside_model_at_a_stop(d, &f.part)? {
                let text = tr!(
                    "%1 %2 stands outside the hull.",
                    "One of its stops is inside the hull, which newer versions of OpenShores accept. Version 2.0.9.1 and older won't finalize the ship.",
                    &f.name,
                    f.id
                );
                let fix = "Move the lift to a stop inside the hull, so every version accepts it.";
                out.add(false, "lift-outside-hull-older-clients", Warning, false, text, fix, &[f.id]).source = ProblemSource::Designer;
            } else if !inside {
                out.add(
                    shown,
                    "outside-hull",
                    Error,
                    true,
                    tr!("%1 %2 is outside the hull.", "Modify or move the part so all of its vertices are inside the hull. ", &f.name, f.id),
                    "Move the part inside the hull, or reshape the hull to enclose it: none of its corners is inside the hull.",
                    &[f.id],
                );
                stop_here = true;
            }
            // 1159-1181: HasGroupName.
            if f.group_name.is_empty() {
                let warn = match f.ty {
                    // 1161-1165
                    LIFT => Some(("lift-no-group", "Turbo lifts should be assigned a group for lighting and air pressure. ", "Give the turbo lift a group name.")),
                    // 1166-1170
                    _ if f.is_room_void => Some((
                        NAMELESS_ROOM,
                        "Room voids should be assigned a group for lighting and air pressure. ",
                        "Give the room void a group name: the name of the room it belongs to.",
                    )),
                    // 1171-1175
                    ROOM => Some(("room-mesh-no-group", "Rooms should be assigned a group for lighting. ", "Give the room the group name of its room void.")),
                    // 1176-1180
                    WINDOW if window_opacity(&f.part) < 1.0 => Some((
                        "window-no-group",
                        "Transparent windows should be assigned a group so they will be lit by room lighting. ",
                        "Give the window the group name of the room it looks into.",
                    )),
                    _ => None,
                };
                if let Some((id, detail, fix)) = warn {
                    let told = out.add(shown, id, Warning, false, tr!("%1 %2 has no group.", detail, &f.name, f.id), fix, &[f.id]);
                    let seats = if id == NAMELESS_ROOM { seats_in(d, r, f.id)? } else { vec![] };
                    if !seats.is_empty() {
                        told.fix = "Give the room void a group name: without one players can't sit down at the stations in it, only the crew can.".to_owned();
                        told.weight = Some(Weight::Breaks);
                        told.points = Some(seats);
                    }
                }
            }
        } else if f.is_door() {
            // 1182-1188: flagged in gather. A decor door sets neither flag (1185-1186).
        } else if f.is_path() {
            // 1189-1231: each end of the path is free in some state (IsPathEverUnobstructed). The game counts both ends as free when
            // the design has an Old Plan (1195-1197).
            if let Some([loc1, loc2]) = path_ends(&f.part) {
                let clear1 = plan.is_some() || path_ever_unobstructed(d, loc1)?;
                let clear2 = plan.is_some() || path_ever_unobstructed(d, loc2)?;
                let detail = "Move the path so each end is inside a void or outside the hull obstruction model. ";
                let fix = "Move the blocked end into a room void (or out past the hull), or add a room void around it: an end inside solid hull traps whoever walks there.";
                if !clear1 && !clear2 {
                    // 1198-1205. The game's parentheses fill %2 outside tr() (error.arg(...).arg(key)); the text is the same.
                    let text = tr!("%1 %2 blocked at both ends.", detail, &f.name, f.id);
                    out.add(shown, "path-blocked-both-ends", Error, true, text, fix, &[f.id]).points = Some(vec![*loc1, *loc2]);
                    stop_here = true;
                } else if !clear1 || !clear2 {
                    // 1203-1230: the blocked end, in meters rounded to the millimeter.
                    let at: Vec3 = if clear1 { *loc2 } else { *loc1 };
                    let [x, y, z] = &meters_text(&at);
                    let text = tr!("%1 %2 blocked at end location (%L3, %L4, %L5)m.", detail, &f.name, f.id, x, y, z);
                    out.add(shown, "path-end-blocked", Error, true, text, fix, &[f.id]).points = Some(vec![at]);
                    stop_here = true;
                }
            }
        } else if is_loose(f.ty) {
            // 1233-1259: at least one vertex inside the hull obstruction model.
            if !any_vertex_inside_model(d, &f.part)? {
                out.add(
                    shown,
                    "loose-part-outside-hull",
                    Error,
                    true,
                    tr!("%1 %2 is completely outside the hull.", "Modify or move the part so at least one of its vertices is inside the hull. ", &f.name, f.id),
                    "Move the light so at least one of its corners touches or sinks into the hull.",
                    &[f.id],
                );
                stop_here = true;
            }
        } else if is_mesh(f.ty) {
            // 1260-1281: every vertex inside the hull obstruction model; the first one outside is reported.
            if let Some(at) = first_vertex_outside_model(d, &f.part)? {
                let [x, y, z] = &meters_text(&at);
                let text = tr!(
                    "%1 %2 is outside the hull at (%L3, %L4, %L5)m.",
                    "Modify or move the part so all of its vertices are inside the hull. ",
                    &f.name,
                    f.id,
                    x,
                    y,
                    z
                );
                let fix = "Move or reshape the part so every one of its corners is inside the hull; the message gives one that is not.";
                out.add(shown, "mesh-outside-hull", Error, true, text, fix, &[f.id]).points = Some(vec![at]);
                stop_here = true;
            }
        }

        // 1283-1312: exact duplicates. The part is compared with every other part finalize kept (the omitted ones are deleted by
        // then), in id order; a part already reported is skipped.
        let other = same_as.get(&f.id).and_then(|g| g.iter().map(|i| &live[*i]).find(|o| o.id != f.id && !dups.contains(&o.id)));
        if let Some(o) = other {
            dups.extend([f.id, o.id]);
            let text = tr!("Part %1 %2 is an exact duplicate of part %3 %4.", "Delete one of them.", f.id, &f.name, o.id, &o.name);
            let fix = format!("Delete part {} or part {}: they are identical, one on top of the other.", o.id, f.id);
            if matches!(f.ty, BERTH_CAPT..=BERTH_TROOP) || f.is_path() {
                // 1294-1301
                out.add(shown, "duplicate-berth-or-path", Warning, false, text, fix, &[f.id, o.id]);
            } else {
                // 1302-1310
                out.add(shown, "duplicate-part", Error, true, text, fix, &[f.id, o.id]);
                stop_here = true;
            }
        }

        // 1077, 1314-1315: the loop stops after the part that set isOk = false, and says so.
        if stop_here && shown {
            out.add(
                true,
                "skipping-remainder-of-analysis",
                Warning,
                false,
                tr!("Skipping remainder of detailed analysis due to error, to save time.", ""),
                "Nothing to do for this message: fix the error above. This tool still checks the remaining parts, and marks the problems the game won't show until then.",
                &[],
            );
        }
        loop_running &= !stop_here;
    }
    // 1420-1426: the rooms of the old design an Old Plan carries, when the game can parse it, count as room voids.
    for i in 0..plan.as_ref().and_then(|p| p.rooms.as_ref()).map_or(0, |r| r.len()) {
        full.rooms.insert(format!("OldRoom{i}"));
        game.rooms.insert(format!("OldRoom{i}"));
    }
    // Past the loop, isOk is what the game has: false when the loop stopped or never ran.
    let mut is_ok = loop_running;
    // For a check that runs whatever isOk is, given what the game gathered.
    let runs = |cond: bool| game_reaches_here && cond;

    // --- Hull continuity (1318-1409), whatever isOk is; else no hull (1410-1415) ---
    // The game skips the no-hull error for a design whose Old Plan is compact and not expanded (1410-1411). Drydock takes a plan as
    // unexpanded, as the scene server holds it; the game client expands it and gets generated hulls, so the error doesn't fire there
    // either (model/old_plan.rs).
    if full.hull_and_gear > 0 {
        let hull_facts: Vec<&Facts> = live.iter().filter(|f| f.is_hull_or_gear()).collect();
        let hull_parts: Vec<Arc<Part>> = hull_facts.iter().map(|f| f.part.clone()).collect();
        let flood = |seed: Option<usize>| contiguous_hull(d, &hull_parts, seed.map(|i| &live[i].part));
        let full_hull = flood(full.biggest)?;
        // The game floods from the biggest hull part its loop saw, and compares the result with its own count of hull and landing gear
        // parts, which covers only the parts it visited.
        let game_hull = match runs(game.hull_and_gear > 0) {
            true if game.biggest == full.biggest => Some(full_hull.clone()),
            true => Some(flood(game.biggest)?),
            false => None,
        };
        let game_hull = game_hull.filter(|g| g.size < game.hull_and_gear as f64);
        let full_reports = full_hull.size < full.hull_and_gear as f64;
        for f in hull_facts {
            let shown = game_hull.as_ref().is_some_and(|g| !g.joined.has(&f.part.rev));
            if (!full_reports || full_hull.joined.has(&f.part.rev)) && !shown {
                continue;
            }
            // 1403-1407
            out.add(
                shown,
                "hull-separate",
                Error,
                true,
                tr!("%1 %2 is separate from the hull.", "Move the part closer to other hull or landing gear parts. ", &f.name, f.id),
                "Move the part until it overlaps or touches the rest of the hull: none of its corners is inside another hull or landing gear part's obstruction model, and none of theirs is inside its own.",
                &[f.id],
            );
        }
        is_ok &= game_hull.is_none();
    } else if compact_old_plan(d)?.is_none() {
        let shown = is_ok && game.hull_and_gear == 0;
        let text = tr!("No hull.", "Add one or more hull parts to define the shape of the spacecraft. ");
        out.add(shown, "no-hull-parts", Error, true, text, "Add hull parts to give the spacecraft its shape.", &[]);
        is_ok &= !shown;
    }

    // --- Environment void (1417-1418): error text, but isOk is left alone ---
    if !full.env_voids.is_empty() {
        out.add(
            runs(!game.env_voids.is_empty()),
            "environment-void",
            Error,
            false,
            tr!("Environment void not permitted in spacecraft blueprint.", ""),
            "Delete the environment void; spacecraft use hull voids and room voids instead.",
            &full.env_voids,
        );
    }

    // --- Room voids (1427-1431) ---
    if full.rooms.is_empty() {
        let shown = is_ok && game.rooms.is_empty();
        let text = tr!("No room voids.", "Add a room void for access to the inside. ");
        out.add(shown, "no-room-voids", Error, true, text, "Add a room void inside the hull so crew and passengers can get inside.", &[]);
        is_ok &= !shown;
    }

    // --- Posts (1433-1461) ---
    // A shown message carries the game's counts, which cover only the parts its loop visited; one the game doesn't show carries the
    // whole design's.
    if full.citizen_posts.len() > 100 {
        // 1433-1439
        let shown = runs(game.citizen_posts.len() > 100);
        let ids = if shown { &game.citizen_posts } else { &full.citizen_posts };
        let n = ids.len();
        let text = tr!("Too many citizen posts.", "%1 citizen posts exceed limit of 100.", n as f64);
        out.add(shown, "too-many-citizen-posts", Error, true, text, format!("Remove {} citizen posts so there are at most 100.", n - 100), ids);
        is_ok &= !shown;
    }
    if full.guard_posts.len() as f64 > r.troop_berths {
        // 1441-1450. Known game message bug (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1448): the game fills "Remove
        // %3" with berths less posts, a negative number. Our text uses posts less berths, the number to remove.
        let shown = runs(game.guard_posts.len() as f64 > r.troop_berths);
        let ids = if shown { &game.guard_posts } else { &full.guard_posts };
        let n = ids.len() as f64;
        let text = tr!("Too many troop posts.", "%1 troop posts exceed the %2 troop berths available. Remove %3 of them.", n, r.troop_berths, n - r.troop_berths);
        let fix = format!("Remove {} troop posts: the game allows one troop post for each troop berth.", to_js_string(n - r.troop_berths));
        out.add(shown, "too-many-troop-posts", Error, true, text, fix, ids);
        is_ok &= !shown;
    }
    let (full_stock, game_stock) = (full.livestock_posts.len(), game.livestock_posts.len());
    if full_stock > 10 {
        // 1452-1458
        let shown = runs(game_stock > 10);
        let ids = if shown { &game.livestock_posts } else { &full.livestock_posts };
        let over = ids.len() - 10;
        let text = tr!("More than 10 livestock posts.", "Remove at least %1 of them. ", over as f64);
        out.add(shown, "too-many-livestock-posts", Error, true, text, format!("Remove {over} livestock posts so there are at most 10."), ids);
        is_ok &= !shown;
    }
    // 1459-1461: the else branch. The game can reach it on its partial count even when the whole design has more than 10 livestock
    // posts.
    let note_shown = runs((3..=10).contains(&game_stock));
    if note_shown || (3..=10).contains(&full_stock) {
        out.add(
            note_shown,
            "livestock-posts-random",
            Note,
            false,
            tr!("More than 2 livestock posts.", "Up to 2 will be used at a time, selected randomly when needed. "),
            "Nothing to do, unless you want particular livestock posts used: keep at most 2.",
            if note_shown { &game.livestock_posts } else { &full.livestock_posts },
        );
    }

    // --- Lifts (1463-1506) ---
    let mut all_lift_stops: HashSet<&[u16]> = HashSet::new();
    if full.has_lift {
        let shown = runs(game.has_lift);
        let mut failed = false;
        let door_stops: HashSet<&[u16]> = live.iter().filter(|x| x.is_door()).map(|x| &x.door_stop[..]).collect();
        for f in live.iter().filter(|f| f.ty == LIFT) {
            if f.stops.is_empty() {
                // 1474-1479
                let fix = "Add at least one stop to the turbo lift, each with a door of the same name.";
                out.add(shown, "lift-no-stops", Error, true, tr!("Turbo lift %1 has no stops.", "", f.id), fix, &[f.id]);
                failed = true;
            }
            for stop in &f.stops {
                all_lift_stops.insert(stop);
                // 1484-1504: a door whose stop name is the lift stop's.
                if door_stops.contains(&stop[..]) {
                    continue;
                }
                let stop = String::from_utf16_lossy(stop);
                let text = tr!("Turbo lift %1 has no door at stop <b>%2</b>.", "Create a door at the stop and change its name to %2.", f.id, &stop);
                let fix = format!("Add a door at the \"{stop}\" stop and set its stop name to \"{stop}\", or remove the stop from the lift.");
                out.add(shown, "lift-stop-no-door", Error, true, text, fix, &[f.id]);
                failed = true;
            }
        }
        is_ok &= !(shown && failed);
    }

    // --- Doors and their open-state voids (1508-1577): warnings ---
    // The game skips these checks when the design has an Old Plan (1508), and skips decor doors (1517-1518).
    if (full.has_door || full.has_hull_door) && plan.is_none() {
        let shown = runs(game.has_door || game.has_hull_door);
        // The parts a void is tied to in their open state.
        let opened = |is_void: &dyn Fn(&Facts) -> bool| -> HashSet<PartId> {
            live.iter().filter(|x| is_void(x) && x.assoc_state == f64::from(DOOR_OPEN.0)).map(|x| x.assoc).collect()
        };
        let (rooms, hulls) = (opened(&|x| x.is_room_void), opened(&Facts::is_hull_void));
        for f in live.iter().filter(|f| f.is_door() && !f.is_decor_door) {
            if !has_state(&f.part, DOOR_OPEN) {
                // 1524-1529
                out.add(
                    shown,
                    "door-no-open-state",
                    Warning,
                    false,
                    tr!("Door %1 has no open state.", "That's ok if it is just decorative.", f.id),
                    "If the door is only for show, give it Decor or Decor Automatic access, and the game skips this check. Otherwise give it an open state.",
                    &[f.id],
                );
                continue;
            }
            if !rooms.contains(&f.id) {
                // 1546-1550
                out.add(
                    shown,
                    "door-open-no-room-void",
                    Warning,
                    false,
                    tr!("Door %1 has no room void associated with its open state.", "Associate a room void with its open state.", f.id),
                    format!("Add a room void in the doorway and associate it with door {} in its open state.", f.id),
                    &[f.id],
                );
            }
            if f.is_hull_door && !hulls.contains(&f.id) {
                // 1552-1575
                out.add(
                    shown,
                    "hull-door-open-no-hull-void",
                    Warning,
                    false,
                    tr!("Hull door %1 has no hull void associated with its open state.", "Associate a hull void with its open state.", f.id),
                    format!("Add a hull void in the doorway and associate it with door {} in its open state.", f.id),
                    &[f.id],
                );
            }
        }
    }

    // --- Lift doors (1579-1596) ---
    if full.has_lift_door {
        let shown = is_ok && game.has_lift_door;
        for f in live.iter().filter(|f| f.is_lift_door() && !all_lift_stops.contains(&f.door_stop[..])) {
            let text = tr!(
                "Turbo lift door %1 has no turbo lift with a stop called <b>%2</b>.",
                "Clear its name or rename it to match a turbo lift stop.",
                f.id,
                &String::from_utf16_lossy(&f.door_stop)
            );
            let fix = format!("Clear door {}'s stop name, or rename it to match one of a turbo lift's stops.", f.id);
            out.add(shown, "lift-door-no-stop", Error, true, text, fix, &[f.id]);
            is_ok &= !shown;
        }
    }

    // --- Service panels (1598-1613) ---
    if full.has_service_panel {
        let shown = runs(game.has_service_panel);
        for f in live.iter().filter(|f| f.is_panel() && f.assoc == PartId(0)) {
            let text = tr!("%1 %2 is not associated with any system.", "Associate it with an appropriate control station. ", &f.name, f.id);
            let fix = if f.ty == PANEL_FTL_DRIVE {
                "Associate the panel with the FTL drive it serves (its part reference)."
            } else {
                "Associate the panel with the fire control station it serves (its part reference)."
            };
            out.add(shown, "service-panel-unassociated", Error, true, text, fix, &[f.id]);
            is_ok &= !shown;
        }
    }

    // --- Associated parts (1615-1643) ---
    if full.has_assoc {
        let shown = runs(game.has_assoc);
        for f in live.iter().filter(|f| f.assoc != PartId(0)) {
            // A reference to an omitted part is a reference to a nonexistent part: the game's "associated with omitted part" branch
            // (1628-1634) can't fire at finalize, because Parts::Finalize has already deleted every omitted part.
            let (id, to) = (f.id, f.assoc);
            let there = by_id.get(&to);
            if there.is_some_and(|p| kept_at_finalize(p)) {
                continue;
            }
            // 1636-1641
            let fix = match there {
                Some(p) if is_omitted(p) => format!(
                    "Clear part {id}'s reference to part {to}, or stop omitting part {to}: finalize deletes omitted parts, so the reference would point at nothing."
                ),
                Some(_) => format!(
                    "Clear part {id}'s reference to part {to}, or give turbo lift {to} a room void state: finalize deletes a turbo lift without one."
                ),
                None => format!("Clear part {id}'s reference to part {to}, which no longer exists."),
            };
            let text = tr!("%1 %2 is associated with a nonexistent part %3.", "Dissociate it. ", &f.name, id, to);
            out.add(shown, "associated-part-missing", Error, true, text, fix, &[id]);
            is_ok &= !shown;
        }
    }

    // --- Two transporters in one room (1645-1652), whatever isOk is ---
    // CheckAmbiguousRoom (OpenShoresMain@5972fc2 src/lib/data/designs/auscreporthelpers.cpp:1015-1024): walking the transporters, the
    // room of the first one whose room an earlier one has, 0 for none. Room 0 (in no room void) counts as a room, so two transporters
    // outside every room end the walk with 0. The game walks a QHash; this walks ascending part ids.
    let mut seen = HashSet::new();
    let troom = r.transporters.values().map(|t| t.room_id).find(|room| !seen.insert(*room)).unwrap_or(PartId(0));
    if troom != PartId(0) {
        let mut parts = vec![troom];
        parts.extend(r.transporters.iter().filter(|(_, t)| t.room_id == troom).map(|(id, _)| *id));
        out.add(
            runs(true),
            "transporters-share-room",
            Error,
            true,
            tr!("Room void %1 contains more than one transporter station.", "Remove a transporter station or move it to a different room void. ", troom),
            format!("Keep one transporter station in room void {troom}: move the others to other room voids, or remove them."),
            &parts,
        );
        is_ok &= !game_reaches_here;
    }

    // --- Closing warnings (1654-1664), only while isOk holds ---
    // The game leaves out the no-paths warning when the design has an Old Plan (1656).
    if !full.has_path && plan.is_none() {
        // The fix is Drydock's words, not the game's: what paths are for, even on a ship whose crew start at their stations.
        out.add(
            is_ok,
            "no-paths",
            Warning,
            false,
            tr!("No paths.", "NPCs cannot find their way inside. "),
            "Add walk and ladder paths. Without them, crew can't move between rooms when you order them to, and can't fight intruders who get aboard.",
            &[],
        );
    }
    if !full.has_door && full.rooms.len() > 1 {
        let text = tr!("No doors.", "Doors may be needed to connect rooms. ");
        out.add(is_ok, "no-doors", Warning, false, text, "Add doors between the rooms, each with a room void for its open state.", &[]);
    }
    if !full.has_hull_door {
        let text = tr!("No hull doors.", "A door may be needed to get inside from outside. ");
        out.add(is_ok, "no-hull-doors", Warning, false, text, "Add a hull door, with a room void and a hull void for its open state, to get in from outside.", &[]);
    }

    // 1669-1670: the closing note when nothing set isOk = false.
    if is_ok {
        let text = tr!("Success!", "A spacecraft can be manufactured using the blueprint.");
        out.add(true, "success", Note, false, text, "Nothing to do: the blueprint passes the checks Finalize runs.", &[]);
    }
    Ok(CheckShipPartsResult { problems: out.0 })
}
