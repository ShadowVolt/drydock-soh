// SPDX-License-Identifier: MIT
//! What the interior's edits take from a caller: a room by its key or by one of its parts, and the record's own shapes, read
//! by the record's own readers (companion/rooms.rs), so an edit and a file say the same things in the same words.

use crate::api::plain::{self, must_be};
use crate::companion::rooms::{is_rigid, squared, read_box, read_corners, read_gravity, read_light, read_run, read_space, Read};
use crate::companion::{Belongs, Corner, GravityArea, InteriorLight, LightArea, RoomBox, RoomNote, RoomSurfaces, Run, Space, Text, Walked};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::json::Map;
use crate::model::args::{field, quoted, read_field, FromValue};
use crate::model::mat4::Mat4;
use crate::wire::Value;

/// A room: by its key, or by any part it owns, is made of, or is told belongs to it. Tools turn names into keys.
#[derive(Clone, PartialEq, Debug)]
pub enum RoomRef {
    Key(Text),
    Part(PartId),
}

impl FromValue for RoomRef {
    fn from_value(v: &Value, place: &str) -> Result<RoomRef, SohError> {
        match v {
            Value::Num(_) => PartId::from_value(v, place).map(RoomRef::Part),
            Value::Str(_) | Value::Wtf16(_) => Text::from_value(v, place).map(RoomRef::Key),
            _ => Err(must_be(place, "a room's key, like 'room-1', or the id of one of its parts")),
        }
    }
}

/// Null is None: `Option<Option<T>>` in a bag tells a field left out from one given as null.
impl<T: FromValue> FromValue for Option<T> {
    fn from_value(v: &Value, place: &str) -> Result<Option<T>, SohError> {
        if *v == Value::Null { Ok(None) } else { T::from_value(v, place).map(Some) }
    }
}

/// Refuses a field `m` has that isn't one of `keys`.
pub(crate) fn only_fields(m: &Map, keys: &[&str], place: &str) -> Result<(), SohError> {
    match m.iter().find(|(k, _)| !keys.iter().any(|n| k == n)) {
        Some((k, _)) => Err(SohError::new(format!("{place} has no field '{k}'; it takes {}", keys.join(", ")))),
        None => Ok(()),
    }
}

/// A field that has to be there.
pub(crate) fn needed<T: FromValue>(m: &Map, k: &str, place: &str) -> Result<T, SohError> {
    read_field(m, k, place)?.ok_or_else(|| SohError::new(format!("{place} needs its {k}")))
}

/// A struct read from a caller's object by the names beside its fields. What stands under `needs` has to be there; what
/// stands under `may` is an Option, None when it was left out. Any other field is refused by name.
/// ```ignore
/// bag! {
///     /// How a thing is made.
///     pub struct ThingSpec { needs { room: RoomRef = "room" } may { width_ft: f64 = "widthFt" } }
/// }
/// ```
macro_rules! bag {
    ($(#[$m:meta])* pub struct $n:ident {
        $(needs { $($(#[$rm:meta])* $r:ident: $rt:ty = $rk:literal),+ $(,)? })?
        $(may { $($(#[$fm:meta])* $f:ident: $t:ty = $k:literal),+ $(,)? })?
    }) => {
        $(#[$m])*
        #[derive(Clone)]
        pub struct $n {
            $($($(#[$rm])* pub $r: $rt,)+)?
            $($($(#[$fm])* pub $f: Option<$t>,)+)?
        }

        impl $crate::model::args::FromValue for $n {
            fn from_value(v: &$crate::wire::Value, place: &str) -> Result<$n, $crate::format::errors::SohError> {
                let m = $crate::api::plain::object(v, place)?;
                $crate::interior::given::only_fields(m, &[$($($rk,)+)? $($($k,)+)?], place)?;
                Ok($n {
                    $($($r: $crate::interior::given::needed(m, $rk, place)?,)+)?
                    $($($f: $crate::model::args::read_field(m, $k, place)?,)+)?
                })
            }
        }
    };
}

pub(crate) use bag;

/// Sets of names (`named!`) that a caller gives as text.
macro_rules! by_name {
    ($($t:ty),+ $(,)?) => {
        $(impl $crate::model::args::FromValue for $t {
            fn from_value(v: &$crate::wire::Value, place: &str) -> Result<$t, $crate::format::errors::SohError> {
                let got = if let $crate::wire::Value::Str(s) = v { <$t>::from_name(s) } else { None };
                got.ok_or_else(|| $crate::api::plain::must_be(place, &format!("one of {}", <$t>::ALL.iter().map(|x| format!("'{}'", x.name())).collect::<Vec<_>>().join(", "))))
            }
        })+
    };
}

pub(crate) use by_name;

/// What the record's reader says of a value, as a refusal.
fn said<T>(r: Read<T>) -> Result<T, SohError> {
    r.map_err(SohError::new)
}

macro_rules! by_record {
    ($($t:ty: $read:expr),+ $(,)?) => {
        $(impl FromValue for $t {
            fn from_value(v: &Value, place: &str) -> Result<$t, SohError> {
                #[allow(clippy::redundant_closure_call)]
                said(($read)(v, place))
            }
        })+
    };
}

by_record! {
    Space: |v, p| read_space(Some(v), p),
    Run: |v, p| read_run(Some(v), p),
    GravityArea: read_gravity,
    LightArea: read_light,
}

/// A closed outline of three corners or more.
#[derive(Clone, PartialEq, Debug)]
pub struct Outline(pub Vec<Corner>);

impl FromValue for Outline {
    fn from_value(v: &Value, place: &str) -> Result<Outline, SohError> {
        said(read_corners(Some(v), place, 3)).map(Outline)
    }
}

impl FromValue for RoomBox {
    fn from_value(v: &Value, place: &str) -> Result<RoomBox, SohError> {
        said(read_box(Some(v)))?.ok_or_else(|| must_be(place, "{ min, max }"))
    }
}

/// A placement: a proper turn and a move. A place that is scaled, sheared or mirrored is refused; one typed to six digits is squared up, or
/// what it is off by would add up from move to move until the record's reader refused the room.
impl FromValue for Mat4 {
    fn from_value(v: &Value, place: &str) -> Result<Mat4, SohError> {
        is_rigid(Some(v)).map(|m| squared(&m)).ok_or_else(|| must_be(place, "a turn and a move: 16 finite numbers, a 4x4 matrix row by row, not scaled or mirrored"))
    }
}

/// `'seen'`, a space of its own, or null for a look-only room.
impl FromValue for Walked {
    fn from_value(v: &Value, place: &str) -> Result<Walked, SohError> {
        Ok(match v {
            Value::Null => Walked::Nowhere,
            Value::Str(s) if s == "seen" => Walked::Seen,
            v => Walked::Space(Box::new(Space::from_value(v, place)?)),
        })
    }
}

impl FromValue for InteriorLight {
    fn from_value(v: &Value, place: &str) -> Result<InteriorLight, SohError> {
        match v {
            Value::Str(s) if s == "Bright" => Ok(InteriorLight::Bright),
            Value::Str(s) if s == "Dim" => Ok(InteriorLight::Dim),
            Value::Str(s) if s == "Dark" => Ok(InteriorLight::Dark),
            v => Err(must_be(place, &format!("'Bright', 'Dim' or 'Dark', not {}", quoted(Some(v))))),
        }
    }
}

/// `{ floor, walls, ceiling }`, each 'plain' or 'none'. All three have to be there.
impl FromValue for RoomSurfaces {
    fn from_value(v: &Value, place: &str) -> Result<RoomSurfaces, SohError> {
        let m = plain::object(v, place)?;
        only_fields(m, &["floor", "walls", "ceiling"], place)?;
        let plain = |k: &str| match field(m, k) {
            Some(Value::Str(s)) if s == "plain" => Ok(true),
            Some(Value::Str(s)) if s == "none" => Ok(false),
            _ => Err(must_be(&format!("{place}.{k}"), "'plain' or 'none'")),
        };
        Ok(RoomSurfaces { floor: plain("floor")?, walls: plain("walls")?, ceiling: plain("ceiling")? })
    }
}

impl FromValue for RoomNote {
    fn from_value(v: &Value, place: &str) -> Result<RoomNote, SohError> {
        let m = plain::object(v, place)?;
        only_fields(m, &["text", "pictures"], place)?;
        Ok(RoomNote { text: needed(m, "text", place)?, pictures: read_field(m, "pictures", place)?.unwrap_or_default() })
    }
}

impl FromValue for Belongs {
    fn from_value(v: &Value, place: &str) -> Result<Belongs, SohError> {
        let m = plain::object(v, place)?;
        only_fields(m, &["add", "remove"], place)?;
        Ok(Belongs { add: read_field(m, "add", place)?.unwrap_or_default(), remove: read_field(m, "remove", place)?.unwrap_or_default() })
    }
}
