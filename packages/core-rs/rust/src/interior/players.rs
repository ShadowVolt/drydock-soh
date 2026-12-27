// SPDX-License-Identifier: MIT
//! Who a ship is for: how high the players' eyes are, as the game's character screen gives it. What Drydock makes by itself is sized by it, and nothing is refused for it: to the
//! game a walker is a point, and it lets a player's eyes stand anywhere from half a foot to seven and a half over the floor (DpBody::IsCameraHeightValidForPerson,
//! OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:9746-9757). A ship that says nothing is for the game's default human.

use super::make::{remake_beside, Remake};
use super::platforms::{host_of, platform_of, Reach};
use super::shape::{listed, long};
use super::walker::MIDDLE_OVER_FEET_FT;
use super::work::Work;
use crate::companion::room_look::with_key;
use crate::companion::{Ceiling, Companion, Extra, Piece, Players, RoomRecord, RoomsEntry, Text};
use crate::format::errors::SohError;
use crate::js::json::Map;
use crate::knowledge::eye_height::DEFAULT_EYE_FT;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::wire::Value;
use std::sync::Arc;

/// What the game allows.
pub const EYE_LIMITS_FT: [f64; 2] = [0.5, 7.5];
/// How tall the default human stands.
pub const HUMAN_TALL_FT: f64 = 5.9;
/// How far over a standing body's middle the gravity of a platform ends that people can jump out of.
pub const JUMP_OUT_FT: f64 = 0.25 * crate::format::units::FEET_PER_METER;

/// Beside the entry's own fields, where a version that doesn't know it keeps it: `{ "ft": 2.95, "eyeFt": 5.51 }`, the height of the largest player's middle and of that one's eyes. Where the
/// ship is for players of another eye height by now, it is somebody else's and says nothing.
const LARGEST_MIDDLE: &str = "largestMiddle";
/// Two eye heights this near are one.
const SAME_EYE_FT: f64 = 1e-6;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("setPlayers", |a, _| Ok(Arc::new(SetPlayers { sizes: a.typed(0, "setPlayers: players")? })));
}

bag! {
    /// Eye heights in feet. Neither: the game's default human.
    #[derive(Default)]
    pub struct PlayerSizes {
        may {
            /// The players that rooms, doors and desks are sized for.
            eye_ft: f64 = "eyeFt",
            /// The largest there are, whom headroom goes by.
            largest_eye_ft: f64 = "largestEyeFt",
            /// How high that one's middle is over the floor where they stand, which the game goes by and which doesn't follow from the eyes: known from a character file.
            largest_middle_ft: f64 = "largestMiddleFt",
        }
    }
}

/// Says who the ship is for. Rooms that are there stay as they are, but for the gravity of platforms that is to let the largest player jump out.
#[derive(Clone)]
pub struct SetPlayers {
    pub sizes: PlayerSizes,
}

impl Op for SetPlayers {
    fn label(&self) -> String {
        "Player size, with platforms at Jump Out".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let PlayerSizes { eye_ft, largest_eye_ft, largest_middle_ft } = self.sizes.clone();
        for x in [eye_ft, largest_eye_ft].into_iter().flatten() {
            if !(EYE_LIMITS_FT[0]..=EYE_LIMITS_FT[1]).contains(&x) {
                return Err(SohError::new(format!("the game allows eye heights from {} to {}. Nothing was changed.", long(EYE_LIMITS_FT[0]), long(EYE_LIMITS_FT[1]))));
            }
        }
        let eye = eye_ft.unwrap_or(DEFAULT_EYE_FT);
        let largest = largest_eye_ft.filter(|x| *x > eye + 1e-9);
        let players = (eye_ft.is_some() || largest.is_some()).then_some(Players { eye_ft: eye, largest_eye_ft: largest });
        let eyes = largest.unwrap_or(eye);
        if let Some(x) = largest_middle_ft.filter(|x| !(*x > 0.0 && *x < eyes)) {
            return Err(SohError::new(format!("the middle of the largest player is between the floor and their eyes, which are {} over it, and {} isn't. Nothing was changed.", long(eyes), long(x))));
        }
        let was = middle_ft(w.companion());
        w.change_rooms(|e| {
            // One that was given for these eyes before still holds.
            let middle = largest_middle_ft.or_else(|| middle_in(e, eyes)).filter(|_| largest_middle_ft.is_some() || players.is_some());
            e.players = players;
            e.extra = with_middle(e.extra.take(), middle.map(|ft| (ft, eyes)));
        });
        if (middle_ft(w.companion()) - was).abs() > 1e-9 {
            follow_jump_out(&mut w)?;
        }
        Ok(w.finish(before))
    }
}

/// Makes the platforms that a jump leaves again, with what they stand in, for a middle of another height.
fn follow_jump_out(w: &mut Work) -> Result<(), SohError> {
    let e = w.rooms();
    let own: Vec<Text> = e.rooms.iter().filter(|(_, r)| platform_of(r).is_some_and(|p| p.reach == Reach::JumpOut)).map(|(k, _)| k.clone()).collect();
    if own.is_empty() {
        return Ok(());
    }
    let mut rooms = own.clone();
    for k in own.iter().filter_map(|k| host_of(&e, k)) {
        if !rooms.contains(&k) {
            rooms.push(k);
        }
    }
    remake_beside(w, &e, Remake { rooms, ..Remake::default() })?;
    let names: Vec<String> = own.iter().filter_map(|k| Some(e.rooms.get(k)?.name.to_string())).collect();
    let high = long(middle_ft(w.companion()) + JUMP_OUT_FT);
    w.note(format!("Gravity ends {high} over {} now, so that the largest player can jump out of it.", listed(&names)));
    Ok(())
}

/// The middle that the entry has for a largest player with these eyes.
fn middle_in(e: &RoomsEntry, eye_ft: f64) -> Option<f64> {
    let Some(Value::Obj(m)) = e.extra.as_ref()?.get(LARGEST_MIDDLE) else { return None };
    match (m.get("ft"), m.get("eyeFt")) {
        (Some(Value::Num(ft)), Some(Value::Num(of))) if (of - eye_ft).abs() < SAME_EYE_FT && *ft > 0.0 && *ft < eye_ft => Some(*ft),
        _ => None,
    }
}

/// `middle`: its height, and that of the eyes it goes with.
fn with_middle(extra: Extra, middle: Option<(f64, f64)>) -> Extra {
    let value = middle.map(|(ft, eye_ft)| {
        let mut m = Map::new();
        m.insert("ft".to_owned(), Value::Num(ft));
        m.insert("eyeFt".to_owned(), Value::Num(eye_ft));
        Value::Obj(m)
    });
    with_key(extra, LARGEST_MIDDLE, value)
}

fn of(c: &Companion) -> Option<&Players> {
    c.rooms.as_ref().and_then(|e| e.players.as_ref())
}
/// The size of the players a ship is for, beside the default human: 1 is as large.
pub fn size(c: &Companion) -> f64 {
    of(c).map_or(1.0, |p| p.eye_ft / DEFAULT_EYE_FT)
}
/// The same of the largest of them.
pub fn largest(c: &Companion) -> f64 {
    of(c).map_or(1.0, |p| p.largest_eye_ft.unwrap_or(p.eye_ft) / DEFAULT_EYE_FT)
}

/// How high the middle of the largest player is over the floor they stand on: the place that the game tests for gravity. It hangs on legs and bearing and not on the eyes
/// (DpBody::CGHeightStanding, OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:962-1034), so it is known from a character file alone; else it is the default human's at that size.
pub fn middle_ft(c: &Companion) -> f64 {
    let size = largest(c);
    c.rooms.as_ref().and_then(|e| middle_in(e, size * DEFAULT_EYE_FT)).unwrap_or(MIDDLE_OVER_FEET_FT * size)
}

/// Says so where a level part of a room that wasn't there before is too low for the largest player to stand in.
pub fn note_low(w: &mut Work, was: &RoomRecord, now: &RoomRecord) {
    let tall = HUMAN_TALL_FT * largest(w.companion());
    let high = |p: &Piece| match &p.ceiling {
        Ceiling::Slope(s) if [s.x, s.y, p.floor.x, p.floor.y].iter().all(|k| *k == 0.0) => Some(s.z - p.floor.z),
        _ => None,
    };
    let before = super::shape::pieces_of(&was.seen);
    let low = super::shape::pieces_of(&now.seen).iter().filter(|p| !before.contains(p)).filter_map(high).reduce(f64::min);
    if let Some(low) = low.filter(|x| *x < tall - 1e-6) {
        w.note(format!("The headroom is {} there, and the largest players stand {} tall.", long(low), long(tall)));
    }
}
