// SPDX-License-Identifier: MIT
//! Converts an Added primitive (`BodyDrawing.primitive`) or a compatible single-loop mesh/Body into an editable sectioned `FormDrawing`.
//!
//! - **Path 1 (analytic):** When a part has a `BodyDrawing.primitive` and the requested local `axis` is native to that shape
//!   (`Box`/`Sphere`: x/y/z; `Cylinder`/`Cone`/`Capsule`/`Wedge`: z), build exact `FormSection`s directly from the recipe.
//!   Round primitives (`sides: None`) use 2 half-corners with `radius = r` (`half: true`) when `corners` is omitted.
//!   Explicit `sides` produces sharp polygon corners (`radii = 0`). `Torus` is always refused.
//! - **Path 2 (triangle slicing):** For raw Hull/Mesh parts, non-native axes, or `BodyDrawing`s without a primitive recipe,
//!   slice the local-frame triangles (for a cut `BodyDrawing`, the un-cut `body_skin` base mesh) at evenly spaced planes inset
//!   by `1e-3 * span` from both ends, refusing 0 or >1 disconnected loops, and resample by arc length aligned by angle.
//!   Converted `BodyStep`s (with cutter nets baked to static face cutters) replay once onto the new Loft without double-cutting.

use super::edits::editable_part;
use super::forms::{left_out, like};
use super::rings::clear_build;
use super::steps::{play_again, solid_value, SHELL};
use crate::build::body::skin::skin as body_skin;
use crate::build::shapes::WedgeSlope;
use crate::companion::body::{BodyDrawing, BodyPrimitive, BodyStep, PrimitiveKind};
use crate::companion::drawings::{drawing_of, section_axes, with_drawing, Drawing, FormDrawing, FormEnds, FormSection, FormStep};
use crate::companion::{Axis, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::parts::PartId;
use crate::interior::given::bag;
use crate::js::jsmath::{atan2, cos, hypot2, sin};
use crate::mesh::{Columns, Mesh};
use crate::model::commands::{replace_geometry, ReplaceGeometryOpts};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{identity, invert_affine, multiply, Mat4};
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{area_twice, box_of, Vec2, Vec3};
use crate::wire::Value;
use std::collections::HashMap;
use std::f64::consts::TAU;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("convertToForm", |a, _| {
        Ok(Arc::new(ConvertToForm {
            part: a.id(0)?,
            opts: a.typed_or_default(1, "convertToForm: opts")?,
        }))
    });
}

bag! {
    #[derive(Default, Debug)]
    pub struct ConvertToFormOpts {
        may {
            /// Local axis along which loft sections stack ('x', 'y', or 'z').
            axis: String = "axis",
            /// Number of sections (2..=15).
            sections: f64 = "sections",
            /// Optional corner count override (4..=32).
            corners: f64 = "corners",
            /// Smooth interpolation between sections.
            smooth: bool = "smooth",
        }
    }
}

impl ConvertToFormOpts {
    pub fn parsed_axis(&self) -> Option<Axis> {
        match self.axis.as_deref() {
            Some("x") => Some(Axis::X),
            Some("y") => Some(Axis::Y),
            Some("z") => Some(Axis::Z),
            _ => None,
        }
    }

    fn checked_axis(&self, default: Axis) -> Result<Axis, SohError> {
        match self.axis.as_deref() {
            None => Ok(default),
            Some("x") => Ok(Axis::X),
            Some("y") => Ok(Axis::Y),
            Some("z") => Ok(Axis::Z),
            Some(other) => Err(SohError::new(format!("convertToForm: axis must be 'x', 'y', or 'z', got \"{other}\""))),
        }
    }

    fn checked_sections(&self, default: usize) -> Result<usize, SohError> {
        match self.sections {
            None => Ok(default),
            Some(v) if !v.is_finite() || v.fract() != 0.0 || !(2.0..=15.0).contains(&v) => {
                Err(SohError::new(format!("convertToForm: sections must be a whole number from 2 to 15, got {v}")))
            }
            Some(v) => Ok(v as usize),
        }
    }

    fn checked_corners(&self) -> Result<Option<usize>, SohError> {
        match self.corners {
            None => Ok(None),
            Some(v) if !v.is_finite() || v.fract() != 0.0 || !(4.0..=32.0).contains(&v) => {
                Err(SohError::new(format!("convertToForm: corners must be a whole number from 4 to 32, got {v}")))
            }
            Some(v) => Ok(Some(v as usize)),
        }
    }
}

/// Converts a parametric primitive or single-loop Mesh/Body into a sectioned `FormDrawing`.
#[derive(Clone)]
pub struct ConvertToForm {
    pub part: PartId,
    pub opts: ConvertToFormOpts,
}

impl Op for ConvertToForm {
    fn label(&self) -> String {
        "Convert to Loft".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let what = format!("can't convert part {} to a Loft", self.part);
        let old_mesh = editable_part(before.design(), self.part, &what)?.clone();
        let c = before.companion();

        let existing_body = drawing_of(c, self.part).and_then(|x| x.body());
        let corners_override = self.opts.checked_corners()?;

        let (form_base, frame_holder, frame_way, converted_steps) = match existing_body {
            Some(body) => {
                if let Some(prim) = &body.primitive {
                    if prim.kind == PrimitiveKind::Torus {
                        return Err(SohError::new("A torus loops back on itself and cannot be turned into stacked Loft sections."));
                    }
                }
                let default_axis = Axis::Z;
                let axis = self.opts.checked_axis(default_axis)?;
                let (holder, way) = drawing_of(c, self.part).map_or_else(|| (self.part, identity()), |x| (x.part, x.matrix));
                let converted_steps = convert_body_steps(&body.steps)?;

                let analytic = body
                    .primitive
                    .as_ref()
                    .filter(|p| is_native_axis(p.kind, axis))
                    .map(|p| analytic_form(&body, p, axis, &self.opts, corners_override))
                    .transpose()?;

                let form = match analytic {
                    Some(f) => f,
                    None => {
                        // Slice the un-cut base net mesh in the body's own local frame (never double-cutting).
                        let local_body = BodyDrawing { frame: identity(), steps: vec![], ..body.clone() };
                        let uncut = body_skin(&local_body)?.faces;
                        let sections = self.opts.checked_sections(3)?;
                        let smooth = self.opts.smooth.unwrap_or(false);
                        slice_mesh_to_form(&uncut, body.frame, axis, sections, corners_override.unwrap_or(12), smooth, &what)?
                    }
                };
                (form, holder, way, converted_steps)
            }
            None => {
                let frame = c.frames.get(&self.part).copied().unwrap_or_else(identity);
                let local_mesh = transform_mesh_local(&old_mesh, &frame)?;
                let default_axis = longest_local_axis(&local_mesh);
                let axis = self.opts.checked_axis(default_axis)?;
                let sections = self.opts.checked_sections(3)?;
                let smooth = self.opts.smooth.unwrap_or(false);
                let form = slice_mesh_to_form(&local_mesh, frame, axis, sections, corners_override.unwrap_or(12), smooth, &what)?;
                (form, self.part, identity(), vec![])
            }
        };

        let built = clear_build(&form_base)?;
        let looked = preserve_look(before.design(), &old_mesh, &built.mesh.faces);
        let (mut design, mut told) = replace_geometry(before.design(), self.part, &looked, &ReplaceGeometryOpts::default())?;
        let mut final_steps = converted_steps.clone();
        if !converted_steps.is_empty() {
            let form_with_steps = FormDrawing { steps: converted_steps, ..form_base.clone() };
            let played = play_again(State::new(design, c.clone()), self.part, &looked, &[], &form_base, &form_with_steps)?;
            design = played.state.design().clone();
            final_steps = played.steps;
            told = left_out(told, self.part, played.notes);
        }

        let part = self.part;
        let holder_frame = if frame_holder == part {
            form_base.frame
        } else {
            multiply(&invert_affine(&frame_way)?, &form_base.frame)
        };
        let stored = FormDrawing { frame: holder_frame, steps: final_steps, ..form_base };
        Ok(Made::new(design, told).recording(move |c, _| {
            with_drawing(&c, frame_holder, Some(Drawing::Form(stored)))
        }))
    }
}

// ------------------------------------------------------------------ look preservation

/// Preserves exact uniform flat paint color (when every face of `old` shares a single flat non-textured attr),
/// otherwise falls back to `forms::like` (default plain / hull material).
fn preserve_look(d: &Design, old: &Mesh, faces: &Arc<Mesh>) -> Arc<Mesh> {
    if old.faces() > 0 {
        let first = old.attr(0);
        let uniform = (1..old.faces()).all(|f| old.attr(f) == first);
        if uniform {
            if let Ok(a) = decode_face_attr(first) {
                if a.tex_index.is_none() && a.paint.is_some() {
                    let mut c = Columns::of(faces);
                    c.set_attrs((0..faces.faces()).map(|f| (f, first)));
                    return c.finish(Some(faces));
                }
            }
        }
    }
    like(d, old, faces)
}

// ------------------------------------------------------------------ step conversion

/// Converts `BodyStep`s into `FormStep`s, baking any `BodyStep.cutter` nets into static face cutters.
fn convert_body_steps(steps: &[BodyStep]) -> Result<Vec<FormStep>, SohError> {
    let mut out = Vec::with_capacity(steps.len());
    for s in steps {
        if s.op == SHELL {
            continue;
        }
        let args = if let Some(net) = &s.cutter {
            let baked = solid_value(&body_skin(net)?.faces);
            bake_cutter_arg(&s.op, &s.args, baked)
        } else {
            s.args.clone()
        };
        out.push(FormStep { op: s.op.clone(), args, extra: s.extra.clone() });
    }
    Ok(out)
}

fn bake_cutter_arg(op: &str, args: &[Value], baked: Value) -> Vec<Value> {
    let mut out = args.to_vec();
    if op == "withSymmetry" {
        if let Some(Value::List(inner)) = out.get_mut(1) {
            if let Some(Value::Obj(edit_obj)) = inner.first() {
                let mut new_obj = edit_obj.clone();
                if let Some(Value::List(inner_args)) = edit_obj.get("args") {
                    let mut new_args = inner_args.clone();
                    if new_args.len() > 1 {
                        new_args[1] = baked;
                    }
                    new_obj.insert("args".to_owned(), Value::List(new_args));
                }
                inner[0] = Value::Obj(new_obj);
            }
        }
    } else if out.len() > 1 {
        out[1] = baked;
    }
    out
}

// ------------------------------------------------------------------ Path 1: analytic primitive conversion

fn is_native_axis(kind: PrimitiveKind, axis: Axis) -> bool {
    match kind {
        PrimitiveKind::Box | PrimitiveKind::Sphere => true,
        PrimitiveKind::Cylinder | PrimitiveKind::Cone | PrimitiveKind::Capsule | PrimitiveKind::Wedge => axis == Axis::Z,
        PrimitiveKind::Torus => false,
    }
}

fn local_point_bounds(body: &BodyDrawing) -> Result<[Vec3; 2], SohError> {
    let pts: Vec<Vec3> = body.points.iter().map(|p| p.at).collect();
    let b = box_of(&pts).ok_or_else(|| SohError::new("convertToForm: the primitive body has no points"))?;
    Ok([b.min, b.max])
}

fn place_from_uvw(axes: [usize; 3], u: f64, v: f64, w: f64) -> Vec3 {
    let mut p = [0.0; 3];
    p[axes[0]] = u;
    p[axes[1]] = v;
    p[axes[2]] = w;
    p
}

fn corner_ids(n: usize) -> Vec<Text> {
    (0..n).map(|i| Text::from(format!("c{}", i + 1))).collect()
}

fn section_id(i: usize) -> Text {
    Text::from(format!("s{}", i + 1))
}

fn analytic_form(
    body: &BodyDrawing,
    prim: &BodyPrimitive,
    axis: Axis,
    opts: &ConvertToFormOpts,
    corners_override: Option<usize>,
) -> Result<FormDrawing, SohError> {
    let [lo, hi] = local_point_bounds(body)?;
    let center = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
    let axes = section_axes(axis);
    let [ax_u, ax_v, ax_w] = axes;
    let cu = center[ax_u];
    let cv = center[ax_v];
    let cw = center[ax_w];
    let w_lo = lo[ax_w];
    let w_hi = hi[ax_w];
    let hu = (hi[ax_u] - lo[ax_u]) * 0.5;
    let hv = (hi[ax_v] - lo[ax_v]) * 0.5;

    let default_sections = match prim.kind {
        PrimitiveKind::Sphere | PrimitiveKind::Capsule => 5,
        _ => 3,
    };
    let n_sections = opts.checked_sections(default_sections)?;
    let default_smooth = matches!(prim.kind, PrimitiveKind::Sphere | PrimitiveKind::Capsule);
    let smooth = opts.smooth.unwrap_or(default_smooth);

    let (half, corners, sections) = match prim.kind {
        PrimitiveKind::Box => {
            let can_half = cu.abs() <= 1e-6;
            let mut secs = Vec::with_capacity(n_sections);
            for i in 0..n_sections {
                let t = i as f64 / (n_sections - 1) as f64;
                let w = w_lo + t * (w_hi - w_lo);
                let (places, radii) = if can_half {
                    (vec![place_from_uvw(axes, hu, cv - hv, w), place_from_uvw(axes, hu, cv + hv, w)], vec![0.0, 0.0])
                } else {
                    (
                        vec![
                            place_from_uvw(axes, cu - hu, cv - hv, w),
                            place_from_uvw(axes, cu + hu, cv - hv, w),
                            place_from_uvw(axes, cu + hu, cv + hv, w),
                            place_from_uvw(axes, cu - hu, cv + hv, w),
                        ],
                        vec![0.0; 4],
                    )
                };
                secs.push(FormSection { id: section_id(i), at: w, places, radii, extra: None });
            }
            (can_half, corner_ids(if can_half { 2 } else { 4 }), secs)
        }
        PrimitiveKind::Wedge => {
            let slope = prim.slope.unwrap_or(WedgeSlope::PosX);
            let can_half = cu.abs() <= 1e-6 && matches!(slope, WedgeSlope::PosY | WedgeSlope::NegY);
            let mut secs = Vec::with_capacity(n_sections);
            for i in 0..n_sections {
                let t = i as f64 / (n_sections - 1) as f64;
                let w = w_lo + t * (w_hi - w_lo);
                let (x0, x1, y0, y1) = match slope {
                    WedgeSlope::PosX => (lo[0] + t * (hi[0] - lo[0]), hi[0], lo[1], hi[1]),
                    WedgeSlope::NegX => (lo[0], hi[0] - t * (hi[0] - lo[0]), lo[1], hi[1]),
                    WedgeSlope::PosY => (lo[0], hi[0], lo[1] + t * (hi[1] - lo[1]), hi[1]),
                    WedgeSlope::NegY => (lo[0], hi[0], lo[1], hi[1] - t * (hi[1] - lo[1])),
                };
                let (places, radii) = if can_half {
                    (vec![[x1, y0, w], [x1, y1, w]], vec![0.0, 0.0])
                } else {
                    (vec![[x0, y0, w], [x1, y0, w], [x1, y1, w], [x0, y1, w]], vec![0.0; 4])
                };
                secs.push(FormSection { id: section_id(i), at: w, places, radii, extra: None });
            }
            (can_half, corner_ids(if can_half { 2 } else { 4 }), secs)
        }
        PrimitiveKind::Cylinder | PrimitiveKind::Cone | PrimitiveKind::Sphere | PrimitiveKind::Capsule => {
            let base_r = prim.radius_ft.unwrap_or_else(|| hu.max(hv)).max(1e-4);
            let explicit_poly = prim.sides.map(|s| s as usize).or(corners_override);
            let use_half = explicit_poly.is_none() && cu.abs() <= 1e-6;
            let n_corners = explicit_poly.unwrap_or(2);

            let stations: Vec<(f64, f64)> = match prim.kind {
                PrimitiveKind::Cylinder => (0..n_sections)
                    .map(|i| {
                        let t = i as f64 / (n_sections - 1) as f64;
                        (w_lo + t * (w_hi - w_lo), base_r)
                    })
                    .collect(),
                PrimitiveKind::Cone => (0..n_sections)
                    .map(|i| {
                        let t = i as f64 / (n_sections - 1) as f64;
                        (w_lo + t * (w_hi - w_lo), base_r * (1.0 - t))
                    })
                    .collect(),
                PrimitiveKind::Sphere => (0..n_sections)
                    .map(|i| {
                        let t = -1.0 + 2.0 * i as f64 / (n_sections - 1) as f64;
                        (cw + base_r * t, base_r * (1.0 - t * t).max(0.0).sqrt())
                    })
                    .collect(),
                PrimitiveKind::Capsule => capsule_stations(w_lo, w_hi, base_r, n_sections),
                _ => unreachable!(),
            };

            let mut secs = Vec::with_capacity(stations.len());
            for (i, (w, r)) in stations.into_iter().enumerate() {
                let (places, radii) = if use_half {
                    if r <= 1e-6 {
                        (vec![place_from_uvw(axes, 0.0, cv, w), place_from_uvw(axes, 0.0, cv, w)], vec![0.0, 0.0])
                    } else {
                        (vec![place_from_uvw(axes, r, cv - r, w), place_from_uvw(axes, r, cv + r, w)], vec![r, r])
                    }
                } else {
                    let count = n_corners.max(3);
                    let places: Vec<Vec3> = (0..count)
                        .map(|k| {
                            if r <= 1e-6 {
                                place_from_uvw(axes, cu, cv, w)
                            } else {
                                let a = TAU * k as f64 / count as f64;
                                place_from_uvw(axes, cu + r * cos(a), cv + r * sin(a), w)
                            }
                        })
                        .collect();
                    (places, vec![0.0; count])
                };
                secs.push(FormSection { id: section_id(i), at: w, places, radii, extra: None });
            }
            let cid_count = if use_half { 2 } else { n_corners.max(3) };
            (use_half, corner_ids(cid_count), secs)
        }
        PrimitiveKind::Torus => {
            return Err(SohError::new("A torus loops back on itself and cannot be turned into stacked Loft sections."));
        }
    };

    Ok(FormDrawing {
        axis,
        frame: body.frame,
        corners,
        half,
        sections,
        smooth,
        ends: FormEnds::Both,
        holes: vec![],
        steps: vec![],
        print: Default::default(),
        extra: None,
    })
}

fn capsule_stations(w_lo: f64, w_hi: f64, r: f64, n_sections: usize) -> Vec<(f64, f64)> {
    let h = (w_hi - w_lo).max(2.0 * r);
    let r_eff = r.min(h * 0.5);
    let low_seam = w_lo + r_eff;
    let high_seam = w_hi - r_eff;
    if n_sections == 5 {
        return vec![
            (w_lo, 0.0),
            (low_seam, r_eff),
            ((w_lo + w_hi) * 0.5, r_eff),
            (high_seam, r_eff),
            (w_hi, 0.0),
        ];
    }
    (0..n_sections)
        .map(|i| {
            let t = i as f64 / (n_sections - 1) as f64;
            let w = w_lo + t * (w_hi - w_lo);
            let rad = if w < low_seam {
                let d = low_seam - w;
                (r_eff * r_eff - d * d).max(0.0).sqrt()
            } else if w > high_seam {
                let d = w - high_seam;
                (r_eff * r_eff - d * d).max(0.0).sqrt()
            } else {
                r_eff
            };
            (w, rad)
        })
        .collect()
}

// ------------------------------------------------------------------ Path 2: triangle slicing

fn transform_mesh_local(m: &Arc<Mesh>, frame: &Mat4) -> Result<Arc<Mesh>, SohError> {
    let back = invert_affine(frame)?;
    transform_faces(m, &back)
}

fn longest_local_axis(m: &Mesh) -> Axis {
    let Some(b) = box_of(m.shape.pos.view().iter()) else { return Axis::Z };
    let dx = b.max[0] - b.min[0];
    let dy = b.max[1] - b.min[1];
    let dz = b.max[2] - b.min[2];
    if dx >= dy && dx >= dz {
        Axis::X
    } else if dy >= dz {
        Axis::Y
    } else {
        Axis::Z
    }
}

fn slice_mesh_to_form(
    local_mesh: &Mesh,
    frame: Mat4,
    axis: Axis,
    n_sections: usize,
    n_corners: usize,
    smooth: bool,
    what: &str,
) -> Result<FormDrawing, SohError> {
    let axes = section_axes(axis);
    let along = axes[2];
    let b = box_of(local_mesh.shape.pos.view().iter()).ok_or_else(|| SohError::new(format!("{what}: the part has no faces")))?;
    let w_min = b.min[along];
    let w_max = b.max[along];
    let span = w_max - w_min;
    if !(span > 1e-4) {
        return Err(SohError::new(format!("{what}: the part has no thickness along axis '{}'", axis_name(axis))));
    }
    let inset = 1e-3 * span;
    let w_lo = w_min + inset;
    let w_hi = w_max - inset;

    let tris: Vec<[Vec3; 3]> = local_mesh.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect();
    let mut sections = Vec::with_capacity(n_sections);
    let mut prev_start_angle: Option<f64> = None;

    for i in 0..n_sections {
        let t = i as f64 / (n_sections - 1) as f64;
        let w = w_lo + t * (w_hi - w_lo);
        let loops = extract_slice_loops(&tris, axes, w);
        if loops.is_empty() {
            return Err(SohError::new(format!(
                "{what}: slice at section {} found no closed loop along axis '{}'",
                i + 1,
                axis_name(axis)
            )));
        }
        if loops.len() > 1 {
            return Err(SohError::new(format!(
                "{what}: slice at section {} has {} separate loops; Convert to Loft requires a single closed loop per section",
                i + 1,
                loops.len()
            )));
        }
        let mut ring = loops.into_iter().next().unwrap();
        if area_twice(&ring) < 0.0 {
            ring.reverse();
        }
        let target_angle = prev_start_angle.unwrap_or(0.0);
        let resampled = resample_loop_aligned(&ring, n_corners, target_angle);
        let [cx, cy] = centroid2(&resampled);
        prev_start_angle = Some(atan2(resampled[0][1] - cy, resampled[0][0] - cx));

        let places: Vec<Vec3> = resampled.into_iter().map(|[u, v]| place_from_uvw(axes, u, v, w)).collect();
        sections.push(FormSection {
            id: section_id(i),
            at: w,
            places,
            radii: vec![0.0; n_corners],
            extra: None,
        });
    }

    Ok(FormDrawing {
        axis,
        frame,
        corners: corner_ids(n_corners),
        half: false,
        sections,
        smooth,
        ends: FormEnds::Both,
        holes: vec![],
        steps: vec![],
        print: Default::default(),
        extra: None,
    })
}

fn axis_name(axis: Axis) -> &'static str {
    match axis {
        Axis::X => "x",
        Axis::Y => "y",
        Axis::Z => "z",
    }
}

fn quant_key(p: &Vec2) -> [i64; 2] {
    const SCALE: f64 = 1e4;
    [(p[0] * SCALE).round() as i64, (p[1] * SCALE).round() as i64]
}

fn edge_lerp2(a: &Vec3, b: &Vec3, da: f64, db: f64, axes: [usize; 3]) -> Vec2 {
    let t = (da / (da - db)).clamp(0.0, 1.0);
    // Canonical order ensures shared triangle edges produce identical intersection points.
    let (p0, p1, f) = if to_bits_ord(a) <= to_bits_ord(b) { (a, b, t) } else { (b, a, 1.0 - t) };
    [p0[axes[0]] + (p1[axes[0]] - p0[axes[0]]) * f, p0[axes[1]] + (p1[axes[1]] - p0[axes[1]]) * f]
}

fn to_bits_ord(p: &Vec3) -> [u64; 3] {
    p.map(|x| (x + 0.0).to_bits())
}

/// Extracts closed 2D intersection loops where `tris` cross the plane `p[axes[2]] == w`.
fn extract_slice_loops(tris: &[[Vec3; 3]], axes: [usize; 3], w: f64) -> Vec<Vec<Vec2>> {
    let along = axes[2];
    let mut adj: HashMap<[i64; 2], Vec<[i64; 2]>> = HashMap::new();
    let mut coords: HashMap<[i64; 2], Vec2> = HashMap::new();

    for tri in tris {
        let d = tri.map(|p| {
            let v = p[along] - w;
            if v == 0.0 { 1e-12 } else { v }
        });
        let neg = d.iter().filter(|x| **x < 0.0).count();
        if neg == 0 || neg == 3 {
            continue;
        }
        let mut pts = Vec::with_capacity(2);
        for k in 0..3 {
            let j = (k + 1) % 3;
            if (d[k] < 0.0) != (d[j] < 0.0) {
                pts.push(edge_lerp2(&tri[k], &tri[j], d[k], d[j], axes));
            }
        }
        if pts.len() != 2 {
            continue;
        }
        let k0 = quant_key(&pts[0]);
        let k1 = quant_key(&pts[1]);
        if k0 == k1 {
            continue;
        }
        coords.entry(k0).or_insert(pts[0]);
        coords.entry(k1).or_insert(pts[1]);
        adj.entry(k0).or_default().push(k1);
        adj.entry(k1).or_default().push(k0);
    }

    let mut visited: HashMap<[i64; 2], bool> = HashMap::new();
    let mut keys: Vec<[i64; 2]> = adj.keys().copied().collect();
    keys.sort_unstable();
    let mut loops = Vec::new();

    for start in keys {
        if *visited.get(&start).unwrap_or(&false) {
            continue;
        }
        let mut ring = Vec::new();
        let mut cur = start;
        let mut prev: Option<[i64; 2]> = None;
        loop {
            visited.insert(cur, true);
            ring.push(coords[&cur]);
            let Some(neighbors) = adj.get(&cur) else { break };
            let next = neighbors
                .iter()
                .copied()
                .find(|n| Some(*n) != prev && !*visited.get(n).unwrap_or(&false));
            match next {
                Some(n) => {
                    prev = Some(cur);
                    cur = n;
                }
                None => break,
            }
        }
        if ring.len() >= 3 {
            loops.push(ring);
        }
    }
    loops
}

fn centroid2(pts: &[Vec2]) -> Vec2 {
    if pts.is_empty() {
        return [0.0, 0.0];
    }
    let sx: f64 = pts.iter().map(|p| p[0]).sum();
    let sy: f64 = pts.iter().map(|p| p[1]).sum();
    let inv = 1.0 / pts.len() as f64;
    [sx * inv, sy * inv]
}

fn angle_diff(a: f64, b: f64) -> f64 {
    let mut d = (a - b) % TAU;
    if d > std::f64::consts::PI {
        d -= TAU;
    } else if d < -std::f64::consts::PI {
        d += TAU;
    }
    d.abs()
}

/// Resamples a closed 2D loop to `count` evenly spaced points by arc length,
/// starting from the vertex whose angle from the centroid is closest to `target_angle`.
fn resample_loop_aligned(ring: &[Vec2], count: usize, target_angle: f64) -> Vec<Vec2> {
    let [cx, cy] = centroid2(ring);
    let start_idx = ring
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            let da = angle_diff(atan2(a[1] - cy, a[0] - cx), target_angle);
            let db = angle_diff(atan2(b[1] - cy, b[0] - cx), target_angle);
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })
        .map_or(0, |(i, _)| i);

    let n = ring.len();
    let ordered: Vec<Vec2> = (0..n).map(|k| ring[(start_idx + k) % n]).collect();
    let mut cum = Vec::with_capacity(n + 1);
    cum.push(0.0);
    let mut total = 0.0;
    for i in 0..n {
        let a = ordered[i];
        let b = ordered[(i + 1) % n];
        total += hypot2(b[0] - a[0], b[1] - a[1]);
        cum.push(total);
    }
    if !(total > 0.0) {
        return vec![ordered[0]; count];
    }

    let mut out = Vec::with_capacity(count);
    let mut seg = 0;
    for k in 0..count {
        let target = total * k as f64 / count as f64;
        while seg + 1 < n && cum[seg + 1] < target {
            seg += 1;
        }
        let seg_len = cum[seg + 1] - cum[seg];
        let f = if seg_len > 0.0 { ((target - cum[seg]) / seg_len).clamp(0.0, 1.0) } else { 0.0 };
        let a = ordered[seg];
        let b = ordered[(seg + 1) % n];
        out.push([a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::body::shapes::shape_body;
    use crate::build::hull::forms::{form_state, FormState};
    use crate::build::hull::kernel::{check_closed_solid, signed_volume};
    use crate::companion::drawings::write_drawing;
    use crate::companion::empty_companion;
    use crate::format::design::DesignType;
    use crate::format::new_design::new_design;
    use crate::format::part_types::HULL;
    use crate::format::view::{nums, object, text};
    use crate::model::edit::{self, Budget, Cx, Edit, State};
    use crate::model::mat4::rotation;
    use crate::model::op_table::Side;

    fn run_edit(s: &State, op: &str, args: Vec<Value>) -> State {
        let edit = Edit::read(object([("op", text(op)), ("args", Value::List(args))]), Side::Design, &mut Budget::default()).unwrap();
        let mut cx = Cx::default();
        edit::run(&edit, s, &mut cx).unwrap().state
    }

    fn run_edit_err(s: &State, op: &str, args: Vec<Value>) -> String {
        let edit = Edit::read(object([("op", text(op)), ("args", Value::List(args))]), Side::Design, &mut Budget::default()).unwrap();
        let mut cx = Cx::default();
        edit::run(&edit, s, &mut cx).err().expect("expected error").message
    }

    fn empty_state() -> State {
        State::new(new_design(DesignType::Spacecraft, None).unwrap(), empty_companion())
    }

    fn add_prim(s: &State, kind: &str, args: &[Value], prim: BodyPrimitive) -> (State, PartId) {
        let mut b = shape_body(kind, args).unwrap();
        b.primitive = Some(prim);
        let val = write_drawing(&Drawing::Body(b));
        let s = run_edit(s, "addBody", vec![val]);
        let id = s.design().parts.iter().last().unwrap().id;
        (s, id)
    }

    fn cylinder_prim(r: f64, h: f64, sides: Option<u32>) -> BodyPrimitive {
        BodyPrimitive {
            kind: PrimitiveKind::Cylinder,
            size_ft: None,
            radius_ft: Some(r),
            height_ft: Some(h),
            ring_radius_ft: None,
            tube_radius_ft: None,
            sides,
            axis: Some(Axis::Z),
            slope: None,
        }
    }

    #[test]
    fn convert_round_cylinder_rotated_preserves_frame_and_half_circles() {
        let s = empty_state();
        let (s, id) = add_prim(&s, "cylinder", &[nums(&[0.0, 0.0, 0.0]), Value::Num(2.0), Value::Num(6.0)], cylinder_prim(2.0, 6.0, None));
        // Rotate cylinder so its local Z aligns with ship X.
        let rot = rotation(&[0.0, 1.0, 0.0], 90.0).unwrap();
        let s = run_edit(&s, "transformParts", vec![Value::List(vec![Value::Num(f64::from(id.0))]), nums(&rot)]);
        let frame_before = drawing_of(s.companion(), id).unwrap().body().unwrap().frame;

        let s = run_edit(&s, "convertToForm", vec![Value::Num(f64::from(id.0)), object([])]);
        let f = drawing_of(s.companion(), id).unwrap().form().unwrap();
        assert_eq!(f.axis, Axis::Z);
        assert!(f.half);
        assert_eq!(f.corners.len(), 2);
        assert_eq!(f.sections.len(), 3);
        assert!(!f.smooth);
        assert_eq!(f.frame, frame_before);
        assert!(f.holes.is_empty());
        assert!((f.sections[0].radii[0] - 2.0).abs() < 1e-6);

        let m = crate::geometry::rasterise::part_faces(s.design().parts.held(id).unwrap()).unwrap();
        check_closed_solid("test", m, "converted cylinder").unwrap();
        assert!(signed_volume(m) > 0.0);
        assert_eq!(form_state(s.design(), s.companion(), id).unwrap(), Some(FormState::Drawn));
    }

    #[test]
    fn convert_sided_cylinder_uses_sharp_polygon_corners() {
        let s = empty_state();
        let (s, id) = add_prim(&s, "cylinder", &[nums(&[0.0, 0.0, 0.0]), Value::Num(2.0), Value::Num(4.0), Value::Num(8.0)], cylinder_prim(2.0, 4.0, Some(8)));
        let s = run_edit(&s, "convertToForm", vec![Value::Num(f64::from(id.0))]);
        let f = drawing_of(s.companion(), id).unwrap().form().unwrap();
        assert!(!f.half);
        assert_eq!(f.corners.len(), 8);
        assert!(f.sections.iter().all(|sec| sec.radii.iter().all(|r| *r == 0.0)));
    }

    #[test]
    fn convert_all_six_loftable_primitives_and_refuse_torus() {
        let s = empty_state();
        let cases: Vec<(&str, Vec<Value>, BodyPrimitive, usize, bool)> = vec![
            (
                "box",
                vec![nums(&[-1.0, -2.0, 0.0]), nums(&[1.0, 2.0, 3.0])],
                BodyPrimitive { kind: PrimitiveKind::Box, size_ft: Some([2.0, 4.0, 3.0]), radius_ft: None, height_ft: None, ring_radius_ft: None, tube_radius_ft: None, sides: None, axis: None, slope: None },
                3,
                false,
            ),
            (
                "wedge",
                vec![nums(&[-1.0, -1.0, 0.0]), nums(&[1.0, 1.0, 3.0]), text("x+")],
                BodyPrimitive { kind: PrimitiveKind::Wedge, size_ft: Some([2.0, 2.0, 3.0]), radius_ft: None, height_ft: None, ring_radius_ft: None, tube_radius_ft: None, sides: None, axis: Some(Axis::Z), slope: Some(WedgeSlope::PosX) },
                3,
                false,
            ),
            (
                "cone",
                vec![nums(&[0.0, 0.0, 0.0]), Value::Num(2.0), Value::Num(4.0)],
                BodyPrimitive { kind: PrimitiveKind::Cone, size_ft: None, radius_ft: Some(2.0), height_ft: Some(4.0), ring_radius_ft: None, tube_radius_ft: None, sides: None, axis: Some(Axis::Z), slope: None },
                3,
                false,
            ),
            (
                "sphere",
                vec![nums(&[0.0, 0.0, 0.0]), Value::Num(2.0)],
                BodyPrimitive { kind: PrimitiveKind::Sphere, size_ft: None, radius_ft: Some(2.0), height_ft: None, ring_radius_ft: None, tube_radius_ft: None, sides: None, axis: Some(Axis::Z), slope: None },
                5,
                true,
            ),
            (
                "capsule",
                vec![nums(&[0.0, 0.0, 0.0]), Value::Num(1.5), Value::Num(6.0)],
                BodyPrimitive { kind: PrimitiveKind::Capsule, size_ft: None, radius_ft: Some(1.5), height_ft: Some(6.0), ring_radius_ft: None, tube_radius_ft: None, sides: None, axis: Some(Axis::Z), slope: None },
                5,
                true,
            ),
        ];
        for (kind, args, prim, want_secs, want_smooth) in cases {
            let (s2, id) = add_prim(&s, kind, &args, prim);
            let s2 = run_edit(&s2, "convertToForm", vec![Value::Num(f64::from(id.0))]);
            let f = drawing_of(s2.companion(), id).unwrap().form().unwrap();
            assert_eq!(f.sections.len(), want_secs, "{kind} sections");
            assert_eq!(f.smooth, want_smooth, "{kind} smooth");
            assert_eq!(s2.design().parts.held(id).unwrap().ty, HULL, "{kind} type");
            let m = crate::geometry::rasterise::part_faces(s2.design().parts.held(id).unwrap()).unwrap();
            check_closed_solid("test", m, kind).unwrap();
            assert!(signed_volume(m) > 0.0, "{kind} volume");
        }

        // Torus must be refused cleanly.
        let (st, tid) = add_prim(
            &s,
            "torus",
            &[nums(&[0.0, 0.0, 0.0]), Value::Num(3.0), Value::Num(1.0)],
            BodyPrimitive { kind: PrimitiveKind::Torus, size_ft: None, radius_ft: None, height_ft: None, ring_radius_ft: Some(3.0), tube_radius_ft: Some(1.0), sides: None, axis: Some(Axis::Z), slope: None },
        );
        let msg = run_edit_err(&st, "convertToForm", vec![Value::Num(f64::from(tid.0))]);
        assert!(msg.to_lowercase().contains("torus"), "unexpected refusal: {msg}");
    }

    #[test]
    fn convert_non_native_axis_falls_back_to_triangle_slicing() {
        let s = empty_state();
        let (s, id) = add_prim(&s, "cylinder", &[nums(&[0.0, 0.0, 0.0]), Value::Num(2.0), Value::Num(6.0)], cylinder_prim(2.0, 6.0, None));
        let s = run_edit(&s, "convertToForm", vec![Value::Num(f64::from(id.0)), object([("axis", text("x")), ("sections", Value::Num(4.0)), ("corners", Value::Num(10.0))])]);
        let f = drawing_of(s.companion(), id).unwrap().form().unwrap();
        assert_eq!(f.axis, Axis::X);
        assert_eq!(f.sections.len(), 4);
        assert_eq!(f.corners.len(), 10);
        assert!(!f.half);
    }

    #[test]
    fn convert_raw_mesh_slices_single_loop_and_refuses_multi_loop() {
        let s = empty_state();
        let one_box = object([("shapes", Value::List(vec![object([("shape", text("box")), ("args", Value::List(vec![nums(&[-2.0, -2.0, 0.0]), nums(&[2.0, 2.0, 6.0])]))])]))]);
        let s = run_edit(&s, "addPartOfType", vec![text("Hull"), object([("faces", one_box)])]);
        let id = s.design().parts.get(0).unwrap().id;
        let s = run_edit(&s, "convertToForm", vec![Value::Num(f64::from(id.0))]);
        let f = drawing_of(s.companion(), id).unwrap().form().unwrap();
        assert_eq!(f.sections.len(), 3);
        assert_eq!(f.corners.len(), 12);

        // Two disconnected boxes joined into one Hull must refuse slicing cleanly.
        let s2 = empty_state();
        let box_a = object([("shapes", Value::List(vec![object([("shape", text("box")), ("args", Value::List(vec![nums(&[-4.0, -1.0, 0.0]), nums(&[-2.0, 1.0, 6.0])]))])]))]);
        let box_b = object([("shapes", Value::List(vec![object([("shape", text("box")), ("args", Value::List(vec![nums(&[2.0, -1.0, 0.0]), nums(&[4.0, 1.0, 6.0])]))])]))]);
        let s2 = run_edit(&s2, "addPartOfType", vec![text("Hull"), object([("faces", box_a)])]);
        let a = s2.design().parts.get(0).unwrap().id;
        let s2 = run_edit(&s2, "addPartOfType", vec![text("Hull"), object([("faces", box_b)])]);
        let b = s2.design().parts.get(1).unwrap().id;
        let s2 = run_edit(&s2, "joinParts", vec![Value::Num(f64::from(a.0)), Value::List(vec![Value::Num(f64::from(a.0)), Value::Num(f64::from(b.0))])]);
        let msg = run_edit_err(&s2, "convertToForm", vec![Value::Num(f64::from(a.0)), object([("axis", text("z"))])]);
        assert!(msg.contains("separate loops"), "unexpected refusal: {msg}");
    }

    #[test]
    fn convert_preserves_custom_flat_paint() {
        let s = empty_state();
        let (s, id) = add_prim(&s, "cylinder", &[nums(&[0.0, 0.0, 0.0]), Value::Num(2.0), Value::Num(4.0)], cylinder_prim(2.0, 4.0, None));
        let red = object([("spec", Value::Num(0.0)), ("a", Value::Num(255.0)), ("r", Value::Num(200.0)), ("g", Value::Num(40.0)), ("b", Value::Num(40.0)), ("pad", Value::Num(0.0))]);
        let s = run_edit(&s, "setFaceAttributes", vec![Value::Num(f64::from(id.0)), text("all"), object([("paint", red)])]);
        let before_attr = crate::geometry::rasterise::part_faces(s.design().parts.held(id).unwrap()).unwrap().attr(0).to_vec();
        let s = run_edit(&s, "convertToForm", vec![Value::Num(f64::from(id.0))]);
        let after_attr = crate::geometry::rasterise::part_faces(s.design().parts.held(id).unwrap()).unwrap().attr(0).to_vec();
        assert_eq!(after_attr, before_attr);
    }

    #[test]
    fn convert_cut_body_replays_step_without_double_cutting() {
        let s = empty_state();
        let b = shape_body("box", &[nums(&[-3.0, -3.0, 0.0]), nums(&[3.0, 3.0, 6.0])]).unwrap();
        let val = write_drawing(&Drawing::Body(b));
        let s = run_edit(&s, "addBody", vec![val]);
        let id = s.design().parts.get(0).unwrap().id;
        // Cut a small notch on the +X side.
        let cutter = object([("shapes", Value::List(vec![object([("shape", text("box")), ("args", Value::List(vec![nums(&[2.0, -1.0, 2.0]), nums(&[4.0, 1.0, 4.0])]))])]))]);
        let s = run_edit(&s, "cutPart", vec![Value::Num(f64::from(id.0)), cutter, object([("mode", text("subtract"))])]);
        let body_before = drawing_of(s.companion(), id).unwrap().body().unwrap();
        assert_eq!(body_before.steps.len(), 1);
        let vol_before = signed_volume(crate::geometry::rasterise::part_faces(s.design().parts.held(id).unwrap()).unwrap());

        let s = run_edit(&s, "convertToForm", vec![Value::Num(f64::from(id.0)), object([("axis", text("z")), ("sections", Value::Num(3.0)), ("corners", Value::Num(8.0))])]);
        let f = drawing_of(s.companion(), id).unwrap().form().unwrap();
        assert_eq!(f.steps.len(), 1);
        let vol_after = signed_volume(crate::geometry::rasterise::part_faces(s.design().parts.held(id).unwrap()).unwrap());
        assert!((vol_after - vol_before).abs() < 2.0, "volume mismatch before={vol_before} after={vol_after}");
    }
}
