// SPDX-License-Identifier: MIT
//! Ladders, stairs and slopes between two floors, of two rooms or of one.
//!
//! Prior art: Revit's stairs hang between a base and a top level: the riser is the rise divided by the fewest steps no higher than the
//! largest allowed, and a level that moves changes the riser before the count. Pitfall: treads worked out one by one, whose
//! rounding leaves a last step of another height. Engines keep an agent's way up apart from what is drawn: a smooth slope over
//! the treads, and a ladder as one straight way with clear floor at both ends (Dagor Engine's notes on ladders, 2025). So here people
//! walk on a sloped floor, and the treads are only seen.
//!
//! **What holds people on a flight** is a barrier, a sheet on the walked line tied to nothing. The void's own sloped floor can't: a fall goes on
//! through every room void under it (AuScDesign::HeightAboveFloor, OpenShoresMain@063e763 src/lib/data/designs/auscdesign.cpp:2952-2998), and the lower
//! room mostly goes on under its stairs. A barrier's face ends the fall (AuScBarrier::BlockSegment, OpenShoresMain@063e763
//! src/lib/data/designs/auscparts.cpp:25750-25777), and stops whoever walks into it from below at the height of their middle (:25671-25684). So one
//! walks under the high end of the stairs, not through the low one, steps on from the side as far as the line is under their middle, and drops off
//! the side. The other way, the wedge under the slope cut out of the lower room, takes the room under the stairs away, adds sloped faces to
//! every walked part it touches, and can't be done to a walked part of the user's.
//!
//! **A flight's ends** each hold their foot's place: origin at the foot, +z up out of that room's floor, +x toward the other foot. The
//! first is the lower. A ladder straight up has its +x at the wall it stands by instead: the way its climber faces. Everything else is worked out from the two, so a floor that moves changes the rise and no more.
//!
//! **Between platforms** (platforms.rs) whose gravity isn't their room's a flight has gravity of its own, the lower platform's, or whoever climbs it would float off: its walked space goes on from the one's
//! into the other's, and the place that has is cut out of the room round them (`flight_hole`), since the game takes one of two spaces that share a place by chance.

use super::extent::refuse;
use super::given::RoomRef;
use super::keep::{made_of, with_made, LinkMade};
use super::make::{fresh_look, look_now};
use super::links::{end_on, group_of_room, in_looks, remake_with_rooms, room_name, up_at, walked_parts};
use super::inside::shells_now;
use super::openings::{plain_part, prism, solid_between, straight_corners, wall_under, Opening, INTO_ROOM_FT};
use super::passage::{frame_of, tied, with_gravity};
use super::platforms::{held_edges, host_of, platform_height, platform_of, platforms_in};
use crate::build::path_frames::col;
use super::runs::run_surfaces;
use super::shape::{heights_at, long, pieces_of, straight_outline};
use super::surfaces::piece_surfaces;
use super::walker::{walk_toward, WalkEnd, MIDDLE_OVER_FEET_FT};
use super::work::Work;
use crate::build::clearances::clearances_ft::HEADROOM_FT;
use crate::build::fresh_look::{all_plain, laid_flat, on_slot, Up};
use crate::build::doorway::{path_up_ft, void_ahead, Reach};
use crate::build::room_owned::WantedPart;
use crate::build::hull::kernel::inside2;
use crate::build::rooms::{list_mesh, num_setting};
use crate::build::shapes::{faces_from_polygons, MIN_EDGE_FT};
use crate::checks::problem::{designer, Problem, Severity};
use crate::companion::room_look::{look_in, with_look, RoomLook};
use crate::companion::rooms::{link_frame, with_new_link};
use crate::companion::{Ceiling, Companion, Corner, GapReason, LinkEnd, OwnedJob, Piece, RoomLink, RoomLinkKind, RoomRecord, RoomSurfaces, RoomsEntry, Slope, Space, Text};
use crate::format::errors::SohError;
use crate::format::part_types::{BARRIER, HULL, MESH, PATH_LADDER, PATH_WALK, ROOM_VOID};
use crate::format::design::Design;
use crate::format::parts::{Part, PartId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::movement::height_above_floor;
use crate::geometry::rasterise::{mesh_tris, tri_normal};
use crate::geometry::rays::find_nearest_face;
use crate::geometry::state::flight_state;
use crate::geometry::voids::is_inside_faces;
use crate::js::jsmath::{acos, cos, sin};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_point, apply_vector, identity, invert_affine, multiply, Mat4};
use crate::planned::Makers;
use crate::vec3::{add_scaled, cross, distance, dot, length, sub, unit_across, unit_div_over, Vec2, Vec3};
use std::sync::Arc;

/// A flight's width, and a ladder's shaft's, unless another is asked for: 1 m.
pub const WIDTH_FT: f64 = FEET_PER_METER;
/// How thick the treads are under the walked line.
const UNDER_FT: f64 = 0.5;

/// A ladder's upper foot is a step away from its top from this far aside.
const OFF_FT: f64 = 0.5;

/// A stair's highest riser unless another is asked for, and the pitch past which a ladder is offered.
pub const RISER_FT: f64 = 0.6;
pub const STEEPEST_DEG: f64 = 45.0;
/// Floors whose downs differ by more than this aren't joined by stairs or a path: nobody can walk them, and the answer says so.
pub const ONE_DOWN_DEG: f64 = 15.0;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("addSteps", |a, _| Ok(Arc::new(AddSteps { spec: a.typed(0, "addSteps: spec")? })));
}

named! {
    pub enum StepsKind { Ladder = "ladder", Stairs = "stairs", Slope = "slope" }
}
by_name!(StepsKind);

bag! {
    /// A point on a room's floor, in the ship.
    pub struct Foot {
        needs { room: RoomRef = "room", at: Vec3 = "at" }
    }
}

bag! {
    /// The same room at both ends is right: its pieces are joined, and it stays one walked part.
    pub struct StepsSpec {
        needs { kind: StepsKind = "kind", from: Foot = "from", to: Foot = "to" }
        may { width: f64 = "width", riser: f64 = "riser" }
    }
}

#[derive(Clone)]
pub struct AddSteps {
    pub spec: StepsSpec,
}

/// Treads between two floors, and the sloped piece people walk in over them, with the sheet that holds them.
#[derive(Clone)]
pub struct Flight {
    pub treads: Arc<Mesh>,
    pub floor: Arc<Mesh>,
    pub walked: Piece,
    pub risers: f64,
    pub riser_ft: f64,
    pub pitch_deg: f64,
}

/// A flight in a frame whose +z is up and whose +x runs from the lower foot toward the upper.
pub fn flight(run_ft: f64, rise_ft: f64, width_ft: f64, riser_ft: f64) -> Result<Flight, SohError> {
    if !(run_ft > 0.1 && rise_ft > 0.01 && width_ft > 0.1 && riser_ft > 0.01) || !(run_ft + rise_ft + width_ft).is_finite() {
        return refuse("steps need some way to go and some way to climb between their two feet");
    }
    // The fewest risers no higher than asked, each worked out from the whole rise, so the last is as high as the rest.
    let n = (rise_ft / riser_ft - 1e-9).ceil().max(1.0);
    let going = run_ft / (n - 1.0).max(1.0);
    let mut profile: Vec<Vec2> = vec![];
    let deep = UNDER_FT.min(run_ft / 2.0);
    if n < 2.0 {
        // One riser: the upper floor's own edge.
        profile.extend([[0.0, 0.0], [run_ft, 0.0], [run_ft, 0.02], [0.0, 0.02]]);
    } else {
        // Under the treads first, then down them from the top, so it runs counterclockwise.
        profile.extend([[0.0, 0.0], [deep, 0.0], [run_ft, rise_ft * (n - 1.0) / n * (1.0 - deep / run_ft)]]);
        for k in (1..n as u32).rev().map(f64::from) {
            let z = rise_ft * k / n;
            profile.extend([[going * k, z], [going * (k - 1.0), z]]);
        }
    }
    let treads = sideways(&profile, width_ft)?;
    let slope = |z: f64| Slope { z, x: rise_ft / run_ft, y: 0.0 };
    let half = width_ft / 2.0;
    let outline = straight_corners(&[[0.0, -half], [run_ft, -half], [run_ft, half], [0.0, half]]);
    let walked = Piece { id: Text::from("steps"), outline, floor: slope(0.0), ceiling: Ceiling::Slope(slope(HEADROOM_FT)) };
    // No thicker than a sheet: a side of it would stop people who come along the flight. Its front is up, as the floor's normal is read off it.
    let floor = faces_from_polygons(&[vec![[0.0, -half, 0.0], [run_ft, -half, rise_ft], [run_ft, half, rise_ft], [0.0, half, 0.0]]], Some("the steps' floor"))?;
    Ok(Flight { treads, floor, walked, risers: n, riser_ft: rise_ft / n, pitch_deg: crate::js::jsmath::atan2(rise_ft, run_ft).to_degrees() })
}

/// A solid with this profile in x and z, across y.
fn sideways(profile: &[Vec2], width_ft: f64) -> Result<Arc<Mesh>, SohError> {
    let m: Mat4 = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    prism(&Opening { at: m, outline: straight_corners(profile) }, -width_ft / 2.0, width_ft / 2.0)
}

/// Steps as the ship has them now: the lower foot's frame, its +x straight toward the upper, and how far that is.
struct Steps {
    frame: Mat4,
    run: f64,
    rise: f64,
    /// The upper foot, and up out of its floor, in that frame.
    top: Vec3,
    top_up: Vec3,
    same_room: bool,
}

fn end_place(e: &RoomsEntry, x: &LinkEnd) -> Option<Mat4> {
    match x {
        LinkEnd::Outside { at } => Some(*at),
        LinkEnd::Room { room, at, .. } => e.rooms.get(room).map(|r| multiply(&r.frame, at)),
    }
}

fn steps_of(e: &RoomsEntry, l: &RoomLink) -> Result<Option<Steps>, SohError> {
    let [a, b] = &l.ends[..] else { return Ok(None) };
    let (Some(pa), Some(pb)) = (end_place(e, a), end_place(e, b)) else { return Ok(None) };
    let (z, from) = (col(&pa, 2), col(&pa, 3));
    let to = sub(&col(&pb, 3), &from);
    let rise = dot(&to, &z);
    let flat = add_scaled(&to, &z, -rise);
    // A ladder leads off to a foot this far aside; a nearer one is straight over the lower, and its climber faces as first set.
    let run = Some(length(&flat)).filter(|r| l.kind != RoomLinkKind::Ladder || *r > OFF_FT).unwrap_or(0.0);
    let x = unit_div_over(&flat, run, 1e-6).unwrap_or_else(|| col(&pa, 0));
    let frame = frame_of(&x, &cross(&z, &x), &z, &from);
    let up = col(&pb, 2);
    let same_room = matches!((a, b), (LinkEnd::Room { room: r, .. }, LinkEnd::Room { room: s, .. }) if r == s);
    Ok(Some(Steps { frame, run, rise, top: [run, 0.0, rise], top_up: [0, 1, 2].map(|k| dot(&col(&frame, k), &up)), same_room }))
}

/// Whether the steps' two feet still have a climb between them.
pub(super) fn steps_gap(w: &Work, l: &RoomLink) -> Result<Option<(GapReason, Vec3)>, SohError> {
    let Some(s) = steps_of(&w.rooms(), l)? else { return Ok(Some((GapReason::FarEndGone, [0.0; 3]))) };
    let at = col(&s.frame, 3);
    if s.rise < 0.01 {
        return Ok(Some((GapReason::Height, at)));
    }
    Ok((l.kind != RoomLinkKind::Ladder && s.run <= 0.1).then_some((GapReason::TurnsBack, at)))
}

fn width_of(made: &LinkMade) -> f64 {
    made.width.unwrap_or(WIDTH_FT)
}

/// A hole along z in a flight's frame.
fn hatch(s: &Steps, x: Vec2, half: f64, z: f64) -> Opening {
    let at = multiply(&s.frame, &crate::model::mat4::translation(&[0.0, 0.0, z]));
    Opening { at, outline: straight_corners(&[[x[0], -half], [x[1], -half], [x[1], half], [x[0], half]]) }
}

/// Where a ladder's shaft or a stairwell goes through the floors between two rooms, over how much of its run.
fn well(l: &RoomLink, s: &Steps, made: &LinkMade) -> Option<(Vec2, f64)> {
    let half = width_of(made) / 2.0;
    if s.same_room {
        return None;
    }
    if l.kind == RoomLinkKind::Ladder {
        return Some(([-half, half], half));
    }
    // Where someone on the slope would have their head in the floor above.
    let from = s.run * (1.0 - (HEADROOM_FT / s.rise).min(1.0));
    Some(([from, s.run], half))
}

// ------------------------------------------------------------------ through the walls between two rooms beside each other

/// A wall turned further from the way than this share isn't one they go through (openings.rs FACING).
const FACING: f64 = 0.2;
/// How high the hole is over the slope: as a new corridor's doors are, so that it fits in a room 3 m high. The walked space through it is higher.
const HOLE_HIGH_FT: f64 = 2.3 * FEET_PER_METER;
/// The hole begins so far under the treads, inside them, so that no edge of the wall shows on them.
const UNDER_TREAD_FT: f64 = 0.05;

/// Where a flight goes through a wall, in the flight's frame.
struct Doorway {
    /// How far along the wall is at the flight's right side, its middle and its left; None where there is no wall.
    at: [Option<f64>; 3],
    /// The hole, its +z into the room.
    hole: Opening,
    top: f64,
}

/// Where three lines along a flight, at its two sides and in its middle, go through some triangles, a body's middle over the slope. With `into`
/// only where they are seen from that side along the flight.
fn crossings(tris: impl Iterator<Item = [Vec3; 3]>, s: &Steps, half: f64, into: Option<f64>) -> [Vec<f64>; 3] {
    let mut out = [vec![], vec![], vec![]];
    let way = [s.run, 0.0, s.rise];
    for t in tris {
        let n = tri_normal(&t);
        if !(n[0].abs() >= FACING) || into.is_some_and(|k| n[0] * k <= 0.0) || dot(&n, &way).abs() < 1e-9 {
            continue;
        }
        for (k, side) in [-0.999, 0.0, 0.999].into_iter().enumerate() {
            let from = [0.0, side * half, MIDDLE_OVER_FEET_FT];
            let far = dot(&n, &sub(&t[0], &from)) / dot(&n, &way);
            let p = add_scaled(&from, &way, far);
            let beside = |i: usize| dot(&cross(&sub(&t[(i + 1) % 3], &t[i]), &sub(&p, &t[i])), &n);
            if (0.0..=1.0).contains(&far) && ((0..3).all(|i| beside(i) >= -1e-9) || (0..3).all(|i| beside(i) <= 1e-9)) {
                out[k].push(p[0]);
            }
        }
    }
    out
}

/// How high the treads are at a place along a flight, at least.
fn tread_at(l: &RoomLink, s: &Steps, made: &LinkMade, x: f64) -> f64 {
    if l.kind == RoomLinkKind::Slope {
        return s.rise * (x / s.run).clamp(0.0, 1.0);
    }
    // As `flight` lays them.
    let n = (s.rise / made.riser.unwrap_or(RISER_FT) - 1e-9).ceil().max(1.0);
    if n < 2.0 {
        return 0.0;
    }
    let going = s.run / (n - 1.0);
    s.rise * ((x / going - 1e-9).floor() + 1.0).clamp(0.0, n - 1.0) / n
}

/// The wall of one of a flight's two rooms that it goes through, by the room's record: the first from the lower foot, the last before the upper.
/// None where it goes through none, as from floor to floor, and for a room whose walls are a model.
fn doorway_in(l: &RoomLink, s: &Steps, made: &LinkMade, r: &RoomRecord, lower: bool) -> Result<Option<Doorway>, SohError> {
    // The sides of a platform go up to the top of its room, and nobody sees them.
    if platform_of(r).is_some() || s.same_room || l.kind == RoomLinkKind::Ladder || s.run <= 0.1 || s.rise <= 0.01 || s.top_up[2] < cos(ONE_DOWN_DEG.to_radians()) {
        return Ok(None);
    }
    let walls = RoomSurfaces { floor: false, walls: true, ceiling: false };
    let drawn = match &r.seen {
        Space::Run(run) => run_surfaces(run, &walls)?,
        Space::Body(b) => super::body_room::body_surfaces(r, b, &walls)?,
        x if !pieces_of(x).is_empty() => piece_surfaces(pieces_of(x), &walls)?,
        _ => return Ok(None),
    };
    let half = width_of(made) / 2.0;
    let m = multiply(&invert_affine(&s.frame)?, &r.frame);
    let found = crossings(mesh_tris(&drawn.faces).map(|t| t.map(|p| apply_point(&m, &p))), s, half, Some(if lower { -1.0 } else { 1.0 }));
    let at = found.map(|l| l.into_iter().reduce(if lower { f64::min } else { f64::max }));
    let (from, to) = at.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(*x), b.max(*x)));
    if from > to {
        return Ok(None);
    }
    // No lower than the room's own floor, where its wall ends.
    let floor = if lower { 0.0 } else { s.rise };
    let bottom = Some(tread_at(l, s, made, from) - UNDER_TREAD_FT).filter(|z| *z > floor + UNDER_TREAD_FT).unwrap_or(floor);
    let top = s.rise * to / s.run + HOLE_HIGH_FT;
    let (x, z) = if lower { ([0.0, -1.0, 0.0], [-1.0, 0.0, 0.0]) } else { ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0]) };
    let place = frame_of(&x, &[0.0, 0.0, 1.0], &z, &[(from + to) / 2.0, 0.0, 0.0]);
    Ok(Some(Doorway { at, hole: Opening { at: place, outline: straight_corners(&[[-half, bottom], [half, bottom], [half, top], [-half, top]]) }, top }))
}

/// Whether a door or an opening the user made is there already: then the walls have their hole.
fn joint_round(e: &RoomsEntry, s: &Steps, x: f64) -> Result<bool, SohError> {
    let p = apply_point(&s.frame, &[x, 0.0, s.rise * x / s.run + MIDDLE_OVER_FEET_FT]);
    for l in e.links.values().filter(|l| matches!(l.kind, RoomLinkKind::Door | RoomLinkKind::Opening) && l.gap.is_none() && !l.planned) {
        let Some(at) = l.ends.first().and_then(|x| end_place(e, x)) else { continue };
        let q = apply_point(&invert_affine(&at)?, &p);
        let line = Opening { at, outline: l.outline.clone() }.straight();
        if dot(&col(&at, 2), &col(&s.frame, 0)).abs() > FACING && q[2].abs() < 3.0 && crate::build::hull::kernel::inside2(&[q[0], q[1]], &line) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A flight's doorways in the walls of its two rooms, the lower first; none where the user's own joint is.
fn doorways(e: &RoomsEntry, l: &RoomLink, s: &Steps, made: &LinkMade) -> Result<[Option<Doorway>; 2], SohError> {
    let mut out = [None, None];
    for (i, x) in l.ends.iter().enumerate().take(2) {
        let LinkEnd::Room { room, .. } = x else { continue };
        let Some(r) = e.rooms.get(room) else { continue };
        let Some(d) = doorway_in(l, s, made, r, i == 0)? else { continue };
        if joint_round(e, s, d.hole.at[3])? {
            return Ok([None, None]);
        }
        out[i] = Some(d);
    }
    Ok(out)
}

/// The sides and the top of the way between two walls, seen from inside it, in the flight's frame. None where the walls touch, or one has an end there.
fn lining_between(l: &RoomLink, s: &Steps, made: &LinkMade, near: &Doorway, far: &Doorway) -> Vec<Vec<Vec3>> {
    let ([Some(a0), _, Some(a1)], [Some(b0), _, Some(b1)]) = (near.at, far.at) else { return vec![] };
    let half = width_of(made) / 2.0;
    if b0 - a0 < MIN_EDGE_FT || b1 - a1 < MIN_EDGE_FT {
        return vec![];
    }
    // Down into the treads: the upper room's own floor is over them there.
    let low = |x: f64| (tread_at(l, s, made, x) - UNDER_TREAD_FT).max(0.0);
    let polys = [
        [[a0, -half, low(a0)], [a0, -half, near.top], [b0, -half, far.top], [b0, -half, low(b0)]],
        [[a1, half, low(a1)], [b1, half, low(b1)], [b1, half, far.top], [a1, half, near.top]],
        [[a1, half, near.top], [b1, half, far.top], [b0, -half, far.top], [a0, -half, near.top]],
    ];
    polys.iter().flat_map(in_two).collect()
}

fn in_two(q: &[Vec3; 4]) -> [Vec<Vec3>; 2] {
    [vec![q[0], q[1], q[2]], vec![q[0], q[2], q[3]]]
}

/// What stands between the upper room's floor and the flight that comes up through it, beyond that room's wall: a side at each edge of the hole, and
/// for stairs the last riser. The floor is a sheet, so without them one looks under it, past the flight, into space. The hole itself is as wide as the
/// flight and ends where it does. Seen from the way, in the flight's frame.
fn under_the_floor(l: &RoomLink, s: &Steps, made: &LinkMade, far: &Doorway) -> Vec<Vec<Vec3>> {
    let half = width_of(made) / 2.0;
    let slope = l.kind == RoomLinkKind::Slope;
    // The line that all treads reach (`flight`); a little under it, so that no gap shows along them. A ramp ends in the floor, stairs one riser below it.
    let risers = (s.rise / made.riser.unwrap_or(RISER_FT) - 1e-9).ceil().max(1.0);
    let end = if slope { s.rise } else { s.rise * (risers - 1.0) / risers };
    let low = |x: f64| (end * x / s.run - UNDER_TREAD_FT).max(0.0);
    let mut out = vec![];
    for (from, y) in [(far.at[0], -half), (far.at[2], half)] {
        let Some(x) = from.map(|x| x.max(0.0)).filter(|x| s.run - x >= MIN_EDGE_FT && s.rise - low(*x) >= MIN_EDGE_FT) else { continue };
        let mut side: Vec<Vec<Vec3>> = if slope {
            vec![vec![[x, y, low(x)], [x, y, s.rise], [s.run, y, s.rise]]]
        } else {
            in_two(&[[x, y, low(x)], [x, y, s.rise], [s.run, y, s.rise], [s.run, y, low(s.run)]]).into()
        };
        if y > 0.0 {
            side.iter_mut().for_each(|t| t.reverse());
        }
        out.extend(side);
    }
    if !slope {
        let (x, z) = (s.run, low(s.run));
        out.extend(in_two(&[[x, -half, z], [x, -half, s.rise], [x, half, s.rise], [x, half, z]]));
    }
    out
}

/// Hulls, and the modeled walls of the two rooms, that a flight goes through over its whole width: Drydock cuts none of them for steps.
fn walls_left_whole(w: &Work, l: &RoomLink, s: &Steps, made: &LinkMade) -> Result<Vec<PartId>, SohError> {
    let mut modeled: Vec<PartId> = vec![];
    for x in &l.ends {
        let LinkEnd::Room { room, .. } = x else { continue };
        if let Space::Parts(ids) | Space::Hull { ids, .. } | Space::Fit { of: ids, .. } | Space::Filled { of: ids, .. } = &w.room(room)?.seen {
            modeled.extend(ids);
        }
    }
    let to = invert_affine(&s.frame)?;
    let mut out = vec![];
    for p in w.design().parts.iter().filter(|p| p.ty == HULL || modeled.contains(&p.id)) {
        let Some(m) = w.design().parts.held(p.id).filter(|h| h.rev == p.rev).and_then(|p| list_mesh(p)) else { continue };
        if plain_part(w.companion(), p.id).is_none() && crossings(mesh_tris(m).map(|t| t.map(|p| apply_point(&to, &p))), s, width_of(made) / 2.0, None).iter().all(|l| !l.is_empty()) {
            out.push(p.id);
        }
    }
    Ok(out)
}

/// Refuses steps that go through a wall with too little of it for the hole they need, before anything is made.
fn walls_hold(w: &Work, l: &RoomLink) -> Result<(), SohError> {
    let (e, made) = (w.rooms(), made_of(l));
    let Some(s) = steps_of(&e, l)? else { return Ok(()) };
    for (x, d) in l.ends.iter().zip(doorways(&e, l, &s, &made)?) {
        let (LinkEnd::Room { room, .. }, Some(d)) = (x, d) else { continue };
        let r = w.room(room)?;
        let hole = d.hole.moved(&multiply(&invert_affine(&r.frame)?, &s.frame));
        if d.at.contains(&None) || wall_under(w, &r, &hole)?.is_err() {
            let [wide, high] = super::openings::size_of(&hole.outline);
            return refuse(format!("the way goes through a wall of {}, and there is too little wall for the hole it needs, {} wide and {} high. Move the two feet, or make it narrower", r.name, long(wide), long(high)));
        }
    }
    Ok(())
}

/// Whether steps go up from a platform of this room and end neither on another part of its floor nor on this platform: then the ceiling over them is this room's.
pub(super) fn up_from_platform_in(e: &RoomsEntry, l: &RoomLink, room: &Text) -> bool {
    let ends_in = |x: &LinkEnd, k: &Text| matches!(x, LinkEnd::Room { room, .. } if room == k);
    matches!(l.ends.first(), Some(LinkEnd::Room { room: k, .. }) if host_of(e, k).as_ref() == Some(room)) && !l.ends.iter().any(|x| ends_in(x, room))
}

/// Whether steps go on up through the ceiling over their lower foot, that of `room` and `ceiling` feet over the foot where that is known: to a room over it. Not to a platform in the room, or to
/// another floor under that ceiling.
fn through_ceiling(e: &RoomsEntry, l: &RoomLink, s: &Steps, room: &Text, ceiling: Option<f64>) -> Result<bool, SohError> {
    let Some((k, r)) = l.ends.get(1).and_then(|x| if let LinkEnd::Room { room, .. } = x { Some((room, e.rooms.get(room)?)) } else { None }) else { return Ok(true) };
    let Some(ceiling) = ceiling else { return Ok(host_of(e, k).as_ref() != Some(room)) };
    // A room over this one may reach down into it a little: its floor is under the ceiling then, and whoever stands there has their head over it.
    let mut head = 0.0;
    if platform_of(r).is_none() && s.top_up[2] > 0.0 {
        let over = [0.0, INTO_ROOM_FT].into_iter().map(|x| ceiling_over(r, &apply_point(&s.frame, &[s.run + x, 0.0, s.rise]))).collect::<Result<Vec<_>, _>>()?;
        head = over.into_iter().flatten().next().map_or(HEADROOM_FT, |z| z.min(HEADROOM_FT));
    }
    Ok(s.rise + head > ceiling + MIN_EDGE_FT)
}

/// The holes steps need in one room's plain walls, floor or ceiling, in its frame, their +z into it.
pub(super) fn openings_of_steps(e: &RoomsEntry, l: &RoomLink, made: &LinkMade, room: &Text) -> Result<Vec<Opening>, SohError> {
    let Some(s) = steps_of(e, l)? else { return Ok(vec![]) };
    let (Some((x, half)), Some(r)) = (well(l, &s, made), e.rooms.get(room)) else { return Ok(vec![]) };
    let to_room = invert_affine(&r.frame)?;
    let lower = matches!(&l.ends[0], LinkEnd::Room { room: k, .. } if k == room) || up_from_platform_in(e, l, room);
    let wall = doorway_in(l, &s, made, r, lower)?;
    let beside = wall.is_some();
    let [first, second] = doorways(e, l, &s, made)?;
    let mut out: Vec<Opening> = if lower { first } else { second }.into_iter().map(|d| d.hole.moved(&multiply(&to_room, &s.frame))).collect();
    // A hatch joint there makes its own hole.
    if hatch_there(e, &s, x)? {
        return Ok(out);
    }
    let mid = (x[0] + x[1]) / 2.0;
    if lower && beside {
        // Out through the wall, the ceiling is in nobody's way but where their head would be in it.
        if let Some(z) = ceiling_over(r, &col(&s.frame, 3))? {
            let from = s.run * ((z - HOLE_HIGH_FT) / s.rise).max(0.0);
            if from < s.run {
                out.push(hatch(&s, [from, s.run], half, z).turned().moved(&to_room));
            }
        }
        return Ok(out);
    }
    if lower {
        // The lower room's ceiling is under the slab, or far under the other floor where that room hangs head down: its hole faces down. A platform has none of its own.
        let z = ceiling_over(r, &apply_point(&s.frame, &[mid, 0.0, 0.0]))?;
        if platform_of(r).is_none() && through_ceiling(e, l, &s, room, z)? {
            out.push(hatch(&s, x, half, z.unwrap_or(s.rise)).turned().moved(&to_room));
        }
        return Ok(out);
    }
    if s.top_up[2] < 0.0 {
        let z = s.rise - ceiling_over(r, &apply_point(&s.frame, &[mid, 0.0, s.rise]))?.unwrap_or(super::shape::MIDDLE_FT);
        // Head to head, its ceiling is what the ladder comes up through, and the room is still beyond it.
        out.push(hatch(&s, x, half, z).moved(&to_room));
        return Ok(out);
    }
    out.push(hatch(&s, x, half, s.rise).moved(&to_room));
    Ok(out)
}

/// How high a room's seen ceiling is over a place on its floor; None where it has no floor of the record's own there.
fn ceiling_over(r: &RoomRecord, at: &Vec3) -> Result<Option<f64>, SohError> {
    let p = apply_point(&invert_affine(&r.frame)?, at);
    Ok(heights_at(pieces_of(&r.seen), &[p[0], p[1]]).into_iter().find(|h| h[0] - 0.5 <= p[2] && p[2] < h[1]).map(|h| h[1] - p[2]))
}

/// Whether a joint in a floor lies round the top of the steps.
fn hatch_there(e: &RoomsEntry, s: &Steps, x: Vec2) -> Result<bool, SohError> {
    let p = apply_point(&s.frame, &[(x[0] + x[1]) / 2.0, 0.0, s.rise]);
    for l in e.links.values().filter(|l| matches!(l.kind, RoomLinkKind::Door | RoomLinkKind::Opening) && l.gap.is_none() && !l.planned) {
        let Some(at) = l.ends.first().and_then(|x| end_place(e, x)) else { continue };
        let q = apply_point(&invert_affine(&at)?, &p);
        let line = Opening { at, outline: l.outline.clone() }.straight();
        if dot(&col(&at, 2), &col(&s.frame, 2)).abs() > super::passage::HATCH && q[2].abs() < 6.0 && crate::build::hull::kernel::inside2(&[q[0], q[1]], &line) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The sloped pieces steps within a room add to its walked space, in the room's frame: what `make::wanted_of_room` walks besides the
/// room's own pieces, so the room stays one walked part. A flight that doesn't run upright in its room gives none.
pub fn pieces_in(c: &Companion, room: &Text) -> Result<Vec<Piece>, SohError> {
    let Some(e) = &c.rooms else { return Ok(vec![]) };
    let Some(r) = e.rooms.get(room) else { return Ok(vec![]) };
    let mut out = vec![];
    for (k, l) in e.links.iter().filter(|(_, l)| matches!(l.kind, RoomLinkKind::Stairs | RoomLinkKind::Slope) && l.gap.is_none()) {
        let Some(s) = steps_of(e, l)?.filter(|s| s.same_room && s.rise > 0.01 && s.run > 0.1) else { continue };
        if !matches!(&l.ends[0], LinkEnd::Room { room: x, .. } if x == room) {
            continue;
        }
        let m = multiply(&invert_affine(&r.frame)?, &s.frame);
        if m[10] < 0.999_999 {
            continue;
        }
        let made = made_of(l);
        let p = flight(s.run, s.rise, width_of(&made), made.riser.unwrap_or(RISER_FT))?.walked;
        let tan = s.rise / s.run;
        let slope = |up: f64| Slope { x: tan * m[0], y: tan * m[4], z: m[11] + up - tan * (m[0] * m[3] + m[4] * m[7]) };
        let outline = p.outline.iter().map(|c| apply_point(&m, &[c.at[0], c.at[1], 0.0])).map(|q| Corner { at: [q[0], q[1]], bulge: None }).collect();
        out.push(Piece { id: k.clone(), outline, floor: slope(0.0), ceiling: Ceiling::Slope(slope(HEADROOM_FT)) });
    }
    Ok(out)
}

// ------------------------------------------------------------------ between platforms

/// How high gravity goes over steps from a platform, at least. On the way down the middle of a tall body comes to 1.26 m over a slope of 35 degrees, and to 1.58 m over one of 45, where it walks off the upper
/// floor.
const OVER_STEPS_FT: f64 = 2.4 * FEET_PER_METER;
/// How far it goes on over the lower platform: whoever comes down fast leaves the foot in the air.
const PAST_FOOT_FT: f64 = FEET_PER_METER;
/// How far it goes into the upper platform's space.
const INTO_TOP_FT: f64 = 0.15;
/// How far under its floor nothing is left of the room round a platform: its slab is as deep.
const UNDER_FLOOR_FT: f64 = 1.0;
/// How far under the steps the place they take in the room goes, and how near the top of it may be to the top of a platform's own place there. Two faces of the two in one plane, or a hair apart, can't
/// be cut out of the room one after the other.
const UNDER_STEPS_FT: f64 = 0.75;
const CLEAR_TOP_FT: f64 = 0.25;
/// How far it stays under what is over the steps, the room's own top or another platform: what is left of the room between the two has to be thick enough to be cut.
const UNDER_TOP_FT: f64 = 0.5;

fn is_steps(l: &RoomLink) -> bool {
    matches!(l.kind, RoomLinkKind::Ladder | RoomLinkKind::Stairs | RoomLinkKind::Slope)
}

/// The room round the platform at each end of a flight, the lower end first. None at an end on no platform, and on one with the down of its room, where all has one gravity.
fn rooms_round(w: &Work, l: &RoomLink) -> Result<[Option<Text>; 2], SohError> {
    let e = w.rooms();
    let mut out = [None, None];
    for (x, out) in l.ends.iter().zip(&mut out) {
        let LinkEnd::Room { room, .. } = x else { continue };
        let Some(host) = host_of(&e, room) else { continue };
        if platform_height(w.design(), w.companion(), room)?.shown {
            *out = Some(host);
        }
    }
    Ok(out)
}

/// The flights that are cut out of a room: those with an end on a platform of it that has a gravity of its own.
pub(super) fn flights_in(w: &Work, host: &Text) -> Result<Vec<Text>, SohError> {
    let mut out = vec![];
    for (k, l) in w.rooms().links.iter().filter(|(_, l)| is_steps(l) && l.gap.is_none() && !l.planned) {
        if rooms_round(w, l)?.iter().flatten().any(|h| h == host) {
            out.push(k.clone());
        }
    }
    Ok(out)
}

/// The place a flight takes in the room round its platforms, closed, in that room's frame: to be cut out of its space as it is. It is `less` feet smaller than the flight's own space at the sides, the top and
/// both ends (PATCH_OVERLAP_FT, or a little else where that can't be cut), and still runs into the places of the platforms it joins, so that no skin is left between them.
pub(super) fn flight_hole(w: &Work, flight: &Text, host: &Text, less: f64) -> Result<Option<Arc<Mesh>>, SohError> {
    let l = w.link(flight)?;
    let round = rooms_round(w, &l)?;
    let Some(s) = steps_of(&w.rooms(), &l)?.filter(|s| s.rise >= 0.01 && (l.kind == RoomLinkKind::Ladder || s.run > 0.1)) else { return Ok(None) };
    if !round.iter().flatten().any(|h| h == host) {
        return Ok(None);
    }
    let made = made_of(&l);
    let line = side_view(&l, &s, &made, &round, high_over(w, &l, &s, &made, &round)?, Some(less));
    let to = multiply(&invert_affine(&w.room(host)?.frame)?, &s.frame);
    crate::model::transform::transform_faces(&sideways(&line, width_of(&made) - 2.0 * less)?, &to).map(Some)
}

/// The space of a flight with a gravity of its own from the side, in x and z of its frame, counterclockwise. With `less` the place it takes in the room round it instead.
fn side_view(l: &RoomLink, s: &Steps, made: &LinkMade, round: &[Option<Text>; 2], tall: f64, less: Option<f64>) -> Vec<Vec2> {
    let (by, under) = less.map_or((0.0, 0.0), |x| (x, UNDER_STEPS_FT));
    let past = |i: usize, on: f64| if round[i].is_some() { on - by } else { INTO_ROOM_FT - by };
    let (foot, top, high) = (past(0, PAST_FOOT_FT), past(1, INTO_TOP_FT), tall - by);
    let (run, rise) = (s.run, s.rise);
    if l.kind != RoomLinkKind::Ladder {
        // The space ends a little under the upper floor, as every flight's does (`wanted_of_steps`). The place it takes goes on up the slope: none of its faces lies in one of the platform's place.
        let end = if less.is_some() { rise + top * rise / run } else { rise - 0.02 };
        let over = if less.is_some() { end } else { rise };
        return vec![[-foot, -under], [0.0, -under], [run, rise - under], [run + top, end - under], [run + top, over + high], [run, rise + high], [0.0, high], [-foot, high]];
    }
    let half = width_of(made) / 2.0 - by;
    if s.top_up[2] < 0.0 {
        // Head to head: up to where the other platform's gravity begins.
        let end = rise - tall - by;
        return vec![[-half, -under], [half, -under], [half, end], [-half, end]];
    }
    if s.run + top <= half {
        // Up through the upper floor, or close beside it: then one stands over the ladder's own top as well.
        let end = if s.run > 0.0 { rise + high } else { rise + INTO_ROOM_FT - by };
        return vec![[-half, -under], [half, -under], [half, end], [-half, end]];
    }
    // Up beside the upper floor, and over to it.
    vec![[-half, -under], [half, -under], [half, rise - under], [s.run + top, rise - under], [s.run + top, rise + high], [-half, rise + high]]
}

/// How high the gravity of a flight goes over its steps: what the lower platform has and OVER_STEPS_FT at least, but under the top of the room and under every platform over the way. Of a ladder between two
/// platforms head to head: how high the upper one's goes.
fn high_over(w: &Work, l: &RoomLink, s: &Steps, made: &LinkMade, round: &[Option<Text>; 2]) -> Result<f64, SohError> {
    const EVERY_FT: f64 = 2.0;
    const OFF_FLOOR_FT: f64 = 0.1;
    let e = w.rooms();
    let on = |i: usize| match (&round[i], l.ends.get(i)) {
        (Some(_), Some(LinkEnd::Room { room, .. })) => Some(room),
        _ => None,
    };
    let own = |i: usize| on(i).map_or(Ok(0.0), |k| Ok::<_, SohError>(platform_height(w.design(), w.companion(), k)?.ft));
    let ladder = l.kind == RoomLinkKind::Ladder;
    if ladder && s.top_up[2] < 0.0 {
        return Ok((own(1)? - INTO_TOP_FT).clamp(0.0, s.rise / 2.0));
    }
    let (tops, mut high) = ([own(0)?, own(1)?], OVER_STEPS_FT.max(own(0)?));
    high = tops.iter().fold(high, |high, top| if (high - top).abs() < CLEAR_TOP_FT { top + CLEAR_TOP_FT } else { high });
    // Places on the way, at its middle and its two sides.
    let half = width_of(made) / 2.0;
    let from = if ladder { 0.0 } else { -PAST_FOOT_FT };
    let n = ((s.run - from) / EVERY_FT).ceil().max(1.0);
    let ways = (0..=n as u32).map(|i| from + (s.run - from) * f64::from(i) / n);
    let places: Vec<Vec3> = ways.flat_map(|x| [-half, 0.0, half].map(|y| [x, y, if ladder { s.rise } else { s.rise * (x / s.run).max(0.0) }])).collect();
    // From here on it comes up through the floor of the upper platform.
    let through = well(l, s, made).map(|x| x.0[0]);
    for (i, host) in round.iter().enumerate() {
        let Some(host) = host.as_ref().filter(|h| i == 0 || round[0].as_ref() != Some(*h)) else { continue };
        let to = multiply(&invert_affine(&w.room(host)?.frame)?, &s.frame);
        let up = apply_vector(&to, &[0.0, 0.0, 1.0]);
        let shells = shells_now(w, host)?;
        for p in &places {
            let at = apply_point(&to, &[p[0], p[1], p[2] + OFF_FLOOR_FT]);
            if let Some(h) = shells.iter().find(|m| is_inside_faces(m, &at)).and_then(|m| find_nearest_face(m, &at, &up)) {
                high = high.min(dot(&sub(&h.loc, &at), &up) + OFF_FLOOR_FT - UNDER_TOP_FT);
            }
        }
        for k in platforms_in(&e, host).iter().filter(|k| on(0) != Some(*k)) {
            let o = w.room(k)?;
            let Some(outline) = pieces_of(&o.seen).first().map(|p| straight_outline(&p.outline, 0.5).0) else { continue };
            let to = multiply(&invert_affine(&o.frame)?, &s.frame);
            let up = apply_vector(&to, &[0.0, 0.0, 1.0]);
            if up[2].abs() < 1e-6 {
                continue;
            }
            for p in places.iter().filter(|p| on(1) != Some(k) || through.is_none_or(|x| p[0] < x)) {
                let at = apply_point(&to, p);
                let far = -at[2] / up[2];
                if far > OFF_FLOOR_FT && inside2(&[at[0] + up[0] * far, at[1] + up[1] * far], &outline) {
                    high = high.min(far - UNDER_FLOOR_FT - UNDER_TOP_FT);
                }
            }
        }
    }
    // Lower again where something over the way left it at one of the two tops.
    high = tops.iter().fold(high, |high, top| if (high - top).abs() < CLEAR_TOP_FT - 1e-9 { top - CLEAR_TOP_FT } else { high });
    Ok(high.max(1.0))
}

/// Where a room round the platforms still has a space of its own in that of a flight with gravity, in the ship: whoever is there is in the one or the other by chance, goes up and floats off on the way
/// down. None where the flight is cut out of it, and for one without gravity of its own.
fn floats_on(w: &Work, l: &RoomLink) -> Result<Option<Vec3>, SohError> {
    let round = rooms_round(w, l)?;
    if round.iter().all(Option::is_none) {
        return Ok(None);
    }
    let Some(s) = steps_of(&w.rooms(), l)?.filter(|s| s.rise > 0.01 && (l.kind == RoomLinkKind::Ladder || s.run > 2.0 * NEAR_FOOT_FT)) else { return Ok(None) };
    let mut spaces: Vec<Arc<Part>> = vec![];
    for (i, host) in round.iter().enumerate() {
        if let Some(host) = host.as_ref().filter(|h| i == 0 || round[0].as_ref() != Some(*h)) {
            spaces.extend(walked_parts(w.design(), &*w.room(host)?));
        }
    }
    let half = width_of(&made_of(l)) / 2.0;
    let ladder = l.kind == RoomLinkKind::Ladder;
    let long = if ladder { s.rise } else { s.run };
    let n = (long - 2.0 * NEAR_FOOT_FT).ceil().max(1.0);
    for i in 0..=n as u32 {
        let t = NEAR_FOOT_FT + (long - 2.0 * NEAR_FOOT_FT).max(0.0) * f64::from(i) / n;
        for (y, over) in [-0.8, 0.0, 0.8].iter().flat_map(|y| [0.5, MIDDLE_OVER_FEET_FT].map(|z| (y * half, z))) {
            let p = apply_point(&s.frame, &if ladder { [0.0, y, t] } else { [t, y, s.rise * t / s.run + over] });
            if spaces.iter().filter_map(|v| list_mesh(v)).any(|m| is_inside_faces(m, &p)) {
                return Ok(Some(p));
            }
        }
    }
    Ok(None)
}

/// Whether the sides of a flight are held: where somebody holds the edge of its lower platform that it leaves by, or of its upper one when the lower end is on none.
fn sides_held(w: &Work, l: &RoomLink, round: &[Option<Text>; 2]) -> Result<bool, SohError> {
    for (x, host) in l.ends.iter().zip(round) {
        let (LinkEnd::Room { room, at, .. }, Some(_)) = (x, host) else { continue };
        let (r, foot) = (w.room(room)?, col(at, 3));
        let Some(p) = pieces_of(&r.seen).first() else { continue };
        let (line, sides) = straight_outline(&p.outline, 0.5);
        let far = |i: usize| {
            let (a, b) = (line[i], line[(i + 1) % line.len()]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let t = (((foot[0] - a[0]) * d[0] + (foot[1] - a[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-12)).clamp(0.0, 1.0);
            crate::js::jsmath::hypot2(foot[0] - a[0] - d[0] * t, foot[1] - a[1] - d[1] * t)
        };
        let Some(side) = (0..line.len()).min_by(|a, b| far(*a).total_cmp(&far(*b))).and_then(|i| sides.get(i)) else { continue };
        return Ok(held_edges(&r).contains(&Text::from(format!("{}.{side}", p.id))));
    }
    Ok(false)
}

/// Where flights meet the floor of a room: for each with an end there the stretch it goes over, as wide as it is, on the floor and in the room's frame. No edge is held across one.
pub(super) fn feet_at(e: &RoomsEntry, room: &Text) -> Result<Vec<[Vec3; 4]>, SohError> {
    const PAST_FT: f64 = 0.5;
    let Some(r) = e.rooms.get(room) else { return Ok(vec![]) };
    let to_room = invert_affine(&r.frame)?;
    let mut out = vec![];
    for l in e.links.values().filter(|l| is_steps(l) && l.gap.is_none() && !l.planned) {
        let Some(s) = steps_of(e, l)?.filter(|s| s.run > 0.1 && s.rise > 0.01) else { continue };
        let half = width_of(&made_of(l)) / 2.0;
        // As far as somebody on that floor has the steps before them and not over their head, or under them and not far down.
        let near = if l.kind == RoomLinkKind::Ladder { s.run } else { s.run * (HEADROOM_FT / s.rise).min(1.0) };
        for (i, x) in l.ends.iter().enumerate().take(2) {
            if !matches!(x, LinkEnd::Room { room: k, .. } if k == room) || i == 0 && l.kind == RoomLinkKind::Ladder {
                continue;
            }
            let ([a, b], z) = if i == 0 { ([-PAST_FT, near], 0.0) } else { ([s.run - near, s.run + PAST_FT], s.rise) };
            let to = multiply(&to_room, &s.frame);
            out.push([[a, -half, z], [b, -half, z], [b, half, z], [a, half, z]].map(|p| apply_point(&to, &p)));
        }
    }
    Ok(out)
}

/// The parts of a ladder, stairs or slope: a ladder is stored bottom first, with a path joint at each end and headroom through any
/// hatch.
pub fn wanted_of_steps(w: &Work, key: &Text) -> Result<Vec<WantedPart>, SohError> {
    let l = w.link(key)?;
    let e = w.rooms();
    let Some(s) = steps_of(&e, &l)? else { return Ok(vec![]) };
    let Some(owner) = link_frame(&e, &l) else { return Ok(vec![]) };
    let made = made_of(&l);
    let to = multiply(&invert_affine(&owner)?, &s.frame);
    let LinkEnd::Room { room, .. } = &l.ends[0] else { return Ok(vec![]) };
    let r = w.room(room)?;
    let group = group_of_room(w.design(), &r);
    let mut voids = walked_parts(w.design(), &r);
    let round = rooms_round(w, &l)?;
    // Its gravity's height, where it has one of its own.
    let own = if round.iter().any(Option::is_some) { Some(high_over(w, &l, &s, &made, &round)?) } else { None };
    if let (Some(LinkEnd::Room { room, .. }), true) = (l.ends.get(1), own.is_some()) {
        // Up from where people float, it has the upper platform's gravity.
        voids.extend(walked_parts(w.design(), &*w.room(room)?));
        voids.sort_by_key(|v| num_setting(v, "gravity") != Some(1.0));
    }
    let like = voids.first();
    let half = width_of(&made) / 2.0;
    // Steps show what the lower room's floor does, and a ladder is no floor. Both are plain in a plain room.
    let below = look_now(w.design(), &r.extra, &r.parts);
    let look = look_in(&l.extra).map(|x| RoomLook { floor: below.map_or(0, |y| y.floor), plain: below.is_some_and(|y| y.plain), ..x });
    let in_tiles = |m: Arc<Mesh>| match &look {
        Some(x) if x.plain => all_plain(&laid_flat(&m, Up::Z, x.feet)),
        Some(x) if l.kind == RoomLinkKind::Ladder => laid_flat(&m, Up::Z, x.feet),
        Some(x) => on_slot(&laid_flat(&m, Up::Z, x.feet), x.floor),
        None => m,
    };
    let mut out = vec![];
    let ends = |a: Vec3, b: Vec3| Some([apply_point(&to, &a), apply_point(&to, &b)]);
    let mut put = |job: OwnedJob, key: &str, ty: u8, faces: Option<Arc<Mesh>>, ends: Option<[Vec3; 2]>| {
        let settings = like.filter(|_| ty == ROOM_VOID).map_or_else(JsMap::new, |v| with_gravity(tied(None), v));
        let group = if matches!(ty, PATH_WALK | PATH_LADDER) { String::new() } else { group.clone() };
        let facing = (ty == PATH_LADDER).then(|| col(&to, 0));
        out.push(WantedPart { job, key: key.to_owned(), ty, faces, ends, facing, group, settings, surfaces: None });
    };
    let up = path_up_ft();
    if l.kind == RoomLinkKind::Ladder {
        // Straight up over its foot, to the height crew walk at in the other room, whichever way that is up.
        let high = s.rise + s.top_up[2] * up;
        put(OwnedJob::Path, "ladder", PATH_LADDER, None, ends([0.0, 0.0, up], [0.0, 0.0, high]));
        if s.run > 0.0 && l.crew {
            put(OwnedJob::Path, "off", PATH_WALK, None, ends([0.0, 0.0, high], add_scaled(&s.top, &s.top_up, up)));
        }
        if let Some(high) = own {
            let line = side_view(&l, &s, &made, &round, high, None);
            put(OwnedJob::Doorway, "shaft", ROOM_VOID, Some(crate::model::transform::transform_faces(&sideways(&line, 2.0 * half)?, &to)?), None);
        } else if let Some((x, half)) = well(&l, &s, &made) {
            if !hatch_there(&e, &s, x)? {
                if let Some([lo, hi]) = between_voids(w, &l, &s)? {
                    let line = [[x[0], -half], [x[1], -half], [x[1], half], [x[0], half]];
                    let shaft = solid_between(&super::openings::at_z(&line, hi), &super::openings::at_z(&line, lo), &to, "can't make the ladder's shaft")?;
                    put(OwnedJob::Doorway, "shaft", ROOM_VOID, Some(shaft), None);
                }
            }
        }
        // Rails and rungs before the climber, who faces along +x of the flight: drawn with +y as that way.
        let m = multiply(&to, &[0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        let bar = |a: Vec3, b: Vec3| crate::format::build::box_faces(&a, &b);
        let side = 0.65f64.min(half);
        let mut all = vec![bar([-side - 0.05, 0.6, 0.0], [-side + 0.05, 0.7, s.rise]), bar([side - 0.05, 0.6, 0.0], [side + 0.05, 0.7, s.rise])];
        let n = (s.rise / 1.0).ceil().max(2.0);
        all.extend((1..n as u32).map(|k| f64::from(k) * s.rise / n).map(|z| bar([-side + 0.05, 0.62, z - 0.03], [side - 0.05, 0.68, z + 0.03])));
        let rungs = crate::model::transform::transform_faces(&crate::build::door_motion::joined(&all), &m)?;
        put(OwnedJob::Steps, "rungs", MESH, Some(in_tiles(rungs)), None);
        return Ok(out);
    }
    let f = flight(s.run, s.rise, 2.0 * half, made.riser.unwrap_or(RISER_FT))?;
    let seen = if l.kind == RoomLinkKind::Slope {
        let t = UNDER_FT;
        sideways(&[[0.0, 0.0], [t.min(s.run / 2.0), 0.0], [s.run, s.rise - t.min(s.rise)], [s.run, s.rise]], 2.0 * half)?
    } else {
        f.treads
    };
    put(OwnedJob::Steps, "treads", MESH, Some(in_tiles(crate::model::transform::transform_faces(&seen, &to)?)), None);
    put(OwnedJob::Steps, "floor", BARRIER, Some(crate::model::transform::transform_faces(&f.floor, &to)?), None);
    if let (Some(high), true) = (own, sides_held(w, &l, &round)?) {
        for (key, y) in [("left", half), ("right", -half)] {
            let quad = [[0.0, y, 0.0], [s.run, y, s.rise], [s.run, y, s.rise + high], [0.0, y, high]];
            let m = faces_from_polygons(&in_two(&quad), Some("the barriers beside the steps"))?;
            put(OwnedJob::Steps, key, BARRIER, Some(crate::model::transform::transform_faces(&m, &to)?), None);
        }
    }
    let [near, far] = doorways(&e, &l, &s, &made)?;
    if let Some(far) = &far {
        let mut tris = near.as_ref().map_or_else(Vec::new, |near| lining_between(&l, &s, &made, near, far));
        // A hatch joint of the user's round the top has its own sides.
        if !well(&l, &s, &made).map_or(Ok(true), |(x, _)| hatch_there(&e, &s, x))? {
            tris.extend(under_the_floor(&l, &s, &made, far));
        }
        if !tris.is_empty() {
            let m = faces_from_polygons(&tris, Some("can't line the way through the walls"))?;
            let hole = near.map(|x| Ok::<_, SohError>(x.hole.moved(&multiply(&invert_affine(&r.frame)?, &s.frame)))).transpose()?;
            let wall = hole.map(|x| wall_under(w, &r, &x)).transpose()?.and_then(Result::ok);
            let m = crate::model::transform::transform_faces(&wall.map_or(m.clone(), |x| in_looks(&m, &x.attr)), &to)?;
            put(OwnedJob::Lining, "lining", MESH, Some(look.as_ref().map_or(m.clone(), |x| laid_flat(&m, Up::Z, x.feet))), None);
        }
    }
    let upright = multiply(&invert_affine(&r.frame)?, &s.frame)[10] >= 0.999_999;
    if let Some(high) = own {
        let line = side_view(&l, &s, &made, &round, high, None);
        put(OwnedJob::Doorway, "walked", ROOM_VOID, Some(crate::model::transform::transform_faces(&sideways(&line, 2.0 * half)?, &to)?), None);
    } else if !s.same_room || !upright {
        // Level for a little at both feet, inside the two rooms' own walked spaces, then one smooth slope.
        // The far end lies 0.02 ft under the upper floor: in its very plane the game takes it for met, and nobody walking down falls onto it.
        let (i, h) = (INTO_ROOM_FT, HEADROOM_FT);
        let line = [[-i, 0.0], [0.0, 0.0], [s.run, s.rise], [s.run + i, s.rise - 0.02], [s.run + i, s.rise + h], [s.run, s.rise + h], [0.0, h], [-i, h]];
        put(OwnedJob::Doorway, "walked", ROOM_VOID, Some(crate::model::transform::transform_faces(&sideways(&line, 2.0 * half)?, &to)?), None);
    }
    if l.crew {
        // A little past each foot, or as far as people can stand there: a foot near a wall is where nobody walks.
        let past = |i: usize| -> Result<f64, SohError> {
            let LinkEnd::Room { room, .. } = &l.ends[i] else { return Ok(INTO_ROOM_FT) };
            let voids = walked_parts(w.design(), &*w.room(room)?);
            let (k, x, z) = if i == 0 { (-1.0, 0.0, up) } else { (1.0, s.run, s.rise + up) };
            let way = |k: f64| col(&s.frame, 0).map(|a| a * k);
            // The game's ray takes a plane it begins in for met, wherever the face in it is. So where the steps run in line with a side of the space, in a ship that is turned, rounding can have
            // that side end the space at once. A hair beside it, it doesn't.
            const AT_ONCE_FT: f64 = 0.01;
            const BESIDE_FT: f64 = 0.05;
            let line = |y: f64| void_ahead(&voids, &apply_point(&s.frame, &[x, y, z]), &way(k)).filter(|r| r.entry == 0.0);
            let goes_on = |r: &Reach| r.exit > AT_ONCE_FT;
            let middle = line(0.0);
            let out = if middle.as_ref().is_some_and(|r| !goes_on(r)) { [BESIDE_FT, -BESIDE_FT].into_iter().filter_map(line).find(goes_on).or(middle) } else { middle };
            let back = || void_ahead(&voids, &apply_point(&s.frame, &[x, 0.0, z]), &way(-k)).filter(|r| r.entry < s.run / 2.0);
            Ok(match out {
                Some(r) => INTO_ROOM_FT.min(r.exit / 2.0),
                None => back().map_or(INTO_ROOM_FT, |r| -(r.entry + 0.1)),
            })
        };
        let (a, b) = (past(0)?, past(1)?);
        // On the slope itself where a foot is drawn in.
        let over = |x: f64| (x / s.run).clamp(0.0, 1.0) * s.rise + up;
        put(OwnedJob::Path, "path", PATH_WALK, None, ends([-a, 0.0, over(-a)], [s.run + b, 0.0, over(s.run + b)]));
    }
    Ok(out)
}

/// How near its feet a flight isn't asked: the floors of its rooms begin there.
const NEAR_FOOT_FT: f64 = 0.3;

/// steps-not-walked: stairs and slopes that don't hold whoever stands on them, or that a walk up or down them doesn't get over (walker.rs
/// `walk_toward`, the game's own rules). Not asked of a joint that is apart, and not where the two downs differ too far to walk between:
/// the edit says that. A draft for the owner's text pass.
pub fn steps_problems(d: &Arc<Design>, c: &Companion) -> Result<Vec<Problem>, SohError> {
    let mut out = vec![];
    let Some(e) = &c.rooms else { return Ok(out) };
    let told = |l: &RoomLink| {
        let names: Vec<String> = l.ends.iter().filter_map(|x| if let LinkEnd::Room { room, .. } = x { e.rooms.get(room) } else { None }).map(|r| r.name.to_string()).collect();
        (names, l.parts.iter().filter_map(|p| p.part).collect::<Vec<PartId>>())
    };
    let mut floats: Vec<*const RoomLink> = vec![];
    if e.rooms.values().any(|r| platform_of(r).is_some()) {
        let w = Work::reading(&State::new(d.clone(), Arc::new(c.clone())))?;
        for l in e.links.values().filter(|l| is_steps(l) && l.gap.is_none() && !l.planned) {
            let Some(at) = floats_on(&w, l)? else { continue };
            let what = match l.kind {
                RoomLinkKind::Ladder => "ladder",
                RoomLinkKind::Stairs => "stairs",
                _ => "slope",
            };
            let (names, parts) = told(l);
            let why = "The room round the platforms goes on through them, and nothing holds people down in it: they get up, and float off on the way down.";
            let fix = format!("Move the {what} half a foot to the side, or make the {what} half a foot wider or narrower.");
            out.push(Problem { points: Some(vec![at]), ..designer("steps-not-walked", Severity::Warning, format!("People float off the {what} between {}", names.join(" and ")), why.to_owned(), fix, &parts) });
            floats.push(Arc::as_ptr(l));
        }
    }
    for l in e.links.values().filter(|l| matches!(l.kind, RoomLinkKind::Stairs | RoomLinkKind::Slope) && l.gap.is_none() && !l.planned && !floats.contains(&Arc::as_ptr(l))) {
        let Some(s) = steps_of(e, l)?.filter(|s| s.rise > 0.01 && s.run > 2.0 * NEAR_FOOT_FT && s.top_up[2] >= cos(ONE_DOWN_DEG.to_radians())) else { continue };
        let up = col(&s.frame, 2);
        let over = |x: f64| apply_point(&s.frame, &[x, 0.0, s.rise * x / s.run + MIDDLE_OVER_FEET_FT]);
        let (a, b) = (NEAR_FOOT_FT, s.run - NEAR_FOOT_FT);
        let n = (b - a).ceil().max(1.0);
        let mut falls = None;
        for x in (0..=n as u32).map(|i| a + (b - a) * f64::from(i) / n) {
            if height_above_floor(d, &over(x), flight_state(), Some(&up))? > MIDDLE_OVER_FEET_FT + NEAR_FOOT_FT {
                falls = Some(over(x));
                break;
            }
        }
        let stopped = || -> Result<bool, SohError> { Ok(walk_toward(d, &over(a), &over(b), flight_state())? != WalkEnd::Arrives || walk_toward(d, &over(b), &over(a), flight_state())? != WalkEnd::Arrives) };
        let (why, fix, at) = match falls {
            Some(at) => ("Whoever steps on them falls through to the floor below, and crew sent this way don't arrive.", "Delete them and add them again, which brings back the barrier that holds people on them.", at),
            None if stopped()? => ("Something on the way stops people between their two ends.", "Move what is in the way, or put the steps elsewhere.", over(s.run / 2.0)),
            None => continue,
        };
        let (names, parts) = told(l);
        let what = if l.kind == RoomLinkKind::Stairs { "stairs" } else { "slope" };
        let of = if s.same_room { format!("in {}", names.join("")) } else { format!("between {}", names.join(" and ")) };
        out.push(Problem { points: Some(vec![at]), ..designer("steps-not-walked", Severity::Warning, format!("Nobody can walk the {what} {of}"), why.to_owned(), fix.to_owned(), &parts) });
    }
    Ok(out)
}

/// From inside the lower room's walked space, over the ladder's foot, to inside the upper's.
fn between_voids(w: &Work, l: &RoomLink, s: &Steps) -> Result<Option<Vec2>, SohError> {
    let mut at = [0.0, s.rise];
    for (i, x) in l.ends.iter().enumerate() {
        let LinkEnd::Room { room, .. } = x else { continue };
        let voids = walked_parts(w.design(), &*w.room(room)?);
        let k = [1.0, -1.0][i];
        // Out of each room toward the other, from where people stand by the ladder.
        let from = if i == 0 { super::shape::MIDDLE_FT } else { s.rise + s.top_up[2] * super::shape::MIDDLE_FT };
        let way = col(&s.frame, 2).map(|a| a * k);
        let hit = void_ahead(&voids, &apply_point(&s.frame, &[0.0, 0.0, from]), &way).filter(|r| r.entry == 0.0);
        at[i] = hit.map_or(at[i], |r| from + k * (r.exit - INTO_ROOM_FT));
    }
    Ok((at[1] - at[0] > 0.1).then_some(at))
}

/// The way to the nearest wall of the space someone stands in at a foot, level there: what a ladder's climber faces.
fn nearest_wall(voids: &[Arc<Part>], foot: &Vec3, up: &Vec3) -> Option<Vec3> {
    let from = add_scaled(foot, up, super::shape::MIDDLE_FT);
    let m = voids.iter().filter_map(|v| list_mesh(v)).find(|m| is_inside_faces(m, &from))?;
    let x = unit_across(up);
    let y = cross(up, &x);
    let ways = (0..24).map(|k| f64::from(k) * std::f64::consts::PI / 12.0).map(|t| add_scaled(&x.map(|a| a * cos(t)), &y, sin(t)));
    let hits = ways.filter_map(|d| find_nearest_face(m, &from, &d)).filter(|h| dot(&h.normal, up).abs() < 0.7);
    let near = hits.min_by(|a, b| distance(&a.loc, &from).total_cmp(&distance(&b.loc, &from)))?;
    let level = add_scaled(&near.normal, up, -dot(&near.normal, up));
    unit_div_over(&level, length(&level), 1e-6).map(|n| n.map(|a| -a))
}

impl Op for AddSteps {
    fn label(&self) -> String {
        match self.spec.kind {
            StepsKind::Ladder => "Add ladder",
            StepsKind::Stairs => "Add stairs",
            StepsKind::Slope => "Add slope",
        }
        .to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        add_steps(&mut w, &self.spec)?;
        Ok(w.finish(before))
    }
}

/// Adds steps on the work so far: `AddSteps`, and those let down from a ledge by hand.
pub(super) fn add_steps(w: &mut Work, s: &StepsSpec) -> Result<Text, SohError> {
    let ok = |x: Option<f64>, least: f64| x.is_none_or(|x| x.is_finite() && x >= least);
    if !ok(s.width, 0.5) || !ok(s.riser, 0.1) {
        return refuse("steps are at least 0.5 ft (0.15 m) wide, with risers of at least 0.1 ft (0.03 m)");
    }
    let mut feet = vec![];
    for f in [&s.from, &s.to] {
        let k = w.key(&f.room)?;
        let up = up_at(w.design(), &*w.room(&k)?, &f.at)?;
        feet.push((k, f.at, up));
    }
    // Each floor lies under the other: on the way from one to the other down would turn over.
    let climb = |i: usize| dot(&sub(&feet[1 - i].1, &feet[i].1), &feet[i].2);
    if dot(&feet[0].2, &feet[1].2) < 0.0 && climb(0) < 0.01 && climb(1) < 0.01 {
        return refuse(format!("The floors of {} and {} lie back to back, so no steps join them. Use a lift", room_name(w, &feet[0].0), room_name(w, &feet[1].0)));
    }
    // The lower first, along the up of the one it was drawn from.
    if dot(&sub(&feet[1].1, &feet[0].1), &feet[0].2) < 0.0 {
        feet.reverse();
    }
    let e = w.rooms();
    let place = |i: usize| -> Result<LinkEnd, SohError> {
        let ((k, at, z), other) = (&feet[i], &feet[1 - i].1);
        let d = sub(other, at);
        let flat = add_scaled(&d, z, -dot(&d, z));
        let to_wall = if s.kind == StepsKind::Ladder && length(&flat) <= OFF_FT { nearest_wall(&walked_parts(w.design(), &*w.room(k)?), at, z) } else { None };
        let x = to_wall.or_else(|| unit_div_over(&flat, length(&flat), 1e-6)).or_else(|| [identity(), *w.room(k).map(|r| r.frame).as_ref().unwrap_or(&identity())].iter().map(|m| cross(&col(m, 1), z)).find_map(|c| unit_div_over(&c, length(&c), 1e-3))).unwrap_or_else(|| unit_across(z));
        end_on(&e, k, &frame_of(&x, &cross(z, &x), z, at))
    };
    let ends = vec![place(0)?, place(1)?];
    let kind = match s.kind {
        StepsKind::Ladder => RoomLinkKind::Ladder,
        StepsKind::Stairs => RoomLinkKind::Stairs,
        StepsKind::Slope => RoomLinkKind::Slope,
    };
    let made = LinkMade { width: s.width, riser: s.riser, ..LinkMade::default() };
    let (e, key) = with_new_link(&e, kind, ends, &mut |l| {
        *l = with_made(l.clone(), &made);
        l.extra = with_look(l.extra.take(), &fresh_look(w.design(), false, false));
    });
    w.set_rooms(e);
    if let Some((why, _)) = steps_gap(w, &*w.link(&key)?)? {
        return refuse(if why == GapReason::Height { "the two feet are at the same height, so there is nothing to climb" } else { "the upper foot is straight over the lower: use a ladder" });
    }
    walls_hold(w, &*w.link(&key)?)?;
    remake_with_rooms(w, &key)?;
    let l = w.link(&key)?;
    if floats_on(w, &l)?.is_some() {
        let what = match s.kind {
            StepsKind::Ladder => "the ladder",
            StepsKind::Stairs => "the stairs",
            StepsKind::Slope => "the slope",
        };
        return refuse(format!("no way down could be kept free for {what} there, so people would float off: something of the room lies right along it. Make {what} half a foot wider or narrower, or move both feet half a foot along the edges"));
    }
    if let Some(x) = steps_of(&w.rooms(), &l)?.filter(|x| !x.same_room && l.kind != RoomLinkKind::Ladder && x.run > 0.1) {
        for id in walls_left_whole(w, &l, &x, &made)? {
            w.note(format!("They go through part {id} as well. Drydock cuts only plain walls for steps, so that cut is yours to make."));
        }
    }
    if let Some(x) = steps_of(&w.rooms(), &l)? {
        let turned = acos(dot(&feet[0].2, &feet[1].2).clamp(-1.0, 1.0)).to_degrees();
        let names = [room_name(w, &feet[0].0), room_name(w, &feet[1].0)];
        if s.kind == StepsKind::Ladder {
            if turned > 90.0 {
                w.note("The two rooms have opposite downs. From reading the game, gravity is off on a ladder, and at the far end people take the other room's down. That is not yet tried in the game.");
            }
        } else {
            let f = flight(x.run, x.rise, width_of(&made), s.riser.unwrap_or(RISER_FT))?;
            if s.kind == StepsKind::Stairs {
                w.note(format!("{} risers of {}.", f.risers, long(f.riser_ft)));
            }
            if turned > ONE_DOWN_DEG {
                w.note(format!("Down in {} and {} differs by {} degrees, so nobody can walk between them on these. A ladder or a lift can join them.", names[0], names[1], turned.round()));
            } else if f.pitch_deg > STEEPEST_DEG {
                w.note(format!("They climb at {} degrees, steeper than people walk well. A ladder fits here better, or move the feet further apart.", f.pitch_deg.round()));
            }
        }
    }
    Ok(key)
}
