// SPDX-License-Identifier: MIT
//! Unit 1C-2's bindings (see harness.rs): props, placed props and rooms, what follows a part moved whole, and flat paths.

use super::Bindings;
use super::common::{design, design_after, option, part_value, yes};
use crate::api::plain_companion::{arg, arg_opt, companion, get, items, obj, record, Js};
use super::format::{at, flag, raw, slot, word, Res};
use super::u1c1::{made, matrix, out};
use crate::build::path_frames::{self as df, PathStep};
use crate::companion::placed_props::{self as pp, MakeLocalTarget, MakePropLocalTargets};
use crate::companion::rec::{Rec, Text};
use crate::companion::rooms as ro;
use crate::companion::types::{LibraryRef, LinkEnd, PlacedPart, PlacedProp, PlacedProps, PropDef, PropLibrary, RoomLinkKind, RoomRecord, RoomsEntry};
use crate::companion::prop_library::{PropEdit, PropParts};
use crate::companion::{drop, Companion, prop_library as pl, surface_uv_follow as sf};
use crate::format::design::{Design, DesignType};
use crate::format::new_design::new_design;
use crate::format::parts::PartId;
use crate::format::view::{bytes, object, slot as slot_value};
use crate::js::json::Map;
use crate::knowledge::fresh_part::fresh_part;
use crate::model::mat4::identity;
use crate::model::symmetry_follow::{self as sy};
use crate::ops::Ops;
use crate::wire::{SohError, Value};
use std::sync::Arc;

record!(PathStep { p = "p", t = "t", k = "k", len = "len", at = "at" });

fn ids(a: &[Value], i: usize) -> Res<Vec<PartId>> {
    arg(a, i)
}
/// The part ids of a Set or a list; none when it is left out.
fn id_set<T: FromIterator<PartId>>(a: &[Value], i: usize) -> Res<T> {
    match at(a, i) {
        Value::Undef => Ok(std::iter::empty().collect()),
        Value::Set(l) | Value::List(l) => l.iter().map(PartId::of).collect(),
        _ => Err(SohError::arg("not part ids")),
    }
}
fn copies(v: &Value) -> Res<Vec<(PartId, [f64; 16])>> {
    items(v)?.iter().map(|c| Ok((Js::of(get(obj(c)?, "id"))?, Js::of(get(obj(c)?, "m"))?))).collect()
}
fn target(v: &Value) -> Res<MakeLocalTarget> {
    let m = obj(v)?;
    Ok(if let Value::Str(k) = get(m, "placed") { MakeLocalTarget::Placed { placed: k.clone() } } else { MakeLocalTarget::Part { part: Js::of(get(m, "part"))? } })
}

// A refusal's or a note's text stands in Rust where it is said, so each is had by asking for what says it.

/// What a call that must refuse says.
fn said<T>(r: Res<T>) -> Res<String> {
    r.err().map(|e| e.message).ok_or_else(|| SohError::arg("it was to refuse, and didn't"))
}
/// The two parts of a refusal: what can't be done, and why.
fn split(message: String) -> Res<(String, String)> {
    message.split_once(": ").map(|(what, why)| (what.to_owned(), why.to_owned())).ok_or_else(|| SohError::arg("a refusal with no reason"))
}
/// What relocating `lib-2` to `path` says, in a design whose `lib-1` is read from there, for a library of this id.
fn relocated(path: &Text, id: &str) -> Res<(String, String)> {
    let library = |path: Text, id: &str| LibraryRef { path, id: id.into(), cache: Arc::default() };
    let libraries = [("lib-1".into(), library(path.clone(), "one")), ("lib-2".into(), library("Second.SoH".into(), "two"))].into_iter().collect();
    let c = Arc::new(Companion { props: Some(Arc::new(PlacedProps { libraries, ..PlacedProps::default() })), ..Companion::default() });
    split(said(pp::relocate_library(&c, &"lib-2".into(), path, &id.into()))?)
}
/// What making a placed prop of these parts local says.
fn local_note(name: &Text, ids: &[PartId], part: Option<PartId>) -> Res<Value> {
    let parts = ids.iter().map(|id| PlacedPart { id: *id, from: format!("m{id}").into(), matrix: identity() }).collect();
    // With no such library its name is its key's.
    let placed = PlacedProp { library: "lib-1".into(), prop: name.clone(), frame: identity(), room_group: None, back_group: None, parts, removed: vec![], slots: Default::default(), room: None };
    let props = PlacedProps { libraries: Rec::new(), placed: [("placed-1".into(), placed)].into_iter().collect(), game: None };
    let c = Arc::new(Companion { props: Some(Arc::new(props)), ..Companion::default() });
    let target = part.map_or_else(|| MakeLocalTarget::Placed { placed: "placed-1".to_owned() }, |part| MakeLocalTarget::Part { part });
    out(pp::make_prop_local(&c, &MakePropLocalTargets::MakeLocalTarget(target))?.notes.concat())
}
/// A library of one prop, `prop-1`, of this name and these parts.
fn library_of(name: &Text, ids: &[PartId]) -> Arc<Companion> {
    let members = ids.iter().enumerate().map(|(i, id)| (format!("m{}", i + 2).into(), *id)).collect();
    let props = [("prop-1".into(), PropDef { name: name.clone(), frame: identity(), members, room: None, foot: None })].into_iter().collect();
    Arc::new(Companion { library: Some(Arc::new(PropLibrary { id: "kit".into(), next: 1000.0, props })), ..Companion::default() })
}
/// A design of these parts.
fn with_ids(ids: &[PartId]) -> Res<Arc<Design>> {
    let d = new_design(DesignType::Spacecraft, None)?;
    let parts = ids.iter().map(|id| fresh_part(1, Some(*id))).collect::<Res<Arc<[_]>>>()?;
    Ok(d.with_parts(d.parts.after(parts)))
}
/// The parts asked for, as a prop's: no door among them brings others.
fn as_asked(ids: &[PartId]) -> Res<PropParts> {
    Ok(PropParts { ids: ids.to_vec(), problem: None, notes: vec![], box_: None })
}
fn make(c: &Arc<Companion>, name: &Text, ids: &[PartId]) -> Res<PropEdit> {
    pl::make_prop(c, &with_ids(ids)?, name, ids, &mut |_, _, ids, _| as_asked(ids))
}
/// What updating a prop of the parts `was` to the parts `now` says.
fn updated(name: &Text, was: &[PartId], now: &[PartId]) -> Res<Value> {
    out(pl::update_prop(&library_of(name, was), &with_ids(now)?, &"prop-1".into(), name, now, &[], &mut |_, _, ids, _| as_asked(ids))?.notes.concat())
}
/// A part id that is none of these.
fn another(ids: &[PartId]) -> PartId {
    (0..=u16::MAX).map(PartId).find(|id| !ids.contains(id)).unwrap_or(PartId(0))
}

fn new_entry((entry, key): (Arc<RoomsEntry>, Text)) -> Res<Value> {
    Ok(object([("key", key.js()), ("entry", entry.js())]))
}
fn with_new_link(a: &mut [Value]) -> Res<Value> {
    let o = arg_opt::<Map>(a, 3)?.unwrap_or_default();
    let given = |k: &str| o.get(k).filter(|v| **v != Value::Undef);
    // Read before the call, which can't refuse.
    let outline = given("outline").map(Js::of).transpose()?;
    let part = given("part").map(Js::of).transpose()?;
    let planned = given("planned").map(Js::of).transpose()?;
    let gap = given("gap").map(Js::of).transpose()?;
    let crew = given("crew").map(Js::of).transpose()?;
    let parts = given("parts").map(Js::of).transpose()?;
    new_entry(ro::with_new_link(&arg(a, 0)?, arg::<RoomLinkKind>(a, 1)?, arg::<Vec<LinkEnd>>(a, 2)?, &mut |l| {
        if let Some(x) = &outline {
            l.outline = Vec::clone(x);
        }
        if let Some(x) = part {
            l.part = x;
        }
        if let Some(x) = planned {
            l.planned = x;
        }
        if let Some(x) = gap {
            l.gap = x;
        }
        if let Some(x) = crew {
            l.crew = x;
        }
        if let Some(x) = &parts {
            l.parts = Vec::clone(x);
        }
    }))
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:placed-props.libraryPathProblem" => |a| out(pp::library_path_problem(at(a, 0))),
        "h:placed-props.placedPropsProblem" => |a| out(pp::placed_props_problem(at(a, 0))),
        "h:placed-props.placedPropsOf" => |a| out(pp::placed_props_of(&companion(a, 0)?)),
        "h:placed-props.placedOf" => |a| {
            Ok(pp::placed_of(&companion(a, 0)?, arg(a, 1)?).map_or(Value::Null, |r| object([("key", r.key.js()), ("placed", r.placed.js()), ("part", r.part.js())])))
        },
        "h:placed-props.cachedParts" => |a| {
            let r = pp::cached_parts(&arg(a, 0)?, &arg(a, 1)?);
            Ok(Value::Map(r.iter().map(|(k, p)| Ok((k.js(), part_value(p)?))).collect::<Res<_>>()?))
        },
        "h:placed-props.renameLibraryPathsIn" => |a| made(pp::rename_library_paths_in(&companion(a, 0)?, &arg(a, 1)?)),
        "h:prop-library.libraryOf" => |a| out(pl::library_of(&companion(a, 0)?)),
        "h:prop-library.libraryIdOfText" => |a| out(pl::library_id_of_text(word(at(a, 0))?)),
        "h:prop-library.propOfPart" => |a| {
            Ok(pl::prop_of_part(&companion(a, 0)?, arg(a, 1)?).map_or(Value::Null, |r| object([("key", r.key.js()), ("prop", r.prop.js()), ("member", r.member.js())])))
        },
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:placed-props.placedLinkRefusal" => |a| out(pp::placed_link_refusal(arg(a, 0)?)),
        "h:placed-props.toBase64" => |a| out(pp::to_base64(raw(at(a, 0))?)),
        "h:placed-props.fromBase64" => |a| Ok(bytes(&pp::from_base64(word(at(a, 0))?))),
        "h:placed-props.cacheSlot" => |a| out(pp::cache_slot(&slot(at(a, 0))?)?),
        "h:placed-props.cachedSlot" => |a| Ok(pp::cached_slot(word(at(a, 0))?).map_or(Value::Null, |s| slot_value(&s))),
        "h:placed-props.libraryRefProblem" => |a| out(pp::library_ref_problem(at(a, 0))),
        "h:placed-props.readPlacedProps" => |a| {
            let r = pp::read_placed_props(at(a, 0));
            let unused = object([("libraries", r.unused.libraries.js()), ("placed", r.unused.placed.js())]);
            Ok(object([("problem", r.problem.js()), ("props", r.props.js()), ("unused", unused), ("extra", r.extra.js()), ("warnings", r.warnings.js())]))
        },
        "h:placed-props.followPlaced" => |a| out(pp::follow_placed(&arg(a, 0)?, &ids(a, 1)?, &matrix(a, 2)?)),
        "h:placed-props.dropPlacedParts" => |a| made(drop::drop_placed_parts(&companion(a, 0)?, &id_set(a, 1)?, &id_set(a, 2)?)),
        "h:placed-props.withPlacedProps" => |a| made(drop::with_placed_props(&companion(a, 0)?, arg(a, 1)?)),
        "h:placed-props.relocateLibrary" => |a| made(pp::relocate_library(&companion(a, 0)?, &arg(a, 1)?, &arg(a, 2)?, &arg(a, 3)?)),
        "h:placed-props.libraryPathsOf" => |a| out(pp::library_paths_of(&companion(a, 0)?)),
        "h:placed-props.makePropLocal" => |a| {
            let targets = match at(a, 1) {
                Value::List(l) => MakePropLocalTargets::MakeLocalTargets(l.iter().map(target).collect::<Res<_>>()?),
                v => MakePropLocalTargets::MakeLocalTarget(target(v)?),
            };
            let r = pp::make_prop_local(&companion(a, 0)?, &targets)?;
            Ok(object([("companion", r.companion.js()), ("notes", r.notes.js())]))
        },
        "h:placed-props.placedPropProblem" => |a| out(pp::read_placed(at(a, 0), &arg(a, 1)?).err()),
        "h:placed-props.PLACED_PROPS_KEPT" => |_| out(drop::PLACED_PROPS_KEPT.to_owned()),
        "h:placed-props.RELOCATE_WHAT" => |_| out(relocated(&"First.SoH".into(), "other")?.0),
        "h:placed-props.MAKE_LOCAL_WHAT" => |_| out(split(said(pp::make_prop_local(&Arc::default(), &MakePropLocalTargets::MakeLocalTargets(vec![])))?)?.0),
        "h:placed-props.libraryPathsMeetRefusal" => |a| out(relocated(&arg(a, 0)?, "two")?.1),
        "h:placed-props.otherLibraryRefusal" => |a| out(relocated(&arg(a, 0)?, "other")?.1),
        "h:placed-props.propMadeLocalNote" => |a| local_note(&arg(a, 0)?, &ids(a, 1)?, None),
        "h:placed-props.propMadeLocalForPartNote" => |a| local_note(&arg(a, 1)?, &ids(a, 2)?, Some(arg(a, 0)?)),
        "h:placed-props.notPlacedRefusal" => |a| {
            let target = MakeLocalTarget::Part { part: arg(a, 0)? };
            out(split(said(pp::make_prop_local(&Arc::default(), &MakePropLocalTargets::MakeLocalTarget(target)))?)?.1)
        },
        "h:prop-library.NOT_A_LIBRARY" => |_| out(said(pl::dissolve_prop(&Arc::default(), &"prop-1".into()))?),
        "h:prop-library.PROP_NAME_EMPTY" => |_| out(said(make(&library_of(&"Chair".into(), &[PartId(1)]), &" ".into(), &[PartId(2)]))?),
        "h:prop-library.PROP_NO_PARTS" => |_| out(said(make(&library_of(&"Chair".into(), &[PartId(1)]), &"Bunk".into(), &[]))?),
        "h:prop-library.propNameTakenRefusal" => |a| {
            let name = arg(a, 0)?;
            out(said(make(&library_of(&name, &[PartId(1)]), &name, &[PartId(2)]))?)
        },
        "h:prop-library.partInPropRefusal" => |a| {
            let id = [arg(a, 0)?];
            out(said(make(&library_of(&arg(a, 1)?, &id), &"Another".into(), &id))?)
        },
        "h:prop-library.noPropRefusal" => |a| out(said(pl::dissolve_prop(&library_of(&"Chair".into(), &[]), &arg(a, 0)?))?),
        "h:prop-library.propJoinedNote" => |a| {
            let joined = ids(a, 1)?;
            let was = another(&joined);
            updated(&arg(a, 0)?, &[was], &[&joined[..], &[was]].concat())
        },
        "h:prop-library.propLeftNote" => |a| {
            let left = ids(a, 1)?;
            let stays = another(&left);
            updated(&arg(a, 0)?, &[&left[..], &[stays]].concat(), &[stays])
        },
        "h:prop-library.propDefProblem" => |a| out(pl::read_prop(at(a, 0), arg(a, 1)?).err()),
        "h:prop-library.PROP_NAME_MAX" => |_| out(pl::PROP_NAME_MAX),
        "h:prop-library.readLibrary" => |a| {
            let r = pl::read_library(at(a, 0));
            Ok(object([("problem", r.problem.js()), ("library", r.library.js()), ("unused", r.unused.js()), ("extra", r.extra.js()), ("warnings", r.warnings.js())]))
        },
        "h:prop-library.followPropFrames" => |a| out(pl::follow_prop_frames(&arg(a, 0)?, &ids(a, 1)?, &matrix(a, 2)?)),
        "h:prop-library.dropPropParts" => |a| out(drop::drop_prop_parts(&arg(a, 0)?, &id_set(a, 1)?)),
        "h:prop-library.dissolveProp" => |a| made(pl::dissolve_prop(&companion(a, 0)?, &arg(a, 1)?)),
        "h:rooms.EMPTY_ROOMS" => |_| out(RoomsEntry { next: 1.0, ..RoomsEntry::default() }),
        "h:rooms.DEFAULT_TURN_DEG" => |_| out(ro::DEFAULT_TURN_DEG),
        "h:rooms.SAME_OUTLINE_FT" => |_| out(ro::SAME_OUTLINE_FT),
        "h:rooms.turnDegOf" => |a| out(ro::turn_deg_of(&arg(a, 0)?)),
        "h:rooms.isRigid" => |a| yes(ro::is_rigid(a.first()).is_some()),
        "h:rooms.roomProblem" => |a| out(ro::room_problem(at(a, 0))),
        "h:rooms.roomLinkProblem" => |a| out(ro::room_link_problem(at(a, 0))),
        "h:rooms.readRooms" => |a| {
            let r = ro::read_rooms(at(a, 0));
            let mut m = Map::new();
            m.insert("entry".to_owned(), r.entry.js());
            if let Some(u) = &r.unused {
                m.insert("unused".to_owned(), u.js());
            }
            if let Some(v) = &r.value {
                m.insert("value".to_owned(), v.clone());
            }
            m.insert("warnings".to_owned(), r.warnings.js());
            Ok(Value::Obj(m))
        },
        "h:rooms.writeRooms" => |a| out(ro::write_rooms_with(&arg(a, 0)?, None)),
        "h:rooms.writeRoomsWith" => |a| out(ro::write_rooms_with(&arg(a, 0)?, arg_opt(a, 1)?.as_ref())),
        "h:rooms.withNewRoom" => |a| new_entry(ro::with_new_room(&arg(a, 0)?, arg(a, 1)?)),
        "h:rooms.withNewLink" => with_new_link,
        "h:rooms.roomPartIds" => |a| out(drop::room_part_ids(&arg::<RoomRecord>(a, 0)?).collect::<Vec<_>>()),
        "h:rooms.linkPartIds" => |a| out(drop::link_part_ids(&arg(a, 0)?).collect::<Vec<_>>()),
        "h:rooms.linkFrame" => |a| out(ro::link_frame(&arg(a, 0)?, &arg(a, 1)?)),
        "h:rooms.canonicalLoop" => |a| out(ro::canonical_loop(&arg::<Vec<f64>>(a, 0)?)),
        "h:rooms.canonicalWritten" => |a| out(ro::canonical_written(&arg::<Vec<Vec<Vec<f64>>>>(a, 0)?)),
        "h:rooms.looksScaled" => |a| out(ro::looks_scaled(&arg(a, 0)?, arg(a, 1)?)),
        "h:rooms.followRooms" => |a| made(ro::follow_rooms(&companion(a, 0)?, &ids(a, 1)?, &matrix(a, 2)?)),
        "h:rooms.dropRoomParts" => |a| out(drop::drop_room_parts(&companion(a, 0)?, &id_set(a, 1)?, &id_set(a, 2)?)),
        "h:surface-uv-follow.droppedPinsNote" => |a| out(sf::dropped_pins_note(&arg::<Vec<_>>(a, 0)?)),
        "h:surface-uv-follow.followSurfaceUv" => |a| made(sf::follow_surface_uv(&companion(a, 0)?, &ids(a, 1)?, &matrix(a, 2)?)),
        "h:surface-uv-follow.hasMaskFaces" => |a| yes(sf::has_mask_faces(arg_opt(a, 0)?.as_ref())),
        "h:surface-uv-follow.lostMaskNotes" => |a| {
            let before = design(a, 0)?;
            out(sf::lost_mask_notes(&before, &companion(a, 1)?, &design_after(&before, a, 0, 2)?, &companion(a, 3)?))
        },
        "h:symmetry-follow.followPlane" => |a| out(sy::follow_plane(&arg(a, 0)?, &matrix(a, 1)?)),
        "h:symmetry-follow.followSymmetry" => |a| out(sy::follow_symmetry(&companion(a, 0)?, &ids(a, 1)?, &matrix(a, 2)?)),
        "h:symmetry-follow.followHiddenFaces" => |a| out(sy::follow_hidden_faces(&companion(a, 0)?, &ids(a, 1)?, &matrix(a, 2)?)),
        "h:symmetry-follow.followParts" => |a| made(sy::follow_parts(&companion(a, 0)?, &ids(a, 1)?, &matrix(a, 2)?)),
        "h:symmetry-follow.copySymmetry" => |a| made(sy::copy_symmetry(&companion(a, 0)?, arg(a, 1)?, &copies(at(a, 2))?)),
        "h:symmetry-follow.groupSymmetry" => |a| out(sy::group_symmetry(&arg(a, 0)?, &arg(a, 1)?, arg(a, 2)?, arg_opt(a, 3)?.as_ref())?),
        "h:path-frames.pathSteps" => |a| out(df::path_steps(&arg::<Vec<_>>(a, 0)?, arg(a, 1)?, arg_opt(a, 2)?.as_ref())),
        "h:path-frames.pathLength" => |a| out(df::path_length(&arg::<Vec<_>>(a, 0)?)),
        "h:path-frames.pathAt" => |a| {
            let (p, t) = df::path_at(&arg::<Vec<_>>(a, 0)?, arg(a, 1)?, arg_opt(a, 2)?.unwrap_or(false))?;
            Ok(object([("p", p.js()), ("t", t.js())]))
        },
        "h:path-frames.pathCrossesItself" => |a| yes(df::path_crosses_itself(&arg::<Vec<_>>(a, 0)?, arg(a, 1)?)),
    );
}
