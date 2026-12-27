// SPDX-License-Identifier: MIT
//! Ways into the ship: an entrance marked on the hull, then built with its door and its way down, and
//! hangar doors that open from inside. A ramp goes through build/ramp.rs `plan_boarding_ramp`.

use super::extent::refuse;
use super::given::{Outline, RoomRef};
use super::keep::{made_of, DownMade, Treads};
use super::links::{as_it_was, change_made, check_outline, end_on, heal_cuts, joint_gap, joint_notes, joint_of, lining_part, passage_of, remake_with_rooms, shape_door};
use super::make::fresh_look;
use super::openings::{box2, size_of, solid_between, straight_corners};
use super::outer::{at_hull, keeps_to_hull, with_keeping};
use super::passage::{frame_of, hull_skin};
use super::shape::long;
use crate::build::path_frames::col;
use super::work::Work;
use crate::build::clearances::clearances_ft::{HULL_DOOR_OUTSIDE_FT, VOID_OVERLAP_FT};
use crate::build::doorway::{f2, path_up_ft};
use crate::build::fresh_look::{flat_attr, laid_flat, Up, TILE_FT};
use crate::build::ramp::{add_boarding_ramp_askew, add_ramp_path_askew, ramp_ft::BELOW_GROUND_FT, Turn};
use crate::build::room_owned::WantedPart;
use crate::build::rooms::{list_mesh, num_setting, settings};
use crate::companion::room_look::{look_in, with_look};
use crate::companion::rooms::with_new_link;
use crate::companion::{changed_keys, LinkEnd, OwnedJob, OwnedPart, RoomLink, RoomLinkKind, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{BARRIER, HULL_VOID, LANDING_GEAR, PATH_LADDER, PATH_WALK, ROOM_VOID};
use crate::format::parts::{Part, PartBody, PartId, StateMesh};
use crate::format::units::FEET_PER_METER;
use crate::geometry::ground::landed_ground;
use crate::geometry::movement::path_blocker;
use crate::geometry::obstruction::{is_inside_hull, obstruction_model};
use crate::geometry::paths::path_segment_ends;
use crate::geometry::state::{flight_state, landed_state};
use crate::js::json::Map;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::FromValue;
use crate::model::change::merge_changes;
use crate::model::edit::{run, Cx, Done, Edit, Made, Op, State};
use crate::model::mat4::{apply_point, apply_vector, invert_affine, multiply, translation, Mat4};
use crate::model::settings::{read_settings, SettingValue};
use crate::model::state_parts::{decode_door, encode_door, DOOR_CLOSED, DOOR_OPEN, GEAR_EXTENDED};
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{add_scaled, distance, Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// A ramp's fall for each foot out, and a boarding stair's.
const RAMP_FALL: f64 = 0.5;
const STAIR_FALL: f64 = 0.8;
/// The furthest a recessed hangar door's lane is followed out to open space.
const LANE_FT: f64 = 400.0;

/// How far a hangar door's path runs into the hangar, along the door's axis.
pub const INTO_HANGAR_FT: f64 = 2.0 * FEET_PER_METER;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("markEntrance", |a, _| Ok(Arc::new(MarkEntrance { room: a.typed_or_none(0, "markEntrance: room")?, at: a.typed(1, "markEntrance: at")?, size: a.typed(2, "markEntrance: size")? })));
    makers.own("unmarkEntrance", |a, _| Ok(Arc::new(UnmarkEntrance { link: a.typed(0, "unmarkEntrance: link")? })));
    makers.own("addEntrance", |a, _| Ok(Arc::new(AddEntrance { spec: a.typed(0, "addEntrance: spec")?, down: a.typed(1, "addEntrance: down")? })));
}

/// Marks where an entrance will be: a planned link, no parts. `at` is in the ship, +z into the ship.
#[derive(Clone)]
pub struct MarkEntrance {
    pub room: Option<RoomRef>,
    pub at: Mat4,
    /// Width and height.
    pub size: Vec2,
}

#[derive(Clone)]
pub struct UnmarkEntrance {
    pub link: Text,
}

bag! {
    /// A marked entrance.
    pub struct MarkedEntrance {
        needs { link: Text = "link" }
    }
}

bag! {
    pub struct NewEntrance {
        needs { room: RoomRef = "room", at: Mat4 = "at", outline: Outline = "outline" }
    }
}

#[derive(Clone)]
pub enum EntranceSpec {
    Marked(MarkedEntrance),
    New(NewEntrance),
}

/// Told apart by `link`.
impl FromValue for EntranceSpec {
    fn from_value(v: &Value, place: &str) -> Result<EntranceSpec, SohError> {
        match crate::api::plain::object(v, place)?.get("link") {
            Some(_) => MarkedEntrance::from_value(v, place).map(EntranceSpec::Marked),
            None => NewEntrance::from_value(v, place).map(EntranceSpec::New),
        }
    }
}

named! {
    pub enum DownBy { None = "none", Ladder = "ladder", Ramp = "ramp", Stairs = "stairs" }
}
by_name!(DownBy);

bag! {
    /// For full ships: the Remote Spacecraft bit, the Remote Vehicle bit when asked, a path tied to the door's Open state into the
    /// hangar, without which a ship inside can't open it (OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:1178-1240), and a hull
    /// void tied to Open where the door is recessed.
    #[derive(Default)]
    pub struct HangarDoor {
        may { remote_vehicle: bool = "remoteVehicle" }
    }
}

bag! {
    /// How people get down, and whether that comes with the landing gear.
    pub struct WayDown {
        needs { by: DownBy = "by" }
        may { width: f64 = "width", with_gear: bool = "withGear", hangar: HangarDoor = "hangar" }
    }
}

/// Builds an entrance: a hull door with its room and hull voids, and the way down to the ground the gear stands on.
#[derive(Clone)]
pub struct AddEntrance {
    pub spec: EntranceSpec,
    pub down: WayDown,
}

impl Op for MarkEntrance {
    fn label(&self) -> String {
        "Add placeholder".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let [x, y] = self.size.map(|s| s / 2.0);
        let outline = straight_corners(&[[-x, -y], [x, -y], [x, y], [-x, y]]);
        check_outline(&Outline(outline.clone()))?;
        let mut w = Work::begin(before)?;
        let mut ends = vec![];
        if let Some(r) = &self.room {
            ends.push(end_on(&w.rooms(), &w.key(r)?, &self.at)?);
        }
        ends.push(LinkEnd::Outside { at: self.at });
        let (e, _) = with_new_link(&w.rooms(), RoomLinkKind::Entrance, ends, &mut |l| {
            l.planned = true;
            l.outline = outline.clone();
        });
        w.set_rooms(e);
        // Its sill, not its middle, is what people step off.
        let sill = sill_of(&self.at, y);
        let drop = entrance_drop(w.design(), &sill)?;
        w.note(drop_words(&drop));
        Ok(w.finish(before))
    }
}

/// The frame of an entrance's lowest edge.
fn sill_of(at: &Mat4, half: f64) -> Mat4 {
    let k = if col(at, 1)[2] < 0.0 { half } else { -half };
    multiply(at, &crate::model::mat4::translation(&[0.0, k, 0.0]))
}

fn drop_words(d: &EntranceDrop) -> String {
    match (d.ground_ft, d.blocked) {
        (None, _) => "The ship has no hull or landing gear to stand on yet, so how high the entrance is can't be said.".to_owned(),
        (Some(h), None) => format!("Landed, its sill is {} over the ground.", long(h)),
        (Some(h), Some(p)) => format!("Landed, its sill is {} over the ground, with part of the ship in the way at ({}, {}, {}) ft.", long(h), f2(p[0]), f2(p[1]), f2(p[2])),
    }
}

impl Op for UnmarkEntrance {
    fn label(&self) -> String {
        "Unmark entrance".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let l = w.link(&self.link)?;
        if !l.planned {
            return refuse("this entrance is built already; delete it as a connection");
        }
        w.change_rooms(|e| drop(e.links.remove(&self.link)));
        Ok(w.finish(before))
    }
}

impl Op for AddEntrance {
    fn label(&self) -> String {
        "Build entrance".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let key = match &self.spec {
            EntranceSpec::Marked(m) => {
                let l = w.link(&m.link)?;
                if l.kind != RoomLinkKind::Entrance {
                    return refuse(format!("{} is not an entrance", m.link));
                }
                if !matches!(l.ends.first(), Some(LinkEnd::Room { .. })) {
                    return refuse("this entrance was marked with no room behind it: mark it again on the room it opens into");
                }
                heal_cuts(&mut w, &m.link)?;
                w.set_link(&m.link, with_keeping(RoomLink { planned: false, ..(*w.link(&m.link)?).clone() }));
                m.link.clone()
            }
            EntranceSpec::New(n) => {
                check_outline(&n.outline)?;
                let ends = vec![end_on(&w.rooms(), &w.key(&n.room)?, &n.at)?, LinkEnd::Outside { at: n.at }];
                let (e, key) = with_new_link(&w.rooms(), RoomLinkKind::Entrance, ends, &mut |l| {
                    l.outline = n.outline.0.clone();
                    *l = with_keeping(l.clone());
                });
                w.set_rooms(e);
                key
            }
        };
        // New from here on, marked before or not: its lining is laid as a room's walls are.
        let l = w.link(&key)?;
        if l.part.is_none() && look_in(&l.extra).is_none() {
            w.set_link(&key, RoomLink { extra: with_look(l.extra.clone(), &fresh_look(w.design(), false, false)), ..(*l).clone() });
        }
        let d = &self.down;
        let hangar = d.hangar.as_ref().map(|h| h.remote_vehicle.unwrap_or(false));
        // The door alone first: the way down is laid against it.
        let down = DownMade { by: d.by, width: d.width, with_gear: d.with_gear.unwrap_or(false), hangar, treads: None, more: made_of(&*w.link(&key)?).down.and_then(|d| d.more) };
        change_made(&mut w, &key, |m| m.down = Some(DownMade { by: DownBy::None, ..down.clone() }))?;
        let gap = joint_gap(&w, &key)?;
        w.set_link(&key, RoomLink { gap, ..(*w.link(&key)?).clone() });
        remake_with_rooms(&mut w, &key)?;
        let opts = as_it_was(&w, &key)?;
        shape_door(&mut w, &key, &opts)?;
        remake_with_rooms(&mut w, &key)?;
        change_made(&mut w, &key, |m| m.down = Some(down.clone()))?;
        joint_notes(&mut w, &key)?;
        if w.link(&key)?.gap.is_none() {
            // Why there is none, `remake_link` says.
            if let Ok(way) = way_down(&w, &key)? {
                w.notes(way.notes);
            }
            super::links::remake_link(&mut w, &key, &[])?;
        }
        if hangar.is_some() {
            // OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:1178-1240
            let l = w.link(&key)?;
            if l.gap.is_none() && l.parts.iter().any(|p| p.job == OwnedJob::Path && p.part.is_some()) {
                w.note("A ship inside can open this door by remote, since its path runs into the room, and one outside can within 1500 ft (457 m).");
            } else {
                w.note("A ship outside can open this door by remote within 1500 ft (457 m), but one inside can't yet: the door has no path into the room.");
            }
            if !super::checks_links::has_gravity_module(w.design())? {
                w.note(NO_GRAVITY);
            }
        }
        Ok(w.finish(before))
    }
}

pub(super) const NO_GRAVITY: &str = "This ship's life support gives no gravity. A landed ship moors only with gravity aboard, from a gravity life support module or an atmosphere.";

/// An entrance's doorway, path and lining: what its way down is laid against. A hangar's lane runs on to open space.
pub(super) fn doorway_of(w: &Work, key: &Text) -> Result<Vec<WantedPart>, SohError> {
    let l = w.link(key)?;
    let j = joint_of(w, &l)?;
    let p = passage_of(w, &l, &j)?;
    let mut out = p.wanted;
    let hangar = made_of(&l).down.is_some_and(|d| d.hangar.is_some());
    // No lane through a hull that isn't cut, as with a room between.
    let cut = j.out.is_some() || !keeps_to_hull(&l) || hull_skin(w.design(), &j.place)?.is_some();
    let line = at_hull(&j.place).outline;
    if let (true, Some([near, far])) = (hangar && cut, p.skin) {
        let mut m = obstruction_model(w.design(), flight_state())?;
        // The lane as last made is no reason to end it sooner.
        let own = |id| l.parts.iter().any(|p| p.job == OwnedJob::Doorway && p.part == Some(id));
        m.hull_voids = m.hull_voids.iter().filter(|v| !own(v.id)).cloned().collect();
        let [lo, hi] = box2(&line);
        let places = [[(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0], lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
        let (mut end, mut clear, mut z) = (far, 0.0, far);
        while z > far - LANE_FT && clear < 4.0 {
            z -= 1.0;
            let mut inside = false;
            for q in &places {
                inside = inside || is_inside_hull(&m, &apply_point(&j.place.frame, &[q[0], q[1], z]))?;
            }
            // To the next place tried, which is out: the hull ends somewhere before it.
            (end, clear) = if inside { (z - 1.0, 0.0) } else { (end, clear + 1.0) };
        }
        if end < far - HULL_DOOR_OUTSIDE_FT {
            let to = multiply(&invert_affine(&j.at)?, &j.place.frame);
            let (a, b) = (super::openings::at_z(&line, near + VOID_OVERLAP_FT), super::openings::at_z(&line, end - VOID_OVERLAP_FT));
            if let Some(x) = out.iter_mut().find(|x| x.ty == HULL_VOID) {
                x.faces = Some(solid_between(&a, &b, &to, "can't make the lane to the hangar door")?);
            }
        }
    }
    let look = look_in(&l.extra);
    // Drawn with y up, as every joint is.
    out.extend(lining_part(w, &l, &j)?.map(|x| WantedPart { faces: x.faces.map(|m| look.map_or(m.clone(), |k| laid_flat(&m, Up::Y, k.feet))), ..x }));
    Ok(out)
}

/// The parts of an entrance's way down, in the link's frame, and what the answer says of it.
struct WayMade {
    /// In place of, or beside, the doorway's own.
    parts: Vec<WantedPart>,
    /// Faces to show while the door is open, in the ship.
    seen: Option<Arc<Mesh>>,
    notes: Vec<String>,
}

fn way_down(w: &Work, key: &Text) -> Result<Result<WayMade, String>, SohError> {
    let l = w.link(key)?;
    let made = made_of(&l);
    let (Some(down), Some(door)) = (made.down, l.part) else { return Ok(Ok(WayMade { parts: vec![], seen: None, notes: vec![] })) };
    let j = joint_of(w, &l)?;
    let d = w.design();
    let [lo, hi] = box2(&at_hull(&j.place).outline);
    let low = apply_point(&j.place.frame, &[(lo[0] + hi[0]) / 2.0, lo[1], j.walls[0]]);
    let drop = entrance_drop(d, &frame_of(&col(&j.place.frame, 0), &col(&j.place.frame, 1), &col(&j.place.frame, 2), &low))?;
    let mut notes = vec![drop_words(&drop)];
    if down.by == DownBy::None {
        return Ok(Ok(WayMade { parts: vec![], seen: None, notes }));
    }
    let Some(high) = drop.ground_ft else { return Ok(Err("the ship has no landing gear or hull to stand on, so there is no ground to reach.".to_owned())) };
    if high < 0.1 {
        return Ok(Err("the sill is at the ground already.".to_owned()));
    }
    let ground = low[2] - high;
    let to_link = invert_affine(&j.at)?;
    if down.by == DownBy::Ladder {
        let gear = d.parts.iter().find(|p| p.ty == LANDING_GEAR).map(|p| p.id).filter(|_| down.with_gear);
        let (part, state) = gear.map_or((door, DOOR_OPEN), |g| (g, GEAR_EXTENDED));
        let out = add_scaled(&low, &col(&j.place.frame, 2), -1.5);
        let ends = [[out[0], out[1], ground + path_up_ft()], [out[0], out[1], low[2] + path_up_ft()]].map(|p| apply_point(&to_link, &p));
        let set = settings([("assoc_part", SettingValue::Num(f64::from(part.0))), ("assoc_state", SettingValue::Num(f64::from(state.0)))]);
        notes.push("The ladder is the way people climb; it has no rungs to see, since they would hang there in flight.".to_owned());
        if down.with_gear && gear.is_none() {
            notes.push("The ship has no landing gear yet, so the ladder is there while the door is open. Once the ship has gear, the ladder comes with that.".to_owned());
        }
        return Ok(Ok(WayMade { parts: vec![WantedPart { job: OwnedJob::Steps, key: "ladder".to_owned(), ty: PATH_LADDER, faces: None, ends: Some(ends), facing: Some(apply_vector(&to_link, &col(&j.place.frame, 2))), group: String::new(), settings: set, surfaces: None }], seen: None, notes }));
    }
    // The ramp builder works along an axis, either way: the ship's nearest where the way out is on it, else that one turned onto the way out. The
    // ship itself never is, as the voids are measured against its collision shapes, and a turned ship has others.
    let n = col(&j.place.frame, 2).map(|x| -x);
    let level = crate::js::jsmath::hypot2(n[0], n[1]);
    if level < 0.5 {
        return Ok(Err("it opens up or down, where a ramp or stairs can't start.".to_owned()));
    }
    let (c, s) = (n[0] / level, n[1] / level);
    let (axis, e): (usize, Vec2) = if c.abs() >= s.abs() { (0, [c.signum(), 0.0]) } else { (1, [0.0, s.signum()]) };
    let (cos, sin) = (c * e[0] + s * e[1], c * e[1] - s * e[0]);
    let aligned = sin.abs() < 1e-9;
    let (cos, sin) = if aligned { (1.0, 0.0) } else { (cos, sin) };
    let askew = (!aligned).then_some(Turn { cos, sin });
    let turn: Mat4 = [cos, -sin, 0.0, 0.0, sin, cos, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    let sill = apply_point(&turn, &low);
    let half = down.width.unwrap_or(if j.out.is_some() { hi[0] - lo[0] } else { size_of(&l.outline)[0] }) / 2.0;
    let fall = if down.by == DownBy::Ramp { RAMP_FALL } else { STAIR_FALL };
    let (z0, run, tall) = (sill[2], high / fall, hi[1] - lo[1]);
    // How far along the ship's axis a place is that lies `u` out from the sill.
    let out = |u: f64| sill[axis] + e[axis] * u;
    let line = |l: &[Vec2]| Value::List(l.iter().map(|p| Value::List(p.iter().map(|x| Value::Num(*x)).collect())).collect());
    let mut spec = Map::new();
    for (k, v) in [
        ("out", Value::Str(format!("{}{}", if e[axis] > 0.0 { "+" } else { "-" }, ["x", "y"][axis]))),
        ("surface", line(&[[out(-0.5), z0], [out(0.0), z0 - 0.01], [out(run), ground]])),
        ("roomInner", Value::Num(out(-1.0))),
        ("roomTop", line(&[[out(-1.0), z0 + tall], [out(0.0), z0 + tall], [out(run), ground + tall]])),
        ("shutInner", Value::Num(out(crate::build::clearances::clearances_ft::DOOR_THICKNESS_FT))),
        ("shutTop", line(&[[out(0.7), z0 + tall], [out(run), ground + tall]])),
        ("pathPastFootFt", Value::Num(0.0)),
        ("ground", Value::Num(ground)),
        ("across", Value::List(vec![Value::Num(sill[1 - axis] - half), Value::Num(sill[1 - axis] + half)])),
    ] {
        spec.insert(k.to_owned(), v);
    }
    let spec = Value::Obj(spec);
    // Seen: a sloping slab, or steps on it, first with +x the way out from the sill's middle.
    let place = translation(&[0.0, 0.0, z0]);
    // A flight climbs along +x: this one is seen from its foot.
    let from_foot: Mat4 = [-1.0, 0.0, 0.0, run, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, ground, 0.0, 0.0, 0.0, 1.0];
    let seen = if down.by == DownBy::Stairs {
        transform_faces(&super::steps::flight(run, high, 2.0 * half, super::steps::RISER_FT)?.treads, &from_foot)?
    } else {
        let side: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let o = super::openings::Opening { at: side, outline: straight_corners(&[[0.0, -0.3], [run, -high - 0.01], [run, -high], [0.0, 0.0]]) };
        transform_faces(&super::openings::prism(&o, -half, half)?, &place)?
    };
    let seen = laid_flat(&seen, Up::Z, TILE_FT);
    let seen = transform_faces(&seen, &[e[0], -e[1], 0.0, sill[0], e[1], e[0], 0.0, sill[1], 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0])?;
    let laid = add_boarding_ramp_askew(d, door, &spec, askew).and_then(|(x, told)| if l.crew { add_ramp_path_askew(&x, door, &spec, askew).map(|r| (r.design, told)) } else { Ok((x, told)) });
    let (after, told) = match laid {
        Ok(x) => x,
        Err(e) => return Ok(Err(e.message)),
    };
    if told.notes.iter().any(|n| n.contains("still")) {
        notes.push("Some steps beside the ramp still join the ship onto air: see the checks.".to_owned());
    }
    // What the builder added or changed, as parts of the link.
    let mut parts: Vec<WantedPart> = vec![];
    let mut count = [0; 3];
    for p in after.parts.iter() {
        let was = d.parts.held(p.id);
        if was.is_some_and(|q| q.rev == p.rev) || p.id == door {
            continue;
        }
        let mine = was.and_then(|_| l.parts.iter().find(|x| x.part == Some(p.id)));
        let (job, name) = match (mine, p.ty) {
            (Some(x), _) => (x.job, x.key.to_string()),
            (None, _) if was.is_some() => continue,
            (None, BARRIER) => (OwnedJob::Steps, "floor".to_owned()),
            (None, ty) => {
                let (i, word) = match ty {
                    ROOM_VOID => (0, "aboard"),
                    HULL_VOID => (1, "clear"),
                    _ => (2, "leg"),
                };
                count[i] += 1;
                (if ty == PATH_WALK { OwnedJob::Path } else { OwnedJob::Steps }, format!("{word}{}", count[i]))
            }
        };
        parts.push(as_wanted(p, job, name, &to_link)?);
    }
    let seen = transform_faces(&seen, &invert_affine(&turn)?)?;
    notes.push(crate::build::ramp::RAMP_UNPROVEN.to_owned());
    if down.with_gear {
        notes.push("The way down opens with the door: open it once the gear is down.".to_owned());
    }
    Ok(Ok(WayMade { parts, seen: Some(seen), notes }))
}

/// A part of a design as an owner wants it, `m` taking the design to the owner's frame.
fn as_wanted(p: &Arc<Part>, job: OwnedJob, key: String, m: &Mat4) -> Result<WantedPart, SohError> {
    let faces = list_mesh(p).map(|x| transform_faces(x, m)).transpose()?;
    let ends = if faces.is_some() { None } else { path_segment_ends(p)?.map(|e| e.map(|q| apply_point(m, &q))) };
    let set = read_settings(p).iter().filter(|(s, _)| s.name != "gravity_up").map(|(s, v)| (s.name.to_owned(), v.clone())).collect();
    Ok(WantedPart { job, key, ty: p.ty, faces, ends, facing: None, group: super::passage::group_name(p), settings: set, surfaces: None })
}

pub fn wanted_of_entrance(w: &Work, key: &Text) -> Result<Vec<WantedPart>, SohError> {
    Ok(with_way_down(w, key, doorway_of(w, key)?)?.0)
}

/// The doorway with the way down laid against it, and the faces of that way to be seen while the door is open. Says why when
/// it can't be laid.
pub(super) fn with_way_down(w: &Work, key: &Text, doorway: Vec<WantedPart>) -> Result<(Vec<WantedPart>, Result<Option<Arc<Mesh>>, String>), SohError> {
    let way = match way_down(w, key)? {
        Ok(way) => way,
        Err(why) => return Ok((doorway, Err(why))),
    };
    let mut out = doorway;
    for p in way.parts {
        match out.iter_mut().find(|x| x.job == p.job && x.key == p.key) {
            // The doorway's group and gravity stay as they were made.
            Some(x) => (x.faces, x.ends) = (p.faces, p.ends),
            None => out.push(p),
        }
    }
    Ok((out, Ok(way.seen)))
}

/// The longest way from the first corner of some last faces of a mesh to another of theirs.
fn long_of(m: &Mesh, from: u32) -> f64 {
    let pos = m.shape.pos.view();
    let all: Vec<Vec3> = (from..m.faces()).flat_map(|f| pos.iter_of(m.corners(f)).copied().collect::<Vec<_>>()).collect();
    all.iter().map(|p| distance(p, &all[0])).fold(0.0, f64::max)
}

/// Has the Open state of an entrance's door show its way down, `seen`, and no other: a ramp's faces go with that state, so they are gone when it
/// shuts. They are its last faces, and the door's own before them stay as they are, painted or not.
pub(super) fn show_way(w: &mut Work, key: &Text, seen: Option<Arc<Mesh>>) -> Result<(), SohError> {
    const SAME_FT: f64 = 1e-3;
    let made = made_of(&*w.link(key)?);
    let Some(down) = made.down else { return Ok(()) };
    let mine = made.held.iter().find(|h| h.stop.is_none() && h.shaped).and_then(|h| w.design().parts.held(h.part)).cloned();
    let Some((p, body)) = mine.as_ref().and_then(|p| if let PartBody::State(b) = &p.body { Some((p, b)) } else { None }) else { return Ok(()) };
    let of = |state| body.meshes.iter().find(|m| m.state == state).map(|m| m.mesh.clone());
    let (Some(shut), Some(open)) = (of(DOOR_CLOSED), of(DOOR_OPEN)) else { return Ok(()) };
    // Where the old way down begins among the faces.
    let from = match down.treads {
        Some(t) if open.faces() > t.faces && (long_of(&open, open.faces() - t.faces) - t.long).abs() < SAME_FT * t.long.max(1.0) => open.faces() - t.faces,
        // Made again since by the door's own tools, without them.
        Some(_) if open.faces() <= shut.faces() => open.faces(),
        Some(_) => {
            w.note("The ramp or stairs drawn with the open door were changed by hand, so they stay as they are.");
            return Ok(());
        }
        None => open.faces(),
    };
    let old = from..open.faces();
    let now = |m: &Mesh| Treads { faces: m.faces(), long: long_of(m, 0) };
    let same = match &seen {
        None => old.is_empty(),
        Some(m) => {
            let is = open.shape.pos.view();
            let is: Vec<Vec3> = old.clone().flat_map(|f| is.iter_of(open.corners(f)).copied().collect::<Vec<_>>()).collect();
            let want = m.shape.pos.view();
            m.faces() as usize == old.len() && want.iter().len() == is.len() && want.iter().zip(&is).all(|(a, b)| distance(a, b) < SAME_FT)
        }
    };
    if !same {
        // Of a plain door, plain.
        let flat = flat_attr();
        let plain = from > 0 && (0..from).all(|f| open.attr(f) == &flat[..]);
        let mut b = MeshBuilder::new(open.corners_len() / 3, open.faces() as usize);
        b.copy_faces(&open, 0..from);
        if let Some(m) = &seen {
            let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
            for f in 0..m.faces() {
                m.corners(f).for_each(|c| b.corner(*pos.at(c), *nrm.at(c), m.uv.at(c), m.trailer(c)));
                // In the paint the old ones had.
                let looks = if old.is_empty() { if plain { &flat[..] } else { m.attr(f) } } else { open.attr(if m.faces() as usize == old.len() { from + f } else { from }) };
                b.face(m.kind(f), looks, m.face_edges(f), None);
                b.as_in(m, f);
            }
        }
        let mesh = b.finish(Some(&open));
        let meshes: Box<[StateMesh]> = body.meshes.iter().map(|m| if m.state == DOOR_OPEN { StateMesh { state: m.state, mesh: mesh.clone() } } else { m.clone() }).collect();
        let door = encode_door(p, body.current, meshes, decode_door(p)?)?;
        super::lifts::put_part(w, door)?;
    }
    let treads = seen.as_deref().map(now);
    if same && down.treads.is_some() == treads.is_some() {
        return Ok(());
    }
    change_made(w, key, |m| m.down.iter_mut().for_each(|d| d.treads = treads))
}

// ------------------------------------------------------------------ after another edit

/// How near the ground a way down has to end to be right.
const ON_GROUND_FT: f64 = 0.01;

/// Lays an entrance's way down again on the ground there is now.
struct LayAgain {
    link: Text,
}

impl Op for LayAgain {
    fn label(&self) -> String {
        "Lay the way down again".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        super::links::remake_link(&mut w, &self.link, &[])?;
        Ok(w.finish(before))
    }
}

/// The part of a way down that ends at the ground: a ramp's floor, which stairs have too, or a ladder.
fn foot_of(l: &RoomLink) -> Option<&OwnedPart> {
    l.parts.iter().find(|p| p.job == OwnedJob::Steps && (p.key == *"floor" || p.key == *"ladder"))
}

/// The first gear, which a ladder is tied to where that is asked.
fn first_gear(d: &Design) -> Option<PartId> {
    d.parts.iter().find(|p| p.ty == LANDING_GEAR).map(|p| p.id)
}

/// Whether a way down ends where the ground is, and a ladder comes with what it should.
fn stands_on(d: &Design, l: &RoomLink, ground: f64) -> Result<bool, SohError> {
    let Some(p) = foot_of(l).and_then(|p| d.parts.held(p.part?)) else { return Ok(false) };
    if p.ty == PATH_LADDER {
        let to = if made_of(l).down.is_some_and(|d| d.with_gear) { first_gear(d) } else { None }.or(l.part);
        let low = path_segment_ends(p)?.map(|e| e[0][2].min(e[1][2]));
        return Ok(low.is_some_and(|z| (z - ground - path_up_ft()).abs() < ON_GROUND_FT) && num_setting(p, "assoc_part") == to.map(|id| f64::from(id.0)));
    }
    let low = list_mesh(p).map(|m| m.shape.pos.view().iter().map(|q| q[2]).fold(f64::INFINITY, f64::min));
    Ok(low.is_some_and(|z| (z - ground + BELOW_GROUND_FT).abs() < ON_GROUND_FT))
}

/// Whether `why` is the ramp builder's own words, which name parts by number and places in feet: for who builds a ramp by hand.
fn by_builder(why: &str) -> bool {
    why.contains("can't lay ")
}

/// What is said of an entrance whose way down can't be laid.
pub(super) fn no_way_down(l: &RoomLink, why: &str) -> String {
    if by_builder(why) {
        let by = made_of(l).down.map_or("way down", |d| d.by.name());
        return format!("The entrance has no way down: the {by} {} fit between the door and the ground. Change the landing gear or the height of the door, or build the entrance again with another way down.", if by == "stairs" { "don't" } else { "doesn't" });
    }
    format!("The entrance has no way down: {why}")
}

/// Why a way down laid again doesn't stand on the ground.
fn why_not(s: &State, key: &Text) -> Result<String, SohError> {
    let w = Work::reading(s)?;
    if w.link(key)?.gap.is_some() {
        return Ok("its door no longer meets the room and the hull.".to_owned());
    }
    Ok(match way_down(&w, key)? {
        Err(why) => why,
        Ok(_) => "a part of it was changed by hand. Let Drydock keep this again hands it back.".to_owned(),
    })
}

/// A step the user made, with the ramps, stairs and ladders of the entrances laid again when the landed ship stands on another ground after it:
/// gear added, changed or gone, or a hull moved that is the lowest part. The document asks it once a step (model/document.rs), so an undo takes both
/// back; a preview, which runs at each step of a drag, doesn't, as a ramp takes long to lay. A way down that can't be laid on the new ground stays
/// as it was, and the answer says so.
///
/// It costs nothing on a ship without such an entrance. The lowest point is read from the box kept with each hull's and gear's mesh, so only a
/// part this step changed is looked through.
pub fn follow_ground(before: &State, mut done: Done) -> Result<Done, SohError> {
    let Some(e) = done.state.companion().rooms.clone() else { return Ok(done) };
    let ways: Vec<(&Text, &Arc<RoomLink>)> = e.links.iter().filter(|(_, l)| l.kind == RoomLinkKind::Entrance && !l.planned && l.gap.is_none() && made_of(l).down.is_some_and(|d| d.by != DownBy::None)).collect();
    if ways.is_empty() || done.state.design().parts.same(&before.design().parts) {
        return Ok(done);
    }
    let (was, now) = (landed_ground(before.design())?, landed_ground(done.state.design())?);
    if was == now && first_gear(before.design()) == first_gear(done.state.design()) {
        return Ok(done);
    }
    let Some(ground) = now else { return Ok(done) };
    let mut notes = vec![];
    for (key, l) in ways {
        // One the user deleted stays away.
        if foot_of(l).is_some_and(|p| p.part.is_none()) || stands_on(done.state.design(), l, ground)? {
            continue;
        }
        let named = format!("The {} of the entrance to {}", made_of(l).down.map_or("way down", |d| d.by.name()), l.ends.first().and_then(|x| if let LinkEnd::Room { room, .. } = x { e.rooms.get(room) } else { None }).map_or_else(|| key.to_string(), |r| r.name.to_string()));
        let have = if made_of(l).down.is_some_and(|d| d.by == DownBy::Stairs) { ["were", "are"] } else { ["was", "is"] };
        let laid = run(&Edit::internal(Arc::new(LayAgain { link: key.clone() })), &done.state, &mut Cx::default());
        let why = match laid {
            Ok(x) => {
                let on = match x.state.companion().rooms.as_ref().and_then(|e| e.links.get(key)) {
                    Some(l) => stands_on(x.state.design(), l, ground)?,
                    None => false,
                };
                if on {
                    done.told = merge_changes(&done.told, &x.told);
                    done.state = x.state;
                    done.removed_here.extend(x.removed_here);
                    done.motions.extend(x.motions);
                    notes.push(format!("{named} {} laid again, as the ship stands higher or lower on the ground now.", have[0]));
                    continue;
                }
                why_not(&x.state, key)?
            }
            Err(e) => e.message,
        };
        let why = if by_builder(&why) { "there is no longer room between the door and the ground" } else { why.trim_end_matches(" Nothing was changed.").trim_end_matches('.') };
        // One that never was has nothing in the wrong place, and the edit that built the entrance said why.
        if foot_of(l).is_some() {
            notes.push(format!("{named} {} where the ground was before this change, and can't be laid on the new ground: {why}. Change the landing gear or the height of the door, or build the entrance again with another way down.", have[1]));
        }
    }
    done.told.notes.extend(notes);
    done.told.companion = changed_keys(before.companion(), done.state.companion());
    Ok(done)
}

/// How far an entrance is over the ground when landed, and where something is in the way. None on a ship with no gear.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct EntranceDrop {
    pub ground_ft: Option<f64>,
    pub blocked: Option<Vec3>,
}

/// `at`: a place on the entrance's sill, +z into the ship.
pub fn entrance_drop(d: &Arc<Design>, at: &Mat4) -> Result<EntranceDrop, SohError> {
    let Some(ground) = landed_ground(d)? else { return Ok(EntranceDrop { ground_ft: None, blocked: None }) };
    let sill = col(at, 3);
    let from = add_scaled(&sill, &col(at, 2), -HULL_DOOR_OUTSIDE_FT);
    let to = [from[0], from[1], ground + 0.1];
    let blocked = if from[2] > to[2] { path_blocker(d, &from, &to, landed_state())?.map(|b| b.at) } else { None };
    Ok(EntranceDrop { ground_ft: Some(sill[2] - ground), blocked })
}
