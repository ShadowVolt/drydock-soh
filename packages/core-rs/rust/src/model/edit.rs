// SPDX-License-Identifier: MIT
//! An edit: the one way a design or its companion changes, whether the user or Claude asked for it.
//!
//! `run` takes the state and gives the new one, the design and the companion in one step. A list hands the state on, so a
//! later edit sees what an earlier one recorded, and stays all or nothing. A preview is the same call without the undo
//! step. (api/index.ts commandOf, commandOfEdits and commandOfCompanionEdit, and model/document.ts `outcome`, whose two
//! halves are one here.)
//!
//! **An op** is a type with its arguments as fields and `Op` for its code, made by its row's maker (op_table.rs). It says
//! what it made of the design, and gives a closure for what it records in the companion. The closure takes the companion
//! after the runner's own work (below) and holds whatever the design half found out, so nothing is kept in the op itself
//! and one op can run many times:
//! ```ignore
//! fn run(&self, before: &State, cx: &mut Cx) -> Result<Made<'_>, SohError> {
//!     let (design, id) = add_copy(before.design(), self.id)?;
//!     Ok(Made::new(design, ChangeEvent::parts(vec![id], vec![], vec![])).recording(move |c, _| link(c, self.id, id)))
//! }
//! ```
//! An op that calls another op's work calls that one's function on the design (`transform_parts(d, ..)`).
//!
//! **What the runner does for every edit,** so no op can forget it: refuses a building; lets the overlays follow the hull
//! the edit moved, and what stands on a drawn form go along with it; drops the companion's entries of the parts it removed; runs the closure; carries the UV marks on moved
//! points, onto faces cut anew and onto parts made from others; gives copies of a drawn part its drawing, and a drawn form the cuts made in it as steps
//! (build/hull/steps.rs); drops the overlay marks of parts that are gone; names the companion's changed sections; warns when live
//! symmetry was turned off.
//!
//! **A wrapper** (withSymmetry, withLinked) runs its edits with `Cx::inside_wrapper`. There each edit still has all of the
//! above but the follow of overlays and of what stands on a form, which the wrapper has once, for the motions of them all, with the companion they
//! left, and the steps, which are the wrapper's as a whole.
//! What became of a UV pin is said once too, at the wrapper's end: withSymmetry makes the far half anew, so a pin that an
//! edit carried off there may have its corner back (`PinTrail`).

use crate::api::plain::refuse_building;
use crate::build::body::make::{printed, without_lines, LOSE_LINES};
use crate::build::body::tools::OnNet;
use crate::build::hull::bodies::follow_bodies;
use crate::build::hull::forms::joined_cuts;
use crate::build::hull::overlay_follow::{drop_gone_overlay_marks, follow_overlays, gone_overlay_marks, motion_by_points, with_follow, CarriedMarks, FollowOverlaysO};
use crate::companion::face_marks::{marks_by_face, FacesFrom};
use crate::build::hull::steps;
use crate::build::hull::lying::Diagonals;
use crate::build::hull::symmetry::{Symmetry, SymmetryLink};
use crate::companion::drawings::{copy_drawings, drawings_by_new};
use crate::companion::drop::drop_removed_parts;
use crate::companion::folding::out_by_new;
use crate::companion::groups::{copy_groups, joined_by_new};
use crate::companion::surface_uv_follow::{dropped_pins_note, lost_mask_notes, pins_given_back, trails_on, trails_still_pinned, with_pins_back, PinPlane, PinStep, PinTrail};
use crate::companion::{changed_keys, empty_companion, BakedLight, Companion, ProbeEnd, SavedProbe, UvPin};
use crate::interior::room_light::{baked_in, told_of_copies};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{Part, PartId};
use crate::js::json::{Key, Map};
use crate::js::map::JsMap;
use crate::model::args::{quoted, Args};
use crate::model::change::{merge_changes, parts_between, with_symmetry_off, ChangeEvent, ChangeKind};
use crate::model::commands::add_part;
use crate::model::faces_kept::faces_kept;
use crate::model::gear_kept::gear_kept;
use crate::model::hull_motion::{FaceRun, HullMotion, MadeFrom};
use crate::model::op_table::{find, maker, names, OpRow, Side};
use crate::format::header::PALETTE_SIZE;
use crate::interior::canopy_follow::WindowsFollow;
use crate::interior::holes_follow::HolesFollow;
use crate::texture::make_room::{climb_with, Around};
use crate::texture::surface_state::SurfaceSources;
use crate::wire::{EditNamed, Value};
use std::cell::RefCell;
use std::sync::Arc;

/// A design and its companion, always together.
#[derive(Clone)]
pub struct State {
    design: Arc<Design>,
    companion: Arc<Companion>,
    /// No companion was given: the one here is empty because nobody knows what the design's own holds.
    alone: bool,
}

impl State {
    pub fn new(design: Arc<Design>, companion: Arc<Companion>) -> State {
        State { design, companion, alone: false }
    }

    /// A design given without its companion, for the edits that can do without: it has the empty one.
    pub fn alone(design: Arc<Design>) -> State {
        State { design, companion: empty_companion(), alone: true }
    }

    /// This one with another design and companion.
    pub(crate) fn with(&self, design: Arc<Design>, companion: Arc<Companion>) -> State {
        State { design, companion, alone: self.alone }
    }

    /// The companion, for an edit that would say something false of the design without it: refused in `why`'s words when none was given.
    pub fn given_companion(&self, why: impl FnOnce() -> String) -> Result<&Arc<Companion>, SohError> {
        if self.alone { Err(SohError::new(why())) } else { Ok(&self.companion) }
    }

    pub fn design(&self) -> &Arc<Design> {
        &self.design
    }

    pub fn companion(&self) -> &Arc<Companion> {
        &self.companion
    }

    /// The same two objects.
    pub fn same(&self, o: &State) -> bool {
        self.design.rev == o.design.rev && Arc::ptr_eq(&self.companion, &o.companion)
    }
}

/// What an edit is given besides the state.
#[derive(Default)]
pub struct Cx {
    /// Inside a wrapper: the motions its edits have made so far, for the wrapper's one follow.
    wrapped: Option<Vec<HullMotion>>,
    /// The design the last edit inside a wrapper left.
    last: Option<Arc<Design>>,
    /// Inside a wrapper: the UV pins its edits have carried so far.
    trails: Vec<PinTrail>,
    /// What a wrapper's own edits left behind: their last design, their motions, and the pins they carried.
    inner: Option<(Arc<Design>, Vec<HullMotion>, Vec<PinTrail>)>,
    /// The parts that went with another one that an edit of this call deleted.
    along: Vec<PartId>,
    /// Inside a withSymmetry: the parts it keeps alike on both sides, each about its plane.
    alike: Vec<(PartId, Symmetry)>,
    /// Where a cut that is made again keeps the points on the diagonals of bent sides; None for one that finds out by itself what lies on its part.
    diagonals: Option<Diagonals>,
}

impl Cx {
    /// For cuts that are made again (build/hull/steps.rs).
    pub(crate) fn of_cuts_again(diagonals: Diagonals) -> Cx {
        Cx { diagonals: Some(diagonals), ..Cx::default() }
    }

    pub(crate) fn diagonals(&self) -> Option<&Diagonals> {
        self.diagonals.as_ref()
    }

    pub fn went_along(&mut self, ids: &[PartId]) {
        self.along.extend(ids);
    }

    pub fn has_gone_along(&self, id: PartId) -> bool {
        self.along.contains(&id)
    }

    pub fn is_inside_wrapper(&self) -> bool {
        self.wrapped.is_some()
    }

    /// The plane about which part `id` is to be the same on both sides after the edit. The tools of a body do both halves themselves (build/body/tools.rs).
    pub fn alike(&self, id: PartId) -> Option<&Symmetry> {
        self.alike.iter().find(|x| x.0 == id).map(|x| &x.1)
    }

    /// Runs `f` with the parts of `links` kept alike. A twin's link keeps no part alike in itself.
    pub fn keeping_alike<T>(&mut self, links: &[SymmetryLink], f: impl FnOnce(&mut Cx) -> T) -> T {
        let own = links.iter().filter(|l| l.twin.is_none()).map(|l| (l.part, l.s.clone())).collect();
        let outer = std::mem::replace(&mut self.alike, own);
        let out = f(self);
        self.alike = outer;
        out
    }

    /// Runs a wrapper's own edits, and gives the motions they made beside what `f` gives. A wrapper inside another hands
    /// its motions on as any edit does: in what it made.
    pub fn inside_wrapper<T>(&mut self, f: impl FnOnce(&mut Cx) -> Result<T, SohError>) -> Result<(T, Vec<HullMotion>), SohError> {
        let outer = self.wrapped.replace(vec![]);
        let outer_trails = std::mem::take(&mut self.trails);
        self.last = None;
        let r = f(self);
        let trails = std::mem::replace(&mut self.trails, outer_trails);
        let motions = std::mem::replace(&mut self.wrapped, outer).unwrap_or_default();
        self.inner = self.last.take().map(|d| (d, motions.clone(), trails));
        Ok((r?, motions))
    }
}

/// What an edit records in the companion, given the one the runner made ready and the design the edit made.
type Record<'a> = Box<dyn FnOnce(Arc<Companion>, &Arc<Design>) -> Result<Arc<Companion>, SohError> + 'a>;

/// What an op made of a state.
pub struct Made<'a> {
    design: Arc<Design>,
    told: ChangeEvent,
    companion: Option<Arc<Companion>>,
    removed_here: Vec<PartId>,
    motions: Vec<HullMotion>,
    made_from: Vec<MadeFrom>,
    face_runs: Vec<FaceRun>,
    planes: Option<JsMap<u32, PinPlane>>,
    label: Option<String>,
    record: Option<Record<'a>>,
}

impl<'a> Made<'a> {
    pub fn new(design: Arc<Design>, told: ChangeEvent) -> Made<'a> {
        Made { design, told, companion: None, removed_here: vec![], motions: vec![], made_from: vec![], face_runs: vec![], planes: None, label: None, record: None }
    }

    /// The design it leaves.
    pub fn design(&self) -> &Arc<Design> {
        &self.design
    }

    /// The design as it was, by an edit that did nothing to it.
    pub fn unchanged(before: &State) -> Made<'a> {
        Made::new(before.design.clone(), ChangeEvent::nothing())
    }

    /// The same with the ship it made changed once more.
    pub fn with_design(mut self, f: impl FnOnce(&Arc<Design>) -> Arc<Design>) -> Made<'a> {
        self.design = f(&self.design);
        self
    }

    /// The same with one more part, and a note of it.
    pub fn adding(mut self, part: &Arc<Part>, note: impl FnOnce(PartId) -> String) -> Result<Made<'a>, SohError> {
        let (design, mut told) = add_part(&self.design, part)?;
        told.notes.push(note(part.id));
        let overlays = self.told.overlays.clone();
        self.told = ChangeEvent { overlays, ..merge_changes(&self.told, &told) };
        self.design = design;
        Ok(self)
    }

    /// What the edit records in the companion. It gives back the companion it was given when it changes nothing. The state
    /// before the edit, removed parts' entries and all, is the op's own `before`.
    pub fn recording(mut self, f: impl FnOnce(Arc<Companion>, &Arc<Design>) -> Result<Arc<Companion>, SohError> + 'a) -> Made<'a> {
        self.record = Some(Box::new(f));
        self
    }

    /// The parts this edit removes (or removes and adds again under the same id) whose place in a placed prop or a room its
    /// own record accounts for; every other one counts as the user's deletion.
    pub fn accounting_for(mut self, own: Vec<PartId>) -> Made<'a> {
        self.removed_here = own;
        self
    }

    /// How the edit moved the points of the parts it changed.
    pub fn moving(mut self, motions: Vec<HullMotion>) -> Made<'a> {
        self.motions = motions;
        self
    }

    /// Which of the parts it added were made from the faces of others: the marks on those go with them.
    pub fn made_from(mut self, from: impl IntoIterator<Item = MadeFrom>) -> Made<'a> {
        self.made_from.extend(from);
        self
    }

    /// Which faces it took over one by one, for what is marked on them: a face of `to` in a run has the marks of the one it was, and no other.
    pub fn taking_faces(mut self, runs: impl IntoIterator<Item = FaceRun>) -> Made<'a> {
        self.face_runs.extend(runs);
        self
    }

    /// For withSymmetry: the mirror plane of each part it made whole again, for the UV pins near it.
    pub fn mirrored_at(mut self, planes: JsMap<u32, PinPlane>) -> Made<'a> {
        self.planes = Some(planes);
        self
    }

    /// What Claude is told of it beside the notes (`ChangeEvent::told`).
    pub fn telling(mut self, told: impl IntoIterator<Item = String>) -> Made<'a> {
        self.told.told.extend(told);
        self
    }

    /// The undo step's name, when the edit can only tell it once it has run.
    pub fn named(mut self, label: String) -> Made<'a> {
        self.label = Some(label);
        self
    }

    /// What an edit that records nothing in the companion made: for one that goes on from there (interior/cuts.rs).
    pub fn of_the_parts(self) -> (Arc<Design>, ChangeEvent, Vec<HullMotion>, Vec<MadeFrom>) {
        (self.design, self.told, self.motions, self.made_from)
    }

    /// For a wrapper: the companion its own edits left, which the runner goes on from.
    pub fn after_edits(mut self, companion: Arc<Companion>) -> Made<'a> {
        self.companion = Some(companion);
        self
    }
}

pub trait Op: Send + Sync {
    /// The undo step's name.
    fn label(&self) -> String;
    /// The parts it moves whole, so their linked copies need no new faces (companion/links.rs `moved_whole_by`). A wrapper
    /// says what its own edits move.
    fn moves_whole(&self) -> crate::companion::links::MovedWhole {
        crate::companion::links::MovedWhole::These(crate::js::map::JsSet::new())
    }
    /// The part it makes a copy of, which is the first it adds: a group copied whole is a group again (companion/groups.rs).
    fn copies(&self) -> Option<PartId> {
        None
    }
    /// What it does to the points, lines and areas of a body, for an edit that has a way on those (build/body/tools.rs).
    fn on_net(&self) -> OnNet<'_> {
        OnNet::Nothing
    }
    /// The source images its caller read, by texture id: a picture among them is a file on the disk (texture/make_room.rs).
    fn sources(&self) -> Option<&SurfaceSources> {
        None
    }
    /// Pure: the same state gives the same answer. It gives `before`'s own design back when it changes nothing in it.
    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError>;
}

/// An edit as data: an op with its arguments, checked. Cheap to copy.
#[derive(Clone)]
pub struct Edit {
    /// None for a step of the core's own that no caller can name (a save's commit of the sheets).
    row: Option<&'static OpRow>,
    op: Arc<dyn Op>,
    /// The palette slots its arguments name by number, a bit each.
    slots: u16,
    /// `{ op, args }` as it was given, of one that a drawn form may have to remember (build/hull/steps.rs).
    given: Option<Arc<Value>>,
}

/// What the edits of one call may build from shapes, counted over them all. How it is spent is in build/shape_args.rs.
#[derive(Default)]
pub struct Budget {
    /// The triangles built from shapes so far.
    pub triangles: f64,
}

thread_local! {
    /// The one budget of every reading between two calls of `share_budget`.
    static SHARED: RefCell<Option<Budget>> = const { RefCell::new(None) };
}

/// From true to false every reading of edits spends one budget (withShapeBudget), so a script's edits, made one after
/// another, can't each build a full one. `spent`: the triangles it starts with as built.
pub fn share_budget(on: bool, spent: f64) {
    SHARED.set(on.then_some(Budget { triangles: spent }));
}

/// Reads edits with the budget that is shared now, or with one of their own.
pub fn with_budget<T>(f: impl FnOnce(&mut Budget) -> T) -> T {
    let shared = SHARED.take();
    let on = shared.is_some();
    let mut budget = shared.unwrap_or_default();
    let out = f(&mut budget);
    if on {
        SHARED.set(Some(budget));
    }
    out
}

impl Edit {
    /// A step of the core's own.
    pub fn internal(op: Arc<dyn Op>) -> Edit {
        Edit { row: None, op, slots: 0, given: None }
    }

    /// The edit `{ op, args }` a caller gave, checked: a name of the table, and arguments of the shapes its row asks for.
    pub fn read(v: Value, side: Side, budget: &mut Budget) -> Result<Edit, SohError> {
        let what = if side == Side::Design { "an edit" } else { "a companion edit" };
        let mut m = match v {
            Value::Obj(m) => m,
            Value::List(_) => Map::new(),
            _ => return Err(SohError::new(format!("{what} is {{ op, args }}: the edit's name and its arguments"))),
        };
        let row = match m.get("op") {
            Some(Value::Str(name)) => find(name).filter(|r| r.side == side),
            _ => None,
        };
        let Some(row) = row else {
            let what = &what[what.find(' ').map_or(0, |i| i + 1)..];
            return Err(SohError::new(format!("there is no {what} named {}; the {what}s are {}", quoted(m.get("op")), names(side))));
        };
        let args = m.insert("args".to_owned(), Value::Null).unwrap_or(Value::Undef);
        if side == Side::Companion {
            Edit::check_count(row, &args)?;
        }
        let slots = slots_named(row.name, &args);
        let given = steps::worth_keeping(row.name, &args);
        let mut args = Args::read(row, args, budget)?;
        Ok(Edit { row: Some(row), op: maker(row)?(&mut args, budget)?, slots, given })
    }

    /// A companion edit takes exactly its arguments.
    fn check_count(row: &OpRow, args: &Value) -> Result<(), SohError> {
        let Value::List(l) = args else { return Err(SohError::new(format!("{}: a companion edit's args must be an array: {}", row.name, row.signature()))) };
        match row.args.len() {
            n if n == l.len() => Ok(()),
            n => Err(SohError::new(format!("{} takes {n} argument{}, not {}", row.signature(), if n == 1 { "" } else { "s" }, l.len()))),
        }
    }

    pub fn row(&self) -> Option<&'static OpRow> {
        self.row
    }

    pub fn label(&self) -> String {
        self.op.label()
    }

    pub fn on_net(&self) -> OnNet<'_> {
        self.op.on_net()
    }

    pub fn moves_whole(&self) -> crate::companion::links::MovedWhole {
        self.op.moves_whole()
    }
}

/// The palette slots the arguments of edit `op` name by number, a bit each: what is on them must stay there while room is made for an
/// edit before it. Those of a wrapper's own edits count too.
fn slots_named(op: &str, args: &Value) -> u16 {
    /// The slots a value names in fields that hold one, at any depth.
    fn within(v: &Value) -> u16 {
        match v {
            Value::List(l) | Value::Set(l) => l.iter().fold(0, |a, x| a | within(x)),
            Value::Obj(m) => {
                let inner = m.get("args").zip(m.get("op")).map_or(0, |(args, op)| if let Value::Str(op) = op { slots_named(op, args) } else { 0 });
                m.iter().fold(inner, |a, (k, v)| {
                    let holds_one = matches!(k, Key::Str(k) if matches!(&**k, "texIndex" | "slot" | "replaceSlots"));
                    a | if holds_one { slots(v) } else { within(v) }
                })
            }
            _ => 0,
        }
    }
    /// A slot's number, or a list of them.
    fn slots(v: &Value) -> u16 {
        match v {
            Value::Num(n) if (0.0..PALETTE_SIZE as f64).contains(n) => 1 << *n as u16,
            Value::List(l) => l.iter().fold(0, |a, x| a | slots(x)),
            _ => 0,
        }
    }
    // The slots of the parts these bring are those of another design.
    if matches!(op, "placeProps" | "updateProps" | "revertPropOverrides" | "duplicatePlacedProps" | "placeKit" | "pasteParts" | "placeRoom" | "saveRoom") {
        return 0;
    }
    let Value::List(l) = args else { return within(args) };
    // The edits of the palette give theirs in place.
    let first = match op {
        "setPaletteSlot" | "freeSlot" | "pinSlot" => 1,
        "moveSlot" | "mergeSlots" => 2,
        _ => 0,
    };
    let into = l.get(1).filter(|_| op == "freeSlot").and_then(|o| if let Value::Obj(m) = o { m.get("into") } else { None }).map_or(0, slots);
    l.iter().take(first).fold(into, |a, v| a | slots(v)) | within(args)
}

/// A state after an edit, and what the edit said.
pub struct Done {
    pub state: State,
    pub told: ChangeEvent,
    /// The removed parts the edit's own record accounts for.
    pub removed_here: Vec<PartId>,
    /// How it moved the points of the parts it changed.
    pub motions: Vec<HullMotion>,
    /// The undo step's name.
    pub label: String,
    /// Each part it copied, and the copy.
    pub copies: Vec<(PartId, PartId)>,
}

/// The state after one edit. A refusal leaves nothing changed: `before` is only read.
pub fn run(edit: &Edit, before: &State, cx: &mut Cx) -> Result<Done, SohError> {
    let mut done = run_in_list(edit, before, 0, cx)?;
    group_copies(&mut done, before, cx);
    done.told.notes.extend(lost_mask_notes(before.design(), before.companion(), done.state.design(), done.state.companion()));
    Ok(done)
}

/// The groups of what a whole step copied, once: a wrapper's edits hand theirs on to nobody, as it copies no parts.
fn group_copies(done: &mut Done, before: &State, cx: &Cx) {
    if done.copies.is_empty() || cx.is_inside_wrapper() {
        return;
    }
    done.state.companion = copy_groups(&done.state.companion, &done.copies);
    done.told.companion = changed_keys(&before.companion, &done.state.companion);
}

/// An edit on the ship, and when it is refused for want of palette slots, on the ship with room made for it: one step for the user.
/// `later`: the slots that edits after it name by number, which are to mean what they mean now.
fn run_in_list(edit: &Edit, before: &State, later: u16, cx: &mut Cx) -> Result<Done, SohError> {
    if cx.is_inside_wrapper() {
        // The wrapper is run again as a whole.
        return run_on(edit, before, cx);
    }
    let around = Around { named: edit.slots | later, own: edit.slots, sources: edit.op.sources() };
    let (mut done, room) = climb_with(before, &around, &mut |s| run_on(edit, s, cx))?;
    if let Some(room) = room {
        done.told = merge_changes(&room.told(before), &done.told);
        done.told.companion = changed_keys(&before.companion, &done.state.companion);
    }
    Ok(done)
}

fn run_on(edit: &Edit, before: &State, cx: &mut Cx) -> Result<Done, SohError> {
    let (mut done, made_from) = run_once(edit, before, cx)?;
    if cx.is_inside_wrapper() {
        return Ok(done);
    }
    // The hole of a door goes with the wall it is in, whatever tool moved that. No edit is refused for it.
    if let Some(follow) = HolesFollow::asked(before, &done) {
        if let Ok((after, _)) = run_once(&Edit::internal(Arc::new(follow)), &done.state, cx) {
            done.told = merge_changes(&done.told, &after.told);
            done.state = after.state;
            done.told.companion = changed_keys(&before.companion, &done.state.companion);
        }
    }
    if !WindowsFollow::is_asked(before, &done.state, &made_from) {
        return Ok(done);
    }
    // A window that cuts a hull, its shape and its hole go together, whatever tool changed one of them.
    let whole_ship = matches!(edit.moves_whole(), crate::companion::links::MovedWhole::All);
    let follow = Edit { row: find("setCanopyWindow"), op: Arc::new(WindowsFollow { before: before.clone(), made_from, whole_ship }), slots: 0, given: None };
    let (after, _) = run_once(&follow, &done.state, cx)?;
    if !after.state.same(&done.state) {
        done.told = merge_changes(&done.told, &after.told);
        done.motions.extend(after.motions);
        done.state = after.state;
        done.told.companion = changed_keys(&before.companion, &done.state.companion);
    }
    Ok(done)
}

/// One edit and what follows it, but for the windows. With it, which parts it made of others.
fn run_once(edit: &Edit, before: &State, cx: &mut Cx) -> Result<(Done, Vec<MadeFrom>), SohError> {
    if let Some(row) = edit.row {
        refuse_building(before.design.head.design_type, row.name)?;
    }
    cx.inner = None;
    let made = edit.op.run(before, cx)?;
    // A wrapper's own edits have carried the marks on the points they moved: only what it did itself, from the design they
    // left, is still to be carried.
    let (left, carried, trails) = cx.inner.take().map_or_else(|| (before.design.clone(), vec![], None), |(d, m, t)| (d, m, Some(t)));
    let wrapper = trails.is_some();
    let step = PinStep { before: left, after: made.design.clone(), planes: made.planes };
    let (mut design, mut told) = (made.design, made.told);
    // Before the overlays that follow are among them.
    let made_of = told.ids.as_ref().map_or_else(Vec::new, |ids| ids.changed.clone());
    let from = made.companion.as_ref().unwrap_or(&before.companion);
    let mut motions: Vec<HullMotion> = made.motions.iter().map(|m| motion_by_points(m, &before.design, &design)).collect();
    // scaleShip and transformDesign move every part together: the overlays among them are put back at their height, and
    // their own records carry the marks.
    let every_part = edit.row.is_some_and(|r| matches!(r.name, "scaleShip" | "transformDesign"));
    let mut followed = None;
    if let Some(of) = &mut cx.wrapped {
        of.extend_from_slice(&motions);
    } else if edit.row.is_some_and(OpRow::follows) && !motions.is_empty() {
        // The overlays are marked in the companion the wrapped edits left, or in the one before a plain edit.
        let f = follow_overlays(&before.design, &design, from, &motions, &FollowOverlaysO { hosts_follow: Some(every_part) })?;
        told = with_follow(&told, &f);
        design = f.design.clone();
        followed = Some(f);
        // Then the bodies that stand on a drawn form, with the panel lines on them.
        if let Some(along) = follow_bodies(&before.design, &design, from, &motions, &told)? {
            (design, told) = (along.design, along.told);
            motions.extend(along.motions);
        }
    }
    // Faces that no longer lie flat, or hang together, come apart.
    design = faces_kept(&before.design, &design)?;
    // A picked firing point stays when its station moves, and goes with the part it was picked on (build/firing_point.rs).
    if !wrapper && !every_part {
        crate::build::firing_point::follow_moves(before, &mut design, &mut told, &made.motions)?;
    }
    let marks = CarriedMarks { step, motions: if every_part { &[] } else { &motions }, carried: &carried, followed: followed.as_ref(), made_from: &made.made_from, from };
    let was = pins_of(&before.companion);
    let (mut gone, mut carried_pins) = marks.pins(from)?;
    let mut back = vec![];
    if let Some(trails) = trails {
        carried_pins = trails_on(trails_still_pinned(trails, pins_of(from)), carried_pins);
        back = pins_given_back(&mut carried_pins, was, &before.design, &design, marks.places());
        gone = carried_pins.iter().filter(|t| t.now.is_empty()).map(|t| t.from.clone()).collect();
        gone.sort_by_key(|p| was.iter().position(|q| q == p).unwrap_or(was.len()));
    }
    if cx.is_inside_wrapper() {
        let so_far = trails_still_pinned(std::mem::take(&mut cx.trails), was);
        cx.trails = trails_on(so_far, carried_pins);
    } else {
        told.notes.extend(dropped_pins_note(&gone));
    }
    told.notes.extend(gone_overlay_marks(Some(from), &design).iter().map(|id| format!("part {id}'s overlay mark was dropped: the part is gone")));

    let removed = match (&told.kind, &told.ids) {
        (ChangeKind::Companion, _) => vec![],
        (_, Some(ids)) => ids.removed.clone(),
        (_, None) => parts_between(&before.design, &design).removed,
    };
    let kept = drop_removed_parts(from, &removed, &made.removed_here)?;
    let mut companion = match made.record {
        Some(f) => f(kept.clone(), &design)?,
        None => kept.clone(),
    };
    companion = with_pins_back(&marks.carry(&companion, &design)?, &back, was);
    if wrapper {
        companion = marks.give_back(companion, before, &design);
    }
    companion = copy_drawings(drop_gone_overlay_marks(&companion, &design), &before.companion, &design, &made.made_from);
    let copies = match (edit.op.copies(), told.ids.as_ref().and_then(|ids| ids.added.first())) {
        (Some(of), Some(copy)) => vec![(of, *copy)],
        _ => vec![],
    };
    // What a part was cut into, or made into, stays in its group.
    if let Some(ids) = told.ids.as_ref().filter(|_| edit.row.is_some_and(|r| matches!(r.name, "slicePart" | "separateParts" | "makeDoorFromPart" | "makeDoor" | "makeGear"))) {
        let from: Vec<PartId> = if ids.removed.is_empty() { made_of.clone() } else { ids.removed.clone() };
        companion = joined_by_new(&companion, &before.companion, &from, &ids.added);
    }
    // What a piece of landing gear that is taken out was cut into is that piece still.
    if let Some(ids) = told.ids.as_ref().filter(|_| edit.row.is_some_and(|r| matches!(r.name, "slicePart" | "separateParts"))) {
        let from = if ids.removed.is_empty() { &made_of } else { &ids.removed };
        companion = out_by_new(&companion, &before.companion, from, &ids.added);
    }
    if let Some((op, ids)) = edit.row.map(|r| r.name).filter(|op| matches!(*op, "joinParts" | "slicePart" | "separateParts")).zip(told.ids.as_ref()) {
        companion = drawings_by_new(companion, &before.companion, op, ids);
        if op == "joinParts" {
            told.notes.extend(joined_cuts(&before.companion, &made_of, &ids.removed));
        }
    }
    // A body can't keep its lines through some tools: they go, and a note says so.
    if let Some(op) = edit.row.map(|r| r.name).filter(|op| LOSE_LINES.contains(op) && before.companion.drawings.is_some()) {
        companion = without_lines(companion, before, &design, op, &mut told);
    }
    // So is the light that was baked into what was copied: what this ship had, or a prop of its libraries.
    if let Some(ids) = told.ids.as_ref().filter(|_| told.kind != ChangeKind::Companion) {
        let props = edit.row.is_some_and(|r| matches!(r.name, "updateProps" | "revertPropOverrides"));
        let kept = companion.props.clone();
        let of_props = kept.iter().flat_map(|p| p.libraries.values()).flat_map(|l| l.cache.values()).filter_map(|p| p.baked.as_deref());
        let from: Vec<&BakedLight> = baked_in(&before.companion).into_iter().chain(of_props).collect();
        companion = told_of_copies(&design, &companion, &from, &ids.added, if props { &ids.changed } else { &[] })?;
    }
    if !made.face_runs.is_empty() {
        companion = marks_by_face(&companion, &design, &[FacesFrom { companion: &before.companion, design: &before.design, runs: &made.face_runs }]);
    }
    // Last, when the meshes and the records are what they will be: the steps of folding gear are made again, or are the user's now.
    let gear = gear_kept(before, &design, &companion)?;
    (design, companion) = (gear.design, gear.companion);
    if let Some(ids) = &mut told.ids {
        let new: Vec<PartId> = gear.changed.into_iter().filter(|id| !ids.added.contains(id) && !ids.changed.contains(id)).collect();
        ids.changed.extend(new);
    }
    told.notes.extend(gear.notes);
    // What was done to a drawn form is played again when its sections change.
    if let Some(given) = edit.given.as_ref().filter(|_| !cx.is_inside_wrapper()) {
        companion = steps::remember(companion, before, &design, given)?;
    }
    if !cx.is_inside_wrapper() {
        companion = printed(companion, before, &design)?;
    }
    told.companion = changed_keys(&before.companion, &companion);
    let mut told = with_symmetry_off(told, &kept, &companion, &design);
    // A route the user saved and named goes with the part it ended at (companion/drop.rs), so the answer says so.
    if told.kind != ChangeKind::Companion && !cx.is_inside_wrapper() && !Arc::ptr_eq(&before.companion.probes, &companion.probes) {
        // Only for one that ended at a part this step took: a route the user deletes goes for no part's sake.
        let ended = |p: &SavedProbe| [&p.from, &p.to].iter().any(|e| matches!(e, ProbeEnd::Part(id) if removed.contains(id)));
        let gone = before.companion.probes.iter().filter(|p| ended(p) && companion.probes.iter().all(|x| x.name != p.name));
        told.notes.extend(gone.map(|p| lost_route_note(&p.name)));
    }
    let label = made.label.unwrap_or_else(|| edit.op.label());
    if cx.is_inside_wrapper() {
        cx.last = Some(design.clone());
    }
    let done = Done { state: State { design, companion, alone: before.alone }, told, removed_here: made.removed_here, motions: made.motions, label, copies };
    Ok((done, made.made_from))
}

/// A draft for the owner's text pass.
fn lost_route_note(name: &crate::companion::Text) -> String {
    format!("The saved route {name} went with it, as it ended there.")
}

/// The UV pins a companion holds.
fn pins_of(c: &Companion) -> &[UvPin] {
    c.surface.as_ref().and_then(|s| s.uv_pins.as_ref()).map_or(&[], |p| p)
}

/// A refusal with the name of the edit of a list that gave it in front: "edit 2 (deletePart): ...".
pub fn named(number: usize, op: Option<&str>, e: SohError) -> SohError {
    if e.kind == crate::ops::ARG_ERROR {
        return e;
    }
    let what = op.map_or_else(|| format!("edit {number}"), |op| format!("edit {number} ({op})"));
    let edit = EditNamed { number: number as u32, op: op.map(str::to_owned), reason: e.message.clone() };
    SohError { message: format!("{what}: {}", e.message), edit: Some(Box::new(edit)), ..e }
}

/// The edits a caller gave as a list, of either side, each checked before any runs, under one budget. A malformed one is
/// refused by its number and name.
pub fn read_list(edits: Vec<Value>, budget: &mut Budget) -> Result<Vec<Edit>, SohError> {
    edits
        .into_iter()
        .enumerate()
        .map(|(i, v)| {
            let op = match &v {
                Value::Obj(m) => match m.get("op") {
                    Some(Value::Str(s)) => Some(s.clone()),
                    _ => None,
                },
                _ => None,
            };
            let side = op.as_deref().and_then(find).map_or(Side::Design, |r| r.side);
            Edit::read(v, side, budget).map_err(|e| named(i + 1, op.as_deref(), e))
        })
        .collect()
}

/// The state after several edits, each run on the state the one before it left, and what they changed together. When one
/// is refused so is the list, by the edit's number and name.
pub fn run_list(edits: &[Edit], before: &State, cx: &mut Cx) -> Result<Done, SohError> {
    let mut out = Done { state: before.clone(), told: ChangeEvent::nothing(), removed_here: vec![], motions: vec![], label: String::new(), copies: vec![] };
    let mut later = vec![0u16; edits.len()];
    for i in (1..edits.len()).rev() {
        later[i - 1] = later[i] | edits[i].slots;
    }
    for (i, e) in edits.iter().enumerate() {
        let r = run_in_list(e, &out.state, later[i], cx).map_err(|x| named(i + 1, e.row.map(|r| r.name), x))?;
        out.told = if i == 0 && r.told.kind == ChangeKind::Companion { r.told } else { merge_changes(&out.told, &r.told) };
        out.state = r.state;
        out.removed_here.extend(r.removed_here);
        out.motions.extend(r.motions);
        out.copies.extend(r.copies);
    }
    group_copies(&mut out, before, cx);
    out.told.companion = changed_keys(&before.companion, &out.state.companion);
    // Inside a wrapper, the wrapper's own run says it, once.
    if !cx.is_inside_wrapper() {
        out.told.notes.extend(lost_mask_notes(before.design(), before.companion(), out.state.design(), out.state.companion()));
    }
    Ok(out)
}

/// What one undo step does: one edit, or a list of them under a name of its own, and for a hand's "Make symmetric now" a
/// companion edit after it.
#[derive(Clone)]
pub struct Command {
    edits: Edits,
    then: Option<Edit>,
    /// In place of the name its edits give the step.
    label: Option<String>,
}

#[derive(Clone)]
enum Edits {
    One(Edit),
    List { edits: Vec<Edit>, label: String },
}

impl Command {
    /// One edit, under its own name.
    pub fn one(edit: Edit) -> Command {
        Command { edits: Edits::One(edit), then: None, label: None }
    }

    /// Several edits as one step. An empty list does nothing.
    pub fn list(edits: Vec<Edit>, label: impl Into<String>) -> Result<Command, SohError> {
        let label = label.into();
        if label.is_empty() {
            return Err(SohError::new("commandOfEdits: label must be the undo step's name, a non-empty string"));
        }
        Ok(Command { edits: Edits::List { edits, label }, then: None, label: None })
    }

    /// The same with another edit after it, in the same step and under the same name.
    pub fn then(mut self, edit: Edit) -> Command {
        self.then = Some(edit);
        self
    }

    /// The name of its step, as far as it is known before the command runs: some edits tell theirs only then.
    pub fn label(&self) -> String {
        self.label.clone().unwrap_or_else(|| match &self.edits {
            Edits::One(e) => e.label(),
            Edits::List { label, .. } => label.clone(),
        })
    }

    /// The same with this name for its step.
    pub fn named(mut self, label: impl Into<String>) -> Command {
        self.label = Some(label.into());
        self
    }

    pub fn run(&self, before: &State, cx: &mut Cx) -> Result<Done, SohError> {
        let mut done = match &self.edits {
            Edits::One(e) => run(e, before, cx)?,
            Edits::List { edits, label } => Done { label: label.clone(), ..run_list(edits, before, cx)? },
        };
        if let Some(e) = &self.then {
            let after = run(e, &done.state, cx)?;
            // The step says what its first edit did; the second adds the sections it changed.
            done.state = after.state;
            done.told.companion = changed_keys(&before.companion, &done.state.companion);
        }
        if let Some(l) = &self.label {
            done.label.clone_from(l);
        }
        Ok(done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::{Axis, LinkGroup, LinkMember, LiveSymmetry, OverlayMode, PlacedPart, PlacedProp, PlacedProps, SurfaceEntry, Text};
    use crate::model::commands::transform_parts;
    use crate::model::mat4::{identity, translation};
    use crate::model::testing::*;

    fn obj(fields: &[(&str, Value)]) -> Value {
        let mut m = Map::new();
        fields.iter().for_each(|(k, v)| drop(m.insert((*k).to_owned(), v.clone())));
        Value::Obj(m)
    }
    fn nums(xs: &[f64]) -> Value {
        Value::List(xs.iter().map(|x| Value::Num(*x)).collect())
    }
    fn op(name: &str, args: Vec<Value>) -> Value {
        obj(&[("op", Value::Str(name.to_owned())), ("args", Value::List(args))])
    }
    fn read(v: Value) -> Result<Edit, SohError> {
        Edit::read(v, Side::Design, &mut Budget::default())
    }
    fn why<T>(r: Result<T, SohError>) -> String {
        r.err().map_or("taken".to_owned(), |e| e.message)
    }
    fn state(c: Companion) -> State {
        State::new(design(vec![sheet(1, 2, 0.0), sheet(2, 2, 9.0), sheet(3, 1, 0.0)]), Arc::new(c))
    }
    fn delete(id: u16) -> Edit {
        edit("delete", move |s| {
            let parts: Vec<_> = s.design().parts.iter().filter(|p| p.id != PartId(id)).cloned().collect();
            Ok((State::new(s.design().with_parts(s.design().parts.after(parts.into())), s.companion().clone()), ChangeEvent::parts(vec![], vec![PartId(id)], vec![])))
        })
    }
    fn put_in(id: u16) -> Edit {
        edit("put in", move |s| {
            let parts: Vec<_> = s.design().parts.iter().cloned().chain([sheet(id, 1, 5.0)]).collect();
            Ok((State::new(s.design().with_parts(s.design().parts.after(parts.into())), s.companion().clone()), ChangeEvent::parts(vec![PartId(id)], vec![], vec![])))
        })
    }
    /// Records the names there are so far, and one more.
    fn name(id: u16, text: &'static str) -> Edit {
        edit("name", move |s| {
            let mut names = (*s.companion().names).clone();
            names.insert(PartId(id), Text::from(text));
            let c = Companion { names: Arc::new(names), ..(**s.companion()).clone() };
            Ok((State::new(s.design().clone(), Arc::new(c)), ChangeEvent::companion(vec![])))
        })
    }

    #[test]
    fn a_malformed_edit_is_refused_in_the_words_it_always_had() {
        assert_eq!(why(read(Value::Num(1.0))), "an edit is { op, args }: the edit's name and its arguments");
        assert!(why(read(op("noSuch", vec![]))).starts_with("there is no edit named \"noSuch\"; the edits are addPart, deletePart, duplicatePart, "));
        assert!(why(read(obj(&[]))).starts_with("there is no edit named undefined; "));
        // A companion's edit isn't one of the design's, and the other way round.
        assert!(why(read(op("setStationSet", vec![]))).starts_with("there is no edit named \"setStationSet\""));
        assert!(why(Edit::read(op("transformDesign", vec![]), Side::Companion, &mut Budget::default())).starts_with("there is no companion edit named \"transformDesign\"; the companion edits are setStationSet, "));
        assert_eq!(why(Edit::read(op("setStationSet", vec![Value::Null]), Side::Companion, &mut Budget::default())), "setStationSet(stationId, change) takes 2 arguments, not 1");
        assert_eq!(why(read(obj(&[("op", Value::Str("transformDesign".to_owned()))]))), "transformDesign: an edit's args must be an array: transformDesign(matrix)");
        let m = || nums(&identity());
        assert_eq!(why(read(op("transformDesign", vec![m(), m()]))), "transformDesign(matrix) takes at most 1 argument, not 2");
        assert_eq!(why(read(op("transformParts", vec![nums(&[1.0])]))), "transformParts needs its matrix: transformParts(ids, matrix)");
        assert_eq!(why(read(op("transformParts", vec![Value::Null, m()]))), "transformParts: ids must be a list of part ids, e.g. [12, 14]");
        assert_eq!(why(read(op("transformParts", vec![nums(&[1.0, 2.5]), m()]))), "transformParts: ids[1] must be a part id (a whole number from 0 to 65535)");
        assert_eq!(why(read(op("transformParts", vec![nums(&[1.0]), nums(&[1.0])]))), "transformParts: matrix must be a transform: 16 finite numbers, a 4×4 matrix row by row (see translation, rotation, scaling)");
        assert!(read(op("transformParts", vec![nums(&[1.0]), m()])).is_ok_and(|e| e.label() == "Transform part 1" && e.row().is_some_and(OpRow::follows)));
    }

    #[test]
    fn a_later_edit_sees_what_an_earlier_one_recorded() {
        let s = state(Companion::default());
        let d = run_list(&[name(1, "a"), name(2, "b")], &s, &mut Cx::default()).unwrap();
        assert_eq!(d.state.companion().names.len(), 2);
        assert!(d.told.kind == ChangeKind::Companion && Arc::ptr_eq(d.state.design(), s.design()));
        // A change of the companion alone adds no part ids to a list, and takes none away.
        for list in [[name(1, "a"), put_in(4)], [put_in(4), name(1, "a")]] {
            let d = run_list(&list, &s, &mut Cx::default()).unwrap();
            assert_eq!((d.told.kind, d.told.ids.as_ref().map(|i| i.added.clone())), (ChangeKind::Parts, Some(vec![PartId(4)])));
            assert_eq!(d.told.companion, [crate::companion::CompanionKey::Names]);
        }
        let none = run_list(&[], &s, &mut Cx::default()).unwrap();
        assert!(none.state.same(&s) && none.told == ChangeEvent::nothing());
    }

    #[test]
    fn a_part_that_takes_a_deleted_ones_id_in_one_list_gets_none_of_its_entries() {
        let sym = LiveSymmetry { axis: Axis::X, at: 0.0, keep_positive: true };
        let group = LinkGroup { parts: [1, 2].map(|id| LinkMember { id: PartId(id), matrix: identity() }).into() };
        let placed = PlacedProp {
            library: Text::from("lib-1"),
            prop: Text::from("prop-1"),
            frame: identity(),
            room_group: None,
            back_group: None,
            parts: [(1, "m1"), (3, "m2")].map(|(id, from)| PlacedPart { id: PartId(id), from: Text::from(from), matrix: identity() }).into(),
            removed: vec![],
            slots: Default::default(),
            room: None,
        };
        let s = state(Companion {
            symmetry: Arc::new([(PartId(1), sym)].into()),
            links: Arc::new([(Text::from("link-1"), group)].into_iter().collect()),
            props: Some(Arc::new(PlacedProps { libraries: Default::default(), placed: [(Text::from("placed-1"), placed)].into_iter().collect(), game: None })),
            ..Companion::default()
        });
        let d = run_list(&[delete(1), put_in(1)], &s, &mut Cx::default()).unwrap();
        // The list says the part changed; its entries went with the one that was deleted.
        assert_eq!(d.told.ids.as_ref().map(|i| (i.added.len(), i.removed.len(), i.changed.clone())), Some((0, 0, vec![PartId(1)])));
        let c = d.state.companion();
        assert!(c.symmetry.is_empty() && c.links.is_empty());
        let p = c.props.as_ref().and_then(|p| p.placed.get(&Text::from("placed-1"))).unwrap();
        assert_eq!((p.parts.len(), &p.removed[..]), (1, &[Text::from("m1")][..]));
        // An edit that accounts for the part itself records nothing as the user's.
        struct Own(Edit);
        impl Op for Own {
            fn label(&self) -> String {
                String::new()
            }
            fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
                Ok(self.0.op.run(before, cx)?.accounting_for(vec![PartId(1)]))
            }
        }
        let d = run(&Edit::internal(Arc::new(Own(delete(1)))), &s, &mut Cx::default()).unwrap();
        assert!(d.state.companion().props.as_ref().and_then(|p| p.placed.get(&Text::from("placed-1"))).is_some_and(|p| p.removed.is_empty() && p.parts.len() == 1));
    }

    #[test]
    fn a_list_is_all_or_nothing_and_names_the_edit_that_refused() {
        let s = state(Companion::default());
        let edits = read_list(vec![op("transformParts", vec![nums(&[1.0]), nums(&translation(&[1.0, 0.0, 0.0]))]), op("transformParts", vec![nums(&[77.0]), nums(&identity())])], &mut Budget::default()).unwrap();
        let mut cx = Cx::default();
        let e = run_list(&edits, &s, &mut cx).err().unwrap();
        assert_eq!(e.message, "edit 2 (transformParts): there is no part 77 in this design");
        assert_eq!(e.edit.as_deref(), Some(&EditNamed { number: 2, op: Some("transformParts".to_owned()), reason: "there is no part 77 in this design".to_owned() }));
        // A malformed one is refused before any runs, by the name it was given.
        let e = read_list(vec![op("transformDesign", vec![nums(&identity())]), op("nope", vec![])], &mut Budget::default()).err().unwrap();
        assert!(e.message.starts_with("edit 2 (nope): there is no edit named \"nope\"") && e.edit.is_some_and(|e| e.number == 2));
        assert_eq!(why(read_list(vec![Value::Null], &mut Budget::default())), "edit 1: an edit is { op, args }: the edit's name and its arguments");
        // Alone, an edit's refusal names no number, and has no fields.
        let e = run(&edits[1], &s, &mut cx).err().unwrap();
        assert!(e.message == "there is no part 77 in this design" && e.edit.is_none());
    }

    #[test]
    fn a_companion_edit_after_an_edit_shares_its_step_and_its_name() {
        let s = state(Companion::default());
        let c = Command::list(vec![put_in(4)], "Add it").unwrap().then(name(4, "new"));
        let d = c.run(&s, &mut Cx::default()).unwrap();
        assert_eq!((&d.label[..], d.told.kind, d.told.companion.len(), d.state.companion().names.len()), ("Add it", ChangeKind::Parts, 1, 1));
        assert_eq!(why(Command::list(vec![], "")), "commandOfEdits: label must be the undo step's name, a non-empty string");
    }

    fn marked(id: u16) -> Companion {
        let surface = SurfaceEntry { overlays: Some(Arc::new([(PartId(id), OverlayMode::Follow)].into())), ..SurfaceEntry::default() };
        Companion { surface: Some(Arc::new(surface)), ..Companion::default() }
    }

    #[test]
    fn the_overlay_mark_of_a_deleted_part_goes_with_a_note() {
        let s = state(marked(2));
        let d = run(&delete(2), &s, &mut Cx::default()).unwrap();
        assert_eq!(d.told.notes, ["part 2's overlay mark was dropped: the part is gone"]);
        assert!(d.state.companion().surface.as_ref().is_some_and(|s| s.overlays.is_none()));
        let d = run(&delete(1), &s, &mut Cx::default()).unwrap();
        assert!(d.told.notes.is_empty() && Arc::ptr_eq(d.state.companion(), s.companion()));
    }

    #[test]
    fn a_warning_says_when_an_edit_turns_live_symmetry_off() {
        let sym = LiveSymmetry { axis: Axis::X, at: 0.0, keep_positive: true };
        let s = state(Companion { symmetry: Arc::new([(PartId(1), sym), (PartId(2), sym)].into()), ..Companion::default() });
        let turn = edit("turn", |s| {
            let left = s.companion().symmetry.iter().filter(|(id, _)| **id != PartId(1)).map(|(id, s)| (*id, *s)).collect();
            Ok((State::new(s.design().with_parts(s.design().parts.clone()), Arc::new(Companion { symmetry: Arc::new(left), ..(**s.companion()).clone() })), ChangeEvent::parts(vec![], vec![], vec![PartId(1)])))
        });
        let d = run(&turn, &s, &mut Cx::default()).unwrap();
        assert_eq!((d.told.notes.len(), &d.told.warnings[0].short[..]), (1, "Symmetry off for part 1: after the turn its plane isn't square to X, Y or Z."));
        // A part that is gone lost its symmetry with itself: nothing to warn of.
        assert!(run(&delete(1), &s, &mut Cx::default()).unwrap().told.warnings.is_empty());
    }

    /// A wrapper as withSymmetry and withLinked will be: it runs its edits, and has the one follow for them all.
    struct Wrapper(Vec<Edit>);
    impl Op for Wrapper {
        fn label(&self) -> String {
            "Wrapped".to_owned()
        }
        fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
            let (inner, motions) = cx.inside_wrapper(|cx| {
                assert!(cx.is_inside_wrapper());
                run_list(&self.0, before, cx)
            })?;
            Ok(Made::new(inner.state.design().clone(), inner.told).after_edits(inner.state.companion().clone()).accounting_for(inner.removed_here).moving(motions))
        }
    }
    fn wrapped(edits: Vec<Edit>) -> Edit {
        Edit { row: find("withSymmetry"), op: Arc::new(Wrapper(edits)), slots: 0, given: None }
    }
    fn moving(id: u16) -> Edit {
        struct Moving(PartId);
        impl Op for Moving {
            fn label(&self) -> String {
                "move".to_owned()
            }
            fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
                let m = translation(&[1.0, 0.0, 0.0]);
                let (d, told) = transform_parts(before.design(), &[self.0], &m)?;
                Ok(Made::new(d, told).moving(vec![HullMotion::Rigid { part: self.0, m }]))
            }
        }
        Edit { row: find("transformParts"), op: Arc::new(Moving(PartId(id))), slots: 0, given: None }
    }

    #[test]
    fn a_wrappers_edits_leave_the_overlay_follow_to_it_and_see_each_other() {
        let s = state(marked(3));
        let list = || vec![name(1, "a"), moving(1), delete(3), name(2, "b")];
        let inner = Cx::default().inside_wrapper(|cx| run_list(&list(), &s, cx)).unwrap();
        assert_eq!(inner.1.len(), 1);
        let mut cx = Cx::default();
        let d = run(&wrapped(list()), &s, &mut cx).unwrap();
        // The second name knew the first, and the deleted part's mark went with it, said once.
        assert_eq!((d.state.companion().names.len(), &d.told.notes[..]), (2, &["part 3's overlay mark was dropped: the part is gone".to_owned()][..]));
        assert!(d.state.companion().surface.as_ref().is_some_and(|s| s.overlays.is_none()));
        assert_eq!(d.told.ids.as_ref().map(|i| (i.changed.clone(), i.removed.clone())), Some((vec![PartId(1)], vec![PartId(3)])));
        assert!(!cx.is_inside_wrapper() && d.motions.len() == 1);
        // A wrapper in a wrapper hands its motions on.
        let both = Cx::default().inside_wrapper(|cx| run(&wrapped(list()), &s, cx)).unwrap();
        assert_eq!(both.1.len(), 1);
        // One that refuses leaves the outer as it was.
        let mut cx = Cx::default();
        assert!(cx.inside_wrapper(|_| Err::<(), _>(SohError::new("no"))).is_err() && !cx.is_inside_wrapper());
    }

    #[test]
    fn a_building_takes_no_edit() {
        let b = crate::format::new_design::new_design(crate::format::design::DesignType::Building, None).unwrap();
        assert_eq!(why(run(&moving(1), &State::new(b, crate::companion::empty_companion()), &mut Cx::default())), "transformParts: this tool doesn't support buildings yet");
    }
}
