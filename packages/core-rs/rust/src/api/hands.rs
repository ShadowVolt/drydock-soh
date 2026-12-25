// SPDX-License-Identifier: MIT
//! Rooms by hand, as the api answers of them (interior/hands, body_room.rs, copies.rs). packages/core-rs/src/api/hands.ts has the names, src/api/types/hands.ts the shapes: a field
//! changed here is changed there. The TypeScript core never had them, so the harness sees none of it.

use super::interior::room_of;
use super::plain_companion::companion;
use super::plain_in::{at, design_of, wrong, Res};
use super::plain_out::{plain, plain_names, Plain};
use crate::companion::Companion;
use crate::format::design::Design;
use crate::interior::given::RoomRef;
use crate::interior::hands::grab::room_grab as grab_at;
use crate::interior::hands::means::{pull_made as made_by, pull_means as means_of};
use crate::interior::hands::{As, Grab, GrabAsk, Held, PullMeans, PullTo, WalkedCost, Which};
use crate::interior::{body_room, copies};
use crate::model::args::FromValue;
use crate::wire::Value;
use std::sync::Arc;

plain_names!(Held, As, Which);

impl Plain for RoomRef {
    fn out(&self) -> Value {
        match self {
            RoomRef::Key(k) => Value::Str(k.to_string()),
            RoomRef::Part(id) => id.out(),
        }
    }
    fn read(v: &Value) -> Res<Self> {
        RoomRef::from_value(v, "room")
    }
}

impl Plain for PullMeans {
    fn out(&self) -> Value {
        let walked = self.walked.map_or(Value::Null, |w| w.out());
        crate::format::view::object([
            ("what", self.what.out()), ("others", self.others.out()), ("feet", self.feet.out()), ("joins", self.joins.as_ref().map_or(Value::Null, |k| Value::Str(k.to_string()))),
            ("walked", walked), ("why", self.why.out()),
        ])
    }
    fn read(_: &Value) -> Res<Self> {
        wrong("anything Rust reads: what a pull means goes out alone")
    }
}

plain! {
    WalkedCost { parts, crew }
}

fn grab_out(g: &Grab) -> Value {
    let of = [
        ("held", g.held.out()), ("room", g.room.out()), ("of", Value::Str(g.of.to_string())), ("at", g.at.out()), ("out", g.out.out()), ("up", g.up.out()), ("stretch", g.stretch.out()),
        ("lines", g.lines.out()), ("found", g.found.out()), ("whole", g.whole.out()),
    ];
    crate::format::view::object(of.into_iter().chain(g.space.map(|s| ("space", s.out()))))
}

fn two(a: &[Value]) -> Res<(Arc<Design>, Arc<Companion>)> {
    Ok((design_of(at(a, 0))?, companion(a, 1)?))
}

pub fn room_grab(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(grab_at(&d, &c, &GrabAsk::from_value(at(&a, 2), "roomGrab: ask")?)?.as_ref().map_or(Value::Null, grab_out))
}

pub fn pull_means(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(means_of(&d, &c, &Grab::from_value(at(&a, 2), "pullMeans: grab")?, &PullTo::from_value(at(&a, 3), "pullMeans: to")?)?.out())
}

pub fn pull_made(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(made_by(&d, &c, &Grab::from_value(at(&a, 2), "pullMade: grab")?, &PullTo::from_value(at(&a, 3), "pullMade: to")?)?.as_ref().map_or(Value::Null, grab_out))
}

pub fn net_of_room(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    let key = room_of(&c, at(&a, 2), "netOfRoom: room")?;
    let Some(r) = c.rooms.as_ref().and_then(|e| e.rooms.get(&key).cloned()) else { return Ok(Value::Null) };
    Ok(body_room::net_of_room(&d, &r)?.map_or(Value::Null, super::bodies::shape))
}

pub fn linked_with(a: Vec<Value>) -> Res<Value> {
    let c = companion(&a, 0)?;
    let key = room_of(&c, at(&a, 1), "linkedWith: room")?;
    Ok(Value::List(copies::linked_with(&c, &key).iter().map(|k| Value::Str(k.to_string())).collect::<Vec<_>>().into()))
}
