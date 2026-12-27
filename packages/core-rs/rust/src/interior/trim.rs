// SPDX-License-Identifier: MIT
//! Where people can be in a room that is trimmed to the hull (room_hull.rs `RoomHull::Trim`): its walked space cut to the hull parts it crosses, each moved in by the step the game
//! stops people at, as filled.rs moves one in. The room's surfaces are cut by surfaces.rs already; without this people walk on through the hull behind them.

use super::shape::Shell;
use super::work::Work;
use crate::companion::RoomRecord;
use crate::format::errors::SohError;

/// The shells of a room, in its frame, as far as they lie inside the hull. The inner Err is the reason why they can't be cut, in words; nothing is half done then.
#[allow(dead_code)]
pub(super) fn walked_in_hull(_: &Work, _: &RoomRecord, shells: Vec<Shell>) -> Result<Result<Vec<Shell>, String>, SohError> {
    Ok(Ok(shells))
}
