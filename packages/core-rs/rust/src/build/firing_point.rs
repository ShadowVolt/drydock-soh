// SPDX-License-Identifier: MIT
//! Where a bay fires from: the place in the ship that a fire control station or console keeps (m_EmitLoc). A new one fires from its own middle; `setFiringPoint` puts the point anywhere,
//! for instance on the tip of a crystal in front of the bay, or back at the station.
//!
//! A point that was picked stays where it is when the station moves, and goes with the part it was picked on. The game has no place for that part, so the companion names it
//! (`Companion::firing_points`); when it is deleted the point stays, and is said to have lost its part. A point within a hair of the station's middle is the station's own and goes
//! with it, as it always did. In a ship from before, one that lies elsewhere was picked in open space.

use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::model::args::{field, FromValue};
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("setFiringPoint", |a, _| Ok(Arc::new(SetFiringPoint { station: a.id(0)?, to: a.typed(1, "setFiringPoint: to")? })));
}

/// Where a bay fires from, as its card has it.
#[derive(Clone, PartialEq, Debug)]
pub struct FiringPoint {
    /// In the ship.
    pub at: Vec3,
    /// It is the station's own middle.
    pub at_station: bool,
    /// The part it was picked on, and goes with.
    pub part: Option<PartId>,
    /// That part was deleted.
    pub lost: bool,
}

/// What `setFiringPoint` takes: `'station'`, or `{ at, part? }`.
#[derive(Clone, PartialEq, Debug)]
pub enum FireFrom {
    Station,
    Picked { at: Vec3, part: Option<PartId> },
}

impl FromValue for FireFrom {
    fn from_value(v: &Value, place: &str) -> Result<FireFrom, SohError> {
        if matches!(v, Value::Str(s) if s == "station") {
            return Ok(FireFrom::Station);
        }
        let Value::Obj(m) = v else { return Err(crate::api::plain::must_be(place, "'station' or { at, part? }")) };
        crate::interior::given::only_fields(m, &["at", "part"], place)?;
        let part = match field(m, "part") {
            None | Some(Value::Undef | Value::Null) => None,
            Some(v) => Some(PartId::from_value(v, &format!("{place}.part"))?),
        };
        Ok(FireFrom::Picked { at: crate::interior::given::needed(m, "at", place)?, part })
    }
}

/// Moves the firing point of a fire control station or console.
#[derive(Clone)]
pub struct SetFiringPoint {
    pub station: PartId,
    pub to: FireFrom,
}

impl Op for SetFiringPoint {
    fn label(&self) -> String {
        "Move Firing Point".to_owned()
    }

    fn run<'a>(&'a self, _: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        Err(SohError::new("setFiringPoint isn't built yet. Nothing was changed."))
    }
}

/// Where station or console `station` fires from; refused for a part that fires nothing.
pub fn firing_point(_: &Design, _: &Companion, _station: PartId) -> Result<FiringPoint, SohError> {
    Err(SohError::new("firingPoint isn't built yet."))
}
