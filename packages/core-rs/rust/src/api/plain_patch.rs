// SPDX-License-Identifier: MIT
//! What changed from one design to another in the plain form of model/patch.ts: `diffDesign` and `patchDesign` of the api, for
//! hosts that still send it (SWITCH.md), and the harness's streams. The byte form is api/ops/mirror.rs.

use super::plain_in::{check_part, field, int, kept, opt, part, raw, units, Res};
use crate::format::design::{Design, DesignHead};
use crate::format::header::{decode_header, head_rest};
use crate::format::parts::{Part, PartId, PartList};
use crate::format::view::{self, bytes, num, object};
use crate::js::json::Map;
use crate::js::jsnum::to_js_string;
use crate::model::patch::{diff_design, patch_design};
use crate::rev::Rev;
use crate::wire::{encode, SohError, Value};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Parts that patches gave, by content: one that comes again is the very same `Arc`.
#[derive(Default)]
pub struct PartsGiven(HashMap<Vec<u8>, Arc<Part>>);

/// The part a step gave: the very one `base` or an earlier step had when it is equal.
fn part_given(v: &Value, base: Option<&Design>, given: &mut PartsGiven) -> Res<Arc<Part>> {
    let key = encode(v);
    if let (Some(d), Value::Obj(m)) = (base, v) {
        if let Some(p) = d.parts.held(PartId(int(field(m, "id"))?)) {
            if encode(&view::part(p)?) == key {
                return Ok(p.clone());
            }
        }
    }
    if let Some(p) = given.0.get(&key) {
        return Ok(p.clone());
    }
    let p = Arc::new(part(v)?);
    given.0.insert(key, p.clone());
    Ok(p)
}

/// The design a patch makes of another. What equals `base`'s own, or was given before, is that very one.
pub fn with_patch(before: &Arc<Design>, patch: &Map, base: Option<&Design>, mut given: Option<&mut PartsGiven>) -> Res<Arc<Design>> {
    let head = match field(patch, "head") {
        Value::Obj(h) => Some(head(&before.head, h, base.map(|d| &*d.head))?),
        _ => None,
    };
    let parts = match field(patch, "parts") {
        Value::List(l) => {
            let items = l.iter().map(|p| match (p, &mut given) {
                (Value::Num(i), _) => before.parts.get(*i as usize).cloned().ok_or_else(|| SohError::arg("a patch for another design")),
                (p, Some(given)) => part_given(p, base, given),
                (p, None) => part(p).map(Arc::new),
            });
            Some(before.parts.after(items.collect::<Res<Vec<_>>>()?.into()))
        }
        _ => None,
    };
    if head.is_none() && parts.is_none() {
        return Ok(before.clone());
    }
    Ok(Arc::new(Design { rev: Rev::mint(), head: head.unwrap_or_else(|| before.head.clone()), parts: parts.unwrap_or_else(|| before.parts.clone()), memo: OnceLock::new() }))
}

fn head(shown: &DesignHead, h: &Map, base: Option<&DesignHead>) -> Res<Arc<DesignHead>> {
    let mut out = shown.clone();
    let own = |b: crate::format::binary::Bytes, of: fn(&DesignHead) -> &crate::format::binary::Bytes| base.map(of).filter(|x| **x == b).cloned().unwrap_or(b);
    for (k, v) in h.iter() {
        match k.as_str().unwrap_or_default() {
            "name" => out.name = opt(v, units)?,
            "archName" => out.arch_name = opt(v, units)?,
            "pre" => out.pre = own(kept(v)?, |h| &h.pre),
            "tail" => out.tail = own(kept(v)?, |h| &h.tail),
            "headRest" => {
                let b = raw(v)?;
                // A step's bytes and its palette are objects of its own, whatever an earlier step gave: only a part is one again.
                out.header = match base.filter(|h| head_rest(&h.header)[..] == *b) {
                    Some(h) => h.header.clone(),
                    None => Arc::new(decode_header(b)?),
                };
            }
            // They are read out of headRest.
            "palette" | "verState" => {}
            k => return Err(SohError::arg(format!("a patch of the design's {k}"))),
        }
    }
    Ok(Arc::new(out))
}

/// The design a patch makes of another, both as plain values have them.
pub fn patched(before: &Arc<Design>, patch: &Map) -> Res<Arc<Design>> {
    if let Value::List(l) = field(patch, "parts") {
        for p in l {
            match p {
                Value::Num(i) if i.fract() == 0.0 && *i >= 0.0 && *i < before.parts.len() as f64 => {}
                Value::Num(i) => return Err(SohError::new(format!("the patch is for another design: it names part index {} of {}", to_js_string(*i), before.parts.len()))),
                p => check_part(p)?,
            }
        }
    }
    with_patch(before, patch, None, None)
}

/// What changed from one design to another as model/patch.ts gives it: the design's fields that are another object, whole,
/// and each part as its place in the old list or as itself.
/// It is read from the design that model/patch.rs makes of `before` with the patch to `after`, so each step checks that too.
pub fn patch(before: &Arc<Design>, after: &Arc<Design>) -> Res<Value> {
    let sent = patch_design(before, &diff_design(before, after))?;
    let after = &sent;
    if before.rev == after.rev {
        return Ok(Value::Obj(Map::new()));
    }
    let (a, b) = (&before.head, &after.head);
    let mut head = Map::new();
    if !Arc::ptr_eq(a, b) {
        let mut put = |k: &str, other: bool, v: &dyn Fn() -> Value| {
            if other {
                head.insert(k.to_owned(), v());
            }
        };
        let header = !Arc::ptr_eq(&a.header, &b.header);
        let whole = view::design(b, std::iter::empty())?;
        let from = |k: &str| match &whole {
            Value::Obj(m) => m.get(k).cloned().unwrap_or(Value::Undef),
            _ => Value::Undef,
        };
        put("name", a.name != b.name, &|| from("name"));
        put("archName", a.arch_name != b.arch_name, &|| from("archName"));
        put("verState", a.header.ver_state != b.header.ver_state, &|| from("verState"));
        put("headRest", header, &|| bytes(&head_rest(&b.header)));
        put("palette", header, &|| from("palette"));
        put("pre", !Arc::ptr_eq(&a.pre, &b.pre), &|| from("pre"));
        put("tail", !Arc::ptr_eq(&a.tail, &b.tail), &|| from("tail"));
    }
    Ok(object([("head", if head.is_empty() { Value::Undef } else { Value::Obj(head) }), ("parts", parts_patch(&before.parts, &after.parts)?)]))
}

fn parts_patch(a: &PartList, b: &PartList) -> Res<Value> {
    if a.iter().map(|p| p.rev).eq(b.iter().map(|p| p.rev)) {
        return Ok(Value::Undef);
    }
    let mut places = HashMap::new();
    a.iter().enumerate().for_each(|(i, p)| {
        places.entry(p.rev).or_insert(i);
    });
    b.iter().map(|p| places.get(&p.rev).map_or_else(|| view::part(p), |i| Ok(num(*i as f64)))).collect::<Res<Vec<_>>>().map(Value::List)
}
