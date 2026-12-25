// SPDX-License-Identifier: MIT
//! splitLengthwise (texture/split.ts): wide faces of a part divided into strips along its length (strips.rs), so a texture
//! that follows its sides runs straight.

use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangle_count, triangles};
use crate::format::errors::SohError;
use crate::format::parts::PartKind;
use crate::given::{AxisOrDirection, MeshFace, OrAuto};
use crate::js::jsnum::{js_round, to_js_string};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::model::args::{field, FromValue};
use crate::model::commands::{motions_with_reseats, write_mesh_faces, MeshFaces};
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::charts::{face_geom, face_keys, layout_wrapped, outline_of, ChartFace, LayoutChartsGiven};
use crate::texture::mesh2d::{local_at, stretch_of};
use crate::texture::strips::{divide_lengthwise, TriangleLimit, MAX_STRIPS};
use crate::texture::uv::{axis_direction, direction_of, resolve_selection, UvSelection, DEFAULT_CREASE_DEG};
use crate::texture::wrap::{find_axis, WrapOptions, NOTED_STRETCH};
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("splitLengthwise", |a, _| {
        let opts = a.typed_or_default(1, "opts")?;
        Ok(Arc::new(SplitLengthwise { sel: crate::texture::uv::given_selection(a.value(0)?), opts }))
    });
}

const SPLIT: &str = "can't split faces lengthwise";

#[derive(Clone, Default)]
pub struct SplitLengthwiseOptions {
    /// How many strips each face is divided into, 2 to 16; or 'auto' (the default), as few as keep a texture straight.
    pub strips: Option<OrAuto>,
    /// The axis along the part, 'x', 'y', 'z' or a direction; found when not given.
    pub axis: Option<AxisOrDirection>,
}

impl SplitLengthwiseOptions {
    /// The strips and the axis, or why they can't be.
    fn check(&self) -> Result<(OrAuto, Option<Vec3>), SohError> {
        let strips = self.strips.unwrap_or(OrAuto::Auto);
        if matches!(strips, OrAuto::Is(n) if n.fract() != 0.0 || !(2.0..=MAX_STRIPS).contains(&n)) {
            return Err(SohError::new(format!("{SPLIT}: strips must be 'auto' or a whole number from 2 to {}", to_js_string(MAX_STRIPS))));
        }
        let axis = self.axis.as_ref().map(|a| direction_of(a).ok_or_else(|| SohError::new(format!("{SPLIT}: axis must be 'x', 'y', 'z' or a direction [x, y, z]"))));
        Ok((strips, axis.transpose()?))
    }
}

/// splitLengthwise(faces, { strips?, axis? }): divides the flat four-sided faces chosen (as autoUV chooses them) into
/// strips along the part's length. Its notes say what was split, what was left and why, and when the split makes a wrap
/// with keepShape stretch more than before.
#[derive(Clone)]
pub struct SplitLengthwise {
    pub sel: Vec<UvSelection>,
    pub opts: SplitLengthwiseOptions,
}

impl Op for SplitLengthwise {
    fn label(&self) -> String {
        "Split faces lengthwise".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let (strips, given) = self.opts.check()?;
        let mut writes = vec![];
        let mut notes = vec![];
        // The triangles the split adds, over every part it divides: at most MAX_SHAPE_TRIANGLES in one call, counted before
        // each part's faces are made (a face may become up to 16 strips, so a whole hull could grow many times).
        let mut added = 0.0;
        for m in resolve_selection(d, &self.sel, SPLIT)? {
            if m.picked.is_empty() {
                continue;
            }
            if d.parts.held(m.part).is_some_and(|p| p.kind() == PartKind::Quad) {
                return Err(SohError::new(format!("{SPLIT}: part {} is a single quad, which can't hold more triangles", m.part)));
            }
            let item = |i: &u32| ChartFace {
                face: MeshFace { mesh: m.faces.clone(), face: *i },
                g: face_geom((&m.faces, *i)),
                edges: outline_of((&m.faces, *i)).to_vec(),
                keys: face_keys((&m.faces, *i)),
                size: 0.0,
            };
            let axis = given.unwrap_or_else(|| find_axis(&m.picked.iter().map(item).collect::<Vec<_>>(), &[]));
            let had = f64::from(triangle_count(&m.faces));
            let limit = TriangleLimit {
                max: had + max_shape_triangles() - added,
                refuse: Box::new(move |n| over_budget(SPLIT, &format!("the split would add {} in all", triangles(added + n - had)), Some(". Split fewer faces at a time, or into fewer strips. Nothing was changed"), None)),
            };
            let r = divide_lengthwise(&m.faces, &m.picked, &axis, strips, Some(&limit))?;
            added += f64::from(triangle_count(&r.faces)) - had;
            let name = format!("part {}{}", m.part, m.state.map_or_else(String::new, |s| format!(" state {s}")));
            let mut why: JsMap<&str, u32> = JsMap::new();
            for l in &r.left {
                *why.get_or_set(&l.why, || 0) += 1;
            }
            let left: Vec<String> = why.iter().map(|(w, n)| format!("{n} ({w})")).collect();
            notes.push(format!(
                "{name}: {} of {} faces split{}{}",
                r.split.len(),
                m.picked.len(),
                if r.fitted.is_empty() { String::new() } else { format!("; {} beside them took corners on their edges", r.fitted.len()) },
                if left.is_empty() { String::new() } else { format!("; left: {}", left.join(", ")) }
            ));
            if r.split.is_empty() {
                continue;
            }
            if let (Some(was), Some(is)) = (wrap_trial(&m.faces, &m.picked, given), wrap_trial(&r.faces, &m.picked, given)) {
                if is.smeared > was.smeared + SMEAR_NOTED_SQFT {
                    let n = |x: f64| to_js_string(js_round(x));
                    notes.push(format!(
                        "{name}: so split, a wrap with keepShape stretches {} sq ft past {} ({} as it was) and breaks {} ft of gentle bends ({} as it was): undo it if the stretch shows more",
                        n(is.smeared),
                        to_js_string(NOTED_STRETCH),
                        n(was.smeared),
                        n(is.gentle_ft),
                        n(was.gentle_ft)
                    ));
                }
            }
            writes.push(MeshFaces { part: m.part, state: m.state, faces: r.faces });
        }
        let r = write_mesh_faces(d, &writes)?;
        let motions = motions_with_reseats(d, &r.design, vec![]);
        Ok(Made::new(r.design, r.change.with_notes(notes)).moving(motions))
    }
}

/// The repeat the trial wrap is laid at, in feet, and how much more smearing than before is worth a note, in square feet.
const TRIAL_TILE_FT: f64 = 24.0;
const SMEAR_NOTED_SQFT: f64 = 10.0;

struct Trial {
    smeared: f64,
    gentle_ft: f64,
}

/// What a wrap with keepShape makes of the faces: the area stretched past NOTED_STRETCH and the gentle bends it breaks on.
/// None when they can't be wrapped.
fn wrap_trial(m: &Arc<Mesh>, faces: &[u32], axis: Option<Vec3>) -> Option<Trial> {
    let items: Vec<LayoutChartsGiven> = faces.iter().map(|f| LayoutChartsGiven { face: MeshFace { mesh: m.clone(), face: *f } }).collect();
    let o = WrapOptions { tile_ft: TRIAL_TILE_FT, crease_deg: DEFAULT_CREASE_DEG, axis, seam: None, repeats: None, even_density: None, keep_shape: Some(true) };
    let w = layout_wrapped(&items, &o, None).ok()?;
    let mut smeared = 0.0;
    for (i, f) in faces.iter().enumerate() {
        let n = face_geom((m, *f)).normal;
        for (t, uv) in m.shape.pos.view().tris_of(m.tris(*f)).zip(w.layout.get(&(i as u32)).into_iter().flatten()) {
            if let Some(l) = local_at(t, &n).filter(|l| stretch_of(l, uv).abs() - 1.0 > NOTED_STRETCH) {
                smeared += l.area;
            }
        }
    }
    Some(Trial { smeared, gentle_ft: w.gentle_ft })
}

impl FromValue for SplitLengthwiseOptions {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else { return Err(SohError::new(format!("{SPLIT}: the options must be {{ strips?, axis? }}"))) };
        let strips = match field(m, "strips") {
            None | Some(Value::Null) => None,
            Some(Value::Str(s)) if s == "auto" => Some(OrAuto::Auto),
            Some(Value::Num(n)) => Some(OrAuto::Is(*n)),
            // Refused by `check`.
            Some(_) => Some(OrAuto::Is(f64::NAN)),
        };
        let axis = field(m, "axis").map(|v| AxisOrDirection::Direction(axis_direction(v).unwrap_or([0.0; 3])));
        let o = SplitLengthwiseOptions { strips, axis };
        o.check()?;
        Ok(o)
    }
}
