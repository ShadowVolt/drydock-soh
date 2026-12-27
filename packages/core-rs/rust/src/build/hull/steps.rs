// SPDX-License-Identifier: MIT
//! What was done to a drawn form after it was drawn, played again when its sections change: cutPart, slicePart, and addPlates into the form itself.
//! Doors and windows aren't among them: they are cut again where their room has them (interior/cuts.rs).
//!
//! - **A step is the edit as data,** `{ op, args }`, in the drawing's own frame. So a form that is moved, scaled, mirrored, copied or pasted needs nothing done
//!   to its steps, and linked copies share them. In `args` the form's own number is null, a cutter is always faces, as one that is a part may be
//!   gone, and what the new faces wear is left out: they wear what the user sees on them when they are made again (`repainted`).
//! - **The wrapper it came in:** withLinked is left out, as the change that has the steps played comes in one itself. withSymmetry stays, or the mirrored half
//!   would be missing: `{ op: 'withSymmetry', args: [[{ point, normal }], [step]] }`, its plane facing the half that is kept.
//! - **A cut goes along with the skin** nearest to its cutter's middle, a plate with the skin under it. **A slice keeps its plane in the ship,** and so does a cut that
//!   leaves only what is inside its cutter ('intersect').
//! - **A slice or a plate that fails or changes nothing** is left out and named in the note. **A cut stays in the list** instead, and is made again as soon as it fits: until
//!   then the note names it, and the step says so itself (`NOT_MADE`). It keeps the walls it had, with all they wore (`WALLS`), as there is nothing to read that from while it
//!   isn't made; what has no wall to go back to is told.
//! - **What its walls wear** is what the walls before wore at the same place (`repainted`): paint, texture, light and what the corners carry. A wall that wasn't seen before
//!   takes the look of the one nearest to it.
//! - **Its light:** a cutter is kept without its own, so where the walls of a cut were lit smooth, it cuts again with a cutter that is. One with a net has the light of its
//!   net, whose lines say themselves which of them are hard.
//! - **A form's print** (companion/drawings.rs `FormPrint`) is taken anew with each step that is done to it as it was drawn (`remember`).
//! - **A body's steps** (build/body) are the same but for two things: each has an id, and a cut made with a part that has a net keeps that net in place of its faces
//!   (build/body/cutters.rs), whose walls are painted there.

use super::bodies::{body_mesh, SkinWays};
use crate::build::body::cutters::without;
use crate::build::body::lies::faces_meet;
use crate::build::body::make::{body_here, form_print};
use crate::build::body::skin::skin as body_skin;
use super::edits::{CutOptionsMode, CutterSpec};
use super::forms::{form_state, FormState};
use super::frames::{point_text, Frame};
use super::kernel::{bary_corner, closest_on_tri, corner_of, Corner};
use super::lying::Diagonals;
use super::loft::{section_loft, LoftCommon, LoftForm, LoftFrame, SectionLoftSpec};
use super::overlay_follow::{tris_in, HostTri};
use super::plate_patch::PlateSpec;
use super::profiles::profile_of;
use super::rings::{build_like, form_mesh, weights};
use super::slice::{Plane, SliceOptions};
use super::wear::{middle as middle_of, put_dressed, Wear};
use crate::companion::body::{BodyDrawing, BodyStep, Print};
use crate::companion::drawings::{drawing_of, with_drawing, Drawing, DrawingOf, FormDrawing, FormPrint, FormStep};
use crate::companion::types::Extra;
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::header::masked_tex_index;
use crate::format::parts::PartId;
use crate::format::view::{faces as faces_value, nums, object, text};
use crate::geometry::normals::{smooth_normals, SmoothNormalsOpts, SMOOTH_CREASE_DEG};
use crate::geometry::rasterise::part_faces as own_mesh;
use crate::interior::cuts::whole_of;
use crate::js::jsmath::{acos, cos};
use crate::js::json::Map;
use crate::js::jsnum::to_fixed;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::{cutter_faces, FromValue};
use crate::model::commands::{is_identity, replace_geometry, ReplaceGeometryOpts};
use crate::model::edit::{self, Budget, Cx, Edit, State};
use crate::model::hull_motion::HullMotion;
use crate::model::mat4::{apply_direction, apply_point, determinant3, identity, invert_affine, multiply, Mat4};
use crate::model::op_table::Side;
use crate::model::transform::transform_faces;
use crate::vec3::{add, area_twice, box_of, cross, distance, distance2_to_segment, dot, length, scale, sub, unit_div_hypot, Vec2, Vec3};
use crate::wire::Value;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

pub(crate) const CUT: &str = "cutPart";
const SLICE: &str = "slicePart";
const PLATES: &str = "addPlates";
pub(super) const SHELL: &str = "shellPart";
const MIRRORED: &str = "withSymmetry";
const LINKED: &str = "withLinked";

/// A face made again is where an old one was when it is this near to its plane and its outline.
const SAME_PLACE_FT: f64 = 0.01;
/// This near to a form's old sides a corner of a new section lies on them.
const ON_SIDE_FT: f64 = 1e-4;
/// Two walls whose normals are nearer to each other than this, about half a degree, are one flat wall: their light says nothing.
const FLAT: f64 = 0.01;

/// Under this key a cut that isn't made now, as it doesn't fit, has how its walls were lit when it last was: 'smooth' or 'flat'.
const NOT_MADE: &str = "notMade";
/// Under this key it has those walls, in the steps' own frame: `{ attrs: [[byte, ...], ...], corners: [[x, y, z, u, v, normal x, y, z, trailer byte, ...], ...], tris: [attr,
/// corner, corner, corner, attr, ...] }`, each corner once, and without a trailer that is a single 0.
const WALLS: &str = "walls";

// ------------------------------------------------------------------ edits as data

fn field<'v>(v: &'v Value, name: &str) -> Option<&'v Value> {
    let Value::Obj(m) = v else { return None };
    m.get(name).filter(|v| !matches!(v, Value::Null | Value::Undef))
}

fn list(v: Option<&Value>) -> &[Value] {
    if let Some(Value::List(l)) = v { l } else { &[] }
}

fn name_of(v: Option<&Value>) -> &str {
    if let Some(Value::Str(s)) = v { s } else { "" }
}

fn part_in(v: Option<&Value>) -> Option<PartId> {
    v.and_then(|v| PartId::from_value(v, "").ok())
}

fn edit_of(op: &str, args: Vec<Value>) -> Value {
    object([("op", text(op)), ("args", Value::List(args))])
}

fn parted(e: &Value) -> (&str, &[Value]) {
    (name_of(field(e, "op")), list(field(e, "args")))
}

fn points(l: &[Vec3]) -> Value {
    Value::List(l.iter().map(|p| nums(p)).collect())
}

fn point(v: Option<&Value>) -> Option<Vec3> {
    let l = list(v);
    let at = |k: usize| if let Some(Value::Num(x)) = l.get(k) { Some(*x) } else { None };
    (l.len() == 3).then_some([at(0)?, at(1)?, at(2)?])
}

/// `{ op, args }` of an edit that a form may have to remember, copied before the edit is read, as reading uses its arguments up. None for all others,
/// so that nothing is copied for them. A wrapper counts when it holds one.
pub fn worth_keeping(op: &str, args: &Value) -> Option<Arc<Value>> {
    let Value::List(l) = args else { return None };
    is_step(op, l).then(|| Arc::new(edit_of(op, l.clone())))
}

/// Whether an edit is one of those, or a wrapper that holds one.
fn is_step(op: &str, args: &[Value]) -> bool {
    match op {
        CUT | SLICE | SHELL => true,
        // Into the part they stand on: plates in a part of their own stand on the form as any body does.
        PLATES => args.get(2).and_then(|o| part_in(field(o, "into"))).is_some_and(|into| Some(into) == part_in(args.first())),
        MIRRORED | LINKED => list(args.get(1)).iter().any(|e| {
            let (op, args) = parted(e);
            is_step(op, args)
        }),
        _ => false,
    }
}

// ------------------------------------------------------------------ what a form remembers

/// One edit of a step, on the form that it was done to.
struct Done<'v> {
    form: PartId,
    op: &'v str,
    args: &'v [Value],
    /// From where the caller gave it to where it was done: the mirror for a form that is the twin of the one that was named.
    by: Mat4,
    /// The plane of the form's own symmetry, facing the half that is kept.
    mirror: Option<Plane>,
}

/// The edits in one, each with the form it was done to.
fn gather<'v>(e: &'v Value, links: &'v [Value], out: &mut Vec<Done<'v>>) {
    let (op, args) = parted(e);
    match op {
        LINKED => list(args.get(1)).iter().for_each(|e| gather(e, links, out)),
        MIRRORED => list(args.get(1)).iter().for_each(|e| gather(e, list(args.first()), out)),
        CUT | SLICE | PLATES | SHELL => {
            let Some(form) = part_in(args.first()).filter(|_| is_step(op, args)) else { return };
            let link = links.iter().find(|l| part_in(field(l, "part")) == Some(form));
            let plane = link.map(plane_of);
            let twin = link.and_then(|l| part_in(field(l, "twin")));
            let one = |form, by, mirror| Done { form, op, args, by, mirror };
            match (plane, twin) {
                (Some(p), Some(twin)) => {
                    let across = reflection(&p);
                    out.push(one(form, identity(), None));
                    out.push(one(twin, across, None));
                }
                (p, _) => out.push(one(form, identity(), p)),
            }
        }
        _ => {}
    }
}

/// The plane of a link `{ part, axis?, at?, keep?, twin? }`, as symmetry.rs reads it.
fn plane_of(l: &Value) -> Plane {
    let k = match name_of(field(l, "axis")) {
        "y" => 1,
        "z" => 2,
        _ => 0,
    };
    let at = if let Some(Value::Num(x)) = field(l, "at") { *x } else { 0.0 };
    let side = if name_of(field(l, "keep")) == "negative" { -1.0 } else { 1.0 };
    let on = |x: f64| std::array::from_fn(|i| if i == k { x } else { 0.0 });
    Plane { point: on(at), normal: on(side) }
}

/// The mirror across a plane.
fn reflection(p: &Plane) -> Mat4 {
    let n = unit_div_hypot(&p.normal);
    let off = dot(&n, &p.point);
    let at = |r: usize, c: usize| (if r == c { 1.0 } else { 0.0 }) - 2.0 * n[r] * n[c] + 0.0;
    [at(0, 0), at(0, 1), at(0, 2), 2.0 * off * n[0], at(1, 0), at(1, 1), at(1, 2), 2.0 * off * n[1], at(2, 0), at(2, 1), at(2, 2), 2.0 * off * n[2], 0.0, 0.0, 0.0, 1.0]
}

fn plane_moved(p: &Plane, m: &Mat4) -> Result<Plane, SohError> {
    Ok(Plane { point: apply_point(m, &p.point), normal: apply_direction(m, &p.normal)? })
}

fn plane_value(p: &Plane) -> Value {
    object([("point", nums(&p.point)), ("normal", nums(&p.normal))])
}

/// The companion with the step `given`, which took `before` to `d`, kept on every form it changed. Asked by the runner once a step, outside of
/// wrappers.
pub fn remember(c: Arc<Companion>, before: &State, d: &Arc<Design>, given: &Arc<Value>) -> Result<Arc<Companion>, SohError> {
    if c.drawings.is_none() {
        return Ok(c);
    }
    let mut done = vec![];
    gather(given, &[], &mut done);
    done.iter().filter(|x| d.parts.held(x.form).is_some()).try_fold(c, |c, x| {
        let Some(of) = drawing_of(&c, x.form) else { return Ok(c) };
        // BodyDrawing keeps shellPart in LOSE_LINES; only FormDrawing records and replays it.
        if x.op == SHELL && matches!(&*of.drawing, Drawing::Body(_)) {
            return Ok(c);
        }
        let frame = match &*of.drawing {
            Drawing::Form(f) => f.frame,
            Drawing::Body(b) => b.frame,
        };
        let back = invert_affine(&multiply(&of.matrix, &frame))?;
        let there = multiply(&back, &x.by);
        // A body keeps the net of what cut it.
        let net = if matches!(&*of.drawing, Drawing::Body(_)) { net_of_cutter(before, x.op, x.args) } else { None };
        let args = match &net {
            Some(_) => vec![Value::Null, Value::Null, pick_options(x.args.get(2), &["mode", "mergeFlat"])],
            None => moved(x.op, &plain(before.design(), x.op, x.args)?, &there)?,
        };
        let cutter = net.map(|n| Arc::new(BodyDrawing { frame: multiply(&there, &n.frame), print: Print::None, ..n }));
        let (op, args) = match &x.mirror {
            None => (x.op, args),
            Some(p) => on_both_sides(x.op, args, p, &back)?,
        };
        let next = match &*of.drawing {
            Drawing::Body(b) => {
                let mut b = b.clone();
                let id = b.new_id();
                b.steps.push(BodyStep { id, op: op.to_owned(), args, cutter, extra: None });
                // Its faces were cut as they were, whatever rules made them and the cutter's.
                if body_here(before, x.form).is_some() {
                    b.print = Print::Cut;
                }
                Drawing::Body(b)
            }
            Drawing::Form(f) => {
                let print = if only_steps(given) { print_after(before, d, &c, &of, x.form)? } else { f.print };
                let mut f = FormDrawing { print, ..f.clone() };
                f.steps.push(FormStep { op: op.to_owned(), args, extra: None });
                Drawing::Form(f)
            }
        };
        with_drawing(&c, of.part, Some(next))
    })
}

/// Whether an edit does steps alone. A wrapper may hold another edit beside one, which shapes the form by hand.
fn only_steps(e: &Value) -> bool {
    let (op, args) = parted(e);
    if matches!(op, MIRRORED | LINKED) { list(args.get(1)).iter().all(only_steps) } else { is_step(op, args) }
}

/// The print of form `part`, drawn as `of`, after a step that took `before` to `d`. Where it was shaped by hand before that it keeps the one it had, or gets that of its bare
/// sections: the faces have neither, so that somebody is told that this is lost with the next change. None where only making a form without a print again could tell: that
/// takes seconds on a large hull, and its next change gives it one.
fn print_after(before: &State, d: &Arc<Design>, c: &Arc<Companion>, of: &DrawingOf, part: PartId) -> Result<FormPrint, SohError> {
    let Some(f) = of.form().filter(|f| f.print != FormPrint::None || f.steps.is_empty()) else { return Ok(FormPrint::None) };
    if form_state(before.design(), before.companion(), part)? != Some(FormState::Drawn) {
        let bare = if f.print == FormPrint::None { form_mesh(&f).ok() } else { None };
        return Ok(bare.map_or(f.print, |b| form_print(&f, &b.faces)));
    }
    // One that can't be closed keeps what it had, which is no reason to refuse the step.
    let whole = whole_of(&State::new(d.clone(), c.clone()), part).ok().flatten();
    Ok(whole.map_or(f.print, |m| form_print(&f, &m)))
}

/// The net of the part that a cut was made with, as it is in the ship. None for a cutter without one, for one that was cut itself, which is kept as faces, and for a
/// union, which joins the other part's faces on.
fn net_of_cutter(before: &State, op: &str, args: &[Value]) -> Option<BodyDrawing> {
    let mode = name_of(args.get(2).and_then(|o| field(o, "mode")));
    if op != CUT || mode == CutOptionsMode::Union.name() {
        return None;
    }
    body_here(before, part_in(field(args.get(1)?, "part"))?).filter(|b| b.steps.is_empty())
}

/// Some of an edit's options.
fn pick_options(given: Option<&Value>, keep: &[&str]) -> Value {
    let mut m = Map::new();
    for k in keep {
        if let Some(v) = given.and_then(|o| field(o, k)) {
            m.insert((*k).to_owned(), v.clone());
        }
    }
    Value::Obj(m)
}

/// The arguments a caller gave, as a step has them but still where they were done.
fn plain(d: &Design, op: &str, args: &[Value]) -> Result<Vec<Value>, SohError> {
    let undef = Value::Undef;
    let at = |i: usize| args.get(i).unwrap_or(&undef);
    // Without what is of no use later.
    let options = |keep: &[&str]| pick_options(args.get(2), keep);
    Ok(match op {
        CUT => vec![Value::Null, solid_value(&*cutter_mesh(d, at(1))?), options(&["mode", "mergeFlat"])],
        SLICE => vec![Value::Null, at(1).clone(), options(&["mode", "within"])],
        SHELL => vec![Value::Null, pick_options(args.get(1), &["thickness", "side", "rim"])],
        _ => vec![Value::Null, at(1).clone(), options(&[])],
    })
}

/// A cutter's faces, whatever way it was given.
fn cutter_mesh(d: &Design, given: &Value) -> Result<Arc<Mesh>, SohError> {
    const WHAT: &str = "can't keep the cut with the form";
    if let Some(m) = cutter_faces(given, &mut Budget::default())? {
        return Ok(m);
    }
    match CutterSpec::from_value(given, WHAT)? {
        CutterSpec::Faces { faces } => Ok(faces),
        CutterSpec::Part { part } => d.parts.held(part).and_then(|p| body_mesh(p)).cloned().ok_or_else(|| SohError::new(format!("{WHAT}: part {part} has no faces"))),
        // The prism of edits.rs `prism_cutter`.
        CutterSpec::ProfileFrame { profile, frame, depth, standoff } => {
            let n = cross(&frame.u, &frame.v);
            let at = |d: f64| LoftFrame { profile: profile.clone(), frame: Frame { origin: add(&frame.origin, &scale(&n, d)), ..frame.clone() } };
            section_loft(&SectionLoftSpec { common: LoftCommon::default(), form: LoftForm::Frames(vec![at(-depth), at(standoff.unwrap_or(1.0))]) })
        }
    }
}

/// Faces as a caller with only JSON gives them: `{ shapes: [{ shape: 'mesh', args: [vertices, polygons] }] }`, each polygon counter-clockwise from outside.
pub(super) fn solid_value(m: &Mesh) -> Value {
    let mut at: HashMap<[u64; 3], usize> = HashMap::new();
    let mut vertices: Vec<Vec3> = vec![];
    let mut index = |p: &Vec3| {
        let n = *at.entry(p.map(|x| (x + 0.0).to_bits())).or_insert(vertices.len());
        if n == vertices.len() {
            vertices.push(*p);
        }
        Value::Num(n as f64)
    };
    let mut polygons = vec![];
    for f in 0..m.faces() {
        match outline_of(m, f) {
            Some(ring) => polygons.push(Value::List(ring.iter().map(&mut index).collect())),
            None => polygons.extend(m.shape.pos.view().tris_of(m.tris(f)).map(|[a, b, c]| Value::List([c, b, a].map(&mut index).to_vec()))),
        }
    }
    let one = object([("shape", text("mesh")), ("args", Value::List(vec![points(&vertices), Value::List(polygons)]))]);
    object([("shapes", Value::List(vec![one]))])
}

/// The outline of a face that is one convex polygon, counter-clockwise from outside; None for any other, which goes by its triangles.
fn outline_of(m: &Mesh, f: u32) -> Option<Vec<Vec3>> {
    let key = |p: &Vec3| p.map(|x| (x + 0.0).to_bits());
    // The game's triangles go round clockwise.
    let tris: Vec<[Vec3; 3]> = m.shape.pos.view().tris_of(m.tris(f)).map(|[a, b, c]| [*c, *b, *a]).collect();
    let edges: Vec<[Vec3; 2]> = tris.iter().flat_map(|t| (0..3).map(|k| [t[k], t[(k + 1) % 3]])).collect();
    let mut next: HashMap<[u64; 3], Vec3> = HashMap::new();
    for [a, b] in &edges {
        let shared = edges.iter().any(|[c, d]| key(c) == key(b) && key(d) == key(a));
        if !shared && next.insert(key(a), *b).is_some() {
            return None;
        }
    }
    let first = tris.first()?[0];
    let mut ring = vec![first];
    while let Some(p) = next.remove(&key(&ring[ring.len() - 1])) {
        if key(&p) == key(&first) {
            break;
        }
        ring.push(p);
    }
    // Another outline is left, or a point inside.
    if !next.is_empty() || ring.len() != tris.len() + 2 {
        return None;
    }
    let n = cross(&sub(&tris[0][1], &tris[0][0]), &sub(&tris[0][2], &tris[0][0]));
    let turn = |k: usize| cross(&sub(&ring[(k + 1) % ring.len()], &ring[k]), &sub(&ring[(k + 2) % ring.len()], &ring[(k + 1) % ring.len()]));
    (0..ring.len()).all(|k| dot(&turn(k), &n) > 0.0).then_some(ring)
}

// ------------------------------------------------------------------ the solid of a cut

/// What a form's step was cut with, in the ship. `frame`: the form's. None for a step that isn't a cut.
pub(crate) fn cutter_in_ship(step: &FormStep, frame: &Mat4) -> Result<Option<Arc<Mesh>>, SohError> {
    let (op, args) = unwrapped_op(&step.op, &step.args);
    if op != CUT || args.len() < 3 {
        return Ok(None);
    }
    cutter_faces(&solid_moved(&args[1], frame), &mut Budget::default())
}

/// Whether a face of `m`, a part's in the ship, lies on a solid that a step of its drawing cut or united it with. No face of its own is left of a form or body that lies
/// inside a solid united with it, nor of one that an intersection left only the solid of.
pub(crate) fn on_a_solid(x: &Drawing, m: &Mesh) -> bool {
    let meets = |args: &[Value], frame: &Mat4| {
        let solid = args.get(1).and_then(|s| cutter_faces(&solid_moved(s, frame), &mut Budget::default()).ok().flatten());
        solid.is_some_and(|s| faces_meet(&s, m))
    };
    match x {
        Drawing::Form(f) => f.steps.iter().map(|s| unwrapped_op(&s.op, &s.args)).any(|(op, args)| op == CUT && meets(args, &f.frame)),
        Drawing::Body(b) => b.steps.iter().any(|s| unwrapped(s).0 == CUT && whole_args(s).is_ok_and(|args| meets(&args, &b.frame))),
    }
}

/// The solid that a step united with the form or body, in the ship. None for any other step.
pub(crate) fn united_solid(op: &str, args: &[Value], frame: &Mat4) -> Result<Option<Arc<Mesh>>, SohError> {
    let (op, args) = unwrapped_op(op, args);
    if !unites(op, args) {
        return Ok(None);
    }
    let solid = cutter_faces(&solid_moved(&args[1], frame), &mut Budget::default())?;
    solid.map(|m| smooth_normals(&m, &SmoothNormalsOpts::default())).transpose()
}

fn unites(op: &str, args: &[Value]) -> bool {
    op == CUT && args.len() > 2 && name_of(field(&args[2], "mode")) == CutOptionsMode::Union.name()
}

/// A solid in the paint of those faces of `was` that lie on it.
pub(crate) fn in_paint_of(solid: &Arc<Mesh>, was: &Arc<Mesh>) -> Result<Arc<Mesh>, SohError> {
    let own = solid.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect();
    repainted(solid, &Made { by: MadeBy::Cutter(own), way: identity() }, was, false)
}

/// The step cut with `solid` instead, which is in the ship. None for a step that isn't a cut.
pub(super) fn with_cutter(step: &FormStep, frame: &Mat4, solid: &Mesh) -> Result<Option<FormStep>, SohError> {
    let (op, args) = unwrapped_op(&step.op, &step.args);
    if op != CUT || args.len() < 3 {
        return Ok(None);
    }
    let mut own = args.to_vec();
    own[1] = solid_moved(&solid_value(solid), &invert_affine(frame)?);
    // Whether it goes through or stops was asked of the cutter it was made with: another may do either.
    if let Some(Value::Obj(o)) = own.get_mut(2) {
        if [CutOptionsMode::Hole, CutOptionsMode::Pocket].iter().any(|m| m.name() == name_of(o.get("mode"))) {
            o.insert("mode".to_owned(), text(CutOptionsMode::Subtract.name()));
        }
    }
    let args = if step.op == MIRRORED { vec![step.args[0].clone(), Value::List(vec![edit_of(op, own)])] } else { own };
    Ok(Some(FormStep { args, ..step.clone() }))
}

/// The number of the cut that part `part` keeps and that has taken away all that `cutter` could: its own cutter holds this one's box. As cuts_of counts them.
pub(super) fn cut_already(c: &Companion, part: PartId, cutter: &Mesh) -> Option<u32> {
    const OFF_FT: f64 = 0.05;
    let own = box_of(cutter.shape.pos.view().iter())?;
    let takes = |op: &str, args: &[Value]| op == CUT && ![CutOptionsMode::Union, CutOptionsMode::Intersect].iter().any(|m| m.name() == name_of(args.get(2).and_then(|o| field(o, "mode"))));
    let holds = |m: &Mesh| box_of(m.shape.pos.view().iter()).is_some_and(|b| (0..3).all(|k| b.min[k] <= own.min[k] + OFF_FT && b.max[k] >= own.max[k] - OFF_FT));
    match drawing_of(c, part)?.here() {
        Drawing::Form(f) => f.steps.iter().enumerate().rev().find_map(|(i, s)| {
            let (op, args) = unwrapped_op(&s.op, &s.args);
            let solid = cutter_in_ship(s, &f.frame).ok()??;
            (not_made(&s.extra).is_none() && takes(op, args) && holds(&solid)).then_some(i as u32 + 1)
        }),
        Drawing::Body(b) => b.steps.iter().rev().find_map(|s| {
            let op = unwrapped(s).0;
            let args = whole_args(s).ok()?;
            let solid = cutter_faces(&solid_moved(args.get(1)?, &b.frame), &mut Budget::default()).ok()??;
            (takes(op, &args) && holds(&solid)).then_some(s.id)
        }),
    }
}

// ------------------------------------------------------------------ steps moved

/// Mean linear scale of a 4x4 affine matrix's upper-left 3x3 columns (1.0 when orthonormal).
fn frame_mean_scale(m: &Mat4) -> f64 {
    let col = |c: usize| length(&[m[c], m[4 + c], m[8 + c]]);
    (col(0) + col(1) + col(2)) / 3.0
}

/// The arguments of a step moved by `m`, which may scale and mirror.
fn moved(op: &str, args: &[Value], m: &Mat4) -> Result<Vec<Value>, SohError> {
    if is_identity(m) {
        return Ok(args.to_vec());
    }
    let mut out = args.to_vec();
    match op {
        CUT => out[1] = solid_moved(&args[1], m),
        SLICE => {
            let plane = Plane::from_value(&args[1], SLICE)?;
            let opts = SliceOptions::from_value(&args[2], SLICE)?;
            let n = unit_div_hypot(&plane.normal);
            out[1] = plane_value(&plane_moved(&plane, m)?);
            if let (Some(w), Value::Obj(o)) = (&opts.within, &mut out[2]) {
                let u = unit_div_hypot(&sub(&w.u, &scale(&n, dot(&w.u, &n))));
                let (gu, gv) = (way(m, &u), way(m, &cross(&n, &u)));
                o.insert("within".to_owned(), object([("u", nums(&gu)), ("halfU", Value::Num(w.half_u * length(&gu))), ("halfV", Value::Num(w.half_v * length(&gv)))]));
            }
        }
        SHELL => {
            if let Some(Value::Obj(o)) = out.get_mut(1) {
                if let Some(Value::Num(t)) = o.get("thickness").cloned() {
                    o.insert("thickness".to_owned(), Value::Num(t * frame_mean_scale(m)));
                }
            }
        }
        _ => out[1] = Value::List(list(args.get(1)).iter().map(|p| plate_moved(p, m)).collect::<Result<_, _>>()?),
    }
    Ok(out)
}

/// A direction under a matrix, as long as it comes out.
fn way(m: &Mat4, v: &Vec3) -> Vec3 {
    sub(&apply_point(m, v), &apply_point(m, &[0.0; 3]))
}

fn solid_moved(v: &Value, m: &Mat4) -> Value {
    let (vertices, polygons) = solid_parts(v);
    let turned = determinant3(m) < 0.0;
    let ring = |p: &Value| {
        let mut l = list(Some(p)).to_vec();
        if turned {
            l.reverse();
        }
        Value::List(l)
    };
    let vertices: Vec<Vec3> = vertices.iter().map(|p| apply_point(m, p)).collect();
    let one = object([("shape", text("mesh")), ("args", Value::List(vec![points(&vertices), Value::List(polygons.iter().map(ring).collect())]))]);
    object([("shapes", Value::List(vec![one]))])
}

/// The vertices and the polygons of what `solid_value` made.
fn solid_parts(v: &Value) -> (Vec<Vec3>, &[Value]) {
    let args = list(field(v, "shapes")).first().map_or(&[][..], |s| list(field(s, "args")));
    (list(args.first()).iter().filter_map(|p| point(Some(p))).collect(), list(args.get(1)))
}

/// A plate as an edit has it, moved: its outline is drawn anew where the matrix stretches or mirrors it, as a frame can do neither.
fn plate_moved(v: &Value, m: &Mat4) -> Result<Value, SohError> {
    let spec = PlateSpec::from_value(v, PLATES)?;
    let Value::Obj(o) = v else { return Ok(v.clone()) };
    let (mut out, f) = (o.clone(), &spec.frame);
    let origin = apply_point(m, &f.origin);
    let frame = |u: &Vec3, v: &Vec3| object([("origin", nums(&origin)), ("u", nums(u)), ("v", nums(v))]);
    let (gu, gv) = (way(m, &f.u), way(m, &f.v));
    let n = apply_direction(m, &cross(&f.u, &f.v))?;
    let unit = |a: &Vec3| (length(a) - 1.0).abs() < 1e-9;
    if unit(&gu) && unit(&gv) && dot(&gu, &gv).abs() < 1e-9 && dot(&cross(&gu, &gv), &n) > 0.0 {
        out.insert("frame".to_owned(), frame(&unit_div_hypot(&gu), &unit_div_hypot(&gv)));
        return Ok(Value::Obj(out));
    }
    let u = unit_div_hypot(&sub(&gu, &scale(&n, dot(&gu, &n))));
    let v = cross(&n, &u);
    let mut outline: Vec<Vec2> = profile_of(&spec.outline, PLATES)?
        .iter()
        .map(|p| {
            let at = add(&scale(&gu, p[0]), &scale(&gv, p[1]));
            [dot(&at, &u), dot(&at, &v)]
        })
        .collect();
    if area_twice(&outline) < 0.0 {
        outline.reverse();
    }
    out.insert("outline".to_owned(), Value::List(outline.iter().map(|p| nums(p)).collect()));
    out.insert("frame".to_owned(), frame(&u, &v));
    // How much thicker it is.
    let by = dot(&way(m, &cross(&f.u, &f.v)), &n).abs();
    for (k, x) in [("lift", Some(spec.lift)), ("sink", spec.sink), ("chamfer", spec.chamfer)] {
        if let Some(x) = x {
            out.insert(k.to_owned(), Value::Num(x * by));
        }
    }
    Ok(Value::Obj(out))
}

/// Where a step is done: the middle of its cutter, of its plane or of its plate.
fn middle(op: &str, args: &[Value]) -> Result<Vec3, SohError> {
    Ok(match op {
        CUT => box_of(&solid_parts(&args[1]).0).map_or([0.0; 3], |b| scale(&add(&b.min, &b.max), 0.5)),
        SLICE => Plane::from_value(&args[1], SLICE)?.point,
        SHELL => [0.0; 3],
        _ => {
            let mut all: Vec<Vec3> = vec![];
            for p in list(args.get(1)) {
                all.extend(plate_points(p)?);
            }
            box_of(&all).map_or([0.0; 3], |b| scale(&add(&b.min, &b.max), 0.5))
        }
    })
}

/// A plate's outline in the ship.
fn plate_points(p: &Value) -> Result<Vec<Vec3>, SohError> {
    let spec = PlateSpec::from_value(p, PLATES)?;
    let f = &spec.frame;
    Ok(profile_of(&spec.outline, PLATES)?.iter().map(|p| add(&f.origin, &add(&scale(&f.u, p[0]), &scale(&f.v, p[1])))).collect())
}

/// Whether a step goes along with the skin, or keeps its place in the ship.
fn goes_along(op: &str, args: &[Value]) -> bool {
    match op {
        CUT => name_of(args.get(2).and_then(|o| field(o, "mode"))) != CutOptionsMode::Intersect.name(),
        op => op == PLATES,
    }
}

// ------------------------------------------------------------------ playing them

/// What playing a form's steps again left.
pub struct Played {
    /// The ship with the form's faces as the steps left them. Its companion is the one that was given.
    pub state: State,
    /// How they moved other parts than the form, of which there are none today. A cut moves no point of the form itself.
    pub motions: Vec<HullMotion>,
    /// Those the form keeps, where they are now, for the drawing: all but a slice or a plate that no longer fits.
    pub steps: Vec<FormStep>,
    /// Those that weren't done, a sentence each for the user.
    pub notes: Vec<String>,
    /// Of cuts that are made again after they weren't for a while: what paint had no wall to go back to, a sentence each for the user.
    pub unpainted: Vec<String>,
    /// The same for a change that is refused for them, each with its step's place in the list that was given.
    pub refused: Vec<(usize, String)>,
    /// What the cuts made again did (cut_told.rs), a sentence at most for each, with its step's place in the list that was given.
    pub told: Vec<(usize, String)>,
}

/// The same for a body.
pub struct PlayedOn {
    pub state: State,
    /// Those the body keeps, where they are now: all but a slice or a plate that no longer fits.
    pub steps: Vec<BodyStep>,
    /// For each of those whether it was done.
    pub fits: Vec<bool>,
    /// For each of those the way it went, in the ship.
    pub ways: Vec<Mat4>,
    pub notes: Vec<String>,
    /// As in `Played`.
    pub unpainted: Vec<String>,
    /// As in `Played`.
    pub refused: Vec<(usize, String)>,
    /// As in `Played`.
    pub told: Vec<(usize, String)>,
}

/// What has steps, before a change or after it: a form or a body.
#[derive(Clone, Copy)]
pub struct Owner<'a> {
    /// From the steps' own frame to the ship.
    pub frame: &'a Mat4,
    /// The mirror plane of its steps is its own middle, wherever its frame is; else it is the ship's.
    pub half: bool,
    /// Its faces before any step.
    pub skin: &'a Mesh,
}

/// A step, out of its wrapper and where it goes now.
struct Playing<'a> {
    step: &'a BodyStep,
    /// Its place in the list.
    place: usize,
    op: &'a str,
    /// In the ship.
    args: Vec<Value>,
    /// From where it was to where it is.
    way: Mat4,
    mirror: Option<Mirror>,
    /// Of a cut that wasn't made before the change, the walls it had when it last was, where they were before the change.
    walls: Option<Arc<Mesh>>,
    /// The faces of a cutter with a net in its own light, in the ship where the step goes.
    net: Option<Arc<Mesh>>,
}

/// The plane of a form's own symmetry in the ship, before the change and after it.
struct Mirror {
    was: Plane,
    now: Plane,
}

/// Plays the steps of form `part` on `now`, in which it was just made again from `to`. `from`: the sections it had; `was`: the faces it had, with what
/// the user painted, and the holes of doors and windows closed, as they are in `now`; `ways`: where each drawn place went, as `HullMotion::Moved`
/// tells it, none with `from` the same as `to`. forms.rs calls it.
pub fn play_again(now: State, part: PartId, was: &Arc<Mesh>, ways: &[[Vec3; 2]], from: &FormDrawing, to: &FormDrawing) -> Result<Played, SohError> {
    let (form, faces) = (from.clone(), was.clone());
    // Its bent sides parted as they are in the ship.
    let bare = move || build_like(&form, &faces).map_or_else(|_| vec![], |b| tris_in(&b.mesh.faces));
    play_form(now, part, was, ways, from, to, Seams::Under(Rc::new(bare)))
}

/// The steps of form `f` played on it with every seam as an earlier version made it: a point on each diagonal of a bent side.
pub(super) fn play_as_before(now: State, part: PartId, was: &Arc<Mesh>, f: &FormDrawing) -> Result<Played, SohError> {
    play_form(now, part, was, &[], f, f, Seams::AsBefore)
}

/// What the cuts do that have a choice where the skin goes beside their seams (lying.rs).
enum Seams {
    /// It stays under what lay on it. With it the part's faces before any step, where they were.
    Under(Rc<dyn Fn() -> Vec<HostTri>>),
    AsBefore,
}

fn play_form(now: State, part: PartId, was: &Arc<Mesh>, ways: &[[Vec3; 2]], from: &FormDrawing, to: &FormDrawing, seams: Seams) -> Result<Played, SohError> {
    if to.steps.is_empty() {
        return Ok(Played { state: now, motions: vec![], steps: vec![], notes: vec![], unpainted: vec![], refused: vec![], told: vec![] });
    }
    let steps: Vec<BodyStep> = to.steps.iter().map(|s| BodyStep { id: 0, op: s.op.clone(), args: s.args.clone(), cutter: None, extra: s.extra.clone() }).collect();
    let none = MeshBuilder::new(0, 0).finish(None);
    let (a, b) = if ways.is_empty() { (none.clone(), none) } else { (form_mesh(&held_at(from, to))?.faces, form_mesh(to)?.faces) };
    let owners = [Owner { frame: &from.frame, half: from.half, skin: &a }, Owner { frame: &to.frame, half: to.half, skin: &b }];
    let p = play(now, part, was, ways, &steps, owners, seams)?;
    let steps = p.steps.into_iter().map(|s| FormStep { op: s.op, args: s.args, extra: s.extra }).collect();
    Ok(Played { state: p.state, motions: vec![], steps, notes: p.notes, unpainted: p.unpainted, refused: p.refused, told: p.told })
}

/// The form `from` with those sections of `to` that it hasn't, where all their corners lie on its own sides: the skin is the same, and stays where it is there. An
/// end that is rounded moves its own corners alone, and without these the whole stretch up to the next section would seem to have gone along, with its cuts.
fn held_at(from: &FormDrawing, to: &FormDrawing) -> FormDrawing {
    let mut out = from.clone();
    let alike = from.frame == to.frame && from.axis == to.axis && from.half == to.half && from.corners == to.corners;
    if !alike || from.smooth || to.smooth || !from.holes.is_empty() {
        return out;
    }
    for s in &to.sections {
        if from.sections.iter().any(|x| x.id == s.id) {
            continue;
        }
        let Some(i) = out.sections.windows(2).position(|w| w[0].at < s.at && s.at < w[1].at) else { continue };
        let (a, b) = (&out.sections[i], &out.sections[i + 1]);
        let share = (s.at - a.at) / (b.at - a.at);
        let on = |k: usize| {
            distance2_to_segment(&s.places[k], &a.places[k], &b.places[k]) < ON_SIDE_FT * ON_SIDE_FT && (a.radii[k] + (b.radii[k] - a.radii[k]) * share - s.radii[k]).abs() < ON_SIDE_FT
        };
        if (0..s.places.len()).all(on) {
            out.sections.insert(i + 1, s.clone());
        }
    }
    out
}

/// The same for the steps of anything that has some.
pub fn play_on(now: State, part: PartId, was: &Arc<Mesh>, ways: &[[Vec3; 2]], steps: &[BodyStep], owners: [Owner<'_>; 2]) -> Result<PlayedOn, SohError> {
    let bare = if steps.is_empty() { vec![] } else { tris_in(owners[0].skin) };
    play(now, part, was, ways, steps, owners, Seams::Under(Rc::new(move || bare.clone())))
}

fn play(now: State, part: PartId, was: &Arc<Mesh>, ways: &[[Vec3; 2]], steps: &[BodyStep], [from, to]: [Owner<'_>; 2], seams: Seams) -> Result<PlayedOn, SohError> {
    let mut out = PlayedOn { state: now, steps: vec![], fits: vec![], ways: vec![], notes: vec![], unpainted: vec![], refused: vec![], told: vec![] };
    if steps.is_empty() {
        return Ok(out);
    }
    // Nothing asks the part's own drawing while it is played, or that would have the steps played once more, and so on.
    let companion = out.state.companion().clone();
    if let Some(x) = drawing_of(&companion, part) {
        out.state = out.state.with(out.state.design().clone(), with_drawing(&companion, x.part, None)?);
    }
    let skin = if ways.is_empty() { None } else { Some(Rc::new(SkinWays::between(from.skin, to.skin, ways))) };
    let diagonals = match seams {
        Seams::Under(bare) => Diagonals::under_carried(out.state.design(), &companion, part, was, bare, skin.clone()),
        Seams::AsBefore => Diagonals::Stay,
    };
    let back = invert_affine(to.frame)?;
    let mut playing = vec![];
    for (place, step) in steps.iter().enumerate() {
        match placed(place, step, from, to, skin.as_deref())? {
            Some(p) => playing.push(p),
            // The hull it was on is gone: it is tried where it was.
            None if unwrapped(step).0 == CUT => playing.extend(placed(place, step, from, to, None)?),
            None => {
                let op = unwrapped(step).0;
                let step = said(op, &moved(op, &whole_args(step)?, from.frame)?)?;
                out.notes.push(format!("{step} was left out, as the hull it was on is gone."));
                out.refused.push((place, format!("{step} no longer fits: the hull it was on is gone.")));
            }
        }
    }
    let mut left = &playing[..];
    while !left.is_empty() {
        // Rows of plates go in one edit, which files the hull's triangles once.
        let alike = |p: &&Playing<'_>| p.op == PLATES && p.mirror.is_none();
        let row = left.iter().take_while(alike).count();
        if row > 1 {
            if let Ok(done) = played(&out.state, part, was, &left[..row], &diagonals) {
                out.state = done.state;
                for p in &left[..row] {
                    out.keep(p, None, from, to, &back)?;
                }
                left = &left[row..];
                continue;
            }
        }
        // One of them doesn't fit: each for itself.
        for p in &left[..row.max(1)] {
            match played(&out.state, part, was, std::slice::from_ref(p), &diagonals) {
                Ok(done) => {
                    out.state = done.state;
                    out.unpainted.extend(done.unpainted);
                    let number = if p.step.id == 0 { p.place + 1 } else { p.step.id as usize };
                    out.told.extend(done.told.or(p.went_with_skin(number)?).map(|t| (p.place, t)));
                    out.keep(p, None, from, to, &back)?;
                }
                Err(e) => {
                    let (step, why) = (said(p.op, &p.args)?, reason(&e.message));
                    out.refused.push((p.place, format!("{step} no longer fits: {why}.")));
                    if p.op == CUT {
                        out.keep(p, Some((p.lit_smooth(was)?, p.walls_in(was)?)), from, to, &back)?;
                        out.notes.push(format!("{step} doesn't fit there now and wasn't made: {why}. It stays in the list, and is made again as soon as it fits."));
                    } else {
                        out.notes.push(format!("{step} was left out, as it no longer fits: {why}."));
                    }
                }
            }
        }
        left = &left[row.max(1)..];
    }
    out.state = out.state.with(out.state.design().clone(), companion);
    Ok(out)
}

impl PlayedOn {
    /// `waits`: for a cut that wasn't made, whether its walls were lit smooth, and those walls where it is now; None for a step that was.
    fn keep(&mut self, p: &Playing<'_>, waits: Option<(bool, Arc<Mesh>)>, from: Owner<'_>, to: Owner<'_>, back: &Mat4) -> Result<(), SohError> {
        let mut step = p.kept(from, to, back)?;
        let fits = waits.is_none();
        // A cutter with a net keeps the looks of its walls by its areas (build/body/cutters.rs `kept_looks`).
        if step.cutter.is_none() && (!fits || not_made(&step.extra).is_some()) {
            step.extra = no_wait(&step.extra);
            if let Some((smooth, walls)) = waits {
                let mut m = step.extra.as_ref().map_or_else(Map::new, |m| (**m).clone());
                m.insert(NOT_MADE.to_owned(), text(if smooth { "smooth" } else { "flat" }));
                if walls.faces() > 0 {
                    m.insert(WALLS.to_owned(), walls_value(&*transform_faces(&walls, back)?));
                }
                step.extra = Some(Arc::new(m));
            }
        }
        self.steps.push(step);
        self.fits.push(fits);
        self.ways.push(p.way);
        Ok(())
    }
}

/// Of a cut that isn't made now, by what its step has beside its op: whether its walls were lit smooth when it last was. None for a step that is made.
pub(crate) fn not_made(extra: &Extra) -> Option<bool> {
    extra.as_ref()?.get(NOT_MADE).map(|v| name_of(Some(v)) == "smooth")
}

/// What a step has beside its op and args, without all that it kept while it wasn't made.
fn no_wait(extra: &Extra) -> Extra {
    without(&without(extra, NOT_MADE), WALLS)
}

/// The steps `all`, of which `made` tells whether each is made now, by what they have beside their op and args. An older Drydock makes a cut again that waited here and
/// leaves what the step says of that: its walls are in the ship then, with what was painted on them since, and the wait is over. `in_all`: the same steps in other lists.
pub(crate) fn waits_over<'a>(all: &[Extra], made: &[bool], in_all: impl Iterator<Item = &'a mut Extra>) {
    let over: Vec<&Arc<Map>> = all.iter().zip(made).filter(|(x, made)| **made && not_made(x).is_some()).filter_map(|x| x.0.as_ref()).collect();
    if over.is_empty() {
        return;
    }
    for x in in_all.filter(|x| x.as_ref().is_some_and(|x| over.iter().any(|y| Arc::ptr_eq(x, y)))) {
        *x = no_wait(x);
    }
}

/// The walls that a cut that isn't made now keeps, as a value. There may be thousands of corners, so their numbers are written short: a place to 1e-6 ft, a normal to 1e-7, and
/// a UV as the file's four bytes have it.
fn walls_value(m: &Mesh) -> Value {
    let short = |x: f64, by: f64| Value::Num((x * by).round() / by + 0.0);
    let uv = |x: f64| Value::Num((x as f32).to_string().parse().unwrap_or(x));
    let bytes = |b: &[u8]| b.iter().map(|x| Value::Num(f64::from(*x))).collect::<Vec<_>>();
    let mut number: HashMap<([u64; 8], Vec<u8>), usize> = HashMap::new();
    let (mut attrs, mut corners, mut tris): (Vec<&[u8]>, Vec<Value>, Vec<Value>) = (vec![], vec![], vec![]);
    for f in 0..m.faces() {
        let look = attrs.iter().position(|a| *a == m.attr(f)).unwrap_or_else(|| {
            attrs.push(m.attr(f));
            attrs.len() - 1
        });
        for t in m.tris(f) {
            tris.push(Value::Num(look as f64));
            for c in [0, 1, 2].map(|k| corner_of(m, t * 3 + k)) {
                let mut key = [0; 8];
                c.pos.iter().chain(&c.uv).chain(&c.normal).zip(&mut key).for_each(|(x, k)| *k = (x + 0.0).to_bits());
                let n = *number.entry((key, c.extra.clone())).or_insert_with(|| {
                    let mut l: Vec<Value> = c.pos.iter().map(|x| short(*x, 1e6)).chain(c.uv.iter().map(|x| uv(*x))).chain(c.normal.iter().map(|x| short(*x, 1e7))).collect();
                    if c.extra != [0] {
                        l.extend(bytes(&c.extra));
                    }
                    corners.push(Value::List(l));
                    corners.len() - 1
                });
                tris.push(Value::Num(n as f64));
            }
        }
    }
    let attrs = attrs.iter().map(|a| Value::List(bytes(a))).collect();
    object([("attrs", Value::List(attrs)), ("corners", Value::List(corners)), ("tris", Value::List(tris))])
}

/// The walls that a step keeps, each triangle by itself, in the steps' own frame. What isn't as this version writes it is passed over: such a wall comes back as a new
/// cut's.
fn walls_of(extra: &Extra) -> Option<Arc<Mesh>> {
    let v = extra.as_ref()?.get(WALLS)?;
    let numbers = |v: Option<&Value>| list(v).iter().map(|x| if let Value::Num(x) = x { Some(*x).filter(|x| x.is_finite()) } else { None }).collect::<Option<Vec<f64>>>();
    let bytes = |l: &[f64]| l.iter().map(|x| (x.fract() == 0.0 && (0.0..256.0).contains(x)).then_some(*x as u8)).collect::<Option<Vec<u8>>>();
    let attrs: Vec<Option<Vec<u8>>> = list(field(v, "attrs")).iter().map(|a| bytes(&numbers(Some(a))?).filter(|a| decode_face_attr(a).is_ok())).collect();
    let corner = |v: &Value| -> Option<Corner> {
        let l = numbers(Some(v))?;
        let [x, y, z, u, v, i, j, k, extra @ ..] = &l[..] else { return None };
        let extra = if extra.is_empty() { vec![0] } else { bytes(extra)? };
        Some(Corner { pos: [*x, *y, *z], uv: [*u, *v], normal: [*i, *j, *k], extra })
    };
    let corners: Vec<Option<Corner>> = list(field(v, "corners")).iter().map(corner).collect();
    let mut out = MeshBuilder::new(0, 0);
    for t in numbers(field(v, "tris"))?.chunks_exact(4) {
        let Some(attr) = attrs.get(t[0] as usize).and_then(Option::as_ref) else { continue };
        let [a, b, c] = [1, 2, 3].map(|k| corners.get(t[k] as usize).and_then(Option::as_ref));
        let (Some(a), Some(b), Some(c)) = (a, b, c) else { continue };
        [a, b, c].iter().for_each(|c| out.corner(c.pos, c.normal, c.uv, &c.extra));
        out.face(1, attr, &[], None);
    }
    Some(out.finish(None)).filter(|m| m.faces() > 0)
}

/// What a step has beside its op and args, the walls it keeps on the slots that their pictures went to; those of a picture that is on no slot of its own any more are left out,
/// and come back as a new cut's. For build/body/cutters.rs `looks_on_slots`.
pub(crate) fn walls_on_slots(extra: &Extra, to: impl Fn(u8) -> Option<u8>) -> Extra {
    let (Some(m), Some(walls)) = (extra, walls_of(extra)) else { return extra.clone() };
    let mut out = MeshBuilder::new(walls.corners_len() / 3, walls.faces() as usize);
    for f in 0..walls.faces() {
        let Ok(a) = decode_face_attr(walls.attr(f)) else { continue };
        let slot = masked_tex_index(a.tex_index);
        let Some(there) = to(slot) else { continue };
        let attr = if there == slot { walls.attr(f).to_vec() } else { encode_face_attr(&FaceAttr { tex_index: Some(there), ..a }) };
        walls.corners(f).map(|c| corner_of(&walls, c)).for_each(|c| out.corner(c.pos, c.normal, c.uv, &c.extra));
        out.face(1, &attr, &[], None);
    }
    let mut next = (**m).clone();
    next.insert(WALLS.to_owned(), walls_value(&*out.finish(None)));
    Some(Arc::new(next))
}

/// A step's op and args, out of any `withSymmetry` wrapper.
pub fn unwrapped_op<'a>(op: &'a str, args: &'a [Value]) -> (&'a str, &'a [Value]) {
    if op != MIRRORED {
        return (op, args);
    }
    list(args.get(1)).first().map_or(("", &[]), parted)
}

/// A step's edit, out of the wrapper it may be in.
pub fn unwrapped(step: &BodyStep) -> (&str, &[Value]) {
    unwrapped_op(&step.op, &step.args)
}

/// Its arguments, with the faces of a net that it was cut with.
fn whole_args(step: &BodyStep) -> Result<Vec<Value>, SohError> {
    let mut args = unwrapped(step).1.to_vec();
    if let (Some(net), Some(solid)) = (&step.cutter, args.get_mut(1)) {
        *solid = solid_value(&body_skin(net)?.faces);
    }
    Ok(args)
}

/// A step as one that is done on both sides of a plane: its op and arguments. `back` leads from where the plane is given to the steps' own frame.
pub(crate) fn on_both_sides(op: &str, args: Vec<Value>, plane: &Plane, back: &Mat4) -> Result<(&'static str, Vec<Value>), SohError> {
    Ok((MIRRORED, vec![Value::List(vec![plane_value(&plane_moved(plane, back)?)]), Value::List(vec![edit_of(op, args)])]))
}

/// The mirror of a step that was done on both sides of a plane, in the steps' own frame. None for one that was done once.
pub fn mirror_of_step(step: &BodyStep) -> Result<Option<Mat4>, SohError> {
    let Some(p) = list(step.args.first()).first().filter(|_| step.op == MIRRORED) else { return Ok(None) };
    Ok(Some(reflection(&Plane::from_value(p, MIRRORED)?)))
}

/// A step where it goes with the skin. None where there is no skin any more.
fn placed<'a>(place: usize, step: &'a BodyStep, from: Owner<'_>, to: Owner<'_>, skin: Option<&SkinWays>) -> Result<Option<Playing<'a>>, SohError> {
    let (op, args) = (unwrapped(step).0, whole_args(step)?);
    let min_args = if op == SHELL { 2 } else { 3 };
    if !matches!(op, CUT | SLICE | PLATES | SHELL) || args.len() < min_args {
        return Err(SohError::new(format!("a form's step '{}' is none that this version knows", step.op)));
    }
    let then = if op == SHELL { moved(op, &args, to.frame)? } else { moved(op, &args, from.frame)? };
    let way = match skin.filter(|_| goes_along(op, &args)) {
        Some(s) => match s.at(&middle(op, &then)?) {
            Some(m) => m,
            None => return Ok(None),
        },
        None => identity(),
    };
    let mirror = match list(step.args.first()).first().filter(|_| step.op == MIRRORED) {
        Some(p) => {
            let own = Plane::from_value(p, MIRRORED)?;
            let was = plane_moved(&own, from.frame)?;
            // A form of two halves has it in its middle, wherever its frame is now. For another it is the ship's: the same form may come in a frame
            // of another size.
            let now = if to.half { plane_moved(&own, to.frame)? } else { was.clone() };
            Some(Mirror { was, now })
        }
        None => None,
    };
    let walls = walls_of(&step.extra).filter(|_| not_made(&step.extra).is_some()).map(|m| transform_faces(&m, from.frame)).transpose()?;
    let net = step.cutter.as_ref().map(|net| transform_faces(&body_skin(net)?.faces, &multiply(&way, from.frame))).transpose()?;
    Ok(Some(Playing { step, place, op, args: moved(op, &then, &way)?, way, mirror, walls, net }))
}

impl Playing<'_> {
    /// What became of a part that was united, where the form or body was made again: that it is still there, and how it went along.
    fn went_with_skin(&self, number: usize) -> Result<Option<String>, SohError> {
        if !unites(self.op, &self.args) {
            return Ok(None);
        }
        let here = middle(self.op, &self.args)?;
        let far = length(&sub(&here, &apply_point(&invert_affine(&self.way)?, &here)));
        // The turn's angle, by the sum along its diagonal.
        let turn = acos(((self.way[0] + self.way[5] + self.way[10] - 1.0) / 2.0).clamp(-1.0, 1.0)).to_degrees();
        let turned = if turn >= 0.5 { format!(", turned by {} degrees", to_fixed(turn, 1)) } else { String::new() };
        let went = if far < 0.05 && turn < 0.5 {
            format!("stays where it is, at {}", point_text(&here))
        } else {
            format!("went along with the skin near it by {} ft{turned}, to {}", to_fixed(far, 1), point_text(&here))
        };
        Ok(Some(format!("The part united with it (cut {number}) {went}.")))
    }

    /// The step as the drawing keeps it.
    fn kept(&self, from: Owner<'_>, to: Owner<'_>, back: &Mat4) -> Result<BodyStep, SohError> {
        // Word for word where nothing moved, or each change would add its rounding.
        if is_identity(&self.way) && from.frame == to.frame {
            return Ok(self.step.clone());
        }
        let mut own = moved(self.op, &self.args, back)?;
        let cutter = self.step.cutter.as_ref().map(|c| {
            own[1] = Value::Null;
            Arc::new(BodyDrawing { frame: multiply(back, &multiply(&self.way, &multiply(from.frame, &c.frame))), ..(**c).clone() })
        });
        let args = match &self.mirror {
            Some(m) => vec![Value::List(vec![plane_value(&plane_moved(&m.now, back)?)]), Value::List(vec![edit_of(self.op, own)])],
            None => own,
        };
        Ok(BodyStep { args, cutter, ..self.step.clone() })
    }

    /// Whether the walls it made in `was` are lit smooth where they bend: along more of their edges than are lit flat. A cutter with a net brings its own light
    /// (`edits`).
    fn lit_smooth(&self, was: &Mesh) -> Result<bool, SohError> {
        if self.op != CUT || self.net.is_some() {
            return Ok(false);
        }
        if let Some(smooth) = not_made(&self.step.extra) {
            return Ok(smooth);
        }
        let key = |p: &Vec3| p.map(|x| (x + 0.0).to_bits());
        let crease = cos(SMOOTH_CREASE_DEG.to_radians());
        let (pos, nrm) = (was.shape.pos.view(), was.nrm.view());
        // By its two ends, a wall's normal and its light at each of them.
        let mut walls: HashMap<[[u64; 3]; 2], [Vec3; 3]> = HashMap::new();
        let [mut smooth, mut flat] = [0.0, 0.0];
        for x in Made::of(self, 0)? {
            let MadeBy::Cutter(solid) = &x.by else { continue };
            let Some(b) = box_of(solid.iter().flatten()) else { continue };
            for (tri, light) in pos.tris().zip(nrm.tris()) {
                let there = tri.map(|p| apply_point(&x.way, p));
                let near = there.iter().all(|p| (0..3).all(|k| p[k] >= b.min[k] - SAME_PLACE_FT && p[k] <= b.max[k] + SAME_PLACE_FT));
                if !near || !x.has(0, &[there]) {
                    continue;
                }
                let n = unit_div_hypot(&cross(&sub(tri[2], tri[0]), &sub(tri[1], tri[0])));
                for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                    let (i, j) = if key(tri[i]) < key(tri[j]) { (i, j) } else { (j, i) };
                    let own = [n, *light[i], *light[j]];
                    let Some(other) = walls.insert([key(tri[i]), key(tri[j])], own) else { continue };
                    let [bend, a, b] = [0, 1, 2].map(|k| length(&sub(&own[k], &other[k])));
                    if bend > FLAT && dot(&own[0], &other[0]) > crease {
                        *if a.max(b) < bend / 2.0 { &mut smooth } else { &mut flat } += distance(tri[i], tri[j]);
                    }
                }
            }
        }
        Ok(smooth > flat)
    }

    /// The walls that a cut has in `was`, or had when it last was made, with all they wear, where the step is now.
    fn walls_in(&self, was: &Arc<Mesh>) -> Result<Arc<Mesh>, SohError> {
        let was = self.walls.as_ref().unwrap_or(was);
        let mut out = MeshBuilder::new(0, 0);
        // A cutter with a net dresses its walls itself (build/body/cutters.rs).
        if self.op != CUT || self.step.cutter.is_some() {
            return Ok(out.finish(None));
        }
        let mut taken = vec![false; was.faces() as usize];
        for x in Made::of(self, 0)? {
            let MadeBy::Cutter(solid) = &x.by else { continue };
            let Some(b) = box_of(solid.iter().flatten()) else { continue };
            let mut own = MeshBuilder::new(0, 0);
            for f in 0..was.faces() {
                if taken[f as usize] {
                    continue;
                }
                let there: Vec<[Vec3; 3]> = was.shape.pos.view().tris_of(was.tris(f)).map(|t| t.map(|p| apply_point(&x.way, p))).collect();
                let near = there.iter().flatten().all(|p| (0..3).all(|k| p[k] >= b.min[k] - SAME_PLACE_FT && p[k] <= b.max[k] + SAME_PLACE_FT));
                if near && !there.is_empty() && x.has(0, &there) {
                    taken[f as usize] = true;
                    own.copy_face(was, f);
                }
            }
            let own = transform_faces(&own.finish(None), &x.way)?;
            out.copy_faces(&own, 0..own.faces());
        }
        // Those that a step kept are its own, on its cutter or not: that may have got another shape meanwhile.
        if self.walls.is_some() {
            let mut own = MeshBuilder::new(0, 0);
            for f in (0..was.faces()).filter(|f| !taken[*f as usize]) {
                own.copy_face(was, f);
            }
            let own = transform_faces(&own.finish(None), &self.way)?;
            out.copy_faces(&own, 0..own.faces());
        }
        Ok(out.finish(None))
    }

    /// The edits that do it, on part `id`. `smooth`: the walls of a cut are lit so.
    fn edits(&self, id: PartId, smooth: bool) -> Result<Vec<Value>, SohError> {
        let number = || Value::Num(f64::from(id.0));
        // `across`: from where the step is to where this one of its edits is done.
        let one = |mut args: Vec<Value>, across: Option<&Mat4>| -> Result<Value, SohError> {
            args[0] = number();
            if self.op == PLATES {
                args[2] = object([("into", number())]);
            }
            if let Some(net) = &self.net {
                args[1] = object([("faces", faces_value(&*across.map_or_else(|| Ok(net.clone()), |m| transform_faces(net, m))?))]);
            } else if let Some(solid) = if smooth { cutter_faces(&args[1], &mut Budget::default())? } else { None } {
                args[1] = object([("faces", faces_value(&*smooth_normals(&solid, &SmoothNormalsOpts::default())?))]);
            }
            Ok(edit_of(self.op, args))
        };
        let first = one(self.args.clone(), None)?;
        let Some(m) = &self.mirror else { return Ok(vec![first]) };
        let n = unit_div_hypot(&m.now.normal);
        match (0..3).find(|k| n[*k].abs() > 1.0 - 1e-9) {
            Some(k) => {
                let link = object([("part", number()), ("axis", text(["x", "y", "z"][k])), ("at", Value::Num(m.now.point[k])), ("keep", text(if n[k] > 0.0 { "positive" } else { "negative" }))]);
                Ok(vec![edit_of(MIRRORED, vec![Value::List(vec![link]), Value::List(vec![first])])])
            }
            // The form was turned since, and no symmetry can be at a slant: the same is done on the other side.
            None => {
                let across = reflection(&m.now);
                Ok(vec![first, one(moved(self.op, &self.args, &across)?, Some(&across))?])
            }
        }
    }
}

/// What doing some steps again came to.
struct Again {
    state: State,
    /// What the first edit that was a cut did; one done on both sides is told once.
    told: Option<String>,
    /// As in `Played`.
    unpainted: Option<String>,
}

/// The ship with some steps done to form `part`, the paint and the light of its faces before (`was`) on those they made. An error where one can't be done, or
/// changes nothing.
fn played(s: &State, part: PartId, was: &Arc<Mesh>, steps: &[Playing<'_>], diagonals: &Diagonals) -> Result<Again, SohError> {
    let mesh = |d: &Design| d.parts.held(part).and_then(|p| own_mesh(p)).cloned();
    let edits = if let [one] = steps {
        one.edits(part, one.lit_smooth(was)?)?
    } else {
        let all: Vec<Value> = steps.iter().flat_map(|p| list(p.args.get(1)).to_vec()).collect();
        let id = Value::Num(f64::from(part.0));
        vec![edit_of(PLATES, vec![id.clone(), Value::List(all), object([("into", id)])])]
    };
    // On a context of its own, or the change that has them played would be taken for a wrapper. Inside a wrapper nothing follows yet, and no step
    // is remembered twice.
    let mut said_of_it = None;
    let (design, _) = Cx::of_cuts_again(diagonals.clone()).inside_wrapper(|cx| {
        let mut at = s.clone();
        for e in edits {
            let done = edit::run(&Edit::read(e, Side::Design, &mut Budget::default())?, &at, cx)?;
            said_of_it = said_of_it.take().or_else(|| done.told.told.first().cloned());
            at = done.state;
        }
        Ok(at.design().clone())
    })?;
    let (Some(before), Some(after)) = (mesh(s.design()), mesh(&design)) else { return Err(SohError::new("the form is gone")) };
    if Arc::ptr_eq(&before, &after) {
        return Err(SohError::new("it changes nothing"));
    }
    // What a net cut is painted by its areas, when all are done (build/body/cutters.rs `walls_dressed`).
    let mut painted = after.clone();
    let mut unpainted = None;
    for p in steps.iter().filter(|p| p.step.cutter.is_none() && p.op != SHELL) {
        let made = Made::of(p, before.faces())?;
        for x in &made {
            painted = repainted(&painted, x, p.walls.as_ref().unwrap_or(was), p.walls.is_some())?;
        }
        if p.walls.is_some() {
            unpainted = unpainted.or(without_a_wall(p, &made, &*p.walls_in(was)?, &painted)?);
        }
    }
    let design = if Arc::ptr_eq(&painted, &after) { design } else { replace_geometry(&design, part, &painted, &ReplaceGeometryOpts::default())?.0 };
    Ok(Again { state: s.with(design, s.companion().clone()), told: said_of_it, unpainted })
}

/// What the note says of the looks on the `walls` that a cut had, where it is now, that none of those it made in `now` wears.
fn without_a_wall(p: &Playing<'_>, made: &[Made], walls: &Mesh, now: &Mesh) -> Result<Option<String>, SohError> {
    let of = |m: &Mesh, f: u32| -> Vec<[Vec3; 3]> { m.shape.pos.view().tris_of(m.tris(f)).map(|t| t.map(|p| *p)).collect() };
    let area = |t: &[Vec3; 3]| length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / 2.0;
    let is_wall = |f: u32| Some(of(now, f)).is_some_and(|t| !t.is_empty() && made.iter().any(|x| x.has(0, &t)));
    let mut worn: HashMap<&[u8], bool> = (0..walls.faces()).map(|f| (walls.attr(f), false)).collect();
    for f in 0..now.faces() {
        if let Some(on) = worn.get_mut(now.attr(f)).filter(|on| !**on) {
            *on = is_wall(f);
        }
    }
    let gone: Vec<[Vec3; 3]> = (0..walls.faces()).filter(|f| !worn[walls.attr(*f)]).flat_map(|f| of(walls, f)).collect();
    let Some(most) = gone.iter().max_by(|a, b| area(a).total_cmp(&area(b))) else { return Ok(None) };
    let middle = scale(&add(&add(&most[0], &most[1]), &most[2]), 1.0 / 3.0);
    let sum: f64 = gone.iter().map(area).sum();
    Ok(Some(format!("{} is made again, but without the paint of {} sq ft of its walls near {}, as they aren't there any more.", said(p.op, &p.args)?, to_fixed(sum, 1), point_text(&middle))))
}

/// Why an edit was refused, without the names of the edit and the part in front, and without its end.
fn reason(message: &str) -> &str {
    let mut left = message;
    while let Some((head, rest)) = left.split_once(": ") {
        if !(head.starts_with("can't ") || head.starts_with("edit ") || head.starts_with("plates[")) {
            break;
        }
        left = rest;
    }
    left.trim_end_matches('.')
}

/// A step's name and place, to begin a sentence with.
fn said(op: &str, args: &[Value]) -> Result<String, SohError> {
    if op == SHELL {
        let thick = args.get(1).and_then(|o| field(o, "thickness")).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(0.0);
        return Ok(format!("The shell ({} ft)", to_fixed(thick, 2)));
    }
    let what = match op {
        CUT if name_of(args.get(2).and_then(|o| field(o, "mode"))) == CutOptionsMode::Union.name() => "The body joined on",
        CUT => "The cut",
        SLICE => "The slice",
        _ => "The plate",
    };
    Ok(format!("{what} at {}", point_text(&middle(op, args)?)))
}

// ------------------------------------------------------------------ their paint

/// Which faces of the form a step made, and the way they went.
struct Made {
    by: MadeBy,
    way: Mat4,
}

enum MadeBy {
    /// Those that lie on this cutter.
    Cutter(Vec<[Vec3; 3]>),
    /// The cap on this plane.
    Cap(Plane),
    /// Those after the first so many, inside of this box. A form that was made whole again across its plane has its faces in another order.
    Plate { after: u32, lo: Vec3, hi: Vec3 },
}

impl Made {
    /// `faces`: how many the form had before the step.
    fn of(p: &Playing<'_>, faces: u32) -> Result<Vec<Made>, SohError> {
        let by = |args: &[Value]| -> Result<MadeBy, SohError> {
            Ok(match p.op {
                CUT => {
                    let (at, rings) = solid_parts(&args[1]);
                    let corner = |v: &Value| if let Value::Num(n) = v { at.get(*n as usize).copied() } else { None };
                    let mut tris = vec![];
                    for r in rings {
                        let ring: Vec<Vec3> = list(Some(r)).iter().filter_map(corner).collect();
                        tris.extend((2..ring.len()).map(|k| [ring[0], ring[k - 1], ring[k]]));
                    }
                    MadeBy::Cutter(tris)
                }
                SLICE => MadeBy::Cap(Plane::from_value(&args[1], SLICE)?),
                _ => {
                    let mut all: Vec<Vec3> = vec![];
                    let mut thick = 0.0_f64;
                    for v in list(args.get(1)) {
                        let spec = PlateSpec::from_value(v, PLATES)?;
                        thick = thick.max(spec.lift).max(spec.sink.unwrap_or(spec.lift));
                        all.extend(plate_points(v)?);
                    }
                    let b = box_of(&all).ok_or_else(|| SohError::new("a plate without an outline"))?;
                    // The skin under it may curve away from its frame by as much as it is wide.
                    let grow = thick + 0.5 * length(&sub(&b.max, &b.min));
                    MadeBy::Plate { after: if p.mirror.is_some() { 0 } else { faces }, lo: b.min.map(|x| x - grow), hi: b.max.map(|x| x + grow) }
                }
            })
        };
        let mut out = vec![Made { by: by(&p.args)?, way: p.way }];
        if let Some(m) = &p.mirror {
            // The other half: the same across the plane, which went from where it was to where it is.
            let (there, here) = (reflection(&m.was), reflection(&m.now));
            out.push(Made { by: by(&moved(p.op, &p.args, &here)?)?, way: multiply(&here, &multiply(&p.way, &there)) });
        }
        Ok(out)
    }

    fn has(&self, f: u32, tris: &[[Vec3; 3]]) -> bool {
        let mid = |t: &[Vec3; 3]| scale(&add(&add(&t[0], &t[1]), &t[2]), 1.0 / 3.0);
        match &self.by {
            MadeBy::Cutter(l) => tris.iter().all(|t| {
                let at = mid(t);
                l.iter().any(|c| length(&sub(&at, &closest_on_tri(&at, c))) < SAME_PLACE_FT && along(t, c).abs() > 0.999)
            }),
            MadeBy::Cap(p) => {
                let n = unit_div_hypot(&p.normal);
                tris.iter().flatten().all(|q| dot(&sub(q, &p.point), &n).abs() < SAME_PLACE_FT)
            }
            MadeBy::Plate { after, lo, hi } => f >= *after && tris.iter().flatten().all(|q| (0..3).all(|k| q[k] >= lo[k] && q[k] <= hi[k])),
        }
    }
}

/// How far two triangles face one way: 1 the same, -1 against each other, 0 for one without an area.
fn along(a: &[Vec3; 3], b: &[Vec3; 3]) -> f64 {
    let n = |t: &[Vec3; 3]| cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
    let (a, b) = (n(a), n(b));
    let l = length(&a) * length(&b);
    if l > 0.0 { dot(&a, &b) / l } else { 0.0 }
}

/// The form's faces `now` with those that `made` tells of in the paint of the faces that were at the same place before (`was`): the walls of a pocket the user
/// painted stay as they were, in their light too where they had that. A wall of a cut that wasn't there takes the look of the nearest one of that cut; what else has no
/// counterpart keeps what the step gave it. `kept`: `was` has the walls that this very cut kept, and nothing else.
fn repainted(now: &Arc<Mesh>, made: &Made, was: &Arc<Mesh>, kept: bool) -> Result<Arc<Mesh>, SohError> {
    let tris = |m: &Mesh, f: u32| -> Vec<[Vec3; 3]> { m.shape.pos.view().tris_of(m.tris(f)).map(|t| t.map(|p| *p)).collect() };
    let faces: HashMap<u32, Vec<[Vec3; 3]>> = (0..now.faces()).map(|f| (f, tris(now, f))).filter(|(f, t)| !t.is_empty() && made.has(*f, t)).collect();
    // The old faces round where these were.
    let back = invert_affine(&made.way)?;
    let there: Vec<Vec3> = faces.values().flatten().flatten().map(|p| apply_point(&back, p)).collect();
    let Some(b) = box_of(&there) else { return Ok(now.clone()) };
    let close = |f: &u32| box_of(was.shape.pos.view().iter_of(was.corners(*f))).is_some_and(|x| (0..3).all(|k| x.min[k] <= b.max[k] + SAME_PLACE_FT && x.max[k] >= b.min[k] - SAME_PLACE_FT));
    let mut old = MeshBuilder::new(0, 0);
    (0..was.faces()).filter(close).for_each(|f| {
        old.copy_face(was, f);
    });
    let old = transform_faces(&old.finish(None), &made.way)?;
    let worn: Vec<(u32, u32, [Vec3; 3])> = (0..old.faces())
        .flat_map(|f| old.tris(f).map(move |t| (f, t)))
        .map(|(f, t)| (f, t, old.shape.pos.view().tri(t).map(|p| *p)))
        .filter(|(_, _, t)| length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) > 1e-7)
        .collect();
    let off = |p: &Vec3, t: &[Vec3; 3]| length(&sub(p, &closest_on_tri(p, t)));
    let one_way = |a: &[Vec3; 3], b: &[Vec3; 3]| along(a, b) > 0.999;
    // Those that the same cut had, for a wall that wasn't there. Few changes have any.
    let walls = std::cell::OnceCell::new();
    let nearest = |at: &Vec3, t: &[Vec3; 3]| {
        let on = walls.get_or_init(|| {
            let is = matches!(made.by, MadeBy::Cutter(_));
            let faces: Vec<bool> = (0..old.faces()).map(|f| kept || (is && made.has(f, &tris(&old, f)))).collect();
            (0..worn.len()).filter(|i| faces[worn[*i].0 as usize]).collect::<Vec<usize>>()
        });
        // On the same flat side of the cutter first.
        let flat = |i: usize| one_way(&worn[i].2, t) && dot(&sub(at, &worn[i].2[0]), &unit_div_hypot(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])))).abs() < SAME_PLACE_FT;
        on.iter().map(|i| ((!flat(*i), off(at, &worn[*i].2)), *i)).min_by(|a, b| a.0 .0.cmp(&b.0 .0).then(a.0 .1.total_cmp(&b.0 .1))).map(|x| x.1)
    };
    let (pos, nrm) = (now.shape.pos.view(), now.nrm.view());
    let wear = Wear::of(&old, worn.iter().map(|x| x.1).collect());
    let mut out = MeshBuilder::new(now.corners_len() / 3, now.faces() as usize);
    let mut any = false;
    for f in 0..now.faces() {
        // The old triangle that each of its own was at. Where one was nowhere the whole face goes by one.
        let own = faces.get(&f).and_then(|t| {
            let there = |at: &Vec3, t: &[Vec3; 3]| worn.iter().position(|x| one_way(&x.2, t) && off(at, &x.2) < SAME_PLACE_FT);
            let each: Option<Vec<usize>> = t.iter().map(|t| there(&middle_of(t), t)).collect();
            each.map(|each| wear.settled(t.as_flattened(), each)).or_else(|| {
                let at = middle_of(t.as_flattened());
                there(&at, &t[0]).or_else(|| nearest(&at, &t[0])).map(|i| vec![i; t.len()])
            }).map(|each| (each, &t[0]))
        });
        let Some((from, side)) = own else {
            out.copy_face(now, f);
            continue;
        };
        any = true;
        let start = now.corners(f).start;
        put_dressed(&mut out, now, f, &old, &from.iter().map(|i| worn[*i].1).collect::<Vec<_>>(), |n| {
            let (c, i) = (start + n as u32, from[n / 3]);
            let p = pos.at(c);
            // The texture goes on past the edge of the old wall; what a corner carries doesn't, and neither does the light.
            let uv = |i: usize| bary_corner(&wear.corners(i), &weights(&worn[i].2, p)).uv;
            let k = wear.reader(i, p, uv);
            let extra = bary_corner(&wear.corners(k), &weights(&worn[k].2, &closest_on_tri(p, &worn[k].2))).extra;
            let on = |i: &usize| one_way(&worn[*i].2, side) && off(p, &worn[*i].2) < SAME_PLACE_FT;
            let lit = Some(i).filter(|i| on(i)).or_else(|| (0..worn.len()).find(|i| on(i)));
            let light = lit.map(|i| bary_corner(&wear.corners(i), &weights(&worn[i].2, p)).normal).filter(|n| dot(n, nrm.at(c)) > 0.0);
            Corner { pos: *p, uv: uv(k), normal: light.unwrap_or(*nrm.at(c)), extra }
        });
    }
    Ok(if any { out.finish(Some(now)) } else { now.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::body::shapes::shape_body;
    use crate::build::hull::forms::{form_state, FormState};
    use crate::build::hull::kernel::{check_closed_solid, signed_volume};
    use crate::companion::drawings::drawing_of;
    use crate::companion::empty_companion;
    use crate::format::design::DesignType;
    use crate::format::new_design::new_design;
    use crate::format::view::object;
    use crate::model::edit::{self, Budget, Cx, Edit, State};
    use crate::model::mat4::scaling;
    use crate::model::op_table::Side;

    fn run_edit(s: &State, op: &str, args: Vec<Value>) -> State {
        let edit = Edit::read(object([("op", text(op)), ("args", Value::List(args))]), Side::Design, &mut Budget::default()).unwrap();
        let mut cx = Cx::default();
        edit::run(&edit, s, &mut cx).unwrap().state
    }

    fn open_box_form(half_w: f64, h: f64) -> Value {
        let corners = vec![text("c1"), text("c2"), text("c3"), text("c4")];
        let sec = |id: &str, z: f64| {
            object([
                ("id", text(id)),
                ("at", Value::Num(z)),
                ("places", Value::List(vec![nums(&[-half_w, -half_w, z]), nums(&[half_w, -half_w, z]), nums(&[half_w, half_w, z]), nums(&[-half_w, half_w, z])])),
                ("radii", Value::List(vec![Value::Num(0.0); 4])),
            ])
        };
        object([
            ("axis", text("z")),
            ("frame", nums(&identity())),
            ("corners", Value::List(corners)),
            ("half", Value::Bool(false)),
            ("sections", Value::List(vec![sec("s1", 0.0), sec("s2", h)])),
            ("smooth", Value::Bool(false)),
            ("ends", text("none")),
        ])
    }

    fn empty_state() -> State {
        State::new(new_design(DesignType::Spacecraft, None).unwrap(), empty_companion())
    }

    #[test]
    fn shell_step_recorded_and_replayed_on_form() {
        let s = empty_state();
        let s = run_edit(&s, "addForm", vec![open_box_form(2.0, 4.0)]);
        let part = s.design().parts.get(0).unwrap().id;
        let s = run_edit(&s, "shellPart", vec![Value::Num(f64::from(part.0)), object([("thickness", Value::Num(0.4)), ("side", text("in"))])]);

        let d = drawing_of(s.companion(), part).unwrap();
        let Drawing::Form(f) = &*d.drawing else { panic!("expected Form") };
        assert_eq!(f.steps.len(), 1);
        assert_eq!(f.steps[0].op, SHELL);
        assert_eq!(form_state(s.design(), s.companion(), part).unwrap(), Some(FormState::Drawn));

        // Edit outer section width and verify the shell replays cleanly as a watertight solid.
        let grown = open_box_form(3.0, 5.0);
        let s = run_edit(&s, "setForm", vec![Value::Num(f64::from(part.0)), grown]);
        let m = own_mesh(s.design().parts.held(part).unwrap()).unwrap();
        check_closed_solid("test", m, "shelled form").unwrap();
        assert!(signed_volume(m) > 0.0);
        // Inner wall should be inset by 0.4 ft from ±3.0 -> inner faces at ±2.6.
        let xs: Vec<f64> = m.shape.pos.view().iter().map(|p| p[0].abs()).collect();
        assert!(xs.iter().any(|x| (*x - 3.0).abs() < 1e-4));
        assert!(xs.iter().any(|x| (*x - 2.6).abs() < 1e-4));
        assert_eq!(form_state(s.design(), s.companion(), part).unwrap(), Some(FormState::Drawn));
    }

    #[test]
    fn shell_step_scales_thickness_with_frame() {
        let s = empty_state();
        let s = run_edit(&s, "addForm", vec![open_box_form(2.0, 4.0)]);
        let part = s.design().parts.get(0).unwrap().id;
        let s = run_edit(&s, "shellPart", vec![Value::Num(f64::from(part.0)), object([("thickness", Value::Num(0.4)), ("side", text("in"))])]);
        // Scale the form by 2x. Frame scale becomes 2.0, so replayed thickness must become 0.8 ft.
        let s = run_edit(&s, "transformParts", vec![Value::List(vec![Value::Num(f64::from(part.0))]), nums(&scaling(&[2.0, 2.0, 2.0]))]);
        assert_eq!(form_state(s.design(), s.companion(), part).unwrap(), Some(FormState::Drawn));

        // Rebuild via redraw (forces full replay from FormDrawing.steps with frame scale 2.0).
        let s = run_edit(&s, "redraw", vec![Value::Num(f64::from(part.0))]);
        let m = own_mesh(s.design().parts.held(part).unwrap()).unwrap();
        check_closed_solid("test", m, "scaled shelled form").unwrap();
        let xs: Vec<f64> = m.shape.pos.view().iter().map(|p| p[0].abs()).collect();
        // Outer width is 4.0, inner wall should be at 4.0 - 0.8 = 3.2.
        assert!(xs.iter().any(|x| (*x - 4.0).abs() < 1e-4), "missing outer face at 4.0");
        assert!(xs.iter().any(|x| (*x - 3.2).abs() < 1e-4), "missing inner face at 3.2 (expected 2x thickness 0.8)");
    }

    #[test]
    fn shell_step_body_still_loses_lines() {
        let mut b = shape_body("box", &[nums(&[-2.0, -2.0, 0.0]), nums(&[2.0, 2.0, 4.0])]).unwrap();
        // Remove top and bottom areas (first two in box_rings) so the box net is an open tube that shellPart accepts.
        b.areas.drain(0..2);
        assert_eq!(b.areas.len(), 4);
        let val = crate::companion::drawings::write_drawing(&Drawing::Body(b));
        let s = empty_state();
        let s = run_edit(&s, "addBody", vec![val]);
        let part = s.design().parts.get(0).unwrap().id;
        assert!(drawing_of(s.companion(), part).is_some());

        let s = run_edit(&s, "shellPart", vec![Value::Num(f64::from(part.0)), object([("thickness", Value::Num(0.25)), ("side", text("in"))])]);
        assert!(drawing_of(s.companion(), part).is_none(), "BodyDrawing must still be dropped by LOSE_LINES on shellPart");
    }

    #[test]
    fn shell_step_not_recorded_on_body_directly() {
        let mut b = shape_body("box", &[nums(&[-2.0, -2.0, 0.0]), nums(&[2.0, 2.0, 4.0])]).unwrap();
        b.areas.drain(0..2);
        let val = crate::companion::drawings::write_drawing(&Drawing::Body(b));
        let s = empty_state();
        let s = run_edit(&s, "addBody", vec![val]);
        let part = s.design().parts.get(0).unwrap().id;
        let given = Arc::new(edit_of(SHELL, vec![Value::Num(f64::from(part.0)), object([("thickness", Value::Num(0.25))])]));
        let after = remember(s.companion().clone(), &s, s.design(), &given).unwrap();
        let Drawing::Body(b_after) = &*drawing_of(&after, part).unwrap().drawing else { panic!("expected Body") };
        assert!(b_after.steps.is_empty(), "remember must never append shellPart to BodyDrawing");
    }
}
