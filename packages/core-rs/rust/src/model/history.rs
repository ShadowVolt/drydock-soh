// SPDX-License-Identifier: MIT
//! Undo: what a step holds, and how the document moves through them (data-layout.md, section 4). Only this file knows a
//! step's form; everyone else sees whole states.
//!
//! A step holds parts, not designs: the runs of parts it took out and put in, both sides whole. An older one holds only what
//! the side that isn't shown has of its own (packed.rs); `tidy` packs it. The steps' geometry is counted allocation by
//! allocation, and capped.
//!
//! Nothing here can be changed from outside once it is made: a `Step`'s fields are private, and the only thing done to
//! every step alike is a new companion in each state (`in_every_state`).

use crate::companion::{Companion, SurfaceEntry};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::model::change::{ChangeEvent, Who};
use crate::model::edit::State;
use crate::model::packed::{beyond, diff, over_step, pack, turn, DesignStep, PartsStep, Side, Table};
use crate::rev::Rev;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

/// The most steps the history holds.
pub const MAX_HISTORY: usize = 200;
/// The most paint pixels it holds, each tile counted once: past it the oldest steps go.
pub const MAX_HISTORY_PIXELS: u64 = 512 * 1024 * 1024;
/// The most geometry the undo steps below the newest hold. The newest is never weighed nor dropped.
pub const MAX_HISTORY_GEOMETRY: u64 = 512 * 1024 * 1024;
/// The recent states kept whole beside the one shown before: how many, and how much they may add.
const RECENT: usize = 3;
const RECENT_BYTES: u64 = 64 * 1024 * 1024;
/// The newest full steps stay full: this many, while they brought no more than so many bytes between them.
const FULL_STEPS: usize = 8;
const FULL_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy)]
pub struct Limits {
    pub steps: usize,
    pub geometry: u64,
    pub pixels: u64,
    /// What the recent states may add to the one shown before.
    pub recent: u64,
    /// How many of the newest steps stay whole, and how much they may have brought.
    pub full_steps: usize,
    pub full_bytes: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { steps: MAX_HISTORY, geometry: MAX_HISTORY_GEOMETRY, pixels: MAX_HISTORY_PIXELS, recent: RECENT_BYTES, full_steps: FULL_STEPS, full_bytes: FULL_BYTES }
    }
}

pub struct Step {
    label: Arc<str>,
    who: Who,
    /// None: the design is the same object on both sides.
    design: Option<DesignStep>,
    companion: [Arc<Companion>; 2],
    change: Arc<ChangeEvent>,
    /// The bytes of the paint tiles the companion after has and the one before doesn't, at most. Worked out again when
    /// either side becomes another, or the paint cap would see too little.
    new_pixels: u64,
    /// The bytes it brought into the table; None: not counted yet.
    added: Option<u64>,
}

impl Step {
    pub fn label(&self) -> &Arc<str> {
        &self.label
    }

    pub fn change(&self) -> &Arc<ChangeEvent> {
        &self.change
    }

    pub fn who(&self) -> Who {
        self.who
    }

    fn between(before: &State, after: &State, made: StepMade) -> Step {
        let design = (before.design().rev != after.design().rev).then(|| diff(before.design(), after.design()));
        Step { label: made.label, who: made.who, design, companion: [before.companion().clone(), after.companion().clone()], change: made.change, new_pixels: made.new_pixels, added: None }
    }

    fn made(&self) -> StepMade {
        StepMade { label: self.label.clone(), who: self.who, change: self.change.clone(), new_pixels: self.new_pixels }
    }

    fn count_pixels(&mut self) {
        self.new_pixels = pixels_added(self.companion[0].surface.as_deref(), self.companion[1].surface.as_deref());
    }

    /// The design's number on a side; None when it is the same on both.
    fn design_rev(&self, side: Side) -> Option<Rev> {
        self.design.as_ref().map(|d| d.design[side as usize])
    }
}

/// What a step keeps beside its two states.
pub struct StepMade {
    pub label: Arc<str>,
    pub who: Who,
    pub change: Arc<ChangeEvent>,
    pub new_pixels: u64,
}

// ------------------------------------------------------------------ paint

/// The bytes of the tiles `after` holds that aren't at the same place of the same file in `before`.
pub fn pixels_added(before: Option<&SurfaceEntry>, after: Option<&SurfaceEntry>) -> u64 {
    let Some(after) = after.and_then(|s| s.pixels.as_ref()) else { return 0 };
    let before = before.and_then(|s| s.pixels.as_ref());
    if before.is_some_and(|b| Arc::ptr_eq(b, after)) {
        return 0;
    }
    let mut n = 0;
    for (file, r) in after.iter() {
        let was = before.and_then(|b| b.get(file));
        if was.is_some_and(|w| Arc::ptr_eq(w, r)) {
            continue;
        }
        for (i, t) in r.tiles.iter().enumerate() {
            let Some(t) = t else { continue };
            let same = was.and_then(|w| w.tiles.get(i)?.as_ref()).is_some_and(|w| Arc::ptr_eq(w, t));
            if !same {
                n += t.px.len() as u64;
            }
        }
    }
    n
}

// ------------------------------------------------------------------ the history

/// What a call of `tidy` did: how many of the oldest states it let go, and whether to call again.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Tidied {
    pub dropped: u32,
    pub more: bool,
}

/// A state the history holds, as a host sees it without the design being made.
pub struct HistoryState {
    /// The design's number: equal ones are the same design.
    pub design: Rev,
    pub companion: Arc<Companion>,
    /// The step that led to it; None for the oldest.
    pub label: Option<Arc<str>>,
    pub who: Option<Who>,
}

/// The state shown, and the way there and back.
pub struct History {
    shown: State,
    undo: VecDeque<Step>,
    redo: Vec<Step>,
    /// The redo steps the newest undo step cleared when it was made, so taking it back gives them back; None when it
    /// cleared none.
    cleared: Option<Vec<Step>>,
    /// The designs shown before, newest first: their memos come back with them.
    recent: VecDeque<Arc<Design>>,
    table: Table,
    /// Steps that fell off, still to be freed.
    gone: Vec<Step>,
    due: bool,
    limits: Limits,
}

impl History {
    pub fn new(shown: State, limits: Limits) -> History {
        History { shown, undo: VecDeque::new(), redo: vec![], cleared: None, recent: VecDeque::new(), table: Table::default(), gone: vec![], due: false, limits }
    }

    pub fn shown(&self) -> &State {
        &self.shown
    }

    pub fn last(&self) -> Option<&Step> {
        self.undo.back()
    }

    pub fn next(&self) -> Option<&Step> {
        self.redo.last()
    }

    fn show(&mut self, s: State) {
        let was = std::mem::replace(&mut self.shown, s);
        if was.design().rev != self.shown.design().rev {
            let now = self.shown.design().rev;
            self.recent.retain(|r| r.rev != was.design().rev && r.rev != now);
            self.recent.push_front(was.design().clone());
            self.recent.truncate(RECENT);
        }
        self.due = true;
    }

    /// The state on a side of a step, from the one on its other side: one of the recent ones when it is there.
    fn across(&self, s: &Step, from: &Arc<Design>, to: Side) -> State {
        let design = match (&s.design, s.design_rev(to)) {
            (Some(d), Some(rev)) => self.recent.iter().chain([self.shown.design()]).find(|d| d.rev == rev).cloned().unwrap_or_else(|| over_step(d, from, to)),
            _ => from.clone(),
        };
        State::new(design, s.companion[to as usize].clone())
    }

    /// The state before the newest step.
    pub fn before_last(&self) -> Option<State> {
        self.last().map(|s| self.across(s, self.shown.design(), Side::Before))
    }

    /// The state the next redo leads to.
    pub fn after_next(&self) -> Option<State> {
        self.next().map(|s| self.across(s, self.shown.design(), Side::After))
    }

    fn uncount(&mut self, s: &mut Step) {
        if let (Some(_), Some(d)) = (s.added.take(), &s.design) {
            self.table.take(d);
        }
    }

    fn pop(&mut self) -> Option<Step> {
        let mut s = self.undo.pop_back()?;
        self.uncount(&mut s);
        Some(s)
    }

    /// Adds a step from the state shown to `after`, and shows that. The undone steps wait behind it, for a take back.
    pub fn push(&mut self, after: State, made: StepMade) {
        self.tidy_all();
        let step = Step::between(&self.shown, &after, made);
        self.undo.push_back(step);
        self.cleared = (!self.redo.is_empty()).then(|| std::mem::take(&mut self.redo));
        self.show(after);
        self.trim();
    }

    /// Puts another step in the newest one's place, from the same state before it to `after`.
    pub fn replace_last(&mut self, before: &State, after: State, made: StepMade) {
        self.pop();
        self.undo.push_back(Step::between(before, &after, made));
        self.show(after);
        self.trim();
    }

    /// Puts another state in the shown one's place: the step that led here ends in it, and the next redo starts from it.
    /// `last` and `next` are the changes those two steps are now.
    pub fn settle(&mut self, now: State, last: Option<ChangeEvent>, next: Option<ChangeEvent>) {
        let (before, after) = (self.before_last(), self.after_next());
        if let (Some(before), Some(change), Some(old)) = (before, last, self.pop()) {
            let mut step = Step::between(&before, &now, StepMade { change: Arc::new(change), ..old.made() });
            step.count_pixels();
            self.undo.push_back(step);
        }
        if let (Some(after), Some(change), Some(old)) = (after, next, self.redo.pop()) {
            let mut step = Step::between(&now, &after, StepMade { change: Arc::new(change), ..old.made() });
            step.count_pixels();
            self.redo.push(step);
        }
        self.show(now);
    }

    /// Goes back a step; gives it. It waits for a redo.
    pub fn back(&mut self) -> Option<&Step> {
        let to = self.before_last()?;
        let mut step = self.pop()?;
        if let Some(d) = &mut step.design {
            turn(d, self.shown.design(), Side::Before);
        }
        self.cleared = None;
        self.redo.push(step);
        self.show(to);
        self.redo.last()
    }

    /// Goes forward a step; gives it.
    pub fn forward(&mut self) -> Option<&Step> {
        let to = self.after_next()?;
        let mut step = self.redo.pop()?;
        if let Some(d) = &mut step.design {
            turn(d, self.shown.design(), Side::After);
        }
        self.undo.push_back(step);
        self.show(to);
        self.undo.back()
    }

    /// Goes back a step as if it had never been made: the redo it cleared is back. Gives what it said.
    pub fn take_back(&mut self) -> Option<Arc<ChangeEvent>> {
        let to = self.before_last()?;
        let step = self.pop()?;
        self.redo = self.cleared.take().unwrap_or_default();
        self.show(to);
        Some(step.change)
    }

    /// Lets the oldest steps go: those past the most the history holds, and those that hold paint past its cap. The newest
    /// stays whatever it takes. When any goes, the steps it had cleared go too: their pixels must not stay alive outside.
    fn trim(&mut self) {
        let mut drop = self.undo.len().saturating_sub(self.limits.steps);
        drop = drop.max(self.past_pixels());
        if drop > 0 {
            self.gone.extend(self.undo.drain(..drop));
            self.cleared = None;
        }
    }

    /// How many of the oldest steps hold paint past the cap. What the steps added is summed first, which is never less than
    /// what they hold, so the tiles are counted one by one only near the cap.
    fn past_pixels(&self) -> usize {
        let steps = &self.undo;
        if steps.len() < 2 {
            return 0;
        }
        let surface = |c: &'_ Arc<Companion>| c.surface.clone();
        let most: u64 = steps.iter().map(|s| s.new_pixels).sum::<u64>() + pixels_added(None, surface(&steps[0].companion[0]).as_deref());
        if most <= self.limits.pixels {
            return 0;
        }
        let (mut seen, mut bytes) = (HashSet::new(), 0);
        let mut take = |c: &Arc<Companion>| {
            for r in c.surface.iter().flat_map(|s| s.pixels.iter()).flat_map(|p| p.values()) {
                if !seen.insert(Arc::as_ptr(r) as usize) {
                    continue;
                }
                bytes += r.tiles.iter().flatten().filter(|t| seen.insert(Arc::as_ptr(t) as usize)).map(|t| t.px.len() as u64).sum::<u64>();
            }
            bytes
        };
        // From the newest state back: a step stays while the state before it still fits.
        let mut keep = steps.len();
        take(&steps[keep - 1].companion[1]);
        while keep > 0 {
            if take(&steps[keep - 1].companion[0]) > self.limits.pixels && keep < steps.len() {
                break;
            }
            keep -= 1;
        }
        keep
    }

    // -------------------------------------------------------------- the work left for a quiet moment

    /// Whether `tidy` has work.
    pub fn due(&self) -> bool {
        self.due
    }

    /// One piece of the work an edit leaves for later, in this order: old recent states go; the steps that fell off are
    /// freed; new steps are counted; one full step is packed; and with none left to pack the oldest steps go until all but
    /// the newest are under the cap. While a redo waits, only the first two. The host calls it once an answer is out and nothing else waits, until no more is due;
    /// what is left by the next edit runs then.
    pub fn tidy(&mut self) -> Tidied {
        if !self.due {
            return Tidied::default();
        }
        self.trim_recent();
        for mut s in std::mem::take(&mut self.gone) {
            self.uncount(&mut s);
        }
        self.due = false;
        if !self.redo.is_empty() {
            return Tidied::default();
        }
        for s in &mut self.undo {
            if s.added.is_none() {
                s.added = Some(s.design.as_ref().map_or(0, |d| self.table.put(d)));
            }
        }
        if self.pack_one() {
            self.due = true;
            return Tidied { dropped: 0, more: true };
        }
        Tidied { dropped: self.drop_past_cap(), more: false }
    }

    /// Packs the newest full step that is due: one with enough steps above it, or past what the full ones may have brought. The
    /// newest step stays full. False when none is due.
    fn pack_one(&mut self) -> bool {
        let mut full = 0;
        for (depth, s) in self.undo.iter_mut().rev().enumerate() {
            let Some(d) = s.design.as_mut().filter(|d| matches!(d.parts, PartsStep::Full(_))) else { continue };
            full += s.added.unwrap_or(0);
            if depth == 0 || depth < self.limits.full_steps && full <= self.limits.full_bytes {
                continue;
            }
            self.table.take(d);
            pack(d);
            s.added = Some(self.table.put(d));
            return true;
        }
        false
    }

    /// The newest step is never weighed: it is out of the table while the others are.
    fn drop_past_cap(&mut self) -> u32 {
        if self.table.bytes <= self.limits.geometry {
            return 0;
        }
        let Some(mut newest) = self.pop() else { return 0 };
        let mut dropped = 0;
        while self.table.bytes > self.limits.geometry {
            let Some(mut s) = self.undo.pop_front() else { break };
            self.uncount(&mut s);
            dropped += 1;
        }
        newest.added = Some(newest.design.as_ref().map_or(0, |d| self.table.put(d)));
        self.undo.push_back(newest);
        dropped
    }

    fn tidy_all(&mut self) {
        while self.tidy().more {}
    }

    /// The design shown before always stays; older ones only while what each adds to the one after it is small.
    fn trim_recent(&mut self) {
        let (mut n, mut keep) = (0, 1);
        while keep < self.recent.len() {
            n += beyond(&self.recent[keep], &self.recent[keep - 1]);
            if n > self.limits.recent {
                break;
            }
            keep += 1;
        }
        self.recent.truncate(keep);
    }

    // -------------------------------------------------------------- every state

    /// Every state, oldest first, and which one is shown. No design is made.
    pub fn states(&self) -> (Vec<HistoryState>, usize) {
        let steps = || self.undo.iter().chain(self.redo.iter().rev());
        // The design's number where a step keeps it is its neighbor's; the shown state's is known.
        let mut revs = vec![self.shown.design().rev; self.undo.len() + self.redo.len() + 1];
        let at = self.undo.len();
        for (i, s) in self.undo.iter().enumerate().rev() {
            revs[i] = s.design_rev(Side::Before).unwrap_or(revs[i + 1]);
        }
        for (i, s) in self.redo.iter().rev().enumerate() {
            revs[at + i + 1] = s.design_rev(Side::After).unwrap_or(revs[at + i]);
        }
        let first = steps().next().map_or_else(|| self.shown.companion().clone(), |s| s.companion[0].clone());
        let mut out = vec![HistoryState { design: revs[0], companion: first, label: None, who: None }];
        out.extend(steps().zip(&revs[1..]).map(|(s, rev)| HistoryState { design: *rev, companion: s.companion[1].clone(), label: Some(s.label.clone()), who: Some(s.who) }));
        (out, at)
    }

    /// A state by its place in `states`, made by crossing the steps to it.
    pub fn state_at(&self, i: usize) -> Option<State> {
        let at = self.undo.len();
        let mut s = self.shown.clone();
        for step in self.undo.iter().rev().take(at.saturating_sub(i)) {
            s = self.across(step, s.design(), Side::Before);
        }
        for step in self.redo.iter().rev().take(i.saturating_sub(at)) {
            s = self.across(step, s.design(), Side::After);
        }
        (i <= at + self.redo.len()).then_some(s)
    }

    /// Every step the document can still reach: the undo steps, the redo, and the redo the newest step cleared.
    fn reachable(&mut self) -> impl Iterator<Item = &mut Step> {
        self.undo.iter_mut().chain(&mut self.redo).chain(self.cleared.iter_mut().flatten())
    }

    /// Every companion the document can still reach, the one shown first. One reached twice comes twice.
    pub fn companions(&self) -> impl Iterator<Item = &Arc<Companion>> {
        let steps = self.undo.iter().chain(&self.redo).chain(self.cleared.iter().flatten());
        [self.shown.companion()].into_iter().chain(steps.flat_map(|s| &s.companion))
    }

    /// `f` on the companion of every state undo and redo reach, one reached twice once, so it stays one object. When any is
    /// refused, nothing has changed. True when the state shown has another companion now.
    pub fn in_every_state(&mut self, mut f: impl FnMut(&Arc<Companion>) -> Result<Arc<Companion>, SohError>) -> Result<bool, SohError> {
        // Every state holds its companion meanwhile, so an address stands for it.
        let mut made: HashMap<usize, Arc<Companion>> = HashMap::new();
        for c in self.companions() {
            if let std::collections::hash_map::Entry::Vacant(e) = made.entry(Arc::as_ptr(c) as usize) {
                e.insert(f(c)?);
            }
        }
        let next = |c: &Arc<Companion>| made[&(Arc::as_ptr(c) as usize)].clone();
        let was = self.shown.clone();
        self.shown = State::new(was.design().clone(), next(was.companion()));
        for s in self.reachable() {
            s.companion = [next(&s.companion[0]), next(&s.companion[1])];
            s.count_pixels();
        }
        Ok(!Arc::ptr_eq(was.companion(), self.shown.companion()))
    }

    // -------------------------------------------------------------- for tests and figures

    /// The bytes the counted steps hold.
    pub fn held(&self) -> u64 {
        self.table.bytes
    }

    pub fn len(&self) -> usize {
        self.undo.len()
    }

    pub fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }

    /// A walk of everything the counted steps reach, each allocation once: what `held` must equal.
    #[cfg(test)]
    pub fn walk(&self) -> u64 {
        let (mut seen, mut n) = (HashSet::new(), 0);
        for d in self.undo.iter().chain(&self.gone).filter(|s| s.added.is_some()).filter_map(|s| s.design.as_ref()) {
            crate::model::packed::step_blocks(d, &mut |(a, b)| {
                if seen.insert(a) {
                    n += b;
                }
            });
        }
        n
    }

    /// No design from the recent ones, so every move goes through its step.
    #[cfg(test)]
    pub fn forget_recent(&mut self) {
        self.recent.clear();
    }

    #[cfg(test)]
    pub fn recent(&self) -> usize {
        self.recent.len()
    }
}
