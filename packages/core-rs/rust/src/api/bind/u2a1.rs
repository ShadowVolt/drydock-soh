// SPDX-License-Identifier: MIT
//! Unit 2A-1's bindings (see harness.rs): vectors, silhouettes, pictures, states, obstruction, volume, voids and rays.

use super::Bindings;
use super::common::*;
use super::format::{at, field, flag, float, int, list, map, opt, raw, word, wrong};
use super::{mat, num, vec3};
use crate::format::parts::PartId;
use crate::format::view::{self, bytes, nums, object, or_null, or_undef, text};
use crate::geometry::coplanar::{self, CoplanarPairsOpts};
use crate::geometry::obstruction::{self as obs, Solid};
use crate::geometry::png::{self, DecodedPng};
use crate::geometry::png_encode as enc;
use crate::geometry::rasterise as ras;
use crate::geometry::ray_index::{self, RayIndex};
use crate::geometry::rays::{self, FindNearestFaceResult};
use crate::geometry::silhouette::{self as sil, IsInsidePlanePlane, PlaneMatricesOrigin};
use crate::geometry::state as st;
use crate::geometry::voids::{self, VoidKind, WeldedEdgeUsesOpts, WeldedOpenEdgesOpts};
use crate::geometry::volume::{self as vol, GridSpec};
use crate::geometry::vec as v3;
use crate::js::map::JsSet;
use crate::model::commands::FaceRef;
use crate::model::state_parts as sp;
use crate::ops::Ops;
use crate::rev::Rev;
use crate::vec3::{unit_div_or_x, Vec3};
use crate::wire::Value;

fn n(x: f64) -> Res<Value> {
    Ok(Value::Num(x))
}
fn state_num(s: crate::format::parts::StateId) -> Value {
    view::num(s.0)
}
fn matrices(m: &[[f64; 16]; 3]) -> Value {
    each_of(m, |m| nums(m))
}
fn tris(v: &[[Vec3; 3]]) -> Value {
    each_of(v, tri_value)
}

// ------------------------------------------------------------------ pictures

fn decoded(p: &DecodedPng) -> Value {
    object([
        ("width", view::num(p.width)),
        ("height", view::num(p.height)),
        ("bitDepth", view::num(p.bit_depth)),
        ("colorType", view::num(p.color_type)),
        ("rows", each_of(&p.rows, |r| bytes(r))),
        ("palette", or_null(p.palette.as_deref(), bytes)),
        ("transparency", or_null(p.transparency.as_deref(), bytes)),
    ])
}
fn decoded_of(v: &Value) -> Res<DecodedPng> {
    let m = map(v)?;
    let some = |k: &str| opt(field(m, k), |b| raw(b).map(<[u8]>::to_vec));
    Ok(DecodedPng {
        width: int(field(m, "width"))?,
        height: int(field(m, "height"))?,
        bit_depth: float(field(m, "bitDepth"))?,
        color_type: float(field(m, "colorType"))?,
        rows: list(field(m, "rows"))?.iter().map(|r| raw(r).map(<[u8]>::to_vec)).collect::<Res<_>>()?,
        palette: some("palette")?,
        transparency: some("transparency")?,
    })
}

// ------------------------------------------------------------------ obstruction and volume

fn solids(l: &[Solid]) -> Res<Value> {
    let one = |x: &Solid| Ok(object([("part", part_value(&x.part)?), ("silhouette", silhouette(&x.silhouette)), ("barrier", Value::Bool(x.barrier))]));
    l.iter().map(one).collect::<Res<_>>().map(Value::List)
}
fn grid(g: &GridSpec) -> Value {
    object([("sil", silhouette_or_null(g.sil.as_ref())), ("min", nums(&g.min)), ("n", nums(&g.n)), ("single", Value::Bool(g.single))])
}
fn grid_of(v: &Value) -> Res<GridSpec> {
    let m = map(v)?;
    Ok(GridSpec { sil: opt(field(m, "sil"), silhouette_of)?, min: floats(field(m, "min"))?, n: floats(field(m, "n"))?, single: flag(field(m, "single"))? })
}
fn ids(l: &[PartId]) -> Value {
    each_of(l, |p| view::num(p.0))
}

// ------------------------------------------------------------------ voids and rays

fn kinds(v: &Value) -> Res<Vec<VoidKind>> {
    list(v)?.iter().map(|k| named(k, VoidKind::from_name)).collect()
}
fn segments(l: &[crate::vec3::Segment]) -> Value {
    each_of(l, |s| segment(&s.a, &s.b))
}
fn nearest(r: Option<FindNearestFaceResult>) -> Value {
    or_null(r, |r| object([("loc", vec(&r.loc)), ("normal", vec(&r.normal))]))
}
fn index_of(v: &Value) -> Res<RayIndex> {
    let m = map(v)?;
    let f = |k: &str| if let Value::F64s(x) = field(m, k) { Ok(x.to_vec()) } else { wrong("a Float64Array") };
    let i = |k: &str| if let Value::I32s(x) = field(m, k) { Ok(x.to_vec()) } else { wrong("an Int32Array") };
    Ok(RayIndex { tris: f("tris")?, owner: i("owner")?, nodes: f("nodes")?, links: i("links")? })
}
/// A walk that writes whom each line meets, and where, in arguments `at` and `at + 1`.
fn hits(a: &mut [Value], at: usize, f: impl FnOnce(&[Value], &mut Vec<i32>, &mut Vec<f64>) -> Res<()>) -> Res<Value> {
    let (mut owner, mut place) = (i32s(a, at)?.to_vec(), f64s(a, at + 1)?.to_vec());
    f(a, &mut owner, &mut place)?;
    a[at] = Value::I32s(owner.into());
    a[at + 1] = Value::F64s(place.into());
    Ok(Value::Undef)
}
fn face_ref(f: &FaceRef) -> Value {
    object([("part", view::num(f.part.0)), ("face", view::num(f.face)), ("state", or_undef(f.state, state_num))])
}

/// `harness.encodePng`: a picture without its pixels' bytes compared, as another compressor writes them
/// otherwise.
fn encode_png(a: &mut [Value]) -> Res<Value> {
    let (w, h) = (int(at(a, 0))?, int(at(a, 1))?);
    enc::encode_png(w, h, raw(at(a, 2))?).map(|b| bytes(&b))
}
fn encode_png_indexed(a: &mut [Value]) -> Res<Value> {
    let (w, h) = (int(at(a, 0))?, int(at(a, 1))?);
    enc::encode_png_indexed(w, h, raw(at(a, 2))?, raw(at(a, 3))?, opt(at(a, 4), float)?).map(|b| bytes(&b))
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:rasterise.FUZZ" => |_| n(ras::FUZZ),
        "h:png-encode.withPngText" => |a| enc::with_png_text(raw(at(a, 0))?, word(at(a, 1))?, word(at(a, 2))?).map(|b| bytes(&b)),
        "h:state.FLIGHT_STATE" => |_| Ok(state_value(st::flight_state())),
        "h:state.LANDED_STATE" => |_| Ok(state_value(st::landed_state())),
        "h:state.doorStateIn" => |a| Ok(state_num(st::door_state_in(&part_at(a, 0)?, &state(a, 1)?)?)),
        "h:state.gearStateIn" => |a| Ok(state_num(st::gear_state_in(&part_at(a, 0)?, &state(a, 1)?)?)),
        "h:state.storedStatesOf" => |a| {
            Ok(or_null(st::stored_states_of(&part_at(a, 0)?)?, |s| {
                object([
                    ("kind", text(s.kind.name())),
                    ("current", state_num(s.current)),
                    ("finalized", state_num(s.finalized)),
                    ("states", each_of(&s.states, |x| object([("state", state_num(x.state)), ("empty", Value::Bool(x.empty))]))),
                ])
            }))
        },
        "h:obstruction.isSolid" => |a| yes(obs::is_solid(&design(a, 0)?, &vec3(a, 1)?, maybe(a, 2, state_of)?.as_ref())?),
        "h:obstruction.isInsideHull" => |a| yes(obs::is_inside_hull(&model(a, 0)?, &vec3(a, 1)?)?),
        "h:volume.hullVolumeParts" => |a| {
            let v = vol::hull_volume_parts(&design(a, 0)?)?;
            Ok(object([
                ("silhouettes", view::num(v.silhouettes)),
                ("voxels", view::num(v.voxels)),
                ("box", view::num(v.box_)),
                ("volume", or_null(v.volume, view::num)),
                ("oldPlan", or_null(v.old_plan, view::num)),
                ("outOfBounds", ids(&v.out_of_bounds)),
                ("zeroParts", ids(&v.zero_parts)),
            ]))
        },
        "h:volume.hullVolume" => |a| Ok(or_null(vol::hull_volume(&design(a, 0)?)?, view::num)),
        "h:volume.gridCountAt" => |a| n(vol::grid_count_at(&design(a, 0)?, &vec3(a, 1)?, &mut vol::new_grid_pieces())?),
        "h:voids.isInsideFaces" => |a| yes(voids::is_inside_faces(&faces(a, 0)?, &vec3(a, 1)?)),
        "h:voids.isInsideVoid" => |a| {
            let d = design(a, 0)?;
            yes(voids::is_inside_void(&d, &own_part(&d, a, 1)?, &vec3(a, 2)?, &state(a, 3)?)?)
        },
        "h:voids.voidContaining" => |a| {
            let d = design(a, 0)?;
            let except = maybe(a, 4, |v| part_like(&d, v))?;
            part_or_null(voids::void_containing(&d, &vec3(a, 1)?, &state(a, 2)?, maybe(a, 3, kinds)?.as_deref(), except.as_ref())?.as_ref())
        },
        "h:voids.nonPlanarFaces" => |a| Ok(each_of(&voids::non_planar_faces(&faces(a, 0)?), |f| view::num(*f))),
        "h:voids.openEdges" => |a| Ok(segments(&voids::open_edges(&faces(a, 0)?))),
        "h:ray-index.sampleSurface" => |a| {
            let d = design(a, 0)?;
            let id = PartId(int(at(a, 1))?);
            let Some(p) = d.parts.held(id) else {
                return Err(crate::format::errors::SohError::new(format!("there is no part {id} in this design")));
            };
            let Some(m) = ras::part_faces(p) else {
                return Err(crate::format::errors::SohError::new(format!("part {id} has no faces to sample")));
            };
            let rays: Vec<ray_index::SurfaceRay> = list(at(a, 2))?
                .iter()
                .map(|v| {
                    let o = map(v)?;
                    Ok(ray_index::SurfaceRay { origin: point(field(o, "origin"))?, dir: point(field(o, "dir"))? })
                })
                .collect::<Res<_>>()?;
            let hits = ray_index::sample_surface(m, &rays);
            Ok(each_of(&hits, |h| {
                or_null(h.as_ref(), |h| object([("point", vec(&h.point)), ("normal", vec(&h.normal)), ("face", view::num(h.face)), ("distance", view::num(h.distance))]))
            }))
        },
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "harness.encodePng" => encode_png,
        "harness.encodePngIndexed" => encode_png_indexed,
        // The compressor of the PNG files, for the oracle's writer too.
        "harness.deflate" => |a| Ok(bytes(&enc::zlib(raw(at(a, 0))?, float(at(a, 1))?))),

        "h:vec.sub" => |a| Ok(vec(&v3::sub(&vec3(a, 0)?, &vec3(a, 1)?))),
        "h:vec.add" => |a| Ok(vec(&v3::add(&vec3(a, 0)?, &vec3(a, 1)?))),
        "h:vec.scale" => |a| Ok(vec(&v3::scale(&vec3(a, 0)?, num(a, 1)?))),
        "h:vec.dot" => |a| n(v3::dot(&vec3(a, 0)?, &vec3(a, 1)?)),
        "h:vec.cross" => |a| Ok(vec(&v3::cross(&vec3(a, 0)?, &vec3(a, 1)?))),
        "h:vec.length" => |a| n(v3::length(&vec3(a, 0)?)),
        "h:vec.distance" => |a| n(v3::distance(&vec3(a, 0)?, &vec3(a, 1)?)),
        "h:vec.lerp" => |a| Ok(vec(&v3::lerp(&vec3(a, 0)?, &vec3(a, 1)?, num(a, 2)?))),
        "h:vec.lerpWeighted" => |a| Ok(vec(&v3::lerp_weighted(&vec3(a, 0)?, &vec3(a, 1)?, num(a, 2)?))),

        "h:rasterise.fuzzyZero" => |a| yes(ras::fuzzy_zero(num(a, 0)?)),
        "h:rasterise.fuzzyEq" => |a| yes(ras::fuzzy_eq(&vec3(a, 0)?, &vec3(a, 1)?)),
        "h:rasterise.sub" => |a| Ok(vec(&v3::sub(&vec3(a, 0)?, &vec3(a, 1)?))),
        "h:rasterise.dot" => |a| n(v3::dot(&vec3(a, 0)?, &vec3(a, 1)?)),
        "h:rasterise.cross" => |a| Ok(vec(&v3::cross(&vec3(a, 0)?, &vec3(a, 1)?))),
        "h:rasterise.unit" => |a| Ok(vec(&unit_div_or_x(&vec3(a, 0)?))),
        "h:rasterise.triNormal" => |a| Ok(vec(&ras::tri_normal(&tri(at(a, 0))?))),
        "h:rasterise.triCollapsed" => |a| yes(ras::tri_collapsed(&tri(at(a, 0))?)),
        "h:rasterise.trisOf" => |a| Ok(tris(&ras::tris_of((&*face(a, 0)?, 0)))),
        "h:rasterise.faceCollapsed" => |a| yes(ras::face_collapsed((&*face(a, 0)?, 0))),
        "h:rasterise.triContainsFuzzy" => |a| yes(ras::tri_contains_fuzzy(&tri(at(a, 0))?, &vec3(a, 1)?)),
        "h:rasterise.faceTriangles" => |a| {
            let mut out = list(at(a, 1))?.iter().map(tri).collect::<Res<Vec<_>>>()?;
            ras::face_triangles((&*face(a, 0)?, 0), &mut out);
            a[1] = tris(&out);
            Ok(Value::Undef)
        },
        "h:rasterise.paintTriangles" => |a| {
            let polys = list(at(a, 2))?.iter().map(|t| list(t)?.iter().map(floats::<2>).collect::<Res<Vec<_>>>()?.try_into().or_else(|_| wrong("three points"))).collect::<Res<Vec<[[f64; 2]; 3]>>>()?;
            Ok(picture(&ras::paint_triangles(int(at(a, 0))?, int(at(a, 1))?, polys, num(a, 3)?)))
        },
        "h:rasterise.buildSilhouette" => |a| Ok(silhouette_or_null(ras::build_silhouette(&faces(a, 0)?, num(a, 1)?).as_ref())),
        "h:rasterise.stateFaces" => |a| Ok(or_null(ras::state_faces(&part_at(a, 0)?, state_id(a, 1)?)?.as_ref(), mesh_value)),
        "h:rasterise.liftStopMeshes" => |a| Ok(each_of(&ras::lift_stop_meshes(&part_at(a, 0)?, maybe(a, 1, |v| int(v).map(crate::format::parts::StateId))?)?, mesh_value)),
        "h:rasterise.project3" => |a| Ok(vec(&ras::project3(&mat(a, 0)?, &vec3(a, 1)?))),
        "h:rasterise.hullSilhouetteFaces" => |a| {
            let d = design(a, 0)?;
            Ok(mesh_value(&ras::hull_silhouette_faces(&d, &own_part(&d, a, 1)?, maybe(a, 2, silhouette_of)?.as_ref())?))
        },
        "h:rasterise.hullFoldParts" => |a| {
            let d = design(a, 0)?;
            parts(&ras::hull_fold_parts(&d, &own_part(&d, a, 1)?, maybe(a, 2, silhouette_of)?.as_ref())?)
        },
        "h:rasterise.ownHullSilhouette" => |a| Ok(silhouette_or_null(ras::own_hull_silhouette(&part_at(a, 0)?).as_ref())),

        "h:silhouette.PIXEL_FT" => |_| n(sil::PIXEL_FT),
        "h:silhouette.OBSTRUCT_MARGIN_FT" => |_| n(sil::OBSTRUCT_MARGIN_FT),
        "h:silhouette.project" => |a| Ok(vec2(&sil::project(&mat(a, 0)?, &vec3(a, 1)?))),
        "h:silhouette.planeMatrices" => |a| {
            let dims = list(at(a, 1))?.iter().map(floats::<2>).collect::<Res<Vec<_>>>()?;
            Ok(matrices(&sil::plane_matrices(&vec3(a, 0)?, &dims, named(at(a, 2), PlaneMatricesOrigin::from_name)?)))
        },
        "h:silhouette.lookupMatrices" => |a| Ok(matrices(&sil::lookup_matrices(&silhouette_of(at(a, 0))?))),
        "h:silhouette.isInsideSilhouette" => |a| yes(sil::is_inside_silhouette(&silhouette_of(at(a, 0))?, &vec3(a, 1)?)),
        "h:silhouette.silhouetteBox" => |a| Ok(or_null(sil::silhouette_box(&silhouette_of(at(a, 0))?).as_ref(), bounds)),
        "h:silhouette.isInsidePlane" => |a| yes(sil::is_inside_plane(&silhouette_of(at(a, 0))?, &vec3(a, 1)?, named(at(a, 2), IsInsidePlanePlane::from_name)?)),
        "h:silhouette.silhouettePathBlocked" => |a| yes(sil::silhouette_path_blocked(&silhouette_of(at(a, 0))?, &vec3(a, 1)?, &vec3(a, 2)?)),
        "h:silhouette.gearSilhouetteStates" => |a| Ok(each_of(&sil::gear_silhouette_states(&part_at(a, 0)?)?, |s| state_num(*s))),
        "h:silhouette.silhouetteOf" => |a| Ok(silhouette_or_null(sil::silhouette_of(&part_at(a, 0)?, maybe(a, 1, |v| int(v).map(crate::format::parts::StateId))?)?.as_ref())),

        "h:png.PNG_DECODE_LIMIT_BYTES" => |_| n(png::PNG_DECODE_LIMIT_BYTES),
        "h:png.PNG_DECODE_LIMIT_PIXELS" => |_| n(png::PNG_DECODE_LIMIT_PIXELS),
        "h:png.PNG_DECODE_LIMIT_SIDE" => |_| n(png::PNG_DECODE_LIMIT_SIDE),
        "h:png.decodePng" => |a| png::decode_png(raw(at(a, 0))?, maybe(a, 1, float)?).map(|p| decoded(&p)),
        "h:png.pixelRgba" => |a| Ok(nums(&png::pixel_rgba(&decoded_of(at(a, 0))?, int(at(a, 1))?, int(at(a, 2))?))),
        "h:png.isOpaqueWhite" => |a| yes(png::is_opaque_white(&decoded_of(at(a, 0))?, int(at(a, 1))?, int(at(a, 2))?)),
        "h:png-encode.crc32" => |a| Ok(view::num(enc::crc32(raw(at(a, 0))?))),
        "h:png-encode.encodePngRgba" => |a| {
            let o = enc::EncodePngRgbaO { level: option(a, 3, "level", float)? };
            enc::encode_png_rgba(int(at(a, 0))?, int(at(a, 1))?, raw(at(a, 2))?, &o).map(|b| bytes(&b))
        },

        "h:state.DOOR_CLOSED" => |_| Ok(state_num(sp::DOOR_CLOSED)),
        "h:state.DOOR_OPEN" => |_| Ok(state_num(sp::DOOR_OPEN)),
        "h:state.DOOR_STUCK_OPEN" => |_| Ok(state_num(st::DOOR_STUCK_OPEN)),
        "h:state.DOOR_LOCKED_CLOSED" => |_| Ok(state_num(st::DOOR_LOCKED_CLOSED)),
        "h:state.DOOR_LOCKED_OPEN" => |_| Ok(state_num(st::DOOR_LOCKED_OPEN)),
        "h:state.GEAR_EXTENDED" => |_| Ok(state_num(sp::GEAR_EXTENDED)),
        "h:state.GEAR_RETRACTED" => |_| Ok(state_num(sp::GEAR_RETRACTED)),
        "h:state.GEAR_STUCK_EXTENDED" => |_| Ok(state_num(st::GEAR_STUCK_EXTENDED)),
        "h:state.storedState" => |a| Ok(or_null(st::stored_state(&part_at(a, 0)?)?, state_num)),
        "h:state.finalizedState" => |a| Ok(or_null(st::finalized_state(&part_at(a, 0)?)?, state_num)),
        "h:state.compareAssociatedDoorState" => |a| yes(st::compare_associated_door_state(state_id(a, 0)?, state_id(a, 1)?)),
        "h:state.compareAssociatedGearState" => |a| yes(st::compare_associated_gear_state(state_id(a, 0)?, state_id(a, 1)?)),

        "h:obstruction.BUILD_ZONE_HEIGHT_FT" => |_| n(obs::BUILD_ZONE_HEIGHT_FT),
        "h:obstruction.isOmitted" => |a| yes(obs::is_omitted(&*part_at(a, 0)?)),
        "h:obstruction.liveParts" => |a| parts(&obs::live_parts(&design(a, 0)?)),
        "h:obstruction.hullObstructionSilhouette" => |a| {
            let d = design(a, 0)?;
            Ok(silhouette_or_null(obs::hull_obstruction_silhouette(&d, &own_part(&d, a, 1)?)?.as_ref()))
        },
        "h:obstruction.solidSilhouette" => |a| {
            let d = design(a, 0)?;
            Ok(silhouette_or_null(obs::solid_silhouette(&d, &own_part(&d, a, 1)?, &state(a, 2)?)?.as_ref()))
        },
        "h:obstruction.finalizedSilhouette" => |a| {
            let d = design(a, 0)?;
            Ok(silhouette_or_null(obs::finalized_silhouette(&d, &own_part(&d, a, 1)?)?.as_ref()))
        },
        "h:obstruction.finalizedSolids" => |a| solids(&obs::finalized_solids(&design(a, 0)?)?),
        "h:obstruction.isInsideObstructionModel" => |a| yes(obs::is_inside_obstruction_model(&design(a, 0)?, &vec3(a, 1)?)?),
        "h:obstruction.obstructionModel" => |a| {
            let m = obs::obstruction_model(&design(a, 0)?, &state(a, 1)?)?;
            Ok(object([
                ("design", view::whole_design(&m.design)?),
                ("state", state_value(&m.state)),
                ("solids", solids(&m.solids)?),
                ("hullVoids", parts(m.hull_voids.iter())?),
                ("buildZones", parts(m.build_zones.iter())?),
            ]))
        },
        "h:obstruction.inBuildZone" => |a| yes(obs::in_build_zone(&part_at(a, 0)?, &vec3(a, 1)?, maybe(a, 2, float)?)),
        "h:obstruction.isSolidInModel" => |a| yes(obs::is_solid_in_model(&model(a, 0)?, &vec3(a, 1)?)?),
        "h:obstruction.cutFromHull" => |a| yes(obs::cut_from_hull(&model(a, 0)?, &vec3(a, 1)?)?),
        "h:obstruction.barrierGateOpen" => |a| {
            let d = design(a, 0)?;
            state(a, 2)?;
            yes(obs::barrier_gate_open(&d, &own_part(&d, a, 1)?))
        },
        "h:obstruction.barrierTiedPart" => |a| {
            let d = design(a, 0)?;
            part_or_null(obs::barrier_tied_part(&d, &own_part(&d, a, 1)?).as_ref())
        },

        "h:volume.silhouetteVolume" => |a| n(vol::silhouette_volume(maybe(a, 0, silhouette_of)?.as_ref())),
        "h:volume.newGridPieces" => |_| {
            let held = vol::new_grid_pieces();
            Ok(object([("list", if held.list.is_none() { Value::Null } else { Value::List(vec![]) })]))
        },
        "h:volume.__gridsAt" => |a| Ok(or_null(vol::grids_at(&design(a, 0)?, &vec3(a, 1)?, &mut vol::new_grid_pieces())?, |l| each_of(&l, grid))),
        "h:volume.__voxelBits" => |a| Ok(Value::U32s(vol::voxel_bits(&grid_of(at(a, 0))?, &vec3(a, 1)?).as_slice().into())),
        "h:volume.__countGrids" => |a| {
            let grids = items(a, 0)?.iter().map(grid_of).collect::<Res<Vec<_>>>()?;
            let (total, each) = vol::count_grids(&grids, &vec3(a, 1)?);
            Ok(object([("total", view::num(total)), ("each", nums(&each))]))
        },
        "h:volume.gridEvents" => |a| Ok(each_of(&vol::grid_events(&design(a, 0)?)?, |l| nums(l))),
        "h:volume.hullGrids" => |a| {
            Ok(each_of(&vol::hull_grids(&design(a, 0)?)?, |g| {
                object([
                    ("partId", view::num(g.part_id.0)),
                    ("axes", each_of(&g.axes, |x| Value::F64s(x.as_slice().into()))),
                    ("n", nums(&g.n)),
                    ("bits", Value::U32s(g.bits.as_slice().into())),
                ])
            }))
        },
        "h:volume.gridRound" => |a| n(vol::grid_round(num(a, 0)?)),

        "h:voids.HULL_VOID_KINDS" => |_| Ok(each_of(voids::HULL_VOID_KINDS, |k| text(k.name()))),
        "h:voids.COLLINEAR_TOL_FT" => |_| n(voids::COLLINEAR_TOL_FT),
        "h:voids.isInsideStoredFaces" => |a| yes(voids::is_inside_stored_faces(&faces(a, 0)?, &vec3(a, 1)?)),
        "h:voids.verticalCrossings" => |a| Ok(nums(&voids::vertical_crossings(&faces(a, 0)?, num(a, 1)?, num(a, 2)?))),
        "h:voids.assocGateOpen" => |a| yes(voids::assoc_gate_open(&design(a, 0)?, PartId(int(at(a, 1))?), state_id(a, 2)?, &state(a, 3)?)?),
        "h:voids.convexVoidHolds" => |a| {
            let only = maybe(a, 4, |v| if let Value::Set(l) = v { l.iter().map(int).collect::<Res<JsSet<u32>>>() } else { wrong("a set") })?;
            yes(voids::convex_void_holds(&design(a, 0)?, &vec3(a, 1)?, &vec3(a, 2)?, &state(a, 3)?, only.as_ref())?)
        },
        "h:voids.isInsideAnyVoidEver" => |a| yes(voids::is_inside_any_void_ever(&design(a, 0)?, &vec3(a, 1)?)?),
        "h:voids.voidsMeeting" => |a| {
            let d = design(a, 0)?;
            let mut out = vec![];
            voids::voids_meeting(&d, &vec3(a, 1)?, &vec3(a, 2)?, &mut out)?;
            // The original puts the parts themselves in the list, here their numbers are.
            let shown = |r: &Rev| part_or_null(d.parts.iter().find(|p| p.rev == *r));
            a[3] = Value::List(out.iter().map(shown).collect::<Res<_>>()?);
            Ok(Value::Undef)
        },
        "h:voids.voidDeps" => |a| {
            let one = |v: &voids::VoidDep| Ok(object([("part", part_value(&v.part)?), ("tied", part_or_null(v.tied.as_ref())?), ("boxes", each_of(&v.boxes, bounds))]));
            voids::void_deps(&design(a, 0)?)?.iter().map(one).collect::<Res<_>>().map(Value::List)
        },
        "h:voids.weldedOpenEdges" => |a| Ok(segments(&voids::welded_open_edges(&faces(a, 0)?, &WeldedOpenEdgesOpts { same_first: option(a, 1, "sameFirst", flag)? }))),
        "h:voids.weldedEdgeUses" => |a| {
            let opts = WeldedEdgeUsesOpts { repeats: option(a, 1, "repeats", flag)?, same_first: option(a, 1, "sameFirst", flag)? };
            let (edges, repeats) = voids::welded_edge_uses(&faces(a, 0)?, &opts);
            Ok(object([("edges", each_of(&edges, |e| object([("a", vec(&e.a)), ("b", vec(&e.b)), ("n", view::num(e.n))]))), ("repeats", tris(&repeats))]))
        },

        "h:rays.distance" => |a| n(v3::distance(&vec3(a, 0)?, &vec3(a, 1)?)),
        "h:rays.faceNormal" => |a| Ok(vec(&rays::face_normal((&*face(a, 0)?, 0)))),
        "h:rays.intersectRayFaces" => |a| Ok(or_null(rays::intersect_ray_faces(&faces(a, 0)?, &vec3(a, 1)?, &vec3(a, 2)?).as_ref(), vec)),
        "h:rays.findNearestFace" => |a| Ok(nearest(rays::find_nearest_face(&faces(a, 0)?, &vec3(a, 1)?, &vec3(a, 2)?))),
        "h:rays.findNearestFaceLinear" => |a| Ok(nearest(rays::find_nearest_face_linear(&faces(a, 0)?, &vec3(a, 1)?, &vec3(a, 2)?))),
        "h:rays.sightFaces" => |a| Ok(nearest(rays::sight_faces(&faces(a, 0)?, &vec3(a, 1)?, &vec3(a, 2)?))),
        "h:rays.sightHits" => |a| yes(rays::sight_hits(&faces(a, 0)?, &vec3(a, 1)?, &vec3(a, 2)?)),
        "h:rays.faceListMin" => |a| Ok(vec(&rays::face_list_min(&faces(a, 0)?))),
        "h:rays.faceListExtents" => |a| Ok(or_null(rays::face_list_extents(&faces(a, 0)?).as_ref(), bounds)),

        "h:ray-index.buildRayIndex" => |a| {
            let x = ray_index::build_ray_index(f64s(a, 0)?, i32s(a, 1)?);
            Ok(object([("tris", Value::F64s(x.tris.into())), ("owner", Value::I32s(x.owner.into())), ("nodes", Value::F64s(x.nodes.into())), ("links", Value::I32s(x.links.into()))]))
        },
        "h:ray-index.firstHits" => |a| hits(a, 3, |a, owner, place| {
            ray_index::first_hits(&index_of(at(a, 0))?, f64s(a, 1)?, f64s(a, 2)?, owner, place);
            Ok(())
        }),
        "h:ray-index.firstHitsPlain" => |a| hits(a, 4, |a, owner, place| {
            ray_index::first_hits_plain(f64s(a, 0)?, i32s(a, 1)?, f64s(a, 2)?, f64s(a, 3)?, owner, place);
            Ok(())
        }),
        "h:ray-index.ownersAlong" => |a| Ok(each_of(&ray_index::owners_along(f64s(a, 0)?, i32s(a, 1)?, &vec3(a, 2)?, &vec3(a, 3)?), |o| view::num(*o))),

        "h:coplanar.COPLANAR_GAP_FT" => |_| n(coplanar::COPLANAR_GAP_FT),
        "h:coplanar.COPLANAR_COS" => |_| n(coplanar::coplanar_cos()),
        "h:coplanar.COPLANAR_MIN_AREA_FT2" => |_| n(coplanar::COPLANAR_MIN_AREA_FT2),
        "h:coplanar.coplanarPairs" => |a| {
            let current = option(a, 1, "states", word)?.is_some_and(|s| s == "current");
            let opts = CoplanarPairsOpts { parts: None, gap_ft: option(a, 1, "gapFt", float)?, min_gap_ft: option(a, 1, "minGapFt", float)?, current };
            Ok(each_of(&coplanar::coplanar_pairs(&design(a, 0)?, &opts), |p| {
                object([("a", face_ref(&p.a)), ("b", face_ref(&p.b)), ("area", view::num(p.area)), ("gap", view::num(p.gap)), ("at", vec(&p.at)), ("seen", text(p.seen.name()))])
            }))
        },
    );
}
