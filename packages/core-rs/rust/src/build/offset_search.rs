// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The off-grid offset of the finalize pass (build/offset-search.ts): the move, under a metre on each axis, that gives the
//! hulls the most of the game's whole-metre grid corners. HullVolumeVoxels samples every hull on one fixed lattice of whole
//! metres (OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:9920-9943), so moving the design moves its shape over
//! that lattice, and a hull whose faces lie on whole metres loses a layer of corners on each side.
//!
//! The count changes only at events (geometry/volume.rs grid_events): where a grid plane meets a pixel edge of a hull's
//! silhouette, one of its extent planes, or a rounding tie of its grid. Between them it is constant, so one offset in each
//! interval, its midpoint, stands for the whole interval. All combinations are counted when there are at most
//! MAX_OFFSET_COUNTS; else coordinate descent over the midpoints. The count is the fast score; what is used is measured on
//! the really moved design (hull_volume_parts) and checked.

use crate::checks::delta::check_delta;
use crate::checks::index::{check_design, CheckOptions};
use crate::checks::problem::{Problem, Severity};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::units::FEET_PER_METER;
use crate::geometry::volume::{grid_count_at, grid_events, hull_volume_parts, new_grid_pieces};
use crate::given::stopped;
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::JsMap;
use crate::model::commands::transform_design;
use crate::model::mat4::translation;
use crate::model::old_plan::compact_old_plan;
use crate::planned::Makers;
use crate::vec3::{add, length_hypot, Vec3};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

const VS: f64 = FEET_PER_METER;

/// The most grid counts one search makes.
pub const MAX_OFFSET_COUNTS: f64 = 1024.0;
/// How many of the best offsets by the fast count are measured on the moved design.
pub const OFFSETS_MEASURED: usize = 5;
/// Intervals narrower than this, in feet (0.1 mm), are left out while wider ones remain. Even at the floor, a cell's
/// midpoint sits about 1.6e-4 ft from the nearest event, some 10^10 float steps of the coordinates, and the final copy
/// stores the moved vertices as the doubles the game reads, so float noise can't move a corner across it. A wider floor
/// would drop real gains: narrow cells win on ordinary ships. The floor keeps out only the sub-micrometre slivers where two
/// events nearly meet.
pub const OFFSET_FLOOR_FT: f64 = VS / 10_000.0;
/// How many grid counts go between two progress steps.
pub const COUNTS_PER_STEP: usize = 32;
/// How many values of each axis, the best seen, are counted in every combination once the descent settles.
pub const TOP_PER_AXIS: usize = 6;

/// A check of a design, given by the caller: its problems.
pub type CheckFn<'a> = dyn Fn(&Arc<Design>) -> Result<Vec<Problem>, SohError> + 'a;

/// The least gain, in m³, for an offset to be used.
pub const MIN_OFFSET_GAIN_M3: f64 = 1.0;

/// The offset used: feet on each axis, and the hull volume it gains, in m³, measured on the moved design.
#[derive(Clone)]
pub struct OffsetFound {
    pub offset_ft: Vec3,
    pub gain: f64,
}

#[derive(Clone)]
pub struct OffsetSearch {
    /// The offset to use, or null: none gains, the search didn't run (`why`), or every gaining one adds a problem.
    pub found: Option<OffsetFound>,
    /// How many grid counts the search made (gridCountAt), at most MAX_OFFSET_COUNTS.
    pub counts: f64,
    /// The most grid corners any offset counted gave (the count with no move when none gives more).
    pub best: f64,
    /// The best offsets by the fast count, at most OFFSETS_MEASURED, each with what the moved design measured.
    pub measured: Vec<OffsetSearchMeasured>,
    /// Why no offset is used, in a sentence; null when one is.
    pub why: Option<String>,
}

#[derive(Clone)]
pub struct OffsetSearchMeasured {
    pub offset_ft: Vec3,
    pub count: f64,
    pub width: f64,
    pub gain: f64,
    pub passed: bool,
}

/// One interval of an axis: its midpoint as a move in feet, within half a metre either way, and its width in feet.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct AxisCandidate {
    pub at: f64,
    pub width: f64,
}

/// An offset the search counted: where, the grid corners there, and the narrowest of its three intervals.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct OffsetCount {
    pub offset_ft: Vec3,
    pub count: f64,
    pub width: f64,
}

#[derive(Default)]
pub struct SearchOptions<'a> {
    /// The check an offset must add no error or warning to; checkDesign's problems by default (tests give their own).
    pub check: Option<&'a CheckFn<'a>>,
    /// The check's problems for `d` itself, when the caller has them already: not checked again.
    pub before: Option<&'a [Problem]>,
    /// The most grid counts to make; MAX_OFFSET_COUNTS by default.
    pub max_counts: Option<f64>,
}

/// How far the search is.
#[derive(Clone)]
pub struct OffsetProgress {
    pub done: f64,
    pub of: f64,
}

/// The search, and the design it moved: the one to go on with (`d` itself when no offset is used) and its check's problems, when made.
#[derive(Clone)]
pub struct OffsetRun {
    pub search: OffsetSearch,
    pub moved: Arc<Design>,
    pub moved_problems: Option<Vec<Problem>>,
}

fn by_number(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

/// An offset in (-VS/2, VS/2]: the same lattice position as `v`, by the smallest move.
fn centred(v: f64) -> f64 {
    let w = ((v % VS) + VS) % VS;
    if w > VS / 2.0 { w - VS } else { w }
}

/// The intervals between an axis's events, as grid_events gives them (sorted, in [0, VS)), on the circle of one metre: each
/// one's midpoint and width. Those under OFFSET_FLOOR_FT are left out unless none is wider. In order of preference: the
/// widest first, then the smallest move. With no events, one interval: no move.
pub fn axis_candidates(events: &[f64]) -> Vec<AxisCandidate> {
    if events.is_empty() {
        return vec![AxisCandidate { at: 0.0, width: VS }];
    }
    let next = events[1..].iter().copied().chain([events[0] + VS]);
    let mut all: Vec<AxisCandidate> = events
        .iter()
        .zip(next)
        .map(|(e, next)| {
            let width = next - e;
            AxisCandidate { at: centred(e + width / 2.0), width }
        })
        .collect();
    if all.iter().any(|c| c.width >= OFFSET_FLOOR_FT) {
        all.retain(|c| c.width >= OFFSET_FLOOR_FT);
    }
    all.sort_by(preferred);
    all
}

fn preferred(a: &AxisCandidate, b: &AxisCandidate) -> Ordering {
    by_number(b.width, a.width).then_with(|| by_number(a.at.abs(), b.at.abs())).then_with(|| by_number(a.at, b.at))
}

/// Better first: more corners, then the smaller move, then the wider cell, then the lower offset (for a fixed order).
fn better(a: &OffsetCount, b: &OffsetCount) -> Ordering {
    by_number(b.count, a.count)
        .then_with(|| by_number(length_hypot(&a.offset_ft), length_hypot(&b.offset_ft)))
        .then_with(|| by_number(b.width, a.width))
        .then_with(|| (0..3).fold(Ordering::Equal, |o, k| o.then(by_number(a.offset_ft[k], b.offset_ft[k]))))
}

/// The design moved by `t` feet, or None when a part can't be moved.
pub fn moved_by(d: &Arc<Design>, t: &Vec3) -> Option<Arc<Design>> {
    transform_design(d, &translation(t)).ok().map(|r| r.0)
}

/// A check's problems with their points moved by `t`: a moved design's problems, as the unmoved one would have them.
pub fn shift_problems(problems: &[Problem], t: &Vec3) -> Vec<Problem> {
    let moved = |p: &Problem| Problem { points: p.points.as_ref().map(|l| l.iter().map(|v| add(v, t)).collect()), ..p.clone() };
    problems.iter().map(moved).collect()
}

/// The errors and warnings in `after` that `before` hasn't (check_delta's added).
pub fn new_trouble(before: &[Problem], after: &[Problem]) -> Vec<Problem> {
    let mut added = check_delta(before, after).added;
    added.retain(|p| matches!(p.severity, Severity::Error | Severity::Warning));
    added
}

/// The off-grid offset for `d`. Runs only when the grid corners are strictly the least of HullVolume's three estimates
/// (else moving can't raise the volume) and never on a compact Old Plan, whose volume is the plan's. The fast count,
/// grid_count_at, is made at the midpoint of each event interval: on every combination of the three axes' intervals when
/// there are at most MAX_OFFSET_COUNTS, else by coordinate descent within that budget. Ties go to the smaller move, then the
/// wider interval. The best OFFSETS_MEASURED that beat the count now are then measured with hull_volume_parts on the moved
/// design, and checked in the order of what they measured, most first: the first that gains at least MIN_OFFSET_GAIN_M3 and
/// adds no error or warning to the check is used. Depends only on the design.
pub fn search_offset(d: &Arc<Design>, o: &SearchOptions<'_>) -> Result<OffsetSearch, SohError> {
    Ok(offset_steps(d, o, &mut |_| true)?.search)
}

/// The counts of one search, each made once and kept in the order made, within the budget.
struct Counts<'a> {
    count: &'a mut dyn FnMut(&Vec3) -> Result<f64, SohError>,
    /// Called after each count the search asks for; it refuses to stop the work.
    tick: &'a mut dyn FnMut(f64) -> Result<(), SohError>,
    counted: JsMap<[u64; 3], OffsetCount>,
    base: f64,
    budget: f64,
    made: f64,
}

/// A number as a key: 0 and -0 are one.
fn key(x: f64) -> u64 {
    (x + 0.0).to_bits()
}

impl Counts<'_> {
    /// Counts the offset, once each; None when the budget is spent and it wasn't counted before.
    fn at(&mut self, t: Vec3, width: f64) -> Result<Option<OffsetCount>, SohError> {
        let k = t.map(key);
        if let Some(hit) = self.counted.get(&k) {
            return Ok(Some(*hit));
        }
        let zero = t == [0.0; 3];
        if !zero && self.made >= self.budget {
            return Ok(None);
        }
        if !zero {
            self.made += 1.0;
        }
        let c = OffsetCount { offset_ft: t, count: if zero { self.base } else { (self.count)(&t)? }, width };
        self.counted.set(k, c);
        Ok(Some(c))
    }

    fn tick(&mut self) -> Result<(), SohError> {
        (self.tick)(self.made)
    }
}

fn least(w: [f64; 3]) -> f64 {
    js_min(js_min(w[0], w[1]), w[2])
}

/// search_offset as steps: it calls `on_step` with its progress between grid counts and between measures, where the
/// original yields, and stops with the refusal `given::stopped()` when that says false. The hull pieces the counts keep for
/// `d` live in the search's own frame, so they go before the measures begin.
pub fn offset_steps(d: &Arc<Design>, o: &SearchOptions<'_>, on_step: &mut dyn FnMut(&OffsetProgress) -> bool) -> Result<OffsetRun, SohError> {
    let budget = o.max_counts.unwrap_or(MAX_OFFSET_COUNTS);
    let none = |why: &str, counts: f64, best: f64, measured: Vec<OffsetSearchMeasured>| {
        Ok(OffsetRun { search: OffsetSearch { found: None, counts, best, measured, why: Some(why.to_owned()) }, moved: d.clone(), moved_problems: None })
    };
    if compact_old_plan(d)?.is_some() {
        return none("The design holds a compact Old Plan, whose own volume is its hull volume, so moving it gains nothing.", 0.0, 0.0, vec![]);
    }
    let parts = hull_volume_parts(d)?;
    let Some(volume) = parts.volume else {
        return none("The hull volume isn't measured: a hull reaches past the game's size limit.", 0.0, 0.0, vec![]);
    };
    if !(parts.voxels < parts.box_ && parts.voxels < parts.silhouettes) {
        let by = if parts.silhouettes <= parts.box_ { "the summed outlines of the hulls" } else { "the box round the hulls" };
        return none(&format!("The hull volume is set by {by}, not by the grid points, so an offset can't raise it."), 0.0, parts.voxels, vec![]);
    }
    let of = budget + 2.0 * OFFSETS_MEASURED as f64;
    let mut step = |done: f64| if on_step(&OffsetProgress { done, of }) { Ok(()) } else { Err(stopped()) };
    let (all, made) = {
        let cands: Vec<Vec<AxisCandidate>> = grid_events(d)?.iter().map(|e| axis_candidates(e)).collect();
        let mut held = new_grid_pieces();
        let mut since = 0;
        let mut c = Counts {
            count: &mut |t| grid_count_at(d, t, &mut held),
            tick: &mut |made| {
                since += 1;
                if since % COUNTS_PER_STEP == 0 { step(made) } else { Ok(()) }
            },
            counted: JsMap::new(),
            base: parts.voxels,
            budget,
            made: 0.0,
        };
        if cands[0].len() as f64 * cands[1].len() as f64 * cands[2].len() as f64 <= budget {
            for x in &cands[0] {
                for y in &cands[1] {
                    for z in &cands[2] {
                        c.at([x.at, y.at, z.at], least([x.width, y.width, z.width]))?;
                        c.tick()?;
                    }
                }
            }
        } else {
            Descent::new(&cands, &mut c).run()?;
        }
        (c.counted.values().copied().collect::<Vec<_>>(), c.made)
    };
    let best = all.iter().fold(parts.voxels, |m, c| js_max(m, c.count));
    let mut ranked: Vec<OffsetCount> = all.into_iter().filter(|c| c.count > parts.voxels).collect();
    ranked.sort_by(better);
    ranked.truncate(OFFSETS_MEASURED);
    if ranked.is_empty() {
        return none("No offset under a meter gives the hulls more grid points.", made, best, vec![]);
    }
    // Measured on the really moved design, then checked most gain first (the fast count can be a few corners out).
    struct Move {
        c: OffsetCount,
        m: Arc<Design>,
        gain: f64,
    }
    let mut moves: Vec<Move> = vec![];
    for (i, c) in ranked.into_iter().enumerate() {
        step(budget + i as f64)?;
        let Some(m) = moved_by(d, &c.offset_ft) else {
            return none("A part of the design can't be moved, so the off-grid offset was left out.", made, best, vec![]);
        };
        let gain = hull_volume_parts(&m)?.volume.unwrap_or(0.0) - volume;
        moves.push(Move { c, m, gain });
    }
    let mut order: Vec<usize> = (0..moves.len()).collect();
    order.sort_by(|a, b| by_number(moves[*b].gain, moves[*a].gain));
    let own = |x: &Arc<Design>| Ok(check_design(x, &CheckOptions::default())?.problems);
    let check: &CheckFn<'_> = o.check.unwrap_or(&own);
    let mut before: Option<Vec<Problem>> = None;
    let mut used: Option<(usize, Vec<Problem>)> = None;
    for (j, i) in order.into_iter().enumerate() {
        let x = &moves[i];
        if x.gain < MIN_OFFSET_GAIN_M3 {
            break;
        }
        step(budget + OFFSETS_MEASURED as f64 + j as f64)?;
        if o.before.is_none() && before.is_none() {
            before = Some(check(d)?);
        }
        let problems = check(&x.m)?;
        let was = o.before.or(before.as_deref()).unwrap_or(&[]);
        if new_trouble(was, &shift_problems(&problems, &x.c.offset_ft.map(|v| -v))).is_empty() {
            used = Some((i, problems));
            break;
        }
    }
    let passed = used.as_ref().map(|u| u.0);
    let measured: Vec<_> =
        moves.iter().enumerate().map(|(i, x)| OffsetSearchMeasured { offset_ft: x.c.offset_ft, count: x.c.count, width: x.c.width, gain: x.gain, passed: passed == Some(i) }).collect();
    if let Some((i, problems)) = used {
        let u = moves.swap_remove(i);
        let found = Some(OffsetFound { offset_ft: u.c.offset_ft, gain: u.gain });
        return Ok(OffsetRun { search: OffsetSearch { found, counts: made, best, measured, why: None }, moved: u.m, moved_problems: Some(problems) });
    }
    let gains = measured.iter().any(|x| x.gain >= MIN_OFFSET_GAIN_M3);
    none(if gains { "Every offset that gains volume adds a check problem, so none was used." } else { "The offsets the grid count favored gain no volume once the design is really moved." }, made, best, measured)
}

/// Coordinate descent over the axes' candidates, until the budget is spent or it has settled twice. It follows one fixed
/// order whatever the budget, so a larger budget counts everything a smaller one does and then more: more counts never find
/// less.
/// - Round 1, coarse to fine: at each level of axis_batches, the three axes in turn, each candidate counted with the other
///   two axes at the best so far. After it every candidate of every axis has been counted once.
/// - Then rounds of every candidate of each axis again at the best so far, until a round finds nothing better: a point no
///   single-axis move improves.
/// - Then, as descent can settle on a point that moving two axes at once would beat, every combination of the TOP_PER_AXIS
///   values of each axis with the most corners seen, and rounds again from the best.
///
/// A count replaces the best so far only when it is better by `better`.
struct Descent<'a, 'c> {
    cands: &'a [Vec<AxisCandidate>],
    counts: &'a mut Counts<'c>,
    cur: OffsetCount,
    widths: [f64; 3],
    /// How often `cur` was replaced.
    replaced: usize,
    /// Per axis, each value's most corners seen with it.
    seen: [HashMap<u64, f64>; 3],
}

impl<'a, 'c> Descent<'a, 'c> {
    fn new(cands: &'a [Vec<AxisCandidate>], counts: &'a mut Counts<'c>) -> Self {
        let cur = OffsetCount { offset_ft: [0.0; 3], count: counts.base, width: VS };
        Descent { cands, counts, cur, widths: [VS; 3], replaced: 0, seen: Default::default() }
    }

    /// Counts `t`; false once the budget is spent.
    fn try_at(&mut self, t: Vec3, w: [f64; 3]) -> Result<bool, SohError> {
        let Some(got) = self.counts.at(t, least(w))? else { return Ok(false) };
        for (seen, x) in self.seen.iter_mut().zip(t) {
            let most = seen.entry(key(x)).or_insert(0.0);
            *most = js_max(*most, got.count);
        }
        if better(&got, &self.cur).is_lt() {
            self.cur = got;
            self.widths = w;
            self.replaced += 1;
        }
        self.counts.tick()?;
        Ok(true)
    }

    fn try_on(&mut self, a: usize, c: &AxisCandidate) -> Result<bool, SohError> {
        let (mut t, mut w) = (self.cur.offset_ft, self.widths);
        t[a] = c.at;
        w[a] = c.width;
        self.try_at(t, w)
    }

    /// Rounds until one finds nothing better; false when the budget runs out first.
    fn settle(&mut self) -> Result<bool, SohError> {
        let cands = self.cands;
        loop {
            let was = self.replaced;
            for (a, list) in cands.iter().enumerate() {
                for c in list {
                    if !self.try_on(a, c)? {
                        return Ok(false);
                    }
                }
            }
            if self.replaced == was {
                return Ok(true);
            }
        }
    }

    fn run(mut self) -> Result<(), SohError> {
        let batches: Vec<_> = self.cands.iter().map(|c| axis_batches(c)).collect();
        for l in 0..batches.iter().map(Vec::len).max().unwrap_or(0) {
            for (a, b) in batches.iter().enumerate() {
                for c in b.get(l).into_iter().flatten() {
                    if !self.try_on(a, c)? {
                        return Ok(());
                    }
                }
            }
        }
        if !self.settle()? {
            return Ok(());
        }
        let top: Vec<Vec<AxisCandidate>> = self
            .cands
            .iter()
            .zip(&self.seen)
            .map(|(list, seen)| {
                let mut l: Vec<_> = list.iter().filter_map(|c| seen.get(&key(c.at)).map(|n| (*n, *c))).collect();
                l.sort_by(|x, y| by_number(y.0, x.0).then_with(|| preferred(&x.1, &y.1)));
                l.into_iter().take(TOP_PER_AXIS).map(|x| x.1).collect()
            })
            .collect();
        for x in &top[0] {
            for y in &top[1] {
                for z in &top[2] {
                    if !self.try_at([x.at, y.at, z.at], [x.width, y.width, z.width])? {
                        return Ok(());
                    }
                }
            }
        }
        self.settle().map(drop)
    }
}

/// An axis's candidates in batches, coarse to fine: batch L holds, for each of 4 * 2^L equal stretches of the metre, the
/// most preferred candidate there (axis_candidates' order) not in an earlier batch, in that order. Every candidate is in
/// exactly one batch.
pub fn axis_batches(cands: &[AxisCandidate]) -> Vec<Vec<AxisCandidate>> {
    let mut left: Vec<AxisCandidate> = cands.to_vec();
    let mut out = vec![];
    let mut bins = 4.0;
    while !left.is_empty() {
        if bins > 1_099_511_627_776.0 {
            // Candidates closer than any stretch can part (none should be): the rest together, in preferred order.
            out.push(left);
            break;
        }
        // The candidates are in preferred order: the first of a stretch is the best.
        let mut taken = std::collections::HashSet::new();
        let (mut batch, rest): (Vec<_>, Vec<_>) = left.into_iter().partition(|c| taken.insert(key(js_min(bins - 1.0, ((c.at + VS / 2.0) / VS * bins).floor()))));
        batch.sort_by(preferred);
        out.push(batch);
        left = rest;
        bins *= 2.0;
    }
    out
}
