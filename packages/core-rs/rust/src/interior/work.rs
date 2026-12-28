// SPDX-License-Identifier: MIT
//! One edit of the interior while it runs: the design and the companion side by side, each step seeing the one before it.
//! An op makes one with `Work::begin`, changes the record, has the parts made again (make.rs `remake`), and gives
//! `finish`. Nothing here decides anything; it keeps the two halves together and says what changed.

use super::given::RoomRef;
use super::make::{remake, Remake};
use crate::build::room_owned::{owner_of, rebuild_owned, room_parts, KeptOwned, OwnedState, Owner, WantedPart};
use crate::companion::drop::{drop_removed_parts, made_for, room_part_ids, untie_parts, Ids};
use crate::companion::groups::rooms_now;
use crate::companion::rooms::unreadable;
use crate::companion::{Companion, OwnedJob, OwnedPart, RoomLink, RoomRecord, RoomsEntry, SurfaceMark, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::HULL;
use crate::format::parts::{Part, PartId};
use crate::mesh::Mesh;
use crate::model::body_common::describe_part;
use crate::model::change::{merge_changes, ChangeEvent, NoteWarning};
use crate::model::commands::{add_part, delete_part, motions_with_reseats, replace_geometry, transform_parts, ReplaceGeometryOpts};
use crate::model::edit::{Made, State};
use crate::model::hull_motion::{HullMotion, MadeFrom};
use crate::model::mat4::Mat4;
use crate::model::symmetry_follow::follow_parts;
use crate::wire::Value;
use std::sync::Arc;

#[derive(Clone)]
pub struct Work {
    design: Arc<Design>,
    /// The companion as the edit leaves it: removed parts' entries dropped, moved parts' followed.
    companion: Arc<Companion>,
    /// The rooms before the edit.
    before: Option<Arc<RoomsEntry>>,
    change: ChangeEvent,
    /// Parts the edit removed that its own record accounts for.
    own: Vec<PartId>,
    motions: Vec<HullMotion>,
    made_from: Vec<MadeFrom>,
    /// Rooms the edit made of others, or joined to them: each with what it is, or is as well, now.
    rooms_as: Vec<(Text, Text)>,
    /// What is to be made again at the end of `made_once`, while that runs.
    later: Option<Remake>,
    /// What stands in the room is carried after its shape is made (hands/along.rs), so what is outside is told then.
    pub(super) outside_later: bool,
    /// Joints that a pull takes along with a part of a floor itself (hands/along.rs `joints`): they don't go with it a second time.
    pub(super) by_hand: Vec<Text>,
}

fn no_such(what: &str, key: &Text) -> SohError {
    SohError::new(format!("there is no {what} {key} in this ship. Nothing was changed."))
}

/// An entry just written, saying so when nothing of its Room part is Drydock's any more (build/room_owned.rs `is_leftover`).
fn told_as_left(p: OwnedPart) -> OwnedPart {
    match &p.surfaces {
        Some(l) if !p.users => OwnedPart { written: l.iter().all(|m| m.users).then(Arc::default), ..p },
        _ => p,
    }
}

impl Work {
    /// The state before the edit.
    pub fn begin(before: &State) -> Result<Work, SohError> {
        if let Some(why) = rooms_locked(before.companion()) {
            return Err(SohError::new(format!("{why} Nothing was changed.")));
        }
        Work::reading(before)
    }

    /// The same for a question, which changes nothing.
    pub fn reading(before: &State) -> Result<Work, SohError> {
        Ok(Work { design: before.design().clone(), companion: before.companion().clone(), before: before.companion().rooms.clone(), change: ChangeEvent::nothing(), own: vec![], motions: vec![], made_from: vec![], rooms_as: vec![], later: None, outside_later: false, by_hand: vec![] })
    }

    pub fn design(&self) -> &Arc<Design> {
        &self.design
    }

    pub fn companion(&self) -> &Arc<Companion> {
        &self.companion
    }

    /// The state so far, for the functions that take one.
    pub fn state(&self) -> State {
        State::new(self.design.clone(), self.companion.clone())
    }

    // ---------------------------------------------------------------- the record

    /// The rooms record; an empty one when the ship has none yet.
    pub fn rooms(&self) -> Arc<RoomsEntry> {
        self.companion.rooms.clone().unwrap_or_else(|| Arc::new(RoomsEntry { next: 1.0, ..RoomsEntry::default() }))
    }

    /// The rooms record as it was before the edit; None when the ship had none.
    pub fn rooms_before(&self) -> Option<&Arc<RoomsEntry>> {
        self.before.as_ref()
    }

    /// Puts another record in its place: what the `with_new_*` functions of companion/rooms.rs give.
    pub fn set_rooms(&mut self, e: Arc<RoomsEntry>) {
        if !self.companion.rooms.as_ref().is_some_and(|x| Arc::ptr_eq(x, &e)) {
            self.companion = Arc::new(Companion { rooms: Some(e), ..(*self.companion).clone() });
        }
    }

    pub fn change_rooms(&mut self, f: impl FnOnce(&mut RoomsEntry)) {
        let mut e = (*self.rooms()).clone();
        f(&mut e);
        self.set_rooms(Arc::new(e));
    }

    /// Changes another section of the companion (a door's record).
    pub fn change_companion(&mut self, f: impl FnOnce(&mut Companion)) {
        let mut c = (*self.companion).clone();
        f(&mut c);
        self.companion = Arc::new(c);
    }

    /// The key a caller's room stands for. A part belongs to the room that owns it, whose model it is, or that says so.
    pub fn key(&self, room: &RoomRef) -> Result<Text, SohError> {
        room_key(&self.companion, room)
    }

    pub fn room(&self, key: &Text) -> Result<Arc<RoomRecord>, SohError> {
        self.rooms().rooms.get(key).cloned().ok_or_else(|| no_such("room", key))
    }

    pub fn set_room(&mut self, key: &Text, room: RoomRecord) {
        self.change_rooms(|e| e.rooms.insert(key.clone(), Arc::new(room)));
    }

    pub fn link(&self, key: &Text) -> Result<Arc<RoomLink>, SohError> {
        self.rooms().links.get(key).cloned().ok_or_else(|| no_such("link", key))
    }

    pub fn set_link(&mut self, key: &Text, link: RoomLink) {
        self.change_rooms(|e| e.links.insert(key.clone(), Arc::new(link)));
    }

    // ---------------------------------------------------------------- the parts

    /// Has the parts of a room or link made again as `wanted` (build/room_owned.rs `rebuild_owned`): what follows is
    /// replaced under its own number, what the user changed stays, what the user deleted stays out unless `bring_back` names
    /// it. The owner's list in the record is brought up to date. What was kept from the user comes back, for the answer.
    pub fn rebuild(&mut self, key: &Text, wanted: &[WantedPart], bring_back: &[String]) -> Result<Vec<KeptOwned>, SohError> {
        self.rebuild_where(key, &|_| true, wanted, bring_back)
    }

    /// `rebuild` for the parts of some jobs alone; the owner's others are left as they are. For the passes of `remake`: an edge
    /// barrier depends on the doors that come after the walls.
    pub fn rebuild_jobs(&mut self, key: &Text, jobs: &[OwnedJob], wanted: &[WantedPart], bring_back: &[String]) -> Result<Vec<KeptOwned>, SohError> {
        self.rebuild_where(key, &|j| jobs.contains(&j), wanted, bring_back)
    }

    fn rebuild_where(&mut self, key: &Text, is: &dyn Fn(OwnedJob) -> bool, wanted: &[WantedPart], bring_back: &[String]) -> Result<Vec<KeptOwned>, SohError> {
        let left = self.leave_users_faces(key, is, wanted)?;
        let mut owner = owner_of(&self.companion, &key.to_string())?;
        let (mine, rest): (Vec<OwnedPart>, Vec<OwnedPart>) = std::mem::take(&mut owner.parts).into_iter().partition(|p| is(p.job));
        let (mine, stay): (Vec<OwnedPart>, Vec<OwnedPart>) = mine.into_iter().partition(|p| !left.iter().any(|x| p.job == OwnedJob::Surfaces && p.key == x.0));
        let rest = [rest, stay].concat();
        let mut kept: Vec<KeptOwned> = left.into_iter().flat_map(|x| x.1).collect();
        if mine.is_empty() && wanted.is_empty() {
            return Ok(kept);
        }
        owner.parts = mine;
        // The rest are another's as far as this goes: never taken for one that was renumbered.
        let mut others = owner.others.take().unwrap_or_default();
        for id in rest.iter().filter_map(|p| p.part) {
            others.add(id);
        }
        owner.others = Some(others);
        let made = rebuild_owned(&self.design, &owner, wanted, bring_back)?;
        let along = self.removed(&made.change)?;
        self.take(made.design, &made.change);
        // In the order of the jobs, whichever pass came last.
        let mut parts = rest;
        parts.extend(made.parts.into_iter().map(told_as_left));
        parts.sort_by_key(|p| p.job as u8);
        self.set_owned(key, parts);
        self.take_along(along)?;
        kept.extend(made.kept);
        Ok(kept)
    }

    /// The Room parts of an owner that are wanted no more but have faces of the user's: those faces stay, as the part they were in, and only
    /// Drydock's own go. The parts by key, with what stayed of each.
    fn leave_users_faces(&mut self, key: &Text, is: &dyn Fn(OwnedJob) -> bool, wanted: &[WantedPart]) -> Result<Vec<(Text, Vec<KeptOwned>)>, SohError> {
        let owner = owner_of(&self.companion, &key.to_string())?;
        let gone = |p: &OwnedPart| p.job == OwnedJob::Surfaces && !p.users && p.surfaces.is_some() && is(p.job) && !wanted.iter().any(|w| w.job == p.job && p.key == *w.key.as_str());
        if !owner.parts.iter().any(gone) {
            return Ok(vec![]);
        }
        let mut parts = owner.parts.clone();
        let mut out = vec![];
        for p in room_parts(&self.design, &owner)?.into_iter().filter(|p| gone(&owner.parts[p.at]) && p.follows && !p.users.is_empty()) {
            let Some(mesh) = self.design.parts.held(p.part).and_then(|x| x.meshes().next()).cloned() else { continue };
            if p.users.len() < mesh.faces() as usize {
                self.replace_faces(p.part, &super::make::some_faces(&mesh, &p.users))?;
            }
            let o = &mut parts[p.at];
            let theirs = |m: &&SurfaceMark| p.surfaces.iter().any(|s| s.key == m.key && !s.follows);
            let marks: Vec<SurfaceMark> = o.surfaces.iter().flat_map(|l| l.iter()).filter(theirs).map(|m| SurfaceMark { users: true, ..m.clone() }).collect();
            out.push((o.key.clone(), marks.iter().map(|m| KeptOwned { job: o.job, key: m.key.to_string(), state: OwnedState::Edited }).collect()));
            *o = OwnedPart { written: Some(Arc::default()), surfaces: Some(Arc::new(marks)), ..o.clone() };
        }
        if !out.is_empty() {
            self.set_owned(key, parts);
        }
        Ok(out)
    }

    /// The parts a room or link owns, with the frame they are kept in.
    pub fn owner(&self, key: &Text) -> Result<Owner, SohError> {
        owner_of(&self.companion, &key.to_string())
    }

    /// Puts another list in the place of a room's or link's owned parts.
    pub fn set_owned(&mut self, key: &Text, parts: Vec<OwnedPart>) {
        let was = self.rooms().rooms.get(key).cloned();
        self.change_rooms(|e| {
            if let Some(r) = e.rooms.get(key).cloned() {
                e.rooms.insert(key.clone(), Arc::new(RoomRecord { parts, ..(*r).clone() }));
            } else if let Some(l) = e.links.get(key).cloned() {
                e.links.insert(key.clone(), Arc::new(RoomLink { parts, ..(*l).clone() }));
            }
        });
        // Its shape is the same.
        if let (Some(was), Some(now)) = (was, self.rooms().rooms.get(key)) {
            super::shape::carry_shells(&was, now);
        }
    }

    /// Moves parts whole. Everything the companion says of them goes along, as when the Model tools move them: a room all
    /// of whose parts move takes its frame (companion/rooms.rs `follow_rooms`). A caller that moves a room sets its frame after this, from the one at the start: a room with no
    /// parts, or with an edited one, may not have gone along.
    pub fn move_parts(&mut self, ids: &[PartId], m: &Mat4) -> Result<(), SohError> {
        let (design, told) = transform_parts(&self.design, ids, m)?;
        self.companion = follow_parts(&self.companion, ids, m)?;
        self.motions.extend(ids.iter().map(|part| HullMotion::Rigid { part: *part, m: *m }));
        self.take(design, &told);
        Ok(())
    }

    /// Adds a part, and gives its number.
    pub fn add(&mut self, part: &Arc<Part>) -> Result<PartId, SohError> {
        let (design, told) = add_part(&self.design, part)?;
        let id = told.ids.as_ref().and_then(|i| i.added.first().copied()).unwrap_or(part.id);
        self.take(design, &told);
        Ok(id)
    }

    /// Deletes a part on the user's word: a room's contents, or a part they picked.
    pub fn delete(&mut self, id: PartId) -> Result<(), SohError> {
        let (design, told) = delete_part(&self.design, id)?;
        self.after(design, &told)
    }

    /// Gives a part other faces: a wall with an opening cut or healed. Its settings stay.
    pub fn replace_faces(&mut self, id: PartId, faces: &Arc<Mesh>) -> Result<(), SohError> {
        let (design, told) = replace_geometry(&self.design, id, faces, &ReplaceGeometryOpts::default())?;
        self.take(design, &told);
        Ok(())
    }

    /// Takes what another edit's function made of the design (`add_lift`, `add_boarding_ramp`, `set_operator_place`, ...). The
    /// entries of parts it removed are dropped as the edit's own.
    pub fn after(&mut self, design: Arc<Design>, told: &ChangeEvent) -> Result<(), SohError> {
        let along = self.removed(told)?;
        self.take(design, told);
        self.take_along(along)
    }

    /// Deletes what there was for the sake of parts that went alone (companion/drop.rs `made_for`).
    fn take_along(&mut self, ids: Vec<PartId>) -> Result<(), SohError> {
        for id in ids {
            if self.design.parts.held(id).is_some() {
                self.delete(id)?;
            }
        }
        Ok(())
    }

    /// Says that part `new` was made from the faces that part `of` had when the edit began, moved by `m`: their marks go with them.
    pub fn made_from(&mut self, new: PartId, of: PartId, m: &Mat4) {
        self.made_from.push(MadeFrom { new, of, m: *m });
    }

    /// Says that room `now` was made of room `was`, or that `was` is part of it since: it stands in the same group.
    pub fn room_as(&mut self, was: &Text, now: &Text) {
        self.rooms_as.push((was.clone(), now.clone()));
    }

    /// Takes what a hull tool made of the design so far. What it deleted, the user deleted.
    pub fn after_tool(&mut self, made: Made<'_>) -> Result<(), SohError> {
        let (design, told, motions, made_from) = made.of_the_parts();
        let gone = told.ids.as_ref().map_or(&[][..], |i| &i.removed);
        self.companion = drop_removed_parts(&self.companion, gone, &[])?;
        self.motions.extend(motions);
        self.made_from.extend(made_from);
        self.take(design, &told);
        Ok(())
    }

    /// Takes removed parts out of the records. Gives what was there for their sake alone, to go once the design is without them.
    fn removed(&mut self, told: &ChangeEvent) -> Result<Vec<PartId>, SohError> {
        let gone = told.ids.as_ref().map_or(&[][..], |i| &i.removed);
        if gone.is_empty() {
            return Ok(vec![]);
        }
        let along = made_for(&self.companion, &gone.iter().copied().collect());
        let hung: Vec<PartId> = self.companion.rooms.iter().flat_map(|e| e.rooms.values()).flat_map(|r| &r.uses).filter(|u| gone.contains(&u.to) && !gone.contains(&u.part)).map(|u| u.part).collect();
        self.companion = drop_removed_parts(&self.companion, gone, gone)?;
        self.companion = untie_parts(&self.companion, &gone.iter().copied().collect());
        self.own.extend_from_slice(gone);
        if !hung.is_empty() {
            let note = not_attached(&self.design, &hung);
            self.note(note);
        }
        Ok(along)
    }

    fn take(&mut self, design: Arc<Design>, told: &ChangeEvent) {
        self.change = merge_changes(&self.change, told);
        self.design = design;
    }

    // ---------------------------------------------------------------- the answer

    /// A sentence for the answer, once. The builders this calls give theirs as part of one (build/door_builder.rs DOOR_NO_POCKET_NOTE), so it
    /// gets its capital and its full stop here.
    pub fn note(&mut self, text: impl Into<String>) {
        let mut text = text.into();
        // Not a part's key, such as p1.2.
        if text.split(' ').next().is_some_and(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_lowercase() || c == '\'')) {
            text[..1].make_ascii_uppercase();
        }
        if text.ends_with(|c: char| c.is_alphanumeric() || c == ')') {
            text.push('.');
        }
        if !self.change.notes.contains(&text) {
            self.change.notes.push(text);
        }
    }

    /// A note that somebody's work is gone. The app shows `short` in its status bar, whichever tool made the step.
    pub(super) fn warn(&mut self, note: String, short: String) {
        self.note(note.clone());
        if !self.change.warnings.iter().any(|w| w.note == note) {
            self.change.warnings.push(NoteWarning { note, short, parts: None });
        }
    }

    /// Does something and leaves out what it has to say.
    pub fn quietly<T>(&mut self, f: impl FnOnce(&mut Work) -> Result<T, SohError>) -> Result<T, SohError> {
        let (said, warned) = (self.change.notes.len(), self.change.warnings.len());
        let out = f(self);
        self.change.notes.truncate(said);
        self.change.warnings.truncate(warned);
        out
    }

    /// Does several things to the record, and has all that they want made again (make.rs `remake`) made at the end, once: a room that ten of them stand at is then not made ten
    /// times. Until then the parts are as they were, so nothing in `f` may need them made.
    pub fn made_once<T>(&mut self, f: impl FnOnce(&mut Work) -> Result<T, SohError>) -> Result<T, SohError> {
        if self.later.is_some() {
            return f(self);
        }
        self.later = Some(Remake::default());
        let out = f(self);
        let mut what = self.later.take().unwrap_or_default();
        let out = out?;
        let e = self.rooms();
        what.rooms.retain(|k| e.rooms.get(k).is_some());
        what.links.retain(|k| e.links.get(k).is_some());
        if !(what.rooms.is_empty() && what.links.is_empty()) {
            remake(self, &what)?;
        }
        Ok(out)
    }

    /// Whether `what` waits for the end of `made_once`. One that brings parts back is about those alone, and doesn't.
    pub(super) fn puts_off(&mut self, what: &Remake) -> bool {
        let Some(all) = self.later.as_mut().filter(|_| what.bring_back.is_empty()) else { return false };
        for k in &what.rooms {
            let quiet = what.quiet.contains(k);
            if !all.rooms.contains(k) {
                all.rooms.push(k.clone());
                if quiet {
                    all.quiet.push(k.clone());
                }
            } else if !quiet {
                all.quiet.retain(|x| x != k);
            }
        }
        for k in &what.links {
            if !all.links.contains(k) {
                all.links.push(k.clone());
            }
        }
        true
    }

    pub fn notes(&mut self, all: impl IntoIterator<Item = String>) {
        all.into_iter().for_each(|n| self.note(n));
    }

    /// The same for an edit that has more to say in the companion once this is done.
    pub fn finish_with<'a>(mut self, before: &State, record: impl FnOnce(Arc<Companion>) -> Result<Arc<Companion>, SohError>) -> Result<Made<'a>, SohError> {
        self.companion = record(self.companion.clone())?;
        Ok(self.finish(before))
    }

    /// What the op's `run` gives.
    pub fn finish<'a>(mut self, before: &State) -> Made<'a> {
        self.notes(super::platforms::not_cut_anew(before, &self.design, &self.companion));
        let Work { design, companion, change, own, motions, made_from, rooms_as, .. } = self;
        let there = companion.rooms.clone();
        let is = |k: &Text| there.as_ref().is_some_and(|e| e.rooms.get(k).is_some());
        let companion = rooms_now(&companion, &|k| std::iter::once(k).chain(rooms_as.iter().filter(|x| x.0 == *k).map(|x| &x.1)).filter(|k| is(k)).cloned().collect());
        let told = if Arc::ptr_eq(&design, before.design()) { ChangeEvent::companion(vec![]).with_notes(change.notes) } else { change };
        let motions = motions_with_reseats(before.design(), &design, motions);
        // Panel lines are put back on what is left of the hull they lay over. A room's own part that went was no hull of theirs.
        let hull_or_there = |m: &HullMotion| design.parts.held(m.part()).is_some() || before.design().parts.held(m.part()).is_some_and(|p| p.ty == HULL);
        let motions = motions.into_iter().filter(hull_or_there).collect();
        // The runner has dropped the removed parts' entries from its own copy; `companion` has had the same done, and more.
        // What the reader of the file would keep aside is never written: the room would be gone at the next open, with the way back.
        let was = before.companion().rooms.clone();
        let read_again = move |_, _: &Arc<Design>| match companion.rooms.as_ref().and_then(|now| unreadable(now, was.as_ref())) {
            None => crate::companion::drop::drop_empty_copies(&companion),
            Some(why) => Err(SohError::new(format!("this can't be done, because Drydock couldn't read the result again from the saved ship: {why}. Nothing was changed."))),
        };
        Made::new(design, told).moving(motions).made_from(made_from).accounting_for(own).recording(read_again)
    }
}

/// A part deleted by the user with what was made for it: the barrier that stops people at it, or the inner side of a window with a light of its
/// own, whichever side was picked. The rooms whose light it had a part in are made again. None where there is nothing but the part.
pub(crate) fn deleted_with_its_own<'a>(before: &State, id: PartId) -> Result<Option<(Made<'a>, Vec<PartId>)>, SohError> {
    let c = before.companion();
    if c.rooms.is_none() || before.design().parts.held(id).is_none() {
        return Ok(None);
    }
    let mut all: Ids = [id].into();
    all.extend(super::dim_fixes::panes(c).filter(|x| x.1 == id).map(|x| x.0));
    all.extend(made_for(c, &all));
    all.retain(|x| before.design().parts.held(*x).is_some());
    let lit = super::dim_fixes::rooms_with_fixes_on(c, &all);
    let mut canopies: Vec<PartId> = all.iter().copied().filter(|x| super::canopy::is_canopy_window(before, *x)).collect();
    canopies.sort_unstable();
    if all.len() == 1 && lit.is_empty() && canopies.is_empty() {
        return Ok(None);
    }
    let mut along: Vec<PartId> = all.iter().copied().filter(|x| *x != id).collect();
    along.sort_unstable();
    let mut w = Work::begin(before)?;
    // Capture overlapping rooms and canopy cut records while the canopy windows still exist in `design()`.
    let canopy_rooms = super::canopy::rooms_near_canopies(&w, &canopies);
    let saved_canopies = (!canopies.is_empty()).then(|| {
        super::canopy::canopy_records(&w.rooms())
            .into_iter()
            .map(|mut rec| {
                rec.cuts.retain(|c| !all.contains(&c.part));
                rec.skip = rec.skip.filter(|s| !all.contains(s));
                rec
            })
            .collect::<Vec<_>>()
    });
    let (mut design, mut told) = delete_part(before.design(), id)?;
    for x in &along {
        let (next, more) = delete_part(&design, *x)?;
        (design, told) = (next, merge_changes(&told, &more));
    }
    w.after_tool(Made::new(design, told))?;
    if let Some(recs) = saved_canopies {
        // Restore cut records temporarily so LIFO hull healing can close deleted canopies' cutouts;
        // `heal_canopy_cuts` drops each deleted canopy's record as it heals it.
        super::canopy::write_canopy_records(&mut w, &recs);
        let mut recut_links = vec![];
        for (i, &win) in canopies.iter().enumerate() {
            let extra = if i + 1 == canopies.len() { &canopy_rooms[..] } else { &[] };
            for k in super::canopy::heal_canopy_cuts(&mut w, win, extra)? {
                if !recut_links.contains(&k) {
                    recut_links.push(k);
                }
            }
        }
        if !recut_links.is_empty() {
            super::cuts::cut_again(&mut w, recut_links)?;
        }
    }
    let mut rem = lit;
    rem.retain(|k| !canopy_rooms.contains(k));
    if !rem.is_empty() {
        super::make::remake(&mut w, &super::make::Remake { rooms: rem.clone(), quiet: rem, ..Default::default() })?;
    }
    Ok(Some((w.finish(before), along)))
}

/// Why the rooms of this ship can't be changed: its record was kept as it was read, since this Drydock can't use it. A draft for the
/// owner's text pass.
pub fn rooms_locked(c: &Companion) -> Option<&'static str> {
    let v = c.unused.as_ref()?.rooms_value.as_ref()?;
    let newer = matches!(v, Value::Obj(m) if matches!(m.get("v"), Some(Value::Num(v)) if *v > 1.0));
    Some(if newer {
        "The rooms of this ship were made by a newer Drydock, so they can't be changed here. They are kept as they are, and everything else in the ship can be changed."
    } else {
        "Drydock's own record of this ship's rooms can't be read, so its rooms can't be changed. The record is kept as it is, and everything else in the ship can be changed."
    })
}

/// Says that these hang on nothing any more. A draft for the owner's text pass.
pub(super) fn not_attached(d: &Design, parts: &[PartId]) -> String {
    let names: Vec<String> = parts.iter().map(|id| d.parts.held(*id).map_or_else(|| format!("part {id}"), |p| describe_part(p))).collect();
    let (is, it) = if parts.len() == 1 { ("is", "it was") } else { ("are", "they were") };
    format!("{} {is} no longer attached: the part {it} on is gone.", super::shape::listed(&names))
}

/// `Work::key` on a companion, for the questions.
pub fn room_key(c: &Companion, room: &RoomRef) -> Result<Text, SohError> {
    let all = || c.rooms.iter().flat_map(|e| e.rooms.iter());
    match room {
        RoomRef::Key(k) => all().find(|(x, _)| *x == k).map(|(k, _)| k.clone()).ok_or_else(|| no_such("room", k)),
        RoomRef::Part(id) => {
            let owned = |r: &RoomRecord| r.parts.iter().any(|p| p.part == Some(*id));
            let named = |r: &RoomRecord| !r.belongs.remove.contains(id) && room_part_ids(r).any(|p| p == *id);
            let found = all().find(|(_, r)| owned(r)).or_else(|| all().find(|(_, r)| named(r)));
            found.map(|(k, _)| k.clone()).ok_or_else(|| SohError::new(format!("part {id} is in no room Drydock keeps track of. Add it to one, or keep track of its room, or of the part as one, first. Nothing was changed.")))
        }
    }
}
