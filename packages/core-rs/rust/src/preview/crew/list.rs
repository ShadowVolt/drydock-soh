// SPDX-License-Identifier: MIT
//! The crew as a list, and the one in the crosshair. Facts only: the words are the page's.

use super::mind::Order;
use super::names::Named;
use super::{room_of, Goal, Person, Role, Told};
use crate::build::hull::kernel::segment_distance;
use crate::companion::Text;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::preview::asks::Asks;
use crate::preview::body::Body;
use crate::preview::camera::{eye, look};
use crate::preview::states::ShipStates;
use crate::preview::turning::{out_of, place_out_of};
use crate::vec3::add_scaled;

#[derive(Clone, PartialEq, Debug)]
pub enum Doing {
    At(PartId),
    GoingTo(Goal),
    WaitsForLift(PartId),
    /// About to choose a station.
    Looks,
    Naps,
    Stays,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub who: usize,
    pub role: Role,
    pub number: u32,
    pub named: Named,
    pub berth: PartId,
    pub doing: Doing,
    pub room: Option<Text>,
    pub troubles: Vec<Told>,
}

pub fn row(who: usize, p: &Person) -> Row {
    let doing = match (p.wants.seat, p.feet.waits, p.wants.now()) {
        (Some(id), ..) => Doing::At(id),
        (_, Some(lift), _) => Doing::WaitsForLift(lift),
        (_, _, Some(Order::GoTo { to, .. })) => Doing::GoingTo(to.clone()),
        (_, _, Some(Order::CloseDoor(id))) => Doing::GoingTo(Goal::Door(*id)),
        (_, _, Some(Order::Station)) => Doing::Looks,
        (_, _, Some(Order::Nap)) => Doing::Naps,
        (_, _, Some(Order::Stay | Order::TakeCon | Order::ReleaseCon) | None) => Doing::Stays,
    };
    Row { who, role: p.role, number: p.number, named: p.named.clone(), berth: p.berth, doing, room: room_of(&p.body), troubles: p.log.clone() }
}

/// How far off one is told apart, and how near the look must pass the line from the feet to the head. Choices of ours.
const SEEN_FT: f64 = 60.0;
const AROUND_FT: f64 = 1.0;

/// The nearest person in the user's crosshair, with nothing drawn before them.
pub fn in_sight(ask: &dyn Asks, s: &ShipStates, you: &Body, people: &[Person]) -> Result<Option<usize>, SohError> {
    let from = place_out_of(&you.at, &eye(you));
    let way = out_of(&you.at, &look(you));
    let to = add_scaled(&from, &way, SEEN_FT);
    let mut best: Option<(f64, usize)> = None;
    for (i, p) in people.iter().enumerate() {
        let b = &p.body;
        let line = [[0.0, 0.0, -f64::from(b.middle_over_feet())], b.measures().head].map(|q| place_out_of(&b.at, &q));
        let near = segment_distance(&from, &to, &line[0], &line[1]);
        if near.d < AROUND_FT && best.is_none_or(|x| near.s < x.0) {
            best = Some((near.s, i));
        }
    }
    let Some((far, who)) = best else { return Ok(None) };
    Ok(ask.sight(s, &from, &add_scaled(&from, &way, (far * SEEN_FT - AROUND_FT).max(0.0)))?.is_none().then_some(who))
}
