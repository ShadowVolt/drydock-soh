// SPDX-License-Identifier: MIT
//! The hull tools as edits (build/hull/edits.ts): each finds its part, runs its tool on the part's faces, holds the result to
//! the most triangles a design may have, and says in notes what it did.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub(crate) use crate::geometry::rasterise::part_faces as own_mesh;
use crate::build::body::tools::{in_ship, OnNet, Tool};
use crate::build::fresh_look::{all_plain, is_plain, on_hull_material, HULL_SLOT};
use crate::build::hull::array::{checked_array, clear_negative_zero, meeting_copies, ArraySpec, ArraySpecLine, ArraySpecRadial, CheckedArray};
use crate::build::hull::bevel::bevel_as;
use crate::build::hull::bevel::common::{BevelOptions, BevelOptionsProfile};
use crate::build::hull::bevel::select::EdgeSelector;
use crate::build::hull::both_sides::copy_across;
use crate::build::hull::contacts::metric;
use crate::build::hull::cut_opens::opened_by_slip;
use crate::build::hull::cut_told::cut_told;
use crate::build::hull::boolean::{boolean_under, BooleanMode, BooleanOptions, BooleanOptionsNewFaces, THIN_FLOOR_FT};
use crate::build::hull::bridge::{bridge_faces, BridgeEndFaces, BridgeOptions};
use crate::build::hull::decimate::{check_decimate_options, decimate_meshes, split_share, surface_distance, target_count, DecimateMeshesOpts, DecimatePlan, DecimatePlanForm, DecimateStop};
use crate::build::hull::deform::{deform_faces, read_deform, DeformRange, DeformSpec, DeformSpecTaperScale};
use crate::build::hull::delete::delete_faces;
use crate::build::hull::dissolve::{dissolve_faces, DissolvedForm};
use crate::build::hull::elements::MeshElements;
use crate::build::hull::extrude_edges::{extrude_edges_as, ExtrudeEdgesOptions, EXTRUDE_FIN_NOTE};
use crate::build::hull::faces::faces_of;
use crate::build::hull::fillet::{fillet_faces, fillet_floor};
use crate::build::hull::fillet_trim::{ft_text, read_fillet_options, FilletOptions};
use crate::build::hull::lying::Diagonals;
use crate::build::hull::forms::{loft_as_form, lost_cuts, open_notes, sections_from_now};
use crate::build::hull::frames::{point_text, Frame};
use crate::build::hull::inset::{inset_as, InsetOptions, InsetOptionsMode};
use crate::build::hull::hints::builds_hint;
use crate::build::hull::kernel::{closest_on_tri, mesh_faces, snap_text, to_mesh, HullMesh, Tri, TriGrid, SNAP_FT};
use crate::build::hull::loft::{section_loft, LoftCommon, LoftForm, LoftFrame, SectionLoftSpec};
use crate::build::hull::loft_jumps::loft_jumps;
use crate::build::hull::loft_round::rounded;
use crate::build::hull::loop_cut::{loop_cut_as, LoopCutOptions};
use crate::build::hull::merge::{merge_by_distance_faces, merge_distance_options, merge_options, merge_points_faces, none_closer_short, none_closer_text, MergeAt, MergeResult};
use crate::build::hull::merge_flat::{merge_flat_touched, MergeFlatOptions};
use crate::build::hull::move_elements::{move_elements_faces, move_options, MoveElementsFacesResult, MoveOptions};
use crate::build::hull::plate_patch::{plate_sizes, PlateSpec};
use crate::build::hull::plates::{host_probe, plan_plate, plate_notes, shell_of, MAX_PLATES};
use crate::build::hull::profiles::{read_profile, ProfileSpec};
use crate::build::hull::push_pull::{metres, push_pull_as, settled, tri_of, PushPullOptions, FT_TO_M};
use crate::build::hull::quads::quad_pairs;
use crate::build::hull::select::{edge_resolver, resolve_faces, EdgeRef, EdgeResolver, FaceSelector};
use crate::build::hull::shell::{shell_faces, ShellOptions, ShellOptionsSide};
use crate::build::hull::slice::{json_text, slice_as, Plane, SliceOptions};
use crate::build::hull::steps::cut_already;
use crate::build::hull::subdivide::{check_subdivide_budget, levels_text, subdivide_counts, subdivide_mesh_faces, subdivide_options, subdivided_total, BudgetPart, Checked, SubdivideOptions};
use crate::build::hull::symmetry::{check_symmetry, crossing_of, plane_text, side_text, symmetrize_faces, Symmetry, SymmetrySpec};
use crate::build::hull::welded_view::welded_view;
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::build::rooms::InTurnResult;
use crate::build::shapes::mirror;
use crate::build::tiles_kept::{tiles_kept, Went};
use crate::checks::data::MAX_MEMORY_BYTES;
use crate::checks::memory::estimate_memory_usage;
use crate::checks::report::box_of_faces;
use crate::companion::links::{link_copies, linkable};
use crate::companion::placed_props::{placed_link_refusal, placed_of};
use crate::companion::Companion;
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, over_game_limit_note, triangles};
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::part_types::{HULL, MESH, WINDOW};
use crate::format::parts::{Part, PartBody, PartId, PartKind, StateId};
use crate::interior::cuts::{has_link_holes, same_face, with_walls_whole};
use crate::geometry::voids::open_edges;
use crate::companion::drawings::{drawing_of, with_drawing, Drawing};
use crate::given::{plural, AxisOrDirection, Twin, TypeOrName};
use crate::js::jsmath::{hypot3, pow};
use crate::js::jsnum::{js_max, js_min, js_round, js_sign, parse_js_number, to_js_string, to_locale_en_us, to_precision};
use crate::js::json::Map;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::{cutter_faces, FromValue};
use crate::model::body_common::describe_part;
use crate::model::change::{ChangeEvent, NoteWarning};
use crate::model::commands::{add_part, copy_part_as, delete_part, duplicate_part, max_new_part_id, max_parts, mesh_of_faces, motions_by_place, motions_with_reseats, patch_faces, replace_geometry, AttrPatch, ReplaceGeometryOpts};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::hull_motion::{HullMotion, MadeFrom};
use crate::model::mat4::Mat4;
use crate::model::names::{check_names, check_options};
use crate::format::build::next_part_id;
use crate::format::design::Design;
use crate::model::symmetry_follow::copy_symmetry;
use crate::model::transform::can_transform;
use crate::planned::Makers;
use crate::texture::continue_uv::{continue_uv_on, made_off_surface, ContinueUVOnO};
use crate::vec3::{cross, distance_hypot, dot, sub, Bounds, Moved, Vec3};
use crate::wire::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("addSectionLoft", |a, _| {
        let what = "can't loft a hull section";
        let (state, opts): (Option<StateId>, HullPartOptions) = typed_or_default_with_state(a.value(1)?, what)?;
        let op = AddSectionLoft { spec: a.typed(0, "spec")?, opts };
        Ok(match state {
            None => Arc::new(op),
            Some(state) => Arc::new(AddSectionLoftAtState { inner: op, state }),
        })
    });
    makers.add("slicePart", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't slice part {id}");
        let (state, opts) = typed_or_default_with_state(a.value(2)?, &what)?;
        Ok(Arc::new(SlicePart { id, plane: a.typed(1, &what)?, opts, state }))
    });
    makers.add("cutPart", |a, budget| {
        let id = a.id(0)?;
        let what = format!("can't cut part {id}");
        let given = a.value(1)?.unwrap_or(Value::Undef);
        let faces = cutter_faces(&given, budget)?;
        let (state, raw_opts) = take_state_opt(&a.value(2)?.unwrap_or(Value::Undef), &what)?;
        let opts = CutOptions::from_value(&raw_opts, &what)?;
        let cutter = match faces {
            Some(faces) => CutterSpec::Faces { faces },
            None => CutterSpec::from_value(&given, &what)?,
        };
        let op = CutPart { id, cutter, opts };
        Ok(match state {
            None => Arc::new(op),
            Some(state) => Arc::new(CutPartAtState { inner: op, state }),
        })
    });
    makers.add("addPlates", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't add plates on part {id}");
        // The options before the plates, so the one of two mistakes named is the one the original names.
        let (state, opts) = typed_or_default_with_state(a.value(2)?, &what)?;
        Ok(Arc::new(AddPlates { host: id, plates: read_plates(a.value(1)?.as_ref(), &what)?, opts, state }))
    });
    makers.add("loopCut", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't loop cut part {id}");
        let (state, opts) = typed_or_default_with_state(a.value(2)?, &what)?;
        Ok(Arc::new(LoopCut { id, edge: a.typed(1, &what)?, opts, state }))
    });
    makers.add("pushPull", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't push or pull part {id}");
        let (state, raw_opts) = take_state_opt(&a.value(2)?.unwrap_or(Value::Undef), &what)?;
        Ok(Arc::new(PushPull { id, region: a.typed(1, &what)?, opts: PushPullOptions::from_value(&raw_opts, &what)?, state }))
    });
    makers.add("inset", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't inset part {id}");
        let (state, raw_opts) = take_state_opt(&a.value(2)?.unwrap_or(Value::Undef), &what)?;
        Ok(Arc::new(Inset { id, region: a.typed(1, &what)?, opts: InsetOptions::from_value(&raw_opts, &what)?, state }))
    });
    makers.add("subdivideParts", |a, _| {
        let ids = a.ids(0)?;
        let what = format!("can't subdivide {}", named(&once(&ids)));
        let (state, opts) = take_state_opt(&a.value(1)?.unwrap_or(Value::Undef), &what)?;
        let checked = subdivide_options(&opts, &what)?;
        let opts = if opts == Value::Undef { SubdivideOptions::default() } else { SubdivideOptions::from_value(&opts, &what)? };
        Ok(Arc::new(SubdivideParts { ids, opts, checked, state }))
    });
    makers.add("bevelEdges", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't bevel part {id}");
        let (state, raw_opts) = take_state_opt(&a.value(2)?.unwrap_or(Value::Undef), &what)?;
        Ok(Arc::new(BevelEdges { id, edges: a.typed(1, &what)?, opts: BevelOptions::from_value(&raw_opts, &what)?, state }))
    });
    makers.add("filletParts", |a, _| {
        let (one, two) = (a.id(0)?, a.id(1)?);
        let what = format!("can't fillet parts {one} and {two}");
        let (state, raw_opts) = take_state_opt(&a.value(2)?.unwrap_or(Value::Undef), &what)?;
        let opts = read_fillet_options(&raw_opts, &what)?;
        Ok(Arc::new(FilletParts { a: one, b: two, opts, state }))
    });
    makers.add("bridge", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't bridge part {id}");
        let end_a: BridgeEnd = a.typed(1, &format!("{what}: endA"))?;
        end_a_is_ours(id, &end_a)?;
        let end_b = a.typed(2, &format!("{what}: endB"))?;
        let (state, opts) = typed_or_default_with_state(a.value(3)?, &what)?;
        Ok(Arc::new(Bridge { id, end_a, end_b, opts, state }))
    });
    makers.add("symmetrizePart", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't symmetrize part {id}");
        let (state, sym) = take_state_opt(&a.value(1)?.unwrap_or(Value::Undef), &what)?;
        let op = SymmetrizePart { id, s: check_symmetry(&sym, &what)?, sym: SymmetrySpec::from_value(&sym, &what)? };
        Ok(match state {
            None => Arc::new(op),
            Some(state) => Arc::new(SymmetrizePartAtState { inner: op, state }),
        })
    });
    makers.add("arrayPart", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't array part {id}");
        let (state, opts) = typed_or_default_with_state(a.value(2)?, &what)?;
        Ok(Arc::new(ArrayPart { id, spec: a.typed(1, &what)?, opts, state }))
    });
    makers.add("deformPart", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't deform part {id}");
        let (deform, raw_range) = (a.value(1)?.unwrap_or(Value::Undef), a.value(2)?.unwrap_or(Value::Undef));
        let (state, range) = take_state_opt(&raw_range, &what)?;
        let (deform, range) = read_deform(&deform, &range, &what)?;
        Ok(Arc::new(DeformPart { id, deform, range, state }))
    });
    makers.add("decimateParts", |a, _| {
        let ids = a.ids(0)?;
        let what = format!("can't decimate {}", named(&once(&ids)));
        let (state, opts) = take_state_opt(&a.value(1)?.unwrap_or(Value::Undef), &what)?;
        let plan = check_decimate_options(&opts, &what, Some(&["keepJoins"]))?;
        let keep = if let Value::Obj(o) = &opts { given(o, "keepJoins") } else { None };
        let keep_joins = match keep {
            None => true,
            Some(Value::Bool(b)) => *b,
            v => return Err(SohError::new(format!("{what}: keepJoins must be true or false, got {}", json_text(v)))),
        };
        Ok(Arc::new(DecimateParts { ids, plan, keep_joins, state }))
    });
    makers.add("shellPart", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't shell part {id}");
        let (state, raw_opts) = take_state_opt(&a.value(1)?.unwrap_or(Value::Undef), &what)?;
        Ok(Arc::new(ShellPart { id, opts: ShellOptions::from_value(&raw_opts, &what)?, state }))
    });
    makers.add("moveElements", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't move points of part {id}");
        let elements = a.typed(1, &what)?;
        let matrix = a.matrix(2)?;
        super::move_elements::check_affine(&Value::List(matrix.iter().map(|x| Value::Num(*x)).collect()), &what)?;
        let (state, raw_opts) = take_state_opt(&a.value(3)?.unwrap_or(Value::Undef), &what)?;
        Ok(Arc::new(MoveElements { id, elements, matrix, opts: move_options(&raw_opts, &what)?, state }))
    });
    makers.add("mergePoints", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't merge points of part {id}");
        let (state, raw_opts) = take_state_opt(&a.value(2)?.unwrap_or(Value::Undef), &what)?;
        Ok(Arc::new(MergePoints { id, elements: a.typed(1, &what)?, opts: MergePointsOpts::from_value(&raw_opts, &what)?, state }))
    });
    makers.add("mergeByDistance", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't merge by distance in part {id}");
        let (state, raw_opts) = take_state_opt(&a.value(1)?.unwrap_or(Value::Undef), &what)?;
        Ok(Arc::new(MergeByDistance { id, opts: MergeByDistanceOpts::from_value(&raw_opts, &what)?, state }))
    });
    makers.add("dissolve", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't dissolve in part {id}");
        let (state, rest) = take_state_opt(&a.value(2)?.unwrap_or(Value::Undef), &what)?;
        check_options(Some(&rest), &[], "the options", &what, &[], None)?;
        Ok(Arc::new(Dissolve { id, elements: a.typed(1, &what)?, state }))
    });
    makers.add("deleteElements", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't delete in part {id}");
        let (state, rest) = take_state_opt(&a.value(2)?.unwrap_or(Value::Undef), &what)?;
        check_options(Some(&rest), &[], "the options", &what, &[], None)?;
        Ok(Arc::new(DeleteElements { id, elements: a.typed(1, &what)?, state }))
    });
    makers.add("extrudeEdges", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't extrude edges of part {id}");
        let (state, raw_opts) = take_state_opt(&a.value(2)?.unwrap_or(Value::Undef), &what)?;
        Ok(Arc::new(ExtrudeEdges { id, elements: a.typed(1, &what)?, opts: ExtrudeEdgesOptions::from_value(&raw_opts, &what)?, state }))
    });
}

/// What a part made by a hull edit is, and where it goes.
#[derive(Clone, Default)]
pub struct HullPartOptions {
    /// 'Hull' (the default), which blocks walking and holds the ship's volume, or 'Mesh', which does neither.
    pub ty: Option<HullPartOptionsType>,
    /// The new part's group name.
    pub group: Option<String>,
    /// A Hull or Mesh part whose faces the result takes, in place of a new part; it keeps its id, type and group.
    pub replace: Option<PartId>,
    /// Give every face one flat color and no texture instead of the hull material.
    pub flat_color: Option<bool>,
    /// With `replace`, clear any recorded cuts on the replaced form.
    pub clear_cuts: Option<bool>,
}

named! {
    /// The type of a part made by a hull edit.
    pub enum HullPartOptionsType {
        Hull = "Hull",
        Mesh = "Mesh",
    }
}

/// What a cut cuts with: faces (a closed solid; the api builds them from `{ shapes }` for a caller with only JSON), a Hull or Mesh part of the design, or a section `profile` on `frame` made into a prism square to the frame, running ...
#[derive(Clone)]
pub enum CutterSpec {
    Faces { faces: Arc<Mesh> },
    Part { part: PartId },
    ProfileFrame { profile: ProfileSpec, frame: Frame, depth: f64, standoff: Option<f64> },
}

/// How cutPart cuts.
#[derive(Clone)]
pub struct CutOptions {
    pub mode: CutOptionsMode,
    pub face_attributes: Option<AttrPatch>,
    pub keep_cutter: Option<bool>,
    pub merge_flat: Option<CutOptionsMergeFlat>,
}

named! {
    /// What a cut leaves.
    pub enum CutOptionsMode {
        Pocket = "pocket",
        Hole = "hole",
        Subtract = "subtract",
        Intersect = "intersect",
        Union = "union",
    }
}

/// How cutPart cuts.
#[derive(Clone)]
pub enum CutOptionsMergeFlat {
    Flag(bool),
    MaxDeg { max_deg: f64 },
}

/// Where addPlates puts the plates, and how their faces look.
#[derive(Clone, Default)]
pub struct PlatesOptions {
    pub into: Option<PartId>,
    pub group: Option<String>,
    pub face_attributes: Option<AttrPatch>,
}

/// One end of a bridge, as the edit takes it: faces of a part that a FaceSelector picks (removed, the boundary of them the end's loop), or the opening through an edge (EdgeRef); on part `part`, or on the part being edited when left ...
#[derive(Clone)]
pub enum BridgeEnd {
    Region { part: Option<PartId>, region: FaceSelector },
    Opening { part: Option<PartId>, opening: EdgeRef },
}

#[derive(Clone, Default)]
pub struct ArrayPartOpts {
    pub into: Option<ArrayPartOptsInto>,
    pub linked: Option<bool>,
}

named! {
    pub enum ArrayPartOptsInto {
        Parts = "parts",
        Same = "same",
    }
}

#[derive(Clone)]
pub struct MergePointsOpts {
    pub at: MergeAt,
}

#[derive(Clone)]
pub struct MergeByDistanceOpts {
    pub distance_ft: f64,
    pub elements: Option<MeshElements>,
}

// ------------------------------------------------------------------ what the edits share

fn tris(m: &Mesh) -> f64 {
    (m.corners_len() / 3) as f64
}

fn count(n: f64, one: &str) -> String {
    plural(n, one, &format!("{one}s"))
}

/// "1, 3 and 8".
fn and_list<T: ToString>(xs: &[T]) -> String {
    let xs: Vec<String> = xs.iter().map(T::to_string).collect();
    match xs.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => xs.concat(),
    }
}

/// A point by its numbers, to find that very point; -0 is 0.
fn key(p: &Vec3) -> [u64; 3] {
    p.map(|x| (x + 0.0).to_bits())
}

fn pairs(moved: &[Moved]) -> Vec<[Vec3; 2]> {
    moved.iter().map(|m| [m.from, m.to]).collect()
}

/// The faces of a Hull or Mesh part; None for any other.
fn hull_mesh(p: &Part) -> Option<&Arc<Mesh>> {
    own_mesh(p).filter(|_| matches!(p.ty, HULL | MESH | WINDOW))
}

/// Extracts an optional `state` integer field from an options object `v`, returning `(state, value_without_state)`.
/// Lets topology ops accept `opts.state` without widening external option parsers.
pub(crate) fn take_state_opt(v: &Value, place: &str) -> Result<(Option<StateId>, Value), SohError> {
    let Value::Obj(o) = v else { return Ok((None, v.clone())) };
    let Some(raw) = o.get("state") else { return Ok((None, v.clone())) };
    let state = match raw {
        Value::Null | Value::Undef => None,
        other => Some(StateId::from_value(other, place)?),
    };
    let mut rest = Map::new();
    for (k, val) in o.iter() {
        if k != "state" {
            rest.insert(k.to_string(), val.clone());
        }
    }
    Ok((state, Value::Obj(rest)))
}

fn typed_or_default_with_state<T: FromValue + Default>(v: Option<Value>, place: &str) -> Result<(Option<StateId>, T), SohError> {
    let Some(v) = v else { return Ok((None, T::default())) };
    let (state, rest) = take_state_opt(&v, place)?;
    Ok((state, T::from_value(&rest, place)?))
}

/// The faces of the part the game holds under `id`, accepting any `PartKind::List` part or the active state of any
/// `PartKind::State` part. Anything else is refused, naming it. `what` begins the refusal.
pub(crate) fn editable_part<'d>(d: &'d Arc<Design>, id: PartId, what: &str) -> Result<&'d Arc<Mesh>, SohError> {
    editable_part_state(d, id, None, what).map(|(m, _)| m)
}

/// The faces of the part the game holds under `id`:
/// - Any `PartKind::List` part (including `Decal`, `LightLens`, `NavLightLens`, `RotatingBeaconLens`, `StrobeLens`,
///   `EnvironmentVoid`, voids, barriers, `Hull`, `Mesh`, `Window`, `Room`), returning `(mesh, None)`.
/// - Any `PartKind::State` part (`Door`, `LandingGear`, `Lift`, `Turret`), resolving `state.unwrap_or(s.current)` and
///   returning `(mesh_of_state, Some(st))`.
/// Refuses `PartKind::Quad`, `PartKind::Path`, missing parts, missing states, or passing `state` on a `List` part.
pub(crate) fn editable_part_state<'d>(d: &'d Arc<Design>, id: PartId, state: Option<StateId>, what: &str) -> Result<(&'d Arc<Mesh>, Option<StateId>), SohError> {
    let Some(p) = d.parts.held(id) else { return Err(SohError::new(format!("{what}: there is no part {id} in this design"))) };
    match p.kind() {
        PartKind::List => {
            if state.is_some() {
                return Err(SohError::new(format!("{what}: {} has no states (only doors, landing gear, lifts and turrets do)", describe_part(p))));
            }
            let mesh = own_mesh(p).ok_or_else(|| SohError::new(format!("{what}: {} has no editable faces", describe_part(p))))?;
            Ok((mesh, None))
        }
        PartKind::State => {
            let s = crate::model::state_parts::decode_state_meshes(p)
                .map_err(|e| SohError::new(format!("{what}: {}", e.message)))?
                .ok_or_else(|| SohError::new(format!("{what}: {} has no editable state meshes", describe_part(p))))?;
            let st = state.unwrap_or(s.current);
            let mesh = s.meshes.iter().find(|m| m.state == st).map(|m| &m.mesh).ok_or_else(|| {
                let has: Vec<String> = s.meshes.iter().map(|m| m.state.to_string()).collect();
                SohError::new(format!("{what}: {} has no state {st}; its states are {}", describe_part(p), if has.is_empty() { "none".to_owned() } else { has.join(", ") }))
            })?;
            Ok((mesh, Some(st)))
        }
        PartKind::Quad => Err(SohError::new(format!("{what}: {} is a single-quad part; topology tools require a face-list or state-mesh part", describe_part(p)))),
        PartKind::Path => Err(SohError::new(format!("{what}: {} is a path part and has no faces to edit", describe_part(p)))),
    }
}

/// The triangles of the design's parts, but for some of them.
fn others(d: &Design, but: &[PartId]) -> f64 {
    d.parts.iter().filter(|p| !but.contains(&p.id)).filter_map(|p| own_mesh(p)).fold(0.0, |n, m| n + tris(m))
}

/// Refuses an edit that turns `before` triangles into `after` where the design then has too many; one that adds none always goes.
pub(crate) fn check_grown(d: &Design, before: f64, after: f64, what: &str, edit: &str) -> Result<(), SohError> {
    if after > before {
        let total = others(d, &[]) + (after - before);
        if total > max_shape_triangles() {
            return Err(over_budget(what, &format!("{edit} would leave the design with {}", triangles(total)), None, None));
        }
    }
    Ok(())
}

fn no_faces() -> Arc<Mesh> {
    MeshBuilder::new(0, 0).finish(None)
}

/// Meshes one after the other.
fn joined(parts: &[Arc<Mesh>]) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(parts.iter().map(|m| m.corners_len() / 3).sum(), parts.iter().map(|m| m.faces() as usize).sum());
    for m in parts {
        b.copy_faces(m, 0..m.faces());
    }
    b.finish(None)
}

/// The numbers of the faces these stored faces are of (FACES.md), ascending, each once: a note names and counts those.
fn whole_numbers<'f>(m: &Arc<Mesh>, stored: impl IntoIterator<Item = &'f u32>) -> Vec<u32> {
    let faces = faces_of(welded_view(m));
    let mut out: Vec<u32> = stored.into_iter().map(|f| faces.of(*f).map_or(*f, |x| x.number)).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The faces of `out` that aren't among `given`, every value the same: those a cut made or rebuilt.
fn new_faces_of(given: &Mesh, out: &Mesh) -> JsSet<u32> {
    let first = |m: &Mesh, f: u32| key(m.shape.pos.view().at(m.corners(f).start));
    let mut at: HashMap<[u64; 3], Vec<u32>> = HashMap::new();
    for f in 0..given.faces() {
        at.entry(first(given, f)).or_default().push(f);
    }
    let same = |f: u32, g: u32| {
        let (a, b) = (out.corners(f), given.corners(g));
        a.len() == b.len()
            && out.kind(f) == given.kind(g)
            && out.attr(f) == given.attr(g)
            && out.shape.pos.same_run(a.clone(), &given.shape.pos, b.start)
            && out.nrm.same_run(a.clone(), &given.nrm, b.start)
            && a.zip(b).all(|(x, y)| out.uv.at(x) == given.uv.at(y) && out.trailer(x) == given.trailer(y))
    };
    (0..out.faces()).filter(|f| !at.get(&first(out, *f)).is_some_and(|l| l.iter().any(|g| same(*f, *g)))).collect()
}

/// The edit that leaves `design`, with its notes and how it moved the hull.
pub(super) fn made<'a>(before: &State, design: Arc<Design>, told: ChangeEvent, notes: Vec<String>, own: Vec<HullMotion>) -> Made<'a> {
    let motions = motions_with_reseats(before.design(), &design, own);
    Made::new(design, told.with_notes(notes)).moving(motions)
}

/// Part `id` with `faces` in place of its own.
#[allow(dead_code)]
pub(crate) fn replaced<'a>(before: &State, id: PartId, faces: &Arc<Mesh>, notes: Vec<String>) -> Result<Made<'a>, SohError> {
    replaced_state(before, id, None, faces, notes)
}

/// Part `id` (or its state `state`) with `faces` in place of its own.
pub(crate) fn replaced_state<'a>(before: &State, id: PartId, state: Option<StateId>, faces: &Arc<Mesh>, notes: Vec<String>) -> Result<Made<'a>, SohError> {
    replaced_moving_state(before, id, state, faces, notes, vec![], vec![])
}

#[allow(dead_code)]
pub(super) fn replaced_moving<'a>(before: &State, id: PartId, faces: &Arc<Mesh>, notes: Vec<String>, warnings: Vec<NoteWarning>, own: Vec<HullMotion>) -> Result<Made<'a>, SohError> {
    replaced_moving_state(before, id, None, faces, notes, warnings, own)
}

pub(super) fn replaced_moving_state<'a>(before: &State, id: PartId, state: Option<StateId>, faces: &Arc<Mesh>, notes: Vec<String>, warnings: Vec<NoteWarning>, own: Vec<HullMotion>) -> Result<Made<'a>, SohError> {
    let (design, mut told) = replace_geometry(before.design(), id, faces, &ReplaceGeometryOpts { state })?;
    told.warnings.extend(warnings);
    Ok(made(before, design, told, notes, own))
}

/// The same, and part `gone` deleted where there is one.
fn replaced_and_deleted_state<'a>(before: &State, id: PartId, state: Option<StateId>, faces: &Arc<Mesh>, gone: Option<PartId>, notes: Vec<String>) -> Result<Made<'a>, SohError> {
    let mut r = InTurnResult::start(before.design()).step(|d| replace_geometry(d, id, faces, &ReplaceGeometryOpts { state }))?;
    if let Some(gone) = gone {
        r = r.step(|d| delete_part(d, gone))?;
    }
    Ok(made(before, r.design, r.change, notes, vec![]))
}

/// `faces` as a new part.
fn added<'a>(before: &State, ty: &str, faces: Arc<Mesh>, group: Option<String>, notes: Vec<String>) -> Result<Made<'a>, SohError> {
    let d = before.design();
    let part = new_part(d, &TypeOrName::Name(ty.into()), &PartGeometry::Faces { faces }, None, &NewPartOptions { group, operator: None })?;
    let (design, told) = add_part(d, &part)?;
    Ok(made(before, design, told, notes, vec![]))
}

/// The prism a profile cutter stands for (see CutterSpec).
pub(super) fn prism_cutter(profile: &ProfileSpec, frame: &Frame, depth: f64, standoff: f64, what: &str) -> Result<Arc<Mesh>, SohError> {
    // u × v, the way the prism runs (section_loft checks u and v are unit length and square to each other).
    let n = cross(&frame.u, &frame.v);
    let at = |d: f64| LoftFrame { profile: profile.clone(), frame: Frame { origin: [0, 1, 2].map(|k| frame.origin[k] + d * n[k] + 0.0), ..frame.clone() } };
    section_loft(&SectionLoftSpec { common: LoftCommon::default(), form: LoftForm::Frames(vec![at(-depth), at(standoff)]) }).map_err(|e| SohError::new(format!("{what}: the cutter's profile: {}", e.message)))
}

fn merge_notes(r: &MergeResult) -> Vec<String> {
    let mut notes = vec![format!("merged {} into {}", count(f64::from(r.merged), "point"), r.into)];
    if r.removed != 0.0 {
        notes.push(format!("removed {}", count(r.removed, "triangle")));
    }
    notes
}

impl BridgeEnd {
    fn part(&self) -> Option<PartId> {
        match self {
            BridgeEnd::Region { part, .. } | BridgeEnd::Opening { part, .. } => *part,
        }
    }

    /// The same end where its part's faces have other numbers. None when a face it names is gone. `id`: the part an end without one is on.
    fn renumbered(&self, before: &Design, now: &Design, id: PartId) -> Option<BridgeEnd> {
        let BridgeEnd::Region { part, region } = self else { return Some(self.clone()) };
        let id = part.unwrap_or(id);
        let (old, new) = (own_mesh(before.parts.held(id)?)?, own_mesh(now.parts.held(id)?)?);
        Some(BridgeEnd::Region { part: *part, region: region_on(region, old, new)? })
    }

    /// The end on `faces` (its part's), face-level: a region's selector resolved on them, or the opening's edge as given.
    fn on(&self, faces: &Arc<Mesh>, what: &str) -> Result<BridgeEndFaces, SohError> {
        Ok(match self {
            BridgeEnd::Opening { opening, .. } => BridgeEndFaces::Opening { opening: opening.clone() },
            BridgeEnd::Region { region, .. } => {
                let mut region: Vec<u32> = resolve_faces(&to_mesh(faces), faces, region, what)?.iter().copied().collect();
                region.sort();
                BridgeEndFaces::Region { region }
            }
        })
    }
}

impl Bridge {
    /// The second part, when the bridge goes to one.
    fn other(&self) -> Option<PartId> {
        self.end_b.part().filter(|p| *p != self.id)
    }
}

/// The faces of one mesh that a selector picks, by the numbers they have in another whose faces are the same or are cut into pieces: None where one isn't there.
fn region_on(region: &FaceSelector, old: &Mesh, new: &Mesh) -> Option<FaceSelector> {
    Some(match region {
        FaceSelector::Faces { faces } => {
            let mut all: Vec<u32> = faces.iter().map(|f| same_face(old, *f, new)).collect::<Option<_>>()?;
            all.sort_unstable();
            all.dedup();
            FaceSelector::Faces { faces: all }
        }
        FaceSelector::Seed { seed, max_angle_deg } => FaceSelector::Seed { seed: f64::from(same_face(old, *seed as u32, new)?), max_angle_deg: *max_angle_deg },
        FaceSelector::LikeBy { like, by } => FaceSelector::LikeBy { like: like.iter().map(|f| same_face(old, *f as u32, new).map(f64::from)).collect::<Option<_>>()?, by: *by },
        FaceSelector::BoxArea { .. } | FaceSelector::Areas { .. } => region.clone(),
    })
}

fn grouped(n: f64) -> String {
    to_locale_en_us(n, 0, 3)
}

/// Each id once, in the order first given.
fn once(ids: &[PartId]) -> Vec<PartId> {
    ids.iter().copied().collect::<JsSet<PartId>>().iter().copied().collect()
}

/// "part 3", "parts 1, 3 and 8".
fn named(ids: &[PartId]) -> String {
    format!("part{} {}", if ids.len() == 1 { "" } else { "s" }, and_list(ids))
}

impl SubdivideParts {
    fn list(&self) -> Vec<PartId> {
        once(&self.ids)
    }
}

/// A figure, or none where it can't be worked out; a fault of the call is passed on.
fn guarded<T>(r: Result<Option<T>, SohError>) -> Result<Option<T>, SohError> {
    crate::format::errors::guarded(|| r, None)
}

/// Each of `ids` (at `states`) with its new faces, one after the other.
fn replace_all_states(d: &Arc<Design>, ids: &[PartId], states: &[Option<StateId>], faces: &[Arc<Mesh>]) -> Result<InTurnResult, SohError> {
    ids.iter().zip(states).zip(faces).try_fold(InTurnResult::start(d), |r, ((id, state), m)| r.step(|d| replace_geometry(d, *id, m, &ReplaceGeometryOpts { state: *state })))
}

/// Which of `meshes` each crease (and its weight) is for: with one mesh, all of them; with more, an { a, b } crease goes to every mesh that has that edge (refused when none has), and a { near } crease to the mesh whose nearest edge is nearest the point (the first on a tie). `quads` are the meshes' quad_pairs.
fn creases_by_part(refs: &[EdgeRef], weights: &[f64], meshes: &[HullMesh], quads: &[JsMap<u32, u32>], what: &str) -> Result<Vec<(Vec<EdgeRef>, Vec<f64>)>, SohError> {
    if meshes.len() == 1 {
        return Ok(vec![(refs.to_vec(), weights.to_vec())]);
    }
    let mut out: Vec<(Vec<EdgeRef>, Vec<f64>)> = vec![(vec![], vec![]); meshes.len()];
    let none = if meshes.len() == 2 { "neither part has" } else { "none of the parts has" };
    let edges: Vec<EdgeResolver<'_>> = meshes.iter().zip(quads).map(|(m, q)| edge_resolver(m, Some(q))).collect();
    for (idx, r) in refs.iter().enumerate() {
        let w = weights.get(idx).copied().unwrap_or(1.0);
        let found: Vec<(usize, [u32; 2])> = edges.iter().enumerate().filter_map(|(i, x)| x.edge(r, what).ok().map(|e| (i, e))).collect();
        match r {
            EdgeRef::Near { near } => {
                let mut best: Option<(usize, f64)> = None;
                for (i, e) in found {
                    let far = to_segment(near, &meshes[i].pos[e[0] as usize], &meshes[i].pos[e[1] as usize]);
                    if far < best.map_or(f64::INFINITY, |b| b.1) {
                        best = Some((i, far));
                    }
                }
                let Some((i, _)) = best else { return Err(SohError::new(format!("{what}: {none} an edge to name a crease by"))) };
                out[i].0.push(r.clone());
                out[i].1.push(w);
            }
            EdgeRef::AB { a, b } => {
                if found.is_empty() {
                    return Err(SohError::new(format!("{what}: {none} an edge from {} to {}; give an edge's two corners as they are in one part, or a point by it with {{ near }}", point_text(a), point_text(b))));
                }
                found.iter().for_each(|(i, _)| {
                    out[*i].0.push(r.clone());
                    out[*i].1.push(w);
                });
            }
        }
    }
    Ok(out)
}

/// The distance from `p` to the segment a-b.
fn to_segment(p: &Vec3, a: &Vec3, b: &Vec3) -> f64 {
    let ab = sub(b, a);
    let l2 = dot(&ab, &ab);
    let t = if l2 > 0.0 { js_max(0.0, js_min(1.0, dot(&sub(p, a), &ab) / l2)) } else { 0.0 };
    hypot3(p[0] - a[0] - t * ab[0], p[1] - a[1] - t * ab[1], p[2] - a[2] - t * ab[2])
}

/// How many of the places a deform leaves coarse a note names.
const COARSE_PLACES: usize = 3;

/// What a deform is called, and what it did to part `id`.
fn deformed_text(id: PartId, deform: &DeformSpec) -> (&'static str, String) {
    let deg = |x: f64| format!("{}°", to_js_string(js_round(x * 10.0) / 10.0 + 0.0));
    let scale = |x: f64| to_js_string(parse_js_number(&to_precision(x, 3)));
    match deform {
        DeformSpec::Taper { taper } => {
            let to = match taper.scale {
                DeformSpecTaperScale::Number(k) => scale(k),
                DeformSpecTaperScale::Pair([u, v]) => format!("[{}, {}]", scale(u), scale(v)),
            };
            ("taper", format!("tapered part {id} to {to}"))
        }
        DeformSpec::Twist { twist } => ("twist", format!("twisted part {id} {}", deg(twist.angle_deg))),
        DeformSpec::Bend { bend } => ("bend", format!("bent part {id} {}", deg(bend.angle_deg))),
    }
}

/// An array's copies, each `per` faces of `all`.
fn copies_of(all: &Arc<Mesh>, per: u32) -> Vec<Arc<Mesh>> {
    (0..all.faces().checked_div(per).unwrap_or(0))
        .map(|k| {
            let mut b = MeshBuilder::new(all.corners(k * per).len(), per as usize);
            b.copy_faces(all, k * per..(k + 1) * per);
            b.finish(None)
        })
        .collect()
}

/// The most arrays built for one refusal of copies that meet..
const ARRAY_HINT_TRIES: usize = 16;

/// A longer step, or a smaller count, that keeps an array's copies apart: named only once built.
fn array_hint(spec: &ArraySpec, a: &CheckedArray, faces: &Arc<Mesh>) -> Option<(String, Value)> {
    let apart = |s: &ArraySpec| checked_array(s, "can't array").and_then(|c| c.faces(faces)).is_ok_and(|out| meeting_copies(&copies_of(&out, faces.faces()), Some(SNAP_FT)).is_none());
    let suggest = |form: &str, name: &str, value: Value| {
        let mut o = Map::new();
        o.insert("op".into(), Value::Str("arrayPart".into()));
        o.insert("path".into(), Value::List(["spec", form, name].map(|x| Value::Str(x.into())).to_vec()));
        o.insert("value".into(), value);
        Value::Obj(o)
    };
    match spec {
        ArraySpec::Line { line } => {
            let len = hypot3(line.step[0], line.step[1], line.step[2]);
            let u = line.step.map(|x| x / len);
            let (lo, hi) = faces.shape.pos.view().iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                let x = dot(p, &u);
                (js_min(lo, x), js_max(hi, x))
            });
            if !(hi >= lo) {
                return None;
            }
            let extent = (hi - lo) * FT_TO_M;
            let mut tries: Vec<f64> = [0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.0, 4.0].map(|margin| ((extent + margin) * 100.0 - 1e-9).ceil() / 100.0).to_vec();
            tries.dedup();
            let tries: Vec<f64> = tries.into_iter().map(|m| m / FT_TO_M).collect();
            let step = |ft: f64| u.map(|x| x * ft);
            let found = builds_hint(&tries, &mut |ft| apart(&ArraySpec::Line { line: ArraySpecLine { count: a.count, step: step(*ft) } }), &mut { ARRAY_HINT_TRIES })?;
            let value = Value::List(step(found).map(Value::Num).to_vec());
            Some((format!("a step of {} along the same direction builds", metres(found, None)), suggest("line", "step", value)))
        }
        ArraySpec::Radial { radial } => {
            let from = a.count - 1.0;
            let fewer = (0..js_max(0.0, js_min(8.0, from - 1.0)) as u32).map(|i| from - f64::from(i));
            let mut counts: Vec<f64> = fewer.chain((1..=12).map(|i| js_round(from * pow(0.75, f64::from(i))))).filter(|n| *n >= 2.0 && *n < a.count).collect();
            counts.sort_by(|x, y| y.total_cmp(x));
            counts.dedup();
            let found = builds_hint(&counts, &mut |n| apart(&ArraySpec::Radial { radial: ArraySpecRadial { count: *n, ..radial.clone() } }), &mut { ARRAY_HINT_TRIES })?;
            Some((format!("a count of {found} at the same sweep builds"), suggest("radial", "count", Value::Num(found))))
        }
    }
}

/// A part whose triangles went down by less than this share, though more than half its edges are split, is said to have changed little, and why.
const LITTLE_SHARE: f64 = 0.1;
const MOSTLY_SPLIT: f64 = 0.5;

/// Feet as centimetres, to a tenth of a millimetre.
fn cm_text(ft: f64) -> String {
    to_js_string(js_round(ft * 30.48 * 100.0) / 100.0 + 0.0)
}

/// Where a part meets others: which of its points lie on one, and those parts, ascending.
struct Joins {
    points: Vec<bool>,
    with: Vec<PartId>,
}

/// The joins of parts `ids` (their `meshes`) with every other Hull or Mesh part of the design: a point of the part within SNAP_FT of another's surface, and the corners of the triangles a corner of another lies on where no point of the part is that near.
fn joins_of(d: &Design, ids: &[PartId], meshes: &[HullMesh]) -> Vec<Joins> {
    let mut all: Vec<Tri> = vec![];
    let mut owner: Vec<PartId> = vec![];
    let mut corners: Vec<(PartId, Vec<Vec3>, Option<Bounds>)> = vec![];
    let mut place: HashMap<PartId, usize> = HashMap::new();
    // The last part of an id is the one the game holds; every one of them has triangles here, as in the original.
    for q in d.parts.iter() {
        let Some(m) = hull_mesh(q) else { continue };
        let pos = m.shape.pos.view();
        all.extend(pos.tris().map(|t| t.map(|p| *p)));
        owner.resize(all.len(), q.id);
        let mut seen = HashSet::new();
        let mine: Vec<Vec3> = pos.iter().filter(|p| seen.insert(key(p))).copied().collect();
        let entry = (q.id, mine, box_of_faces(m));
        match place.get(&q.id) {
            Some(i) => corners[*i] = entry,
            None => {
                place.insert(q.id, corners.len());
                corners.push(entry);
            }
        }
    }
    let grid = TriGrid::new(&all);
    let around = |g: &TriGrid, p: &Vec3| g.near(&p.map(|x| x - SNAP_FT), &p.map(|x| x + SNAP_FT));
    let on = |p: &Vec3, t: &Tri| distance_hypot(&closest_on_tri(p, t), p) <= SNAP_FT;
    ids.iter()
        .zip(meshes)
        .map(|(id, m)| {
            let mut points = vec![false; m.pos.len()];
            let mut met: BTreeSet<PartId> = BTreeSet::new();
            for (at, point) in m.pos.iter().zip(&mut points) {
                for j in around(&grid, at) {
                    let j = j as usize;
                    if owner[j] != *id && on(at, &all[j]) {
                        *point = true;
                        met.insert(owner[j]);
                    }
                }
            }
            let own_tris: Vec<Tri> = m.tris.iter().map(|t| tri_of(&m.pos, t.v)).collect();
            let own = TriGrid::new(&own_tris);
            // The part's box: another whose box, or a corner that, is further than SNAP_FT from it touches none of its
            // triangles. The comparisons are the grid's own, so what they pass over it would have found nothing for.
            let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            for p in own_tris.iter().flatten() {
                (lo, hi) = (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k])));
            }
            let apart = |from: &Vec3, to: &Vec3| (0..3).any(|k| from[k] - SNAP_FT > hi[k] || to[k] + SNAP_FT < lo[k]);
            for (other, at, _) in corners.iter().filter(|c| c.0 != *id && c.2.as_ref().is_some_and(|b| !apart(&b.min, &b.max))) {
                for c in at.iter().filter(|c| !apart(c, c)) {
                    let mut held = around(&own, c);
                    held.retain(|j| on(c, &own_tris[*j as usize]));
                    // Near one of this part's points: that point is within SNAP_FT of the other part's surface and stays already.
                    if held.is_empty() || held.iter().any(|j| own_tris[*j as usize].iter().any(|v| distance_hypot(v, c) <= SNAP_FT)) {
                        continue;
                    }
                    for v in held.iter().flat_map(|j| m.tris[*j as usize].v) {
                        points[v as usize] = true;
                    }
                    met.insert(*other);
                }
            }
            Joins { points, with: met.into_iter().collect() }
        })
        .collect()
}

// ------------------------------------------------------------------ the edits

/// Lofts a hull section (sectionLoft, with `spec` as it takes it) and adds it as a new part, a Hull unless `opts.type` is 'Mesh', in `opts.group`; or, with `opts.replace`, gives that Hull or Mesh part the loft's faces in place of ...
#[derive(Clone)]
pub struct AddSectionLoft {
    pub spec: SectionLoftSpec,
    pub opts: HullPartOptions,
}

struct AddSectionLoftAtState {
    inner: AddSectionLoft,
    state: StateId,
}

impl Op for AddSectionLoftAtState {
    fn label(&self) -> String {
        self.inner.label()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        self.inner.run_state(before, Some(self.state))
    }
}

impl Op for AddSectionLoft {
    fn label(&self) -> String {
        match self.opts.replace {
            Some(id) => format!("Replace part {id} with a loft"),
            None => "Loft a hull section".into(),
        }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        self.run_state(before, None)
    }
}

impl AddSectionLoft {
    fn run_state<'a>(&'a self, before: &'a State, state: Option<StateId>) -> Result<Made<'a>, SohError> {
        let what = "can't loft a hull section";
        if state.is_some() && self.opts.replace.is_none() {
            return Err(SohError::new(format!("{what}: state can only be used with replace")));
        }
        if let Some(p) = self.opts.replace.and_then(|id| before.design().parts.held(id)) {
            let ty = [HullPartOptionsType::Hull, HullPartOptionsType::Mesh].into_iter().find(|t| p.ty == if t.name() == "Hull" { HULL } else { MESH });
            let group = p.header.group.as_deref().unwrap_or(&[]);
            if self.opts.ty.is_some_and(|t| ty.is_none_or(|own| own.name() != t.name())) || self.opts.group.as_deref().is_some_and(|g| !g.encode_utf16().eq(group.iter().copied())) {
                return Err(SohError::new(format!("{what}: replace keeps the part's own type and group, and {} has others; leave type and group out, or add a new part without replace", describe_part(p))));
            }
        }
        // What it tells is of the sections as they were given; from here on a rounded end is sections too.
        let jumps = loft_jumps(&self.spec);
        let spec = &*rounded(&self.spec).map_err(|e| SohError::new(format!("{what}: {}", e.message)))?;
        if let Some(form) = loft_as_form(spec, &self.opts, before)? {
            return Ok(form.telling(jumps));
        }
        let d = before.design();
        let faces = section_loft(spec).map_err(|e| SohError::new(format!("{what}: {}", e.message)))?;
        let mut notes = open_notes(self.spec.common.caps);
        if let Some(id) = self.opts.replace {
            // Made again on the hull material when it was on it.
            let (old, st) = editable_part_state(d, id, state, what)?;
            let is_hull_part = d.parts.held(id).is_some_and(|p| p.ty == HULL);
            let hull = (0..old.attrs.blocks()).any(|b| decode_face_attr(old.attrs.block(b)).is_ok_and(|a| a.tex_index == Some(HULL_SLOT)));
            // And plain again when all of it was.
            let plain = old.attrs.blocks() > 0 && (0..old.attrs.blocks()).all(|b| decode_face_attr(old.attrs.block(b)).is_ok_and(|a| is_plain(&a)));
            let faces = match self.opts.flat_color {
                Some(true) => all_plain(&faces),
                Some(false) => if is_hull_part { on_hull_material(d, &faces) } else { faces },
                None => if plain { all_plain(&faces) } else if hull { on_hull_material(d, &faces) } else { faces },
            };
            // A part that is kept symmetric is so afterward too.
            let faces = match before.companion().symmetry.get(&id) {
                Some(s) => symmetrize_faces(&faces, &SymmetrySpec { axis: Some(s.axis), at: Some(s.at), keep: Some(s.keep_positive), twin: None }, what, None, None)?.faces,
                None => faces,
            };
            // What it was drawn with goes, and its cuts: this loft has none that they could go along with (forms.rs `loft_as_form`).
            if self.opts.clear_cuts != Some(true) {
                notes.extend(lost_cuts(before.companion(), id));
            }
            let drawn = drawing_of(before.companion(), id).map(|x| x.part);
            let sections = sections_from_now(spec, before, id, &faces);
            return Ok(replaced_state(before, id, st, &faces, notes)?.telling(jumps).recording(move |c, _| {
                let c = drawn.map_or(Ok(c.clone()), |part| with_drawing(&c, part, None))?;
                sections.map_or(Ok(c.clone()), |f| with_drawing(&c, id, Some(Drawing::Form(f))))
            }));
        }
        let ty = self.opts.ty.unwrap_or(HullPartOptionsType::Hull);
        let faces = match ty {
            _ if self.opts.flat_color == Some(true) => all_plain(&faces),
            HullPartOptionsType::Hull if self.opts.flat_color == Some(false) => on_hull_material(d, &faces),
            HullPartOptionsType::Hull => all_plain(&faces),
            _ => faces,
        };
        Ok(added(before, ty.name(), faces, self.opts.group.clone(), notes)?.telling(jumps))
    }
}

/// Runs a tool on hull parts with the holes of their doors, windows and hallways closed, and has each cut again where its door is: the wall is one thing to whoever slices or bends it, and its rooms
/// go by the whole of it. For a tool that is told no faces by their numbers, which the closed holes change.
fn on_whole_walls<'a>(before: &State, parts: &[PartId], tool: impl Fn(&State) -> Result<Made<'static>, SohError>) -> Result<Made<'a>, SohError> {
    if parts.iter().any(|p| has_link_holes(before, *p)) {
        if let Some(made) = with_walls_whole(before, parts, &tool)? {
            return Ok(made);
        }
    }
    tool(before)
}

/// Slices part `id` (a Hull or Mesh part) with `plane`, as sliceFaces does with `opts`: 'trim' (the default) keeps the side the normal points away from and caps the cut; 'split' adds the cut's edges for a panel line or chine.
#[derive(Clone)]
pub struct SlicePart {
    pub id: PartId,
    pub plane: Plane,
    pub opts: SliceOptions,
    pub state: Option<StateId>,
}

impl Op for SlicePart {
    fn label(&self) -> String {
        format!("Slice part {}", self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        on_whole_walls(before, &[self.id], |s| self.on(s))
    }
}

impl SlicePart {
    /// The edit on the part as it stands.
    fn on(&self, before: &State) -> Result<Made<'static>, SohError> {
        let (id, d) = (self.id, before.design());
        let what = format!("can't slice part {id}");
        let (faces, st) = editable_part_state(d, id, self.state, &what)?;
        let r = slice_as(faces, &self.plane, Some(&self.opts), &what, &format!("part {id}"))?;
        check_grown(d, tris(faces), tris(&r.faces), &what, "the slice")?;
        let notes = if r.snapped != 0.0 { vec![format!("snapped {} of part {id} onto the plane (each was within {} of it)", count(r.snapped, "corner"), snap_text())] } else { vec![] };
        replaced_state(before, id, st, &r.faces, notes)
    }
}

/// Cuts Hull or Mesh part `id` with `cutter` (see CutterSpec), as `opts.mode` says, in one undo step: - 'pocket': takes the cutter's solid out of the part where it leaves one seam on the part's surface (a dent, a recess); one that ...
#[derive(Clone)]
pub struct CutPart {
    pub id: PartId,
    pub cutter: CutterSpec,
    pub opts: CutOptions,
}

struct CutPartAtState {
    inner: CutPart,
    state: StateId,
}

impl Op for CutPartAtState {
    fn label(&self) -> String {
        self.inner.label()
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        self.inner.run_state(before, cx, Some(self.state))
    }
}

impl Op for CutPart {
    fn label(&self) -> String {
        format!("Cut part {} ({})", self.id, self.opts.mode.name())
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        self.run_state(before, cx, None)
    }
}

impl CutPart {
    fn run_state<'a>(&'a self, before: &'a State, cx: &mut Cx, state: Option<StateId>) -> Result<Made<'a>, SohError> {
        if let Some(made) = self.on_room(before, cx.alike(self.id))? {
            return Ok(made);
        }
        let mut parts = vec![self.id];
        parts.extend(if let CutterSpec::Part { part } = &self.cutter { Some(*part) } else { None });
        // A hull with Drydock's own doors cut in it isn't closed: the holes close for the cut and are cut again after it.
        match with_walls_whole(before, &parts, |s| self.on(s, cx, state))? {
            Some(made) => Ok(made),
            None => self.on(before, cx, state),
        }
    }

    /// A room that is shaped by its points is cut through its record (interior/body_room.rs). None for any other part.
    fn on_room<'a>(&self, before: &'a State, alike: Option<&Symmetry>) -> Result<Option<Made<'a>>, SohError> {
        if crate::interior::body_room::room_of_net(before.companion(), self.id).is_none() {
            return Ok(None);
        }
        let what = format!("can't cut part {}", self.id);
        let (by, faces) = match &self.cutter {
            CutterSpec::Faces { faces } => (None, Some(faces.clone())),
            CutterSpec::ProfileFrame { profile, frame, depth, standoff } => (None, Some(prism_cutter(profile, frame, *depth, standoff.unwrap_or(1.0), &what)?)),
            CutterSpec::Part { part } => (Some(*part), before.design().parts.held(*part).and_then(|q| hull_mesh(q)).cloned()),
        };
        let Some(faces) = faces else { return Err(SohError::new(format!("{what}: only a Hull or Mesh part can cut"))) };
        let keep = self.opts.keep_cutter.unwrap_or(false);
        crate::interior::body_room::cut_room(before, self.id, by, &faces, self.opts.mode.name(), keep, alike).map_err(|e| SohError { message: format!("{what}: {}", e.message), ..e })
    }

    /// The edit on the parts as they stand.
    fn on(&self, before: &State, cx: &Cx, state: Option<StateId>) -> Result<Made<'static>, SohError> {
        let (id, d, o) = (self.id, before.design(), &self.opts);
        let what = format!("can't cut part {id}");
        let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
        let by = if let CutterSpec::Part { part } = &self.cutter { Some(*part) } else { None };
        if by == Some(id) {
            return refuse(format!("the cutter is part {id} itself; cut it with another part, or with shapes"));
        }
        if o.keep_cutter.is_some() && by.is_none() {
            return refuse("keepCutter is for a cutter that is a part; leave it out for shapes, faces or a profile".into());
        }
        let keep_default = !matches!(o.mode, CutOptionsMode::Union | CutOptionsMode::Subtract);
        let gone = by.filter(|_| !o.keep_cutter.unwrap_or(keep_default));
        let made;
        let from_profile = matches!(self.cutter, CutterSpec::ProfileFrame { .. });
        if let CutterSpec::ProfileFrame { profile, frame, depth, standoff } = &self.cutter {
            made = prism_cutter(profile, frame, *depth, standoff.unwrap_or(1.0), &what)?;
        } else {
            made = no_faces();
        }
        let (faces, st) = editable_part_state(d, id, state, &what)?;
        let cutter = match &self.cutter {
            CutterSpec::Faces { faces } => faces,
            CutterSpec::ProfileFrame { .. } => &made,
            CutterSpec::Part { part } => {
                let Some(q) = d.parts.held(*part) else { return refuse(format!("there is no part {part} in this design to cut with")) };
                match hull_mesh(q) {
                    Some(m) => m,
                    None => return refuse(format!("the cutter, {}, isn't a Hull or Mesh part; only a Hull or Mesh part can cut", describe_part(q))),
                }
            }
        };
        let mode = match o.mode {
            CutOptionsMode::Intersect => BooleanMode::Intersect,
            CutOptionsMode::Union => BooleanMode::Union,
            _ => BooleanMode::Difference,
        };
        let new_faces = if o.mode == CutOptionsMode::Union && o.face_attributes.is_none() { BooleanOptionsNewFaces::Own } else { BooleanOptionsNewFaces::FromCut { from_cut: o.face_attributes.clone().unwrap_or_default() } };
        let diagonals = cx.diagonals().cloned().unwrap_or_else(|| {
            // What lies on a part that is united stays on it.
            let (on, but): (Vec<PartId>, Vec<PartId>) = [id].into_iter().chain(by).partition(|p| *p == id || mode == BooleanMode::Union);
            Diagonals::under_things(d, before.companion(), &on, &but)
        });
        let diagonals = if let Some(s) = cx.alike(id) { diagonals.on_both_sides(s) } else { diagonals };
        let r = boolean_under(faces, cutter, mode, &BooleanOptions { new_faces: Some(new_faces), what: Some(what.clone()) }, true, &diagonals);
        let r = r.map_err(|e| match cut_already(before.companion(), id, cutter).filter(|_| mode == BooleanMode::Difference && e.message.contains("the cut would remove nothing")) {
            Some(n) => SohError::new(format!("{what}: cut {n}, which part {id} keeps and makes again when its shape changes, already took away what this cutter reaches. Leave this cut out, or take cut {n} out first (setCutter with null)")),
            None => e,
        })?;
        let seams = r.seams.len();
        let seam_at = |k: usize| r.seams.get(k).and_then(|s| s.pos.first()).map_or("no point".to_owned(), point_text);
        if o.mode == CutOptionsMode::Pocket && seams != 1 {
            // Only a profile cutter has a depth to make shallower; the other cutters are solids as given.
            let shallower = if from_profile { "a shallower depth" } else { "a cutter that stops inside the part" };
            let places = (0..seams).map(seam_at).collect::<Vec<_>>().join(" and ");
            return refuse(format!("the pocket breaks through: the cut meets the part's surface in {seams} places (at {places}); use mode hole, or {shallower}"));
        }
        if o.mode == CutOptionsMode::Hole && seams < 2 {
            return refuse(format!("the hole stops inside the part: the cut meets its surface in one place (at {}); use mode pocket", seam_at(0)));
        }
        // A union with a cutter that doesn't reach the part still builds (the two solids in one part): the note says so.
        let mut notes = vec![if seams == 0 && o.mode == CutOptionsMode::Union {
            format!("part {id} and the cutter don't touch, so there was nothing to cut: the cutter's faces were added to part {id} as a solid of their own")
        } else {
            format!("cut part {id} along {}", count(seams as f64, "seam"))
        }];
        // A pocket is refused where it comes out at the back, and a hole is meant to.
        if matches!(o.mode, CutOptionsMode::Pocket | CutOptionsMode::Subtract) {
            if let Some(at) = opened_by_slip(faces, &r) {
                notes.push(format!("the cut also opens another side of part {id}, at {}; if that isn't meant, make the cutter smaller there", point_text(&at)));
            }
        }
        let told = if mode == BooleanMode::Difference { cut_told(faces, cutter, &r) } else { None };
        if r.cutter_moved != 0.0 {
            notes.push(format!("moved the cutter by {}, so that the cut leaves no wall or gap under {}", metric(r.cutter_moved), snap_text()));
        }
        if r.corners_moved != 0.0 {
            notes.push(format!("moved {} of the cutter onto the surface of part {id} (each was within {} of it)", count(r.corners_moved, "corner"), snap_text()));
        }
        if r.repaired_t_junctions != 0.0 {
            notes.push(format!("split {} where a corner lay on its edge", count(r.repaired_t_junctions, "triangle")));
        }
        if r.moved_to_edge != 0.0 {
            notes.push(format!("moved {} onto an edge to clear a thin face", count(r.moved_to_edge, "seam point")));
        }
        if r.thin_kept != 0.0 {
            let n = count(r.thin_kept, "thin face");
            notes.push(match &r.thin_along {
                Some(x) => format!("kept {n} {} to clear {}", x.said(), if r.thin_kept == 1.0 { "it" } else { "them" }),
                None => format!("kept {n} along the seam (each at least {} across)", metric(THIN_FLOOR_FT)),
            });
        }
        let max_deg = match o.merge_flat {
            Some(CutOptionsMergeFlat::Flag(true)) => Some(0.3),
            Some(CutOptionsMergeFlat::MaxDeg { max_deg }) => Some(max_deg),
            _ => None,
        };
        let mut out = r.faces;
        if max_deg.is_some() {
            // Only regions with a face the cut made or rebuilt: the rest of the part passes through untouched.
            let touched: JsSet<u32> = new_faces_of(faces, &out);
            let m = merge_flat_touched(&out, &MergeFlatOptions { max_deg }, Some(&touched))?;
            out = m.faces;
            if m.removed_points != 0.0 {
                notes.push(format!("merged flat faces, dropping {} from inside them", count(m.removed_points, "point")));
            }
        }
        check_grown(d, tris(faces) + if gone.is_some() { tris(cutter) } else { 0.0 }, tris(&out), &what, "the cut")?;
        if let Some(gone) = gone {
            notes.push(format!("deleted the cutter, part {gone}"));
        }
        let taken = by.filter(|_| o.mode == CutOptionsMode::Union);
        let united = taken.map(|by| united_told(before.companion(), id, by, gone.is_some())).unwrap_or_default();
        Ok(replaced_and_deleted_state(before, id, st, &out, gone, notes)?.telling(told).telling(united).made_from(taken.map(|of| MadeFrom { new: id, of, m: crate::model::mat4::identity() })))
    }
}

/// What uniting part `by` with part `id` keeps and what it doesn't. `gone`: part `by` was deleted into the other.
fn united_told(c: &Companion, id: PartId, by: PartId, gone: bool) -> Vec<String> {
    if !gone {
        return vec![];
    }
    let mut out = vec![];
    let own = drawing_of(c, by).map(|x| (if x.form().is_some() { "sections" } else { "points and edges" }, x.steps() > 0));
    out.push(match (drawing_of(c, id), own) {
        (Some(x), own) => {
            let lost = own.map_or(String::new(), |(what, cuts)| format!(", without its {what}{}", if cuts { " and cuts" } else { "" }));
            let number = if x.form().is_some() { format!("cut {} of part {id}", x.steps() + 1) } else { format!("a cut of part {id}") };
            format!("Part {by} is {number} now: change_or_remove_cut with shape: null gives it back as a part of its own, in its shape and paint{lost}.")
        }
        (None, Some((what, _))) => format!("Part {id} keeps no record of its cuts, so only undo gives part {by} back, and the {what} of part {by} are gone with it. Part {by} united with part {id}, the other way round, keeps them."),
        (None, None) => format!("Part {id} keeps no record of its cuts, so only undo gives part {by} back."),
    });
    if let Some(twin) = copy_across(c, by).filter(|t| *t != id) {
        out.push(format!("Part {twin}, the mirror image of part {by} on the other side of the ship, stays a part of its own and is no longer linked."));
    }
    out
}

/// Adds raised plates on Hull or Mesh part `host`, each one closed shell of its own (plateFaces; see PlateSpec), all in one new Hull part (in group `opts.group`) or appended to Hull or Mesh part `opts.into`, after its own faces.
#[derive(Clone)]
pub struct AddPlates {
    pub host: PartId,
    pub plates: Vec<PlateSpec>,
    pub opts: PlatesOptions,
    pub state: Option<StateId>,
}

impl Op for AddPlates {
    fn label(&self) -> String {
        if self.plates.len() == 1 { format!("Add a plate on part {}", self.host) } else { format!("Add {} plates on part {}", self.plates.len(), self.host) }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        match with_walls_whole(before, &[self.host], |s| self.on(s))? {
            Some(made) => Ok(made),
            None => self.on(before),
        }
    }
}

impl AddPlates {
    /// The edit on the parts as they stand.
    fn on(&self, before: &State) -> Result<Made<'static>, SohError> {
        let (host, d, o) = (self.host, before.design(), &self.opts);
        let what = format!("can't add plates on part {host}");
        let n = self.plates.len();
        if n == 0 {
            return Err(SohError::new(format!("{what}: give at least one plate, as a list of {{ outline, frame, lift, ... }}")));
        }
        if n as f64 > MAX_PLATES {
            return Err(SohError::new(format!("{what}: at most {MAX_PLATES} plates in one edit, got {n}; add them in several")));
        }
        let place = |i: usize| format!("{what}: plates[{i}]");
        for (i, pl) in self.plates.iter().enumerate() {
            plate_sizes(pl, &place(i))?;
        }
        let (host_state, into_state) = if o.into.is_some() { (None, self.state) } else { (self.state, None) };
        let faces = editable_part_state(d, host, host_state, &what)?.0;
        let target_pair = o.into.map(|into| editable_part_state(d, into, into_state, &what)).transpose()?;
        let target = target_pair.map(|(m, _)| m);
        let target_state = target_pair.and_then(|(_, st)| st);
        let mesh = to_mesh(faces);
        // The host is checked closed, and its triangles filed for the slit checks, once for all the plates.
        let probe = host_probe(faces, &mesh, Some(&what))?;
        let plans = self.plates.iter().enumerate().map(|(i, pl)| plan_plate(&mesh, pl, &place(i), Some(&probe))).collect::<Result<Vec<_>, _>>()?;
        let total = plans.iter().fold(others(d, &[]), |t, p| t + p.triangles);
        if total > max_shape_triangles() {
            return Err(over_budget(&what, &format!("the plates could leave the design with {}", triangles(total)), None, None));
        }
        let mut all: Vec<Arc<Mesh>> = target.cloned().into_iter().collect();
        let (mut moved, mut thin_kept) = (0.0, 0.0);
        for (i, plan) in plans.iter().enumerate() {
            let s = shell_of(faces, &mesh, plan, &place(i), Some(&probe))?;
            all.push(match &o.face_attributes {
                Some(p) => patch_faces(&s.faces, &(0..s.faces.faces()).collect::<Vec<_>>(), p)?,
                None => s.faces,
            });
            moved += s.moved;
            thin_kept += s.thin_kept;
        }
        let mut notes = vec![if n == 1 { format!("added a plate on part {host}") } else { format!("added {n} plates on part {host}") }];
        notes.extend(plate_notes(moved, thin_kept));
        let all = joined(&all);
        match o.into {
            Some(into) => replaced_state(before, into, target_state, &all, notes),
            None => added(before, "Hull", all, o.group.clone(), notes),
        }
    }
}

/// Cuts loops round Hull or Mesh part `id`'s ring of quads through `edge` (an EdgeRef: its two corners, or a point near it), as loopCutFaces does with `opts` (count evenly spaced loops, 1 by default, or one at fraction `at` from the ...
#[derive(Clone)]
pub struct LoopCut {
    pub id: PartId,
    pub edge: EdgeRef,
    pub opts: LoopCutOptions,
    pub state: Option<StateId>,
}

impl Op for LoopCut {
    fn label(&self) -> String {
        format!("Loop cut part {}", self.id)
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Tool(Tool::LoopCut { edge: &self.edge, o: &self.opts })
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let (id, d) = (self.id, before.design());
        let what = format!("can't loop cut part {id}");
        // A body that keeps its lines (C).
        if let Some(made) = in_ship(self, self.id, before, cx, &what)? {
            return Ok(made);
        }
        let (faces, st) = editable_part_state(d, id, self.state, &what)?;
        let r = loop_cut_as(faces, &self.edge, Some(&self.opts), &what, &format!("part {id}"), Some(others(d, &[id])))?;
        let cut = if r.rings == 1.0 { "cut a loop".to_owned() } else { format!("cut {} loops", r.rings) };
        let ends = r.way();
        replaced_state(before, id, st, &r.faces, vec![format!("{cut} through {} of part {id}, {ends}", count(r.quads, "quad"))])
    }
}

/// Pushes or pulls the faces of Hull or Mesh part `id` that `region` picks (a FaceSelector: { faces }, { seed, maxAngleDeg? } or { box }), as pushPullFaces does with `opts` ({ distance, direction?, walls? }).
#[derive(Clone)]
pub struct PushPull {
    pub id: PartId,
    pub region: FaceSelector,
    pub opts: PushPullOptions,
    pub state: Option<StateId>,
}

impl Op for PushPull {
    fn label(&self) -> String {
        format!("Push-pull part {}", self.id)
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Tool(Tool::PushPull { region: &self.region, o: &self.opts })
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let id = self.id;
        let what = format!("can't push or pull part {id}");
        settled(&self.opts, &what)?;
        // A body that keeps its lines (B).
        if let Some(made) = in_ship(self, self.id, before, cx, &what)? {
            return Ok(made);
        }
        let stands = self.on(before);
        let open = |d: &Design| d.parts.held(id).and_then(|p| own_mesh(p)).map_or(0, |m| open_edges(m).len());
        if !has_link_holes(before, id) || stands.as_ref().is_ok_and(|made| open(made.design()) <= open(before.design())) {
            return stands;
        }
        // Round the hole of a door or a hallway a wall is in pieces, which the push tore, or ran into each other: the wall is pushed as one, and the hole cut in it again.
        let on_whole = |s: &State| {
            let mesh = |s: &State| s.design().parts.held(id).and_then(|p| own_mesh(p)).cloned();
            let region = mesh(before).zip(mesh(s)).and_then(|(old, new)| region_on(&self.region, &old, &new)).ok_or_else(|| SohError::new(format!("{what}: its faces aren't there")))?;
            PushPull { region, ..self.clone() }.on(s)
        };
        match with_walls_whole(before, &[id], on_whole) {
            Ok(Some(made)) => Ok(made),
            _ => stands,
        }
    }
}

impl PushPull {
    /// The edit on the part as it stands.
    fn on(&self, before: &State) -> Result<Made<'static>, SohError> {
        let (id, d) = (self.id, before.design());
        let what = format!("can't push or pull part {id}");
        let o = settled(&self.opts, &what)?;
        let (faces, st) = editable_part_state(d, id, self.state, &what)?;
        let picked = resolve_faces(&to_mesh(faces), faces, &self.region, &what)?;
        let r = push_pull_as(faces, &picked, &self.opts, &what, &format!("part {id}"), Some(others(d, &[id])))?;
        // The walls carry on the texture of the faces round the region at its own scale; the moved faces don't pin them, so
        // the walls' one seam falls at the fold into the moved faces.
        let moved_to: HashSet<[u64; 3]> = r.moved.iter().map(|x| key(&x.to)).collect();
        let from = |f: u32| !r.faces.shape.pos.view().iter_of(r.faces.corners(f)).all(|p| moved_to.contains(&key(p)));
        let out = continue_uv_on(d, &r.faces, &r.made, Some(&ContinueUVOnO { from: Some(Box::new(from)) }))?.faces;
        let out = tiles_kept(d, before.companion(), id, &out, &Went::Points(&r.moved));
        let n = whole_numbers(faces, picked.iter()).len() as f64;
        let of = format!("{} of part {id}", count(n, "face"));
        // Along the normals, in or out is true of every face; along a world direction the note gives the way they went.
        let (s, far) = (js_sign(o.distance), metres(o.distance, None));
        let did = match o.direction {
            Some(v) => format!("moved {of} {far} along {}", point_text(&v.map(|x| s * x + 0.0))),
            None => format!("{} {of} {} {far} along {}", if s > 0.0 { "pulled" } else { "pushed" }, if s > 0.0 { "out" } else { "in" }, if n == 1.0 { "its normal" } else { "their normals" }),
        };
        let mut note = format!("{did}, adding {}", if r.walls != 0.0 { count(r.walls, "wall") } else { "no walls".into() });
        if !r.stretched.is_empty() {
            let slid = whole_numbers(faces, &r.stretched);
            let (faces, them) = (if slid.len() == 1 { "face" } else { "faces" }, if n == 1.0 { "it" } else { "them" });
            note += &format!("; {faces} {} beside {them} slid with the move instead of growing walls (numbered as before the move)", and_list(&slid));
        }
        // The region's points moved; the walls are new, and the rest of the part stays.
        replaced_moving_state(before, id, st, &out, vec![note], vec![], vec![HullMotion::Moved { part: id, points: pairs(&r.moved) }])
    }
}

/// Insets the faces of Hull or Mesh part `id` that `region` picks (a FaceSelector), as insetFaces does with `opts` ({ width, mode? }): a border grown inward from the region's edge ('region', the default) or from each face's own edge ...
#[derive(Clone)]
pub struct Inset {
    pub id: PartId,
    pub region: FaceSelector,
    pub opts: InsetOptions,
    pub state: Option<StateId>,
}

impl Op for Inset {
    fn label(&self) -> String {
        format!("Inset part {}", self.id)
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Tool(Tool::Inset { region: &self.region, o: &self.opts })
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let (id, d) = (self.id, before.design());
        let what = format!("can't inset part {id}");
        // A body that keeps its lines (B).
        if let Some(made) = in_ship(self, self.id, before, cx, &what)? {
            return Ok(made);
        }
        let (faces, st) = editable_part_state(d, id, self.state, &what)?;
        let picked = resolve_faces(&to_mesh(faces), faces, &self.region, &what)?;
        let r = inset_as(faces, &picked, &self.opts, &what, &format!("part {id}"), Some(others(d, &[id])))?;
        let out = continue_uv_on(d, &r.faces, &made_off_surface(faces, &r.faces), None)?.faces;
        let each = if self.opts.mode == Some(InsetOptionsMode::Each) { ", each on its own" } else { "" };
        let note = format!("inset {} of part {id} by {}{each}, adding {}", count(whole_numbers(faces, picked.iter()).len() as f64, "face"), metres(self.opts.width, None), count(r.ring_faces, "ring face"));
        replaced_state(before, id, st, &out, vec![note])
    }
}

/// Subdivides Hull or Mesh parts `ids` as subdivideFaces does with `opts` ({ levels?, mode?, creaseDeg?, creases?, maxTriangles? }), in one undo step: each new quad a quad face where the game takes it as flat, else two triangles; in ...
#[derive(Clone)]
pub struct SubdivideParts {
    pub ids: Vec<PartId>,
    pub opts: SubdivideOptions,
    /// The same, checked.
    pub checked: Checked,
    pub state: Option<StateId>,
}

impl Op for SubdivideParts {
    fn label(&self) -> String {
        if self.list().len() > 1 { format!("Subdivide {} parts", self.list().len()) } else { format!("Subdivide {}", named(&self.list())) }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        on_whole_walls(before, &self.list(), |s| self.on(s))
    }
}

impl SubdivideParts {
    /// The edit on the parts as they stand.
    fn on(&self, before: &State) -> Result<Made<'static>, SohError> {
        let (list, d, opts) = (self.list(), before.design(), &self.opts);
        if list.is_empty() {
            return Err(SohError::new("can't subdivide parts: give at least one part id, as a list such as [3]"));
        }
        let named = named(&list);
        let what = format!("can't subdivide {named}");
        let o = &self.checked;
        let parts_and_states = list.iter().map(|id| editable_part_state(d, *id, self.state, &what)).collect::<Result<Vec<_>, _>>()?;
        let (parts, states): (Vec<_>, Vec<_>) = parts_and_states.into_iter().unzip();
        let rest = others(d, &list);
        // Each part's mesh and quads are worked out once, for the count, the creases and the subdivision.
        let meshes: Vec<HullMesh> = parts.iter().map(|m| to_mesh(m)).collect();
        let quads: Vec<JsMap<u32, u32>> = meshes.iter().map(quad_pairs).collect();
        let name = |i: usize| format!("part {}", list[i]);
        let counts: Vec<BudgetPart> = (0..list.len())
            .map(|i| {
                let c = subdivide_counts(&meshes[i], Some(&quads[i]));
                BudgetPart { name: name(i), quads: c.quads, tris: c.tris, now: tris(parts[i]) }
            })
            .collect();
        let (all_quads, all_tris) = (counts.iter().fold(0.0, |n, c| n + c.quads), counts.iter().map(|c| c.tris).sum());
        let creases = creases_by_part(&o.creases, &o.crease_weights, &meshes, &quads, &what);
        // What part i makes built with these options and its own creases; None when it refuses.
        let built = |i: usize, tried: &SubdivideOptions, creases: &[(Vec<EdgeRef>, Vec<f64>)]| {
            let weights = opts.crease_weights.as_ref().map(|_| creases[i].1.clone());
            subdivided_total(&meshes[i], Some(&SubdivideOptions { creases: Some(creases[i].0.clone()), crease_weights: weights, ..tried.clone() }), &what, &name(i), Some(&quads[i]))
        };
        // The figures a refusal names are built: every part at that many levels, with its creases; or one part alone. A
        // refusal that isn't about the count goes before the budget's.
        let check = |after: Option<f64>| {
            let mut made = |levels: f64, only: Option<usize>| {
                let by = creases.as_ref().map_err(Clone::clone)?;
                let tried = SubdivideOptions { levels: Some(levels), ..opts.clone() };
                let mut sum = 0.0;
                for i in (0..list.len()).filter(|i| only.is_none_or(|x| x == *i)) {
                    let Some(x) = built(i, &tried, by)? else { return Ok(None) };
                    sum += x;
                }
                Ok(Some(sum))
            };
            check_subdivide_budget(o, all_quads, all_tris, rest, &what, &named, Some(&counts), Some(&mut made), after)
        };
        check(None)?;
        let by = creases.as_ref().map_err(Clone::clone)?;
        let mut out = vec![];
        for i in 0..list.len() {
            // A level or mode a sliver refusal would name for part i: every other listed part built at it too, and all of
            // them counted with the rest of the design, so the value named builds for the whole edit.
            let mut fits_with = |tried: &SubdivideOptions, own: f64| {
                let mut n = own;
                for j in (0..list.len()).filter(|j| *j != i) {
                    let Some(x) = built(j, tried, by)? else { return Ok(false) };
                    n += x;
                }
                Ok(rest + n <= max_shape_triangles() && (!o.asked || n <= o.limit))
            };
            let weights = opts.crease_weights.as_ref().map(|_| by[i].1.clone());
            out.push(subdivide_mesh_faces(&meshes[i], Some(&SubdivideOptions { creases: Some(by[i].0.clone()), crease_weights: weights, ..opts.clone() }), &what, Some(&name(i)), Some(0.0), Some(&quads[i]), Some(&mut fits_with))?);
        }
        let after = out.iter().fold(0.0, |n, m| n + tris(m));
        // The count fitted before building; what mending made, for all the parts together, may not.
        if (o.asked && after > o.limit) || rest + after > max_shape_triangles() {
            check(Some(after))?;
        }
        let r = replace_all_states(d, &list, &states, &out)?;
        // The design check's figure, rounded as it rounds it; a design whose memory can't be estimated: the size checks say so.
        let share = guarded(estimate_memory_usage(&r.design).map(Some))?.map_or(String::new(), |bytes| {
            format!(" and uses {}% of the game's memory limit{}", to_js_string(js_round((bytes / MAX_MEMORY_BYTES) * 1000.0) / 10.0), over_game_limit_note(bytes))
        });
        let was = counts.iter().fold(0.0, |n, c| n + c.now);
        let note = format!(
            "subdivided {named} by {}, {}: {} became {}; the design now has {}{share}",
            levels_text(o.levels),
            if o.flat { "flat" } else { "smooth" },
            triangles(was),
            grouped(after),
            triangles(rest + after)
        );
        Ok(made(before, r.design, r.change, vec![note], vec![]))
    }
}

/// Bevels the edges of Hull or Mesh part `id` that `edges` picks (an EdgeSelector: { edges: [EdgeRef, ...] }, or { sharperThanDeg, within? }, every edge whose faces bend more than that many degrees, inside the box where given), as ...
#[derive(Clone)]
pub struct BevelEdges {
    pub id: PartId,
    pub edges: EdgeSelector,
    pub opts: BevelOptions,
    pub state: Option<StateId>,
}

impl Op for BevelEdges {
    fn label(&self) -> String {
        format!("Bevel part {}", self.id)
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Tool(Tool::Bevel { edges: &self.edges, o: &self.opts })
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let (id, d, o) = (self.id, before.design(), &self.opts);
        let what = format!("can't bevel part {id}");
        // A body that keeps its lines (B).
        if let Some(made) = in_ship(self, self.id, before, cx, &what)? {
            return Ok(made);
        }
        let (faces, st) = editable_part_state(d, id, self.state, &what)?;
        let rest = others(d, &[id]);
        let r = bevel_as(faces, &self.edges, o, &what, Some(rest))?;
        // The strips and the corner patches carry on the texture of the faces beside them already, at its size.
        let out = r.faces.clone();
        let width = metres(r.width, None);
        let how = if o.profile == Some(BevelOptionsProfile::Chamfer) { format!("chamfered {width}") } else { format!("rounded {width} in {}", count(r.segments, "segment")) };
        let more = if r.added >= 0.0 { format!("adding {}", count(r.added, "triangle")) } else { format!("with {} fewer triangle{}", -r.added, if r.added == -1.0 { "" } else { "s" }) };
        let note = format!("beveled {} of part {id}, {how}, {more}; the design now has {}", count(f64::from(r.edges), "edge"), triangles(rest + tris(&out)));
        replaced_state(before, id, st, &out, std::iter::once(note).chain(r.note()).collect())
    }
}

/// Fillets the joins of Hull or Mesh parts `a` and `b` with a rolling ball of `opts.radius` feet (`opts.segments`, 1 to 64, steps to a section; by default enough that each turns at most 20 degrees), as filletFaces does: a round ...
#[derive(Clone)]
pub struct FilletParts {
    pub a: PartId,
    pub b: PartId,
    pub opts: FilletOptions,
    pub state: Option<StateId>,
}

impl Op for FilletParts {
    fn label(&self) -> String {
        format!("Fillet parts {} and {}", self.a, self.b)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        match with_walls_whole(before, &[self.a, self.b], |s| self.on(s))? {
            Some(made) => Ok(made),
            None => self.on(before),
        }
    }
}

impl FilletParts {
    /// The edit on the parts as they stand.
    fn on(&self, before: &State) -> Result<Made<'static>, SohError> {
        let (a, b, d, o) = (self.a, self.b, before.design(), &self.opts);
        if a == b {
            return Err(SohError::new(format!("can't fillet part {a} with itself: give two different parts, the one that keeps the result first")));
        }
        let what = format!("can't fillet parts {a} and {b}");
        let (pa, st_a) = editable_part_state(d, a, self.state, &what)?;
        let (pb, _) = editable_part_state(d, b, None, &what)?;
        let rest = others(d, &[a, b]);
        let floor = fillet_floor(pa, pb, o, &what)?;
        let least = rest + floor.union + floor.strip;
        let over = |makes: String| Err(over_budget(&what, &makes, Some("; use fewer segments, a larger radius, or take triangles off the rest of the design first"), None));
        if least > max_shape_triangles() {
            return over(format!("the fillet would leave the design with at least {}", triangles(least)));
        }
        let r = fillet_faces(pa, pb, o, &what)?;
        // The strip carries on the texture of the two shells.
        let both = joined(&[pa.clone(), pb.clone()]);
        let out = continue_uv_on(d, &r.faces, &made_off_surface(&both, &r.faces), None)?.faces;
        let total = rest + tris(&out);
        if total > max_shape_triangles() {
            return over(format!("the fillet would leave the design with {}", triangles(total)));
        }
        let mut notes = vec![format!("filleted {} between parts {a} and {b} at a radius of {}; part {a} holds the result and part {b} is deleted", count(r.seams, "join"), ft_text(r.radius))];
        notes.extend(r.note);
        Ok(replaced_and_deleted_state(before, a, st_a, &out, Some(b), notes)?.made_from([MadeFrom { new: a, of: b, m: crate::model::mat4::identity() }]))
    }
}

/// Bridges two ends with a tube, as bridgeFaces does with `opts` ({ segments?, curve?, strength?, twist?, faceAttributes? }).
#[derive(Clone)]
pub struct Bridge {
    pub id: PartId,
    pub end_a: BridgeEnd,
    pub end_b: BridgeEnd,
    pub opts: BridgeOptions,
    pub state: Option<StateId>,
}

/// Refuses a first end on another part than the one that keeps the result: when the edit is made, before its options are read.
fn end_a_is_ours(id: PartId, end_a: &BridgeEnd) -> Result<(), SohError> {
    if end_a.part().is_some_and(|p| p != id) {
        return Err(SohError::new(format!("can't bridge part {id}: endA is on part {id}, the part that keeps the result, so leave its part out or give {id}; name the other part on endB")));
    }
    Ok(())
}

impl Op for Bridge {
    fn label(&self) -> String {
        match self.other() {
            None => format!("Bridge part {}", self.id),
            Some(other) => format!("Bridge part {} to part {other}", self.id),
        }
    }

    fn on_net(&self) -> OnNet<'_> {
        // Between two parts it takes the lines away, as the other part has a net of its own or none.
        if self.other().is_some() { OnNet::Nothing } else { OnNet::Tool(Tool::Bridge { ends: [&self.end_a, &self.end_b], o: &self.opts }) }
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        // A body that keeps its lines (B).
        if let Some(made) = in_ship(self, self.id, before, cx, &format!("can't bridge part {}", self.id))? {
            return Ok(made);
        }
        // An end may be the very hole Drydock cut, so the parts are tried as they stand first.
        let why = match self.on(before) {
            Ok(made) => return Ok(made),
            Err(why) => why,
        };
        let parts: Vec<PartId> = [Some(self.id), self.other()].into_iter().flatten().collect();
        let on_whole = |s: &State| {
            // Faces are given by their numbers, which the closed holes change.
            let end = |e: &BridgeEnd| e.renumbered(before.design(), s.design(), self.id);
            let (Some(end_a), Some(end_b)) = (end(&self.end_a), end(&self.end_b)) else { return Err(why.clone()) };
            Bridge { end_a, end_b, ..self.clone() }.on(s)
        };
        match with_walls_whole(before, &parts, on_whole)? {
            Some(made) => Ok(made),
            None => Err(why),
        }
    }
}

impl Bridge {
    /// The edit on the parts as they stand.
    fn on(&self, before: &State) -> Result<Made<'static>, SohError> {
        let (id, d) = (self.id, before.design());
        let what = format!("can't bridge part {id}");
        end_a_is_ours(id, &self.end_a)?;
        let other = self.other();
        let (faces, st) = editable_part_state(d, id, self.state, &what)?;
        let second = match other {
            None => None,
            Some(x) => {
                let Some(q) = d.parts.held(x) else { return Err(SohError::new(format!("{what}: there is no part {x} in this design"))) };
                let Some(m) = hull_mesh(q) else { return Err(SohError::new(format!("{what}: endB's part, {}, isn't a Hull or Mesh part; only Hull and Mesh parts can be bridged", describe_part(q)))) };
                Some(m)
            }
        };
        let rest = others(d, &[id, other.unwrap_or(id)]);
        let (ea, eb) = (self.end_a.on(faces, &what)?, self.end_b.on(second.unwrap_or(faces), &what)?);
        let names = [format!("part {id}"), other.map_or("the other part".into(), |x| format!("part {x}"))];
        let r = bridge_faces(faces, &ea, second, &eb, &self.opts, Some(&what), Some(&names), Some(rest))?;
        let tube = count(r.tube_faces, "face");
        let mut notes = vec![match other {
            None => format!("bridged part {id} to itself with a tube of {tube}"),
            Some(x) => format!("bridged part {id} to part {x} with a tube of {tube}; part {id} holds the result and part {x} is deleted"),
        }];
        if let Some(z) = &r.zipped {
            notes.push(format!("the end at {} has {} points and the other {}, so it was zipped to a ring of {}", point_text(&z.at), z.points, z.ring, z.ring));
        }
        replaced_and_deleted_state(before, id, st, &r.faces, other, notes)
    }
}

/// Makes Hull or Mesh part `id` symmetric about the plane `sym.axis` = `sym.at` (x = 0 by default), in one undo step.
#[derive(Clone)]
pub struct SymmetrizePart {
    pub id: PartId,
    pub sym: SymmetrySpec,
    /// The same, checked.
    pub s: Symmetry,
}

struct SymmetrizePartAtState {
    inner: SymmetrizePart,
    state: StateId,
}

impl Op for SymmetrizePartAtState {
    fn label(&self) -> String {
        self.inner.label()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        self.inner.run_state(before, Some(self.state))
    }
}

impl Op for SymmetrizePart {
    fn label(&self) -> String {
        if self.s.twin.is_none() { format!("Symmetrize part {}", self.id) } else { format!("Mirror part {} as a copy", self.id) }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        self.run_state(before, None)
    }
}

impl SymmetrizePart {
    fn run_state<'a>(&'a self, before: &'a State, state: Option<StateId>) -> Result<Made<'a>, SohError> {
        // A copy on the other side has the holes too.
        if self.s.twin.is_some() { self.on(before, state) } else { on_whole_walls(before, &[self.id], |s| self.on(s, state)) }
    }

    /// The edit on the part as it stands.
    fn on(&self, before: &State, state: Option<StateId>) -> Result<Made<'static>, SohError> {
        let (id, s, d) = (self.id, &self.s, before.design());
        let what = format!("can't symmetrize part {id}");
        let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
        if matches!(s.twin, Some(Twin::Part(t)) if t == id) {
            return refuse(format!("the twin must be a part other than part {id} itself; give another part, or 'new'"));
        }
        let (faces, st) = editable_part_state(d, id, state, &what)?;
        let rest = others(d, &[id]);
        let Some(twin) = s.twin else {
            let r = symmetrize_faces(faces, &self.sym, &what, Some(&format!("part {id}")), Some(rest))?;
            let mut notes = vec![format!("made part {id} whole from its {} side about {}, with {} shared by both halves", side_text(s, None), plane_text(s), count(r.seam_points, "seam point"))];
            if r.dropped != 0.0 {
                notes.push(format!("dropped {} on the far side or in the plane", count(r.dropped, "face")));
            }
            if r.snapped != 0.0 {
                notes.push(format!("snapped {} of part {id} onto the plane (each was within {} of it)", count(r.snapped, "corner"), snap_text()));
            }
            notes.extend(r.notes);
            return replaced_state(before, id, st, &r.faces, notes);
        };
        if let Some(p) = crossing_of(faces, s) {
            return refuse(format!("part {id} crosses {} at {}; a twin needs a part on one side, so leave out twin to make it whole", plane_text(s), point_text(&p)));
        }
        let fits = |total: f64| if total > max_shape_triangles() { Err(over_budget(&what, &format!("the twin would leave the design with {}", triangles(total)), None, None)) } else { Ok(()) };
        let own = tris(faces);
        match twin {
            Twin::New => {
                if d.parts.len() as f64 >= max_parts() {
                    return refuse(format!("the design already has {} parts, the most the game gives a part id to", grouped(max_parts())));
                }
                fits(rest + 2.0 * own)?;
                let new_id = next_part_id(&d.parts);
                if f64::from(new_id) > max_new_part_id() {
                    return refuse("every part id is in use".into());
                }
                let new_id = PartId(new_id as u16);
                let Some(p) = d.parts.held(id) else { return refuse(format!("there is no part {id} in this design")) };
                let copy = copy_part_as(p, new_id, &what, None)?;
                let image = mirror(faces, &s.axis, Some(s.at))?;
                let r = InTurnResult::start(d).step(|d| add_part(d, &copy))?.step(|d| replace_geometry(d, new_id, &image, &ReplaceGeometryOpts { state: st }))?;
                Ok(made(before, r.design, r.change, vec![format!("added part {new_id}, the mirror image of part {id} across {}", plane_text(s))], vec![]).made_from([MadeFrom { new: new_id, of: id, m: mirror_of(s) }]))
            }
            Twin::Part(twin) => {
                let (old, twin_st) = editable_part_state(d, twin, None, &what)?;
                fits(rest - tris(old) + 2.0 * own)?;
                replaced_state(before, twin, twin_st, &mirror(faces, &s.axis, Some(s.at))?, vec![format!("part {twin} is now the mirror image of part {id} across {}", plane_text(s))])
            }
        }
    }
}

/// The mirroring across a symmetry's plane.
fn mirror_of(s: &Symmetry) -> Mat4 {
    let mut m = crate::model::mat4::identity();
    m[5 * s.k] = -1.0;
    m[4 * s.k + 3] = 2.0 * s.at;
    m
}

/// Makes copies of part `id` along a line (`spec.line`: count and a step [x, y, z], feet) or round an axis (`spec.radial`: count, axis 'x', 'y', 'z' or a direction, `through` a point, and `sweepDeg`), in one undo step.
#[derive(Clone)]
pub struct ArrayPart {
    pub id: PartId,
    pub spec: ArraySpec,
    pub opts: ArrayPartOpts,
    pub state: Option<StateId>,
}

impl Op for ArrayPart {
    fn label(&self) -> String {
        format!("Array part {}", self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (id, d) = (self.id, before.design());
        let what = format!("can't array part {id}");
        let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
        let linked = self.opts.linked.unwrap_or(false);
        let a = checked_array(&self.spec, &what)?;
        if linked && !linkable(d, id) {
            return refuse("only Hull and Mesh parts can be linked copies".into());
        }
        // A placed prop's part stays out of linked groups: the prop is placed again instead.
        if linked && placed_of(before.companion(), id).is_some() {
            return refuse(placed_link_refusal(id));
        }
        let same = self.opts.into == Some(ArrayPartOptsInto::Same);
        if self.state.is_some() && !same {
            return refuse("state can only be used with into: 'same'".into());
        }
        let same_pair = if same { Some(editable_part_state(d, id, self.state, &what)?) } else { None };
        let Some(p) = d.parts.held(id) else { return refuse(format!("there is no part {id} in this design")) };
        let own = same_pair.map(|(m, _)| m).or_else(|| own_mesh(p)).map_or(0.0, |m| tris(m));
        let total = others(d, &[id]) + a.count * own;
        let fits = || {
            if total > max_shape_triangles() {
                return Err(over_budget(&what, &format!("{} copies would leave the design with {}", grouped(a.count), triangles(total)), Some("; use fewer copies, or a simpler part"), None));
            }
            Ok(())
        };
        if let Some((faces, st)) = same_pair {
            fits()?;
            let out = a.faces(faces)?;
            // Copies that meet, or come within SNAP_FT of each other, as every hull tool counts points that near.
            if let Some(m) = meeting_copies(&copies_of(&out, faces.faces()), Some(SNAP_FT)) {
                let how = if m.touch { "meet".to_owned() } else { format!("come within {} of each other", snap_text()) };
                let text = format!("{what}: copies {} and {} {how} at {} (copies count from 0, the part itself)", m.a, m.b, point_text(&m.at));
                return Err(match array_hint(&self.spec, &a, faces) {
                    Some((said, suggest)) => SohError::with_suggest(format!("{text}; {said}"), suggest),
                    None => SohError::new(text),
                });
            }
            return replaced_state(before, id, st, &out, vec![format!("part {id} now holds {} copies of itself: added {}", a.count, count(own * (a.count - 1.0), "triangle"))]);
        }
        if !can_transform(p) {
            return refuse(format!("{} can't be moved yet, so it can't be copied to other places", describe_part(p)));
        }
        if d.parts.len() as f64 + a.count - 1.0 > max_parts() {
            return refuse(format!("{} copies would take the design past {} parts, the most the game gives a part id to", a.count - 1.0, grouped(max_parts())));
        }
        fits()?;
        // As with one copy, none is in a light area made for the part itself.
        let plain = crate::interior::dim_fixes::plain_part(d, before.companion(), id);
        let mut r = InTurnResult::start(&plain.as_ref().map_or_else(|| d.clone(), |x| crate::model::commands::replace_parts(d, std::slice::from_ref(x))));
        for m in &a.matrices[1..] {
            r = r.step(|d| duplicate_part(d, id, Some(m))).map_err(|e| match e.message.strip_prefix("can't duplicate ").and_then(|x| x.split_once(':')) {
                Some((_, why)) => SohError::new(format!("{what}:{why}")),
                None => e,
            })?;
        }
        let ids: Vec<PartId> = r.change.ids.as_ref().map_or(vec![], |x| x.added.clone());
        // The copies of 'same' mode have every sign of zero cleared; these go through the same, so one spec gives the same
        // bytes whichever way its copies are kept.
        let cleared: Vec<(u32, Arc<Part>)> = ids
            .iter()
            .filter_map(|x| {
                let q = r.design.parts.held(*x)?;
                let body = match &q.body {
                    PartBody::List { mesh, suffix } => PartBody::List { mesh: clear_negative_zero(mesh), suffix: suffix.clone() },
                    PartBody::Quad { mesh, suffix } => PartBody::Quad { mesh: clear_negative_zero(mesh), suffix: suffix.clone() },
                    _ => return None,
                };
                Some((r.design.parts.place_of(*x)?, Arc::new(q.with_body(body))))
            })
            .collect();
        let design = r.design.with_parts(r.design.parts.with_replaced(&cleared));
        let design = if plain.is_some() { crate::model::commands::replace_parts(&design, std::slice::from_ref(p)) } else { design };
        let note = format!("added {} of part {id} as part{} {}", plural(ids.len() as f64, "copy", "copies"), if ids.len() == 1 { "" } else { "s" }, and_list(&ids));
        let from: Vec<MadeFrom> = ids.iter().zip(&a.matrices[1..]).map(|(new, m)| MadeFrom { new: *new, of: id, m: *m }).collect();
        let done = Made::new(design, r.change.with_notes([note])).made_from(from);
        if !linked {
            return Ok(done);
        }
        // The part and its copies become linked copies, each placed by its copy's matrix; each gets the part's live symmetry
        // moved with it.
        let copies: Vec<(PartId, Mat4)> = ids.into_iter().zip(a.matrices[1..].iter().copied()).collect();
        Ok(done.recording(move |c, _| {
            let links = link_copies(&c.links, id, &copies);
            copy_symmetry(&Arc::new(Companion { links, ..(*c).clone() }), id, &copies)
        }))
    }
}

/// Tapers, twists or bends Hull or Mesh part `id` over `range` along an axis, as deformFaces does with `deform` ({ taper: { scale } }, { twist: { angleDeg } } or { bend: { angleDeg, toward } }) and `range` ({ axis, through?, from, ...
#[derive(Clone)]
pub struct DeformPart {
    pub id: PartId,
    pub deform: DeformSpec,
    pub range: DeformRange,
    pub state: Option<StateId>,
}

impl Op for DeformPart {
    fn label(&self) -> String {
        format!("Deform part {}", self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        on_whole_walls(before, &[self.id], |s| self.on(s))
    }
}

impl DeformPart {
    /// The edit on the part as it stands.
    fn on(&self, before: &State) -> Result<Made<'static>, SohError> {
        let (id, d) = (self.id, before.design());
        let what = format!("can't deform part {id}");
        let (faces, st) = editable_part_state(d, id, self.state, &what)?;
        let total = others(d, &[id]) + tris(faces);
        if total > max_shape_triangles() {
            return Err(over_budget(&what, &format!("the deformed part would leave the design with {}", triangles(total)), None, None));
        }
        let r = deform_faces(faces, &self.deform, &self.range, &what)?;
        let axis = match self.range.axis {
            AxisOrDirection::Axis(a) => ["x", "y", "z"][a as usize].to_owned(),
            AxisOrDirection::Direction(v) => format!("[{}]", v.map(to_js_string).join(", ")),
        };
        let (word, did) = deformed_text(id, &self.deform);
        let mut notes = vec![format!("{did} along {axis}, over {} of the axis", metres(self.range.to - self.range.from, None))];
        if r.bent_quads != 0.0 {
            notes.push(format!("{} of part {id} bent out of flat and {} now stored as two triangles", count(r.bent_quads, "quad"), if r.bent_quads == 1.0 { "is" } else { "are" }));
        }
        if r.normals_pulled != 0.0 {
            notes.push(format!("{} of part {id} ended more than 89° from {} the triangle's own", count(r.normals_pulled, "corner normal"), if r.normals_pulled == 1.0 { "its triangle and takes" } else { "their triangles and take" }));
        }
        if !r.coarse.is_empty() {
            let most = js_round(r.coarse.iter().fold(f64::NEG_INFINITY, |m, c| js_max(m, c.turn_deg)));
            let places: Vec<String> = r.coarse.iter().take(COARSE_PLACES).map(|c| point_text(&c.at)).collect();
            let more = r.coarse.len() - places.len();
            let list = if more > 0 { format!("{} and {more} more", places.join(", ")) } else { and_list(&places) };
            notes.push(format!("edges of part {id} run across {}° of the {word} without a point, at {list}; it will look faceted there; loop cut first", to_js_string(most)));
        }
        // Bending keeps the triangles in their order (a quad bent out of flat is the same two), so what lies on the part goes along corner by corner,
        // however far: looked for from its old place, a line on a hull bent by more than half a foot would stay behind.
        let (design, told) = replace_geometry(d, id, &r.faces, &ReplaceGeometryOpts { state: st })?;
        let motions = motions_by_place(d, &design, false);
        Ok(made(before, design, told, notes, vec![]).moving(motions))
    }
}

/// Decimates Hull or Mesh parts `ids` (decimate.ts decimateMeshes): fewer triangles for nearly the same shape, by merging points into their neighbours, none moving, in one undo step.
#[derive(Clone)]
pub struct DecimateParts {
    pub ids: Vec<PartId>,
    pub plan: DecimatePlan,
    /// Whether the points where a part meets another stay.
    pub keep_joins: bool,
    pub state: Option<StateId>,
}

impl Op for DecimateParts {
    fn label(&self) -> String {
        let list = once(&self.ids);
        if list.len() > 1 { format!("Decimate {} parts", list.len()) } else { format!("Decimate {}", named(&list)) }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        on_whole_walls(before, &once(&self.ids), |s| self.on(s))
    }
}

impl DecimateParts {
    /// The edit on the parts as they stand.
    fn on(&self, before: &State) -> Result<Made<'static>, SohError> {
        let (list, d, plan) = (once(&self.ids), before.design(), &self.plan);
        if list.is_empty() {
            return Err(SohError::new("can't decimate parts: give at least one part id, as a list such as [3]"));
        }
        let (many, named) = (list.len() > 1, named(&list));
        let what = format!("can't decimate {named}");
        let parts_and_states = list.iter().map(|id| editable_part_state(d, *id, self.state, &what)).collect::<Result<Vec<_>, _>>()?;
        let (parts, states): (Vec<_>, Vec<_>) = parts_and_states.into_iter().unzip();
        let meshes: Vec<HullMesh> = parts.iter().map(|m| to_mesh(m)).collect();
        let counts: Vec<f64> = meshes.iter().map(|m| m.tris.len() as f64).collect();
        let was = counts.iter().fold(0.0, |n, c| n + c);
        let target = target_count(plan, was, &format!("{named} {}", if many { "have" } else { "has" }), &what)?;
        let joins = joins_of(d, &list, &meshes);
        let pinned: Option<Vec<Option<Vec<bool>>>> = self.keep_joins.then(|| joins.iter().map(|j| Some(j.points.clone())).collect());
        let mesh = &plan.mesh;
        let r = decimate_meshes(&meshes, target, &DecimateMeshesOpts { max_error_ft: mesh.max_error_ft, crease_deg: mesh.crease_deg, locked: mesh.locked.clone() }, &what, pinned.as_deref())?;
        let out = r.meshes.iter().zip(&parts).map(|(m, p)| mesh_faces(m, Some(p), Some(&what))).collect::<Result<Vec<_>, _>>()?;
        let left: Vec<f64> = r.meshes.iter().map(|m| m.tris.len() as f64).collect();
        let after = left.iter().fold(0.0, |n, c| n + c);
        let bound = mesh.max_error_ft.map_or("undefined".into(), cm_text);
        let by_error = plan.form == DecimatePlanForm::MaxErrorFt;
        let goal = match plan.form {
            DecimatePlanForm::MaxErrorFt => format!("as far as it goes within {bound} cm"),
            DecimatePlanForm::Ratio => format!("{} ({}% of {}), kept within {bound} cm", triangles(target), to_js_string(js_round(plan.value * 1000.0) / 10.0), grouped(was)),
            DecimatePlanForm::Triangles => format!("{}, kept within {bound} cm", triangles(target)),
        };
        // "to" a target that was reached; "toward" one it stopped short of (the note after says why it stopped).
        let short = !by_error && after > target;
        let far = |i: usize| cm_text(surface_distance(&meshes[i], &r.meshes[i]));
        let mut notes = vec![format!("decimated {named} {} {goal}: {} became {}", if short { "toward" } else { "to" }, triangles(was), grouped(after))];
        if many {
            notes.extend((0..list.len()).map(|i| format!("part {}: {} became {}, the surface moved at most {} cm", list[i], triangles(counts[i]), grouped(left[i]), far(i))));
        } else {
            // One part: its figures once, in the one note.
            notes[0] += &format!(", the surface moved at most {} cm", far(0));
        }
        if short {
            let why = if r.stopped_by == DecimateStop::Error { format!("moving the surface by more than {bound} cm") } else { "breaking a crease, seam or join".into() };
            notes.push(format!("stopped at {}: no more points could go without {why}", triangles(after)));
        }
        if mesh.max_error_ft == Some(0.0) {
            notes.push("with a bound of 0, only points exactly on flat faces and straight lines can go; on sloping faces rounding can keep them all".into());
        }
        for (i, j) in joins.iter().enumerate() {
            let at = j.points.iter().filter(|on| **on).count() as f64;
            if at == 0.0 {
                continue;
            }
            let (id, on, at_text) = (list[i], self::named(&j.with), count(at, "point"));
            if self.keep_joins {
                notes.push(format!("{at_text} of part {id} where it meets {on} {}, so the join is kept", if at == 1.0 { "stays" } else { "stay" }));
                continue;
            }
            let stayed: HashSet<[u64; 3]> = r.meshes[i].pos.iter().map(key).collect();
            let went = meshes[i].pos.iter().zip(&j.points).filter(|(p, on)| **on && !stayed.contains(&key(p))).count();
            if went != 0 {
                notes.push(format!("joins weren't kept: {went} of the {at_text} of part {id} where it meets {on} went; where they did, the parts no longer meet point to point"));
            }
        }
        for i in 0..list.len() {
            let s = split_share(&meshes[i], mesh.crease_deg);
            if !(counts[i] - left[i] < LITTLE_SHARE * counts[i] && s.all > MOSTLY_SPLIT) {
                continue;
            }
            // Each cause named when it splits at least half the edges that are split.
            let why = match (s.uv >= s.all / 2.0, s.shading >= s.all / 2.0) {
                (true, true) => "its faces don't share UVs and it is shaded flat; lay its UVs with autoUV first (and smooth it with smoothParts, if it should look round), then decimate",
                (true, false) => "its faces don't share UVs (a UV tile to each face, as stock shapes have); lay its UVs with autoUV first, then decimate",
                (false, true) => "it is shaded flat, each face with normals of its own, so only points inside flat areas can go; smooth it with smoothParts first if it should look round",
                (false, false) => "its faces don't share their glow or trailer data",
            };
            notes.push(format!("part {} changed little: {why}", list[i]));
        }
        let r = replace_all_states(d, &list, &states, &out)?;
        Ok(made(before, r.design, r.change, notes, vec![]))
    }
}

/// Gives Hull or Mesh part `id`, an open surface, an even thickness, as shellFaces does with `opts` ({ thickness, side?, rim? }): a copy of its faces behind them ('in', the default), in front ('out') or half each way ('both'), ...
#[derive(Clone)]
pub struct ShellPart {
    pub id: PartId,
    pub opts: ShellOptions,
    pub state: Option<StateId>,
}

impl Op for ShellPart {
    fn label(&self) -> String {
        format!("Shell part {}", self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (id, d, o) = (self.id, before.design(), &self.opts);
        let what = format!("can't shell part {id}");
        let (faces, st) = editable_part_state(d, id, self.state, &what)?;
        let r = shell_faces(faces, o, &what, Some(&format!("part {id}")), Some(others(d, &[id])))?;
        let side = match o.side.unwrap_or(ShellOptionsSide::In) {
            ShellOptionsSide::In => "grown in behind its faces",
            ShellOptionsSide::Out => "grown out in front of its faces",
            ShellOptionsSide::Both => "grown half behind its faces and half in front",
        };
        let closes = if r.rims == 1.0 { "closes" } else { "close" };
        replaced_state(before, id, st, &r.faces, vec![format!("part {id} is now a shell {} thick, {side}; {} {closes} its open edges", metres(o.thickness, None), count(r.rims, "rim"))])
    }
}

/// Moves the points `elements` names (a MeshElements: points, edges or faces) of Hull or Mesh part `id` by `matrix` (affine, as transformParts takes it; a scale of 0 along an axis flattens), as moveElementsFaces does with `opts` ...
#[derive(Clone)]
pub struct MoveElements {
    pub id: PartId,
    pub elements: MeshElements,
    pub matrix: Mat4,
    pub opts: MoveOptions,
    pub state: Option<StateId>,
}

impl Op for MoveElements {
    fn label(&self) -> String {
        format!("Move points of part {}", self.id)
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Tool(Tool::Move { elements: &self.elements, by: &self.matrix, o: &self.opts })
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let (id, d) = (self.id, before.design());
        let what = format!("can't move points of part {id}");
        // A body that keeps its lines (C).
        if let Some(made) = in_ship(self, self.id, before, cx, &what)? {
            return Ok(made);
        }
        let (faces, st) = editable_part_state(d, id, self.state, &what)?;
        let r = move_elements_faces(faces, &self.elements, &self.matrix, &self.opts, &what)?;
        let r = MoveElementsFacesResult { faces: tiles_kept(d, before.companion(), id, &r.faces, &Went::Points(&r.moves)), ..r };
        let mut note = format!("moved {} of part {id}", count(r.moved, "point"));
        if r.reached > 0.0 {
            note += &format!(", and {} around by a share", count(r.reached, "point"));
        }
        points_moved_state(before, id, st, &r, note)
    }
}

/// Part `id` with its points moved as `r` says, for the edits that move points: `note` first, then what went on that the user
/// may not have meant.
#[allow(dead_code)]
pub(crate) fn points_moved<'a>(before: &State, id: PartId, r: &MoveElementsFacesResult, note: String) -> Result<Made<'a>, SohError> {
    points_moved_state(before, id, None, r, note)
}

pub(crate) fn points_moved_state<'a>(before: &State, id: PartId, state: Option<StateId>, r: &MoveElementsFacesResult, note: String) -> Result<Made<'a>, SohError> {
    // The count is routine; the rest warn, each with its short form.
    let mut warnings = vec![];
    let mut warn = |n: f64, one: &str, many: &str, short: String| {
        if n != 0.0 {
            warnings.push(NoteWarning { note: if n == 1.0 { one.to_owned() } else { format!("{n} {many}") }, short, parts: None });
        }
    };
    let (merged, bent) = (f64::from(r.merged), count(r.bent_quads, "quad"));
    warn(merged, "1 point landed on another and was merged", "points landed on others and were merged", format!("{} merged", count(merged, "point")));
    warn(r.bent_quads, "1 quad bent out of flat and is now stored as two triangles", "quads bent out of flat and are now stored as two triangles", format!("{bent} split into triangles"));
    warn(r.turned, "1 triangle turned over; it now shows its back to the side it faced", "triangles turned over; they now show their back to the side they faced", format!("{} turned over", count(r.turned, "triangle")));
    warn(r.off_surface, "1 point left the surface it was on, so its UVs were kept", "points left the surface they were on, so their UVs were kept", format!("{} left the surface", count(r.off_surface, "point")));
    let their = if r.creased == 1.0 { "its" } else { "their" };
    warn(r.creased, "1 point would have crossed a sharp edge, so its UVs were kept", "points would have crossed a sharp edge, so their UVs were kept", format!("{} kept {their} UVs at a sharp edge", count(r.creased, "point")));
    let mut notes = vec![note];
    if r.along > 0 {
        notes.push(format!("{} lying on a moved edge went along with it", count(f64::from(r.along), "corner")));
    }
    if r.joined > 0 {
        notes.push(format!("{} lying on a neighbor's edge {} joined to it", count(f64::from(r.joined), "corner"), if r.joined == 1 { "was" } else { "were" }));
    }
    notes.extend(warnings.iter().map(|w| w.note.clone()));
    replaced_moving_state(before, id, state, &r.faces, notes, warnings, vec![HullMotion::Moved { part: id, points: pairs(&r.moves) }])
}

/// Part `id` with its faces parted and every point where it was, for an edit after which the overlays, the pins and the rooms
/// have nothing to follow.
#[allow(dead_code)]
pub(crate) fn remade_in_place<'a>(before: &State, id: PartId, faces: &Arc<Mesh>, notes: Vec<String>) -> Result<Made<'a>, SohError> {
    remade_in_place_state(before, id, None, faces, notes)
}

pub(crate) fn remade_in_place_state<'a>(before: &State, id: PartId, state: Option<StateId>, faces: &Arc<Mesh>, notes: Vec<String>) -> Result<Made<'a>, SohError> {
    replaced_moving_state(before, id, state, faces, notes, vec![], vec![HullMotion::Moved { part: id, points: vec![] }])
}

/// Merges the points `elements` names (a MeshElements) of Hull or Mesh part `id` as `opts.at` says (mergePointsFaces): at their center, at the first or last picked ({ points } only, in the order picked), or each connected group at ...
#[derive(Clone)]
pub struct MergePoints {
    pub id: PartId,
    pub elements: MeshElements,
    pub opts: MergePointsOpts,
    pub state: Option<StateId>,
}

impl Op for MergePoints {
    fn label(&self) -> String {
        format!("Merge points of part {}", self.id)
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Tool(Tool::Merge { elements: &self.elements, at: self.opts.at })
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let id = self.id;
        let what = format!("can't merge points of part {id}");
        // A body that keeps its lines (C).
        if let Some(made) = in_ship(self, self.id, before, cx, &what)? {
            return Ok(made);
        }
        let (faces, st) = editable_part_state(before.design(), id, self.state, &what)?;
        let r = merge_points_faces(faces, &self.elements, self.opts.at, &what, &format!("part {id}"))?;
        replaced_moving_state(before, id, st, &r.faces, merge_notes(&r), vec![], vec![HullMotion::Reseat { part: id, points: Some(pairs(&r.moves)) }])
    }
}

/// Merges the points of Hull or Mesh part `id` (or those `opts.elements` names) that lie closer than `opts.distanceFt` to a lower-numbered one into it, which keeps its place (mergeByDistanceFaces).
#[derive(Clone)]
pub struct MergeByDistance {
    pub id: PartId,
    pub opts: MergeByDistanceOpts,
    pub state: Option<StateId>,
}

impl Op for MergeByDistance {
    fn label(&self) -> String {
        format!("Merge by distance in part {}", self.id)
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Tool(Tool::MergeNear { elements: self.opts.elements.as_ref(), distance_ft: self.opts.distance_ft })
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let id = self.id;
        let what = format!("can't merge by distance in part {id}");
        // A body that keeps its lines (C).
        if let Some(made) = in_ship(self, self.id, before, cx, &what)? {
            return Ok(made);
        }
        let (faces, st) = editable_part_state(before.design(), id, self.state, &what)?;
        let far = self.opts.distance_ft;
        match merge_by_distance_faces(faces, far, self.opts.elements.as_ref(), &what, &format!("part {id}"))? {
            Some(r) => replaced_moving_state(before, id, st, &r.faces, merge_notes(&r), vec![], vec![HullMotion::Reseat { part: id, points: Some(pairs(&r.moves)) }]),
            None => {
                let note = none_closer_text(far);
                let mut told = ChangeEvent::nothing().with_notes([note.clone()]);
                told.warnings.push(NoteWarning { note, short: none_closer_short(far), parts: None });
                Ok(Made::new(before.design().clone(), told))
            }
        }
    }
}

/// Dissolves the points, edges or faces `elements` names (a MeshElements) of Hull or Mesh part `id` (dissolveFaces): the faces round them become one region, triangulated again keeping its outline.
#[derive(Clone)]
pub struct Dissolve {
    pub id: PartId,
    pub elements: MeshElements,
    pub state: Option<StateId>,
}

impl Op for Dissolve {
    fn label(&self) -> String {
        format!("Dissolve in part {}", self.id)
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Tool(Tool::Dissolve { elements: &self.elements })
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let id = self.id;
        let what = format!("can't dissolve in part {id}");
        // A body that keeps its lines (C).
        if let Some(made) = in_ship(self, self.id, before, cx, &what)? {
            return Ok(made);
        }
        let (faces, st) = editable_part_state(before.design(), id, self.state, &what)?;
        let r = dissolve_faces(faces, &self.elements, &what)?;
        let one = match r.form {
            DissolvedForm::Points => "point",
            DissolvedForm::Edges => "edge",
            DissolvedForm::Faces => "face",
        };
        replaced_state(before, id, st, &r.faces, vec![format!("dissolved {}; {} triangulated again", count(r.named, one), count(r.regions, "region"))])
    }
}

/// Deletes the points, edges or faces `elements` names (a MeshElements) of a face-list or state-mesh part `id` (deleteFaces): the faces using them go, as Blender's Delete does, and the corners round the hole are relit.
#[derive(Clone)]
pub struct DeleteElements {
    pub id: PartId,
    pub elements: MeshElements,
    pub state: Option<StateId>,
}

impl Op for DeleteElements {
    fn label(&self) -> String {
        format!("Delete in part {}", self.id)
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Tool(Tool::Delete { elements: &self.elements })
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let id = self.id;
        let what = format!("can't delete in part {id}");
        // A body that keeps its lines (C).
        if let Some(made) = in_ship(self, self.id, before, cx, &what)? {
            return Ok(made);
        }
        let (faces, st) = editable_part_state(before.design(), id, self.state, &what)?;
        let r = delete_faces(faces, &self.elements, &what, &format!("part {id}"))?;
        replaced_state(before, id, st, &r.faces, vec![format!("deleted {}", count(r.deleted, "face"))])
    }
}

/// Extrudes the edges `elements` names (edges, or with points the edges between picked points; faces are refused) of Hull or Mesh part `id` by `opts.offset`, as extrudeEdgesAs does: each edge grows a quad out to its copy, an open ...
#[derive(Clone)]
pub struct ExtrudeEdges {
    pub id: PartId,
    pub elements: MeshElements,
    pub opts: ExtrudeEdgesOptions,
    pub state: Option<StateId>,
}

impl Op for ExtrudeEdges {
    fn label(&self) -> String {
        "Extrude".into()
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Tool(Tool::Extrude { elements: &self.elements, offset: &self.opts.offset })
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let (id, d) = (self.id, before.design());
        let what = format!("can't extrude edges of part {id}");
        // A body that keeps its lines (C).
        if let Some(made) = in_ship(self, self.id, before, cx, &what)? {
            return Ok(made);
        }
        let (faces, st) = editable_part_state(d, id, self.state, &what)?;
        let r = extrude_edges_as(faces, &self.elements, &self.opts.offset, &what, Some(others(d, &[id])))?;
        // The new faces come after the part's own and carry on their texture.
        let out = continue_uv_on(d, &r.faces, &(faces.faces()..r.faces.faces()).collect::<Vec<_>>(), None)?.faces;
        let mut notes = vec![format!("extruded {} of part {id} into {}", count(f64::from(r.edges), "edge"), count(r.added, "face"))];
        if r.fins != 0.0 {
            notes.push(EXTRUDE_FIN_NOTE.to_owned());
        }
        replaced_state(before, id, st, &out, notes)
    }
}

// ------------------------------------------------------------------ what callers give; `place` begins each refusal

fn no<T>(place: &str, text: String) -> Result<T, SohError> {
    Err(SohError::new(format!("{place}: {text}")))
}

/// A property that is there; null counts as left out, as JSON gives it.
fn given<'v>(o: &'v Map, k: &str) -> Option<&'v Value> {
    o.get(k).filter(|v| !matches!(v, Value::Null | Value::Undef))
}

/// The options given, of these names; an empty object when they were left out.
fn options<'v>(v: &'v Value, names: &[&str], place: &str, none: &'v Map) -> Result<&'v Map, SohError> {
    check_options(Some(v), names, "the options", place, &[], None)?;
    Ok(if let Value::Obj(o) = v { o } else { none })
}

fn read_group(o: &Map, place: &str) -> Result<Option<String>, SohError> {
    match given(o, "group") {
        None => Ok(None),
        Some(Value::Str(s)) => Ok(Some(s.clone())),
        v => no(place, format!("the group must be a name, got {}", json_text(v))),
    }
}

fn read_id(v: Option<&Value>, name: &str, place: &str) -> Result<PartId, SohError> {
    match v {
        Some(Value::Num(x)) if x.trunc() == *x && (0.0..=65535.0).contains(x) => Ok(PartId(*x as u16)),
        v => no(place, format!("{name} must be a part id, a whole number from 0 to 65535, got {}", json_text(v))),
    }
}

impl FromValue for HullPartOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let none = Map::new();
        let o = options(v, &["type", "group", "replace", "flatColor", "clearCuts"], place, &none)?;
        let ty = match given(o, "type") {
            None => None,
            Some(Value::Str(s)) if HullPartOptionsType::from_name(s).is_some() => HullPartOptionsType::from_name(s),
            v => return no(place, format!("the type must be 'Hull' or 'Mesh', got {}", json_text(v))),
        };
        let group = read_group(o, place)?;
        let replace = given(o, "replace").map(|v| read_id(Some(v), "replace", place)).transpose()?;
        let flat_color = match given(o, "flatColor") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            v => return no(place, format!("flatColor must be true or false, got {}", json_text(v))),
        };
        let clear_cuts = match given(o, "clearCuts") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            v => return no(place, format!("clearCuts must be true or false, got {}", json_text(v))),
        };
        Ok(HullPartOptions { ty, group, replace, flat_color, clear_cuts })
    }
}

impl FromValue for CutterSpec {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let Value::Obj(o) = v else { return no(place, "the cutter must be { faces }, { part } or { profile, frame, depth, standoff? }".into()) };
        let forms: Vec<&str> = ["faces", "part", "profile"].into_iter().filter(|k| o.get(k).is_some()).collect();
        let [form] = forms.as_slice() else {
            let got = if forms.is_empty() { json_text(Some(&Value::List(o.iter().map(|(k, _)| Value::Str(k.to_string())).collect()))) } else { format!("{} together", forms.join(" and ")) };
            return no(place, format!("give the cutter as one of {{ faces }}, {{ part }} or {{ profile, frame, depth, standoff? }}, not {got}"));
        };
        let names: &[&str] = if *form == "profile" { &["profile", "frame", "depth", "standoff"] } else { &[*form] };
        check_names(o, names, "the cutter", place, &[], None)?;
        match *form {
            "part" => Ok(CutterSpec::Part { part: read_id(o.get("part"), "the cutter's part", place)? }),
            "faces" => match o.get("faces") {
                Some(v @ Value::List(l)) if !l.is_empty() => Ok(CutterSpec::Faces { faces: mesh_of_faces(&crate::api::plain::faces(v, &format!("{place}: the cutter's faces"))?, false, true)? }),
                _ => no(place, "the cutter's faces must be a list of faces making a closed solid".into()),
            },
            _ => {
                let Some(Value::Obj(f)) = o.get("frame") else { return no(place, "the cutter's frame must be { origin, u, v }".into()) };
                check_names(f, &["origin", "u", "v"], "the cutter's frame", place, &[], None)?;
                let point = |k: &str| crate::build::hull::select::point_arg(f.get(k).unwrap_or(&Value::Undef), &format!("the frame's {k}"), place);
                let frame = Frame { origin: point("origin")?, u: point("u")?, v: point("v")? };
                let depth = match o.get("depth") {
                    Some(Value::Num(x)) if x.is_finite() && *x > 0.0 => *x,
                    v => return no(place, format!("the cutter's depth must be a number of feet above 0, got {}", json_text(v))),
                };
                let standoff = match given(o, "standoff") {
                    None => None,
                    Some(Value::Num(x)) if x.is_finite() && *x >= 0.0 => Some(*x),
                    v => return no(place, format!("the cutter's standoff must be a number of feet, 0 or more, got {}", json_text(v))),
                };
                let profile = read_profile(o.get("profile"), &format!("{place}: the cutter's profile: sectionLoft (section 0)"))?;
                Ok(CutterSpec::ProfileFrame { profile, frame, depth, standoff })
            }
        }
    }
}

impl FromValue for CutOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        const MODES: &str = "pocket, hole, subtract, intersect, union";
        let none = Map::new();
        if matches!(v, Value::Null | Value::Undef) {
            return no(place, format!("give the options, at least the mode: {MODES}"));
        }
        let o = options(v, &["mode", "faceAttributes", "keepCutter", "mergeFlat"], place, &none)?;
        let mode = if let Some(Value::Str(s)) = o.get("mode") { CutOptionsMode::from_name(s) } else { None };
        let Some(mode) = mode else { return no(place, format!("the mode must be one of {MODES}, got {}", json_text(o.get("mode")))) };
        let face_attributes = read_patch(o, place)?;
        let keep_cutter = match given(o, "keepCutter") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            v => return no(place, format!("keepCutter must be true or false, got {}", json_text(v))),
        };
        let merge_flat = match given(o, "mergeFlat") {
            None => None,
            Some(Value::Bool(b)) => Some(CutOptionsMergeFlat::Flag(*b)),
            Some(Value::Obj(m)) => {
                check_names(m, &["maxDeg"], "mergeFlat", place, &[], None)?;
                match m.get("maxDeg") {
                    Some(Value::Num(x)) if (0.0..=5.0).contains(x) => Some(CutOptionsMergeFlat::MaxDeg { max_deg: *x }),
                    v => return no(place, format!("mergeFlat's maxDeg must be a number of degrees from 0 to 5, got {}", json_text(v))),
                }
            }
            v => return no(place, format!("mergeFlat must be true, false or {{ maxDeg }}, got {}", json_text(v))),
        };
        Ok(CutOptions { mode, face_attributes, keep_cutter, merge_flat })
    }
}

fn read_patch(o: &Map, place: &str) -> Result<Option<AttrPatch>, SohError> {
    given(o, "faceAttributes").map(|v| AttrPatch::from_value(v, &format!("{place}: faceAttributes"))).transpose()
}

impl FromValue for PlatesOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let none = Map::new();
        let o = options(v, &["into", "group", "faceAttributes"], place, &none)?;
        let into = given(o, "into").map(|v| read_id(Some(v), "into", place)).transpose()?;
        let group = read_group(o, place)?;
        if into.is_some() && group.is_some() {
            return no(place, "into keeps that part's own group; leave group out, or add the plates as a new part without into".into());
        }
        Ok(PlatesOptions { into, group, face_attributes: read_patch(o, place)? })
    }
}

/// The plates of an addPlates, each named by its place in the list.
fn read_plates(v: Option<&Value>, place: &str) -> Result<Vec<PlateSpec>, SohError> {
    match v {
        Some(Value::List(l)) if !l.is_empty() => {
            if l.len() as f64 > MAX_PLATES {
                return no(place, format!("at most {MAX_PLATES} plates in one edit, got {}; add them in several", l.len()));
            }
            // Each plate is judged whole before the next one is read.
            let one = |(i, v)| {
                let at = format!("{place}: plates[{i}]");
                let plate = PlateSpec::from_value(v, &at)?;
                plate_sizes(&plate, &at)?;
                Ok(plate)
            };
            l.iter().enumerate().map(one).collect()
        }
        _ => no(place, "give at least one plate, as a list of { outline, frame, lift, ... }".into()),
    }
}

/// `place` ends with the end's name: "can't bridge part 5: endA".
impl FromValue for BridgeEnd {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let (what, name) = place.rsplit_once(": ").unwrap_or((place, "the end"));
        let form = if let Value::Obj(o) = v { ["region", "opening"].into_iter().find(|k| o.get(k).is_some()).map(|k| (o, k)) } else { None };
        let Some((o, form)) = form else { return no(what, format!("give {name} as {{ part?, region: faces }} or {{ part?, opening: edge }}, got {}", json_text(Some(v)))) };
        check_options(Some(v), &["part", form], name, what, &[], None)?;
        let part = given(o, "part").map(|v| read_id(Some(v), &format!("{name}'s part"), what)).transpose()?;
        let end = o.get(form).unwrap_or(&Value::Undef);
        Ok(if form == "region" { BridgeEnd::Region { part, region: FaceSelector::from_value(end, what)? } } else { BridgeEnd::Opening { part, opening: EdgeRef::from_value(end, what)? } })
    }
}

impl FromValue for ArrayPartOpts {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let none = Map::new();
        let o = options(v, &["into", "linked"], place, &none)?;
        let into = match given(o, "into") {
            None => None,
            Some(Value::Str(s)) if ArrayPartOptsInto::from_name(s).is_some() => ArrayPartOptsInto::from_name(s),
            v => return no(place, format!("into must be 'parts' or 'same', got {}", json_text(v))),
        };
        let linked = match given(o, "linked") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            v => return no(place, format!("linked must be true or false, got {}", json_text(v))),
        };
        if linked == Some(true) && into == Some(ArrayPartOptsInto::Same) {
            return no(place, "linked copies are parts of their own, so linked: true goes with into 'parts'".into());
        }
        Ok(ArrayPartOpts { into, linked })
    }
}

impl FromValue for MergePointsOpts {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        Ok(MergePointsOpts { at: merge_options(v, place)?.at })
    }
}

impl FromValue for MergeByDistanceOpts {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let o = merge_distance_options(v, place)?;
        Ok(MergeByDistanceOpts { distance_ft: o.distance_ft, elements: o.elements })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::conform::{ConformOptions, ConformToSurface};
    use crate::build::hull::join_faces::JoinFlatFaces;
    use crate::build::hull::knife::{KnifeCut, KnifeLine, KnifeView};
    use crate::build::hull::shade::{MarkEdges, MarkHow, MarkOptions, ShadeFaces, ShadeHow, ShadeOptions};
    use crate::build::hull::slide::{SlideElements, SlideOptions};
    use crate::build::hull::subdivide::SubdivideOptionsMode;
    use crate::format::binary::Writer;
    use crate::format::build::box_faces;
    use crate::format::part_types::{DECAL, DOOR, LANDING_GEAR, LIGHT_LENS, PATH_WALK, STATION_HELM, TURRET};
    use crate::model::state_parts::{decode_door, decode_landing_gear, decode_state_meshes, encode_turret, TurretBody, DOOR_CLOSED, DOOR_OPEN, GEAR_EXTENDED, GEAR_RETRACTED};
    use crate::model::testing::{design, plain, state_boxes, state_part, wrote};

    const PNG: [u8; 20] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82];

    fn write_sil(w: &mut Writer, valid: bool) {
        w.f32(3.25);
        for i in 0..3 {
            w.f64(10.0 + f64::from(i));
            w.f64(-10.0 - f64::from(i));
            if valid {
                w.raw(&[0, 0, 0, 1]);
                w.raw(&PNG);
            } else {
                w.raw(&[0; 4]);
            }
        }
    }

    fn run_op(s: &State, op: impl Op) -> State {
        let made = op.run(s, &mut Cx::default()).unwrap_or_else(|e| panic!("{}: {}", op.label(), e.message));
        State::new(made.design().clone(), s.companion().clone())
    }

    fn list_part(id: u16, ty: u8, min: Vec3, max: Vec3) -> Arc<Part> {
        Arc::new(plain(id, ty, 0x11, PartBody::List { mesh: box_faces(&min, &max), suffix: Arc::default() }))
    }

    fn one_quad_part(id: u16, ty: u8) -> Arc<Part> {
        let mut b = MeshBuilder::new(2, 1);
        for p in [
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
        ] {
            b.corner(p, [0.0, 0.0, 1.0], [p[0], p[1]], &[0]);
        }
        b.face(2, &[0], &[], None);
        Arc::new(plain(id, ty, 0x11, PartBody::Quad { mesh: b.finish(None), suffix: Arc::default() }))
    }

    fn door_part(id: u16) -> Arc<Part> {
        let rest = wrote(|w| {
            write_sil(w, true);
            w.u8(0);
        });
        let p = state_part(DOOR, 0x11, DOOR_OPEN.0, &[DOOR_CLOSED.0, DOOR_OPEN.0], &rest);
        Arc::new(Part { id: PartId(id), ..p })
    }

    fn gear_part(id: u16) -> Arc<Part> {
        let rest = wrote(|w| {
            w.u8(2);
            w.u8(GEAR_EXTENDED.0);
            write_sil(w, true);
            w.u8(GEAR_RETRACTED.0);
            write_sil(w, true);
        });
        let p = state_part(LANDING_GEAR, 0x11, GEAR_EXTENDED.0, &[GEAR_EXTENDED.0, GEAR_RETRACTED.0], &rest);
        Arc::new(Part { id: PartId(id), ..p })
    }

    fn turret_part(id: u16) -> Arc<Part> {
        let body = TurretBody {
            base_axis: [0.0, 0.0, 1.0],
            base_pivot: [12.0, 22.0, 5.0],
            base_pivot_max: 1.5,
            base_pivot_min: -0.25,
            gun_axis: [1.0, 0.0, 0.0],
            gun_emit_loc: [12.25, 29.0, 8.5],
            gun_emit_vec: [0.0, 1.0, 0.0],
            gunner_location: [3.0, -4.0, 2.0],
            gunner_position: 2,
            gun_pivot: [12.0, 22.5, 8.0],
            gun_pivot_max: 0.75,
            gun_pivot_min: -0.5,
            module: Some(247),
            gunner_facing: Some([4.0, -2.0, 2.5]),
            gun_sight_loc: Some([12.5, 23.0, 9.0]),
        };
        let bare = Part { id: PartId(id), ..state_part(TURRET, 0x11, 1, &[], &[0; 187]) };
        Arc::new(encode_turret(&bare, StateId(1), state_boxes(&[0, 1, 2, 3]), &body).unwrap())
    }

    fn state_mesh_ref<'d>(d: &'d Design, id: PartId, st: StateId) -> &'d Arc<Mesh> {
        let p = d.parts.held(id).unwrap();
        let s = decode_state_meshes(p).unwrap().unwrap();
        &s.meshes.iter().find(|m| m.state == st).unwrap().mesh
    }

    fn flat_subdivide_opts() -> (SubdivideOptions, Checked) {
        let mut o = Map::new();
        o.insert("levels".into(), Value::Num(1.0));
        o.insert("mode".into(), Value::Str("flat".into()));
        let checked = subdivide_options(&Value::Obj(o), "test").unwrap();
        let opts = SubdivideOptions { levels: Some(1.0), mode: Some(SubdivideOptionsMode::Flat), ..Default::default() };
        (opts, checked)
    }

    #[test]
    fn editable_part_all_kinds() {
        let decal_id = PartId(1);
        let lens_id = PartId(2);
        let hull_id = PartId(3);
        let helm_id = PartId(4);
        let path_id = PartId(5);
        let door_id = PartId(6);
        let gear_id = PartId(7);
        let turret_id = PartId(8);
        let conform_id = PartId(9);

        let d = design(vec![
            list_part(decal_id.0, DECAL, [0.0; 3], [4.0; 3]),
            list_part(lens_id.0, LIGHT_LENS, [0.0; 3], [4.0; 3]),
            list_part(hull_id.0, HULL, [0.0; 3], [4.0; 3]),
            one_quad_part(helm_id.0, STATION_HELM),
            Arc::new(plain(path_id.0, PATH_WALK, 0x11, PartBody::Path(Arc::default()))),
            door_part(door_id.0),
            gear_part(gear_id.0),
            turret_part(turret_id.0),
            list_part(conform_id.0, DECAL, [0.5, 0.5, 5.0], [3.5, 3.5, 6.0]),
        ]);
        let s0 = State::new(d, Arc::new(Companion::default()));

        // Quad and Path are refused cleanly naming the part; List rejects explicit state; State rejects missing state.
        let e_quad = editable_part_state(s0.design(), helm_id, None, "test").err().unwrap().message;
        assert!(e_quad.contains("part 4") && e_quad.contains("single-quad"), "{e_quad}");
        let e_path = editable_part_state(s0.design(), path_id, None, "test").err().unwrap().message;
        assert!(e_path.contains("part 5") && e_path.contains("path"), "{e_path}");
        let e_list_st = editable_part_state(s0.design(), decal_id, Some(StateId(0)), "test").err().unwrap().message;
        assert!(e_list_st.contains("part 1") && e_list_st.contains("no states"), "{e_list_st}");
        let e_missing_st = editable_part_state(s0.design(), door_id, Some(StateId(99)), "test").err().unwrap().message;
        assert!(e_missing_st.contains("part 6") && e_missing_st.contains("99"), "{e_missing_st}");

        // Non-hull List parts (Decal, LightLens) succeed across topology ops.
        for id in [decal_id, lens_id] {
            let edge = EdgeRef::AB { a: [0.0, 0.0, 4.0], b: [4.0, 0.0, 4.0] };
            let _ = run_op(&s0, PushPull { id, region: FaceSelector::Faces { faces: vec![4] }, opts: PushPullOptions { distance: 1.0, direction: None, walls: None, segment: false }, state: None });
            let _ = run_op(&s0, ExtrudeEdges { id, elements: MeshElements::Edges { edges: vec![edge.clone()] }, opts: ExtrudeEdgesOptions { offset: [0.0, 0.0, 1.0] }, state: None });
            let _ = run_op(&s0, Inset { id, region: FaceSelector::Faces { faces: vec![4] }, opts: InsetOptions { width: 0.5, mode: None }, state: None });
            let _ = run_op(&s0, BevelEdges { id, edges: EdgeSelector::Edges { edges: vec![edge.clone()] }, opts: BevelOptions { width: 0.25, segments: Some(1.0), profile: Some(BevelOptionsProfile::Chamfer) }, state: None });

            let looped = run_op(&s0, LoopCut { id, edge: edge.clone(), opts: LoopCutOptions { count: Some(1.0), at: None }, state: None });
            let _ = run_op(
                &looped,
                SlideElements {
                    id,
                    elements: MeshElements::Edges {
                        edges: vec![
                            EdgeRef::AB { a: [2.0, 0.0, 4.0], b: [2.0, 4.0, 4.0] },
                            EdgeRef::AB { a: [2.0, 4.0, 4.0], b: [2.0, 4.0, 0.0] },
                            EdgeRef::AB { a: [2.0, 4.0, 0.0], b: [2.0, 0.0, 0.0] },
                            EdgeRef::AB { a: [2.0, 0.0, 0.0], b: [2.0, 0.0, 4.0] },
                        ],
                    },
                    opts: SlideOptions { factor: 0.25, side: Some([1.0, 0.0, 0.0]), even: false, flip: false, clamp: true, clip: vec![] },
                    state: None,
                },
            );

            let cut = run_op(
                &s0,
                KnifeCut {
                    id,
                    lines: vec![KnifeLine { points: vec![[0.0, 2.0, 4.0], [4.0, 2.0, 4.0]], from: KnifeView::Along([0.0, 0.0, -1.0]), project: false }],
                },
            );
            let _ = run_op(&cut, Dissolve { id, elements: MeshElements::Edges { edges: vec![EdgeRef::AB { a: [0.0, 2.0, 4.0], b: [4.0, 2.0, 4.0] }] }, state: None });
            let _ = run_op(&s0, DeleteElements { id, elements: MeshElements::FaceSelector(FaceSelector::Faces { faces: vec![4] }), state: None });

            let (sub_opts, sub_checked) = flat_subdivide_opts();
            let subd = run_op(&s0, SubdivideParts { ids: vec![id], opts: sub_opts, checked: sub_checked, state: None });
            let _ = run_op(&subd, JoinFlatFaces { ids: vec![id], state: None });

            let smooth = run_op(&s0, ShadeFaces { id, elements: FaceSelector::Faces { faces: (0..6).collect() }, opts: ShadeOptions { how: ShadeHow::Smooth }, state: None });
            let _ = run_op(&smooth, MarkEdges { id, elements: MeshElements::Edges { edges: vec![edge] }, opts: MarkOptions { how: MarkHow::Sharp }, state: None });
        }

        let _ = run_op(
            &s0,
            ConformToSurface {
                part: conform_id,
                target: hull_id,
                faces: Some(FaceSelector::Faces { faces: vec![5] }),
                opts: ConformOptions { offset: None, thickness: None, direction: Some([0.0, 0.0, -1.0]), max_distance: None },
                state: None,
            },
        );

        // Door: editing DOOR_CLOSED invalidates its silhouette and keeps DOOR_OPEN byte-identical.
        let door_open_before = state_mesh_ref(s0.design(), door_id, DOOR_OPEN).clone();
        let door_closed_before = state_mesh_ref(s0.design(), door_id, DOOR_CLOSED).clone();
        let s_door_closed = run_op(
            &s0,
            PushPull { id: door_id, region: FaceSelector::Faces { faces: vec![4] }, opts: PushPullOptions { distance: 1.0, direction: None, walls: None, segment: false }, state: Some(DOOR_CLOSED) },
        );
        assert!(!Arc::ptr_eq(state_mesh_ref(s_door_closed.design(), door_id, DOOR_CLOSED), &door_closed_before));
        assert!(Arc::ptr_eq(state_mesh_ref(s_door_closed.design(), door_id, DOOR_OPEN), &door_open_before));
        assert!(!decode_door(s_door_closed.design().parts.held(door_id).unwrap()).unwrap().silhouette.valid);

        // Door: editing DOOR_OPEN keeps DOOR_CLOSED byte-identical and its silhouette valid.
        let s_door_open = run_op(
            &s0,
            PushPull { id: door_id, region: FaceSelector::Faces { faces: vec![4] }, opts: PushPullOptions { distance: 1.0, direction: None, walls: None, segment: false }, state: Some(DOOR_OPEN) },
        );
        assert!(!Arc::ptr_eq(state_mesh_ref(s_door_open.design(), door_id, DOOR_OPEN), &door_open_before));
        assert!(Arc::ptr_eq(state_mesh_ref(s_door_open.design(), door_id, DOOR_CLOSED), &door_closed_before));
        assert!(decode_door(s_door_open.design().parts.held(door_id).unwrap()).unwrap().silhouette.valid);

        // LandingGear: editing GEAR_RETRACTED invalidates only GEAR_RETRACTED's silhouette and keeps GEAR_EXTENDED byte-identical.
        let gear_ext_before = state_mesh_ref(s0.design(), gear_id, GEAR_EXTENDED).clone();
        let gear_ret_before = state_mesh_ref(s0.design(), gear_id, GEAR_RETRACTED).clone();
        let s_gear = run_op(
            &s0,
            PushPull { id: gear_id, region: FaceSelector::Faces { faces: vec![4] }, opts: PushPullOptions { distance: 1.0, direction: None, walls: None, segment: false }, state: Some(GEAR_RETRACTED) },
        );
        assert!(!Arc::ptr_eq(state_mesh_ref(s_gear.design(), gear_id, GEAR_RETRACTED), &gear_ret_before));
        assert!(Arc::ptr_eq(state_mesh_ref(s_gear.design(), gear_id, GEAR_EXTENDED), &gear_ext_before));
        let gear_sil = &decode_landing_gear(s_gear.design().parts.held(gear_id).unwrap()).unwrap().silhouettes;
        assert!(gear_sil.iter().find(|(st, _)| *st == GEAR_EXTENDED).unwrap().1.valid);
        assert!(!gear_sil.iter().find(|(st, _)| *st == GEAR_RETRACTED).unwrap().1.valid);

        // Turret: editing explicit non-current StateId(2) mutates only state 2 and leaves 0, 1, 3 byte-identical.
        let turret_before: Vec<Arc<Mesh>> = (0..4).map(|i| state_mesh_ref(s0.design(), turret_id, StateId(i)).clone()).collect();
        let s_turret = run_op(
            &s0,
            PushPull { id: turret_id, region: FaceSelector::Faces { faces: vec![4] }, opts: PushPullOptions { distance: 1.0, direction: None, walls: None, segment: false }, state: Some(StateId(2)) },
        );
        for i in 0..4 {
            let same = Arc::ptr_eq(state_mesh_ref(s_turret.design(), turret_id, StateId(i)), &turret_before[i as usize]);
            assert_eq!(same, i != 2, "turret state {i}");
        }
    }
}
