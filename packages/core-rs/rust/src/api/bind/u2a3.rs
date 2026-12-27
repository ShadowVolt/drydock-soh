// SPDX-License-Identifier: MIT
//! Unit 2A-3's bindings (see harness.rs): normals, the hull kernel, flat regions, quads, mirrors, frames, and what a
//! caller names of a mesh.

use super::Bindings;
use super::common::*;
use super::format::{at, each, field, flag, float, int, list, map, opt, raw, word, wrong};
use super::{mat, num, vec3};
use crate::build::cdt;
use crate::build::hull::kernel::{self, Corner, EdgeUses, HullMesh, MeshTri, Poly, NEW_FACE, NO_GROUP};
use crate::build::hull::regions::{self, RebuildOptions, RegionOptions};
use crate::build::hull::similar::{self, SimilarBy};
use crate::build::hull::{elements, frames, mirror, quads, select};
use crate::companion::Axis;
use crate::format::parts::PartId;
use crate::format::view::{bytes, num as n, nums, object, or_null, text};
use crate::geometry::{normals, relight};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::args::FromValue;
use crate::ops::Ops;
use crate::vec3::{newell, Moved, Vec2, Vec3};
use crate::wire::Value;
use std::cell::Cell;
use std::rc::Rc;

fn figure(x: f64) -> Res<Value> {
    Ok(Value::Num(x))
}
fn done(r: Res<()>) -> Res<Value> {
    r.map(|()| Value::Undef)
}
fn u32s(l: &[u32]) -> Value {
    each_of(l, |x| n(*x))
}
fn vec2s(l: &[Vec2]) -> Value {
    each_of(l, vec2)
}
fn points2(v: &Value) -> Res<Vec<Vec2>> {
    each(v, floats::<2>)
}
fn name(a: &[Value], i: usize) -> Res<&str> {
    word(at(a, i))
}
fn pair_list(v: &Value) -> Res<Vec<[Vec3; 2]>> {
    each(v, |p| points(p)?.try_into().or_else(|_| wrong("two points")))
}

// ------------------------------------------------------------------ the kernel's mesh

fn corner(c: &Corner) -> Value {
    object([("pos", vec(&c.pos)), ("uv", vec2(&c.uv)), ("normal", vec(&c.normal)), ("extra", bytes(&c.extra))])
}
fn corner_of(v: &Value) -> Res<Corner> {
    let m = map(v)?;
    Ok(Corner { pos: point(field(m, "pos"))?, uv: floats(field(m, "uv"))?, normal: point(field(m, "normal"))?, extra: raw(field(m, "extra"))?.to_vec() })
}
fn corners3(v: &Value) -> Res<[Corner; 3]> {
    each(v, corner_of)?.try_into().or_else(|_| wrong("three corners"))
}
/// A triangle; one the tool made is of face -1 in the original.
fn mesh_tri(t: &MeshTri) -> Value {
    let face = if t.face == NEW_FACE { n(-1) } else { n(t.face) };
    object([("v", u32s(&t.v)), ("c", each_of(&t.c, corner)), ("attr", bytes(&t.attr)), ("face", face), ("quadOf", or_null(t.quad_of, n))])
}
fn hull_mesh(m: &HullMesh) -> Value {
    object([("pos", vecs(&m.pos)), ("tris", each_of(&m.tris, mesh_tri))])
}
fn hull(a: &[Value], i: usize) -> Res<HullMesh> {
    let m = map(at(a, i))?;
    let tri = |t: &Value| {
        let t = map(t)?;
        let face = field(t, "face");
        Ok(MeshTri {
            v: each(field(t, "v"), int)?.try_into().or_else(|_| wrong("three corners"))?,
            c: corners3(field(t, "c"))?,
            attr: raw(field(t, "attr"))?.to_vec(),
            face: if float(face)? == -1.0 { NEW_FACE } else { int(face)? },
            group: NO_GROUP, quad_of: opt(field(t, "quadOf"), int)?,
        })
    };
    Ok(HullMesh { pos: points(field(m, "pos"))?, tris: each(field(m, "tris"), tri)? })
}
fn uses(u: &EdgeUses) -> Value {
    Value::Map(u.iter().map(|((a, b), l)| (text(format!("{a},{b}")), u32s(l))).collect())
}
fn pairs_of(v: &Value) -> Res<JsMap<u32, u32>> {
    let Value::Map(l) = v else { return wrong("a map") };
    let mut out = JsMap::new();
    for (k, v) in l {
        out.set(int(k)?, int(v)?);
    }
    Ok(out)
}
fn whole_set(v: &Value) -> Res<JsSet<u32>> {
    if let Value::Set(l) = v { l.iter().map(int).collect() } else { wrong("a set") }
}
fn poly(v: &Value) -> Res<Poly> {
    let m = map(v)?;
    Ok(Poly { corners: each(field(m, "corners"), corner_of)?, attr: raw(field(m, "attr"))?.to_vec() })
}
/// rebuildRegion, whose options may hold the work that is left: it is counted down in the caller's object.
fn rebuild(a: &mut [Value]) -> Res<Value> {
    let work = match at(a, 3) {
        Value::Obj(o) => opt(field(o, "work"), |w| float(field(map(w)?, "left")))?.map(|x| Rc::new(Cell::new(x))),
        _ => None,
    };
    let o = RebuildOptions {
        grade: option(a, 3, "grade", flag)?,
        most: option(a, 3, "most", float)?,
        keep: option(a, 3, "keep", whole_set)?,
        lines: option(a, 3, "lines", |v| each(v, |l| each(l, int)?.try_into().or_else(|_| wrong("two points"))))?,
        clear: option(a, 3, "clear", float)?,
        cover: option(a, 3, "cover", float)?,
        work: work.clone(),
    };
    let r = regions::rebuild_region(&hull(a, 0)?, &each(at(a, 1), int)?, name(a, 2)?, &o);
    if let (Some(w), Some(Value::Obj(o))) = (work, a.get_mut(3)) {
        o.insert("work".to_owned(), object([("left", n(w.get()))]));
    }
    Ok(or_null(r?, |r| object([("tris", each_of(&r.tris, mesh_tri)), ("added", vecs(&r.added)), ("slivers", n(r.slivers))])))
}

// ------------------------------------------------------------------ mirrors, frames and names

fn axis(v: &Value) -> Res<Axis> {
    Ok(match word(v)? {
        "x" => Axis::X,
        "y" => Axis::Y,
        "z" => Axis::Z,
        _ => return wrong("an axis"),
    })
}
fn frame_of(v: &Value) -> Res<frames::Frame> {
    let m = map(v)?;
    Ok(frames::Frame { origin: point(field(m, "origin"))?, u: point(field(m, "u"))?, v: point(field(m, "v"))? })
}
fn edge_ref(r: &select::EdgeRef) -> Value {
    match r {
        select::EdgeRef::AB { a, b } => segment(a, b),
        select::EdgeRef::Near { near } => object([("near", vec(near))]),
    }
}
/// The corners' marks by face, triangle and corner, as the original has them.
fn by_corner(m: &Mesh, marks: &[bool]) -> Value {
    let tri = |t: u32| Value::List((t * 3..t * 3 + 3).map(|c| Value::Bool(marks[c as usize])).collect());
    Value::List((0..m.faces()).map(|f| Value::List(m.tris(f).map(tri).collect())).collect())
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:kernel.SNAP_FT" => |_| figure(kernel::SNAP_FT),
        "h:mirror.sideOfPlane" => |a| {
            let m = map(at(a, 1))?;
            let s = mirror::MirrorPlane { axis: axis(field(m, "axis"))?, at: float(field(m, "at"))?, keep: word(field(m, "keep"))? == "positive" };
            figure(mirror::side_of_plane(&vec3(a, 0)?, &s, maybe(a, 2, float)?))
        },
        "h:mirror.mirrorPoint" => |a| {
            let m = map(at(a, 1))?;
            Ok(vec(&mirror::mirror_point(&vec3(a, 0)?, &mirror::MirrorPointS { axis: axis(field(m, "axis"))?, at: float(field(m, "at"))? })))
        },
        "h:mirror.mirrorDirection" => |a| Ok(vec(&mirror::mirror_direction(&vec3(a, 0)?, axis(at(a, 1))?))),
        "h:mirror.mirrorMatrix" => |a| {
            let m = map(at(a, 1))?;
            Ok(nums(&mirror::mirror_matrix(&mat(a, 0)?, &mirror::MirrorMatrixS { axis: axis(field(m, "axis"))?, at: float(field(m, "at"))? })))
        },
        "h:elements.meshTopology" => |a| {
            let t = elements::mesh_topology(&faces(a, 0)?);
            Ok(object([
                ("points", vecs(&t.points)),
                ("edges", each_of(&t.edges, |e| u32s(e))),
                ("faces", each_of(&t.faces, |f| u32s(f))),
                ("corners", each_of(&t.corners, |f| each_of(f, |t| u32s(t)))),
                ("pairs", each_of(&t.pairs, |p| or_null(*p, n))),
            ]))
        },
        "h:elements.edgeLoop" => |a| {
            let r = select::EdgeRef::from_value(at(a, 1), "can't find the edge loop")?;
            Ok(each_of(&elements::edge_loop(&faces(a, 0)?, &r, maybe(a, 2, word)?)?, |s| segment(&s.a, &s.b)))
        },
        "h:elements.faceLoop" => |a| {
            let r = select::EdgeRef::from_value(at(a, 1), "can't find the face loop")?;
            Ok(u32s(&elements::face_loop(&faces(a, 0)?, &r, maybe(a, 2, word)?)?))
        },
        "h:similar.similarFaces" => |a| Ok(u32s(&similar::similar_faces(&faces(a, 0)?, &each(at(a, 1), int)?, named(at(a, 2), SimilarBy::from_name)?, maybe(a, 3, word)?)?)),
        "h:similar.slotsOfPart" => |a| Ok(each_of(&similar::slots_of_part(&design(a, 0)?, PartId(int(at(a, 1))?))?, |s| n(*s))),
        "h:similar.partsOnSlots" => |a| Ok(each_of(&similar::parts_on_slots(&design(a, 0)?, &each(at(a, 1), int)?)?, |p| n(p.0))),
        "h:relight.staleNormalCorners" => |a| figure(relight::stale_normal_corners(&faces(a, 0)?)?),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:normals.SMOOTH_CREASE_DEG" => |_| figure(normals::SMOOTH_CREASE_DEG),
        "h:normals.FALLBACK_MIN_DOT" => |_| figure(normals::fallback_min_dot()),
        "h:normals.FAN_CUT_WORK" => |_| figure(normals::FAN_CUT_WORK as f64),
        "h:normals.faceFacing" => |a| Ok(vec(&normals::face_facing((&*face(a, 0)?, 0)))),
        "h:normals.flatNormals" => |a| Ok(mesh_value(&normals::flat_normals(&faces(a, 0)?))),
        "h:normals.smoothNormals" => |a| {
            let o = normals::SmoothNormalsOpts {
                crease_deg: option(a, 1, "creaseDeg", float)?,
                sharp_edges: option(a, 1, "sharpEdges", pair_list)?,
                sharp_ends: option(a, 1, "sharpEnds", pair_list)?,
                vote: option(a, 1, "vote", |v| named(v, normals::SmoothNormalsOptsVote::from_name))?,
                ..normals::SmoothNormalsOpts::default()
            };
            Ok(mesh_value(&normals::smooth_normals(&faces(a, 0)?, &o)?))
        },

        "h:cdt.MAX_CDT_POINTS" => |_| figure(cdt::MAX_CDT_POINTS as f64),

        "h:kernel.SNAP_TEXT" => |_| Ok(text(kernel::snap_text())),
        "h:kernel.aFigure" => |a| Ok(text(kernel::a_figure(name(a, 0)?))),
        "h:kernel.cornerOf" => |a| {
            let mut b = crate::mesh::MeshBuilder::new(1, 1);
            let c = corner_of(at(a, 0))?;
            (0..3).for_each(|_| { b.corner(c.pos, c.normal, c.uv, &c.extra); });
            b.face(1, &[0], &[], None);
            Ok(corner(&kernel::corner_of(&b.finish(None), 0)))
        },
        "h:kernel.lerpCorner" => |a| Ok(corner(&kernel::lerp_corner(&corner_of(at(a, 0))?, &corner_of(at(a, 1))?, num(a, 2)?))),
        "h:kernel.baryCorner" => |a| Ok(corner(&kernel::bary_corner(&corners3(at(a, 0))?, &vec3(a, 1)?))),
        "h:kernel.newell" => |a| Ok(vec(&newell(&points(at(a, 0))?))),
        "h:kernel.inside2" => |a| yes(kernel::inside2(&floats(at(a, 0))?, &points2(at(a, 1))?)),
        "h:kernel.planeAxes" => |a| Ok(vecs(&kernel::plane_axes(&vec3(a, 0)?))),
        "h:kernel.facesFromCorners" => |a| Ok(mesh_value(&kernel::faces_from_corners(&each(at(a, 0), poly)?, name(a, 1)?)?)),
        "h:kernel.planarUV" => |a| Ok(vec2s(&kernel::planar_uv(&points(at(a, 0))?, maybe(a, 1, points)?.as_deref()))),
        "h:kernel.toMesh" => |a| Ok(hull_mesh(&kernel::to_mesh(&faces(a, 0)?))),
        "h:kernel.meshFaces" => |a| Ok(mesh_value(&kernel::mesh_faces(&hull(a, 0)?, maybe(a, 1, mesh)?.as_ref(), maybe(a, 2, word)?)?)),
        "h:kernel.edgeUses" => |a| Ok(uses(&kernel::edge_uses(&hull(a, 0)?))),
        "h:kernel.signedVolume" => |a| figure(kernel::signed_volume(&faces(a, 0)?)),
        "h:kernel.checkClosedSolid" => |a| done(kernel::check_closed_solid(name(a, 0)?, &faces(a, 1)?, name(a, 2)?)),
        "h:kernel.windingNumber" => |a| figure(kernel::winding_number(&faces(a, 0)?, &vec3(a, 1)?)),
        "h:kernel.edgeCrossing" => |a| Ok(or_null(kernel::edge_crossing(&vec3(a, 0)?, &vec3(a, 1)?, &tri(at(a, 2))?), |c| object([("t", n(c.t)), ("w", vec(&c.w))]))),
        "h:kernel.segmentDistance" => |a| {
            let r = kernel::segment_distance(&vec3(a, 0)?, &vec3(a, 1)?, &vec3(a, 2)?, &vec3(a, 3)?);
            Ok(object([("d", n(r.d)), ("s", n(r.s)), ("t", n(r.t))]))
        },
        "h:kernel.closestOnTri" => |a| Ok(vec(&kernel::closest_on_tri(&vec3(a, 0)?, &tri(at(a, 1))?))),
        "h:kernel.meetingPoints" => |a| Ok(vecs(&kernel::meeting_points(&tri(at(a, 0))?, &tri(at(a, 1))?))),
        "h:kernel.trianglesMeet" => |a| yes(kernel::triangles_meet(&tri(at(a, 0))?, &tri(at(a, 1))?)),
        "h:kernel.faceFaults" => |a| {
            let f = kernel::face_faults(&faces(a, 0)?);
            Ok(object([
                ("open", n(f.open)),
                ("tJunctions", n(f.t_junctions)),
                ("slivers", n(f.slivers)),
                ("degenerate", n(f.degenerate)),
                ("litBehind", n(f.lit_behind)),
                ("oddEdges", n(f.odd_edges)),
                ("repeated", n(f.repeated)),
                ("points", vecs(&f.points)),
                ("oddPoints", vecs(&f.odd_points)),
            ]))
        },

        "h:regions.NEEDLE_DEG" => |_| figure(regions::NEEDLE_DEG),
        "h:regions.SAME_FIELD" => |_| figure(regions::SAME_FIELD),
        "h:regions.NORMAL_BEND" => |_| figure(regions::NORMAL_BEND),
        "h:regions.PLANE_FT" => |_| figure(regions::PLANE_FT),
        "h:regions.minAngleDeg" => |a| figure(regions::min_angle_deg(&floats(at(a, 0))?, &floats(at(a, 1))?, &floats(at(a, 2))?)),
        "h:regions.sliver2" => |a| yes(regions::sliver2(&floats(at(a, 0))?, &floats(at(a, 1))?, &floats(at(a, 2))?)),
        "h:regions.fieldCorner" => |a| Ok(corner(&regions::field_corner(&corners3(at(a, 0))?, &vec3(a, 1)?))),
        "h:regions.cornersOf" => |a| Ok(each_of(&regions::corners_of(&hull(a, 0)?, int(at(a, 1))?), corner)),
        "h:regions.flatRegions" => |a| {
            let o = RegionOptions { same_field: option(a, 1, "sameField", float)?, normal_bend: option(a, 1, "normalBend", float)?, plane: option(a, 1, "plane", float)?, nearly_flat: None, field: option(a, 1, "field", flag)? };
            Ok(u32s(&regions::flat_regions(&hull(a, 0)?, &o)))
        },
        "h:regions.widest" => |a| Ok(n(regions::widest(&hull(a, 0)?, &each(at(a, 1), int)?))),
        "h:regions.holderOf" => |a| {
            let tris = each(at(a, 0), |t| points2(t)?.try_into().or_else(|_| wrong("three points")))?;
            Ok(n(regions::holder_of(&tris, &floats(at(a, 1))?) as f64))
        },
        "h:regions.heldCorner" => |a| Ok(corner(&regions::held_corner(&hull(a, 0)?, int(at(a, 1))?, &vec3(a, 2)?, &vec3(a, 3)?))),
        "h:regions.rebuildRegion" => rebuild,

        "h:quads.quadOf" => |a| Ok(or_null(quads::quad_of(&hull(a, 0)?, int(at(a, 1))?, int(at(a, 2))?), |q| object([("tris", u32s(&q.tris)), ("v", u32s(&q.v)), ("c", each_of(&q.c, corner))]))),
        "h:quads.quadPairs" => |a| Ok(Value::Map(quads::quad_pairs(&hull(a, 0)?).iter().map(|(i, j)| (n(*i), n(*j))).collect())),
        "h:quads.twoFacesPerEdge" => |a| Ok(uses(&quads::two_faces_per_edge(&hull(a, 0)?, name(a, 1)?, name(a, 2)?)?)),

        "h:frames.MAX_SWEEP_PAIRS" => |_| figure(frames::MAX_SWEEP_PAIRS as f64),
        "h:frames.DEFAULT_MAX_MITRE" => |_| figure(frames::DEFAULT_MAX_MITRE),
        "h:frames.at" => |a| Ok(text(frames::point_text(&vec3(a, 0)?))),
        "h:frames.axisFrames" => |a| Ok(each_of(&frames::axis_frames(axis(at(a, 0))?, &numbers(at(a, 1))?), |f| object([("origin", vec(&f.origin)), ("u", vec(&f.u)), ("v", vec(&f.v))]))),
        "h:frames.onFrame" => |a| Ok(vec(&frames::on_frame(&frame_of(at(a, 0))?, &floats(at(a, 1))?))),
        "h:frames.aheadOfPlane" => |a| {
            let m = map(at(a, 1))?;
            Ok(or_null(frames::ahead_of_plane(&points(at(a, 0))?, &frames::AheadOfPlanePlane { point: point(field(m, "point"))?, normal: point(field(m, "normal"))? }), n))
        },
        "h:frames.checkFrames" => |a| done(frames::check_frames(name(a, 0)?, &each(at(a, 1), frame_of)?, &each(at(a, 2), points2)?)),
        "h:frames.checkSelfCrossing" => |a| done(frames::check_self_crossing(name(a, 0)?, &each(at(a, 1), |s| each(s, tri))?, &each(at(a, 2), tri)?)),
        "h:frames.pathFrames" => |a| {
            let f = frames::path_frames(&points(at(a, 0))?, maybe(a, 1, point)?.as_ref(), maybe(a, 2, float)?, name(a, 3)?, maybe(a, 4, flag)?)?;
            Ok(each_of(&f, |f| object([("origin", vec(&f.origin)), ("u", vec(&f.u)), ("v", vec(&f.v)), ("stretch", vec2(&f.stretch))])))
        },
        "h:frames.stretchProfile" => |a| Ok(vec2s(&frames::stretch_profile(&points2(at(a, 0))?, &floats(at(a, 1))?))),
        "h:frames.sampleThrough" => |a| {
            let s = frames::sample_through(&points(at(a, 0))?, num(a, 1)?, name(a, 2)?)?;
            Ok(object([("points", vecs(&s.points)), ("span", nums(&s.span)), ("frac", nums(&s.frac)), ("lengths", nums(&s.lengths))]))
        },

        "h:elements.checkElements" => |a| elements::check_elements(at(a, 0), name(a, 1)?).map(|k| text(k.name())),
        "h:elements.resolvePoints" => |a| {
            let what = name(a, 3)?;
            Ok(u32s(&elements::resolve_points(&hull(a, 0)?, &faces(a, 1)?, &elements::MeshElements::from_value(at(a, 2), what)?, what)?))
        },

        "h:select.FACE_FORM_NAMES" => |_| Ok(each_of(select::FACE_FORM_NAMES, |s| text(*s))),
        "h:select.pointArg" => |a| Ok(vec(&select::point_arg(at(a, 0), name(a, 1)?, name(a, 2)?)?)),
        "h:select.checkEdgeRef" => |a| Ok(edge_ref(&select::check_edge_ref(at(a, 0), name(a, 1)?)?)),
        "h:select.edgesOf" => |a| Ok(each_of(&select::edges_of(&hull(a, 0)?, maybe(a, 1, pairs_of)?.as_ref()), |e| u32s(e))),
        "h:select.resolveEdge" => |a| {
            let what = name(a, 2)?;
            let r = select::EdgeRef::from_value(at(a, 1), what)?;
            Ok(u32s(&select::resolve_edge(&hull(a, 0)?, &r, what, maybe(a, 3, pairs_of)?.as_ref())?))
        },
        "h:select.checkFaceSelector" => |a| select::check_face_selector(at(a, 0), name(a, 1)?).map(text),
        "h:select.resolveFaces" => |a| {
            let what = name(a, 3)?;
            let found = select::resolve_faces(&hull(a, 0)?, &faces(a, 1)?, &select::FaceSelector::from_value(at(a, 2), what)?, what)?;
            Ok(Value::Set(found.iter().map(|f| n(*f)).collect()))
        },

        "h:similar.checkSimilarBy" => |a| similar::check_similar_by(at(a, 0), name(a, 1)?).map(|b| text(b.name())),
        "h:similar.checkLike" => |a| similar::check_like(at(a, 0), name(a, 1)?).map(|l| u32s(&l)),
        "h:similar.similarIn" => |a| Ok(u32s(&similar::similar_in(&faces(a, 0)?, &each(at(a, 1), int)?, named(at(a, 2), SimilarBy::from_name)?, name(a, 3)?)?)),

        "h:relight.STALE_DEG" => |_| figure(relight::STALE_DEG),
        "h:relight.SAME_DEG" => |_| figure(relight::SAME_DEG),
        "h:relight.BEHIND_DOT" => |_| figure(relight::behind_dot()),
        "h:relight.relightAround" => |a| {
            let moved = list(at(a, 2))?.iter().map(|v| { let m = map(v)?; Ok(Moved { from: point(field(m, "from"))?, to: point(field(m, "to"))? }) }).collect::<Res<Vec<_>>>()?;
            Ok(mesh_value(&relight::relight_around(&faces(a, 0)?, &faces(a, 1)?, &moved)?))
        },
        "h:relight.relitCorners" => |a| {
            let m = faces(a, 0)?;
            let r = relight::relit_corners(&m, maybe(a, 1, |v| each(v, int))?.as_deref())?;
            Ok(object([("lit", mesh_value(&r.lit)), ("stale", by_corner(&m, &r.stale)), ("behind", by_corner(&m, &r.behind)), ("flat", each_of(&r.flat, |b| Value::Bool(*b)))]))
        },
        "h:relight.staleCorners" => |a| {
            let s = relight::stale_corners(&faces(a, 0)?)?;
            Ok(object([("count", n(s.count)), ("faces", n(s.faces)), ("points", vecs(&s.points))]))
        },
    );
}
