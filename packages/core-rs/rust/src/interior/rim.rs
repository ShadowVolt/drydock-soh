// SPDX-License-Identifier: MIT
//! The rim of an opening to space without a door: what keeps people from stepping off it, and lets a ship in.
//!
//! **The game tests a ship by one place, its pivot,** and by the rule it has for people: a visiting ship is taken in when its pivot steps
//! from outside the hull to inside along a line that nothing blocks (DaSc::CheckPeerJoin, OpenShoresMain@063e763
//! src/lib/atom/entities/vehicles/dasc.cpp:1930-2007), and aboard it goes on by the same test (DaAtom::CheckCollisionRelativeToAtom, OpenShoresMain@063e763
//! src/lib/atom/entities/base/daatom.cpp:2624-2632). A barrier asks nobody who they are (AuScBarrier::IsPathBlocked, OpenShoresMain@5972fc2
//! src/lib/data/designs/auscparts.cpp:25428-25451). So one across the opening would shut ships out as well. This one stands round it, upright: a pivot that
//! comes up through the opening never meets it, and over its top it goes to any side. It is lower than a room's edge barriers for that.
//!
//! **A thin sheet alone holds nobody for sure.** The game first asks a coarse picture of the part, a pixel half a meter wide with 2 ft of
//! margin, and lets a step end in it when 2.33 ft further on is outside again (AuScSilhouette3d::IsPathBlocked, OpenShoresMain@063e763
//! src/lib/math/auscsilhouette.cpp:114-148). By that rule about one step in three over a ring of plain sheets goes through. A low lip on the far side, an
//! inch high, makes the picture deep enough, and nobody's middle ever meets the lip itself.

use super::links::{up_at, wanted, Joint};
use super::openings::{at_z, box2, to_segment, Opening};
use super::passage::HATCH;
use super::players::largest;
use super::shape::long;
use crate::build::hull::kernel::inside2;
use crate::build::path_frames::col;
use crate::build::room_owned::WantedPart;
use crate::build::shapes::{faces_from_polygons, MIN_EDGE_FT};
use crate::companion::room_look::with_key;
use crate::companion::rooms::link_frame;
use crate::companion::{Companion, LinkEnd, OwnedJob, RoomLink, RoomLinkKind, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::BARRIER;
use crate::model::mat4::{apply_point, apply_vector, invert_affine, multiply, Mat4};
use crate::vec3::{add_scaled, cross, distance, dot, sub, unit_div_or_same, Vec2, Vec3};
use crate::wire::Value;

/// How high the barrier stands over the floor: twice the default human's middle, whatever way they lean. A larger player's ship has it higher.
const RIM_FT: f64 = 6.0;
/// The lip: how far beyond the sheet, how high, and how far past the sheet's two ends, for a step that cuts a corner.
const LIP_BEYOND_FT: f64 = 2.4;
const LIP_FT: f64 = 0.1;
const LIP_PAST_FT: f64 = 3.3;
/// The key of a rim's barrier among its link's parts.
pub const RIM: &str = "rim";

/// The link's own field for it, kept beside those that a version may not know. A boolean is what somebody said. `IN_A_FLOOR`: nobody did, so it is held in a floor alone.
/// None: a joint from before there was such a thing, which stays as it was, open, until it is moved or set.
const HOLD: &str = "hold";
const IN_A_FLOOR: &str = "floor";

/// Whether a link is an opening to space: one to the outside without a door.
pub(super) fn is_to_space(l: &RoomLink) -> bool {
    l.kind == RoomLinkKind::Opening && matches!(l.ends.get(1), Some(LinkEnd::Outside { .. }))
}

/// The link with what was said of its rim; with nothing said, what it has stays, and a new one is held in a floor.
pub(super) fn with_hold(mut l: RoomLink, hold: Option<bool>) -> RoomLink {
    let known = l.extra.as_ref().is_some_and(|x| x.get(HOLD).is_some());
    if is_to_space(&l) && (hold.is_some() || !known) {
        l.extra = with_key(l.extra.take(), HOLD, Some(hold.map_or_else(|| Value::Str(IN_A_FLOOR.to_owned()), Value::Bool)));
    }
    l
}

/// What to say of the rim of a joint made like this one.
pub(super) fn hold_like(l: &RoomLink) -> Option<bool> {
    match l.extra.as_ref().and_then(|x| x.get(HOLD)) {
        _ if !is_to_space(l) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => None,
        None => Some(false),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum In {
    Floor,
    Wall,
    Ceiling,
}

fn place_in(j: &Joint) -> In {
    match dot(&j.up, &col(&j.at, 2)) {
        _ if !j.place.level => In::Wall,
        x if x > 0.0 => In::Floor,
        _ => In::Ceiling,
    }
}

/// Whether the rim is to be held. Nobody falls out through a ceiling.
fn is_held(l: &RoomLink, j: &Joint) -> bool {
    let at = place_in(j);
    is_to_space(l) && at != In::Ceiling && hold_like(l).unwrap_or(at == In::Floor)
}

/// Whether people are kept from going through an opening in a wall, so that no path leads there.
pub(super) fn is_shut_to_people(l: &RoomLink, j: &Joint) -> bool {
    place_in(j) == In::Wall && is_held(l, j)
}

/// How high the barrier of a rim stands in this ship.
pub(super) fn rim_ft(c: &Companion) -> f64 {
    RIM_FT * largest(c).max(1.0)
}

/// A sheet on the line from a to b, `tall` up, that holds whoever steps over it `toward` its far side, with its lip there.
fn sheet(out: &mut Vec<Vec<Vec3>>, [a, b]: [&Vec3; 2], up: &Vec3, toward: &Vec3, tall: f64) {
    let mut quad = |a: &Vec3, b: &Vec3, tall: f64| out.push(vec![*a, *b, add_scaled(b, up, tall), add_scaled(a, up, tall)]);
    quad(a, b, tall);
    let along = unit_div_or_same(&sub(b, a));
    let lip = |p: &Vec3, past: f64| add_scaled(&add_scaled(p, toward, LIP_BEYOND_FT), &along, past);
    quad(&lip(a, -LIP_PAST_FT), &lip(b, LIP_PAST_FT), LIP_FT);
}

/// The barrier at the rim of an opening to space, in the link's frame: round one in a floor; in a wall across its foot, with the way over it free. `floor`: how high the
/// floor is up the opening's own y, as `passage` found it. None where nobody is to be held.
pub(super) fn rim_part(c: &Companion, l: &RoomLink, j: &Joint, floor: Option<f64>) -> Result<Option<WantedPart>, SohError> {
    if !is_held(l, j) {
        return Ok(None);
    }
    let to_link = invert_affine(&j.at)?;
    let up = unit_div_or_same(&apply_vector(&to_link, &j.up));
    let tall = rim_ft(c);
    let mut polys = vec![];
    if j.place.level {
        // On the floor itself, which may slope.
        let line = j.rims[0].clone().unwrap_or_else(|| at_z(&Opening { at: j.at, outline: l.outline.clone() }.straight(), 0.0));
        let mut ring: Vec<Vec3> = vec![];
        for p in line {
            if ring.last().is_none_or(|q| distance(q, &p) >= MIN_EDGE_FT) {
                ring.push(p);
            }
        }
        while ring.len() > 1 && distance(&ring[0], &ring[ring.len() - 1]) < MIN_EDGE_FT {
            ring.pop();
        }
        for (i, a) in ring.iter().enumerate() {
            let b = &ring[(i + 1) % ring.len()];
            // The outline is counterclockwise from above, so its inside is to the left.
            sheet(&mut polys, [a, b], &up, &unit_div_or_same(&cross(&up, &sub(b, a))), tall);
        }
    } else {
        let [lo, hi] = box2(&j.place.outline);
        let high = (floor.unwrap_or(lo[1]) + tall).min(hi[1]) - lo[1];
        if high < MIN_EDGE_FT {
            // It starts over everyone's head.
            return Ok(None);
        }
        let to = multiply(&to_link, &j.place.frame);
        let [a, b] = [lo[0], hi[0]].map(|x| apply_point(&to, &[x, lo[1], 0.0]));
        let [up, out] = [[0.0, 1.0, 0.0], [0.0, 0.0, -1.0]].map(|v| unit_div_or_same(&apply_vector(&to, &v)));
        sheet(&mut polys, [&a, &b], &up, &out, high);
        // Round a floor's opening the other sides make the picture deep from every way it is looked at. Here two cheeks do, in the wall beside the opening.
        for (p, past) in [(&a, -LIP_PAST_FT), (&b, LIP_PAST_FT)] {
            let foot = add_scaled(p, &unit_div_or_same(&sub(&b, &a)), past);
            let far = add_scaled(&foot, &out, LIP_BEYOND_FT);
            polys.push(vec![foot, far, add_scaled(&far, &up, high), add_scaled(&foot, &up, high)]);
        }
    }
    let faces = faces_from_polygons(&polys, Some("the barrier at the opening's rim"))?;
    Ok(Some(wanted(OwnedJob::Edge, RIM, BARRIER, faces, &j.group)))
}

/// What holds people at an opening to space, for the answer. By the barrier that is there: one may have been deleted by hand.
pub(super) fn rim_note(c: &Companion, l: &RoomLink, j: &Joint) -> Option<String> {
    let is_there = l.parts.iter().any(|p| p.job == OwnedJob::Edge && p.key == *RIM && p.part.is_some());
    let (tall, [lo, hi]) = (rim_ft(c), box2(&j.place.outline));
    let over = long(tall);
    match place_in(j) {
        In::Floor if is_there => Some(format!("People can't step off its rim. A ship comes in over the barrier there: its pivot goes {over} over the floor before it moves aside.")),
        In::Floor => Some("People can fall out here, into space.".to_owned()),
        In::Wall if is_there && hi[1] - lo[1] <= tall => Some("People can't step out here. The barrier closes all of the opening, so no ship comes in either.".to_owned()),
        In::Wall if is_there => Some(format!("People can't step out here. A ship comes in over the barrier at its foot, with its pivot {over} over the floor.")),
        In::Ceiling if hold_like(l) == Some(true) => Some("Nobody falls out through a ceiling, so there is no barrier at its rim.".to_owned()),
        _ => None,
    }
}

/// An opening to space in a room's floor, as those see it who go round it.
pub(super) struct Hole {
    /// In the ship, +z up out of the floor.
    pub at: Mat4,
    pub outline: Vec<Vec2>,
    inv: Mat4,
}

impl Hole {
    /// Whether a place over the floor, by a body's height at most, is over the opening or nearer its rim than `near_ft`.
    pub fn is_under(&self, p: &Vec3, near_ft: f64) -> bool {
        const HIGH_FT: f64 = 8.0;
        let q = apply_point(&self.inv, p);
        let flat = [q[0], q[1]];
        let n = self.outline.len();
        (-1.0..=HIGH_FT).contains(&q[2]) && (inside2(&flat, &self.outline) || (0..n).any(|i| to_segment(&flat, &self.outline[i], &self.outline[(i + 1) % n]).0 < near_ft))
    }
}

/// The openings to space in a room's floors, held or not.
pub(super) fn holes_in_floor(d: &Design, c: &Companion, room: &Text) -> Result<Vec<Hole>, SohError> {
    let Some((e, r)) = c.rooms.as_ref().and_then(|e| Some((e, e.rooms.get(room)?))) else { return Ok(vec![]) };
    let mut out = vec![];
    for l in e.links.values().filter(|l| is_to_space(l) && !l.planned && l.gap.is_none()) {
        if !matches!(l.ends.first(), Some(LinkEnd::Room { room: k, .. }) if k == room) {
            continue;
        }
        let Some(at) = link_frame(e, l) else { continue };
        let o = Opening { at, outline: l.outline.clone() };
        if dot(&up_at(d, r, &o.middle())?, &col(&at, 2)) > HATCH {
            out.push(Hole { at, outline: o.straight(), inv: invert_affine(&at)? });
        }
    }
    Ok(out)
}
