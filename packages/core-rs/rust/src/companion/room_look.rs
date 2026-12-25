// SPDX-License-Identifier: MIT
//! How a room's plain surfaces, and what Drydock makes for a joint, are textured: `look: { feet, floor, ceiling, plain? }` of a room's or link's
//! record, the feet a tile and the palette slots it began with; `plain` when walls, floor and ceiling have one flat color and no texture. A record without it is from before this was kept: its surfaces have 2 ft a
//! tile and slot 0, and keep them. It is one of the keys beside the record's fields (`extra`), which a version that doesn't know it writes
//! back as it was; such a version makes the surfaces of a room it changes by the old rule, and the next one that knows it by this.

use crate::companion::Extra;
use crate::js::json::Map;
use crate::wire::Value;
use std::sync::Arc;

const KEY: &str = "look";

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RoomLook {
    /// Feet a tile: it goes along with a scale of the whole ship.
    pub feet: f64,
    pub floor: u8,
    pub ceiling: u8,
    /// One flat color everywhere (build/fresh_look.rs PLAIN); floor and ceiling are 0 then.
    pub plain: bool,
}

/// None for a record without one, and for one that can't be read, which stays as it is.
pub fn look_in(extra: &Extra) -> Option<RoomLook> {
    let Some(Value::Obj(m)) = extra.as_ref()?.get(KEY) else { return None };
    let number = |k: &str| if let Some(Value::Num(x)) = m.get(k) { Some(*x) } else { None };
    let slot = |k: &str| number(k).filter(|x| x.trunc() == *x && (0.0..15.0).contains(x)).map(|x| x as u8);
    Some(RoomLook { feet: number("feet").filter(|x| x.is_finite() && *x > 1e-3)?, floor: slot("floor")?, ceiling: slot("ceiling")?, plain: m.get("plain") == Some(&Value::Bool(true)) })
}

pub fn with_look(extra: Extra, look: &RoomLook) -> Extra {
    let mut one = Map::new();
    one.insert("feet".to_owned(), Value::Num(look.feet));
    one.insert("floor".to_owned(), Value::Num(f64::from(look.floor)));
    one.insert("ceiling".to_owned(), Value::Num(f64::from(look.ceiling)));
    if look.plain {
        one.insert("plain".to_owned(), Value::Bool(true));
    }
    let mut m = extra.as_deref().cloned().unwrap_or_default();
    m.insert(KEY.to_owned(), Value::Obj(one));
    Some(Arc::new(m))
}

/// What a record holds beside its fields with one key set, or without it.
pub(crate) fn with_key(extra: Extra, key: &str, value: Option<Value>) -> Extra {
    if value.is_none() && extra.as_ref().is_none_or(|x| x.get(key).is_none()) {
        return extra;
    }
    let mut m = extra.as_deref().cloned().unwrap_or_default();
    if let Some(v) = value {
        m.insert(key.to_owned(), v);
    } else {
        let mut left = Map::new();
        m.into_entries().into_iter().filter(|(k, _)| k.as_str() != Some(key)).for_each(|(k, v)| drop(left.insert_key(k, v)));
        m = left;
    }
    (!m.is_empty()).then(|| Arc::new(m))
}

/// After the ship was scaled by `s`: its textures keep their places on the faces, so a tile is that much larger.
pub(crate) fn look_scaled(extra: &Extra, s: f64) -> Extra {
    if s == 1.0 {
        return extra.clone();
    }
    look_in(extra).map_or_else(|| extra.clone(), |l| with_look(extra.clone(), &RoomLook { feet: l.feet * s, ..l }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_is_read_back_and_goes_along_with_a_scale() {
        let look = RoomLook { feet: 6.5, floor: 5, ceiling: 0, plain: false };
        let e = with_look(None, &look);
        assert_eq!(look_in(&e), Some(look));
        assert_eq!(look_in(&look_scaled(&e, 2.0)), Some(RoomLook { feet: 13.0, ..look }));
        let flat = RoomLook { floor: 0, plain: true, ..look };
        assert_eq!(look_in(&with_look(e.clone(), &flat)), Some(flat));
        assert!(look_in(&None).is_none() && look_scaled(&None, 2.0).is_none());
    }
}
