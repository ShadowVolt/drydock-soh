// SPDX-License-Identifier: MIT
//! Bodies made, picked on and changed in place, with what stands on them (the pattern is build/hull/forms.rs, which does it for forms).
//!
//! - **A part with a net** is one whose drawing is a body and which still is as its net has it. One that was changed elsewhere since counts as a part without a
//!   net (`body_here`), until the user keeps it as it is (`setBody` with `fromFaces`) or goes back to the net (`redraw`).
//! - **What a tool changed** comes as `Changed`, and `remade` puts it into the ship: the holes of doors and windows closed before and cut again after, the steps
//!   played again, the ways of all places told (`HullMotion::Moved`), paint and texture by area, the record written. An area whose lines, points and inner points
//!   are as they were keeps its stored faces bit for bit.
//! - **By hand** is no mark: the body is made again and the surfaces compared, within 0.005 ft. How they are parted into triangles doesn't count.
//! - **The rules change** by which a net is made into faces. One that they make otherwise today, but which has the print of its faces still (print.rs), was changed by nobody: it
//!   stays as it looks, and its next change makes it by today's rules. Nothing has to be done when a rule changes.

use super::curve::{curve, is_straight};
use super::cutters::Cuts;
use super::draft::{held, point_in, Draft};
use super::drape::lines_draped;
use super::folds::folds;
use super::lies::{corner_order, middle_of, one_surface, Lies, SAME_FT};
use super::looks::{as_they_were, dressed, Look, Taken, Worn};
use super::net::{mirrored, pair, placed, unplaced, Net, OnLine, Picked};
use super::patch::{AreaKind, Side, Surfaces};
use super::skin::{short_way, skin, Skin};
use super::print::{print, same as same_print};
pub(crate) use super::print::{form_print, has_form_print};
use super::ways::{creased, settle_new};
use super::went::{filled, still_known, Changed, Moves, Older, Piece, Ways, Went};
use crate::build::fresh_look::{all_plain, on_hull_material};
use crate::build::hull::bodies::stood_on;
use crate::build::hull::both_sides::{done_of, edit, made_of, put_on_both_sides};
use crate::build::hull::edits::{check_grown, HullPartOptionsType};
use crate::build::hull::elements::MeshElements;
use crate::build::hull::forms::{left_out, like, tris, FormState};
use crate::build::hull::fold::{fitted_plane, FACE_FLAT_FT};
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::to_mesh;
use crate::build::hull::select::{resolve_faces, EdgeRef, FaceSelector};
use crate::build::hull::steps::{not_made, play_on, waits_over, Owner};
use crate::build::hull::wear::Wear;
use crate::build::hull::symmetry::{checked, SymmetrySpec};
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::build::tiles_kept::tiled_faces;
use crate::companion::body::{BodyDrawing, BodyLine, BodyPrimitive, BodyStep, PrimitiveKind, Print};
use crate::companion::drawings::{drawing_of, with_drawing, with_stands_on, write_drawing, Drawing, StandsOn};
use crate::companion::surface_sheets::{move_sheets, SheetMove};
use crate::companion::types::{Extra, LiveSymmetry};
use crate::companion::{Axis, Companion, CompanionKey, Space, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::view::{object, text};
use crate::geometry::rasterise::{fuzzy_eq, part_faces, FUZZ};
use crate::given::TypeOrName;
use crate::interior::body_room::{body_in_ship, remade_room, room_of_net};
use crate::interior::cuts::{whole_of, with_walls_whole_then};
use crate::interior::given::bag;
use crate::interior::kept::{Kept, MeshKept};
use crate::js::jsmath::sin;
use crate::mesh::Mesh;
use crate::model::args::FromValue;
use crate::model::change::{merge_changes, ChangeEvent};
use crate::model::commands::{add_part, replace_geometry, ReplaceGeometryOpts};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::hull_motion::HullMotion;
use crate::model::mat4::{apply_point, identity, invert_affine, multiply, rotation, Mat4};
use crate::planned::Makers;
use crate::vec3::{add, add_scaled, distance, distance2_to_segment, dot, length, lerp, newell, scale, sub, unit_recip_or_zero as unit, Vec2, Vec3};
use crate::wire::Value;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("addBody", |a, _| {
        let v0 = a.value(0)?.unwrap_or(Value::Null);
        let v1 = a.value(1)?;
        let (shape, opts_val) = read_add_body_args(&v0, v1.as_ref())?;
        let opts: NewBodyOpts = match opts_val {
            Some(v) => NewBodyOpts::from_value(&v, "addBody: opts")?,
            None => NewBodyOpts::default(),
        };
        Ok(Arc::new(AddBody { shape, opts }))
    });
    makers.own("setPrimitive", |a, _| {
        Ok(Arc::new(SetPrimitive {
            part: a.id(0)?,
            primitive: a.typed(1, "setPrimitive: primitive")?,
        }))
    });
}

/// The rotation that maps local +Z onto `axis` (right-handed, matches add-shapes.ts `turnTo`).
pub(crate) fn turn_to_axis(axis: Axis) -> Mat4 {
    match axis {
        Axis::X => rotation(&[0.0, 1.0, 0.0], 90.0).unwrap(),
        Axis::Y => rotation(&[1.0, 0.0, 0.0], -90.0).unwrap(),
        Axis::Z => identity(),
    }
}

/// Canonicalizes a `BodyPrimitive` so only fields meaningful to its kind are kept.
fn canonical_primitive(p: &BodyPrimitive, default_axis: Axis) -> BodyPrimitive {
    let empty = BodyPrimitive {
        kind: p.kind,
        size_ft: None,
        radius_ft: None,
        height_ft: None,
        ring_radius_ft: None,
        tube_radius_ft: None,
        sides: None,
        axis: None,
        slope: None,
    };
    let axis = Some(p.axis.unwrap_or(default_axis));
    match p.kind {
        PrimitiveKind::Box => BodyPrimitive { size_ft: p.size_ft, ..empty },
        PrimitiveKind::Wedge => BodyPrimitive { size_ft: p.size_ft, axis, slope: p.slope, ..empty },
        PrimitiveKind::Cylinder | PrimitiveKind::Cone | PrimitiveKind::Capsule => {
            BodyPrimitive { radius_ft: p.radius_ft, height_ft: p.height_ft, sides: p.sides, axis, ..empty }
        }
        PrimitiveKind::Sphere => BodyPrimitive { radius_ft: p.radius_ft, sides: p.sides, axis, ..empty },
        PrimitiveKind::Torus => {
            BodyPrimitive { ring_radius_ft: p.ring_radius_ft, tube_radius_ft: p.tube_radius_ft, sides: p.sides, axis, ..empty }
        }
    }
}

/// Builds a centered-at-origin `BodyDrawing` net (about local +Z) from a `BodyPrimitive`.
pub fn build_primitive_body(prim: &BodyPrimitive) -> Result<BodyDrawing, SohError> {
    let p_val = |v: Vec3| Value::List(v.into_iter().map(Value::Num).collect());
    let opt_sides = |s: Option<u32>| s.map_or(Value::Null, |n| Value::Num(f64::from(n)));
    let need = |v: Option<f64>, name: &str| v.ok_or_else(|| SohError::new(format!("{} needs {name}", prim.kind.name())));
    let (kind, args): (&str, Vec<Value>) = match prim.kind {
        PrimitiveKind::Box => {
            let s = prim.size_ft.ok_or_else(|| SohError::new("box needs sizeFt"))?;
            ("box", vec![p_val([-s[0] / 2.0, -s[1] / 2.0, -s[2] / 2.0]), p_val([s[0] / 2.0, s[1] / 2.0, s[2] / 2.0])])
        }
        PrimitiveKind::Wedge => {
            let s = prim.size_ft.ok_or_else(|| SohError::new("wedge needs sizeFt"))?;
            let slope = prim.slope.ok_or_else(|| SohError::new("wedge needs slope ('x+', 'x-', 'y+', or 'y-')"))?;
            ("wedge", vec![p_val([-s[0] / 2.0, -s[1] / 2.0, -s[2] / 2.0]), p_val([s[0] / 2.0, s[1] / 2.0, s[2] / 2.0]), Value::Str(slope.name().to_owned())])
        }
        PrimitiveKind::Cylinder | PrimitiveKind::Cone | PrimitiveKind::Capsule => {
            let r = need(prim.radius_ft, "radiusFt")?;
            let h = need(prim.height_ft, "heightFt")?;
            let k = match prim.kind {
                PrimitiveKind::Cylinder => "cylinder",
                PrimitiveKind::Cone => "cone",
                _ => "capsule",
            };
            (k, vec![p_val([0.0, 0.0, -h / 2.0]), Value::Num(r), Value::Num(h), opt_sides(prim.sides)])
        }
        PrimitiveKind::Sphere => {
            let r = need(prim.radius_ft, "radiusFt")?;
            ("sphere", vec![p_val([0.0, 0.0, 0.0]), Value::Num(r), opt_sides(prim.sides)])
        }
        PrimitiveKind::Torus => {
            let big_r = need(prim.ring_radius_ft, "ringRadiusFt")?;
            let r = need(prim.tube_radius_ft, "tubeRadiusFt")?;
            ("torus", vec![p_val([0.0, 0.0, 0.0]), Value::Num(big_r), Value::Num(r), opt_sides(prim.sides)])
        }
    };
    let mut b = super::shapes::shape_body(kind, &args)?;
    b.primitive = Some(canonical_primitive(prim, Axis::Z));
    Ok(b)
}

/// Parses `addBody(shape, opts?)`, accepting a `{ primitive, frame? }` shorthand on either `shape` or `opts`.
fn read_add_body_args(v0: &Value, v1: Option<&Value>) -> Result<(BodyDrawing, Option<Value>), SohError> {
    let mut opts_out = v1.filter(|v| !matches!(v, Value::Undef | Value::Null)).cloned();
    // Shorthand in arg 0: { primitive, frame? } without raw net fields.
    if let Value::Obj(m) = v0 {
        if m.get("points").is_none() {
            if let Some(pv) = m.get("primitive") {
                let prim = crate::companion::body::read_primitive(pv, "addBody: primitive")?;
                let mut b = build_primitive_body(&prim)?;
                if let Some(fv) = m.get("frame") {
                    let frame = Mat4::from_value(fv, "addBody: frame")?;
                    crate::model::commands::check_matrix(&frame)?;
                    b.frame = frame;
                } else if let Some(axis) = prim.axis.filter(|_| prim.kind != PrimitiveKind::Box) {
                    b.frame = turn_to_axis(axis);
                }
                return Ok((b, opts_out));
            }
        }
    }
    // Shorthand in arg 1: opts.primitive when raw net is omitted.
    if matches!(v0, Value::Null | Value::Undef) {
        if let Some(Value::Obj(m1)) = v1 {
            if let Some(pv) = m1.get("primitive") {
                let prim = crate::companion::body::read_primitive(pv, "addBody: primitive")?;
                let mut b = build_primitive_body(&prim)?;
                if let Some(axis) = prim.axis.filter(|_| prim.kind != PrimitiveKind::Box) {
                    b.frame = turn_to_axis(axis);
                }
                let mut rest = crate::js::json::Map::new();
                for (k, v) in m1.iter().filter(|(k, _)| *k != "primitive") {
                    rest.insert_key(k.clone(), v.clone());
                }
                opts_out = Some(Value::Obj(rest));
                return Ok((b, opts_out));
            }
        }
    }
    // A shape named the short way, or anything else that is no net: said with the form that works.
    if let Value::Obj(m) = v0 {
        if m.get("points").is_none() {
            return Err(SohError::new(
                "addBody: shape is a ready-made shape, { primitive: { kind: 'box', sizeFt: [20, 40, 10] }, frame? } (kinds: box, wedge, cylinder, cone, sphere, capsule, torus), or a net { points, lines, areas }",
            ));
        }
    }
    Ok((BodyDrawing::from_value(v0, "addBody: shape")?, opts_out))
}

/// Rebuilds a parametric primitive's `BodyDrawing` net in place, preserving its frame and steps.
#[derive(Clone)]
pub struct SetPrimitive {
    pub part: PartId,
    pub primitive: BodyPrimitive,
}

impl Op for SetPrimitive {
    fn label(&self) -> String {
        "Set primitive".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let part = self.part;
        let what = format!("can't set primitive on part {part}");
        let err = |e: SohError| SohError { message: format!("{what}: {}", e.message), ..e };
        let Some(old_of) = drawing_of(before.companion(), part) else {
            return Err(SohError::new(format!("{what}: it is not a parametric primitive")));
        };
        let Some(old) = old_of.body() else {
            return Err(SohError::new(format!("{what}: it is not a parametric primitive")));
        };
        let Some(old_prim) = old.primitive.clone() else {
            return Err(SohError::new(format!("{what}: it is not a parametric primitive")));
        };
        let old_axis = old_prim.axis.unwrap_or(Axis::Z);
        let new_axis = if self.primitive.kind == PrimitiveKind::Box { Axis::Z } else { self.primitive.axis.unwrap_or(old_axis) };
        let prim = canonical_primitive(&self.primitive, new_axis);
        let new_frame = if self.primitive.kind == PrimitiveKind::Box || old_axis == new_axis {
            old.frame
        } else {
            let rel = multiply(&turn_to_axis(new_axis), &invert_affine(&turn_to_axis(old_axis)).map_err(err)?);
            multiply(&old.frame, &rel)
        };
        let mut new_body = build_primitive_body(&prim).map_err(err)?;
        new_body.frame = new_frame;
        new_body.steps = old.steps.clone();
        new_body.primitive = Some(prim);
        let here_old = placed(&old).map_err(err)?;
        let here_new = placed(&new_body).map_err(err)?;
        let was_skin = skin(&here_old).map_err(err)?.faces;
        let now_skin = skin(&here_new).map_err(err)?.faces;
        let old_frame = old.frame;
        let shape = Arc::new(new_body);
        let record = move |c: Arc<Companion>, steps: Vec<BodyStep>| -> Result<Arc<Companion>, SohError> {
            let of = drawing_of(&c, part);
            let (holder, frame) = match &of {
                Some(x) if x.part != part => (x.part, match &*x.drawing {
                    Drawing::Body(b) if shape.frame == old_frame => b.frame,
                    _ => multiply(&invert_affine(&x.matrix)?, &shape.frame),
                }),
                _ => (part, shape.frame),
            };
            with_drawing(&c, holder, Some(Drawing::Body(BodyDrawing { frame, steps, print: Print::Made, shaped: None, ..(*shape).clone() })))
        };
        let tool_shape = new_body_clone(&old_frame, &new_frame, &old.steps, &now_skin, &was_skin, part);
        let tool = |s: &State| -> Result<(Made<'static>, (Vec<BodyStep>, Vec<bool>)), SohError> {
            let d = s.design();
            let Some(whole) = d.parts.held(part).and_then(|p| part_faces(p)) else {
                return Err(SohError::new(format!("part {part} has no faces")));
            };
            let fresh = like(d, whole, &tool_shape.now_skin);
            check_grown(d, tris(whole), tris(&fresh), "", "the change").map_err(bare)?;
            let (design, told) = replace_geometry(d, part, &fresh, &ReplaceGeometryOpts::default())?;
            let owners = [
                Owner { frame: &tool_shape.old_frame, half: false, skin: &tool_shape.was_skin },
                Owner { frame: &tool_shape.new_frame, half: false, skin: &tool_shape.now_skin },
            ];
            let played = play_on(State::new(design, s.companion().clone()), part, whole, &[], &tool_shape.steps, owners)?;
            let told = left_out(told, part, played.notes);
            Ok((Made::new(played.state.design().clone(), told).moving(vec![HullMotion::Reseat { part, points: None }]), (played.steps, played.fits)))
        };
        let with_doors = record.clone();
        if let Some(made) = with_walls_whole_then(before, &[part], &tool, move |c, (steps, _)| with_doors(c, steps))? {
            return Ok(made);
        }
        let (made, (steps, fits)) = tool(before)?;
        Ok(made.recording(move |c, d| {
            let c = record(c, steps)?;
            keep_state(d, &c, part, fits);
            Ok(c)
        }))
    }
}

struct RebuildArgs<'a> {
    old_frame: &'a crate::model::mat4::Mat4,
    new_frame: &'a crate::model::mat4::Mat4,
    steps: &'a [BodyStep],
    now_skin: &'a Arc<Mesh>,
    was_skin: &'a Arc<Mesh>,
}

fn new_body_clone<'a>(
    old_frame: &'a crate::model::mat4::Mat4,
    new_frame: &'a crate::model::mat4::Mat4,
    steps: &'a [BodyStep],
    now_skin: &'a Arc<Mesh>,
    was_skin: &'a Arc<Mesh>,
    _part: PartId,
) -> RebuildArgs<'a> {
    RebuildArgs { old_frame, new_frame, steps, now_skin, was_skin }
}

// ------------------------------------------------------------------ made

bag! {
    #[derive(Default)]
    pub struct NewBodyOpts {
        may {
            /// The type of the new part, 'Hull' or 'Mesh'; a Hull when left out.
            ty: String = "type",
            group: String = "group",
            /// A linked mirrored copy across the ship's middle.
            both_sides: bool = "bothSides",
            /// One flat color and no texture (default for Hull parts); pass false for the hull material texture.
            flat_color: bool = "flatColor",
            /// Kept alike on both sides of the ship's middle from the start (its live symmetry, x = 0). Not with bothSides.
            alike: bool = "alike",
        }
    }
}

/// A new part from a net, which it keeps.
#[derive(Clone)]
pub struct AddBody {
    /// Without steps: a caller can't give any.
    pub shape: BodyDrawing,
    pub opts: NewBodyOpts,
}

fn no<T>(what: &str, why: impl std::fmt::Display) -> Result<T, SohError> {
    Err(SohError::new(format!("{what}: {why}. Nothing was changed.")))
}

impl Op for AddBody {
    fn label(&self) -> String {
        "New body".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        const WHAT: &str = "can't make a new body";
        let (d, o) = (before.design(), &self.opts);
        let ty = match o.ty.as_deref() {
            None => HullPartOptionsType::Hull,
            Some(t) => match HullPartOptionsType::from_name(t) {
                Some(t) => t,
                None => return no(WHAT, format!("its type is 'Hull' or 'Mesh', not \"{t}\"")),
            },
        };
        let (both, alike) = (o.both_sides == Some(true), o.alike == Some(true));
        if both && alike {
            return no(WHAT, "it is either one part whose halves are alike, or two that are each other's mirror image");
        }
        if both {
            let alone = object([("type", text(ty.name())), ("group", o.group.as_deref().map_or(Value::Undef, text)), ("flatColor", o.flat_color.map_or(Value::Undef, Value::Bool))]);
            let shape = write_drawing(&Drawing::Body(BodyDrawing { steps: vec![], ..self.shape.clone() }));
            let done = done_of(before, vec![edit("addBody", vec![shape, alone])])?;
            let Some(id) = done.told.ids.as_ref().and_then(|ids| ids.added.first().copied()) else { return no(WHAT, "it came out without a number") };
            return Ok(made_of(put_on_both_sides(done, id)?));
        }
        let what = |e: SohError| SohError { message: format!("{WHAT}: {}", e.message), ..e };
        let x = settled_whole(placed(&self.shape).map_err(what)?).map_err(what)?;
        let shape = BodyDrawing { steps: vec![], print: Print::Made, ..unplaced(x.to, &self.shape).map_err(what)? };
        let here = placed(&shape).map_err(what)?;
        let net = Net::of(&here).map_err(what)?;
        if alike {
            let middle = checked(&SymmetrySpec::default(), WHAT)?;
            let all = Picked { points: here.points.iter().map(|p| p.id).collect(), areas: here.areas.iter().map(|a| a.id).collect(), ..Picked::default() };
            let there = mirrored(&net, &all, &middle);
            if there.points.len() < all.points.len() || there.areas.len() < all.areas.len() {
                return no(WHAT, "its two halves can't be kept alike, as they aren't each other's mirror image across the ship's middle");
            }
        }
        let made = skin(&here).map_err(what)?.faces;
        let faces = match ty {
            _ if o.flat_color == Some(true) => all_plain(&made),
            HullPartOptionsType::Hull if o.flat_color == Some(false) => on_hull_material(d, &made),
            HullPartOptionsType::Hull => all_plain(&made),
            _ => made,
        };
        check_grown(d, 0.0, tris(&faces), WHAT, "the body")?;
        let notes = open_note(&net).into_iter().chain(x.notes);
        let part = new_part(d, &TypeOrName::Name(ty.name().into()), &PartGeometry::Faces { faces }, None, &NewPartOptions { group: o.group.clone(), operator: None })?;
        let (design, told) = add_part(d, &part)?;
        let id = told.ids.as_ref().and_then(|ids| ids.added.first().copied());
        Ok(Made::new(design, told.with_notes(notes)).recording(move |c, d| {
            let Some(id) = id else { return Ok(c) };
            let mut c = with_drawing(&c, id, Some(Drawing::Body(shape)))?;
            if alike {
                let mut all = (*c.symmetry).clone();
                all.insert(id, LiveSymmetry { axis: Axis::X, at: 0.0, keep_positive: true });
                c = Arc::new(Companion { symmetry: Arc::new(all), ..(*c).clone() });
            }
            keep_state(d, &c, id, vec![]);
            Ok(c)
        }))
    }
}

/// What the notes say of a body with an open rim.
fn open_note(net: &Net) -> Option<String> {
    is_open(net).then(|| "the body is open: cuts, slices and plates need a closed one".to_owned())
}

fn is_open(net: &Net) -> bool {
    net.body.lines.iter().any(|l| net.beside(l.id).len() < 2)
}

// ------------------------------------------------------------------ areas without four sides

/// So many times are the areas gone through for bent ones without four sides: for those with straight rims once, and the middle of one with a smooth rim has more corners than
/// four itself, once.
const MOST_ROUNDS: usize = 5;

/// A bent area without four sides parted into four-sided ones round a point in its middle; everything else as it was. Every change goes through it before it is
/// stored or drawn. It works on a placed body, as the tools do. `was`: the body before the tool, placed, for what the pieces were.
///
/// - **One whose rim is straight** folds between its own points instead (folds.rs), as a flat face of any other part does. One that never was flat and is straight across stays
///   as it is: so does the ridge between two areas that were joined.
/// - **One with corners** gets a line from the middle of each side to the point: as many areas as it had corners.
/// - **One whose rim runs round without them,** as the end of a cylinder that was bent, gets a ring inside it first, as no four-sided area could have a corner on that rim.
/// - **The point** lies where the middles of the sides and the corners say, exactly on it for a rim that lies on an even dome.
///
/// An area that bent before the tool as it does now, on the same points and lines, is left as it is: nobody touched it. Last, what lay flat over a soft line and is folded there
/// now has an edge (`ways::creased`).
pub fn settled(was: &BodyDrawing, x: Changed) -> Result<Changed, SohError> {
    let old = Net::of(was)?;
    let bent: HashSet<u32> = bent_ones(&old, None).into_iter().collect();
    let still = |net: &Net, id: u32| {
        let same_point = |p: &u32| old.point(*p) == net.point(*p);
        let same_line = |l: &u32| old.line_by(*l) == net.line_by(*l);
        bent.contains(&id) && old.area(id) == net.area(id) && net.area(id).is_some_and(|a| a.ring.iter().all(same_point)) && net.lines_of(id).iter().all(same_line)
    };
    let x = settled_but(&old, x, &still)?;
    Ok(Changed { to: creased(&old, x.to)?, ..x })
}

/// The same for a body that comes from elsewhere: all of its areas.
pub(super) fn settled_whole(b: BodyDrawing) -> Result<Changed, SohError> {
    settled_but(&Net::of(&b)?, Changed::plain(b.clone(), vec![]), &|_, _| false)
}

fn settled_but(was: &Net, x: Changed, still: &dyn Fn(&Net, u32) -> bool) -> Result<Changed, SohError> {
    let mut x = x;
    let (mut parted, mut folded) = (0, 0);
    for _ in 0..MOST_ROUNDS {
        let net = Net::of(&x.to)?;
        let bent: Vec<u32> = bent_ones(&net, Some(was)).into_iter().filter(|id| !still(&net, *id)).collect();
        if bent.is_empty() {
            break;
        }
        let folds = folds_of(was, &net, &bent);
        drop(net);
        if folds.is_empty() {
            parted += bent.len();
            x = round_middles(was.body, x, &bent)?;
        } else {
            folded += folds.len();
            x = folded_there(was, x, folds)?;
        }
    }
    if folded > 0 {
        x.notes.push(if folded == 1 { "a face that lost its plane was folded between its points".to_owned() } else { format!("{folded} faces that lost their planes were folded between their points") });
    }
    if parted > 0 {
        let what = if parted == 1 { "a face that bends and hasn't four sides was".to_owned() } else { format!("{parted} faces that bend and haven't four sides were") };
        x.notes.push(format!("{what} parted into four-sided ones round a point in the middle"));
    }
    Ok(x)
}

/// The areas without four sides that a patch can't be made of, and those with a straight rim one of whose sides turns: a patch that bends both ways would take that side for a
/// curve, and swell. Of those that are straight across only the ones that lay flat in `was`.
fn bent_ones(net: &Net, was: Option<&Net>) -> Vec<u32> {
    let (all, before) = (Surfaces::of(net), was.map(|w| Surfaces::of(w)));
    let lay = |a: u32| before.as_ref().zip(was).is_some_and(|(x, w)| w.area(a).is_some_and(|o| net.area(a).is_some_and(|n| n.ring == o.ring)) && x.kind(a) == AreaKind::Flat);
    let turns = |side: &Side| {
        let [a, b] = [0, 3].map(|k| net.out(&side.whole[k]));
        side.from.iter().skip(1).any(|p| distance2_to_segment(&net.at(*p), &a, &b).sqrt() > FACE_FLAT_FT)
    };
    let turns = |a: u32| straight_rim(net, a) && all.own(a).sides.iter().any(turns);
    let bent = |a: &u32| match all.kind(*a) {
        AreaKind::Flat => false,
        AreaKind::OneWay => turns(*a) && lay(*a),
        AreaKind::Smooth => net.corners(*a).len() != 4 || turns(*a),
    };
    net.body.areas.iter().map(|a| a.id).filter(bent).collect()
}

fn straight_rim(net: &Net, area: u32) -> bool {
    net.lines_of(area).iter().all(|l| net.line_by(*l).is_some_and(|l| l.straight))
}

/// The rings that those of some bent areas with straight rims fold into. `was`: the body before the tool, where one that is there still lay flat.
fn folds_of(was: &Net, now: &Net, bent: &[u32]) -> Vec<(u32, Vec<Vec<u32>>)> {
    let mut out: Vec<(u32, Vec<Vec<u32>>)> = vec![];
    // No line may get a third area.
    let mut lines: HashSet<[u32; 2]> = now.body.lines.iter().map(|l| pair(l.ends[0], l.ends[1])).collect();
    for area in bent.iter().filter(|a| straight_rim(now, **a)) {
        let Some(ring) = now.area(*area).map(|a| &a.ring) else { continue };
        let places: Vec<Vec3> = ring.iter().map(|p| now.at(*p)).collect();
        let before: Option<Vec<Vec3>> = was.area(*area).filter(|a| a.ring == *ring).map(|_| ring.iter().map(|p| was.at(*p)).collect());
        let Some(rings) = folds(before.as_deref(), &places, &|a, b| lines.contains(&pair(ring[a], ring[b]))) else { continue };
        let rings: Vec<Vec<u32>> = rings.iter().map(|r| r.iter().map(|k| ring[*k]).collect()).collect();
        lines.extend(rings.iter().flat_map(|r| (0..r.len()).map(|k| pair(r[k], r[(k + 1) % r.len()]))));
        out.push((*area, rings));
    }
    out
}

/// The body with those areas parted so, by straight lines that are hard where they are sharp enough.
fn folded_there(old: &Net, x: Changed, folds: Vec<(u32, Vec<Vec<u32>>)>) -> Result<Changed, SohError> {
    let net = Net::of(&x.to)?;
    let mut draft = Draft::of(&x.to);
    (draft.went, draft.notes) = (x.went, x.notes);
    let mut by_ring = HashSet::new();
    for (area, rings) in &folds {
        let was_of = origins(old, &net, &draft.went, *area);
        let built = draft.went.built.remove(area);
        draft.to.areas.retain(|a| a.id != *area);
        let new: Vec<u32> = rings.iter().map(|r| draft.area(r, built)).collect();
        by_ring.extend(new.iter().copied());
        for (old, numbers) in &was_of {
            pieces_told(&mut draft.went, *old, *area, &new, rings, numbers);
        }
    }
    let made: Vec<u32> = draft.to.lines.iter().map(|l| l.id).filter(|l| net.line_by(*l).is_none()).collect();
    made.iter().for_each(|l| draft.change_line(*l, |l| l.straight = true));
    let Changed { to, mut went, notes } = draft.done();
    let to = settle_new(to, &made)?;
    by_corners(&mut went, &Net::of(&to)?, &by_ring);
    Ok(Changed { to, went, notes })
}

/// Tells that the area `area`, itself or a piece of the old area `old`, became `new`, of these rings. `numbers`: those of their points in the old one.
fn pieces_told(went: &mut Went, old: u32, area: u32, new: &[u32], rings: &[Vec<u32>], numbers: &HashMap<u32, Vec2>) {
    let piece = |(id, r): (&u32, &Vec<u32>)| Some(Piece { new: *id, from: r.iter().map(|p| numbers.get(p).copied()).collect::<Option<_>>()? });
    let l = went.areas.entry(old).or_default();
    l.retain(|p| p.new != area);
    l.extend(new.iter().zip(rings).filter_map(piece));
}

/// Of a four-sided area only its corners are told, in their own order (`Piece::from`): so for those that were told by their rings.
fn by_corners(went: &mut Went, now: &Net, by_ring: &HashSet<u32>) {
    for p in went.areas.values_mut().flatten().filter(|p| by_ring.contains(&p.new)) {
        let (corners, Some(own)) = (now.corners(p.new), now.area(p.new)) else { continue };
        if corners.len() == 4 {
            p.from = corners.iter().filter_map(|c| own.ring.iter().position(|q| q == c)).map(|k| p.from[k]).collect();
        }
    }
}

/// The numbers of an area's ring in the areas it was a piece of before the tool: itself, if it was there, or those that the tool parted.
fn origins(was: &Net, now: &Net, went: &Went, area: u32) -> Vec<(u32, HashMap<u32, Vec2>)> {
    let Some(ring) = now.area(area).map(|a| &a.ring) else { return vec![] };
    let at = |p: u32| now.at(p);
    let told = went.areas.iter().flat_map(|(old, l)| l.iter().filter(|p| p.new == area).map(|p| (*old, p.from.clone())));
    let mut out: Vec<(u32, HashMap<u32, Vec2>)> = told
        .filter_map(|(old, from)| {
            let posts = if from.len() == ring.len() { ring.clone() } else { now.corners(area) };
            let known = posts.into_iter().zip(from).collect();
            Some((old, ring.iter().copied().zip(filled(ring, at, &known)?).collect()))
        })
        .collect();
    out.sort_by_key(|x| x.0);
    if out.is_empty() && !went.areas.contains_key(&area) && was.area(area).is_some() {
        out.extend(still_known(was, now, area).map(|l| (area, l)));
    }
    out
}

fn mean3(l: &[Vec3]) -> Vec3 {
    scale(&l.iter().fold([0.0; 3], |a, p| add(&a, p)), 1.0 / l.len().max(1) as f64)
}

pub(super) fn mean2(l: impl ExactSizeIterator<Item = Vec2>) -> Vec2 {
    let n = l.len().max(1) as f64;
    l.fold([0.0; 2], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n])
}

fn round_middles(was: &BodyDrawing, x: Changed, bent: &[u32]) -> Result<Changed, SohError> {
    let before = x.to.clone();
    let (net, old) = (Net::of(&before)?, Net::of(was)?);
    let mut draft = Draft::of(&before);
    (draft.went, draft.notes) = (x.went, x.notes);
    // A line between two of these areas gets one point in its middle, for both.
    let mut middles: HashMap<u32, u32> = HashMap::new();
    for area in bent {
        let (sides, all) = (net.sides(*area), net.corners(*area).len());
        for side in sides.iter().filter(|s| all >= 3 && s.len() == 1) {
            if !middles.contains_key(&side[0]) {
                let p = point_in(&net, &mut draft, OnLine { line: side[0], at: 0.5 })?;
                middles.insert(side[0], p);
            }
        }
    }
    let (mut free, mut by_ring, mut ruled) = (vec![], HashSet::new(), HashSet::new());
    for area in bent {
        let Some(own) = net.area(*area) else { continue };
        let was_of = origins(&old, &net, &draft.went, *area);
        let built = draft.went.built.remove(area);
        let ring = draft.to.areas.iter().find(|a| a.id == *area).map_or_else(|| own.ring.clone(), |a| a.ring.clone());
        let places: Vec<Vec3> = own.ring.iter().map(|p| net.at(*p)).collect();
        let straight = net.lines_of(*area).iter().all(|l| net.line_by(*l).is_some_and(|l| l.straight));
        let (corners, sides) = (net.corners(*area), net.sides(*area));
        // The new points, each with those of the ring that it is the mean of, for its numbers.
        let mut made: Vec<(u32, Vec<(u32, f64)>)> = middles.iter().map(|(l, p)| (*p, net.line_by(*l).map_or(vec![], |l| l.ends.map(|e| (e, 0.5)).to_vec()))).collect();
        let (mut rings, mut mine): (Vec<Vec<u32>>, Vec<u32>) = (vec![], vec![]);
        draft.to.areas.retain(|a| a.id != *area);
        let even: Vec<(u32, f64)> = own.ring.iter().map(|p| (*p, 1.0 / own.ring.len() as f64)).collect();
        if corners.len() >= 3 {
            // Of a side of several lines the point nearest to its middle.
            let middle_of = |side: &Vec<u32>, from: u32| match &side[..] {
                [line] => middles[line],
                _ => {
                    let shares = net.shares(side);
                    let k = (1..side.len()).min_by(|a, b| (shares[*a] - 0.5).abs().total_cmp(&(shares[*b] - 0.5).abs())).unwrap_or(1);
                    let first = own.ring.iter().position(|p| *p == from).unwrap_or(0);
                    own.ring[(first + k) % own.ring.len()]
                }
            };
            let mids: Vec<u32> = sides.iter().zip(&corners).map(|(s, c)| middle_of(s, *c)).collect();
            let at = |p: &u32| draft.to.points.iter().find(|x| x.id == *p).map_or([f64::NAN; 3], |x| x.at);
            // How far each side bows out from the straight way between its corners.
            let bows: Vec<Vec3> = (0..corners.len()).map(|k| {
                let (a, b) = (at(&corners[k]), at(&corners[(k + 1) % corners.len()]));
                let (off, along) = (sub(&at(&mids[k]), &a), unit(&sub(&b, &a)));
                add_scaled(&off, &along, -dot(&off, &along))
            }).collect();
            // On a dome z = -r²/2 the corners of an even polygon lie at r and the middles of its sides at r·cos(π/n), so its top is 1 / sin²(π/n) times as high as a bow.
            let high = 1.0 / sin(std::f64::consts::PI / corners.len().min(8) as f64).powi(2);
            let middle = draft.point(add_scaled(&mean3(&corners.iter().map(at).collect::<Vec<_>>()), &mean3(&bows), high));
            mine.push(middle);
            made.push((middle, even));
            let len = ring.len();
            let index = |p: u32| ring.iter().position(|q| *q == p).unwrap_or(0);
            for k in 0..corners.len() {
                let (from, to) = (index(mids[(k + corners.len() - 1) % corners.len()]), index(mids[k]));
                let corner = index(corners[k]);
                // From the corner on to the middle of the side after it, over the new point, and from the middle of the side before it back to the corner.
                let on = (0..=(to + len - corner) % len).map(|i| ring[(corner + i) % len]);
                let back = (0..(corner + len - from) % len).map(|i| ring[(from + i) % len]);
                rings.push(on.chain([middle]).chain(back).collect());
            }
        } else {
            let center = mean3(&places);
            let axis = unit(&newell(&places));
            let inner: Vec<u32> = own.ring.iter().zip(&places).map(|(p, at)| {
                let out = sub(at, &center);
                let far = length(&out);
                // How steep the skin is at the rim, from the areas beyond it: the way it faces is between theirs and this one's own.
                let beyond = net.areas_at(*p).into_iter().filter(|a| a != area).filter_map(|a| net.area(a)).map(|a| unit(&newell(&a.ring.iter().map(|q| net.at(*q)).collect::<Vec<_>>())));
                let hard = net.lines_of(*area).iter().any(|l| net.is_hard(*l));
                let n = unit(&add(&mean3(&beyond.collect::<Vec<_>>()), &axis));
                let steep = if hard || far <= 0.0 { 0.0 } else { (dot(&n, &out) / far / dot(&n, &axis).max(0.3)).clamp(-1.0, 1.0) };
                let q = draft.point(add_scaled(&lerp(&center, at, 0.5), &axis, steep * far * 0.375));
                let mut of: Vec<(u32, f64)> = even.iter().map(|(p, w)| (*p, w / 2.0)).collect();
                of.push((*p, 0.5));
                made.push((q, of));
                q
            }).collect();
            mine.extend(&inner);
            let index = |p: u32| ring.iter().position(|q| *q == p).unwrap_or(0);
            for k in 0..own.ring.len() {
                let j = (k + 1) % own.ring.len();
                let (from, to) = (index(own.ring[k]), index(own.ring[j]));
                let rim = (0..=(to + ring.len() - from) % ring.len()).map(|i| ring[(from + i) % ring.len()]);
                rings.push(rim.chain([inner[j], inner[k]]).collect());
            }
            rings.push(inner);
        }
        let new: Vec<u32> = rings.iter().map(|r| draft.area(r, built)).collect();
        if straight {
            // Its own lines are straight, and so are those that part it.
            let lines: Vec<u32> = draft.to.lines.iter().filter(|l| l.ends.iter().any(|p| mine.contains(p))).map(|l| l.id).collect();
            for l in lines {
                draft.change_line(l, |l| l.straight = true);
                ruled.insert(l);
            }
        }
        free.extend(mine);
        by_ring.extend(new.iter().copied());
        for (old, known) in &was_of {
            // What is new has the numbers of the points that it is the mean of.
            let mut numbers = known.clone();
            for (p, of) in &made {
                let own = of.iter().map(|(q, w)| known.get(q).map(|uv| [uv[0] * w, uv[1] * w])).collect::<Option<Vec<Vec2>>>();
                if let Some(l) = own {
                    numbers.insert(*p, l.iter().fold([0.0; 2], |a, x| [a[0] + x[0], a[1] + x[1]]));
                }
            }
            pieces_told(&mut draft.went, *old, *area, &new, &rings, &numbers);
        }
    }
    let Changed { to, mut went, notes } = draft.done();
    let to = held(&net, to, &free)?;
    // Between straight lines there is no curve to go round a bend with: it is an edge where it is sharp enough.
    let ruled: Vec<u32> = to.lines.iter().map(|l| l.id).filter(|l| ruled.contains(l)).collect();
    let to = if ruled.is_empty() { to } else { settle_new(to, &ruled)? };
    by_corners(&mut went, &Net::of(&to)?, &by_ring);
    Ok(Changed { to, went, notes })
}

// ------------------------------------------------------------------ the net of a part

/// Where a part's net is kept: with its drawing, or as the space of the room whose Room part it is (interior/body_room.rs).
#[derive(Clone, PartialEq, Debug)]
pub enum NetHome {
    Drawing,
    Room(Text),
}

/// None for a part without a net. A room's part that somebody changed by hand has none.
pub fn net_home(s: &State, part: PartId) -> Option<NetHome> {
    if drawing_of(s.companion(), part).is_some_and(|x| matches!(&*x.drawing, Drawing::Body(_))) {
        return Some(NetHome::Drawing);
    }
    room_of_net(s.companion(), part).map(|(k, _)| NetHome::Room(k.clone()))
}

/// The net of a part, as this part has it, a linked copy too. None for a part without one, and for one that was changed elsewhere since: today's tools work on
/// those, and by their faces.
pub fn body_here(before: &State, part: PartId) -> Option<BodyDrawing> {
    if let NetHome::Room(_) = net_home(before, part)? {
        let (_, r) = room_of_net(before.companion(), part)?;
        let Space::Body(b) = &r.seen else { return None };
        return Some(body_in_ship(r, b));
    }
    let b = drawing_of(before.companion(), part)?.body()?;
    (state_of(before.design(), before.companion(), part, &b)?.state == FormState::Drawn).then_some(b)
}

/// Whether a part is as its net has it, for `form_state` (build/hull/forms.rs), which asks this for bodies. None for a part without a net.
pub fn body_state(d: &Arc<Design>, c: &Arc<Companion>, part: PartId) -> Result<Option<FormState>, SohError> {
    let Some(b) = drawing_of(c, part).and_then(|x| x.body()) else { return Ok(None) };
    Ok(state_of(d, c, part, &b).map(|x| x.state))
}

/// How a body stands to its net.
pub(super) struct Standing {
    pub state: FormState,
    /// For each of its steps whether it fits.
    pub fits: Arc<[bool]>,
    /// Other rules than today's made its faces.
    pub older: bool,
}

/// `b`: the net of part `part`, as the part has it. None for a part without faces.
pub(super) fn state_of(d: &Arc<Design>, c: &Arc<Companion>, part: PartId, b: &BodyDrawing) -> Option<Standing> {
    let (state, fits) = by_the_rules(d, c, part, b)?;
    let older = state == FormState::ByHand && has_its_print(d, c, part, b);
    Some(Standing { state: if older { FormState::Drawn } else { state }, fits, older })
}

/// By the part's faces, the net and its print.
static PRINTS: MeshKept<bool> = MeshKept::new(2_000);

fn has_its_print(d: &Arc<Design>, c: &Arc<Companion>, part: PartId, b: &BodyDrawing) -> bool {
    let (Print::Of(was), Some(m)) = (&b.print, d.parts.held(part).and_then(|p| part_faces(p))) else { return false };
    let mut h = DefaultHasher::new();
    (print_of(b), was.map(f64::to_bits)).hash(&mut h);
    let has = || Ok(whole_of(&State::new(d.clone(), c.clone()), part)?.and_then(|m| print(b, &m)).is_some_and(|now| same_print(was, &now)));
    PRINTS.get_or(m, h.finish(), has).unwrap_or(false)
}

/// The companion with the prints of the bodies whose faces the step from `before` to `d` made or cut: the runner asks once a step, outside of wrappers, when all is where
/// it will be. One that something else in the step changed by its faces alone gets none.
pub fn printed(c: Arc<Companion>, before: &State, d: &Arc<Design>) -> Result<Arc<Companion>, SohError> {
    let Some(all) = &c.drawings else { return Ok(c) };
    let was_older = |id: PartId| {
        let b = drawing_of(before.companion(), id).and_then(|x| x.body());
        b.and_then(|b| state_of(before.design(), before.companion(), id, &b)).is_some_and(|x| x.older)
    };
    let mut out = c.clone();
    for (id, x) in all.parts.iter() {
        let Drawing::Body(b) = &**x else { continue };
        let known = match b.print {
            Print::None | Print::Of(_) => continue,
            Print::Cut => true,
            Print::Made => by_the_rules(d, &c, *id, b).is_some_and(|x| x.0 == FormState::Drawn) || was_older(*id),
        };
        let whole = if known { whole_of(&State::new(d.clone(), c.clone()), *id)? } else { None };
        let now = whole.and_then(|m| print(b, &m)).map_or(Print::None, Print::Of);
        out = with_drawing(&out, *id, Some(Drawing::Body(BodyDrawing { print: now, ..b.clone() })))?;
    }
    Ok(out)
}

/// So far may the faces of other rules be from those of today, as a share of the body's size. The rules keep a line within a thousandth of it (skin.rs).
const OLDER: f64 = 0.01;

/// How far off the areas of a body as it is in the ship its faces may lie, where other rules made them or somebody changed them.
fn reach_of(b: &BodyDrawing) -> f64 {
    let all: Vec<Vec3> = b.points.iter().map(|p| apply_point(&b.frame, &p.at)).collect();
    crate::vec3::box_of(&all).map_or(SAME_FT, |x| (OLDER * distance(&x.min, &x.max)).max(SAME_FT))
}

/// The same for part `part` as it stands: SAME_FT for one that today's rules made. `b`: its net, as the part has it.
pub(super) fn reach_in(d: &Arc<Design>, c: &Arc<Companion>, part: PartId, b: &BodyDrawing) -> f64 {
    let older = matches!(b.print, Print::Of(_)) && state_of(d, c, part, b).is_some_and(|x| x.older);
    if older { reach_of(b) } else { SAME_FT }
}

/// Whether today's rules make these faces of the net, and which of its steps fit.
type ByRules = (FormState, Arc<[bool]>);

/// By the part's faces and a number for the net. More bodies than a ship has.
static STATES: MeshKept<ByRules> = MeshKept::new(2_000);

fn by_the_rules(d: &Arc<Design>, c: &Arc<Companion>, part: PartId, b: &BodyDrawing) -> Option<ByRules> {
    let m = d.parts.held(part).and_then(|p| part_faces(p))?;
    let drawn = || -> Result<ByRules, SohError> {
        let s = State::new(d.clone(), c.clone());
        let whole = whole_of(&s, part)?.unwrap_or_else(|| m.clone());
        let own = skin(b)?.faces;
        if b.steps.is_empty() {
            let same = one_surface(&own, &whole);
            return Ok((if same { FormState::Drawn } else { FormState::ByHand }, Arc::new([])));
        }
        let (design, _) = replace_geometry(d, part, &own, &ReplaceGeometryOpts::default())?;
        let owner = Owner { frame: &b.frame, half: false, skin: &own };
        let played = play_on(State::new(design, c.clone()), part, &whole, &[], &b.steps, [owner, owner])?;
        let now = played.state.design().parts.held(part).and_then(|p| part_faces(p)).cloned().unwrap_or(own);
        // One that was left out isn't in the list, and the faces have what it made.
        let same = played.steps.len() == b.steps.len() && one_surface(&now, &whole);
        Ok((if same { FormState::Drawn } else { FormState::ByHand }, played.fits.into()))
    };
    // One that can't be made again isn't as its net has it.
    STATES.get_or(m, print_of(b), || Ok(drawn().unwrap_or_else(|_| (FormState::ByHand, b.steps.iter().map(|_| false).collect())))).ok()
}

/// Part `part` was just made from its net, so nobody has to find that out again.
fn keep_state(d: &Arc<Design>, c: &Arc<Companion>, part: PartId, fits: Vec<bool>) {
    let of = || Some((d.parts.held(part).and_then(|p| part_faces(p))?, drawing_of(c, part)?.body()?));
    if let Some((m, b)) = of() {
        let _ = STATES.get_or(m, print_of(&b), || Ok((FormState::Drawn, fits.into())));
    }
}

/// How far each of some places is off some faces. For forms.rs, which tells by it what was shaped by hand.
pub(crate) fn off_faces(places: &[Vec3], faces: &Mesh) -> Vec<f64> {
    let on = Lies::on(faces);
    places.iter().map(|p| on.near(p, None, f64::INFINITY).map_or(0.0, |x| x.off)).collect()
}

/// Whether a line of a drawn part bends: such a body, and every form, stands on another part only when it was set to. The answer goes with the drawing, whose frame says
/// nothing of it.
pub fn stands_by_itself(x: &Arc<Drawing>) -> bool {
    static BENT: Kept<Drawing, bool> = Kept::new(4_000);
    let Drawing::Body(b) = &**x else { return !matches!(&**x, Drawing::Form(_)) };
    BENT.get_or(x, 0, || Ok(!bends(b))).unwrap_or(false)
}

fn bends(b: &BodyDrawing) -> bool {
    Net::of(b).is_ok_and(|net| b.lines.iter().any(|l| !is_straight(&net, l.id)))
}

/// Whether a drawing carries what stands on its part, goes to the other side of the ship with it, and ends its link when it gets a hole: a form does, and so does a
/// body. build/hull asks it wherever it asked for a form alone.
pub fn carries(x: &Drawing) -> bool {
    matches!(x, Drawing::Form(_) | Drawing::Body(_))
}

// ------------------------------------------------------------------ picked

/// What `e` names of a net: points by place, lines by their ends or the point they are near, areas by their ids (`FaceSelector::Areas`). For a net alone, as the page
/// has it: stored faces, a seed and a box need the part and are refused in words.
pub fn picked_on(net: &Net, e: &MeshElements) -> Result<Picked, SohError> {
    let no = |why: &str| Err(SohError::new(why));
    let out = match e {
        MeshElements::Points { points } => Picked { points: once(points.iter().map(|p| point_named(net, p)))?, ..Picked::default() },
        MeshElements::Edges { edges } => Picked { lines: once(edges.iter().map(|x| line_named(net, x)))?, ..Picked::default() },
        MeshElements::FaceSelector(FaceSelector::Areas { areas }) => Picked { areas: once(areas.iter().map(|id| area_named(net, *id)))?, ..Picked::default() },
        MeshElements::FaceSelector(_) => return no("name the areas of a body by their ids, { areas: [...] }: its faces are known in the ship alone"),
    };
    if out.is_empty() {
        return no("nothing is selected; name at least one point, edge or face");
    }
    Ok(out)
}

/// The same for part `part` in the ship, whose stored faces can be named too: a face is the area it lies on. A face of a cut is refused, as it is the cutter's.
/// `net`: the net of the body as it is in the ship.
pub fn picked(before: &State, part: PartId, net: &Net, e: &MeshElements) -> Result<Picked, SohError> {
    let sel = match e {
        MeshElements::FaceSelector(FaceSelector::Areas { .. }) | MeshElements::Points { .. } | MeshElements::Edges { .. } => return picked_on(net, e),
        MeshElements::FaceSelector(sel) => sel,
    };
    let Some(m) = before.design().parts.held(part).and_then(|p| part_faces(p)) else { return Err(SohError::new("it has no faces")) };
    // The selector's own words, which begin with what the caller is about: nothing here, as that comes in front later.
    let faces = resolve_faces(&to_mesh(m), m, sel, "").map_err(|x| SohError { message: x.message.trim_start_matches(": ").to_owned(), ..x })?;
    let own = drawing_of(before.companion(), part).and_then(|x| x.body());
    let of = areas_within(net.body, m, own.map_or(SAME_FT, |b| reach_in(before.design(), before.companion(), part, &b)))?;
    let on = |f: u32| of.get(f as usize).copied().flatten();
    // Those that were named one by one, and not reached from others, have to be areas.
    let named: Vec<u32> = match sel {
        FaceSelector::Faces { faces } => faces.clone(),
        FaceSelector::Seed { seed, .. } => vec![*seed as u32],
        FaceSelector::LikeBy { like, .. } => like.iter().map(|x| *x as u32).collect(),
        _ => vec![],
    };
    if let Some(f) = named.iter().find(|f| on(**f).is_none()) {
        return Err(SohError::new(format!("face {f} was made by a cut, a plate or an opening. Open the cut to change that")));
    }
    let mut hit: HashSet<u32> = faces.iter().filter_map(|f| on(*f)).collect();
    if matches!(sel, FaceSelector::BoxArea { .. }) {
        // An area is in the box when all of it is.
        let out: HashSet<u32> = (0..m.faces()).filter(|f| !faces.has(f)).filter_map(on).collect();
        hit.retain(|a| !out.contains(a));
    }
    if hit.is_empty() {
        return Err(SohError::new("the selection has none of its faces; name at least one"));
    }
    Ok(Picked { areas: net.body.areas.iter().map(|a| a.id).filter(|a| hit.contains(a)).collect(), ..Picked::default() })
}

/// Each id once, in the order they were named.
fn once(ids: impl Iterator<Item = Result<u32, SohError>>) -> Result<Vec<u32>, SohError> {
    let mut out = vec![];
    for id in ids {
        let id = id?;
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

fn point_named(net: &Net, p: &Vec3) -> Result<u32, SohError> {
    let near = net.body.points.iter().map(|q| (distance(&q.at, p), q)).min_by(|a, b| a.0.total_cmp(&b.0));
    match near {
        Some((_, q)) if fuzzy_eq(&q.at, p) => Ok(q.id),
        Some((_, q)) => Err(SohError::new(format!("there is no point at {}; the nearest is at {}", point_text(p), point_text(&q.at)))),
        None => Err(SohError::new("it has no points")),
    }
}

/// How finely a line is looked at when the one nearest to a place is asked for.
const LOOK: usize = 16;

fn line_named(net: &Net, e: &EdgeRef) -> Result<u32, SohError> {
    // How far a line is from a place, square.
    let far = |l: &BodyLine, p: &Vec3| {
        let c = curve(net, l.id, l.ends[0]);
        let on = |t: f64| lerp(&lerp(&lerp(&c[0], &c[1], t), &lerp(&c[1], &c[2], t), t), &lerp(&lerp(&c[1], &c[2], t), &lerp(&c[2], &c[3], t), t), t);
        let places: Vec<Vec3> = if is_straight(net, l.id) { vec![c[0], c[3]] } else { (0..=LOOK).map(|k| on(k as f64 / LOOK as f64)).collect() };
        places.windows(2).map(|w| distance2_to_segment(p, &w[0], &w[1])).fold(f64::INFINITY, f64::min)
    };
    let nearest = |by: &dyn Fn(&BodyLine) -> f64| net.body.lines.iter().map(|l| (by(l), l)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1);
    match e {
        EdgeRef::Near { near } => nearest(&|l| far(l, near)).map(|l| l.id).ok_or_else(|| SohError::new("it has no edges")),
        EdgeRef::AB { a, b } => {
            let id = |p: &Vec3| net.body.points.iter().find(|q| fuzzy_eq(&q.at, p)).map(|q| q.id);
            if let Some(l) = id(a).zip(id(b)).and_then(|(a, b)| net.line(a, b)) {
                return Ok(l.id);
            }
            let Some(l) = nearest(&|l| far(l, a).sqrt() + far(l, b).sqrt()) else { return Err(SohError::new("it has no edges")) };
            let [p, q] = l.ends.map(|p| point_text(&net.at(p)));
            Err(SohError::new(format!("there is no edge from {} to {}; the nearest runs from {p} to {q}", point_text(a), point_text(b))))
        }
    }
}

fn area_named(net: &Net, id: u32) -> Result<u32, SohError> {
    net.area(id).map(|a| a.id).ok_or_else(|| SohError::new(format!("it has no face {id}")))
}

/// By the part's faces and a print of the net: the page asks after each step, and so does each edit.
static UNDER: MeshKept<Arc<[Option<u32>]>> = MeshKept::new(2_000);

/// For each stored face of a part the area of its net that it lies on, None for what a cut, a plate or an opening made. `b`: the net as it is in the ship.
pub(crate) fn areas_under(b: &BodyDrawing, faces: &Arc<Mesh>) -> Result<Arc<[Option<u32>]>, SohError> {
    areas_within(b, faces, SAME_FT)
}

/// The same for faces that lie up to `reach` off the areas (`reach_in`).
pub(super) fn areas_within(b: &BodyDrawing, faces: &Arc<Mesh>, reach: f64) -> Result<Arc<[Option<u32>]>, SohError> {
    UNDER.get_or(faces, print_of(b) ^ reach.to_bits(), || {
        let own = skin(b)?;
        let (a, z) = (&own.faces, faces);
        // Nothing was cut from it: face for face.
        if a.faces() == z.faces() && a.corners_len() == z.corners_len() && a.shape.pos.view().iter().zip(z.shape.pos.view().iter()).all(|(p, q)| p == q) {
            return Ok(own.of.iter().map(|x| Some(x.area)).collect());
        }
        let on = Lies::on(a);
        Ok((0..z.faces()).map(|f| middle_of(z, f).and_then(|(p, n)| on.near(&p, Some(&n), reach)).map(|x| own.of[x.face as usize].area)).collect())
    })
}

/// A number for what a body is made with, its steps included. Not for the print of its faces.
pub(super) fn print_of(b: &BodyDrawing) -> u64 {
    let mut h = DefaultHasher::new();
    let mut put = |l: &[f64]| l.iter().for_each(|x| x.to_bits().hash(&mut h));
    put(&b.frame);
    b.shaped.iter().for_each(|m| put(m));
    b.points.iter().for_each(|p| put(&p.at));
    b.lines.iter().flat_map(|l| l.handles.iter().flatten()).for_each(|v| put(v));
    b.areas.iter().flat_map(|a| a.inner.iter().flatten()).for_each(|v| put(v));
    b.points.iter().for_each(|p| (p.id, p.corner).hash(&mut h));
    b.lines.iter().for_each(|l| (l.id, l.ends, l.straight, l.hard, l.handles.is_some(), l.steps).hash(&mut h));
    b.areas.iter().for_each(|a| (a.id, &a.ring, a.inner.is_some(), a.turned).hash(&mut h));
    b.steps.iter().for_each(|s| (s.id, format!("{s:?}")).hash(&mut h));
    h.finish()
}

// ------------------------------------------------------------------ changed

/// Part `part` made again from `x`, which a tool made of `old`, its net as this part has it. The very same design and companion when nothing changed; the record alone
/// when no area did. `x.to` is in the frame of `old`, the places of `x.went` are the placed body's.
pub fn remade<'a>(before: &'a State, part: PartId, old: &BodyDrawing, x: Changed) -> Result<Made<'a>, SohError> {
    if let Some(NetHome::Room(room)) = net_home(before, part) {
        return remade_room(before, &room, old, x);
    }
    remade_part(before, part, old, x, None)
}

/// `remade`, where Claude is told again what the cut of step `step` does.
pub fn remade_telling<'a>(before: &'a State, part: PartId, old: &BodyDrawing, x: Changed, step: u32) -> Result<Made<'a>, SohError> {
    if matches!(net_home(before, part), Some(NetHome::Room(_))) {
        return remade(before, part, old, x);
    }
    remade_part(before, part, old, x, Some(step))
}

fn remade_part<'a>(before: &'a State, part: PartId, old: &BodyDrawing, x: Changed, tell: Option<u32>) -> Result<Made<'a>, SohError> {
    let stored = drawing_of(before.companion(), part).and_then(|x| x.body());
    // Ids that were given on the way and not used say nothing.
    if stored.as_ref() == Some(old) && x.to.steps == old.steps && (BodyDrawing { next: old.next, ..x.to.clone() }) == *old {
        let named = names(part, x.notes);
        return Ok(Made::new(before.design().clone(), ChangeEvent::nothing().with_notes(named)));
    }
    again(before, part, old, x, false, tell)
}

/// Notes of a tool with the part they are of.
fn names(part: PartId, notes: Vec<String>) -> Vec<String> {
    notes.into_iter().map(|n| format!("part {part}: {n}")).collect()
}

/// A refusal of a function that begins it with what the caller is about: that comes in front later (tools.rs).
fn bare(e: SohError) -> SohError {
    SohError { message: e.message.trim_start_matches(": ").to_owned(), ..e }
}

/// `by_hand`: the part isn't as its net has it, which is lost.
fn again<'a>(before: &'a State, part: PartId, old: &BodyDrawing, x: Changed, by_hand: bool, tell: Option<u32>) -> Result<Made<'a>, SohError> {
    let Changed { mut to, went, notes } = x;
    if let Some(now) = state_of(before.design(), before.companion(), part, old).filter(|x| x.state == FormState::Drawn && old.steps.iter().any(|s| not_made(&s.extra).is_some())) {
        let all: Vec<Extra> = old.steps.iter().map(|s| s.extra.clone()).collect();
        waits_over(&all, &now.fits, to.steps.iter_mut().map(|s| &mut s.extra));
    }
    let mut notes = names(part, notes);
    let Some(with_holes) = before.design().parts.held(part).and_then(|p| part_faces(p)).cloned() else { return Err(SohError::new(format!("part {part} has no faces"))) };
    let (here, mut there) = (placed(old)?, placed(&to)?);
    // Faces that other rules made, or somebody by hand, lie beside the old skin and not on it.
    let older = if by_hand { SAME_FT } else { reach_in(before.design(), before.companion(), part, old) };
    let reach = if by_hand { reach_of(&here) } else { older };
    for (k, turned) in halves_kept(&here, &there, &with_holes, reach)? {
        (to.areas[k].turned, there.areas[k].turned) = (turned, turned);
    }
    let (net, next) = (Net::of(&here)?, Net::of(&there)?);
    let (was, now) = (skin(&here)?, skin(&there)?);
    let same = same_faces(&was.faces, &now.faces);
    if is_open(&next) && !is_open(&net) {
        notes.extend(names(part, open_note(&next).into_iter().collect()));
    }
    // One that stood on another part while its lines were straight goes on standing there when they bend.
    let on = if !bends(&here) && bends(&there) { stood_on(before, part)? } else { None };
    let (to, frame) = (Arc::new(to), old.frame);
    let shape = to.clone();
    let record = move |c: Arc<Companion>, steps: Vec<BodyStep>| -> Result<Arc<Companion>, SohError> {
        // Of linked copies one alone has it, in its own place.
        let of = drawing_of(&c, part);
        let (holder, frame) = match &of {
            Some(x) if x.part != part => (x.part, match &*x.drawing {
                Drawing::Body(b) if shape.frame == frame => b.frame,
                _ => multiply(&invert_affine(&x.matrix)?, &shape.frame),
            }),
            _ => (part, shape.frame),
        };
        let c = with_drawing(&c, holder, Some(Drawing::Body(BodyDrawing { frame, steps, print: Print::Made, shaped: None, primitive: None, ..(*shape).clone() })))?;
        match on {
            Some(on) if c.drawings.as_ref().is_none_or(|x| !x.stands_on.contains_key(&part)) => with_stands_on(&c, part, Some(StandsOn::Form(on))),
            _ => Ok(c),
        }
    };
    if same && to.steps == old.steps && !by_hand {
        let steps = to.steps.clone();
        let told = ChangeEvent::companion(vec![CompanionKey::Drawings]).with_notes(notes);
        return Ok(Made::new(before.design().clone(), told).recording(move |c, _| record(c, steps)));
    }
    let lies = Lies::on(&was.faces);
    let ways = Ways::new(&net, &next, &went);
    let (kept, still) = (kept_areas(&was, &now, true), kept_areas(&was, &now, false));
    // Drawn again from its lines it is lit by them. Else what nobody touched keeps the light it had, though the lines alone would give it another.
    let lit = if by_hand { HashSet::new() } else { kept.clone() };

    let tool = |s: &State| -> Result<(Made<'static>, (Vec<BodyStep>, Vec<bool>, Vec<SheetMove>)), SohError> {
        let d = s.design();
        let Some(whole) = d.parts.held(part).and_then(|p| part_faces(p)) else { return Err(SohError::new(format!("part {part} has no faces"))) };
        let tiled = tiled_faces(d, s.companion(), &[part], false).into_iter().flat_map(|x| x.1).collect();
        let fresh = like(d, whole, &now.faces);
        let worn = Worn::of(whole, &was, &lies, reach, tiled, (fresh.faces() > 0).then(|| fresh.attr(0)));
        let untouched = |f: u32| lit.contains(&now.of[f as usize].area);
        let faces = dressed(&fresh, &worn, &looks_of(&now, &ways, &worn, &kept, &still), &untouched);
        check_grown(d, tris(whole), tris(&faces), "", "the change").map_err(bare)?;
        let (design, told) = replace_geometry(d, part, &faces, &ReplaceGeometryOpts::default())?;
        // The steps go with the skin under them.
        let drawn = if same { vec![] } else { Moves::new(&ways, &was, &lies, &kept, vec![]).of(&[&was.faces]) };
        let owners = [Owner { frame: &old.frame, half: false, skin: &was.faces }, Owner { frame: &to.frame, half: false, skin: &now.faces }];
        let played = play_on(State::new(design, s.companion().clone()), part, whole, &drawn, &to.steps, owners)?;
        let mesh_of = |d: &Design| d.parts.held(part).and_then(|p| part_faces(p)).cloned();
        let Some(cut) = mesh_of(played.state.design()) else { return Err(SohError::new(format!("part {part} has no faces"))) };
        let cuts = Cuts::between(old, &to, &played, reach)?;
        let painted = as_they_were(&cuts.dressed(&cut, whole, d, s.companion(), part)?, &worn, &lit);
        let mut design = played.state.design().clone();
        if !Arc::ptr_eq(&painted, &cut) {
            design = replace_geometry(&design, part, &painted, &ReplaceGeometryOpts::default())?.0;
        }
        let older = (older > SAME_FT).then(|| Older { lies: Lies::on(whole), reach: older });
        // The corners round a hole too: a line beside a door is on a triangle that has some of them.
        let points = cuts.with_went(|walls| Moves::new(&ways, &was, &lies, &kept, walls).of_older(older.as_ref()).of(&[&with_holes, whole]))?;
        let own = if points.is_empty() { HullMotion::Reseat { part, points: None } } else { HullMotion::Moved { part, points } };
        let steps = cuts.kept_looks(played.steps, &played.fits, whole)?;
        let mut told = left_out(told.with_notes(notes.clone()), part, played.notes);
        told.notes.extend(played.unpainted);
        told.told.extend(played.told.into_iter().filter(|(k, _)| to.steps.get(*k).map(|s| s.id) == tell && tell.is_some()).map(|t| t.1));
        // Lines that the skin bends under. The rest of what lies on it goes along by the motion.
        let (lines, sheets) = if same { (vec![], vec![]) } else { lines_draped(d, s.companion(), part, &Moves::new(&ways, &was, &lies, &kept, vec![]).of_older(older.as_ref()), &now) };
        for (id, faces) in &lines {
            let next = replace_geometry(&design, *id, faces, &ReplaceGeometryOpts::default())?;
            design = next.0;
            told = merge_changes(&told, &next.1);
        }
        Ok((Made::new(design, told).moving(vec![own]), (steps, played.fits, sheets)))
    };
    let with_doors = record.clone();
    if let Some(made) = with_walls_whole_then(before, &[part], &tool, move |c, (steps, _, sheets)| Ok(move_sheets(&with_doors(c, steps)?, &sheets)))? {
        return Ok(made);
    }
    let (made, (steps, fits, sheets)) = tool(before)?;
    Ok(made.recording(move |c, d| {
        let c = move_sheets(&record(c, steps)?, &sheets);
        keep_state(d, &c, part, fits);
        Ok(c)
    }))
}

/// Whether two meshes are the same faces in the same order, to the bit, but for what they wear.
fn same_faces(a: &Mesh, b: &Mesh) -> bool {
    a.faces() == b.faces() && a.corners_len() == b.corners_len() && (0..a.faces()).all(|f| same_face((a, f), (b, f), true))
}

/// `lit`: in their light too, and not by their places alone.
fn same_face((a, f): (&Mesh, u32), (b, g): (&Mesh, u32), lit: bool) -> bool {
    let of = |m: &Mesh, f: u32| -> Vec<(Vec3, Option<Vec3>)> { m.shape.pos.view().iter_of(m.corners(f)).zip(m.nrm.view().iter_of(m.corners(f))).map(|(p, n)| (*p, lit.then_some(*n))).collect() };
    a.kind(f) == b.kind(g) && of(a, f) == of(b, g)
}

/// The bent areas of four corners whose points moved and whose two triangles don't wear the same, by their places in the list: whether the two part along the longer way now
/// (`BodyArea::turned`), so that a border of paint or a break in the picture stays between the corners it is between.
fn halves_kept(here: &BodyDrawing, there: &BodyDrawing, faces: &Arc<Mesh>, reach: f64) -> Result<Vec<(usize, bool)>, SohError> {
    let olds: HashMap<u32, &[u32]> = here.areas.iter().map(|a| (a.id, &a.ring[..])).collect();
    let places = |b: &BodyDrawing| -> HashMap<u32, Vec3> { b.points.iter().map(|p| (p.id, p.at)).collect() };
    let (was, is) = (places(here), places(there));
    let four = |ring: &[u32], at: &HashMap<u32, Vec3>| -> Option<[Vec3; 4]> { ring.iter().map(|p| at.get(p).copied()).collect::<Option<Vec<_>>>()?.try_into().ok() };
    let bent = |at: &[Vec3; 4]| fitted_plane(at).is_some_and(|p| p.off > 1e-9);
    // By the area: its place in the list, and where its corners were and are.
    let mut asked: HashMap<u32, (usize, [Vec3; 4], [Vec3; 4])> = HashMap::new();
    for (k, a) in there.areas.iter().enumerate().filter(|(_, a)| olds.get(&a.id) == Some(&&a.ring[..])) {
        if let Some((p, q)) = four(&a.ring, &was).zip(four(&a.ring, &is)).filter(|(p, q)| p != q && bent(q)) {
            asked.insert(a.id, (k, p, q));
        }
    }
    if asked.is_empty() {
        return Ok(vec![]);
    }
    let mut tris: HashMap<u32, Vec<u32>> = HashMap::new();
    for (f, area) in (0..).zip(areas_within(here, faces, reach)?.iter()) {
        if let Some(area) = area.filter(|a| asked.contains_key(a)) {
            tris.entry(area).or_default().extend(faces.tris(f));
        }
    }
    let mut out = vec![];
    for (area, tris) in tris.into_iter().filter(|x| x.1.len() == 2) {
        let (k, was, is) = &asked[&area];
        let two = Wear::of(faces, tris);
        let on = |i: usize, p: &Vec3| two.at(i).iter().any(|q| distance(p, q) <= 2.0 * FUZZ);
        let cut: Vec<usize> = (0..4).filter(|c| on(0, &was[*c]) && on(1, &was[*c])).collect();
        let ring = &there.areas[*k].ring;
        if (cut == [0, 2] || cut == [1, 3]) && two.is_parted() {
            out.push((*k, short_way(is, &[ring[0], ring[1], ring[2], ring[3]]) != (cut[0] == 0)));
        }
    }
    Ok(out)
}

/// The areas whose faces are to the bit where they were; with `lit` in their light too.
fn kept_areas(was: &Skin, now: &Skin, lit: bool) -> HashSet<u32> {
    let by_area = |s: &Skin| {
        let mut out: HashMap<u32, Vec<u32>> = HashMap::new();
        (0..).zip(&s.of).for_each(|(f, of)| out.entry(of.area).or_default().push(f));
        out
    };
    let (a, b) = (by_area(was), by_area(now));
    let same = |x: &Vec<u32>, y: &Vec<u32>| x.len() == y.len() && x.iter().zip(y).all(|(f, g)| same_face((&was.faces, *f), (&now.faces, *g), lit));
    a.iter().filter(|(id, l)| b.get(id).is_some_and(|m| same(l, m))).map(|x| *x.0).collect()
}

/// Where each face of the new skin has its look from. `kept`: the areas that are as they were, `still`: those that are where they were, in another light or not.
fn looks_of(now: &Skin, ways: &Ways, worn: &Worn, kept: &HashSet<u32>, still: &HashSet<u32>) -> Vec<Look> {
    let m = &now.faces;
    let bits = |p: &Vec3| p.map(|x| (x + 0.0).to_bits());
    // The new body's points that the old one had, by where they are.
    let olds: HashMap<[u64; 3], u32> = ways.now.body.points.iter().filter(|p| ways.was.point(p.id).is_some()).map(|p| (bits(&p.at), p.id)).collect();
    let mut faces_on: HashMap<u32, Vec<u32>> = HashMap::new();
    (0..).zip(&now.of).for_each(|(f, of)| faces_on.entry(of.area).or_default().push(f));
    // The areas that take their stored faces over whole.
    let mut taken: HashMap<u32, Rc<[Taken]>> = HashMap::new();
    for (area, faces) in &faces_on {
        let still = still.contains(area);
        let asked = if still { faces.iter().any(|f| worn.same(m, *f).is_none()) } else { ways.is_itself(*area) && worn.is_parted(*area) };
        if !asked {
            continue;
        }
        let ring = ways.was.area(*area).map_or(&[][..], |a| &a.ring);
        let was = |p: &Vec3| if still { Some(*p) } else { olds.get(&bits(p)).filter(|id| ring.contains(id)).map(|id| ways.was.at(*id)) };
        let corners = faces.iter().flat_map(|f| m.corners(*f)).map(|c| {
            let p = m.shape.pos.view().at(c);
            Some([was(p)?, *p, *m.nrm.view().at(c)])
        });
        if let Some(t) = corners.collect::<Option<Vec<_>>>().and_then(|c| worn.taken(*area, &c)) {
            taken.insert(*area, t);
        }
    }
    let one = |f: u32| -> Option<Look> {
        let of = &now.of[f as usize];
        let corners = || m.shape.pos.view().iter_of(m.corners(f));
        let order = corner_order(m.kind(f));
        if let Some(faces) = taken.get(&of.area) {
            return Some(Look::Taken { faces: faces.clone(), first: faces_on[&of.area][0] == f });
        }
        if let Some(g) = worn.same(m, f).filter(|_| still.contains(&of.area)) {
            return Some(Look::Same(g));
        }
        if kept.contains(&of.area) {
            let was: Vec<Vec3> = corners().copied().collect();
            return Some(Look::Worn { tri: worn.nearest(of.area, &mean3(&was))?, was });
        }
        let own = &of.uv[..if m.kind(f) == 2 { 4 } else { 3 }];
        if let Some((old, uv)) = ways.back(of.area, mean2(own.iter().copied()), None) {
            let tri = worn.nearest(old, &ways.old_place(old, uv)?)?;
            let ring = &ways.was.area(old)?.ring;
            let was = order.iter().cycle().zip(corners()).map(|(k, p)| match olds.get(&bits(p)).filter(|id| ring.contains(id)) {
                Some(id) => Some(ways.was.at(*id)),
                None => ways.back(of.area, of.uv[*k], Some(old)).and_then(|(_, uv)| ways.old_place(old, uv)),
            });
            return Some(Look::Worn { tri, was: was.collect::<Option<_>>()? });
        }
        // A wall: from a point of it that the area had, best of all one that stayed.
        let old = ways.built_from(of.area)?;
        let ring = &ways.was.area(old)?.ring;
        let own = &ways.now.area(of.area)?.ring;
        let shared = own.iter().filter(|p| ring.contains(p)).map(|p| (ways.was.at(*p), ways.now.at(*p)));
        if let Some((from, to)) = shared.min_by_key(|(p, q)| p != q) {
            return Some(Look::Folded { tri: worn.nearest(old, &from)?, from, to });
        }
        // A bevel's strip has none: from its own point that is nearest to the area.
        let (tri, _, at) = own.iter().filter_map(|p| worn.nearest_with(old, &ways.now.at(*p)).map(|(t, off)| (t, off, ways.now.at(*p)))).min_by(|a, b| a.1.total_cmp(&b.1))?;
        Some(Look::Folded { tri, from: at, to: at })
    };
    (0..m.faces()).map(|f| one(f).unwrap_or(Look::Own)).collect()
}

/// Go Back to the Drawing, for `redraw`: a body made from its net again. None for a part without a net.
pub fn redrawn<'a>(before: &'a State, part: PartId) -> Result<Option<Made<'a>>, SohError> {
    let Some(b) = drawing_of(before.companion(), part).and_then(|x| x.body()) else { return Ok(None) };
    if body_state(before.design(), before.companion(), part)? == Some(FormState::Drawn) {
        return Ok(Some(Made::unchanged(before)));
    }
    let x = Changed::plain(b.clone(), vec!["what was changed elsewhere is gone: it is as its points and edges have it".to_owned()]);
    let name = format!("Go back to the points and edges of part {part}");
    again(before, part, &b, x, true, None).map(|made| Some(made.named(name))).map_err(|e| SohError { message: format!("can't draw part {part} again: {}", e.message), ..e })
}

// ------------------------------------------------------------------ tools that can't keep the lines

/// The edits that change a shape in a way no net can say. `bridge` within one part has a way on a net, between two parts it hasn't. Joining and taking apart are among them
/// until stage 4 keeps both bodies.
pub const LOSE_LINES: [&str; 9] = ["subdivideParts", "decimateParts", "filletParts", "shellPart", "deformPart", "symmetrizePart", "bridge", "joinParts", "separateParts"];

/// After one of LOSE_LINES (`op`): the companion without the nets of the parts that it changed, and a note for each that its curves are gone and undo brings them
/// back. The runner asks once an edit (model/edit.rs). A part whose net the edit itself changed keeps it.
pub fn without_lines(c: Arc<Companion>, before: &State, after: &Arc<Design>, op: &str, told: &mut ChangeEvent) -> Arc<Companion> {
    let Some(all) = &c.drawings else { return c };
    let faces = |d: &Design, id: PartId| d.parts.held(id).and_then(|p| part_faces(p)).cloned();
    let changed = |id: PartId| match (faces(before.design(), id), faces(after, id)) {
        (Some(a), Some(b)) => !Arc::ptr_eq(&a, &b),
        _ => false,
    };
    // By a linked copy that was changed as well.
    let mates = |id: PartId| c.links.values().find(|g| g.parts.iter().any(|p| p.id == id)).map_or_else(|| vec![id], |g| g.parts.iter().map(|p| p.id).collect());
    let same_net = |id: PartId, x: &Arc<Drawing>| before.companion().drawings.as_ref().and_then(|b| b.parts.get(&id)).is_some_and(|y| Arc::ptr_eq(x, y) || x == y);
    let gone: Vec<(PartId, PartId)> = all.parts.iter().filter(|(_, x)| matches!(&***x, Drawing::Body(_))).filter(|(id, x)| same_net(**id, x)).filter_map(|(id, _)| Some((*id, mates(*id).into_iter().find(|p| changed(*p))?))).collect();
    let mut out = c.clone();
    for (holder, part) in gone {
        // Taking one away is never refused but over a newer Drydock's record, which stays as it is.
        let Ok(next) = with_drawing(&out, holder, None) else { continue };
        out = next;
        let bent = all.parts.get(&holder).is_some_and(|x| !stands_by_itself(x));
        let what = if bent { "its curved edges are gone, and it is a part of straight ones now" } else { "its points and edges are read from its faces from now on" };
        told.notes.push(format!("part {part}: {} can't keep the edges of a body, so {what}. Undo brings them back", said_of(op)));
    }
    out
}

/// What one of LOSE_LINES is called in the app.
fn said_of(op: &str) -> &'static str {
    match op {
        "subdivideParts" => "Subdivide",
        "decimateParts" => "Decimate",
        "filletParts" => "Fillet",
        "shellPart" => "Shell",
        "deformPart" => "Deform",
        "symmetrizePart" => "Symmetrize",
        "joinParts" => "Join",
        "separateParts" => "Separate",
        _ => "Bridge",
    }
}

#[cfg(test)]
mod primitive_tests {
    use super::*;
    use crate::build::body::shapes::shape_body;
    use crate::build::shapes::WedgeSlope;
    use crate::companion::body::{BodyPrimitive, PrimitiveKind};
    use crate::companion::text::{read_companion, write_companion};
    use crate::model::change::Who;
    use crate::model::document::DesignDocument;
    use crate::model::edit::{Budget, Command, Edit};
    use crate::model::mat4::{rotation, scaling, translation};
    use crate::model::op_table::Side;
    use crate::model::testing::design;

    fn run_op(d: &mut DesignDocument, op: &str, args: Vec<Value>) -> Arc<crate::model::change::ChangeEvent> {
        let mut m = crate::js::json::Map::new();
        m.insert("op".to_owned(), Value::Str(op.to_owned()));
        m.insert("args".to_owned(), Value::List(args));
        let cmd = Command::one(Edit::read(Value::Obj(m), Side::Design, &mut Budget::default()).unwrap());
        d.apply(&cmd, Who::USER, &mut Cx::default()).unwrap().event
    }

    fn prim_val(p: &BodyPrimitive) -> Value {
        crate::companion::body::write_primitive(p)
    }

    fn mat_val(m: &crate::model::mat4::Mat4) -> Value {
        Value::List(m.iter().copied().map(Value::Num).collect())
    }

    fn empty_doc() -> DesignDocument {
        DesignDocument::new(design(vec![]), None).unwrap()
    }

    fn base_prim(kind: PrimitiveKind) -> BodyPrimitive {
        BodyPrimitive {
            kind,
            size_ft: None,
            radius_ft: None,
            height_ft: None,
            ring_radius_ft: None,
            tube_radius_ft: None,
            sides: None,
            axis: None,
            slope: None,
        }
    }

    #[test]
    fn primitive_shape_body_round_trips_json_and_add_body_shorthand() {
        let cyl = shape_body("cylinder", &[Value::List(vec![Value::Num(0.0); 3]), Value::Num(2.0), Value::Num(6.0)]).unwrap();
        assert_eq!(cyl.primitive.as_ref().unwrap().kind, PrimitiveKind::Cylinder);
        assert_eq!(cyl.primitive.as_ref().unwrap().radius_ft, Some(2.0));
        assert_eq!(cyl.primitive.as_ref().unwrap().height_ft, Some(6.0));
        assert_eq!(cyl.primitive.as_ref().unwrap().axis, Some(Axis::Z));

        let mut d = empty_doc();
        let mut shorthand = crate::js::json::Map::new();
        shorthand.insert("primitive".to_owned(), prim_val(&BodyPrimitive { radius_ft: Some(2.0), height_ft: Some(6.0), axis: Some(Axis::Z), ..base_prim(PrimitiveKind::Cylinder) }));
        run_op(&mut d, "addBody", vec![Value::Obj(shorthand)]);
        let b = drawing_of(d.companion(), PartId(1)).unwrap().body().unwrap();
        assert_eq!(b.primitive.as_ref().unwrap().kind, PrimitiveKind::Cylinder);
        let saved = write_companion(d.companion()).unwrap();
        assert!(saved.contains("\"primitive\""));
        let reloaded = read_companion(&saved).unwrap();
        assert_eq!(drawing_of(&reloaded, PartId(1)).unwrap().body().unwrap().primitive, b.primitive);
    }

    #[test]
    fn primitive_sides_supported_for_sphere_capsule_torus() {
        let sp = shape_body("sphere", &[Value::List(vec![Value::Num(0.0); 3]), Value::Num(2.0), Value::Num(8.0)]).unwrap();
        assert!(sp.plain_lines && sp.lines.iter().all(|l| l.straight));
        assert_eq!(sp.primitive.as_ref().unwrap().sides, Some(8));
        assert!(skin(&sp).is_ok());

        let cap = shape_body("capsule", &[Value::List(vec![Value::Num(0.0); 3]), Value::Num(1.0), Value::Num(4.0), Value::Num(8.0)]).unwrap();
        assert!(cap.plain_lines && cap.lines.iter().all(|l| l.straight));
        assert_eq!(cap.primitive.as_ref().unwrap().sides, Some(8));
        assert!(skin(&cap).is_ok());

        let tor = shape_body("torus", &[Value::List(vec![Value::Num(0.0); 3]), Value::Num(3.0), Value::Num(1.0), Value::Num(8.0)]).unwrap();
        assert!(tor.plain_lines && tor.lines.iter().all(|l| l.straight));
        assert_eq!(tor.primitive.as_ref().unwrap().sides, Some(8));
        assert!(skin(&tor).is_ok());
    }

    #[test]
    fn primitive_transform_preserves_recipe_and_set_primitive_applies_relative_axis_turn() {
        let mut d = empty_doc();
        let mut sh = crate::js::json::Map::new();
        sh.insert("primitive".to_owned(), prim_val(&BodyPrimitive { radius_ft: Some(2.0), height_ft: Some(6.0), axis: Some(Axis::Z), ..base_prim(PrimitiveKind::Cylinder) }));
        run_op(&mut d, "addBody", vec![Value::Obj(sh)]);

        let move_rot = multiply(&translation(&[10.0, 2.0, -4.0]), &rotation(&[0.0, 0.0, 1.0], 30.0).unwrap());
        run_op(&mut d, "transformParts", vec![Value::List(vec![Value::Num(1.0)]), mat_val(&move_rot)]);
        let before_set = drawing_of(d.companion(), PartId(1)).unwrap().body().unwrap();
        assert_eq!(before_set.primitive.as_ref().unwrap().radius_ft, Some(2.0));

        // Update radius, height, sides, and axis (Z -> X).
        let updated = BodyPrimitive { radius_ft: Some(3.5), height_ft: Some(9.0), sides: Some(12), axis: Some(Axis::X), ..base_prim(PrimitiveKind::Cylinder) };
        run_op(&mut d, "setPrimitive", vec![Value::Num(1.0), prim_val(&updated)]);
        let after = drawing_of(d.companion(), PartId(1)).unwrap().body().unwrap();
        assert_eq!(after.primitive.as_ref().unwrap().radius_ft, Some(3.5));
        assert_eq!(after.primitive.as_ref().unwrap().height_ft, Some(9.0));
        assert_eq!(after.primitive.as_ref().unwrap().sides, Some(12));
        assert_eq!(after.primitive.as_ref().unwrap().axis, Some(Axis::X));
        // Translation stays intact.
        assert!((after.frame[3] - 10.0).abs() < 1e-9);
        assert!((after.frame[7] - 2.0).abs() < 1e-9);
        assert!((after.frame[11] + 4.0).abs() < 1e-9);
        // Axis rotated relative to previous pose.
        let expected_frame = multiply(&before_set.frame, &turn_to_axis(Axis::X));
        assert!(after.frame.iter().zip(&expected_frame).all(|(a, b)| (a - b).abs() < 1e-9));
    }

    #[test]
    fn primitive_scale_absorption_non_uniform_drop_and_wedge_mirror() {
        let mut d = empty_doc();
        // Box absorbs (sx, sy, sz).
        let mut sh = crate::js::json::Map::new();
        sh.insert("primitive".to_owned(), prim_val(&BodyPrimitive { size_ft: Some([2.0, 2.0, 2.0]), ..base_prim(PrimitiveKind::Box) }));
        run_op(&mut d, "addBody", vec![Value::Obj(sh)]);
        run_op(&mut d, "transformParts", vec![Value::List(vec![Value::Num(1.0)]), mat_val(&scaling(&[2.0, 3.0, 0.5]))]);
        let b1 = drawing_of(d.companion(), PartId(1)).unwrap().body().unwrap();
        let s = b1.primitive.as_ref().unwrap().size_ft.unwrap();
        assert!((s[0] - 4.0).abs() < 1e-6 && (s[1] - 6.0).abs() < 1e-6 && (s[2] - 1.0).abs() < 1e-6);

        // Capsule absorbs uniform scale, drops primitive with note on non-uniform stretch.
        let mut sh2 = crate::js::json::Map::new();
        sh2.insert("primitive".to_owned(), prim_val(&BodyPrimitive { radius_ft: Some(1.0), height_ft: Some(4.0), axis: Some(Axis::Z), ..base_prim(PrimitiveKind::Capsule) }));
        run_op(&mut d, "addBody", vec![Value::Obj(sh2)]);
        run_op(&mut d, "transformParts", vec![Value::List(vec![Value::Num(2.0)]), mat_val(&scaling(&[2.0, 2.0, 2.0]))]);
        let c_u = drawing_of(d.companion(), PartId(2)).unwrap().body().unwrap();
        assert_eq!(c_u.primitive.as_ref().unwrap().radius_ft, Some(2.0));
        assert_eq!(c_u.primitive.as_ref().unwrap().height_ft, Some(8.0));
        let ev = run_op(&mut d, "transformParts", vec![Value::List(vec![Value::Num(2.0)]), mat_val(&scaling(&[1.0, 1.0, 2.0]))]);
        assert!(drawing_of(d.companion(), PartId(2)).unwrap().body().unwrap().primitive.is_none());
        assert!(!ev.notes.is_empty(), "non-uniform capsule stretch emits a non-blocking note");

        // Mirroring a Wedge across its slope axis preserves primitive and flips slope.
        let mut sh3 = crate::js::json::Map::new();
        sh3.insert("primitive".to_owned(), prim_val(&BodyPrimitive { size_ft: Some([2.0, 4.0, 2.0]), axis: Some(Axis::Z), slope: Some(WedgeSlope::PosX), ..base_prim(PrimitiveKind::Wedge) }));
        run_op(&mut d, "addBody", vec![Value::Obj(sh3)]);
        run_op(&mut d, "transformParts", vec![Value::List(vec![Value::Num(3.0)]), mat_val(&scaling(&[-1.0, 1.0, 1.0]))]);
        let w = drawing_of(d.companion(), PartId(3)).unwrap().body().unwrap();
        assert_eq!(w.primitive.as_ref().unwrap().slope, Some(WedgeSlope::NegX));
    }

    #[test]
    fn primitive_hand_edit_clears_recipe() {
        let mut d = empty_doc();
        let mut sh = crate::js::json::Map::new();
        sh.insert("primitive".to_owned(), prim_val(&BodyPrimitive { size_ft: Some([2.0, 2.0, 2.0]), ..base_prim(PrimitiveKind::Box) }));
        run_op(&mut d, "addBody", vec![Value::Obj(sh)]);
        assert!(drawing_of(d.companion(), PartId(1)).unwrap().body().unwrap().primitive.is_some());

        let mut pts = crate::js::json::Map::new();
        pts.insert("points".to_owned(), Value::List(vec![Value::List(vec![Value::Num(1.0), Value::Num(1.0), Value::Num(1.0)])]));
        let mut to = crate::js::json::Map::new();
        to.insert("corner".to_owned(), Value::Bool(true));
        run_op(&mut d, "setPoints", vec![Value::Num(1.0), Value::Obj(pts), Value::Obj(to)]);
        assert!(drawing_of(d.companion(), PartId(1)).unwrap().body().unwrap().primitive.is_none());
    }
}
