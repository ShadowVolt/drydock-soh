// SPDX-License-Identifier: MIT
//! Where people can be in a room that is trimmed to the hull (room_hull.rs `RoomHull::Trim`): its walked space cut to the hull parts it crosses, each moved in by how far people stay
//! from a hull (costs.rs `hull_inset_ft`, or the room's own number). The room's surfaces are cut by surfaces.rs; without this people walk on through the hull behind them.
//!
//! **Of each hull part only what lies round the room is taken** (`Solid::clip`), with the holes Drydock keeps in it closed. What is left of several is made one before it is moved in, or
//! people would stop where one part goes over into the next. The whole of a large hull would take long, and some corner of it far away might not move in soundly.
//!
//! **With gravity** people stand on a hull that is no steeper than a floor, and over a side of it that leans outward nobody is (filled.rs `held_upright`).
//!
//! **A room trimmed before this was there** has a walked space that goes on past the hull, and stays as it is until somebody trims it again or sets its distance (`walked_at_hull`).

use super::costs::{hull_inset_ft, WALKED_FACES};
use super::cuts::whole_kept;
use super::extent::{grown, meets, part_bounds, room_bounds};
use super::filled::{down_of, held_upright, is_floor, moved_in};
use super::kept::{MeshKept, Print, PrintKept};
use super::make::{remake_beside, Remake};
use super::room_hull::{hull_inset_of, walked_at_hull};
use super::shape::{long, Shell};
use super::solid::{Flat, Solid};
use super::split::bodies;
use super::surfaces::hull_round;
use super::work::{rooms_locked, Work};
use crate::build::hull::boolean::{boolean_faces_unless_thin, BooleanMode, BooleanOptions};
use crate::build::hull::contacts::contacts;
use crate::build::hull::kernel::signed_volume;
use crate::companion::{RoomRecord, Text};
use crate::format::errors::SohError;
use crate::format::part_types::HULL;
use crate::format::parts::PartId;
use crate::geometry::voids::open_edges;
use crate::mesh::Mesh;
use crate::model::change::merge_changes;
use crate::model::edit::{run, Cx, Done, Edit, Made, Op, State};
use crate::model::mat4::invert_affine;
use crate::model::transform::transform_faces;
use crate::vec3::{box_of, dot, Bounds, Vec3};
use std::sync::Arc;

/// How far round a room its hull is taken, beyond how far it is moved in.
const AROUND_FT: f64 = 1.5;
/// What is tried when a hull moved in so far would leave two faces a hair apart: a little more, never less.
const TRIES: [f64; 4] = [1.0, 1.01, 1.03, 1.06];
/// What of a space is less wide than this in some direction is no place to be.
const PERSON_FT: f64 = 1.0;
const WHAT: &str = "can't trim the room";

/// Why a walked space isn't cut to the hull.
#[derive(Clone, PartialEq, Debug)]
enum Why {
    /// So many faces.
    Fine(usize),
    /// No sound cut comes of this hull there.
    Shape,
    /// Nobody has room so far from the hull; the most that leaves some, if any does.
    NoRoom(Option<f64>),
}

/// For each shell what is left of it, the largest part first.
type Trimmed = Result<Vec<Vec<Arc<Mesh>>>, Why>;

/// The hull parts round a room, in its frame, each with how far people stay from it.
struct Around {
    parts: Vec<(Arc<Mesh>, f64)>,
}

/// The shells of a room, in its frame, as far as they lie inside the hull. The inner Err is the reason why they can't be cut, in words; nothing is half done then. As they are for a room
/// that isn't trimmed, or that stands on the outside of the hull.
pub(super) fn walked_in_hull(w: &Work, r: &RoomRecord, shells: Vec<Shell>) -> Result<Result<Vec<Shell>, String>, SohError> {
    static TRIMMED: PrintKept<Arc<Trimmed>> = PrintKept::new(64);
    if shells.is_empty() || !walked_at_hull(r) || hull_round(w, r)?.is_none() {
        return Ok(Ok(shells));
    }
    let Some(hull) = around(w, r, &shells)? else { return Ok(Ok(shells)) };
    let down = down_of(r);
    let mut print = Print::new();
    print.near(&down.unwrap_or_default());
    for (m, ft) in &hull.parts {
        print.put(*ft);
        m.shape.pos.view().iter().for_each(|p| print.near(p));
    }
    for s in &shells {
        print.put(-1.0);
        s.faces.shape.pos.view().iter().for_each(|p| print.near(p));
    }
    let done = TRIMMED.get_or(print.0, || Ok(Arc::new(trimmed(&shells, &hull, down.as_ref())?)))?;
    Ok(match &*done {
        Err(why) => Err(reason(why, r)),
        Ok(left) => Ok(shells
            .iter()
            .zip(left)
            .flat_map(|(s, l)| l.iter().enumerate().map(|(i, m)| Shell { key: if i == 0 { s.key.clone() } else { format!("{} hull {}", s.key, i + 1) }, faces: m.clone() }))
            .collect()),
    })
}

fn reason(why: &Why, r: &RoomRecord) -> String {
    let name = &r.name;
    match why {
        Why::Fine(n) => format!(
            "the hull round {name} is so finely shaped that its walkable space would have {n} faces, and {} are the most. Draw the room smaller, or make a room of the hull part itself",
            WALKED_FACES.note
        ),
        Why::Shape => format!("the walkable space of {name} can't be cut to the hull round it. Move the room a little, or set another distance to the hull"),
        Why::NoRoom(Some(ft)) => format!("nobody would have room in {name} so far from the hull. {} is the most that leaves some", long(*ft)),
        Why::NoRoom(None) => format!("no part of {name} inside the hull is wide enough for a person"),
    }
}

/// The closed hull parts about these shells, clipped to the room's surroundings. None where there are none.
fn around(w: &Work, r: &RoomRecord, shells: &[Shell]) -> Result<Option<Around>, SohError> {
    static CLOSED: MeshKept<bool> = MeshKept::new(256);
    let (Some(near), Some(own)) = (room_bounds(Some(w.design()), r), box_of(shells.iter().flat_map(|s| s.faces.shape.pos.view().iter()))) else { return Ok(None) };
    let asked = hull_inset_of(r);
    let to_room = invert_affine(&r.frame)?;
    let mut parts = vec![];
    for p in w.design().parts.iter().filter(|p| p.ty == HULL) {
        let Some(b) = part_bounds(p) else { continue };
        let inset = asked.unwrap_or_else(|| hull_inset_ft((0..3).map(|k| b.max[k] - b.min[k]).fold(f64::INFINITY, f64::min)));
        if !meets(&b, &grown(&near, AROUND_FT + inset)) {
            continue;
        }
        let Some(m) = whole_kept(w, p.id)? else { continue };
        if !CLOSED.get_or(&m, 0, || Ok(open_edges(&m).is_empty() && signed_volume(&m) > 0.0))? {
            continue;
        }
        let there = clipped(Solid::of_mesh(&*transform_faces(&m, &to_room)?), &grown(&own, AROUND_FT + inset))?;
        if !there.is_empty() {
            parts.push((there.mesh("the hull round the room")?, inset));
        }
    }
    Ok((!parts.is_empty()).then_some(Around { parts }))
}

fn clipped(mut s: Solid, to: &Bounds) -> Result<Solid, SohError> {
    for k in 0..3 {
        for (side, d) in [(1.0, to.max[k]), (-1.0, -to.min[k])] {
            let n: Vec3 = std::array::from_fn(|i| if i == k { side } else { 0.0 });
            s = s.clip(&n, d)?;
        }
    }
    Ok(s)
}

fn trimmed(shells: &[Shell], hull: &Around, down: Option<&Vec3>) -> Result<Trimmed, SohError> {
    let Some(whole) = united(&hull.parts.iter().map(|p| p.0.clone()).collect::<Vec<_>>())? else { return Ok(Err(Why::Shape)) };
    // By the way a side faces, which is all that is known of it once the parts are one: of two parts the larger distance.
    let mut sides: Vec<(Vec3, f64)> = vec![];
    for (m, ft) in &hull.parts {
        for f in &Solid::of_mesh(m).faces {
            match sides.iter_mut().find(|s| dot(&s.0, &f.n) > 1.0 - 1e-9) {
                Some(s) => s.1 = s.1.max(*ft),
                None => sides.push((f.n, *ft)),
            }
        }
    }
    let least = hull.parts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let inset = |f: &Flat| sides.iter().filter(|s| dot(&s.0, &f.n) > 1.0 - 1e-6).map(|s| s.1).fold(least, f64::max);
    let floor = |f: &Flat| down.is_some_and(|d| is_floor(&f.n, d));
    let mut why = Why::Shape;
    // People stand on the hull itself, and as far over it as they stay from its walls only where no sound shape comes of that.
    let ways = if sides.iter().any(|s| down.is_some_and(|d| is_floor(&s.0, d))) { &[true, false][..] } else { &[false] };
    for (on_it, by) in ways.iter().flat_map(|w| TRIES.map(|by| (*w, by))) {
        match cut(shells, &whole, down, &|f| if on_it && floor(f) { 0.0 } else { by * inset(f) })? {
            Ok(l) => return Ok(Ok(l)),
            Err(x) => why = x,
        }
        if why != Why::Shape {
            break;
        }
    }
    if why == Why::NoRoom(None) {
        // The most that leaves some room, to a sixteenth of what was asked for.
        let (mut some, mut none) = (0.0, 1.0);
        for _ in 0..4 {
            let share = (some + none) / 2.0;
            if cut(shells, &whole, down, &|f| share * inset(f))?.is_ok() { some = share } else { none = share }
        }
        let most = hull.parts.iter().map(|p| p.1).fold(0.0, f64::max);
        why = Why::NoRoom((some > 0.0 || cut(shells, &whole, down, &|_| 0.0)?.is_ok()).then_some(some * most));
    }
    Ok(Err(why))
}

/// What of each shell lies in the hull moved in, and with gravity over its floors.
fn cut(shells: &[Shell], hull: &[Arc<Mesh>], down: Option<&Vec3>, inset: &dyn Fn(&Flat) -> f64) -> Result<Trimmed, SohError> {
    let mut inner = vec![];
    for b in hull {
        let narrow = is_narrow(b);
        if Solid::of_mesh(b).faces.iter().all(|f| inset(f) == 0.0) {
            inner.push(b.clone());
            continue;
        }
        match moved_in(b, inset)? {
            Some(m) => inner.push(m),
            // What is no wider than it is moved in has no room in it.
            None if narrow || within_twice(b, inset) => {}
            None => return Ok(Err(Why::Shape)),
        }
    }
    let mut out = vec![];
    for s in shells {
        let mut left = vec![];
        for b in &inner {
            let Some(l) = common(&s.faces, b)? else { return Ok(Err(Why::Shape)) };
            for m in l.into_iter().filter(|m| !is_narrow(m)) {
                match down {
                    // What the hull cut nothing off is as it was drawn.
                    Some(d) if !Arc::ptr_eq(&m, &s.faces) => left.extend(held_upright(&m, d)?),
                    _ => left.push(m),
                }
            }
        }
        left.sort_by(|a, b| signed_volume(b).total_cmp(&signed_volume(a)));
        if let Some(n) = left.iter().map(|m| m.faces() as usize).find(|n| *n as f64 > WALKED_FACES.note) {
            return Ok(Err(Why::Fine(n)));
        }
        out.push(left);
    }
    Ok(if out.iter().all(Vec::is_empty) { Err(Why::NoRoom(None)) } else { Ok(out) })
}

fn least_side(m: &Mesh) -> f64 {
    box_of(m.shape.pos.view().iter()).map_or(0.0, |b| (0..3).map(|k| b.max[k] - b.min[k]).fold(f64::INFINITY, f64::min))
}

fn is_narrow(m: &Mesh) -> bool {
    least_side(m) < PERSON_FT
}

fn within_twice(m: &Arc<Mesh>, inset: &dyn Fn(&Flat) -> f64) -> bool {
    least_side(m) < PERSON_FT + 2.0 * Solid::of_mesh(m).faces.iter().map(inset).fold(0.0, f64::max)
}

/// Some solids as one, or as several where they don't meet. None where two that meet can't be made one.
fn united(all: &[Arc<Mesh>]) -> Result<Option<Vec<Arc<Mesh>>>, SohError> {
    let mut out: Vec<Arc<Mesh>> = vec![];
    for m in all {
        for one in apart(m)? {
            let mut one = one;
            let mut i = 0;
            while i < out.len() {
                match met(&one, &out[i]) {
                    Met::Apart => i += 1,
                    Met::Within => {
                        // The other holds it.
                        one = out.swap_remove(i);
                        i = 0;
                    }
                    Met::Holds => {
                        out.swap_remove(i);
                        i = 0;
                    }
                    Met::Crossing => {
                        let Ok(r) = boolean_faces_unless_thin(&one, &out[i], BooleanMode::Union, &options()) else { return Ok(None) };
                        out.swap_remove(i);
                        one = r.faces;
                        i = 0;
                    }
                }
            }
            out.push(one);
        }
    }
    Ok(Some(out))
}

/// The separate spaces of a solid, each with its hollows.
fn apart(m: &Arc<Mesh>) -> Result<Vec<Arc<Mesh>>, SohError> {
    bodies(&Solid::of_mesh(m)).iter().map(|s| s.mesh("the walkable space inside the hull")).collect()
}

fn options() -> BooleanOptions {
    BooleanOptions { new_faces: None, what: Some(WHAT.to_owned()) }
}

/// How one closed solid lies to another.
enum Met {
    Apart,
    /// It is in the other.
    Within,
    /// It has the other in it.
    Holds,
    Crossing,
}

fn met(a: &Arc<Mesh>, b: &Arc<Mesh>) -> Met {
    let boxed = |m: &Arc<Mesh>| box_of(m.shape.pos.view().iter());
    if !boxed(a).zip(boxed(b)).is_some_and(|(a, b)| meets(&a, &b)) {
        return Met::Apart;
    }
    if contacts(a, b, WHAT).map_or(true, |c| !c.segs.is_empty() || !c.coplanar.is_empty()) {
        return Met::Crossing;
    }
    let (p, q) = (Solid::of_mesh(a), Solid::of_mesh(b));
    let holds = |out: &Solid, inner: &Solid| inner.corners().next().is_some_and(|x| out.holds(x));
    if holds(&q, &p) {
        Met::Within
    } else if holds(&p, &q) {
        Met::Holds
    } else {
        Met::Apart
    }
}

/// What two closed solids have in common, in its separate parts. None where it can't be worked out.
fn common(a: &Arc<Mesh>, b: &Arc<Mesh>) -> Result<Option<Vec<Arc<Mesh>>>, SohError> {
    Ok(match met(a, b) {
        Met::Apart => Some(vec![]),
        Met::Within => Some(vec![a.clone()]),
        Met::Holds => Some(vec![b.clone()]),
        Met::Crossing => match boolean_faces_unless_thin(a, b, BooleanMode::Intersect, &options()) {
            Ok(r) => Some(apart(&r.faces)?),
            Err(_) => None,
        },
    })
}

// ------------------------------------------------------------------ following the hull

/// The end of a step: the rooms trimmed to a hull whose shape it changed are made again, as part of it (model/document.rs `with_followers`). `done` as it was where there are none, and
/// where they can't be made again: the answer says so, and they keep the space they had.
pub fn follow_trimmed(before: &State, mut done: Done) -> Result<Done, SohError> {
    let (was, now) = (before.design(), done.state.design());
    let Some(e) = done.state.companion().rooms.clone().filter(|e| e.rooms.values().any(|r| walked_at_hull(r))) else { return Ok(done) };
    if was.parts.same(&now.parts) || rooms_locked(done.state.companion()).is_some() {
        return Ok(done);
    }
    let changed = |id: PartId| !matches!((was.parts.held(id), now.parts.held(id)), (Some(a), Some(b)) if Arc::ptr_eq(a, b));
    let mut ids: Vec<PartId> = now.parts.iter().chain(was.parts.iter()).filter(|p| p.ty == HULL && changed(p.id)).map(|p| p.id).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Ok(done);
    }
    let (a, b) = (Work::reading(before)?, Work::reading(&done.state)?);
    // Where a hull was or is that has another shape or place. Paint is neither, and a hole of Drydock's is closed for this.
    let mut boxes: Vec<Bounds> = vec![];
    for id in ids {
        let (x, y) = (whole_kept(&a, id)?, whole_kept(&b, id)?);
        let same = match (&x, &y) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y) || x.shape.pos.view().iter().eq(y.shape.pos.view().iter()),
            _ => false,
        };
        if !same {
            boxes.extend([was, now].into_iter().filter_map(|d| d.parts.held(id)).filter(|p| p.ty == HULL).filter_map(|p| part_bounds(p)));
        }
    }
    let near = |r: &RoomRecord| room_bounds(Some(now), r).is_some_and(|x| boxes.iter().any(|b| meets(b, &grown(&x, AROUND_FT))));
    let rooms: Vec<Text> = e.rooms.iter().filter(|(_, r)| walked_at_hull(r) && near(r)).map(|(k, _)| k.clone()).collect();
    if rooms.is_empty() {
        return Ok(done);
    }
    match run(&Edit::internal(Arc::new(TrimAgain { rooms })), &done.state, &mut Cx::default()) {
        Ok(x) => {
            done.told = merge_changes(&done.told, &x.told);
            done.state = x.state;
            done.removed_here.extend(x.removed_here);
            done.motions.extend(x.motions);
        }
        Err(why) => done.told.notes.push(format!("The rooms trimmed to the hull there couldn't be trimmed again: {}", why.message.trim_end_matches(" Nothing was changed."))),
    }
    Ok(done)
}

/// Makes rooms trimmed to the hull again on the hull as it is now.
struct TrimAgain {
    rooms: Vec<Text>,
}

impl Op for TrimAgain {
    fn label(&self) -> String {
        "Trim to the hull".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let start = w.rooms();
        remake_beside(&mut w, &start, Remake { rooms: self.rooms.clone(), ..Remake::default() })?;
        Ok(w.finish(before))
    }
}
