// SPDX-License-Identifier: MIT
//! What a part was drawn with: a hull's form from its cross-sections (build/hull/forms.rs), and a body from its
//! points, lines and areas (body.rs, build/body).
//! The game stores the faces and nothing of this, so it lives in the companion alone, under a key of its own: `drawings: { version, parts,
//! standsOn }`. An older Drydock writes it back as it was.
//!
//! - **A drawing is in its own frame,** which goes along when the part is moved whole.
//! - **Of linked copies one alone has it,** and it is all of theirs: `drawing_of` gives it with the way from that one to the part asked for.
//! - **It says nothing of what was done to the part by hand.** forms.rs finds that out whenever it is asked: by the print, or by making the part again and comparing.
//! - **A form's print** (`FormPrint`) says what its faces were when a step of Drydock's own last made or cut them, as a body's does (body.rs `Print`). An edit by hand
//!   leaves it as it was, so that it doesn't match any more.
//! - **It knows its part** by number and by its faces. A part number is given again after its part is gone, by an older Drydock too: where none of
//!   the drawing's corners lie on the part, and none of the part's faces on what the drawing or a cut of it makes, the record goes (`forget_strangers`).
//! - An edit that moves, copies, pastes, joins, parts or removes parts calls the functions here, one line each.

use super::body::{body_problem, read_body, write_body, BodyDrawing, PRINT};
use super::drop::Ids;
use super::given::{flag, id, id_key, id_record, list, num, num_list, nums, obj, one_of, rest, some_map, str_value, text, text_list, text_value, word, Out};
use super::links::placement;
use super::outline::FROM_MIDDLE;
use super::rec::{IdMap, Text};
use super::types::{Axis, Companion, Extra, LinkGroup};
use crate::build::body::cutters::on_cutter;
use crate::build::body::lies::faces_meet;
use crate::build::body::make::areas_under;
use crate::build::body::net::placed;
use crate::build::hull::forms::form_faces;
use crate::build::hull::kernel::closest_on_tri;
use crate::build::hull::rings::drawn_places;
use crate::build::hull::steps::on_a_solid;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::rasterise::part_faces;
use crate::interior::canopy::is_pane_of;
use crate::js::json::Map;
use crate::mesh::Mesh;
use crate::model::args::{is_int, FromValue};
use crate::model::change::PartIds;
use crate::model::hull_motion::MadeFrom;
use crate::model::mat4::{apply_point, identity, invert_affine, multiply, Mat4};
use crate::vec3::{box_of, distance, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

pub const DRAWINGS_VERSION: u32 = 1;

/// The companion's `drawings`.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Drawings {
    pub parts: IdMap<Arc<Drawing>>,
    /// What the user set with Stands On, by the part that stands. The others stand on what they touch (build/hull/bodies.rs).
    pub stands_on: IdMap<StandsOn>,
}

/// What a part was told to stand on: a form, or nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StandsOn {
    Form(PartId),
    Nothing,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Drawing {
    Form(FormDrawing),
    Body(BodyDrawing),
}

named! {
    /// Which ends of a form are closed.
    pub enum FormEnds {
        Both = "both",
        Start = "start",
        End = "end",
        None = "none",
    }
}

named! {
    /// How an inner hole inside a form is determined.
    pub enum HoleMode {
        Follow = "follow",
        Custom = "custom",
    }
}

/// An inner hole running through a form.
#[derive(Clone, PartialEq, Debug)]
pub struct FormHole {
    pub id: Text,
    pub mode: HoleMode,
    /// Wall thickness (Follow mode) and back-wall thickness (Ends: Start/End for both Follow & Custom), in feet.
    pub thickness: f64,
    /// Custom mode: shared corner ids for this hole's sections.
    pub corners: Vec<Text>,
    /// Custom mode: mirror across u = 0 (centerline loop if anchored, twin-bore pair if off-center).
    pub half: bool,
    /// Custom mode: 1-to-1 lockstep with outer FormDrawing.sections.
    pub sections: Vec<FormSection>,
    pub extra: Extra,
}

/// A form from its cross-sections.
#[derive(Clone, PartialEq, Debug)]
pub struct FormDrawing {
    /// Which way its sections stand one after the other, in its own frame. A section is seen with x across and z up along y, y across and z up
    /// along x, x across and y up along z.
    pub axis: Axis,
    /// From its own frame to the ship.
    pub frame: Mat4,
    /// The ids of the corners all sections share, in order.
    pub corners: Vec<Text>,
    /// The other half is the mirror image, across what is "across" in a section.
    pub half: bool,
    /// Two or more, each at or after the one before.
    pub sections: Vec<FormSection>,
    /// A curve through all of them that never bulges past two neighbors; else straight.
    pub smooth: bool,
    pub ends: FormEnds,
    /// Optional inner holes running through the form. Omitted from JSON when empty.
    pub holes: Vec<FormHole>,
    /// What was done to it afterward, played again after each change (build/hull/steps.rs).
    pub steps: Vec<FormStep>,
    pub print: FormPrint,
    pub extra: Extra,
}

/// How many numbers a form's print has in the file: the surface's, then the triangles, then those joined to another, then the edges.
const FORM_PRINT: usize = PRINT + 3;

/// What the faces of a form were when a step of Drydock's own last made or cut them, with the holes of its doors and windows closed. A part that still has its
/// print was shaped by nobody. The surface alone doesn't tell of a line that was cut into it by hand, so the others are there as well.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum FormPrint {
    /// It has none: a form that a caller gave, or one saved before there were any.
    #[default]
    None,
    Of {
        /// The print of the surface, as a body has it (build/body/print.rs).
        surface: [f64; PRINT],
        triangles: u32,
        /// How many of them are joined to another in one face, one less than all for each face.
        joined: u32,
        /// The length of all their edges.
        edges: f64,
    },
}

#[derive(Clone, PartialEq, Debug)]
pub struct FormSection {
    pub id: Text,
    /// Where it is dragged to along the form's direction. Where its corners are, `places` says.
    pub at: f64,
    /// A place in the form's own frame for each of its corners, and a radius, 0 for a sharp one.
    pub places: Vec<Vec3>,
    pub radii: Vec<f64>,
    pub extra: Extra,
}

/// `{ op, args }`, in the drawing's own frame (build/hull/steps.rs). A cut that isn't made now, as it doesn't fit, says so in `extra` (`notMade`).
#[derive(Clone, PartialEq, Debug)]
pub struct FormStep {
    pub op: String,
    pub args: Vec<Value>,
    pub extra: Extra,
}

/// A part's drawing: the one that has it, itself or a linked copy, and the way from that one to the part.
#[derive(Clone, PartialEq, Debug)]
pub struct DrawingOf {
    pub part: PartId,
    pub drawing: Arc<Drawing>,
    pub matrix: Mat4,
}

// ------------------------------------------------------------------ in the companion

/// Its linked copies, itself among them; None for a part that has none.
fn mates(c: &Companion, id: PartId) -> Option<&LinkGroup> {
    c.links.values().find(|g| g.parts.iter().any(|p| p.id == id))
}

/// What part `id` was drawn with, by its own record or by that of a linked copy. None for a part that wasn't drawn.
pub fn drawing_of(c: &Companion, id: PartId) -> Option<DrawingOf> {
    let all = &c.drawings.as_ref()?.parts;
    if let Some(drawing) = all.get(&id) {
        return Some(DrawingOf { part: id, drawing: drawing.clone(), matrix: identity() });
    }
    let group = mates(c, id)?;
    let own = group.parts.iter().find(|p| p.id == id)?;
    group.parts.iter().find_map(|p| {
        let drawing = all.get(&p.id)?.clone();
        Some(DrawingOf { part: p.id, drawing, matrix: multiply(&own.matrix, &invert_affine(&p.matrix).ok()?) })
    })
}

impl DrawingOf {
    /// The drawing as the part asked for has it.
    pub fn here(&self) -> Drawing {
        moved_by(&self.drawing, &self.matrix)
    }

    /// How many cuts, slices and plates it keeps.
    pub fn steps(&self) -> usize {
        match &*self.drawing {
            Drawing::Form(f) => f.steps.len(),
            Drawing::Body(b) => b.steps.len(),
        }
    }

    /// The same when it is a form.
    pub fn form(&self) -> Option<FormDrawing> {
        if let Drawing::Form(f) = self.here() { Some(f) } else { None }
    }

    /// The same when it is a body.
    pub fn body(&self) -> Option<BodyDrawing> {
        if let Drawing::Body(b) = self.here() { Some(b) } else { None }
    }
}

/// A drawing whose part was moved whole by `m`.
pub fn moved_by(x: &Drawing, m: &Mat4) -> Drawing {
    match x {
        Drawing::Form(f) => Drawing::Form(FormDrawing { frame: multiply(m, &f.frame), ..f.clone() }),
        Drawing::Body(b) => Drawing::Body(BodyDrawing { frame: multiply(m, &b.frame), ..b.clone() }),
    }
}

fn all_of(c: &Companion) -> Drawings {
    c.drawings.as_deref().cloned().unwrap_or_default()
}

/// Whether a newer Drydock wrote this ship's drawings: they stay as they are, and nothing is put beside them. An edit that keeps a drawing by the way, as a
/// loft does, leaves it out then.
pub fn newer_has_it(c: &Companion) -> bool {
    c.unused.as_ref().and_then(|u| u.drawings_value.as_ref()).is_some_and(is_newer)
}

fn with(c: &Arc<Companion>, all: Drawings) -> Arc<Companion> {
    let next = (!all.parts.is_empty() || !all.stands_on.is_empty()).then_some(all);
    if next.as_ref() == c.drawings.as_deref() || newer_has_it(c) { c.clone() } else { Arc::new(Companion { drawings: next.map(Arc::new), ..(**c).clone() }) }
}

/// `all` with part `id`'s drawing set. It is all of the linked copies', so none of the others keeps one.
fn put(c: &Companion, all: &mut Drawings, id: PartId, x: Arc<Drawing>) {
    if let Some(g) = mates(c, id) {
        g.parts.iter().for_each(|p| drop(all.parts.remove(&p.id)));
    }
    all.parts.insert(id, x);
}

/// `c` with part `id`'s drawing set, or taken away with None. The very same companion when that changes nothing. Refused over a record of a newer
/// Drydock, and for one that can't be stored.
pub fn with_drawing(c: &Arc<Companion>, id: PartId, drawing: Option<Drawing>) -> Result<Arc<Companion>, SohError> {
    let mut all = all_of(c);
    match drawing {
        None => drop(all.parts.remove(&id)),
        Some(x) => {
            refuse_newer(c)?;
            if let Some(why) = drawing_problem(&x) {
                return Err(SohError::new(format!("what part {id} was drawn with can't be stored: {why}")));
            }
            put(c, &mut all, id, Arc::new(x));
        }
    }
    Ok(with(c, all))
}

/// `c` with what a part stands on set by the user, or left to what it touches with None. B sets it, and reads `Drawings.stands_on`.
pub fn with_stands_on(c: &Arc<Companion>, id: PartId, on: Option<StandsOn>) -> Result<Arc<Companion>, SohError> {
    let mut all = all_of(c);
    match on {
        None => drop(all.stands_on.remove(&id)),
        Some(on) => {
            refuse_newer(c)?;
            all.stands_on.insert(id, on);
        }
    }
    Ok(with(c, all))
}

fn refuse_newer(c: &Companion) -> Result<(), SohError> {
    if newer_has_it(c) {
        // A draft for the owner's text pass.
        return Err(SohError::new("A newer Drydock saved what this ship's forms were drawn with, so this one can't change it. Update Drydock first. Nothing was changed."));
    }
    Ok(())
}

// ------------------------------------------------------------------ what edits do to parts

/// The drawings of the parts `ids`, each moved whole by `m` with its part: its frame alone changes. Asked by `follow_parts` at every move.
pub fn follow_drawings(c: &Arc<Companion>, ids: &[PartId], m: &Mat4) -> Arc<Companion> {
    let Some(all) = c.drawings.as_ref().filter(|all| ids.iter().any(|id| all.parts.contains_key(id))) else { return c.clone() };
    let moved: HashSet<PartId> = ids.iter().copied().collect();
    let mut next = (**all).clone();
    for (_, x) in next.parts.iter_mut().filter(|(id, _)| moved.contains(id)) {
        *x = Arc::new(moved_by(x, m));
    }
    with(c, next)
}

/// Whether `x.new` has all the faces of `x.of`, and not some of them: as many, in the same box.
fn is_whole_copy(d: &Design, x: &MadeFrom) -> bool {
    let mesh = |id: PartId| d.parts.held(id).and_then(|p| part_faces(p));
    let Some((new, of)) = mesh(x.new).zip(mesh(x.of)) else { return false };
    if new.faces() != of.faces() || new.corners_len() != of.corners_len() {
        return false;
    }
    let there: Vec<Vec3> = of.shape.pos.view().iter().map(|p| apply_point(&x.m, p)).collect();
    let boxes = box_of(new.shape.pos.view().iter()).zip(box_of(there.iter()));
    boxes.is_some_and(|(a, b)| (0..3).all(|k| (a.min[k] - b.min[k]).abs() < NEAR_FT && (a.max[k] - b.max[k]).abs() < NEAR_FT))
}

/// Gives what an edit made whole of a drawn part the drawing, moved as the part was: the runner asks after every edit, with what it was told of new
/// parts. Not for a linked copy, which has its first one's, nor for a piece of a part. Linked copies that the edit parted have one each from now on.
/// `before`: the companion before the edit.
pub fn copy_drawings(mut c: Arc<Companion>, before: &Companion, d: &Design, made_from: &[MadeFrom]) -> Arc<Companion> {
    let Some(was) = &before.drawings else { return c };
    let give = |c: Arc<Companion>, id: PartId, x: Drawing| -> Arc<Companion> {
        let mut all = all_of(&c);
        put(&c, &mut all, id, Arc::new(x));
        with(&c, all)
    };
    if !Arc::ptr_eq(&before.links, &c.links) {
        let shared = before.links.values().filter(|g| g.parts.iter().any(|p| was.parts.contains_key(&p.id)));
        for p in shared.flat_map(|g| &g.parts).filter(|p| d.parts.held(p.id).is_some()) {
            if let Some(x) = drawing_of(before, p.id).filter(|_| drawing_of(&c, p.id).is_none()) {
                c = give(c, p.id, x.here());
            }
        }
    }
    for x in made_from {
        let (of, on) = (drawing_of(before, x.of), was.stands_on.get(&x.of));
        if of.is_none() && on.is_none() || !is_whole_copy(d, x) {
            continue;
        }
        if let Some(of) = of.filter(|_| drawing_of(&c, x.new).is_none()) {
            c = give(c, x.new, moved_by(&of.here(), &x.m));
        }
        if let Some(on) = on {
            let mut all = all_of(&c);
            all.stands_on.entry(x.new).or_insert(*on);
            c = with(&c, all);
        }
    }
    c
}

/// The drawings of a paste's or a placed prop's parts, as the design they come from has them: `parts` gives each part's number there its number here.
/// One that has none there has none here. Asked by build/carry_stacks.rs, once a copy.
pub fn carry_drawings(c: Arc<Companion>, from: &Companion, parts: &BTreeMap<PartId, PartId>, m: &Mat4) -> Arc<Companion> {
    if from.drawings.is_none() && c.drawings.is_none() {
        return c;
    }
    let mut all = all_of(&c);
    for (there, here) in parts {
        all.parts.remove(here);
        all.stands_on.remove(here);
        if let Some(x) = drawing_of(from, *there) {
            put(&c, &mut all, *here, Arc::new(moved_by(&x.here(), m)));
        }
        let on = from.drawings.as_ref().and_then(|x| x.stands_on.get(there));
        let on = on.and_then(|on| if let StandsOn::Form(f) = on { parts.get(f).copied().map(StandsOn::Form) } else { Some(StandsOn::Nothing) });
        all.stands_on.extend(on.map(|on| (*here, on)));
    }
    with(&c, all)
}

/// What a clip of the parts `ids` takes along: the drawing of each by itself, a linked copy's too, and what they were set to stand on. None for neither.
pub fn drawings_alone(c: &Companion, ids: &[PartId]) -> Option<Drawings> {
    let all = c.drawings.as_ref()?;
    let parts: IdMap<Arc<Drawing>> = ids.iter().filter_map(|id| Some((*id, Arc::new(drawing_of(c, *id)?.here())))).collect();
    let stands_on: IdMap<StandsOn> = ids.iter().filter_map(|id| Some((*id, *all.stands_on.get(id)?))).collect();
    (!parts.is_empty() || !stands_on.is_empty()).then_some(Drawings { parts, stands_on })
}

/// The companion without what it says here of the parts `gone`. Of linked copies the next one gets the drawing of the one that goes. A part that was
/// set to stand on one of them stands on what it touches again.
pub fn drop_drawings(c: &Arc<Companion>, gone: &Ids) -> Arc<Companion> {
    let Some(all) = &c.drawings else { return c.clone() };
    let on_gone = |on: &StandsOn| matches!(on, StandsOn::Form(f) if gone.contains(f));
    if !all.parts.iter().any(|(id, _)| gone.contains(id)) && !all.stands_on.iter().any(|(id, on)| gone.contains(id) || on_gone(on)) {
        return c.clone();
    }
    let mut next = (**all).clone();
    next.parts.retain(|id, _| !gone.contains(id));
    next.stands_on.retain(|id, on| !gone.contains(id) && !on_gone(on));
    for id in all.parts.keys().filter(|id| gone.contains(id)) {
        let heir = mates(c, *id).and_then(|g| g.parts.iter().map(|p| p.id).find(|p| !gone.contains(p)));
        if let Some((heir, x)) = heir.and_then(|heir| Some((heir, drawing_of(c, heir)?))) {
            next.parts.entry(heir).or_insert_with(|| Arc::new(x.here()));
        }
    }
    with(c, next)
}

/// After `joinParts`, `separateParts` or `slicePart` (`op`), which told of `ids`: a joined part keeps its own drawing and counts as shaped by hand; of
/// one that was parted the drawing stays with the part that kept its number. `before`: the companion before the edit.
pub fn drawings_by_new(c: Arc<Companion>, before: &Companion, op: &str, ids: &PartIds) -> Arc<Companion> {
    if op == "joinParts" || before.drawings.is_none() || c.drawings.is_none() {
        return c;
    }
    // `copy_drawings` goes by the box and the number of faces, which half of a part may share with the other half.
    let mut all = all_of(&c);
    ids.added.iter().for_each(|id| drop(all.parts.remove(id)));
    with(&c, all)
}

/// The companion without the drawings that lie on none of their part's faces: the part's number was given again. Asked once, as a design is opened. One
/// whose part isn't there at all is a stale entry, and stays until those are dropped. A window's glass is a piece of its hull, so there the place counts.
pub fn forget_strangers(c: &Arc<Companion>, d: &Design) -> Arc<Companion> {
    let Some(all) = &c.drawings else { return c.clone() };
    let strangers: Vec<PartId> = all.parts.iter().filter(|(id, x)| d.parts.held(**id).is_some_and(|p| !part_faces(p).is_some_and(|m| lies_on(x, m) || shares_faces(x, m)) && !is_pane_of(c, d, **id, &places_of(x)))).map(|(id, _)| *id).collect();
    if strangers.is_empty() {
        return c.clone();
    }
    let mut next = (**all).clone();
    next.parts.retain(|id, _| !strangers.contains(id));
    with(c, next)
}

/// How near a part's faces a drawing's corner lies on them.
const NEAR_FT: f64 = 0.005;

/// Whether one of a drawing's corners lies on a mesh.
fn lies_on(x: &Drawing, m: &Mesh) -> bool {
    let places = places_of(x);
    let cell = |p: &Vec3, k: i64| p.map(|x| (x / NEAR_FT).floor() as i64 + k);
    let corners: HashSet<[i64; 3]> = m.shape.pos.view().iter().map(|p| cell(p, 0)).collect();
    // The corners first: nearly every drawing has one that still is where it was drawn.
    if places.iter().any(|p| corners.contains(&cell(p, 0))) {
        return true;
    }
    let near = |p: &Vec3, t: [&Vec3; 3]| {
        let in_box = (0..3).all(|k| t.iter().any(|q| q[k] >= p[k] - NEAR_FT) && t.iter().any(|q| q[k] <= p[k] + NEAR_FT));
        in_box && distance(p, &closest_on_tri(p, &t.map(|q| *q))) <= NEAR_FT
    };
    places.iter().any(|p| m.shape.pos.view().tris().any(|t| near(p, t)))
}

/// Whether a face of a mesh lies on what a drawing makes, or on what it was cut or united with: all of its own corners may be gone, and all of its own faces.
fn shares_faces(x: &Drawing, m: &Arc<Mesh>) -> bool {
    let own = match x {
        Drawing::Body(b) => {
            let own = placed(b).and_then(|b| areas_under(&b, m));
            own.is_ok_and(|l| l.iter().any(Option::is_some)) || on_cutter(b, m).is_ok_and(|l| l.iter().any(Option::is_some))
        }
        Drawing::Form(f) => form_faces(f).is_ok_and(|own| faces_meet(&own, m)),
    };
    own || on_a_solid(x, m)
}

/// The places in the ship of what a drawing is made of.
fn places_of(x: &Drawing) -> Vec<Vec3> {
    match x {
        Drawing::Form(f) => drawn_places(f),
        Drawing::Body(b) => b.points.iter().map(|p| apply_point(&b.frame, &p.at)).collect(),
    }
}

// ------------------------------------------------------------------ what a drawing must be

/// More sections than this is no drawing.
const MOST_SECTIONS: usize = 1024;
/// And more corners in one.
const MOST_CORNERS: usize = 512;
/// Under a half's image, before the corner's id.
pub const IMAGE: char = '-';
/// This little past a half's middle is on it.
const PAST_FT: f64 = 1e-6;

/// Which of a place's three numbers run across a section, up it and along the form.
pub fn section_axes(axis: Axis) -> [usize; 3] {
    match axis {
        Axis::X => [1, 2, 0],
        Axis::Y => [0, 2, 1],
        Axis::Z => [0, 1, 2],
    }
}

/// Why a drawing can't be stored, or None. Whether a form can be made of it is asked where it is made (build/hull/rings.rs).
pub fn drawing_problem(x: &Drawing) -> Option<String> {
    match x {
        Drawing::Form(f) => form_problem(f),
        Drawing::Body(b) => body_problem(b),
    }
}

fn form_problem(f: &FormDrawing) -> Option<String> {
    let mut seen = HashSet::new();
    let (least, n) = (if f.half { 2 } else { 3 }, f.corners.len());
    if n < least || n > MOST_CORNERS {
        return Some(format!("a {} has {least} to {MOST_CORNERS} corners, not {n}", if f.half { "half" } else { "section" }));
    }
    // A half's images have the ids with a "-" before them. Drawn whole again, the other half's corners may keep those: so both halves are found again by them.
    let taken = |s: &str| s.is_empty() || f.half && s.starts_with(IMAGE);
    if let Some(id) = f.corners.iter().find(|id| **id == *FROM_MIDDLE || id.as_str().is_some_and(taken) || !seen.insert(id.to_string())) {
        return Some(format!("every corner needs an id of its own, and \"{id}\" isn't one"));
    }
    if f.sections.len() < 2 || f.sections.len() > MOST_SECTIONS {
        return Some(format!("a form has 2 to {MOST_SECTIONS} sections, not {}", f.sections.len()));
    }
    seen.clear();
    let across = section_axes(f.axis)[0];
    for s in &f.sections {
        if !seen.insert(s.id.to_string()) {
            return Some(format!("every section needs an id of its own, and \"{}\" isn't one", s.id));
        }
        if s.places.len() != n || s.radii.len() != n {
            return Some(format!("section {} has {} places and {} radii, and the form has {n} corners", s.id, s.places.len(), s.radii.len()));
        }
        if !s.at.is_finite() || !s.places.iter().flatten().all(|x| x.is_finite()) || !s.radii.iter().all(|r| r.is_finite() && *r >= 0.0) {
            return Some(format!("the places of section {} must be numbers, and its radii 0 or more", s.id));
        }
        if let Some(i) = s.places.iter().position(|p| f.half && p[across] < -PAST_FT) {
            return Some(format!("corner {} of section {} is past the middle, where the other half is", f.corners[i], s.id));
        }
    }
    None
}

// ------------------------------------------------------------------ the text

const AXES: [(&str, Axis); 3] = [("x", Axis::X), ("y", Axis::Y), ("z", Axis::Z)];
const ENDS: [(&str, FormEnds); 4] = [("both", FormEnds::Both), ("start", FormEnds::Start), ("end", FormEnds::End), ("none", FormEnds::None)];
const HOLE_MODES: [(&str, HoleMode); 2] = [("follow", HoleMode::Follow), ("custom", HoleMode::Custom)];
const FORM_KEYS: [&str; 11] = ["kind", "axis", "frame", "corners", "half", "sections", "smooth", "ends", "holes", "steps", "print"];

/// What a text's `drawings` gave.
#[derive(Default)]
pub(super) struct Read {
    pub drawings: Option<Arc<Drawings>>,
    /// The records that couldn't be used, by key, under `parts` and `standsOn` as in the file.
    pub unused: Extra,
    /// Its keys this version doesn't know.
    pub keys: Extra,
    /// All of it, when it couldn't be used whole: of a newer version, or of another shape.
    pub value: Option<Value>,
    pub warnings: Vec<String>,
}

fn version_of(v: &Value) -> Option<f64> {
    is_int(obj(v)?.get("version"), 1.0, f64::from(u32::MAX))
}

/// Whether a newer Drydock wrote it.
fn is_newer(v: &Value) -> bool {
    version_of(v).is_some_and(|n| n > f64::from(DRAWINGS_VERSION))
}

pub(super) fn read(v: &Value) -> Read {
    let whole = |why: &str| Read { value: Some(v.clone()), warnings: vec![format!("Left out what this ship's forms were drawn with: {why}.")], ..Read::default() };
    let Some(m) = obj(v) else { return whole("it isn't an object") };
    if is_newer(v) {
        return whole("a newer Drydock wrote it");
    }
    if version_of(v).is_none() {
        return whole("its version isn't a whole number from 1");
    }
    let Some(parts) = m.get("parts").and_then(obj) else { return whole("its parts aren't an object") };
    let on = m.get("standsOn").and_then(obj);
    if m.get("standsOn").is_some() && on.is_none() {
        return whole("its standsOn isn't an object");
    }
    let (mut all, mut warnings) = (Drawings::default(), vec![]);
    let (mut bad, mut bad_on) = (Map::new(), Map::new());
    let part = |k: &Text| id_key(k).ok_or_else(|| "the key must be a part id".to_owned());
    for (k, v) in parts.iter() {
        match part(k).and_then(|id| Ok((id, read_drawing(v)?))) {
            Ok((id, x)) => drop(all.parts.insert(id, Arc::new(x))),
            Err(why) => {
                warnings.push(format!("Left out what part \"{k}\" was drawn with: {why}."));
                bad.insert_key(k.clone(), v.clone());
            }
        }
    }
    for (k, v) in on.iter().flat_map(|m| m.iter()) {
        match part(k).and_then(|id| Ok((id, read_stands_on(v)?))) {
            Ok((id, on)) => drop(all.stands_on.insert(id, on)),
            Err(why) => {
                warnings.push(format!("Left out what part \"{k}\" stands on: {why}."));
                bad_on.insert_key(k.clone(), v.clone());
            }
        }
    }
    let some = |m: Map| (!m.is_empty()).then_some(Value::Obj(m));
    let unused = some_map(Out::new().maybe("parts", some(bad)).maybe("standsOn", some(bad_on)).0);
    let drawings = (!all.parts.is_empty() || !all.stands_on.is_empty()).then(|| Arc::new(all));
    Read { drawings, unused, keys: rest(m, &["version", "parts", "standsOn"]), value: None, warnings }
}

/// The text's `drawings`: the records over what a read left. None for neither, so that a ship without drawings has no key.
pub(super) fn written(all: Option<&Drawings>, unused: &Extra, keys: &Extra, value: Option<&Value>) -> Option<Value> {
    // What a newer Drydock wrote stays as it is: nothing is put beside it.
    if let Some(v) = value.filter(|v| all.is_none() || is_newer(v)) {
        return Some(v.clone());
    }
    let kept = |k: &str| unused.as_ref().and_then(|u| u.get(k)).and_then(obj);
    let none = Drawings::default();
    let all = all.unwrap_or(&none);
    let parts = id_record(kept("parts"), &all.parts, |x| write_drawing(x));
    let on = id_record(kept("standsOn"), &all.stands_on, write_stands_on);
    if parts.is_empty() && on.is_empty() && keys.is_none() {
        return None;
    }
    let on = (!on.is_empty()).then_some(Value::Obj(on));
    Some(Out::over(keys).put("version", Value::Num(f64::from(DRAWINGS_VERSION))).put("parts", Value::Obj(parts)).maybe("standsOn", on).done())
}

fn read_stands_on(v: &Value) -> Result<StandsOn, String> {
    match v {
        Value::Str(s) if s == "none" => Ok(StandsOn::Nothing),
        v => id(Some(v)).map(StandsOn::Form).ok_or_else(|| "it must be a form's part id, or 'none'".to_owned()),
    }
}

fn write_stands_on(on: &StandsOn) -> Value {
    match on {
        StandsOn::Form(id) => Value::Num(f64::from(id.0)),
        StandsOn::Nothing => str_value("none"),
    }
}

/// A drawing as the file and the api have it, or why it isn't one.
pub fn read_drawing(v: &Value) -> Result<Drawing, String> {
    let m = obj(v).ok_or("it must be an object")?;
    match m.get("kind") {
        Some(Value::Str(k)) if k == "form" => {
            let steps = list(m.get("steps")).ok_or("a form's steps must be a list")?;
            let steps = steps.iter().map(read_step).collect::<Result<_, _>>()?;
            Ok(Drawing::Form(FormDrawing { steps, ..read_form(m)? }))
        }
        Some(Value::Str(k)) if k == "body" => read_body(m).map(Drawing::Body),
        _ => Err("its kind must be 'form' or 'body'".to_owned()),
    }
}

/// A form but for its steps.
fn read_form(m: &Map) -> Result<FormDrawing, String> {
    let word = |k: &str| flag(m.get(k)).ok_or_else(|| format!("a form's {k} must be true or false"));
    let corners = list(m.get("corners")).and_then(|l| l.iter().map(|x| text(Some(x))).collect::<Option<Vec<_>>>());
    let f = FormDrawing {
        axis: one_of(m.get("axis"), &AXES).ok_or("a form's axis must be 'x', 'y' or 'z'")?,
        frame: placement(m.get("frame")).ok_or("a form's frame must be 16 finite numbers, a 4x4 matrix row by row ending 0, 0, 0, 1, that does not flatten")?,
        corners: corners.ok_or("a form's corners must be a list of ids")?,
        half: word("half")?,
        sections: list(m.get("sections")).ok_or("a form's sections must be a list")?.iter().map(read_section).collect::<Result<_, _>>()?,
        smooth: word("smooth")?,
        ends: one_of(m.get("ends"), &ENDS).ok_or("a form's ends must be 'both', 'start', 'end' or 'none'")?,
        holes: match m.get("holes") {
            None | Some(Value::Undef | Value::Null) => vec![],
            Some(v) => list(Some(v)).ok_or("a form's holes must be a list")?.iter().map(read_hole).collect::<Result<_, _>>()?,
        },
        steps: vec![],
        print: read_print(m.get("print")),
        extra: rest(m, &FORM_KEYS),
    };
    form_problem(&f).map_or(Ok(f), Err)
}

/// One that can't be read is none: the form is made again and compared then, as one from before there were any.
fn read_print(v: Option<&Value>) -> FormPrint {
    let Some([surface @ .., triangles, joined, edges]) = nums::<FORM_PRINT>(v) else { return FormPrint::None };
    let whole = [triangles, joined].iter().all(|x| x.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(x));
    if whole { FormPrint::Of { surface, triangles: triangles as u32, joined: joined as u32, edges } } else { FormPrint::None }
}

fn write_print(x: &FormPrint) -> Option<Value> {
    let FormPrint::Of { surface, triangles, joined, edges } = x else { return None };
    let all: Vec<f64> = surface.iter().copied().chain([f64::from(*triangles), f64::from(*joined), *edges]).collect();
    Some(num_list(&all))
}

fn read_hole(v: &Value) -> Result<FormHole, String> {
    const WHAT: &str = "a hole is { id, mode, thickness, corners?, half?, sections? }";
    let m = obj(v).ok_or(WHAT)?;
    let id = text(m.get("id")).ok_or(WHAT)?;
    let mode = one_of(m.get("mode"), &HOLE_MODES).ok_or("a hole's mode must be 'follow' or 'custom'")?;
    let thickness = num(m.get("thickness")).ok_or("a hole's thickness must be a finite number")?;
    let corners = match m.get("corners") {
        None | Some(Value::Undef | Value::Null) => vec![],
        Some(v) => list(Some(v)).and_then(|l| l.iter().map(|x| text(Some(x))).collect::<Option<Vec<_>>>()).ok_or("a hole's corners must be a list of ids")?,
    };
    let half = match m.get("half") {
        None | Some(Value::Undef | Value::Null) => false,
        Some(v) => flag(Some(v)).ok_or("a hole's half must be true or false")?,
    };
    let sections = match m.get("sections") {
        None | Some(Value::Undef | Value::Null) => vec![],
        Some(v) => list(Some(v)).ok_or("a hole's sections must be a list")?.iter().map(read_section).collect::<Result<_, _>>()?,
    };
    Ok(FormHole { id, mode, thickness, corners, half, sections, extra: rest(m, &["id", "mode", "thickness", "corners", "half", "sections"]) })
}

fn read_section(v: &Value) -> Result<FormSection, String> {
    const WHAT: &str = "a section is { id, at, places: [[x, y, z], ...], radii }";
    let m = obj(v).ok_or(WHAT)?;
    let places = list(m.get("places")).and_then(|l| l.iter().map(|p| nums::<3>(Some(p))).collect::<Option<Vec<_>>>());
    let radii = list(m.get("radii")).and_then(|l| l.iter().map(|r| num(Some(r))).collect::<Option<Vec<_>>>());
    Ok(FormSection {
        id: text(m.get("id")).ok_or(WHAT)?,
        at: num(m.get("at")).ok_or(WHAT)?,
        places: places.ok_or(WHAT)?,
        radii: radii.ok_or(WHAT)?,
        extra: rest(m, &["id", "at", "places", "radii"]),
    })
}

fn read_step(v: &Value) -> Result<FormStep, String> {
    const WHAT: &str = "a step is { op, args }";
    let m = obj(v).ok_or(WHAT)?;
    let Some(Value::Str(op)) = m.get("op") else { return Err(WHAT.to_owned()) };
    Ok(FormStep { op: op.clone(), args: list(m.get("args")).ok_or(WHAT)?.to_vec(), extra: rest(m, &["op", "args"]) })
}

pub fn write_drawing(x: &Drawing) -> Value {
    match x {
        Drawing::Form(f) => write_form(f),
        Drawing::Body(b) => write_body(b),
    }
}

fn write_form(f: &FormDrawing) -> Value {
    let section = |s: &FormSection| {
        let places = s.places.iter().map(|p| num_list(p)).collect();
        Out::over(&s.extra).put("id", text_value(&s.id)).put("at", Value::Num(s.at)).put("places", Value::List(places)).put("radii", num_list(&s.radii)).done()
    };
    let hole = |h: &FormHole| {
        let o = Out::over(&h.extra).put("id", text_value(&h.id)).put("mode", word(h.mode, &HOLE_MODES)).put("thickness", Value::Num(h.thickness));
        let o = if h.mode == HoleMode::Custom || !h.corners.is_empty() { o.put("corners", text_list(&h.corners)) } else { o };
        let o = if h.half { o.put("half", Value::Bool(true)) } else { o };
        let o = if h.mode == HoleMode::Custom || !h.sections.is_empty() { o.put("sections", Value::List(h.sections.iter().map(section).collect())) } else { o };
        o.done()
    };
    let step = |s: &FormStep| Out::over(&s.extra).put("op", str_value(&s.op)).put("args", Value::List(s.args.clone())).done();
    let holes = (!f.holes.is_empty()).then(|| Value::List(f.holes.iter().map(hole).collect()));
    Out::over(&f.extra)
        .put("kind", str_value("form"))
        .put("axis", word(f.axis, &AXES))
        .put("frame", num_list(&f.frame))
        .put("corners", text_list(&f.corners))
        .put("half", Value::Bool(f.half))
        .put("sections", Value::List(f.sections.iter().map(section).collect()))
        .put("smooth", Value::Bool(f.smooth))
        .put("ends", word(f.ends, &ENDS))
        .maybe("holes", holes)
        .put("steps", Value::List(f.steps.iter().map(step).collect()))
        .maybe("print", write_print(&f.print))
        .done()
}

/// A form as a caller draws it (the api's `FormShape`). A whole drawing passes too, as the page has one in its hands: its steps and its print are left
/// out, as those are the core's alone.
impl FromValue for FormDrawing {
    fn from_value(v: &Value, place: &str) -> Result<FormDrawing, SohError> {
        let read = obj(v).ok_or_else(|| "it must be an object: { axis, frame, corners, half, sections, smooth, ends }".to_owned()).and_then(read_form);
        read.map(|f| FormDrawing { print: FormPrint::None, ..f }).map_err(|why| SohError::new(format!("{place}: {why}")))
    }
}

/// All of it as the api's companion has it: `{ parts, standsOn? }`.
pub fn read_drawings(v: &Value) -> Result<Drawings, String> {
    let m = obj(v).ok_or("they must be an object: { parts, standsOn? }")?;
    let part = |k: &Text| id_key(k).ok_or_else(|| format!("\"{k}\" isn't a part id"));
    let parts = m.get("parts").and_then(obj).ok_or("their parts must be an object")?;
    let on = match m.get("standsOn") {
        None | Some(Value::Undef) => None,
        Some(v) => Some(obj(v).ok_or("their standsOn must be an object")?),
    };
    Ok(Drawings {
        parts: parts.iter().map(|(k, v)| Ok((part(k)?, Arc::new(read_drawing(v).map_err(|why| format!("part {k}: {why}"))?)))).collect::<Result<_, String>>()?,
        stands_on: on.iter().flat_map(|m| m.iter()).map(|(k, v)| Ok((part(k)?, read_stands_on(v)?))).collect::<Result<_, String>>()?,
    })
}

pub fn write_drawings(x: &Drawings) -> Value {
    let on = (!x.stands_on.is_empty()).then(|| Value::Obj(id_record(None, &x.stands_on, write_stands_on)));
    Out::new().put("parts", Value::Obj(id_record(None, &x.parts, |x| write_drawing(x)))).maybe("standsOn", on).done()
}
