// SPDX-License-Identifier: MIT
//! What the api puts together from several calls of the core, or reads its own way (core/src/api/index.ts): the functions the
//! table in ops/call.rs goes through. All take a call's arguments as a caller gave them, a design by its handle or whole.

use super::ask::{given, problem, whole, Ask::*};
use super::bind::common::state_of;
use super::bind::core;
use super::bind::u4c6::finalized;
use super::edits_in::read_edit;
use super::hand_edits::{edits_arg, hand_edits};
use super::paint::any_uncommitted;
use super::plain::{self, must_be, NO_BUILDINGS};
use super::plain_companion::{companion, Js};
use super::plain_in::{at, design_of, field, int, list, map, opt, part, raw, word, wrong, Res};
use super::plain_out::{design_value, event, Plain};
use super::plain_patch::{patch, patched};
use crate::build::finalize::{finalize_pass, FinalizeOptions};
use crate::checks::blueprint_v2;
use crate::checks::calc::calculate;
use crate::checks::data::MAX_MEMORY_BYTES;
use crate::checks::report::{build_ship_report, BuildShipReportO};
use crate::checks::report_text::ReportSection;
use crate::checks::ship_systems::{check_ship_systems, SystemCheckOptions};
use crate::companion::index::{write_companion as write_text, WriteCompanionOptions};
use crate::format::container::{unpack_file, FileVersion};
use crate::format::design::{load_soh, save_soh, Design};
use crate::format::geometry::decode_face_attr;
use crate::format::header::shown_slot;
use crate::format::part_types::{DOOR, LANDING_GEAR};
use crate::format::parts::PartId;
use crate::format::view::{self, bytes, num, object, or_null, text};
use crate::handles::{self, Held, Kind};
use crate::js::json::Map;
use crate::model::edit::{named, run, run_list, with_budget, Budget, Cx, Edit, State};
use crate::model::op_table::{find, Side};
use crate::render::sight;
use crate::texture::paint::commit::committed_sheets;
use crate::wire::{SohError, Value};
use std::collections::HashMap;
use std::sync::Arc;

// ------------------------------------------------------------------ the format and the model

/// A field of a result.
pub fn get(v: Value, k: &str) -> Res<Value> {
    Ok(field(map(&v)?, k).clone())
}

pub fn load(a: Vec<Value>) -> Res<Value> {
    let Value::Bytes(b) = at(&a, 0) else { return Err(must_be("loadDesign: bytes", "a .SoH file's bytes (a Uint8Array)")) };
    design_value(&load_file(b)?)
}
/// A file's design; a building is refused before the rest is read.
fn load_file(b: &[u8]) -> Res<Arc<Design>> {
    if unpack_file(b)?.0.first() == Some(&2) {
        return Err(SohError::new(format!("loadDesign: {NO_BUILDINGS}")));
    }
    load_soh(b)
}
/// The same for a document's file, with the refusal `loadDesign` words.
pub fn load_design(b: &[u8]) -> Res<Arc<Design>> {
    load_file(b).map_err(|e| if e.kind != "SohError" || e.message.starts_with("loadDesign") { e } else { SohError { message: format!("loadDesign: {}", e.message), ..e } })
}

/// The file version a caller asks for: 2 when it says none.
pub fn version(f: &str, v: &Value) -> Res<FileVersion> {
    match v {
        Value::Undef | Value::Null => Ok(FileVersion::Compressed),
        Value::Num(x) if *x == 1.0 => Ok(FileVersion::Plain),
        Value::Num(x) if *x == 2.0 => Ok(FileVersion::Compressed),
        _ => Err(must_be(&format!("{f}: fileVersion"), "1 or 2")),
    }
}
pub fn save(a: Vec<Value>) -> Res<Value> {
    let v = version("saveDesign", at(&a, 1))?;
    save_soh(&*design_of(&a[0])?, v).map(|b| bytes(&b))
}

/// A value as JSON.stringify writes a short one; undefined stays itself.
fn json_text(v: &Value) -> Res<Value> {
    if *v == Value::Undef { Ok(Value::Undef) } else { core("h:index.companionJson", vec![v.clone()]) }
}
/// The name of a part or a module that is a whole number, or `none` for one that nothing can have.
pub fn numbered(binding: &str, i: usize, a: Vec<Value>, none: Value) -> Res<Value> {
    if whole(at(&a, i)).is_some_and(|x| (0.0..=65535.0).contains(&x)) { core(binding, a) } else { Ok(none) }
}

pub fn new_design(mut a: Vec<Value>) -> Res<Value> {
    if matches!(at(&a, 0), Value::Str(s) if s == "building") {
        return Err(SohError::new(format!("newDesign: {NO_BUILDINGS}")));
    }
    a.resize(2, Value::Undef);
    if !matches!(&a[0], Value::Str(s) if s == "spacecraft") {
        return Err(SohError::new(format!("a new design is a 'spacecraft' or a 'building', not {}", crate::model::args::js_text(Some(&json_text(&a[0])?)))));
    }
    if given(&a[1]) && !plain::is_text(&a[1]) {
        return Err(SohError::new("a design name must be text"));
    }
    core("h:new-design.newDesign", a)
}

/// The patch from one design to another. The oracle has equal parts as one object, so here a part equal to one of the first
/// design's is that very one.
pub fn diff(a: Vec<Value>) -> Res<Value> {
    let (before, after) = (design_of(&a[0])?, design_of(&a[1])?);
    if let [Value::Handle(_), Value::Handle(_)] = a[..2] {
        return patch(&before, &after);
    }
    let mut own = HashMap::new();
    for p in before.parts.iter() {
        own.insert(crate::wire::encode(&view::part(p)?), p.clone());
    }
    let parts = after.parts.iter().map(|p| Ok(own.get(&crate::wire::encode(&view::part(p)?)).unwrap_or(p).clone())).collect::<Res<Vec<_>>>()?;
    let head = if view::design(&before.head, std::iter::empty())? == view::design(&after.head, std::iter::empty())? { before.head.clone() } else { after.head.clone() };
    let after = Design { rev: crate::rev::Rev::mint(), head, parts: before.parts.after(parts.into()), memo: Default::default() };
    patch(&before, &Arc::new(after))
}

pub fn patch_design(a: Vec<Value>) -> Res<Value> {
    let Value::Obj(m) = at(&a, 1) else { return Err(must_be("patchDesign: patch", "a patch from diffDesign: { head?, parts? }")) };
    design_value(&patched(&design_of(&a[0])?, m)?)
}

/// The design's part with the id in argument 1, as its value.
pub fn own(a: &[Value]) -> Res<Option<Value>> {
    if let Value::Handle(_) = &a[0] {
        return handles::design(&a[0])?.parts.held(PartId(int(&a[1])?)).map(|p| view::part(p)).transpose();
    }
    let id = |p: &Value| matches!(p, Value::Obj(m) if field(m, "id") == &a[1]);
    let l = list(field(map(&a[0])?, "parts"))?;
    // Of two with one id the game holds one.
    if l.iter().filter(|p| id(p)).count() < 2 {
        return Ok(l.iter().find(|p| id(p)).cloned());
    }
    design_of(&a[0])?.parts.held(crate::format::parts::PartId(int(&a[1])?)).map(|p| view::part(p)).transpose()
}
pub fn needed(a: &[Value]) -> Res<Value> {
    own(a)?.ok_or_else(|| SohError::new(format!("there is no part {} in this design", crate::model::args::js_text(Some(&a[1])))))
}

/// Faces with the palette slot each shows, or null for none.
pub fn with_slots(faces: Value) -> Res<Value> {
    let Value::List(l) = &faces else { return Ok(Value::Null) };
    let slots = l.iter().map(|f| Ok(num(shown_slot(decode_face_attr(raw(field(map(f)?, "attr"))?)?.tex_index)))).collect::<Res<_>>()?;
    Ok(object([("faces", faces.clone()), ("slots", Value::List(slots))]))
}
pub fn shown_faces(a: Vec<Value>) -> Res<Value> {
    let state = match at(&a, 2) {
        v if !given(v) => core("h:scene.PREVIEW_STATE", vec![])?,
        v => {
            plain::check_state(v, "shownFaces: state")?;
            v.clone()
        }
    };
    with_slots(core("h:scene.solidFaces", vec![needed(&a)?, state, Value::Bool(true), Value::Obj(Map::new())])?)
}
pub fn state_shown_faces(a: Vec<Value>) -> Res<Value> {
    let p = needed(&a)?;
    if !matches!(field(map(&p)?, "kind"), Value::Str(s) if s == "state") {
        return Ok(Value::Null);
    }
    let body = match core("h:state-parts.decodeStateMeshes", vec![p]) {
        Ok(v) if given(&v) => v,
        Err(e) if e.kind != "SohError" => return Err(e),
        _ => return Ok(Value::Null),
    };
    let of = |m: &&Value| matches!(m, Value::Obj(m) if field(m, "state") == &a[2]);
    list(field(map(&body)?, "meshes"))?.iter().find(of).map_or(Ok(Value::Null), |m| with_slots(field(map(m)?, "faces").clone()))
}

pub fn part_state_in(a: Vec<Value>) -> Res<Value> {
    let Some(p) = own(&a)? else { return Ok(Value::Null) };
    let read = part(&p)?;
    let state = a[2].clone();
    match (read.ty, field(map(&p)?, "kind")) {
        (DOOR, Value::Str(s)) if s == "state" => core("h:state.doorStateIn", vec![p, state]),
        (LANDING_GEAR, Value::Str(s)) if s == "state" => core("h:state.gearStateIn", vec![p, state]),
        _ => Ok(Value::Null),
    }
}

/// newPart, from what a caller gave: the part that addPartOfType adds.
pub fn new_part(mut a: Vec<Value>) -> Res<Value> {
    a.truncate(5);
    let d = design_of(&a.remove(0))?;
    while a.last().is_some_and(|v| !given(v)) {
        a.pop();
    }
    let e = read_edit(&object([("op", text("addPartOfType")), ("args", Value::List(a))]), Side::Design, &mut Budget::default())?;
    let done = run(&e, &State::alone(d.clone()), &mut Cx::default())?;
    let made = done.state.design().parts.iter().find(|p| d.parts.held(p.id).is_none());
    made.map_or_else(|| wrong("a new part"), |p| view::part(p))
}

pub fn header_bit(f: &str, a: &[Value], bit: u8) -> Res<Value> {
    let bits = match at(a, 0) {
        Value::Obj(p) => match field(p, "header") {
            Value::Obj(h) => whole(field(h, "bits")),
            _ => None,
        },
        _ => None,
    };
    bits.map_or_else(|| Err(must_be(&format!("{f}: part"), "a part, as getPart gives it")), |b| Ok(Value::Bool(b as i64 & i64::from(bit) != 0)))
}

// ------------------------------------------------------------------ the hull tools and geometry

/// A tool that takes what couldn't be done as its argument `n`.
pub fn tool(op: &str, mut a: Vec<Value>, n: usize, what: &str) -> Res<Value> {
    a.truncate(n);
    a.resize(n, Value::Undef);
    a.push(text(what));
    core(op, a)
}
/// One that takes the numbers of its region's faces.
pub fn of_region(op: &str, mut a: Vec<Value>) -> Res<Value> {
    let numbers = list(at(&a, 1))?.to_vec();
    a[1] = Value::Set(crate::js::map::JsSet::from_iter(numbers.iter().map(int::<u32>).collect::<Res<Vec<_>>>()?).iter().map(|x| num(*x)).collect());
    core(op, a)
}

/// Arguments of `(design, p, state)` for a function that takes a model.
pub fn in_model(a: Vec<Value>) -> Vec<Value> {
    vec![object([("design", a[0].clone()), ("state", a[2].clone())]), a[1].clone()]
}
/// What blocks a path, with the part by its id.
pub fn by_part_id(v: Value) -> Res<Value> {
    if !given(&v) {
        return Ok(v);
    }
    let m = map(&v)?;
    Ok(object([("at", field(m, "at").clone()), ("partId", field(map(field(m, "part"))?, "id").clone())]))
}
pub fn explain_route(a: Vec<Value>) -> Res<Value> {
    explained(core("h:diagnostics-pathing.explainRoute", a)?)
}
/// An explanation of a route as the api gives it: what blocks a way by its part's id.
pub fn explained(e: Value) -> Res<Value> {
    let Value::Obj(mut e) = e else { return wrong("an explanation") };
    let failure = match field(&e, "failure") {
        Value::Obj(f) if matches!(field(f, "reason"), Value::Str(s) if s == "no-path-end-in-sight") => {
            let mut f = f.clone();
            let tried = list(field(&f, "tried"))?.iter().map(|t| {
                let t = map(t)?;
                Ok(object([("node", field(t, "node").clone()), ("at", field(t, "at").clone()), ("blockedBy", by_part_id(field(t, "blockedBy").clone())?)]))
            });
            let tried = Value::List(tried.collect::<Res<_>>()?);
            f.insert("tried".to_owned(), tried);
            Value::Obj(f)
        }
        f => f.clone(),
    };
    e.insert("failure".to_owned(), failure);
    Ok(Value::Obj(e))
}
/// A value with its sets and typed numbers as lists.
pub fn in_lists(v: Value) -> Value {
    match v {
        Value::Set(l) | Value::List(l) => Value::List(l.into_iter().map(in_lists).collect()),
        Value::I32s(l) => Value::List(l.iter().map(|x| num(*x)).collect()),
        Value::U32s(l) => Value::List(l.iter().map(|x| num(*x)).collect()),
        Value::Obj(m) => {
            let mut out = Map::new();
            m.iter().for_each(|(k, x)| drop(out.insert_key(k.clone(), in_lists(x.clone()))));
            Value::Obj(out)
        }
        v => v,
    }
}

/// The pieces of the walk paths, as lists.
pub fn path_network(a: Vec<Value>) -> Res<Value> {
    let Value::Obj(n) = in_lists(core("h:diagnostics-pathing.pathNetwork", a)?) else { return wrong("a network") };
    let piece = |p: &Value| Ok(object(["id", "nodes", "segments", "parts", "exits"].map(|k| (k, map(p).map_or(Value::Undef, |p| field(p, k).clone())))));
    let pieces = list(field(&n, "pieces"))?.iter().map(piece).collect::<Res<_>>()?;
    Ok(object([("pieces", Value::List(pieces)), ("pieceOf", field(&n, "pieceOf").clone()), ("main", field(&n, "main").clone())]))
}

/// Where the eye is, and a field of its options.
pub fn eye(a: &[Value]) -> Res<([f64; 3], impl Fn(&str) -> Value + '_)> {
    let opt = |k: &str| if let Value::Obj(m) = at(a, 2) { field(m, k).clone() } else { Value::Undef };
    Ok((super::plain_in::floats(at(a, 1))?, opt))
}
pub fn window_sight(a: Vec<Value>) -> Res<Value> {
    let (from, o) = eye(&a)?;
    let opts = sight::SightOptions {
        state: opt(&o("state"), state_of)?,
        parts: opt(&o("parts"), |v| list(v)?.iter().map(|x| int(x).map(PartId)).collect())?,
        rays: opt(&o("rays"), |v| Ok(super::plain_in::float(v).unwrap_or(f64::NAN)))?,
    };
    let r = sight::window_sight(&design_of(&a[0])?, &from, &opts)?;
    let through = r.through.iter().map(|t| {
        object([
            ("part", num(t.part.0)),
            ("isWindow", Value::Bool(t.is_window)),
            ("rays", num(t.rays)),
            ("clear", num(t.clear)),
            ("bothWays", num(t.both_ways)),
            ("blockedBy", Value::List(t.blocked_by.iter().map(|p| num(p.0)).collect())),
            ("at", or_null(t.at.as_ref(), |p| view::nums(p))),
        ])
    });
    Ok(object([("outside", Value::Bool(r.outside)), ("bothWays", Value::Bool(r.both_ways)), ("through", Value::List(through.collect()))]))
}
pub fn view_cone(a: Vec<Value>) -> Res<Value> {
    let (from, o) = eye(&a)?;
    // What is no point is one that the core refuses, by its name.
    let three = |k: &str| opt(&o(k), |v| Ok(super::plain_in::floats::<3>(v).unwrap_or([f64::NAN; 3])));
    let c = sight::view_cone(&design_of(&a[0])?, &from, &sight::ViewConeOptions { aim: three("aim")?, up: three("up")?, state: opt(&o("state"), state_of)? })?;
    let f = &c.farthest;
    Ok(object([
        ("ahead", Value::Bool(c.ahead)),
        ("right", num(c.right)),
        ("up", num(c.up)),
        ("left", num(c.left)),
        ("down", num(c.down)),
        ("farthest", object([("left", num(f.left)), ("right", num(f.right)), ("up", num(f.up)), ("down", num(f.down))])),
        ("share", num(c.share)),
    ]))
}

pub fn probe_end_place(a: Vec<Value>) -> Res<Value> {
    let one = match at(&a, 1) {
        Value::Obj(m) if m.len() == 1 => m.iter().next().map(|(k, v)| (k.to_string(), v)),
        _ => None,
    };
    match one {
        Some((k, v)) if k == "part" => plain::id(v, "probeEndPlace: end.part").map(drop)?,
        Some((k, v)) if k == "at" => plain::point(v, "probeEndPlace: end.at").map(drop)?,
        _ => return Err(must_be("probeEndPlace: end", "a probe end: { part: id } or { at: [x, y, z] }")),
    }
    core("h:companion-rules.probeEndPlace", a)
}

/// How far above a floor the ship is cut when nobody says (api/constants.ts FLOOR_CUT_ABOVE_FT).
pub const FLOOR_CUT_ABOVE_FT: f64 = 5.0;

// ------------------------------------------------------------------ checks and the report

/// Refuses an option that isn't one of `names`, in these words.
pub fn only(place: &str, m: &Map, names: &[&str], words: &str) -> Res<()> {
    match m.iter().find(|(k, _)| !names.iter().any(|n| **k == **n)) {
        Some((k, _)) => Err(must_be(&format!("{place}.{k}"), words)),
        None => Ok(()),
    }
}
pub fn check(f: &str, mut a: Vec<Value>, op: &str) -> Res<Value> {
    a.resize(2, Value::Undef);
    if a[1] != Value::Undef {
        let place = format!("{f}: options");
        let m = plain::object(&a[1], &place)?;
        only(&place, m, &["shapeNotes", "exactCompressed"], "left out; the options are shapeNotes and exactCompressed (true or false)")?;
        for k in ["shapeNotes", "exactCompressed"] {
            if !matches!(field(m, k), Value::Undef | Value::Bool(_)) {
                return Err(must_be(&format!("{place}.{k}"), "true or false"));
            }
        }
    }
    let on = |k: &str| if let Value::Obj(m) = &a[1] { field(m, k).clone() } else { Value::Undef };
    let opts = object([("shapeNotes", Value::Bool(on("shapeNotes") == Value::Bool(true))), ("exactCompressed", Value::Bool(on("exactCompressed") != Value::Bool(false)))]);
    core(op, vec![a[0].clone(), opts])
}
pub fn memory_breakdown(a: Vec<Value>) -> Res<Value> {
    let mut compressed = Value::Null;
    if given(at(&a, 1)) {
        let m = plain::object(at(&a, 1), "memoryBreakdown: opts")?;
        only("memoryBreakdown: opts", m, &["compressed"], "left out; compressed is the only option")?;
        if given(field(m, "compressed")) {
            plain::object(field(m, "compressed"), "memoryBreakdown: opts.compressed")?;
            compressed = field(m, "compressed").clone();
        }
    }
    let Value::Obj(mut m) = core("h:memory.memoryBreakdown", vec![a[0].clone()])? else { return wrong("a breakdown") };
    let total = super::plain_in::float(field(&m, "total"))?;
    let rows = core("h:memory.memoryByPartType", vec![a[0].clone()])?;
    let named = list(&rows)?.iter().map(|r| {
        let mut r = map(r)?.clone();
        let name = core("h:parts.partTypeName", vec![field(&r, "type").clone()])?;
        r.insert("name".to_owned(), name);
        Ok(Value::Obj(r))
    });
    for (k, v) in [("limit", num(MAX_MEMORY_BYTES)), ("share", num(total / MAX_MEMORY_BYTES)), ("byType", Value::List(named.collect::<Res<_>>()?)), ("compressed", compressed)] {
        m.insert(k.to_owned(), v);
    }
    Ok(Value::Obj(m))
}
pub fn compressed_size_check(a: Vec<Value>) -> Res<Value> {
    let mut o = Map::new();
    if given(at(&a, 1)) {
        let place = "compressedSizeCheck: opts";
        let m = plain::object(at(&a, 1), place)?;
        only(place, m, &["rule", "zlib", "exact"], "left out; the options are rule ('old', 'new' or 'client'), zlib and exact")?;
        for (k, good, what) in [
            ("rule", matches!(field(m, "rule"), Value::Str(s) if matches!(&s[..], "old" | "new" | "client")), "'old', 'new' or 'client'"),
            ("zlib", whole(field(m, "zlib")).is_some_and(|x| x >= 0.0), "a whole number of bytes, 0 or more"),
            ("exact", matches!(field(m, "exact"), Value::Bool(_)), "true or false"),
        ] {
            if given(field(m, k)) {
                if !good {
                    return Err(must_be(&format!("{place}.{k}"), what));
                }
                o.insert(k.to_owned(), field(m, k).clone());
            }
        }
    }
    core("h:blueprint-v2.compressedSizeCheck", vec![a[0].clone(), Value::Obj(o)])
}
/// Whether the level-19 size could change a quick check's answer (blueprint_v2.rs).
pub fn exact_can_matter(a: Vec<Value>) -> Res<Value> {
    Ok(Value::Bool(blueprint_v2::exact_can_matter(&Plain::read(at(&a, 0))?)))
}

/// The quality an options object asks for; `others` are the names it may have besides.
pub fn quality_opt(f: &str, o: &Value, others: &[&str]) -> Res<Option<f64>> {
    if !given(o) {
        return Ok(None);
    }
    let place = format!("{f}: options");
    let m = plain::object(o, &place)?;
    let names: Vec<&str> = ["quality"].iter().chain(others).copied().collect();
    only(&place, m, &names, &format!("left out; the options are {}", names.join(" and ")))?;
    match field(m, "quality") {
        Value::Undef => Ok(None),
        v => whole(v).filter(|q| (1.0..=255.0).contains(q)).map(Some).ok_or_else(|| must_be(&format!("{place}.quality"), "a whole number from 1 to 255")),
    }
}
pub fn quality_of(q: Option<f64>) -> Value {
    object(q.map(|q| ("quality", num(q))))
}
/// The report on a ship, its calculated figures and its combat figures, for the options in argument 1; None for what has none.
pub fn reported(f: &str, a: &[Value], others: &[&str]) -> Res<Option<(Value, Value, Value)>> {
    let q = quality_opt(f, at(a, 1), others)?;
    let r = core("h:report.buildShipReport", vec![a[0].clone(), quality_of(q)])?;
    if !given(&r) {
        return Ok(None);
    }
    let c = core("h:calc.calculate", vec![r.clone()])?;
    let combat = if f == "crewRoles" { Value::Null } else { core("h:combat.combatReport", vec![r.clone(), c.clone()])? };
    Ok(Some((r, c, combat)))
}
/// The sections in the order the api lists them.
pub const REPORT_SECTIONS: [ReportSection; 9] = {
    use ReportSection::*;
    [Hull, Engineering, Fuel, Sensors, Shields, Weapons, Crew, Quarters, Damage]
};
pub fn report_lines(a: Vec<Value>) -> Res<Value> {
    let made = reported("reportLines", &a, &["sections"])?;
    let sections = if let Value::Obj(m) = at(&a, 1) { field(m, "sections").clone() } else { Value::Undef };
    if sections != Value::Undef {
        let names = REPORT_SECTIONS.map(|x| x.name());
        if !matches!(&sections, Value::List(l) if l.iter().all(|s| matches!(s, Value::Str(s) if names.contains(&&s[..])))) {
            return Err(must_be("reportLines: options.sections", &format!("a list of {}", names.join(", "))));
        }
    }
    made.map_or(Ok(Value::Null), |(r, c, combat)| core("h:report-text.reportLines", vec![r, c, combat, sections]))
}
pub fn crew_roles(a: Vec<Value>) -> Res<Value> {
    let made = reported("crewRoles", &a, &["problems"])?;
    let mut problems = if let Value::Obj(m) = at(&a, 1) { field(m, "problems").clone() } else { Value::Undef };
    if !matches!(problems, Value::Undef | Value::List(_)) {
        return Err(must_be("crewRoles: options.problems", "a list of problems, as checkDesign(design).problems gives it"));
    }
    let Some((r, c, _)) = made else { return Ok(Value::Null) };
    if problems == Value::Undef {
        problems = get(core("h:index.checkDesign", vec![a[0].clone()])?, "problems")?;
    }
    core("h:crew-roles.crewRoles", vec![a[0].clone(), r, c, problems])
}
/// What the systems' checks find on a ship at a quality, without its sizes; None for what has no report.
pub fn systems(d: &Arc<Design>, quality: Option<f64>) -> Res<Option<(Vec<Value>, Value)>> {
    let Some(r) = build_ship_report(d, &BuildShipReportO { quality })? else { return Ok(None) };
    let found = check_ship_systems(d, &r, &calculate(&r), &SystemCheckOptions { sizes: Some(false), ..Default::default() })?;
    Ok(Some((found.problems.iter().map(Plain::out).collect(), r.out())))
}
pub fn system_checks(a: Vec<Value>) -> Res<Value> {
    let quality = quality_opt("systemChecks", at(&a, 1), &["hold"])?;
    let hold = if let Value::Obj(m) = at(&a, 1) { field(m, "hold").clone() } else { Value::Undef };
    if !matches!(hold, Value::Undef | Value::Bool(_)) {
        return Err(must_be("systemChecks: options.hold", "true or false"));
    }
    let Some((mut out, r)) = systems(&design_of(&a[0])?, quality)? else { return Ok(Value::List(vec![])) };
    if hold == Value::Bool(true) {
        out.extend(Some(core("h:diagnostics-play.holdAccessNote", vec![a[0].clone(), r])?).filter(given));
    }
    Ok(Value::List(out))
}
pub fn quality_gap(a: Vec<Value>) -> Res<Value> {
    if !whole(at(&a, 1)).is_some_and(|q| (1.0..=255.0).contains(&q)) {
        return Err(must_be("qualityGap: quality", "a whole number from 1 to 255"));
    }
    let Some((found, _)) = systems(&design_of(&a[0])?, None)? else { return Ok(Value::List(vec![])) };
    core("h:report-text.qualityGap", vec![a[0].clone(), a[1].clone(), Value::List(found)])
}

/// An old call that still picks boxes to add.
const NO_ACCEPT: &str = "can't finalize: there is no accept any more, as Finalize adds no boxes inside the hull: they don't work in the game. Call it without accept. Nothing was changed.";

/// The finalize pass on a copy, run to its end: the sheets that are out of date committed first. Its steps are the host's to
/// show (packages/core-rs/src/api/calls.ts `finalizeCopy`).
pub fn finalize_copy(a: Vec<Value>) -> Res<Value> {
    if *at(&a, 2) != Value::Undef {
        let m = plain::object(&a[2], "finalizeCopy: opts")?;
        if m.get("accept").is_some() {
            return Err(SohError::new(NO_ACCEPT));
        }
        only("finalizeCopy: opts", m, &[], "left out")?;
    }
    let (mut d, c) = (design_of(&a[0])?, companion(&a, 1)?);
    if let Some(why) = crate::companion::folding::out_refusal(&c) {
        return Err(SohError::new(why));
    }
    let mut notes = vec![];
    if any_uncommitted(&d, c.surface.as_ref())? {
        let sheets = committed_sheets(&d, &c, None)?;
        d = sheets.design;
        notes = sheets.notes;
        notes.extend(sheets.uncommitted.iter().map(|u| format!("{} keeps its last committed sheet in the final copy, as {}.", u.name, u.why)));
    }
    finalized(&finalize_pass(&d, &FinalizeOptions { notes, check: None }, &mut |_| true)?)
}

// ------------------------------------------------------------------ the companion

/// The companion's text. With `tells`, `{ text, warnings, leftOut }`: what a recovery copy leaves out, which the original adds
/// to the caller's own lists.
pub fn write_companion(a: Vec<Value>) -> Res<Value> {
    let on = |k: &str| if let Value::Obj(m) = at(&a, 1) { field(m, k).clone() } else { Value::Undef };
    let yes = |k: &str| on(k) == Value::Bool(true);
    let mut o = WriteCompanionOptions { unsaved: yes("unsaved"), recovery: yes("recovery"), layers: opt(&on("layers"), Plain::read)?, warnings: Some(vec![]), left_out: Some(vec![]) };
    let made = Js::js(&write_text(&companion(&a, 0)?, Some(&mut o)));
    if !yes("tells") {
        return Ok(made);
    }
    let left = o.left_out.unwrap_or_default();
    Ok(object([("text", made), ("warnings", o.warnings.unwrap_or_default().js()), ("leftOut", Value::List(left.iter().map(|x| text(x.name())).collect()))]))
}

// ------------------------------------------------------------------ edits, commands and documents

/// The builder of an edit: the edit as data, without the arguments left out at its end.
pub fn builder(name: &str, mut args: Vec<Value>) -> Res<Value> {
    let row = find(name).ok_or_else(|| SohError::arg("no function of the api, as Rust has it"))?;
    args.resize(row.args.len(), Value::Undef);
    if row.side == Side::Design {
        // The builders that look at a library or a clip before they take it.
        match name {
            "placeKit" => library_design(&args[0], "placeKit", "the library")?,
            "pasteParts" => library_design(&args[0], "pasteParts", "the clip")?,
            "placeProps" => Library.check(name, &mut args[0])?,
            // Of a rendered screen the edit takes what the plate is cut from, not its picture.
            "addScreenPlate" => if let Value::Obj(s) = &args[0] {
                args[0] = object(["size", "outline", "flat"].map(|k| (k, field(s, k).clone())));
            },
            // Read now, to refuse a bad file or bad options at once, and again when the edit runs.
            "importMesh" => {
                let e = object([("op", text(name)), ("args", Value::List(args.clone()))]);
                read_edit(&e, Side::Design, &mut Budget::default()).map_err(|e| if e.message.starts_with(name) { e } else { SohError { message: format!("{name}: {}", e.message), ..e } })?;
            }
            _ => {}
        }
        while args.last().is_some_and(|v| !given(v)) {
            args.pop();
        }
    }
    own_handles(object([("op", text(name)), ("args", Value::List(args))]))
}
/// A value that a call gives back out of its arguments, with a new handle for each in it: every handle in an answer is the
/// caller's to free, and those in the arguments it has already.
pub fn own_handles(v: Value) -> Res<Value> {
    Ok(match v {
        Value::Handle(h) if h.kind == Kind::Companion => handles::hold(Held::Companion(handles::companion(&v)?))?,
        Value::Handle(_) => handles::hold(Held::Design(handles::design(&v)?))?,
        Value::List(l) => Value::List(l.into_iter().map(own_handles).collect::<Res<_>>()?),
        Value::Obj(m) => {
            let mut out = Map::new();
            for (k, x) in m.iter() {
                out.insert_key(k.clone(), own_handles(x.clone())?);
            }
            Value::Obj(out)
        }
        v => v,
    })
}
pub fn library_design(v: &Value, f: &str, what: &str) -> Res<()> {
    if !matches!(v, Value::Handle(_)) {
        plain::check_design(v, &format!("{f}: {what}"))?;
    }
    D.check(f, &mut v.clone())
}

/// `[edits, live]`, both looked at.
pub fn live(f: &str, mut a: Vec<Value>) -> Res<Vec<Value>> {
    a.resize(2, Value::Undef);
    let edits = edits_arg(f, std::mem::replace(&mut a[0], Value::Undef))?;
    a[0] = Value::List(edits);
    let Value::Obj(m) = &a[1] else { return Err(must_be(&format!("{f}: live"), "the companion's symmetry: part ids to { axis, at, keep }")) };
    for (k, v) in m.iter() {
        if let Some(why) = problem("h:index.liveSymmetryProblem", v)? {
            return Err(must_be(&format!("{f}: live[\"{k}\"]"), &why));
        }
    }
    Ok(a)
}
pub fn by_hand(a: Vec<Value>) -> Res<Value> {
    let edits = edits_arg("handEdits", at(&a, 0).clone())?;
    if let Value::Handle(_) = at(&a, 1) {
        let c = handles::companion(&a[1])?;
        return hand_edits(edits, &c.symmetry, &c.links).map(|l| own_handles(Value::List(l)))?;
    }
    let Value::Obj(c) = at(&a, 1) else { return Err(must_be("handEdits: companion", "the design's companion, or { symmetry, links }")) };
    let a = live("handEdits", vec![Value::List(edits), field(c, "symmetry").clone()])?;
    let links = match field(c, "links") {
        Value::Undef | Value::Null => Value::Obj(Map::new()),
        v => v.clone(),
    };
    let Value::Obj(m) = &links else { return Err(must_be("handEdits: companion.links", "the companion's links: group keys to { parts: [{ id, matrix }] }")) };
    for (k, v) in m.iter() {
        if let Some(why) = problem("h:links.linkGroupProblem", v)? {
            return Err(must_be(&format!("handEdits: companion.links[\"{k}\"]"), &why));
        }
    }
    own_handles(Value::List(hand_edits(list(&a[0])?.to_vec(), &Js::of(&a[1])?, &Js::of(&links)?)?))
}

/// A list of a design's edits, each refused by its number and its name.
pub fn edits(v: &Value) -> Res<Vec<Edit>> {
    with_budget(|budget| edits_within(v, budget))
}
fn edits_within(v: &Value, budget: &mut Budget) -> Res<Vec<Edit>> {
    let mut out = vec![];
    for (i, v) in list(v)?.iter().enumerate() {
        let name = match v {
            Value::Obj(m) => word(field(m, "op")).ok(),
            _ => None,
        };
        out.push(read_edit(v, Side::Design, budget).map_err(|e| if e.kind == "SohError" { named(i + 1, name, e) } else { e })?);
    }
    Ok(out)
}
/// The design and what changed, as an edit run without a companion gives them: it says nothing of a companion.
pub fn ran(done: crate::model::edit::Done) -> Res<Value> {
    let told = crate::model::change::ChangeEvent { companion: vec![], ..done.told };
    Ok(object([("design", design_value(done.state.design())?), ("change", event(&told))]))
}
pub fn apply_edit(a: Vec<Value>) -> Res<Value> {
    let e = with_budget(|b| read_edit(at(&a, 1), Side::Design, b))?;
    ran(run(&e, &State::alone(design_of(&a[0])?), &mut Cx::default())?)
}
pub fn apply_edits(a: Vec<Value>) -> Res<Value> {
    if !matches!(at(&a, 1), Value::List(_)) {
        return Err(must_be("applyEdits: edits", "a list of edits"));
    }
    ran(run_list(&edits(at(&a, 1))?, &State::alone(design_of(&a[0])?), &mut Cx::default())?)
}
