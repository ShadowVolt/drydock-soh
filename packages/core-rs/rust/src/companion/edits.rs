// SPDX-License-Identifier: MIT
//! The edits of the companion alone, and its stale entries (the second half of companion/index.ts): an edit's arguments read
//! in the api's words, what it makes of the companion, and what the undo step is called. index.rs has their signatures.

use super::given::{flag, has_other_keys, id_key, list, obj, text, text_value};
use super::index::{CompanionEdit, StaleEntry, StaleEntryWhere, StationSetChange};
use super::layer_copy::quoted_key;
use super::links::{group_key_of, list_ids};
use super::placed_props::{make_prop_local, relocate_library, MakeLocalTarget, MakePropLocalTargets};
use super::prop_library::{dissolve_prop, make_prop, update_prop, PropEdit};
use super::sketches::{follow_picture_size, read_sketch, remove_sketch, set_sketch, sketch_edit_label, sketch_problem};
use super::surface_uv::{drop_stale_surface_uv, stale_overlay_parts, stale_sheet_parts, stale_surface_uv, stale_surface_uv_parts};
use super::text::{read_plane, read_probe, read_symmetry, write_plane, write_probe};
use super::{guide, hidden_faces, ignored, new_part_type, part_names, rooms, systems};
use crate::api::plain::{self, must_be};
use crate::build::companion_rules::companion_stale_entries;
use crate::build::prop_part_types::prop_parts;
use crate::companion::drop::{drop_placed_parts, drop_prop_parts, drop_room_parts, link_part_ids, room_part_ids, unlink_parts, Ids};
use crate::companion::*;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, MESH, WINDOW};
use crate::format::parts::{part_family, Family, PartId};
use crate::js::jsnum::to_js_string;
use crate::js::jsstr::cmp_utf16_units;
use crate::js::map::JsSet;
use crate::model::args::{is_int, Args, FromValue};
use crate::model::symmetry_follow::group_symmetry;
use crate::wire::Value;
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

// ------------------------------------------------------------------ reading an edit's arguments

/// A text that isn't empty.
fn full(v: &Value, place: &str, what: &str) -> Result<Text, SohError> {
    text(Some(v)).filter(|t| *t != "").ok_or_else(|| must_be(place, what))
}

/// None for null.
fn or_null<T>(v: &Value, read: impl FnOnce(&Value) -> Result<T, SohError>) -> Result<Option<T>, SohError> {
    if *v == Value::Null { Ok(None) } else { read(v).map(Some) }
}

const PLANE_KEYS: &str = "id, file, view, origin, u, v, widthFt, heightFt, opacity, locked, shown, extra";

/// A picture as a caller gives it, or what is wrong: a fault of a field, or a field it doesn't have.
fn given_plane(v: &Value) -> Result<ReferencePlane, (bool, String)> {
    let p = read_plane(v).map_err(|why| (true, why.strip_prefix("its ").unwrap_or(&why).to_owned()))?;
    let odd = p.extra.as_ref().is_some_and(|x| has_other_keys(x, &["extra"]));
    if odd { Err((false, format!("only {PLANE_KEYS}"))) } else { Ok(ReferencePlane { extra: None, ..p }) }
}

fn bare(why: &str, all: bool) -> &str {
    why.strip_prefix("its ").or_else(|| why.strip_prefix("a sketch is ").filter(|_| all)).unwrap_or(why)
}

fn set_change(v: &Value) -> Result<StationSetChange, SohError> {
    let m = obj(v).filter(|m| !has_other_keys(m, &["add", "remove"])).ok_or_else(|| must_be("setStationSet: change", "{ add?, remove? }: lists of part ids, or null to remove the override"))?;
    let ids = |k: &str| crate::model::args::field(m, k).map(|v| plain::ids(v, &format!("setStationSet: change.{k}"))).transpose();
    Ok(StationSetChange { add: ids("add")?, remove: ids("remove")? })
}

/// A placed prop by its key, or a placed part by its id.
pub(crate) fn prop_target(v: &Value, place: &str) -> Result<MakeLocalTarget, SohError> {
    let m = obj(v).filter(|m| m.len() == 1);
    if let Some(key) = m.and_then(|m| text(m.get("placed"))).filter(|t| *t != "") {
        return Ok(MakeLocalTarget::Placed { placed: key.to_string() });
    }
    match m.and_then(|m| m.get("part")) {
        Some(id) => Ok(MakeLocalTarget::Part { part: plain::id(id, &format!("{place}.part"))? }),
        None => Err(must_be(place, "{ placed: 'placed-1' } (a placed prop) or { part: 12 } (one placed part)")),
    }
}

fn no_twin(ids: &[&Text]) -> bool {
    ids.iter().collect::<HashSet<_>>().len() == ids.len()
}

/// The edit of the arguments a caller gave, refused in the words of the api's COMPANION_CHECKS.
pub(super) fn read(op: &str, a: &mut Args) -> Result<CompanionEdit, SohError> {
    use CompanionEdit as C;
    let mut arg = |i: usize| a.value(i).map(|v| v.unwrap_or(Value::Undef));
    let at = |name: &str| format!("{op}: {name}");
    const PROP_KEY: &str = "the prop's key, like 'prop-1'";
    const PROP_NAME: &str = "the prop's name (text)";
    Ok(match op {
        "setStationSet" => C::SetStationSet { station_id: plain::id(&arg(0)?, &at("stationId"))?, change: or_null(&arg(1)?, set_change)? },
        "saveProbe" => {
            let good = |p: &SavedProbe| p.name != "" && p.extra.as_ref().is_none_or(|x| x.from.is_none() && x.to.is_none() && x.state.is_none() && x.keys.as_ref().is_none_or(|k| !has_other_keys(k, &["extra"])));
            let probe = read_probe(&arg(0)?).filter(good);
            C::SaveProbe { probe: probe.ok_or_else(|| must_be(&at("probe"), "a saved probe: { name, from, to, state }, its name text that is not empty, each end { part } or { at: [x, y, z] }, and state as FLIGHT_STATE gives it"))? }
        }
        "deleteProbe" => C::DeleteProbe { name: full(&arg(0)?, &at("name"), "the probe's name (text that is not empty)")? },
        "dropStaleEntries" => C::DropStaleEntries,
        "setReference" => {
            let plane = given_plane(&arg(0)?).map_err(|(field, why)| must_be(&at("plane"), &format!("a reference picture {} {why}", if field { "whose" } else { "with" })))?;
            C::SetReference { plane }
        }
        "setReferences" => {
            let what = "a list of one or more reference pictures with different ids";
            let fail = |more: String| must_be(&at("planes"), &format!("{what}{more}"));
            let v = arg(0)?;
            let l = list(Some(&v)).filter(|l| !l.is_empty()).ok_or_else(|| fail(String::new()))?;
            let planes = l.iter().map(|p| given_plane(p).map_err(|(field, why)| fail(format!(", each {} {why}", if field { "one whose" } else { "with" })))).collect::<Result<Vec<_>, _>>()?;
            if !no_twin(&planes.iter().map(|p| &p.id).collect::<Vec<_>>()) {
                return Err(fail(String::new()));
            }
            C::SetReferences { planes }
        }
        "removeReference" => C::RemoveReference { id: full(&arg(0)?, &at("id"), "the reference picture's id (text that is not empty)")? },
        "setLiveSymmetry" => {
            let part = plain::id(&arg(0)?, &at("part"))?;
            C::SetLiveSymmetry { part, sym: or_null(&arg(1)?, |v| read_symmetry(v).map_err(|why| must_be(&at("sym"), &format!("{why}, or null to turn it off"))))? }
        }
        "unlinkPart" => match arg(0)? {
            v @ Value::List(_) => C::UnlinkPart { ids: plain::ids(&v, &at("id"))? },
            v => C::UnlinkPart { ids: vec![plain::id(&v, &at("id"))?] },
        },
        "setSketch" => {
            let v = arg(0)?;
            let why = |why: String| if why.starts_with("a sketch is") { why } else { format!("a sketch whose {}", bare(&why, false)) };
            C::SetSketch { sketch: read_sketch(&v).ok_or_else(|| must_be(&at("sketch"), &why(sketch_problem(&v).unwrap_or_default())))? }
        }
        "setSketches" => {
            let what = "a list of one or more sketches with different ids";
            let fail = |more: String| must_be(&at("sketches"), &format!("{what}{more}"));
            let v = arg(0)?;
            let l = list(Some(&v)).filter(|l| !l.is_empty()).ok_or_else(|| fail(String::new()))?;
            let one = |s: &Value| read_sketch(s).ok_or_else(|| fail(format!(", each one whose {}", bare(&sketch_problem(s).unwrap_or_default(), true))));
            let sketches = l.iter().map(one).collect::<Result<Vec<_>, _>>()?;
            if !no_twin(&sketches.iter().map(|s| &s.id).collect::<Vec<_>>()) {
                return Err(fail(String::new()));
            }
            C::SetSketches { sketches }
        }
        "removeSketch" => C::RemoveSketch { id: full(&arg(0)?, &at("id"), "the sketch's id (text that is not empty)")? },
        "setPartName" => {
            let id = plain::id(&arg(0)?, &at("id"))?;
            C::SetPartName { id, name: or_null(&arg(1)?, |v| text(Some(v)).ok_or_else(|| must_be(&at("name"), "a part name (text), or null to take the name away")))? }
        }
        "hideFaces" => {
            let part = plain::id(&arg(0)?, &at("part"))?;
            C::HideFaces { part, faces: hidden_faces::read_hidden(&arg(1)?).ok_or_else(|| must_be(&at("faces"), "a list of faces, each a list of 3 or more corners [x, y, z] in feet"))? }
        }
        "showFaces" => C::ShowFaces { part: plain::id(&arg(0)?, &at("part"))? },
        "makeProp" => {
            let name = text(Some(&arg(0)?)).ok_or_else(|| must_be(&at("name"), PROP_NAME))?;
            C::MakeProp { name, ids: plain::ids(&arg(1)?, &at("ids"))? }
        }
        "updateProp" => {
            let key = full(&arg(0)?, &at("key"), PROP_KEY)?;
            let name = text(Some(&arg(1)?)).ok_or_else(|| must_be(&at("name"), PROP_NAME))?;
            let ids = plain::ids(&arg(2)?, &at("ids"))?;
            C::UpdateProp { key, name, ids, keep: plain::ids(&arg(3)?, &at("keep"))? }
        }
        "dissolveProp" => C::DissolveProp { key: full(&arg(0)?, &at("key"), PROP_KEY)? },
        "makePropLocal" => match arg(0)? {
            Value::List(l) if l.is_empty() => return Err(must_be(&at("target"), "a placed prop or part, or a list of one or more of them")),
            Value::List(l) => C::MakePropLocal { targets: l.iter().enumerate().map(|(i, t)| prop_target(t, &format!("{op}: target[{i}]"))).collect::<Result<_, _>>()? },
            v => C::MakePropLocal { targets: vec![prop_target(&v, &at("target"))?] },
        },
        "relocateLibrary" => {
            let key = full(&arg(0)?, &at("key"), "the library ref's key, like 'lib-1'")?;
            let path = text(Some(&arg(1)?)).ok_or_else(|| must_be(&at("path"), "the library's path from this design's folder, like ../Props.SoH"))?;
            C::RelocateLibrary { key, path, id: full(&arg(2)?, &at("id"), "the id of the library read at that path")? }
        }
        "setQuality" => C::SetQuality { quality: is_int(Some(&arg(0)?), 1.0, 255.0).ok_or_else(|| must_be(&at("quality"), "a whole number from 1 to 255"))? },
        "setGuideStep" => {
            let step = guide::step_id(text(Some(&arg(0)?))).ok_or_else(|| must_be(&at("step"), "a step's id as get_guide has it, like 'hull-form'"))?;
            C::SetGuideStep { step, done: flag(Some(&arg(1)?)).ok_or_else(|| must_be(&at("done"), "true or false"))? }
        }
        "setIgnored" => {
            let marks = list(Some(&arg(0)?)).and_then(|l| l.iter().map(ignored::read_mark).collect::<Option<Vec<_>>>()).filter(|l| !l.is_empty());
            let marks = marks.ok_or_else(|| must_be(&at("marks"), "a list of one or more of the marks problemCauses gives: { check, parts?, count, weight }"))?;
            C::SetIgnored { marks, on: flag(Some(&arg(1)?)).ok_or_else(|| must_be(&at("on"), "true or false"))? }
        }
        "putBackNotes" => C::PutBackNotes { text: full(&arg(0)?, &at("text"), "the companion's text as an earlier save had it")?.to_string() },
        _ => {
            let v = String::from_value(&arg(0)?, "").ok();
            let ty = new_part_type::NEW_PART_TYPES.iter().find(|(n, _)| Some(*n) == v.as_deref()).map(|(_, t)| *t);
            C::SetNewPartType { ty: ty.ok_or_else(|| must_be(&at("type"), "'Hull' or 'Mesh'"))? }
        }
    })
}

// ------------------------------------------------------------------ what each makes

fn refused<T>(why: String) -> Result<T, SohError> {
    Err(SohError::new(why))
}

/// The record with a key set, or taken out for None; None when that is what it has.
fn with_key<T: Clone + PartialEq>(rec: &IdMap<T>, id: PartId, v: Option<T>) -> Option<IdMap<T>> {
    if rec.get(&id) == v.as_ref() {
        return None;
    }
    let mut out = rec.clone();
    match v {
        Some(v) => out.insert(id, v),
        None => out.remove(&id),
    };
    Some(out)
}

/// The override of a station's set: its ids sorted, repeats dropped, its unknown keys kept; one with nothing in it goes.
fn set_station_set(c: &Arc<Companion>, d: &Design, id: PartId, change: Option<&StationSetChange>) -> Result<Arc<Companion>, SohError> {
    let old = c.station_sets.get(&id);
    let mut sets = (*c.station_sets).clone();
    let Some(change) = change else {
        return Ok(if sets.remove(&id).is_none() { c.clone() } else { Arc::new(Companion { station_sets: Arc::new(sets), ..(**c).clone() }) });
    };
    if !d.parts.held(id).is_some_and(|p| matches!(part_family(p.ty), Some(Family::Station | Family::Console))) {
        return refused(format!("there is no station or console {id} to set the station set of"));
    }
    let sorted = |l: &Option<Vec<PartId>>| -> Vec<PartId> { l.iter().flatten().copied().collect::<BTreeSet<_>>().into_iter().collect() };
    let (add, remove) = (sorted(&change.add), sorted(&change.remove));
    if let Some(both) = add.iter().find(|x| remove.contains(x)) {
        return refused(format!("part {both} can't be both added to and taken out of the station set of part {id}"));
    }
    let extra = old.and_then(|o| o.extra.clone());
    let empty = add.is_empty() && remove.is_empty() && extra.is_none();
    if old.map_or(empty, |o| !empty && o.add == add && o.remove == remove) {
        return Ok(c.clone());
    }
    if empty {
        sets.remove(&id);
    } else {
        sets.insert(id, StationSet { add, remove, extra });
    }
    Ok(Arc::new(Companion { station_sets: Arc::new(sets), ..(**c).clone() }))
}

/// The probe in the place of the first of its name (others of that name go), or at the end. It keeps the unknown keys of the one it replaces.
fn save_probe(c: &Arc<Companion>, p: &SavedProbe) -> Arc<Companion> {
    let at = c.probes.iter().position(|x| x.name == p.name);
    let next = SavedProbe { extra: at.and_then(|i| c.probes[i].extra.clone()), ..p.clone() };
    let mut probes: Vec<SavedProbe> = c.probes.iter().enumerate().filter(|(i, x)| x.name != p.name || Some(*i) == at).map(|(_, x)| x.clone()).collect();
    match at {
        Some(i) if probes.len() == c.probes.len() && write_probe(&probes[i]) == write_probe(&next) => return c.clone(),
        Some(i) => probes[i] = next,
        None => probes.push(next),
    }
    Arc::new(Companion { probes: Arc::new(probes), ..(**c).clone() })
}

/// The picture at the end, or in the place of the one with its id, whose unknown keys it keeps. The sketches on one whose size changes go along.
fn set_reference(c: &Arc<Companion>, p: &ReferencePlane) -> Arc<Companion> {
    let mut references = (*c.references).clone();
    let at = references.iter().position(|r| r.id == p.id);
    let next = ReferencePlane { extra: at.and_then(|i| references[i].extra.clone()), ..p.clone() };
    let Some(i) = at else {
        references.push(next);
        return Arc::new(Companion { references: Arc::new(references), ..(**c).clone() });
    };
    if write_plane(&references[i]) == write_plane(&next) {
        return c.clone();
    }
    references[i] = next.clone();
    follow_picture_size(&Arc::new(Companion { references: Arc::new(references), ..(**c).clone() }), &c.references[i], &next)
}

/// Live symmetry on or off, for a Hull or Mesh part or for the walls of a room that has a net, whose record both sides are kept in; on a linked copy, on every member of its group, each with the plane moved to the member's place.
fn set_live_symmetry(c: &Arc<Companion>, d: &Design, part: PartId, sym: Option<&LiveSymmetry>) -> Result<Arc<Companion>, SohError> {
    if sym.is_some() && !d.parts.held(part).is_some_and(|p| matches!(p.ty, HULL | MESH | WINDOW) || crate::interior::body_room::has_net(c, part)) {
        return refused(format!("there is no Hull, Mesh, or Window part {part} to keep symmetric"));
    }
    let sym = sym.map(|s| LiveSymmetry { at: s.at + 0.0, ..*s });
    let next = if group_key_of(&c.links, part).is_some() { group_symmetry(&c.symmetry, &c.links, part, sym.as_ref())?.filter(|g| *g != *c.symmetry) } else { with_key(&c.symmetry, part, sym) };
    Ok(next.map_or_else(|| c.clone(), |s| Arc::new(Companion { symmetry: Arc::new(s), ..(**c).clone() })))
}

/// The companion without the entries in `stale`, and nothing else gone: entries the reader couldn't use and unknown keys stay, and a section with nothing stale stays the same object.
fn drop_stale(c: &Arc<Companion>, d: &Arc<Design>, stale: &[StaleEntry]) -> Result<Arc<Companion>, SohError> {
    use StaleEntryWhere as W;
    let of = |w: W| stale.iter().filter(move |e| e.where_ == w);
    let keys = |w: W| -> JsSet<String> { of(w).map(|e| e.key.to_string()).collect() };
    let missing = |w: W| -> Ids { of(w).flat_map(|e| e.missing.iter().copied()).collect() };
    fn without<T: Clone>(rec: &Arc<IdMap<T>>, keys: Vec<PartId>) -> Arc<IdMap<T>> {
        if keys.iter().any(|k| rec.contains_key(k)) { Arc::new(rec.iter().filter(|(k, _)| !keys.contains(k)).map(|(k, v)| (*k, v.clone())).collect()) } else { rec.clone() }
    }
    let ids = |w: W| -> Vec<PartId> { of(w).filter_map(|e| id_key(&e.key)).collect() };
    let mut next = (*hidden_faces::drop_stale_hidden_faces(c, d, &keys(W::HiddenFaces))?).clone();
    next.station_sets = without(&c.station_sets, ids(W::StationSets));
    next.symmetry = without(&c.symmetry, ids(W::Symmetry));
    next.names = without(&c.names, ids(W::Names));
    next.doors = without(&c.doors, ids(W::Doors));
    // By its own ends, so a probe sharing a stale probe's name stays.
    let held = |e: &ProbeEnd| !matches!(e, ProbeEnd::Part(id) if d.parts.held(*id).is_none());
    if of(W::Probes).next().is_some() {
        next.probes = Arc::new(c.probes.iter().filter(|p| held(&p.from) && held(&p.to)).cloned().collect());
    }
    let sketches = keys(W::Sketches);
    if !sketches.is_empty() {
        next.sketches = Arc::new(c.sketches.iter().filter(|s| !sketches.has(&s.id.to_string())).cloned().collect());
    }
    next.library = c.library.as_ref().map(|l| drop_prop_parts(l, &missing(W::Library)));
    next.links = unlink_parts(&c.links, &missing(W::Links));
    // A placed prop loses the parts the design lacks as a deletion here, and so do the rooms and links.
    let next = drop_placed_parts(&Arc::new(next), &missing(W::Props), &Ids::new())?;
    let next = drop_stale_surface_uv(&next, d, &keys(W::Surface))?;
    let next = drop_room_parts(&next, &missing(W::Rooms), &Ids::new());
    let next = super::groups::drop_group_parts(&next, &missing(W::Groups));
    let next = super::folding::drop_folding(&next, &missing(W::Folding));
    let next = super::drawings::drop_drawings(&next, &missing(W::Drawings));
    Ok(if changed_keys(c, &next).is_empty() { c.clone() } else { next })
}

/// The companion after an edit, and what the user is told with it.
pub(super) fn apply(c: &Arc<Companion>, d: &Arc<Design>, edit: &CompanionEdit) -> Result<(Arc<Companion>, Vec<String>), SohError> {
    use CompanionEdit as C;
    let mut parts = |d: &Arc<Design>, c: &Arc<Companion>, ids: &[PartId], known: Option<&[PartId]>| Ok(prop_parts(d, c, ids, known));
    let told = |e: PropEdit| Ok((e.companion, e.notes));
    let after = match edit {
        C::MakeProp { name, ids } => return told(make_prop(c, d, name, ids, &mut parts)?),
        C::UpdateProp { key, name, ids, keep } => return told(update_prop(c, d, key, name, ids, keep, &mut parts)?),
        C::MakePropLocal { targets } => {
            let r = make_prop_local(c, &MakePropLocalTargets::MakeLocalTargets(targets.clone()))?;
            return Ok((r.companion, r.notes));
        }
        C::DissolveProp { key } => dissolve_prop(c, key)?,
        C::RelocateLibrary { key, path, id } => relocate_library(c, key, path, id)?,
        C::SetStationSet { station_id, change } => set_station_set(c, d, *station_id, change.as_ref())?,
        C::SaveProbe { probe } => save_probe(c, probe),
        C::DeleteProbe { name } => {
            let probes: Vec<SavedProbe> = c.probes.iter().filter(|p| p.name != *name).cloned().collect();
            if probes.len() == c.probes.len() {
                return refused(format!("there is no saved probe named {}", quoted_key(name)));
            }
            Arc::new(Companion { probes: Arc::new(probes), ..(**c).clone() })
        }
        C::DropStaleEntries => drop_stale(c, d, &companion_stale_entries(d, c)?)?,
        C::SetReference { plane } => set_reference(c, plane),
        C::SetReferences { planes } => planes.iter().fold(c.clone(), |c, p| set_reference(&c, p)),
        C::RemoveReference { id } => {
            let references: Vec<ReferencePlane> = c.references.iter().filter(|r| r.id != *id).cloned().collect();
            if references.len() == c.references.len() {
                return refused(format!("there is no reference picture with the id {}", quoted_key(id)));
            }
            Arc::new(Companion { references: Arc::new(references), ..(**c).clone() })
        }
        C::SetLiveSymmetry { part, sym } => set_live_symmetry(c, d, *part, sym.as_ref())?,
        C::UnlinkPart { ids } => {
            let links = unlink_parts(&c.links, &ids.iter().copied().collect());
            if Arc::ptr_eq(&links, &c.links) {
                let all = ids.iter().map(PartId::to_string).collect::<Vec<_>>().join(", ");
                return refused(if ids.len() == 1 { format!("part {all} isn't a linked copy") } else { format!("none of parts {all} is a linked copy") });
            }
            Arc::new(Companion { links, ..(**c).clone() })
        }
        C::SetSketch { sketch } => set_sketch(c, sketch)?,
        C::SetSketches { sketches } => sketches.iter().try_fold(c.clone(), |c, s| set_sketch(&c, s))?,
        C::RemoveSketch { id } => remove_sketch(c, id)?,
        C::SetPartName { id, name } => part_names::set_part_name(c, d, *id, name.as_ref())?,
        C::HideFaces { part, faces } => hidden_faces::hide_faces(c, d, *part, faces)?,
        C::ShowFaces { part } => hidden_faces::show_faces(c, *part),
        C::SetQuality { quality } => systems::apply_set_quality(c, *quality)?,
        C::SetNewPartType { ty } => new_part_type::apply_set_new_part_type(c, ty)?,
        C::SetGuideStep { step, done } => guide::apply_set_guide_step(c, step, *done)?,
        C::SetIgnored { marks, on } => ignored::apply_set_ignored(c, marks, *on)?,
        C::PutBackNotes { text } => {
            let back = super::inside::put_back(d, text)?;
            return Ok((back.companion, back.notes));
        }
    };
    Ok((after, vec![]))
}

/// The undo step's name; with the companion the edit goes onto, a sketch's says what happened.
pub(super) fn label(edit: &CompanionEdit, before: Option<&Arc<Companion>>) -> String {
    use CompanionEdit as C;
    let sketch = |s: &Sketch| before.map_or_else(|| "Change sketch".to_owned(), |c| sketch_edit_label(c.sketches.iter().find(|k| k.id == s.id), s));
    match edit {
        C::SetStationSet { station_id, change } => format!("{} the station set of part {station_id}", if change.is_none() { "Reset" } else { "Change" }),
        C::SaveProbe { probe } => format!("Save route {}", probe.name),
        C::DeleteProbe { name } => format!("Delete route {name}"),
        C::DropStaleEntries => "Drop stale companion entries".to_owned(),
        C::SetReference { .. } => "Change reference".to_owned(),
        C::SetReferences { .. } => "Add references".to_owned(),
        C::RemoveReference { .. } => "Remove reference".to_owned(),
        C::SetLiveSymmetry { sym, .. } => if sym.is_none() { "Symmetry off" } else { "Symmetry on" }.to_owned(),
        C::UnlinkPart { .. } => "Unlink".to_owned(),
        C::SetSketch { sketch: s } => sketch(s),
        C::SetSketches { sketches } => if let [s] = &sketches[..] { sketch(s) } else { "Change sketches".to_owned() },
        C::RemoveSketch { .. } => "Remove sketch".to_owned(),
        C::SetPartName { name, .. } => part_names::part_name_label(&name.as_ref().map_or(Value::Null, text_value)),
        C::HideFaces { .. } => "Hide".to_owned(),
        C::ShowFaces { .. } => "Show".to_owned(),
        C::MakeProp { .. } => "Make Prop".to_owned(),
        C::UpdateProp { .. } => "Update Prop".to_owned(),
        C::DissolveProp { .. } => "Dissolve Prop".to_owned(),
        C::MakePropLocal { .. } => "Make Local".to_owned(),
        C::RelocateLibrary { .. } => "Relocate Library".to_owned(),
        C::SetQuality { quality } => format!("Set quality {}", to_js_string(*quality)),
        // Draft for the owner's text pass.
        C::PutBackNotes { .. } => "Put notes back".to_owned(),
        // Drafts for the owner's text pass.
        C::SetGuideStep { done: true, .. } => "Tick Guide Step".to_owned(),
        C::SetGuideStep { .. } => "Untick Guide Step".to_owned(),
        C::SetIgnored { on: true, .. } => "Ignore Problem".to_owned(),
        C::SetIgnored { .. } => "Stop Ignoring Problem".to_owned(),
        C::SetNewPartType { ty } => format!("Add shapes as {}", new_part_type::NEW_PART_TYPES.iter().find(|(_, t)| t == ty).map_or("", |(n, _)| n)),
    }
}

// ------------------------------------------------------------------ stale entries

pub(super) fn stale(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<StaleEntry>, SohError> {
    use StaleEntryWhere as W;
    let missing_of = |ids: &mut dyn Iterator<Item = PartId>| -> Vec<PartId> { ids.filter(|id| d.parts.held(*id).is_none()).collect::<BTreeSet<_>>().into_iter().collect() };
    let gone = |l: &[PartId]| if l.len() == 1 { format!("part {} isn't", l[0]) } else { format!("parts {} aren't", list_ids(l)) };
    let which = |l: &[PartId]| if l.len() == 1 { format!("part {}, which isn't", l[0]) } else { format!("parts {}, which aren't", list_ids(l)) };
    let mut out: Vec<StaleEntry> = vec![];
    let mut add = |where_: W, key: Text, ids: &mut dyn Iterator<Item = PartId>, what: &dyn Fn(&[PartId]) -> String| {
        let missing = missing_of(ids);
        if !missing.is_empty() {
            let text = what(&missing);
            out.push(StaleEntry { where_, key, missing, text });
        }
    };
    let key = |id: &PartId| Text::from(id.to_string());
    let one = |id: &PartId| std::iter::once(*id);
    for (k, s) in c.station_sets.iter() {
        add(W::StationSets, key(k), &mut one(k).chain(s.add.iter().copied()).chain(s.remove.iter().copied()), &|g| format!("The station set override for part {k} names parts the design has lost: {} in the design any more.", gone(g)));
    }
    for p in c.probes.iter() {
        let ends = [&p.from, &p.to].into_iter().filter_map(|e| if let ProbeEnd::Part(id) = e { Some(*id) } else { None });
        add(W::Probes, p.name.clone(), &mut ends.into_iter(), &|g| format!("The saved probe \"{}\" starts or ends at a part the design has lost: {} in the design any more.", p.name, gone(g)));
    }
    for k in c.symmetry.keys() {
        add(W::Symmetry, key(k), &mut one(k), &|_| format!("Live symmetry is on for part {k}, which isn't in the design any more."));
    }
    let mut links: Vec<_> = c.links.iter().collect();
    links.sort_by(|a, b| cmp_utf16_units(&a.0.to_units(), &b.0.to_units()));
    for (k, g) in links {
        add(W::Links, k.clone(), &mut g.parts.iter().map(|p| p.id), &|g| format!("The linked copies \"{k}\" name parts the design has lost: {} in the design any more.", gone(g)));
    }
    let lost: Vec<StaleEntry> = c.sketches.iter().filter_map(|s| {
        let on = s.on.as_ref().filter(|on| !c.references.iter().any(|r| r.id == **on))?;
        Some(StaleEntry { where_: W::Sketches, key: s.id.clone(), missing: vec![], text: format!("The sketch {} is drawn on reference picture {on}, which isn't in the companion any more.", s.id) })
    }).collect();
    out.extend(lost);
    let mut add = |where_: W, key: Text, missing: Vec<PartId>, text: String| out.push(StaleEntry { where_, key, missing, text });
    let absent = |k: &&PartId| d.parts.held(**k).is_none();
    for k in c.names.keys().filter(absent) {
        add(W::Names, key(k), vec![*k], format!("The name \"{}\" is for part {k}, which isn't in the design any more.", c.names[k]));
    }
    for k in c.doors.keys().filter(absent) {
        add(W::Doors, key(k), vec![*k], format!("The door record for part {k} is for a door that isn't in the design any more."));
    }
    for h in hidden_faces::stale_hidden_faces(d, c)? {
        let one = h.unmatched == 1.0;
        let faces = if one { "A hidden face".to_owned() } else { format!("{} hidden faces", h.unmatched) };
        let text = if h.gone {
            format!("{faces} of part {} {} for a part that isn't in the design anymore.", h.part, if one { "is" } else { "are" })
        } else {
            format!("{faces} of part {} {} none of its faces anymore, so {} again.", h.part, if one { "matches" } else { "match" }, if one { "it shows" } else { "they show" })
        };
        add(W::HiddenFaces, key(&h.part), if h.gone { vec![h.part] } else { vec![] }, text);
    }
    fn by_number<T>(r: &Rec<T>) -> Vec<(&Text, &T)> {
        let mut all: Vec<_> = r.iter().collect();
        all.sort_by(|a, b| rooms::by_key_number(a.0, b.0));
        all
    }
    for (k, p) in c.library.iter().flat_map(|l| by_number(&l.props)) {
        let missing = missing_of(&mut p.members.values().copied());
        if !missing.is_empty() {
            add(W::Library, k.clone(), missing.clone(), format!("The prop \"{}\" names {} in the design anymore.", p.name, which(&missing)));
        }
    }
    for (all, (k, p)) in c.props.iter().flat_map(|all| by_number(&all.placed).into_iter().map(move |x| (all, x))) {
        let missing = missing_of(&mut p.parts.iter().map(|x| x.id));
        if !missing.is_empty() {
            let name = all.libraries.get(&p.library).and_then(|l| l.cache.get(&p.prop)).map_or(&p.prop, |c| &c.name);
            add(W::Props, k.clone(), missing.clone(), format!("The placed prop \"{name}\" ({k}) names {} in the design anymore.", which(&missing)));
        }
    }
    let marked = stale_surface_uv_parts(d, c)?;
    if let Some(s) = &c.surface {
        fn mine<T: Clone>(l: &Option<Arc<Vec<T>>>, part: impl Fn(&T) -> bool) -> Option<Arc<Vec<T>>> {
            l.as_ref().map(|l| Arc::new(l.iter().filter(|x| part(x)).cloned().collect()))
        }
        for part in &marked {
            let on = |w: &MeshRef| w.part == *part;
            let own = SurfaceEntry { seams: mine(&s.seams, |x| on(&x.on_mesh)), uv_pins: mine(&s.uv_pins, |x| on(&x.on_mesh)), detail: mine(&s.detail, |x| on(&x.face.on_mesh)), own_texels: mine(&s.own_texels, |x| on(&x.on_mesh)), ..SurfaceEntry::default() };
            let n = stale_surface_uv(d, &Arc::new(Companion { surface: Some(Arc::new(own)), ..Companion::default() }))?;
            let said = |n: f64, one: &str, many: &str| (n > 0.0).then(|| if n == 1.0 { one.to_owned() } else { format!("{n} {many}") });
            let what = [said(n.seams, "a marked seam", "marked seams"), said(n.pins, "a UV pin", "UV pins"), said(n.marks, "a face mark (detail or own texels)", "face marks (detail or own texels)")];
            let what = what.into_iter().flatten().collect::<Vec<_>>().join(" and ");
            let what = format!("{}{}", what[..1].to_ascii_uppercase(), &what[1..]);
            let text = format!("{what} of part {part} {} nothing in the design anymore.", if n.seams + n.pins + n.marks == 1.0 { "matches" } else { "match" });
            add(W::Surface, key(part), if absent(&part) { vec![*part] } else { vec![] }, text);
        }
    }
    // A mark or panel lines on a part that is gone: said once for the part, before its overlay mark, which they always have.
    let sheets = stale_sheet_parts(d, c);
    for part in sheets.iter().filter(|p| !marked.contains(p)) {
        add(W::Surface, key(part), vec![*part], format!("The mark or panel lines of part {part} are for a part that isn't in the design anymore."));
    }
    for part in stale_overlay_parts(d, c).iter().filter(|p| !marked.contains(p) && !sheets.contains(p)) {
        add(W::Surface, key(part), vec![*part], format!("The overlay mark is for part {part}, which isn't in the design anymore."));
    }
    for (k, g) in c.groups.iter().flat_map(|g| by_number(g)) {
        let missing = missing_of(&mut g.parts.iter().copied());
        if !missing.is_empty() {
            add(W::Groups, k.clone(), missing.clone(), format!("The group \"{}\" names {} in the design anymore.", g.name, which(&missing)));
        }
    }
    for (k, f) in c.folding.iter().flat_map(|all| all.iter()) {
        let missing = missing_of(&mut std::iter::once(*k).chain(f.out.iter().map(|o| o.part)).chain(f.twin.map(|t| t.part)));
        if missing.contains(k) {
            add(W::Folding, key(k), missing, format!("The folding of part {k} is for landing gear that isn't in the design anymore."));
        } else if !missing.is_empty() {
            add(W::Folding, key(k), missing.clone(), format!("The folding of landing gear {k} names {} in the design anymore.", which(&missing)));
        }
    }
    for (k, on) in c.drawings.iter().flat_map(|x| x.parts.keys().map(|k| (k, "The drawing")).chain(x.stands_on.keys().map(|k| (k, "What was set under Attached to")))) {
        let missing = missing_of(&mut std::iter::once(*k));
        if !missing.is_empty() {
            add(W::Drawings, key(k), missing, format!("{on} of part {k} is for a part that isn't in the design anymore."));
        }
    }
    if let Some(e) = &c.rooms {
        for (k, r) in by_number(&e.rooms) {
            let missing = missing_of(&mut room_part_ids(r));
            if !missing.is_empty() {
                add(W::Rooms, k.clone(), missing.clone(), format!("The room \"{}\" names parts the design has lost: {} in the design anymore.", r.name, gone(&missing)));
            }
        }
        for (k, l) in by_number(&e.links) {
            let missing = missing_of(&mut link_part_ids(l));
            if !missing.is_empty() {
                let kind = rooms::LINK_KINDS.iter().find(|(_, x)| *x == l.kind).map_or("", |(n, _)| n);
                add(W::Rooms, k.clone(), missing.clone(), format!("The {kind} {k} names parts the design has lost: {} in the design anymore.", gone(&missing)));
            }
        }
    }
    Ok(out)
}
