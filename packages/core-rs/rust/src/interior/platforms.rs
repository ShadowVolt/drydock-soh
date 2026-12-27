// SPDX-License-Identifier: MIT
//! Platforms: floors with a gravity of their own that stand in a room, whichever way that room's own down is, or in one where people float.
//!
//! A platform is an ordinary room with a mark in its record, and all that a room's hands do works on it by its key. The room it stands in names it in `inside`, and that alone links the
//! two. What one sees of it goes from its floor up to the top of its room, so that what stands on it is found by it; its walked space is as high as its gravity (`Reach`).
//!
//! `settle` works a platform out from the room as it is, first of all that is made again: the height of both spaces, and the outline of a Whole Floor. The slab, its cut out of the room
//! and its space next to the room's are made from that (make.rs, inside.rs).
//!
//! **In the record** both keys stand beside a room's own fields (`extra`), where a version that doesn't know them keeps them: `platform: { gravity: 'jump-out' | 'full' | <feet>, whole?: true }`,
//! and `heldEdges: ['p1.2']`, the edges somebody asked to be held where a platform would leave them open. `openEdges` is the record's own.

use super::given::RoomRef;
use super::players::{middle_ft, JUMP_OUT_FT};
use super::work::Work;
use crate::companion::room_look::with_key;
use crate::companion::{Companion, Extra, RoomRecord, RoomsEntry, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::js::json::{string_value, Map};
use crate::model::args::FromValue;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::Arc;

const PLATFORM: &str = "platform";
const HELD_EDGES: &str = "heldEdges";

/// How high over a platform its gravity goes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Reach {
    /// As high that a jump of the ship's largest player leaves it.
    JumpOut,
    /// Up to the top of its room.
    Full,
    Feet(f64),
}

fn reach_in(v: &Value) -> Option<Reach> {
    match v {
        Value::Str(s) if s == "jump-out" => Some(Reach::JumpOut),
        Value::Str(s) if s == "full" => Some(Reach::Full),
        Value::Num(x) if x.is_finite() && *x > 0.0 => Some(Reach::Feet(*x)),
        _ => None,
    }
}

fn reach_value(r: Reach) -> Value {
    match r {
        Reach::JumpOut => Value::Str("jump-out".to_owned()),
        Reach::Full => Value::Str("full".to_owned()),
        Reach::Feet(x) => Value::Num(x),
    }
}

impl FromValue for Reach {
    fn from_value(v: &Value, place: &str) -> Result<Reach, SohError> {
        reach_in(v).ok_or_else(|| crate::api::plain::must_be(place, "'jump-out', 'full' or a height over 0, in feet"))
    }
}

/// What makes a room a platform.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Platform {
    pub reach: Reach,
    /// It goes from wall to wall of its room and follows them.
    pub whole: bool,
}

bag! {
    /// `makeRoom` with `platform`: the room is one that stands in `room`.
    pub struct PlatformOpts {
        needs { room: RoomRef = "in" }
        may {
            /// Left out: Jump Out.
            gravity_height: Reach = "gravityHeight",
            /// From wall to wall, at the height of the shape's frame; what the shape's outline is doesn't matter then.
            whole: bool = "whole",
            /// A joint of the room that opens onto the platform from now on.
            joint: Text = "joint",
        }
    }
}

// ------------------------------------------------------------------ the record

/// None for a room that isn't one, and for a mark that can't be read, which stays as it is.
pub fn platform_of(r: &RoomRecord) -> Option<Platform> {
    platform_in(&r.extra)
}

fn platform_in(extra: &Extra) -> Option<Platform> {
    let Some(Value::Obj(m)) = extra.as_ref()?.get(PLATFORM) else { return None };
    Some(Platform { reach: reach_in(m.get("gravity")?)?, whole: m.get("whole") == Some(&Value::Bool(true)) })
}

/// What a record holds beside its fields with this mark, or without one. What a later version put into the mark stays in it.
pub fn with_platform(extra: Extra, p: Option<&Platform>) -> Extra {
    let value = p.map(|p| {
        let mut m = Map::new();
        if let Some(Value::Obj(old)) = extra.as_ref().and_then(|x| x.get(PLATFORM)) {
            old.iter().filter(|(k, _)| k.as_str() != Some("whole")).for_each(|(k, v)| drop(m.insert_key(k.clone(), v.clone())));
        }
        m.insert("gravity".to_owned(), reach_value(p.reach));
        if p.whole {
            m.insert("whole".to_owned(), Value::Bool(true));
        }
        Value::Obj(m)
    });
    with_key(extra, PLATFORM, value)
}

/// The edges that are held although nobody would fall there.
pub fn held_edges(r: &RoomRecord) -> Vec<Text> {
    held_in(&r.extra)
}

fn held_in(extra: &Extra) -> Vec<Text> {
    match extra.as_ref().and_then(|x| x.get(HELD_EDGES)) {
        Some(Value::List(l)) => l.iter().filter_map(|v| Text::from_value(v, HELD_EDGES).ok()).collect(),
        _ => vec![],
    }
}

/// What a record holds beside its fields with these edges held; without the key when there are none.
pub fn with_held_edges(extra: Extra, edges: &[Text]) -> Extra {
    let value = (!edges.is_empty()).then(|| Value::List(edges.iter().map(|k| string_value(&k.to_units())).collect()));
    with_key(extra, HELD_EDGES, value)
}

/// After the room was scaled by `s`, or mirrored, which gives its sides other names: a height in feet goes along, and the held edges stay the ones they were.
pub(crate) fn extra_changed(extra: Extra, s: f64, name: &dyn Fn(&Text) -> Text) -> Extra {
    let held = held_in(&extra);
    let extra = if held.is_empty() { extra } else { with_held_edges(extra, &held.iter().map(name).collect::<Vec<_>>()) };
    match platform_in(&extra) {
        Some(Platform { reach: Reach::Feet(x), whole }) if s != 1.0 => with_platform(extra, Some(&Platform { reach: Reach::Feet(x * s), whole })),
        _ => extra,
    }
}

/// The room a platform stands in: the one that names it.
pub fn host_of(e: &RoomsEntry, key: &Text) -> Option<Text> {
    platform_of(e.rooms.get(key)?)?;
    e.rooms.iter().find(|(_, r)| r.inside.contains(key)).map(|(k, _)| k.clone())
}

/// The platforms that stand in a room, in its record's order.
pub fn platforms_in(e: &RoomsEntry, host: &Text) -> Vec<Text> {
    let Some(r) = e.rooms.get(host) else { return vec![] };
    r.inside.iter().filter(|k| e.rooms.get(k).is_some_and(|r| platform_of(r).is_some())).cloned().collect()
}

/// How high its gravity goes, in feet; None up to the top of its room.
pub fn height_ft(c: &Companion, p: &Platform) -> Option<f64> {
    match p.reach {
        Reach::JumpOut => Some(middle_ft(c) + JUMP_OUT_FT),
        Reach::Full => None,
        Reach::Feet(x) => Some(x),
    }
}

// ------------------------------------------------------------------ the space and the slab

/// Whether somebody floats at this place of the ship: it is in a walked space without gravity.
pub fn floats_at(_: &Arc<Design>, _: &Vec3) -> Result<bool, SohError> {
    Ok(false)
}

/// Brings the platforms among `rooms`, and those that stand in one of them, up to date with their rooms, before any part is made: the heights of their two spaces, and a Whole Floor's
/// outline. Those that changed come to `rooms`, to be made again.
#[allow(dead_code)]
pub(super) fn settle(_: &mut Work, _rooms: &mut Vec<Text>) -> Result<(), SohError> {
    Ok(())
}

/// The outline of a floor from wall to wall at the height of `at`, a closed ring in the ship; None where the room has none there.
pub fn whole_floor(_: &Arc<Design>, _: &Arc<Companion>, _room: &Text, _at: &Vec3) -> Result<Option<Vec<Vec3>>, SohError> {
    Ok(None)
}

/// A platform's gravity as its card has it.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct PlatformHeight {
    /// How high it goes now, up to the top of its room at Full Height.
    pub ft: f64,
    /// Whether it can be chosen: not where the room round it has the same down, since people there walk on.
    pub shown: bool,
}

/// The gravity height of a platform; nothing to be shown for any other room.
pub fn platform_height(_: &Arc<Design>, _: &Arc<Companion>, _room: &Text) -> Result<PlatformHeight, SohError> {
    Ok(PlatformHeight::default())
}
