// SPDX-License-Identifier: MIT
//! What goes along when a pull gives a room's floor another place: what stands in the room, when it is bent or twisted or its floor slopes or lies higher, and the openings that
//! stand on a floor that was raised.
//!
//! - **A thing keeps its place along the floor:** on a path the share of its leg and how far off the middle, on a drawn floor the place in plan. Its height over the floor stays too.
//! - **It stands by the down there** (arrange.rs `up_at`), which on a round floor is that of the walked part it is in. The highest of the floor under it is as far under it as it was,
//!   so that no corner of it goes into a slope.
//! - **What hangs stays with the ceiling** where only the floor goes: a thing nearer to the ceiling than to the floor.
//! - It is carried after the room is made, since only then is it known which way is down, and what is laid around it is laid again.

use super::grab::Room;
use super::means::Do;
use super::{turn_down, ways, As, Grab, Held, PullTo, Which};
use crate::build::path_frames::col;
use crate::companion::{Corner, LinkEnd, Piece, RoomLinkKind, RoomRecord, Run, Space, Text};
use crate::companion::drop::link_part_ids;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::rasterise::Tri;
use crate::interior::arrange::{carry_sets, hand_over, points_of, room_sides, up_at, whole_set};
use crate::interior::contact::{axes, least_turn, turn_from};
use crate::interior::contents::{own_parts, owners, room_contents};
use crate::interior::corridors::{end_place, is_steep};
use crate::interior::extent::{middle_of, part_bounds, turned};
use crate::interior::follow::{attached_go_along, end_of, follow, plan_shift, share_by, side_doors, EndMoved, FollowPlan, Shift, Stretch};
use crate::interior::given::{Outline, RoomRef};
use crate::interior::joint_floors::{carried, floor_by_game, lifted};
use crate::interior::links::{LinkPatch, SetRoomLink};
use crate::interior::make::{remake, Remake};
use crate::interior::moves::outside_note;
use crate::interior::openings::Opening;
use crate::interior::runs::{check_run, leg_place, run_length, run_place, RunEnd};
use crate::interior::shape::{ceiling_at, floor_at, heights_at, outline_holds, pieces_of};
use crate::interior::work::Work;
use crate::js::jsmath::hypot2;
use crate::model::edit::State;
use crate::model::mat4::{apply_point, identity, invert_affine, multiply, translation, Mat4};
use crate::vec3::{add, add_scaled, box_of, cross, distance, dot, length, scale, sub, Vec2, Vec3};
use std::collections::HashSet;

/// A thing's foot may be this far under the floor it stands on, or an opening's foot off it.
const ON_FLOOR_FT: f64 = 0.5;
/// What would go less far than this stays, bytes and all.
const STILL_FT: f64 = 1e-4;
/// How steep a side may be and still be a floor: the cosine to the up there.
const FLOOR: f64 = 0.5;
/// An opening is made lower to fit under a ceiling, but no lower than this.
const LEAST_OPENING_FT: f64 = 2.0;

// ------------------------------------------------------------------ what stands there

enum How {
    /// By a path. `share`: each leg is bent as a whole, so a place keeps its share of it; else the path goes on or rises at an end, and a place stays where it is in plan.
    Path { run: Run, share: bool },
    /// By the floor under it.
    Floor,
}

/// What stands in a room before a pull.
pub(super) struct Standing {
    before: State,
    sets: Vec<Vec<PartId>>,
    how: How,
}

fn floor_goes(does: &Do) -> bool {
    match does {
        Do::Space { room: None, which: Which::Seen, .. } | Do::Floors(_) | Do::Run { .. } => true,
        Do::Many(all) => all.iter().any(floor_goes),
        Do::Legs { .. } => true,
        _ => false,
    }
}

/// What stands in the room, when this pull gives its floor another place. None when nothing does, or the pull leaves the floor where it is.
pub(super) fn standing(w: &Work, room: &Text, grab: &Grab, to: &PullTo, does: &Do) -> Result<Option<Standing>, SohError> {
    if !floor_goes(does) {
        return Ok(None);
    }
    let r = w.room(room)?;
    let how = if matches!(grab.held, Held::Middle | Held::End) {
        let now = Room { name: RoomRef::Key(room.clone()), key: Some(room.clone()), r: r.clone(), which: Which::Seen };
        let Some(run) = now.run() else { return Ok(None) };
        How::Path { run, share: grab.held == Held::Middle || to.what == Some(As::Twist) || to.what.is_none() && to.turn_deg.is_some() }
    } else if matches!(r.seen, Space::Pieces(_)) {
        How::Floor
    } else {
        // A hallway made wider or higher.
        return Ok(None);
    };
    things(w, room, how)
}

fn things(w: &Work, room: &Text, how: How) -> Result<Option<Standing>, SohError> {
    let (d, c, r) = (w.design(), w.companion(), w.room(room)?);
    let own: HashSet<PartId> = own_parts(&r).into_iter().chain(w.rooms().links.values().flat_map(|l| link_part_ids(l).collect::<Vec<_>>())).collect();
    let mut sets: Vec<Vec<PartId>> = vec![];
    for b in room_contents(d, c, room)?.into_iter().filter(|b| !own.contains(&b.part)) {
        if sets.iter().any(|s| s.contains(&b.part)) {
            continue;
        }
        // A prop with a part that is the room's own can't go whole, and its other parts go by themselves.
        let set = whole_set(d, c, &[b.part]).unwrap_or_else(|_| vec![b.part]);
        let (joined, apart): (Vec<_>, Vec<_>) = sets.into_iter().partition(|s| s.iter().any(|x| set.contains(x)));
        sets = apart;
        let mut set: Vec<PartId> = joined.into_iter().flatten().chain(set).collect();
        set.sort_unstable();
        set.dedup();
        sets.push(set);
    }
    Ok((!sets.is_empty()).then(|| Standing { before: w.state(), sets, how }))
}

/// Takes what stood in the room to its places on the floor as it is now.
pub(super) fn carry(w: &mut Work, room: &Text, stood: Standing) -> Result<(), SohError> {
    let Standing { before, sets, how } = stood;
    let now = w.state();
    let was = before.companion().rooms.clone().unwrap_or_default();
    let Some(old) = was.rooms.get(room).cloned() else { return Ok(()) };
    let new: Vec<Text> = w.rooms().rooms.iter().map(|x| x.0).filter(|k| was.rooms.get(k).is_none()).cloned().collect();
    // What is attached to a wall went with it already.
    let went = |id: &PartId| match (before.design().parts.held(*id).and_then(|p| part_bounds(p)), now.design().parts.held(*id).and_then(|p| part_bounds(p))) {
        (Some(a), Some(b)) => distance(&a.min, &b.min).max(distance(&a.max, &b.max)) > STILL_FT,
        (None, None) => false,
        _ => true,
    };
    let mut moves: Vec<(Vec<PartId>, Mat4)> = vec![];
    let mut elsewhere: Vec<(Vec<PartId>, Text)> = vec![];
    let floors = if matches!(how, How::Floor) { Some([tris_of(&old)?, tris_of(&*w.room(room)?)?]) } else { None };
    for set in sets {
        // What stands by a leg that is a hallway of its own went with that one.
        let there = set.iter().any(went);
        if there && new.is_empty() {
            continue;
        }
        let points = points_of(before.design(), &set)?;
        if points.is_empty() {
            continue;
        }
        let found = match (&how, &floors) {
            (How::Path { run, share }, _) => on_path(&before, &now, room, &new, &old, run, *share, &points)?,
            (How::Floor, Some([a, b])) => on_floor(&before, &now, room, [a, b], &points)?.map(|m| (m, room.clone())),
            _ => None,
        };
        let Some((m, to)) = found else { continue };
        if to != *room {
            elsewhere.push((set.clone(), to));
        }
        if !there && points.iter().any(|p| distance(&apply_point(&m, p), p) > STILL_FT) {
            moves.push((set, m));
        }
    }
    let went = carry_sets(w, &now, &moves)?;
    if !elsewhere.is_empty() {
        let had = owners(before.design(), before.companion())?;
        for (set, to) in &elsewhere {
            let at = box_of(&points_of(w.design(), set)?).map_or([0.0; 3], |b| middle_of(&b));
            hand_over(w, &had, &now, set, to, &at)?;
        }
    }
    if went || !elsewhere.is_empty() {
        // What was laid around these things is laid again.
        let mut rooms = vec![room.clone()];
        elsewhere.into_iter().for_each(|(_, k)| if !rooms.contains(&k) { rooms.push(k) });
        remake(w, &Remake { rooms: rooms.clone(), quiet: rooms, ..Remake::default() })?;
    }
    // Parts of the path that are rooms of their own have what stood there.
    if new.is_empty() { outside_note(w, &before, room) } else { Ok(()) }
}

/// A thing where it stood: the middle of what it takes up, and the corners of its base from that middle.
struct Thing {
    mid: Vec3,
    /// Two ways square to the up there, and it.
    axes: [Vec3; 3],
    feet: Vec<Vec3>,
    /// How far its lowest and its highest point are from its middle.
    under: f64,
    over: f64,
}

impl Thing {
    fn new(points: &[Vec3], up: &Vec3, x: &Vec3) -> Thing {
        let e = axes(up, x);
        let l: Vec<Vec3> = points.iter().map(|p| e.map(|a| dot(&a, p))).collect();
        let (lo, hi) = (0..3).map(|k| l.iter().map(|p| p[k]).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)))).fold((vec![], vec![]), |(mut a, mut b), (x, y)| { a.push(x); b.push(y); (a, b) });
        let half: Vec3 = std::array::from_fn(|k| (hi[k] - lo[k]) / 2.0);
        let mid = (0..3).fold([0.0; 3], |p, k| add_scaled(&p, &e[k], lo[k] + half[k]));
        let feet = [[0.0, 0.0], [-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].iter().map(|s| add(&scale(&e[0], s[0] * half[0]), &scale(&e[1], s[1] * half[1]))).collect();
        Thing { mid, axes: e, feet, under: half[2], over: half[2] }
    }

    /// The move that turns it by `turn` and puts its middle over `foot`, as high over the floor as it was. `was` and `now`: how far a place is over the floor, along the up there.
    fn put(&self, turn: &Mat4, foot: &Vec3, up: &Vec3, was: &dyn Fn(&Vec3) -> Result<f64, SohError>, now: &dyn Fn(&Vec3) -> Result<f64, SohError>) -> Result<Mat4, SohError> {
        // Over the highest of the floor under it.
        let least = |mid: &Vec3, turn: &Mat4, over: &dyn Fn(&Vec3) -> Result<f64, SohError>| -> Result<f64, SohError> {
            self.feet.iter().try_fold(f64::INFINITY, |a, f| Ok(a.min(over(&add(mid, &turned(turn, f)))?)))
        };
        let had = least(&self.mid, &identity(), was)?;
        let first = add_scaled(foot, up, had);
        let to = add_scaled(&first, up, had - least(&first, turn, now)?);
        let on = sub(&to, &turned(turn, &self.mid));
        let mut m = *turn;
        (0..3).for_each(|k| m[4 * k + 3] = on[k]);
        Ok(m)
    }
}

/// How far a place is over a plane along an up.
fn over_plane(p: &Vec3, on: &Vec3, n: &Vec3, up: &Vec3) -> f64 {
    let lean = dot(up, n);
    dot(&sub(p, on), n) / if lean > 0.2 { lean } else { 1.0 }
}

// ------------------------------------------------------------------ along a path

/// A path as it lies in the ship.
pub(super) struct Way<'a> {
    run: &'a Run,
    frame: Mat4,
    back: Mat4,
}

impl<'a> Way<'a> {
    pub fn new(run: &'a Run, frame: &Mat4) -> Result<Way<'a>, SohError> {
        Ok(Way { run, frame: *frame, back: invert_affine(frame)? })
    }

    fn at(&self, leg: &Text, t: f64) -> Result<Mat4, SohError> {
        Ok(multiply(&self.frame, &leg_place(self.run, leg, t)?.frame))
    }

    /// The leg whose middle line is the least off, and where on it.
    fn nearest(&self, far: &dyn Fn(&Vec3) -> f64) -> Result<Option<(Text, f64)>, SohError> {
        let mut best: Option<(f64, Text, f64)> = None;
        for l in &self.run.legs {
            let t = share_by(self.run, &l.id, far)?;
            let off = far(&col(&leg_place(self.run, &l.id, t)?.frame, 3));
            if best.as_ref().is_none_or(|b| off < b.0 - 1e-9) {
                best = Some((off, l.id.clone(), t));
            }
        }
        Ok(best.map(|b| (b.1, b.2)))
    }

    /// The section a place in the ship is in.
    pub fn section(&self, p: &Vec3) -> Result<Option<(Text, f64)>, SohError> {
        let q = apply_point(&self.back, p);
        self.nearest(&|o| distance(o, &q))
    }

    fn over(&self, p: &Vec3, up: &Vec3) -> Result<f64, SohError> {
        let Some((leg, t)) = self.section(p)? else { return Ok(0.0) };
        let f = self.at(&leg, t)?;
        Ok(over_plane(p, &col(&f, 3), &col(&f, 2), up))
    }
}

/// The way on at a place of a path, square to the up there.
fn way_on(f: &Mat4, up: &Vec3) -> Vec3 {
    let x = cross(&col(f, 1), up);
    if length(&x) > 0.1 { x } else { col(f, 0) }
}

#[allow(clippy::too_many_arguments)]
fn on_path(before: &State, now: &State, room: &Text, new: &[Text], old: &RoomRecord, run: &Run, share: bool, points: &[Vec3]) -> Result<Option<(Mat4, Text)>, SohError> {
    let was = Way::new(run, &old.frame)?;
    let Some(rough) = box_of(points).map(|b| middle_of(&b)) else { return Ok(None) };
    let Some((leg, t)) = was.section(&rough)? else { return Ok(None) };
    let f = was.at(&leg, t)?;
    let on = |p: &Vec3, f: &Mat4, up: &Vec3| add_scaled(p, up, -over_plane(p, &col(f, 3), &col(f, 2), up));
    let up = up_at(before.design(), before.companion(), Some(room), &add_scaled(&on(&rough, &f, &col(&f, 2)), &col(&f, 2), 0.5))?;
    let x = Thing::new(points, &up, &way_on(&f, &up));
    // The section its foot is in: another than its middle's where it stands upright on a slope.
    let Some((leg, t)) = was.section(&on(&x.mid, &f, &up))? else { return Ok(None) };
    let f = was.at(&leg, t)?;
    let foot = on(&x.mid, &f, &up);
    let off = sub(&foot, &col(&f, 3));
    let (ahead, aside) = (dot(&off, &col(&f, 0)), dot(&off, &col(&f, 1)));

    let Some(e) = &now.companion().rooms else { return Ok(None) };
    // Legs that became hallways of their own kept their names.
    let has = |k: &Text| e.rooms.get(k).filter(|r| matches!(&r.seen, Space::Run(n) if run.legs.len() == 1 || !share || n.legs.iter().any(|l| l.id == leg)));
    let Some((key, r)) = std::iter::once(room).chain(new).find_map(|k| has(k).map(|r| (k, r))) else { return Ok(None) };
    let Space::Run(next) = &r.seen else { return Ok(None) };
    let there = Way::new(next, &r.frame)?;
    let g = if !share {
        let q = apply_point(&there.back, &col(&f, 3));
        let level = |o: &Vec3| hypot2(o[0] - q[0], o[1] - q[1]);
        // Which leg is told with a little of the height, or a spiral's turns would be one.
        let Some((leg, t)) = there.nearest(&|o| hypot2(level(o), 0.1 * (o[2] - q[2])))? else { return Ok(None) };
        let upright = level(&col(&leg_place(next, &leg, 0.0)?.frame, 3)) - level(&col(&leg_place(next, &leg, 1.0)?.frame, 3));
        let t = if upright.abs() < 1e-6 { t } else { share_by(next, &leg, &level)? };
        there.at(&leg, t)?
    } else if run.legs.len() == 1 {
        // One leg that closed to a ring is two.
        multiply(&r.frame, &run_place(next, t * run_length(next))?.frame)
    } else {
        there.at(&leg, t)?
    };
    let to = add_scaled(&add_scaled(&col(&g, 3), &col(&g, 0), ahead), &col(&g, 1), aside);
    let up_there = up_at(now.design(), now.companion(), Some(key), &add_scaled(&to, &col(&g, 2), 0.5))?;
    let turn = turn_from(&x.axes, &axes(&up_there, &way_on(&g, &up_there)));
    let m = x.put(&turn, &to, &up_there, &|p| was.over(p, &up), &|p| there.over(p, &up_there))?;
    Ok(Some((m, key.clone())))
}

// ------------------------------------------------------------------ on a drawn floor

fn tris_of(r: &RoomRecord) -> Result<Vec<Tri>, SohError> {
    Ok(room_sides(r)?.into_iter().flat_map(|s| s.tris).collect())
}

/// Where a line along `up` through a place meets sides of a room: how far under the place, and which way the side faces there, into the room.
fn met(tris: &[Tri], p: &Vec3, up: &Vec3) -> Vec<(f64, Vec3)> {
    let mut out = vec![];
    for t in tris {
        let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
        let l = length(&n);
        if l < 1e-9 {
            continue;
        }
        let n = scale(&n, 1.0 / l);
        let lean = dot(up, &n);
        if lean.abs() < FLOOR {
            continue;
        }
        let far = dot(&sub(p, &t[0]), &n) / lean;
        let at = add_scaled(p, up, -far);
        // On its border counts, or a line through a seam would miss both.
        if (0..3).all(|k| dot(&n, &cross(&sub(&t[(k + 1) % 3], &t[k]), &sub(&at, &t[k]))) >= -1e-9 * (1.0 + l)) {
            out.push((far, n));
        }
    }
    out
}

fn on_floor(before: &State, now: &State, room: &Text, [was, is]: [&[Tri]; 2], points: &[Vec3]) -> Result<Option<Mat4>, SohError> {
    let Some(rough) = box_of(points).map(|b| middle_of(&b)) else { return Ok(None) };
    let up = up_at(before.design(), before.companion(), Some(room), &rough)?;
    let x = Thing::new(points, &up, &crate::vec3::unit_across(&up));
    let sides = met(was, &x.mid, &up);
    let floor = sides.iter().filter(|s| dot(&s.1, &up) > 0.0 && s.0 > x.under - ON_FLOOR_FT).min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((far, n)) = floor else { return Ok(None) };
    let ceiling = sides.iter().filter(|s| dot(&s.1, &up) < 0.0 && s.0 < 0.0).map(|s| -s.0 - x.over).fold(f64::INFINITY, f64::min);
    if far - x.under > ceiling.max(0.0) {
        return Ok(None);
    }
    let there = met(is, &x.mid, &up);
    let Some((next, m)) = there.iter().filter(|s| dot(&s.1, &up) > 0.0).min_by(|a, b| (a.0 - far).abs().total_cmp(&(b.0 - far).abs())) else { return Ok(None) };
    let (foot, to) = (add_scaled(&x.mid, &up, -far), add_scaled(&x.mid, &up, -next));
    let up_there = up_at(now.design(), now.companion(), Some(room), &add_scaled(&to, m, 0.5))?;
    let turn = least_turn(&up, &up_there);
    Ok(Some(x.put(&turn, &to, &up_there, &|p| Ok(over_plane(p, &foot, n, &up)), &|p| Ok(over_plane(p, &to, m, &up_there)))?))
}

// ------------------------------------------------------------------ openings on a floor that goes up or down

/// Takes the openings in a room's walls along with a part of its floor, as joint_floors.rs does with a whole one: a door and an opening keep their height over it, a window goes up out of one that
/// came over its foot. `up`: those that go up, before the floor does, while the wall they go to is there; else those that go down, after it. A hallway goes to its opening's new place and slopes; with
/// any other room the opening moves for both, by the higher one of the two floors, and is made lower where a ceiling is in its way.
pub(super) fn joints(w: &mut Work, room: &Text, was: &[Piece], now: &[Piece], up: bool) -> Result<(), SohError> {
    let keys: Vec<Text> = w.rooms().links.iter().map(|x| x.0.clone()).collect();
    for link in keys {
        let (l, r, e) = (w.link(&link)?, w.room(room)?, w.rooms());
        if l.planned || l.gap.is_some() || !matches!(l.kind, RoomLinkKind::Door | RoomLinkKind::Opening | RoomLinkKind::Window) {
            continue;
        }
        let of = |x: &LinkEnd| if let LinkEnd::Room { room, .. } = x { Some(room.clone()) } else { None };
        let Some(i) = l.ends.iter().position(|x| of(x).as_ref() == Some(room)) else { continue };
        let other = l.ends.iter().enumerate().find(|x| x.0 != i).map(|x| x.1);
        if other.and_then(of).as_ref() == Some(room) {
            continue;
        }
        let place = match l.ends.first() {
            Some(LinkEnd::Room { room, at, .. }) => multiply(&w.room(room)?.frame, at),
            Some(LinkEnd::Outside { at }) => *at,
            None => continue,
        };
        // Its rim in the room's frame.
        let at = multiply(&invert_affine(&r.frame)?, &place);
        let n = col(&at, 2);
        if n[2].abs() > 0.1 {
            continue;
        }
        let rim: Vec<Vec3> = Opening { at, outline: l.outline.clone() }.straight().iter().map(|p| apply_point(&at, &[p[0], p[1], 0.0])).collect();
        let Some(b) = box_of(&rim) else { continue };
        let (foot, mid) = (b.min[2], middle_of(&b));
        let across = cross(&[0.0, 0.0, 1.0], &n);
        let half = rim.iter().map(|p| dot(&sub(p, &mid), &across).abs()).fold(0.0, f64::max);
        // The floor before it: the highest there is along its foot.
        let floor = |pieces: &[Piece], near: &dyn Fn(&Piece, &Vec2) -> Option<f64>| -> Option<(f64, f64)> {
            let spots = [-0.9, 0.0, 0.9].into_iter().flat_map(|k| [-0.3, 0.3].map(|s| add_scaled(&add_scaled(&mid, &across, half * k), &n, s))).map(|p| [p[0], p[1]]);
            let one = |q: Vec2| {
                let here = pieces.iter().filter(|p| outline_holds(&p.outline, &q)).filter_map(|p| Some((near(p, &q)?, floor_at(&p.floor, &q), ceiling_at(p, &q))));
                here.min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| (x.1, x.2))
            };
            spots.filter_map(one).reduce(|a, b| (a.0.max(b.0), a.1.min(b.1)))
        };
        let under = |p: &Piece, q: &Vec2| { let z = floor_at(&p.floor, q); (z < foot + ON_FLOOR_FT && ceiling_at(p, q) > foot).then_some(foot - z) };
        let Some((had, _)) = floor(was, &under) else { continue };
        let Some((has, mut top)) = floor(now, &|p, q| Some((floor_at(&p.floor, q) - had).abs())) else { continue };
        let mut other_floor: Option<f64> = None;
        let mut hallway = false;
        if let Some(LinkEnd::Room { room: k, at, on }) = other {
            let Some(o) = e.rooms.get(k) else { continue };
            hallway = if let Space::Run(run) = &o.seen { end_of(run, at, on.as_ref())?.is_some() } else { false };
            let there = multiply(&invert_affine(&o.frame)?, &r.frame);
            if !hallway && there[10] > 0.9999 {
                let spots = [-0.3, 0.3].map(|s| apply_point(&there, &add_scaled(&[mid[0], mid[1], foot], &n, s)));
                // As high as in this room's frame.
                let theirs = spots.iter().flat_map(|p| heights_at(pieces_of(&o.seen), &[p[0], p[1]]).into_iter().map(|h| h.map(|z| z - p[2] + foot)).collect::<Vec<_>>());
                if let Some([low, high]) = theirs.filter(|h| h[0] < foot + ON_FLOOR_FT && h[1] > foot).max_by(|a, b| a[0].total_cmp(&b[0])) {
                    other_floor = Some(low);
                    top = top.min(high);
                }
            }
            if !hallway && other_floor.is_none() {
                // One that isn't drawn piece by piece, or that has no floor under this foot.
                let there = Opening { at: place, outline: l.outline.clone() };
                let into = scale(&col(&place, 2), if i == 0 { -1.0 } else { 1.0 });
                other_floor = Some(foot + floor_by_game(w, k, &there, -lifted(&l).up, &into, &col(&r.frame, 2))?);
            }
        }
        if up {
            w.by_hand.push(link.clone());
        }
        // A window that a floor took up has its own place under it.
        let own = if l.kind == RoomLinkKind::Window { foot - lifted(&l).up } else { foot };
        let [was_on, is_on] = [had, has].map(|h| other_floor.map_or(h, |o| h.max(o)));
        let on_floor = (foot - had).abs() < ON_FLOOR_FT && own == foot;
        let to = if on_floor && (hallway || l.kind == RoomLinkKind::Window) {
            f64::max(has + (foot - had), other_floor.unwrap_or(f64::NEG_INFINITY))
        } else if hallway || l.kind == RoomLinkKind::Window {
            own.max(is_on)
        } else {
            is_on + (foot - was_on)
        };
        let rise = to - foot;
        if rise.abs() < 1e-6 || (rise > 0.0) != up {
            continue;
        }
        let way = turned(&r.frame, &[0.0, 0.0, rise]);
        let mut go = |w: &mut Work| if hallway { hallway_to(w, room, &link, i, &translation(&way)) } else {
            let d = [dot(&way, &col(&place, 0)) / rise, dot(&way, &col(&place, 1)) / rise];
            let t = |p: &Vec2| p[0] * d[0] + p[1] * d[1];
            let least = l.outline.iter().map(|c| t(&c.at)).fold(f64::INFINITY, f64::min);
            let most = least + (top - to);
            let lower = l.kind == RoomLinkKind::Opening && top - to >= LEAST_OPENING_FT && l.outline.iter().any(|c| t(&c.at) > most + 1e-6);
            let mut outline = l.outline.clone();
            outline.iter_mut().for_each(|c| {
                let over = t(&c.at) - most;
                if over > 0.0 {
                    c.at = [c.at[0] - d[0] * over, c.at[1] - d[1] * over];
                }
            });
            let patch = LinkPatch { at: Some(multiply(&translation(&way), &place)), outline: lower.then(|| Outline(outline)), ..LinkPatch::default() };
            super::also(w, SetRoomLink { link: link.clone(), patch })?;
            // By a floor, and not by hand.
            let now = (*w.link(&link)?).clone();
            w.set_link(&link, carried(&l, now, rise, 0.0));
            Ok(())
        };
        // On the way up it is over the old floor for a moment, which is nothing to tell.
        if up { w.quietly(&mut go)? } else { go(w)? }
    }
    Ok(())
}

/// Moves the end of a joint that is in a room's wall, by a move in the ship. The hallway at its other end takes the difference up.
fn hallway_to(w: &mut Work, room: &Text, link: &Text, end: usize, by: &Mat4) -> Result<(), SohError> {
    let start = w.state();
    let mut moved: HashSet<PartId> = HashSet::new();
    if end == 0 {
        // A joint's parts are kept in the frame of its first end.
        let ids: Vec<PartId> = link_part_ids(&*w.link(link)?).filter(|id| w.design().parts.held(*id).is_some()).collect();
        w.move_parts(&ids, by)?;
        moved.extend(ids);
    }
    attached_go_along(w, &start, &mut moved)?;
    let shift = Shift { ends: vec![(link.clone(), end, *by)], ..Shift::default() };
    let mut plan = plan_shift(start.design(), start.companion(), &shift)?;
    let mut stood = None;
    if plan.gaps.iter().any(|g| g.link == *link) {
        // A level hallway that nobody pulled comes apart from what goes up. Here its end is meant to go along, so it slopes.
        if let Some((k, run)) = slopes_to(w, link, end, by, &mut plan)? {
            stood = things(w, &k, How::Path { run, share: true })?.map(|s| (k, s));
        }
    }
    let mut what = follow(w, &start, &shift, &moved, &plan)?;
    if !what.rooms.contains(room) {
        what.rooms.push(room.clone());
    }
    remake(w, &what)?;
    if let Some((k, stood)) = stood {
        carry(w, &k, stood)?;
    }
    Ok(())
}

/// Has the hallway at a joint's other end go to the joint's new place by a slope. The hallway and the path it had; None where it is one that can't: twisted, bent up or down, or too steep.
fn slopes_to(w: &mut Work, link: &Text, end: usize, by: &Mat4, plan: &mut FollowPlan) -> Result<Option<(Text, Run)>, SohError> {
    let (l, e) = (w.link(link)?, w.rooms());
    let Some((i, LinkEnd::Room { room, at, on })) = l.ends.iter().enumerate().find(|x| x.0 != end) else { return Ok(None) };
    let r = w.room(room)?;
    let Space::Run(was) = &r.seen else { return Ok(None) };
    let Some(there) = end_of(was, at, on.as_ref())? else { return Ok(None) };
    if was.closed || was.down.is_some() || was.legs.iter().any(|l| l.roll.is_some_and(|r| r != 0.0)) {
        return Ok(None);
    }
    let way = turned(&invert_affine(&r.frame)?, &col(by, 3));
    let mut run = was.clone();
    match run.legs.last_mut() {
        Some(last) if there == RunEnd::End => last.to = add(&last.to, &way),
        _ => run.start = add(&run.start, &way),
    }
    if check_run(&run, Some(was)).is_err() {
        return Ok(None);
    }
    let goes = multiply(&end_place(&run, there)?, &invert_affine(&end_place(was, there)?)?);
    plan.gaps.retain(|g| g.link != *link);
    plan.ends.push(EndMoved { link: link.clone(), end: i, now: LinkEnd::Room { room: room.clone(), at: multiply(&goes, at), on: on.clone() } });
    side_doors(&e, &Shift::default(), room, &run, plan)?;
    if is_steep(&run)? {
        turn_down(w, room, ways::floors_own(&r))?;
    }
    plan.stretches.push(Stretch { room: room.clone(), run });
    Ok(Some((room.clone(), was.clone())))
}

/// An opening between two drawn rooms that slid up or down along each other's wall, where no wall is under all of it any more: as much of it as both still have, from the higher floor to
/// the lower ceiling, a step up from one to the other. None where that is nothing to go through, or all of it.
pub(in crate::interior) fn still_open(w: &Work, link: &Text) -> Result<Option<Vec<Corner>>, SohError> {
    let (l, e) = (w.link(link)?, w.rooms());
    let [LinkEnd::Room { room: a, at, .. }, LinkEnd::Room { room: b, .. }] = &l.ends[..] else { return Ok(None) };
    let (Some(r), Some(o)) = (e.rooms.get(a), e.rooms.get(b)) else { return Ok(None) };
    if l.kind != RoomLinkKind::Opening || !matches!((&r.seen, &o.seen), (Space::Pieces(_), Space::Pieces(_))) {
        return Ok(None);
    }
    let there = multiply(&invert_affine(&o.frame)?, &r.frame);
    let (n, up) = (col(at, 2), [at[8], at[9]]);
    if n[2].abs() > 0.1 || there[10] < 0.9999 {
        return Ok(None);
    }
    let rim: Vec<Vec3> = Opening { at: *at, outline: l.outline.clone() }.straight().iter().map(|p| apply_point(at, &[p[0], p[1], 0.0])).collect();
    let Some(x) = box_of(&rim) else { return Ok(None) };
    let mid = middle_of(&x);
    // The space of a room before it that has the most of its height.
    let has = |pieces: &[Piece], to: Option<&Mat4>| -> Option<[f64; 2]> {
        let spots = [-0.3, 0.3].map(|s| add_scaled(&mid, &n, s));
        let one = |p: &Vec3| {
            let q = to.map_or(*p, |m| apply_point(m, p));
            heights_at(pieces, &[q[0], q[1]]).into_iter().map(|h| h.map(|z| z - q[2] + p[2])).collect::<Vec<_>>()
        };
        let shares = |h: &[f64; 2]| h[1].min(x.max[2]) - h[0].max(x.min[2]);
        spots.iter().flat_map(one).max_by(|a, b| shares(a).total_cmp(&shares(b)))
    };
    let (Some(h), Some(g)) = (has(pieces_of(&r.seen), None), has(pieces_of(&o.seen), Some(&there))) else { return Ok(None) };
    let (low, high) = (h[0].max(g[0]).max(x.min[2]), h[1].min(g[1]).min(x.max[2]));
    if high - low < LEAST_OPENING_FT || low - x.min[2] < 1e-6 && x.max[2] - high < 1e-6 {
        return Ok(None);
    }
    let z = |c: &Corner| c.at[0] * up[0] + c.at[1] * up[1] + at[11];
    let to = |c: &Corner| { let by = z(c).clamp(low, high) - z(c); Corner { at: [c.at[0] + up[0] * by, c.at[1] + up[1] * by], bulge: c.bulge } };
    Ok(Some(l.outline.iter().map(to).collect()))
}
