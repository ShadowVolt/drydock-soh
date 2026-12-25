// SPDX-License-Identifier: MIT
//! Unit 5A-4's bindings (see harness.rs): UVs read, laid, carried on and reported. A list of faces is one mesh, and "some faces
//! of a mesh" is all of them, as the oracle's functions take a list.

use super::Bindings;
use crate::api::plain_companion::{companion, Js};
use super::format::{at, field, list, map, mesh, opt, raw, word, wrong, Res};
use crate::api::plain_out::{arg, plain, plain_names, Plain};
use super::num as number;
use super::u5a1::{by_number, flat_mesh, numbered, one};
use crate::companion::PendingSeam;
use crate::format::clamp::FaceOf;
use crate::format::design::Design;
use crate::format::view::{bytes, num, object, or_null, text};
use crate::given::MeshFace;
use crate::js::map::JsSet;
use crate::mesh::Mesh;
use crate::ops::Ops;
use crate::texture::charts::UV;
use crate::texture::game_projections::{self as gp, CheckOptionsResult, FrameOptions, ProjectMode, ProjectOptions};
use crate::texture::islands::{self, FiguresResult, Island, IslandsOfO, MeshIslands, MeshIslandsShared, MeshIslandsSharedKind, SeamEdge, SeamEdgeKind};
use crate::texture::looks::{self, EffectUvMode};
use crate::texture::report::{self, *};
use crate::texture::uv::{self, FaceStretchResult, FacesBehindItem, MeshSelection, Skipped, UvSelection};
use crate::texture::uv_map::{self as um, FoldInResult, HandsHeldResult, UvMapOfResult};
use crate::texture::{continue_uv as cu, edges_uv as eu, project, visibility};
use crate::vec3::{Vec2, Vec3};
use crate::wire::{SohError, Value};
use std::sync::Arc;

plain_names!(ProjectMode, EffectUvMode, MeshIslandsSharedKind, SeamEdgeKind);
plain! {
    Skipped { ref_, why }
    UvMapOfResult { map, mirrored }
    HandsHeldResult { wound, turned }
    FaceStretchResult { stretch, ft }
    CheckOptionsResult { size, reps }
    MeshIslandsShared { key, a, b, kind }
    MeshIslands { m, groups, cut, shared }
    FiguresResult { bounds, area_uv, area_ft2, px_per_ft, stretch, max_stretch }
    Island { id, part, state[?], layer, faces, bounds, area_uv, area_ft2, px_per_ft, stretch, max_stretch, pinned }
    SeamEdge { part, state[?], a, b, kind }
    UvReportSkipped { ref_, why }
    UvReportPxPerFt { min, median, max }
    UvReportBreaks { edges, count, length_pct, gentle, gentle_length_pct, length_ft, gentle_length_ft, shared }
    UvReportSharedBreaks { pairs, count, broken_ft, gentle, gentle_ft }
    UvReportTBreaksFlush { count, broken_ft }
    UvReportTBreaks { stretches, thirds, length_ft, count, broken_ft, gentle, gentle_ft, flush }
    UvReportAllBreaks { count, length_ft, gentle, gentle_ft }
    UvReportStretched { ref_, stretch, ft }
    UvReport {
        faces, skipped, px_per_ft, density_drift, stretch, max_stretch, mirrored, breaks, shared_breaks, t_breaks, all_breaks, stretched, notes,
        seams, mismatched_edges, out_of_range, slot1_hull_material_replaced
    }
}
impl Plain for PendingSeam {
    fn out(&self) -> Value {
        self.js()
    }
    fn read(v: &Value) -> Res<Self> {
        Js::of(v)
    }
}
impl Plain for MeshSelection {
    fn out(&self) -> Value {
        object([
            ("part", self.part.out()),
            ("state", self.state.map_or(Value::Undef, |s| s.out())),
            ("faces", self.faces.out()),
            ("picked", self.picked.out()),
            ("geoms", numbered(&self.geoms, Plain::out)),
            ("skipped", self.skipped.out()),
        ])
    }
    fn read(v: &Value) -> Res<Self> {
        let m = map(v)?;
        let f = |k: &str| field(m, k);
        Ok(MeshSelection { part: Plain::read(f("part"))?, state: Plain::read(f("state"))?, faces: Plain::read(f("faces"))?, picked: Plain::read(f("picked"))?, geoms: by_number(f("geoms"))?, skipped: Plain::read(f("skipped"))? })
    }
}

// ------------------------------------------------------------------ arguments

type Whole = Arc<Design>;
/// A list of faces, and the numbers of them all.
struct Faces(Arc<Mesh>, Vec<u32>);
fn faces(a: &[Value], i: usize) -> Res<Faces> {
    let m = mesh(at(a, i))?;
    let all = (0..m.faces() as u32).collect();
    Ok(Faces(m, all))
}
impl Faces {
    fn each(&self) -> Vec<FaceOf<'_>> {
        self.1.iter().map(|f| (&*self.0, *f)).collect()
    }
}
fn face_out(f: &MeshFace) -> Value {
    match crate::format::view::faces(&f.mesh) {
        Value::List(l) => l.into_iter().nth(f.face as usize).unwrap_or(Value::Undef),
        v => v,
    }
}
fn selection(a: &[Value], i: usize, what: &str) -> Res<Vec<UvSelection>> {
    uv::read_selection(at(a, i), what)
}
fn doubles(v: &Value) -> Res<&[f64]> {
    if let Value::F64s(x) = v { Ok(x) } else { wrong("a Float64Array") }
}
/// The frame's options; `alignAxis` null is not the same as left out.
fn frame_options(a: &[Value], i: usize) -> Res<FrameOptions> {
    let Value::Obj(m) = at(a, i) else { return Ok(FrameOptions::default()) };
    let align_axis = match field(m, "alignAxis") {
        Value::Undef => None,
        v => Some(Plain::read(v)?),
    };
    Ok(FrameOptions { angle_tol_deg: Plain::read(field(m, "angleTolDeg"))?, align_axis, grid: Plain::read(field(m, "grid"))? })
}
fn project_options(a: &[Value], i: usize) -> Res<ProjectOptions> {
    let m = map(at(a, i))?;
    Ok(ProjectOptions { size: Plain::read(field(m, "size"))?, reps: Plain::read(field(m, "reps"))? })
}
type Lays = fn(&[FaceOf<'_>], f64, &FrameOptions) -> Result<Vec<Vec<Vec2>>, SohError>;
/// Each face's UVs. A face that wasn't laid is an empty list in Rust and a hole in the oracle's.
pub(super) fn laid_out<'a>(faces: impl IntoIterator<Item = FaceOf<'a>>, uvs: &[Vec<Vec2>]) -> Value {
    Value::List(faces.into_iter().zip(uvs).map(|((m, f), uv)| if uv.is_empty() && !m.tris(f).is_empty() { Value::Undef } else { uv.out() }).collect())
}
fn laid(a: &[Value], f: Lays) -> Res<Value> {
    let faces = faces(a, 0)?;
    let uvs = f(&faces.each(), number(a, 1)?, &frame_options(a, 2)?)?;
    Ok(laid_out(faces.each(), &uvs))
}
fn facing_frame(a: &[Value]) -> Res<Value> {
    let faces = faces(a, 0)?;
    let uvs = gp::facing_frame_uv(&faces.each(), number(a, 1)?, number(a, 2)?, arg(a, 3)?, arg::<Option<[f64; 16]>>(a, 4)?.as_ref())?;
    Ok(laid_out(faces.each(), &uvs))
}
fn carried(r: cu::ContinueUVOnResult) -> Value {
    object([("faces", r.faces.out()), ("continued", num(r.continued)), ("skipped", num(r.skipped))])
}
fn fold_in(a: &[Value]) -> Res<Value> {
    let f = faces(a, 0)?;
    let r = um::fold_in(&f.0, &f.1, &flat_mesh(at(a, 1))?, doubles(at(a, 2))?, &arg::<JsSet<u32>>(a, 3)?, arg(a, 4)?, opt(at(a, 5), raw)?);
    Ok(or_null(r, |r: FoldInResult| object([("over", bytes(&r.over)), ("frame", r.frame.out())])))
}
fn islands_of(a: &[Value]) -> Res<Value> {
    let o = match at(a, 3) {
        Value::Obj(m) => IslandsOfO { join_cleared: Plain::read(field(m, "joinCleared"))?, groups_only: Plain::read(field(m, "groupsOnly"))? },
        _ => IslandsOfO { join_cleared: None, groups_only: None },
    };
    Ok(islands::islands_of(&arg::<Vec<MeshSelection>>(a, 0)?, arg(a, 1)?, &arg::<Vec<PendingSeam>>(a, 2)?, &o)?.out())
}
fn island_faces(a: &[Value]) -> Res<Value> {
    let what = word(at(a, 5))?;
    let sel = opt(at(a, 4), |v| uv::read_selection(v, what))?;
    let r = islands::island_faces(&arg(a, 0)?, &companion(a, 1)?, word(at(a, 2))?, arg(a, 3)?, sel.as_deref(), what)?;
    Ok(object([("mesh", r.mesh.out()), ("faces", r.faces.out())]))
}
fn faces_behind(a: &[Value]) -> Res<Value> {
    let items = super::format::each(at(a, 1), |v| {
        let m = map(v)?;
        Ok(FacesBehindItem { part: Plain::read(field(m, "part"))?, face: MeshFace { mesh: one(field(m, "face"))?, face: 0 } })
    })?;
    Ok(uv::faces_behind(&arg(a, 0)?, &items, number(a, 2)?)?.out())
}
/// The selections a caller gave, with what was left out of each filled in.
fn all_faces(a: &[Value]) -> Res<Value> {
    let r = looks::all_faces(&selection(a, 0, "")?);
    let l = list(at(a, 0))?.iter().zip(&r).map(|(v, s)| {
        let mut m = map(v)?.clone();
        m.insert("include".to_owned(), s.include.map_or(Value::Undef, |i| text(i.name())));
        Ok(Value::Obj(m))
    });
    l.collect::<Res<_>>().map(Value::List)
}
fn seen_from(a: &[Value]) -> Res<Value> {
    let tris: Vec<[Vec3; 3]> = doubles(at(a, 0))?.as_chunks::<3>().0.as_chunks::<3>().0.to_vec();
    Ok(bytes(&visibility::seen_from(&tris, &arg(a, 1)?, arg::<Option<usize>>(a, 2)?.unwrap_or(visibility::SWEEP_PX), opt(at(a, 3), raw)?)))
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:islands.uvIslands" => |a| Ok(islands::uv_islands(&arg(a, 0)?, &companion(a, 1)?, &selection(a, 2, "can't find UV islands")?, arg(a, 3)?)?.out()),
        "h:islands.seamEdges" => |a| Ok(islands::seam_edges(&arg(a, 0)?, &companion(a, 1)?, &selection(a, 2, "can't find seams")?, arg(a, 3)?)?.out()),
        "h:report.uvReport" => |a| Ok(report::uv_report(&arg(a, 0)?, &selection(a, 1, "can't report on UVs")?, arg(a, 2)?)?.out()),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:visibility.seenFaces" => |a| Ok(visibility::seen_faces(&arg::<Whole>(a, 0)?, &selection(a, 1, "seenFaces")?)?.out()),
        "h:uv.OVERLAY_GAP_FT" => |_| Ok(num(uv::OVERLAY_GAP_FT)),
        "h:uv.OVERLAY_MIN_GAP_FT" => |_| Ok(num(uv::OVERLAY_MIN_GAP_FT)),
        "h:uv.DEFAULT_CREASE_DEG" => |_| Ok(num(uv::DEFAULT_CREASE_DEG)),
        "h:uv.facesBehind" => |a| faces_behind(a),
        "h:uv.resolveSelection" => |a| { let what = word(at(a, 2))?; Ok(uv::resolve_selection(&arg(a, 0)?, &selection(a, 1, what)?, what)?.out()) },
        "h:uv.withUVs" => |a| Ok(face_out(&uv::with_uvs((&*one(at(a, 0))?, 0), &arg::<Vec<[UV; 3]>>(a, 1)?, arg(a, 2)?)?)),
        "h:uv.axisDirection" => |a| Ok(uv::axis_direction(at(a, 0)).out()),
        "h:uv.faceStretch" => |a| Ok(uv::face_stretch((&*one(at(a, 0))?, 0), &arg(a, 1)?, &arg::<Vec<[UV; 3]>>(a, 2)?).out()),
        "h:uv-map.MAP_MIN_THIN" => |_| Ok(num(um::MAP_MIN_THIN)),
        "h:uv-map.uvMapOf" => |a| { let f = faces(a, 0)?; Ok(um::uv_map_of(&f.0, &f.1).out()) },
        "h:uv-map.unevenness" => |a| Ok(num(um::unevenness(&arg(a, 0)?))),
        "h:uv-map.roundingSkew" => |a| { let f = faces(a, 0)?; Ok(num(um::rounding_skew(&f.0, &f.1))) },
        "h:uv-map.partedHands" => |a| { let f = faces(a, 0)?; Ok(or_null(um::parted_hands(&f.0, &f.1), |b| bytes(&b))) },
        "h:uv-map.frameNear" => |a| Ok(um::frame_near(&arg(a, 0)?, &arg(a, 1)?).out()),
        "h:uv-map.handsHeld" => |a| Ok(um::hands_held(&flat_mesh(at(a, 0))?, raw(at(a, 1))?, arg::<Vec<u32>>(a, 2)?).out()),
        "h:uv-map.foldIn" => |a| fold_in(a),
        "h:uv-map.cornerUvs" => |a| { let f = faces(a, 0)?; Ok(Value::F64s(um::corner_uvs(&f.0, &f.1, &flat_mesh(at(a, 1))?, &arg::<Vec<Vec<f64>>>(a, 2)?).into())) },
        "h:uv-map.squareTexelMap" => |a| Ok(um::square_texel_map(number(a, 0)?, number(a, 1)?).out()),
        "h:uv-map.resized" => |a| Ok(um::resized(&arg(a, 0)?, number(a, 1)?).out()),
        "h:uv-map.frameOf" => |a| Ok(um::frame_of(&arg(a, 0)?).out()),
        "h:uv-map.mapOfFrame" => |a| Ok(um::map_of_frame(&arg(a, 0)?).out()),
        "h:continue-uv.EVEN_MAP" => |_| Ok(num(cu::EVEN_MAP)),
        "h:continue-uv.MADE_OFF_FT" => |_| Ok(num(cu::MADE_OFF_FT)),
        "h:continue-uv.continueUV" => |a| {
            let aspect = if let Value::Obj(m) = at(a, 2) { Plain::read(field(m, "aspect"))? } else { None };
            Ok(carried(cu::continue_uv(&arg(a, 0)?, &arg::<Vec<u32>>(a, 1)?, &cu::ContinueOptions { from: None, aspect })?))
        },
        "h:continue-uv.continueUVOn" => |a| Ok(carried(cu::continue_uv_on(&arg(a, 0)?, &arg(a, 1)?, &arg::<Vec<u32>>(a, 2)?, None)?)),
        "h:continue-uv.madeOffSurface" => |a| Ok(cu::made_off_surface(&arg(a, 0)?, &arg(a, 1)?).out()),
        "h:edges-uv.edgeSegments" => |a| Ok(Value::List(eu::edge_segments((&*one(at(a, 0))?, 0)).iter().map(|s| [s.a, s.b].out()).collect())),
        "h:edges-uv.byFaceUV" => |a| laid(a, eu::by_face_uv),
        "h:edges-uv.edgesUV" => |a| laid(a, eu::edges_uv),
        "h:edges-uv.gameEdgesUV" => |a| laid(a, eu::game_edges_uv),
        "h:edges-uv.horizontalUV" => |a| laid(a, eu::horizontal_uv),
        "h:edges-uv.verticalUV" => |a| laid(a, eu::vertical_uv),
        "h:edges-uv.gameHorizontalUV" => |a| laid(a, eu::game_horizontal_uv),
        "h:edges-uv.gameVerticalUV" => |a| laid(a, eu::game_vertical_uv),
        "h:game-projections.MODES" => |_| Ok(Value::List(ProjectMode::ALL.iter().map(Plain::out).collect())),
        "h:game-projections.arcTangent2D" => |a| Ok(num(gp::arc_tangent2_d(number(a, 0)?, number(a, 1)?))),
        "h:game-projections.polarIncline" => |a| Ok(num(gp::polar_incline(&arg(a, 0)?))),
        "h:game-projections.inverseOf" => |a| Ok(gp::inverse_of(&arg(a, 0)?, arg(a, 1)?)?.out()),
        "h:game-projections.checkOptions" => |a| Ok(gp::check_options(arg(a, 0)?, &project_options(a, 1)?)?.out()),
        "h:game-projections.projectUV" => |a| Ok(gp::project_uv(&arg(a, 0)?, arg(a, 1)?, &arg(a, 2)?, &project_options(a, 3)?)?.out()),
        "h:game-projections.gameFaceNormal" => |a| Ok(gp::game_face_normal((&*one(at(a, 0))?, 0)).out()),
        "h:game-projections.facingFrameUV" => |a| facing_frame(a),
        "h:project.facingUV" => |a| laid(a, project::facing_uv),
        "h:project.boxUV" => |a| Ok(project::box_uv(&faces(a, 0)?.each(), number(a, 1)?)?.out()),
        "h:project.fitUV" => |a| Ok(project::fit_uv(&faces(a, 0)?.each(), number(a, 1)?, number(a, 2)?)?.out()),
        "h:looks.withEffectUVs" => |a| Ok(face_out(&looks::with_effect_uvs((&*one(at(a, 0))?, 0), arg(a, 1)?)?)),
        "h:looks.allFaces" => |a| all_faces(a),
        "h:islands.SAME_UV" => |_| Ok(num(islands::SAME_UV)),
        "h:islands.ISLAND_STEP" => |_| Ok(num(islands::ISLAND_STEP)),
        "h:islands.hasEffect" => |a| Ok(islands::has_effect((&*one(at(a, 0))?, 0))?.out()),
        "h:islands.layerSelection" => |a| { let what = word(at(a, 3))?; Ok(islands::layer_selection(&arg(a, 0)?, &selection(a, 1, what)?, arg(a, 2)?, what)?.out()) },
        "h:islands.islandsOf" => |a| islands_of(a),
        "h:islands.texturePx" => |a| Ok(islands::texture_px(&arg(a, 0)?, (&*one(at(a, 1))?, 0))?.out()),
        "h:islands.figures" => |a| Ok(islands::figures(&arg(a, 0)?, &arg(a, 1)?, &arg::<Vec<u32>>(a, 2)?, arg(a, 3)?)?.out()),
        "h:islands.islandId" => |a| Ok(islands::island_id(arg(a, 0)?, arg(a, 1)?, arg(a, 2)?, arg(a, 3)?).out()),
        "h:islands.islandFaces" => |a| island_faces(a),
        "h:visibility.SWEEP_PX" => |_| Ok(visibility::SWEEP_PX.out()),
        "h:visibility.SWEEP_DIRECTIONS" => |_| Ok(visibility::sweep_directions().out()),
        "h:visibility.seenKey" => |a| Ok(visibility::seen_key(arg(a, 0)?, arg(a, 1)?, arg(a, 2)?).out()),
        "h:visibility.seenFrom" => |a| seen_from(a),
        "h:report.UV_RANGE_LIMIT" => |_| Ok(num(report::UV_RANGE_LIMIT)),
    );
}
