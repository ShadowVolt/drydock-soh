// SPDX-License-Identifier: MIT
//! Corridors made and bent. A corridor is a room whose seen space is a run (runs.rs), with a link at each
//! end that has a door or an opening. An end that nobody put a door in opens into what it meets as it is (open_ends.rs).

use super::contents::is_joint;
use super::extent::refuse;
use super::follow::{end_of, follow, nearest_share, side_doors, EndMoved, FollowPlan, Shift, Stretch};
use super::given::{Outline, RoomRef};
use super::joint_floors::{ends_by, joints_for_floors, made_with, say_steps, Went};
use super::links::{add_joint, check_outline, gap_words, room_name, up_at, JointKind, LinkSpec, Side};
use super::make::{make_room, remake, walked_too, NewShapeOpts, RoomOpts, RoomShape, SpaceShape};
use super::moves::{listed, outside_note};
use super::open_ends::{drawn_back, meets, open_joint};
use super::openings::{box2, straight_corners, upright, Opening};
use super::passage::place_of;
use super::route::{find_route, Ask, Door, Field};
use super::runs::{check_run, end_section, leg_place, next_leg_id, run_between, run_faults, run_length, run_place, run_stations, RunEnd};
use super::work::Work;
use crate::build::path_frames::{col, frame_of};
use crate::companion::drop::link_part_ids;
use crate::companion::{Companion, GapReason, GravityArea, GravityDown, InteriorLight, Leg, LinkEnd, LinkOn, RoomRecord, RoomSurfaces, Run, Space, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::js::jsmath::{atan, hypot2, sin};
use crate::model::args::FromValue;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{identity, invert_affine, multiply, translation, Mat4};
use crate::planned::Makers;
use crate::vec3::{add, add_scaled, angle_about, cross, distance, dot, scale, Vec3};
use crate::wire::Value;
use std::collections::HashSet;
use std::f64::consts::PI;
use std::sync::Arc;

/// A new corridor's section: 2 m wide, 3 m high.
pub const CORRIDOR_WIDTH_FT: f64 = 2.0 * FEET_PER_METER;
pub const CORRIDOR_HEIGHT_FT: f64 = 3.0 * FEET_PER_METER;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("addCorridor", |a, _| Ok(Arc::new(AddCorridor { spec: a.typed(0, "addCorridor: spec")? })));
    makers.own("editCorridor", |a, _| Ok(Arc::new(EditCorridor { room: a.typed(0, "editCorridor: room")?, run: a.typed(1, "editCorridor: run")?, opts: a.typed_or_default(2, "editCorridor: opts")? })));
    makers.own("findAnotherWay", |a, _| Ok(Arc::new(FindAnotherWay { link: a.typed(0, "findAnotherWay: link")? })));
}

bag! {
    /// A corridor drawn leg by leg, its run in `frame` (the ship's when left out).
    pub struct DrawnCorridor {
        needs { run: Run = "run" }
        may { frame: Mat4 = "frame", name: Text = "name", surfaces: RoomSurfaces = "surfaces", own_pictures: bool = "ownPictures", flat_color: bool = "flatColor", light: InteriorLight = "light",
            /// Its ends stay closed where they meet a room.
            walled: bool = "walled",
        }
    }
}

bag! {
    /// A corridor between two rooms: the two doors' places in the ship, +z toward each room, and what they are cut as.
    pub struct JoiningCorridor {
        needs { join: Vec<Mat4> = "join", rooms: Vec<RoomRef> = "rooms" }
        may { outline: Outline = "outline", width: f64 = "width", height: f64 = "height", name: Text = "name", surfaces: RoomSurfaces = "surfaces", own_pictures: bool = "ownPictures", flat_color: bool = "flatColor", light: InteriorLight = "light", walled: bool = "walled" }
    }
}

// One is made for each edit, so its size costs nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Clone)]
pub enum CorridorSpec {
    Drawn(DrawnCorridor),
    Joining(JoiningCorridor),
}

/// Told apart by `join`, which takes exactly two doors and two rooms.
impl FromValue for CorridorSpec {
    fn from_value(v: &Value, place: &str) -> Result<CorridorSpec, SohError> {
        let m = crate::api::plain::object(v, place)?;
        if m.get("join").is_none() {
            return DrawnCorridor::from_value(v, place).map(CorridorSpec::Drawn);
        }
        let j = JoiningCorridor::from_value(v, place)?;
        match (j.join.len(), j.rooms.len()) {
            (2, 2) => Ok(CorridorSpec::Joining(j)),
            _ => Err(SohError::new(format!("{place} joins two rooms: give two places in join and two rooms. Nothing was changed."))),
        }
    }
}

/// Adds a corridor, open for its whole width and height at each end that meets a room.
#[derive(Clone)]
pub struct AddCorridor {
    pub spec: CorridorSpec,
}

/// Gives a corridor another path: a leg bent, sloped or rolled. Its side doors keep their places along their legs.
#[derive(Clone)]
pub struct EditCorridor {
    pub room: RoomRef,
    pub run: Run,
    pub opts: NewShapeOpts,
}

/// Lays a blocked corridor again round what is in the way, only when asked.
#[derive(Clone)]
pub struct FindAnotherWay {
    /// The link that is a gap.
    pub link: Text,
}

// ------------------------------------------------------------------ making one

/// Two ends of a drawn corridor nearer each other than this are one place.
const SAME_PLACE_FT: f64 = 0.1;

impl Op for AddCorridor {
    fn label(&self) -> String {
        "Add hallway".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        match &self.spec {
            CorridorSpec::Drawn(s) => drop(draw(&mut w, s)?),
            CorridorSpec::Joining(s) => join(&mut w, s)?,
        }
        Ok(w.finish(before))
    }
}

/// The corridor as a room, without its doors.
pub(super) fn add_room(w: &mut Work, run: Run, frame: Mat4, name: Option<&Text>, surfaces: Option<RoomSurfaces>, [own_pictures, flat_color]: [Option<bool>; 2], light: Option<InteriorLight>) -> Result<Text, SohError> {
    // The room's frame stands on its floor, where the run starts: it is found again by that place. A run round an axis keeps the
    // frame it is drawn in.
    let (run, frame) = if run.down.is_some() { (run, frame) } else { (moved(&run, &run.start.map(|x| -x)), multiply(&frame, &translation(&run.start))) };
    run_place(&run, 0.0)?;
    // A floor that rolls over, climbs a wall or faces a rim has a down that turns with it.
    let turns = run.legs.iter().any(|l| l.roll.is_some_and(|x| x != 0.0)) || is_steep(&run)?;
    let down = run.down.clone().or(turns.then_some(GravityDown::Floor));
    let gravity = down.map(|down| vec![GravityArea { on: true, down, weightless: false, pieces: None, turn_deg: None }]);
    let shape = RoomShape::Space(SpaceShape { seen: Space::Run(run), walked: None, frame: Some(frame) });
    let opts = RoomOpts { name: Some(name.cloned().unwrap_or_else(|| "Hallway".into())), surfaces, own_pictures, flat_color, light, gravity, corridor: Some(true), ..RoomOpts::default() };
    make_room(w, &shape, &opts)
}

fn moved(run: &Run, by: &Vec3) -> Run {
    let mut out = run.clone();
    out.start = add(&out.start, by);
    out.legs.iter_mut().for_each(|l| l.to = add(&l.to, by));
    out
}

/// A corridor as drawn, with each end open into the room whose wall it meets.
pub(super) fn draw(w: &mut Work, s: &DrawnCorridor) -> Result<Text, SohError> {
    let frame = s.frame.unwrap_or_else(identity);
    let mut run = s.run.clone();
    let mut met = vec![];
    if !run.closed {
        run_place(&run, 0.0)?;
        for end in [RunEnd::Start, RunEnd::End] {
            if let Some((now, room)) = met_by(w, None, &run, &frame, end)? {
                run = now;
                met.push((end, room));
            }
        }
    }
    let key = add_room(w, run, frame, s.name.as_ref(), s.surfaces, [s.own_pictures, s.flat_color], s.light)?;
    let r = w.room(&key)?;
    let mut sills: Vec<(Text, Vec3)> = vec![];
    if let Space::Run(run) = &r.seen {
        for (end, room) in met.into_iter().filter(|_| s.walled != Some(true)) {
            let at = multiply(&r.frame, &door_at(run, end)?);
            // One that leads back to the same room has an opening at each end too, unless both ends are at one place.
            let sill = col(&at, 3);
            if !sills.iter().any(|(r, p)| *r == room && distance(p, &sill) < SAME_PLACE_FT) {
                open_joint(w, &room, &key, end, &at)?;
            }
            sills.push((room, sill));
        }
    }
    run_notes(w, &key)?;
    Ok(key)
}

/// A door in one end of a run: on the middle of its floor, +z out of the corridor and +y up.
pub(super) fn door_at(run: &Run, end: RunEnd) -> Result<Mat4, SohError> {
    let f = end_place(run, end)?;
    let (x, y) = (col(&f, 0), col(&f, 2));
    let z = if end == RunEnd::Start { scale(&x, -1.0) } else { x };
    Ok(frame_of(&col(&f, 3), &cross(&y, &z), &y, &z))
}

/// The whole section at an end of a run, in the plane of its door frame (`door_at`): what an open end is as wide and high as.
pub(super) fn end_outline(run: &Run, end: RunEnd) -> Result<Outline, SohError> {
    // The section stands square to the way there, turned with its roll, and the frame with it; a leg that leans ends in its door's plane, as wide as the run.
    let wide = run_place(run, if end == RunEnd::Start { 0.0 } else { run_length(run) })?.width;
    let Some(mut ring) = end_section(run, end)? else { return Ok(Outline(upright(wide, run.height))) };
    // The door's frame at the start looks back along the way, so its right is the left of who comes in.
    let across = wide / run.width * if end == RunEnd::Start { -1.0 } else { 1.0 };
    ring.iter_mut().for_each(|p| p[0] = p[0] * across + 0.0);
    if end == RunEnd::Start {
        ring.reverse();
    }
    Ok(Outline(straight_corners(&ring)))
}

pub(super) fn end_place(run: &Run, end: RunEnd) -> Result<Mat4, SohError> {
    Ok(run_place(run, if end == RunEnd::Start { 0.0 } else { run_length(run) })?.frame)
}

/// Joins an end of a hallway to the room whose wall it has come to, as `draw` does its own: the joint's key, or None where it meets none or is joined there already.
pub(super) fn join_end(w: &mut Work, key: &Text, end: RunEnd) -> Result<Option<Text>, SohError> {
    let r = w.room(key)?;
    let Space::Run(run) = &r.seen else { return refuse(format!("{} is not a hallway", r.name)) };
    if run.closed {
        return Ok(None);
    }
    for l in w.rooms().links.values().filter(|l| is_joint(l) && l.gap.is_none()) {
        for x in &l.ends {
            if let LinkEnd::Room { room, at, on } = x {
                if room == key && end_of(run, at, on.as_ref())? == Some(end) {
                    return Ok(None);
                }
            }
        }
    }
    let Some((now, room)) = met_by(w, Some(key), run, &r.frame, end)? else { return Ok(None) };
    if now != *run {
        give_run(w, key, &now, &NewShapeOpts::default())?;
    }
    let r = w.room(key)?;
    let Space::Run(run) = &r.seen else { return Ok(None) };
    let at = multiply(&r.frame, &door_at(run, end)?);
    open_joint(w, &room, key, end, &at).map(Some)
}

/// The room an end of a hallway meets, and the hallway with that end drawn back until all of it is before the wall. On a curved leg the end turns as it goes back, so it is
/// asked again.
fn met_by(w: &Work, but: Option<&Text>, run: &Run, frame: &Mat4, end: RunEnd) -> Result<Option<(Run, Text)>, SohError> {
    let mut run = run.clone();
    let mut room = None;
    for _ in 0..5 {
        let Some(m) = meets(w, but, &run, frame, end, room.as_ref())? else { break };
        room = Some(m.room);
        if m.back < 0.01 {
            break;
        }
        let next = drawn_back(&run, end, m.back);
        if next == run {
            break;
        }
        run = next;
    }
    Ok(room.map(|r| (run, r)))
}

fn join(w: &mut Work, s: &JoiningCorridor) -> Result<(), SohError> {
    let (width, height) = (s.width.unwrap_or(CORRIDOR_WIDTH_FT), s.height.unwrap_or(CORRIDOR_HEIGHT_FT));
    if ![width, height].iter().all(|x| x.is_finite() && *x > 0.0) {
        return refuse("a hallway's width and height must be numbers over 0");
    }
    let outline = s.outline.clone().unwrap_or_else(|| Outline(upright(width, height)));
    check_outline(&outline)?;
    let keys = [w.key(&s.rooms[0])?, w.key(&s.rooms[1])?];
    let names = [room_name(w, &keys[0]), room_name(w, &keys[1])];
    // Each door as people meet it, on the middle of its sill.
    let mut doors = vec![];
    for (key, at) in keys.iter().zip(&s.join) {
        let up = up_at(w.design(), &*w.room(key)?, &col(at, 3))?;
        let place = place_of(&Opening { at: *at, outline: outline.0.clone() }, &up)?;
        if place.level {
            return refuse(format!("a hallway can't leave {} through its floor or ceiling; join them with a ladder, stairs or a lift", room_name(w, key)));
        }
        let [lo, hi] = box2(&place.outline);
        doors.push(multiply(&place.frame, &translation(&[(lo[0] + hi[0]) / 2.0, lo[1], 0.0])));
    }
    // The corridor's frame: on the first door's sill, its x the way out, its z the up there.
    let (y, z) = (col(&doors[0], 1), scale(&col(&doors[0], 2), -1.0));
    let frame = frame_of(&col(&doors[0], 3), &z, &cross(&y, &z), &y);
    let to_run = invert_affine(&frame)?;
    let out = |m: &Mat4| multiply(&multiply(&to_run, m), &HALF_TURN);
    let (from, to) = (out(&doors[0]), out(&doors[1]));

    let plain = run_between(&from, &to, width, height);
    let mut run = plain.clone().ok();
    // Straight there runs through something, or there is no straight way: one round it, if there is one.
    let ends = [&from, &to].map(|m| end_door(m, height));
    let blocked = match &run {
        Some(run) => {
            let field = field_round(w.design(), w.companion(), None, &frame, run)?;
            let (rooms, hull) = field.crossed(run, &ends)?;
            hull || !rooms.is_empty()
        }
        None => true,
    };
    if blocked && ends.iter().all(|e| e.out[2].abs() < 0.05) {
        let field = Field::of(w.design(), w.companion(), None, &frame, ends[0].at[2].min(ends[1].at[2]), ends[0].at[2].max(ends[1].at[2]) + height)?;
        let roll = angle_about(&scale(&ends[1].out, -1.0), &[0.0, 0.0, 1.0], &col(&to, 1));
        if let Some(way) = find_route(field, &Ask { from: ends[0], to: ends[1], width, height, roll, radius: None }).filter(sound) {
            run = Some(way);
        }
    }
    let run = match (run, plain) {
        (Some(run), _) => run,
        (None, Err(GapReason::TooShort)) => {
            let needs = super::shape::long(width / 2.0 + super::runs::LEAST_LEG_FT);
            return refuse(format!("no hallway fits between those doors of {} and {}: they stand too near each other for one that is {} wide. It needs {needs} of straight way out of each door", names[0], names[1], super::shape::long(width)));
        }
        (None, Err(why)) => return refuse(format!("no hallway fits between those doors of {} and {}: {}", names[0], names[1], gap_words(why))),
        (None, Ok(run)) => run,
    };
    let key = add_room(w, run, frame, s.name.as_ref(), s.surfaces, [s.own_pictures, s.flat_color], s.light)?;
    for ((room, at), end) in keys.iter().zip(&s.join).zip([RunEnd::Start, RunEnd::End]).filter(|_| s.walled != Some(true)) {
        if s.outline.is_some() {
            let to = Side::Room(RoomRef::Key(key.clone()));
            add_joint(w, &LinkSpec { kind: JointKind::Opening, from: RoomRef::Key(room.clone()), to, at: *at, outline: outline.clone(), door: None, crew: None, outer: None, hold: None })?;
        } else {
            open_joint(w, room, &key, end, at)?;
        }
    }
    run_notes(w, &key)
}

/// Whether a way found can be made: at doors that nearly face the same place its corners may fold over.
fn sound(run: &Run) -> bool {
    run_faults(run).is_ok_and(|f| f.is_empty())
}

/// Half a turn about the upright: a door seen from its other side.
const HALF_TURN: Mat4 = [-1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// A door by the frame on its sill, +z out of it and +y up: the corridor's path runs under the section's middle, which a rolled door's
/// sill doesn't.
fn end_door(m: &Mat4, height: f64) -> Door {
    let at = add_scaled(&col(m, 3), &col(m, 1), height / 2.0);
    Door { at: [at[0], at[1], at[2] - height / 2.0], out: col(m, 2) }
}

/// What stands in the heights a run goes through.
fn field_round(d: &Arc<Design>, c: &Companion, but: Option<&Text>, frame: &Mat4, run: &Run) -> Result<Field, SohError> {
    let z = |f: fn(f64, f64) -> f64| run.legs.iter().fold(run.start[2], |a, l| f(a, l.to[2]));
    Field::of(d, c, but, frame, z(f64::min), z(f64::max) + run.height)
}

/// What the answer says of a new path. Drafts for the owner's text pass.
pub(super) fn run_notes(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let r = w.room(key)?;
    let Space::Run(run) = &r.seen else { return Ok(()) };
    // What it had before and still has: a new fault is refused.
    if let Some(f) = run_faults(run)?.first() {
        w.note(format!("{} still can't be walked right. {}.", r.name, f.words));
    }
    // One that climbs steeply or stands round an axis has no plan to look at.
    if run.down.is_some() || is_steep(run)? {
        return Ok(());
    }
    let mut ends = vec![];
    if !run.closed {
        for end in [RunEnd::Start, RunEnd::End] {
            let door = end_door(&door_at(run, end)?, run.height);
            ends.push(Door { out: scale(&door.out, -1.0), ..door });
        }
    }
    let field = field_round(w.design(), w.companion(), Some(key), &r.frame, run)?;
    let (mut rooms, hull) = field.crossed(run, &ends)?;
    // A room it stands in, or that stands in it, is no fault.
    let e = w.rooms();
    let nested = |n: &String| e.rooms.iter().any(|(k, o)| o.name.to_string() == *n && (o.inside.contains(key) || r.inside.contains(k)));
    rooms.retain(|n| !nested(n));
    if !rooms.is_empty() {
        w.note(format!("{} runs through {}. Bend it round, or people are in both where they meet.", r.name, listed(&rooms)));
    }
    if hull {
        w.note(format!("{} runs through the hull.", r.name));
    }
    Ok(())
}

/// Whether some of a run is no floor to walk upright on in its own frame.
pub(super) fn is_steep(run: &Run) -> Result<bool, SohError> {
    Ok(run_stations(run)?.iter().any(|p| p.frame[8].abs() > 0.8))
}

/// Where on a corridor a joint in its side is: the leg and the share of it nearest the place, both kept as the corridor stretches. None at
/// an end of it, and for a room that isn't one.
pub(super) fn on_run(r: &RoomRecord, at: &Mat4) -> Result<Option<LinkOn>, SohError> {
    let Space::Run(run) = &r.seen else { return Ok(None) };
    if end_of(run, at, None)?.is_some() {
        return Ok(None);
    }
    nearest_leg(run, &col(at, 3)).map(Some)
}

fn nearest_leg(run: &Run, p: &Vec3) -> Result<LinkOn, SohError> {
    let mut best = (f64::INFINITY, LinkOn::default());
    for l in &run.legs {
        let t = nearest_share(run, &l.id, p)?;
        let far = distance(&col(&leg_place(run, &l.id, t)?.frame, 3), p);
        if far < best.0 - 1e-9 {
            best = (far, LinkOn { leg: Some(l.id.clone()), t: Some(t), ..LinkOn::default() });
        }
    }
    Ok(best.1)
}

// ------------------------------------------------------------------ changing one

impl Op for EditCorridor {
    fn label(&self) -> String {
        "Change hallway".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let key = w.key(&self.room)?;
        let r = w.room(&key)?;
        match &r.seen {
            Space::Run(run) if *run == self.run => return Ok(Made::unchanged(before)),
            Space::Run(_) => {}
            _ => return refuse(format!("{} isn't drawn as a hallway's path, so it has no legs to change. Give the room another shape instead", r.name)),
        }
        give_run(&mut w, &key, &self.run, &self.opts)?;
        run_notes(&mut w, &key)?;
        Ok(w.finish(before))
    }
}

/// Gives a corridor another path. The joints at its ends go with the ends, and are gaps where no wall is under them anymore; those in its
/// sides stay where they are while their leg still passes there, else keep their place along it.
pub(super) fn give_run(w: &mut Work, key: &Text, run: &Run, opts: &NewShapeOpts) -> Result<(), SohError> {
    let start = w.state();
    let (e, r) = (w.rooms(), w.room(key)?);
    let Space::Run(was) = &r.seen else { return refuse(format!("{} is not a hallway", r.name)) };
    check_run(run, Some(was))?;
    let mut plan = FollowPlan { stretches: vec![Stretch { room: key.clone(), run: run.clone() }], ..FollowPlan::default() };
    for (link, l) in e.links.iter().filter(|(_, l)| is_joint(l)) {
        for (i, x) in l.ends.iter().enumerate() {
            let LinkEnd::Room { room, at, on } = x else { continue };
            if room != key {
                continue;
            }
            let now = match end_of(was, at, on.as_ref())? {
                Some(end) if !run.closed => {
                    let by = multiply(&end_place(run, end)?, &invert_affine(&end_place(was, end)?)?);
                    if by.iter().zip(&identity()).all(|(a, b)| (a - b).abs() < 1e-9) {
                        continue;
                    }
                    if i == 0 {
                        let ship = multiply(&multiply(&r.frame, &by), &invert_affine(&r.frame)?);
                        plan.carried.extend(link_part_ids(l).map(|id| (id, ship)));
                    }
                    LinkEnd::Room { room: room.clone(), at: multiply(&by, at), on: on.clone() }
                }
                Some(_) => continue,
                // Its leg is gone: it is in the side of the one that passes nearest now.
                None if on.as_ref().and_then(|o| o.leg.as_ref()).is_some_and(|leg| !run.legs.iter().any(|x| x.id == *leg)) => LinkEnd::Room { room: room.clone(), at: *at, on: Some(nearest_leg(run, &col(at, 3))?) },
                None => continue,
            };
            plan.ends.push(EndMoved { link: link.clone(), end: i, now });
            if l.gap.is_some() {
                plan.closes.push(link.clone());
            }
        }
    }
    side_doors(&e, &Shift::default(), key, run, &mut plan)?;
    // One in its side or its end goes with its floor.
    let next = Arc::new(RoomRecord { seen: Space::Run(run.clone()), ..(*r).clone() });
    let went = joints_for_floors(w, &e, &[(key.clone(), next)], &|_| true)?;
    // One that can't go along stays where it is, whatever the path would do with it, but for one that the path takes aside: that one has another floor.
    let taken = |x: &EndMoved| -> Option<[f64; 2]> {
        let (LinkEnd::Room { at: a, .. }, LinkEnd::Room { at: b, .. }) = (e.links.get(&x.link)?.ends.get(x.end)?, &x.now) else { return None };
        Some([hypot2(b[3] - a[3], b[7] - a[7]), (b[11] - a[11]).abs()])
    };
    let by_path = |plan: &FollowPlan, x: &Went, k: usize| plan.ends.iter().any(|m| m.link == x.key && taken(m).is_some_and(|by| by[k] > 1e-6));
    let kept: Vec<Went> = went.into_iter().filter(|x| x.rise != 0.0 || !by_path(&plan, x, 0)).collect();
    for x in &kept {
        if x.rise == 0.0 && !by_path(&plan, x, 1) {
            continue;
        }
        let link = &x.key;
        let Some(l) = e.links.get(link) else { continue };
        let ids: Vec<PartId> = link_part_ids(l).collect();
        plan.carried.retain(|x| !ids.contains(&x.0));
        if x.rise != 0.0 {
            plan.carried.extend(ids.into_iter().map(|id| (id, translation(&x.by))));
        }
        let ends = ends_by(&e, l, &x.by);
        for (end, mut now) in ends.into_iter().enumerate() {
            // The share of its leg it is at is of the new path.
            let there = plan.ends.iter().position(|x| x.link == *link && x.end == end).map(|k| plan.ends.remove(k).now);
            if let (LinkEnd::Room { on, .. }, Some(LinkEnd::Room { on: of_new, .. })) = (&mut now, there) {
                *on = of_new;
            }
            plan.ends.push(EndMoved { link: link.clone(), end, now });
        }
    }
    // Whether they still meet is told by the walls, not by who moved.
    plan.closes.extend(std::mem::take(&mut plan.gaps).into_iter().map(|g| g.link));
    let mut what = follow(w, &start, &Shift::default(), &HashSet::new(), &plan)?;
    for x in &kept {
        if let Some(was) = e.links.get(&x.key) {
            w.set_link(&x.key, x.done(was, (*w.link(&x.key)?).clone()));
        }
    }
    walked_too(w, key, opts)?;
    let on_floors: Vec<Text> = kept.into_iter().filter(|x| x.rise != 0.0).map(|x| x.key).collect();
    made_with(w, &on_floors, &mut what)?;
    remake(w, &what)?;
    say_steps(w, &on_floors)?;
    outside_note(w, &start, key)
}

impl Op for FindAnotherWay {
    fn label(&self) -> String {
        "Reroute hallway".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let l = w.link(&self.link)?;
        if l.gap.is_none() {
            w.note("It is joined already.");
            return Ok(w.finish(before));
        }
        let names: Vec<String> = l.ends.iter().filter_map(|x| if let LinkEnd::Room { room, .. } = x { Some(room_name(&w, room)) } else { None }).collect();
        let Some((key, run)) = way_of(w.design(), w.companion(), &self.link)? else {
            return refuse(format!("there is no way for a hallway between {} that keeps clear of the other rooms and the hull, or neither of them is a hallway that ends there", names.join(" and ")));
        };
        give_run(&mut w, &key, &run, &NewShapeOpts::default())?;
        run_notes(&mut w, &key)?;
        let l = w.link(&self.link)?;
        if let Some(g) = &l.gap {
            w.note(format!("The hallway was laid again, but the two sides still aren't joined: {}.", super::follow::gap_says(&w.rooms(), &l, g.why)));
        }
        Ok(w.finish(before))
    }
}

/// A way for a corridor that is a gap, on the floor of its two ends: a grid of lines through door axes and room corners grown by half
/// the width, searched by A* on length and one corridor's width a bend (route.rs). None when there is none.
pub fn find_way(d: &Arc<Design>, c: &Arc<Companion>, link: &Text) -> Result<Option<Run>, SohError> {
    Ok(way_of(d, c, link)?.map(|x| x.1))
}

/// The same with the corridor it is for. Its other end stays where it is. A corridor that climbs, closes on itself or has a down of its own
/// has no way to be found in plan.
fn way_of(d: &Arc<Design>, c: &Arc<Companion>, link: &Text) -> Result<Option<(Text, Run)>, SohError> {
    let Some(e) = c.rooms.as_ref() else { return Ok(None) };
    let Some(l) = e.links.get(link) else { return refuse(format!("there is no link {link} in this ship")) };
    let [a, b] = &l.ends[..] else { return Ok(None) };
    if !is_joint(l) {
        return Ok(None);
    }
    for (x, y, second) in [(b, a, true), (a, b, false)] {
        let (LinkEnd::Room { room, at, on }, LinkEnd::Room { room: far, at: far_at, .. }) = (x, y) else { continue };
        let (Some(r), Some(o)) = (e.rooms.get(room), e.rooms.get(far)) else { continue };
        let Space::Run(was) = &r.seen else { continue };
        if !r.corridor || was.down.is_some() || is_steep(was)? {
            continue;
        }
        let Some(end) = end_of(was, at, on.as_ref())? else { continue };
        // Both ends of a joint hold one place, +z into the first room. Where this one was given facing the other way, so it stays.
        let ending = end_place(was, end)?;
        let out = if end == RunEnd::End { col(&ending, 0) } else { scale(&col(&ending, 0), -1.0) };
        let there = multiply(&multiply(&invert_affine(&r.frame)?, &o.frame), far_at);
        let wanted = if (dot(&out, &col(at, 2)) > 0.0) == second { there } else { multiply(&there, &HALF_TURN) };
        let now = multiply(&multiply(&wanted, &invert_affine(at)?), &ending);
        // The path ends under the section's middle.
        let foot = |m: &Mat4| {
            let p = add_scaled(&col(m, 3), &col(m, 2), was.height / 2.0);
            [p[0], p[1], p[2] - was.height / 2.0]
        };
        let way = col(&now, 0);
        if way[2].abs() > 1e-3 {
            continue;
        }
        let whole: f64 = was.legs.iter().filter_map(|l| l.roll).sum();
        let (stays, roll) = if end == RunEnd::End {
            let turn = angle_about(&way, &[0.0, 0.0, 1.0], &col(&now, 2)) - whole;
            (RunEnd::Start, whole + turn - (turn / (2.0 * PI)).round() * 2.0 * PI)
        } else if col(&now, 2)[2] > 1.0 - 1e-6 {
            (RunEnd::End, whole)
        } else {
            continue;
        };
        let fixed = end_place(was, stays)?;
        let into = |m: &Mat4, at: RunEnd| if at == RunEnd::Start { col(m, 0) } else { scale(&col(m, 0), -1.0) };
        let level = |v: Vec3| {
            let l = hypot2(v[0], v[1]);
            [v[0] / l, v[1] / l, 0.0]
        };
        let (from, to) = (Door { at: if stays == RunEnd::Start { was.start } else { foot(&fixed) }, out: level(into(&fixed, stays)) }, Door { at: foot(&now), out: level(into(&now, end)) });
        let field = Field::of(d, c, Some(room), &r.frame, from.at[2].min(to.at[2]), from.at[2].max(to.at[2]) + was.height)?;
        let Some(run) = find_route(field, &Ask { from, to, width: was.width, height: was.height, roll, radius: bend_radius(was) }).filter(sound) else { continue };
        let mut run = if end == RunEnd::End { run } else { turned_round(&run) };
        // The legs keep their names as far as they go, so walls and doors know theirs.
        let mut ids: Vec<Leg> = was.legs.clone();
        for i in 0..run.legs.len() {
            if i >= ids.len() {
                let id = next_leg_id(&ids);
                ids.push(Leg { id, ..run.legs[i].clone() });
            }
            run.legs[i].id = ids[i].id.clone();
        }
        return Ok(Some((room.clone(), run)));
    }
    Ok(None)
}

/// The tightest curve of a run in plan, when it has any: another way of it is curved too.
fn bend_radius(run: &Run) -> Option<f64> {
    let mut a = run.start;
    let mut out: Option<f64> = None;
    for l in &run.legs {
        if let Some(b) = l.bulge.filter(|b| *b != 0.0) {
            let r = hypot2(l.to[0] - a[0], l.to[1] - a[1]) / (2.0 * sin(2.0 * atan(b.abs())));
            out = Some(out.map_or(r, |x| x.min(r)));
        }
        a = l.to;
    }
    out
}

/// The same path from its other end.
pub(super) fn turned_round(run: &Run) -> Run {
    let mut points: Vec<Vec3> = std::iter::once(run.start).chain(run.legs.iter().map(|l| l.to)).collect();
    points.reverse();
    let legs = run.legs.iter().rev().zip(&points[1..]).map(|(l, to)| Leg { to: *to, bulge: l.bulge.map(|b| -b), facing: l.facing.map(|d| [-d[0], -d[1]]), ..l.clone() }).collect();
    Run { start: points[0], legs, shape: run.shape.as_ref().map(|s| Arc::new(s.backward())), ..run.clone() }
}
