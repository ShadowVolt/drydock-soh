// SPDX-License-Identifier: MIT
//! Unit 4C-5's bindings (see harness.rs).

use super::Bindings;
use crate::api::plain_out::design_value;
use crate::api::plain_companion::{self as records, Js};
use super::format::{part_header, slot};
use crate::api::plain_out::Plain;
use super::u4c2::*;
use crate::build::{kit, part_modules, paste, place_props as pp, prop_overrides as po, prop_part_types as pt, prop_status as ps, prop_update as pu, ties};
use crate::companion::placed_props::{read_cached, write_placed_props};
use crate::companion::types::{CachedProp, LibraryRef, PlacedProps};
use crate::companion::{Rec, Text};
use crate::format::parts::Part;
use crate::format::view::{self, num, object, or_null, text};
use crate::js::json::Map;
use crate::js::map::JsMap;
use crate::ops::Ops;
use crate::vec3::Bounds;
use crate::wire::{SohError, Value};
use std::sync::Arc;

fn library(v: &Value) -> Res<pp::LibraryInput> {
    let m = map(v)?;
    Ok(pp::LibraryInput { design: design_of(field(m, "design"))?, companion: pp::with_layers(&companion_of(field(m, "companion"))?, m)?, path: typed(&[field(m, "path").clone()], 0, "path")?, whole: matches!(m.get("whole"), Some(Value::Bool(true))) })
}
fn bounds(b: &Bounds) -> Value {
    object([("min", point(&b.min)), ("max", point(&b.max))])
}
fn cached(a: &[Value], i: usize) -> Res<Arc<CachedProp>> {
    read_cached(at(a, i)).map(Arc::new).map_err(SohError::arg)
}
/// A cached prop as its library ref writes it.
fn cached_value(p: Arc<CachedProp>) -> Value {
    let (mut cache, mut held) = (Rec::new(), PlacedProps::default());
    cache.insert(Text::from("p"), p);
    held.libraries.insert(Text::from("l"), LibraryRef { path: Text::from("x.SoH"), id: Text::from("x"), cache: Arc::new(cache) });
    let whole = write_placed_props(Some(&held), None, &None);
    let step = |v: Option<Value>, k: &str| if let Some(Value::Obj(m)) = v { m.get(k).cloned() } else { None };
    ["libraries", "l", "cache", "p"].iter().fold(whole, |v, k| step(v, k)).unwrap_or(Value::Null)
}
fn numbers<K: TryFrom<i64> + Eq + std::hash::Hash + Clone, V: TryFrom<i64>>(v: &Value) -> Res<JsMap<K, V>> {
    let Value::Map(l) = v else { return wrong("a map") };
    l.iter().map(|(k, v)| Ok((int(k)?, int(v)?))).collect::<Res<Vec<_>>>().map(|l| l.into_iter().collect())
}
fn shared(a: &[Value], i: usize) -> Res<Arc<Part>> {
    part(at(a, i)).map(Arc::new)
}
fn difference(o: &po::PartOverride) -> Value {
    let mark = |b: bool| if b { Value::Bool(true) } else { Value::Undef };
    object([("shape", Value::Bool(o.shape)), ("paint", Value::Bool(o.paint)), ("module", mark(o.module)), ("spots", mark(o.spots))])
}
fn by_text(l: impl Iterator<Item = (String, Value)>) -> Value {
    let mut m = Map::new();
    l.for_each(|(k, v)| drop(m.insert(k, v)));
    Value::Obj(m)
}
fn state_meshes(p: &Part) -> Value {
    or_null(po::meshes_of(p), |l| all(l, |m| object([("state", num(m.state.0)), ("faces", faces(&m.mesh))])))
}
fn part_type(t: &pt::PropPartType) -> Value {
    object([("role", text(t.role.name())), ("group", text(t.group.name()))])
}
fn placed_rooms(a: &mut [Value]) -> Res<Value> {
    let r = pp::placed_rooms(&design(a, 0)?, &library(at(a, 1))?, &string(a, 2)?, &mat(a, 3)?, given_companion(a, 4)?.as_ref())?;
    let unfound = all(&r.unfound, |u| text(u.name()));
    Ok(object([("room", or_null(r.room.as_deref(), text)), ("back", or_null(r.back.as_deref(), text)), ("unfound", unfound), ("door", Value::Bool(r.door))]))
}
fn placing_cost(a: &mut [Value]) -> Res<Value> {
    let Value::List(keys) = at(a, 3) else { return Err(crate::api::plain::must_be("placingCost: props", "a list of prop keys, like ['prop-1']")) };
    let props = keys.iter().map(|k| typed::<Text>(std::slice::from_ref(k), 0, "placingCost: props")).collect::<Res<Vec<_>>>()?;
    let r = pp::placing_cost(&design(a, 0)?, &given_companion(a, 1)?.unwrap_or_else(crate::companion::empty_companion), &library(at(a, 2))?, &props)?;
    let three = |x: [f64; 3]| object([("before", num(x[0])), ("after", num(x[1])), ("apart", num(x[2]))]);
    Ok(object([("new", num(r.new as f64)), ("had", num(r.had as f64)), ("slots", three(r.slots.map(|n| n as f64))), ("bytes", three(r.bytes)), ("allPacked", Value::Bool(r.all_packed))]))
}
fn tied(a: &mut [Value]) -> Res<Value> {
    let r = ties::tied_refs(&shared(a, 0)?, id(a, 1)?, &numbers(at(a, 2))?)?;
    let cleared = all(&r.cleared, |c| object([("name", text(&*c.name)), ("was", num(c.was))]));
    Ok(object([("values", by_text(r.values.iter().map(|(k, v)| (k.clone(), num(*v))))), ("cleared", cleared)]))
}

fn carried(a: &mut [Value]) -> Res<Value> {
    let d = design(a, 0)?;
    let source = each(at(a, 1), slot)?.try_into().or_else(|_| wrong("15 slots"))?;
    let Value::Set(used) = at(a, 2) else { return wrong("a set") };
    let word = |k: &str| typed::<String>(&[field(map(at(a, 3))?, k).clone()], 0, k);
    let (what, from, move_in, items, faces) = (word("what")?, word("source")?, word("moveIn")?, word("items")?, word("faces")?);
    let words = kit::SlotWords { what: &what, source: &from, move_in: &move_in, items: &items, faces: &faces };
    let r = kit::carry_slots(&d, &source, &used.iter().map(int).collect::<Res<_>>()?, &words)?;
    Ok(object([
        ("map", Value::Map(r.map.iter().map(|(k, v)| (num(*k), num(*v))).collect())),
        ("header", view::header(&d.head.header)),
        ("palette", all(&r.palette, view::slot)),
        ("added", num(r.added as f64)),
        ("notes", texts(&r.notes)),
        ("carried", all(&r.carried, |c| object([("slot", num(c.slot)), ("name", key(&c.name)), ("image", Value::Bool(c.image))]))),
    ]))
}
fn module(m: &part_modules::PartModule) -> Value {
    object([("part", id_value(m.part)), ("system", num(m.system)), ("module", num(m.module)), ("fits", all(&m.fits, Plain::out)), ("counts", Value::Bool(m.counts)), ("first", id_value(m.first))])
}

/// An object's whole-number keys and values.
fn slots(v: &Value) -> Res<std::collections::BTreeMap<u8, u8>> {
    map(v)?.iter().map(|(k, v)| Ok((k.to_string().parse().map_err(|_| SohError::arg("a slot"))?, int(v)?))).collect()
}
fn cached_groups(a: &mut [Value]) -> Res<Value> {
    let m = map(at(a, 0))?;
    let mut cache = Rec::new();
    for (k, v) in map(field(m, "cache"))?.iter() {
        cache.insert(k.clone(), Arc::new(read_cached(v).map_err(SohError::arg)?));
    }
    let word = |k: &str| typed::<Text>(&[field(m, k).clone()], 0, k);
    let lib = LibraryRef { path: word("path")?, id: word("id")?, cache: Arc::new(cache) };
    let group = |i: usize| opt(at(a, i), |v| typed::<String>(std::slice::from_ref(v), 0, "a group"));
    let r = pp::cached_prop_groups(&lib, &typed(a, 1, "a key")?, group(2)?.as_deref(), group(3)?.as_deref())?;
    Ok(Value::Map(r.iter().map(|(k, g)| (id_value(*k), or_null(g.as_ref(), |u| crate::js::json::string_value(u)))).collect()))
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:prop-part-types.PROP_PART_TYPES" => |_| Ok(by_text(pt::prop_part_types().iter().map(|(k, v)| (k.to_string(), part_type(v))))),
        "h:prop-part-types.PROP_REFUSED" => |_| Ok(by_text(pt::prop_refused().iter().map(|(k, v)| (k.to_string(), text(*v))))),
        "h:kit.kitPieces" => |a| Ok(all(&kit::kit_pieces(&design(a, 0)?), |k| object([("name", text(&*k.name)), ("partIds", id_list(&k.part_ids)), ("bounds", bounds(&k.bounds))]))),
        "h:part-modules.partModule" => |a| Ok(or_null(part_modules::part_module(&design(a, 0)?, id(a, 1)?)?.as_ref(), module)),
        "h:paste.clipOf" => |a| design_value(&paste::clip_of(&design(a, 0)?, &ids(a, 1)?)?),
        "h:paste.clipCenter" => |a| Ok(point(&paste::clip_center(&design(a, 0)?))),
        "h:place-props.propsIn" => |a| {
            let l = pp::props_in(&library(at(a, 0))?)?;
            Ok(all(&l, |p| object([("key", text(&*p.key)), ("name", text(&*p.name)), ("partIds", id_list(&p.part_ids)), ("bounds", bounds(&p.bounds)), ("problem", or_null(p.problem.as_deref(), text))])))
        },
        "h:place-props.placedRooms" => placed_rooms,
        "h:place-props.doorPropRooms" => |a| Ok(or_null(pp::door_prop_rooms(&design(a, 0)?, &library(at(a, 1))?, &string(a, 2)?, &mat(a, 3)?)?, |l| all(&l, |s| or_null(s.as_deref(), text)))),
        "h:prop-overrides.propOverrides" => |a| Ok(Value::Map(po::prop_overrides(&design(a, 0)?, &companion(a, 1)?).iter().map(|(k, v)| (id_value(*k), difference(v))).collect())),
        "h:prop-part-types.unlistedPartTypes" => |a| Ok(texts(&pt::unlisted_part_types(&typed(a, 0, "the types")?))),
        "h:prop-part-types.propPartsProblem" => |a| Ok(or_null(pt::prop_parts_problem(&design(a, 0)?, &ids(a, 1)?), text)),
        "h:prop-status.propStatus" => |a| Ok(by_text(ps::prop_status(&companion(a, 0)?, &string(a, 1)?, opt(at(a, 2), library)?.as_ref())?.iter().map(|(k, v)| (k.clone(), text(v.name()))))),
        "h:prop-status.propFingerprints" => |a| Ok(by_text(ps::prop_fingerprints(&library(at(a, 0))?).iter().map(|(k, v)| (k.clone(), text(&**v))))),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:prop-overrides.propPartsBackNote" => |a| Ok(text(po::prop_parts_back_note(&string(a, 0)?, &ids(a, 1)?))),
        "h:prop-overrides.propHelpersKeptNote" => |a| Ok(text(po::prop_helpers_kept_note(&string(a, 0)?, &ids(a, 1)?))),
        "h:prop-overrides.propSpotsKeptNote" => |a| Ok(text(po::prop_spots_kept_note(&string(a, 0)?, &string(a, 1)?, &ids(a, 2)?))),
        "h:prop-overrides.propEndsKeptNote" => |a| Ok(text(po::prop_ends_kept_note(&string(a, 0)?, &string(a, 1)?, &ids(a, 2)?))),
        "h:prop-update.propEndsKeptNote" => |a| Ok(text(po::prop_ends_kept_note(&string(a, 0)?, &string(a, 1)?, &ids(a, 2)?))),
        "h:prop-update.propSpotsKeptNote" => |a| Ok(text(po::prop_spots_kept_note(&string(a, 0)?, &string(a, 1)?, &ids(a, 2)?))),
        "h:prop-update.propUpdatedNote" => |a| Ok(text(pu::prop_updated_note(&string(a, 0)?, &string(a, 1)?, &ids(a, 2)?))),
        "h:prop-update.propPartsAddedNote" => |a| Ok(text(pu::prop_parts_added_note(&string(a, 0)?, &string(a, 1)?, &ids(a, 2)?))),
        "h:prop-update.propPartsRemovedNote" => |a| Ok(text(pu::prop_parts_removed_note(&string(a, 0)?, &string(a, 1)?, &ids(a, 2)?))),
        "h:prop-update.propPartsKeptPlainNote" => |a| Ok(text(pu::prop_parts_kept_plain_note(&string(a, 0)?, &string(a, 1)?, &ids(a, 2)?))),
        "h:prop-update.propPaintKeptNote" => |a| Ok(text(pu::prop_paint_kept_note(&string(a, 0)?, &string(a, 1)?, &ids(a, 2)?))),
        "h:prop-update.propShapeKeptNote" => |a| Ok(text(pu::prop_shape_kept_note(&string(a, 0)?, &string(a, 1)?, &ids(a, 2)?))),
        "h:prop-update.propBothKeptNote" => |a| Ok(text(pu::prop_both_kept_note(&string(a, 0)?, &string(a, 1)?, &ids(a, 2)?))),
        "h:prop-update.propShapeHeldNote" => |a| Ok(text(pu::prop_shape_held_note(&string(a, 0)?, &string(a, 1)?, &ids(a, 2)?))),
        "h:prop-update.propPaintHeldNote" => |a| Ok(text(pu::prop_paint_held_note(&string(a, 0)?, &string(a, 1)?, &ids(a, 2)?))),
        "h:prop-update.propLockedUpdatedNote" => |a| Ok(text(pu::prop_locked_updated_note(&string(a, 0)?, &string(a, 1)?, &ids(a, 2)?))),
        "h:prop-update.propNotInLibraryNote" => |a| Ok(text(pu::prop_not_in_library_note(&string(a, 0)?, &string(a, 1)?))),
        "h:prop-update.propOtherLibraryNote" => |a| Ok(text(pu::prop_other_library_note(&string(a, 0)?, &string(a, 1)?))),
        "h:place-props.propDoorPathNote" => |a| Ok(text(pp::prop_door_path_note(&string(a, 0)?, &string(a, 1)?))),
        "h:place-props.notALibraryRefusal" => |a| Ok(text(pp::not_a_library_refusal(&string(a, 0)?))),
        "h:place-props.propRoomKeptNote" => |a| Ok(text(pp::prop_room_kept_note(&string(a, 0)?))),
        "h:place-props.propPlacedAsReadNote" => |a| Ok(text(pp::prop_placed_as_read_note(&string(a, 0)?))),
        "h:place-props.placedPropsBrokenRefusal" => |a| Ok(text(pp::placed_props_broken_refusal(&string(a, 0)?))),
        "h:prop-status.noLibraryRefRefusal" => |a| Ok(text(ps::no_library_ref_refusal(&string(a, 0)?))),
        "h:place-props.PLACE_PROP_WHAT" => |_| Ok(text(pp::PLACE_PROP_WHAT)),
        "h:place-props.PROPS_INTO_LIBRARY" => |_| Ok(text(pp::PROPS_INTO_LIBRARY)),
        "h:place-props.GROUP_NOT_STORED" => |_| Ok(text(pp::GROUP_NOT_STORED)),
        "h:place-props.NO_PROPS_TO_PLACE" => |_| Ok(text(pp::NO_PROPS_TO_PLACE)),
        "h:prop-overrides.REVERT_WHAT" => |_| Ok(text(po::REVERT_WHAT)),
        "h:prop-overrides.NOTHING_TO_REVERT" => |_| Ok(text(po::NOTHING_TO_REVERT)),
        "h:prop-overrides.PROPS_COMPANION_NEEDED" => |_| Ok(text(po::PROPS_COMPANION_NEEDED)),
        "h:prop-overrides.DUPLICATE_PLACED_WHAT" => |_| Ok(text(po::DUPLICATE_PLACED_WHAT)),
        "h:prop-status.PROP_STATUS_WHAT" => |_| Ok(text(ps::PROP_STATUS_WHAT)),
        "h:prop-update.UPDATE_PROPS_WHAT" => |_| Ok(text(pu::UPDATE_PROPS_WHAT)),
        "h:prop-update.GROUP_NOT_STORED" => |_| Ok(text(pp::GROUP_NOT_STORED)),
        "h:ties.TIES_UNREADABLE" => |_| Ok(text(ties::TIES_UNREADABLE)),
        "h:kit.GROUP_SINCE" => |_| Ok(num(kit::GROUP_SINCE)),
        "h:place-props.VIEW_BITS" => |_| Ok(num(pp::VIEW_BITS)),
        "h:place-props.DOOR_RECORD_NEAR" => |_| Ok(num(pp::DOOR_RECORD_NEAR)),
        "h:kit.heldParts" => |a| parts(kit::held_parts(&*design(a, 0)?)),
        "h:kit.facesOf" => |a| {
            let p = part(at(a, 0))?;
            Ok(or_null(kit::faces_of(&p), |l| Value::List(l.flat_map(|m| if let Value::List(l) = faces(m) { l } else { vec![] }).collect())))
        },
        "h:kit.carrySlots" => carried,
        "h:place-props.sameDoorRecords" => |a| Ok(Value::Bool(pp::same_values(Some(at(a, 0)), Some(at(a, 1)), pp::DOOR_RECORD_NEAR))),
        "h:kit.listCarried" => |a| {
            let carried = each(at(a, 1), |v| {
                let m = map(v)?;
                Ok(kit::CarriedSlot { slot: int(field(m, "slot"))?, name: typed(&[field(m, "name").clone()], 0, "a name")?, image: *field(m, "image") == Value::Bool(true) })
            })?;
            Ok(kit::list_carried(&records::companion(a, 0)?, &carried).js())
        },
        "h:kit.remapPart" => |a| view::part(&*kit::remap_part(&shared(a, 0)?, &numbers(at(a, 1))?)?),
        "h:ties.tiedRefs" => tied,
        "h:place-props.placingCost" => placing_cost,
        "h:place-props.noSuchPropRefusal" => |a| {
            Ok(text(pp::no_such_prop_refusal(&string(a, 0)?, &records::arg(a, 1)?)))
        },
        "h:place-props.propSidesKeptNote" => |a| {
            let sides = each(at(a, 1), |v| if *v == Value::Str("front".to_owned()) { Ok(pp::PlacedRoomsUnfound::Front) } else { Ok(pp::PlacedRoomsUnfound::Back) })?;
            Ok(text(pp::prop_sides_kept_note(&string(a, 0)?, &sides)))
        },
        "h:place-props.propTieNeededNote" => |a| Ok(text(pp::prop_tie_needed_note(&string(a, 0)?, int(at(a, 1))?, id(a, 2)?))),
        "h:place-props.propNoVolumeNote" => |a| Ok(text(pp::prop_no_volume_note(&string(a, 0)?, string(a, 1)?.starts_with("ftl:"), id(a, 2)?))),
        "h:place-props.propNotCountingNote" => |a| Ok(text(pp::prop_not_counting_note(&string(a, 0)?, id(a, 1)?, &ids(a, 2)?))),
        "h:place-props.withoutViewBits" => |a| Ok(view::part_header(&pp::without_view_bits(&part_header(at(a, 0))?))),
        "h:place-props.cachedPropMatches" => |a| Ok(Value::Bool(pp::cached_prop_matches(&cached(a, 0)?, &cached(a, 1)?))),
        "h:place-props.propAsRead" => |a| Ok(or_null(pp::prop_as_read(&library(at(a, 0))?, &string(a, 1)?)?, cached_value)),
        "h:place-props.cachedPropFingerprint" => |a| Ok(text(pp::cached_prop_fingerprint(&cached(a, 0)?))),
        "h:prop-overrides.notInLinkedPropRefusal" => |a| Ok(text(po::not_in_linked_prop_refusal(id(a, 0)?))),
        "h:prop-overrides.noPlacedPropRefusal" => |a| Ok(text(po::no_placed_prop_refusal(&typed::<Text>(a, 0, "a key")?))),
        "h:place-props.cachedPropGroups" => cached_groups,
        "h:prop-overrides.slotMap" => |a| Ok(Value::Map(po::slot_map(&slots(at(a, 0))?).iter().map(|(k, v)| (num(*k), num(*v))).collect())),
        "h:part-modules.partModuleSystem" => |a| Ok(num(crate::checks::report::part_module_system(int(at(a, 0))?))),
        "h:prop-overrides.faceDiff" => |a| Ok(or_null(po::face_diff(&mesh(at(a, 0))?, &mesh(at(a, 1))?).as_ref(), difference)),
        "h:prop-overrides.meshesOf" => |a| Ok(state_meshes(&part(at(a, 0))?)),
        "h:prop-overrides.withPoseOf" => |a| view::part(&*po::with_pose_of(&shared(a, 0)?, &part(at(a, 1))?)?),
        "h:prop-overrides.holdsCrewSpots" => |a| Ok(Value::Bool(po::holds_crew_spots(&part(at(a, 0))?))),
        "h:prop-overrides.withCrewSpotsOf" => |a| po::with_crew_spots_of(&shared(a, 0)?, &part(at(a, 1))?)?.map_or(Ok(Value::Null), |p| view::part(&p)),
        "h:prop-overrides.partDiff" => |a| Ok(difference(&po::part_diff(&part(at(a, 0))?, &part(at(a, 1))?))),
        "h:prop-overrides.moduleSetting" => |a| Ok(or_null(po::module_setting(&part(at(a, 0))?), num)),
        "h:prop-part-types.withDoorHelpers" => |a| Ok(id_list(&pt::with_door_helpers(&design(a, 0)?, &ids(a, 1)?, given_companion(a, 2)?.as_ref()))),
        "h:prop-part-types.partsListText" => |a| Ok(text(pt::parts_list_text(&ids(a, 0)?))),
        "h:prop-part-types.propHelpersNote" => |a| Ok(text(pt::prop_helpers_note(id(a, 0)?, &ids(a, 1)?))),
        "h:prop-part-types.propParts" => |a| {
            let p = pt::prop_parts(&design(a, 0)?, &companion(a, 1)?, &ids(a, 2)?, None);
            Ok(object([("ids", id_list(&p.ids)), ("problem", or_null(p.problem.as_deref(), text)), ("notes", texts(&p.notes)), ("box", or_null(p.box_.as_ref(), bounds))]))
        },
        "h:prop-update.propSkippedNote" => |a| Ok(text(pu::prop_skipped_note(&string(a, 0)?, &string(a, 1)?, &string(a, 2)?))),
    );
}
