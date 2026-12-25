// SPDX-License-Identifier: MIT
//! What a bake of room light changed (interior/room_light.rs), as the companion's surface entry keeps it: `bakedLight: { parts: { "12":
//! [{ state?, turned?, corners }] }, dimmed?: [{ room | part, group, light }] }`. A corner's own glow can't be told from a baked one, so
//! this is the only way back to it.

use super::given::{flag, has_other_keys, id, id_key, list, obj, one_of, text, text_value, word, Out};
use super::layer_copy::deflated;
use super::placed_props::{from_base64, to_base64};
use super::rooms::LIGHTS;
use super::surface_paint::is_base64_text;
use crate::companion::*;
use crate::format::parts::StateId;
use crate::js::json::Map;
use crate::model::args::is_int;
use crate::wire::Value;
use std::sync::Arc;
use zlib_rs::{Inflate, InflateFlush, Status};

/// A stored glow's bytes after its has-what bit (model/commands.rs `glow_bytes_of`).
pub type GlowBytes = [u8; 11];

/// A corner a bake lit: its glow as it was, None for none, and the 16-bit channels the bake left there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BakedCorner {
    pub corner: u32,
    pub before: Option<GlowBytes>,
    pub after: [u16; 3],
}

/// The corners of one mesh, and the mesh's faces as they were: one number each, which a move, a turn and a scale leave alone.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct BakedCorners {
    pub shape: Vec<u8>,
    pub corners: Vec<BakedCorner>,
}

/// The most one mesh's record unpacks to: more corners than any part has.
const MOST_BYTES: usize = 64 << 20;

/// Packed: a count of faces and their numbers, a count of corners, then column by column the steps from corner to corner, whether each had a
/// glow, the three channels' high and low bytes, and the glows there were. Columns of like bytes deflate best.
pub fn pack(b: &BakedCorners) -> String {
    let mut out = vec![];
    let count = |out: &mut Vec<u8>, mut n: u32| {
        while n >= 0x80 {
            out.push(n as u8 | 0x80);
            n >>= 7;
        }
        out.push(n as u8);
    };
    count(&mut out, b.shape.len() as u32);
    out.extend(&b.shape);
    count(&mut out, b.corners.len() as u32);
    let mut last = 0;
    for c in &b.corners {
        count(&mut out, c.corner - last);
        last = c.corner;
    }
    out.extend(b.corners.iter().map(|c| u8::from(c.before.is_some())));
    for k in 0..3 {
        out.extend(b.corners.iter().map(|c| c.after[k].to_be_bytes()[0]));
        out.extend(b.corners.iter().map(|c| c.after[k].to_be_bytes()[1]));
    }
    out.extend(b.corners.iter().filter_map(|c| c.before).flatten());
    let mut all = (out.len() as u32).to_be_bytes().to_vec();
    all.extend(deflated(&out));
    to_base64(&all)
}

/// What `pack` wrote; None for anything else.
pub fn corners_of(packed: &str) -> Option<BakedCorners> {
    let all = from_base64(packed);
    let (len, body) = all.split_first_chunk::<4>()?;
    let len = u32::from_be_bytes(*len) as usize;
    // Deflate's best is 1032 to 1.
    if len > MOST_BYTES || len > body.len().saturating_mul(1032) {
        return None;
    }
    let mut out = vec![0; len + 1];
    let mut z = Inflate::new(false, 15);
    let status = z.decompress(body, &mut out, InflateFlush::Finish).ok()?;
    if status != Status::StreamEnd || z.total_out() != len as u64 {
        return None;
    }
    out.truncate(len);
    let mut left = &out[..];
    let shapes = count_of(&mut left)? as usize;
    let shape = taken(&mut left, shapes)?.to_vec();
    let n = count_of(&mut left)? as usize;
    // Each has a byte in eight columns at least.
    if n > left.len() / 8 {
        return None;
    }
    let mut at = 0u32;
    let mut places = Vec::with_capacity(n);
    for i in 0..n {
        let step = count_of(&mut left)?;
        if i > 0 && step == 0 {
            return None;
        }
        at = at.checked_add(step)?;
        places.push(at);
    }
    let had = taken(&mut left, n)?;
    let mut after = vec![[0u16; 3]; n];
    for k in 0..3 {
        let (high, low) = (taken(&mut left, n)?, taken(&mut left, n)?);
        after.iter_mut().zip(high.iter().zip(low)).for_each(|(a, (h, l))| a[k] = u16::from_be_bytes([*h, *l]));
    }
    let mut corners = Vec::with_capacity(n);
    for i in 0..n {
        let before = if had[i] != 0 { Some(*taken(&mut left, 11)?.first_chunk::<11>()?) } else { None };
        corners.push(BakedCorner { corner: places[i], before, after: after[i] });
    }
    left.is_empty().then_some(BakedCorners { shape, corners })
}

fn taken<'a>(from: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (a, b) = from.split_at_checked(n)?;
    *from = b;
    Some(a)
}

fn count_of(from: &mut &[u8]) -> Option<u32> {
    let mut n = 0u32;
    for i in 0..5 {
        let b = taken(from, 1)?[0];
        n |= u32::from(b & 0x7f).checked_shl(7 * i)?;
        if b & 0x80 == 0 {
            return Some(n);
        }
    }
    None
}

// ------------------------------------------------------------------ the file

fn read_mesh(v: &Value) -> Option<BakedMesh> {
    let m = obj(v).filter(|m| !has_other_keys(m, &["state", "turned", "corners"]))?;
    let state = match m.get("state") {
        None | Some(Value::Undef) => None,
        s => Some(StateId(is_int(s, 0.0, 255.0)? as u8)),
    };
    let turned = match m.get("turned") {
        None | Some(Value::Undef) => false,
        t => flag(t)?,
    };
    match m.get("corners") {
        Some(Value::Str(s)) if is_base64_text(s) => Some(BakedMesh { state, turned, corners: s.as_str().into() }),
        _ => None,
    }
}

fn read_dimmed(v: &Value) -> Option<Dimmed> {
    let m = obj(v).filter(|m| !has_other_keys(m, &["room", "part", "group", "light"]))?;
    let there = |k: &str| m.get(k).filter(|v| **v != Value::Undef);
    let room = if there("room").is_some() { Some(text(m.get("room"))?) } else { None };
    let part = if there("part").is_some() { Some(id(m.get("part"))?) } else { None };
    (room.is_some() != part.is_some()).then_some(Dimmed { room, part, group: text(m.get("group"))?, light: one_of(m.get("light"), LIGHTS)? })
}

/// Reads the entry's `bakedLight`. What can't be read is left out with a warning: the glow stays on the corners.
pub(super) fn read_baked(v: &Value, warnings: &mut Vec<String>) -> Option<Arc<BakedLight>> {
    if *v == Value::Undef {
        return None;
    }
    let Some(m) = obj(v) else {
        warnings.push("Left out the record of baked room light: it must be { parts, dimmed }. The light stays on the ship, and Clear can't take it off.".to_owned());
        return None;
    };
    let mut out = BakedLight::default();
    for (k, v) in m.get("parts").and_then(obj).into_iter().flat_map(Map::iter) {
        let meshes = list(Some(v)).and_then(|l| l.iter().map(read_mesh).collect::<Option<Vec<_>>>()).filter(|l| !l.is_empty());
        match id_key(k).zip(meshes) {
            Some((id, meshes)) => drop(out.parts.insert(id, meshes)),
            None => warnings.push(format!("Left out the record of the room light baked into part {k}. The light stays on it, and Clear can't take it off.")),
        }
    }
    for v in list(m.get("dimmed")).into_iter().flatten() {
        match read_dimmed(v) {
            Some(x) => out.dimmed.push(x),
            None => warnings.push("Left out the light a room had before a bake set it to Dim.".to_owned()),
        }
    }
    (!out.parts.is_empty() || !out.dimmed.is_empty()).then(|| Arc::new(out))
}

pub(super) fn write_baked(b: &BakedLight) -> Value {
    let mesh = |x: &BakedMesh| {
        let out = Out::new().maybe("state", x.state.map(|s| Value::Num(f64::from(s.0)))).maybe("turned", x.turned.then_some(Value::Bool(true)));
        out.put("corners", Value::Str(x.corners.to_string())).done()
    };
    let parts = super::given::id_record(None, &b.parts, |l| Value::List(l.iter().map(mesh).collect()));
    let dimmed = |x: &Dimmed| {
        let out = Out::new().maybe("room", x.room.as_ref().map(text_value)).maybe("part", x.part.map(|p| Value::Num(f64::from(p.0))));
        out.put("group", text_value(&x.group)).put("light", word(x.light, LIGHTS)).done()
    };
    let all = (!b.dimmed.is_empty()).then(|| Value::List(b.dimmed.iter().map(dimmed).collect()));
    Out::new().put("parts", Value::Obj(parts)).maybe("dimmed", all).done()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_comes_back_as_it_was_and_a_cut_one_is_refused() {
        let corner = |i: u32| BakedCorner { corner: i * 3 + 200 * (i / 7), before: (i % 5 == 0).then_some([1, 255, 255, i as u8, 2, 3, 4, 5, 6, 0, 0]), after: [i as u16 * 301, 65535, 7] };
        let b = BakedCorners { shape: (0..90).collect(), corners: (0..200).map(corner).collect() };
        let packed = pack(&b);
        assert_eq!(corners_of(&packed), Some(b));
        assert_eq!(corners_of(&packed[..packed.len() / 2 / 4 * 4]), None);
        assert_eq!(corners_of(&pack(&BakedCorners::default())), Some(BakedCorners::default()));
    }
}
