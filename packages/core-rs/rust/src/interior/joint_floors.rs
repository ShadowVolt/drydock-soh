// SPDX-License-Identifier: MIT
//! Doors, openings and windows in the walls of a room whose floor gets another height.
//!
//! - **A door or an opening keeps its height over its floor,** up and down: between two rooms over the higher one of the two, and over a platform it opens onto. It goes for both rooms, as long as all of
//!   it is on both walls there. A room of a model or of a hull's inside has no floor in its record: there the game is asked for it (`floor_by_game`).
//! - **A window stays where it is** as long as the floor leaves it, for it is seen from outside. It goes up onto a floor that comes over its foot, and down again to its own place.
//! - **One that can't go along stays,** and comes apart where no wall is under all of it any more. How far the floor went without it is kept, so that it goes as far as it can when the floor comes back.
//! - **Up and down again is the same ship.** What floors did to a joint is kept beside its record's fields (`Lifted`) until they are back, with the place it had.
//!
//! A hallway's whole end isn't asked here: its opening gives way by itself (open_ends.rs). Nor is a door that came with the ship, which isn't judged by the wall. Nor is a part of a floor that a pull raises, which hands/along.rs `joints` does before, with slopes for the
//! hallways and lower openings; what that leaves in the way of the floor comes here. The doors of linked copies go by the copies' own floors (`beside_copies`), not by the first one's.

use super::arrange::room_sides;
use super::body_room::STANDS;
use super::contents::is_joint;
use super::floors::SAME_FLOOR_FT;
use super::follow::attached_go_along;
use super::links::{rooms_cut_by, step_note, walked_parts};
use super::make::{remake, Remake};
use super::open_ends::{is_open, walls_round};
use super::openings::{box2, wall_under, Opening};
use super::platforms::{platform_of, platforms_in};
use super::theirs::is_theirs;
use super::walker::MIDDLE_OVER_FEET_FT;
use super::work::Work;
use crate::build::doorway::SIDE_REACH_FT;
use crate::build::path_frames::col;
use crate::companion::drop::link_part_ids;
use crate::companion::room_look::with_key;
use crate::companion::rooms::link_frame;
use crate::companion::{LinkEnd, RoomLink, RoomLinkKind, RoomRecord, RoomsEntry, Text};
use crate::format::errors::SohError;
use crate::format::parts::{Part, PartId};
use crate::geometry::movement::height_above_floor;
use crate::geometry::rasterise::Tri;
use crate::geometry::state::flight_state;
use crate::geometry::voids::is_inside_void;
use crate::js::json::Map;
use crate::model::mat4::{apply_point, invert_affine, multiply, translation, Mat4};
use crate::vec3::{add_scaled, cross, distance, dot, length, scale, sub, Vec3};
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// A floor may be this far over the foot of an opening and be the one it is on: so it was drawn, or half a step is left there.
const SUNK_FT: f64 = 0.5;
/// cos 30°: a floor that leans less is asked before one that leans more, which may be a wall.
const LEVEL: f64 = 0.866;
/// What would go less far than this stays, bytes and all.
const STILL_FT: f64 = 1e-6;

// ------------------------------------------------------------------ what floors did to a joint

/// The key of a link's fields with what floors did to it since it was put where it was, there until they are back. A version that doesn't know it writes it back.
const KEY: &str = "withFloor";

#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Lifted {
    /// How far they took it up, in feet; down is less than 0.
    pub up: f64,
    /// How much farther the floor went than it could.
    pub left: f64,
    /// Where its ends were, each in the frame it is kept in, so that it is there again to the last bit. Empty once it was moved in another way.
    from: Vec<Vec3>,
}

pub(super) fn lifted(l: &RoomLink) -> Lifted {
    let Some(Value::Obj(m)) = l.extra.as_ref().and_then(|x| x.get(KEY)) else { return Lifted::default() };
    let number = |v: Option<&Value>| if let Some(Value::Num(x)) = v { Some(*x).filter(|x| x.is_finite()) } else { None };
    let from: Option<Vec<f64>> = if let Some(Value::List(l)) = m.get("from") { l.iter().map(|x| number(Some(x))).collect() } else { None };
    let from = from.filter(|x| x.len() == 3 * l.ends.len()).map_or_else(Vec::new, |x| x.as_chunks::<3>().0.to_vec());
    Lifted { up: number(m.get("up")).unwrap_or(0.0), left: number(m.get("left")).unwrap_or(0.0), from }
}

/// The link with this kept; nothing where no floor did anything to it.
fn with(l: RoomLink, x: &Lifted) -> RoomLink {
    let mut m = Map::new();
    for (k, v) in [("up", x.up), ("left", x.left)] {
        if v != 0.0 {
            m.insert(k.to_owned(), Value::Num(v));
        }
    }
    let any = !m.is_empty();
    if !x.from.is_empty() {
        m.insert("from".to_owned(), Value::List(x.from.iter().flatten().map(|x| Value::Num(*x)).collect()));
    }
    RoomLink { extra: with_key(l.extra.clone(), KEY, any.then_some(Value::Obj(m))), ..l }
}

/// A joint that somebody moved by hand, so far up: a window has its own place there now, and one that was left behind isn't any more. Moved aside alone it goes on as it was.
pub(super) fn moved_by_hand(l: RoomLink, rise: f64) -> RoomLink {
    let x = lifted(&l);
    let level = rise.abs() < STILL_FT;
    let up = if level || l.kind != RoomLinkKind::Window { x.up } else { 0.0 };
    with(l, &Lifted { up, left: if level { x.left } else { 0.0 }, from: vec![] })
}

/// A joint made like another beside other floors that were raised as much.
pub(super) fn as_lifted(l: RoomLink, like: &RoomLink) -> RoomLink {
    with(l, &Lifted { up: lifted(like).up, ..Lifted::default() })
}

/// The same after a scale by `s`.
pub(super) fn scaled(l: RoomLink, s: f64) -> RoomLink {
    let x = lifted(&l);
    with(l, &Lifted { up: x.up * s, left: x.left * s, from: vec![] })
}

/// Which way floors take a joint up: its first room's.
fn up_of(e: &RoomsEntry, l: &RoomLink) -> Vec3 {
    let first = l.ends.iter().find_map(|x| if let LinkEnd::Room { room, .. } = x { e.rooms.get(room) } else { None });
    first.map_or([0.0, 0.0, 1.0], |r| col(&r.frame, 2))
}

/// How far up a joint goes that is put at another place in the ship.
pub(super) fn rise_of(e: &Arc<RoomsEntry>, l: &Arc<RoomLink>, to: &Mat4) -> f64 {
    link_frame(e, l).map_or(0.0, |was| dot(&sub(&col(to, 3), &col(&was, 3)), &up_of(e, l)))
}

/// Where a joint would be, in the ship, if floors had taken it so far up and no farther; None for one without a first room.
pub(super) fn place_lifted(e: &Arc<RoomsEntry>, l: &Arc<RoomLink>, up: f64) -> Option<Mat4> {
    Some(multiply(&translation(&scale(&up_of(e, l), up - lifted(l).up)), &link_frame(e, l)?))
}

/// To the billionth of a foot, so that what is typed comes out as typed.
fn tidy(ft: f64) -> f64 {
    (ft * 1e9).round() / 1e9 + 0.0
}

// ------------------------------------------------------------------ the floors before it

/// A room at one end of an opening, as it was and as it gets, with its floors: `goes` when they aren't the same. No floors where its record has none.
struct Side {
    key: Text,
    now: Arc<RoomRecord>,
    goes: bool,
    floors: Option<[Vec<Tri>; 2]>,
}

/// The floors of a room and of the platforms in it: what people can stand on. None for a room of a model or of a hull's inside, whose record has no sides.
fn floors_of(e: &RoomsEntry, key: &Text, r: &RoomRecord, up: &Vec3) -> Result<Option<Vec<Tri>>, SohError> {
    let mut all = room_sides(r)?;
    if all.is_empty() {
        return Ok(None);
    }
    for k in platforms_in(e, key) {
        if let Some(r) = e.rooms.get(&k) {
            all.extend(room_sides(r)?);
        }
    }
    let stands = |t: &Tri| {
        let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
        let l = length(&n);
        l > 1e-9 && dot(up, &n) > STANDS * l
    };
    Ok(Some(all.into_iter().flat_map(|s| s.tris).filter(stands).collect()))
}

/// How high floors are over a place that lean no more than so far, each; below it is less than 0.
fn heights(floors: &[Tri], p: &Vec3, up: &Vec3, least: f64) -> Vec<f64> {
    let one = |t: &Tri| {
        let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
        let l = length(&n);
        let n = scale(&n, 1.0 / l);
        let lean = dot(up, &n);
        if lean < least {
            return None;
        }
        let far = dot(&sub(&t[0], p), &n) / lean;
        let at = add_scaled(p, up, far);
        (0..3).all(|k| dot(&n, &cross(&sub(&t[(k + 1) % 3], &t[k]), &sub(&at, &t[k]))) >= -1e-9 * (1.0 + l)).then_some(far)
    };
    floors.iter().filter_map(one).collect()
}

/// The places before an opening at the height of its foot, on the room's side of it (`into`): near one side of it, at its middle and near the other, each from the opening on into the room.
fn places_before(o: &Opening, into: &Vec3, up: &Vec3) -> [Vec<Vec3>; 3] {
    let line = o.straight();
    let [lo, hi] = box2(&line);
    let rise = |p: &Vec3| dot(p, up);
    let corners: Vec<Vec3> = line.iter().map(|p| apply_point(&o.at, &[p[0], p[1], 0.0])).collect();
    let foot = corners.iter().map(rise).fold(f64::INFINITY, f64::min);
    let mid = apply_point(&o.at, &[(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, 0.0]);
    let mid = add_scaled(&mid, up, foot - rise(&mid));
    let across = cross(up, into);
    let half = corners.iter().map(|p| dot(&sub(p, &mid), &across).abs()).fold(0.0, f64::max);
    [-0.95, 0.0, 0.95].map(|k| {
        // The wall is somewhere before the opening's own plane, or right in it.
        let steps = (0..).map(|i| 0.1 + 0.3 * f64::from(i)).take_while(|x| *x < SIDE_REACH_FT);
        steps.map(|x| add_scaled(&add_scaled(&mid, &across, half * k), into, x)).collect()
    })
}

/// How high the floor before an opening is over the foot of it, before and after: the highest there is from one side of the opening to the other, on the room's side of it (`into`). Before, it is the one
/// that the opening stands on or over, or the first one over it where there is none; after, the one nearest that, at the same places. None where there is none.
fn floor_before(s: &Side, o: &Opening, into: &Vec3, up: &Vec3) -> Option<[f64; 2]> {
    let [first, then] = s.floors.as_ref()?;
    let rows = places_before(o, into, up);
    for (sunk, least) in [(SUNK_FT, LEVEL), (SUNK_FT, STANDS), (f64::INFINITY, LEVEL), (f64::INFINITY, STANDS)] {
        let mut best: Option<[f64; 2]> = None;
        for places in &rows {
            let on = |p: &Vec3| {
                let all = heights(first, p, up, least).into_iter();
                if sunk.is_finite() { all.filter(|h| *h < sunk).max_by(f64::total_cmp) } else { all.min_by(f64::total_cmp) }
            };
            let Some((i, had)) = places.iter().enumerate().find_map(|(i, p)| Some((i, on(p)?))) else { continue };
            let near = |least: f64| places[i..].iter().find_map(|p| heights(then, p, up, least).into_iter().min_by(|a, b| (a - had).abs().total_cmp(&(b - had).abs())));
            let Some(has) = (if s.goes { near(least).or_else(|| near(STANDS)) } else { Some(had) }) else { continue };
            best = Some(best.map_or([had, has], |b| [b[0].max(had), b[1].max(has)]));
        }
        if best.is_some() {
            return best;
        }
    }
    None
}

/// How high over the foot of an opening the floor of a room counts that has none in its record: what people stand on there by the game's rule, the highest from one side of the opening to the other. It is
/// asked where the joint stood before floors moved it, `own` over this foot: that room stays as it is, so the answer does too, however far the joint has gone. Never over that place, where the joint stood
/// well, and that place itself where nobody walks.
pub(super) fn floor_by_game(w: &Work, room: &Text, o: &Opening, own: f64, into: &Vec3, up: &Vec3) -> Result<f64, SohError> {
    let (d, e) = (w.design(), w.rooms());
    let rooms = std::iter::once(room.clone()).chain(platforms_in(&e, room));
    let walked: Vec<Arc<Part>> = rooms.filter_map(|k| Some(walked_parts(d, e.rooms.get(&k)?))).flatten().collect();
    let mut floor: Option<f64> = None;
    for places in places_before(o, into, up) {
        for p in places {
            let p = add_scaled(&p, up, own + MIDDLE_OVER_FEET_FT);
            if walked.iter().try_fold(false, |is, v| Ok::<_, SohError>(is || is_inside_void(d, v, &p, flight_state())?))? {
                let h = own + MIDDLE_OVER_FEET_FT - height_above_floor(d, &p, flight_state(), Some(up))?;
                floor = Some(floor.map_or(h, |f| f.max(h)));
                break;
            }
        }
    }
    // A space fitted to a model has its floor a little off the model's.
    Ok(floor.filter(|h| *h < own - SAME_FLOOR_FT).unwrap_or(own))
}

// ------------------------------------------------------------------ how far it goes

/// A joint that goes with a floor, or is left behind by one.
pub(super) struct Went {
    pub key: Text,
    /// Its move in the ship.
    pub by: Vec3,
    /// How far up that is.
    pub rise: f64,
    left: f64,
}

impl Went {
    /// The joint after it, `was` before: at the very place it had where the floors are back.
    pub fn done(&self, was: &RoomLink, now: RoomLink) -> RoomLink {
        carried(was, now, self.rise, self.left)
    }
}

/// A joint that a floor took `rise` up, from `was` to `now`, and went `left` farther itself.
pub(super) fn carried(was: &RoomLink, mut now: RoomLink, rise: f64, left: f64) -> RoomLink {
    let had = lifted(was);
    let spot = |x: &LinkEnd| match x {
        LinkEnd::Outside { at } | LinkEnd::Room { at, .. } => col(at, 3),
    };
    let from = if had == Lifted::default() { was.ends.iter().map(spot).collect() } else { had.from };
    let x = Lifted { up: tidy(had.up + rise), left: tidy(left), from };
    if x.up == 0.0 && x.left == 0.0 {
        for (end, p) in now.ends.iter_mut().zip(&x.from).filter(|(end, p)| distance(&spot(end), p) < STILL_FT) {
            let (LinkEnd::Outside { at } | LinkEnd::Room { at, .. }) = end;
            (0..3).for_each(|k| at[4 * k + 3] = p[k]);
        }
    }
    with(now, &x)
}

/// How far up an opening goes, or down, and how much farther its floor went. `at`: its place in the ship.
fn goes_by(w: &Work, key: &Text, l: &RoomLink, at: &Mat4, sides: &[Side], up: &Vec3) -> Result<[f64; 2], SohError> {
    let (had, window) = (lifted(l), l.kind == RoomLinkKind::Window);
    let there = |by: f64| Opening { at: multiply(&translation(&scale(up, by)), at), outline: l.outline.clone() };
    let fits = |by: f64| -> Result<bool, SohError> {
        for (i, s) in sides.iter().enumerate() {
            let here = there(by).moved(&invert_affine(&s.now.frame)?);
            if wall_under(w, &s.now, &if i == 0 { here } else { here.turned() })?.is_err() {
                return Ok(false);
            }
        }
        Ok(true)
    };
    // By the floors where it would be if it had gone along all the way.
    let behind = if window { 0.0 } else { had.left };
    let into = |i: usize| scale(&col(at, 2), if i == 0 { 1.0 } else { -1.0 });
    let floors = sides.iter().enumerate().filter_map(|(i, s)| floor_before(s, &there(behind), &into(i), up));
    let Some([mut was, mut now]) = floors.reduce(|a, b| [a[0].max(b[0]), a[1].max(b[1])]) else { return Ok([0.0, had.left]) };
    for (i, s) in sides.iter().enumerate().filter(|(_, s)| s.floors.is_none()) {
        let h = floor_by_game(w, &s.key, &there(behind), -had.up - behind, &into(i), up)?;
        (was, now) = (was.max(h), now.max(h));
    }
    // What it takes to be on the higher floor.
    let onto = tidy(behind + now);
    if w.by_hand.contains(key) {
        return Ok([if onto > STILL_FT && !fits(0.0)? && fits(onto)? { onto } else { 0.0 }, had.left]);
    }
    let goes = tidy(if window { f64::max(onto, -had.up) } else { behind + now - was });
    if goes.abs() < STILL_FT {
        return Ok([0.0; 2]);
    }
    if fits(goes)? {
        return Ok([goes, 0.0]);
    }
    if window {
        return Ok([0.0; 2]);
    }
    // One that was higher than the floor may yet have room enough on it, and one that was sunk in it.
    let nearer = if goes > 0.0 { onto > STILL_FT && onto < goes && !fits(0.0)? } else { onto < -STILL_FT && onto > goes };
    let by = if nearer && fits(onto)? { onto } else { 0.0 };
    Ok([by, goes - by])
}

/// Which joints of some rooms go with the floors: `now` is what these rooms get, and `was` all of them before, with the joints. `which`: the joints that are asked.
pub(super) fn joints_for_floors(w: &Work, was: &RoomsEntry, now: &[(Text, Arc<RoomRecord>)], which: &dyn Fn(&RoomLink) -> bool) -> Result<Vec<Went>, SohError> {
    let e = w.rooms();
    let next = |k: &Text| now.iter().find(|x| x.0 == *k).map(|x| x.1.clone());
    let mut went: Vec<Went> = vec![];
    for (key, l) in e.links.iter().filter(|(_, l)| is_joint(l) && !l.planned && !is_open(l) && !is_theirs(l) && which(l)) {
        // One that is apart for another reason than a floor stays as it is.
        let had = lifted(l);
        if was.links.get(key).unwrap_or(l).gap.is_some() && had.up == 0.0 && had.left == 0.0 {
            continue;
        }
        let Some(at) = link_frame(&e, l) else { continue };
        let mut rooms: Vec<(Text, Arc<RoomRecord>, Arc<RoomRecord>, bool)> = vec![];
        for (i, x) in l.ends.iter().enumerate() {
            let LinkEnd::Room { room, .. } = x else { continue };
            let k = walls_round(w, l, i)?.unwrap_or_else(|| room.clone());
            let Some(is) = next(&k).or_else(|| e.rooms.get(&k).cloned()) else { continue };
            let before = was.rooms.get(&k).filter(|_| next(&k).is_some() && platform_of(&is).is_none()).cloned();
            rooms.push((k, before.clone().unwrap_or_else(|| is.clone()), is, before.is_some()));
        }
        // The first end is the one its +z is toward.
        let Some(up) = rooms.iter().find(|s| s.3).map(|s| col(&s.2.frame, 2)) else { continue };
        let first = matches!(l.ends.first(), Some(LinkEnd::Room { .. }));
        if !first || dot(&up, &col(&at, 2)).abs() > 0.1 {
            continue;
        }
        let mut sides: Vec<Side> = vec![];
        for (k, before, now, goes) in rooms {
            let first = floors_of(if goes { was } else { &*e }, &k, &before, &up)?;
            let then = if goes { floors_of(&e, &k, &now, &up)? } else { Some(vec![]) };
            sides.push(Side { key: k, now, goes, floors: first.zip(then).map(|(a, b)| [a, b]) });
        }
        let [rise, left] = goes_by(w, key, l, &at, &sides, &up)?;
        if rise != 0.0 || tidy(left) != had.left {
            went.push(Went { key: key.clone(), by: scale(&up, rise), rise, left });
        }
    }
    Ok(went)
}

/// The ends of a joint that is moved by itself, its rooms staying where they are.
pub(super) fn ends_by(e: &RoomsEntry, l: &RoomLink, by: &Vec3) -> Vec<LinkEnd> {
    let gone = |at: &Mat4, by: &Vec3| {
        let mut at = *at;
        (0..3).for_each(|k| at[4 * k + 3] += by[k]);
        at
    };
    let one = |x: &LinkEnd| match x {
        LinkEnd::Outside { at } => LinkEnd::Outside { at: gone(at, by) },
        LinkEnd::Room { room, at, on } => {
            let Some(r) = e.rooms.get(room) else { return x.clone() };
            LinkEnd::Room { room: room.clone(), at: gone(at, &std::array::from_fn(|k| dot(&col(&r.frame, k), by))), on: on.clone() }
        }
    };
    l.ends.iter().map(one).collect()
}

/// Has them go, before the walls are made. The joints that went.
pub(super) fn joints_with_floors(w: &mut Work, was: &RoomsEntry, now: &[(Text, Arc<RoomRecord>)], which: &dyn Fn(&RoomLink) -> bool) -> Result<Vec<Text>, SohError> {
    let (e, start) = (w.rooms(), w.state());
    let went = joints_for_floors(w, was, now, which)?;
    let mut moved: HashSet<PartId> = HashSet::new();
    for x in &went {
        let l = w.link(&x.key)?;
        if x.rise != 0.0 {
            let ids: Vec<PartId> = link_part_ids(&l).filter(|id| w.design().parts.held(*id).is_some()).collect();
            w.move_parts(&ids, &translation(&x.by))?;
            moved.extend(ids);
        }
        w.set_link(&x.key, x.done(&l, RoomLink { ends: ends_by(&e, &l, &x.by), ..(*l).clone() }));
    }
    if !moved.is_empty() {
        attached_go_along(w, &start, &mut moved)?;
    }
    Ok(went.into_iter().filter(|x| x.rise != 0.0).map(|x| x.key).collect())
}

/// The same for linked copies that were given the first one's shape: `rooms` of them, `was` before that. A joint within a copy is where the first one's is.
pub(super) fn beside_copies(w: &mut Work, was: &RoomsEntry, rooms: &[Text], within: &dyn Fn(&RoomLink) -> bool) -> Result<(), SohError> {
    let now = rooms.iter().map(|k| Ok((k.clone(), w.room(k)?))).collect::<Result<Vec<_>, SohError>>()?;
    let links = joints_with_floors(w, was, &now, &|l| !within(l))?;
    if links.is_empty() {
        return Ok(());
    }
    let mut what = Remake::default();
    made_with(w, &links, &mut what)?;
    remake(w, &what)
}

/// Has joints that went, and the rooms on both their sides however far apart, made again with the rest: the holes in the walls are elsewhere.
pub(super) fn made_with(w: &Work, went: &[Text], what: &mut Remake) -> Result<(), SohError> {
    for k in went {
        if !what.links.contains(k) {
            what.links.push(k.clone());
        }
        for r in rooms_cut_by(w, &*w.link(k)?) {
            if !what.rooms.contains(&r) {
                what.quiet.push(r.clone());
                what.rooms.push(r);
            }
        }
    }
    Ok(())
}

/// Says of joints that went with a floor where the two floors are more than a step apart now, once all is made.
pub(super) fn say_steps(w: &mut Work, went: &[Text]) -> Result<(), SohError> {
    for key in went {
        let note = step_note(w, key)?;
        w.notes(note);
    }
    Ok(())
}
