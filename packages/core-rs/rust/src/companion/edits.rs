// SPDX-License-Identifier: MIT
//! The edits of the companion alone, and its stale entries (the second half of companion/index.ts): an edit's arguments read
//! in the api's words, what it makes of the companion, and what the undo step is called. index.rs has their signatures.

use super::given::{flag, has_other_keys, id_key, list, nums, obj, text, text_value};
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
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::build::prop_part_types::prop_parts;
use crate::build::rooms::group_text;
use crate::companion::drop::{drop_placed_parts, drop_prop_parts, drop_room_parts, link_part_ids, room_part_ids, unlink_parts, Ids};
use crate::companion::*;
use crate::format::build::box_faces;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, MESH, TURRET, WINDOW};
use crate::format::parts::{part_family, Family, Part, PartBody, PartHeader, PartId, PartKind, BIT_HIDE};
use crate::given::TypeOrName;
use crate::interior::display_tags::{system_marker_key_of_group, CANONICAL_SYSTEM_MARKERS, SYSTEM_MARKER_TAG_PREFIX};
use crate::js::jsnum::to_js_string;
use crate::js::jsstr::cmp_utf16_units;
use crate::vec3::Vec3;
use crate::js::map::JsSet;
use crate::model::args::{is_int, Args, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::commands::{add_part, delete_part, replace_parts};
use crate::model::edit::{Made, State};
use crate::model::symmetry_follow::group_symmetry;
use crate::wire::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};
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

/// Matches `ID_RE = /^[a-z][a-z0-9-]{1,39}$/` from `packages/app/src/main/mods.ts`.
fn is_valid_mod_pack_id(s: &str) -> bool {
    let b = s.as_bytes();
    (2..=40).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b[1..].iter().all(|&c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// Matches `VERSION_RE = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/` from `packages/app/src/main/mods.ts`.
fn is_valid_semver(s: &str) -> bool {
    let mut parts = s.split('.');
    let (Some(maj), Some(min), Some(pat), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    [maj, min, pat].iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) && (p.len() == 1 || !p.starts_with('0')))
}

/// Matches `SHA256_RE = /^[0-9a-f]{64}$/` and `companion/text.rs`.
fn is_valid_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Allows `https://...`, relative paths (no scheme/colon, no protocol-relative `//`), or empty string.
fn is_valid_mod_pack_url(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    if s.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return false;
    }
    if let Some(rest) = s.strip_prefix("https://") {
        return !rest.is_empty();
    }
    !s.starts_with("//") && !s.starts_with('\\') && !s.contains(':')
}

fn read_mod_pack_ref_arg(v: &Value, place: &str) -> Result<ModPackRef, SohError> {
    const ALLOWED: [&str; 4] = ["id", "version", "sha256", "url"];
    let m = obj(v).ok_or_else(|| must_be(place, "a mod pack ref object: { id, version, sha256, url? }"))?;
    if has_other_keys(m, &ALLOWED) {
        return Err(must_be(place, "only id, version, sha256, and url are allowed in companion modPacks"));
    }
    let id = text(m.get("id"))
        .filter(|t| t.as_str().is_some_and(is_valid_mod_pack_id))
        .ok_or_else(|| must_be(&format!("{place}.id"), "a mod pack id matching /^[a-z][a-z0-9-]{1,39}$/"))?;
    let version = text(m.get("version"))
        .filter(|t| t.as_str().is_some_and(is_valid_semver))
        .ok_or_else(|| must_be(&format!("{place}.version"), "a semver string (e.g. '1.0.0')"))?;
    let sha256 = text(m.get("sha256"))
        .filter(|t| t.as_str().is_some_and(is_valid_sha256))
        .ok_or_else(|| must_be(&format!("{place}.sha256"), "64 lowercase hex digits"))?;
    let url = match m.get("url") {
        None | Some(Value::Null) | Some(Value::Undef) => None,
        Some(v) => {
            let t = text(Some(v))
                .filter(|t| t.as_str().is_some_and(is_valid_mod_pack_url))
                .ok_or_else(|| must_be(&format!("{place}.url"), "an https:// URL, a relative path, empty string, or null"))?;
            if t == "" { None } else { Some(t) }
        }
    };
    Ok(ModPackRef { id, version, sha256, url })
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
        "setSystemMarkers" => {
            let markers = or_null(&arg(0)?, |v| {
                let m = obj(v).ok_or_else(|| must_be(&at("markers"), "an object mapping system keys to [x, y, z] coordinates in feet, or null to clear"))?;
                let mut out = Rec::new();
                for (k, val) in m.iter() {
                    let key = k.as_str().filter(|s| !s.is_empty()).ok_or_else(|| must_be(&at("markers"), "non-empty system marker keys"))?;
                    let pt = nums::<3>(Some(val)).ok_or_else(|| must_be(&format!("setSystemMarkers: markers.{key}"), "three finite numbers [x, y, z] in feet"))?;
                    out.insert(Text::from(key), pt);
                }
                Ok(out)
            })?
            .filter(|m| !m.is_empty());
            C::SetSystemMarkers { markers }
        }
        "setModPacks" => {
            let packs = or_null(&arg(0)?, |v| {
                let l = list(Some(v)).ok_or_else(|| must_be(&at("packs"), "a list of mod pack refs { id, version, sha256, url? }, or null to clear"))?;
                l.iter().enumerate().map(|(i, item)| read_mod_pack_ref_arg(item, &format!("setModPacks: packs[{i}]"))).collect::<Result<Vec<_>, _>>()
            })?
            .filter(|l| !l.is_empty());
            C::SetModPacks { packs }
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
    if !d.parts.held(id).is_some_and(|p| matches!(part_family(p.ty), Some(Family::Station | Family::Console)) || (p.ty == TURRET && p.kind() == PartKind::State)) {
        return refused(format!("there is no station, console or turret {id} to set the station set of"));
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

const SYSTEM_MARKER_HALF_FT: f64 = 0.125;

fn mesh_matches_box(p: &Part, min: &Vec3, max: &Vec3) -> bool {
    let corners: Vec<Vec3> = p.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect();
    let Some(b) = crate::vec3::box_of(&corners) else { return false };
    (0..3).all(|k| (b.min[k] - min[k]).abs() < 1e-9 && (b.max[k] - max[k]).abs() < 1e-9)
}

/// Executes `SetSystemMarkers` across both `design` (tiny 0.25 ft `BIT_HIDE` `Mesh` parts tagged
/// `#osm1-x-sys-<key>`) and `companion.system_markers` as a single undo step.
pub(super) fn run_set_system_markers<'a>(before: &'a State, markers: &Option<Rec<Vec3>>) -> Result<Made<'a>, SohError> {
    let c = before.companion();
    let next_companion = if c.system_markers.as_deref() == markers.as_ref() {
        c.clone()
    } else {
        Arc::new(Companion { system_markers: markers.clone().map(Arc::new), ..(**c).clone() })
    };

    let mut existing: BTreeMap<&'static str, Vec<PartId>> = BTreeMap::new();
    for p in before.design().parts.iter() {
        if p.ty == MESH && (p.header.bits & BIT_HIDE) != 0 {
            let g = group_text(p);
            if let Some(key) = system_marker_key_of_group(&g) {
                existing.entry(key).or_default().push(p.id);
            }
        }
    }

    let mut next_design = before.design().clone();
    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut changed = Vec::new();
    let want = markers.as_ref();

    for (key, _) in CANONICAL_SYSTEM_MARKERS {
        let want_pt = want.and_then(|m| m.get(&Text::from(key)).copied());
        let found = existing.remove(key).unwrap_or_default();
        match want_pt {
            Some(pt) => {
                let min = [pt[0] - SYSTEM_MARKER_HALF_FT, pt[1] - SYSTEM_MARKER_HALF_FT, pt[2] - SYSTEM_MARKER_HALF_FT];
                let max = [pt[0] + SYSTEM_MARKER_HALF_FT, pt[1] + SYSTEM_MARKER_HALF_FT, pt[2] + SYSTEM_MARKER_HALF_FT];
                if let Some(&keep_id) = found.first() {
                    if let Some(orig) = next_design.parts.held(keep_id).cloned() {
                        if !mesh_matches_box(&orig, &min, &max) {
                            let suffix = match &orig.body {
                                PartBody::List { suffix, .. } => suffix.clone(),
                                _ => [].into(),
                            };
                            let updated = Arc::new(orig.with_body(PartBody::List { mesh: box_faces(&min, &max), suffix }));
                            next_design = replace_parts(&next_design, &[updated]);
                            changed.push(keep_id);
                        }
                    }
                    for &dup_id in &found[1..] {
                        next_design = delete_part(&next_design, dup_id)?.0;
                        removed.push(dup_id);
                    }
                } else {
                    let group = format!("{SYSTEM_MARKER_TAG_PREFIX}{key}");
                    let opts = NewPartOptions { group: Some(group), ..NewPartOptions::default() };
                    let raw = new_part(
                        &next_design,
                        &TypeOrName::Name("Mesh".into()),
                        &PartGeometry::Faces { faces: box_faces(&min, &max) },
                        None,
                        &opts,
                    )?;
                    let id = raw.id;
                    let part = Arc::new(raw.with_header(PartHeader { bits: raw.header.bits | BIT_HIDE, ..raw.header.clone() }));
                    next_design = add_part(&next_design, &part)?.0;
                    added.push(id);
                }
            }
            None => {
                for id in found {
                    next_design = delete_part(&next_design, id)?.0;
                    removed.push(id);
                }
            }
        }
    }

    let told = if added.is_empty() && removed.is_empty() && changed.is_empty() {
        ChangeEvent::companion(vec![])
    } else {
        ChangeEvent::parts(added, removed, changed)
    };
    let op_label = label(&CompanionEdit::SetSystemMarkers { markers: markers.clone() }, Some(c));
    Ok(Made::new(next_design, told).recording(move |_, _| Ok(next_companion)).named(op_label))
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
        C::SetSystemMarkers { markers } => {
            if c.system_markers.as_deref() == markers.as_ref() {
                c.clone()
            } else {
                Arc::new(Companion { system_markers: markers.clone().map(Arc::new), ..(**c).clone() })
            }
        }
        C::SetModPacks { packs } => {
            if c.mod_packs.as_deref() == packs.as_ref() {
                c.clone()
            } else {
                Arc::new(Companion { mod_packs: packs.clone().map(Arc::new), ..(**c).clone() })
            }
        }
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
        C::SetSystemMarkers { markers: None } => "Clear System Markers".to_owned(),
        C::SetSystemMarkers { .. } => "Set System Markers".to_owned(),
        C::SetModPacks { packs: None } => "Clear Mod Packs".to_owned(),
        C::SetModPacks { .. } => "Set Mod Packs".to_owned(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::design::DesignType;
    use crate::format::new_design::new_design;
    use crate::model::edit::{Command, Cx, Edit};

    fn marker_parts(d: &Design, key: &str) -> Vec<Arc<Part>> {
        let tag = format!("{SYSTEM_MARKER_TAG_PREFIX}{key}");
        d.parts
            .iter()
            .filter(|p| p.ty == MESH && (p.header.bits & BIT_HIDE) != 0 && group_text(p) == tag)
            .cloned()
            .collect()
    }

    #[test]
    fn set_system_markers_creates_moves_and_clears_hidden_parts() {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let st = State::new(d, Arc::new(Companion::default()));
        let mut cx = Cx::default();

        // Create (single undo step)
        let mut m1 = Rec::new();
        m1.insert(Text::from("power"), [10.0, 20.0, 30.0]);
        let st1 = Command::one(Edit::internal(Arc::new(CompanionEdit::SetSystemMarkers { markers: Some(m1.clone()) })))
            .run(&st, &mut cx)
            .unwrap()
            .state;
        let parts1 = marker_parts(st1.design(), "power");
        assert_eq!(parts1.len(), 1);
        assert!(mesh_matches_box(&parts1[0], &[9.875, 19.875, 29.875], &[10.125, 20.125, 30.125]));
        assert_eq!(st1.companion().system_markers.as_deref(), Some(&m1));

        // Move (reuses same part id)
        let mut m2 = Rec::new();
        m2.insert(Text::from("power"), [-4.0, 5.0, 6.0]);
        let st2 = Command::one(Edit::internal(Arc::new(CompanionEdit::SetSystemMarkers { markers: Some(m2.clone()) })))
            .run(&st1, &mut cx)
            .unwrap()
            .state;
        let parts2 = marker_parts(st2.design(), "power");
        assert_eq!(parts2.len(), 1);
        assert_eq!(parts2[0].id, parts1[0].id);
        assert!(mesh_matches_box(&parts2[0], &[-4.125, 4.875, 5.875], &[-3.875, 5.125, 6.125]));
        assert_eq!(st2.companion().system_markers.as_deref(), Some(&m2));

        // Clear
        let st3 = Command::one(Edit::internal(Arc::new(CompanionEdit::SetSystemMarkers { markers: None })))
            .run(&st2, &mut cx)
            .unwrap()
            .state;
        assert!(marker_parts(st3.design(), "power").is_empty());
        assert_eq!(st3.companion().system_markers, None);
    }

    #[test]
    fn set_mod_packs_creates_updates_clears_and_rejects_raw_bytes() {
        use crate::companion::index::{read_companion, write_companion, ReadCompanionO};
        use crate::model::edit::Budget;
        use crate::model::op_table;

        let parse = |arg: Value| -> Result<CompanionEdit, SohError> {
            let row = op_table::find("setModPacks").expect("setModPacks in op_table");
            let mut budget = Budget::default();
            let mut args = Args::read(row, Value::List(vec![arg]), &mut budget)?;
            CompanionEdit::read("setModPacks", &mut args)
        };

        let make_pack = |id: &str, version: &str, sha: &str, url: Option<&str>, extra: Option<(&str, Value)>| -> Value {
            let mut m = crate::js::json::Map::new();
            m.insert("id".to_owned(), Value::Str(id.to_owned()));
            m.insert("version".to_owned(), Value::Str(version.to_owned()));
            m.insert("sha256".to_owned(), Value::Str(sha.to_owned()));
            if let Some(u) = url {
                m.insert("url".to_owned(), Value::Str(u.to_owned()));
            }
            if let Some((k, v)) = extra {
                m.insert(k.to_owned(), v);
            }
            Value::Obj(m)
        };

        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let part_count = d.parts.len();
        let st = State::new(d, Arc::new(Companion::default()));
        let mut cx = Cx::default();
        let sha1 = "a".repeat(64);
        let sha2 = "0123456789abcdef".repeat(4);

        // Create (single undo step, no design part side effects)
        let e1 = parse(Value::List(vec![make_pack("announcer", "1.0.0", &sha1, Some("https://example.org/announcer.zip"), None)])).unwrap();
        assert_eq!(e1.op(), "setModPacks");
        let made1 = Command::one(Edit::internal(Arc::new(e1))).run(&st, &mut cx).unwrap();
        let st1 = made1.state;
        assert_eq!(st1.design().parts.len(), part_count);
        assert!(Arc::ptr_eq(st1.design(), st.design()));
        assert_eq!(st1.companion().mod_packs.as_deref().unwrap().len(), 1);
        assert_eq!(
            st1.companion().mod_packs.as_deref().unwrap()[0],
            ModPackRef {
                id: Text::from("announcer"),
                version: Text::from("1.0.0"),
                sha256: Text::from(sha1.clone()),
                url: Some(Text::from("https://example.org/announcer.zip")),
            }
        );

        // Companion JSON round-trip
        let written = write_companion(st1.companion(), None);
        let parsed = read_companion(&written, &ReadCompanionO::default());
        assert!(parsed.readable && parsed.warnings.is_empty(), "{:?}", parsed.warnings);
        assert_eq!(parsed.companion.mod_packs, st1.companion().mod_packs);

        // Update with empty url (normalized to None) and relative url
        let e2 = parse(Value::List(vec![
            make_pack("announcer", "1.2.0", &sha2, Some(""), None),
            make_pack("hull-pack", "0.3.1", &sha1, Some("packs/hull-pack.zip"), None),
        ]))
        .unwrap();
        let st2 = Command::one(Edit::internal(Arc::new(e2))).run(&st1, &mut cx).unwrap().state;
        assert!(Arc::ptr_eq(st2.design(), st.design()));
        assert_eq!(
            st2.companion().mod_packs.as_deref().unwrap(),
            &[
                ModPackRef { id: Text::from("announcer"), version: Text::from("1.2.0"), sha256: Text::from(sha2), url: None },
                ModPackRef { id: Text::from("hull-pack"), version: Text::from("0.3.1"), sha256: Text::from(sha1.clone()), url: Some(Text::from("packs/hull-pack.zip")) },
            ]
        );
        let written2 = write_companion(st2.companion(), None);
        let parsed2 = read_companion(&written2, &ReadCompanionO::default());
        assert!(parsed2.readable && parsed2.warnings.is_empty(), "{:?}", parsed2.warnings);
        assert_eq!(parsed2.companion.mod_packs, st2.companion().mod_packs);

        // Clear with empty list []
        let e_empty = parse(Value::List(vec![])).unwrap();
        let st3 = Command::one(Edit::internal(Arc::new(e_empty))).run(&st2, &mut cx).unwrap().state;
        assert_eq!(st3.companion().mod_packs, None);

        // Clear with null
        let e_null = parse(Value::Null).unwrap();
        let st4 = Command::one(Edit::internal(Arc::new(e_null))).run(&st2, &mut cx).unwrap().state;
        assert_eq!(st4.companion().mod_packs, None);

        // Reject raw bytes / unexpected keys
        let err = parse(Value::List(vec![make_pack("announcer", "1.0.0", &sha1, None, Some(("bytes", Value::Str("AAAA".to_owned()))))]));
        assert!(err.is_err(), "must reject unexpected key 'bytes'");

        // Reject invalid id, version, sha256, and url
        assert!(parse(Value::List(vec![make_pack("Bad_ID", "1.0.0", &sha1, None, None)])).is_err());
        assert!(parse(Value::List(vec![make_pack("a", "1.0.0", &sha1, None, None)])).is_err());
        assert!(parse(Value::List(vec![make_pack("announcer", "1.0", &sha1, None, None)])).is_err());
        assert!(parse(Value::List(vec![make_pack("announcer", "01.0.0", &sha1, None, None)])).is_err());
        assert!(parse(Value::List(vec![make_pack("announcer", "v1.0.0", &sha1, None, None)])).is_err());
        assert!(parse(Value::List(vec![make_pack("announcer", "1.0.0", &"A".repeat(64), None, None)])).is_err());
        assert!(parse(Value::List(vec![make_pack("announcer", "1.0.0", "deadbeef", None, None)])).is_err());
        assert!(parse(Value::List(vec![make_pack("announcer", "1.0.0", &sha1, Some("http://example.org/p.zip"), None)])).is_err());
        assert!(parse(Value::List(vec![make_pack("announcer", "1.0.0", &sha1, Some("javascript:alert(1)"), None)])).is_err());
        assert!(parse(Value::List(vec![make_pack("announcer", "1.0.0", &sha1, Some("//evil.example/p.zip"), None)])).is_err());
        assert!(parse(Value::List(vec![make_pack("announcer", "1.0.0", &sha1, Some("https://"), None)])).is_err());
    }
}
