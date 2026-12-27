// SPDX-License-Identifier: MIT
//! A way through a ship by the game's own step rule: whether one is stopped on it, is in a walked space all along, and is never put up on a floor that isn't there.
//!
//! The game asks spaces that overlap by chance and a long step jumps over a gap. So every way is gone with the walked parts in three orders, and in steps of three lengths.

use super::super::kit::rooms;
use crate::checks::diagnostics_pathing::up_of;
use crate::format::design::Design;
use crate::format::part_types::ROOM_VOID;
use crate::format::parts::{Part, PartId, PartList};
use crate::geometry::movement::{height_above_floor, path_blocked};
use crate::geometry::state::flight_state;
use crate::geometry::voids::{void_containing, VoidKind};
use crate::interior::walker::MIDDLE_OVER_FEET_FT;
use crate::model::edit::State;
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::G_ARTIFICIAL;
use crate::vec3::{distance, lerp, Vec3};
use std::collections::HashMap;
use std::sync::Arc;

/// How high somebody's middle is over the floor they stand on. To the game a person is that one point.
pub const STANDS_FT: f64 = MIDDLE_OVER_FEET_FT;
/// Whose middle is nearer to a floor is put up on it at once, whatever is in between (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:626-653). A hair is no lift.
const LIFTED_FT: f64 = STANDS_FT - 0.05;
const STEPS_FT: [f64; 3] = [0.02, 0.05, 0.125];
/// Shorter than the 0.1 ft that a room with walls is kept off the one round it.
pub const SHORT_STEPS_FT: [f64; 2] = [0.02, 0.05];

/// A ship with its walked parts in three orders.
pub struct Walks {
    ships: [Arc<Design>; 3],
    /// The room each walked part is of.
    names: HashMap<PartId, String>,
}

/// Where somebody is: in which room, whether they weigh anything there, and how far over the floor.
#[derive(Clone, PartialEq, Debug)]
pub struct Here {
    pub room: String,
    pub weighs: bool,
    pub over_ft: f64,
}

/// The walked part that has somebody at a place, by the order of this ship.
fn part_at(d: &Arc<Design>, p: &Vec3) -> Option<Arc<Part>> {
    void_containing(d, p, flight_state(), Some(&[VoidKind::Room]), None).unwrap()
}

fn weighs(v: &Arc<Part>) -> bool {
    matches!(setting_of(v, "gravity"), Some(SettingValue::Num(g)) if *g == f64::from(G_ARTIFICIAL))
}

fn over_floor(d: &Arc<Design>, v: &Arc<Part>, p: &Vec3) -> f64 {
    height_above_floor(d, p, flight_state(), Some(&up_of(v).unwrap())).unwrap()
}

/// The places on a straight way, `step_ft` or a hair less apart.
fn places(from: &Vec3, to: &Vec3, step_ft: f64) -> Vec<Vec3> {
    let n = (distance(from, to) / step_ft).ceil().max(1.0);
    (0..=n as usize).map(|i| lerp(from, to, i as f64 / n)).collect()
}

fn first_stop(d: &Arc<Design>, way: &[Vec3]) -> Option<Vec3> {
    way.windows(2).find(|w| path_blocked(d, &w[0], &w[1], flight_state()).unwrap()).map(|w| w[0])
}

impl Walks {
    pub fn of(s: &State) -> Walks {
        let d = s.design();
        let all: Vec<Arc<Part>> = d.parts.iter().cloned().collect();
        let places: Vec<usize> = (0..all.len()).filter(|i| all[*i].ty == ROOM_VOID).collect();
        let k = (places.len() / 3).max(1).min(places.len());
        let orders: [Vec<usize>; 3] = [places.clone(), places.iter().rev().copied().collect(), places[k..].iter().chain(&places[..k]).copied().collect()];
        let ships = orders.map(|order| {
            let mut l = all.clone();
            places.iter().zip(&order).for_each(|(to, from)| l[*to] = all[*from].clone());
            d.with_parts(PartList::new(l.into()))
        });
        let names = rooms(s).rooms.values().flat_map(|r| r.parts.iter().filter_map(|p| Some((p.part?, r.name.to_string()))).collect::<Vec<_>>()).collect();
        Walks { ships, names }
    }

    fn room_of(&self, v: &Part) -> String {
        self.names.get(&v.id).cloned().unwrap_or_else(|| "a joint".to_owned())
    }

    /// Somebody gets from one place to the other: nothing stops them, they are in a walked space all the way, and nobody is lifted.
    #[track_caller]
    pub fn goes(&self, from: &Vec3, to: &Vec3) {
        for (i, d) in self.ships.iter().enumerate() {
            for step_ft in STEPS_FT {
                let what = |why: String| format!("from {from:.2?} to {to:.2?} in steps of {step_ft} ft, order {i}: {why}");
                for w in places(from, to, step_ft).windows(2) {
                    assert!(!path_blocked(d, &w[0], &w[1], flight_state()).unwrap(), "{}", what(format!("stopped at {:.3?}", w[0])));
                    let Some(v) = part_at(d, &w[1]) else { panic!("{}", what(format!("in no room at {:.3?}", w[1]))) };
                    let over = over_floor(d, &v, &w[1]);
                    assert!(over > LIFTED_FT, "{}", what(format!("put up by {:.2} ft at {:.3?}, in {}", STANDS_FT - over, w[1], self.room_of(&v))));
                }
            }
        }
    }

    /// Somebody is stopped on the way, in each order and by each step: how far they got from where they began, the least and the most.
    #[track_caller]
    pub fn stopped(&self, from: &Vec3, to: &Vec3) -> [f64; 2] {
        self.stopped_in(from, to, &STEPS_FT)
    }

    #[track_caller]
    pub fn stopped_in(&self, from: &Vec3, to: &Vec3, steps_ft: &[f64]) -> [f64; 2] {
        let mut far = [f64::INFINITY, f64::NEG_INFINITY];
        for (i, d) in self.ships.iter().enumerate() {
            for step_ft in steps_ft {
                let Some(at) = first_stop(d, &places(from, to, *step_ft)) else { panic!("nobody is stopped from {from:.2?} to {to:.2?} in steps of {step_ft} ft, order {i}") };
                let went = distance(from, &at);
                far = [far[0].min(went), far[1].max(went)];
            }
        }
        far
    }

    /// Where somebody is, which has to be the same in each order.
    #[track_caller]
    pub fn at(&self, p: &Vec3) -> Here {
        let [a, b, c] = self.ships.each_ref().map(|d| part_at(d, p).map(|v| Here { room: self.room_of(&v), weighs: weighs(&v), over_ft: over_floor(d, &v, p) }));
        let Some(a) = a else { panic!("{p:.2?} is in no room") };
        for o in [b, c] {
            assert!(o.as_ref().is_some_and(|o| o.room == a.room && o.weighs == a.weighs && (o.over_ft - a.over_ft).abs() < 0.02), "at {p:.2?} it is {a:?} in one order and {o:?} in another");
        }
        a
    }

    #[track_caller]
    pub fn stands(&self, room: &str, p: &Vec3) {
        let h = self.at(p);
        assert!(h.room == room && h.weighs && (h.over_ft - STANDS_FT).abs() < 0.02, "at {p:.2?} one doesn't stand in {room}: {h:?}");
    }

    #[track_caller]
    pub fn floats(&self, room: &str, p: &Vec3) {
        let h = self.at(p);
        assert!(h.room == room && !h.weighs, "at {p:.2?} one doesn't float in {room}: {h:?}");
    }

    /// There is gravity on all of a straight way, whichever of two spaces is asked first.
    #[track_caller]
    pub fn weighs_from(&self, from: &Vec3, to: &Vec3) {
        for (i, d) in self.ships.iter().enumerate() {
            for p in places(from, to, STEPS_FT[0]) {
                let v = part_at(d, &p);
                assert!(v.as_ref().is_some_and(weighs), "order {i}: nobody weighs anything at {p:.3?}, in {}", v.map_or("no room".to_owned(), |v| self.room_of(&v)));
            }
        }
    }
}
