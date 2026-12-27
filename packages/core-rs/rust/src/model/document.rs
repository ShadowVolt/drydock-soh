// SPDX-License-Identifier: MIT
//! The open design with its companion and its undo history (model/document.ts DesignDocument). It sends no events: each
//! call gives back what it did, and the host passes it on.

use crate::api::plain::refuse_building;
use crate::boundary::within_stop;
use crate::build::hull::both_sides::follow_sides;
use crate::companion::{changed_keys, empty_companion, Companion, CompanionKey, SurfaceEntry};
use crate::format::container::FileVersion;
use crate::format::design::{load_soh, save_soh, Design};
use crate::format::errors::SohError;
use crate::format::parts::{Part, PartId};
use crate::interior::entrances::follow_ground;
use crate::interior::keeps_to_part::follow_parts_filled;
use crate::interior::outer::follow_hull;
use crate::interior::trim::follow_trimmed;
use crate::interior::twins::follow_twins;
use crate::model::change::{amended_change, respanned, ChangeEvent, ChangeRecord, How, Who};
use crate::model::edit::{Command, Cx, Done, State};
use crate::model::layer_files::LayerFiles;
use crate::model::history::{pixels_added, History, HistoryState, Limits, StepMade, Tidied};
use crate::vec3::Vec3;
use std::sync::Arc;

/// What a call did to the state shown.
#[derive(Clone)]
pub struct Moved {
    pub how: How,
    pub who: Who,
    /// What it said: the edit's own words, or its inverse, or what differs after an amend.
    pub event: Arc<ChangeEvent>,
    pub before: State,
    pub after: State,
}

impl Moved {
    /// Whether anything changed. An edit that changes nothing adds no step and keeps the redo.
    pub fn changed(&self) -> bool {
        !self.before.same(&self.after)
    }

    /// What differs between the two states, part by part.
    pub fn record(&self) -> ChangeRecord {
        ChangeRecord::between(&self.before, &self.after, self.how, self.who, &self.event)
    }
}

pub struct DesignDocument {
    history: History,
    /// The 3D cursor: beside the companion, never in it or in the history, so undo and redo never move it.
    cursor: Vec3,
    /// What is known of the paint layers' files on disk (layer_files.rs).
    files: LayerFiles,
    /// What came with it when it was opened.
    pub came_with: CameWith,
}

/// The companion file a document was opened with. A save asks: it writes no file for a design that never had one and still
/// has nothing to keep, and leaves one that couldn't be read alone.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CameWith {
    #[default]
    NoCompanion,
    Companion,
    /// There was a text, and it couldn't be read: the document has the empty companion, which no edit may change.
    Unreadable,
}

fn surface(s: &State) -> Option<&SurfaceEntry> {
    s.companion().surface.as_deref()
}

/// A step with what goes along once it is made, as part of it: the other side of forms that are on both, of rooms that are twins or linked copies, the rooms made from hull parts, the joints that keep to a hull, the rooms trimmed to one, and the ways out to the ground.
fn with_followers(before: &State, done: Done) -> Result<Done, SohError> {
    follow_ground(before, follow_trimmed(before, follow_hull(before, follow_parts_filled(before, follow_twins(before, follow_sides(before, done)?)?)?)?)?)
}

impl DesignDocument {
    /// Opens a design. A building is refused: this tool doesn't support them yet.
    pub fn new(design: Arc<Design>, companion: Option<Arc<Companion>>) -> Result<DesignDocument, SohError> {
        DesignDocument::with_limits(design, companion, Limits::default())
    }

    pub fn with_limits(design: Arc<Design>, companion: Option<Arc<Companion>>, limits: Limits) -> Result<DesignDocument, SohError> {
        refuse_building(design.head.design_type, "DesignDocument")?;
        let given = companion.unwrap_or_else(empty_companion);
        let cursor = given.cursor.unwrap_or_default();
        // The cursor moves out of the companion: no undo state holds one.
        let own = if given.cursor.is_some() { Arc::new(Companion { cursor: None, ..(*given).clone() }) } else { given };
        Ok(DesignDocument { history: History::new(State::new(design, own), limits), cursor, files: LayerFiles::default(), came_with: CameWith::default() })
    }

    pub fn load(file: &[u8], companion: Option<Arc<Companion>>) -> Result<DesignDocument, SohError> {
        DesignDocument::new(load_soh(file)?, companion)
    }

    pub fn save(&self, version: FileVersion) -> Result<Vec<u8>, SohError> {
        save_soh(self.design(), version)
    }

    pub fn state(&self) -> &State {
        self.history.shown()
    }

    pub fn design(&self) -> &Arc<Design> {
        self.state().design()
    }

    pub fn companion(&self) -> &Arc<Companion> {
        self.state().companion()
    }

    /// The part the game holds under an id.
    pub fn part(&self, id: PartId) -> Option<&Arc<Part>> {
        self.design().parts.held(id)
    }

    /// The 3D cursor in feet. Undo and redo leave it.
    pub fn cursor(&self) -> Vec3 {
        self.cursor
    }

    /// Puts the 3D cursor somewhere: no undo step. True when it moved.
    pub fn set_cursor(&mut self, at: Vec3) -> Result<bool, SohError> {
        if !at.iter().all(|x| x.is_finite()) {
            return Err(SohError::new(format!("setCursor: {CURSOR_PROBLEM}")));
        }
        let moved = self.cursor != at;
        if moved {
            self.cursor = at;
        }
        Ok(moved)
    }

    fn moved(&self, how: How, who: Who, event: Arc<ChangeEvent>, before: State) -> Moved {
        Moved { how, who, event, before, after: self.state().clone() }
    }

    fn step_made(before: &State, done: &Done, who: Who) -> StepMade {
        StepMade { label: done.label.as_str().into(), who, change: Arc::new(done.told.clone()), new_pixels: pixels_added(surface(before), surface(&done.state)) }
    }

    /// Runs a command on the state shown, as one undo step. A refusal leaves everything untouched. A command that changes
    /// nothing is a no-op: no step, and the redo is kept.
    pub fn apply(&mut self, cmd: &Command, who: Who, cx: &mut Cx) -> Result<Moved, SohError> {
        let before = self.state().clone();
        let done = with_followers(&before, cmd.run(&before, cx)?)?;
        within_stop()?;
        if done.state.same(&before) {
            return Ok(self.moved(How::Step, who, Arc::new(done.told), before));
        }
        let made = DesignDocument::step_made(&before, &done, who);
        let event = made.change.clone();
        self.history.push(done.state, made);
        Ok(self.moved(How::Step, who, event, before))
    }

    /// Replaces the last undo step with a command run on the state before it, as one move: the new step takes the old one's
    /// place, so one undo goes back before both. Refused, changing nothing, when there is no step, when a redo is waiting,
    /// and when the command changes nothing. None, with the label replaced, when the new state is the shown one's very
    /// objects.
    pub fn amend_last(&mut self, cmd: &Command, who: Who, cx: &mut Cx) -> Result<Option<Moved>, SohError> {
        let Some(base) = self.history.before_last() else { return Err(SohError::new("amendLast: there is no step to adjust")) };
        if self.history.next().is_some() {
            return Err(SohError::new("amendLast: the last step was undone, so there is no step to adjust: redo it first"));
        }
        let was = self.history.last().map(|s| s.change().clone());
        let done = with_followers(&base, cmd.run(&base, cx)?)?;
        within_stop()?;
        if done.state.same(&base) {
            return Err(SohError::new(format!("amendLast: \"{}\" changes nothing, so it can't take the last step's place", done.label)));
        }
        let shown = self.state().clone();
        let made = DesignDocument::step_made(&base, &done, who);
        self.history.replace_last(&base, done.state, made);
        if self.state().same(&shown) {
            return Ok(None);
        }
        let event = amended_change(was.as_deref().unwrap_or(&done.told), &done.told, &shown, self.state());
        Ok(Some(self.moved(How::Amend, who, Arc::new(event), shown)))
    }

    /// Runs a command on the state shown and puts what it made in that state's place: no undo step, and the redo kept (a
    /// save commits the paint layers this way). The step that led here ends in the new state and the next redo starts from
    /// it. None when the command changed nothing.
    pub fn settle(&mut self, cmd: &Command, who: Who, cx: &mut Cx) -> Result<Option<Moved>, SohError> {
        let before = self.state().clone();
        let done = cmd.run(&before, cx)?;
        if done.state.same(&before) {
            return Ok(None);
        }
        let last = self.history.before_last().zip(self.history.last()).map(|(from, s)| respanned(s.change(), &done.told, &from, &done.state));
        let next = self.history.after_next().zip(self.history.next()).map(|(to, s)| respanned(s.change(), &done.told, &done.state, &to));
        self.history.settle(done.state, last, next);
        Ok(Some(self.moved(How::Settled, who, Arc::new(done.told), before)))
    }

    /// Goes back a step. The very parts it left alone are the same, and the state has the numbers it had.
    pub fn undo(&mut self) -> Option<Moved> {
        let before = self.state().clone();
        let (event, who) = self.history.back().map(|s| (s.change().inverse(), s.who()))?;
        Some(self.moved(How::Undo, who, Arc::new(event), before))
    }

    pub fn redo(&mut self) -> Option<Moved> {
        let before = self.state().clone();
        let (event, who) = self.history.forward().map(|s| (s.change().clone(), s.who()))?;
        Some(self.moved(How::Redo, who, event, before))
    }

    /// Takes the last step back as if it had never been made (a slider drag put back with Esc): no redo is left of it, and
    /// the redo it cleared is back. Refused when the last step was undone; None when there is none.
    pub fn take_back(&mut self) -> Result<Option<Moved>, SohError> {
        if self.history.next().is_some() {
            return Err(SohError::new("takeBack: the last step was undone, so there is no step to take back: redo it first"));
        }
        let before = self.state().clone();
        let who = self.history.last().map(|s| s.who()).unwrap_or_default();
        Ok(self.history.take_back().map(|change| self.moved(How::TakenBack, who, Arc::new(change.inverse()), before)))
    }

    pub fn undo_label(&self) -> Option<&Arc<str>> {
        self.history.last().map(|s| s.label())
    }

    pub fn redo_label(&self) -> Option<&Arc<str>> {
        self.history.next().map(|s| s.label())
    }

    /// Every state the history holds, oldest first, with its step's label and who made it, and the place of the one shown.
    /// Numbers, not designs: `state_at` makes one.
    pub fn history_states(&self) -> (Vec<HistoryState>, usize) {
        self.history.states()
    }

    pub fn state_at(&self, i: usize) -> Option<State> {
        self.history.state_at(i)
    }

    /// One piece of the work edits leave for a quiet moment (history.rs). When it dropped states, the host's own history
    /// goes that many shorter from its oldest end.
    pub fn tidy(&mut self) -> Tidied {
        self.history.tidy()
    }

    pub fn tidy_due(&self) -> bool {
        self.history.due()
    }

    /// The bytes of geometry the counted undo steps hold.
    pub fn undo_bytes(&self) -> u64 {
        self.history.held()
    }

    /// `f` on the companion of every state undo and redo reach, as a save that stored files under new names does: no undo
    /// step, the history kept, and one state reached twice stays one object. When one is refused nothing changed. None when
    /// the companion shown stayed as it was.
    pub fn in_every_state(&mut self, f: impl FnMut(&Arc<Companion>) -> Result<Arc<Companion>, SohError>) -> Result<Option<Moved>, SohError> {
        let before = self.state().clone();
        if !self.history.in_every_state(f)? {
            return Ok(None);
        }
        let keys: Vec<CompanionKey> = changed_keys(before.companion(), self.companion());
        Ok(Some(self.moved(How::InPlace, Who::default(), Arc::new(ChangeEvent::companion(keys)), before)))
    }

    pub fn files(&self) -> &LayerFiles {
        &self.files
    }
    pub fn layer_files(&mut self) -> &mut LayerFiles {
        &mut self.files
    }
    /// Every companion undo and redo reach, the one shown first.
    pub(crate) fn reachable_companions(&self) -> impl Iterator<Item = &Arc<Companion>> {
        self.history.companions()
    }

    #[cfg(test)]
    pub(crate) fn history(&mut self) -> &mut History {
        &mut self.history
    }
}

/// Why a place isn't one the cursor can be at (companion/cursor.ts).
const CURSOR_PROBLEM: &str = "the 3D cursor is a point [x, y, z] of three finite numbers in feet";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boundary::live_bytes;
    use crate::companion::{Axis, IdMap, LiveSymmetry, NewPartType, Raster, Rec, SystemsEntry, Text, Tile, TILE_BYTES};
    use crate::model::change::{ChangeKind, PartIds};
    use crate::model::testing::*;
    use crate::rev::Rev;
    use std::sync::OnceLock;

    fn doc(parts: usize) -> DesignDocument {
        DesignDocument::new(design((0..parts).map(|i| sheet(i as u16 + 1, 4, i as f64)).collect()), None).unwrap()
    }
    fn go(d: &mut DesignDocument, c: &Command) -> Moved {
        d.apply(c, Who::USER, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message))
    }
    fn nudge(place: u32, x: f64) -> Command {
        on_part(place, move |p| nudged(p, x))
    }
    fn revs(d: &Design) -> Vec<Rev> {
        [d.rev, d.parts.rev()].into_iter().chain(d.parts.iter().map(|p| p.rev)).collect()
    }
    fn said<T>(r: Result<T, SohError>) -> String {
        r.err().map_or("taken".to_owned(), |e| e.message)
    }

    #[test]
    fn an_edit_that_changes_nothing_adds_no_step_and_keeps_the_redo() {
        let mut d = doc(2);
        go(&mut d, &nudge(0, 5.0));
        d.undo();
        let before = d.state().clone();
        let m = go(&mut d, &on_design("nothing", Arc::clone));
        assert!(!m.changed() && d.state().same(&before) && d.undo_label().is_none());
        assert_eq!(d.redo_label().map(|l| &**l), Some("part at 0"));
        // A new object with the same content is a change, as it is in the TypeScript core.
        assert!(go(&mut d, &on_design("the same again", |d| d.with_parts(d.parts.clone()))).changed());
        assert!(d.redo_label().is_none());
        // So is one of the companion alone.
        let m = go(&mut d, &on_companion("quality", |c| Companion { systems: Some(Arc::new(SystemsEntry { quality: 9, extra: None })), ..c.clone() }));
        assert!(m.changed() && m.event.kind == ChangeKind::Companion && m.event.companion == [CompanionKey::Systems]);
        assert_eq!(m.record().companion, [CompanionKey::Systems]);
    }

    #[test]
    fn unchanged_parts_are_the_very_same_through_every_move() {
        for recent in [true, false] {
            let mut d = doc(5);
            let first = d.state().clone();
            let was = revs(d.design());
            let states: Vec<State> = (0..4).map(|i| go(&mut d, &nudge(i % 2, f64::from(i) + 9.0)).after).collect();
            let check = |d: &DesignDocument, s: &State| {
                assert_eq!(revs(d.design()), revs(s.design()));
                // Parts no edit touched are one object in every state.
                assert!((2..5).all(|i| Arc::ptr_eq(d.design().parts.get(i).unwrap(), first.design().parts.get(i).unwrap())));
                assert!((0..5).all(|i| Arc::ptr_eq(d.design().parts.get(i).unwrap(), s.design().parts.get(i).unwrap())));
            };
            for i in (0..4).rev() {
                if !recent {
                    d.history().forget_recent();
                }
                d.undo();
                check(&d, if i == 0 { &first } else { &states[i - 1] });
            }
            assert_eq!(revs(d.design()), was);
            for s in &states {
                if !recent {
                    d.history().forget_recent();
                }
                d.redo();
                check(&d, s);
            }
            assert!(d.redo().is_none());
        }
    }

    /// Parts taken out, put in and changed at several places of the list in one step: each run's place counts what the runs
    /// before it took and gave.
    #[test]
    fn a_step_of_many_places_is_crossed_both_ways() {
        let mut d = doc(9);
        let (first, was) = (d.state().clone(), d.design().parts.clone());
        let list = [0, 2, 100, 101, 3, 5, 102, 7, 8, 103].map(|i: usize| if i < 100 { was.get(i).unwrap().clone() } else { sheet(i as u16, 2, 0.0) });
        let after = go(&mut d, &on_design("many", move |d| d.with_parts(d.parts.after(list.clone().into())))).after;
        for _ in 0..2 {
            d.history().forget_recent();
            d.undo();
            assert_eq!(revs(d.design()), revs(first.design()));
            d.history().forget_recent();
            d.redo();
            assert_eq!(revs(d.design()), revs(after.design()));
        }
    }

    #[test]
    fn the_states_kept_whole_are_few_and_only_while_they_are_small() {
        for (recent, want) in [(u64::MAX, 3), (0, 1)] {
            let mut d = DesignDocument::with_limits(design(vec![sheet(1, 50, 0.0)]), None, Limits { recent, ..Limits::default() }).unwrap();
            (0..6).for_each(|i| drop(go(&mut d, &nudge(0, f64::from(i) + 1.0))));
            while d.tidy().more {}
            assert_eq!(d.history().recent(), want);
        }
    }

    #[test]
    fn a_step_put_back_has_the_same_index_numbers_for_what_it_left_alone() {
        use crate::model::index::{Kind, Reads};
        let mut d = DesignDocument::new(design(vec![sheet(1, 2, 0.0), made(2, 4, &[0; 64])]), None).unwrap();
        let hulls = Reads::of(&[Kind::Hull]);
        let n = d.design().parts.index().newest(hulls);
        go(&mut d, &nudge(0, 3.0));
        d.history().forget_recent();
        d.undo();
        assert_eq!(d.design().parts.index().newest(hulls), n);
    }

    #[test]
    fn take_back_gives_back_the_redo_its_step_cleared() {
        let mut d = doc(1);
        go(&mut d, &nudge(0, 1.0));
        go(&mut d, &nudge(0, 2.0));
        d.undo();
        let before = d.state().clone();
        go(&mut d, &on_part(0, |p| nudged(p, 3.0)));
        assert!(d.redo_label().is_none());
        let m = d.take_back().unwrap().unwrap();
        assert!(m.how == How::TakenBack && d.state().same(&before) && d.redo_label().is_some());
        assert_eq!(said(d.take_back()), "takeBack: the last step was undone, so there is no step to take back: redo it first");
        // An undo of the step instead gives nothing back, and neither does a take back of one that cleared none.
        d.redo();
        d.take_back().unwrap();
        assert!(d.redo_label().is_none());
        d.undo();
        go(&mut d, &nudge(0, 4.0));
        d.undo();
        d.redo();
        d.take_back().unwrap();
        assert!(d.redo_label().is_none() && d.take_back().unwrap().is_none());
    }

    #[test]
    fn amend_puts_one_step_in_the_place_of_another() {
        let mut d = doc(3);
        assert_eq!(said(d.amend_last(&nudge(0, 1.0), Who::USER, &mut Cx::default())), "amendLast: there is no step to adjust");
        let first = d.state().clone();
        go(&mut d, &nudge(0, 1.0));
        let m = d.amend_last(&nudge(1, 2.0), Who::CLAUDE, &mut Cx::default()).unwrap().unwrap();
        // The event goes from the state shown before to the new one: part 1 is back as it was, part 2 moved.
        assert_eq!(m.event.ids, Some(PartIds { changed: vec![PartId(1), PartId(2)], ..PartIds::default() }));
        assert!(d.undo_label().is_some_and(|l| &**l == "part at 1") && d.history_states().0[1].who == Some(Who::CLAUDE));
        assert_eq!(said(d.amend_last(&on_design("same", Arc::clone), Who::USER, &mut Cx::default())), "amendLast: \"same\" changes nothing, so it can't take the last step's place");
        assert!(d.undo_label().is_some());
        // Amended to the very state shown: the step has the new name, and there is nothing to tell.
        let shown = d.state().design().clone();
        let again = on_design("again", move |_| shown.clone());
        assert!(d.amend_last(&again, Who::USER, &mut Cx::default()).unwrap().is_none() && d.undo_label().is_some_and(|l| &**l == "again"));
        d.undo();
        assert!(d.state().same(&first) && d.undo().is_none());
        assert_eq!(said(d.amend_last(&nudge(0, 1.0), Who::USER, &mut Cx::default())), "amendLast: there is no step to adjust");
        d.redo();
        go(&mut d, &nudge(0, 7.0));
        d.undo();
        assert_eq!(said(d.amend_last(&nudge(0, 1.0), Who::USER, &mut Cx::default())), "amendLast: the last step was undone, so there is no step to adjust: redo it first");
    }

    #[test]
    fn settle_changes_the_state_between_two_steps() {
        let mut d = doc(3);
        let first = d.state().clone();
        go(&mut d, &nudge(0, 1.0));
        go(&mut d, &nudge(1, 2.0));
        let last = d.state().clone();
        d.undo();
        let m = d.settle(&nudge(2, 9.0), Who::USER, &mut Cx::default()).unwrap().unwrap();
        assert!(m.how == How::Settled && d.settle(&on_design("same", Arc::clone), Who::USER, &mut Cx::default()).unwrap().is_none());
        let settled = d.state().clone();
        d.history().forget_recent();
        // The redo leads where it led, and says that part 3 goes back as well.
        let m = d.redo().unwrap();
        assert!(d.state().same(&last));
        assert_eq!(m.event.ids, Some(PartIds { changed: vec![PartId(2), PartId(3)], ..PartIds::default() }));
        d.undo();
        assert!(d.state().same(&settled));
        d.undo();
        assert!(d.state().same(&first) && d.redo_label().is_some());
    }

    #[test]
    fn the_history_lists_its_states_by_number_and_makes_the_one_asked_for() {
        let mut d = doc(2);
        let mut all = vec![d.state().clone()];
        for i in 0..5 {
            let c = if i == 2 { on_companion("type", |c| Companion { new_part_type: Some(NewPartType::Hull), ..c.clone() }) } else { nudge(i % 2, f64::from(i)) };
            go(&mut d, &c);
            all.push(d.state().clone());
        }
        d.undo();
        d.undo();
        d.history().forget_recent();
        let (states, at) = d.history_states();
        assert_eq!((states.len(), at), (6, 3));
        assert!(states.iter().zip(&all).all(|(s, a)| s.design == a.design().rev && Arc::ptr_eq(&s.companion, a.companion())));
        assert!(states[0].label.is_none() && states[3].label.as_deref() == Some("type"));
        assert!(all.iter().enumerate().all(|(i, a)| d.state_at(i).is_some_and(|s| s.same(a))) && d.state_at(6).is_none());
    }

    fn named(c: &Companion, id: u16, name: &str) -> Companion {
        let mut names = (*c.names).clone();
        names.insert(PartId(id), Text::from(name));
        Companion { names: Arc::new(names), ..c.clone() }
    }

    #[test]
    fn a_change_in_every_state_keeps_a_state_reached_twice_one_object() {
        let mut d = doc(2);
        go(&mut d, &on_companion("a", |c| named(c, 1, "old")));
        go(&mut d, &nudge(0, 1.0));
        go(&mut d, &on_companion("b", |c| named(c, 2, "other")));
        go(&mut d, &nudge(0, 2.0));
        d.undo();
        d.undo();
        // It clears two steps, which a take back must find changed too.
        go(&mut d, &nudge(1, 3.0));
        let mut calls = 0;
        let rename = |c: &Arc<Companion>| {
            Ok(if c.names.values().any(|n| n == "old") {
                Arc::new(Companion { names: Arc::new(c.names.iter().map(|(id, n)| (*id, if n == "old" { "new".into() } else { n.clone() })).collect::<IdMap<Text>>()), ..(**c).clone() })
            } else {
                c.clone()
            })
        };
        let m = d.in_every_state(|c| { calls += 1; rename(c) }).unwrap().unwrap();
        assert!(calls == 3 && m.how == How::InPlace && m.event.companion == [CompanionKey::Names]);
        let (states, _) = d.history_states();
        assert!(states[0].companion.names.is_empty());
        assert!(states[1..].iter().all(|s| Arc::ptr_eq(&s.companion, &states[1].companion) && s.companion.names[&PartId(1)] == "new"));
        d.take_back().unwrap();
        let (states, _) = d.history_states();
        assert!(states.last().is_some_and(|s| s.companion.names[&PartId(1)] == "new" && s.companion.names[&PartId(2)] == "other"));
        // Nothing to rename where it is shown: no event. And one refusal leaves every state as it was.
        assert!(d.in_every_state(rename).unwrap().is_none());
        let before: Vec<_> = d.history_states().0.into_iter().map(|s| s.companion).collect();
        let mut n = 0;
        let r = d.in_every_state(|c| { n += 1; if n == 3 { Err(SohError::new("no")) } else { Ok(Arc::new((**c).clone())) } });
        assert!(r.is_err() && d.history_states().0.iter().zip(&before).all(|(s, b)| Arc::ptr_eq(&s.companion, b)));
    }

    #[test]
    fn the_history_holds_200_steps() {
        let mut d = doc(1);
        for i in 0..205 {
            go(&mut d, &nudge(0, f64::from(i)));
        }
        let (states, at) = d.history_states();
        assert_eq!((states.len(), at), (201, 200));
        assert_eq!(std::iter::from_fn(|| d.undo()).count(), 200);
        assert_eq!(mesh_of(d.design().parts.get(0).unwrap()).shape.pos.view().at(0)[0], 4.0);
    }

    #[test]
    fn the_geometry_cap_lets_the_oldest_go_and_never_weighs_the_newest() {
        // An edit that moves every corner of 200 triangles along all three axes: its step holds 14.8 KB, packed or not. (One
        // corner moved packs to under 400 bytes, and 60 such steps never reach this cap.)
        let limits = Limits { geometry: 200_000, ..Limits::default() };
        let mut d = DesignDocument::with_limits(design(vec![sheet(1, 200, 0.0)]), None, limits).unwrap();
        let all = on_part(0, |p| Arc::new(crate::model::transform::transform_part(p, &crate::model::mat4::translation(&[1.0, 2.0, 3.0])).unwrap()));
        let mut dropped = 0;
        for _ in 0..60 {
            go(&mut d, &all);
            while { let t = d.tidy(); dropped += t.dropped; t.more } {}
            assert_eq!(d.undo_bytes(), d.history().walk());
        }
        let left = d.history().len();
        assert!((10..14).contains(&left) && dropped as usize == 60 - left, "{left} left, {dropped} dropped");
        // The oldest went: undo ends in the state the last of them led to.
        while d.undo().is_some() {}
        assert_eq!(mesh_of(d.design().parts.get(0).unwrap()).shape.pos.view().at(0)[0], f64::from(dropped));
        // A step that alone passes the cap stays, and so do those below it.
        let mut d = DesignDocument::with_limits(design(vec![sheet(1, 200, 0.0), sheet(2, 4000, 0.0)]), None, limits).unwrap();
        go(&mut d, &nudge(0, 1.0));
        go(&mut d, &nudge(1, 1.0));
        while d.tidy().more {}
        assert!(d.undo_bytes() > 200_000 && d.history().len() == 2);
        // Once another follows, it is weighed.
        go(&mut d, &nudge(0, 2.0));
        while d.tidy().more {}
        assert_eq!(d.history().len(), 1);
    }

    #[test]
    fn what_the_steps_hold_is_counted_to_the_byte_and_freed() {
        let mut d = DesignDocument::new(design(vec![sheet(1, 50, 0.0), made(2, 6, &[0; 65]), made(3, 73, &[0; 50])]), None).unwrap();
        let turn = |place: u32| on_part(place, |p| Arc::new(crate::model::transform::transform_part(p, &crate::model::mat4::translation(&[1.0, 2.0, 3.0])).unwrap()));
        for i in 0..12 {
            go(&mut d, &if i % 4 == 3 { nudge(0, f64::from(i)) } else { turn(i % 3) });
            if i % 5 == 0 {
                d.undo();
            }
        }
        while d.tidy().more {}
        assert!(d.undo_bytes() > 0 && d.undo_bytes() == d.history().walk());
    }

    fn painted(px: u8, tiles: usize) -> Arc<Raster> {
        let tile = |i| Some(Arc::new(Tile { rev: Rev::mint(), px: [px.wrapping_add(i as u8); TILE_BYTES], sha256: OnceLock::new() }));
        Arc::new(Raster { rev: Rev::mint(), w: 64 * tiles as u32, h: 64, tiles: (0..tiles).map(tile).collect() })
    }

    /// Live bytes are the whole test program's, so a figure read off them takes many times what other tests may move.
    #[test]
    fn trimming_at_the_paint_cap_keeps_the_last_step_and_frees_what_it_drops() {
        const TILES: usize = 256; // 4 MiB a step
        let limits = Limits { pixels: 10 * (TILES * TILE_BYTES) as u64, ..Limits::default() };
        let mut d = DesignDocument::with_limits(design(vec![sheet(1, 1, 0.0)]), None, limits).unwrap();
        let paint = |n: u8| {
            on_companion("paint", move |c| {
                let pixels: Rec<Arc<Raster>> = [(Text::from("textures/a.png"), painted(n, TILES))].into_iter().collect();
                Companion { surface: Some(Arc::new(SurfaceEntry { pixels: Some(Arc::new(pixels)), ..SurfaceEntry::default() })), ..c.clone() }
            })
        };
        let start = live_bytes();
        for n in 0..40 {
            go(&mut d, &paint(n));
        }
        // The state shown and nine before it fit.
        assert_eq!(d.history().len(), 9);
        let held = live_bytes().saturating_sub(start);
        assert!(held < 15 * TILES * TILE_BYTES, "{held} bytes held for ten states of {}", TILES * TILE_BYTES);
        // One step past the cap alone stays, and the redo it cleared doesn't.
        let mut d = DesignDocument::with_limits(design(vec![sheet(1, 1, 0.0)]), None, Limits { pixels: 100, ..Limits::default() }).unwrap();
        go(&mut d, &nudge(0, 1.0));
        go(&mut d, &nudge(0, 2.0));
        d.undo();
        go(&mut d, &paint(1));
        assert_eq!(d.history().len(), 1);
        d.take_back().unwrap();
        assert!(d.redo_label().is_none());
    }

    #[test]
    fn paint_put_into_a_state_already_made_counts_for_the_paint_cap() {
        let with = |c: &Companion, n: u8| {
            let pixels: Rec<Arc<Raster>> = [(Text::from("textures/a.png"), painted(n, 1))].into_iter().collect();
            Companion { surface: Some(Arc::new(SurfaceEntry { pixels: Some(Arc::new(pixels)), ..SurfaceEntry::default() })), ..c.clone() }
        };
        // Room for one state's paint.
        let new = || DesignDocument::with_limits(design(vec![sheet(1, 1, 0.0)]), None, Limits { pixels: TILE_BYTES as u64, ..Limits::default() }).unwrap();
        let mut d = new();
        go(&mut d, &nudge(0, 1.0));
        d.settle(&on_companion("sheets", move |c| with(c, 1)), Who::USER, &mut Cx::default()).unwrap();
        go(&mut d, &on_companion("paint", move |c| with(c, 2)));
        assert_eq!(d.history().len(), 1);
        // And a load that puts another picture in every state.
        let mut d = new();
        go(&mut d, &on_companion("a", |c| named(c, 1, "a")));
        go(&mut d, &on_companion("b", |c| named(c, 1, "b")));
        let mut n = 0;
        d.in_every_state(|c| { n += 1; Ok(Arc::new(with(c, n))) }).unwrap();
        go(&mut d, &nudge(0, 1.0));
        assert_eq!(d.history().len(), 1);
    }

    #[test]
    fn a_memo_on_a_trimmed_part_is_gone_after_trimming() {
        let mut d = doc(1);
        go(&mut d, &nudge(0, 1.0));
        let part = Arc::downgrade(d.design().parts.get(0).unwrap());
        part.upgrade().unwrap().memo.get_or_init(Box::default);
        for i in 0..202 {
            go(&mut d, &nudge(0, f64::from(i) + 5.0));
        }
        while d.tidy().more {}
        assert!(part.upgrade().is_none());
    }

    #[test]
    fn the_cursor_is_outside_the_history() {
        let c = Arc::new(Companion { cursor: Some([1.0, 2.0, 3.0]), ..Companion::default() });
        let mut d = DesignDocument::new(design(vec![sheet(1, 1, 0.0)]), Some(c)).unwrap();
        assert!(d.cursor() == [1.0, 2.0, 3.0] && d.companion().cursor.is_none());
        go(&mut d, &nudge(0, 1.0));
        assert_eq!((d.set_cursor([4.0, 0.0, 0.0]), d.set_cursor([4.0, 0.0, 0.0])), (Ok(true), Ok(false)));
        d.undo();
        assert_eq!(d.cursor(), [4.0, 0.0, 0.0]);
        assert_eq!(said(d.set_cursor([f64::NAN, 0.0, 0.0])), "setCursor: the 3D cursor is a point [x, y, z] of three finite numbers in feet");
    }

    #[test]
    fn deleting_a_part_takes_its_entries_in_the_same_step() {
        let sym = LiveSymmetry { axis: Axis::X, at: 0.0, keep_positive: true };
        let c = Arc::new(Companion { symmetry: Arc::new([(PartId(1), sym), (PartId(2), sym)].into()), ..Companion::default() });
        let mut d = DesignDocument::new(design(vec![sheet(1, 1, 0.0), sheet(2, 1, 0.0)]), Some(c.clone())).unwrap();
        let m = go(&mut d, &on_design("delete", |d| d.with_parts(d.parts.after([d.parts.get(1).unwrap().clone()].into()))));
        assert!(m.event.companion == [CompanionKey::Symmetry] && m.event.warnings.is_empty());
        assert!(d.companion().symmetry.keys().eq(&[PartId(2)]));
        // One undo brings back the part and its entry together.
        d.undo();
        assert!(d.design().parts.len() == 2 && Arc::ptr_eq(d.companion(), &c));
    }

    #[test]
    fn a_building_is_refused() {
        let b = crate::format::new_design::new_design(crate::format::design::DesignType::Building, None).unwrap();
        assert_eq!(said(DesignDocument::new(b, None)), "DesignDocument: this tool doesn't support buildings yet");
    }

    #[test]
    fn the_change_record_says_what_of_a_part_changed() {
        let mut d = DesignDocument::new(design(vec![sheet(1, 2, 0.0), sheet(2, 2, 0.0), made(3, 6, &[0; 65])]), None).unwrap();
        let r = go(&mut d, &nudge(1, 5.0)).record();
        assert_eq!((r.changed.len(), r.changed[0].0), (1, PartId(2)));
        let c = r.changed[0].1;
        assert!(c.shape && !c.normals && !c.uvs && !c.look && !c.header && !c.body && r.how == How::Step);
        let r = go(&mut d, &on_part(0, |p| Arc::new(p.with_header(crate::format::parts::PartHeader { bits: 1, ..p.header.clone() })))).record();
        assert!(r.changed[0].1.header && !r.changed[0].1.shape && !r.changed[0].1.body);
        // A rename of the ship touches no part.
        let r = go(&mut d, &on_design("rename", |d| {
            let head = crate::format::design::DesignHead { name: Some([65].into()), ..(*d.head).clone() };
            Design::made(head, d.parts.clone())
        })).record();
        assert!(r.changed.is_empty() && r.head.name && !r.head.images && !r.head.properties);
        let r = d.undo().unwrap().record();
        assert!(r.how == How::Undo && r.head.name && r.added.is_empty());
    }
}
