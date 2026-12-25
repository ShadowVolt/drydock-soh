// SPDX-License-Identifier: MIT
//! The core's types from the plain values a caller has them as: the reverse of format/view.rs. A value that a Rust type
//! can't hold (an id past 65,535) is an ArgError; what a caller may be told in the core's own words is refused before, by
//! api/plain.rs. Faces are the exception: every way in goes through `mesh`, so it refuses in words, by the face's number,
//! what a mesh can't hold. A part or a design given whole passes `check_part` as well where it is written or kept (`Ask::ToKeep`),
//! so nothing is saved that can't be read again. What only looks at one doesn't ask: hosts hand it parts made for the look.

use crate::format::binary::{Bytes, QColor, QStr, Reader};
use crate::format::design::{Design, DesignHead, DesignType};
use crate::format::geometry::{self, EDGE_SIZE};
use crate::format::header::{self, Header, Slot, Stored};
use crate::format::parts::{self, Part, PartBody, PartHeader, PartId, PartKind, PartList, StateBody, StateMesh};
use crate::js::json::Map;
use crate::js::jsnum::to_js_string;
use crate::mesh::{Groups, Mesh, MeshBuilder};
use crate::rev::Rev;
use crate::wire::{SohError, Value};
use std::sync::{Arc, OnceLock};

pub type Res<T> = Result<T, SohError>;

pub fn wrong<T>(what: &str) -> Res<T> {
    Err(SohError::arg(format!("not {what}")))
}

// ------------------------------------------------------------------ from plain values

pub fn at(a: &[Value], i: usize) -> &Value {
    a.get(i).unwrap_or(&Value::Undef)
}
pub fn map(v: &Value) -> Res<&Map> {
    if let Value::Obj(m) = v { Ok(m) } else { wrong("an object") }
}
pub fn field<'a>(m: &'a Map, k: &str) -> &'a Value {
    m.get(k).unwrap_or(&Value::Undef)
}
pub fn float(v: &Value) -> Res<f64> {
    if let Value::Num(x) = v { Ok(*x) } else { wrong("a number") }
}
/// A whole number the type holds.
pub fn int<T: TryFrom<i64>>(v: &Value) -> Res<T> {
    let x = float(v)?;
    match T::try_from(x as i64) {
        Ok(n) if x.fract() == 0.0 => Ok(n),
        _ => wrong("a whole number in range"),
    }
}
pub fn opt<'a, T>(v: &'a Value, f: impl FnOnce(&'a Value) -> Res<T>) -> Res<Option<T>> {
    if matches!(v, Value::Null | Value::Undef) { Ok(None) } else { f(v).map(Some) }
}
pub fn raw(v: &Value) -> Res<&[u8]> {
    if let Value::Bytes(b) = v { Ok(b) } else { wrong("a Uint8Array") }
}
pub fn kept(v: &Value) -> Res<Bytes> {
    raw(v).map(Bytes::from)
}
pub fn list(v: &Value) -> Res<&[Value]> {
    if let Value::List(l) = v { Ok(l) } else { wrong("a list") }
}
pub fn each<T>(v: &Value, f: impl FnMut(&Value) -> Res<T>) -> Res<Vec<T>> {
    list(v)?.iter().map(f).collect()
}
pub fn flag(v: &Value) -> Res<bool> {
    if let Value::Bool(b) = v { Ok(*b) } else { wrong("true or false") }
}
pub fn units(v: &Value) -> Res<QStr> {
    match v {
        Value::Str(s) => Ok(s.encode_utf16().collect()),
        Value::Wtf16(u) => Ok(u.clone()),
        _ => wrong("a string"),
    }
}
pub fn word(v: &Value) -> Res<&str> {
    if let Value::Str(s) = v { Ok(s) } else { wrong("a string") }
}
pub fn floats<const N: usize>(v: &Value) -> Res<[f64; N]> {
    each(v, float)?.try_into().or_else(|_| wrong("as many numbers"))
}

pub fn qcolor(v: &Value) -> Res<QColor> {
    let m = map(v)?;
    let c = |k: &str| int::<u16>(field(m, k));
    Ok(QColor { spec: int(field(m, "spec"))?, a: c("a")?, r: c("r")?, g: c("g")?, b: c("b")?, pad: c("pad")? })
}

fn stored(v: &Value) -> Res<Option<Stored>> {
    opt(v, |v| raw(v).map(Stored::new))
}
pub fn slot(v: &Value) -> Res<Slot> {
    let m = map(v)?;
    Ok(Slot { tex_lib_id: int(field(m, "texLibId"))?, image: stored(field(m, "image"))?, name: opt(field(m, "imageName"), units)? })
}
pub fn header_of(v: &Value) -> Res<Header> {
    let m = map(v)?;
    Ok(Header {
        ver_state: int(field(m, "verState"))?,
        extra64: opt(field(m, "extra64"), |v| if let Value::Big(x) = v { Ok(*x) } else { wrong("a bigint") })?,
        slots: each(field(m, "palette"), slot)?.try_into().or_else(|_| wrong("15 slots"))?,
        thumb: stored(field(m, "thumbnail"))?,
        description: opt(field(m, "description"), units)?,
        positions: kept(field(m, "positions"))?,
        memo: OnceLock::new(),
    })
}

/// The triangles of a caller's face that count, and its type: refused where MeshBuilder::face would stop at it. As the port
/// takes them, those past the one of a triangle and the two of a quad are in no file, and go.
fn face_shape(i: usize, m: &Map) -> Res<(u8, &[Value])> {
    let no = |why: String| Err(SohError::new(format!("face {i} {why}")));
    let kind = match field(m, "type") {
        Value::Num(x) if [1.0, 2.0, 3.0].contains(x) => *x as u8,
        Value::Num(x) => return no(format!("has the type {}, and a face's type is 1 (a triangle), 2 (a quad) or 3 (a polygon)", to_js_string(*x))),
        _ => return no("has no type: 1 (a triangle), 2 (a quad) or 3 (a polygon)".to_owned()),
    };
    let given = list(field(m, "tris"))?;
    let tris = match (kind, given.len()) {
        (1, 0) => return no("is a triangle and needs exactly 1 triangle, not 0".to_owned()),
        (2, n @ 0..2) => return no(format!("is a quad and needs exactly 2 triangles, not {n}")),
        (3, _) => given,
        _ => &given[..usize::from(kind)],
    };
    for (j, t) in tris.iter().enumerate() {
        let n = list(t)?.len();
        if n != 3 {
            return no(format!("has a triangle (number {j} of its tris) with {n} corners, and a triangle has 3"));
        }
    }
    for (k, e) in list(field(m, "edges"))?.iter().enumerate() {
        let n = raw(e)?.len();
        if n != EDGE_SIZE {
            return no(format!("has an edge (number {k} of its edges) of {n} bytes, and an edge has {EDGE_SIZE}"));
        }
    }
    Ok((kind, tris))
}

pub fn mesh(v: &Value) -> Res<Arc<Mesh>> {
    let faces = list(v)?;
    let mut b = MeshBuilder::new(0, faces.len());
    let mut groups: Vec<Option<u32>> = Vec::with_capacity(faces.len());
    for (i, f) in faces.iter().enumerate() {
        let m = map(f)?;
        let (kind, tris) = face_shape(i, m)?;
        for t in tris {
            for c in list(t)? {
                let c = map(c)?;
                b.corner(floats(field(c, "pos"))?, floats(field(c, "normal"))?, floats(field(c, "uv"))?, raw(field(c, "extra"))?);
            }
        }
        let edges = each(field(m, "edges"), |e| raw(e)?.try_into().or_else(|_| wrong("an edge")))?;
        b.face(kind, raw(field(m, "attr"))?, &edges, None);
        groups.push(opt(field(m, "group"), int)?);
    }
    let mut c = b.columns();
    c.groups = Groups::by_name(groups);
    Ok(c.finish(None))
}

pub fn part_header(v: &Value) -> Res<PartHeader> {
    let m = map(v)?;
    let Value::Big(steam_id) = field(m, "steamId") else { return wrong("a bigint") };
    Ok(PartHeader {
        bits: int(field(m, "bits"))?,
        version: int(field(m, "version"))?,
        long_bits: flag(field(m, "longBits"))?,
        arch_id: int(field(m, "archId"))?,
        steam_id: *steam_id,
        arch_name: opt(field(m, "archName"), units)?,
        group: opt(field(m, "group"), units)?,
    })
}

pub fn state_body(b: &[u8]) -> Res<StateBody> {
    let mut r = Reader::new(b);
    let (current, meshes) = parts::read_states(&mut r, |r, state| Ok(StateMesh { state, mesh: geometry::read_face_list(r)? }))?;
    Ok(StateBody { current, meshes, rest: b[r.pos..].into(), memo: OnceLock::new() })
}

pub fn part(v: &Value) -> Res<Part> {
    let m = map(v)?;
    let faces = || {
        // By its part, which a design's caller needs to find the face.
        let whose = |ty: u8, id: u16| format!("part {id} ({}, type {ty})", parts::part_type_name(ty));
        mesh(field(m, "faces")).map_err(|e| match (e.kind, int(field(m, "type")), int(field(m, "id"))) {
            ("SohError", Ok(ty), Ok(id)) => SohError { message: format!("{}: {}", whose(ty, id), e.message), ..e },
            _ => e,
        })
    };
    let suffix = || kept(field(m, "suffix"));
    let body = match word(field(m, "kind"))? {
        "list" => PartBody::List { mesh: faces()?, suffix: suffix()? },
        "quad" => PartBody::Quad { mesh: faces()?, suffix: suffix()? },
        "state" => {
            let b = raw(field(m, "body"))?;
            // In the words of decode_door and its like, which would have met the fault: a body whose meshes end early.
            let (id, ty) = (int::<u16>(field(m, "id"))?, int::<u8>(field(m, "type"))?);
            PartBody::State(Arc::new(state_body(b).map_err(|e| SohError { message: format!("part {id} ({}, type {ty}): {}", parts::part_type_name(ty), e.message), ..e })?))
        }
        _ => PartBody::Path(kept(field(m, "body"))?),
    };
    Ok(Part {
        rev: Rev::mint(),
        id: PartId(int(field(m, "id"))?),
        ty: int(field(m, "type"))?,
        stored_ty: opt(field(m, "storedType"), int)?,
        read_version: opt(field(m, "readVersion"), int)?,
        header: part_header(field(m, "header"))?,
        body,
        memo: OnceLock::new(),
    })
}
pub fn part_list(v: &Value) -> Res<PartList> {
    Ok(PartList::new(each(v, |p| part(p).map(Arc::new))?.into()))
}

/// Refuses a part that a caller gives whole and that a file couldn't hold: of another kind than its type's, a quad part
/// without its one quad, faces that aren't faces, or bytes that don't read back as what they say they are.
pub fn check_part(v: &Value) -> Res<()> {
    let m = map(v)?;
    let (id, ty) = (int::<u16>(field(m, "id"))?, int::<u8>(field(m, "type"))?);
    let said = |why: &str| SohError::new(format!("part {id} ({}, type {ty}): {why}", parts::part_type_name(ty)));
    let Some(own) = parts::part_kind_of(ty) else { return Err(said("there is no such type of part")) };
    let kind = word(field(m, "kind"))?;
    if kind != own.name() {
        return Err(said(&format!("a part of this type is of the kind '{}', not '{kind}'", own.name())));
    }
    if matches!(own, PartKind::List | PartKind::Quad) {
        let faces = list(field(m, "faces"))?;
        if own == PartKind::Quad && !matches!(faces, [Value::Obj(f)] if *field(f, "type") == Value::Num(2.0)) {
            return Err(said("needs exactly one quad face"));
        }
        for (i, f) in faces.iter().enumerate() {
            check_face(i, map(f)?).map_err(|e| if e.kind == "SohError" { said(&e.message) } else { e })?;
        }
    }
    let version = int(field(map(field(m, "header"))?, "version"))?;
    let bytes = raw(field(m, if matches!(own, PartKind::List | PartKind::Quad) { "suffix" } else { "body" }))?;
    let read = if own == PartKind::State { state_body(bytes).and_then(|s| parts::check_fields(ty, version, &s.rest)) } else { parts::check_fields(ty, version, bytes) };
    read.map_err(|e| said(&e.message))
}

/// A face, and that its blocks of bytes are as long as the first byte of each says.
fn check_face(i: usize, m: &Map) -> Res<()> {
    let fits = |b: &[u8], len: &[u8; 256]| b.first().is_none_or(|has| b.len() == usize::from(len[usize::from(*has)]));
    if !fits(raw(field(m, "attr"))?, &geometry::ATTR_LEN) {
        return Err(SohError::new(format!("face {i} has attribute bytes that aren't as long as their first byte says")));
    }
    for c in face_shape(i, m)?.1.iter().map(list).collect::<Res<Vec<_>>>()?.into_iter().flatten() {
        if !fits(raw(field(map(c)?, "extra"))?, &geometry::TRAILER_LEN) {
            return Err(SohError::new(format!("face {i} has a corner whose extra bytes aren't as long as their first byte says")));
        }
    }
    Ok(())
}

/// `check_part` for every part of a design given whole. One by its handle was read when it was made.
pub fn check_parts(design: &Value) -> Res<()> {
    let Value::Obj(m) = design else { return Ok(()) };
    list(field(m, "parts"))?.iter().try_for_each(check_part)
}

/// A design: by its handle, or whole.
pub fn design_of(v: &Value) -> Res<Arc<Design>> {
    if let Value::Handle(_) = v {
        return crate::handles::design(v);
    }
    let m = map(v)?;
    let head = DesignHead {
        design_type: if int::<u8>(field(m, "designType"))? == 1 { DesignType::Spacecraft } else { DesignType::Building },
        type_version: int(field(m, "typeVersion"))?,
        id: int(field(m, "id"))?,
        arch_id: int(field(m, "archId"))?,
        name: opt(field(m, "name"), units)?,
        arch_name: opt(field(m, "archName"), units)?,
        header: Arc::new(header::decode_header(raw(field(m, "headRest"))?)?),
        pre: kept(field(m, "pre"))?,
        tail: kept(field(m, "tail"))?,
    };
    Ok(Design::made(head, part_list(field(m, "parts"))?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::ops::call::call;
    use crate::format::build::{box_faces, make_mesh_part};
    use crate::format::new_design::new_design;
    use crate::format::view;

    fn said<T>(r: Res<T>) -> String {
        r.err().map_or("taken".to_owned(), |e| format!("{}: {}", e.kind, e.message))
    }
    fn with(v: &Value, k: &str, x: Value) -> Value {
        let mut m = map(v).unwrap().clone();
        m.insert(k.to_owned(), x);
        Value::Obj(m)
    }
    fn a_box() -> Vec<Value> {
        list(&view::faces(&box_faces(&[0.0; 3], &[4.0; 3]))).unwrap().to_vec()
    }
    /// Faces of a box with something done to face 3.
    fn spoilt(f: impl Fn(&Value) -> Value) -> Value {
        let mut l = a_box();
        l[3] = f(&l[3]);
        Value::List(l)
    }
    fn tris(f: &Value) -> Vec<Value> {
        list(field(map(f).unwrap(), "tris")).unwrap().to_vec()
    }
    fn half(f: &Value) -> Value {
        with(f, "tris", Value::List(tris(f)[..1].to_vec()))
    }

    #[test]
    fn what_no_mesh_holds_is_refused_by_the_faces_number() {
        let cases = [
            (spoilt(half), "face 3 is a quad and needs exactly 2 triangles, not 1"),
            (spoilt(|f| with(&with(f, "type", Value::Num(1.0)), "tris", Value::List(vec![]))), "face 3 is a triangle and needs exactly 1 triangle, not 0"),
            (spoilt(|f| with(f, "type", Value::Num(0.0))), "face 3 has the type 0, and"),
            (spoilt(|f| with(f, "type", Value::Num(4.0))), "face 3 has the type 4, and"),
            (spoilt(|f| with(f, "type", Value::Num(1.5))), "face 3 has the type 1.5, and"),
            (spoilt(|f| with(f, "type", Value::Undef)), "face 3 has no type"),
            (spoilt(|f| with(f, "tris", Value::List(tris(f).iter().map(|t| Value::List(list(t).unwrap()[..2].to_vec())).collect()))), "face 3 has a triangle (number 0 of its tris) with 2 corners"),
            (spoilt(|f| with(f, "edges", Value::List(vec![Value::Bytes([0; 47].into())]))), "face 3 has an edge (number 0 of its edges) of 47 bytes"),
        ];
        for (faces, why) in cases {
            let r = said(mesh(&faces));
            assert!(r.starts_with(&format!("SohError: {why}")), "{r}");
        }
        // The triangles past those a type has still go.
        let three = spoilt(|f| with(f, "tris", Value::List([tris(f), tris(f)].concat())));
        assert_eq!(mesh(&three).unwrap().corners_len(), 36);
    }

    #[test]
    fn every_function_of_faces_refuses_half_a_quad() {
        let (bad, good) = (spoilt(half), Value::List(a_box()));
        let o = || Value::Obj(Map::new());
        let nums = |l: &[f64]| view::nums(l);
        let plane = || view::object([("axis", view::text("x")), ("at", view::num(2.0)), ("keep", view::text("positive"))]);
        let region = || view::object([("faces", nums(&[0.0]))]);
        let cut = || view::object([("point", nums(&[2.0, 2.0, 2.0])), ("normal", nums(&[1.0, 0.0, 0.0]))]);
        let part = |faces: &Value| view::object([("id", view::num(7)), ("faces", faces.clone())]);
        let identity = || nums(&crate::model::mat4::identity());
        let calls: Vec<(&str, Vec<Value>)> = vec![
            ("transformFaces", vec![bad.clone(), identity()]),
            ("isMirrored", vec![bad.clone(), plane()]),
            ("livePlaneFor", vec![bad.clone(), view::text("x")]),
            ("mirror", vec![bad.clone(), view::text("x")]),
            ("array", vec![bad.clone(), view::num(2), nums(&[9.0, 0.0, 0.0])]),
            ("reverseFacing", vec![bad.clone()]),
            ("sliceFaces", vec![bad.clone(), cut(), o()]),
            ("booleanFaces", vec![bad.clone(), good.clone(), view::text("union")]),
            ("booleanFaces", vec![good.clone(), bad.clone(), view::text("union")]),
            ("mergeFlatFaces", vec![bad.clone()]),
            ("loopCutFaces", vec![bad.clone(), view::object([("near", nums(&[2.0, 0.0, 0.0]))]), o()]),
            ("meshTopology", vec![bad.clone()]),
            ("edgeLoop", vec![bad.clone(), view::object([("near", nums(&[2.0, 0.0, 0.0]))])]),
            ("faceLoop", vec![bad.clone(), view::object([("near", nums(&[2.0, 0.0, 0.0]))])]),
            ("staleNormalCorners", vec![bad.clone()]),
            ("pushPullFaces", vec![bad.clone(), nums(&[0.0]), view::object([("distance", view::num(1))])]),
            ("insetFaces", vec![bad.clone(), nums(&[0.0]), view::object([("width", view::num(0.5))])]),
            ("subdivideFaces", vec![bad.clone(), o()]),
            ("bevelFaces", vec![bad.clone(), view::object([("edges", Value::List(vec![]))]), view::object([("width", view::num(0.5))])]),
            ("deformFaces", vec![bad.clone(), view::object([("taper", view::object([("scale", view::num(0.5))]))]), view::object([("axis", view::text("x")), ("from", view::num(0)), ("to", view::num(4))])]),
            ("decimateFaces", vec![bad.clone(), view::object([("target", view::object([("ratio", view::num(0.5))]))])]),
            ("shellFaces", vec![bad.clone(), view::object([("thickness", view::num(0.5))])]),
            ("symmetrizeFaces", vec![bad.clone(), o()]),
            ("loosePieces", vec![bad.clone()]),
            ("leafFrame", vec![bad.clone()]),
            ("isInsideFaces", vec![bad.clone(), nums(&[1.0; 3])]),
            ("openEdges", vec![bad.clone()]),
            ("nonPlanarFaces", vec![bad.clone()]),
            ("facesOfElements", vec![part(&bad), region()]),
        ];
        let refused = |r: &str| r.starts_with("SohError: ") && r.contains("face 3 is a quad and needs exactly 2 triangles, not 1");
        let others: Vec<String> = calls.into_iter().map(|(f, args)| (f, said(call(f, args)))).filter(|(_, r)| !refused(r)).map(|(f, r)| format!("{f}: {r}")).collect();
        assert!(others.is_empty(), "{others:#?}");
    }

    #[test]
    fn a_part_given_whole_that_no_file_holds_is_refused() {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let hull = make_mesh_part(PartId(5), box_faces(&[0.0; 3], &[4.0; 3]), &crate::model::testing::made(1, 1, &[]).header);
        let console = crate::model::testing::made(6, 58, &[]);
        let d = view::whole_design(&d.with_parts(d.parts.after(vec![Arc::new(hull), console].into()))).unwrap();
        let save = |place: usize, f: &dyn Fn(&Value) -> Value| {
            let mut parts = list(field(map(&d).unwrap(), "parts")).unwrap().to_vec();
            parts[place] = f(&parts[place]);
            said(call("saveDesign", vec![with(&d, "parts", Value::List(parts))]))
        };
        let faces = |p: &Value| list(field(map(p).unwrap(), "faces")).unwrap().to_vec();
        assert_eq!(save(0, &|p| p.clone()), "taken");
        let cases: Vec<(usize, Box<dyn Fn(&Value) -> Value>, &str)> = vec![
            (0, Box::new(|p| with(p, "faces", spoilt(half))), "type 1): face 3 is a quad and needs exactly 2 triangles, not 1"),
            (0, Box::new(|p| with(p, "faces", spoilt(|f| with(f, "attr", Value::Bytes([1].into()))))), "type 1): face 3 has attribute bytes that aren't as long as their first byte says"),
            (0, Box::new(|p| with(p, "suffix", Value::Bytes([0].into()))), "type 1): it has bytes past its last field"),
            (0, Box::new(|p| with(p, "kind", view::text("quad"))), "type 1): a part of this type is of the kind 'list', not 'quad'"),
            (1, Box::new(|p| with(p, "faces", Value::List(vec![]))), "type 58): needs exactly one quad face"),
            (1, Box::new(move |p| with(p, "faces", Value::List([faces(p), faces(p)].concat()))), "type 58): needs exactly one quad face"),
        ];
        for (place, f, why) in cases {
            let r = save(place, &*f);
            assert!(r.starts_with("SohError: saveDesign: part ") && r.contains(why), "{r}");
        }
    }
}
