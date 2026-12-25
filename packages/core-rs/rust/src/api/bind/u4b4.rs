// SPDX-License-Identifier: MIT
//! Unit 4B-4's bindings (see harness.rs): overlays following their hull. The edits of edits.rs give commands: the streams
//! compare them.

use super::common::{design, point, vec, vecs, Res};
use super::format::{at, each, field, flag, int, map, opt, word, wrong};
use super::common::{event, told};
use super::mat;
use crate::build::hull::overlay_follow::{self as follow, AttachOverlaysO, Attachment, BoxArea, FollowOverlaysO, Followed, FollowedMoved};
use crate::companion::{Companion, IdMap, OverlayMode, SurfaceEntry};
use crate::format::parts::PartId;
use crate::format::view::{num, nums, object, or_undef, text, whole_design};
use crate::js::json::Map;
use crate::model::commands::no_scale;
use crate::model::hull_motion::HullMotion;
use crate::ops::Ops;
use crate::wire::Value;
use std::sync::Arc;

/// A companion of overlay marks alone: `{ surface: { textures: [], pins: [], overlays } }`, or one with no surface.
fn marks(v: &Value) -> Res<Arc<Companion>> {
    let surface = opt(field(map(v)?, "surface"), |s| {
        let overlays = opt(field(map(s)?, "overlays"), |l| {
            let one = |(k, v): (_, &Value)| {
                let mode = match word(v)? {
                    "follow" => OverlayMode::Follow,
                    "never" => OverlayMode::Never,
                    _ => return wrong("an overlay mark"),
                };
                let k: &crate::js::json::Key = k;
                Ok((PartId(k.as_str().and_then(|k| k.parse().ok()).map_or_else(|| wrong("a part's id"), Ok)?), mode))
            };
            map(l)?.iter().map(one).collect::<Res<IdMap<_>>>()
        })?;
        Ok(Arc::new(SurfaceEntry { overlays: overlays.map(Arc::new), ..SurfaceEntry::default() }))
    })?;
    Ok(Arc::new(Companion { surface, ..Companion::default() }))
}
fn marks_value(c: &Companion) -> Value {
    let overlays = |m: &Arc<IdMap<OverlayMode>>| {
        let mut out = Map::new();
        for (id, mode) in m.iter() {
            out.insert(id.0.to_string(), text(if *mode == OverlayMode::Follow { "follow" } else { "never" }));
        }
        Value::Obj(out)
    };
    let surface = or_undef(c.surface.as_ref(), |s| object([("textures", Value::List(vec![])), ("pins", Value::List(vec![])), ("overlays", or_undef(s.overlays.as_ref(), overlays))]));
    object([("surface", surface)])
}

fn ids(v: &Value) -> Res<Vec<PartId>> {
    each(v, |x| int(x).map(PartId))
}
fn ids_value(l: &[PartId]) -> Value {
    Value::List(l.iter().map(|id| num(id.0)).collect())
}
fn motion(v: &Value) -> Res<HullMotion> {
    let m = map(v)?;
    let part = PartId(int(field(m, "part"))?);
    let points = |v: &Value| {
        each(v, |x| {
            let m = map(x)?;
            Ok([point(field(m, "from"))?, point(field(m, "to"))?])
        })
    };
    Ok(match (field(m, "rigid"), field(m, "moved")) {
        (Value::Undef, Value::Undef) => HullMotion::Reseat { part, points: opt(field(m, "points"), points)? },
        (Value::Undef, l) => HullMotion::Moved { part, points: points(l)? },
        (x, _) => HullMotion::Rigid { part, m: mat(std::slice::from_ref(x), 0)? },
    })
}
fn attached(a: &Attachment) -> Value {
    object([
        ("overlay", num(a.overlay.0)),
        ("face", num(a.face)),
        ("corner", num(a.corner)),
        ("host", num(a.host.0)),
        ("tri", vecs(&a.tri)),
        ("bary", vec(&a.bary)),
        ("offsetFt", num(a.offset_ft)),
        ("side", num(a.side)),
    ])
}
fn hosts_follow(a: &[Value], i: usize) -> Res<Option<bool>> {
    super::common::option(a, i, "hostsFollow", flag)
}
/// The options of the original: its caller is followOverlays.
fn attach(a: &[Value]) -> Res<Value> {
    let within = opt(at(a, 3), |v| {
        let m = map(v)?;
        Ok(BoxArea { lo: point(field(m, "lo"))?, hi: point(field(m, "hi"))? })
    })?;
    let only = super::common::option(a, 4, "only", |v| int(v).map(PartId))?;
    let o = AttachOverlaysO { hosts_follow: hosts_follow(a, 4)? == Some(true), only, ..Default::default() };
    Ok(Value::List(follow::attach_overlays(&design(a, 0)?, &marks(at(a, 1))?, &ids(at(a, 2))?, within.as_ref(), &o).iter().map(attached).collect()))
}
fn followed(f: &Followed) -> Res<Value> {
    Ok(object([
        ("design", whole_design(&f.design)?),
        ("moved", Value::List(f.moved.iter().map(|m| object([("part", num(m.part.0)), ("faces", num(m.faces))])).collect())),
        ("unattached", ids_value(&f.unattached)),
        ("unmarkedFollowed", ids_value(&f.unmarked_followed)),
        ("notes", super::hull::texts(&f.notes)),
        ("rigid", Value::List(f.rigid.iter().map(|(part, m)| object([("part", num(part.0)), ("m", nums(m))])).collect())),
    ]))
}
fn followed_of(v: &Value) -> Res<Followed> {
    let m = map(v)?;
    Ok(Followed {
        design: design(std::slice::from_ref(field(m, "design")), 0)?,
        moved: each(field(m, "moved"), |x| {
            let m = map(x)?;
            Ok(FollowedMoved { part: PartId(int(field(m, "part"))?), faces: super::format::float(field(m, "faces"))? })
        })?,
        unattached: ids(field(m, "unattached"))?,
        unmarked_followed: ids(field(m, "unmarkedFollowed"))?,
        notes: each(field(m, "notes"), |n| word(n).map(str::to_owned))?,
        rigid: vec![],
        sheets: vec![],
        warnings: vec![],
    })
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:overlay-follow.RESEAT_REACH_FT" => |_| Ok(num(follow::RESEAT_REACH_FT)),
        "h:overlay-follow.BY_INDEX_OPS" => |_| Ok(Value::List(follow::BY_INDEX_OPS.iter().map(|s| text(*s)).collect())),
        "h:overlay-follow.attachOverlays" => |a| attach(a),
        "h:overlay-follow.noScale" => |a| Ok(Value::Bool(no_scale(&mat(a, 0)?))),
        "h:overlay-follow.goneOverlayMarks" => |a| {
            let c = opt(at(a, 0), marks)?;
            Ok(ids_value(&follow::gone_overlay_marks(c.as_ref(), &design(a, 1)?)))
        },
        "h:overlay-follow.dropGoneOverlayMarks" => |a| Ok(marks_value(&follow::drop_gone_overlay_marks(&marks(at(a, 0))?, &design(a, 1)?))),
        "h:overlay-follow.followOverlays" => |a| {
            let o = FollowOverlaysO { hosts_follow: hosts_follow(a, 4)? };
            followed(&follow::follow_overlays(&design(a, 0)?, &design(a, 1)?, &marks(at(a, 2))?, &each(at(a, 3), motion)?, &o)?)
        },
        "h:overlay-follow.withFollow" => |a| Ok(event(&follow::with_follow(&told(at(a, 0))?, &followed_of(at(a, 1))?))),
    );
}
