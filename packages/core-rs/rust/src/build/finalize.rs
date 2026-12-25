// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The finalize pass, on a copy (build/finalize.ts): the off-grid offset (offset_search.rs), the volume suggestions the caller
//! accepts (hull_suggestions.rs), the measured hull volume stored and the gain put into the framework by the game designer's
//! rule (checks/volumes.rs fit_to_hull), then the whole check with the exact compressed size. The design it is given is never
//! changed: every step makes a new one.
//!
//! The paint commit comes first, in the api, which hands the committed copy here.

use crate::build::hull_suggestions::{suggestion_steps, HullSuggestion, SuggestOptions};
use crate::build::offset_search::{offset_steps, CheckFn, OffsetFound, OffsetSearch, SearchOptions, MIN_OFFSET_GAIN_M3};
use crate::build::systems_edits::{fit_volumes, store_hull_volume};
use crate::checks::index::{check_design, CheckOptions};
use crate::checks::problem::{format_game_number, CheckResult, Problem, ProblemSource, Severity, M3};
use crate::checks::volumes::{allocations, VolumeKey};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::Part;
use crate::format::units::FEET_PER_METER;
use crate::geometry::volume::hull_volume;
use crate::given::stopped;
use crate::js::jsnum::{js_max, to_fixed};
use crate::model::args::quoted;
use crate::model::commands::{add_part, free_part_id};
use crate::planned::Makers;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError, Weak};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Said at the end of every refusal here.
const NOTHING: &str = "Nothing was changed.";

/// The words of the fix for volumes over the hull, as the pass refuses them.
const FIT_FIX: &str = "Fit the volumes to the hull volume: Fit to hull volume in the Systems tab, or the fit_volumes tool. The game takes the extra from the framework first, then from the others in proportion.";

/// The whole check of a design, with the exact compressed size or without.
pub type FullCheckFn<'a> = dyn Fn(&Arc<Design>, bool) -> Result<CheckResult, SohError> + 'a;

/// A step of the pass: what it is, and how far the pass is (`done` of `of` steps). Told once as each step starts, and again
/// with `within`, how far that step is, between the offset's grid counts and measures and between the boxes the suggestions
/// measure, so a host can show progress and stop there.
#[derive(Clone)]
pub struct FinalizeStep {
    pub kind: FinalizeStepKind,
    pub done: f64,
    pub of: f64,
    pub within: Option<FinalizeStepWithin>,
}

named! {
    /// What a step of the pass is.
    pub enum FinalizeStepKind {
        Offset = "offset",
        Suggestion = "suggestion",
        Framework = "framework",
        Check = "check",
    }
}

#[derive(Clone)]
pub struct FinalizeStepWithin {
    pub done: f64,
    pub of: f64,
}

/// Where a finalize was refused: on the design as it was, or in a step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FinalizeStage {
    Design,
    Step(FinalizeStepKind),
}

#[derive(Clone)]
pub struct FinalizeResult {
    /// The final copy; the design as given when the pass refused at the start.
    pub design: Arc<Design>,
    pub offset: Option<OffsetFound>,
    /// Set when the offset used isn't the best one measured: the best gained `gain` m³ but adds a check problem, so the next best was used.
    pub passed_over: Option<FinalizeResultPassedOver>,
    /// The suggestions offered for the moved copy; those in `accepted` are in `design`.
    pub suggestions: Vec<HullSuggestion>,
    pub accepted: Vec<String>,
    /// The hull volume measured on the design as given and on the copy, m³ (0 when not measured).
    pub volume: FinalizeResultVolume,
    /// The framework volume before and after, m³.
    pub framework: FinalizeResultFramework,
    /// The check of the copy (of the design as given when refused at the start).
    pub check: CheckResult,
    /// What refuses Finalize; empty when the copy may be written.
    pub refusals: Vec<Problem>,
    /// The step that brought the refusals; null when there are none.
    pub refused_at: Option<FinalizeStage>,
    /// The compressed size near the game's limit (checkDesign's `compressed-size-near-limit`): written, but said.
    pub near_limit: Option<Problem>,
    /// What the pass says besides: why there is no offset or suggestion, the commit's notes.
    pub notes: Vec<String>,
}

#[derive(Clone)]
pub struct FinalizeResultPassedOver {
    pub gain: f64,
}

#[derive(Clone)]
pub struct FinalizeResultVolume {
    pub before: f64,
    pub after: f64,
}

#[derive(Clone)]
pub struct FinalizeResultFramework {
    pub before: f64,
    pub after: f64,
}

#[derive(Default)]
pub struct FinalizeOptions<'a> {
    /// The suggestion ids to add (HullSuggestion.id); one that isn't offered refuses the pass.
    pub accept: Vec<String>,
    /// Notes from the commit before the pass (the api's finalizeCopy), carried into the result.
    pub notes: Vec<String>,
    /// The check every step uses, at the start, for the offset's and suggestions' deltas and at the end (exact: the exact compressed size); checkDesign by default.
    pub check: Option<&'a FullCheckFn<'a>>,
}

/// The offset and the suggestions for a design, as the pass makes them: what volume_suggestions shows.
#[derive(Clone)]
pub struct VolumeSearch {
    pub offset: OffsetSearch,
    /// The design moved by the offset (the design itself when none is used): what the suggestions are for.
    pub moved: Arc<Design>,
    pub suggestions: Vec<HullSuggestion>,
    /// Why there is no offset, and the suggestions' notes.
    pub notes: Vec<String>,
}

/// How far a volume search is: which part, and `done` of `of` in it.
#[derive(Clone)]
pub struct VolumeSearchProgress {
    pub kind: VolumeSearchProgressKind,
    pub done: f64,
    pub of: f64,
}

named! {
    /// A part of a volume search.
    pub enum VolumeSearchProgressKind {
        Offset = "offset",
        Suggestion = "suggestion",
    }
}

#[derive(Default)]
pub struct VolumeSearchOptions<'a> {
    /// The check an offset or a box must add no error or warning to; the quick checkDesign by default.
    pub check: Option<&'a CheckFn<'a>>,
    /// The check's problems for the design itself, when the caller has them already.
    pub before: Option<&'a [Problem]>,
}

/// What refuses Finalize in a check: each problem that blocks it, and each blocking check that couldn't run, as a problem of
/// its own (id `not-checked-<id>`). Volumes over the hull say how to fit them.
pub fn finalize_refusals(check: &CheckResult) -> Vec<Problem> {
    let mut out: Vec<Problem> = check.problems.iter().filter(|p| p.blocks_finalize).cloned().collect();
    out.iter_mut().filter(|p| p.id == "volumes-over-hull").for_each(|p| p.fix = FIT_FIX.to_owned());
    out.extend(check.not_checkable.iter().filter(|n| n.blocks_finalize).map(|n| Problem {
        id: format!("not-checked-{}", n.id),
        severity: Severity::Error,
        blocks_finalize: true,
        source: ProblemSource::Designer,
        shown_by_game: false,
        title: "A check Finalize needs couldn't run.".to_owned(),
        detail: n.reason.clone(),
        fix: "Finalize needs every check that can refuse it.".to_owned(),
        parts: vec![],
        points: None,
        repair: None,
        weight: None,
        far: None,
    }));
    out
}

fn framework(d: &Arc<Design>) -> Result<f64, SohError> {
    Ok(allocations(d)?.iter().find(|a| a.key == VolumeKey::Framework).map_or(0.0, |a| a.m3))
}

fn volume_of(d: &Arc<Design>) -> Result<f64, SohError> {
    Ok(hull_volume(d)?.unwrap_or(0.0))
}

/// What a design keeps of the finalize pass: its quick check, and its last volume search.
#[derive(Default)]
pub struct FinalizeKept {
    check: Mutex<Option<Arc<CheckResult>>>,
    search: Arc<SearchSlot>,
}

/// The place a design has for its kept search.
type SearchSlot = Mutex<Option<KeptSearch>>;

/// A volume search as its design keeps it: `moved` is None when that is the design itself.
#[derive(Clone)]
struct KeptSearch {
    offset: OffsetSearch,
    moved: Option<Arc<Design>>,
    suggestions: Vec<HullSuggestion>,
    notes: Vec<String>,
}

/// The place of the last search kept. Only the last one is, and its design holds it, not this: a search holds the design
/// moved by its offset, a copy as large as the design, and that copy goes when its design does. A design that the undo history
/// keeps alive must not keep one each: a new search lets the last one go.
static LAST_SEARCH: Mutex<Weak<SearchSlot>> = Mutex::new(Weak::new());

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn kept(d: &Design) -> &FinalizeKept {
    &d.memo.get_or_init(Default::default).finalize
}

/// The quick check (check_design with the compressed size estimated), kept with the design, so the pass and a search before
/// it don't check the same design twice.
fn quick_check(d: &Arc<Design>) -> Result<Arc<CheckResult>, SohError> {
    let slot = &kept(d).check;
    if let Some(c) = &*locked(slot) {
        return Ok(c.clone());
    }
    let c = Arc::new(check_design(d, &CheckOptions { exact_compressed: Some(false), ..CheckOptions::default() })?);
    *locked(slot) = Some(c.clone());
    Ok(c)
}

/// Whether the kept search of `d` is still held.
pub fn search_kept(d: &Design) -> bool {
    locked(&kept(d).search).is_some()
}

/// The off-grid offset for `d` (offset_search.rs), then the suggestions for the design moved by it (hull_suggestions.rs). It
/// calls `on_step` with its progress between counts and measures, where the original yields, and stops with the refusal
/// `given::stopped()` when that says false. With the default check the result is kept with the design, and a second search of
/// it takes no step and gives the same result. Depends only on the design.
pub fn volume_search_steps(d: &Arc<Design>, o: &VolumeSearchOptions<'_>, on_step: &mut dyn FnMut(&VolumeSearchProgress) -> bool) -> Result<VolumeSearch, SohError> {
    let own = o.check.is_none();
    if let Some(k) = locked(&kept(d).search).as_ref().filter(|_| own) {
        return Ok(VolumeSearch { offset: k.offset.clone(), moved: k.moved.as_ref().unwrap_or(d).clone(), suggestions: k.suggestions.clone(), notes: k.notes.clone() });
    }
    let quick = |x: &Arc<Design>| Ok(quick_check(x)?.problems.clone());
    let check: &CheckFn<'_> = o.check.unwrap_or(&quick);
    let made = if own && o.before.is_none() { Some(quick(d)?) } else { None };
    let before = o.before.or(made.as_deref());

    let mut notes = vec![];
    let run = offset_steps(d, &SearchOptions { check: Some(check), before, max_counts: None }, &mut |p| {
        on_step(&VolumeSearchProgress { kind: VolumeSearchProgressKind::Offset, done: p.done, of: p.of })
    })?;
    if run.search.found.is_none() {
        notes.extend(run.search.why.clone());
    }
    let moved = run.moved;
    let itself = Arc::ptr_eq(&moved, d);
    let moved_before = run.moved_problems.as_deref().or(before.filter(|_| itself));
    let mut step = |done, of| on_step(&VolumeSearchProgress { kind: VolumeSearchProgressKind::Suggestion, done, of });
    if !step(0.0, 0.0) {
        return Err(stopped());
    }
    let offered = suggestion_steps(&moved, &SuggestOptions { check: Some(check), before: moved_before }, &mut |p| step(p.done, p.of))?;
    notes.extend(offered.notes);
    let out = VolumeSearch { offset: run.search, moved, suggestions: offered.suggestions, notes };
    if own {
        let slot = &kept(d).search;
        let last = std::mem::replace(&mut *locked(&LAST_SEARCH), Arc::downgrade(slot));
        if let Some(last) = last.upgrade().filter(|l| !Arc::ptr_eq(l, slot)) {
            *locked(&last) = None;
        }
        *locked(slot) = Some(KeptSearch { offset: out.offset.clone(), moved: (!itself).then(|| out.moved.clone()), suggestions: out.suggestions.clone(), notes: out.notes.clone() });
    }
    Ok(out)
}

/// volume_search_steps run to its end.
pub fn volume_search(d: &Arc<Design>, o: &VolumeSearchOptions<'_>) -> Result<VolumeSearch, SohError> {
    volume_search_steps(d, o, &mut |_| true)
}

/// The finalize pass on a copy of `d` (already committed). Refuses at the start, giving the design's own check and its
/// refusals, when anything blocks Finalize there (finalize_refusals). Then, a step each: the offset; the suggestions for the
/// moved copy, with the accepted ones added in the order offered, each under the lowest free id; the measured hull volume
/// stored and the volumes fitted to it, so the gain goes into the framework; the whole check with the exact compressed size. A
/// refusal there names the step that brought it, and the copy isn't to be written. Refused outright, after the suggestions, for
/// an accepted id that isn't offered. It calls `on_step` where the original yields, and stops with the refusal
/// `given::stopped()` when that says false. The result depends only on the design and the options.
pub fn finalize_pass(d: &Arc<Design>, o: &FinalizeOptions<'_>, on_step: &mut dyn FnMut(&FinalizeStep) -> bool) -> Result<FinalizeResult, SohError> {
    const OF: f64 = 4.0;
    let accept = &o.accept;
    let mut notes = o.notes.clone();
    let (v_before, f_before) = (volume_of(d)?, framework(d)?);
    let check_with = |x: &Arc<Design>, exact: bool| -> Result<CheckResult, SohError> {
        match o.check {
            Some(check) => check(x, exact),
            None if exact => check_design(x, &CheckOptions { exact_compressed: Some(true), ..CheckOptions::default() }),
            None => Ok((*quick_check(x)?).clone()),
        }
    };
    /// What the pass made, but for the figures `result` reads from it.
    struct Pass {
        design: Arc<Design>,
        offset: Option<OffsetFound>,
        passed_over: Option<FinalizeResultPassedOver>,
        suggestions: Vec<HullSuggestion>,
        accepted: Vec<String>,
        check: CheckResult,
        refusals: Vec<Problem>,
        refused_at: Option<FinalizeStage>,
        notes: Vec<String>,
    }
    let result = |p: Pass| {
        Ok(FinalizeResult {
            volume: FinalizeResultVolume { before: v_before, after: volume_of(&p.design)? },
            framework: FinalizeResultFramework { before: f_before, after: framework(&p.design)? },
            near_limit: p.check.problems.iter().find(|p| p.id == "compressed-size-near-limit").cloned(),
            design: p.design,
            offset: p.offset,
            passed_over: p.passed_over,
            suggestions: p.suggestions,
            accepted: p.accepted,
            check: p.check,
            refusals: p.refusals,
            refused_at: p.refused_at,
            notes: p.notes,
        })
    };
    let start = check_with(d, false)?;
    let first = finalize_refusals(&start);
    if !first.is_empty() {
        let refused_at = Some(FinalizeStage::Design);
        return result(Pass { design: d.clone(), offset: None, passed_over: None, suggestions: vec![], accepted: vec![], check: start, refusals: first, refused_at, notes });
    }
    let mut step = |kind: FinalizeStepKind, done: f64, within: Option<FinalizeStepWithin>| on_step(&FinalizeStep { kind, done, of: OF, within });
    let go = |yes: bool| if yes { Ok(()) } else { Err(stopped()) };

    go(step(FinalizeStepKind::Offset, 0.0, None))?;
    // The offset, then the suggestions for the moved copy: kept with this design when the check is the default, so a
    // volume_suggestions before the pass isn't searched again.
    let mut in_suggestions = false;
    let problems = |x: &Arc<Design>| Ok(check_with(x, false)?.problems);
    let searching = VolumeSearchOptions { check: o.check.is_some().then_some(&problems as &CheckFn<'_>), before: Some(&start.problems) };
    let found = volume_search_steps(d, &searching, &mut |p| {
        let within = Some(FinalizeStepWithin { done: p.done, of: p.of });
        match p.kind {
            VolumeSearchProgressKind::Offset => step(FinalizeStepKind::Offset, 0.0, within),
            VolumeSearchProgressKind::Suggestion if in_suggestions => step(FinalizeStepKind::Suggestion, 1.0, within),
            VolumeSearchProgressKind::Suggestion => {
                in_suggestions = true;
                step(FinalizeStepKind::Suggestion, 1.0, None)
            }
        }
    })?;
    if !in_suggestions {
        go(step(FinalizeStepKind::Suggestion, 1.0, None))?;
    }
    let VolumeSearch { offset: search, moved, suggestions, notes: said } = found;
    notes.extend(said);
    let ids: HashSet<&str> = suggestions.iter().map(|s| &s.id[..]).collect();
    let unknown: Vec<String> = accept.iter().filter(|a| !ids.contains(&a[..])).map(|a| quoted(Some(&Value::Str(a.clone())))).collect();
    if !unknown.is_empty() {
        let have = if suggestions.is_empty() {
            "None is offered now.".to_owned()
        } else {
            format!("Offered now: {}.", suggestions.iter().map(|s| &s.id[..]).collect::<Vec<_>>().join(", "))
        };
        let isnt = if unknown.len() == 1 { "isn't" } else { "aren't" };
        return Err(SohError::new(format!("can't finalize: {} {isnt} offered for this design. {have} {NOTHING}", unknown.join(", "))));
    }
    // In the order offered: cores, largest first, then stacked boxes.
    let mut accepted = vec![];
    let mut with_boxes = moved.clone();
    for s in suggestions.iter().filter(|s| accept.contains(&s.id)) {
        let part = Part { id: free_part_id(&with_boxes), ..s.part.with_body(s.part.body.clone()) };
        with_boxes = add_part(&with_boxes, &Arc::new(part))?.0;
        accepted.push(s.id.clone());
    }

    go(step(FinalizeStepKind::Framework, 2.0, None))?;
    let fitted = match fit_volumes(&with_boxes) {
        Ok((fitted, _)) => fitted,
        Err(e) => {
            notes.push(format!("The volumes weren't fitted to the hull: {}", e.message));
            with_boxes.clone()
        }
    };
    let last = store_hull_volume(&fitted)?;

    go(step(FinalizeStepKind::Check, 3.0, None))?;
    let check = check_with(&last, true)?;
    let refusals = finalize_refusals(&check);
    let v_after = volume_of(&last)?;
    let gain = v_after - v_before;
    if gain > 0.0 {
        let n = format_game_number;
        notes.push(format!("The hull volume went from {} to {} {M3}; the framework took the {} {M3}.", n(v_before), n(v_after), n(gain)));
    }
    let passed_over = passed_over_by(&search);
    let mut refused_at = None;
    if !refusals.is_empty() {
        // Which step brought it: the first of the copy's stages whose quick check already refuses.
        let stages = [(FinalizeStepKind::Offset, &moved), (FinalizeStepKind::Suggestion, &with_boxes), (FinalizeStepKind::Framework, &last)];
        let mut at = FinalizeStepKind::Check;
        for (stage, x) in stages {
            if !Arc::ptr_eq(x, d) && finalize_refusals(&check_with(x, false)?).iter().any(|p| refusals.iter().any(|r| r.id == p.id)) {
                at = stage;
                break;
            }
        }
        refused_at = Some(FinalizeStage::Step(at));
    }
    result(Pass { design: last, offset: search.found, passed_over, suggestions, accepted, check, refusals, refused_at, notes })
}

/// What the offset used passed over: the most any offset measured gained that adds a check problem, when an offset is used
/// and that gain is more than its own. None when none is used (the search's `why` says so), or the next best gains the same.
pub fn passed_over_by(search: &OffsetSearch) -> Option<FinalizeResultPassedOver> {
    let used = search.found.as_ref()?.gain;
    let skipped = search.measured.iter().filter(|x| !x.passed && x.gain >= MIN_OFFSET_GAIN_M3 && x.gain > used).fold(0.0, |m, x| js_max(m, x.gain));
    (skipped > 0.0).then_some(FinalizeResultPassedOver { gain: skipped })
}

/// The offset's move in metres, to 3 places, for a note: "0.067, -0.024, 0.010 m".
pub fn offset_words(t: &Vec3) -> String {
    format!("{} m", t.map(|v| to_fixed(v / FEET_PER_METER, 3)).join(", "))
}
