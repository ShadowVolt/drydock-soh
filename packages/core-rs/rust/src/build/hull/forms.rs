// SPDX-License-Identifier: MIT
//! Forms: Hull and Mesh parts that keep the cross-sections they were drawn with (companion/drawings.rs) and are made again in place when those
//! change. rings.rs makes the faces, form_ways.rs says where each place and face went; here is what stays with them.
//!
//! - **Every drawn place says where it went** (`HullMotion::Moved`, the curve's rings included), so panel lines, plates and UV pins go along.
//! - **Texture, place on it, glow and marks** go by section and corner: a face that parts gives them to both halves, one that goes gives way to its
//!   larger neighbor, and a rounding takes those of the side before it.
//! - **Holes of doors and windows** are closed before and cut again after (interior/cuts.rs `with_walls_whole`), and the steps are played again
//!   (steps.rs `play_again`).
//! - **Shaped by hand** is no mark. A form whose faces still have the print that Drydock's own last step gave them (`FormPrint`) was shaped by nobody, and nothing is
//!   made to find that out. For any other, one from a ship saved before there were prints too, the form is made again and the two surfaces compared, within 0.005 ft,
//!   whatever triangles they are parted into. Drydock's holes and the steps don't count. What is lost by the next change is told with it (`Lost`).
//! - **Cut by an older Drydock:** seams were left with a point on each diagonal of a bent side once, and aren't any more (boolean.rs). A form without a print that differs
//!   by such points alone is as it was drawn, but Go Back to the Sections still makes it again (`Standing::older`).
//! - **On both sides of the ship** is a linked mirrored copy, with what stands on the form (both_sides.rs).
//! - **Live symmetry** isn't done by withSymmetry here, which would part every side that crosses the plane and leave the form as if shaped by hand: a form that
//!   is kept symmetric is drawn as a half (`kept_alike`).

use super::both_sides::{copy_across, done_of, edit, id_value, made_of, put_on_both_sides, taken_off_one_side, SetBothSides};
use super::contacts::metric;
use super::edits::{check_grown, editable_part, made, replaced_moving, HullPartOptions, HullPartOptionsType};
use super::form_edge::{corners_for_edge, rounding_notes, PlacesOn};
use super::form_ways::{in_old_looks, Looks, Ways};
use super::frames::{on_frame, point_text, Frame};
use super::elements::topology;
use super::faces::{face_numbers, is_inner};
use super::kernel::{check_closed_solid, signed_volume, Tri, TriGrid, NO_GROUP};
use super::welded_view::welded_view;
use super::loft::{laid, section_loft, Laid, LoftCaps, LoftForm, SectionLoftSpec};
use super::rings::{build, build_like, clear_build, form_mesh, Built, FaceOf, Skin};
use super::steps::{cutters_of, not_made, play_again, with_cutter, Played};
use super::symmetry::{checked, is_mirrored, plane_text, SymmetrySpec};
use crate::build::body::lies::one_surface;
use crate::build::body::make::{body_state, carries, form_print, has_form_print, off_faces, redrawn};
use crate::build::fresh_look::{all_plain, is_plain, on_hull_material, HULL_SLOT};
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::build::shapes::Shading;
use crate::build::tiles_kept::{tiles_kept, Went};
use crate::companion::drawings::{drawing_of, drawing_problem, newer_has_it, section_axes, with_drawing, write_drawing, Drawing, FormDrawing, FormEnds, FormHole, FormPrint, FormSection, FormStep, HoleMode, IMAGE};
use crate::companion::outline::FROM_MIDDLE;
use crate::companion::drop::unlink_parts;
use crate::companion::links::group_key_of;
use crate::companion::{Axis, Companion, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::parts::PartId;
use crate::format::view::{object, text};
use crate::geometry::rasterise::part_faces;
use crate::given::TypeOrName;
use crate::interior::cuts::{has_holes, whole_of, with_walls_whole_then};
use crate::interior::given::bag;
use crate::interior::kept::MeshKept;
use crate::interior::work::Work;
use crate::mesh::Mesh;
use crate::model::change::{ChangeEvent, NoteWarning};
use crate::model::commands::{add_part, replace_geometry, ReplaceGeometryOpts};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::hull_motion::HullMotion;
use crate::model::mat4::{identity, invert_affine, multiply, Mat4};
use crate::model::args::{Args, FromValue};
use crate::planned::Makers;
use crate::vec3::{cross, distance, distance2_to_segment, dot, lerp, scale, sub, unit_recip, Moved, Vec3};
use crate::wire::Value;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// The loft of addForm and setForm. A file's form is read without looking at what else it says, but a caller who asks for
/// rounded ends here would get square ones without a word.
fn form_given(a: &mut Args, i: usize, name: &str) -> Result<FormDrawing, SohError> {
    let v = a.value(i)?.unwrap_or(Value::Undef);
    if matches!(&v, Value::Obj(m) if m.get("round").is_some()) {
        return Err(SohError::new(format!("{name}: there is no round here, as a loft by corners has no rounded ends; add_section_loft takes round: {{ start?, end? }} in its spec. Nothing was changed.")));
    }
    FormDrawing::from_value(&v, name)
}

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("addForm", |a, _| Ok(Arc::new(AddForm { shape: form_given(a, 0, "addForm: shape")?, opts: a.typed_or_default(1, "addForm: opts")? })));
    makers.own("setForm", |a, _| Ok(Arc::new(SetForm { part: a.id(0)?, shape: form_given(a, 1, "setForm: shape")?, opts: a.typed_or_default(2, "setForm: opts")? })));
    makers.own("setBothSides", |a, _| {
        let Some(Value::Bool(on)) = a.value(1)? else { return Err(crate::api::plain::must_be("setBothSides: on", "true or false")) };
        Ok(Arc::new(SetBothSides { part: a.id(0)?, on }))
    });
    makers.own("redraw", |a, _| Ok(Arc::new(Redraw { part: a.id(0)? })));
    super::to_form::register(makers);
}

bag! {
    #[derive(Default)]
    pub struct NewFormOpts {
        may {
            /// The type of the new part, 'Hull' or 'Mesh'; a Hull when left out.
            ty: String = "type",
            group: String = "group",
            /// A linked mirrored copy across the ship's middle.
            both_sides: bool = "bothSides",
            /// Plain (build/fresh_look.rs), default for Hull parts; pass false for the hull material.
            flat_color: bool = "flatColor",
            /// Whether the sections' places are its corners, as when left out, or where its rounded edge passes.
            places_on: PlacesOn = "placesOn",
        }
    }
}

bag! {
    #[derive(Default)]
    pub struct SetFormOpts {
        may {
            /// Makes the linked mirrored copy across the ship's middle, or takes it away. Left out: as it is.
            both_sides: bool = "bothSides",
            /// As in `NewFormOpts`.
            places_on: PlacesOn = "placesOn",
        }
    }
}

/// A new part from drawn sections, which it keeps.
#[derive(Clone)]
pub struct AddForm {
    /// Without steps: a caller can't give any.
    pub shape: FormDrawing,
    pub opts: NewFormOpts,
}

/// Changes what a part was drawn with, and makes it again in place. For a linked copy the shape is given as this copy has it.
#[derive(Clone)]
pub struct SetForm {
    pub part: PartId,
    /// Without steps, which stay as they are.
    pub shape: FormDrawing,
    pub opts: SetFormOpts,
}

/// Go Back to the Sections: makes a part from its drawing again. What was done to it by hand is lost, and the note says so.
#[derive(Clone)]
pub struct Redraw {
    pub part: PartId,
}

/// The shape a caller gave, by its corners.
fn by_corners(shape: &FormDrawing, on: Option<PlacesOn>) -> Result<FormDrawing, SohError> {
    if on == Some(PlacesOn::Edge) { corners_for_edge(shape) } else { Ok(shape.clone()) }
}

fn no<T>(what: &str, why: impl std::fmt::Display) -> Result<T, SohError> {
    Err(SohError::new(format!("{what}: {why}. Nothing was changed.")))
}

impl Op for AddForm {
    fn label(&self) -> String {
        "New form".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        const WHAT: &str = "can't make a new form";
        let is_window = self.opts.ty.as_deref() == Some("Window");
        let ty = if is_window {
            HullPartOptionsType::Mesh
        } else {
            match self.opts.ty.as_deref() {
                None => HullPartOptionsType::Hull,
                Some(t) => match HullPartOptionsType::from_name(t) {
                    Some(t) => t,
                    None => return no(WHAT, format!("its type is 'Hull', 'Mesh' or 'Window', not \"{t}\"")),
                },
            }
        };
        let ty_name = if is_window { "Window" } else { ty.name() };
        let shape = by_corners(&self.shape, self.opts.places_on)?;
        if self.opts.both_sides == Some(true) {
            let alone = object([("type", text(ty_name)), ("group", self.opts.group.as_deref().map_or(Value::Undef, text)), ("flatColor", self.opts.flat_color.map_or(Value::Undef, Value::Bool))]);
            let done = done_of(before, vec![edit("addForm", vec![shape_value(&shape), alone])])?;
            let Some(id) = done.told.ids.as_ref().and_then(|ids| ids.added.first().copied()) else { return no(WHAT, "it came out without a number") };
            return Ok(made_of(put_on_both_sides(done, id)?));
        }
        let d = before.design();
        check_holes_lockstep(&shape, WHAT)?;
        let made = clear_build(&shape)?;
        let faces = if is_window {
            let base = if self.opts.flat_color == Some(false) { made.mesh.faces } else { all_plain(&made.mesh.faces) };
            crate::interior::canopy::apply_glass_opacity(&base, None)?
        } else {
            match ty {
                _ if self.opts.flat_color == Some(true) => all_plain(&made.mesh.faces),
                HullPartOptionsType::Hull if self.opts.flat_color == Some(false) => on_hull_material(d, &made.mesh.faces),
                HullPartOptionsType::Hull => all_plain(&made.mesh.faces),
                _ => made.mesh.faces,
            }
        };
        let open = open_end(shape.ends).map(|at| format!("the form is open at {at}: cuts, slices and plates need a closed one"));
        let notes = open.into_iter().chain(rounding_notes(&shape)).collect();
        new_form(before, ty_name, faces, self.opts.group.clone(), shape, notes)
    }
}

/// `faces` as a new part that keeps its sections.
fn new_form<'a>(before: &State, ty_name: &str, faces: Arc<Mesh>, group: Option<String>, shape: FormDrawing, notes: Vec<String>) -> Result<Made<'a>, SohError> {
    let d = before.design();
    let shape = FormDrawing { print: form_print(&shape, &faces), ..shape };
    let part = new_part(d, &TypeOrName::Name(ty_name.into()), &PartGeometry::Faces { faces }, None, &NewPartOptions { group, operator: None })?;
    let (design, told) = add_part(d, &part)?;
    let id = told.ids.as_ref().and_then(|ids| ids.added.first().copied());
    Ok(made(before, design, told, notes, vec![]).recording(move |c, _| match id {
        Some(id) => with_drawing(&c, id, Some(Drawing::Form(shape))),
        None => Ok(c),
    }))
}

/// Where a form is open.
fn open_end(ends: FormEnds) -> Option<&'static str> {
    match ends {
        FormEnds::Both => None,
        FormEnds::Start => Some("its end"),
        FormEnds::End => Some("its start"),
        FormEnds::None => Some("both ends"),
    }
}

/// What the notes say of a loft that isn't closed. As the caller names its ends: a drawing has them the other way round where the sections were given
/// from the far end on.
pub(super) fn open_notes(caps: Option<LoftCaps>) -> Vec<String> {
    let open = open_end(form_ends(caps));
    open.map(|at| format!("the loft is open at {at}; join it to another shell with cutPart (union) to close it")).into_iter().collect()
}

impl Op for SetForm {
    fn label(&self) -> String {
        format!("Change the sections of part {}", self.part)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let part = self.part;
        let what = format!("can't change the sections of part {part}");
        let old = form_here(before, part, &what)?;
        let shape = by_corners(&self.shape, self.opts.places_on)?;
        let to = FormDrawing { steps: old.steps.clone(), print: old.print, extra: shape.extra.clone().or_else(|| old.extra.clone()), ..shape };
        check_holes_lockstep(&to, &what)?;
        let to = kept_alike(before.companion(), part, to, &what)?;
        let by_hand = form_state(before.design(), before.companion(), part)? == Some(FormState::ByHand);
        let changed = by_hand || to != old;
        let copy = copy_across(before.companion(), part);
        let Some(on) = self.opts.both_sides.filter(|on| *on != copy.is_some()) else {
            return if changed { remade(before, part, Change { notes: rounding_notes(&to), old, to, by_hand, flat: None, flat_color: None, note_replayed: false, all_fit: false, tell: 0..usize::MAX }) } else { Ok(Made::unchanged(before)) };
        };
        // Its own edits, one after the other, each with all that follows it.
        if on && has_holes(before, part) {
            return no(&what, "it has a door or a window in it, and a linked copy would have the hole without the door. Take the door out first, or copy the form by itself");
        }
        let first = if changed { vec![edit("setForm", vec![id_value(part), shape_value(&to)])] } else { vec![] };
        let done = done_of(before, first)?;
        Ok(made_of(match copy {
            Some(copy) => taken_off_one_side(done, part, copy)?,
            None => put_on_both_sides(done, part)?,
        }))
    }
}

impl Op for Redraw {
    fn label(&self) -> String {
        format!("Draw part {} from its sections again", self.part)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let part = self.part;
        if let Some(made) = redrawn(before, part)? {
            return Ok(made);
        }
        let old = form_here(before, part, &format!("can't draw part {part} again"))?;
        let stands = standing(before.design(), before.companion(), part, &old);
        let drawn = stands.as_ref().is_some_and(|x| x.state == FormState::Drawn);
        if drawn && !stands.is_some_and(|x| x.older) {
            return Ok(Made::unchanged(before));
        }
        remade(before, part, Change { to: old.clone(), old, by_hand: !drawn, flat: None, flat_color: None, note_replayed: false, all_fit: false, notes: vec![], tell: 0..0 })
    }
}

/// What a part was drawn with, as this part has it, or the refusal for one that has no sections.
fn form_here(before: &State, part: PartId, what: &str) -> Result<FormDrawing, SohError> {
    let c = before.given_companion(|| format!("{what}: its sections are kept in Drydock's own notes, and none came with the design"))?;
    match drawing_of(c, part).map(|x| x.here()) {
        Some(Drawing::Form(f)) => Ok(f),
        _ => no(what, "it wasn't drawn from sections. addForm makes a part that is"),
    }
}

/// Removes step `step` (1-based index into `old.steps`, matching `cuts_of`) from a form and rebuilds it cleanly without that step.
pub(crate) fn remove_form_step<'a>(before: &'a State, part: PartId, old: FormDrawing, step: u32) -> Result<Made<'a>, SohError> {
    let Some(idx) = step.checked_sub(1).map(|i| i as usize).filter(|&i| i < old.steps.len()) else {
        return Err(SohError::new(format!("it keeps no cut with the number {step}")));
    };
    let mut to = old.clone();
    to.steps.remove(idx);
    let by_hand = form_state(before.design(), before.companion(), part)? == Some(FormState::ByHand);
    remade(before, part, Change { old, to, by_hand, flat: None, flat_color: None, note_replayed: false, all_fit: false, notes: vec![format!("part {part}: the cut is taken out")], tell: 0..0 })
}

/// Cuts a form's step `step` with `solid` instead, which is in the ship.
pub(crate) fn change_form_step<'a>(before: &'a State, part: PartId, old: FormDrawing, step: u32, solid: &Mesh) -> Result<Made<'a>, SohError> {
    let no = |why: String| Err(SohError::new(why));
    let Some(idx) = step.checked_sub(1).map(|i| i as usize).filter(|&i| i < old.steps.len()) else { return no(format!("it keeps no cut with the number {step}")) };
    let Some(changed) = with_cutter(&old.steps[idx], &old.frame, solid)? else { return no(format!("number {step} is a slice, a shell or plates, which can only be taken out")) };
    let mut to = old.clone();
    to.steps[idx] = changed;
    let by_hand = form_state(before.design(), before.companion(), part)? == Some(FormState::ByHand);
    remade(before, part, Change { old, to, by_hand, flat: None, flat_color: None, note_replayed: false, all_fit: true, notes: vec![], tell: idx..idx + 1 })
}

// ------------------------------------------------------------------ made again in place

/// What a form was, and is to be, both as the part has it.
struct Change {
    old: FormDrawing,
    to: FormDrawing,
    /// It was shaped by hand since, which is lost.
    by_hand: bool,
    /// Whether it is to be lit flat; None to leave that as it is.
    flat: Option<bool>,
    /// Whether to override the face look to flat color (`Some(true)`) or hull material (`Some(false)`); None keeps existing looks.
    flat_color: Option<bool>,
    /// Whether to emit a note reporting how many saved steps were replayed.
    note_replayed: bool,
    /// Whether a step that was made and doesn't fit any more refuses the change, and so does one of `tell`.
    all_fit: bool,
    notes: Vec<String>,
    /// The steps, by their place in the list, whose cut Claude is told of again.
    tell: std::ops::Range<usize>,
}

/// The faces of a new form in the look of an earlier one's, for what has no face to take its look from: plain when any of it still is, as it began so, and on
/// the hull material when any of it was.
pub(crate) fn like(d: &Design, old: &Mesh, faces: &Arc<Mesh>) -> Arc<Mesh> {
    let blocks = || (0..old.attrs.blocks()).map(|b| decode_face_attr(old.attrs.block(b)));
    if blocks().any(|a| a.is_ok_and(|a| is_plain(&a))) {
        all_plain(faces)
    } else if blocks().any(|a| a.is_ok_and(|a| a.tex_index == Some(HULL_SLOT))) {
        on_hull_material(d, faces)
    } else {
        faces.clone()
    }
}

/// Makes a form again in place. Drydock's holes in it are closed before and cut again after; its steps are played again in between.
fn remade<'a>(before: &'a State, part: PartId, x: Change) -> Result<Made<'a>, SohError> {
    let what = format!("can't change the sections of part {part}");
    let with_holes = editable_part(before.design(), part, &what)?.clone();
    let (was, now) = (build_like(&x.old, &with_holes)?, clear_build(&x.to)?);
    let (old_skin, new_skin) = (Skin::on_built(&x.old, &was)?, Skin::on_built(&x.to, &now)?);
    let mut notes = x.notes.clone();
    if x.by_hand {
        let lost = standing(before.design(), before.companion(), part, &x.old).and_then(|x| x.lost);
        notes.push(match lost {
            Some(lost) => format!("What was shaped by hand on part {part} is gone, as it was made from its sections again: {}.", lost.text()),
            None => format!("What was shaped by hand on part {part} is gone: it is as its sections have it."),
        });
    }
    let ways = Ways::new((&x.old, &old_skin), (&x.to, &new_skin));
    let back = Ways::new((&x.to, &new_skin), (&x.old, &old_skin));

    // Beside the part its steps, where they are now, and the print of its faces before the holes of doors and windows are cut again.
    let tool = |s: &State| -> Result<(Made<'static>, (Vec<FormStep>, FormPrint)), SohError> {
        let d = s.design();
        let print = |d: &Design| d.parts.held(part).and_then(|p| part_faces(p)).map_or(FormPrint::None, |m| form_print(&x.to, m));
        let whole = editable_part(d, part, &what)?;
        let looks = Looks::of(whole, &was, &old_skin);
        let faces = in_old_looks(&now, &like(d, whole, &now.mesh.faces), &back, &looks, x.flat);
        let faces = match x.flat_color {
            Some(true) => all_plain(&faces),
            Some(false) => {
                let any_plain = (0..faces.faces()).any(|f| decode_face_attr(faces.attr(f)).is_ok_and(|a| is_plain(&a)));
                let unplain = if any_plain {
                    let new: Vec<Vec<u8>> = (0..faces.faces())
                        .map(|f| {
                            decode_face_attr(faces.attr(f))
                                .map(|a| {
                                    if is_plain(&a) {
                                        crate::format::geometry::encode_face_attr(&crate::format::geometry::FaceAttr { paint: None, ..a })
                                    } else {
                                        faces.attr(f).to_vec()
                                    }
                                })
                                .unwrap_or_else(|_| faces.attr(f).to_vec())
                        })
                        .collect();
                    let mut c = crate::mesh::Columns::of(&faces);
                    c.set_attrs(new.iter().enumerate().map(|(f, a)| (f as u32, &a[..])));
                    c.finish(Some(&faces))
                } else {
                    faces
                };
                if d.parts.held(part).is_some_and(|p| p.ty == crate::format::part_types::HULL) {
                    on_hull_material(d, &unplain)
                } else {
                    unplain
                }
            }
            None => faces,
        };
        // The corners round a hole too: a line beside a door is on a triangle that has some of them.
        let points = ways.moves(&[&with_holes, whole]);
        let moved: Vec<Moved> = points.iter().map(|[from, to]| Moved { from: *from, to: *to }).collect();
        let faces = tiles_kept(d, s.companion(), part, &faces, &Went::Points(&moved));
        check_grown(d, tris(whole), tris(&faces), &what, "the form")?;
        // Where it was only shaped by hand no drawn place went anywhere, and what lies on it is put on the new faces.
        let own = if points.is_empty() { HullMotion::Reseat { part, points: None } } else { HullMotion::Moved { part, points: with_reparted(points, &was, &now) } };
        let (design, told, mut motions, made_from) = replaced_moving(s, part, &faces, notes.clone(), vec![], vec![own])?.of_the_parts();
        if x.to.steps.is_empty() {
            let print = print(&design);
            return Ok((Made::new(design, told).moving(motions).made_from(made_from), (vec![], print)));
        }
        // By the drawn corners, all of them: some may have been cut away.
        let drawn = ways.moves(&[&was.mesh.faces]);
        let played = played(State::new(design, s.companion().clone()), part, whole, &drawn, [&x.old, &x.to])?;
        if x.all_fit {
            // One that wasn't made before the change either is no reason to refuse it.
            let was_made = |k: &usize| x.tell.contains(k) || x.old.steps.get(*k).is_some_and(|s| not_made(&s.extra).is_none());
            let why: Vec<&str> = played.refused.iter().filter(|(k, _)| was_made(k)).map(|(_, why)| &why[..]).collect();
            if !why.is_empty() {
                return Err(SohError::new(why.join(" ")));
            }
        }
        motions.extend(played.motions);
        let mut told = left_out(told, part, played.notes);
        told.notes.extend(played.unpainted);
        told.told.extend(played.told.into_iter().filter(|(k, _)| x.tell.contains(k)).map(|t| t.1));
        let n = played.steps.iter().filter(|s| not_made(&s.extra).is_none()).count();
        if x.note_replayed && n > 0 {
            let what = if n == 1 { "1 saved cut was".to_owned() } else { format!("{n} saved cuts were") };
            told.notes.push(format!("{what} replayed on part {part}; pass clearCuts: true to replace without saved cuts."));
        }
        let design = played.state.design().clone();
        let print = print(&design);
        Ok((Made::new(design, told).moving(motions).made_from(made_from), (played.steps, print)))
    };
    let to = x.to.clone();
    let record = move |c: Arc<Companion>, (steps, print): (Vec<FormStep>, FormPrint)| {
        // Of linked copies one alone has it, in its own place.
        let (holder, way) = drawing_of(&c, part).map_or_else(|| (part, identity()), |x| (x.part, x.matrix));
        let frame = if holder == part { to.frame } else { multiply(&invert_affine(&way)?, &to.frame) };
        with_drawing(&c, holder, Some(Drawing::Form(FormDrawing { frame, steps, print, ..to })))
    };
    if let Some(made) = with_walls_whole_then(before, &[part], &tool, record.clone())? {
        return Ok(made);
    }
    let (made, kept) = tool(before)?;
    Ok(made.recording(move |c, _| record(c, kept)))
}

/// Where the places of a form went, and those that stayed at the corners of a side that is parted the other way now: the skin between them moved, and what is on
/// it goes along. The light of a side hangs on the stretches beside it, so a change there can turn it.
fn with_reparted(mut points: Vec<[Vec3; 2]>, was: &Built, now: &Built) -> Vec<[Vec3; 2]> {
    let key = |p: &Vec3| p.map(|x| (x + 0.0).to_bits());
    let mut known: HashSet<[u64; 3]> = points.iter().map(|x| key(&x[0])).collect();
    let tris = |b: &Built| -> Vec<[Vec3; 3]> {
        let m = &b.mesh;
        (0..m.faces.faces())
            .filter(|f| matches!(m.of[*f as usize], FaceOf::Side { .. } | FaceOf::HoleSide { .. }))
            .flat_map(|f| m.faces.tris(f))
            .map(|t| m.faces.shape.pos.view().tri(t).map(|p| *p))
            .collect()
    };
    let corners = |t: &[Vec3; 3]| {
        let mut l = t.each_ref().map(key);
        l.sort_unstable();
        l
    };
    let there: HashSet<[[u64; 3]; 3]> = tris(now).iter().map(corners).collect();
    let gone: Vec<[Vec3; 3]> = tris(was).into_iter().filter(|t| t.iter().all(|p| !known.contains(&key(p))) && !there.contains(&corners(t))).collect();
    for p in gone.iter().flatten() {
        if known.insert(key(p)) {
            points.push([*p, *p]);
        }
    }
    points
}

/// The steps of a form played on `now`, in which it was just made again. `was`: its faces before that, with the holes closed; `ways`: where each of its drawn
/// corners went.
fn played(now: State, part: PartId, was: &Arc<Mesh>, ways: &[[Vec3; 2]], [from, to]: [&FormDrawing; 2]) -> Result<Played, SohError> {
    play_again(now, part, was, ways, from, to)
}

/// What the notes say of steps that don't fit now: one note, with a Show for the form.
pub(crate) fn left_out(mut told: ChangeEvent, part: PartId, notes: Vec<String>) -> ChangeEvent {
    if !notes.is_empty() {
        let note = notes.join(" ");
        let short = if notes.len() == 1 { format!("One cut in part {part} doesn't fit now") } else { format!("{} cuts in part {part} don't fit now", notes.len()) };
        told.warnings.push(NoteWarning { note: note.clone(), short, parts: Some(vec![part]) });
        told.notes.push(note);
    }
    told
}

pub(crate) fn tris(m: &Mesh) -> f64 {
    (m.corners_len() / 3) as f64
}

/// Validates 1-to-1 lockstep sections and invariants between outer `FormDrawing` and its holes.
fn check_holes_lockstep(f: &FormDrawing, what: &str) -> Result<(), SohError> {
    if f.holes.is_empty() {
        return Ok(());
    }
    if f.ends == FormEnds::Both {
        return no(what, "open at least one end (Start, End, or None) for a form with holes");
    }
    let mut seen_ids = HashSet::new();
    let mut follow_count = 0usize;
    for (hi, h) in f.holes.iter().enumerate() {
        let label = h.id.as_str().filter(|s| !s.is_empty()).map_or_else(|| format!("hole {}", hi + 1), |s| format!("hole \"{s}\""));
        if h.id.as_str().is_some_and(str::is_empty) || !seen_ids.insert(h.id.to_string()) {
            return no(what, format!("every hole needs a unique id, and \"{}\" isn't one", h.id));
        }
        if !h.thickness.is_finite() || h.thickness < 0.0 {
            return no(what, format!("{label}: thickness must be a finite number 0 or greater"));
        }
        match h.mode {
            HoleMode::Follow => {
                follow_count += 1;
                if follow_count > 1 {
                    return no(what, format!("{label}: a form can only have one Follow hole. Switch extra holes to Custom"));
                }
                if h.thickness < 0.01 {
                    return no(what, format!("{label}: wall thickness must be at least 0.01 ft"));
                }
            }
            HoleMode::Custom => {
                if h.sections.len() != f.sections.len() {
                    return no(
                        what,
                        format!("{label} has {} sections, expected {} to match the outer form", h.sections.len(), f.sections.len()),
                    );
                }
                let mut sec_ids = HashSet::new();
                for (si, (hs, os)) in h.sections.iter().zip(&f.sections).enumerate() {
                    if !sec_ids.insert(hs.id.to_string()) {
                        return no(what, format!("{label}: duplicate section id \"{}\"", hs.id));
                    }
                    if (hs.at - os.at).abs() > 1e-6 {
                        return no(
                            what,
                            format!("{label} section {} sits at {:.4} ft, expected {:.4} ft to match the outer form", si + 1, hs.at, os.at),
                        );
                    }
                    if hs.places.len() != h.corners.len() || hs.radii.len() != h.corners.len() {
                        return no(
                            what,
                            format!("{label} section {} has {} places and {} radii, expected {}", si + 1, hs.places.len(), hs.radii.len(), h.corners.len()),
                        );
                    }
                    if !hs.places.iter().flatten().all(|x| x.is_finite()) || !hs.radii.iter().all(|r| r.is_finite() && *r >= 0.0) {
                        return no(what, format!("{label} section {}: places must be finite numbers and radii 0 or greater", si + 1));
                    }
                }
                let min_corners = if h.half { 2 } else { 3 };
                if h.corners.len() < min_corners {
                    return no(what, format!("{label} needs at least {min_corners} corners"));
                }
                let mut corner_ids = HashSet::new();
                for cid in &h.corners {
                    let bad = cid.as_str().is_some_and(|s| s.is_empty() || (h.half && s.starts_with(IMAGE))) || *cid == *FROM_MIDDLE;
                    if bad || !corner_ids.insert(cid.to_string()) {
                        return no(what, format!("{label}: every corner needs a unique id, and \"{cid}\" isn't one"));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Converts a single `Custom` hole to symmetric `half: true` relative to `(middle, sign)` in the outer form's frame.
/// Returns `None` if the hole cannot be cleanly halved or turned into a twin-bore pair.
fn hole_half_of(h: &FormHole, across: usize, up: usize, middle: f64, sign: f64) -> Option<FormHole> {
    const ON_FT: f64 = 1e-6;
    if h.mode == HoleMode::Follow || h.half {
        return Some(h.clone());
    }
    let out = |p: &Vec3| sign * (p[across] - middle);
    // Case 1: strictly on the kept side -> becomes a twin-bore pair (half: true).
    if h.sections.iter().all(|s| s.places.iter().all(|p| out(p) >= 0.01)) {
        let sections = h
            .sections
            .iter()
            .map(|s| FormSection {
                places: s
                    .places
                    .iter()
                    .map(|p| {
                        let mut q = *p;
                        q[across] = out(p);
                        q
                    })
                    .collect(),
                ..s.clone()
            })
            .collect();
        return Some(FormHole { half: true, sections, ..h.clone() });
    }
    // Case 2: straddles the middle plane -> slice to kept half (same convention as outer `half_of`).
    let n = h.corners.len();
    let mine: Vec<bool> = (0..n).map(|i| h.sections.iter().all(|s| out(&s.places[i]) >= -ON_FT)).collect();
    if (0..n).any(|i| !mine[i] && h.sections.iter().any(|s| out(&s.places[i]) > ON_FT)) {
        return None;
    }
    let first = (0..n).find(|i| mine[*i] && !mine[(i + n - 1) % n])?;
    let mut run: Vec<usize> = (0..n).map(|k| (first + k) % n).take_while(|i| mine[*i]).collect();
    if run.len() < 2 || run.len() != mine.iter().filter(|x| **x).count() {
        return None;
    }
    let height = |i: usize| h.sections.iter().map(|s| s.places[i][up]).sum::<f64>();
    if height(run[0]) > height(run[run.len() - 1]) {
        run.reverse();
    }
    let bare = |i: &usize| h.corners[*i].as_str().and_then(|s| s.strip_prefix(IMAGE)).filter(|s| !s.is_empty() && !s.starts_with(IMAGE) && *s != FROM_MIDDLE);
    let imaged = run.iter().all(|i| bare(i).is_some());
    let id = |i: &usize| match bare(i) {
        Some(s) if imaged => Text::from(s),
        _ if h.corners[*i].as_str().is_some_and(|s| s.starts_with(IMAGE)) => new_id("h", *i, Some(&h.corners)),
        _ => h.corners[*i].clone(),
    };
    let sections = h
        .sections
        .iter()
        .map(|s| FormSection {
            places: run
                .iter()
                .map(|i| {
                    let mut q = s.places[*i];
                    q[across] = out(&s.places[*i]).max(0.0);
                    q
                })
                .collect(),
            radii: run.iter().map(|i| s.radii[*i]).collect(),
            ..s.clone()
        })
        .collect();
    Some(FormHole { half: true, corners: run.iter().map(id).collect(), sections, ..h.clone() })
}

// ------------------------------------------------------------------ live symmetry

/// The sections of a part that is kept symmetric, alike on both sides of its plane: as they are where they are so already, else as a half, drawn from the side
/// that is kept. Refused where neither can be: a corner that is on one side here and on the other there, or a plane that isn't the form's middle.
fn kept_alike(c: &Companion, part: PartId, f: FormDrawing, what: &str) -> Result<FormDrawing, SohError> {
    let Some(s) = c.symmetry.get(&part) else { return Ok(f) };
    let spec = SymmetrySpec { axis: Some(s.axis), at: Some(s.at), keep: Some(s.keep_positive), twin: None };
    if is_mirrored(&form_mesh(&f)?.faces, &spec, None)? {
        return Ok(f);
    }
    let half = if f.half { None } else { half_of(&f, s.axis, s.at, s.keep_positive) };
    match half {
        Some(half) => Ok(half),
        None => no(what, format!("it is kept symmetric about {}, and these sections aren't alike on both sides of that. Draw them as a half, or turn the part's symmetry off", plane_text(&checked(&spec, what)?))),
    }
}

/// A form's corners on one side of the plane square to a ship's axis, as a half whose middle is that plane. None where the plane doesn't part its corners.
fn half_of(f: &FormDrawing, axis: Axis, at: f64, keep_positive: bool) -> Option<FormDrawing> {
    const ON_FT: f64 = 1e-6;
    let row = 4 * axis as usize;
    let [across, up, _] = section_axes(f.axis);
    let (way, scale) = (f.frame[row + across], (0..3).map(|k| f.frame[row + k].abs()).fold(0.0, f64::max));
    if (0..3).any(|k| k != across && f.frame[row + k].abs() > 1e-9 * scale) {
        return None;
    }
    let middle = (at - f.frame[row + 3]) / way;
    let sign = if (way > 0.0) == keep_positive { 1.0 } else { -1.0 };
    // How far each place is from the middle, on the side that is kept.
    let out = |p: &Vec3| sign * (p[across] - middle);
    let n = f.corners.len();
    let mine: Vec<bool> = (0..n).map(|i| f.sections.iter().all(|s| out(&s.places[i]) >= -ON_FT)).collect();
    if (0..n).any(|i| !mine[i] && f.sections.iter().any(|s| out(&s.places[i]) > ON_FT)) {
        return None;
    }
    // They follow one another, once round.
    let first = (0..n).find(|i| mine[*i] && !mine[(i + n - 1) % n])?;
    let mut run: Vec<usize> = (0..n).map(|k| (first + k) % n).take_while(|i| mine[*i]).collect();
    if run.len() < 2 || run.len() != mine.iter().filter(|x| **x).count() {
        return None;
    }
    let height = |i: usize| f.sections.iter().map(|s| s.places[i][up]).sum::<f64>();
    if height(run[0]) > height(run[run.len() - 1]) {
        run.reverse();
    }
    // The half is on the side that is kept, unless its corners have the ids of images there: it is drawn on the other side then, which is the same form, and
    // each half is still found by its ids.
    let bare = |i: &usize| f.corners[*i].as_str().and_then(|s| s.strip_prefix(IMAGE)).filter(|s| !s.is_empty() && !s.starts_with(IMAGE) && *s != FROM_MIDDLE);
    let imaged = run.iter().all(|i| bare(i).is_some());
    let id = |i: &usize| match bare(i) {
        Some(s) if imaged => Text::from(s),
        _ if f.corners[*i].as_str().is_some_and(|s| s.starts_with(IMAGE)) => new_id("c", *i, Some(&f.corners)),
        _ => f.corners[*i].clone(),
    };
    let way = if imaged { -sign } else { sign };
    let same_frame = middle.abs() < ON_FT && way > 0.0;
    let (mut own, middle) = (identity(), if same_frame { 0.0 } else { middle });
    (own[5 * across], own[4 * across + 3]) = (way, middle);
    let place = |p: &Vec3| {
        let mut q = *p;
        q[across] = (sign * (p[across] - middle)).max(0.0);
        q
    };
    let section = |s: &FormSection| FormSection { places: run.iter().map(|i| place(&s.places[*i])).collect(), radii: run.iter().map(|i| s.radii[*i]).collect(), ..s.clone() };
    let holes: Option<Vec<FormHole>> = f.holes.iter().map(|h| hole_half_of(h, across, up, middle, sign)).collect();
    let holes = holes?;
    Some(FormDrawing { half: true, frame: if same_frame { f.frame } else { multiply(&f.frame, &own) }, corners: run.iter().map(id).collect(), sections: f.sections.iter().map(section).collect(), holes, ..f.clone() })
}

// ------------------------------------------------------------------ on both sides of the ship

fn shape_value(f: &FormDrawing) -> Value {
    write_drawing(&Drawing::Form(f.clone()))
}

/// A hole of Drydock's is about to go into a part. A form that is on both sides of the ship ends its link first: each copy keeps the drawing for
/// itself, and the note says so. Every hole asks it (interior/cuts.rs `open`), before the part's faces change.
pub(crate) fn end_link_for_hole(w: &mut Work, part: PartId) -> Result<(), SohError> {
    let c = w.companion().clone();
    let Some(key) = group_key_of(&c.links, part) else { return Ok(()) };
    let Some(own) = drawing_of(&c, part).filter(|x| carries(&x.drawing)) else { return Ok(()) };
    let others: Vec<PartId> = c.links.get(&key).iter().flat_map(|g| &g.parts).map(|p| p.id).filter(|id| *id != part).collect();
    let keeps = if matches!(&*own.drawing, Drawing::Body(_)) { "points and edges" } else { "sections" };
    let theirs = others.first().and_then(|id| Some((*id, drawing_of(&c, *id)?.here())));
    let mut next = Arc::new(Companion { links: unlink_parts(&c.links, &[part].into()), ..(*c).clone() });
    next = with_drawing(&next, part, Some(own.here()))?;
    if let Some((id, x)) = theirs.filter(|(id, _)| drawing_of(&next, *id).is_none()) {
        next = with_drawing(&next, id, Some(x))?;
    }
    w.change_companion(|c| *c = (*next).clone());
    w.note(format!("Part {part} has an opening on this side alone, so it and part {} are no longer linked: each has {keeps} of its own, and a change of one leaves the other as it is.", crate::companion::links::list_ids(&others)));
    Ok(())
}

// ------------------------------------------------------------------ lofts that keep their sections

/// addSectionLoft across an axis or on frames, new or in place of a form's faces, as a form that keeps its sections. None for a loft along a path, which gets no
/// drawing, and for `replace` on a part that has none (`sections_from_now`). Every addSectionLoft asks it first.
///
/// A new one has the very faces a loft always had, and only keeps the drawing beside them. One that is refused is left to the loft, whose words they are.
pub(super) fn loft_as_form<'a>(spec: &SectionLoftSpec, opts: &HullPartOptions, before: &'a State) -> Result<Option<Made<'a>>, SohError> {
    if newer_has_it(before.companion()) {
        return Ok(None);
    }
    let Some(part) = opts.replace else {
        let Ok(faces) = section_loft(spec) else { return Ok(None) };
        let Some(shape) = drawn_loft(spec, None) else { return Ok(None) };
        let Ok(own) = build(&shape) else { return Ok(None) };
        if !same_skin(&faces, &own.mesh.faces) {
            return Ok(None);
        }
        let ty = opts.ty.unwrap_or(HullPartOptionsType::Hull);
        let faces = match ty {
            _ if opts.flat_color == Some(true) => all_plain(&faces),
            HullPartOptionsType::Hull if opts.flat_color == Some(false) => on_hull_material(before.design(), &faces),
            HullPartOptionsType::Hull => all_plain(&faces),
            _ => faces,
        };
        return new_form(before, ty.name(), faces, opts.group.clone(), shape, open_notes(spec.common.caps)).map(Some);
    };
    let Some(Drawing::Form(old)) = drawing_of(before.companion(), part).map(|x| x.here()) else { return Ok(None) };
    if section_loft(spec).is_err() {
        return Ok(None);
    }
    let Some(shape) = drawn_loft(spec, Some(&old)) else { return Ok(None) };
    let what = format!("can't loft a hull section in place of part {part}");
    let clear_cuts = opts.clear_cuts == Some(true);
    let steps = if clear_cuts { vec![] } else { old.steps.clone() };
    let to = kept_alike(before.companion(), part, FormDrawing { steps, ..shape }, &what)?;
    let by_hand = form_state(before.design(), before.companion(), part)? == Some(FormState::ByHand);
    let flat = spec.common.shading.map(|s| s == Shading::Flat);
    let mut notes = open_notes(spec.common.caps);
    if clear_cuts && !old.steps.is_empty() {
        let n = old.steps.len();
        let what = if n == 1 { "1 saved cut was".to_owned() } else { format!("{n} saved cuts were") };
        notes.push(format!("{what} cleared from part {part}."));
    }
    remade(before, part, Change { old, to, by_hand, flat, flat_color: opts.flat_color, note_replayed: !clear_cuts, all_fit: false, notes, tell: 0..usize::MAX }).map(Some)
}

/// Whether a loft's faces are those of its drawing. A thin one may be missing in one of the two, or parted otherwise.
fn same_skin(loft: &Arc<Mesh>, drawn: &Arc<Mesh>) -> bool {
    alike(loft, drawn) || one_surface(loft, drawn)
}

/// The sections of a loft that takes the place of a part without any, whose faces are now `faces`: from then on the part keeps them, and the cuts made in it. None
/// where they can't be kept.
pub(super) fn sections_from_now(spec: &SectionLoftSpec, before: &State, part: PartId, faces: &Arc<Mesh>) -> Option<FormDrawing> {
    if newer_has_it(before.companion()) || has_holes(before, part) {
        return None;
    }
    let shape = kept_alike(before.companion(), part, drawn_loft(spec, None)?, "").ok()?;
    let print = form_print(&shape, faces);
    same_skin(faces, &build(&shape).ok()?.mesh.faces).then_some(FormDrawing { print, ..shape })
}

/// What the notes say of the cuts of a part that a loft takes the place of, when they can't be made again.
pub(super) fn lost_cuts(c: &Companion, part: PartId) -> Option<String> {
    match drawing_of(c, part).map(|x| x.steps()) {
        None => Some(format!("Part {part} kept no record of cuts, so any it had are gone. Make them again.")),
        Some(0) => None,
        Some(1) => Some(format!("The cut in part {part} is gone, as this loft can't take it over. Make it again.")),
        Some(n) => Some(format!("The {n} cuts in part {part} are gone, as this loft can't take them over. Make them again.")),
    }
}

/// What the notes say after `gone` were joined into `into`, of cuts that can't be taken out one by one any more. `c`: the companion before.
pub(crate) fn joined_cuts(c: &Companion, into: &[PartId], gone: &[PartId]) -> Option<String> {
    let cut = |l: &[PartId]| -> Vec<PartId> { l.iter().copied().filter(|id| drawing_of(c, *id).is_some_and(|x| x.steps() > 0)).collect() };
    let lost = cut(gone);
    if !lost.is_empty() {
        let (s, ids) = (if lost.len() == 1 { "" } else { "s" }, crate::companion::links::list_ids(&lost));
        return Some(format!("The cuts in part{s} {ids} can't be changed or taken out any more, as the join keeps no record of them."));
    }
    let kept = into.iter().find(|id| drawing_of(c, **id).is_some_and(|x| x.form().is_some_and(|f| !f.steps.is_empty())))?;
    Some(format!("Part {kept} keeps its cuts, but changing or taking one out makes it again without what was joined to it."))
}

fn form_ends(caps: Option<LoftCaps>) -> FormEnds {
    match caps {
        None | Some(LoftCaps::Both) => FormEnds::Both,
        Some(LoftCaps::Start) => FormEnds::Start,
        Some(LoftCaps::End) => FormEnds::End,
        Some(LoftCaps::None) => FormEnds::None,
    }
}

/// The sections of a loft across an axis or on frames that follow one another, its steps among them. `old`: the form it takes the place of, whose ids those get that
/// are in the same place among as many. None for any other loft, and for one that isn't right. Whether its sections cross in space is for `section_loft` to say.
pub(super) fn drawn_loft(spec: &SectionLoftSpec, old: Option<&FormDrawing>) -> Option<FormDrawing> {
    if matches!(spec.form, LoftForm::Path(_)) {
        return None;
    }
    let Laid { frames, profiles, reversed, steps } = laid(spec).ok()?;
    let n = profiles.first()?.len();
    let (axis, frame, mut all) = match &spec.form {
        LoftForm::Axis { axis, .. } => {
            let place = |f: &Frame, p: &Vec<crate::vec3::Vec2>| (f.origin[*axis as usize], p.iter().map(|q| on_frame(f, q)).collect());
            (*axis, identity(), frames.iter().zip(&profiles).map(|(f, p)| place(f, p)).collect())
        }
        _ => placed_sections(&frames, &profiles, &steps)?,
    };
    // Each section at or after the one before.
    let back = all.len() > 1 && all[1].0 < all[0].0;
    if back {
        all.reverse();
    }
    let ends = match form_ends(spec.common.caps) {
        FormEnds::Start if back || reversed => FormEnds::End,
        FormEnds::End if back || reversed => FormEnds::Start,
        ends => ends,
    };
    let same_corners = old.filter(|f| !f.half && f.corners.len() == n).map(|f| f.corners.clone());
    let corners = same_corners.unwrap_or_else(|| (0..n).map(|i| new_id("c", i, old.map(|f| &f.corners[..]))).collect());
    let ids: Vec<Text> = old.iter().flat_map(|f| f.sections.iter().map(|s| s.id.clone())).collect();
    // Each old section's id goes to one new section: the two of a step stand in one place.
    let mut left: Vec<&FormSection> = old.iter().flat_map(|f| &f.sections).collect();
    let mut id = |i: usize, at: f64| match old {
        Some(f) if f.sections.len() == all.len() => ids[i].clone(),
        Some(_) => left.iter().position(|s| (s.at - at).abs() < 1e-6).map_or_else(|| new_id("s", i, Some(&ids)), |k| left.remove(k).id.clone()),
        None => new_id("s", i, None),
    };
    let sections = all.iter().enumerate().map(|(i, (at, places))| FormSection { id: id(i, *at), at: *at, radii: vec![0.0; n], places: places.clone(), extra: None }).collect();
    let shape = Drawing::Form(FormDrawing { axis, frame, corners, half: false, sections, smooth: false, ends, holes: vec![], steps: vec![], print: Default::default(), extra: None });
    if drawing_problem(&shape).is_some() {
        return None;
    }
    if let Drawing::Form(f) = shape { Some(f) } else { None }
}

/// Where each section is along a form's axis, and its corners in the form's own frame.
type Sections = Vec<(f64, Vec<Vec3>)>;

/// Sections on frames of their own, unit and square, as a form's: its axis is the ship's that the first section looks along most, turned to look along it exactly. None
/// where one section doesn't follow the other along that, as in a loft that goes round a bend. `steps`: the sections in one plane with the one before them.
fn placed_sections(frames: &[Frame], profiles: &[Vec<crate::vec3::Vec2>], steps: &[usize]) -> Option<(Axis, Mat4, Sections)> {
    /// The cosine of the most that a section may lean.
    const LEAST: f64 = 0.2;
    let ways: Vec<Vec3> = frames.iter().map(|f| cross(&f.u, &f.v)).collect();
    let k = (0..3).max_by(|a, b| ways[0][*a].abs().total_cmp(&ways[0][*b].abs()))?;
    let along = scale(&ways[0], if ways[0][k] < 0.0 { -1.0 } else { 1.0 });
    // The ship's up is the form's too; for one that stands upright, the bow is.
    let up = if k == 2 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let up = unit_recip(&sub(&up, &scale(&along, dot(&up, &along))));
    let axis = [Axis::X, Axis::Y, Axis::Z][k];
    let mut own = [[0.0; 3]; 3];
    (own[k], own[section_axes(axis)[1]]) = (along, up);
    let i = section_axes(axis)[0];
    own[i] = cross(&own[(i + 1) % 3], &own[(i + 2) % 3]);
    let mut frame = identity();
    (0..9).for_each(|n| frame[4 * (n / 3) + n % 3] = own[n % 3][n / 3] + 0.0);
    let here = |p: &Vec3| own.map(|a| dot(&a, p) + 0.0);
    let mut all: Sections = frames.iter().zip(profiles).map(|(f, p)| (here(&f.origin)[k], p.iter().map(|q| here(&on_frame(f, q))).collect())).collect();
    // Two in one plane that leans may have their origins apart along the axis.
    steps.iter().for_each(|s| all[*s].0 = all[*s - 1].0);
    let ahead = dot(&ways[0], &along);
    let follow = all.windows(2).enumerate().all(|(i, w)| (w[1].0 - w[0].0) * ahead > 0.0 || steps.contains(&(i + 1))) && ways.iter().all(|w| dot(w, &ways[0]) > LEAST);
    follow.then_some((axis, frame, all))
}

/// The id of the new corner or section `i`: a number after those of `taken`.
fn new_id(letter: &str, i: usize, taken: Option<&[Text]>) -> Text {
    let number = |id: &Text| id.as_str()?.strip_prefix(letter)?.parse::<usize>().ok();
    let most = taken.iter().flat_map(|l| l.iter()).filter_map(number).max().unwrap_or(0);
    Text::from(format!("{letter}{}", most + i + 1))
}

// ------------------------------------------------------------------ the questions

named! {
    /// How a part stands to the sections, or the net, it was drawn with.
    pub enum FormState {
        Drawn = "drawn",
        ByHand = "byHand",
    }
}

/// This far a corner may be from where the sections have it.
const SAME_FT: f64 = 0.005;

/// How a form stands to its sections.
#[derive(Clone)]
struct Standing {
    state: FormState,
    /// For each of its steps whether it is made now.
    made: Arc<[bool]>,
    /// What was shaped by hand; None where nothing was, and where it can't be told.
    lost: Option<Lost>,
    /// It is as it was drawn, but an older Drydock cut it, and its seams come out straighter now.
    older: bool,
}

/// What the next change of the sections takes away of what was shaped by hand.
#[derive(Clone, Copy)]
enum Lost {
    /// So many corners were moved, the farthest of them by `far` to `at`.
    Corners { corners: usize, far: f64, at: Vec3 },
    /// The surface is as it was, but it has a line here that the sections and the steps don't make.
    Line { at: Vec3 },
}

impl Lost {
    fn text(&self) -> String {
        match self {
            Lost::Corners { corners: 1, far, at } => format!("1 corner moved by {}, near {}", metric(*far), point_text(at)),
            Lost::Corners { corners, far, at } => format!("{corners} corners moved, up to {}, near {}", metric(*far), point_text(at)),
            Lost::Line { at } => format!("a line cut into it near {}", point_text(at)),
        }
    }
}

/// By the part's faces and a number for the drawing. More forms than a ship has.
static STATES: MeshKept<Standing> = MeshKept::new(2_000);

/// Whether a part is still as its sections have it, or was shaped by hand since; None for one without sections. Kept by the part's `rev` and the
/// drawing's `Arc`: the parts list asks for every form.
pub fn form_state(d: &Arc<Design>, c: &Arc<Companion>, part: PartId) -> Result<Option<FormState>, SohError> {
    match drawing_of(c, part).map(|x| x.here()) {
        Some(Drawing::Form(f)) => Ok(standing(d, c, part, &f).map(|x| x.state)),
        Some(Drawing::Body(_)) => body_state(d, c, part),
        _ => Ok(None),
    }
}

/// For each step of form `part` whether it is made now: a cut that doesn't fit isn't. `f`: its drawing, as the part has it.
pub(crate) fn steps_made(d: &Arc<Design>, c: &Arc<Companion>, part: PartId, f: &FormDrawing) -> Arc<[bool]> {
    let marked = by_marks(f);
    // An older Drydock, which knows nothing of the mark, may have made one that has it. Its faces have no print then, and are looked at.
    if marked.iter().all(|x| *x) { marked } else { standing(d, c, part, f).map_or(marked, |x| x.made) }
}

fn by_marks(f: &FormDrawing) -> Arc<[bool]> {
    f.steps.iter().map(|s| not_made(&s.extra).is_none()).collect()
}

/// `f`: the drawing of form `part`, as the part has it. None for a part without faces.
fn standing(d: &Arc<Design>, c: &Arc<Companion>, part: PartId, f: &FormDrawing) -> Option<Standing> {
    let m = d.parts.held(part).and_then(|p| part_faces(p))?;
    let look = || -> Result<Standing, SohError> {
        let s = State::new(d.clone(), c.clone());
        let whole = whole_of(&s, part)?.unwrap_or_else(|| m.clone());
        if has_form_print(f, &whole) {
            return Ok(Standing { state: FormState::Drawn, made: by_marks(f), lost: None, older: false });
        }
        let mut faces = build_like(f, &whole)?.mesh.faces;
        let bare = faces.clone();
        let mut made: Arc<[bool]> = Arc::new([]);
        if !f.steps.is_empty() {
            let (design, _) = replace_geometry(d, part, &faces, &ReplaceGeometryOpts::default())?;
            let played = played(State::new(design, c.clone()), part, &whole, &[], [f, f])?;
            let now = played.state.design().parts.held(part).and_then(|p| part_faces(p)).cloned();
            faces = now.unwrap_or(faces);
            made = (0..f.steps.len()).map(|k| played.refused.iter().all(|(of, _)| *of != k)).collect();
        }
        // Not by their triangles: how a cut parts a face hangs on its texture, its light and its diagonals too, and a cutter is kept without those.
        let same = one_surface(&faces, &whole);
        // One with a print was cut by this Drydock, and has nothing else to excuse.
        let (seams, older) = if same || f.print != FormPrint::None { (vec![], false) } else { older_seams(f, &whole, &faces, &bare)? };
        let line = if same || older { unknown_edge(&whole, &[&faces, &bare], &seams) } else { None };
        if (same || older) && line.is_none() {
            return Ok(Standing { state: FormState::Drawn, made, lost: None, older });
        }
        let lost = if let Some(at) = line { Some(Lost::Line { at }) } else { moved_by_hand(&whole, &faces, &seams) };
        Ok(Standing { state: FormState::ByHand, made, lost, older: false })
    };
    // One that can't be made again isn't as it was drawn.
    STATES.get_or(m, print_of(f), || Ok(look().unwrap_or_else(|_| Standing { state: FormState::ByHand, made: by_marks(f), lost: None, older: false }))).ok()
}

/// The corners of `is`, a form as an older Drydock cut it, that `drawn`, the same made now, hasn't, where they are points of its seams: on the line where a cutter met the
/// skin (`bare`) or another cutter. With them whether the two differ by nothing else: neither by a corner anywhere else that lies off the new surface, nor by something that is
/// made now and that `is` lacks. That would be somebody's hand.
fn older_seams(f: &FormDrawing, is: &Arc<Mesh>, drawn: &Arc<Mesh>, bare: &Arc<Mesh>) -> Result<(Vec<Vec3>, bool), SohError> {
    /// A cut moves its cutter by up to 0.0164 ft where it would leave a wall too thin to keep (boolean.rs `MAX_SHIFT`).
    const ON_CUTTER_FT: f64 = 0.02;
    let (points, off) = apart(is, drawn);
    let mut met = vec![0; points.len()];
    for m in cutters_of(f)?.iter().chain([bare]) {
        off_faces(&points, m).into_iter().zip(&mut met).filter(|x| x.0 <= ON_CUTTER_FT).for_each(|x| *x.1 += 1);
    }
    let seams: Vec<Vec3> = points.into_iter().zip(met).filter(|x| x.1 > 1).map(|x| x.0).collect();
    let closed = |m: &Arc<Mesh>| check_closed_solid("", m, "").is_ok();
    let alone = !seams.is_empty() && off.iter().all(|(p, _)| seams.contains(p)) && (closed(is) || !closed(drawn)) && apart(drawn, is).1.is_empty();
    Ok((seams, alone))
}

/// The corners of `a` that `b` doesn't have, and which of them are off its surface, each with how far.
fn apart(a: &Mesh, b: &Mesh) -> (Vec<Vec3>, Vec<(Vec3, f64)>) {
    let has = corners_in(b);
    let mut seen = HashSet::new();
    let new: Vec<Vec3> = a.shape.pos.view().iter().filter(|p| seen.insert(p.map(|x| (x + 0.0).to_bits())) && !has(p)).copied().collect();
    let off = new.iter().copied().zip(off_faces(&new, b)).filter(|x| x.1 > SAME_FT).collect();
    (new, off)
}

/// How many corners were moved by hand, and how far: those of `is`, a form as it is, that lie off what its sections and steps make (`drawn`), or those that this has
/// and that `is` has left, whichever are more. A corner went from the nearest one that is missing now. None where every corner is still there, as when a face is gone. `seams`:
/// points of an older cut's line, which nobody moved.
fn moved_by_hand(is: &Mesh, drawn: &Mesh, seams: &[Vec3]) -> Option<Lost> {
    /// Past so many pairs a corner is told by how far it is off the other surface.
    const MOST_PAIRS: usize = 4_000_000;
    let ((mut new, mut now), (left, then)) = (apart(is, drawn), apart(drawn, is));
    new.retain(|p| !seams.contains(p));
    now.retain(|x| !seams.contains(&x.0));
    let corners = now.len().max(then.len());
    // Where each stands now, and how far it came.
    let went = |off: &[(Vec3, f64)], other: &[Vec3], here: bool| -> Vec<(f64, Vec3)> {
        let other = if off.len() * other.len() > MOST_PAIRS { &[] } else { other };
        let one = |(p, far): &(Vec3, f64)| {
            let from = other.iter().map(|q| (distance(p, q), *q)).min_by(|a, b| a.0.total_cmp(&b.0));
            from.map_or((*far, *p), |(far, q)| (far, if here { *p } else { q }))
        };
        off.iter().map(one).collect()
    };
    let all = [went(&now, &left, true), went(&then, &new, false)].concat();
    all.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).map(|(far, at)| Lost::Corners { corners, far, at })
}

/// The middle of an edge that the user sees on `m` and that doesn't lie along those of one of these: a line that was cut into it by hand moves nothing, and would be gone
/// with the next change of the sections all the same. None where every edge does. `seams`: points of an older cut's line, whose edges don't count.
///
/// A ship's file has no joined faces (FACES.md): where they weren't put back from the companion's text, a flat end of five corners or more is loose triangles, and
/// the edges between those show. So between two loose triangles an edge may also lie along one inside a joined face. Beside a joined face it may not: there a line
/// was cut.
fn unknown_edge(m: &Arc<Mesh>, of: &[&Arc<Mesh>], seams: &[Vec3]) -> Option<Vec3> {
    let (mut shown, mut inside): (Vec<Tri>, Vec<Tri>) = (vec![], vec![]);
    for v in of.iter().map(|m| welded_view(m)) {
        // Hide internal diagonals of explicit n-gon groups and stored quads/polygons, but keep edges between
        // separate loose triangles: opportunistic quad_pairs depends on paint, which unpainted reference meshes lack.
        let numbers: Vec<u32> = v.m.tris.iter().map(|t| if t.group != NO_GROUP { t.group } else { t.face }).collect();
        for (e, users) in v.uses.iter() {
            let [a, b] = [e.0, e.1].map(|p| v.m.pos[p as usize]);
            if !is_inner(&v.m, &numbers, *e, users) {
                shown.push([a, b, b]);
            } else if users.iter().any(|i| v.m.tris[*i as usize].group != NO_GROUP) {
                inside.push([a, b, b]);
            }
        }
    }
    let grids = [&shown, &inside].map(|l| TriGrid::new(l));
    let lies = |p: &Vec3, l: &[Tri], grid: &TriGrid| {
        let near = grid.near(&p.map(|x| x - SAME_FT), &p.map(|x| x + SAME_FT));
        near.iter().any(|i| distance2_to_segment(p, &l[*i as usize][0], &l[*i as usize][1]) <= SAME_FT * SAME_FT)
    };
    let (t, v) = (topology(m), welded_view(m));
    let is_loose = |i: &u32| v.m.tris.get(*i as usize).is_some_and(|t| t.group == NO_GROUP && t.quad_of.is_none());
    // A side that an older seam ran through was left as two faces there, and is one now: beside those an edge may lie inside a joined face as well.
    let is_seam = |g: &u32| seams.iter().any(|p| distance(p, &v.m.pos[*g as usize]) <= SAME_FT);
    let numbers = face_numbers(v);
    let parted: HashSet<u32> = if seams.is_empty() { HashSet::new() } else { v.m.tris.iter().zip(&numbers).filter(|(t, _)| t.v.iter().any(is_seam)).map(|x| *x.1).collect() };
    let is_parted = |i: &u32| numbers.get(*i as usize).is_some_and(|n| parted.contains(n));
    t.edges.iter().find_map(|e| {
        let [a, b] = e.map(|p| t.points[p as usize]);
        if seams.iter().any(|p| [a, b].iter().any(|q| distance(p, q) <= SAME_FT)) {
            return None;
        }
        let loose = v.uses.get(&(e[0].min(e[1]), e[0].max(e[1]))).is_some_and(|users| users.iter().all(is_loose) || users.iter().any(is_parted));
        let known = [0.25, 0.5, 0.75].iter().map(|k| lerp(&a, &b, *k)).all(|p| lies(&p, &shown, &grids[0]) || loose && lies(&p, &inside, &grids[1]));
        (!known).then(|| lerp(&a, &b, 0.5))
    })
}

/// A number for what a form is drawn with, its steps and its print included.
fn print_of(f: &FormDrawing) -> u64 {
    let mut h = DefaultHasher::new();
    (f.axis as u8, f.half, f.smooth, f.ends).hash(&mut h);
    f.frame.iter().for_each(|x| x.to_bits().hash(&mut h));
    for s in &f.sections {
        s.places.iter().flatten().chain(&s.radii).chain([&s.at]).for_each(|x| x.to_bits().hash(&mut h));
    }
    for hole in &f.holes {
        (hole.id.to_string(), hole.mode as u8, hole.thickness.to_bits(), hole.half).hash(&mut h);
        hole.corners.iter().for_each(|c| c.to_string().hash(&mut h));
        for s in &hole.sections {
            s.places.iter().flatten().chain(&s.radii).chain([&s.at]).for_each(|x| x.to_bits().hash(&mut h));
        }
    }
    f.steps.iter().for_each(|s| format!("{s:?}").hash(&mut h));
    if let FormPrint::Of { surface, triangles, joined, edges } = &f.print {
        surface.iter().chain([edges]).for_each(|x| x.to_bits().hash(&mut h));
        (triangles, joined).hash(&mut h);
    }
    h.finish()
}

/// Whether two meshes are one shape, triangle for triangle: as many of them, the same corners within SAME_FT, and the same side out. Which way a bent side is parted
/// into two doesn't count, nor the paint, nor how it is lit. For a part and its copy; what may have been cut anew is asked by `one_surface`.
pub(super) fn alike(a: &Arc<Mesh>, b: &Arc<Mesh>) -> bool {
    let within = |a: &Mesh, b: &Mesh| a.shape.pos.view().iter().all(corners_in(b));
    a.corners_len() == b.corners_len() && within(a, b) && within(b, a) && {
        let (v, w) = (signed_volume(a), signed_volume(b));
        v.abs() < 1e-6 || (v > 0.0) == (w > 0.0)
    }
}

/// Whether a mesh has a corner at a place, within SAME_FT.
fn corners_in(m: &Mesh) -> impl Fn(&Vec3) -> bool {
    let cell = |x: f64| (x / (4.0 * SAME_FT)).floor() as i64;
    let mut there: HashMap<[i64; 3], Vec<Vec3>> = HashMap::new();
    m.shape.pos.view().iter().for_each(|p| there.entry(p.map(cell)).or_default().push(*p));
    move |p| {
        let (lo, hi) = (p.map(|x| cell(x - SAME_FT)), p.map(|x| cell(x + SAME_FT)));
        (lo[0]..=hi[0]).any(|x| (lo[1]..=hi[1]).any(|y| (lo[2]..=hi[2]).any(|z| there.get(&[x, y, z]).is_some_and(|l| l.iter().any(|q| distance(p, q) <= SAME_FT)))))
    }
}

/// The faces of drawn sections, for a page that shows them while they are dragged: no design, no steps, no holes.
pub fn form_faces(shape: &FormDrawing) -> Result<Arc<Mesh>, SohError> {
    Ok(form_mesh(shape)?.faces)
}
