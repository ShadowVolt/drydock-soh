// SPDX-License-Identifier: MIT
//! Who a ship is for: how high the players' eyes are, as the game's character screen gives it. What Drydock makes by itself is sized by it, and nothing is refused for it: to the
//! game a walker is a point, and it lets a player's eyes stand anywhere from half a foot to seven and a half over the floor (DpBody::IsCameraHeightValidForPerson,
//! OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:9746-9757). A ship that says nothing is for the game's default human.

use super::shape::long;
use super::work::Work;
use crate::companion::{Ceiling, Companion, Piece, Players, RoomRecord};
use crate::format::errors::SohError;
use crate::knowledge::eye_height::DEFAULT_EYE_FT;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use std::sync::Arc;

/// What the game allows.
pub const EYE_LIMITS_FT: [f64; 2] = [0.5, 7.5];
/// How tall the default human stands.
pub const HUMAN_TALL_FT: f64 = 5.9;
/// How far over a standing body's middle the gravity of a platform ends that people can jump out of.
pub const JUMP_OUT_FT: f64 = 0.25 * crate::format::units::FEET_PER_METER;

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

/// Says who the ship is for. Rooms that are there stay as they are.
#[derive(Clone)]
pub struct SetPlayers {
    pub sizes: PlayerSizes,
}

impl Op for SetPlayers {
    fn label(&self) -> String {
        "Player size".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let PlayerSizes { eye_ft, largest_eye_ft, largest_middle_ft } = self.sizes.clone();
        if largest_middle_ft.is_some() {
            return Err(SohError::new("setPlayers: largestMiddleFt isn't built yet. Nothing was changed."));
        }
        for x in [eye_ft, largest_eye_ft].into_iter().flatten() {
            if !(EYE_LIMITS_FT[0]..=EYE_LIMITS_FT[1]).contains(&x) {
                return Err(SohError::new(format!("the game allows eye heights from {} to {}. Nothing was changed.", long(EYE_LIMITS_FT[0]), long(EYE_LIMITS_FT[1]))));
            }
        }
        let eye = eye_ft.unwrap_or(DEFAULT_EYE_FT);
        let largest = largest_eye_ft.filter(|x| *x > eye + 1e-9);
        let players = (eye_ft.is_some() || largest.is_some()).then_some(Players { eye_ft: eye, largest_eye_ft: largest });
        w.change_rooms(|e| e.players = players);
        Ok(w.finish(before))
    }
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

/// How high the middle of the largest player is over the floor they stand on: the place that the game tests for gravity.
pub fn middle_ft(c: &Companion) -> f64 {
    super::walker::MIDDLE_OVER_FEET_FT * largest(c)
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
