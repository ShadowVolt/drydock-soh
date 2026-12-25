// SPDX-License-Identifier: MIT
//! The pads of a transporter station: how many there are and where. The game's designer has the user click each pad's place
//! (OpenShoresMain@063e763 src/lib/designer/commands/spacecraft/systems/ddsctransporterpadlocs.cpp:88-94) and keeps up to 255
//! (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:7235-7242). Here a number does too: the places are then found.
//!
//! What a pad is in play: a point on the floor. Each one sends or brings one person a transport, over at most as many pads as the
//! other end has, and takes one unit from the capacitor (DaCapsule::EnergizeTransporter, OpenShoresMain@063e763
//! src/lib/atom/entities/units/dacapsule.cpp:380-409); a station is worth as many hits as it has pads (OpenShoresMain@063e763
//! src/lib/atom/systems/aushipsystem.cpp:907-912). People stepping on pads beam from the room they stand in, so the pads belong in the
//! station's room void.

use crate::build::crew_spots::{crew_spots, gravity_up_at};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{Part, PartId};
use crate::geometry::movement::{barrier_parts, floor_trace, path_blocked};
use crate::geometry::obstruction::barrier_gate_open;
use crate::geometry::rasterise::part_faces;
use crate::geometry::rays::sight_hits;
use crate::geometry::state::flight_state;
use crate::geometry::voids::{is_inside_faces, void_containing, VoidKind};
use crate::js::jsnum::to_fixed;
use crate::model::args::FromValue;
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::pads::{read_pads, set_pads};
use crate::planned::Makers;
use crate::rev::Rev;
use crate::vec3::{add, add_scaled, cross, distance, dot, scale, sub, unit_div_or_x, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("setStationPads", |a, _| Ok(Arc::new(SetStationPads { id: a.id(0)?, pads: a.typed(1, "setStationPads: pads")? })));
}

/// The pads wanted: where each is, or only how many.
#[derive(Clone)]
pub enum PadsWanted {
    Count(usize),
    At(Vec<Vec3>),
}

/// The count is one byte in the file.
const MAX_PADS: usize = 255;

impl FromValue for PadsWanted {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        match v {
            Value::Num(n) if n.fract() == 0.0 && (0.0..=MAX_PADS as f64).contains(n) => Ok(PadsWanted::Count(*n as usize)),
            Value::List(l) if l.len() <= MAX_PADS => l.iter().enumerate().map(|(i, p)| crate::api::plain::point(p, &format!("{place}[{i}]"))).collect::<Result<_, _>>().map(PadsWanted::At),
            _ => Err(SohError::new(format!("{place} must be a whole number of pads from 0 to {MAX_PADS}, or a list of at most {MAX_PADS} places [x, y, z] on the floor"))),
        }
    }
}

#[derive(Clone)]
pub struct SetStationPads {
    pub id: PartId,
    pub pads: PadsWanted,
}

impl Op for SetStationPads {
    fn label(&self) -> String {
        format!("Set the pads of part {}", self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, change) = set_station_pads(before.design(), self.id, &self.pads)?;
        Ok(Made::new(design, change))
    }
}

/// Between the middles of two pads found here, and from the operator to the nearest: a person's width and some room (a choice).
const APART_FT: f64 = 3.5;
/// How far out from the first place others are looked for, in steps of APART_FT.
const STEPS: i32 = 8;
/// A new station's pads are looked for this far in front of its operator (a choice).
const AHEAD_FT: f64 = 7.0;
/// A pad is on the operator's floor, or a dais or step of this height (a choice).
const STEP_FT: f64 = 1.5;
/// How far over a place its room is looked for, as the game does a station's (crew_spots.rs).
const ROOM_RISE_FT: f64 = 0.5;

/// The room void a person at `at` is in.
fn room_at(d: &Arc<Design>, at: &Vec3, up: &Vec3) -> Result<Option<Rev>, SohError> {
    Ok(void_containing(d, &add_scaled(at, up, ROOM_RISE_FT), flight_state(), Some(&[VoidKind::Room]), None)?.map(|v| v.rev))
}

/// Whether a person can stand on a floor place: nothing across a body's width at three heights, and no barrier round it. Barriers are asked by
/// themselves too: a step that stays inside a thick one crosses none of its faces, and away from the hull, or before there is one, the game
/// tests no step at all (geometry/movement.rs `path_blocker`).
fn is_clear(d: &Arc<Design>, at: &Vec3, x: &Vec3, y: &Vec3, up: &Vec3) -> Result<bool, SohError> {
    let barriers: Vec<_> = barrier_parts(d).0.iter().filter(|b| barrier_gate_open(d, b)).filter_map(|b| part_faces(b)).collect();
    for h in [1.0, 3.0, 5.5] {
        let c = add_scaled(at, up, h);
        if barriers.iter().any(|m| is_inside_faces(m, &c)) {
            return Ok(false);
        }
        for side in [x, y] {
            let (a, b) = (add_scaled(&c, side, -1.0), add_scaled(&c, side, 1.0));
            if barriers.iter().any(|m| sight_hits(m, &a, &b)) || path_blocked(d, &a, &b, flight_state())? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Up to `more` free places on the floor of the station's room, the nearest to its pads first, or to the place in front of it.
fn places(d: &Arc<Design>, p: &Arc<Part>, had: &[Vec3], more: usize) -> Result<Vec<Vec3>, SohError> {
    let no = |why: &str| SohError::new(format!("can't find places for the pads of part {}: {why}. Give the pads as places [x, y, z] on the floor instead", p.id));
    let spots = crew_spots(d, Some(p.id))?;
    let Some(spot) = spots.first() else { return Err(no("its operator's place can't be read")) };
    let up = gravity_up_at(d, &spot.at)?;
    let Some(room) = room_at(d, &spot.at, &up)? else { return Err(no("its operator is in no walkable space")) };
    let floor_of = |over: &Vec3| -> Result<Vec3, SohError> { Ok(add_scaled(over, &up, -floor_trace(d, over, flight_state(), Some(&up))?.h)) };
    let own = floor_of(&add_scaled(&spot.at, &up, ROOM_RISE_FT))?;
    let x = unit_div_or_x(&cross(&spot.facing, &up));
    let y = unit_div_or_x(&cross(&up, &x));
    let start = if had.is_empty() { add_scaled(&own, &y, AHEAD_FT) } else { scale(&had.iter().fold([0.0; 3], |a, b| add(&a, b)), 1.0 / had.len() as f64) };
    // On the grid of the pads there are, so that new ones line up with them.
    let corner = had.first().copied().unwrap_or(start);
    let mut tries: Vec<Vec3> = (-STEPS..=STEPS).flat_map(|j| (-STEPS..=STEPS).map(move |i| (i, j))).map(|(i, j)| add_scaled(&add_scaled(&corner, &x, f64::from(i) * APART_FT), &y, f64::from(j) * APART_FT)).collect();
    tries.sort_by(|a, b| distance(a, &start).total_cmp(&distance(b, &start)));
    let mut out: Vec<Vec3> = vec![];
    for t in tries {
        if out.len() == more {
            break;
        }
        // From a person's middle over the operator's floor, so that a low table or a step is met from above.
        let over = add_scaled(&t, &up, dot(&sub(&own, &t), &up) + 3.0);
        if void_containing(d, &over, flight_state(), Some(&[VoidKind::Room]), None)?.is_none_or(|v| v.rev != room) {
            continue;
        }
        let at = floor_of(&over)?;
        let near = |q: &Vec3| distance(&at, q) < APART_FT - 1e-6;
        if dot(&sub(&at, &own), &up).abs() > STEP_FT || near(&own) || had.iter().chain(&out).any(near) || room_at(d, &at, &up)? != Some(room) || !is_clear(d, &at, &x, &y, &up)? {
            continue;
        }
        out.push(at);
    }
    Ok(out)
}

/// The station with these pads. For a number, the first pads there are stay and new ones are put on the free floor of the
/// station's room.
pub fn set_station_pads(d: &Arc<Design>, id: PartId, wanted: &PadsWanted) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let (Some(p), Some(place)) = (d.parts.held(id), d.parts.place_of(id)) else { return Err(SohError::new(format!("the design has no part {id}"))) };
    let had = read_pads(p);
    // Asked before any place is looked for: another kind of part is refused.
    set_pads(p, &had)?;
    let mut notes = vec![];
    let pads = match wanted {
        PadsWanted::At(at) => {
            let spot = crew_spots(d, Some(id))?.first().map(|s| s.at);
            if let Some(spot) = spot {
                let up = gravity_up_at(d, &spot)?;
                if let Some(room) = room_at(d, &spot, &up)? {
                    let mut out = vec![];
                    for (i, a) in at.iter().enumerate() {
                        if room_at(d, a, &up)? != Some(room) {
                            out.push((i + 1).to_string());
                        }
                    }
                    if !out.is_empty() {
                        notes.push(format!("Not in the station's walkable space, where pads belong: pad {}.", out.join(", ")));
                    }
                }
            }
            at.clone()
        }
        PadsWanted::Count(n) if *n <= had.len() => had[..*n].to_vec(),
        PadsWanted::Count(n) => {
            let more = n - had.len();
            let found = places(d, p, &had, more)?;
            if found.len() < more {
                return Err(SohError::new(format!(
                    "the floor of the station's room has space for {} pads, not {n}: each needs {APART_FT} ft and nothing standing on it. Ask for fewer, or give the pads as places [x, y, z]",
                    had.len() + found.len()
                )));
            }
            let at: Vec<String> = found.iter().map(|q| format!("({})", q.map(|c| to_fixed(c, 1)).join(", "))).collect();
            notes.push(format!("New pads on the floor at {}.", at.join(", ")));
            had.iter().chain(&found).copied().collect()
        }
    };
    if pads == had {
        return Ok((d.clone(), ChangeEvent::parts(vec![], vec![], vec![])));
    }
    let next = set_pads(p, &pads)?;
    Ok((d.with_parts(d.parts.with_replaced(&[(place, next)])), ChangeEvent::parts(vec![], vec![], vec![id]).with_notes(notes)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::testing::said;

    #[test]
    fn pads_are_a_whole_number_or_places() {
        let read = |v: Value| PadsWanted::from_value(&v, "pads");
        assert!(matches!(read(Value::Num(4.0)), Ok(PadsWanted::Count(4))));
        assert!(matches!(read(Value::List(vec![Value::List(vec![Value::Num(1.0), Value::Num(2.0), Value::Num(3.0)])])), Ok(PadsWanted::At(l)) if l == [[1.0, 2.0, 3.0]]));
        for bad in [Value::Num(1.5), Value::Num(256.0), Value::Num(-1.0), Value::Null] {
            assert!(said(read(bad)).contains("from 0 to 255"));
        }
    }
}
