// SPDX-License-Identifier: MIT
//! Unit 4C-6's bindings (see harness.rs): the offset search, the volume suggestions, the volumes and modules, finalize, and
//! the repairs. The edits among them run in the recorded streams.

use super::Bindings;
use crate::build::finalize::{FinalizeResult, FinalizeStage};
use crate::api::plain_out::{design_value, Plain};
use super::common::{design, each_of, maybe, named, option, part_at, part_value, vec, vecs, yes, Res};
use super::format::{at, each, field, float, int, map, opt, raw, word};
use super::hull::{number, texts, whole};
use super::{nums, vec3};
use crate::build::finalize::{finalize_refusals, offset_words, passed_over_by, volume_search, VolumeSearchOptions};
use crate::build::hull_suggestions::{self as hs, box_part, hull_suggestions, largest_box, largest_rectangle, suggestion_id, triangle_touches_box, HullSuggestion, HullSuggestionKind, SuggestOptions};
use crate::build::offset_search::{self as off, axis_batches, axis_candidates, moved_by, new_trouble, search_offset, shift_problems, AxisCandidate, OffsetFound, OffsetSearch, OffsetSearchMeasured, SearchOptions};
use crate::build::repairs::repairs;
use crate::build::systems_edits::{modules_of_slot, store_hull_volume, volume_name, DesignModuleSlot, DESIGN_MODULE_SLOTS};
use crate::checks::modules::ModuleInfo;
use crate::checks::problem::{CheckResult, NotCheckable, Problem};
use crate::checks::volumes::VolumeKey;
use crate::format::parts::PartId;
use crate::format::view::{num, object, or_null, or_undef, text, whole_design};
use crate::model::args::FromValue;
use crate::ops::Ops;
use crate::wire::Value;

// ------------------------------------------------------------------ to plain values

pub(crate) fn problem(p: &Problem) -> Value {
    object([
        ("id", text(p.id.as_str())),
        ("severity", text(p.severity.name())),
        ("blocksFinalize", Value::Bool(p.blocks_finalize)),
        ("source", text(p.source.name())),
        ("shownByGame", Value::Bool(p.shown_by_game)),
        ("title", text(p.title.as_str())),
        ("detail", text(p.detail.as_str())),
        ("fix", text(p.fix.as_str())),
        ("parts", each_of(&p.parts, |id| num(id.0))),
        ("points", or_undef(p.points.as_deref(), vecs)),
        ("repair", or_undef(p.repair.as_deref(), text)),
        ("weight", or_undef(p.weight, |w| text(w.name()))),
        ("far", or_undef(p.far, Value::Num)),
    ])
}
fn candidate(c: &AxisCandidate) -> Value {
    object([("at", num(c.at)), ("width", num(c.width))])
}
fn offset(s: &OffsetSearch) -> Value {
    let found = or_null(s.found.as_ref(), |f| object([("offsetFt", vec(&f.offset_ft)), ("gain", num(f.gain))]));
    let measured = each_of(&s.measured, |x| object([("offsetFt", vec(&x.offset_ft)), ("count", num(x.count)), ("width", num(x.width)), ("gain", num(x.gain)), ("passed", Value::Bool(x.passed))]));
    object([("found", found), ("counts", num(s.counts)), ("best", num(s.best)), ("measured", measured), ("why", or_null(s.why.as_deref(), text))])
}
fn suggestion(s: &HullSuggestion) -> Res<Value> {
    Ok(object([
        ("id", text(s.id.as_str())),
        ("kind", text(s.kind.name())),
        ("gain", num(s.gain)),
        ("near", num(s.near.0)),
        ("from", vec(&s.from)),
        ("to", vec(&s.to)),
        ("by", text(s.by.name())),
        ("part", part_value(&s.part)?),
        ("points", num(s.points)),
    ]))
}
fn suggestions(l: &[HullSuggestion]) -> Res<Value> {
    l.iter().map(suggestion).collect::<Res<_>>().map(Value::List)
}
/// What the finalize pass comes to, its design by its handle for the main module's callers.
pub fn finalized(r: &FinalizeResult) -> Res<Value> {
    let stage = |s: FinalizeStage| match s {
        FinalizeStage::Design => text("design"),
        FinalizeStage::Step(k) => text(k.name()),
    };
    let before_and_after = |before: f64, after: f64| object([("before", num(before)), ("after", num(after))]);
    Ok(object([
        ("design", design_value(&r.design)?),
        ("offset", or_null(r.offset.as_ref(), |f| object([("offsetFt", vec(&f.offset_ft)), ("gain", num(f.gain))]))),
        ("passedOver", or_null(r.passed_over.as_ref(), |p| object([("gain", num(p.gain))]))),
        ("suggestions", suggestions(&r.suggestions)?),
        ("accepted", r.accepted.out()),
        ("volume", before_and_after(r.volume.before, r.volume.after)),
        ("framework", before_and_after(r.framework.before, r.framework.after)),
        ("check", r.check.out()),
        ("refusals", each_of(&r.refusals, problem)),
        ("refusedAt", or_null(r.refused_at, stage)),
        ("nearLimit", or_null(r.near_limit.as_ref(), problem)),
        ("notes", texts(&r.notes)),
    ]))
}
fn module(m: &ModuleInfo) -> Value {
    object([
        ("cid", num(m.cid)),
        ("name", text(m.name.as_str())),
        ("system", num(m.system)),
        ("slot", text(m.slot.name())),
        ("hull", or_undef(m.hull.as_ref(), |h| object([("absorb", num(h.absorb)), ("block", num(h.block)), ("hitFactor", num(h.hit_factor))]))),
        ("ftl", or_undef(m.ftl.as_ref(), |f| object([("kind", text(f.kind.name())), ("max", num(f.max))]))),
        ("scales", each_of(&m.scales, |s| text(s.name()))),
        ("rules", each_of(&m.rules, |r| text(r.name()))),
    ])
}

// ------------------------------------------------------------------ from plain values

pub(crate) fn problems(v: &Value) -> Res<Vec<Problem>> {
    each(v, |p| Problem::from_value(p, "a problem"))
}
/// What finalizeRefusals reads of a check: its problems, and the checks that couldn't run.
fn check_of(v: &Value) -> Res<CheckResult> {
    let m = map(v)?;
    let left = |v: &Value| {
        let m = map(v)?;
        Ok(NotCheckable { id: word(field(m, "id"))?.to_owned(), reason: word(field(m, "reason"))?.to_owned(), blocks_finalize: super::format::flag(field(m, "blocksFinalize"))? })
    };
    Ok(CheckResult {
        problems: problems(field(m, "problems"))?,
        report: None,
        calculated: None,
        not_checkable: each(field(m, "notCheckable"), left)?,
        finalize_blocked: false,
        complete: true,
        memory: None,
        compressed: None,
    })
}
fn candidates(v: &Value) -> Res<Vec<AxisCandidate>> {
    each(v, |c| {
        let m = map(c)?;
        Ok(AxisCandidate { at: float(field(m, "at"))?, width: float(field(m, "width"))? })
    })
}
fn search_of(v: &Value) -> Res<OffsetSearch> {
    let m = map(v)?;
    let offset_ft = |m: &crate::js::json::Map| super::common::point(field(m, "offsetFt"));
    let found = |v: &Value| {
        let m = map(v)?;
        Ok(OffsetFound { offset_ft: offset_ft(m)?, gain: float(field(m, "gain"))? })
    };
    let measured = |v: &Value| {
        let m = map(v)?;
        let n = |k| float(field(m, k));
        Ok(OffsetSearchMeasured { offset_ft: offset_ft(m)?, count: n("count")?, width: n("width")?, gain: n("gain")?, passed: super::format::flag(field(m, "passed"))? })
    };
    Ok(OffsetSearch { found: opt(field(m, "found"), found)?, counts: 0.0, best: 0.0, measured: each(field(m, "measured"), measured)?, why: None })
}
fn mask(v: &Value) -> Res<Vec<bool>> {
    Ok(raw(v)?.iter().map(|b| *b != 0).collect())
}
fn cell(c: &[usize; 3]) -> Value {
    whole(&c.map(|x| x as u32))
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:offset-search.searchOffset" => |a| {
            let before = option(a, 1, "before", problems)?;
            let o = SearchOptions { check: None, before: before.as_deref(), max_counts: option(a, 1, "maxCounts", float)? };
            Ok(offset(&search_offset(&design(a, 0)?, &o)?))
        },
        "h:systems-edits.DESIGN_MODULE_SLOTS" => |_| Ok(each_of(DESIGN_MODULE_SLOTS, |s| text(*s))),
        "h:systems-edits.volumeName" => |a| Ok(text(volume_name(&named(at(a, 0), VolumeKey::from_text)?))),
        "h:systems-edits.modulesOfSlot" => |a| Ok(each_of(&modules_of_slot(named(at(a, 0), DesignModuleSlot::from_name)?), module)),
        "h:systems-edits.storeHullVolume" => |a| design_value(&store_hull_volume(&design(a, 0)?)?),
        "h:finalize.finalizeRefusals" => |a| Ok(each_of(&finalize_refusals(&check_of(at(a, 0))?), problem)),
        "h:finalize.volumeSearch" => |a| {
            let r = volume_search(&design(a, 0)?, &VolumeSearchOptions::default())?;
            Ok(object([("offset", offset(&r.offset)), ("moved", design_value(&r.moved)?), ("suggestions", suggestions(&r.suggestions)?), ("notes", texts(&r.notes))]))
        },
        "h:repairs.REPAIRS" => |_| Ok(object(repairs().map(|(id, label)| (id, object([("label", text(label))]))))),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:offset-search.MAX_OFFSET_COUNTS" => |_| Ok(num(off::MAX_OFFSET_COUNTS)),
        "h:offset-search.OFFSETS_MEASURED" => |_| Ok(num(off::OFFSETS_MEASURED as f64)),
        "h:offset-search.MIN_OFFSET_GAIN_M3" => |_| Ok(num(off::MIN_OFFSET_GAIN_M3)),
        "h:offset-search.OFFSET_FLOOR_FT" => |_| Ok(num(off::OFFSET_FLOOR_FT)),
        "h:offset-search.COUNTS_PER_STEP" => |_| Ok(num(off::COUNTS_PER_STEP as f64)),
        "h:offset-search.TOP_PER_AXIS" => |_| Ok(num(off::TOP_PER_AXIS as f64)),
        "h:offset-search.axisCandidates" => |a| Ok(each_of(&axis_candidates(&super::common::numbers(at(a, 0))?), candidate)),
        "h:offset-search.axisBatches" => |a| Ok(each_of(&axis_batches(&candidates(at(a, 0))?), |b| each_of(b, candidate))),
        "h:offset-search.movedBy" => |a| moved_by(&design(a, 0)?, &vec3(a, 1)?).map_or(Ok(Value::Null), |d| whole_design(&d)),
        "h:offset-search.shiftProblems" => |a| Ok(each_of(&shift_problems(&problems(at(a, 0))?, &vec3(a, 1)?), problem)),
        "h:offset-search.newTrouble" => |a| Ok(each_of(&new_trouble(&problems(at(a, 0))?, &problems(at(a, 1))?), problem)),

        "h:hull-suggestions.MAX_SUGGESTIONS" => |_| Ok(num(hs::MAX_SUGGESTIONS as f64)),
        "h:hull-suggestions.MIN_SUGGESTION_SHARE" => |_| Ok(num(hs::MIN_SUGGESTION_SHARE)),
        "h:hull-suggestions.MAX_CELLS_PER_SIDE" => |_| Ok(num(hs::MAX_CELLS_PER_SIDE)),
        "h:hull-suggestions.BOX_FACE_PAST_M" => |_| Ok(num(hs::BOX_FACE_PAST_M)),
        "h:hull-suggestions.suggestionId" => |a| Ok(text(suggestion_id(named(at(a, 0), HullSuggestionKind::from_name)?, PartId(int(at(a, 1))?), &vec3(a, 2)?, &vec3(a, 3)?))),
        "h:hull-suggestions.triangleTouchesBox" => |a| {
            let t = [vec3(a, 2)?, vec3(a, 3)?, vec3(a, 4)?];
            yes(triangle_touches_box(&vec3(a, 0)?, number(a, 1)?, [&t[0], &t[1], &t[2]], maybe(a, 5, float)?.unwrap_or(hs::BOX_EPS)))
        },
        "h:hull-suggestions.largestRectangle" => |a| Ok(or_null(largest_rectangle(&mask(at(a, 0))?, int(at(a, 1))?, int(at(a, 2))?), |r| {
            let n = |x: usize| num(x as f64);
            object([("x0", n(r.x0)), ("y0", n(r.y0)), ("x1", n(r.x1)), ("y1", n(r.y1)), ("area", n(r.area))])
        })),
        "h:hull-suggestions.largestBox" => |a| {
            let r = largest_box(&mask(at(a, 0))?, nums::<3>(a, 1)?.map(|x| x as usize));
            Ok(or_null(r, |b| object([("lo", cell(&b.lo)), ("hi", cell(&b.hi)), ("cells", num(b.cells as f64))])))
        },
        "h:hull-suggestions.boxPart" => |a| {
            let near = if matches!(at(a, 3), Value::Undef) { None } else { Some(part_at(a, 3)?) };
            part_value(&box_part(&design(a, 0)?, &vec3(a, 1)?, &vec3(a, 2)?, near.as_ref())?)
        },
        "h:hull-suggestions.hullSuggestions" => |a| {
            let r = hull_suggestions(&design(a, 0)?, &SuggestOptions::default())?;
            Ok(object([("suggestions", suggestions(&r.suggestions)?), ("notes", texts(&r.notes))]))
        },

        "h:finalize.passedOverBy" => |a| Ok(or_null(passed_over_by(&search_of(at(a, 0))?), |p| object([("gain", num(p.gain))]))),
        "h:finalize.offsetWords" => |a| Ok(text(offset_words(&vec3(a, 0)?))),
    );
}
