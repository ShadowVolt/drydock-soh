// SPDX-License-Identifier: MIT
//! The guards on what a caller gives (api/plain.ts): how much, and in which shape, with refusals that name the argument.
//! A value that reaches this module has crossed the wire already, so it is a copy and plain data: what the TypeScript
//! core refuses besides (a cycle, a getter, a class) the loader refuses. Faces and parts are read into `FaceInput` and
//! `PartInput`, which hold what a caller may give and a `Mesh` or `Part` may not (data-layout.md, section 6).

use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::json::Map;
use crate::js::jsnum::to_locale_en_us;
use crate::mesh::Hint;
use crate::model::mat4::{Mat4, Vec3};
use crate::wire::Value;

/// The most values (objects, arrays and primitives, a shared one counted each time it is used) one call may pass.
pub const MAX_VALUES: usize = 4_000_000;
/// The most bytes one call may pass: 64 MB, well over any design's file.
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
/// The deepest an argument may nest.
pub const MAX_DEPTH: usize = 64;

fn too_large(place: &str) -> SohError {
    SohError::new(format!("{place} is too large: more than {} values (a value used in several places counts each time)", to_locale_en_us(MAX_VALUES as f64, 0, 3)))
}

/// Refuses arguments with more values or bytes than a call may pass, or nested too deep; `place` names them.
pub fn check_plain(v: &Value, place: &str) -> Result<(), SohError> {
    fn walk(v: &Value, place: &dyn Fn() -> String, depth: usize, left: &mut usize, bytes: &mut usize) -> Result<(), SohError> {
        *left = left.checked_sub(1).ok_or_else(|| too_large(&place()))?;
        let entries = match v {
            Value::List(l) => l.len(),
            Value::Obj(m) => m.len(),
            Value::Bytes(b) => {
                *bytes += b.len();
                if *bytes > MAX_BYTES {
                    return Err(SohError::new(format!("{} is too large: its bytes come to more than {} MB", place(), MAX_BYTES / (1024 * 1024))));
                }
                return Ok(());
            }
            // A design by its handle is one value: what it holds was read when it was made.
            Value::Null | Value::Undef | Value::Bool(_) | Value::Num(_) | Value::Str(_) | Value::Wtf16(_) | Value::Big(_) | Value::Handle(_) => return Ok(()),
            _ => {
                let what = match v {
                    Value::Map(_) => "Map",
                    Value::Set(_) => "Set",
                    Value::F32s(_) => "Float32Array",
                    Value::F64s(_) => "Float64Array",
                    Value::U16s(_) => "Uint16Array",
                    Value::U32s(_) => "Uint32Array",
                    _ => "Int32Array",
                };
                return Err(SohError::new(format!("{} must be plain data (numbers, text, true or false, arrays and plain objects), not a {what}", place())));
            }
        };
        if depth > MAX_DEPTH {
            return Err(SohError::new(format!("{} is nested more than {MAX_DEPTH} levels deep, too deep to be plain data", place())));
        }
        if entries > *left {
            return Err(too_large(&place()));
        }
        match v {
            Value::List(l) => l.iter().enumerate().try_for_each(|(i, x)| walk(x, &|| format!("{}[{i}]", place()), depth + 1, left, bytes)),
            Value::Obj(m) => m.iter().try_for_each(|(k, x)| walk(x, &|| format!("{}.{k}", place()), depth + 1, left, bytes)),
            _ => Ok(()),
        }
    }
    walk(v, &|| place.to_owned(), 0, &mut MAX_VALUES.clone(), &mut 0)
}

// ------------------------------------------------------------------ shape checks

/// The refusal that `place` must be `what`.
pub fn must_be(place: &str, what: &str) -> SohError {
    SohError::new(format!("{place} must be {what}"))
}

/// A whole number, as JavaScript's Number.isInteger has it.
fn whole(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Num(x)) if x.is_finite() && x.fract() == 0.0 => Some(*x),
        _ => None,
    }
}

/// `N` numbers, each of which passes.
fn numbers<const N: usize>(v: Option<&Value>, good: impl Fn(f64) -> bool) -> Option<[f64; N]> {
    let Some(Value::List(l)) = v else { return None };
    let mut out = [0.0; N];
    if l.len() != N {
        return None;
    }
    for (o, x) in out.iter_mut().zip(l) {
        let Value::Num(x) = x else { return None };
        *o = Some(*x).filter(|x| good(*x))?;
    }
    Some(out)
}

pub fn point(v: &Value, place: &str) -> Result<Vec3, SohError> {
    numbers(Some(v), f64::is_finite).ok_or_else(|| must_be(place, "[x, y, z]: three finite numbers (feet)"))
}

fn part_id(v: Option<&Value>) -> Option<PartId> {
    whole(v).filter(|x| (0.0..=65535.0).contains(x)).map(|x| PartId(x as u16))
}

pub fn id(v: &Value, place: &str) -> Result<PartId, SohError> {
    part_id(Some(v)).ok_or_else(|| must_be(place, "a part id (a whole number from 0 to 65535)"))
}

pub fn ids(v: &Value, place: &str) -> Result<Vec<PartId>, SohError> {
    let Value::List(l) = v else { return Err(must_be(place, "a list of part ids, e.g. [12, 14]")) };
    l.iter().enumerate().map(|(i, x)| part_id(Some(x)).map_or_else(|| id(x, &format!("{place}[{i}]")), Ok)).collect()
}

pub fn whole_number(v: &Value, place: &str) -> Result<f64, SohError> {
    whole(Some(v)).ok_or_else(|| must_be(place, "a whole number"))
}

pub fn number(v: &Value, place: &str) -> Result<f64, SohError> {
    match v {
        Value::Num(x) if x.is_finite() => Ok(*x),
        _ => Err(must_be(place, "a finite number")),
    }
}

/// A text, one with a lone surrogate too.
pub fn is_text(v: &Value) -> bool {
    matches!(v, Value::Str(_) | Value::Wtf16(_))
}

pub fn check_text(v: &Value, place: &str) -> Result<(), SohError> {
    if is_text(v) { Ok(()) } else { Err(must_be(place, "text")) }
}

pub fn object<'a>(v: &'a Value, place: &str) -> Result<&'a Map, SohError> {
    match v {
        Value::Obj(m) => Ok(m),
        _ => Err(must_be(place, "an object of names and values, e.g. { name: 1 }")),
    }
}

pub fn matrix(v: &Value, place: &str) -> Result<Mat4, SohError> {
    numbers(Some(v), f64::is_finite).ok_or_else(|| must_be(place, "a transform: 16 finite numbers, a 4×4 matrix row by row (see translation, rotation, scaling)"))
}

pub fn check_type_name(v: &Value, place: &str) -> Result<(), SohError> {
    if is_text(v) || whole(Some(v)).is_some() { Ok(()) } else { Err(must_be(place, "a part type, by number (72) or by name ('RoomVoid')")) }
}

pub fn check_face_indices(v: &Value, place: &str) -> Result<(), SohError> {
    let good = match v {
        Value::Str(s) => s == "all",
        Value::List(l) => l.iter().all(|x| whole(Some(x)).is_some_and(|x| x >= 0.0)),
        _ => false,
    };
    if good { Ok(()) } else { Err(must_be(place, "'all', or a list of face numbers (whole numbers from 0)")) }
}

// ------------------------------------------------------------------ faces and parts from a caller

/// A face as a caller gives it. Only its shape has been checked: each edit runs its own checks on the numbers.
#[derive(Clone, Debug)]
pub struct FaceInput {
    /// 1, 2 or 3.
    pub kind: u8,
    pub attr: Vec<u8>,
    pub tris: Vec<[CornerInput; 3]>,
    pub edges: Vec<Vec<u8>>,
    pub hint: Option<Hint>,
    /// Faces of one list with the same number here are one face; None for one that stands alone.
    pub group: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct CornerInput {
    pub pos: Vec3,
    pub uv: [f64; 2],
    pub nrm: Vec3,
    pub trailer: Vec<u8>,
}

/// A part as a caller gives it.
#[derive(Clone, Debug)]
pub struct PartInput {
    pub id: PartId,
    pub ty: f64,
    pub kind: String,
    pub read_version: Option<f64>,
    pub header: HeaderInput,
    pub faces: Vec<FaceInput>,
    pub suffix: Vec<u8>,
    pub body: Option<Vec<u8>>,
}

/// Numbers as the caller gave them, whole but of any size; `steam_id` cut to its low 64 bits.
#[derive(Clone, Debug)]
pub struct HeaderInput {
    pub bits: f64,
    pub version: f64,
    pub long_bits: bool,
    pub arch_id: f64,
    pub steam_id: i64,
    pub arch_name: Option<crate::format::binary::QStr>,
    pub group: Option<crate::format::binary::QStr>,
}

fn bytes(v: Option<&Value>, place: impl FnOnce() -> String, what: &str) -> Result<Vec<u8>, SohError> {
    match v {
        Some(Value::Bytes(b)) => Ok(b.to_vec()),
        _ => Err(must_be(&place(), what)),
    }
}

fn corner(v: &Value, place: impl Fn() -> String) -> Result<CornerInput, SohError> {
    let Value::Obj(m) = v else { return Err(must_be(&place(), "a vertex: { pos, uv, normal, extra }")) };
    let three = |k: &str| numbers::<3>(m.get(k), |_| true).ok_or_else(|| must_be(&format!("{}.{k}", place()), "[x, y, z]: three numbers"));
    let pos = three("pos")?;
    let uv = numbers::<2>(m.get("uv"), |_| true).ok_or_else(|| must_be(&format!("{}.uv", place()), "[u, v]: two numbers"))?;
    Ok(CornerInput { pos, uv, nrm: three("normal")?, trailer: bytes(m.get("extra"), || format!("{}.extra", place()), "the vertex's trailing bytes (a Uint8Array)")? })
}

fn hint(v: &Value) -> Option<Hint> {
    use crate::mesh::Around;
    let Value::Obj(m) = v else { return None };
    let Some(Value::Str(kind)) = m.get("kind") else { return None };
    let kind = match kind.as_str() {
        "planar" => return Some(Hint::Planar),
        "cylinder" => Around::Cylinder,
        "cone" => Around::Cone,
        "sphere" => Around::Sphere,
        _ => return None,
    };
    Some(Hint::Around { kind, axis: numbers(m.get("axis"), |_| true)?, center: numbers(m.get("centre"), |_| true)? })
}

/// Reads a face, refusing one of the wrong shape. A mapping hint crosses beside the face's fields, as `hint`.
pub fn face(v: &Value, place: &str) -> Result<FaceInput, SohError> {
    let Value::Obj(m) = v else { return Err(must_be(place, "a face { type, attr, tris, edges }, as the shape builders make them")) };
    let kind = whole(m.get("type")).filter(|k| (1.0..=3.0).contains(k)).ok_or_else(|| must_be(&format!("{place}.type"), "1 (a triangle), 2 (a quad) or 3 (a polygon)"))? as u8;
    let attr = bytes(m.get("attr"), || format!("{place}.attr"), "the face's attribute bytes (a Uint8Array)")?;
    let Some(Value::List(tris)) = m.get("tris") else { return Err(must_be(&format!("{place}.tris"), "a list of triangles")) };
    let tris = tris
        .iter()
        .enumerate()
        .map(|(j, t)| {
            let Value::List(t) = t else { return Err(must_be(&format!("{place}.tris[{j}]"), "a triangle: three vertices")) };
            let [a, b, c] = &t[..] else { return Err(must_be(&format!("{place}.tris[{j}]"), "a triangle: three vertices")) };
            let read = |v: &Value, k: usize| corner(v, || format!("{place}.tris[{j}][{k}]"));
            Ok([read(a, 0)?, read(b, 1)?, read(c, 2)?])
        })
        .collect::<Result<_, SohError>>()?;
    const EDGES: &str = "a list of edge bytes (Uint8Array), empty for a triangle or a quad";
    let Some(Value::List(edges)) = m.get("edges") else { return Err(must_be(&format!("{place}.edges"), EDGES)) };
    let edges = edges.iter().map(|e| bytes(Some(e), || format!("{place}.edges"), EDGES)).collect::<Result<_, SohError>>()?;
    let group = match m.get("group") {
        None | Some(Value::Undef | Value::Null) => None,
        v => Some(whole(v).filter(|n| (0.0..=f64::from(u32::MAX)).contains(n)).ok_or_else(|| must_be(&format!("{place}.group"), "a whole number from 0, the same for the faces that are one face"))? as u32),
    };
    Ok(FaceInput { kind, attr, tris, edges, hint: m.get("hint").and_then(hint), group })
}

pub fn faces(v: &Value, place: &str) -> Result<Vec<FaceInput>, SohError> {
    let Value::List(l) = v else { return Err(must_be(place, "a list of faces, as the shape builders (box, mesh, ...) make them")) };
    l.iter().enumerate().map(|(i, f)| face(f, &format!("{place}[{i}]"))).collect()
}

/// Reads a part, refusing one of the wrong shape. A header's steamId may be a bigint, a whole number or its digits.
pub fn part(v: &Value, place: &str) -> Result<PartInput, SohError> {
    let Value::Obj(m) = v else { return Err(must_be(place, "a part { id, type, header, kind, faces, suffix, body }, as newPart or getPart gives it")) };
    let at = |k: &str| format!("{place}.{k}");
    let part_id = part_id(m.get("id")).ok_or_else(|| must_be(&at("id"), "a part id (a whole number from 0 to 65535)"))?;
    let ty = whole(m.get("type")).ok_or_else(|| must_be(&at("type"), "a part type number"))?;
    let Some(Value::Obj(h)) = m.get("header") else { return Err(must_be(&at("header"), "the part's header { bits, version, longBits, archId, steamId, archName, group }")) };
    let number = |k: &str| whole(h.get(k)).ok_or_else(|| must_be(&at(&format!("header.{k}")), "a whole number"));
    let (bits, version) = (number("bits")?, number("version")?);
    let Some(Value::Bool(long_bits)) = h.get("longBits") else { return Err(must_be(&at("header.longBits"), "true or false")) };
    let arch_id = number("archId")?;
    let steam_id = steam_id(h.get("steamId")).ok_or_else(|| must_be(&at("header.steamId"), "a whole number (a bigint, a number, or its digits as text)"))?;
    let text = |k: &str| match h.get(k) {
        Some(Value::Null) => Ok(None),
        Some(Value::Str(s)) => Ok(Some(s.encode_utf16().collect())),
        Some(Value::Wtf16(u)) => Ok(Some(u.clone())),
        _ => Err(must_be(&at(&format!("header.{k}")), "text or null")),
    };
    let header = HeaderInput { bits, version, long_bits: *long_bits, arch_id, steam_id, arch_name: text("archName")?, group: text("group")? };
    let read_version = match m.get("readVersion") {
        None | Some(Value::Undef) => None,
        v => Some(whole(v).ok_or_else(|| must_be(&at("readVersion"), "a whole number, or left out"))?),
    };
    let kind = match m.get("kind") {
        Some(Value::Str(k)) if ["list", "quad", "state", "path"].contains(&k.as_str()) => k.clone(),
        _ => return Err(must_be(&at("kind"), "'list', 'quad', 'state' or 'path'")),
    };
    let faces = faces(m.get("faces").unwrap_or(&Value::Undef), &at("faces"))?;
    let suffix = bytes(m.get("suffix"), || at("suffix"), "the part's suffix bytes (a Uint8Array)")?;
    let body = match m.get("body") {
        Some(Value::Null) => None,
        v => Some(bytes(v, || at("body"), "the part's body bytes (a Uint8Array) or null")?),
    };
    Ok(PartInput { id: part_id, ty, kind, read_version, header, faces, suffix, body })
}

/// A Steam id in any of the three ways a caller may give it, its low 64 bits kept (BigInt.asIntN).
fn steam_id(v: Option<&Value>) -> Option<i64> {
    match v {
        Some(Value::Big(n)) => Some(*n),
        Some(Value::Str(s)) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) => Some(s.bytes().fold(0u64, |n, b| n.wrapping_mul(10).wrapping_add(u64::from(b - b'0'))) as i64),
        v => {
            let x = whole(v).filter(|x| *x >= 0.0)?;
            // A double's whole number is its 53 bits moved up; what goes past bit 63 is cut.
            let (bits, exp) = (x.to_bits(), (x.to_bits() >> 52) as i32 - 1075);
            let digits = bits & ((1 << 52) - 1) | 1 << 52;
            Some(match exp {
                _ if x == 0.0 => 0,
                0..=63 => (digits << exp) as i64,
                64.. => 0,
                _ => x as i64,
            })
        }
    }
}

fn is_one_of(v: Option<&Value>, names: &[&str]) -> bool {
    matches!(v, Some(Value::Str(s)) if names.contains(&s.as_str()))
}

/// The state a design is looked at in: its doors, its landing gear, and whether whoever walks it can unlock doors.
pub fn check_state(v: &Value, place: &str) -> Result<(), SohError> {
    let Value::Obj(m) = v else { return Err(must_be(place, "a state { doors, gear, canUnlockDoors } (FLIGHT_STATE, LANDED_STATE)")) };
    if !is_one_of(m.get("doors"), &["closed", "open", "stored"]) {
        return Err(must_be(&format!("{place}.doors"), "'closed', 'open' or 'stored'"));
    }
    if !is_one_of(m.get("gear"), &["retracted", "extended", "stored"]) {
        return Err(must_be(&format!("{place}.gear"), "'retracted', 'extended' or 'stored'"));
    }
    if !matches!(m.get("canUnlockDoors"), Some(Value::Bool(_))) {
        return Err(must_be(&format!("{place}.canUnlockDoors"), "true or false"));
    }
    crate::companion::text::read_apart(m).map(drop).map_err(|why| SohError::new(format!("{place}: {why}")))
}

pub fn check_void_kinds(v: &Value, place: &str) -> Result<(), SohError> {
    let good = matches!(v, Value::List(l) if l.iter().all(|k| is_one_of(Some(k), &["room", "hull", "environment"])));
    if good { Ok(()) } else { Err(must_be(place, "a list of void kinds: 'room', 'hull', 'environment'")) }
}

/// Whether a value looks like a design as the TypeScript side holds one. In Rust a design is a handle.
pub fn check_design(v: &Value, place: &str) -> Result<(), SohError> {
    let good = matches!(v, Value::Obj(m)
        if matches!(m.get("designType"), Some(Value::Num(t)) if *t == 1.0 || *t == 2.0)
            && matches!(m.get("parts"), Some(Value::List(_)))
            && ["headRest", "pre", "tail"].iter().all(|k| matches!(m.get(k), Some(Value::Bytes(_)))));
    if good { Ok(()) } else { Err(must_be(place, "a design, as loadDesign or newDesign gives it")) }
}

/// Building designs come after v1. The api refuses one with this; the format layer keeps reading and writing them.
pub const NO_BUILDINGS: &str = "this tool doesn't support buildings yet";

/// Refuses a building, `place` naming what refused it.
pub fn refuse_building(kind: crate::format::design::DesignType, place: &str) -> Result<(), SohError> {
    if kind == crate::format::design::DesignType::Building { Err(SohError::new(format!("{place}: {NO_BUILDINGS}"))) } else { Ok(()) }
}
