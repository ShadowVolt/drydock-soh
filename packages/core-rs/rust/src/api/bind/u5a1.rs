// SPDX-License-Identifier: MIT
//! Unit 5A-1's bindings (see harness.rs): charts, their layouts and the solvers. The faces of one argument are one mesh
//! here, as a part's are; a chart's item has its geometry, outline and keys as the oracle gives them.

use super::Bindings;
use super::format::{at, each, field, int, list, map, mesh, opt, raw, wrong, Res};
use crate::api::plain_out::{arg, plain, Plain};
use super::num as number;
use crate::format::view::{num, object, or_null, text};
use crate::given::{MeshFace, OrAuto};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::ops::Ops;
use crate::texture::charts::{self, ChartFace, Edge, FaceGeom, LayoutChartsGiven, Neighbor};
use crate::texture::cut_open::CutFault;
use crate::texture::lscm::{self, FlatMesh};
use crate::texture::mesh2d::{self, Constraint, Local, LocalTriT, Quality, Row, Term, Weld};
use crate::texture::{seams, strips, symmetry, tjoin, unfold, wrap};
use crate::vec3::{Vec2, Vec3};
use crate::wire::Value;
use std::rc::Rc;
use std::sync::Arc;

plain! {
    FaceGeom { area, normal, centroid }
    Edge { key, a, b }
    Local { x1, x2, y2, area, n }
    Quality { mean, max, mirrored }
    Weld { ids, pos }
    Row { of, want, w }
    tjoin::TJoinEnds { i, j }
    tjoin::TJoin { i, j, ei, ej, ends, length, a, b, flush, third }
    wrap::WrapOptions { tile_ft, crease_deg, axis[?], seam[?], repeats[?], even_density[?], keep_shape[?] }
    strips::StripsResultLeft { face, why }
    seams::SeamA { part, face }
    seams::SeamB { part, face }
    seams::Seam { a, b, slot, ends, offset, scale, angle_deg }
}

/// An unknown and its weight.
impl Plain for (usize, f64) {
    fn out(&self) -> Value {
        Value::List(vec![self.0.out(), self.1.out()])
    }
    fn read(v: &Value) -> Res<Self> {
        match list(v)? {
            [k, w] => Ok((int(k)?, f64::read(w)?)),
            _ => wrong("an unknown and its weight"),
        }
    }
}
impl Plain for Constraint {
    fn out(&self) -> Value {
        object([("c", self.c.out()), ("of", self.of.out()), ("d", self.d.out()), ("off", self.off.out())])
    }
    fn read(v: &Value) -> Res<Self> {
        let m = map(v)?;
        Ok(Constraint { c: int(field(m, "c"))?, of: Plain::read(field(m, "of"))?, d: Plain::read(field(m, "d"))?, off: Option::read(field(m, "off"))?.unwrap_or(0.0) })
    }
}
/// `j` below 0 is none.
fn term(v: &Value) -> Res<Term> {
    let m = map(v)?;
    let j: i32 = int(field(m, "j"))?;
    Ok(Term { i: int(field(m, "i"))?, j: usize::try_from(j).ok(), w: Plain::read(field(m, "w"))?, want: Plain::read(field(m, "want"))? })
}
/// A Map by numbers.
pub(super) fn numbered<K: Plain + Eq + std::hash::Hash + Clone, V>(m: &JsMap<K, V>, f: impl Fn(&V) -> Value) -> Value {
    Value::Map(m.iter().map(|(k, v)| (k.out(), f(v))).collect())
}
pub(super) fn by_number<K: Plain + Eq + std::hash::Hash + Clone, V: Plain>(v: &Value) -> Res<JsMap<K, V>> {
    let Value::Map(l) = v else { return wrong("a map") };
    l.iter().map(|(k, v)| Ok((K::read(k)?, V::read(v)?))).collect()
}

// ------------------------------------------------------------------ faces and items

/// One face, as a mesh of it alone.
pub(super) fn one(v: &Value) -> Res<Arc<Mesh>> {
    mesh(&Value::List(vec![v.clone()]))
}
/// The faces of `[{ face }]`, in one mesh.
pub(super) fn faces_in(v: &Value) -> Res<Vec<MeshFace>> {
    let faces = each(v, |x| Ok(field(map(x)?, "face").clone()))?;
    let m = mesh(&Value::List(faces))?;
    Ok((0..m.faces() as u32).map(|face| MeshFace { mesh: m.clone(), face }).collect())
}
fn given(a: &[Value]) -> Res<Vec<LayoutChartsGiven>> {
    Ok(faces_in(at(a, 0))?.into_iter().map(|face| LayoutChartsGiven { face }).collect())
}
fn items(v: &Value) -> Res<Vec<ChartFace>> {
    list(v)?
        .iter()
        .zip(faces_in(v)?)
        .map(|(x, face)| {
            let m = map(x)?;
            Ok(ChartFace { face, g: Plain::read(field(m, "g"))?, edges: Plain::read(field(m, "edges"))?, keys: Plain::read(field(m, "keys"))?, size: Plain::read(field(m, "size"))? })
        })
        .collect()
}
/// A neighbor across a shared edge.
fn neighbor(v: &Value) -> Res<Neighbor> {
    let m = map(v)?;
    Ok(Neighbor { j: int(field(m, "j"))?, e: Rc::new(Plain::read(field(m, "e"))?) })
}

// ------------------------------------------------------------------ an island

pub(super) fn flat_mesh(v: &Value) -> Res<FlatMesh> {
    let m = map(v)?;
    match (field(m, "pos"), field(m, "tris")) {
        (Value::F64s(pos), Value::U32s(tris)) => Ok(FlatMesh { pos: pos.to_vec(), tris: tris.to_vec() }),
        _ => wrong("a flat mesh"),
    }
}
fn doubles(v: &Value) -> Res<&[f64]> {
    if let Value::F64s(x) = v { Ok(x) } else { wrong("a Float64Array") }
}
fn doubles_out(x: Vec<f64>) -> Value {
    Value::F64s(x.into())
}
fn island(a: &[Value]) -> Res<Value> {
    let cut = arg::<Option<JsSet<String>>>(a, 1)?;
    let r = lscm::mesh_of_island(&mesh(at(a, 0))?, cut.as_ref());
    let flat = object([("pos", doubles_out(r.mesh.pos)), ("tris", Value::U32s(r.mesh.tris.into()))]);
    Ok(object([("mesh", flat), ("corner", r.corner.out())]))
}
/// The edges to cut a closed piece open along, or why it can't be.
fn cut_open(a: &[Value]) -> Res<Value> {
    let (m, cut) = (mesh(at(a, 0))?, arg::<JsSet<String>>(a, 1)?);
    let pinned = arg::<Vec<String>>(a, 2)?.into_iter().collect();
    let all: Vec<u32> = (0..m.faces()).collect();
    Ok(match crate::texture::cut_open::cut_open(&m, &all, &lscm::mesh_of_island(&m, Some(&cut)), &cut, &pinned) {
        Ok(more) => more.out(),
        Err(why) => text(match why {
            CutFault::Shape => "shape",
            CutFault::Pins => "pins",
        }),
    })
}
fn rest_of(a: &[Value]) -> Res<Value> {
    let over = opt(at(a, 4), raw)?;
    let r = lscm::rest_of(&flat_mesh(at(a, 0))?, doubles(at(a, 1))?, &arg(a, 2)?, &arg(a, 3)?, over, arg(a, 5)?);
    Ok(or_null(r, |r| object([("frame", r.frame.out()), ("off", r.off.out())])))
}

// ------------------------------------------------------------------ layouts

fn layout_charts(a: &[Value]) -> Res<Value> {
    let r = charts::layout_charts(&given(a)?, number(a, 1)?, number(a, 2)?, arg(a, 3)?);
    Ok(object([("layout", numbered(&r.layout, Plain::out)), ("charts", r.charts.out()), ("seams", r.seams.out())]))
}
fn layout_wrapped(a: &[Value]) -> Res<Value> {
    Ok(match charts::layout_wrapped(&given(a)?, &arg(a, 1)?, arg(a, 2)?) {
        Err(why) => text(why),
        Ok(r) => object([
            ("layout", numbered(&r.layout, Plain::out)),
            ("charts", r.charts.out()),
            ("seams", r.seams.out()),
            ("notes", r.notes.out()),
            ("gentleFt", r.gentle_ft.out()),
        ]),
    })
}
fn layout_wrap(a: &[Value]) -> Res<Value> {
    let nb = each(at(a, 1), |l| each(l, neighbor))?;
    Ok(match wrap::layout_wrap(&items(at(a, 0))?, &nb, &arg::<Vec<Vec3>>(a, 2)?, &arg(a, 3)?) {
        Err(why) => text(why),
        Ok(r) => object([
            ("layout", numbered(&r.layout, Plain::out)),
            ("charts", r.charts.out()),
            ("flat", r.flat.out()),
            ("seams", r.seams.out()),
            ("notes", r.notes.out()),
            ("axis", r.axis.out()),
        ]),
    })
}
fn unfold_chart(a: &[Value]) -> Res<Value> {
    let none = Value::Obj(crate::js::json::Map::new());
    let m = map(if let Value::Undef = at(a, 4) { &none } else { at(a, 4) })?;
    let cut = Option::<JsSet<String>>::read(field(m, "cut"))?;
    let o = unfold::UnfoldChartO { cut: cut.as_ref(), exact_only: Option::read(field(m, "exactOnly"))?.unwrap_or(false), within: Plain::read(field(m, "within"))? };
    let r = unfold::unfold_chart(&items(at(a, 0))?, &arg::<Vec<usize>>(a, 1)?, &[arg(a, 2)?, arg(a, 3)?], &o);
    Ok(or_null(r, |r| object([("uvs", numbered(&r.uvs, Plain::out)), ("q", r.q.out())])))
}
/// `inward` takes an item's face and keys alone.
fn inward(a: &[Value]) -> Res<Value> {
    let m = map(at(a, 0))?;
    let face = MeshFace { mesh: one(field(m, "face"))?, face: 0 };
    let it = ChartFace { face, g: FaceGeom { area: 0.0, normal: [0.0; 3], centroid: [0.0; 3] }, edges: vec![], keys: Plain::read(field(m, "keys"))?, size: 0.0 };
    Ok(tjoin::inward(&it, &arg(a, 1)?).out())
}
fn divide(a: &[Value]) -> Res<Value> {
    let strips = match at(a, 3) {
        Value::Str(s) if s == "auto" => OrAuto::Auto,
        v => OrAuto::Is(f64::read(v)?),
    };
    let r = strips::divide_lengthwise(&mesh(at(a, 0))?, &arg::<Vec<u32>>(a, 1)?, &arg(a, 2)?, strips, None)?;
    Ok(object([("faces", r.faces.out()), ("split", numbered(&r.split, Plain::out)), ("fitted", r.fitted.out()), ("left", r.left.out())]))
}
fn corners(v: &Value) -> Res<Vec<LocalTriT>> {
    each(v, |c| Ok(LocalTriT { pos: Plain::read(field(map(c)?, "pos"))? }))
}
fn solved(x: Option<Vec<f64>>) -> Value {
    or_null(x, doubles_out)
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:charts.FLAT_MEAN_STRETCH" => |_| Ok(num(charts::FLAT_MEAN_STRETCH)),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:charts.ZERO_AREA_SQFT" => |_| Ok(num(charts::ZERO_AREA_SQFT)),
        "h:charts.FLAT_MAX_STRETCH" => |_| Ok(num(charts::FLAT_MAX_STRETCH)),
        "h:charts.faceGeom" => |a| Ok(charts::face_geom((&*one(at(a, 0))?, 0)).out()),
        "h:charts.degenerate" => |a| Ok(charts::degenerate((&*one(at(a, 0))?, 0), &arg(a, 1)?).out()),
        "h:charts.posKey" => |a| Ok(charts::pos_key(&arg(a, 0)?).out()),
        "h:charts.faceEdges" => |a| Ok(charts::face_edges((&*one(at(a, 0))?, 0), arg::<Option<Vec<Vec<String>>>>(a, 1)?.as_deref()).out()),
        "h:charts.layoutCharts" => |a| layout_charts(a),
        "h:charts.layoutWrapped" => |a| layout_wrapped(a),
        "h:lscm.RELAX_MAX_STEPS" => |_| Ok(lscm::RELAX_MAX_STEPS.out()),
        "h:lscm.RELAX_SETTLED" => |_| Ok(num(lscm::RELAX_SETTLED)),
        "h:lscm.RELAX_MIN_WEIGHT" => |_| Ok(num(lscm::RELAX_MIN_WEIGHT)),
        "h:lscm.localOf" => |a| Ok(lscm::local_of(&flat_mesh(at(a, 0))?, arg(a, 1)?).out()),
        "h:lscm.lscm" => |a| Ok(solved(lscm::lscm(&flat_mesh(at(a, 0))?, &by_number(at(a, 1))?, opt(at(a, 2), raw)?))),
        "h:lscm.arapRelax" => |a| Ok(doubles_out(lscm::arap_relax(&flat_mesh(at(a, 0))?, doubles(at(a, 1))?, &by_number(at(a, 2))?, opt(at(a, 3), raw)?, arg(a, 4)?, arg(a, 5)?))),
        "h:lscm.restOf" => |a| rest_of(a),
        "h:lscm.meshOfIsland" => |a| island(a),
        // For the oracle too.
        "harness.cutOpen" => |a| cut_open(a),
        "harness.laps" => |a| Ok(crate::texture::unwrap::laps(&flat_mesh(at(a, 0))?, doubles(at(a, 1))?).out()),
        "h:mesh2d.weld" => |a| Ok(mesh2d::weld(&items(at(a, 0))?, &arg::<Vec<usize>>(a, 1)?, arg::<Option<JsSet<String>>>(a, 2)?.as_ref()).out()),
        "h:mesh2d.localTri" => |a| Ok(mesh2d::local_tri(&corners(at(a, 0))?, &arg(a, 1)?).out()),
        "h:mesh2d.stretchOf" => |a| Ok(num(mesh2d::stretch_of(&arg(a, 0)?, &arg::<Vec<Vec2>>(a, 1)?))),
        "h:mesh2d.halfCots" => |a| Ok(mesh2d::half_cots(&arg(a, 0)?).out()),
        "h:mesh2d.constrain" => |a| Ok(numbered(&mesh2d::constrain(&arg::<Vec<Constraint>>(a, 1)?), Plain::out)),
        "h:mesh2d.leastSquares" => |a| Ok(solved(mesh2d::least_squares(arg(a, 0)?, each(at(a, 1), term)?, &by_number(at(a, 2))?))),
        "h:mesh2d.leastSquaresRows" => |a| Ok(solved(mesh2d::least_squares_rows(arg(a, 0)?, &arg::<Vec<Row>>(a, 1)?, &by_number(at(a, 2))?))),
        "h:unfold.unfoldChart" => |a| unfold_chart(a),
        "h:tjoin.T_OFF_LINE_FT" => |_| Ok(num(tjoin::T_OFF_LINE_FT)),
        "h:tjoin.T_MIN_FT" => |_| Ok(num(tjoin::T_MIN_FT)),
        "h:tjoin.inward" => |a| inward(a),
        "h:tjoin.tJoins" => |a| Ok(tjoin::t_joins(&items(at(a, 0))?, arg::<Option<bool>>(a, 1)?.unwrap_or(false)).out()),
        "h:symmetry.MATE_FT" => |_| Ok(num(symmetry::MATE_FT)),
        "h:wrap.GENTLE_DEG" => |_| Ok(num(wrap::GENTLE_DEG)),
        "h:wrap.NOTED_STRETCH" => |_| Ok(num(wrap::NOTED_STRETCH)),
        "h:wrap.findAxis" => |a| Ok(wrap::find_axis(&items(at(a, 0))?, &arg::<Vec<Vec3>>(a, 1)?).out()),
        "h:wrap.layoutWrap" => |a| layout_wrap(a),
        "h:strips.MAX_STRIPS" => |_| Ok(num(strips::MAX_STRIPS)),
        "h:strips.STRIP_BEND_DEG" => |_| Ok(num(strips::STRIP_BEND_DEG)),
        "h:strips.stripBend" => |a| Ok(num(strips::strip_bend(&arg(a, 0)?, arg(a, 1)?, number(a, 2)?))),
        "h:strips.divideLengthwise" => |a| divide(a),
        "h:seams.SEAM_OFFSET" => |_| Ok(num(seams::SEAM_OFFSET)),
        "h:seams.SEAM_SCALE" => |_| Ok(num(seams::SEAM_SCALE)),
        "h:seams.textureSeams" => |a| Ok(seams::texture_seams(&*arg::<Arc<crate::format::design::Design>>(a, 0)?, None).out()),
    );
}
