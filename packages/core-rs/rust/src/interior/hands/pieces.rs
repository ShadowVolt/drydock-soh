// SPDX-License-Identifier: MIT
//! Pulls on rooms of pieces, on openings and on whole rooms: bay, hallway out of a wall, ledge, raised floor, wall, slope, landing, height, stairs, tiers, balcony, the rim of an opening, and the
//! room itself by its floor. Pieces are parted and joined in their own plan, in the room's frame, and sides.rs carries the names of the sides, so paint, joints and what
//! stands there stay where they were.
//!
//! A hallway's path has no pieces, so what is pulled out of its side is a room of its own that opens into it.
//!
//! What is pulled into a room and can't be a piece of it is a platform (`platform`), its back on the wall at the height it was taken at, whatever form that wall has.

use super::grab::{floor_under, in_room, room_in, whole_wall, Room, HULL, SILL_FT, STRETCH_FT};
use super::means::{apart, Do, Plan, Pull};
use super::section::{bowed, model_box, model_of, plainer, Walls};
use super::skin::{find_piece, met_from_inside, met_from_outside, piece_strip, shared, skin, slopes_from, Skin, Strip, UP};
use super::{named_in, As, Held, Named, PullTo, RimSide, Which};
use crate::build::path_frames::{col, frame_of};
use crate::companion::{Ceiling, Companion, Corner, Leg, LinkEnd, Piece, RoomLinkKind, RoomRecord, RoomSurfaces, Run, Slope, Space, Text};
use crate::format::errors::SohError;
use crate::interior::contents::side_ends;
use crate::interior::corridors::DrawnCorridor;
use crate::interior::extent::{grown, holds, is_filled, refuse, room_bounds, rough_outline, turned};
use crate::interior::given::{Outline, RoomRef};
use crate::interior::links::LinkPatch;
use crate::interior::make::{check_their_walk, look_now};
use crate::interior::moves::{extended, halve, inner_point, parted, turned_over, with_sides, PieceMoved, SideMoved};
use crate::interior::openings::{size_of, upright};
use crate::interior::platforms::{check_stood_on, nearest_to_wall, platform_of, platforms_in, walked_at};
use crate::interior::work::Work;
use crate::interior::shape::{ceiling_at, floor_at, long, next_piece_id, outline_fault, outline_holds, pieces_of};
use crate::js::jsmath::hypot2;
use crate::model::edit::State;
use crate::model::mat4::{apply_point, apply_vector, invert_affine, multiply, translation, Mat4};
use crate::vec3::{add_scaled, cross, dot, scale, sub, Vec2, Vec3};
use std::sync::Arc;

/// Less than this is no pull, and nothing is made that thin.
pub(super) const LEAST_FT: f64 = 0.5;
/// A hallway is no higher than this, however high the wall it comes out of; for a human, as the next.
pub(super) const HALLWAY_HIGH_FT: f64 = 10.0;
/// A wall taken lower than this is pulled in to a raised floor, and higher up to a ledge that people walk under.
pub(super) const LEDGE_CLEAR_FT: f64 = 7.0;
pub(super) fn ledge_clear(c: &Companion) -> f64 {
    LEDGE_CLEAR_FT * crate::interior::players::largest(c)
}
/// Its thickness.
pub(super) const SLAB_FT: f64 = 1.0;
/// A ledge takes the height of one beside it from this near.
const SAME_LEDGE_FT: f64 = 1.5;
/// And a raised floor from this near.
const SAME_RAISED_FT: f64 = 0.5;
/// An end pulled to within this of another room's wall goes on to it.
pub(super) const REACH_FT: f64 = 2.0;
/// Where people float, a hallway out of a wall begins on a floor no farther than this from where the wall was taken. Where they walk, on any that is less than a head under it.
const ON_FLOOR_FT: f64 = 1.5;
/// A platform's back follows the wall to within this. The rest of the way its slab goes on by itself (platforms.rs).
const BACK_FT: f64 = 0.1;
/// A model is shaped where it was made.
const IN_MODEL: &str = "Move or shape the part in Model";
/// Two walls no farther apart than this are the two sides of one.
const SHARED_FT: f64 = 1.0;
/// Steps between tiers, and between stairs that take a slope's place.
const TIER_FT: f64 = 1.5;
/// A room that hangs in a wall leaves it when it is pulled so far off.
const LEAVES_WALL_FT: f64 = 3.0;
const STAIRS_WIDE_FT: f64 = 4.0;
/// How far stairs run for a foot of climb, and the least that people walk well.
const STAIRS_RUN: f64 = 1.6;

fn two(v: &Vec3) -> Vec2 {
    [v[0], v[1]]
}

pub(super) fn plan(x: &Pull) -> Result<Plan, SohError> {
    let mut p = planned(x)?;
    if let Ok(does) = &p.does {
        if let Err(why) = keeps_its_frame(x, does) {
            p.does = Err(why);
        }
    }
    Ok(p)
}

/// A room bent up or down lies in another frame, which a space beside the one that is bent can't be told in, and its down goes round the bend.
fn keeps_its_frame(x: &Pull, does: &Do) -> Result<(), SohError> {
    match does {
        Do::Many(all) => all.iter().try_for_each(|d| keeps_its_frame(x, d)),
        Do::Legs { bent, .. } => keeps_its_frame(x, bent),
        Do::Space { room: None, frame: Some(m), .. } if m[..] != x.room.r.frame[..] => {
            if x.grab.space.is_some() {
                return refuse("bent up or down, the floor and the down go together, so what you see and where people can be bend as one. Select the whole room to bend it");
            }
            if matches!(x.room.r.walked, crate::companion::Walked::Space(_)) {
                return refuse("where people can be is a space of its own in this room, which wouldn't bend along. Bend the room first, and shape that space after it");
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Whether a pull can be made into this.
pub(super) fn can(x: &Pull, what: As) -> bool {
    // What needs the user's yes is one of them all the same, and says so when it is chosen.
    planned(&Pull { to: PullTo { what: Some(what), walked_too: Some(true), ..x.to.clone() }, ..x.clone() }).is_ok_and(|p| p.does.is_ok())
}

fn planned(x: &Pull) -> Result<Plan, SohError> {
    if platform_of(&x.room.r).is_some() {
        if let Some(p) = of_platform(x)? {
            return Ok(p);
        }
    }
    match x.grab.held {
        Held::Wall | Held::Stretch => wall(x),
        Held::Floor => floor(x),
        Held::Ceiling => Ok(height(x, None)),
        Held::Edge | Held::Break => edge(x),
        Held::Rim => rim(x),
        Held::Sill => sill(x),
        Held::End | Held::Post | Held::Middle => super::ways::plan(x),
    }
}

/// The pieces of the space that is held.
fn drawn<'a>(x: &'a Pull) -> Result<&'a [Piece], SohError> {
    match x.room.space() {
        Some(Space::Pieces(p)) => Ok(p),
        Some(Space::Run(_)) => refuse("a hallway has no floors of its own to shape: pull its end, its middle or its walls"),
        _ => refuse(IN_MODEL),
    }
}

fn no_such(x: &Pull) -> SohError {
    SohError::new(format!("the room has no {} by that name any more. Point at it again. Nothing was changed.", x.grab.held.name()))
}

// ------------------------------------------------------------------ out of a wall, and into it

fn wall(x: &Pull) -> Result<Plan, SohError> {
    if x.grab.of == *HULL || matches!(x.room.space(), Some(Space::Body(_))) {
        return undrawn(x);
    }
    let s = x.room.strip(&x.grab.of, x.grab.whole)?.ok_or_else(|| no_such(x))?;
    let half = s.half();
    let [from, to] = x.grab.stretch.map(|v| v.clamp(-half, half));
    let mid = s.on((from + to) / 2.0);
    let (far, wide) = (dot(&x.by, &mid.out), to - from);
    if let (Some(Space::Pieces(l)), None | Some(As::Raised)) = (x.room.space(), x.to.what) {
        // The front of a raised floor is its edge.
        if let Some((q, n)) = find_piece(l, &x.grab.of).and_then(|(p, i)| front_of(l, p, i)) {
            return Ok(Plan::new(As::Raised, far.abs(), side_ends(q, n).ok_or_else(|| no_such(x)).and_then(|(.., out)| deeper(x, l, q, n, x.by[0] * out[0] + x.by[1] * out[1]))));
        }
    }
    // How high over its foot the wall was taken.
    let taken = dot(&sub(&taken_at(x)?, &mid.foot), &mid.up);
    let low = taken < ledge_clear(x.c) - 1e-6;
    let what = match x.to.what {
        Some(what) => what,
        None if x.grab.whole => As::Wall,
        None if far >= 0.0 => if far > wide { As::Hallway } else { As::Bay },
        None if apart(x.d, &x.room, &x.grab)? => As::Platform,
        None => if low { As::Raised } else { As::Ledge },
    };
    match what {
        As::Wall => Ok(Plan::new(As::Wall, far.abs(), push_wall(x, far))),
        As::Ledge => Ok(Plan { others: if low { vec![As::Raised, As::Platform] } else { vec![As::Platform] }, ..Plan::new(As::Ledge, far.abs(), ledge(x, &s, [from, to], -far)) }),
        As::Raised => {
            let high = dot(&sub(&mid.head, &mid.foot), &mid.up);
            let ledge = (high >= 2.0 * LEAST_FT + SLAB_FT).then_some(As::Ledge);
            Ok(Plan { others: ledge.into_iter().chain([As::Platform]).collect(), ..Plan::new(As::Raised, far.abs(), raise_floor(x, &s, [from, to], -far)) })
        }
        As::Platform => {
            let others = [As::Raised, As::Ledge].into_iter().filter(|w| (low || *w == As::Ledge) && can(x, *w)).collect();
            let level = |t: f64| { let on = s.on(t); add_scaled(&on.foot, &mid.up, taken + dot(&sub(&mid.foot, &on.foot), &mid.up)) };
            let host = x.room.key.clone().unwrap_or_else(|| "".into());
            let back = Back { host, r: x.room.r.clone(), places: [from, (from + to) / 2.0, to].map(level), out: mid.out, up: mid.up };
            Ok(Plan { others, ..Plan::new(As::Platform, far.abs(), platform(x, &back, -far, None)) })
        }
        As::Bay | As::Hallway | As::Room => {
            let others = |but: As| [As::Bay, As::Hallway, As::Room].into_iter().filter(|w| *w != but).collect::<Vec<_>>();
            if far < LEAST_FT {
                return Ok(Plan { others: others(what), ..Plan::new(what, far.max(0.0), too_short(far)) });
            }
            let (high, low) = (begins(x, &s, [from, to])?, mouth(&s, [from, to]));
            let met = beyond(x, &s, [from, to], &high, far)?;
            // Pulled through to another room, it is the way there.
            let what = if x.to.what.is_none() && met.is_some() { As::Hallway } else { what };
            let others = others(what);
            if wide < LEAST_FT {
                return Ok(Plan { others, ..Plan::new(what, far, refuse("there is no free wall to pull out there")) });
            }
            if what == As::Hallway {
                return Ok(Plan { others, ..way_out(x, &s, [from, to], &high, met, far) });
            }
            // The two go down to the floor, wherever the wall was taken.
            let met = if high.0 == low.0 { met } else { beyond(x, &s, [from, to], &low, far)? };
            if let Some((k, d)) = met {
                let name = x.c.rooms.as_ref().and_then(|e| room_in(e, &k)).map_or(String::new(), |r| r.name.to_string());
                return Ok(Plan { others, ..Plan::new(what, far, refuse(format!("it would reach into {name}, which is {} away. Make it shorter, or make it a hallway that opens into that room", long(d)))) });
            }
            let does = match (what, x.room.space()) {
                (As::Bay, Some(Space::Pieces(p))) => bay(x, p, &s, [from, to], far),
                _ => beside(x, &s, [from, to], far),
            };
            Ok(Plan { others, ..Plan::new(what, far, does) })
        }
        _ => Ok(Plan::new(what, far.abs(), refuse("a wall can't be made into that"))),
    }
}

fn too_short(far: f64) -> Result<Do, SohError> {
    refuse(format!("that is only {} deep. Pull it out farther", long(far.max(0.0))))
}

/// A hallway out of a stretch of wall, as far as it was pulled or to the room it meets.
fn way_out(x: &Pull, s: &Strip, at: Vec2, from: &Mouth, met: Option<(Text, f64)>, far: f64) -> Plan {
    let (does, feet) = match &met {
        Some((k, d)) if *d < crate::interior::runs::LEAST_LEG_FT => (open_through(x, s, at, from, k, *d), *d),
        Some((_, d)) => (hallway(x, s, at, from, *d), *d),
        None => (hallway(x, s, at, from, far), far),
    };
    Plan { joins: met.map(|n| n.0), ..Plan::new(As::Hallway, feet, does) }
}

/// A wall that nobody drew: of a model, of a hull part, of a room shaped by its points. A hallway goes out of it, and a platform into the room.
fn undrawn(x: &Pull) -> Result<Plan, SohError> {
    let far = dot(&x.by, &in_room(&x.room.r, &x.grab.out)?);
    let what = x.to.what.unwrap_or(if far < 0.0 { As::Platform } else { As::Hallway });
    let shaped = matches!(x.room.space(), Some(Space::Body(_)));
    let others = if shaped { vec![As::Wall] } else { vec![] };
    let p = match what {
        As::Platform => Plan::new(what, far.abs(), held_about(x, true).and_then(|b| platform(x, &b, -far, None))),
        As::Hallway if far < LEAST_FT => Plan::new(what, far.max(0.0), too_short(far)),
        As::Hallway => {
            let (s, from) = begins_undrawn(x, held_about(x, false)?)?;
            let at = [-s.half(), s.half()];
            if at[1] - at[0] < LEAST_FT {
                Plan::new(what, far, refuse("there is no free wall to pull out there"))
            } else {
                way_out(x, &s, at, &from, beyond(x, &s, at, &from, far)?, far)
            }
        }
        _ => Plan::new(what, far.abs(), refuse(IN_MODEL)),
    };
    Ok(Plan { others, ..p })
}

/// The first room that something as wide as this stretch meets on its way out, and how far off its wall is. The room's own bays and those that stand in it don't count.
fn beyond(x: &Pull, s: &Strip, [from, to]: Vec2, (foot, high): &Mouth, far: f64) -> Result<Option<(Text, f64)>, SohError> {
    let mid = s.on((from + to) / 2.0);
    let at = |t: f64| { let p = s.on(t).foot; add_scaled(&p, &mid.up, dot(&sub(foot, &p), &mid.up) + (high / 2.0).min(3.0)) };
    first_met(x, &[from + 0.1, (from + to) / 2.0, to - 0.1].map(at), &mid.out, far)
}

/// The first other room met from any of these places along a way, in the room's frame, within `far` or a little past it.
pub(super) fn first_met(x: &Pull, places: &[Vec3], way: &Vec3, far: f64) -> Result<Option<(Text, f64)>, SohError> {
    let Some(e) = &x.c.rooms else { return Ok(None) };
    let far = far + REACH_FT;
    let m = &x.room.r.frame;
    let ship: Vec<Vec3> = places.iter().map(|p| apply_point(m, p)).collect();
    let on = apply_vector(m, way);
    let Some(line) = crate::vec3::box_of(&ship.iter().flat_map(|p| [*p, add_scaled(p, &on, far)]).collect::<Vec<_>>()) else { return Ok(None) };
    let mut best: Option<(Text, f64)> = None;
    for (k, r) in e.rooms.iter().filter(|(k, r)| x.room.key.as_ref() != Some(*k) && !x.room.r.inside.contains(k) && !x.room.key.as_ref().is_some_and(|o| r.inside.contains(o))) {
        // Asked at each move of the pointer: not by every corner of a model.
        let b = model_of(&r.seen).map_or_else(|| room_bounds(Some(x.d), r), |ids| model_box(x.d, ids));
        if !b.is_some_and(|b| crate::interior::extent::meets(&grown(&b, 0.1), &line)) {
            continue;
        }
        let (to, there) = (invert_affine(&r.frame)?, Room { name: RoomRef::Key(k.clone()), key: Some(k.clone()), r: r.clone(), which: Which::Seen });
        let entered = entered(x, &there)?;
        for p in &ship {
            if let Some(t) = entered(&apply_point(&to, p), &apply_vector(&to, &on), far) {
                if best.as_ref().is_none_or(|b| t < b.1) {
                    best = Some((k.clone(), t.max(0.0)));
                }
            }
        }
    }
    Ok(best)
}

/// How far along a way from a place a room is entered, all in its frame.
fn entered(x: &Pull, room: &Room) -> Result<Box<dyn Fn(&Vec3, &Vec3, f64) -> Option<f64>>, SohError> {
    Ok(match &room.r.seen {
        Space::Pieces(_) | Space::Run(_) => {
            let walls = room.skin()?;
            Box::new(move |p: &Vec3, way: &Vec3, far: f64| met_from_outside(&walls, p, way, far))
        }
        // The hull's own inside lies within the hull, which everything in the ship does.
        Space::Hull { .. } if !is_filled(&room.r) => Box::new(|_: &Vec3, _: &Vec3, _: f64| None),
        _ => {
            let (walls, filled) = (Walls::of(x.d, x.c, &room.r, true)?, is_filled(&room.r));
            // Two hull parts may run into each other, and then the wall between them opens. In any other room it stands by itself.
            Box::new(move |p: &Vec3, way: &Vec3, far: f64| if walls.hold(p) { filled.then_some(0.0) } else { walls.free(p, way, far) })
        }
    })
}

/// Where a way out of a wall begins: the middle of its foot, and how high the wall is over that.
type Mouth = (Vec3, f64);

/// On the floor: no lower than that is anywhere along the stretch.
fn mouth(s: &Strip, [from, to]: Vec2) -> Mouth {
    let mid = s.on((from + to) / 2.0);
    let along: Vec<_> = (0..=8).map(|k| s.on(from + (to - from) * f64::from(k) / 8.0)).collect();
    let z = |p: &Vec3| dot(&sub(p, &mid.foot), &mid.up);
    let foot = along.iter().map(|o| z(&o.foot)).fold(0.0, f64::max);
    let head = along.iter().map(|o| z(&o.head)).fold(f64::INFINITY, f64::min);
    (add_scaled(&mid.foot, &mid.up, foot), head - foot)
}

/// Where a hallway out of a drawn wall begins: at the height the wall was taken, with a head's room over it. Lower down than a head it is the floor that is meant, where people walk.
fn begins(x: &Pull, s: &Strip, at: Vec2) -> Result<Mouth, SohError> {
    let ((foot, high), mid) = (mouth(s, at), s.on((at[0] + at[1]) / 2.0));
    if platform_of(&x.room.r).is_some() {
        return Ok((foot, high));
    }
    let (taken, clear) = (dot(&sub(&taken_at(x)?, &foot), &mid.up), ledge_clear(x.c));
    let inner = add_scaled(&add_scaled(&foot, &mid.up, taken), &mid.out, -1.0);
    let least = if x.room.floats(x.d, &inner)? { ON_FLOOR_FT } else { clear };
    let by = match on_platform(x, &inner, &mid.up)? {
        Some(by) => taken + by,
        // Just a head's height is the floor still: a wall of twice that, held by its middle, would else go by a hair of rounding.
        None if taken < least + 0.01 || high - clear < least + 0.01 => 0.0,
        None => taken.min(high - clear),
    };
    let by = plain(by.clamp(0.0, high));
    Ok((add_scaled(&foot, &mid.up, by), high - by))
}

/// The same for a wall that nobody drew, with the wall at that height.
fn begins_undrawn(x: &Pull, b: Back) -> Result<(Strip, Mouth), SohError> {
    let walls = Walls::of(x.d, x.c, &x.room.r, true)?;
    let (clear, down) = (ledge_clear(x.c), scale(&b.up, -1.0));
    let inner = |back: f64| add_scaled(&b.places[1], &b.out, -back);
    let most = clear + HALLWAY_HIGH_FT * crate::interior::players::largest(x.c);
    let over = walls.free(&inner(1.0), &b.up, most).unwrap_or(most);
    let under = [1.0, 2.0].map(|back| walls.free(&inner(back), &down, clear));
    let by = match (on_platform(x, &inner(1.0), &b.up)?, under) {
        (Some(by), _) => by,
        // As deep a foot farther in, it is a floor and not the wall leaning in.
        (None, [Some(p), Some(q)]) if p <= ON_FLOOR_FT && (p - q).abs() < 0.25 => -p,
        (None, [p, _]) => (over - clear).min(0.0).max(-p.unwrap_or(clear)),
    };
    let line = walls.between(&b.places.map(|p| add_scaled(&p, &b.up, by)), &b.up, &b.out, false);
    let s = Strip::over(line, &b.up, over - by);
    let from = mouth(&s, [-s.half(), s.half()]);
    Ok((s, from))
}

/// How far up from a place in the room the floor of a platform is that stands there, where that is near.
fn on_platform(x: &Pull, at: &Vec3, up: &Vec3) -> Result<Option<f64>, SohError> {
    let (Some(e), Some(key)) = (&x.c.rooms, &x.room.key) else { return Ok(None) };
    let mut best: Option<f64> = None;
    for r in platforms_in(e, key).iter().filter_map(|k| room_in(e, k)) {
        let m = multiply(&invert_affine(&r.frame)?, &x.room.r.frame);
        let p = apply_point(&m, at);
        let on = dot(&apply_vector(&m, up), &UP) > 0.99 && pieces_of(&r.seen).iter().any(|q| outline_holds(&q.outline, &two(&p)));
        if on && p[2].abs() <= ON_FLOOR_FT && best.is_none_or(|b| p[2].abs() < b.abs()) {
            best = Some(-p[2]);
        }
    }
    Ok(best)
}

/// How a room made from this one looks: as this one does.
fn like(x: &Pull, run: Run, frame: Mat4) -> DrawnCorridor {
    let r = &x.room.r;
    let plain = look_now(x.d, &r.extra, &r.parts).is_some_and(|l| l.plain);
    // One that was found shows nothing of Drydock's, and what is pulled out of it has walls all the same.
    let surfaces = x.room.key.as_ref().map(|_| r.surfaces).filter(|s| s.floor || s.walls || s.ceiling || !r.parts.iter().any(|p| p.users));
    // Of a model or a hull part one sees its own faces, which say nothing of a room that is drawn.
    let surfaces = if model_of(&r.seen).is_some() { Some(RoomSurfaces { floor: true, walls: true, ceiling: true }) } else { surfaces };
    DrawnCorridor { run, frame: Some(frame), name: Some("Hallway".into()), surfaces, own_pictures: None, flat_color: Some(plain), light: r.light.first().map(|l| l.light), walled: x.to.walled }
}

/// A straight way out of the room of a length, in the ship.
fn hallway(x: &Pull, s: &Strip, at: Vec2, (foot, high): &Mouth, far: f64) -> Result<Do, SohError> {
    let mid = s.on((at[0] + at[1]) / 2.0);
    let height = high.min(HALLWAY_HIGH_FT * crate::interior::players::largest(x.c));
    if height < LEAST_FT {
        return refuse("the wall is too low there for a hallway");
    }
    let leg = Leg { id: "l1".into(), to: [far, 0.0, 0.0], bulge: None, jog: false, facing: None, roll: None };
    let run = Run { start: [0.0; 3], legs: vec![leg], closed: false, width: at[1] - at[0], height, down: None, shape: None };
    let frame = multiply(&x.room.r.frame, &frame_of(foot, &mid.out, &cross(&mid.up, &mid.out), &mid.up));
    Ok(Do::Hall(Box::new(like(x, run, frame))))
}

/// The plane of an opening in a wall, its +z into the room it is in.
fn doorway(x: &Pull, foot: &Vec3, out: &Vec3, up: &Vec3) -> Mat4 {
    let z = scale(out, -1.0);
    multiply(&x.room.r.frame, &frame_of(foot, &cross(up, &z), up, &z))
}

/// Two rooms wall to wall: there is nothing between them for a hallway, so the wall opens.
fn open_through(x: &Pull, s: &Strip, at: Vec2, (foot, high): &Mouth, to: &Text, far: f64) -> Result<Do, SohError> {
    let mid = s.on((at[0] + at[1]) / 2.0);
    let place = doorway(x, &add_scaled(foot, &mid.out, far / 2.0), &mid.out, &mid.up);
    Ok(Do::Open { to: to.clone(), at: place, outline: Outline(upright(at[1] - at[0], high.min(HALLWAY_HIGH_FT * crate::interior::players::largest(x.c)))) })
}

/// A room of its own that this one opens into for a whole stretch of wall.
fn beside(x: &Pull, s: &Strip, at: Vec2, far: f64) -> Result<Do, SohError> {
    let mid = s.on((at[0] + at[1]) / 2.0);
    let (foot, high) = mouth(s, at);
    if high < LEAST_FT {
        return refuse("the wall is too low there for a room");
    }
    let wide = at[1] - at[0];
    let frame = multiply(&x.room.r.frame, &frame_of(&add_scaled(&foot, &mid.out, far / 2.0), &mid.out, &cross(&mid.up, &mid.out), &mid.up));
    Ok(Do::Beside { size: [far, wide, high], frame, at: doorway(x, &foot, &mid.out, &mid.up), outline: Outline(upright(wide, high)), end: None })
}

/// The next free names for pieces.
pub(super) struct Names(u32);

impl Names {
    pub fn of(r: &RoomRecord) -> Names {
        Names(next_piece_id(r).trim_start_matches('p').parse().unwrap_or(1))
    }

    pub fn next(&mut self) -> Text {
        self.0 += 1;
        format!("p{}", self.0 - 1).into()
    }
}

pub(super) fn corners(l: &[Vec2]) -> Vec<Corner> {
    l.iter().map(|at| Corner { at: *at, bulge: None }).collect()
}

/// A plane that has these heights at two places of a line and is level square to it.
fn level_out(a: &Vec3, b: &Vec3) -> Slope {
    let (d, z) = ([b[0] - a[0], b[1] - a[1]], b[2] - a[2]);
    let l2 = (d[0] * d[0] + d[1] * d[1]).max(1e-12);
    let (x, y) = (d[0] * z / l2 + 0.0, d[1] * z / l2 + 0.0);
    Slope { z: a[2] - x * a[0] - y * a[1], x, y }
}

fn bay(x: &Pull, pieces: &[Piece], s: &Strip, [from, to]: Vec2, far: f64) -> Result<Do, SohError> {
    let (a, b) = (s.on(from), s.on(to));
    let out = cross(&crate::vec3::unit_square_to(&sub(&b.foot, &a.foot), &UP), &UP);
    let [bows_in, bows_out] = s.bow([from, to]);
    // On a round wall it reaches back in as far as the wall curves in; where the wall curves out, its room is there already.
    let back = if bows_in > 1e-6 { bows_in + 0.05 } else { 0.0 };
    let (mut floor, ceiling) = (level_out(&a.foot, &b.foot), level_out(&a.head, &b.head));
    let far = far + bows_out;
    let at = |p: &Vec3, d: f64| [p[0] + out[0] * d, p[1] + out[1] * d];
    let mut outline = vec![at(&a.foot, -back), at(&a.foot, far), at(&b.foot, far), at(&b.foot, -back)];
    if crate::vec3::area_twice(&outline) < 0.0 {
        outline.reverse();
    }
    let inside = |k: f64, m: f64| -> Vec2 {
        let t = [a.foot[0] + (b.foot[0] - a.foot[0]) * k, a.foot[1] + (b.foot[1] - a.foot[1]) * k];
        [t[0] + out[0] * (bows_out + (far - bows_out) * m), t[1] + out[1] * (bows_out + (far - bows_out) * m)]
    };
    let places: Vec<Vec2> = (0..5).flat_map(|i| (0..5).map(move |j| (i, j))).map(|(i, j)| inside((f64::from(i) + 0.5) / 5.0, (f64::from(j) + 0.5) / 5.0)).collect();
    // Over a bay that is there already it stands on that one, with a floor between.
    for q in pieces {
        let over: Vec<&Vec2> = places.iter().filter(|p| outline_holds(&q.outline, p)).collect();
        let meets = |floor: &Slope| over.iter().any(|p| floor_at(&q.floor, p).max(floor_at(floor, p)) < ceiling_at(q, p).min(floor_at(&ceiling, p)) - 0.01);
        if !meets(&floor) {
            continue;
        }
        let top = over.iter().map(|p| ceiling_at(q, p)).fold(f64::NEG_INFINITY, f64::max) + SLAB_FT;
        floor = Slope { z: top, x: 0.0, y: 0.0 };
        if meets(&floor) || places.iter().any(|p| floor_at(&ceiling, p) - top < LEAST_FT) {
            return refuse("another part of the room is there already");
        }
    }
    let mut next = pieces.to_vec();
    next.push(Piece { id: Names::of(&x.room.r).next(), outline: corners(&outline), floor, ceiling: Ceiling::Slope(ceiling) });
    Ok(x.space(next))
}

/// A piece cut by a line across it, square to `out`: what lies outward of `at`, along the side it is pulled from, and the rest. The first of the rest keeps the piece's name.
fn part(p: &Piece, at: &Vec2, out: &Vec2, names: &mut Names) -> Result<(Vec<Piece>, Vec<Piece>), SohError> {
    let line = extended(&[*at, [at[0] + out[1], at[1] - out[0]]], std::slice::from_ref(p));
    let cut = halve(std::slice::from_ref(p), &line)?;
    if cut.left.is_empty() || cut.right.is_empty() {
        return refuse("there is no room left for that");
    }
    let far = |q: &Piece| q.outline.iter().map(|c| (c.at[0] - at[0]) * out[0] + (c.at[1] - at[1]) * out[1]).fold(0.0, f64::max);
    let most = cut.left.iter().map(far).fold(0.0, f64::max);
    // In a room with a corner cut out of it the line may cross another arm as well, which stays.
    let (outer, stays): (Vec<Piece>, Vec<Piece>) = cut.left.into_iter().partition(|q| far(q) > most - 0.01);
    let mut rest: Vec<Piece> = cut.right.into_iter().chain(stays).collect();
    rest.iter_mut().enumerate().for_each(|(i, q)| q.id = if i == 0 { p.id.clone() } else { names.next() });
    Ok((outer, rest))
}

fn heights(p: &Piece) -> [f64; 4] {
    let l = rough_outline(&p.outline);
    let ends = |f: &dyn Fn(&Vec2) -> f64| l.iter().map(f).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], z| [a.min(z), b.max(z)]);
    let ([a, b], [c, d]) = (ends(&|q| floor_at(&p.floor, q)), ends(&|q| ceiling_at(p, q)));
    [a, b, c, d]
}

/// The floor before a stretch of wall, in plan: as wide as that, and so deep from the middle of it.
struct Before {
    outline: Vec<Vec2>,
    /// A place on the wall, the way out of it, and how far it bows out from there.
    on: Vec2,
    out: Vec2,
    bows_out: f64,
    /// Places a little farther in than its front.
    front: [Vec2; 3],
}

impl Before {
    fn new(p: &Piece, s: &Strip, [from, to]: Vec2, deep: f64) -> Before {
        let (a, b, mid) = (s.on(from), s.on(to), s.on((from + to) / 2.0));
        let out = two(&cross(&crate::vec3::unit_square_to(&sub(&b.foot, &a.foot), &UP), &UP));
        let way = [-out[1], out[0]];
        let on = two(&a.foot);
        let at = |q: &Vec3, along: f64, outward: f64| [q[0] + way[0] * along + out[0] * outward, q[1] + way[1] * along + out[1] * outward];
        let [_, bows_out] = s.bow([from, to]);
        // A round wall is as deep as it is in the middle. A hair past the wall, and past a corner, nothing thin is left there.
        let (front, back) = ((mid.foot[0] - on[0]) * out[0] + (mid.foot[1] - on[1]) * out[1] - deep, bows_out + 0.05);
        let past = |q: &Vec3, side: f64| if outline_holds(&p.outline, &at(q, side * 0.03, -0.05)) { 0.0 } else { side * 0.05 };
        let (l, r) = (past(&a.foot, -1.0), past(&b.foot, 1.0));
        let mut outline = vec![at(&a.foot, l, front), at(&b.foot, r, front), at(&b.foot, r, back), at(&a.foot, l, back)];
        if crate::vec3::area_twice(&outline) < 0.0 {
            outline.reverse();
        }
        Before { outline, on, out, bows_out, front: [0.1, 0.5, 0.9].map(|k| at(&a.foot, (to - from) * k, front - 0.05)) }
    }

    /// Whether it ends in the room, and not in the wall across from it.
    fn fits(&self, pieces: &[Piece]) -> bool {
        self.front.iter().any(|f| pieces.iter().any(|q| outline_holds(&q.outline, f)))
    }

    /// What of a piece is in it, and the rest. None for what opens off the wall and lies beyond it: `p` is the piece the wall is of.
    fn cut(&self, p: &Piece, q: &Piece) -> Result<Option<(Vec<Piece>, Vec<Piece>)>, SohError> {
        let c = inner_point(&rough_outline(&q.outline));
        if q.id != p.id && (c[0] - self.on[0]) * self.out[0] + (c[1] - self.on[1]) * self.out[1] > self.bows_out {
            return Ok(None);
        }
        let cut = parted(std::slice::from_ref(q), &self.outline)?;
        Ok((!cut.left.is_empty()).then_some((cut.left, cut.right)))
    }
}

fn ledge(x: &Pull, s: &Strip, [from, to]: Vec2, deep: f64) -> Result<Do, SohError> {
    let pieces = drawn(x)?;
    let (p, _) = find_piece(pieces, &x.grab.of).ok_or_else(|| no_such(x))?;
    if deep < LEAST_FT {
        return refuse(format!("a ledge that is {} deep is too narrow. Pull it in farther", long(deep.max(0.0))));
    }
    if to - from < LEAST_FT {
        return refuse("there is no free wall there for a ledge");
    }
    let [_, floor, ceiling, _] = heights(p);
    let mut z = taken_at(x)?[2];
    if x.to.what == Some(As::Ledge) {
        // Chosen where the wall was taken low, it goes as low as a ledge can.
        let clear = ledge_clear(x.c);
        z = if ceiling - floor < 2.0 * clear { (floor + ceiling + SLAB_FT) / 2.0 } else { z.max(floor + clear) };
    }
    let beside = pieces.iter().filter(|q| q.id != p.id && q.floor.x == 0.0 && q.floor.y == 0.0).map(|q| q.floor.z).filter(|h| (h - z).abs() < SAME_LEDGE_FT && *h > floor + SLAB_FT + LEAST_FT);
    if let Some(h) = beside.min_by(|a, b| (a - z).abs().total_cmp(&(b - z).abs())) {
        z = h;
    }
    if ceiling - floor < 2.0 * LEAST_FT + SLAB_FT {
        return refuse(format!("the room is only {} high there, too low for a ledge", long(ceiling - floor)));
    }
    z = z.clamp(floor + SLAB_FT + LEAST_FT, ceiling - LEAST_FT);
    let before = Before::new(p, s, [from, to], deep);
    if !before.fits(pieces) {
        return refuse("the ledge would go through the wall across from it");
    }
    let flat = Slope { z, x: 0.0, y: 0.0 };
    let mut names = Names::of(&x.room.r);
    let (mut next, mut made) = (vec![], vec![]);
    for q in pieces {
        // A part of the room that has no height for both, as one under a ledge that is there, stays as it is.
        let [_, low, top, _] = heights(q);
        let both = z - SLAB_FT - low > LEAST_FT - 1e-6 && top - z > LEAST_FT - 1e-6;
        let cut = if both { before.cut(p, q)? } else { None };
        let Some((under, rest)) = cut else {
            next.push(q.clone());
            continue;
        };
        let mut own = Some(q.id.clone());
        next.extend(rest.into_iter().map(|c| Piece { id: own.take().unwrap_or_else(|| names.next()), ..c }));
        for c in under {
            made.push(Piece { id: own.take().unwrap_or_else(|| names.next()), ceiling: Ceiling::Slope(Slope { z: z - SLAB_FT, ..flat }), ..c.clone() });
            made.push(Piece { id: names.next(), floor: flat, ..c });
        }
    }
    if made.is_empty() {
        return refuse("there is no room left for that");
    }
    next.extend(made);
    Ok(x.space(in_order(pieces, next)))
}

/// Where the thing was taken, in the room's frame, without the rounding of a room that leans.
fn taken_at(x: &Pull) -> Result<Vec3, SohError> {
    Ok(apply_point(&invert_affine(&x.room.r.frame)?, &x.grab.at).map(plain))
}

fn plain(x: f64) -> f64 {
    (x * 1e6).round() / 1e6 + 0.0
}

/// A part of the floor before a stretch of wall, raised to where the wall was taken. Nothing is under it: its front goes down to the floor as a wall.
fn raise_floor(x: &Pull, s: &Strip, [from, to]: Vec2, deep: f64) -> Result<Do, SohError> {
    let pieces = drawn(x)?;
    let (p, _) = find_piece(pieces, &x.grab.of).ok_or_else(|| no_such(x))?;
    if deep < LEAST_FT {
        return refuse(format!("a raised floor that is {} deep is too narrow. Pull it in farther", long(deep.max(0.0))));
    }
    if to - from < LEAST_FT {
        return refuse("there is no free wall there for a raised floor");
    }
    let foot = s.on((from + to) / 2.0).foot[2];
    let mut z = taken_at(x)?[2];
    let beside = pieces.iter().filter(|q| steepness(q) == 0.0).map(|q| q.floor.z).filter(|h| (h - z).abs() < SAME_RAISED_FT && *h > foot + LEAST_FT);
    if let Some(h) = beside.min_by(|a, b| (a - z).abs().total_cmp(&(b - z).abs())) {
        z = h;
    }
    if z - foot < LEAST_FT + 1e-6 {
        return refuse(format!("a raised floor there would be only {} high. Take the wall higher up", long((z - foot).max(0.0))));
    }
    let before = Before::new(p, s, [from, to], deep);
    if !before.fits(pieces) {
        return refuse("the raised floor would go through the wall across from it");
    }
    let mut names = Names::of(&x.room.r);
    let (mut next, mut any) = (vec![], false);
    for q in pieces {
        // What is over the raised floor or far under it stays.
        let stays = |c: &Piece| { let [_, floor, ceiling, _] = heights(c); floor > z - 0.01 || ceiling < z + 0.01 || floor < z - ledge_clear(x.c) };
        let Some((within, rest)) = before.cut(p, q)?.filter(|c| !c.0.iter().any(stays)) else {
            next.push(q.clone());
            continue;
        };
        any = true;
        if let Some(c) = within.iter().map(|c| heights(c)[2]).reduce(f64::min).filter(|c| c - z < LEAST_FT) {
            return refuse(format!("there would be only {} over the raised floor. Take the wall lower down", long((c - z).max(0.0))));
        }
        let raised = within.into_iter().map(|c| Piece { floor: Slope { z, x: 0.0, y: 0.0 }, ..c });
        next.extend(rest.into_iter().chain(raised).enumerate().map(|(i, c)| Piece { id: if i == 0 { q.id.clone() } else { names.next() }, ..c }));
    }
    if !any {
        return refuse("the floor there is as high already");
    }
    Ok(x.floors(in_order(pieces, next)))
}

/// Whether a piece's floor is level and nothing of the room is under it.
fn is_raised(pieces: &[Piece], p: &Piece) -> bool {
    let c = inner_point(&rough_outline(&p.outline));
    steepness(p) < 1e-9 && !pieces.iter().any(|q| q.id != p.id && outline_holds(&q.outline, &c) && floor_at(&q.floor, &c) < p.floor.z - 0.01)
}

/// The raised floor whose front this side of the lower floor is, and which side of it that is.
fn front_of<'a>(pieces: &'a [Piece], p: &Piece, side: usize) -> Option<(&'a Piece, usize)> {
    let (a, b, _) = side_ends(p, side)?;
    let l = hypot2(b[0] - a[0], b[1] - a[1]);
    pieces.iter().filter(|q| q.id != p.id && is_raised(pieces, q)).find_map(|q| {
        let n = (0..q.outline.len()).find(|n| {
            shared(p, side, q, *n).is_some_and(|[c, d]| hypot2(d[0] - c[0], d[1] - c[1]) > l - 0.1 && [c, d].iter().all(|e| q.floor.z - floor_at(&p.floor, e) > LEAST_FT))
        })?;
        Some((q, n))
    })
}

/// A raised floor so much higher or lower, with all that is one floor with it. Down at the floor beside it, it is that floor.
fn raised(x: &Pull, pieces: &[Piece], p: &Piece, side: usize, high: f64) -> Result<Do, SohError> {
    if high.abs() < 0.01 {
        return Ok(Do::Nothing);
    }
    let (q, drop) = lower_beside(pieces, p, side).ok_or_else(|| no_such(x))?;
    let z = plain(p.floor.z + high);
    let floor = if z - (p.floor.z - drop) < LEAST_FT + 1e-6 { q.floor } else { Slope { z, x: 0.0, y: 0.0 } };
    let mut going = vec![p];
    let mut i = 0;
    while i < going.len() {
        let one = going[i];
        let level = |q: &Piece| steepness(q) < 1e-9 && (q.floor.z - p.floor.z).abs() < 0.01;
        let touch = |q: &Piece| (0..one.outline.len()).any(|m| (0..q.outline.len()).any(|n| shared(one, m, q, n).is_some()));
        let more: Vec<&Piece> = pieces.iter().filter(|q| !going.iter().any(|g| g.id == q.id) && level(q) && touch(q)).collect();
        going.extend(more);
        i += 1;
    }
    let mut next = pieces.to_vec();
    for g in going {
        let now = Piece { floor, ..g.clone() };
        let [_, top, ceiling, _] = heights(&now);
        if high > 0.0 && ceiling - top < LEAST_FT {
            return refuse(format!("there would be only {} over the raised floor", long((ceiling - top).max(0.0))));
        }
        next = with_piece(&next, now)?;
    }
    Ok(x.floors(next))
}

/// Pieces with those that were there first, in their order.
fn in_order(was: &[Piece], mut now: Vec<Piece>) -> Vec<Piece> {
    now.sort_by_key(|p| was.iter().position(|q| q.id == p.id).unwrap_or(was.len()));
    now
}

// ------------------------------------------------------------------ a platform

/// The stretch of a wall that a platform is pulled out of, in the frame of the room it comes to stand in.
struct Back {
    host: Text,
    r: Arc<RoomRecord>,
    /// Its two ends, in order along `up x out`, and the wall's place between them, at the height of the platform's floor.
    places: [Vec3; 3],
    out: Vec3,
    up: Vec3,
}

/// The stretch of an undrawn wall that is held, at the height it was taken at. `wide`: as much of it as lit up. The sides of a room shaped by its points light up whole, so a flat one is
/// taken so, and of a round one as much as of any other wall.
fn held_about(x: &Pull, wide: bool) -> Result<Back, SohError> {
    let (at, up, out) = (taken_at(x)?, in_room(&x.room.r, &x.grab.up)?, in_room(&x.room.r, &x.grab.out)?);
    let out = crate::vec3::unit_recip_or_zero(&add_scaled(&out, &up, -dot(&out, &up)));
    let back = invert_affine(&x.room.r.frame)?;
    let lit: Vec<Vec3> = x.grab.lines.first().filter(|l| l.len() > 1).ok_or_else(|| no_such(x))?.iter().map(|p| apply_point(&back, p)).collect();
    let level = |p: &Vec3| add_scaled(p, &up, dot(&sub(&at, p), &up));
    let places = if x.grab.of == *HULL {
        let s = Strip::over(lit.iter().map(level).collect(), &up, 1.0);
        [-s.half(), 0.0, s.half()].map(|t| s.on(t).foot)
    } else {
        let along = cross(&up, &out);
        let [lo, hi] = lit.iter().map(|p| dot(&sub(p, &at), &along)).fold([0.0, 0.0], |[a, b], t| [f64::min(a, t), f64::max(b, t)]);
        let line = Walls::of(x.d, x.c, &x.room.r, true)?.line(&at, &up, &out, hi - lo + 1.0, false).filter(|l| l.len() > 1).ok_or_else(|| no_such(x))?;
        let s = Strip::over(line, &up, 1.0);
        let (here, most) = (s.nearest(&at), STRETCH_FT * crate::interior::players::size(x.c) / 2.0);
        let all = [here + lo, here + hi].map(|t| t.clamp(-s.half(), s.half()));
        let flat = s.bow(all).iter().all(|b| *b < super::means::ROUND_FT);
        let [from, to] = if wide && flat { all } else { [all[0].max(here - most), all[1].min(here + most)] };
        [from, (from + to) / 2.0, to].map(|t| s.on(t).foot)
    };
    Ok(Back { host: x.room.key.clone().unwrap_or_else(|| "".into()), r: x.room.r.clone(), places, out, up })
}

/// A floor of its own before a stretch of wall, so deep from the middle of that. `joint`: the opening it is pulled out of, which leads onto it from then on.
fn platform(x: &Pull, b: &Back, deep: f64, joint: Option<Text>) -> Result<Do, SohError> {
    if deep < LEAST_FT {
        return refuse(format!("a platform that is {} deep is too narrow. Pull it in farther", long(deep.max(0.0))));
    }
    let [from, _, to] = &b.places;
    if crate::vec3::distance(from, to) < LEAST_FT {
        return refuse("there is no free wall there for a platform");
    }
    let into = scale(&b.out, -1.0);
    let walls = Walls::of(x.d, x.c, &b.r, true)?;
    if walls.free(&add_scaled(&add_scaled(&b.places[1], &into, LEAST_FT), &b.up, 0.1), &b.up, LEAST_FT).is_some() {
        return refuse("there is too little height for a platform there. Take the wall lower down");
    }
    // As wide as the opening it is pulled out of, or that wouldn't lead onto it.
    let line = walls.between(&b.places, &b.up, &b.out, true);
    // From the wall's own place in the middle: how far into the room, and to the side.
    let mid = Strip::over(line.clone(), &b.up, 1.0).on(0.0).foot;
    let side = cross(&b.up, &into);
    let flat = |p: &Vec3| { let v = sub(p, &mid); [dot(&v, &into), dot(&v, &side)] };
    let mut outline: Vec<Vec2> = plainer(&line, BACK_FT).iter().map(flat).collect();
    // A round wall comes into the room toward the ends of the stretch. Pulled in less than that takes, it is looked at as deep as it would have to be, so that the first answer has the depth that does.
    let nearest = outline.iter().map(|p| p[0]).fold(0.0, f64::max);
    let asked = deep;
    let deep = deep.max(nearest + LEAST_FT);
    let ends = [outline[0][1], outline[outline.len() - 1][1]];
    outline.extend([[deep, ends[1]], [deep, ends[0]]]);
    // Its own middle is where a room of any shape has it.
    let [lo, hi] = crate::interior::openings::box2(&outline);
    let middle = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let outline = corners(&outline.iter().map(|p| [plain(p[0] - middle[0]), plain(p[1] - middle[1])]).collect::<Vec<_>>());
    if let Some(why) = outline_fault(&outline) {
        return refuse(format!("a platform can't be shaped like that: {why}"));
    }
    check_their_walk(x.d, x.c, &b.host, x.to.walked_too == Some(true))?;
    let place = add_scaled(&add_scaled(&mid, &into, middle[0]), &side, middle[1]);
    let frame = multiply(&b.r.frame, &frame_of(&place, &into, &side, &b.up));
    check_reached(x, b, &frame, &outline, &middle.map(|v| -v), [asked, deep])?;
    if asked < deep {
        return refuse(format!("the wall comes {} into the room there, so nobody could stand on a platform that is {} deep. Pull it in at least {}", long(nearest), long(asked), long(deep)));
    }
    Ok(Do::Platform { host: b.host.clone(), frame, outline, joint, walked_too: x.to.walked_too })
}

/// Refuses a platform that people in the room don't get to, with what would do: they stay clear of the walls, and farther off a hull. `wall`: the middle of the stretch in the platform's plan. `asked`:
/// how deep it was pulled, and `deep` how deep it is looked at.
fn check_reached(x: &Pull, b: &Back, frame: &Mat4, outline: &[Corner], wall: &Vec2, [asked, deep]: [f64; 2]) -> Result<(), SohError> {
    /// How much farther than it was pulled people are looked for.
    const FARTHER_FT: f64 = 12.0;
    // The pointer asks at each of its moves, and for nearly all of them this is enough.
    if x.c.rooms.as_ref().is_none_or(|e| e.rooms.get(&b.host).is_none()) || walked_at(x.d, &b.r, &apply_point(frame, &[wall[0] + deep - LEAST_FT, wall[1], 0.1]))? {
        return Ok(());
    }
    let w = Work::reading(&State::new(x.d.clone(), x.c.clone()))?;
    let half = 0.45 * crate::vec3::distance(&b.places[0], &b.places[2]);
    let Some(near) = nearest_to_wall(&w, &b.host, frame, wall, half, deep + FARTHER_FT)? else {
        return check_stood_on(&w, &b.host, "a platform", frame, &outline.iter().map(|c| c.at).collect::<Vec<_>>());
    };
    if deep < near + LEAST_FT - 1e-6 {
        return refuse(format!("people in {} stay {} from the wall there, so nobody could stand on a platform that is {} deep. Pull it in at least {}", b.r.name, long(near), long(asked), long(near + LEAST_FT)));
    }
    Ok(())
}

/// A platform that is held: by its floor it goes as any room does, and an edge of that goes aside, or up and down with all of it. None for what is as in any other room.
fn of_platform(x: &Pull) -> Result<Option<Plan>, SohError> {
    let up = dot(&x.by, &in_room(&x.room.r, &x.grab.up)?);
    let lifted = || if up.abs() < 0.01 { Ok(Do::Nothing) } else { Ok(Do::Room(translation(&scale(&x.grab.up, up)))) };
    let named = named_in(&x.grab.of);
    let wall = match (&named, x.grab.held) {
        (Some(Named::Edge { wall, floor: true }), _) => wall,
        (Some(Named::Wall(wall)), _) if x.to.what != Some(As::Hallway) => wall,
        (_, Held::Floor) => return Ok(match x.to.what {
            None | Some(As::Move) => None,
            Some(As::Height) => Some(Plan::new(As::Height, up.abs(), lifted())),
            Some(what) => Some(Plan::new(what, 0.0, refuse("a platform's floor is level. Turn the platform to slope it"))),
        }),
        (Some(Named::Edge { .. }), _) | (_, Held::Ceiling) => return Ok(Some(Plan::new(As::Height, up.abs(), refuse("a platform has no ceiling. How high its gravity goes is its Gravity Height")))),
        _ => return Ok(None),
    };
    let aside = dot(&x.by, &in_room(&x.room.r, &x.grab.out)?);
    let edge = x.grab.held == Held::Edge;
    let what = x.to.what.unwrap_or(if edge && up.abs() >= aside.abs() { As::Move } else { As::Wall });
    Ok(Some(match what {
        As::Wall => Plan::new(what, aside.abs(), push_wall(&x.of(wall), aside)),
        As::Move => Plan::new(what, up.abs(), lifted()),
        _ => Plan::new(what, 0.0, refuse("a platform's edge can't be made into that")),
    }))
}

// ------------------------------------------------------------------ a wall that moves

fn push_wall(x: &Pull, far: f64) -> Result<Do, SohError> {
    if let Some(Space::Run(run)) = x.room.space() {
        return super::ways::widened(x, run, far);
    }
    let pieces = drawn(x)?;
    if x.room.which == Which::Walked {
        // Where people can be is pulled by itself, and is a space of its own from then on.
        let mut r = (*x.room.r).clone();
        r.seen = Space::Pieces(pieces.to_vec());
        let walls = whole_wall(&x.room, &x.grab.of)?;
        let sides: Vec<(&Text, f64)> = walls.iter().map(|k| (k, far)).collect();
        return Ok(match with_sides(&r, &sides)?.0 { Space::Pieces(l) => x.space(l), _ => Do::Nothing });
    }
    let mut moves: Vec<SideMoved> = vec![];
    let mut along: Vec<PieceMoved> = vec![];
    let mut todo: Vec<(Room, Text, f64)> = vec![(x.room.clone(), x.grab.of.clone(), far)];
    while let Some((room, wall, by_ft)) = todo.pop() {
        let own = room.key.clone().unwrap_or_else(|| crate::interior::read::found_key(crate::format::parts::PartId(0)));
        if moves.iter().any(|m| m.room == own && m.side == wall) {
            continue;
        }
        let Some(space) = room.space() else { continue };
        let walls = whole_wall(&room, &wall)?;
        let pieces = pieces_of(space);
        for k in &walls {
            moves.push(SideMoved { room: own.clone(), side: k.clone(), by_ft });
            along.extend(beyond_wall(pieces, k, by_ft).into_iter().filter(|m| !along.iter().any(|a| a.room == own && a.piece == m.0)).map(|(piece, by)| PieceMoved { room: own.clone(), piece, by }).collect::<Vec<_>>());
        }
        // A platform's edge is no wall, and what stands beside it stays.
        if platform_of(&room.r).is_none() {
            todo.extend(behind(x, &room, &walls)?.into_iter().map(|(r, k)| (r, k, -by_ft)));
        }
    }
    // Said before anything moves: one that can't go stops all.
    let mut rooms: Vec<&Text> = moves.iter().map(|m| &m.room).collect();
    rooms.dedup();
    for k in rooms {
        let r = if Some(k) == x.room.key.as_ref() || x.room.key.is_none() { Some(x.room.r.clone()) } else { x.c.rooms.as_ref().and_then(|e| room_in(e, k)) };
        if let Some(r) = r {
            let sides: Vec<(&Text, f64)> = moves.iter().filter(|m| m.room == *k).map(|m| (&m.side, m.by_ft)).collect();
            with_sides(&r, &sides)?;
        }
    }
    Ok(Do::Walls { moves, along })
}

/// What opens off a wall: the pieces beyond it, which go along with it, and by how much.
fn beyond_wall(pieces: &[Piece], wall: &Text, by_ft: f64) -> Vec<(Text, Vec2)> {
    let Some((p, side)) = find_piece(pieces, wall) else { return vec![] };
    let Some((a, _, out)) = side_ends(p, side) else { return vec![] };
    let outside = |q: &Piece| {
        let c = crate::interior::moves::inner_point(&rough_outline(&q.outline));
        (c[0] - a[0]) * out[0] + (c[1] - a[1]) * out[1] > 0.0
    };
    let touch = |p: &Piece, q: &Piece| (0..p.outline.len()).any(|m| (0..q.outline.len()).any(|n| shared(p, m, q, n).is_some()));
    let mut found: Vec<&Piece> = pieces.iter().filter(|q| q.id != p.id && outside(q) && (0..q.outline.len()).any(|n| shared(p, side, q, n).is_some())).collect();
    let mut i = 0;
    while i < found.len() {
        let more: Vec<&Piece> = pieces.iter().filter(|q| q.id != p.id && outside(q) && !found.iter().any(|f| f.id == q.id) && touch(found[i], q)).collect();
        found.extend(more);
        i += 1;
    }
    found.into_iter().map(|q| (q.id.clone(), [out[0] * by_ft, out[1] * by_ft])).collect()
}

/// The walls of other rooms that are the other side of these.
fn behind(x: &Pull, room: &Room, walls: &[Text]) -> Result<Vec<(Room, Text)>, SohError> {
    let Some(e) = &x.c.rooms else { return Ok(vec![]) };
    let mut out = vec![];
    for wall in walls {
        let Some(s) = room.strip(wall, false)? else { continue };
        if s.foot.len() != 2 {
            continue;
        }
        let (on, m) = (s.on(0.0), &room.r.frame);
        let (foot, way, up) = (apply_point(m, &on.foot), apply_vector(m, &on.out), apply_vector(m, &on.up));
        let (along, half, high) = (cross(&up, &way), s.half(), dot(&sub(&on.head, &on.foot), &on.up));
        for (k, r) in e.rooms.iter().filter(|(k, _)| room.key.as_ref() != Some(*k)) {
            let Space::Pieces(pieces) = &r.seen else { continue };
            if !room_bounds(Some(x.d), r).is_some_and(|b| holds(&grown(&b, half + high + SHARED_FT), &foot)) {
                continue;
            }
            let there = skin(r, Which::Seen)?;
            for (p, i) in pieces.iter().flat_map(|p| (0..p.outline.len()).map(move |i| (p, i))) {
                let key: Text = format!("{}.{i}", p.id).into();
                if p.outline[i].bulge.is_some_and(|b| b != 0.0) || !there.faces.iter().any(|f| f.of == key) {
                    continue;
                }
                let Some(t) = piece_strip(p, i) else { continue };
                let o = t.on(0.0);
                let q = sub(&apply_point(&r.frame, &o.foot), &foot);
                let gap = dot(&q, &way);
                let overlap = dot(&q, &along).abs() < half + t.half() - 0.1 && dot(&q, &up) < high && dot(&q, &up) + dot(&sub(&o.head, &o.foot), &o.up) > 0.0;
                if dot(&apply_vector(&r.frame, &o.out), &way) < -0.9999 && dot(&apply_vector(&r.frame, &o.up), &up) > 0.9999 && (-0.05..=SHARED_FT).contains(&gap) && overlap {
                    out.push((Room { name: RoomRef::Key(k.clone()), key: Some(k.clone()), r: r.clone(), which: Which::Seen }, key));
                }
            }
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ edges

fn edge(x: &Pull) -> Result<Plan, SohError> {
    let Some(Named::Edge { wall, floor }) = named_in(&x.grab.of) else { return Err(no_such(x)) };
    let (out, up) = (in_room(&x.room.r, &x.grab.out)?, in_room(&x.room.r, &x.grab.up)?);
    let (aside, high) = (dot(&x.by, &out), dot(&x.by, &up));
    let sideways = aside.abs() > high.abs();
    if let Some(Space::Run(run)) = x.room.space() {
        return Ok(if sideways { Plan::new(As::Wall, aside.abs(), super::ways::widened(x, run, aside)) } else { height(x, None) });
    }
    let pieces = drawn(x)?;
    let (p, side) = find_piece(pieces, &wall).ok_or_else(|| no_such(x))?;
    if let Some(w @ (As::Tiers | As::Stairs)) = x.to.what {
        if floor && steepness(p) > 1e-6 {
            return Ok(stepped(x, pieces, p, w));
        }
    }
    let there = x.room.skin()?;
    let is_wall = there.faces.iter().any(|f| f.of == wall);
    if !floor {
        let turned = x.to.what == Some(As::Slope);
        return Ok(if x.to.what == Some(As::Wall) || x.to.what.is_none() && sideways && is_wall {
            Plan::new(As::Wall, aside.abs(), push_wall(&x.of(&wall), aside))
        } else {
            height(x, turned.then_some((p, side)))
        });
    }
    let drop = drop_beside(pieces, p, side);
    if x.grab.held != Held::Break && matches!(x.to.what, None | Some(As::Raised | As::Ledge)) {
        if drop.is_some() && is_raised(pieces, p) {
            return Ok(if sideways {
                Plan::new(As::Raised, aside.abs(), deeper(x, pieces, p, side, aside))
            } else {
                Plan { others: vec![As::Slope, As::Stairs], ..Plan::new(As::Raised, high.abs(), raised(x, pieces, p, side, high)) }
            });
        }
        // The foot of its front, seen from the lower floor.
        if let Some((q, n)) = front_of(pieces, p, side).filter(|_| sideways) {
            return Ok(Plan::new(As::Raised, aside.abs(), deeper(x, pieces, q, n, -aside)));
        }
    }
    let slope = |others: Vec<As>| Plan { others, ..Plan::new(As::Slope, high.abs(), sloped(x, pieces, p, side, high)) };
    // Once it slopes, it can be steps as well.
    let steps = || vec![As::Stairs, As::Tiers];
    Ok(match x.to.what {
        Some(As::Stairs) => stairs(x, &there, p, side, drop),
        Some(As::Tiers) => Plan::new(As::Tiers, high.abs(), refuse("only a slope can be made into tiers. Pull the edge up or down first")),
        Some(As::Slope) if !sideways => slope(steps()),
        Some(As::Wall) => Plan::new(As::Wall, aside.abs(), push_wall(&x.of(&wall), aside)),
        Some(As::Ledge) => Plan::new(As::Ledge, aside.abs(), deeper(x, pieces, p, side, aside)),
        None if drop.is_some() && x.grab.held != Held::Break => {
            if sideways { Plan::new(As::Ledge, aside.abs(), deeper(x, pieces, p, side, aside)) } else if high < 0.0 { stairs(x, &there, p, side, drop) } else { slope(steps()) }
        }
        _ if x.grab.held == Held::Break && sideways => {
            if is_wall && aside > 0.0 { Plan::new(As::Wall, aside, push_wall(&x.of(&wall), aside)) } else { Plan { others: steps(), ..Plan::new(As::Slope, aside.abs(), landing(x, pieces, p, side, aside)) } }
        }
        None if sideways => Plan::new(As::Wall, aside.abs(), push_wall(&x.of(&wall), aside)),
        None => slope(steps()),
        _ => Plan::new(x.to.what.unwrap_or(As::Slope), 0.0, refuse("an edge can't be made into that")),
    })
}

fn steepness(p: &Piece) -> f64 {
    hypot2(p.floor.x, p.floor.y)
}

/// How far the floor drops beyond a side that is open: a ledge's edge. None at a wall and where the floor goes on.
fn drop_beside(pieces: &[Piece], p: &Piece, side: usize) -> Option<f64> {
    lower_beside(pieces, p, side).map(|x| x.1)
}

/// The same with the piece whose floor it is.
fn lower_beside<'a>(pieces: &'a [Piece], p: &Piece, side: usize) -> Option<(&'a Piece, f64)> {
    let (a, b, out) = side_ends(p, side)?;
    let at = [(a[0] + b[0]) / 2.0 + out[0] * 0.1, (a[1] + b[1]) / 2.0 + out[1] * 0.1];
    let z = floor_at(&p.floor, &at);
    let open = pieces.iter().filter(|q| q.id != p.id && outline_holds(&q.outline, &at) && ceiling_at(q, &at) > z + 1.0);
    open.map(|q| (q, z - floor_at(&q.floor, &at))).filter(|x| x.1 > LEAST_FT).max_by(|a, b| a.1.total_cmp(&b.1))
}

/// The place on a side, its way out, and how far the piece reaches back from it.
fn depth(p: &Piece, side: usize) -> Option<(Vec2, Vec2, f64)> {
    let (a, _, out) = side_ends(p, side)?;
    let back = rough_outline(&p.outline).iter().map(|q| (a[0] - q[0]) * out[0] + (a[1] - q[1]) * out[1]).fold(0.0, f64::max);
    (back > 1e-6).then_some((a, out, back))
}

/// A plane turned about the edge across from a side, `high` up at that side.
fn turned_up(s: &Slope, (a, out, back): &(Vec2, Vec2, f64), high: f64) -> Slope {
    let k = high / back;
    Slope { z: s.z + high - k * (a[0] * out[0] + a[1] * out[1]), x: s.x + k * out[0] + 0.0, y: s.y + k * out[1] + 0.0 }
}

/// One piece in the place of another of its name, or why it can't be.
fn with_piece(pieces: &[Piece], p: Piece) -> Result<Vec<Piece>, SohError> {
    if let Some(why) = pieces.iter().find(|q| q.id == p.id).and_then(|was| turned_over(&p, was)) {
        return refuse(format!("the room can't be shaped like that: {why}"));
    }
    Ok(pieces.iter().map(|q| if q.id == p.id { p.clone() } else { q.clone() }).collect())
}

fn sloped(x: &Pull, pieces: &[Piece], p: &Piece, side: usize, high: f64) -> Result<Do, SohError> {
    if high.abs() < 0.01 {
        return Ok(Do::Nothing);
    }
    let d = depth(p, side).ok_or_else(|| no_such(x))?;
    Ok(x.space(with_piece(pieces, Piece { floor: turned_up(&p.floor, &d, high), ..p.clone() })?))
}

/// Moves the sides of all pieces that lie on one line, each along or against its own way out.
fn line_moved(pieces: &[Piece], a: &Vec2, b: &Vec2, out: &Vec2, by: f64) -> Result<Vec<Piece>, SohError> {
    let l = hypot2(b[0] - a[0], b[1] - a[1]);
    let way = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
    let mut r = pieces.to_vec();
    for p in &mut r {
        let was = p.clone();
        for i in 0..was.outline.len() {
            let Some((c, d, o)) = side_ends(&was, i).filter(|_| was.outline[i].bulge.is_none_or(|b| b == 0.0)) else { continue };
            let off = |q: &Vec2| ((q[0] - a[0]) * out[0] + (q[1] - a[1]) * out[1]).abs();
            let t = |q: &Vec2| (q[0] - a[0]) * way[0] + (q[1] - a[1]) * way[1];
            let facing = o[0] * out[0] + o[1] * out[1];
            // On the line, and nowhere past the stretch that moves: the wall beside a ledge stays.
            if off(&c).max(off(&d)) < 0.02 && facing.abs() > 0.9999 && t(&c).min(t(&d)) > -0.02 && t(&c).max(t(&d)) < l + 0.02 {
                crate::interior::moves::push_side(p, i, &o, by * facing.signum());
            }
        }
        if let Some(why) = turned_over(p, &was) {
            return refuse(format!("it can't go that far: {why}"));
        }
    }
    Ok(r)
}

fn deeper(x: &Pull, pieces: &[Piece], p: &Piece, side: usize, by: f64) -> Result<Do, SohError> {
    let (a, b, out) = side_ends(p, side).ok_or_else(|| no_such(x))?;
    Ok(x.floors(line_moved(pieces, &a, &b, &out, by)?))
}

/// The line where a slope begins or ends, moved along the floor. At a wall a level landing comes between; one that is there gets longer or shorter. The slope climbs as much as before.
fn landing(x: &Pull, pieces: &[Piece], p: &Piece, side: usize, by: f64) -> Result<Do, SohError> {
    let (a, b, out) = side_ends(p, side).ok_or_else(|| no_such(x))?;
    let (_, _, back) = depth(p, side).ok_or_else(|| no_such(x))?;
    if !slopes_from(p, side) {
        return refuse("the floor doesn't slope straight away from that edge, so there is no landing to make there");
    }
    if back + by < LEAST_FT * 2.0 {
        return refuse("there would be no slope left");
    }
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let z = floor_at(&p.floor, &mid);
    let far = z - back * (p.floor.x * out[0] + p.floor.y * out[1]);
    // From the height the line has to that of the edge across, over what is left.
    let at = [mid[0] + out[0] * by, mid[1] + out[1] * by];
    let k = (z - far) / (back + by);
    let slope = Slope { z: z - k * (at[0] * out[0] + at[1] * out[1]), x: k * out[0] + 0.0, y: k * out[1] + 0.0 };
    let next_to = pieces.iter().any(|q| q.id != p.id && (0..q.outline.len()).any(|n| shared(p, side, q, n).is_some_and(|[c, _]| (floor_at(&q.floor, &c) - floor_at(&p.floor, &c)).abs() < 0.05)));
    if next_to {
        let mut next = line_moved(pieces, &a, &b, &out, by)?;
        next.iter_mut().filter(|q| q.id == p.id).for_each(|q| q.floor = slope);
        return Ok(x.space(next));
    }
    if by > -LEAST_FT {
        return refuse(format!("a landing of {} is too short. Pull it farther along the floor", long(by.abs())));
    }
    let mut names = Names::of(&x.room.r);
    let (outer, rest) = part(p, &at, &out, &mut names)?;
    let mut next: Vec<Piece> = pieces.iter().filter(|q| q.id != p.id).cloned().collect();
    next.extend(rest.into_iter().map(|q| Piece { floor: slope, ..q }));
    next.extend(outer.into_iter().map(|q| Piece { id: names.next(), floor: Slope { z, x: 0.0, y: 0.0 }, ..q }));
    Ok(x.space(in_order(pieces, next)))
}

/// A slope made into level floors one over the other: tiers to sit on, or steps to climb.
fn stepped(x: &Pull, pieces: &[Piece], p: &Piece, what: As) -> Plan {
    let most = if what == As::Tiers { TIER_FT } else { crate::interior::steps::RISER_FT };
    let k = steepness(p);
    let up = [p.floor.x / k, p.floor.y / k];
    let on = rough_outline(&p.outline).iter().map(|q| q[0] * up[0] + q[1] * up[1]).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], t| [a.min(t), b.max(t)]);
    let (from, rise) = (p.floor.z + k * on[0], k * (on[1] - on[0]));
    let does = || -> Result<Do, SohError> {
        let n = (rise / most - 1e-6).ceil().max(1.0);
        if n > 200.0 {
            return refuse("that slope is too high to be made into steps");
        }
        let mut names = Names::of(&x.room.r);
        let deep = (on[1] - on[0]) / (n + 1.0);
        let (mut left, mut made) = (vec![p.clone()], vec![]);
        // From the foot up, each floor as deep as the others. The highest goes on level with what comes after it.
        for i in 0..=n as u32 {
            let level = Slope { z: from + rise * f64::from(i) / n, x: 0.0, y: 0.0 };
            let mut here = std::mem::take(&mut left);
            if f64::from(i) < n {
                let t = on[0] + deep * f64::from(i + 1);
                let mut cut = vec![];
                for q in here {
                    let line = extended(&[[up[0] * t, up[1] * t], [up[0] * t + up[1], up[1] * t - up[0]]], std::slice::from_ref(&q));
                    let h = halve(std::slice::from_ref(&q), &line)?;
                    left.extend(h.left);
                    cut.extend(h.right);
                }
                here = cut;
            }
            for q in here {
                let id = if made.is_empty() { p.id.clone() } else { names.next() };
                made.push(Piece { id, floor: level, ..q });
            }
        }
        let mut next: Vec<Piece> = pieces.iter().filter(|q| q.id != p.id).cloned().collect();
        next.extend(made);
        Ok(x.space(in_order(pieces, next)))
    };
    Plan { others: [As::Tiers, As::Stairs].into_iter().filter(|w| *w != what).collect(), ..Plan::new(what, rise, does()) }
}

/// Stairs from a ledge's edge to the floor below, running out into the room.
fn stairs(x: &Pull, there: &Skin, p: &Piece, side: usize, drop: Option<f64>) -> Plan {
    let Some(rise) = drop else { return Plan::new(As::Stairs, 0.0, refuse("the floor doesn't drop there, so stairs have nowhere to go. Slope the floor first, or take a ledge's edge")) };
    let does = || -> Result<Do, SohError> {
        let s = piece_strip(p, side).ok_or_else(|| no_such(x))?;
        // Where the edge was taken, with room for their width.
        let at = apply_point(&invert_affine(&x.room.r.frame)?, &x.grab.at);
        let half = (s.half() - STAIRS_WIDE_FT / 2.0).max(0.0);
        let top = s.on(s.nearest(&at).clamp(-half, half));
        let low = add_scaled(&top.foot, &UP, 1.0 - rise);
        let free = met_from_inside(there, &low, &top.out, rise * STAIRS_RUN + REACH_FT).map_or(rise * STAIRS_RUN, |t| t - REACH_FT);
        let run = free.min(rise * STAIRS_RUN);
        if run < rise {
            return refuse(format!("there is too little floor below for stairs: they climb {} and need as much way", long(rise)));
        }
        let m = &x.room.r.frame;
        let foot = add_scaled(&add_scaled(&top.foot, &top.out, run), &UP, -rise);
        Ok(Do::Stairs { from: apply_point(m, &foot), to: apply_point(m, &top.foot), width: STAIRS_WIDE_FT.min(2.0 * s.half()) })
    };
    Plan::new(As::Stairs, rise, does())
}

// ------------------------------------------------------------------ heights

/// The ceiling up or down: all of what is one ceiling with the one held. `turn`: about the edge across from a side instead.
fn height(x: &Pull, turn: Option<(&Piece, usize)>) -> Plan {
    let what = if turn.is_some() { As::Slope } else { As::Height };
    let high = in_room(&x.room.r, &x.grab.up).map_or(0.0, |up| dot(&x.by, &up));
    let does = || -> Result<Do, SohError> {
        if let Some(Space::Run(run)) = x.room.space() {
            return super::ways::higher(x, run, high);
        }
        let pieces = drawn(x)?;
        if high.abs() < 0.01 {
            return Ok(Do::Nothing);
        }
        if let Some((p, side)) = turn {
            let Ceiling::Slope(c) = &p.ceiling else { return refuse("a dome can't lean. Pull its ceiling up or down instead") };
            let d = depth(p, side).ok_or_else(|| no_such(x))?;
            return Ok(x.space(with_piece(pieces, Piece { ceiling: Ceiling::Slope(turned_up(c, &d, high)), ..p.clone() })?));
        }
        let of = x.grab.of.to_string();
        let id: Text = of.split('.').next().unwrap_or_default().into();
        let first = pieces.iter().position(|p| p.id == id).ok_or_else(|| no_such(x))?;
        let mut going = vec![first];
        let mut i = 0;
        while i < going.len() {
            let p = &pieces[going[i]];
            for (j, q) in pieces.iter().enumerate() {
                let one = |[a, b]: [Vec2; 2]| [a, b].iter().all(|c| (ceiling_at(p, c) - ceiling_at(q, c)).abs() < 0.05);
                if !going.contains(&j) && (0..p.outline.len()).any(|m| (0..q.outline.len()).any(|n| shared(p, m, q, n).is_some_and(one))) {
                    going.push(j);
                }
            }
            i += 1;
        }
        if going.len() == pieces.len() && x.room.which == Which::Seen {
            let moves = vec![SideMoved { room: x.room.key.clone().unwrap_or_else(|| "".into()), side: "ceiling".into(), by_ft: high }];
            with_sides(&x.room.r, &[(&"ceiling".into(), high)])?;
            return Ok(Do::Walls { moves, along: vec![] });
        }
        let mut next = pieces.to_vec();
        for j in going {
            match &mut next[j].ceiling {
                Ceiling::Slope(s) => s.z += high,
                Ceiling::Dome { z, .. } => *z += high,
            }
            let now = next[j].clone();
            // It stops under what is over it.
            for q in pieces.iter().filter(|q| q.id != now.id) {
                let c = crate::interior::moves::inner_point(&rough_outline(&now.outline));
                if outline_holds(&q.outline, &c) && floor_at(&q.floor, &c) >= ceiling_at(&pieces[j], &c) - 0.01 && floor_at(&q.floor, &c) < ceiling_at(&now, &c) + 0.1 {
                    return refuse("a floor is over it there, so the ceiling can't go up that far");
                }
            }
            next = with_piece(pieces, now.clone()).map(|_| next)?;
        }
        Ok(x.space(next))
    };
    Plan::new(what, high.abs(), does())
}

/// The floor up or down without moving the ceiling: all of what is one floor with the one held.
fn floor_height(x: &Pull) -> Plan {
    let high = in_room(&x.room.r, &x.grab.up).map_or(0.0, |up| dot(&x.by, &up));
    let does = || -> Result<Do, SohError> {
        if high.abs() < 0.01 {
            return Ok(Do::Nothing);
        }
        if let Some(Space::Run(run)) = x.room.space() {
            let height = run.height - high;
            if height < LEAST_FT {
                return refuse(format!("the hallway would be only {} high", long(height.max(0.0))));
            }
            let mut next = run.clone();
            next.start[2] += high;
            for leg in &mut next.legs {
                leg.to[2] += high;
            }
            next.height = height;
            return Ok(Do::Run { run: next, gravity: None });
        }
        let pieces = drawn(x)?;
        let of = x.grab.of.to_string();
        let id: Text = of.split('.').next().unwrap_or_default().into();
        let first = pieces.iter().position(|p| p.id == id).ok_or_else(|| no_such(x))?;
        let mut going = vec![first];
        let mut i = 0;
        while i < going.len() {
            let p = &pieces[going[i]];
            for (j, q) in pieces.iter().enumerate() {
                let one = |[a, b]: [Vec2; 2]| [a, b].iter().all(|c| (floor_at(&p.floor, c) - floor_at(&q.floor, c)).abs() < 0.05);
                if !going.contains(&j) && (0..p.outline.len()).any(|m| (0..q.outline.len()).any(|n| shared(p, m, q, n).is_some_and(one))) {
                    going.push(j);
                }
            }
            i += 1;
        }
        if going.len() == pieces.len() && x.room.which == Which::Seen {
            // SideOf::Floor's outward direction is down, so raising the floor by +high moves it by -high.
            let by_ft = -high;
            let moves = vec![SideMoved { room: x.room.key.clone().unwrap_or_else(|| "".into()), side: "floor".into(), by_ft }];
            with_sides(&x.room.r, &[(&"floor".into(), by_ft)])?;
            return Ok(Do::Walls { moves, along: vec![] });
        }
        let mut next = pieces.to_vec();
        for j in going {
            next[j].floor.z += high;
            let now = next[j].clone();
            for q in pieces.iter().filter(|q| q.id != now.id) {
                let c = crate::interior::moves::inner_point(&rough_outline(&now.outline));
                if outline_holds(&q.outline, &c) && ceiling_at(q, &c) <= floor_at(&pieces[j].floor, &c) + 0.01 && ceiling_at(q, &c) > floor_at(&now.floor, &c) - 0.1 {
                    return refuse("a ceiling is under it there, so the floor can't go down that far");
                }
            }
            next = with_piece(pieces, now).map(|_| next)?;
        }
        Ok(x.floors(next))
    };
    Plan::new(As::Height, high.abs(), does())
}

// ------------------------------------------------------------------ the whole room

fn floor(x: &Pull) -> Result<Plan, SohError> {
    if is_filled(&x.room.r) {
        // It goes where its hull part goes.
        return Ok(Plan::new(x.to.what.unwrap_or(As::Move), crate::vec3::length(&x.by), refuse(IN_MODEL)));
    }
    if x.to.what == Some(As::Height) {
        return Ok(floor_height(x));
    }
    if let (Some(w @ (As::Slope | As::Tiers | As::Stairs)), Some(Space::Pieces(pieces))) = (x.to.what, x.room.space()) {
        let id = x.grab.of.to_string();
        let p = pieces.iter().find(|p| id == format!("{}.floor", p.id)).ok_or_else(|| no_such(x))?;
        if w == As::Slope && steepness(p) > 1e-6 {
            // That is what it is.
            return Ok(Plan { others: vec![As::Stairs, As::Tiers], ..Plan::new(w, 0.0, Ok(Do::Nothing)) });
        }
        return Ok(if steepness(p) > 1e-6 { stepped(x, pieces, p, w) } else { Plan::new(w, 0.0, refuse("that floor is level. Slope it first by pulling an edge up or down")) });
    }
    // In the walls it is joined through it slides; a hallway on the other side stretches, so that holds nothing.
    if !matches!(x.to.what, None | Some(As::Move)) {
        return Ok(Plan::new(x.to.what.unwrap_or(As::Move), 0.0, refuse("a floor can't be made into that")));
    }
    let mut by = turned(&x.room.r.frame, &x.by);
    if let (Some(key), Some(e)) = (&x.room.key, &x.c.rooms) {
        let mut ways: Vec<Vec3> = vec![];
        for l in e.links.values().filter(|l| matches!(l.kind, RoomLinkKind::Door | RoomLinkKind::Opening | RoomLinkKind::Window) && l.gap.is_none() && !l.planned) {
            let rooms: Vec<(&Text, &Mat4)> = l.ends.iter().filter_map(|x| if let LinkEnd::Room { room, at, .. } = x { Some((room, at)) } else { None }).collect();
            let [(a, at), (b, _)] = rooms[..] else { continue };
            let other = if a == key { b } else if b == key { a } else { continue };
            let still = room_in(e, other).is_some_and(|r| !matches!(r.seen, Space::Run(_))) && !x.room.r.inside.contains(other) && !matches!(x.room.r.seen, Space::Run(_));
            if let (true, Some(r)) = (still, room_in(e, a)) {
                ways.push(apply_vector(&r.frame, &col(at, 2)));
            }
        }
        for n in ways {
            let off = dot(&by, &n);
            if off.abs() <= LEAVES_WALL_FT {
                by = add_scaled(&by, &n, -off);
            }
        }
    }
    let far = crate::vec3::length(&by);
    let does = if matches!(x.room.r.seen, Space::Hull { .. }) { refuse("the walls of this room are the hull's own inside, which would stay behind") } else if far < 1e-6 { Ok(Do::Nothing) } else { Ok(Do::Room(translation(&by))) };
    Ok(Plan::new(As::Move, far, does))
}

// ------------------------------------------------------------------ openings

fn rim(x: &Pull) -> Result<Plan, SohError> {
    let Some(Named::Rim { link, side }) = named_in(&x.grab.of) else { return Err(no_such(x)) };
    let Some(l) = x.c.rooms.as_ref().and_then(|e| e.links.get(&link)) else { return Err(no_such(x)) };
    let e = x.c.rooms.as_ref().ok_or_else(|| no_such(x))?;
    let place = match l.ends.first() {
        Some(LinkEnd::Room { room, at, .. }) => multiply(&room_in(e, room).ok_or_else(|| no_such(x))?.frame, at),
        Some(LinkEnd::Outside { at }) => *at,
        None => return Err(no_such(x)),
    };
    let by = turned(&x.room.r.frame, &x.by);
    // To the left of whoever looks out.
    let left = cross(&x.grab.up, &x.grab.out);
    let away = match side {
        RimSide::Top => x.grab.up,
        RimSide::Bottom => scale(&x.grab.up, -1.0),
        RimSide::Left => left,
        RimSide::Right => scale(&left, -1.0),
    };
    let along = if matches!(side, RimSide::Top | RimSide::Bottom) { left } else { x.grab.up };
    let (wider, slid) = (dot(&by, &away), dot(&by, &along));
    let patch = if wider.abs() >= slid.abs() {
        let d = [dot(&away, &col(&place, 0)), dot(&away, &col(&place, 1))];
        let t = |c: &Corner| c.at[0] * d[0] + c.at[1] * d[1];
        let most = l.outline.iter().map(t).fold(f64::NEG_INFINITY, f64::max);
        let mut outline = l.outline.clone();
        outline.iter_mut().filter(|c| t(c) > most - 0.01).for_each(|c| c.at = [c.at[0] + d[0] * wider, c.at[1] + d[1] * wider]);
        let ([a, b], turned) = (size_of(&outline), crate::vec3::area_twice(&rough_outline(&outline)) * crate::vec3::area_twice(&rough_outline(&l.outline)) <= 0.0);
        if turned || a < LEAST_FT || b < LEAST_FT {
            return Ok(Plan::new(As::Opening, wider.abs(), refuse("there would be no opening left")));
        }
        LinkPatch { outline: Some(Outline(outline)), ..LinkPatch::default() }
    } else {
        LinkPatch { at: Some(multiply(&translation(&scale(&along, slid)), &place)), ..LinkPatch::default() }
    };
    Ok(Plan::new(As::Opening, wider.abs().max(slid.abs()), Ok(Do::Joint { link, patch: Box::new(patch) })))
}

/// A floor before an opening, as wide as that and level with the floor behind it: a balcony of the room it is in, or a platform that stands there.
fn sill(x: &Pull) -> Result<Plan, SohError> {
    if !matches!(x.to.what, None | Some(As::Balcony | As::Platform)) {
        return rim(x);
    }
    let by = turned(&x.room.r.frame, &x.by);
    let deep = dot(&by, &x.grab.out);
    // Pulled down or aside it is the opening's foot, as in any other.
    if x.to.what.is_none() && deep.abs() < dot(&by, &x.grab.up).abs() {
        return rim(x);
    }
    let (b, joint) = before_opening(x)?;
    let host = Room { name: RoomRef::Key(b.host.clone()), key: Some(b.host.clone()), r: b.r.clone(), which: Which::Seen };
    let stands = || -> Result<bool, SohError> {
        let drawn = matches!(b.r.seen, Space::Pieces(_));
        Ok(!drawn || host.floats(x.d, &add_scaled(&b.places[1], &b.out, -1.0))? || bowed(&Walls::of(x.d, x.c, &b.r, true)?.between(&b.places, &b.up, &b.out, true), &b.up) > super::means::ROUND_FT)
    };
    let what = match x.to.what {
        Some(what) => what,
        None => if stands()? { As::Platform } else { As::Balcony },
    };
    Ok(if what == As::Balcony {
        Plan { others: vec![As::Platform], ..Plan::new(what, deep.abs(), balcony(x, deep)) }
    } else {
        let others = if balcony(x, deep).is_ok() { vec![As::Balcony] } else { vec![] };
        Plan { others, ..Plan::new(what, deep.abs(), platform(x, &b, deep, joint)) }
    })
}

/// The wall under the opening whose foot is held, in the room that it is pulled into, and the opening when somebody can go through it.
fn before_opening(x: &Pull) -> Result<(Back, Option<Text>), SohError> {
    let Some(Named::Rim { link, .. }) = named_in(&x.grab.of) else { return Err(no_such(x)) };
    let e = x.c.rooms.as_ref().ok_or_else(|| no_such(x))?;
    let l = e.links.get(&link).ok_or_else(|| no_such(x))?;
    // An opening's +z is into the first of its rooms.
    let into = |(i, end): (usize, &LinkEnd)| {
        let LinkEnd::Room { room, at, .. } = end else { return None };
        let r = room_in(e, room)?;
        let way = dot(&apply_vector(&r.frame, &col(at, 2)), &x.grab.out);
        ((if i == 0 { way } else { -way }) > 0.5).then_some((room.clone(), r))
    };
    let Some((host, r)) = l.ends.iter().enumerate().find_map(into) else { return refuse("there is no room on that side of the opening") };
    let line = x.grab.lines.first().filter(|l| l.len() >= 2).ok_or_else(|| no_such(x))?;
    let to = invert_affine(&r.frame)?;
    let (up, out) = (apply_vector(&to, &x.grab.up), scale(&apply_vector(&to, &x.grab.out), -1.0));
    let [mut a, mut b] = [line[0], line[line.len() - 1]].map(|p| apply_point(&to, &p));
    if dot(&sub(&b, &a), &cross(&up, &out)) < 0.0 {
        std::mem::swap(&mut a, &mut b);
    }
    let joint = (l.kind != RoomLinkKind::Window && l.gap.is_none()).then_some(link);
    Ok((Back { host, r, places: [a, crate::vec3::mid(&a, &b), b], out, up }, joint))
}

/// A ledge before an opening high in a straight wall of a drawn room.
fn balcony(x: &Pull, deep: f64) -> Result<Do, SohError> {
    let toward = x.grab.out;
    let Some(Named::Rim { link, .. }) = named_in(&x.grab.of) else { return Err(no_such(x)) };
    let e = x.c.rooms.as_ref().ok_or_else(|| no_such(x))?;
    let l = e.links.get(&link).ok_or_else(|| no_such(x))?;
    if deep < LEAST_FT {
        return refuse(format!("a balcony that is {} deep is too narrow. Pull it out farther", long(deep.max(0.0))));
    }
    let ends: Vec<Vec3> = [x.grab.stretch[0], x.grab.stretch[1]].iter().map(|t| add_scaled(&x.grab.at, &cross(&x.grab.up, &scale(&toward, 1.0)), *t)).collect();
    let line = x.grab.lines.first().filter(|l| l.len() >= 2).map_or(ends, |l| vec![l[0], l[l.len() - 1]]);
    // The room whose floor lies lower there.
    let mut below = None;
    for k in l.ends.iter().filter_map(|x| if let LinkEnd::Room { room, .. } = x { Some(room) } else { None }) {
        let Some(r) = room_in(e, k) else { continue };
        let mid = apply_point(&invert_affine(&r.frame)?, &add_scaled(&crate::vec3::mid(&line[0], &line[1]), &toward, 1.0));
        if floor_under(&r, &mid).is_some_and(|d| d > SILL_FT) {
            below = Some((k.clone(), r));
        }
    }
    let Some((key, r)) = below else { return refuse("the floor on the other side isn't lower, so there is no balcony to make") };
    let Space::Pieces(pieces) = &r.seen else { return refuse("the lower room is a hallway or a model, so no balcony can be drawn in it") };
    let to = invert_affine(&r.frame)?;
    let (a, b, way) = (apply_point(&to, &line[0]), apply_point(&to, &line[1]), apply_vector(&to, &toward));
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let z = a[2].max(b[2]);
    // The wall it stands off: the side that faces it, nearest to it, of a piece as high as it is there.
    let sides = pieces.iter().flat_map(|p| (0..p.outline.len()).map(move |i| (p, i)));
    let off = |p: &Piece, i: usize| side_ends(p, i).filter(|(_, _, o)| o[0] * way[0] + o[1] * way[1] < -0.99).map(|(c, _, o)| ((mid[0] - c[0]) * o[0] + (mid[1] - c[1]) * o[1]).abs());
    let inside = [mid[0] + way[0] * 1.0, mid[1] + way[1] * 1.0];
    let wall = sides.filter(|(p, _)| outline_holds(&p.outline, &inside) && floor_at(&p.floor, &inside) < z && ceiling_at(p, &inside) > z).filter_map(|(p, i)| Some((off(p, i)?, p, i))).min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, p, side)) = wall.filter(|w| w.0 < REACH_FT) else { return refuse("the wall under the opening isn't straight, so no balcony can be drawn there") };
    let [_, floor, ceiling, _] = heights(p);
    if ceiling - z < LEAST_FT || z - SLAB_FT - floor < LEAST_FT {
        return refuse("there is too little height for a balcony there");
    }
    let (c, d, out) = side_ends(p, side).ok_or_else(|| no_such(x))?;
    let len = hypot2(d[0] - c[0], d[1] - c[1]);
    let on = [(d[0] - c[0]) / len, (d[1] - c[1]) / len];
    let t = |q: &Vec3| ((q[0] - c[0]) * on[0] + (q[1] - c[1]) * on[1]).clamp(0.0, len);
    let (from, till) = (t(&a).min(t(&b)), t(&a).max(t(&b)));
    let at = |t: f64, k: f64| [c[0] + on[0] * t - out[0] * k, c[1] + on[1] * t - out[1] * k];
    let outline = [at(from, 0.0), at(till, 0.0), at(till, deep), at(from, deep)];
    if ![at(from + 0.05, deep), at(till - 0.05, deep), at((from + till) / 2.0, deep)].iter().all(|q| outline_holds(&p.outline, q)) {
        return refuse("the balcony would go through the wall across from it");
    }
    // The piece it hangs in goes round it, or the slab would be filled with that one's air.
    let mut round: Vec<Corner> = vec![];
    for (i, corner) in p.outline.iter().enumerate() {
        round.push(*corner);
        if i == side {
            round.extend(corners(&[at(from, 0.0), at(from, deep), at(till, deep), at(till, 0.0)]));
        }
    }
    let same = |a: &Corner, b: &Corner| hypot2(a.at[0] - b.at[0], a.at[1] - b.at[1]) < 0.02;
    round.dedup_by(|b, a| same(a, b));
    if round.len() > 1 && same(&round[0], &round[round.len() - 1]) {
        round.pop();
    }
    let mut slab = outline.to_vec();
    if crate::vec3::area_twice(&slab) < 0.0 {
        slab.reverse();
    }
    let mut names = Names::of(&r);
    let mut next: Vec<Piece> = pieces.iter().map(|q| if q.id == p.id { Piece { outline: round.clone(), ..p.clone() } } else { q.clone() }).collect();
    let flat = Slope { z, x: 0.0, y: 0.0 };
    next.push(Piece { id: names.next(), outline: corners(&slab), floor: p.floor, ceiling: Ceiling::Slope(Slope { z: z - SLAB_FT, ..flat }) });
    next.push(Piece { id: names.next(), outline: corners(&slab), floor: flat, ceiling: p.ceiling.clone() });
    Ok(Do::Space { room: Some(key), which: Which::Seen, space: Space::Pieces(next), frame: None, gravity: None })
}
