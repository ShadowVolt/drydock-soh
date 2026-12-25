// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Job 1: who is aboard as a run begins.

use super::dice::Dice;
use super::names::named;
use super::mind::{rests_ms, Order, Wants};
use super::places::Places;
use super::walk::Feet;
use super::{Goal, Person, Role};
use crate::figure::bones::{Shown, Skeleton};
use crate::figure::Outfit;
use crate::format::errors::SohError;
use crate::preview::body::Body;
use crate::preview::character::Character;
use crate::preview::figure::crew_measures;
use crate::preview::given::DEG2RAD;
use std::sync::Arc;

/// One for each berth, by part number, standing at it and turned at random (BoardCrew, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:6746-6800; BoardTroop, :6379, BoardOfficer,
/// :6684, and BoardColonist, :6809, do the same), with the first order of their role (DaNpc::GoToWork, OpenShoresMain@063e763 src/lib/atom/entities/actors/danpc.cpp:4626-4705). The captain's
/// berth is the user's.
///
/// Two throws each: which hand is theirs, then how they are turned; for a passenger, those for where they go. The game throws for the sex, name, skills, age and spouse too, which change
/// nothing here but one thing: 15 passengers of 100 are children, and smaller. Everybody here is grown. The name has dice of its own (names.rs).
///
/// Their first thought comes a rest after they board, as an order starts the clock (SetOrder, OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:10405-10407): crew stand for 3
/// to 5 seconds and passengers set off in half of one.
///
/// A jammed door would be closed first (danpc.cpp:4661), but Finalize leaves none jammed (finalized.rs) and nothing jams one before stage 4.
pub fn board(places: &Places, who: &Character, dice: &mut Dice) -> Result<Vec<Person>, SohError> {
    let dressed = |wears| (wears, Arc::new(crew_measures(who, wears)), Arc::new(Skeleton::of(who, wears)));
    let is_passenger = |r: &Role| *r == Role::Passenger;
    // Only what somebody wears is worked out.
    let suit = places.berths.iter().any(|b| !is_passenger(&b.role)).then(|| dressed(Outfit::Suit));
    let uniform = places.berths.iter().any(|b| is_passenger(&b.role)).then(|| dressed(Outfit::Uniform));

    let mut out: Vec<Person> = vec![];
    for b in &places.berths {
        let Some((wears, of, skeleton)) = (if is_passenger(&b.role) { &uniform } else { &suit }) else { continue };
        let left_handed = dice.roll(1, 2, -1) == 0;
        let angle = f64::from(dice.roll(1, 360, -1)) * DEG2RAD;
        let first = if is_passenger(&b.role) {
            places.room_at_random(dice)?.map(|(room, at)| Order::GoTo { to: Goal::Room(room), at, exactly: false })
        } else {
            Some(Order::Station)
        };
        let mut p = Person {
            body: Body::standing(of.clone(), Places::at_berth(b, angle), 0),
            role: b.role,
            number: out.iter().filter(|p| p.role == b.role).count() as u32 + 1,
            named: named(b.part, b.role),
            berth: b.part,
            wears: *wears,
            skeleton: skeleton.clone(),
            wants: Wants { orders: vec![(Order::Stay, 0)], think_at: 0, acuity: (out.len() % 8) as u8, seat: None, left_handed },
            feet: Feet::default(),
            log: vec![],
            jumped: true,
            shown: Shown::default(),
        };
        if let Some(order) = first {
            p.wants.first(order, 0);
        }
        p.wants.think_at = rests_ms(&p);
        out.push(p);
    }
    Ok(out)
}
