// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! A door made of leaf parts, or a door's motion made again (build/door-builder.ts): its eleven states, its doorway and hull
//! voids, its walk path and switches, and the record the companion keeps of it. A door's facing is stored in that record and
//! moved with the door; it is found again only when no face of the leaf runs that way any more, and a note says so.

use crate::build::clearances::clearances_ft::{DOOR_MIN_HEIGHT_FT, SWITCH_HEIGHT_FT, SWITCH_REACH_FT, VOID_FLOOR_INSET_FT};
use crate::build::door_motion::{default_motion, joined, motion_states, read_motion, typed_problem};
use crate::build::doorway::{door_sides, door_switches, door_tied_to, doorway_helpers, f2, resolve_sides, solids_near, DoorwayHelpers, FoundSide, Sides, SolidsNearF};
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::build::rooms::{group_text, group_units, list_mesh, num_setting, room_voids_of, settings, InTurnResult};
use crate::checks::diagnostics_door_motion::{door_play_sizes, door_shortfall, DoorShortfallSize};
use crate::companion::doors::{door_record_of, with_door_record};
use crate::companion::drop::drop_part_marks;
use crate::companion::links::group_key_of;
use crate::companion::part_names::part_name;
use crate::companion::{DoorMade, DoorRecord};
use crate::format::binary::Writer;
use crate::format::build::next_part_id;
use crate::format::part_types::{DOOR, HULL, HULL_VOID, MESH, PATH_WALK, ROOM, ROOM_VOID};
use crate::format::parts::{write_state_body, Part, PartBody, StateId, StateMesh};
use crate::geometry::leaf_frame::leaf_frame;
use crate::geometry::rays::find_nearest_face;
use crate::given::TypeOrName;
use crate::js::json::Map;
use crate::js::jsmath::cos;
use crate::js::jsnum::{js_max, js_min, js_round, to_js_string};
use crate::mesh::Mesh;
use crate::model::args::quoted;
use crate::model::body_common::describe_part;
use crate::model::build::{make_door, DoorOptions};
use crate::model::change::{merge_changes, ChangeEvent};
use crate::model::commands::{ReplaceGeometryOpts, add_part, delete_part, max_new_part_id, motions_with_reseats, replace_geometry, set_path_ends};
use crate::model::names::check_options;
use crate::model::settings::{write_settings, SettingValue};
use crate::model::state_parts::{decode_door, encode_door, with_state_meshes, DoorBody, DOOR_AUTOMATIC, DOOR_CLOSED, DOOR_HULL, DOOR_HULL_LIFT, DOOR_LIFT, DOOR_OPEN};
use crate::vec3::{box_of, cross, dot, length_hypot, sub, Vec3};
use crate::model::args::FromValue;
use crate::wire::Value;
use crate::companion::{Companion, DoorMotion, DoorPreset, DoorSide};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::leaf_frame::LeafFrame;
use crate::js::map::JsMap;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::hull_motion::MadeFrom;
use crate::model::mat4::identity;
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("makeDoor", |a, _| Ok(Arc::new(MakeDoorCommand { ids: a.ids(0)?, opts: a.value(1)? })));
}

/// The sides weren't found: the door has its motion states only.
pub const DOOR_SIDES_NOTE: &str = "the door's sides weren't found, so it got its motion states only: choose a room or Outside for each side to add its doorway void, walk path and switches";

/// A level leaf: states and switches, no doorway void or walk path.
pub const DOOR_LEVEL_NOTE: &str = "the door lies level, so it got its motion states and switches but no doorway void or walk path: a hatch in a floor or ceiling needs a ladder";

/// A wall in front of the leaf was never cut.
pub const DOOR_WALL_NOTE: &str = "a wall in front of the leaf was never cut, so the door opens onto it: cut the opening first (adding a door between rooms cuts one)";

/// No pocket in the wall, so the default motion is a swing.
pub const DOOR_NO_POCKET_NOTE: &str = "there's no room in the wall beside the opening for the leaf to slide into, so the door swings: give the wall a pocket to make it slide";

/// A motion given with states false: the record would say a motion the door's states don't have.
pub const DOOR_MOTION_WITH_KEPT_STATES: &str = "a motion builds states 1 to 10, so give a motion or states false, not both";

/// Names for sides, keyed by String(side): a part id ('12') or 'outside'.
pub type DoorSideNames = JsMap<String, String>;

named! {
    /// A helper a rebuild can add to a door that lacks it.
    pub enum DoorAddedPart {
        DoorwayVoid = "doorwayVoid",
        HullVoid = "hullVoid",
        WalkPath = "walkPath",
        Switches = "switches",
    }
}

#[derive(Clone)]
pub struct DoorNarrowNoteSize {
    pub width_ft: f64,
    pub height_ft: f64,
}

#[derive(Clone, Default)]
pub struct MakeDoorOptions {
    /// Left out: the record's (a rebuild) or defaultMotion. What isn't one is refused only once the parts and sides are read.
    pub motion: Option<Result<DoorMotion, String>>,
    /// Left out: the record's, or hatch with an Outside side, else interior.
    pub preset: Option<DoorPreset>,
    /// Automatic 0, Standard 1, Decor 5, Decor Automatic 6; left out: the door's own, or Automatic.
    pub access: Option<f64>,
    /// Front, back; null or left out: the record's, else doorSides.
    pub sides: Option<[Option<DoorSide>; 2]>,
    /// Default true.
    pub helpers: Option<bool>,
    /// On a rebuild: false leaves states 0-14 as they are; true builds states 1-10 from the motion; left out, they are built unless the record holds no motion (a door made elsewhere whose own states were kept) and none is given.
    pub states: Option<bool>,
}

/// A side as the panel shows it: a room void (and the Room part it belongs to), Outside, or unknown.
#[derive(Clone)]
pub enum FoundSideSummary {
    VoidRoom { void: PartId, room: Option<PartId> },
    Outside,
}

#[derive(Clone)]
pub struct DoorDefaults {
    pub motion: DoorMotion,
    pub preset: DoorPreset,
    pub access: f64,
    /// Front and back; None for a side that wasn't found.
    pub sides: [Option<FoundSideSummary>; 2],
    pub frame: LeafFrame,
    pub notes: Vec<String>,
}

#[derive(Clone)]
pub struct DoorSideChoicesResult {
    pub void: PartId,
    pub room: Option<PartId>,
    pub name: Option<String>,
}

/// Leaf parts (Mesh or Hull) into one door, or one door rebuilt (ids = doorId); one Command with its companion step.
#[derive(Clone)]
pub struct MakeDoorCommand {
    pub ids: Vec<PartId>,
    /// As the caller gave them: a refusal names the parts, which only the run knows for a door or for leaves.
    pub opts: Option<Value>,
}

impl Op for MakeDoorCommand {
    fn label(&self) -> String {
        "Make Door".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let opts = match &self.opts {
            Some(v) if !self.ids.is_empty() => MakeDoorOptions::from_value(v, &what_of(before.design(), &self.ids).1)?,
            _ => MakeDoorOptions::default(),
        };
        let r = make(before.design(), Some(before.companion()), &self.ids, &opts)?;
        let label = if r.plan.rebuild { "Edit Door Motion" } else { "Make Door" };
        let (design, change) = (r.design.clone(), r.change.clone());
        let lining = door_record_of(before.companion(), r.plan.id).map_or_else(Vec::new, |r| r.made.lining);
        let motions = motions_with_reseats(before.design(), &design, vec![]);
        // A door's own states are made anew by its motion; its leaves become its Closed one.
        let from: Vec<MadeFrom> = if r.plan.rebuild { vec![] } else { r.plan.leaves.iter().map(|p| MadeFrom { new: r.plan.id, of: p.id, m: identity() }).collect() };
        Ok(Made::new(design, change).moving(motions).made_from(from).named(label.to_owned()).recording(move |c, d| {
            let plan = r.plan;
            // What was set on the leaves goes with them: a helper may have taken a leaf's id, which the change then doesn't name
            // as removed.
            let c = drop_part_marks(&c, &plan.leaves.iter().map(|p| p.id).collect());
            let record = DoorRecord {
                // States kept (no motion can be given then): the one they came from, if the record knew it, else none.
                motion: if plan.rebuild && plan.keep_states { plan.record.as_ref().and_then(|r| r.motion) } else { Some(plan.motion) },
                preset: plan.preset,
                sides: plan.record_sides,
                made: DoorMade { voids: r.voids, paths: r.paths, lining: lining.into_iter().filter(|id| d.parts.held(*id).is_some()).collect() },
                normal: Some(plan.frame.n),
                along: Some(plan.frame.t),
            };
            with_door_record(&c, plan.id, Some(&record))
        }))
    }
}

/// `text` with each doorSidesSwappedNote and doorSidesSwappedRefusal sentence in it said again with its sides named by
/// `names` (the panel's rows name a room void "Bridge (void 12)"); a side `names` doesn't hold keeps core's words, and
/// every other word stays as it is.
pub fn name_door_sides(text: &str, names: &DoorSideNames) -> String {
    let mut out = text.to_owned();
    for make in [swapped_note_words, swapped_refusal_words] {
        let sentence = make("\u{1}", "\u{2}");
        let Some((start, rest)) = sentence.split_once('\u{1}') else { continue };
        let mut done = String::new();
        let mut left = &out[..];
        while let Some(i) = left.find(start) {
            let (before, from) = left.split_at(i);
            done.push_str(before);
            match match_sides(&from[start.len()..], rest) {
                Some((f, b, after)) => {
                    let name = |w: &str| if w == SIDE_FOUND { w.to_owned() } else { names.get(&key_of_words(w)).cloned().unwrap_or_else(|| w.to_owned()) };
                    done.push_str(&make(&name(f), &name(b)));
                    left = after;
                }
                None => {
                    done.push_str(start);
                    left = &from[start.len()..];
                }
            }
        }
        done.push_str(left);
        out = done;
    }
    out
}

/// A rebuild added helpers the door lacked (a door made elsewhere, or a builder door whose helper was deleted): which.
pub fn door_added_note(added: &[DoorAddedPart]) -> String {
    let words: Vec<&str> = added
        .iter()
        .map(|a| match a {
            DoorAddedPart::DoorwayVoid => "doorway void",
            DoorAddedPart::HullVoid => "hull void",
            DoorAddedPart::WalkPath => "walk path",
            DoorAddedPart::Switches => "switches",
        })
        .collect();
    let list = match &words[..] {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    };
    format!("this step added the door's {list}, which it was missing")
}

/// The note for a leaf narrower than its preset by more than 0.5 in, or lower than 2 m (CLEARANCES.doorMinHeightFt), or null: the door-narrow check's rule (doorShortfall).
pub fn door_narrow_note(size: &DoorNarrowNoteSize, preset: &DoorPreset) -> Option<String> {
    let sizes = door_play_sizes();
    let (wide, what) = if *preset == DoorPreset::Hatch { (sizes.hatch.width_ft, "a hatch") } else { (sizes.interior.width_ft, "an interior door") };
    let short = door_shortfall(&DoorShortfallSize { width_ft: size.width_ft, height_ft: size.height_ft }, preset);
    let inches = |ft: f64| to_js_string(js_round(ft * 12.0 * 10.0) / 10.0);
    let mut out = vec![];
    if short.narrow {
        out.push(format!("the door is {} in ({} ft) wide, narrower than the {} in {what} is play-tested at", inches(size.width_ft), f2(size.width_ft), inches(wide)));
    }
    if short.low {
        out.push(format!("the door is {} in ({} ft) high, lower than 2 m ({} ft)", inches(size.height_ft), f2(size.height_ft), f2(DOOR_MIN_HEIGHT_FT)));
    }
    (!out.is_empty()).then(|| format!("{}: crew may get stuck in it", out.join("; ")))
}

/// What makeDoorCommand would use for these ids with no options: the panel's starting rows.
pub fn door_defaults(d: &Arc<Design>, c: &Arc<Companion>, ids: &[PartId]) -> Result<DoorDefaults, SohError> {
    let plan = plan_door(d, Some(c), ids, &MakeDoorOptions::default())?;
    // The access the step stores, which follows the voids it leaves tied to the door (stored_access): for a new door, its helpers
    // and any void already tied to its id, read from the plan with no make run; a rebuild runs the step to see.
    let access = if plan.rebuild {
        let r = make(d, Some(c), ids, &MakeDoorOptions::default())?;
        match r.design.parts.held(plan.id) {
            Some(p) => decode_door(p)?.access,
            None => plan.access,
        }
    } else {
        let hull_void = plan.helpers.as_ref().is_some_and(|h| h.hull_void.is_some());
        let hull = (hull_void || tied_open(d, plan.id, HULL_VOID)) && (plan.helpers.is_some() || tied_open(d, plan.id, ROOM_VOID));
        if hull { DOOR_HULL } else { plan.access }
    };
    let summary = |s: Option<FoundSide>| {
        s.map(|s| match s {
            FoundSide::Outside { .. } => FoundSideSummary::Outside,
            FoundSide::Void { void, .. } => FoundSideSummary::VoidRoom { void, room: room_of_void(d, void) },
        })
    };
    Ok(DoorDefaults { motion: plan.motion, preset: plan.preset, access: f64::from(access), sides: plan.sides.map(summary), frame: plan.frame, notes: plan.notes })
}

/// The Room part whose own room voids (roomVoidsOf) hold `voidId`, else the Room part of the void's group (a void tied to a door isn't among a room's own), or null.
pub fn room_of_void(d: &Arc<Design>, void_id: PartId) -> Option<PartId> {
    let rooms = || d.parts.iter().filter(|p| p.ty == ROOM);
    // A room whose shape can't be read owns no void here.
    let owns = |p: &&Arc<Part>| room_voids_of(d, p.id).is_ok_and(|vs| vs.iter().any(|v| v.id == void_id));
    if let Some(p) = rooms().find(owns) {
        return Some(p.id);
    }
    let v = d.parts.held(void_id).filter(|v| !group_units(v).is_empty())?;
    rooms().find(|p| p.header.group == v.header.group).map(|p| p.id)
}

/// Every room void a side can be: its id, the Room part it belongs to (roomVoidsOf) or null, and that room's display name (the companion's name, else its group) or null.
pub fn door_side_choices(d: &Arc<Design>, c: &Arc<Companion>) -> Vec<DoorSideChoicesResult> {
    let mut owner: std::collections::HashMap<PartId, PartId> = std::collections::HashMap::new();
    for p in d.parts.iter().filter(|p| p.ty == ROOM) {
        for v in room_voids_of(d, p.id).unwrap_or_default() {
            owner.entry(v.id).or_insert(p.id);
        }
    }
    let mut voids: Vec<PartId> = d.parts.iter().map(|p| p.id).filter(|id| d.parts.held(*id).is_some_and(|p| p.ty == ROOM_VOID && door_tied_to(d, p).is_none())).collect();
    voids.sort_unstable();
    voids.dedup();
    let name = |room: PartId| part_name(c, room).map(|t| t.to_string()).or_else(|| d.parts.held(room).map(|p| group_text(p)).filter(|g| !g.is_empty()));
    voids
        .into_iter()
        .map(|void| {
            let room = owner.get(&void).copied();
            DoorSideChoicesResult { void, room, name: room.and_then(name) }
        })
        .collect()
}

impl FromValue for MakeDoorOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let what = place;
        let no = |s: String| SohError::new(format!("{what}: {s}"));
        check_options(Some(v), &["motion", "preset", "access", "sides", "helpers", "states"], "a door", what, &[], None)?;
        let Value::Obj(m) = v else { return Ok(MakeDoorOptions::default()) };
        let given = |k: &str| m.get(k).filter(|v| **v != Value::Undef);
        let flag = |k: &str| match given(k) {
            None => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            _ => Err(no(format!("{k} is true or false"))),
        };
        let (helpers, states) = (flag("helpers")?, flag("states")?);
        let preset = match given("preset") {
            None => None,
            Some(Value::Str(s)) if s == "hatch" => Some(DoorPreset::Hatch),
            Some(Value::Str(s)) if s == "interior" => Some(DoorPreset::Interior),
            p => return Err(no(format!("the preset is 'hatch' or 'interior', not {}", quoted(p)))),
        };
        let access = match given("access") {
            None => None,
            Some(Value::Num(x)) if ACCESS_GIVEN.contains(x) => Some(*x),
            a => return Err(bad_access(what, &quoted(a))),
        };
        let one_side = |v: &Value| match v {
            Value::Null | Value::Undef => Ok(None),
            Value::Str(s) if s == "outside" => Ok(Some(DoorSide::Outside)),
            v => crate::api::plain::id(v, "").map(|id| Some(DoorSide::Part(id))).map_err(|_| no(format!("a side must be a part id, 'outside' or null, not {}", quoted(Some(v))))),
        };
        if given("motion").is_some() && states == Some(false) {
            return Err(no(DOOR_MOTION_WITH_KEPT_STATES.to_owned()));
        }
        let sides = match given("sides") {
            None | Some(Value::Null) => None,
            Some(Value::List(l)) if l.len() == 2 => Some([one_side(&l[0])?, one_side(&l[1])?]),
            _ => return Err(no("sides are two sides, front then back, each a part id, 'outside' or null".to_owned())),
        };
        let motion = given("motion").map(read_motion);
        Ok(MakeDoorOptions { motion, preset, access, sides, helpers, states })
    }
}

// ------------------------------------------------------------------ words

/// A rebuild's stored facing no longer matches any face of the leaf: it was found again.
pub const DOOR_NORMAL_STALE_NOTE: &str = "the leaf no longer faces the way the door's record says (it was reshaped or moved some other way since), so its facing was found again from the leaf";
/// A rebuild's stored along-direction of a level leaf no longer matches any edge of it: its longer side was found again.
pub const DOOR_ALONG_STALE_NOTE: &str = "the hatch's sides no longer lie the way the door's record says (it was reshaped or moved some other way since), so its longer side was found again from the leaf";
const SIDE_FOUND: &str = "the side it finds";

fn swapped_note_words(front: &str, back: &str) -> String {
    format!("the door's front faces {front}, so the sides were read as front {front} and back {back}")
}

fn swapped_refusal_words(front: &str, back: &str) -> String {
    format!("the door's front faces {front}, and a motion is read as seen from its front, so it would open the other way from the one meant: give the sides as front {front}, back {back}, or leave the motion out")
}

/// A side as the sides' words name it: by `names` when it holds the side, else "Outside" or "part 12".
fn side_words(s: Option<DoorSide>, names: Option<&DoorSideNames>) -> String {
    let named = |k: &str| names.and_then(|n| n.get(&k.to_owned()).cloned());
    match s {
        None => SIDE_FOUND.to_owned(),
        Some(DoorSide::Outside) => named("outside").unwrap_or_else(|| "Outside".to_owned()),
        Some(DoorSide::Part(id)) => named(&id.to_string()).unwrap_or_else(|| format!("part {id}")),
    }
}

/// The sides given were read the other way round, as front and back of the way the door faces. `names` names the sides it
/// holds.
pub fn door_sides_swapped_note(front: Option<DoorSide>, back: Option<DoorSide>, names: Option<&DoorSideNames>) -> String {
    swapped_note_words(&side_words(front, names), &side_words(back, names))
}

/// A motion given with sides that are the other way round from the way the door faces: it would come out mirrored.
/// `names` names the sides it holds.
pub fn door_sides_swapped_refusal(front: Option<DoorSide>, back: Option<DoorSide>, names: Option<&DoorSideNames>) -> String {
    swapped_refusal_words(&side_words(front, names), &side_words(back, names))
}

/// The side a text starts with ("Outside", "part 12", "the side it finds"), and what follows it.
fn take_side(s: &str) -> Option<(&str, &str)> {
    let n = if s.starts_with(SIDE_FOUND) {
        SIDE_FOUND.len()
    } else if s.starts_with("Outside") {
        "Outside".len()
    } else {
        let digits = s.strip_prefix("part ")?.bytes().take_while(u8::is_ascii_digit).count();
        (digits > 0).then_some("part ".len() + digits)?
    };
    Some(s.split_at(n))
}

/// The front and back a sentence names, and what follows it; `rest` is the sentence after its first side, with both marked.
fn match_sides<'a>(text: &'a str, rest: &str) -> Option<(&'a str, &'a str, &'a str)> {
    let (front, after) = take_side(text)?;
    let rest = rest.replace('\u{1}', front);
    let (middle, end) = rest.split_once('\u{2}')?;
    let (back, after) = take_side(after.strip_prefix(middle)?)?;
    Some((front, back, after.strip_prefix(end)?))
}

fn key_of_words(w: &str) -> String {
    w.strip_prefix("part ").unwrap_or("outside").to_owned()
}

const ACCESS_GIVEN: [f64; 4] = [0.0, 1.0, 5.0, 6.0];

fn bad_access(what: &str, given: &str) -> SohError {
    SohError::new(format!("{what}: access is 0 (Automatic), 1 (Standard), 5 (Decor) or 6 (Decor Automatic), not {given}; a hull door takes 4 from its Outside side, and lifts have their own tool"))
}

// ------------------------------------------------------------------ reading the selection

/// What the edit reads before it builds: the parts, the frame, the sides, and the choices.
struct DoorPlan {
    rebuild: bool,
    /// The refusals' opening words: "can't make a door from part 3", "can't rebuild door 7".
    what: String,
    /// The door's id: the existing door's, or next_part_id taken before the leaves go.
    id: PartId,
    leaves: Vec<Arc<Part>>,
    door: Option<Arc<Part>>,
    /// Per leaf, its faces (one entry, the Closed mesh, on a rebuild).
    faces: Vec<Arc<Mesh>>,
    frame: LeafFrame,
    sides: Sides,
    /// The sides to record: as given, or None when found.
    record_sides: Option<[DoorSide; 2]>,
    motion: DoorMotion,
    preset: DoorPreset,
    /// The access stored when the door is no hull door after the step (stored_access).
    access: u8,
    /// The design without the leaves: what the sides, helpers and pocket are read against.
    around: Arc<Design>,
    record: Option<DoorRecord>,
    notes: Vec<String>,
    helpers: Option<DoorwayHelpers>,
    /// A rebuild leaves states 0-14 as they are: states false was given, or the record holds no motion (a door made
    /// elsewhere whose own states were kept) and none was given.
    keep_states: bool,
}

/// A refusal in `what`'s words.
fn in_words<T>(what: &str, r: Result<T, SohError>) -> Result<T, SohError> {
    r.map_err(|e| SohError { message: format!("{what}: {}", e.message), ..e })
}

/// Whether the front is Outside and the back a room void: the front of a hull door is its room side.
fn hull_front_out(s: &Sides) -> bool {
    matches!(s, [Some(FoundSide::Outside { .. }), Some(FoundSide::Void { .. })])
}

/// Whether a direction is within 5° of `t`, either way.
fn runs_along(e: &Vec3, t: &Vec3) -> bool {
    let (l, el) = (length_hypot(t), length_hypot(e));
    // A stored facing still holds within this angle.
    let near = cos((5.0 * std::f64::consts::PI) / 180.0);
    l > 0.0 && el > 0.0 && el.is_finite() && dot(e, t).abs() / (el * l) >= near
}

/// Whether some edge of `m` runs along `t` (either way) within 5°.
fn edges_along(m: &Mesh, t: &Vec3) -> bool {
    m.shape.pos.view().tris().any(|[a, b, c]| [(a, b), (b, c), (c, a)].iter().any(|(p, q)| runs_along(&sub(q, p), t)))
}

/// Whether some triangle of `m` with any area faces along `n` (either sign) within 5°.
fn faces_along(m: &Mesh, n: &Vec3) -> bool {
    m.shape.pos.view().tris().any(|[a, b, c]| runs_along(&cross(&sub(b, a), &sub(c, a)), n))
}

/// Reads the selection and the options into what the edit builds.
/// Whether the parts named are one door, to rebuild, and how a refusal begins.
fn what_of(d: &Design, ids: &[PartId]) -> (bool, String) {
    match ids {
        [id] if d.parts.held(*id).is_some_and(|p| p.ty == DOOR) => (true, format!("can't rebuild door {id}")),
        [id] => (false, format!("can't make a door from part {id}")),
        _ => (false, format!("can't make a door from parts {}", ids.iter().map(PartId::to_string).collect::<Vec<_>>().join(", "))),
    }
}

fn plan_door(d: &Arc<Design>, c: Option<&Arc<Companion>>, ids: &[PartId], o: &MakeDoorOptions) -> Result<DoorPlan, SohError> {
    let Some(first) = ids.first() else { return Err(SohError::new("can't make a door: select one or more leaf parts (Mesh or Hull), or one door to rebuild")) };
    let (rebuild, what) = what_of(d, ids);
    let no = |s: String| SohError::new(format!("{what}: {s}"));
    if let Some(a) = o.access.filter(|a| !ACCESS_GIVEN.contains(a)) {
        return Err(bad_access(&what, &to_js_string(a)));
    }
    if o.motion.is_some() && o.states == Some(false) {
        return Err(no(DOOR_MOTION_WITH_KEPT_STATES.to_owned()));
    }
    let mut parts: Vec<Arc<Part>> = vec![];
    for id in ids {
        if parts.iter().any(|p| p.id == *id) {
            return Err(no(format!("part {id} is named twice")));
        }
        parts.push(d.parts.held(*id).cloned().ok_or_else(|| no(format!("there is no part {id} in this design")))?);
    }
    for (p, c) in parts.iter().filter_map(|p| c.map(|c| (p, c))) {
        if group_key_of(&c.links, p.id).is_some() {
            return Err(no(format!("part {} is a linked copy; Unlink it before making a door of it", p.id)));
        }
        if c.symmetry.contains_key(&p.id) {
            return Err(no(format!("turn Symmetry off on part {} before making a door of it", p.id)));
        }
    }
    let mut access_was = DOOR_AUTOMATIC;
    let mut faces = vec![];
    let door = rebuild.then(|| parts[0].clone());
    if let Some(door) = &door {
        let body = decode_door(door).map_err(|e| no(format!("its body can't be read ({})", e.message)))?;
        if body.access == DOOR_LIFT || body.access == DOOR_HULL_LIFT {
            return Err(no("it is a lift door, and lifts have their own tool".to_owned()));
        }
        let closed = state_meshes(door).iter().find(|m| m.state == DOOR_CLOSED).filter(|m| m.mesh.faces() > 0);
        faces.push(closed.ok_or_else(|| no("its Closed state is empty, so there is no leaf to move".to_owned()))?.mesh.clone());
        access_was = body.access;
    } else {
        if let Some(p) = parts.iter().find(|p| p.ty == DOOR) {
            return Err(no(format!("{} is a door; select it alone to rebuild its motion", describe_part(p))));
        }
        for p in &parts {
            let m = list_mesh(p).filter(|_| p.ty == MESH || p.ty == HULL);
            let m = m.ok_or_else(|| no(format!("{} can't be a door leaf; only Mesh and Hull parts can", describe_part(p))))?;
            if m.faces() == 0 {
                return Err(no(format!("{} has no faces", describe_part(p))));
            }
            faces.push(m.clone());
        }
    }
    let record = door.as_ref().and_then(|p| door_record_of(c?, p.id));
    let next = next_part_id(&d.parts);
    if !rebuild && f64::from(next) > max_new_part_id() {
        return Err(no("every part id is in use".to_owned()));
    }
    let id = if rebuild { *first } else { PartId(next as u16) };
    // The leaves are left out of what the sides, helpers and pocket are read against; a door being rebuilt stays, so the voids
    // tied to it are still seen as tied (and a door is no solid).
    let around = if rebuild {
        d.clone()
    } else {
        let left: Vec<Arc<Part>> = d.parts.iter().filter(|p| !ids.contains(&p.id)).cloned().collect();
        d.with_parts(d.parts.after(left.into()))
    };
    // The frame: provisional n first, the sides read along it, then n turned to the front. A rebuild whose record keeps the
    // normal the door was made with faces that way, n toward the same front, whatever was built round it since.
    let all = joined(&faces);
    let mut notes = vec![];
    // The stored normal, while some face of the leaf still faces that way (within 5°, either sign): moved whole, the record's
    // normal moved with it; reshaped or moved any other way, the facing is found again.
    let recorded = record.as_ref().and_then(|r| r.normal);
    let stored = recorded.filter(|n| faces_along(&all, n));
    if recorded.is_some() && stored.is_none() {
        notes.push(DOOR_NORMAL_STALE_NOTE.to_owned());
    }
    // A level leaf's along-direction likewise, while some edge of the leaf still runs that way (it comes from the leaf's longer
    // side, which a turn or mirror can read the other way round).
    let recorded_side = record.as_ref().and_then(|r| r.along);
    let side = recorded_side.filter(|t| edges_along(&all, t));
    // The facing that leaf_frame chose stays through a flip; it changes only to the leaf's other upright facing below.
    let mut along = stored;
    let mut frame = in_words(&what, leaf_frame(&all, None, along.as_ref(), side.as_ref()))?;
    let flipped = |f: &LeafFrame, along: Option<&Vec3>| leaf_frame(&all, Some(&sub(&f.center, &f.n)), along, side.as_ref());
    if recorded_side.is_some() && side.is_none() && frame.level {
        notes.push(DOOR_ALONG_STALE_NOTE.to_owned());
    }
    if stored.is_some_and(|n| dot(&frame.n, &n) < 0.0) {
        frame = flipped(&frame, along.as_ref())?;
    }
    let mut found = door_sides(&around, &frame);
    // A slab thicker than it is wide (a door in walls a meter or more apart) has its largest faces along the wall, so the area
    // rule reads it turned a quarter round: when that finds no side and the other upright facing finds both, that is its
    // facing. Only for the case it exists for: the misread frame's thickness is the leaf's real width and its width the real
    // thickness, so a thickness of at least half its width covers walls up to two leaf widths apart; a thinner leaf was read the
    // right way round and keeps its unknown side (and DOOR_SIDES_NOTE). Never with a stored normal: the search is for leaves
    // whose facing nobody recorded (older records, game doors, a new door).
    if stored.is_none() && !frame.level && frame.thick >= frame.width / 2.0 && found.sides.iter().any(Option::is_none) {
        let turned = [-frame.n[1], frame.n[0], 0.0];
        let alt = leaf_frame(&all, None, Some(&turned), None)?;
        let alt_found = door_sides(&around, &alt);
        if alt_found.sides.iter().all(Option::is_some) {
            (frame, found, along) = (alt, alt_found, Some(turned));
        }
    }
    let mut sides = found.sides;
    if !frame.level && hull_front_out(&sides) {
        frame = flipped(&frame, along.as_ref())?;
        sides.reverse();
    }
    // The sides given, or the record's (refused by id when one is gone), or the found ones.
    let kept = record.as_ref().and_then(|r| r.sides).filter(|_| o.sides.is_none());
    for (s, name) in kept.iter().flatten().zip(["front", "back"]) {
        if let DoorSide::Part(p) = s {
            if d.parts.held(*p).is_none() {
                return Err(no(format!("its {name} side, part {p}, is no longer in the design; choose that side again")));
            }
        }
    }
    let given = o.sides.or(kept.map(|s| s.map(Some))).filter(|s| s.iter().any(Option::is_some));
    let mut record_sides = None;
    if let Some(given) = given {
        // With a stored normal the leaf keeps its facing, so sides given the other way round (a hull door's Outside named first,
        // as its front was before it turned to face the room) are read as front and back of that facing. A motion given with
        // them is refused, as it is read from the front and would come out mirrored; with none (the record's motion is in the
        // stored facing already) the swap is taken and said in a note.
        let mut pair = given;
        sides = match in_words(&what, resolve_sides(&around, &frame, &given)) {
            Ok(s) => s,
            Err(e) => {
                let swapped = [given[1], given[0]];
                let Some(s) = stored.and_then(|_| resolve_sides(&around, &frame, &swapped).ok()) else { return Err(e) };
                if o.motion.is_some() {
                    return Err(no(door_sides_swapped_refusal(swapped[0], swapped[1], None)));
                }
                notes.push(door_sides_swapped_note(swapped[0], swapped[1], None));
                pair = swapped;
                s
            }
        };
        let as_given = |i: usize| pair[i].or(sides[i].map(side_of));
        record_sides = as_given(0).zip(as_given(1)).map(|(a, b)| [a, b]);
        if !frame.level && hull_front_out(&sides) {
            frame = flipped(&frame, along.as_ref())?;
            sides.reverse();
            record_sides = record_sides.map(|[a, b]| [b, a]);
        }
    }
    // The motion. A rebuild keeps the states when asked, or when the record holds no motion and none is given; the motion is then
    // only what the panel's rows start from, so the no-pocket note isn't said.
    let recorded_none = record.as_ref().is_some_and(|r| r.motion.is_none());
    let keep_states = rebuild && (o.states == Some(false) || (o.states.is_none() && o.motion.is_none() && recorded_none));
    let given = o.motion.clone().transpose().map_err(&no)?;
    let motion = match given.or(record.as_ref().and_then(|r| r.motion)) {
        Some(m) => m,
        None => {
            let solids = solids_near(&around, &SolidsNearF { center: frame.center }, 20.0 + js_max(frame.width, frame.height) * 3.0);
            let m = default_motion(&faces, &frame, &solids)?;
            if m.no_pocket && !keep_states {
                notes.push(DOOR_NO_POCKET_NOTE.to_owned());
            }
            m.motion
        }
    };
    if let Some(problem) = typed_problem(&motion, &faces, &frame)? {
        return Err(no(problem));
    }
    let outside = sides.iter().any(|s| matches!(s, Some(FoundSide::Outside { .. })));
    let preset = o.preset.or(record.as_ref().map(|r| r.preset)).unwrap_or(if outside { DoorPreset::Hatch } else { DoorPreset::Interior });
    // The access a door that isn't a hull door stores: the one given, else its own, a Hull one going back to Automatic as
    // SetHullDoor(false) does (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11743-11785). Whether it is a hull door
    // is read from the voids tied to it once the step is built (stored_access).
    let access = o.access.map_or(if access_was == DOOR_HULL { DOOR_AUTOMATIC } else { access_was }, |a| a as u8);
    // The helpers' geometry and the floor.
    let mut helpers = None;
    match sides {
        _ if frame.level => notes.push(DOOR_LEVEL_NOTE.to_owned()),
        [Some(a), Some(b)] => {
            if found.uncut_wall {
                notes.push(DOOR_WALL_NOTE.to_owned());
            }
            match doorway_helpers(&around, &frame, &[a, b]) {
                Ok(h) => helpers = Some(h),
                // Sides picked by hand (now or in the record) that give no doorway are refused; sides found give the states, and
                // the refusal's words as a note, so the panel can show them and ask for the sides.
                Err(e) if given.is_some() => return in_words(&what, Err(e)),
                Err(e) => notes.push(e.message),
            }
        }
        _ => notes.push(DOOR_SIDES_NOTE.to_owned()),
    }
    // A level hatch's width is its shorter side (the frame's height), its length its longer (the frame's width).
    let (width_ft, height_ft) = if frame.level { (frame.height, frame.width) } else { (frame.width, frame.height) };
    notes.extend(door_narrow_note(&DoorNarrowNoteSize { width_ft, height_ft }, &preset));
    let leaves = if rebuild { vec![] } else { parts };
    Ok(DoorPlan { rebuild, what, id, leaves, door, faces, frame, sides, record_sides, motion, preset, access, around, record, notes, helpers, keep_states })
}

/// A found side as a side the record can keep: its room void's id, or Outside.
fn side_of(s: FoundSide) -> DoorSide {
    match s {
        FoundSide::Void { void, .. } => DoorSide::Part(void),
        FoundSide::Outside { .. } => DoorSide::Outside,
    }
}

fn state_meshes(p: &Part) -> &[StateMesh] {
    if let PartBody::State(s) = &p.body { &s.meshes } else { &[] }
}

/// The two switch points (front first), or null when there is no floor to stand them on (an upright leaf with unknown
/// sides). A level leaf's lower switch stands 0.1 ft under it, or at the top of the room void below when that is lower
/// (so it is never in the ceiling between the rooms), unless that is further above the floor below than the 3 m a door
/// switch works from (DaSc::EnumControlPanels shows a door switch within 3 m, OpenShoresMain@ae5f268
/// src/lib/atom/entities/vehicles/dasc.cpp:4905; CLEARANCES.switchReachFt): then it stands CLEARANCES.switchHeightFt
/// above that floor, straight under the hatch, so someone below can reach it.
fn switches_for(plan: &DoorPlan) -> Option<[Vec3; 2]> {
    let f = &plan.frame;
    if !f.level {
        return plan.helpers.as_ref().map(|h| door_switches(f, h.floor));
    }
    let [above, below] = door_switches(f, f.center[2]);
    let under = || {
        let Some(FoundSide::Void { void, .. }) = plan.sides[1] else { return None };
        let m = list_mesh(plan.around.parts.held(void)?)?;
        let b = box_of(m.shape.pos.view().iter())?;
        let bottom = find_nearest_face(m, &[below[0], below[1], b.min[2] - 1.0], &[0.0, 0.0, 1.0])?;
        let top = find_nearest_face(m, &[below[0], below[1], b.max[2] + 1.0], &[0.0, 0.0, -1.0])?;
        // No higher than the room void's top under the hatch, so the switch is in the room, never in the ceiling between.
        let z = js_min(below[2], top.loc[2]);
        let floor = bottom.loc[2] - VOID_FLOOR_INSET_FT;
        Some([below[0], below[1], if z - floor <= SWITCH_REACH_FT { z } else { floor + SWITCH_HEIGHT_FT }])
    };
    Some([above, under().unwrap_or(below)])
}

/// The door with its 11 motion meshes; its own Closed mesh, and any stored state other than 0-10, are kept.
fn with_motion(plan: &DoorPlan, door: &Part, kept: &[StateMesh]) -> Result<Part, SohError> {
    let mut out: Vec<StateMesh> = motion_states(&plan.faces, &plan.frame, &plan.motion)?.into_iter().map(|m| StateMesh { state: m.state, mesh: m.faces }).collect();
    if let (Some(closed), Some(first)) = (kept.iter().find(|m| m.state == DOOR_CLOSED), out.first_mut()) {
        *first = closed.clone();
    }
    out.extend(kept.iter().filter(|m| m.state > DOOR_OPEN).cloned());
    out.sort_by_key(|m| m.state);
    let moved: Vec<StateId> = (1..=DOOR_OPEN.0).map(StateId).collect();
    with_state_meshes(door, out.into(), &moved)
}

/// The door part with its stored state, and with switches when it has none.
fn with_settings(p: Part, current: StateId, switches: Option<[Vec3; 2]>) -> Result<Part, SohError> {
    let b = decode_door(&p)?;
    let set = switches.filter(|_| b.switches == [None, None]);
    let PartBody::State(s) = &p.body else { return Ok(p) };
    if s.current == current && set.is_none() {
        return Ok(p);
    }
    let body = DoorBody { switches: set.map_or(b.switches, |s| s.map(Some)), ..b.clone() };
    encode_door(&p, current, s.meshes.clone(), &body)
}

/// Whether a part of `ty` is tied to door `id`'s Open state.
fn tied_open(d: &Design, id: PartId, ty: u8) -> bool {
    d.parts.iter().any(|p| p.ty == ty && num_setting(p, "assoc_part") == Some(f64::from(id.0)) && num_setting(p, "assoc_state") == Some(f64::from(DOOR_OPEN.0)))
}

/// The design with door `plan.id`'s access as the game will hold it after the step: Hull (4) when the voids tied to its
/// Open state make it a hull door (looksLikeHullDoor; SetHullDoor(true) turns Automatic, Standard and the decor accesses
/// into Hull, OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11743-11785), else the plan's access. It goes
/// through the settings path set_part_settings' door_access takes, which knows what each part version can store, and
/// refuses with its words what it can't. Also says whether the door changed.
fn stored_access(d: &Arc<Design>, plan: &DoorPlan) -> Result<(Arc<Design>, bool), SohError> {
    // AuDesign::LooksLikeHullDoor: a hull void and a room void both tied to its Open state.
    let access = if tied_open(d, plan.id, HULL_VOID) && tied_open(d, plan.id, ROOM_VOID) { DOOR_HULL } else { plan.access };
    let (Some(p), Some(place)) = (d.parts.held(plan.id), d.parts.place_of(plan.id)) else { return Ok((d.clone(), false)) };
    if decode_door(p)?.access == access {
        return Ok((d.clone(), false));
    }
    let mut set = Map::new();
    set.insert("door_access".to_owned(), Value::Num(f64::from(access)));
    let next = in_words(&plan.what, write_settings(p, &set))?;
    Ok((d.with_parts(d.parts.with_replaced(&[(place, Arc::new(next))])), true))
}

struct MadeDoor {
    plan: DoorPlan,
    design: Arc<Design>,
    change: ChangeEvent,
    voids: Vec<PartId>,
    paths: Vec<PartId>,
}

/// One helper a door wants: a void or its walk path.
struct Helper {
    ty: u8,
    geom: PartGeometry,
    group: Option<String>,
    what: DoorAddedPart,
}

fn state_bytes(p: &Part) -> Result<Vec<u8>, SohError> {
    let mut w = Writer::new();
    if let PartBody::State(s) = &p.body {
        write_state_body(&mut w, s)?;
    }
    Ok(w.buf)
}

/// Leaf parts (Mesh or Hull) into one door, or one door rebuilt (ids = [doorId]); one Command with its companion step.
/// Make (label "Make Door"): the leaf's frame (door-motion.ts leafFrame) with a provisional n; doorSides reads the two
/// sides along it, then n is turned to the front (the room side when the other is Outside; a level leaf's front is
/// above). The door's id is the lowest free one before the leaves go, so no leaf's companion entries pass to it. Its
/// Closed state is the leaves' faces, byte for byte, in order; states 1-10 come from the motion (given, else
/// defaultMotion with the leaves left out of its solids). It keeps the first leaf's group and is stored Closed, so it
/// shows where the leaf was (the game's Make Door leaves it Open; Finalize keeps either, AuScDoor::Finalize,
/// OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11630-11642). The leaves go as deletePart takes a part. With
/// both sides known on an upright leaf, a doorway void (in the front room void's group), a hull void for an Outside side,
/// and a walk path are added, tied to the door's Open state, and a switch goes on each face. The companion step refuses a
/// linked copy or a part with live symmetry, drops what was set on the leaves by their ids, and writes the door's record.
/// Rebuild (label "Edit Door Motion"): the leaf is the door's Closed mesh. With `states` true, states 1-10 are replaced
/// and 0 and 11-14 kept byte for byte, so a silhouette built from Closed stays; the stored state is kept when 0 or 10,
/// else Closed. With `states` false, or with neither a motion nor `states` given when the record holds none (a door made
/// elsewhere whose states were kept, recorded with motion null), every state byte is kept, and the record's motion stays
/// as it was (null for a door with no record). The id, group, settings and stop name stay; switches are set only when
/// both are unset. Sides: given, else the record's (a side the design lost is refused by its id), else doorSides.
/// Helpers: a recorded one that still exists is left as it is, unless the sides given differ from the record's, when it
/// is reshaped in place; one lost, or a kind with no part tied to the door at all, is added; a tied part not in the
/// record is never touched. Lift doors and an empty Closed state are refused. Access (both): through writeSettings'
/// door_access, the settings path set_part_settings takes; a door with a hull void and a room void tied to Open stores
/// Hull (4), as the game reads it (looksLikeHullDoor). Notes: DOOR_SIDES_NOTE, DOOR_LEVEL_NOTE, DOOR_WALL_NOTE,
/// DOOR_NO_POCKET_NOTE, doorNarrowNote, the words of a doorway that can't be made between sides that were found, and on a
/// rebuild doorAddedNote for the helpers and switches it added.
fn make(d: &Arc<Design>, c: Option<&Arc<Companion>>, ids: &[PartId], o: &MakeDoorOptions) -> Result<MadeDoor, SohError> {
    let plan = plan_door(d, c, ids, o)?;
    let what = &plan.what;
    let switches = switches_for(&plan);
    let tie = settings([("assoc_part", SettingValue::Num(f64::from(plan.id.0))), ("assoc_state", SettingValue::Num(f64::from(DOOR_OPEN.0)))]);
    let (mut voids, mut paths) = (vec![], vec![]);
    let mut add_tied = |r: InTurnResult, h: &Helper| {
        r.step(|d| {
            let p = new_part(d, &TypeOrName::Type(f64::from(h.ty)), &h.geom, Some(&tie), &NewPartOptions { group: h.group.clone(), ..NewPartOptions::default() })?;
            if h.ty == PATH_WALK { &mut paths } else { &mut voids }.push(p.id);
            add_part(d, &p)
        })
    };
    // The doorway void goes in the front room void's group (the back's, when the front is Outside).
    let room_void = plan.sides.iter().flatten().find_map(|s| if let FoundSide::Void { void, .. } = s { d.parts.held(*void) } else { None });
    let group = room_void.filter(|p| p.header.group.is_some()).map(|p| group_text(p));
    let mut helpers = vec![];
    if let Some(h) = plan.helpers.as_ref().filter(|_| o.helpers != Some(false)) {
        helpers.push(Helper { ty: ROOM_VOID, geom: PartGeometry::Faces { faces: h.doorway_void.clone() }, group, what: DoorAddedPart::DoorwayVoid });
        helpers.extend(h.hull_void.clone().map(|faces| Helper { ty: HULL_VOID, geom: PartGeometry::Faces { faces }, group: None, what: DoorAddedPart::HullVoid }));
        helpers.push(Helper { ty: PATH_WALK, geom: PartGeometry::FromTo { from: h.path.from, to: h.path.to, facing: None }, group: None, what: DoorAddedPart::WalkPath });
    }
    let told = |change: &ChangeEvent, notes: Vec<String>| merge_changes(change, &ChangeEvent::nothing().with_notes(notes));
    let Some(old) = &plan.door else {
        let of = &plan.leaves[0];
        let opts = DoorOptions { group: of.header.group.is_some().then(|| group_text(of)), ..DoorOptions::default() };
        let door = in_words(what, make_door(plan.id, &joined(&plan.faces), &opts).and_then(|p| with_motion(&plan, &p, &[])))?;
        let door = Arc::new(with_settings(door, DOOR_CLOSED, switches)?);
        let r = plan.leaves.iter().try_fold(InTurnResult::start(d), |r, leaf| r.step(|d| delete_part(d, leaf.id))).and_then(|r| r.step(|d| add_part(d, &door)));
        let r = in_words(what, r.and_then(|r| helpers.iter().try_fold(r, &mut add_tied)))?;
        let design = stored_access(&r.design, &plan)?.0;
        let change = told(&r.change, plan.notes.clone());
        return Ok(MadeDoor { design, change, voids, paths, plan });
    };
    // A rebuild: states 1-10 replaced (or none with states false), the settings, then the helpers.
    let b = decode_door(old)?;
    let mut added_parts = vec![];
    if switches.is_some() && b.switches == [None, None] {
        added_parts.push(DoorAddedPart::Switches);
    }
    let was = if let PartBody::State(s) = &old.body { s.current } else { DOOR_CLOSED };
    let door = if plan.keep_states { old.with_body(old.body.clone()) } else { in_words(what, with_motion(&plan, old, state_meshes(old)))? };
    let current = if plan.keep_states || was == DOOR_CLOSED || was == DOOR_OPEN { was } else { DOOR_CLOSED };
    let door = with_settings(door, current, switches)?;
    let mut r = InTurnResult::start(d);
    if let Some(place) = d.parts.place_of(plan.id).filter(|_| state_bytes(&door).ok() != state_bytes(old).ok()) {
        let design = d.with_parts(d.parts.with_replaced(&[(place, Arc::new(door))]));
        r = InTurnResult { design, change: ChangeEvent::parts(vec![], vec![], vec![plan.id]) };
    }
    let rec = plan.record.as_ref();
    let still = |ids: Option<&Vec<PartId>>| ids.into_iter().flatten().copied().filter(|i| d.parts.held(*i).is_some()).collect::<Vec<_>>();
    let mut rec_voids = still(rec.map(|r| &r.made.voids));
    let rec_paths = still(rec.map(|r| &r.made.paths));
    if !helpers.is_empty() {
        // Sides given that differ from the record's reshape the recorded helpers in place.
        let mut reshape = o.sides.is_some() && rec.is_some_and(|r| r.sides != plan.record_sides);
        let is = |id: PartId, ty: u8| d.parts.held(id).is_some_and(|p| p.ty == ty);
        // Sides with no Outside take away the builder's own hull voids, so the game no longer plays the door as a hull door
        // (LooksLikeHullDoor); a hull void it didn't make stays.
        if !helpers.iter().any(|h| h.ty == HULL_VOID) {
            let gone: Vec<PartId> = rec_voids.iter().copied().filter(|i| is(*i, HULL_VOID)).collect();
            rec_voids.retain(|i| !gone.contains(i));
            // The path ran out past the hull to meet that void: it follows the sides now, so it no longer ends outside.
            reshape = reshape || !gone.is_empty();
            for i in gone {
                r = in_words(what, r.step(|d| delete_part(d, i)))?;
            }
        }
        for h in &helpers {
            let mine = if h.ty == PATH_WALK { &rec_paths } else { &rec_voids };
            if let Some(own) = mine.iter().copied().find(|i| is(*i, h.ty)) {
                if reshape {
                    r = in_words(what, r.step(|d| match &h.geom {
                        PartGeometry::Faces { faces } => replace_geometry(d, own, faces, &ReplaceGeometryOpts::default()),
                        PartGeometry::FromTo { from, to, .. } => set_path_ends(d, own, &[*from, *to]),
                        PartGeometry::AtFacing { .. } => Ok((d.clone(), ChangeEvent::nothing())),
                    }))?;
                }
                continue;
            }
            // None of its own left (removing a helper takes its id out of the record): a door with a record gets it added again;
            // a door without one only when no part of this kind is tied to it at all. A tied part the builder didn't make is
            // never touched.
            let tied = |p: &Arc<Part>| p.ty == h.ty && num_setting(p, "assoc_part") == Some(f64::from(plan.id.0));
            if rec.is_none() && d.parts.iter().any(tied) {
                continue;
            }
            added_parts.push(h.what);
            r = in_words(what, add_tied(r, h))?;
        }
    }
    let (design, access_changed) = stored_access(&r.design, &plan)?;
    let mut change = r.change;
    if let Some(ids) = change.ids.as_mut().filter(|i| access_changed && !i.changed.contains(&plan.id) && !i.added.contains(&plan.id)) {
        ids.changed.push(plan.id);
    }
    // In the order the helpers were made, switches last.
    let lacked: Vec<DoorAddedPart> = DoorAddedPart::ALL.iter().copied().filter(|a| added_parts.contains(a)).collect();
    let mut notes = plan.notes.clone();
    if !lacked.is_empty() {
        notes.push(door_added_note(&lacked));
    }
    let change = told(&change, notes);
    Ok(MadeDoor { design, change, voids: [rec_voids, voids].concat(), paths: [rec_paths, paths].concat(), plan })
}
