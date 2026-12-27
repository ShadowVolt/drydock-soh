// SPDX-License-Identifier: MIT
//! Pulls on rooms of pieces, on openings and on whole rooms: bay, hallway out of a wall, ledge, raised floor, wall, slope, landing, height, stairs, tiers, balcony, the rim of an opening, and the
//! room itself by its floor. Pieces are parted and joined in their own plan, in the room's frame, and sides.rs carries the names of the sides, so paint, joints and what
//! stands there stay where they were.
//!
//! A hallway's path has no pieces, so what is pulled out of its side is a room of its own that opens into it.

use super::grab::{floor_under, in_room, room_in, whole_wall, Room, SILL_FT};
use super::means::{Do, Plan, Pull};
use super::skin::{find_piece, met_from_inside, met_from_outside, piece_strip, shared, skin, slopes_from, Skin, Strip, UP};
use super::{named_in, As, Held, Named, RimSide, Which};
use crate::build::path_frames::{col, frame_of};
use crate::companion::{Ceiling, Companion, Corner, Leg, LinkEnd, Piece, RoomLinkKind, RoomRecord, Run, Slope, Space, Text};
use crate::format::errors::SohError;
use crate::interior::contents::side_ends;
use crate::interior::corridors::DrawnCorridor;
use crate::interior::extent::{grown, holds, refuse, room_bounds, rough_outline, turned};
use crate::interior::given::{Outline, RoomRef};
use crate::interior::links::LinkPatch;
use crate::interior::make::look_now;
use crate::interior::moves::{extended, halve, inner_point, parted, turned_over, with_sides, PieceMoved, SideMoved};
use crate::interior::openings::{size_of, upright};
use crate::interior::shape::{ceiling_at, floor_at, long, next_piece_id, outline_holds, pieces_of};
use crate::js::jsmath::hypot2;
use crate::model::mat4::{apply_point, apply_vector, invert_affine, multiply, translation, Mat4};
use crate::vec3::{add_scaled, cross, dot, scale, sub, Vec2, Vec3};

/// Less than this is no pull, and nothing is made that thin.
pub(super) const LEAST_FT: f64 = 0.5;
/// A hallway is no higher than this, however high the wall it comes out of; for a human, as the next.
const HALLWAY_HIGH_FT: f64 = 10.0;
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

fn planned(x: &Pull) -> Result<Plan, SohError> {
    match x.grab.held {
        Held::Wall | Held::Stretch => wall(x),
        Held::Floor => floor(x),
        Held::Ceiling => Ok(height(x, None)),
        Held::Edge | Held::Break => edge(x),
        Held::Rim => rim(x),
        Held::Sill => balcony(x),
        Held::End | Held::Post | Held::Middle => super::ways::plan(x),
    }
}

/// The pieces of the space that is held.
fn drawn<'a>(x: &'a Pull) -> Result<&'a [Piece], SohError> {
    match x.room.space() {
        Some(Space::Pieces(p)) => Ok(p),
        Some(Space::Run(_)) => refuse("a hallway has no floors of its own to shape: pull its end, its middle or its walls"),
        _ => refuse("the walls of this room are a model, so they can't be pulled. Shape the model, or move the room by its floor"),
    }
}

fn no_such(x: &Pull) -> SohError {
    SohError::new(format!("the room has no {} by that name any more. Point at it again. Nothing was changed.", x.grab.held.name()))
}

// ------------------------------------------------------------------ out of a wall, and into it

fn wall(x: &Pull) -> Result<Plan, SohError> {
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
    let by_itself = if x.grab.whole { As::Wall } else if far < 0.0 { if low { As::Raised } else { As::Ledge } } else if far > wide { As::Hallway } else { As::Bay };
    let what = x.to.what.unwrap_or(by_itself);
    let could = |l: &[As], but: As| l.iter().copied().filter(|w| *w != but).collect::<Vec<_>>();
    let out = [As::Bay, As::Hallway, As::Room];
    match what {
        As::Wall => Ok(Plan::new(As::Wall, far.abs(), push_wall(x, far))),
        As::Ledge => Ok(Plan { others: if low { vec![As::Raised] } else { vec![] }, ..Plan::new(As::Ledge, far.abs(), ledge(x, &s, -far)) }),
        As::Raised => {
            let high = dot(&sub(&mid.head, &mid.foot), &mid.up);
            Ok(Plan { others: if high >= 2.0 * LEAST_FT + SLAB_FT { vec![As::Ledge] } else { vec![] }, ..Plan::new(As::Raised, far.abs(), raise_floor(x, &s, [from, to], -far)) })
        }
        As::Platform => Ok(Plan::new(As::Platform, far.abs(), refuse("a platform out of a wall isn't built yet"))),
        As::Bay | As::Hallway | As::Room => {
            let near = if far >= LEAST_FT { beyond(x, &s, [from, to], far)? } else { None };
            // Pulled through to another room, it is the way there.
            let what = if x.to.what.is_none() && near.is_some() { As::Hallway } else { what };
            let others = could(&out, what);
            if far < LEAST_FT {
                return Ok(Plan { others, ..Plan::new(what, far.max(0.0), refuse(format!("that is only {} deep. Pull it out farther", long(far.max(0.0))))) });
            }
            if wide < LEAST_FT {
                return Ok(Plan { others, ..Plan::new(what, far, refuse("there is no free wall to pull out there")) });
            }
            if what == As::Hallway {
                let (does, feet) = match &near {
                    Some((k, d)) if *d < crate::interior::runs::LEAST_LEG_FT => (open_through(x, &s, [from, to], k, *d), *d),
                    Some((_, d)) => (hallway(x, &s, [from, to], *d), *d),
                    None => (hallway(x, &s, [from, to], far), far),
                };
                return Ok(Plan { others, joins: near.map(|n| n.0), ..Plan::new(what, feet, does) });
            }
            if let Some((k, d)) = near {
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

/// The first room that something as wide as this stretch meets on its way out, and how far off its wall is. The room's own bays and those that stand in it don't count.
fn beyond(x: &Pull, s: &Strip, [from, to]: Vec2, far: f64) -> Result<Option<(Text, f64)>, SohError> {
    let mid = s.on((from + to) / 2.0);
    let high = (dot(&sub(&mid.head, &mid.foot), &mid.up) / 2.0).min(3.0);
    let places: Vec<Vec3> = [from + 0.1, (from + to) / 2.0, to - 0.1].iter().map(|t| add_scaled(&s.on(*t).foot, &mid.up, high)).collect();
    first_met(x, &places, &mid.out, far)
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
        if !room_bounds(Some(x.d), r).is_some_and(|b| crate::interior::extent::meets(&grown(&b, 0.1), &line)) {
            continue;
        }
        let (walls, to) = (skin(r, Which::Seen)?, invert_affine(&r.frame)?);
        for p in &ship {
            if let Some(t) = met_from_outside(&walls, &apply_point(&to, p), &apply_vector(&to, &on), far) {
                if best.as_ref().is_none_or(|b| t < b.1) {
                    best = Some((k.clone(), t.max(0.0)));
                }
            }
        }
    }
    Ok(best)
}

/// Where a way out of a stretch of wall begins: the middle of its foot, no lower than the floor anywhere along it, and how high the wall is over that.
fn mouth(s: &Strip, [from, to]: Vec2) -> (Vec3, f64) {
    let mid = s.on((from + to) / 2.0);
    let along: Vec<_> = (0..=8).map(|k| s.on(from + (to - from) * f64::from(k) / 8.0)).collect();
    let z = |p: &Vec3| dot(&sub(p, &mid.foot), &mid.up);
    let foot = along.iter().map(|o| z(&o.foot)).fold(0.0, f64::max);
    let head = along.iter().map(|o| z(&o.head)).fold(f64::INFINITY, f64::min);
    (add_scaled(&mid.foot, &mid.up, foot), head - foot)
}

/// How a room made from this one looks: as this one does.
fn like(x: &Pull, run: Run, frame: Mat4) -> DrawnCorridor {
    let r = &x.room.r;
    let plain = look_now(x.d, &r.extra, &r.parts).is_some_and(|l| l.plain);
    // One that was found shows nothing of Drydock's, and what is pulled out of it has walls all the same.
    let surfaces = x.room.key.as_ref().map(|_| r.surfaces).filter(|s| s.floor || s.walls || s.ceiling || !r.parts.iter().any(|p| p.users));
    DrawnCorridor { run, frame: Some(frame), name: Some("Hallway".into()), surfaces, own_pictures: None, flat_color: Some(plain), light: r.light.first().map(|l| l.light), walled: x.to.walled }
}

/// A straight way out of the room of a length, in the ship.
fn hallway(x: &Pull, s: &Strip, at: Vec2, far: f64) -> Result<Do, SohError> {
    let mid = s.on((at[0] + at[1]) / 2.0);
    let (foot, high) = mouth(s, at);
    let height = high.min(HALLWAY_HIGH_FT * crate::interior::players::largest(x.c));
    if height < LEAST_FT {
        return refuse("the wall is too low there for a hallway");
    }
    let leg = Leg { id: "l1".into(), to: [far, 0.0, 0.0], bulge: None, jog: false, facing: None, roll: None };
    let run = Run { start: [0.0; 3], legs: vec![leg], closed: false, width: at[1] - at[0], height, down: None, shape: None };
    let frame = multiply(&x.room.r.frame, &frame_of(&foot, &mid.out, &cross(&mid.up, &mid.out), &mid.up));
    Ok(Do::Hall(Box::new(like(x, run, frame))))
}

/// The plane of an opening in a wall, its +z into the room it is in.
fn doorway(x: &Pull, foot: &Vec3, out: &Vec3, up: &Vec3) -> Mat4 {
    let z = scale(out, -1.0);
    multiply(&x.room.r.frame, &frame_of(foot, &cross(up, &z), up, &z))
}

/// Two rooms wall to wall: there is nothing between them for a hallway, so the wall opens.
fn open_through(x: &Pull, s: &Strip, at: Vec2, to: &Text, far: f64) -> Result<Do, SohError> {
    let mid = s.on((at[0] + at[1]) / 2.0);
    let (foot, high) = mouth(s, at);
    let place = doorway(x, &add_scaled(&foot, &mid.out, far / 2.0), &mid.out, &mid.up);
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

fn ledge(x: &Pull, s: &Strip, deep: f64) -> Result<Do, SohError> {
    let pieces = drawn(x)?;
    let (p, _) = find_piece(pieces, &x.grab.of).ok_or_else(|| no_such(x))?;
    if deep < LEAST_FT {
        return refuse(format!("a ledge that is {} deep is too narrow. Pull it in farther", long(deep.max(0.0))));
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
    let on = s.on(0.0);
    let out = two(&on.out);
    let mut names = Names::of(&x.room.r);
    let [bows_in, _] = s.bow([-s.half(), s.half()]);
    let at = [on.foot[0] - out[0] * (deep + bows_in), on.foot[1] - out[1] * (deep + bows_in)];
    let (outer, rest) = part(p, &at, &out, &mut names)?;
    let flat = Slope { z, x: 0.0, y: 0.0 };
    let mut next: Vec<Piece> = pieces.iter().filter(|q| q.id != p.id).cloned().collect();
    next.extend(rest);
    for q in outer {
        next.push(Piece { id: names.next(), ceiling: Ceiling::Slope(Slope { z: z - SLAB_FT, ..flat }), ..q.clone() });
        next.push(Piece { id: names.next(), floor: flat, ..q });
    }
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
    let (a, b, mid) = (s.on(from), s.on(to), s.on((from + to) / 2.0));
    let foot = mid.foot[2];
    let mut z = taken_at(x)?[2];
    let beside = pieces.iter().filter(|q| steepness(q) == 0.0).map(|q| q.floor.z).filter(|h| (h - z).abs() < SAME_RAISED_FT && *h > foot + LEAST_FT);
    if let Some(h) = beside.min_by(|a, b| (a - z).abs().total_cmp(&(b - z).abs())) {
        z = h;
    }
    if z - foot < LEAST_FT + 1e-6 {
        return refuse(format!("a raised floor there would be only {} high. Take the wall higher up", long((z - foot).max(0.0))));
    }
    let out = two(&cross(&crate::vec3::unit_square_to(&sub(&b.foot, &a.foot), &UP), &UP));
    let way = [-out[1], out[0]];
    let off = |q: &Vec2| (q[0] - a.foot[0]) * out[0] + (q[1] - a.foot[1]) * out[1];
    let at = |q: &Vec3, along: f64, outward: f64| [q[0] + way[0] * along + out[0] * outward, q[1] + way[1] * along + out[1] * outward];
    let [_, bows_out] = s.bow([from, to]);
    // A round wall is as deep as it is in the middle. A hair past the wall, and past a corner, nothing thin is left there.
    let (front, back) = (off(&two(&mid.foot)) - deep, bows_out + 0.05);
    let past = |q: &Vec3, side: f64| if outline_holds(&p.outline, &at(q, side * 0.03, -0.05)) { 0.0 } else { side * 0.05 };
    let (l, r) = (past(&a.foot, -1.0), past(&b.foot, 1.0));
    let mut region = vec![at(&a.foot, l, front), at(&b.foot, r, front), at(&b.foot, r, back), at(&a.foot, l, back)];
    if crate::vec3::area_twice(&region) < 0.0 {
        region.reverse();
    }
    let before = |k: f64| at(&a.foot, (to - from) * k, front - 0.05);
    if ![0.1, 0.5, 0.9].iter().any(|k| pieces.iter().any(|q| outline_holds(&q.outline, &before(*k)))) {
        return refuse("the raised floor would go through the wall across from it");
    }
    let mut names = Names::of(&x.room.r);
    let (mut next, mut any) = (vec![], false);
    for q in pieces {
        // What opens off the wall lies beyond it, and what is over the raised floor or far under it stays.
        let beyond = q.id != p.id && off(&inner_point(&rough_outline(&q.outline))) > bows_out;
        let cut = if beyond { None } else { Some(parted(std::slice::from_ref(q), &region)?) };
        let stays = |c: &Piece| { let [_, floor, ceiling, _] = heights(c); floor > z - 0.01 || ceiling < z + 0.01 || floor < z - ledge_clear(x.c) };
        let Some(cut) = cut.filter(|c| !c.left.is_empty() && !c.left.iter().any(stays)) else {
            next.push(q.clone());
            continue;
        };
        any = true;
        if let Some(c) = cut.left.iter().map(|c| heights(c)[2]).reduce(f64::min).filter(|c| c - z < LEAST_FT) {
            return refuse(format!("there would be only {} over the raised floor. Take the wall lower down", long((c - z).max(0.0))));
        }
        let raised = cut.left.into_iter().map(|c| Piece { floor: Slope { z, x: 0.0, y: 0.0 }, ..c });
        next.extend(cut.right.into_iter().chain(raised).enumerate().map(|(i, c)| Piece { id: if i == 0 { q.id.clone() } else { names.next() }, ..c }));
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
        for (r, k) in behind(x, &room, &walls)? {
            todo.push((r, k, -by_ft));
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

/// A ledge before an opening high in a wall, as wide as that and level with the floor behind it.
fn balcony(x: &Pull) -> Result<Plan, SohError> {
    if !matches!(x.to.what, None | Some(As::Balcony)) {
        return rim(x);
    }
    let toward = x.grab.out;
    let by = turned(&x.room.r.frame, &x.by);
    let deep = dot(&by, &toward);
    // Pulled down or aside it is the opening's foot, as in any other.
    if x.to.what.is_none() && deep.abs() < dot(&by, &x.grab.up).abs() {
        return rim(x);
    }
    let does = || -> Result<Do, SohError> {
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
    };
    Ok(Plan::new(As::Balcony, deep.abs(), does()))
}
