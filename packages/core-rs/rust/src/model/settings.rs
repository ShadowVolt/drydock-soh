// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Typed settings over a part's preserved type-specific bytes (model/settings.ts). Only settings whose layout is known
//! for the part's type and version are offered; every other byte is kept as it was. Writing touches only the settings
//! whose value changes, so writing back what was read gives the bytes exactly. The layouts are the fields each part class
//! streams (auscparts.cpp, operator<<; format/parts.rs walks the same fields), here as fixed fields at an offset and as
//! has-what records, whose flag bits say which optional fields follow.

use crate::format::binary::{Bytes, Reader, Writer};
use crate::format::errors::SohError;
use crate::format::part_types::*;
use crate::format::parts::{part_kind_of, part_type_name, path_tie_offset, silhouette3d, station_layout, station_role, Part, PartBody, PartId, PartKind, Role, StateBody};
use crate::js::json::{string_value, stringify, Key, Map};
use crate::js::jsmath::{acos, cos};
use crate::js::jsnum::{js_max, js_min, js_round, to_js_string};
use crate::model::body_common::{body_version, describe_part, kept_bytes};
use crate::model::transform::same_number;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::f64::consts::PI;
use std::sync::{Arc, OnceLock};

/// A setting's value as a part stores it.
#[derive(Clone, PartialEq, Debug)]
pub enum SettingValue {
    Num(f64),
    Bool(bool),
    Text(Key),
    Vec3(Vec3),
}

impl SettingValue {
    pub fn to_value(&self) -> Value {
        match self {
            SettingValue::Num(x) => Value::Num(*x),
            SettingValue::Bool(b) => Value::Bool(*b),
            SettingValue::Text(t) => string_value(&t.to_units()),
            SettingValue::Vec3(q) => Value::List(q.iter().map(|x| Value::Num(*x)).collect()),
        }
    }

    /// The same value, as JavaScript's Object.is has it.
    fn same(&self, o: &SettingValue) -> bool {
        match (self, o) {
            (SettingValue::Num(a), SettingValue::Num(b)) => same_number(*a, *b),
            (SettingValue::Vec3(a), SettingValue::Vec3(b)) => a.iter().zip(b).all(|(a, b)| same_number(*a, *b)),
            _ => self == o,
        }
    }

    fn num(&self) -> f64 {
        if let SettingValue::Num(x) = self { *x } else { 0.0 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingKind {
    Int,
    Float,
    Bool,
    String,
    /// [r, g, b] in 0..1, stored as QColor u16s.
    Color,
    /// Degrees, stored as its cosine.
    Angle,
    /// A part id, 0 meaning none.
    PartRef,
    Vec3,
}

impl SettingKind {
    pub fn name(self) -> &'static str {
        match self {
            SettingKind::Int => "int",
            SettingKind::Float => "float",
            SettingKind::Bool => "bool",
            SettingKind::String => "string",
            SettingKind::Color => "color",
            SettingKind::Angle => "angle",
            SettingKind::PartRef => "partRef",
            SettingKind::Vec3 => "vec3",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SettingSpec {
    pub name: &'static str,
    pub kind: SettingKind,
    /// Names of the values 0, 1, 2, ... of an Int setting.
    pub choices: Option<&'static [&'static str]>,
    /// The least and the greatest value, where there are any.
    pub range: Option<[f64; 2]>,
}

// ------------------------------------------------------------------ choices

// The game's enums, in the order the game declares them, each value's name taken from its enumerator.

/// GRAVITY (OpenShoresMain@063e763 src/lib/util/audef.h:376-382): G_Natural, G_Artificial, G_Zero.
const GRAVITY: &[&str] = &["Natural", "Artificial", "Zero"];
/// HOLD_ACCESS (OpenShoresMain@063e763 src/lib/util/audef.h:413-426): HOLD_Inaccessible .. HOLD_Wardrobe.
const HOLD_ACCESS: &[&str] = &["Inaccessible", "Armory", "Bar", "Feeder", "Fuel Coupling", "Vehicle Bay", "Hold", "Pantry", "Pharmacy", "Wardrobe"];
/// INTERIOR_LIGHT (OpenShoresMain@063e763 src/lib/util/audef.h:428-434): INTLIGHT_Dark, INTLIGHT_Bright, INTLIGHT_Dim.
const INTERIOR_LIGHT: &[&str] = &["Dark", "Bright", "Dim"];
/// AuScPart::PATIENT_POSITION (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:1435-1442): Patient_Sit ..
/// Patient_Prone.
const PATIENT_POSITION: &[&str] = &["Sit", "Sit Stationary", "Stand", "Stand Stationary", "Prone"];
/// AuScDoor::DOOR_ACCESS (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4516-4526): DOOR_Automatic ..
/// DOOR_DecorAutomatic.
const DOOR_ACCESS: &[&str] = &["Automatic", "Standard", "Lift", "Hull Lift", "Hull", "Decor", "Decor Automatic"];
/// AuScStation::OPERATOR_POSITION (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:6395-6402): Operator_Sit ..
/// Operator_StandStationary.
const OPERATOR_POSITION: &[&str] = &["Sit", "Sit Swivel 3D", "Sit Stationary", "Stand", "Stand Stationary"];
/// AuScPost::OCCUPANT_POSITION (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:8162-8169): Occupant_Stand ..
/// Occupant_Prone.
const OCCUPANT_POSITION: &[&str] = &["Stand", "Sit", "Stand Stationary", "Sit Stationary", "Prone"];
/// AuScSite::GRADE (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:12859-12865): Terrain, Level, Fill, Cut.
const GRADE: &[&str] = &["Terrain", "Level", "Fill", "Cut"];
/// AuScFence::STYLE (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:13218-13235), named as FencePostSpacing lists
/// them (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:27913-27930).
const FENCE_STYLE: &[&str] = &[
    "Posts", "Posts T", "Wire", "Wire T", "Range", "Range T", "Chain Link", "Chain Link Razor Wire", "Split Rail", "Wood Yard", "Sand Bag Wall", "Brick Wall", "Stone Wall", "Custom",
];

/// The names of each choice setting's values, by setting, in the order auscparts.h declares the classes that store them. A
/// post's posture is a different enum from a station's, so it has its own entry though the setting is named posture. The
/// site's m_Grass, m_Rocks, m_Shrubs, m_TerBlend and m_Trees have the values its comments give them
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:12868-12874); an item spot's switch is AuScItemSpot::SWITCH
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:8623-8628).
pub const CHOICES: &[(&str, &[&str])] = &[
    ("light", INTERIOR_LIGHT),
    ("door_access", DOOR_ACCESS),
    ("lift_gravity", GRAVITY),
    ("posture", OPERATOR_POSITION),
    ("patient_posture", PATIENT_POSITION),
    ("post_posture", OCCUPANT_POSITION),
    ("gravity", GRAVITY),
    ("hold", HOLD_ACCESS),
    ("grade", GRADE),
    ("grass", &["Remove", "Leave", "Mow", "Lawn"]),
    ("rocks", &["Remove", "Leave"]),
    ("shrubs", &["Remove", "Leave"]),
    ("blend", &["Linear", "Cosine"]),
    ("trees", &["Remove", "Leave"]),
    ("fence_style", FENCE_STYLE),
    ("switch", &["Off", "On", "None"]),
];

/// How many surface effects a station or console can animate, by role: the designer offers 4 FTL effects and 10
/// transporter and weapon effects (OpenShoresMain@063e763
/// src/lib/designer/spacecraft/systems/auscconsolemoduledlg.cpp:39-62).
fn effects_of(role: Role) -> Option<f64> {
    match role {
        Role::Engineer => Some(4.0),
        Role::FireControl | Role::Transporter => Some(10.0),
        Role::Medic => None,
    }
}

const UP_DEFAULT: Vec3 = [0.0, 0.0, 1.0];
const F32_MAX: f64 = 3.4028234663852886e38;

const fn spec(name: &'static str, kind: SettingKind) -> SettingSpec {
    SettingSpec { name, kind, choices: None, range: None }
}
const fn int(name: &'static str, min: f64, max: f64) -> SettingSpec {
    SettingSpec { range: Some([min, max]), ..spec(name, SettingKind::Int) }
}
const fn choice(name: &'static str, choices: &'static [&'static str]) -> SettingSpec {
    SettingSpec { choices: Some(choices), ..int(name, 0.0, choices.len() as f64 - 1.0) }
}
const fn flag(name: &'static str) -> SettingSpec {
    spec(name, SettingKind::Bool)
}
const PART_REF: SettingSpec = SettingSpec { range: Some([0.0, 65535.0]), ..spec("assoc_part", SettingKind::PartRef) };

// ------------------------------------------------------------------ fixed fields

/// How a field at a fixed offset is stored; changing one never moves another.
#[derive(Clone, Copy)]
enum Fmt {
    /// The low bits a mask keeps hold the value; the others stay.
    U8(u8),
    I8,
    U16,
    I16,
    F32,
    F64,
    Bit(u8),
    /// QColor: spec byte, alpha, red, green, blue, pad. Only offered when stored as RGB (spec 1); other specs keep
    /// different components in those places.
    Color,
    Angle,
}

#[derive(Clone, Copy)]
struct Fixed {
    spec: SettingSpec,
    at: usize,
    fmt: Fmt,
    /// What the game makes of the stored number when it reads it, where that differs from the number.
    read: Option<fn(f64) -> f64>,
}

const fn fixed(spec: SettingSpec, at: usize, fmt: Fmt) -> Fixed {
    Fixed { spec, at, fmt, read: None }
}

impl Fixed {
    fn fits(&self, b: &[u8]) -> bool {
        let size = match self.fmt {
            Fmt::U8(_) | Fmt::I8 | Fmt::Bit(_) => 1,
            Fmt::U16 | Fmt::I16 => 2,
            Fmt::F32 | Fmt::Angle => 4,
            Fmt::F64 => 8,
            Fmt::Color => 11,
        };
        self.at + size <= b.len() && !(matches!(self.fmt, Fmt::Color) && b[self.at] != 1)
    }

    fn get(&self, b: &[u8]) -> Result<SettingValue, SohError> {
        let mut r = Reader { data: b, pos: self.at };
        let x = match self.fmt {
            Fmt::U8(mask) => f64::from(r.u8()? & mask),
            Fmt::I8 => f64::from(r.i8()?),
            Fmt::U16 => f64::from(r.u16()?),
            Fmt::I16 => f64::from(r.i16()?),
            Fmt::F32 => f64::from(r.f32()?),
            Fmt::F64 => r.f64()?,
            Fmt::Bit(bit) => return Ok(SettingValue::Bool(r.u8()? & bit != 0)),
            Fmt::Color => {
                r.skip(3)?;
                return Ok(SettingValue::Vec3([f64::from(r.u16()?) / 65535.0, f64::from(r.u16()?) / 65535.0, f64::from(r.u16()?) / 65535.0]));
            }
            Fmt::Angle => acos(js_max(-1.0, js_min(1.0, f64::from(r.f32()?)))) * 180.0 / PI,
        };
        Ok(SettingValue::Num(self.read.map_or(x, |f| f(x))))
    }

    fn put(&self, b: &mut [u8], v: &SettingValue) {
        let mut set = |bytes: &[u8]| b[self.at..self.at + bytes.len()].copy_from_slice(bytes);
        match (self.fmt, v) {
            (Fmt::U8(mask), v) => b[self.at] = b[self.at] & !mask | v.num() as u8 & mask,
            (Fmt::Bit(bit), v) => b[self.at] = if *v == SettingValue::Bool(true) { b[self.at] | bit } else { b[self.at] & !bit },
            (Fmt::I8, v) => set(&(v.num() as i8).to_be_bytes()),
            (Fmt::U16, v) => set(&(v.num() as u16).to_be_bytes()),
            (Fmt::I16, v) => set(&(v.num() as i16).to_be_bytes()),
            (Fmt::F32, v) => set(&(v.num() as f32).to_be_bytes()),
            (Fmt::F64, v) => set(&v.num().to_be_bytes()),
            (Fmt::Angle, v) => set(&(cos(v.num() * PI / 180.0) as f32).to_be_bytes()),
            (Fmt::Color, SettingValue::Vec3(c)) => {
                for (k, c) in c.iter().enumerate() {
                    let at = self.at + 3 + 2 * k;
                    b[at..at + 2].copy_from_slice(&(js_round(c * 65535.0) as u16).to_be_bytes());
                }
            }
            (Fmt::Color, _) => {}
        }
    }
}

// ------------------------------------------------------------------ has-what records

// A has-what byte, then the optional fields its bits call for, in a fixed order. Some settings live in the byte itself
// (its low bits); others are fields, present only when their bit is set. A setting field changed to its `none` value is
// dropped and its bit cleared; changed to anything else it is written and its bit set. Fields that hold no setting are
// kept as they are, bit and bytes.

/// How a record's field is stored.
#[derive(Clone, Copy)]
enum FieldKind {
    U8,
    /// A door's m_Access as the game reads it: from DOOR_ACCESS_Count (7) up it is DOOR_Standard (OpenShoresMain@063e763
    /// src/lib/data/designs/auscparts.cpp:11553-11554), as `decode_door` has it. An unchanged field keeps its stored byte.
    DoorAccess,
    U16,
    Point,
    Text,
}

impl FieldKind {
    fn none(self) -> SettingValue {
        match self {
            FieldKind::Point => SettingValue::Vec3(UP_DEFAULT),
            FieldKind::Text => SettingValue::Text("".into()),
            _ => SettingValue::Num(0.0),
        }
    }

    fn read(self, r: &mut Reader) -> Result<SettingValue, SohError> {
        Ok(match self {
            FieldKind::U8 => SettingValue::Num(f64::from(r.u8()?)),
            FieldKind::DoorAccess => SettingValue::Num(match r.u8()? {
                7.. => 1.0,
                a => f64::from(a),
            }),
            FieldKind::U16 => SettingValue::Num(f64::from(r.u16()?)),
            FieldKind::Point => SettingValue::Vec3(r.point()?),
            FieldKind::Text => SettingValue::Text(Key::from_units(&r.qstring()?.unwrap_or_default())),
        })
    }

    fn write(self, v: &SettingValue) -> Vec<u8> {
        let mut w = Writer::new();
        match (self, v) {
            (FieldKind::U8 | FieldKind::DoorAccess, v) => w.u8(v.num() as u8),
            (FieldKind::U16, v) => w.u16(v.num() as u16),
            (FieldKind::Point, SettingValue::Vec3(q)) => w.point(q),
            (FieldKind::Text, SettingValue::Text(t)) => w.qstring(Some(&t.to_units())),
            _ => {}
        }
        w.buf
    }
}

enum Holds {
    /// No setting: the bytes are stepped over (given the record's has-what byte) and kept.
    Nothing(fn(&mut Reader, u8) -> Result<(), SohError>),
    Setting(SettingSpec, FieldKind),
    /// Settings in the bits of a u8 field: absent when the byte is 0.
    Flags(&'static [(SettingSpec, u8)]),
}

struct Field {
    /// The flag bit that says the field is there; 0 for one that is always there.
    bit: u8,
    holds: Holds,
}

struct Schema {
    /// A setting in the has-what byte's own low bits.
    in_byte: Option<(SettingSpec, u8)>,
    fields: Vec<Field>,
}

struct Parsed {
    schema: Schema,
    has: u8,
    /// Each field's bytes and value; None when absent.
    fields: Vec<Option<(Bytes, SettingValue)>>,
}

impl Parsed {
    fn read(r: &mut Reader, schema: Schema) -> Result<Parsed, SohError> {
        let has = r.u8()?;
        let fields = schema.fields.iter().map(|f| {
            if f.bit != 0 && has & f.bit == 0 {
                return Ok(None);
            }
            let start = r.pos;
            let value = match &f.holds {
                Holds::Nothing(skip) => skip(r, has).map(|()| SettingValue::Num(0.0))?,
                Holds::Setting(_, kind) => kind.read(r)?,
                Holds::Flags(_) => SettingValue::Num(f64::from(r.u8()?)),
            };
            Ok(Some((r.since(start).into(), value)))
        });
        let fields = fields.collect::<Result<_, SohError>>()?;
        Ok(Parsed { schema, has, fields })
    }

    fn each(&self, mut f: impl FnMut(SettingSpec, SettingValue)) {
        if let Some((spec, mask)) = self.schema.in_byte {
            f(spec, SettingValue::Num(f64::from(self.has & mask)));
        }
        for (field, got) in self.schema.fields.iter().zip(&self.fields) {
            match &field.holds {
                Holds::Nothing(_) => {}
                Holds::Setting(spec, kind) => f(*spec, got.as_ref().map_or_else(|| kind.none(), |g| g.1.clone())),
                Holds::Flags(flags) => {
                    let byte = got.as_ref().map_or(0, |g| g.1.num() as u8);
                    flags.iter().for_each(|(spec, bit)| f(*spec, SettingValue::Bool(byte & bit != 0)));
                }
            }
        }
    }

    fn write(&self, out: &mut Vec<u8>, changed: &Changed) {
        let mut has = self.has;
        if let Some((spec, mask)) = self.schema.in_byte {
            if let Some(v) = changed.get(spec.name) {
                has = has & !mask | v.num() as u8 & mask;
            }
        }
        let at = out.len();
        out.push(0);
        for (field, got) in self.schema.fields.iter().zip(&self.fields) {
            let mut bytes: Option<Bytes> = got.as_ref().map(|g| g.0.clone());
            match &field.holds {
                Holds::Setting(spec, kind) => {
                    if let Some(v) = changed.get(spec.name) {
                        bytes = (!v.same(&kind.none())).then(|| kind.write(v).into());
                    }
                }
                Holds::Flags(flags) if flags.iter().any(|(s, _)| changed.get(s.name).is_some()) => {
                    let mut byte = got.as_ref().map_or(0, |g| g.1.num() as u8);
                    for (spec, bit) in flags.iter() {
                        match changed.get(spec.name) {
                            Some(SettingValue::Bool(true)) => byte |= bit,
                            Some(_) => byte &= !bit,
                            None => {}
                        }
                    }
                    bytes = (byte != 0).then(|| [byte].into());
                }
                _ => {}
            }
            if field.bit != 0 {
                has = if bytes.is_some() { has | field.bit } else { has & !field.bit };
            }
            out.extend_from_slice(bytes.as_deref().unwrap_or(&[]));
        }
        out[at] = has;
    }
}

fn setting(bit: u8, spec: SettingSpec, kind: FieldKind) -> Field {
    Field { bit, holds: Holds::Setting(spec, kind) }
}

/// The tie of a void, barrier or path (AuScVoid::operator<<, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:23032-23046; AuScBarrier and AuScPath, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:25086-25100, 24100-24110): the part state in the has-what byte's low bits, m_PartId
/// at 0x80.
fn tie(mask: u8) -> Schema {
    Schema { in_byte: Some((int("assoc_state", 0.0, f64::from(mask)), mask)), fields: vec![setting(0x80, PART_REF, FieldKind::U16)] }
}

/// AuScRoomVoid::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:23773-23801) from part version
/// 0x10: m_GravityType in the low nibble, m_GravityUp, m_Access.
fn room_void() -> Schema {
    Schema {
        in_byte: Some((choice("gravity", GRAVITY), 0x0f)),
        fields: vec![setting(0x10, spec("gravity_up", SettingKind::Vec3), FieldKind::Point), setting(0x40, int("access", 0.0, 255.0), FieldKind::U8)],
    }
}

/// AuScDoor::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:11521-11554) from part version 0x0E,
/// after the silhouette: m_DoorBits (DOORBIT_InitLocked, DOORBIT_RemoteSpacecraft, DOORBIT_RemoteVehicle;
/// OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4530-4532), m_StopName, the two operator locations, m_Access.
/// From 0x12 a u16 part id may follow (has-what 0x20), which the game reads and drops.
fn door() -> Schema {
    let skip_point = |bit| Field { bit, holds: Holds::Nothing(|r, _| r.skip(24)) };
    Schema {
        in_byte: None,
        fields: vec![
            Field { bit: 0x01, holds: Holds::Flags(DOOR_FLAGS) },
            setting(0x02, spec("door_stop", SettingKind::String), FieldKind::Text),
            skip_point(0x04),
            skip_point(0x08),
            setting(0x10, choice("door_access", DOOR_ACCESS), FieldKind::DoorAccess),
        ],
    }
}
const DOOR_FLAGS: &[(SettingSpec, u8)] = &[(flag("door_locked"), 0x01), (flag("door_remote_ship"), 0x02), (flag("door_remote_vehicle"), 0x04)];
const DOOR_ORDER: &[&str] = &["door_access", "door_locked", "door_remote_ship", "door_remote_vehicle", "door_stop"];

/// AuScLift::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12849-12879) after m_Stop and, from
/// 0x13, a settings byte: has-what (the stop count in its low 5 bits), the stops, then m_GravityType at 0x80. What follows
/// (m_GravityUp, the path segments) is kept. The game reads every lift before part version 0x0F as Artificial, whatever is
/// stored (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12878-12879), so there is no gravity to set there.
fn lift(v: u8) -> Schema {
    let stops: fn(&mut Reader, u8) -> Result<(), SohError> = |r, has| {
        (0..has & 0x1f).try_for_each(|_| {
            r.qstring()?;
            r.matrix().map(|_| ())
        })
    };
    let gravity = if v < 0x0f { Field { bit: 0x80, holds: Holds::Nothing(|r, _| r.skip(1)) } } else { setting(0x80, choice("lift_gravity", GRAVITY), FieldKind::U8) };
    Schema { in_byte: None, fields: vec![Field { bit: 0, holds: Holds::Nothing(stops) }, gravity] }
}

/// AuScSite::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:25991-26025): m_Grade, m_Grass,
/// m_Pavement, m_Shrubs, m_TerBlend, m_Trees, m_Rocks.
fn site() -> Schema {
    let fields = ["grade", "grass", "pavement", "shrubs", "blend", "trees", "rocks"];
    let of = |name: &'static str| CHOICES.iter().find(|c| c.0 == name).map_or(int(name, 0.0, 255.0), |c| choice(name, c.1));
    Schema { in_byte: None, fields: fields.iter().enumerate().map(|(i, name)| setting(1 << i, of(name), FieldKind::U8)).collect() }
}

// ------------------------------------------------------------------ layouts by part type

/// The settings in one region of a part's bytes.
enum Codec {
    Fixed(Vec<Fixed>),
    /// Consecutive records from `at` on; what is before and after them is kept. `order` lists the settings as offered.
    Records { at: usize, records: Vec<Parsed>, end: usize, order: Option<&'static [&'static str]> },
}

impl Codec {
    fn fixed(b: &[u8], fields: &[Fixed]) -> Option<Codec> {
        let fit: Vec<Fixed> = fields.iter().filter(|f| f.fits(b)).copied().collect();
        (!fit.is_empty()).then_some(Codec::Fixed(fit))
    }

    fn records(b: &[u8], at: usize, schemas: Vec<Schema>, order: Option<&'static [&'static str]>) -> Result<Option<Codec>, SohError> {
        let mut r = Reader { data: b, pos: at };
        let records = schemas.into_iter().map(|s| Parsed::read(&mut r, s)).collect::<Result<_, _>>()?;
        Ok(Some(Codec::Records { at, records, end: r.pos, order }))
    }

    /// The settings with their values, as offered.
    fn read(&self, b: &[u8]) -> Result<Vec<(SettingSpec, SettingValue)>, SohError> {
        match self {
            Codec::Fixed(fields) => fields.iter().map(|f| Ok((f.spec, f.get(b)?))).collect(),
            Codec::Records { records, order, .. } => {
                let mut all = vec![];
                records.iter().for_each(|p| p.each(|spec, v| all.push((spec, v))));
                if let Some(order) = order {
                    all.sort_by_key(|(spec, _)| order.iter().position(|n| *n == spec.name));
                }
                Ok(all)
            }
        }
    }

    /// The region with these values, which are checked and all changed.
    fn write(&self, b: &[u8], changed: &Changed) -> Vec<u8> {
        match self {
            Codec::Fixed(fields) => {
                let mut out = b.to_vec();
                fields.iter().for_each(|f| if let Some(v) = changed.get(f.spec.name) { f.put(&mut out, v) });
                out
            }
            Codec::Records { at, records, end, .. } => {
                let mut out = b[..*at].to_vec();
                records.iter().for_each(|p| p.write(&mut out, changed));
                out.extend_from_slice(&b[*end..]);
                out
            }
        }
    }
}

/// The settings whose value changes.
#[derive(Default)]
struct Changed(Vec<(&'static str, SettingValue)>);

impl Changed {
    fn get(&self, name: &str) -> Option<&SettingValue> {
        self.0.iter().find(|(n, _)| *n == name).map(|(_, v)| v)
    }
}

/// A station's or console's posture, module, effect and patient posture, where station_layout puts them.
fn station_fields(ty: u8, v: u8, b: &[u8]) -> Vec<Fixed> {
    let Some(s) = station_layout(ty, v, b) else { return vec![] };
    let effects = station_role(ty).and_then(effects_of);
    [
        s.posture.map(|at| fixed(choice("posture", OPERATOR_POSITION), at, Fmt::U8(0x7f))),
        s.module.map(|at| fixed(int("module", 0.0, 65535.0), at, Fmt::U16)),
        s.effect.zip(effects).map(|(at, n)| fixed(int("effect", 0.0, n - 1.0), at, Fmt::U8(0xff))),
        s.patient_posture.map(|at| fixed(choice("patient_posture", PATIENT_POSITION), at, Fmt::U8(0x7f))),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// CID_Count (OpenShoresMain@063e763 src/lib/global/world/dbcommodity.h:861-862, after CID_Bandage = 673). A spot reads a
/// stored commodity at or below CID_Invalid (0), or from CID_Count up, as CID_Invalid, no commodity
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:18902-18904, 19070-19072), so a value outside 0 to 673
/// reads as 0 here, and a commodity can be set only within that range.
const CID_COUNT: f64 = 674.0;

/// The codec for a part's settings region, by type and version; None when it has none there. Offsets are into the bytes
/// after the geometry, and follow the class's operator<<.
fn codec_for(ty: u8, v: u8, b: &[u8]) -> Result<Option<Codec>, SohError> {
    let color = |at| fixed(spec("color", SettingKind::Color), at, Fmt::Color);
    let angle = |name, at| fixed(SettingSpec { range: Some([0.0, 180.0]), ..spec(name, SettingKind::Angle) }, at, Fmt::Angle);
    let float32 = |name, at| fixed(SettingSpec { range: Some([-F32_MAX, F32_MAX]), ..spec(name, SettingKind::Float) }, at, Fmt::F32);
    let part_id = |at| fixed(PART_REF, at, Fmt::U16);
    let of = |fields: &[Fixed]| Ok(Codec::fixed(b, fields));
    let one = |schema: Schema| if b.is_empty() { Ok(None) } else { Codec::records(b, 0, vec![schema], None) };
    match ty {
        // AuScRoom (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:10306-10323): from 0x10 the light byte is all
        // there is: m_InitLight (low nibble), m_IsSunlit (0x80).
        ROOM if v >= 0x10 => of(&[fixed(choice("light", INTERIOR_LIGHT), 0, Fmt::U8(0x0f)), fixed(flag("sunlit"), 0, Fmt::Bit(0x80))]),
        DOOR if v >= 0x0e => {
            let mut r = Reader::new(b);
            silhouette3d(&mut r, true)?;
            Codec::records(b, r.pos, vec![door()], Some(DOOR_ORDER))
        }
        // m_Stop, then (from 0x13) a settings byte the game reads and drops (OpenShoresMain@063e763
        // src/lib/data/designs/auscparts.cpp:12853-12857), then the lift's record.
        LIFT => {
            let mut r = Reader::new(b);
            r.qstring()?;
            r.skip(usize::from(v >= 0x13))?;
            Codec::records(b, r.pos, vec![lift(v)], None)
        }
        // AuScStatusLifeSupport, AuScPanelFTLDrive and AuScPanelWeapon m_PartId.
        STATUS_LIFE_SUPPORT if v >= 0x0a => of(&[part_id(0)]),
        PANEL_FTL_DRIVE | PANEL_WEAPON if v >= 0x05 => of(&[part_id(0)]),
        ENVIRONMENT_VOID | HULL_VOID => one(tie(0x7f)),
        ROOM_VOID if v >= 0x10 && !b.is_empty() => Codec::records(b, 0, vec![tie(0x7f), room_void()], None),
        ROOM_VOID => one(tie(0x7f)),
        // AuScPost m_Position.
        TROOP_POST | CITIZEN_POST | LIVESTOCK_POST => of(&[fixed(choice("posture", OCCUPANT_POSITION), 0, Fmt::U8(0xff))]),
        // The lenses' m_Color.
        NAV_LIGHT_LENS | LIGHT_LENS => of(&[color(0)]),
        ROTATING_BEACON_LENS | STROBE_LENS if v >= 0x0e => of(&[color(0)]),
        // AuScTurret (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:20804-20826): m_Module after the 152 bytes of
        // axes, pivots, limits and locations, the has-what byte and the gun's pivot and limits.
        TURRET if v >= 0x01 => of(&[fixed(int("module", 0.0, 65535.0), 185, Fmt::U16)]),
        // AuScLightBulb (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:22013-22027): m_Color, m_kL, m_kQ,
        // m_CosInnerCone, m_CosOuterCone.
        LIGHT_BULB => of(&[color(0), float32("fade_linear", 11), float32("fade_square", 15), angle("inner_cone", 19), angle("outer_cone", 23)]),
        PATH_WALK | PATH_LADDER if v >= 0x04 => Codec::records(b, path_tie_offset(b, v)?, vec![tie(0x7f)], None),
        // 0x40 says a silhouette follows.
        BARRIER => one(tie(0x3f)),
        SITE => one(site()),
        // AuScTree and AuScShrub m_PlantCID.
        TREE | SHRUB => of(&[fixed(int("plant", 0.0, 65535.0), 0, Fmt::U16)]),
        // AuScFence m_Style after m_Segment.
        FENCE => of(&[fixed(choice("fence_style", FENCE_STYLE), 48, Fmt::U8(0x7f))]),
        // AuScBerthName m_PartId.
        BERTH_NAME => of(&[part_id(0)]),
        // A placement spot: commodity, rotation and, for the item spot, the switch (AuScItemSpot and
        // AuScVehicleSpot::operator<<, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:18898-18908, 19067-19074).
        ITEM_SPOT | VEHICLE_SPOT => {
            let commodity = Fixed { read: Some(|c| if c > 0.0 && c < CID_COUNT { c } else { 0.0 }), ..fixed(int("commodity", 0.0, CID_COUNT - 1.0), 0, Fmt::I16) };
            let rotation = fixed(spec("rotation", SettingKind::Float), 2, Fmt::F64);
            let switch = fixed(choice("switch", &["Off", "On", "None"]), 10, Fmt::I8);
            of(&[commodity, rotation, switch][..if ty == ITEM_SPOT { 3 } else { 2 }])
        }
        STATION_COMMAND..=CONSOLE_TRANSPORTER | STATION_DESIGNER => of(&station_fields(ty, v, b)),
        _ => Ok(None),
    }
}

/// The bytes a part's settings are in: those after its geometry.
fn region(p: &Part) -> &Bytes {
    match &p.body {
        PartBody::List { suffix: b, .. } | PartBody::Quad { suffix: b, .. } | PartBody::Path(b) => b,
        PartBody::State(s) => &s.rest,
    }
}

fn with_region(p: &Part, b: Bytes) -> Part {
    p.with_body(match &p.body {
        PartBody::List { mesh, .. } => PartBody::List { mesh: mesh.clone(), suffix: b },
        PartBody::Quad { mesh, .. } => PartBody::Quad { mesh: mesh.clone(), suffix: b },
        PartBody::Path(_) => PartBody::Path(b),
        PartBody::State(s) => PartBody::State(Arc::new(StateBody { current: s.current, meshes: s.meshes.clone(), rest: b, memo: OnceLock::new() })),
    })
}

/// None too for a body that doesn't decode at its version.
fn layout_of(p: &Part) -> Option<Codec> {
    (part_kind_of(p.ty) == Some(p.kind())).then(|| codec_for(p.ty, body_version(p), region(p)).ok().flatten()).flatten()
}

// ------------------------------------------------------------------ reading

/// The settings this part has with their values, as offered; none when its layout isn't known. Decoded once a part.
pub fn read_settings(p: &Part) -> &[(SettingSpec, SettingValue)] {
    p.memo.get_or_init(Box::default).settings.get_or_init(|| layout_of(p).and_then(|c| c.read(region(p)).ok()).unwrap_or_default().into())
}

pub fn setting_of<'a>(p: &'a Part, name: &str) -> Option<&'a SettingValue> {
    read_settings(p).iter().find(|(s, _)| s.name == name).map(|(_, v)| v)
}

/// Whether the part stores a part reference at its type and version, following the walker in format/parts.rs.
fn has_ref_field(p: &Part) -> bool {
    let v = body_version(p);
    match p.ty {
        ENVIRONMENT_VOID | HULL_VOID | ROOM_VOID | BARRIER => p.kind() == PartKind::List && !region(p).is_empty(),
        STATUS_LIFE_SUPPORT => v >= 0x0a,
        PANEL_FTL_DRIVE | PANEL_WEAPON => v >= 0x05,
        BERTH_NAME => true,
        PATH_WALK | PATH_LADDER => v >= 0x04,
        _ => false,
    }
}

/// False when the part stores a part reference that can't be read (its bytes don't decode at its version), so it can't be
/// told what it names.
pub fn refs_readable(p: &Part) -> bool {
    !has_ref_field(p) || read_settings(p).iter().any(|(s, _)| s.kind == SettingKind::PartRef)
}

/// Every non-zero part reference among this part's settings, by the setting's name.
pub fn part_refs(p: &Part) -> impl Iterator<Item = (&'static str, PartId)> + '_ {
    read_settings(p).iter().filter(|(s, v)| s.kind == SettingKind::PartRef && v.num() != 0.0).map(|(s, v)| (s.name, PartId(v.num() as u16)))
}

// ------------------------------------------------------------------ writing

/// A value as an error message shows it: numbers and booleans as they are, text in quotes, anything else as JSON.
fn shown(v: &Value) -> String {
    match v {
        Value::Num(x) => to_js_string(*x),
        Value::Bool(b) => b.to_string(),
        Value::Str(s) => format!("'{s}'"),
        Value::Wtf16(u) => format!("'{}'", Key::from_units(u)),
        Value::Undef => "undefined".to_owned(),
        v => stringify(v, None),
    }
}

/// A caller's value as the setting holds it, or why it is wrong for it, after the value itself ("9 is not a choice (0–4)").
fn checked(s: &SettingSpec, v: &Value) -> Result<SettingValue, String> {
    let it = || shown(v);
    let [min, max] = s.range.unwrap_or([f64::NEG_INFINITY, f64::INFINITY]);
    let range = || format!("({}–{})", to_js_string(min), to_js_string(max));
    let number = if let Value::Num(x) = v { Some(*x).filter(|x| x.is_finite()) } else { None };
    let three = || match v {
        Value::List(l) => <[&Value; 3]>::try_from(l.iter().collect::<Vec<_>>()).ok().and_then(|l| {
            let [Value::Num(a), Value::Num(b), Value::Num(c)] = l else { return None };
            Some([*a, *b, *c]).filter(|q| q.iter().all(|x| x.is_finite()))
        }),
        _ => None,
    };
    match s.kind {
        SettingKind::Bool => if let Value::Bool(b) = v { Ok(SettingValue::Bool(*b)) } else { Err(format!("{} is not true or false", it())) },
        SettingKind::String => match v {
            Value::Str(t) => Ok(SettingValue::Text(t.as_str().into())),
            Value::Wtf16(u) => Ok(SettingValue::Text(Key::from_units(u))),
            _ => Err(format!("{} is not text", it())),
        },
        SettingKind::Int | SettingKind::PartRef => {
            let whole = number.filter(|x| x.fract() == 0.0);
            match (whole.filter(|x| (min..=max).contains(x)), s.choices) {
                (Some(x), _) => Ok(SettingValue::Num(x)),
                (None, Some(choices)) => {
                    let names: Vec<String> = choices.iter().enumerate().map(|(i, c)| format!("{i} {c}")).collect();
                    Err(format!("{} is not a choice {}: {}", it(), range(), names.join(", ")))
                }
                (None, None) if s.kind == SettingKind::PartRef => Err(format!("{} is not a part id (0 for none, up to {})", it(), to_js_string(max))),
                (None, None) if whole.is_none() => Err(format!("{} is not a whole number {}", it(), range())),
                (None, None) => Err(format!("{} is out of range {}", it(), range())),
            }
        }
        SettingKind::Float => match number {
            None => Err(format!("{} is not a number", it())),
            Some(x) if !(min..=max).contains(&x) => Err(format!("{} is out of range {}", it(), range())),
            Some(x) => Ok(SettingValue::Num(x)),
        },
        SettingKind::Angle => match number {
            None => Err(format!("{} is not an angle in degrees", it())),
            Some(x) if !(0.0..=180.0).contains(&x) => Err(format!("{} is out of range (0–180 degrees)", it())),
            Some(x) => Ok(SettingValue::Num(x)),
        },
        SettingKind::Color => three().filter(|c| c.iter().all(|c| (0.0..=1.0).contains(c))).map(SettingValue::Vec3).ok_or_else(|| format!("{} is not a color: [red, green, blue], each from 0 to 1", it())),
        SettingKind::Vec3 => three().map(SettingValue::Vec3).ok_or_else(|| format!("{} is not a point: [x, y, z] numbers", it())),
    }
}

/// The start of an error about one setting: "part 12 (Door): setting 'door_access'".
pub fn setting_error(p: &Part, name: &str) -> String {
    format!("part {} ({}): setting '{name}'", p.id, part_type_name(p.ty))
}

/// The game's own name for each setting: the member of the part class that stores it (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.h), or for a door's flags the DOOR_BIT enumerator (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.h:4530-4532). The settings keep their own names (inherited from the add-on);
/// `write_settings` also takes the game's, with or without its `m_` prefix. One game name can stand for two settings of
/// different part types (a lift's lift_gravity and a room void's gravity are both m_GravityType), never for two of one
/// type. Left out: the light cones, which the game stores as cosines and the settings hold in degrees, so the game's name
/// would suggest the wrong unit; and the placement spots' settings (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.h:8631-8633).
pub const SETTING_ALIASES: &[(&str, &str)] = &[
    ("light", "m_InitLight"),                       // AuScRoom (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4116)
    ("sunlit", "m_IsSunlit"),                       // AuScRoom (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4117)
    ("door_access", "m_Access"),                    // AuScDoor (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4556)
    ("door_locked", "DOORBIT_InitLocked"),          // AuScDoor m_DoorBits (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4530)
    ("door_remote_ship", "DOORBIT_RemoteSpacecraft"), // (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4531)
    ("door_remote_vehicle", "DOORBIT_RemoteVehicle"), // (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4532)
    ("door_stop", "m_StopName"),                    // AuScDoor (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4561)
    ("lift_gravity", "m_GravityType"),              // AuScLift (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:5043)
    ("gravity", "m_GravityType"),                   // AuScRoomVoid (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:11874)
    ("gravity_up", "m_GravityUp"),                  // AuScRoomVoid (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:11875)
    ("access", "m_Access"),                         // AuScRoomVoid (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:11873)
    ("assoc_part", "m_PartId"),                     // AuScVoid, AuScBarrier, AuScPath (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:11519, 12008, 12466), panels and status displays
    ("assoc_state", "m_PartState"),                 // AuScVoid, AuScBarrier, AuScPath (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:11520, 12009, 12467)
    ("posture", "m_Position"),                      // AuScStation, AuScPost (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:6409, 8172)
    ("module", "m_Module"),                         // AuScStation, AuScConsole, AuScTurret (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:6406, 7361, 10061)
    ("effect", "m_WhichEffect"),                    // the engineer, fire-control and transporter stations and consoles (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:6616, 6692, 7201)
    ("patient_posture", "m_PatientPos"),            // AuScStationMedic (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:6854)
    ("color", "m_Color"),                           // the lenses and AuScLightBulb (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:9599, 9695, 9793, 9912, 10805)
    ("fade_linear", "m_kL"),                        // AuScLightBulb (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:10806)
    ("fade_square", "m_kQ"),                        // AuScLightBulb (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:10807)
    ("grade", "m_Grade"),                           // AuScSite (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:12868)
    ("grass", "m_Grass"),                           // (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:12869)
    ("pavement", "m_Pavement"),                     // (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:12870)
    ("rocks", "m_Rocks"),                           // (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:12871)
    ("shrubs", "m_Shrubs"),                         // (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:12872)
    ("blend", "m_TerBlend"),                        // (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:12873)
    ("trees", "m_Trees"),                           // (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:12874)
    ("plant", "m_PlantCID"),                        // AuScTree, AuScShrub
    ("fence_style", "m_Style"),                     // AuScFence
];

fn alias(name: &str) -> Option<&'static str> {
    SETTING_ALIASES.iter().find(|(n, _)| *n == name).map(|(_, a)| *a)
}

/// Whether `key` is the game's name `field`, with or without its `m_` prefix.
fn names_field(key: &str, field: &str) -> bool {
    key == field || field.strip_prefix("m_") == Some(key)
}

/// These values with each setting named by its own name (the game's name becomes the setting's), for this part's settings.
/// Names that are neither are kept as they are, for `write_settings` to refuse. Refused when a setting is given twice, by
/// both names.
pub fn setting_values_by_name(p: &Part, values: &Map) -> Result<Map, SohError> {
    let specs = read_settings(p);
    let mut out = Map::new();
    let mut given: Vec<(Key, &Key)> = vec![];
    for (key, v) in values.iter() {
        let own = |k: &str| specs.iter().any(|(s, _)| s.name == k);
        let name = match key.as_str() {
            Some(k) if !own(k) => specs.iter().find(|(s, _)| alias(s.name).is_some_and(|a| names_field(k, a))).map_or_else(|| key.clone(), |(s, _)| s.name.into()),
            _ => key.clone(),
        };
        if let Some((_, before)) = given.iter().find(|(n, _)| *n == name) {
            return Err(SohError::new(format!("{}: given twice, as '{before}' and as '{key}' (the setting's game field name)", setting_error(p, &name.to_string()))));
        }
        out.insert_key(name.clone(), v.clone());
        given.push((name, key));
    }
    Ok(out)
}

/// A new part with these settings changed. Only settings whose value differs from what the part holds are written; every
/// other byte is kept. A setting can be named by its own name or by the game's.
pub fn write_settings(p: &Part, values: &Map) -> Result<Part, SohError> {
    let Some(codec) = layout_of(p) else {
        return Err(SohError::new(format!("{} has no settings that can be changed at part version 0x{:x}", describe_part(p), body_version(p))));
    };
    let settings = read_settings(p);
    let given = setting_values_by_name(p, values)?;
    let mut changed = Changed::default();
    for (name, v) in given.iter() {
        let Some((spec, now)) = settings.iter().find(|(s, _)| name == s.name) else {
            let all: Vec<String> = settings.iter().map(|(s, _)| alias(s.name).map_or_else(|| s.name.to_owned(), |a| format!("{} (game field {a})", s.name))).collect();
            return Err(SohError::new(format!("{}: there is no such setting; its settings are {}", setting_error(p, &name.to_string()), all.join(", "))));
        };
        if same_as_given(now, v) {
            continue;
        }
        let v = checked(spec, v).map_err(|why| SohError::new(format!("{}: {why}", setting_error(p, spec.name))))?;
        changed.0.push((spec.name, v));
    }
    if p.ty == DOOR {
        decor_door_stop(p, &given, &mut changed)?;
    }
    if changed.0.is_empty() {
        return Ok(p.with_body(p.body.clone()));
    }
    let b = region(p);
    Ok(with_region(p, kept_bytes(b, codec.write(b, &changed))))
}

/// Whether a caller's value is the one the part has, before it is checked: one a file stored out of range can be sent back.
fn same_as_given(now: &SettingValue, v: &Value) -> bool {
    match (now, v) {
        (SettingValue::Num(a), Value::Num(b)) => same_number(*a, *b),
        (SettingValue::Bool(a), Value::Bool(b)) => a == b,
        (SettingValue::Text(a), Value::Str(b)) => a == b.as_str(),
        (SettingValue::Text(a), Value::Wtf16(b)) => a.to_units()[..] == b[..],
        (SettingValue::Vec3(a), Value::List(b)) => b.len() == 3 && a.iter().zip(b).all(|(a, b)| matches!(b, Value::Num(b) if same_number(*a, *b))),
        _ => false,
    }
}

/// A decor door has no stop name in the in-game designer: giving a door a decor access clears its stop name
/// (AuScDoor::SetDoorProperties, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:11940-11941), and a decor door
/// can't be given one (CanChangeStopName and SetStopName, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:12211-12219). The game ignores the name quietly; here it is refused, so the caller
/// knows. A stop name read from a file is kept until the access is set.
fn decor_door_stop(p: &Part, given: &Map, changed: &mut Changed) -> Result<(), SohError> {
    let sets_access = given.get("door_access");
    let access = match sets_access {
        Some(Value::Num(x)) => Some(*x),
        Some(_) => None,
        None => setting_of(p, "door_access").map(SettingValue::num),
    };
    if !access.is_some_and(|a| a == 5.0 || a == 6.0) {
        return Ok(());
    }
    let gives_stop = match given.get("door_stop") {
        Some(Value::Str(s)) => !s.is_empty(),
        Some(Value::Wtf16(_)) => true,
        _ => false,
    };
    if gives_stop {
        return Err(SohError::new(format!("{}: a door with Decor access can't have a stop name, as in the game's designer", setting_error(p, "door_stop"))));
    }
    let none = SettingValue::Text("".into());
    if sets_access.is_some() && setting_of(p, "door_stop").is_some_and(|s| *s != none) {
        changed.0.retain(|(n, _)| *n != "door_stop");
        changed.0.push(("door_stop", none));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::parts::part_kind_of;
    use crate::model::testing::*;

    fn map(l: &[(&str, Value)]) -> Map {
        let mut m = Map::new();
        l.iter().for_each(|(k, v)| drop(m.insert((*k).to_owned(), v.clone())));
        m
    }
    fn n(x: f64) -> Value {
        Value::Num(x)
    }
    fn t(s: &str) -> Value {
        Value::Str(s.to_owned())
    }
    fn put(p: &Part, l: &[(&str, Value)]) -> Part {
        write_settings(p, &map(l)).map(|q| reread(&q)).unwrap_or_else(|e| panic!("{}", e.message))
    }
    fn is(p: &Part, name: &str) -> Value {
        setting_of(p, name).map_or(Value::Undef, SettingValue::to_value)
    }
    /// A part of a type at a version, its fields the shortest zeros its settings are read from (after an RGB color's 1).
    fn blank(ty: u8, v: u8) -> Option<Part> {
        let of = |n: usize| {
            let mut b = vec![0; n];
            if matches!(ty, 54..=56 | 87) {
                b.iter_mut().take(1).for_each(|x| *x = 1);
            }
            match part_kind_of(ty)? {
            PartKind::List => Some(listed(ty, v, &b)),
            PartKind::Quad => Some(plain(9, ty, v, PartBody::Quad { mesh: listed(4, v, &[]).meshes().next()?.clone(), suffix: b.into() })),
            PartKind::Path => Some(plain(9, ty, v, PartBody::Path(b.into()))),
            PartKind::State => Some(state_part(ty, v, 0, &[0], &b)),
            }
        };
        (0..260).filter_map(of).find(|p| !read_settings(p).is_empty())
    }
    /// Another value a setting can have.
    fn other(s: &SettingSpec, now: &SettingValue) -> SettingValue {
        match (s.kind, now) {
            (SettingKind::Bool, SettingValue::Bool(b)) => SettingValue::Bool(!b),
            (SettingKind::String, _) => SettingValue::Text("Deck 7".into()),
            (SettingKind::PartRef, _) => SettingValue::Num(4321.0),
            (SettingKind::Int, now) => s.range.map(|[min, max]| SettingValue::Num(if now.num() >= max || now.num() < min { min } else { now.num() + 1.0 })).unwrap(),
            (SettingKind::Float, _) => SettingValue::Num(2.5),
            (SettingKind::Angle, _) => SettingValue::Num(if (now.num() - 60.0).abs() < 1.0 { 0.0 } else { 60.0 }),
            (SettingKind::Vec3 | SettingKind::Color, _) => SettingValue::Vec3([0.0, 1.0, 0.0]),
            (k, v) => panic!("a {k:?} that is {v:?}"),
        }
    }

    #[test]
    fn every_setting_of_every_type_can_be_changed_alone() {
        let mut types = vec![];
        for v in [0x05, 0x0b, 0x0e, 0x11, 0x12] {
            for ty in 1..=94 {
                let Some(p) = blank(ty, v) else { continue };
                types.push(ty);
                let now = read_settings(&p);
                // What it has, given back, changes no byte.
                let all: Map = now.iter().fold(Map::new(), |mut m, (s, x)| { m.insert(s.name.to_owned(), x.to_value()); m });
                assert_eq!(fields(&write_settings(&p, &all).unwrap()), fields(&p), "type {ty} at 0x{v:x}");
                for (i, (s, x)) in now.iter().enumerate() {
                    let want = other(s, x);
                    let q = write_settings(&p, &map(&[(s.name, want.to_value())])).unwrap_or_else(|e| panic!("{}", e.message));
                    for (j, (t, got)) in read_settings(&q).iter().enumerate() {
                        let good = if i != j { got == &now[j].1 } else if s.kind == SettingKind::Angle { (got.num() - want.num()).abs() < 1e-3 } else { got == &want };
                        assert!(good, "type {ty} at 0x{v:x}: {} set to {want:?}, {} is {got:?}", s.name, t.name);
                    }
                    // The game's name for it does the same.
                    if let Some(a) = alias(s.name) {
                        assert_eq!(fields(&write_settings(&p, &map(&[(a, want.to_value())])).unwrap()), fields(&q));
                    }
                }
            }
        }
        types.sort_unstable();
        types.dedup();
        let have = [5, 6, 9, 11, 13, 19, 20, 21, 24, 29, 32, 34, 39, 40, 42, 54, 55, 56, 57, 63, 71, 72, 73, 74, 77, 79, 80, 81, 82, 83, 84, 87, 92, 93];
        let gone: Vec<_> = have.iter().filter(|t| !types.contains(t)).collect();
        assert!(gone.is_empty(), "no settings read for {gone:?}");
    }

    /// A door of version 0x11: a silhouette of zeros, then these bytes.
    fn door(rest: &[u8]) -> Part {
        state_part(DOOR, 0x11, 0, &[0], &[&[0; 64][..], rest].concat())
    }

    #[test]
    fn a_doors_stop_and_lock_are_stored_only_when_set() {
        let p = door(&[&[4][..], &[1; 24]].concat());
        assert_eq!((is(&p, "door_stop"), is(&p, "door_locked"), is(&p, "door_access")), (t(""), Value::Bool(false), n(0.0)));
        let q = put(&p, &[("door_stop", t("Deck 2")), ("door_locked", Value::Bool(true))]);
        assert_eq!((is(&q, "door_stop"), is(&q, "door_locked"), is(&q, "door_remote_ship")), (t("Deck 2"), Value::Bool(true), Value::Bool(false)));
        assert_eq!(fields(&put(&q, &[("door_stop", t("")), ("door_locked", Value::Bool(false))])), fields(&p));
        // A stored access of 7 or more reads as Standard, and another setting keeps its byte.
        let odd = door(&[0x10, 9]);
        assert_eq!(is(&odd, "door_access"), n(1.0));
        assert_eq!(fields(&put(&odd, &[("door_locked", Value::Bool(true))]))[64..], [0x11, 1, 9]);
        assert_eq!(is(&put(&odd, &[("door_access", n(4.0))]), "door_access"), n(4.0));
        assert!(write_settings(&p, &map(&[("door_access", n(7.0))])).is_err() && write_settings(&p, &map(&[("door_stop", n(5.0))])).is_err());
    }

    #[test]
    fn a_decor_door_has_no_stop_name() {
        let named = put(&door(&[0]), &[("door_stop", t("Deck 2"))]);
        for access in [5.0, 6.0] {
            assert_eq!(is(&put(&named, &[("door_access", n(access))]), "door_stop"), t(""));
        }
        assert_eq!(is(&put(&named, &[("door_access", n(1.0))]), "door_stop"), t("Deck 2"));
        let decor = put(&door(&[0]), &[("door_access", n(5.0))]);
        let why = "part 9 (Door): setting 'door_stop': a door with Decor access can't have a stop name, as in the game's designer";
        assert_eq!(said(write_settings(&decor, &map(&[("door_stop", t("Deck 2"))]))), why);
        assert_eq!(said(write_settings(&door(&[0]), &map(&[("door_access", n(6.0)), ("door_stop", t("Deck 2"))]))), why);
        assert_eq!(is(&put(&decor, &[("door_stop", t(""))]), "door_stop"), t(""));
    }

    #[test]
    fn a_voids_tie_is_stored_with_its_flag() {
        let p = listed(ROOM_VOID, 0x11, &[0, 0]);
        let q = put(&p, &[("assoc_part", n(4321.0))]);
        assert_eq!(fields(&q), [0x80, 0x10, 0xe1, 0]);
        assert_eq!(part_refs(&q).collect::<Vec<_>>(), [("assoc_part", PartId(4321))]);
        assert_eq!(fields(&put(&q, &[("assoc_part", n(0.0))])), fields(&p));
        assert_eq!(part_refs(&p).count(), 0);
        assert!(refs_readable(&p) && refs_readable(&q) && !refs_readable(&listed(ROOM_VOID, 0x11, &[0x80, 1])));
    }

    #[test]
    fn a_spots_commodity_is_one_of_the_list() {
        for ty in [92, 93] {
            let p = blank(ty, 0x12).unwrap();
            let of = |c: i16| {
                let mut b = fields(&p).to_vec();
                b[..2].copy_from_slice(&c.to_be_bytes());
                is(&plain(9, ty, 0x12, PartBody::Quad { mesh: mesh_of(&p).clone(), suffix: b.into() }), "commodity")
            };
            assert_eq!([-1, i16::MIN, 674, i16::MAX, 0, 1, 673].map(of), [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 673.0].map(n), "type {ty}");
            assert_eq!(is(&write_settings(&p, &map(&[("commodity", n(673.0))])).unwrap(), "commodity"), n(673.0));
            for c in [674.0, -1.0, 1.5] {
                assert!(write_settings(&p, &map(&[("commodity", n(c))])).is_err());
            }
        }
    }

    #[test]
    fn what_a_part_cannot_be_set_to_is_refused_with_the_setting_named() {
        let room = listed(ROOM, 0x11, &[0]);
        let why = |v: Value| said(write_settings(&room, &map(&[("light", v)])));
        assert!([n(99.0), t("bright"), n(1.5), Value::Null].map(why).iter().all(|w| w.starts_with("part 8 (Room): setting 'light': ")));
        assert!(said(write_settings(&room, &map(&[("nope", n(1.0))]))).starts_with("part 8 (Room): setting 'nope': there is no such setting; its settings are "));
        assert!(said(write_settings(&room, &map(&[("light", n(1.0)), ("m_Light", n(2.0))]))).contains("given twice") || alias("light") != Some("m_Light"));
        assert_eq!(said(write_settings(&listed(4, 0x11, &[]), &Map::new())), "part 8 (Hull, type 4) has no settings that can be changed at part version 0x11");
        assert!(read_settings(&listed(4, 0x11, &[])).is_empty());
        // A post's posture and a patient's are other lists than a station's.
        let choices = |name: &str, p: &Part| read_settings(p).iter().find(|(s, _)| s.name == name).and_then(|(s, _)| s.choices).unwrap_or(&[""])[0];
        let post = blank(TROOP_POST, 0x11).unwrap();
        let medic = plain(9, 24, 0x11, PartBody::Quad { mesh: mesh_of(&post).clone(), suffix: vec![0; 52].into() });
        assert_eq!([choices("posture", &post), choices("patient_posture", &medic), choices("posture", &medic)], ["Stand", "Sit", "Sit"]);
    }
}
