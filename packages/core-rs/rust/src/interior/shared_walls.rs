// SPDX-License-Identifier: MIT
//! A wall that several rooms share moves in one step. Each room's side goes outward by its own amount, everything the moves take
//! along goes into one `Shift`, and `follow` and `remake` run once (moves.rs `move_sides`): a door between two of the rooms stays a door,
//! with its key and its part, and goes along.

use super::extent::refuse;
use super::given::RoomRef;
use super::make::NewShapeOpts;
use super::moves::{move_sides, SideMoved};
use super::work::Work;
use crate::companion::Text;
use crate::format::errors::SohError;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("moveWalls", |a, _| Ok(Arc::new(MoveWalls { moves: a.typed(0, "moveWalls: moves")?, opts: a.typed_or_default(1, "moveWalls: opts")? })));
}

bag! {
    /// One side of one room.
    #[derive(PartialEq, Debug)]
    pub struct WallMove {
        needs {
            room: RoomRef = "room",
            /// As in `resizeRoom`: "floor", "ceiling" or a wall's key, such as "p1.2".
            side: Text = "side",
            /// Outward, inward when under 0.
            by_ft: f64 = "byFt",
        }
    }
}

/// Moves sides of several rooms in one go. One that can't move stops all of it.
#[derive(Clone)]
pub struct MoveWalls {
    pub moves: Vec<WallMove>,
    /// For each of the rooms, as in `resizeRoom`.
    pub opts: NewShapeOpts,
}

impl Op for MoveWalls {
    fn label(&self) -> String {
        if self.moves.len() == 1 { "Move wall" } else { "Move walls" }.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        if self.moves.iter().any(|m| !m.by_ft.is_finite()) {
            return refuse("moveWalls: byFt must be a number");
        }
        if self.moves.iter().all(|m| m.by_ft == 0.0) {
            return Ok(Made::unchanged(before));
        }
        let mut w = Work::begin(before)?;
        let mut sides: Vec<SideMoved> = vec![];
        for m in self.moves.iter().filter(|m| m.by_ft != 0.0) {
            let room = w.key(&m.room)?;
            // The same side named twice goes both ways.
            match sides.iter_mut().find(|x| x.room == room && x.side == m.side) {
                Some(x) => x.by_ft += m.by_ft,
                None => sides.push(SideMoved { room, side: m.side.clone(), by_ft: m.by_ft }),
            }
        }
        move_sides(&mut w, &sides, &self.opts)?;
        Ok(w.finish(before))
    }
}
