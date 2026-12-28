// SPDX-License-Identifier: MIT
//! A room whose seen space is a body: points, lines and areas, as a hull shaped with the tools of build/body keeps them.
//!
//! - **The net is in the room's frame** (its own `frame` leads there), and its areas face into the room: seen from inside they go round counterclockwise. The hull's tools
//!   work in the ship, so `body_in_ship` hands them one whose frame leads there, and `remade_room` takes the room's frame out again.
//! - **Its surfaces** are `skin(net)`, one for each area under the key 'a<id>', and each is floor, wall or ceiling by its angle to the down there (45 degrees). A cut's walls are
//!   'c<step>.<area>'. What an area is can change when it is pulled, so its key can; paint finds it by `WallsWent::pairs`.
//! - **Where people can be** is the fit to its faces, with the default options, unless the room has a space of its own for it. A hallway that rolls keeps its path for that, as no
//!   fit finds a floor that turns over.
//! - **One light and one down** hold for all of it.
//! - **No drawing in the companion stands for it:** the record is the room's (`NetHome::Room`, build/body/make.rs), so a copy, a move and a deletion of the room take it along.

use super::contents::{own_parts, room_contents};
use super::edges::{chosen_edges, room_edges, with_chosen_edges, Holds};
use super::extent::refuse;
use super::filled::filled_of;
use super::fit::{fit_walked, CELL_FT, COARSE_CELL_FT, FIT_DEFAULTS};
use super::follow::{attached_go_along, follow, plan_shift, say_apart, Shift};
use super::given::RoomRef;
use super::gravity::{down_at, fit_notes};
use super::hands::{As, Grab, GrabAsk, Held, Named, PullTo, Which};
use super::joint_floors::{joints_with_floors, made_with, say_steps};
use super::kept::{Kept, RoomKept};
use super::looks::{retie, worn};
use super::make::{hand_on_anew, remake, remake_edges, Remake};
use super::moves::{move_rooms, outside_note, touch, WITH_WALL_FT};
use super::open_ends::mouths_back;
use super::platforms::{platform_of, platforms_in};
use super::runs::{run_surfaces, run_up_turn};
use super::shape::{pieces_of, raise_pieces, straight_outline, Shell, ShellOptions, Shells, CREW_CRAWL_FT, PLAYER_CRAWL_FT, ROUND_WALL_FT, SET_IN_FT};
use super::solid::Solid;
use super::surfaces::{lit_as, surfaces_from, Surfaces};
use super::work::Work;
use crate::build::body::in_room::{line_near, net_of_faces, net_of_strips, rounded, skin_in_room, with_cut, with_cut_on_both, with_walls_went, CutsHow, FaceIn, Poly, RoomSkin, WallsWent};
use crate::build::body::make::body_here;
use crate::build::body::net::{Net, Picked};
use crate::build::body::tools::{run as run_tool, Tool};
use crate::build::body::went::Changed;
use crate::build::clearances::clearances_ft::VOID_CEILING_INSET_FT;
use crate::build::hull::elements::MeshElements;
use crate::build::hull::move_elements::{MoveElementsOptionsUv, MoveOptions};
use crate::build::hull::push_pull::PushPullOptions;
use crate::build::hull::select::FaceSelector;
use crate::build::hull::symmetry::Symmetry;
use crate::build::path_frames::col;
use crate::build::room_owned::{owned_states, OwnedState};
use crate::build::station_sets::station_sets;
use crate::companion::body::{BodyDrawing, Print};
use crate::companion::drop::link_part_ids;
use crate::companion::{Companion, GravityArea, GravityDown, LightArea, LinkEnd, OwnedJob, OwnedPart, Piece, RoomLink, RoomRecord, RoomSurfaces, Run, Space, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::mesh::Mesh;
use crate::model::bodies::path_ends;
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_point, apply_vector, identity, invert_affine, multiply, translation, Mat4};
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{add, area_twice, distance, distance2_to_segment, dot, length, lerp, newell, scale, sub, unit_across, unit_recip_or_zero as unit, Vec2, Vec3};
use std::cell::Cell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("roomToBody", |a, _| Ok(Arc::new(RoomToBody { room: a.typed(0, "roomToBody: room")? })));
}

const ALL: RoomSurfaces = RoomSurfaces { floor: true, walls: true, ceiling: true };

// ------------------------------------------------------------------ from now on a body

/// From now on the room's space is a body.
#[derive(Clone)]
pub struct RoomToBody {
    pub room: RoomRef,
}

impl Op for RoomToBody {
    fn label(&self) -> String {
        "Shape Room".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let key = w.key(&self.room)?;
        if matches!(w.room(&key)?.seen, Space::Body(_)) {
            return Ok(Made::unchanged(before));
        }
        to_body(&mut w, &key)?;
        Ok(w.finish(before))
    }
}

fn to_body(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let start = w.state();
    let r = w.room(key)?;
    if matches!(r.seen, Space::Hull { .. }) {
        return refuse(format!("the walls of {} are the hull's own inside. Shape the hull instead", r.name));
    }
    if super::platforms::platform_of(&r).is_some() {
        return refuse(format!("{} is a platform, which is one level outline with a slab under it, so it can't be shaped by its points. Pull its sides, or draw its outline anew. To tilt it, turn it", r.name));
    }
    if !super::lifts::car_pieces(w.companion(), key).is_empty() {
        return refuse(format!("a lift's car is a piece of {}, and a room shaped by its points has no pieces. Take the lift out first", r.name));
    }
    let Some(net) = net_drawn(&r)? else {
        return refuse(format!("the walls of {} are a model. Shape the model itself, and where people can walk is fitted to it", r.name));
    };
    let mut next = RoomRecord { seen: Space::Body(Arc::new(net)), ..(*r).clone() };
    // A walked space of its own keeps its pieces, and what its down says of them.
    let light = most_floor(pieces_of(&r.seen), &r.light.iter().filter(|l| l.fix.is_none()).map(|l| l.pieces.as_deref()).collect::<Vec<_>>());
    let (fixes, own): (Vec<LightArea>, Vec<LightArea>) = r.light.iter().cloned().partition(|l| l.fix.is_some());
    let several = own.len() > 1 || r.walked == Walked::Seen && r.gravity.len() > 1;
    if let Some(l) = own.get(light) {
        next.light = std::iter::once(LightArea { pieces: None, ..l.clone() }).chain(fixes).collect();
    }
    if r.walked == Walked::Seen {
        let down = most_floor(pieces_of(&r.seen), &r.gravity.iter().map(|g| g.pieces.as_deref()).collect::<Vec<_>>());
        next.gravity = r.gravity.get(down).map(|g| GravityArea { pieces: None, ..g.clone() }).into_iter().collect();
        if let Space::Run(run) = &r.seen {
            if turns_over(run)? {
                next.walked = Walked::Space(Box::new(Space::Run(within_walls(&r, run))));
                w.note(format!("The floor of {} turns over on its way, so people go on walking where its path was. That doesn't follow when the room is shaped.", r.name));
            }
        }
    }
    if several {
        w.note(format!("{} has one light and one down for all of it now: those that most of its floor had. Undo brings the others back.", r.name));
    }
    let next = without_side_names(w, key, next)?;
    reshaped(w, &start, key, next, Goes::default())
}

/// Of some areas of a room, each with the pieces it names, the one with the most floor. The first has what the others don't.
fn most_floor(pieces: &[Piece], areas: &[Option<&[Text]>]) -> usize {
    let mut size = vec![0.0; areas.len()];
    for p in pieces {
        let of = areas.iter().skip(1).position(|l| l.is_some_and(|l| l.contains(&p.id))).map_or(0, |i| i + 1);
        if let Some(s) = size.get_mut(of) {
            *s += area_twice(&straight_outline(&p.outline, ROUND_WALL_FT).0).abs();
        }
    }
    (0..size.len()).fold(0, |a, b| if size[b] > size[a] { b } else { a })
}

/// Whether somewhere on a run's way its floor leans too far for a fit to find it, and no down of its own says where it is.
fn turns_over(run: &Run) -> Result<bool, SohError> {
    let rolls = run.legs.iter().any(|l| l.roll.is_some_and(|x| x != 0.0));
    if !rolls && run.down.as_ref().is_some_and(|d| !matches!(d, GravityDown::Flat { .. })) {
        return Ok(false);
    }
    Ok(run_up_turn(run)?.iter().any(|u| u.up[2] < STANDS))
}

/// A run as people walk it behind the room's walls and under its ceiling, for a space of its own.
pub(super) fn within_walls(r: &RoomRecord, run: &Run) -> Run {
    let by = if r.surfaces.walls { SET_IN_FT.min(run.width / 2.0 - 0.1).max(0.0) } else { 0.0 };
    let under = if r.surfaces.ceiling { VOID_CEILING_INSET_FT.min(run.height / 4.0) } else { 0.0 };
    Run { width: run.width - 2.0 * by, height: run.height - under, ..run.clone() }
}

/// The record without what names sides by their numbers, which a body hasn't: barriers that the user changed are theirs from now on. The edges left open are found again by
/// their places (`open_feet`).
fn without_side_names(w: &mut Work, key: &Text, r: RoomRecord) -> Result<RoomRecord, SohError> {
    let states = owned_states(w.design(), w.companion(), &key.to_string())?;
    let mut parts = vec![];
    for p in &r.parts {
        if !matches!(p.job, OwnedJob::Edge | OwnedJob::Sight) {
            parts.push(p.clone());
            continue;
        }
        let Some(id) = p.part else { continue };
        let edited = p.users || states.iter().any(|s| s.job == p.job && p.key == *s.key.as_str() && s.state != OwnedState::Follows);
        parts.push(if edited { OwnedPart { key: format!("yours {id}").into(), users: true, ..p.clone() } } else { p.clone() });
    }
    for (k, l) in w.rooms().links.iter() {
        let end = |x: &LinkEnd| match x {
            // Told by its place alone.
            LinkEnd::Room { room, at, on: Some(_) } if room == key => LinkEnd::Room { room: room.clone(), at: *at, on: None },
            x => x.clone(),
        };
        let ends: Vec<LinkEnd> = l.ends.iter().map(end).collect();
        if ends != l.ends {
            w.set_link(k, RoomLink { ends, ..(**l).clone() });
        }
    }
    Ok(RoomRecord { parts, ..r })
}

// ------------------------------------------------------------------ the net

static DRAWN: RoomKept<Option<Arc<BodyDrawing>>> = RoomKept::new(256);

/// The net of a drawn room, in its frame. None for a room of a model or of the hull.
fn net_drawn(r: &Arc<RoomRecord>) -> Result<Option<BodyDrawing>, SohError> {
    let made = DRAWN.get_or(r, 0, || {
        Ok(match &r.seen {
            Space::Pieces(l) if !l.is_empty() => Some(Arc::new(net_of_pieces(l)?)),
            Space::Run(run) => Some(Arc::new(net_of_run(run)?)),
            _ => None,
        })
    })?;
    Ok(made.map(|b| (*b).clone()))
}

/// The pieces as one: no wall between two of them, and what lies in one plane is one area.
fn net_of_pieces(pieces: &[Piece]) -> Result<BodyDrawing, SohError> {
    // Of one piece the walls have their names, by which its surfaces are in order; of several the faces meet corner to corner only when nothing is kept apart.
    let room = raise_pieces(pieces, &ShellOptions { set_in_ft: Some(0.0), ..ShellOptions::default() }, ROUND_WALL_FT, pieces.len() == 1)?;
    let mut sides: Vec<_> = room.raised.bodies.into_iter().flat_map(|b| b.sides).collect();
    sides.sort_by_key(|s| s.of);
    let polys: Vec<Poly> = sides.into_iter().map(|s| s.corners.into_iter().rev().collect()).collect();
    let net = net_of_faces(&polys)?;
    // The upright lines within a curved side only part it.
    let mut on_curve: Vec<Vec2> = vec![];
    for p in pieces {
        let (at, of) = straight_outline(&p.outline, ROUND_WALL_FT);
        on_curve.extend((1..at.len()).filter(|i| of[*i] == of[i - 1]).map(|i| at[i]));
    }
    if on_curve.is_empty() {
        return Ok(net);
    }
    let at: HashMap<u32, Vec3> = net.points.iter().map(|p| (p.id, p.at)).collect();
    let near = |a: &[f64], b: &[f64]| (a[0] - b[0]).abs() < 0.003 && (a[1] - b[1]).abs() < 0.003;
    let upright: HashSet<u32> = net.lines.iter().filter(|l| near(&at[&l.ends[0]], &at[&l.ends[1]])).map(|l| l.id).collect();
    let idle: HashSet<u32> = net.lines.iter().filter(|l| upright.contains(&l.id) && on_curve.iter().any(|p| near(p, &at[&l.ends[0]]))).map(|l| l.id).collect();
    Ok(rounded(&net, &upright, &idle))
}

/// A hallway: a ring of lines round it at each end of a leg, and a floor, two walls and a ceiling between two of them, whatever plane they lie in. So it can be cut and pulled
/// ring by ring, as a hull drawn by its cross-sections.
fn net_of_run(run: &Run) -> Result<BodyDrawing, SohError> {
    let s = run_surfaces(run, &ALL)?;
    let (mut polys, mut across, mut of): (Vec<Poly>, Vec<bool>, Vec<usize>) = (vec![], vec![], vec![]);
    for (n, (key, faces)) in s.of.iter().enumerate() {
        let end = key.ends_with(".start") || key.ends_with(".end");
        let mut k = 0;
        while k < faces.len() {
            let mut p = corners_of(&s.faces, faces[k]);
            // One that isn't flat came as two triangles on one diagonal.
            if let Some(q) = faces.get(k + 1).map(|f| corners_of(&s.faces, *f)).filter(|q| p.len() == 3 && q.len() == 3 && q[0] == p[0] && q[1] == p[2]) {
                p.push(q[2]);
                k += 1;
            }
            across.push(!end && p.len() == 4);
            polys.push(p);
            of.push(n);
            k += 1;
        }
    }
    let (net, across) = net_of_strips(&polys, &across)?;
    // A ring is idle within a leg: the faces on both its sides are of one surface. The areas are in the order of the polygons.
    let surface: HashMap<u32, usize> = net.areas.iter().zip(&of).map(|(a, n)| (a.id, *n)).collect();
    let read = Net::of(&net)?;
    let idle: HashSet<u32> = across.iter().copied().filter(|l| matches!(read.beside(*l), [a, b] if surface.get(a) == surface.get(b))).collect();
    Ok(rounded(&net, &across, &idle))
}

/// A stored face of three or four corners, counterclockwise seen from the side it shows.
fn corners_of(m: &Mesh, f: u32) -> Poly {
    let at: Vec<Vec3> = m.shape.pos.view().iter_of(m.corners(f)).copied().collect();
    match at[..] {
        [a, d, c, _, b, _] if m.kind(f) == 2 => vec![a, b, c, d],
        [a, c, b, ..] => vec![a, b, c],
        _ => at,
    }
}

/// The net of a room as it is now, of pieces, a run or a body, in the ship; None for one of a model or the hull.
pub fn net_of_room(_d: &Arc<Design>, r: &Arc<RoomRecord>) -> Result<Option<BodyDrawing>, SohError> {
    if let Space::Body(b) = &r.seen {
        return Ok(Some(body_in_ship(r, b)));
    }
    Ok(net_drawn(r)?.map(|b| body_in_ship(r, &b)))
}

/// A room's net as the hull's tools take it: its frame leads to the ship.
pub fn body_in_ship(r: &RoomRecord, b: &BodyDrawing) -> BodyDrawing {
    BodyDrawing { frame: multiply(&r.frame, &b.frame), ..b.clone() }
}

/// The room whose net a part shows: its Room part, unless somebody changed that by hand.
pub fn room_of_net<'a>(c: &'a Companion, part: PartId) -> Option<(&'a Text, &'a Arc<RoomRecord>)> {
    let of = |r: &RoomRecord| matches!(r.seen, Space::Body(_)) && r.parts.iter().any(|p| shows(p, part));
    c.rooms.as_ref()?.rooms.iter().find(|(_, r)| of(r))
}

/// Whether a part shows the walls of a room that is a body, or of a drawn one, which becomes a body with the first change to its net.
pub(crate) fn has_net(c: &Companion, part: PartId) -> bool {
    let of = |r: &RoomRecord| matches!(r.seen, Space::Body(_) | Space::Pieces(_) | Space::Run(_)) && r.parts.iter().any(|p| shows(p, part));
    c.rooms.as_ref().is_some_and(|e| e.rooms.values().any(|r| of(r)))
}

/// A room without walls to see has the small part that carries its light in their place.
fn shows(p: &OwnedPart, part: PartId) -> bool {
    matches!(p.job, OwnedJob::Surfaces | OwnedJob::Light) && p.part == Some(part) && !p.users
}

/// The net that edit mode shows for a part, in the ship: a body's, or that of the room whose walls it shows, one that is still drawn too.
pub(crate) fn net_shown(s: &State, part: PartId) -> Result<Option<BodyDrawing>, SohError> {
    if let Some(b) = body_here(s, part) {
        return Ok(Some(b));
    }
    let rooms = s.companion().rooms.iter().flat_map(|e| e.rooms.values());
    let Some(r) = rooms.into_iter().find(|r| r.parts.iter().any(|p| shows(p, part))) else { return Ok(None) };
    net_of_room(s.design(), r)
}

// ------------------------------------------------------------------ changed

/// What goes along when a room's walls go.
#[derive(Default)]
struct Goes {
    /// The surfaces that take over from others wherever they lie, by old and new key.
    surfaces: Vec<(String, String)>,
    parts: Vec<(PartId, Mat4)>,
    /// Ends of links, by link and place.
    ends: Vec<(Text, usize, Mat4)>,
    /// The edges that were left open, where they are now, in the ship.
    open: Option<Vec<[Vec3; 2]>>,
}

/// Gives a room another record of its space, and has everything follow that lives on it. `start` is the state before.
fn reshaped(w: &mut Work, start: &State, key: &Text, next: RoomRecord, goes: Goes) -> Result<(), SohError> {
    let Goes { surfaces, mut parts, ends, open } = goes;
    let had = worn(w, std::slice::from_ref(key))?.into_iter().map(|x| x.moving(&surfaces)).collect::<Vec<_>>();
    let open = match open {
        Some(l) => l,
        None => open_feet(w, key)?,
    };
    w.set_room(key, with_chosen_edges(&next, vec![]));
    // A joint's own parts are kept in the frame of its first end.
    for (link, _, m) in ends.iter().filter(|x| x.1 == 0) {
        for id in link_part_ids(&*w.link(link)?) {
            if !parts.iter().any(|x| x.0 == id) {
                parts.push((id, *m));
            }
        }
    }
    parts.retain(|x| w.design().parts.held(x.0).is_some());
    parts.sort_by_key(|x| x.0);
    let mut moved: HashSet<PartId> = parts.iter().map(|x| x.0).collect();
    let mut by: Vec<(Mat4, Vec<PartId>)> = vec![];
    for (id, m) in parts {
        match by.iter_mut().find(|x| x.0 == m) {
            Some(x) => x.1.push(id),
            None => by.push((m, vec![id])),
        }
    }
    for (m, ids) in &by {
        w.move_parts(ids, m)?;
    }
    attached_go_along(w, start, &mut moved)?;
    let shift = Shift { ends, ..Shift::default() };
    let plan = plan_shift(start.design(), start.companion(), &shift)?;
    let mut what = follow(w, start, &shift, &moved, &plan)?;
    touch(w, start, key, &mut what)?;
    let left = hand_on_anew(w, key, &had)?;
    let (was, now) = (start.companion().rooms.clone().unwrap_or_default(), w.room(key)?);
    let on_floors = joints_with_floors(w, &was, &[(key.clone(), now)], &|_| true)?;
    made_with(w, &on_floors, &mut what)?;
    let settled = w.rooms();
    remake(w, &what)?;
    say_apart(w, std::slice::from_ref(key), &settled)?;
    say_steps(w, &on_floors)?;
    if let Some(left) = left {
        retie(w, left, std::slice::from_ref(key))?;
    } else if attached_go_along(w, start, &mut HashSet::new())? {
        remake(w, &Remake { rooms: vec![key.clone()], quiet: vec![key.clone()], ..Remake::default() })?;
    }
    open_again(w, key, &open)?;
    outside_note(w, start, key)
}

/// The edges of a room without a barrier because the user wanted none, in the ship; of a platform those that are held.
fn open_feet(w: &Work, key: &Text) -> Result<Vec<[Vec3; 2]>, SohError> {
    let r = w.room(key)?;
    let taken = |k: &str| r.parts.iter().any(|p| p.job == OwnedJob::Edge && p.part.is_none() && p.key == *k);
    let (platform, chosen) = (platform_of(&r).is_some(), chosen_edges(&r));
    if chosen.is_empty() && (platform || !r.parts.iter().any(|p| p.job == OwnedJob::Edge && p.part.is_none())) {
        return Ok(vec![]);
    }
    Ok(room_edges(w.design(), w.companion(), key)?.into_iter().filter(|e| if platform { chosen.iter().any(|k| *k == *e.key.as_str()) } else { matches!(e.holds, Holds::Open) || taken(&e.key) }).map(|e| [e.a, e.b]).collect())
}

/// How far an edge may be from where it was and be it still: where people walk is set in by another way.
const SAME_EDGE_FT: f64 = 1.25;

/// Leaves the edges open again that lie where these were, or holds a platform's.
fn open_again(w: &mut Work, key: &Text, was: &[[Vec3; 2]]) -> Result<(), SohError> {
    if was.is_empty() {
        return Ok(());
    }
    let mut found = vec![false; was.len()];
    let mut open: Vec<Text> = vec![];
    for e in room_edges(w.design(), w.companion(), key)? {
        let (middle, way) = (lerp(&e.a, &e.b, 0.5), unit(&sub(&e.b, &e.a)));
        for (i, [a, b]) in was.iter().enumerate() {
            if distance2_to_segment(&middle, a, b).sqrt() <= SAME_EDGE_FT && dot(&unit(&sub(b, a)), &way).abs() > 0.9 {
                found[i] = true;
                let k = Text::from(e.key.as_str());
                if !open.contains(&k) {
                    open.push(k);
                }
            }
        }
    }
    let r = w.room(key)?;
    if !found.iter().all(|x| *x) {
        w.note(if platform_of(&r).is_some() {
            format!("{} has another shape now. Some of its edges were held and are open now. Hold them again if you want that.", r.name)
        } else {
            format!("{} has another shape now. Some of its edges had no barrier, and Drydock guards the edges there again. Leave them open again if that was on purpose.", r.name)
        });
    }
    if open.is_empty() {
        return Ok(());
    }
    w.set_room(key, with_chosen_edges(&r, open));
    remake_edges(w, key, &[])
}

/// A tool changed the room's net: `x.to` is in the frame of `old`, which is `body_in_ship`'s. The record gets it, and remake.rs does the rest.
pub fn remade_room<'a>(before: &'a State, room: &Text, old: &BodyDrawing, x: Changed) -> Result<Made<'a>, SohError> {
    let mut w = Work::begin(before)?;
    if !remade_in(&mut w, room, old, x)? {
        let notes = w.finish(before).of_the_parts().1.notes;
        return Ok(Made::new(before.design().clone(), ChangeEvent::nothing().with_notes(notes)));
    }
    Ok(w.finish(before))
}

/// The same on the work so far; whether anything changed.
fn remade_in(w: &mut Work, key: &Text, old: &BodyDrawing, x: Changed) -> Result<bool, SohError> {
    let r = w.room(key)?;
    let Space::Body(b) = &r.seen else { return refuse(format!("{} isn't shaped by its points, edges and faces", r.name)) };
    w.notes(x.notes.clone());
    let frame = if x.to.frame == old.frame { b.frame } else { multiply(&invert_affine(&r.frame)?, &x.to.frame) };
    let to = BodyDrawing { frame, print: Print::None, shaped: None, extra: b.extra.clone(), ..x.to.clone() };
    // Ids that were given on the way and not used say nothing.
    if (BodyDrawing { next: b.next, ..to.clone() }) == **b {
        return Ok(false);
    }
    // An opening goes with the wall it is in, onto whatever platform it opens.
    let platforms = platforms_in(&w.rooms(), key);
    mouths_back(w, &platforms)?;
    let start = w.state();
    let next = RoomRecord { seen: Space::Body(Arc::new(to)), ..(*r).clone() };
    let open = open_feet(w, key)?;
    let goes = with_walls_went(old, &x, |went| {
        let (was, now) = (names_of(&r)?, names_of(&next)?);
        let surfaces = went.pairs().into_iter().filter_map(|(a, b)| Some((was.get(&a)?.clone(), now.get(&b)?.clone()))).collect();
        let shift = |p: &Vec3| went.walls_near(std::slice::from_ref(p), WITH_WALL_FT).iter().fold(*p, |p, m| add(&p, &m.by));
        Ok(Goes { surfaces, parts: parts_along(w, key, went)?, ends: ends_along(w, key, &r, went)?, open: Some(open.iter().map(|[a, b]| [shift(a), shift(b)]).collect()) })
    })?;
    reshaped(w, &start, key, next, goes)?;
    Ok(true)
}

/// The ends of links that are in a wall that went, or stand on a floor that did.
fn ends_along(w: &Work, key: &Text, r: &RoomRecord, went: &WallsWent<'_>) -> Result<Vec<(Text, usize, Mat4)>, SohError> {
    let mut out = vec![];
    for (k, l) in w.rooms().links.iter() {
        for (i, x) in l.ends.iter().enumerate() {
            let LinkEnd::Room { room, at, .. } = x else { continue };
            if room != key {
                continue;
            }
            let here = multiply(&r.frame, at);
            if let Some(m) = went.wall_at(&col(&here, 3), &unit(&col(&here, 2)), WITH_WALL_FT).filter(|m| !m.is_still()) {
                out.push((k.clone(), i, m.turned()));
            }
        }
    }
    Ok(out)
}

/// The most places of a part that are asked for the walls beside it.
const PLACES: usize = 400;

/// What stands by a wall that went, or on it, each with how it goes. One that also stands at the wall across, such as a carpet, stays.
fn parts_along(w: &Work, key: &Text, went: &WallsWent<'_>) -> Result<Vec<(PartId, Mat4)>, SohError> {
    let (d, c) = (w.design(), w.companion());
    let own: HashSet<PartId> = own_parts(&*w.room(key)?).into_iter().collect();
    let of_links: HashSet<PartId> = w.rooms().links.values().flat_map(|l| link_part_ids(l).collect::<Vec<_>>()).collect();
    let mut out: BTreeMap<PartId, Mat4> = BTreeMap::new();
    for b in room_contents(d, c, key)?.into_iter().filter(|b| !own.contains(&b.part) && !of_links.contains(&b.part)) {
        let Some(p) = d.parts.held(b.part) else { continue };
        let mut at: Vec<Vec3> = p.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).chain(path_ends(p).into_iter().flatten().copied()).collect();
        let every = at.len().div_ceil(PLACES).max(1);
        at = at.into_iter().step_by(every).collect();
        let near = went.walls_near(&at, WITH_WALL_FT);
        let goes = |m: &crate::build::body::in_room::WallMoved| length(&m.by) > 1e-6 && !near.iter().any(|o| dot(&o.was, &m.was) < -0.7 && dot(&sub(&o.by, &m.by), &m.was).abs() > 1e-6);
        // By each way once: a wall of several areas in one plane is one wall.
        let mut ways: Vec<Vec3> = vec![];
        for m in near.iter().filter(|m| goes(m)) {
            if !ways.iter().any(|v| distance(v, &m.by) < 1e-6) {
                ways.push(m.by);
            }
        }
        if !ways.is_empty() {
            out.insert(b.part, translation(&ways.iter().fold([0.0; 3], |a, v| add(&a, v))));
        }
    }
    // A set goes with its station.
    for s in &station_sets(d, Some(c))?.sets {
        if let Some(m) = out.get(&s.station).copied() {
            for id in s.members.iter().filter(|id| !own.contains(id) && !of_links.contains(id)) {
                out.entry(*id).or_insert(m);
            }
        }
    }
    Ok(out.into_iter().collect())
}

// ------------------------------------------------------------------ cut

/// What a cut makes of a room. The solid that a hull's faces hold is what lies round a room, so a cut takes from that and the room gets larger by the cutter; joined to the room's
/// walls, a part stands in it as something solid. The cutter stays open to change, as in a hull, and goes with the cut unless it is kept. `alike`: the plane about which the
/// room is the same on both sides; it is cut on both then (`both_halves`, build/body/tools.rs).
pub(crate) fn cut_room<'a>(before: &'a State, part: PartId, by: Option<PartId>, faces: &Arc<Mesh>, mode: &str, keep: bool, alike: Option<&Symmetry>) -> Result<Option<Made<'a>>, SohError> {
    let Some((key, r)) = room_of_net(before.companion(), part) else { return Ok(None) };
    let Space::Body(b) = &r.seen else { return Ok(None) };
    let how = match mode {
        "union" => CutsHow::In,
        "intersect" => return refuse(format!("{} is a room: a part can be cut out of its walls or joined to them, and nothing else", r.name)),
        _ => CutsHow::Out,
    };
    let old = body_in_ship(r, b);
    let own = by.and_then(|id| body_here(before, id)).filter(|c| c.steps.is_empty());
    let cutter = match own {
        Some(c) => c,
        None => crate::build::body::from_mesh::net_of(faces).map_err(|e| SohError::new(format!("the cutter can't be kept with {}: {}", r.name, e.message)))?,
    };
    let to = match alike {
        Some(s) => with_cut_on_both(&old, &cutter, faces, how, s)?,
        None => with_cut(&old, &cutter, how)?,
    };
    let mut w = Work::begin(before)?;
    remade_in(&mut w, key, &old, Changed::plain(to, vec![]))?;
    if let Some(id) = by.filter(|_| !keep) {
        w.delete(id)?;
    }
    Ok(Some(w.finish(before)))
}

// ------------------------------------------------------------------ taken from another room

/// A net through a matrix in the room's frame, as of a twin across the ship.
pub(super) fn body_by(b: &BodyDrawing, m: &Mat4) -> BodyDrawing {
    BodyDrawing { frame: multiply(m, &b.frame), ..b.clone() }
}

/// Gives a room the shape of another, a net in its own frame. A drawn room becomes a body first. What its areas are called is the other's, so what is done to one of two that
/// are alike finds its place in both.
pub(super) fn take_body(w: &mut Work, key: &Text, to: &BodyDrawing) -> Result<(), SohError> {
    if !matches!(w.room(key)?.seen, Space::Body(_)) {
        to_body(w, key)?;
    }
    let r = w.room(key)?;
    let Space::Body(b) = &r.seen else { return refuse(format!("{} can't be shaped by its points", r.name)) };
    remade_in(w, key, &body_in_ship(&r, b), Changed::plain(body_in_ship(&r, to), vec![]))?;
    Ok(())
}

// ------------------------------------------------------------------ its surfaces

/// cos 45°: what leans less is a floor or a ceiling.
pub(super) const STANDS: f64 = std::f64::consts::FRAC_1_SQRT_2;

/// The way up in a room at a place, in its frame: against its down. Square to each floor, and where there is none, it is the room's own.
fn up_in(r: &RoomRecord, at: &Vec3) -> Vec3 {
    let down = match r.gravity.first() {
        Some(g) if g.on && !matches!(g.down, GravityDown::Floor) => down_at(&g.down, &[0.0, 0.0, 1.0], at),
        _ => None,
    };
    down.map_or([0.0, 0.0, 1.0], |d| scale(&d, -1.0))
}

fn word_of(up: &Vec3, facing: &Vec3) -> Held {
    match dot(up, facing) {
        x if x > STANDS => Held::Floor,
        x if x < -STANDS => Held::Ceiling,
        _ => Held::Wall,
    }
}

fn key_of(word: Held, of: FaceIn) -> String {
    match of {
        FaceIn::Area(id) => format!("{} a{id}", word.name()),
        FaceIn::Cut { step, area } => format!("{} c{step}.{area}", word.name()),
    }
}

/// What the faces of a skin are, each side of it with whether it is floor, wall or ceiling, in that order.
fn sides_of(r: &RoomRecord, s: &RoomSkin) -> Vec<(Held, FaceIn, Vec<u32>)> {
    let mut by: BTreeMap<FaceIn, Vec<u32>> = BTreeMap::new();
    (0..).zip(&s.of).for_each(|(f, of)| by.entry(*of).or_default().push(f));
    let mut out: Vec<(Held, FaceIn, Vec<u32>)> = by
        .into_iter()
        .map(|(of, faces)| {
            let (mut way, mut at, mut size) = ([0.0; 3], [0.0; 3], 0.0);
            for t in faces.iter().flat_map(|f| s.faces.shape.pos.view().tris_of(s.faces.tris(*f))) {
                let [a, b, c] = t.map(|p| *p);
                // The game's triangles go round clockwise.
                let n = newell(&[a, c, b]);
                let big = length(&n);
                way = add(&way, &n);
                at = add(&at, &scale(&add(&add(&a, &b), &c), big / 3.0));
                size += big;
            }
            let middle = scale(&at, 1.0 / size.max(1e-12));
            (word_of(&up_in(r, &middle), &unit(&way)), of, faces)
        })
        .collect();
    let rank = |w: Held| match w {
        Held::Floor => 0,
        Held::Ceiling => 1,
        _ => 2,
    };
    out.sort_by_key(|x| (rank(x.0), x.1));
    out
}

/// The keys of a body's surfaces by their areas.
fn names_of(r: &RoomRecord) -> Result<HashMap<u32, String>, SohError> {
    let Space::Body(b) = &r.seen else { return Ok(HashMap::new()) };
    let sides = sides_of(r, &skin_in_room(b)?);
    Ok(sides.into_iter().filter_map(|(w, of, _)| if let FaceIn::Area(id) = of { Some((id, key_of(w, of))) } else { None }).collect())
}

static SURFACES: Kept<BodyDrawing, Surfaces> = Kept::new(512);

/// The plain surfaces the record of room `r` asks for, before anything is cut from them, in the room's frame. `b`: its seen space.
pub fn body_surfaces(r: &RoomRecord, b: &Arc<BodyDrawing>, on: &RoomSurfaces) -> Result<Surfaces, SohError> {
    let mut h = DefaultHasher::new();
    (on.floor, on.walls, on.ceiling, format!("{:?}", r.gravity.first())).hash(&mut h);
    SURFACES.get_or(b, h.finish(), || {
        let s = skin_in_room(b)?;
        let mut light: Vec<Vec3> = vec![];
        let mut polys = vec![];
        for (word, of, faces) in sides_of(r, &s) {
            let wanted = match word {
                Held::Floor => on.floor,
                Held::Ceiling => on.ceiling,
                _ => on.walls,
            };
            if !wanted {
                continue;
            }
            let mut mine = vec![];
            let ring = if let FaceIn::Area(id) = of { ring_of(b, id, &s, &faces) } else { None };
            match ring {
                // One face, made as the drawn room's was.
                Some(p) => {
                    let n = unit(&newell(&p));
                    light.extend(std::iter::repeat_n(n, if p.len() == 4 { 6 } else { 3 }));
                    mine.push(p);
                }
                None => {
                    for t in faces.iter().flat_map(|f| s.faces.tris(*f)) {
                        let p = s.faces.shape.pos.view().tri(t).map(|p| *p);
                        // A cut leaves some with no width at all, which no room needs.
                        let long = (0..3).map(|k| distance(&p[k], &p[(k + 1) % 3])).fold(f64::INFINITY, f64::min);
                        if long < 1e-3 || length(&newell(&p)) < 1e-6 {
                            continue;
                        }
                        light.extend((t * 3..t * 3 + 3).map(|c| *s.faces.nrm.view().at(c)));
                        mine.push(vec![p[0], p[2], p[1]]);
                    }
                }
            }
            if !mine.is_empty() {
                polys.push((key_of(word, of), mine));
            }
        }
        let out = surfaces_from(polys)?;
        // Lit as the curve is, wherever each corner came out as it went in.
        Ok(if out.faces.corners_len() == light.len() { Surfaces { faces: lit_as(&out.faces, &light), ..out } } else { out })
    })
}

/// The ring of an area that is one flat face of three or four corners and nothing cut from it.
fn ring_of(b: &BodyDrawing, id: u32, s: &RoomSkin, faces: &[u32]) -> Option<Poly> {
    let a = b.areas.iter().find(|a| a.id == id)?;
    let [f] = faces else { return None };
    let n = a.ring.len();
    if n > 4 || s.cut || corners_of(&s.faces, *f).len() != n {
        return None;
    }
    let at: Vec<Vec3> = a.ring.iter().map(|p| b.points.iter().find(|x| x.id == *p).map(|x| apply_point(&b.frame, &x.at))).collect::<Option<_>>()?;
    // A mirrored frame turns the ring over; lines that have steps of their own have more corners than points.
    let facing = |p: &[Vec3]| unit(&newell(p));
    let own = corners_of(&s.faces, *f);
    let at = if dot(&facing(&at), &facing(&own)) < 0.0 { at.into_iter().rev().collect() } else { at };
    let same = at.iter().all(|p| own.iter().any(|q| distance(p, q) < 1e-9));
    let flat = at.iter().all(|p| dot(&sub(p, &at[0]), &facing(&at)).abs() < 1e-7);
    (same && flat).then_some(at)
}

/// The highest of its floors' points, in its frame: what headroom is counted from.
pub(super) fn highest_floor(r: &RoomRecord, b: &BodyDrawing) -> f64 {
    let at: HashMap<u32, Vec3> = b.points.iter().map(|p| (p.id, apply_point(&b.frame, &p.at))).collect();
    let mirrored = crate::model::mat4::determinant3(&b.frame) < 0.0;
    let ring = |a: &crate::companion::body::BodyArea| -> Vec<Vec3> { a.ring.iter().filter_map(|p| at.get(p).copied()).collect() };
    let is_floor = |l: &Vec<Vec3>| {
        let n = unit(&newell(l));
        l.first().is_some_and(|p| word_of(&up_in(r, p), &if mirrored { scale(&n, -1.0) } else { n }) == Held::Floor)
    };
    let floors: Vec<Vec<Vec3>> = b.areas.iter().map(ring).filter(is_floor).collect();
    let low = at.values().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    floors.iter().flatten().map(|p| p[2]).reduce(f64::max).unwrap_or(if low.is_finite() { low } else { 0.0 })
}

/// What a room holds, as closed faces that look outward, in its frame.
pub(super) fn air_in(b: &Arc<BodyDrawing>) -> Result<Arc<Mesh>, SohError> {
    static AIR: Kept<BodyDrawing, Arc<Mesh>> = Kept::new(256);
    AIR.get_or(b, 0, || Ok(crate::build::shapes::reverse_facing(&skin_in_room(b)?.faces)))
}

/// Its points through a matrix, for a box round it. A curve can bow out a little further.
pub fn body_corners(m: &Mat4, b: &BodyDrawing) -> Vec<Vec3> {
    let m = multiply(m, &b.frame);
    b.points.iter().map(|p| apply_point(&m, &p.at)).collect()
}

/// Has the Room parts of a room that is a body lit by its curves again, where paint was laid on anew: what carries paint knows flat faces alone.
pub(super) fn light_by_curves(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let r = w.room(key)?;
    let Space::Body(b) = &r.seen else { return Ok(()) };
    if b.lines.iter().all(|l| l.straight) {
        return Ok(());
    }
    let plain = body_surfaces(&r, b, &ALL)?;
    let ship = transform_faces(&plain.faces, &r.frame)?;
    // The curve's own way at each corner, by the place and the way the face there looks.
    let cell = |p: &Vec3| p.map(|x| (x * 500.0).round() as i64);
    let mut ways: HashMap<[i64; 3], Vec<Vec3>> = HashMap::new();
    for (p, n) in ship.shape.pos.view().iter().zip(ship.nrm.view().iter()) {
        ways.entry(cell(p)).or_default().push(*n);
    }
    let ids: Vec<PartId> = r.parts.iter().filter(|p| p.job == OwnedJob::Surfaces && !p.users).filter_map(|p| p.part).collect();
    for id in ids {
        let Some(m) = w.design().parts.held(id).and_then(|p| p.meshes().next()).cloned() else { continue };
        let (mut light, mut changed) = (Vec::with_capacity(m.corners_len()), false);
        for f in 0..m.faces() {
            for c in m.corners(f) {
                let (p, n) = (m.shape.pos.view().at(c), *m.nrm.view().at(c));
                let best = ways.get(&cell(p)).into_iter().flatten().max_by(|a, b| dot(a, &n).total_cmp(&dot(b, &n))).copied().filter(|x| dot(x, &n) > 0.9);
                changed |= best.is_some_and(|x| dot(&x, &n) < 1.0 - 1e-9);
                light.push(best.unwrap_or(n));
            }
        }
        if changed {
            w.replace_faces(id, &lit_as(&m, &light))?;
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ what is under the pointer

/// How far a place may be from a room's walls and still be on them.
const ON_WALL_FT: f64 = 0.3;

/// What of the room is at a place: its areas ('a7') and lines ('n12'). A cut's walls are the cutter's, and none of its own.
pub fn grab_body(_d: &Arc<Design>, room: &Text, r: &Arc<RoomRecord>, ask: &GrabAsk) -> Result<Option<Grab>, SohError> {
    let Space::Body(b) = &r.seen else { return Ok(None) };
    // Where people can be is fitted to it, and has nothing of its own to pull.
    if ask.space == Some(Which::Walked) {
        return Ok(None);
    }
    let here = held_by(r, b)?;
    match ask.of.as_ref().and_then(super::hands::named_in) {
        Some(Named::Area(id)) => return here.areas.get(&id).map(|a| grab_area(room, r, a, id, &ask.at)).transpose(),
        Some(Named::Line(id)) => return here.lines.get(&id).map(|l| grab_line(room, r, l, id, &ask.at)).transpose(),
        Some(_) => return Ok(None),
        None => {}
    }
    let Some((of, off)) = side_near(&here.skin, &ask.at, &ask.toward) else { return Ok(None) };
    if off > ON_WALL_FT.max(ask.near_ft) {
        return Ok(None);
    }
    let FaceIn::Area(area) = of else { return Ok(None) };
    // An edge wins near it, but on an area too small to be told from its edges.
    let Some(a) = here.areas.get(&area) else { return Ok(None) };
    let small = crate::vec3::box_of(&a.ring).is_none_or(|x| distance(&x.min, &x.max) < 2.0 * ask.near_ft);
    if !small && ask.whole != Some(true) {
        let near = line_near(&here.drawn, &ask.at).filter(|x| x.1 <= ask.near_ft);
        if let Some((id, l)) = near.and_then(|x| Some((x.0, here.lines.get(&x.0)?))) {
            return grab_line(room, r, l, id, &ask.at).map(Some);
        }
    }
    Ok(Some(grab_area(room, r, a, area, &ask.at)?))
}

/// What a pointer asks of a body's room at every frame, in the ship.
struct HeldBy {
    skin: RoomSkin,
    /// Its lines as they are drawn, by number.
    drawn: Vec<(u32, Vec<Vec3>)>,
    areas: HashMap<u32, AreaHeld>,
    lines: HashMap<u32, LineHeld>,
}

struct AreaHeld {
    ring: Vec<Vec3>,
    /// Its rim as it is drawn, closed.
    rim: Vec<Vec3>,
    facing: Vec3,
}

struct LineHeld {
    places: Vec<Vec3>,
    /// The ways that the areas beside it face, added.
    facing: Vec3,
}

static HELD_BY: super::kept::Kept<BodyDrawing, Arc<HeldBy>> = super::kept::Kept::new(64);

/// Kept with the net and the room's place, neither of which changes while a pointer goes over it.
fn held_by(r: &RoomRecord, b: &Arc<BodyDrawing>) -> Result<Arc<HeldBy>, SohError> {
    let mut print = super::kept::Print::new();
    r.frame.iter().for_each(|x| print.put(*x));
    HELD_BY.get_or(b, print.0, || {
        let here = body_in_ship(r, b);
        let placed = crate::build::body::net::placed(&here)?;
        let net = Net::of(&placed)?;
        let places = |id: u32| -> Vec<Vec3> { net.area(id).map_or(vec![], |a| a.ring.iter().map(|p| net.at(*p)).collect()) };
        let areas = placed.areas.iter().map(|a| {
            let ring = places(a.id);
            let mut rim: Vec<Vec3> = vec![];
            for (k, l) in net.lines_of(a.id).into_iter().enumerate() {
                rim.extend(line_places(&net, l, a.ring[k]));
            }
            rim.extend(ring.first());
            (a.id, AreaHeld { facing: unit(&newell(&ring)), ring, rim })
        });
        let lines = placed.lines.iter().map(|l| {
            let mut at = line_places(&net, l.id, l.ends[0]);
            at.push(net.at(l.ends[1]));
            let facing = net.beside(l.id).iter().map(|a| unit(&newell(&places(*a)))).fold([0.0; 3], |a, n| add(&a, &n));
            (l.id, LineHeld { places: at, facing })
        });
        let drawn = crate::build::body::skin::skin(&here)?.lines.iter().map(|(id, l)| (*id, l.to_vec())).collect();
        Ok(Arc::new(HeldBy { areas: areas.collect(), lines: lines.collect(), drawn, skin: skin_in_room(&here)? }))
    })
}

/// The side of a skin that is nearest to a place among those that look toward the viewer, and how far it is.
fn side_near(s: &RoomSkin, at: &Vec3, toward: &Vec3) -> Option<(FaceIn, f64)> {
    let mut best: Option<(FaceIn, f64)> = None;
    for f in 0..s.faces.faces() {
        for t in s.faces.shape.pos.view().tris_of(s.faces.tris(f)).map(|t| t.map(|p| *p)) {
            if dot(&newell(&[t[0], t[2], t[1]]), toward) <= 0.0 {
                continue;
            }
            let off = distance(at, &crate::build::hull::kernel::closest_on_tri(at, &t));
            if best.is_none_or(|b| off < b.1) {
                best = Some((s.of[f as usize], off));
            }
        }
    }
    best
}

/// The up at a place in the ship.
fn up_at(r: &RoomRecord, at: &Vec3) -> Result<Vec3, SohError> {
    Ok(unit(&apply_vector(&r.frame, &up_in(r, &apply_point(&invert_affine(&r.frame)?, at)))))
}

fn grab_area(room: &Text, r: &RoomRecord, a: &AreaHeld, id: u32, at: &Vec3) -> Result<Grab, SohError> {
    let AreaHeld { ring: places, rim, facing } = a;
    let up = up_at(r, at)?;
    let out = scale(facing, -1.0);
    let middle = scale(&places.iter().fold([0.0; 3], |a, p| add(&a, p)), 1.0 / places.len().max(1) as f64);
    let along = across_of(&up, &out);
    let far = |f: fn(f64, f64) -> f64, from: f64| rim.iter().map(|p| dot(&sub(p, &middle), &along)).fold(from, f);
    Ok(Grab { held: word_of(&up, facing), room: RoomRef::Key(room.clone()), of: format!("a{id}").into(), at: *at, out, up, stretch: [far(f64::min, 0.0), far(f64::max, 0.0)], lines: vec![rim.clone()], found: false, whole: true, space: None })
}

/// The positive way along a thing: `up x out`, and for a floor and a ceiling any way in it.
fn across_of(up: &Vec3, out: &Vec3) -> Vec3 {
    let v = crate::vec3::cross(up, out);
    if length(&v) > 1e-3 { unit(&v) } else { unit_across(out) }
}

/// The places of a line from its end `from` on, without the last.
fn line_places(net: &Net, line: u32, from: u32) -> Vec<Vec3> {
    let c = crate::build::body::curve::curve(net, line, from);
    let n = if net.line_by(line).is_none_or(|l| l.straight) { 1 } else { 12 };
    (0..n).map(|k| crate::build::body::curve::at(&c, k as f64 / n as f64)).collect()
}

fn grab_line(room: &Text, r: &RoomRecord, l: &LineHeld, id: u32, at: &Vec3) -> Result<Grab, SohError> {
    let LineHeld { places, facing } = l;
    let up = up_at(r, at)?;
    // Out of the room between the areas beside it, sideways.
    let level = sub(facing, &scale(&up, dot(facing, &up)));
    let out = if length(&level) > 1e-3 { scale(&unit(&level), -1.0) } else { unit_across(&up) };
    let long: f64 = places.windows(2).map(|w| distance(&w[0], &w[1])).sum();
    Ok(Grab { held: Held::Edge, room: RoomRef::Key(room.clone()), of: format!("n{id}").into(), at: *at, out, up, stretch: [-long / 2.0, long / 2.0], lines: vec![places.clone()], found: false, whole: true, space: None })
}

// ------------------------------------------------------------------ pulled

/// A pull of an area or a line, by the hull's push-pull and move. A bend and a twist need a hallway's path and are refused.
pub fn pull_body(w: &mut Work, room: &Text, grab: &Grab, to: &PullTo) -> Result<(), SohError> {
    let r = w.room(room)?;
    let Space::Body(b) = &r.seen else { return refuse(format!("{} isn't shaped by its points, edges and faces", r.name)) };
    if to.bend_deg.is_some() || to.turn_deg.is_some() || matches!(to.what, Some(As::Bend | As::Twist | As::Closed | As::Longer)) {
        return refuse(format!("{} was shaped by its points, so it has no path any more that could be bent or twisted. Pull its walls and edges instead, or undo the shaping", r.name));
    }
    let Some(by) = to.by else { return refuse("a pull needs a way to go") };
    let old = body_in_ship(&r, b);
    let what = |e: SohError| SohError { message: format!("this wall can't go there: {}", e.message), ..e };
    let x = match super::hands::named_in(&grab.of) {
        Some(Named::Line(id)) => {
            let all = MeshElements::Points { points: vec![] };
            let o = MoveOptions { clip: vec![], uv: MoveElementsOptionsUv::Keep, falloff: None };
            run_tool(&old, &Tool::Move { elements: &all, by: &translation(&by), o: &o }, &|net, _| if net.line_by(id).is_some() { Ok(Picked { lines: vec![id], ..Picked::default() }) } else { gone(&r) }, None).map_err(what)?
        }
        Some(Named::Area(id)) => {
            if grab.held == Held::Floor && matches!(to.what, None | Some(As::Move)) {
                return move_rooms(w, &[(room.clone(), translation(&by))]);
            }
            if grab.held == Held::Floor && to.what == Some(As::Height) {
                let up = unit(&grab.up);
                let rise = dot(&by, &up);
                if rise.abs() < 1e-9 {
                    return Ok(());
                }
                let all = MeshElements::FaceSelector(FaceSelector::Areas { areas: vec![id] });
                let find = |net: &Net, _: &MeshElements| if net.area(id).is_some() { Ok(Picked { areas: vec![id], ..Picked::default() }) } else { gone(&r) };
                let o = MoveOptions { clip: vec![], uv: MoveElementsOptionsUv::Keep, falloff: None };
                run_tool(&old, &Tool::Move { elements: &all, by: &translation(&scale(&up, rise)), o: &o }, &find, None).map_err(what)?
            } else {
                if let Some(other) = to.what.filter(|x| !matches!(x, As::Wall | As::Bay | As::Height)) {
                    return refuse(format!("{} is shaped by its points, so pulling a wall of it out makes the room larger there. For a {} draw one beside it, and join the two", r.name, other.name()));
                }
                let far = dot(&by, &unit(&grab.out));
                if far.abs() < 1e-9 {
                    return Ok(());
                }
                let all = MeshElements::FaceSelector(FaceSelector::Areas { areas: vec![id] });
                let find = |net: &Net, _: &MeshElements| if net.area(id).is_some() { Ok(Picked { areas: vec![id], ..Picked::default() }) } else { gone(&r) };
                if to.what == Some(As::Wall) {
                    let o = MoveOptions { clip: vec![], uv: MoveElementsOptionsUv::Keep, falloff: None };
                    run_tool(&old, &Tool::Move { elements: &all, by: &translation(&scale(&unit(&grab.out), far)), o: &o }, &find, None).map_err(what)?
                } else {
                    // Its areas face into the room, so out of it is back.
                    let region = FaceSelector::Areas { areas: vec![id] };
                    run_tool(&old, &Tool::PushPull { region: &region, o: &PushPullOptions { distance: -far, direction: None, walls: None, segment: false } }, &find, None).map_err(what)?
                }
            }
        }
        _ => return refuse(format!("{} is shaped by its points, edges and faces now, and has no {} to pull", r.name, grab.of)),
    };
    remade_in(w, room, &old, x)?;
    Ok(())
}

fn gone<T>(r: &RoomRecord) -> Result<T, SohError> {
    refuse(format!("that wall of {} isn't there any more", r.name))
}

// ------------------------------------------------------------------ where people can be

thread_local! {
    static QUICK: Cell<bool> = const { Cell::new(false) };
}

/// Runs `f` for a look at what it makes, not for a step: walked spaces are fitted in large cells, which is many times quicker.
pub fn for_a_look<T>(f: impl FnOnce() -> T) -> T {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            QUICK.with(|q| q.set(self.0));
        }
    }
    let _back = Back(QUICK.with(|q| q.replace(true)));
    f()
}

/// The size of a cell of a fit that is made now. What is kept of a fit is kept under it.
pub(super) fn cell_now() -> f64 {
    if QUICK.with(Cell::get) { COARSE_CELL_FT } else { CELL_FT }
}

/// Where people can be in a room that is a body, in its frame: the fit to its faces with the default options, tops held down where the room says so. In a preview the coarse
/// fit is enough, and the step has the whole one. Nothing under a down that turns: gravity.rs fits that patch by patch.
pub(super) fn body_shells(r: &RoomRecord, b: &BodyDrawing, o: &ShellOptions) -> Result<Shells, SohError> {
    if !super::make::down_is_straight(r) {
        return Ok(Shells::default());
    }
    let faces = skin_in_room(b)?.faces;
    // Where people float there is no floor to be near: they get everywhere in it, as in a hull part.
    if !r.gravity.is_empty() && r.gravity.iter().all(|g| !g.on) {
        if let Ok(all) = filled_of(&crate::build::shapes::reverse_facing(&faces), fit_options(r, o).inset_ft, None, None)? {
            let held = |s: Shell| -> Result<Shell, SohError> { Ok(Shell { faces: if let Some(top) = o.lowered_ft { Solid::of_mesh(&s.faces).clip(&[0.0, 0.0, 1.0], top)?.mesh("the walkable space")? } else { s.faces }, ..s }) };
            return Ok(Shells { shells: all.shells.into_iter().map(held).collect::<Result<_, _>>()?, notes: vec![] });
        }
    }
    // A fit looks for floors along z, so a room with its down another way is turned for it.
    let up = up_in(r, &[0.0; 3]);
    let upright = up[2] > 1.0 - 1e-9;
    let turn = if upright { identity() } else {
        let x = unit_across(&up);
        let y = crate::vec3::cross(&up, &x);
        [x[0], y[0], up[0], 0.0, x[1], y[1], up[1], 0.0, x[2], y[2], up[2], 0.0, 0.0, 0.0, 0.0, 1.0]
    };
    let faces = if upright { faces } else { transform_faces(&faces, &invert_affine(&turn)?)? };
    let base = fit_options(r, o);
    let cell = cell_now();
    let mut fit = fit_walked(&faces, &base, cell, &mut |_, _| true)?;
    let mut bent_headroom = false;
    if fit.shells.is_empty() && base.inset_ft > 0.0 {
        fit = fit_walked(&faces, &crate::companion::FitOptions { inset_ft: 0.0, ..base }, cell, &mut |_, _| true)?;
    }
    if fit.shells.is_empty() && base.headroom_ft > PLAYER_CRAWL_FT {
        fit = fit_walked(&faces, &crate::companion::FitOptions { headroom_ft: PLAYER_CRAWL_FT, inset_ft: 0.0, ..base }, cell, &mut |_, _| true)?;
        if !fit.shells.is_empty() {
            bent_headroom = true;
        }
    }
    let mut shells = vec![];
    for s in &fit.shells {
        let mut faces = if upright { s.faces.clone() } else { transform_faces(&s.faces, &turn)? };
        if let Some(top) = o.lowered_ft {
            let held = Solid::of_mesh(&faces).clip(&[0.0, 0.0, 1.0], top)?;
            // A top that would come down to the floor leaves it as it is.
            if held.volume() > 0.5 {
                faces = held.mesh("the walkable space")?;
            }
        }
        shells.push(Shell { key: s.key.clone(), faces });
    }
    let mut notes = fit_notes(&fit);
    if bent_headroom {
        notes.push(format!("{} has low headroom in its current shape, so its walkable space was fitted with reduced clearance ({:.1} ft).", r.name, PLAYER_CRAWL_FT));
    }
    Ok(Shells { shells, notes })
}

/// The default options, but that a crawlspace is as low as those who use it can be, and without walls people walk to the very edge.
pub(super) fn fit_options(r: &RoomRecord, o: &ShellOptions) -> crate::companion::FitOptions {
    let headroom_ft = match (r.crawl, r.crew) {
        (true, true) => CREW_CRAWL_FT,
        (true, false) => PLAYER_CRAWL_FT,
        _ => FIT_DEFAULTS.headroom_ft,
    };
    crate::companion::FitOptions { headroom_ft, inset_ft: o.set_in_ft.unwrap_or(FIT_DEFAULTS.inset_ft).min(FIT_DEFAULTS.inset_ft), ..FIT_DEFAULTS }
}

/// The faces of a body as a model to fit to under a down that turns.
pub(super) fn faces_to_fit(b: &BodyDrawing) -> Result<Arc<Mesh>, SohError> {
    Ok(skin_in_room(b)?.faces)
}
