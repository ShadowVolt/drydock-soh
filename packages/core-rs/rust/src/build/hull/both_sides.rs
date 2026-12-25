// SPDX-License-Identifier: MIT
//! Parts on both sides of the ship: a Hull or Mesh part with a linked copy that is its mirror image across the ship's middle, and what stands on it there too.
//!
//! - **`setBothSides`** makes that copy or takes it away, for a part of any make; `setForm` does so for a form while it changes its sections.
//! - **Moving one moves the other** (`moved_across`), whatever edit moved it, so that the two stay across from each other. Where one step moves both, each goes as it was told.
//! - **Live symmetry to port and starboard** goes off with the box: a new shape has it about its own middle, and on both sides of the ship it would have its outer side the same as
//!   its inner one. Symmetry the other two ways stays.
//! - **What stands on a form** is bodies (bodies.rs `stands_on_form`) and the panel lines and lettering that lie on it alone (build/belongs.rs `lines_on`). A body goes
//!   across as a linked copy, a placed prop as the prop it is, lettering as a mirror twin so that it reads right, and other panel lines as copies.
//! - **What comes onto such a form later** goes across in the same step (`follow_sides`), whatever edit brought it. The document asks once a step, as it does for
//!   rooms that are twins (interior/twins.rs), so an undo takes both back; a preview doesn't show it.
//! - **Not:** what lies across the ship's middle, what has its mirror image there already (a paste that brought both, a copy that `setForm` made), and what the
//!   step made as a linked copy or a mark with a twin.

use super::bodies::{spoken_for, stands_on_form};
use super::forms::alike;
use crate::build::belongs::lines_on;
use crate::build::body::make::carries;
use crate::companion::drawings::{with_stands_on, StandsOn};
use crate::companion::links::{group_key_of, linkable, list_ids};
use crate::companion::placed_props::placed_of;
use crate::companion::surface_sheets::{lines_of, mark_of};
use crate::companion::{changed_keys, Axis, Companion, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::DECAL;
use crate::format::parts::PartId;
use crate::format::view::{object, text};
use crate::geometry::rasterise::part_faces;
use crate::model::change::{merge_changes, parts_between, ChangeEvent, NoteWarning};
use crate::model::edit::{read_list, run_list, Budget, Cx, Done, Made, Op, State};
use crate::model::mat4::{determinant3, identity, invert_affine, multiply, Mat4};
use crate::model::transform::transform_faces;
use crate::vec3::box_of;
use crate::wire::Value;
use std::collections::BTreeSet;
use std::sync::Arc;

/// A part that reaches this far over the ship's middle lies across it.
const OVER_FT: f64 = 0.005;

/// The mirror across the ship's middle.
fn across_middle() -> Mat4 {
    let mut m = identity();
    m[0] = -1.0;
    m
}

/// The linked copy that is a part's mirror image across the ship's middle.
pub(super) fn copy_across(c: &Companion, part: PartId) -> Option<PartId> {
    let g = c.links.values().find(|g| g.parts.iter().any(|p| p.id == part))?;
    let own = g.parts.iter().find(|p| p.id == part)?;
    let there = multiply(&across_middle(), &own.matrix);
    g.parts.iter().find(|p| p.id != part && p.matrix.iter().zip(&there).all(|(a, b)| (a - b).abs() < 1e-3)).map(|p| p.id)
}

/// Every form that is on both sides, each side by itself.
fn sided_forms(c: &Companion) -> Vec<PartId> {
    let drawn = c.drawings.iter().flat_map(|x| x.parts.iter()).filter(|(_, x)| carries(x)).map(|(id, _)| *id);
    let group = |id: PartId| c.links.values().find(|g| g.parts.iter().any(|p| p.id == id)).into_iter().flat_map(|g| g.parts.iter().map(|p| p.id));
    drawn.flat_map(group).filter(|id| copy_across(c, *id).is_some()).collect()
}

// ------------------------------------------------------------------ the edit

/// Puts a Hull or Mesh part on both sides of the ship, or on one: see the head of this file.
#[derive(Clone)]
pub struct SetBothSides {
    pub part: PartId,
    pub on: bool,
}

impl Op for SetBothSides {
    fn label(&self) -> String {
        "Both sides".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c, part) = (before.design(), before.companion(), self.part);
        let copy = copy_across(c, part);
        if self.on == copy.is_some() {
            return Ok(Made::unchanged(before));
        }
        if let Some(copy) = copy {
            return Ok(made_of(taken_off_one_side(done_of(before, vec![])?, part, copy)?));
        }
        let no = |why: &str| Err(SohError::new(format!("can't put part {part} on both sides of the ship: {why}. Nothing was changed.")));
        if !linkable(d, part) {
            return no("only a Hull or Mesh part can have a linked copy");
        }
        if spoken_for(c).contains(&part) {
            return no("it belongs to a room, or has a door or a window in it, and a linked copy would be without that");
        }
        if d.parts.held(part).and_then(|p| part_faces(p)).and_then(|m| box_of(m.shape.pos.view().iter())).is_some_and(|b| b.min[0] < -OVER_FT && b.max[0] > OVER_FT) {
            return no("it reaches over the middle, so it is on both sides already");
        }
        let mut first = vec![];
        if c.symmetry.get(&part).is_some_and(|s| s.axis == Axis::X) {
            first.push(edit("setLiveSymmetry", vec![id_value(part), Value::Null]));
        }
        // One that was moved away from there comes back, in place of a second one.
        if let Some((copy, back)) = strayed(c, part)? {
            first.push(edit("transformParts", vec![Value::List(vec![id_value(copy)]), matrix(&back)]));
            return Ok(made_of(done_of(before, first)?));
        }
        Ok(made_of(put_on_both_sides(done_of(before, first)?, part)?))
    }
}

/// A linked mirrored copy of a part that stands elsewhere than across the ship from it, and what puts it there. One that is across from another copy is that one's.
fn strayed(c: &Companion, part: PartId) -> Result<Option<(PartId, Mat4)>, SohError> {
    let Some(g) = c.links.values().find(|g| g.parts.iter().any(|p| p.id == part)) else { return Ok(None) };
    let Some(own) = g.parts.iter().find(|p| p.id == part) else { return Ok(None) };
    let turned = |m: &Mat4| determinant3(m) < 0.0;
    let Some(copy) = g.parts.iter().find(|p| turned(&p.matrix) != turned(&own.matrix) && copy_across(c, p.id).is_none()) else { return Ok(None) };
    Ok(Some((copy.id, multiply(&multiply(&across_middle(), &own.matrix), &invert_affine(&copy.matrix)?))))
}

// ------------------------------------------------------------------ edits run inside another

fn matrix(m: &Mat4) -> Value {
    Value::List(m.iter().map(|x| Value::Num(*x)).collect())
}

pub(crate) fn edit(op: &str, args: Vec<Value>) -> Value {
    object([("op", text(op)), ("args", Value::List(args))])
}

pub(super) fn id_value(id: PartId) -> Value {
    Value::Num(f64::from(id.0))
}

/// The state after some edits, each run as a step of its own is, with all that follows it.
pub(crate) fn done_of(before: &State, edits: Vec<Value>) -> Result<Done, SohError> {
    run_list(&read_list(edits, &mut Budget::default())?, before, &mut Cx::default())
}

/// A step and what was done after it as one, under the name of the first.
fn joined(done: Done, next: Done) -> Done {
    let (mut removed_here, mut motions, mut copies) = (done.removed_here, done.motions, done.copies);
    removed_here.extend(next.removed_here);
    motions.extend(next.motions);
    copies.extend(next.copies);
    let told = ChangeEvent { overlays: done.told.overlays.clone(), ..merge_changes(&done.told, &next.told) };
    Done { state: next.state, told, removed_here, motions, label: done.label, copies }
}

/// What such edits made, for the runner. How they moved the hull isn't told: what follows a hull has followed already.
pub(crate) fn made_of(done: Done) -> Made<'static> {
    Made::new(done.state.design().clone(), done.told).after_edits(done.state.companion().clone()).accounting_for(done.removed_here)
}

// ------------------------------------------------------------------ what goes across

/// Something that goes across as one: a part, or a placed prop with its parts.
enum Unit {
    Part(PartId),
    Prop(Text, Vec<PartId>),
}

impl Unit {
    fn parts(&self) -> &[PartId] {
        match self {
            Unit::Part(id) => std::slice::from_ref(id),
            Unit::Prop(_, ids) => ids,
        }
    }

    /// Whether it lies on one side of the ship, and its mirror image isn't there.
    fn is_alone(&self, d: &Design) -> Result<bool, SohError> {
        let mesh = |id: &PartId| d.parts.held(*id).and_then(|p| part_faces(p));
        let Some(b) = box_of(self.parts().iter().filter_map(mesh).flat_map(|m| m.shape.pos.view().iter())) else { return Ok(false) };
        if b.min[0] < -OVER_FT && b.max[0] > OVER_FT {
            return Ok(false);
        }
        for m in self.parts().iter().filter_map(mesh) {
            let image = transform_faces(m, &across_middle())?;
            if !d.parts.iter().filter_map(|p| part_faces(p)).any(|o| o.corners_len() == image.corners_len() && alike(&image, o)) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// What stands on a form and has no counterpart on the other side.
struct Alone {
    bodies: Vec<Unit>,
    lines: Vec<PartId>,
}

impl Alone {
    /// `asked`: which parts are looked at at all.
    fn on(d: &Arc<Design>, c: &Arc<Companion>, form: PartId, asked: impl Fn(PartId) -> bool) -> Result<Alone, SohError> {
        let mut props: BTreeSet<String> = BTreeSet::new();
        let mut out = Alone { bodies: vec![], lines: vec![] };
        for id in stands_on_form(d, c, form)?.parts.into_iter().filter(|id| asked(*id)) {
            let unit = match placed_of(c, id) {
                None => Unit::Part(id),
                Some(p) if props.insert(p.key.to_string()) => Unit::Prop(p.key, p.placed.parts.iter().map(|x| x.id).collect()),
                Some(_) => continue,
            };
            if unit.is_alone(d)? {
                out.bodies.push(unit);
            }
        }
        for x in lines_on(d, c, &[form])?.into_iter().filter(|x| x.all && asked(x.part)) {
            if Unit::Part(x.part).is_alone(d)? {
                out.lines.push(x.part);
            }
        }
        Ok(out)
    }

    fn parts(&self) -> Vec<PartId> {
        let mut out: Vec<PartId> = self.bodies.iter().flat_map(|u| u.parts()).chain(&self.lines).copied().collect();
        out.sort_unstable();
        out
    }

    /// Puts it on the other side of ship `on`, where the form's copy is; `with_form`: the form itself first.
    fn put_across(&self, on: &State, form: PartId, with_form: bool) -> Result<Done, SohError> {
        let mirror = || matrix(&across_middle());
        let (d, c) = (on.design(), on.companion());
        let linked = |id: PartId| edit("duplicateLinked", vec![id_value(id), mirror()]);
        let body = |u: &Unit| match u {
            Unit::Part(id) => linked(*id),
            Unit::Prop(key, _) => edit("duplicatePlacedProps", vec![Value::List(vec![text(key.to_string())]), mirror()]),
        };
        let line = |id: &PartId| {
            let lettering = mark_of(c, *id).is_some() || lines_of(c, *id).is_none() && d.parts.held(*id).is_some_and(|p| p.ty == DECAL);
            if lettering {
                edit("mirrorTwin", vec![id_value(*id), object([("axis", text("x")), ("at", Value::Num(0.0))])])
            } else {
                edit("duplicatePart", vec![id_value(*id), mirror()])
            }
        };
        let edits = with_form.then(|| linked(form)).into_iter().chain(self.bodies.iter().map(body)).chain(self.lines.iter().map(line)).collect();
        let mut done = done_of(on, edits)?;
        // What was set to stand on this side's form stands on the other one there.
        let mut c = done.state.companion().clone();
        let there = copy_across(&c, form);
        for id in self.bodies.iter().filter_map(|u| if let Unit::Part(id) = u { Some(*id) } else { None }) {
            let set = c.drawings.as_ref().and_then(|x| x.stands_on.get(&id)).copied();
            if let (Some(StandsOn::Form(f)), Some(copy), Some(there)) = (set, copy_across(&c, id), there) {
                if f == form {
                    c = with_stands_on(&c, copy, Some(StandsOn::Form(there)))?;
                }
            }
        }
        done.state = State::new(done.state.design().clone(), c);
        done.told.across = done.told.ids.as_ref().map_or_else(Vec::new, |ids| ids.added.clone());
        Ok(done)
    }
}

/// Form `form` with a linked copy across the ship's middle, and with it what stands on it.
pub(crate) fn put_on_both_sides(done: Done, form: PartId) -> Result<Done, SohError> {
    let next = Alone::on(done.state.design(), done.state.companion(), form, |_| true)?.put_across(&done.state, form, true)?;
    Ok(joined(done, next))
}

/// Form `form` without its linked copy across the ship's middle: `copy` goes, with the lines on it and what is the mirror image of something on `form`.
pub(super) fn taken_off_one_side(done: Done, form: PartId, copy: PartId) -> Result<Done, SohError> {
    let (d, c) = (done.state.design(), done.state.companion());
    let here = stands_on_form(d, c, form)?.parts;
    let mesh = |id: &PartId| d.parts.held(*id).and_then(|p| part_faces(p));
    let images = here.iter().filter_map(mesh).map(|m| transform_faces(m, &across_middle())).collect::<Result<Vec<_>, _>>()?;
    let mut gone: BTreeSet<PartId> = lines_on(d, c, &[copy])?.into_iter().filter(|x| x.all).map(|x| x.part).collect();
    let there = stands_on_form(d, c, copy)?.parts.into_iter().filter(|id| !here.contains(id));
    gone.extend(there.filter(|id| mesh(id).is_some_and(|m| images.iter().any(|i| i.corners_len() == m.corners_len() && alike(i, m)))));
    gone.insert(copy);
    let next = done_of(&done.state, gone.into_iter().map(|id| edit("deletePart", vec![id_value(id)])).collect())?;
    Ok(joined(done, next))
}

// ------------------------------------------------------------------ after a step

/// A step that moved one of two parts that stand across the ship from each other, with the other one moved as its mirror image.
fn moved_across(before: &State, mut done: Done) -> Result<Done, SohError> {
    let (was, now) = (&before.companion().links, &done.state.companion().links);
    if Arc::ptr_eq(was, now) {
        return Ok(done);
    }
    // The walls of a room go with their room.
    let taken = spoken_for(before.companion());
    let mut moves: Vec<(Mat4, Vec<PartId>)> = vec![];
    let mut told: Vec<[PartId; 2]> = vec![];
    for (key, g) in was.iter() {
        let Some(next) = now.get(key) else { continue };
        let place = |id: PartId| next.parts.iter().find(|p| p.id == id).map(|p| &p.matrix);
        for p in g.parts.iter().filter(|p| !taken.contains(&p.id)) {
            let Some(here) = place(p.id).filter(|m| **m != p.matrix) else { continue };
            let Some(other) = copy_across(before.companion(), p.id).and_then(|id| g.parts.iter().find(|x| x.id == id)) else { continue };
            // Moved by the step itself, or let go of: it goes its own way.
            if taken.contains(&other.id) || place(other.id) != Some(&other.matrix) {
                continue;
            }
            let by = multiply(&across_middle(), &multiply(&multiply(here, &invert_affine(&p.matrix)?), &across_middle()));
            told.push([p.id, other.id]);
            match moves.iter_mut().find(|(m, _)| m.iter().zip(&by).all(|(a, b)| (a - b).abs() < 1e-9)) {
                Some((_, ids)) => ids.push(other.id),
                None => moves.push((by, vec![other.id])),
            }
        }
    }
    if moves.is_empty() {
        return Ok(done);
    }
    let [one, other]: [Vec<PartId>; 2] = [0, 1].map(|k| told.iter().map(|x| x[k]).collect());
    let (is, stay) = if one.len() == 1 { ("Part", "is") } else { ("Parts", "are") };
    // All in one edit: what lies on a part goes along with it, but for what the same edit names.
    let list = moves.iter().map(|(m, ids)| edit("transformParts", vec![Value::List(ids.iter().map(|id| id_value(*id)).collect()), matrix(m)])).collect();
    match done_of(&done.state, vec![edit("withLinked", vec![Value::List(vec![]), Value::List(list)])]) {
        Ok(mut next) => {
            next.told.notes.push(format!("{is} {} {stay} on both sides of the ship, so {} moved too.", list_ids(&one), list_ids(&other)));
            done = joined(done, next);
        }
        Err(e) => {
            let why = e.edit.as_ref().map_or(&e.message, |x| &x.reason).trim_end_matches(" Nothing was changed.").trim_end_matches('.').to_owned();
            let note = format!("{is} {} {stay} no longer across the ship from {}: {why}.", list_ids(&one), list_ids(&other));
            done.told.warnings.push(NoteWarning { note: note.clone(), short: "the other side stayed where it was".to_owned(), parts: Some(other) });
            done.told.notes.push(note);
        }
    }
    done.told.companion = changed_keys(before.companion(), done.state.companion());
    Ok(done)
}

/// A step that somebody made, with the other side of what it moved moved too, and the new parts it brought onto a form that is on both sides put on the other side. The document asks it once a step
/// (model/document.rs). A part that can't be put there is named in a note, and the step stands.
///
/// It costs nothing on a ship without such forms, and next to nothing at a step that brings no part.
pub fn follow_sides(before: &State, done: Done) -> Result<Done, SohError> {
    let mut done = moved_across(before, done)?;
    let (d, c) = (done.state.design().clone(), done.state.companion().clone());
    if c.drawings.is_none() || c.links.is_empty() || d.parts.same(&before.design().parts) {
        return Ok(done);
    }
    let new: BTreeSet<PartId> = parts_between(before.design(), &d).added.into_iter().collect();
    let forms = sided_forms(&c);
    if new.is_empty() || forms.is_empty() {
        return Ok(done);
    }
    let is_twin = |id: PartId| group_key_of(&c.links, id).is_some() || mark_of(&c, id).is_some_and(|m| m.twin.is_some());
    let mut across: BTreeSet<PartId> = BTreeSet::new();
    for form in forms {
        let alone = Alone::on(&d, &c, form, |id| new.contains(&id) && !is_twin(id) && !across.contains(&id))?;
        let parts = alone.parts();
        if parts.is_empty() {
            continue;
        }
        across.extend(&parts);
        let one = parts.len() == 1;
        let named = format!("{} {}", if one { "Part" } else { "Parts" }, list_ids(&parts));
        match alone.put_across(&done.state, form, false) {
            Ok(mut next) => {
                let (stand, they, there) = if one { ("stands", "it was", "part") } else { ("stand", "they were", "parts") };
                next.told.notes = next.told.warnings.iter().map(|w| w.note.clone()).collect();
                next.told.notes.push(format!("{named} {stand} on a part that is on both sides of the ship, so {they} put on the other side too, as {there} {}.", list_ids(&next.told.across)));
                done = joined(done, next);
            }
            Err(e) => {
                let why = e.edit.as_ref().map_or(&e.message, |x| &x.reason).trim_end_matches(" Nothing was changed.").trim_end_matches('.').to_owned();
                let (is, it) = if one { ("is", "it stands") } else { ("are", "they stand") };
                let note = format!("{named} {is} on this side of the ship alone, though the part {it} on is on both: {why}.");
                done.told.warnings.push(NoteWarning { note: note.clone(), short: format!("{named} {is} on one side of the ship alone"), parts: Some(parts) });
                done.told.notes.push(note);
            }
        }
    }
    done.told.companion = changed_keys(before.companion(), done.state.companion());
    Ok(done)
}
