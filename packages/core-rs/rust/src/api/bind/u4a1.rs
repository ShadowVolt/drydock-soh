// SPDX-License-Identifier: MIT
//! Unit 4A-1's bindings (see harness.rs): the solid cut, the plane cut and the flat faces made fewer.

use super::Bindings;
use super::common::{faces, mesh_value, named, point, vec, vecs, Res};
use super::format::{at, each, field, flag, float, int, map, opt, word, wrong};
use super::hull::*;
use crate::build::hull::arrange::{self, Arranged, Piece};
use crate::build::hull::boolean::{self, BooleanMode, BooleanOptions, BooleanOptionsNewFaces, BooleanResult};
use crate::build::hull::contacts::{self, Contacts, ContactsCoplanar, ContactsPoint, ContactsSeg, ContactsSegTri, ContactsSnapped, PointKey, WedgeRelation};
use crate::build::hull::merge_flat::{self, MergeFlatOptions, MergedFlat};
use crate::build::hull::slice::{self, Plane, SliceOptions, Sliced, UnitsOfResult};
use crate::format::view::{bytes, num, object, or_null, or_undef, text};
use crate::given::Which;
use crate::js::map::JsSet;
use crate::model::args::FromValue;
use crate::model::commands::check_face_patch;
use crate::ops::Ops;
use crate::vec3::Vec3;
use crate::wire::Value;

fn which(w: Which) -> Value {
    text(if w == Which::A { "a" } else { "b" })
}
fn which_of(v: &Value) -> Res<Which> {
    match word(v)? {
        "a" => Ok(Which::A),
        "b" => Ok(Which::B),
        _ => wrong("a or b"),
    }
}
fn pair_of(v: &Value) -> Res<[u32; 2]> {
    u32s(v)?.try_into().or_else(|_| wrong("two numbers"))
}
/// A set of whole numbers.
pub(super) fn set_of(v: &Value) -> Res<JsSet<u32>> {
    if let Value::Set(l) = v { l.iter().map(int).collect() } else { wrong("a Set") }
}

// ------------------------------------------------------------------ the solid cut

fn options(v: &Value) -> Res<BooleanOptions> {
    if *v == Value::Undef {
        return Ok(BooleanOptions::default());
    }
    let m = map(v)?;
    let new_faces = opt(field(m, "newFaces"), |v| {
        Ok(match v {
            Value::Str(_) => BooleanOptionsNewFaces::Own,
            v => BooleanOptionsNewFaces::FromCut { from_cut: check_face_patch(map(field(map(v)?, "fromCut"))?, "newFaces.fromCut")? },
        })
    })?;
    Ok(BooleanOptions { new_faces, what: opt(field(m, "what"), |w| word(w).map(str::to_owned))? })
}
fn line(ids: &[u32], pos: &[Vec3]) -> [(&'static str, Value); 2] {
    [("ids", whole(ids)), ("pos", vecs(pos))]
}
fn cut(r: &BooleanResult) -> Value {
    object([
        ("faces", mesh_value(&r.faces)),
        ("origin", Value::List(r.origin.iter().map(|w| which(*w)).collect())),
        ("seams", Value::List(r.seams.iter().map(|s| object(line(&s.ids, &s.pos))).collect())),
        ("firstCutFace", or_null(r.first_cut_face, num)),
        ("repairedTJunctions", num(r.repaired_t_junctions)),
        ("movedToEdge", num(r.moved_to_edge)),
        ("flipped", num(r.flipped)),
        ("thinKept", num(r.thin_kept)),
    ])
}
fn key(k: &PointKey) -> Value {
    match k {
        PointKey::Corner { of, id } => object([("kind", text("corner")), ("of", which(*of)), ("id", num(*id))]),
        PointKey::EdgeTri { of, edge, tri } => object([("kind", text("edge-tri")), ("of", which(*of)), ("edge", whole(edge)), ("tri", num(*tri))]),
        PointKey::EdgeEdge { a, b } => object([("kind", text("edge-edge")), ("a", whole(a)), ("b", whole(b))]),
    }
}
fn key_of(v: &Value) -> Res<PointKey> {
    let m = map(v)?;
    Ok(match word(field(m, "kind"))? {
        "corner" => PointKey::Corner { of: which_of(field(m, "of"))?, id: int(field(m, "id"))? },
        "edge-tri" => PointKey::EdgeTri { of: which_of(field(m, "of"))?, edge: pair_of(field(m, "edge"))?, tri: int(field(m, "tri"))? },
        "edge-edge" => PointKey::EdgeEdge { a: pair_of(field(m, "a"))?, b: pair_of(field(m, "b"))? },
        _ => return wrong("a point's key"),
    })
}
fn met(c: &Contacts) -> Value {
    let seg = |s: &ContactsSeg| {
        let tri = object([("of", which(s.tri.of)), ("i", num(s.tri.i))]);
        object([("tri", tri), ("p", num(s.p)), ("q", num(s.q)), ("wedge", or_undef(s.wedge, |w| text(w.name())))])
    };
    object([
        ("a", hull_value(&c.a)),
        ("b", hull_value(&c.b)),
        ("points", Value::List(c.points.iter().map(|p| object([("key", key(&p.key)), ("pos", vec(&p.pos))])).collect())),
        ("segs", Value::List(c.segs.iter().map(seg).collect())),
        ("coplanar", Value::List(c.coplanar.iter().map(|x| object([("a", num(x.a)), ("b", num(x.b)), ("same", Value::Bool(x.same))])).collect())),
        ("snapped", object([("a", num(c.snapped.a)), ("b", num(c.snapped.b))])),
    ])
}
fn met_of(v: &Value) -> Res<Contacts> {
    let m = map(v)?;
    let seg = |v: &Value| {
        let m = map(v)?;
        let tri = map(field(m, "tri"))?;
        let wedge = opt(field(m, "wedge"), |w| named(w, WedgeRelation::from_name))?;
        Ok(ContactsSeg { tri: ContactsSegTri { of: which_of(field(tri, "of"))?, i: int(field(tri, "i"))? }, p: int(field(m, "p"))?, q: int(field(m, "q"))?, wedge })
    };
    let snapped = map(field(m, "snapped"))?;
    Ok(Contacts {
        a: hull_of(field(m, "a"))?,
        b: hull_of(field(m, "b"))?,
        points: each(field(m, "points"), |v| {
            let m = map(v)?;
            Ok(ContactsPoint { key: key_of(field(m, "key"))?, pos: point(field(m, "pos"))? })
        })?,
        segs: each(field(m, "segs"), seg)?,
        coplanar: each(field(m, "coplanar"), |v| {
            let m = map(v)?;
            Ok(ContactsCoplanar { a: int(field(m, "a"))?, b: int(field(m, "b"))?, same: flag(field(m, "same"))? })
        })?,
        snapped: ContactsSnapped { a: float(field(snapped, "a"))?, b: float(field(snapped, "b"))? },
    })
}
fn arranged(r: &Arranged) -> Value {
    let piece = |p: &Piece| {
        object([
            ("c", corners_value(&p.c)),
            ("attr", bytes(&p.attr)),
            ("from", which(p.from)),
            ("tri", num(p.tri)),
            ("face", num(p.face)),
            ("region", num(p.region)),
            ("on", or_null(p.on, |o| text(o.name()))),
            ("ids", whole(&p.ids)),
        ])
    };
    object([
        ("pieces", Value::List(r.pieces.iter().map(piece).collect())),
        ("untouched", Value::List(r.untouched.iter().map(|u| object([("from", which(u.from)), ("face", num(u.face)), ("region", num(u.region))])).collect())),
        ("regions", num(r.regions)),
        ("seams", Value::List(r.seams.iter().map(|s| object(line(&s.ids, &s.pos))).collect())),
        ("lines", Value::List(r.lines.iter().map(|l| object(line(&l.ids, &l.pos).into_iter().chain([("wedge", text(l.wedge.name()))]))).collect())),
    ])
}

// ------------------------------------------------------------------ the plane cut and flat faces

fn sliced(r: &Sliced) -> Value {
    object([("faces", mesh_value(&r.faces)), ("snapped", num(r.snapped)), ("cutFaces", num(r.cut_faces)), ("capFaces", num(r.cap_faces))])
}
fn slice_options(v: &Value, what: &str) -> Res<Option<SliceOptions>> {
    opt(v, |v| SliceOptions::from_value(v, what))
}
fn units(r: &UnitsOfResult) -> Value {
    let unit = |u: &slice::Unit| {
        object([("ring", whole(&u.ring)), ("corners", corners_value(&u.corners)), ("tris", whole(&u.tris)), ("attr", bytes(&u.attr)), ("face", num(u.face)), ("fixed", Value::Bool(u.fixed))])
    };
    object([("units", Value::List(r.units.iter().map(unit).collect())), ("triUnit", whole(&r.tri_unit))])
}
fn merged(r: &MergedFlat) -> Value {
    object([("faces", mesh_value(&r.faces)), ("removedPoints", num(r.removed_points))])
}
fn flat_options(v: &Value) -> Res<MergeFlatOptions> {
    Ok(if *v == Value::Undef { MergeFlatOptions::default() } else { MergeFlatOptions { max_deg: opt(field(map(v)?, "maxDeg"), float)? } })
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:boolean.booleanFaces" => |a| Ok(cut(&boolean::boolean_faces(&faces(a, 0)?, &faces(a, 1)?, named(at(a, 2), BooleanMode::from_name)?, &options(at(a, 3))?)?)),
        "h:slice.sliceFaces" => |a| {
            let what = "can't slice the faces";
            Ok(sliced(&slice::slice_faces(&faces(a, 0)?, &Plane::from_value(at(a, 1), what)?, &slice_options(at(a, 2), what)?.unwrap_or_default())?))
        },
        "h:merge-flat.mergeFlatFaces" => |a| Ok(merged(&merge_flat::merge_flat_faces(&faces(a, 0)?, &flat_options(at(a, 1))?)?)),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        "h:boolean.THIN_FLOOR_FT" => |_| Ok(num(boolean::THIN_FLOOR_FT)),
        "h:arrange.arrange" => |a| Ok(arranged(&arrange::arrange(&met_of(at(a, 0))?, what(a, 1)?)?)),
        "h:contacts.MAX_CUT_PAIRS" => |_| Ok(num(contacts::MAX_CUT_PAIRS as f64)),
        "h:contacts.contacts" => |a| Ok(met(&contacts::contacts(&faces(a, 0)?, &faces(a, 1)?, what(a, 2)?)?)),
        "h:slice.checkSliceArgs" => |a| nothing(slice::check_slice_args(at(a, 0), at(a, 1), what(a, 2)?)),
        "h:slice.unitsOf" => |a| Ok(units(&slice::units_of(&*hull(a, 0)?))),
        "h:slice.cornerAt" => |a| Ok(corner_value(&slice::corner_at(&each(at(a, 0), corner_of)?, &each(at(a, 1), point)?, &point(at(a, 2))?))),
        "h:slice.sliceAs" => |a| {
            let what = what(a, 3)?;
            Ok(sliced(&slice::slice_as(&faces(a, 0)?, &Plane::from_value(at(a, 1), what)?, slice_options(at(a, 2), what)?.as_ref(), what, word(at(a, 4))?)?))
        },
        "h:merge-flat.mergeFlatTouched" => |a| {
            let touched = opt(at(a, 2), set_of)?;
            Ok(merged(&merge_flat::merge_flat_touched(&faces(a, 0)?, &flat_options(at(a, 1))?, touched.as_ref())?))
        },
    );
}
