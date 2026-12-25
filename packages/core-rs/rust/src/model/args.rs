// SPDX-License-Identifier: MIT
//! An op's arguments as its row asks for them: checked in order before the op is made, so one that is malformed is refused
//! before anything runs (api/index.ts commandOf).

use crate::api::plain::{self, FaceInput, PartInput};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::json::{stringify, Map};
use crate::mesh::Mesh;
use crate::model::commands::mesh_of_faces;
use crate::model::edit::Budget;
use crate::model::mat4::Mat4;
use crate::model::op_table::{ArgKind, OpRow};
use crate::wire::Value;
use std::sync::Arc;

/// One argument as it was read.
enum Given {
    LeftOut,
    Part(Box<PartInput>),
    Id(PartId),
    Ids(Vec<PartId>),
    Matrix(Box<Mat4>),
    Faces(Vec<FaceInput>),
    Number(f64),
    /// An object, a text, a type's name, face indices or any other value: the op reads what is in it.
    Value(Value),
}

pub struct Args {
    given: Vec<Given>,
}

/// Bytes can't come by JSON, so a caller that sends it is told what to do instead.
const FACES_HINT: &str = "JSON can't carry bytes, so give the faces as shapes: { shapes: [{ shape: 'box', args: [[x, y, z], [x, y, z]] }] }";
const PART_HINT: &str = "JSON can't carry bytes: make the part with addPartOfType, its faces as shapes, or copy one with duplicatePart";

fn hinted<T>(r: Result<T, SohError>, hint: &str) -> Result<T, SohError> {
    r.map_err(|e| if e.message.contains("Uint8Array") { SohError::new(format!("{}. {hint}", e.message)) } else { e })
}

impl Args {
    /// The arguments of `row`'s op, from the list a caller gave.
    pub fn read(row: &OpRow, args: Value, budget: &mut Budget) -> Result<Args, SohError> {
        let op = row.name;
        let Value::List(mut args) = args else { return Err(SohError::new(format!("{op}: an edit's args must be an array: {}", row.signature()))) };
        let most = row.args.len();
        if args.len() > most {
            return Err(SohError::new(format!("{} takes at most {most} argument{}, not {}", row.signature(), if most == 1 { "" } else { "s" }, args.len())));
        }
        let all = Value::List(std::mem::take(&mut args));
        plain::check_plain(&all, &format!("{op}'s arguments"))?;
        let Value::List(args) = all else { return Err(SohError::arg("the arguments are a list")) };
        let mut args = args.into_iter();
        let given = row
            .args
            .iter()
            .map(|a| {
                let v = args.next().unwrap_or(Value::Undef);
                if v == Value::Undef || v == Value::Null && a.optional {
                    return if a.optional { Ok(Given::LeftOut) } else { Err(SohError::new(format!("{op} needs its {}: {}", a.name, row.signature()))) };
                }
                let place = format!("{op}: {}", a.name);
                read_one(a.kind, v, &place, budget)
            })
            .collect::<Result<_, _>>()?;
        Ok(Args { given })
    }

    fn take(&mut self, i: usize) -> Given {
        std::mem::replace(&mut self.given[i], Given::LeftOut)
    }

    /// The part id at a place.
    pub fn id(&mut self, i: usize) -> Result<PartId, SohError> {
        if let Given::Id(x) = self.take(i) { Ok(x) } else { Err(wrong(i)) }
    }

    pub fn ids(&mut self, i: usize) -> Result<Vec<PartId>, SohError> {
        if let Given::Ids(x) = self.take(i) { Ok(x) } else { Err(wrong(i)) }
    }

    pub fn matrix(&mut self, i: usize) -> Result<Mat4, SohError> {
        self.optional_matrix(i)?.ok_or_else(|| wrong(i))
    }

    pub fn optional_matrix(&mut self, i: usize) -> Result<Option<Mat4>, SohError> {
        match self.take(i) {
            Given::Matrix(x) => Ok(Some(*x)),
            Given::LeftOut => Ok(None),
            _ => Err(wrong(i)),
        }
    }

    pub fn number(&mut self, i: usize) -> Result<f64, SohError> {
        if let Given::Number(x) = self.take(i) { Ok(x) } else { Err(wrong(i)) }
    }

    pub fn part(&mut self, i: usize) -> Result<PartInput, SohError> {
        if let Given::Part(x) = self.take(i) { Ok(*x) } else { Err(wrong(i)) }
    }

    pub fn faces(&mut self, i: usize) -> Result<Vec<FaceInput>, SohError> {
        if let Given::Faces(x) = self.take(i) { Ok(x) } else { Err(wrong(i)) }
    }

    /// A value whose inside the op reads itself; None when it was left out.
    pub fn value(&mut self, i: usize) -> Result<Option<Value>, SohError> {
        match self.take(i) {
            Given::Value(x) => Ok(Some(x)),
            Given::Number(x) => Ok(Some(Value::Num(x))),
            Given::LeftOut => Ok(None),
            _ => Err(wrong(i)),
        }
    }

    /// An object; an empty one when it was left out.
    pub fn object(&mut self, i: usize) -> Result<Map, SohError> {
        match self.value(i)? {
            Some(Value::Obj(m)) => Ok(m),
            None => Ok(Map::new()),
            _ => Err(wrong(i)),
        }
    }

    /// A value the op has a type of its own for.
    pub fn typed<T: FromValue>(&mut self, i: usize, name: &str) -> Result<T, SohError> {
        self.typed_or_none(i, name)?.ok_or_else(|| wrong(i))
    }

    /// The same; None when it was left out.
    pub fn typed_or_none<T: FromValue>(&mut self, i: usize, name: &str) -> Result<Option<T>, SohError> {
        match self.take(i) {
            Given::Value(x) => T::from_value(&x, name).map(Some),
            Given::Number(x) => T::from_value(&Value::Num(x), name).map(Some),
            Given::LeftOut => Ok(None),
            _ => Err(wrong(i)),
        }
    }

    /// The same for an op's options; the ones that go for all left out when it was.
    pub fn typed_or_default<T: FromValue + Default>(&mut self, i: usize, name: &str) -> Result<T, SohError> {
        Ok(self.typed_or_none(i, name)?.unwrap_or_default())
    }
}

/// Faces from a caller: built from shapes, or as they were given.
#[derive(Clone)]
pub(crate) enum GivenFaces {
    Built(Arc<Mesh>),
    Given(Vec<FaceInput>),
}

/// Faces inside another argument, given as shapes (which spend the call's budget) or as faces.
pub(crate) fn given_faces(v: &Value, place: &str, budget: &mut Budget) -> Result<GivenFaces, SohError> {
    match v {
        Value::Obj(m) if m.get("shapes").is_some() => budget.shape_mesh(m, place).map(GivenFaces::Built),
        _ => hinted(plain::faces(v, place), FACES_HINT).map(GivenFaces::Given),
    }
}

/// The faces of cutPart's cutter as the api reads them before the op does (api/index.ts cutterArg): `{ shapes }`, or `faces` as
/// shapes or as a list. None for another cutter, and for one whose names or empty list the op's own reader refuses.
pub fn cutter_faces(cutter: &Value, budget: &mut Budget) -> Result<Option<Arc<Mesh>>, SohError> {
    let Value::Obj(m) = cutter else { return Ok(None) };
    if m.get("shapes").is_some() {
        return budget.shape_mesh(m, "cutPart: cutter").map(Some);
    }
    let Some(faces) = m.get("faces") else { return Ok(None) };
    Ok(match given_faces(faces, "cutPart: cutter.faces", budget)? {
        _ if m.len() > 1 => None,
        GivenFaces::Built(mesh) => Some(mesh),
        GivenFaces::Given(l) if l.is_empty() => None,
        GivenFaces::Given(l) => Some(mesh_of_faces(&l, false, true)?),
    })
}

/// An op that asks for another kind than its row says: a fault of the core.
fn wrong(i: usize) -> SohError {
    SohError::arg(format!("argument {i} isn't of the kind its op asks for"))
}

fn read_one(kind: ArgKind, v: Value, place: &str, budget: &mut Budget) -> Result<Given, SohError> {
    Ok(match kind {
        ArgKind::Part => Given::Part(Box::new(hinted(plain::part(&v, place), PART_HINT)?)),
        ArgKind::Id => Given::Id(plain::id(&v, place)?),
        ArgKind::Ids => Given::Ids(plain::ids(&v, place)?),
        ArgKind::Matrix => Given::Matrix(Box::new(plain::matrix(&v, place)?)),
        ArgKind::Faces => match &v {
            Value::Obj(m) if m.get("shapes").is_some() => return budget.shapes(m, place).map(Given::Faces),
            _ => Given::Faces(hinted(plain::faces(&v, place), FACES_HINT)?),
        },
        ArgKind::Whole => Given::Number(plain::whole_number(&v, place)?),
        ArgKind::Number => Given::Number(plain::number(&v, place)?),
        ArgKind::Object => {
            plain::object(&v, place)?;
            Given::Value(v)
        }
        ArgKind::Text => {
            plain::check_text(&v, place)?;
            Given::Value(v)
        }
        ArgKind::TypeName => {
            plain::check_type_name(&v, place)?;
            Given::Value(v)
        }
        ArgKind::FaceIndices => {
            plain::check_face_indices(&v, place)?;
            Given::Value(v)
        }
        ArgKind::Any => Given::Value(v),
    })
}

/// A value as a refusal quotes it (JSON.stringify): undefined for one that isn't there.
pub fn quoted(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Undef) => "undefined".to_owned(),
        Some(v) => stringify(v, None),
    }
}

/// What an op reads from the arguments its row only asks to be an object, a text or any value. The refusals are the words
/// the TypeScript core's op has for a value it can't use; `place` names the argument ("pushPull: opts").
pub trait FromValue: Sized {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError>;
}

impl FromValue for Value {
    fn from_value(v: &Value, _: &str) -> Result<Value, SohError> {
        Ok(v.clone())
    }
}

impl<T: FromValue> FromValue for Vec<T> {
    fn from_value(v: &Value, place: &str) -> Result<Vec<T>, SohError> {
        let Value::List(l) = v else { return Err(plain::must_be(place, "a list")) };
        l.iter().enumerate().map(|(i, x)| T::from_value(x, &format!("{place}[{i}]"))).collect()
    }
}

/// A refusal with what couldn't be done in front of it, as the TypeScript core's `guard` words it. A fault of the call and a
/// call into code that isn't there go through as they are.
pub fn in_front(what: &str, e: SohError) -> SohError {
    if e.kind == crate::ops::ARG_ERROR || e.kind == crate::model::op_table::NOT_PORTED {
        return e;
    }
    SohError { no_room: e.no_room, ..SohError::new(format!("{what}: {}", e.message)) }
}

/// A whole number from `min` to `max`.
pub fn is_int(v: Option<&Value>, min: f64, max: f64) -> Option<f64> {
    match v {
        Some(Value::Num(x)) if x.fract() == 0.0 && *x >= min && *x <= max => Some(*x),
        _ => None,
    }
}

/// A text as the UTF-16 units it is made of.
pub fn units_of(v: &Value) -> Option<Vec<u16>> {
    match v {
        Value::Str(s) => Some(s.encode_utf16().collect()),
        Value::Wtf16(u) => Some(u.to_vec()),
        _ => None,
    }
}

/// A value as JavaScript's String() has it.
pub fn js_text(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Undef) => "undefined".to_owned(),
        Some(Value::Num(x)) => crate::js::jsnum::to_js_string(*x),
        Some(Value::Str(s)) => s.clone(),
        Some(Value::Wtf16(u)) => String::from_utf16_lossy(u),
        Some(Value::Obj(_)) => "[object Object]".to_owned(),
        Some(Value::List(l)) => l.iter().map(|x| if matches!(x, Value::Null | Value::Undef) { String::new() } else { js_text(Some(x)) }).collect::<Vec<_>>().join(","),
        Some(Value::Bytes(b)) => b.iter().map(u8::to_string).collect::<Vec<_>>().join(","),
        Some(v) => stringify(v, None),
    }
}

/// `N` finite numbers.
fn finite<const N: usize>(v: &Value) -> Option<[f64; N]> {
    let Value::List(l) = v else { return None };
    let mut out = [0.0; N];
    if l.len() != N {
        return None;
    }
    for (o, x) in out.iter_mut().zip(l) {
        let Value::Num(x) = x else { return None };
        *o = Some(*x).filter(|x| x.is_finite())?;
    }
    Some(out)
}

/// The field of an object a caller gave, None when it was left out (undefined goes for that).
pub fn field<'a>(m: &'a Map, k: &str) -> Option<&'a Value> {
    m.get(k).filter(|v| **v != Value::Undef)
}

/// The same, read as its type; `place` names the object.
pub fn read_field<T: FromValue>(m: &Map, k: &str, place: &str) -> Result<Option<T>, SohError> {
    field(m, k).map(|v| T::from_value(v, &format!("{place}.{k}"))).transpose()
}

impl FromValue for bool {
    fn from_value(v: &Value, place: &str) -> Result<bool, SohError> {
        if let Value::Bool(b) = v { Ok(*b) } else { Err(plain::must_be(place, "true or false")) }
    }
}

impl FromValue for f64 {
    fn from_value(v: &Value, place: &str) -> Result<f64, SohError> {
        plain::number(v, place)
    }
}

impl FromValue for u8 {
    fn from_value(v: &Value, place: &str) -> Result<u8, SohError> {
        is_int(Some(v), 0.0, 255.0).map(|x| x as u8).ok_or_else(|| plain::must_be(place, "a whole number from 0 to 255"))
    }
}

impl FromValue for u32 {
    fn from_value(v: &Value, place: &str) -> Result<u32, SohError> {
        is_int(Some(v), 0.0, f64::from(u32::MAX)).map(|x| x as u32).ok_or_else(|| plain::must_be(place, "a whole number from 0"))
    }
}

impl FromValue for String {
    fn from_value(v: &Value, place: &str) -> Result<String, SohError> {
        units_of(v).map(|u| String::from_utf16_lossy(&u)).ok_or_else(|| plain::must_be(place, "text"))
    }
}

impl FromValue for crate::companion::Text {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        units_of(v).map(|u| crate::companion::Text::from_units(&u)).ok_or_else(|| plain::must_be(place, "text"))
    }
}

impl FromValue for PartId {
    fn from_value(v: &Value, place: &str) -> Result<PartId, SohError> {
        plain::id(v, place)
    }
}

impl FromValue for [f64; 2] {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        finite(v).ok_or_else(|| plain::must_be(place, "two finite numbers"))
    }
}

impl FromValue for [f64; 3] {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        plain::point(v, place)
    }
}

impl FromValue for [[f64; 3]; 2] {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let two = match v {
            Value::List(l) => match &l[..] {
                [a, b] => finite(a).zip(finite(b)),
                _ => None,
            },
            _ => None,
        };
        two.map(|(a, b)| [a, b]).ok_or_else(|| plain::must_be(place, "two points [x, y, z] of finite numbers"))
    }
}

impl FromValue for crate::companion::UvLayer {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        match v {
            Value::Str(s) if s == "base" => Ok(crate::companion::UvLayer::Base),
            Value::Str(s) if s == "effect" => Ok(crate::companion::UvLayer::Effect),
            _ => Err(plain::must_be(place, "'base' or 'effect'")),
        }
    }
}

impl FromValue for crate::given::OrAuto {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        match v {
            Value::Str(s) if s == "auto" => Ok(crate::given::OrAuto::Auto),
            Value::Num(x) if x.is_finite() => Ok(crate::given::OrAuto::Is(*x)),
            _ => Err(plain::must_be(place, "a finite number or 'auto'")),
        }
    }
}

impl FromValue for crate::format::parts::StateId {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        is_int(Some(v), 0.0, 255.0).map(|x| crate::format::parts::StateId(x as u8)).ok_or_else(|| SohError::new(format!("{place}: a state is a whole number from 0 to 255")))
    }
}

impl FromValue for crate::given::StateOrAll {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        match v {
            Value::Str(s) if s == "all" => Ok(crate::given::StateOrAll::All),
            v => match is_int(Some(v), 0.0, 255.0) {
                Some(x) => Ok(crate::given::StateOrAll::One(crate::format::parts::StateId(x as u8))),
                None => Err(SohError::new(format!("{place}: a state is a whole number from 0 to 255, or 'all'"))),
            },
        }
    }
}

impl FromValue for crate::given::FacesOrAll {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        plain::check_face_indices(v, place)?;
        Ok(match v {
            // A number no mesh has faces up to stays one no mesh has.
            Value::List(l) => crate::given::FacesOrAll::These(l.iter().map(|x| if let Value::Num(x) = x { *x as u32 } else { u32::MAX }).collect()),
            _ => crate::given::FacesOrAll::All,
        })
    }
}

impl FromValue for crate::given::TypeOrName {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        plain::check_type_name(v, place)?;
        Ok(match v {
            Value::Num(x) => crate::given::TypeOrName::Type(*x),
            v => crate::given::TypeOrName::Name(String::from_value(v, place)?),
        })
    }
}

impl FromValue for crate::model::settings::SettingValue {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        use crate::model::settings::SettingValue;
        match v {
            Value::Num(x) => Ok(SettingValue::Num(*x)),
            Value::Bool(b) => Ok(SettingValue::Bool(*b)),
            Value::Str(_) | Value::Wtf16(_) => crate::companion::Text::from_value(v, place).map(SettingValue::Text),
            // What isn't one of a setting's kinds of value.
            v => finite(v).map(SettingValue::Vec3).ok_or_else(|| plain::must_be(place, "a number, true or false, text, or three numbers")),
        }
    }
}

impl FromValue for crate::model::transform::TurretPiece {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        use crate::model::transform::TurretPiece::*;
        match v {
            Value::Str(s) if s == "base" => Ok(Base),
            Value::Str(s) if s == "gun" => Ok(Gun),
            Value::Str(s) if s == "screen" => Ok(Screen),
            Value::Str(s) if s == "gunner" => Ok(Gunner),
            v => Err(SohError::new(format!("a turret's pieces are base, gun, screen and gunner, not {}", quoted(Some(v))))),
        }
    }
}

/// A design crosses by its handle.
impl FromValue for std::sync::Arc<crate::format::design::Design> {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        if !matches!(v, Value::Num(_) | Value::Handle(..)) {
            return Err(plain::must_be(place, "a design, as loadDesign or newDesign gives it"));
        }
        crate::handles::design(v)
    }
}

/// In the order the caller's object has. A key with half a surrogate pair can't be one of an op's names.
impl<T: FromValue> FromValue for crate::js::map::JsMap<String, T> {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let mut out = crate::js::map::JsMap::new();
        for (k, x) in plain::object(v, place)?.iter() {
            if *x != Value::Undef {
                out.set(k.to_string(), T::from_value(x, &format!("{place}.{k}"))?);
            }
        }
        Ok(out)
    }
}
