// SPDX-License-Identifier: MIT
//! Unit 4B-3's bindings (see harness.rs): subdivision, decimation, taper, twist and bend, symmetry, moved points, and joins.

use super::Bindings;
use super::common::{each_of, faces, maybe, mesh_value, points, vec, vecs, yes, Res};
use super::format::{at, each, field, flag, float, int, map, opt, raw, word};
use super::hull::*;
use super::mat;
use crate::build::hull::decimate::{self as dec, check_decimate_options, decimate_faces, decimate_mesh, decimate_meshes, split_share, surface_distance, target_count};
use crate::build::hull::deform::{check_deform, deform_faces, read_deform};
use crate::build::hull::elements::MeshElements;
use crate::build::hull::join;
use crate::build::hull::move_elements::{check_affine, merge_in_mesh, move_elements_faces, move_options, relight_moved, MoveElementsOptionsUv, MoveOptions};
use crate::build::hull::select::EdgeRef;
use crate::build::hull::subdivide::{self as sub, check_subdivide_budget, levels_text, read_subdivide_options, subdivide_counts, subdivide_faces, subdivide_mesh, subdivide_mesh_faces, subdivide_options, subdivided_total, BudgetPart};
use crate::build::hull::symmetry::{check_symmetry, crossing_of, is_mirrored, live_symmetry_text, metric, plane_text, side_text, symmetrize_faces, Symmetry, SymmetrySpec};
use crate::format::view::{num, object, or_null, or_undef, text};
use crate::given::Twin;
use crate::model::args::FromValue;
use crate::ops::Ops;
use crate::wire::Value;

// ------------------------------------------------------------------ subdivision

fn edge_ref(e: &EdgeRef) -> Value {
    match e {
        EdgeRef::AB { a, b } => object([("a", vec(a)), ("b", vec(b))]),
        EdgeRef::Near { near } => object([("near", vec(near))]),
    }
}
fn checked(o: &sub::Checked) -> Value {
    object([
        ("levels", num(o.levels)),
        ("flat", Value::Bool(o.flat)),
        ("creaseDeg", num(o.crease_deg)),
        ("creases", each_of(&o.creases, edge_ref)),
        ("limit", num(o.limit)),
        ("asked", Value::Bool(o.asked)),
    ])
}
fn checked_of(v: &Value) -> Res<sub::Checked> {
    let m = map(v)?;
    let creases = each(field(m, "creases"), |e| EdgeRef::from_value(e, "a crease"))?;
    let crease_weights = vec![1.0; creases.len()];
    Ok(sub::Checked {
        levels: float(field(m, "levels"))?,
        flat: flag(field(m, "flat"))?,
        crease_deg: float(field(m, "creaseDeg"))?,
        creases,
        crease_weights,
        limit: float(field(m, "limit"))?,
        asked: flag(field(m, "asked"))?,
    })
}
fn budget_part(v: &Value) -> Res<BudgetPart> {
    let m = map(v)?;
    Ok(BudgetPart { name: word(field(m, "name"))?.to_owned(), quads: float(field(m, "quads"))?, tris: int(field(m, "tris"))?, now: float(field(m, "now"))? })
}
/// The options of argument 1 for a function that may go without.
fn sub_options(a: &[Value], i: usize, what: &str) -> Res<Option<sub::SubdivideOptions>> {
    maybe(a, i, |v| read_subdivide_options(v, what))
}

// ------------------------------------------------------------------ decimation

struct MeshOptions {
    target: Option<f64>,
    rest: dec::DecimatePlanMesh,
}
fn mesh_options(v: &Value) -> Res<MeshOptions> {
    Ok(MeshOptions { target: opt(field(map(v)?, "target"), float)?, rest: rest_of(v)? })
}
fn rest_of(v: &Value) -> Res<dec::DecimatePlanMesh> {
    let m = map(v)?;
    let rest = dec::DecimatePlanMesh { max_error_ft: opt(field(m, "maxErrorFt"), float)?, crease_deg: opt(field(m, "creaseDeg"), float)?, locked: opt(field(m, "locked"), points)? };
    Ok(rest)
}
/// The plan of the options `given`: the original hands on a null as it came, which to it and to the port is an option left out.
fn plan(p: &dec::DecimatePlan, given: &Value) -> Value {
    let m = &p.mesh;
    let null = |k: &str| if matches!(given, Value::Obj(o) if o.get(k) == Some(&Value::Null)) { Value::Null } else { Value::Undef };
    let crease = m.crease_deg.map_or_else(|| null("creaseDeg"), num);
    let locked = m.locked.as_deref().map_or_else(|| null("locked"), vecs);
    let mesh = object([("maxErrorFt", or_undef(m.max_error_ft, num)), ("creaseDeg", crease), ("locked", locked)]);
    object([("form", text(p.form.name())), ("value", num(p.value)), ("mesh", mesh)])
}
fn plan_of(v: &Value) -> Res<dec::DecimatePlan> {
    let m = map(v)?;
    let form = super::common::named(field(m, "form"), dec::DecimatePlanForm::from_name)?;
    Ok(dec::DecimatePlan { form, value: float(field(m, "value"))?, mesh: mesh_options(field(m, "mesh"))?.rest })
}
/// The options of decimateFaces, right in their shape: their numbers are the function's to refuse.
fn face_options(v: &Value) -> Res<dec::DecimateOptions> {
    let m = map(v)?;
    let t = map(field(m, "target"))?;
    let target = match (opt(field(t, "triangles"), float)?, opt(field(t, "ratio"), float)?) {
        (Some(triangles), _) => dec::DecimateTarget::Triangles { triangles },
        (None, Some(ratio)) => dec::DecimateTarget::Ratio { ratio },
        _ => dec::DecimateTarget::MaxErrorFt { max_error_ft: float(field(t, "maxErrorFt"))? },
    };
    let rest = rest_of(v)?;
    Ok(dec::DecimateOptions { target, max_error_ft: rest.max_error_ft, crease_deg: rest.crease_deg, locked: rest.locked })
}

// ------------------------------------------------------------------ symmetry and moves

fn symmetry(s: &Symmetry) -> Value {
    let twin = or_undef(s.twin, |t| match t {
        Twin::New => text("new"),
        Twin::Part(id) => num(id.0),
    });
    object([("axis", text(axis_name(s.axis))), ("k", num(s.k as f64)), ("at", num(s.at)), ("keep", text(if s.keep { "positive" } else { "negative" })), ("sgn", num(s.sgn)), ("twin", twin)])
}
/// A plane as a caller gives it, right in its shape.
fn spec(a: &[Value], i: usize, what: &str) -> Res<SymmetrySpec> {
    SymmetrySpec::from_value(at(a, i), what)
}
fn move_options_value(o: &MoveOptions) -> Value {
    object([("clip", each_of(&o.clip, symmetry)), ("uv", text(o.uv.name()))])
}
fn move_options_of(v: &Value) -> Res<MoveOptions> {
    let m = map(v)?;
    Ok(MoveOptions { clip: each(field(m, "clip"), symmetry_of)?, uv: super::common::named(field(m, "uv"), MoveElementsOptionsUv::from_name)?, falloff: None })
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:subdivide.subdivideFaces" => |a| {
            let what = what(a, 2)?;
            Ok(mesh_value(&subdivide_faces(&faces(a, 0)?, sub_options(a, 1, what)?.as_ref(), what, name(a, 3)?, maybe_number(a, 4)?)?))
        },
        "h:decimate.decimateFaces" => |a| {
            let r = decimate_faces(&faces(a, 0)?, &face_options(at(a, 1))?, what(a, 2)?)?;
            Ok(object([("faces", mesh_value(&r.faces)), ("before", num(r.before)), ("after", num(r.after)), ("maxErrorFt", num(r.max_error_ft)), ("stoppedBy", text(r.stopped_by.name()))]))
        },
        "h:deform.deformFaces" => |a| {
            let what = what(a, 3)?;
            let (deform, range) = read_deform(at(a, 1), at(a, 2), what)?;
            let r = deform_faces(&faces(a, 0)?, &deform, &range, what)?;
            let coarse = each_of(&r.coarse, |c| object([("at", vec(&c.at)), ("turnDeg", num(c.turn_deg))]));
            Ok(object([("faces", mesh_value(&r.faces)), ("bentQuads", num(r.bent_quads)), ("normalsPulled", num(r.normals_pulled)), ("coarse", coarse)]))
        },
        "h:symmetry.symmetrizeFaces" => |a| {
            let what = what(a, 2)?;
            let r = symmetrize_faces(&faces(a, 0)?, &spec(a, 1, what)?, what, name(a, 3)?, maybe_number(a, 4)?)?;
            Ok(object([("faces", mesh_value(&r.faces)), ("dropped", num(r.dropped)), ("seamPoints", num(r.seam_points)), ("snapped", num(r.snapped)), ("notes", texts(&r.notes))]))
        },
        "h:symmetry.liveSymmetryText" => |a| Ok(text(live_symmetry_text(&spec(a, 0, "a plane")?)?)),
        "h:symmetry.isMirrored" => |a| yes(is_mirrored(&faces(a, 0)?, &spec(a, 1, "a plane")?, maybe_number(a, 2)?)?),
        "h:join.HULL_VOLUME_NOTE" => |_| Ok(text(join::HULL_VOLUME_NOTE)),
        "h:join.loosePieces" => |a| Ok(wholes(&join::loose_pieces(&faces(a, 0)?)?)),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:subdivide.MAX_SUBDIVIDE_LEVELS" => |_| Ok(num(sub::MAX_SUBDIVIDE_LEVELS)),
        "h:subdivide.levelsText" => |a| Ok(text(levels_text(number(a, 0)?))),
        "h:subdivide.subdivideOptions" => |a| Ok(checked(&subdivide_options(at(a, 0), what(a, 1)?)?)),
        "h:subdivide.subdivideCounts" => |a| {
            let r = subdivide_counts(&*hull(a, 0)?, None);
            Ok(object([("quads", num(r.quads)), ("tris", num(r.tris))]))
        },
        "h:subdivide.checkSubdivideBudget" => |a| {
            let parts = maybe(a, 6, |v| each(v, budget_part))?;
            nothing(check_subdivide_budget(&checked_of(at(a, 0))?, number(a, 1)?, int(at(a, 2))?, number(a, 3)?, what(a, 4)?, what(a, 5)?, parts.as_deref(), None, maybe_number(a, 8)?))
        },
        "h:subdivide.subdivideMesh" => |a| {
            let what = what(a, 2)?;
            let o = sub_options(a, 1, what)?.unwrap_or_default();
            let r = subdivide_mesh(&*hull(a, 0)?, &o, what, name(a, 3)?, maybe_number(a, 4)?, None, None)?;
            let halves = each_of(&r.halves, |h| or_undef(h.as_ref(), |h| corners_value(h)));
            Ok(object([
                ("polys", each_of(&r.polys, poly_value)),
                ("triangles", num(r.triangles)),
                ("sharp", each_of(&r.sharp, |e| vecs(e))),
                ("halves", halves),
                ("own", each_of(&r.own, |x| Value::Bool(*x))),
            ]))
        },
        "h:subdivide.subdivideMeshFaces" => |a| {
            let what = what(a, 2)?;
            Ok(mesh_value(&subdivide_mesh_faces(&*hull(a, 0)?, sub_options(a, 1, what)?.as_ref(), what, name(a, 3)?, maybe_number(a, 4)?, None, None)?))
        },
        "h:subdivide.subdividedTotal" => |a| {
            let what = what(a, 2)?;
            Ok(or_null(subdivided_total(&*hull(a, 0)?, sub_options(a, 1, what)?.as_ref(), what, self::what(a, 3)?, None)?, num))
        },

        "h:decimate.MAX_TURN_DEG" => |_| Ok(num(dec::MAX_TURN_DEG)),
        "h:decimate.FEATURE_WEIGHT" => |_| Ok(num(dec::FEATURE_WEIGHT)),
        "h:decimate.LINE_TOLERANCE_FT" => |_| Ok(num(dec::LINE_TOLERANCE_FT)),
        "h:decimate.NORMAL_SPLIT_DEG" => |_| Ok(num(dec::NORMAL_SPLIT_DEG)),
        "h:decimate.DEFAULT_MAX_ERROR_FT" => |_| Ok(num(dec::DEFAULT_MAX_ERROR_FT)),
        "h:decimate.decimateMesh" => |a| {
            let o = mesh_options(at(a, 1))?;
            let o = dec::DecimateMeshOptions { target: o.target.unwrap_or(f64::NAN), max_error_ft: o.rest.max_error_ft, crease_deg: o.rest.crease_deg, locked: o.rest.locked };
            let r = decimate_mesh(&*hull(a, 0)?, &o, what(a, 2)?)?;
            Ok(object([("mesh", hull_value(&r.mesh)), ("collapses", num(r.collapses)), ("stoppedBy", text(r.stopped_by.name()))]))
        },
        "h:decimate.decimateMeshes" => |a| {
            let meshes = each(at(a, 0), hull_of)?;
            let pins = maybe(a, 4, |v| each(v, |p| opt(p, |p| Ok(raw(p)?.iter().map(|b| *b != 0).collect::<Vec<bool>>()))))?;
            let r = decimate_meshes(&meshes, number(a, 1)?, &mesh_options(at(a, 2))?.rest, what(a, 3)?, pins.as_deref())?;
            Ok(object([("meshes", each_of(&r.meshes, hull_value)), ("collapses", num(r.collapses)), ("stoppedBy", text(r.stopped_by.name()))]))
        },
        "h:decimate.surfaceDistance" => |a| Ok(num(surface_distance(&*hull(a, 0)?, &*hull(a, 1)?))),
        "h:decimate.checkDecimateOptions" => |a| {
            let extra = maybe(a, 2, |v| each(v, |s| word(s).map(str::to_owned)))?;
            let extra: Option<Vec<&str>> = extra.as_ref().map(|l| l.iter().map(|s| s.as_str()).collect());
            Ok(plan(&check_decimate_options(at(a, 0), what(a, 1)?, extra.as_deref())?, at(a, 0)))
        },
        "h:decimate.targetCount" => |a| Ok(num(target_count(&plan_of(at(a, 0))?, number(a, 1)?, what(a, 2)?, what(a, 3)?)?)),
        "h:decimate.splitShare" => |a| {
            let r = split_share(&*hull(a, 0)?, maybe_number(a, 1)?);
            Ok(object([("all", num(r.all)), ("uv", num(r.uv)), ("shading", num(r.shading))]))
        },

        "h:deform.checkDeform" => |a| nothing(check_deform(at(a, 0), at(a, 1), what(a, 2)?)),

        "h:symmetry.checkSymmetry" => |a| Ok(symmetry(&check_symmetry(at(a, 0), what(a, 1)?)?)),
        "h:symmetry.metric" => |a| Ok(text(metric(number(a, 0)?))),
        "h:symmetry.planeText" => |a| Ok(text(plane_text(&symmetry_of(at(a, 0))?))),
        "h:symmetry.sideText" => |a| Ok(text(side_text(&symmetry_of(at(a, 0))?, maybe_number(a, 1)?))),
        "h:symmetry.crossingOf" => |a| Ok(or_null(crossing_of(&faces(a, 0)?, &symmetry_of(at(a, 1))?), |p| vec(&p))),

        "h:move-elements.moveOptions" => |a| Ok(move_options_value(&move_options(at(a, 0), what(a, 1)?)?)),
        "h:move-elements.checkAffine" => |a| nothing(check_affine(at(a, 0), what(a, 1)?)),
        "h:move-elements.moveElementsFaces" => |a| {
            let what = what(a, 4)?;
            let sel = MeshElements::from_value(at(a, 1), what)?;
            let r = move_elements_faces(&faces(a, 0)?, &sel, &mat(a, 2)?, &move_options_of(at(a, 3))?, what)?;
            Ok(object([
                ("faces", mesh_value(&r.faces)),
                ("moved", num(r.moved)),
                ("merged", num(r.merged)),
                ("bentQuads", num(r.bent_quads)),
                ("turned", num(r.turned)),
                ("offSurface", num(r.off_surface)),
                ("creased", num(r.creased)),
                ("moves", moves_value(&r.moves)),
            ]))
        },
        "h:move-elements.mergeInMesh" => |a| {
            let mut m = hull_of(at(a, 0))?;
            let r = merge_in_mesh(&mut m, &by_number(at(a, 1), int)?, flag(at(a, 2))?);
            a[0] = hull_value(&m);
            Ok(object([("removed", num(r.removed)), ("losing", set_value(&r.losing))]))
        },
        "h:move-elements.relightMoved" => |a| {
            let into = by_number(at(a, 5), int)?;
            Ok(mesh_value(&relight_moved(&faces(a, 0)?, &faces(a, 1)?, &points(at(a, 2))?, &points(at(a, 3))?, &u32s(at(a, 4))?, &into)?))
        },

        "h:join.JOINED_INTO_HULL_NOTE" => |_| Ok(text(join::JOINED_INTO_HULL_NOTE)),
        "h:join.JOINED_INTO_MESH_NOTE" => |_| Ok(text(join::JOINED_INTO_MESH_NOTE)),
    );
}
