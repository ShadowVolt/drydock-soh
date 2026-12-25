// SPDX-License-Identifier: MIT
//! Sketches on the reference pictures and in the world (companion/sketches.ts).

use super::given::{flag, has_other_keys, list, number_after, nums, num_list, obj, str_value, text, text_value, Out};
use crate::companion::Strokes;
use crate::js::json::stringify;
use crate::js::jsnum::to_js_string;
use crate::companion::{Companion, ReferencePlane, Sketch, Text};
use crate::format::errors::SohError;
use crate::model::mat4::Mat4;
use crate::planned::Makers;
use crate::vec3::{Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Why `v` isn't a Sketch, or null when it is one.
pub fn sketch_problem(v: &Value) -> Option<String> {
    read(v).err()
}

/// `v` as a Sketch with fresh arrays, or null when it isn't one.
pub fn read_sketch(v: &Value) -> Option<Sketch> {
    read(v).ok()
}

/// The id a new sketch takes: one above the highest in the companion, its unused entries counted too.
pub fn new_sketch_id(c: &Arc<Companion>) -> Text {
    let number = |t: Option<Text>| t.and_then(|t| number_after(t.as_str()?, "sketch-")).unwrap_or(0.0);
    let unused = c.unused.iter().flat_map(|u| &u.sketches).flatten().map(|s| text(obj(s).and_then(|m| m.get("id"))));
    let most = c.sketches.iter().map(|s| Some(s.id.clone())).chain(unused).map(number).fold(0.0, crate::js::jsnum::js_max);
    format!("sketch-{}", to_js_string(most + 1.0)).into()
}

/// setSketch: adds `s` at the end, or puts it in the place of the sketch with its id.
pub fn set_sketch(c: &Arc<Companion>, s: &Sketch) -> Result<Arc<Companion>, SohError> {
    let at = c.sketches.iter().position(|x| x.id == s.id);
    let old = at.map(|i| &c.sketches[i]);
    let drawn = old.is_none_or(|o| o.on != s.on || !same_strokes(&o.strokes, &s.strokes));
    if drawn && s.locked && old.is_some_and(|o| o.locked) {
        return Err(SohError::new(format!("{} is locked; unlock it to change its strokes", s.id)));
    }
    if let Some(on) = s.on.as_ref().filter(|_| drawn) {
        if !c.references.iter().any(|r| r.id == *on) {
            return Err(SohError::new(format!("there is no reference picture {on} to sketch on")));
        }
    }
    if old.is_some_and(|o| !drawn && o.hidden == s.hidden && o.locked == s.locked) {
        return Ok(c.clone());
    }
    let mut sketches = (*c.sketches).clone();
    match at {
        Some(i) => sketches[i] = s.clone(),
        None => sketches.push(s.clone()),
    }
    Ok(with_sketches(c, sketches))
}

/// removeSketch: takes the sketch with id `id` out, its strokes with it; refused when there is none.
pub fn remove_sketch(c: &Arc<Companion>, id: &Text) -> Result<Arc<Companion>, SohError> {
    if !c.sketches.iter().any(|s| s.id == *id) {
        return Err(SohError::new(format!("there is no sketch with the id {}", stringify(&text_value(id), None))));
    }
    Ok(with_sketches(c, c.sketches.iter().filter(|s| s.id != *id).cloned().collect()))
}

/// The point [right, up] feet from picture `r`'s center, in world feet: origin + right·u + up·v.
pub fn picture_point(r: &ReferencePlane, p: &Vec2) -> Vec3 {
    let (o, u, v) = (&r.origin, &r.u, &r.v);
    std::array::from_fn(|i| o[i] + p[0] * u[i] + p[1] * v[i])
}

/// Whether the sketch is drawn, in the view and in render_view alike: not hidden, and when it is on a picture, the picture is there and shown (a sketch on a hidden picture hides with it, as Blender hides an object's children).
pub fn sketch_shown(s: &Sketch, refs: &[ReferencePlane]) -> bool {
    !s.hidden && s.on.as_ref().is_none_or(|on| refs.iter().find(|r| r.id == *on).is_some_and(|r| r.shown))
}

/// The undo step's name for putting `s` in the place of `old` (null for a new sketch): what changed, with no id.
pub fn sketch_edit_label(old: Option<&Sketch>, s: &Sketch) -> String {
    let Some(old) = old else { return "Draw sketch".to_owned() };
    let what = if old.on != s.on {
        "Change sketch"
    } else if !same_strokes(&old.strokes, &s.strokes) {
        match count(&s.strokes).cmp(&count(&old.strokes)) {
            std::cmp::Ordering::Greater => "Draw sketch",
            std::cmp::Ordering::Less => "Erase sketch",
            std::cmp::Ordering::Equal => "Change sketch",
        }
    } else {
        match (old.hidden != s.hidden, old.locked != s.locked) {
            (true, false) if s.hidden => "Hide sketch",
            (true, false) => "Show sketch",
            (false, true) if s.locked => "Lock sketch",
            (false, true) => "Unlock sketch",
            _ => "Change sketch",
        }
    };
    what.to_owned()
}

/// The sketch's strokes in world feet: a sketch on a picture through the picture's center, right and up as `refs` has them (none when the picture is gone); a world sketch as it is.
pub fn sketch_strokes_world(s: &Sketch, refs: &[ReferencePlane]) -> Vec<Vec<Vec3>> {
    match (&s.strokes, &s.on) {
        (Strokes::World(l), _) => l.clone(),
        (Strokes::Flat(l), Some(on)) => match refs.iter().find(|r| r.id == *on) {
            Some(r) => l.iter().map(|st| st.iter().map(|p| picture_point(r, p)).collect()).collect(),
            None => vec![],
        },
        _ => vec![],
    }
}

/// The companion's sketches after picture `before` became `after`: a sketch on it scaled about the picture's center by the change of its width, so it stays on what it was drawn over (a picture is scaled evenly, and its point at ...
pub fn follow_picture_size(c: &Arc<Companion>, before: &ReferencePlane, after: &ReferencePlane) -> Arc<Companion> {
    let k = after.width_ft / before.width_ft;
    let on_it = |s: &Sketch| s.on.as_ref() == Some(&before.id) && count(&s.strokes) > 0;
    if k == 1.0 || !k.is_finite() || k <= 0.0 || !c.sketches.iter().any(on_it) {
        return c.clone();
    }
    let one = |s: &Sketch| match &s.strokes {
        Strokes::Flat(l) if on_it(s) => Sketch { strokes: Strokes::Flat(l.iter().map(|st| st.iter().map(|p| p.map(|x| x * k)).collect()).collect()), ..s.clone() },
        _ => s.clone(),
    };
    with_sketches(c, c.sketches.iter().map(one).collect())
}

/// The world sketches moved by the affine matrix `m` (a whole-ship move); `c` itself when there are none.
pub fn follow_world_sketches(c: &Arc<Companion>, m: &Mat4) -> Arc<Companion> {
    if !c.sketches.iter().any(|s| matches!(&s.strokes, Strokes::World(l) if !l.is_empty())) {
        return c.clone();
    }
    let at = |p: &Vec3| -> Vec3 { std::array::from_fn(|i| m[4 * i] * p[0] + m[4 * i + 1] * p[1] + m[4 * i + 2] * p[2] + m[4 * i + 3] + 0.0) };
    let one = |s: &Sketch| match &s.strokes {
        Strokes::World(l) => Sketch { strokes: Strokes::World(l.iter().map(|st| st.iter().map(at).collect()).collect()), ..s.clone() },
        _ => s.clone(),
    };
    with_sketches(c, c.sketches.iter().map(one).collect())
}

pub const MAX_SKETCH_STROKES: usize = 4096;
pub const MAX_STROKE_POINTS: usize = 4096;

fn with_sketches(c: &Companion, sketches: Vec<Sketch>) -> Arc<Companion> {
    Arc::new(Companion { sketches: Arc::new(sketches), ..c.clone() })
}

fn count(s: &Strokes) -> usize {
    match s {
        Strokes::Flat(l) => l.len(),
        Strokes::World(l) => l.len(),
    }
}

fn same_strokes(a: &Strokes, b: &Strokes) -> bool {
    match (a, b) {
        (Strokes::Flat(a), Strokes::Flat(b)) => a == b,
        (Strokes::World(a), Strokes::World(b)) => a == b,
        _ => count(a) == 0 && count(b) == 0,
    }
}

/// Strokes of points of `N` numbers.
fn strokes<const N: usize>(l: &[Value]) -> Option<Vec<Vec<[f64; N]>>> {
    let one = |s: &Value| list(Some(s)).filter(|s| (2..=MAX_STROKE_POINTS).contains(&s.len()))?.iter().map(|p| nums(Some(p))).collect();
    l.iter().map(one).collect()
}

/// The sketch, or why it isn't one.
fn read(v: &Value) -> Result<Sketch, String> {
    let m = obj(v).filter(|m| !has_other_keys(m, &["id", "on", "strokes", "hidden", "locked"])).ok_or("a sketch is { id, on, strokes, hidden, locked }: on { reference: 'ref-1' } or 'world'")?;
    let id = text(m.get("id")).filter(|t| t.as_str().is_some_and(|s| number_after(s, "sketch-").is_some())).ok_or("its id must be 'sketch-' and a whole number from 1, like sketch-1")?;
    let on = match m.get("on") {
        Some(Value::Str(s)) if s == "world" => None,
        Some(Value::Obj(on)) if on.len() == 1 && text(on.get("reference")).is_some_and(|t| t.as_str().is_some_and(|s| number_after(s, "ref-").is_some())) => text(on.get("reference")),
        _ => return Err("its on must be 'world' or { reference: 'ref-1' }, a reference picture's id".to_owned()),
    };
    let l = list(m.get("strokes")).filter(|l| l.len() <= MAX_SKETCH_STROKES).ok_or_else(|| format!("its strokes must be a list of at most {MAX_SKETCH_STROKES} strokes"))?;
    let (found, words) = match on {
        None => (strokes(l).map(Strokes::World), "[x, y, z] in world feet"),
        Some(_) => (strokes(l).map(Strokes::Flat), "[right, up] in feet on the picture, from its center"),
    };
    let strokes = found.ok_or_else(|| format!("each of its strokes must be 2 to {MAX_STROKE_POINTS} points, each {words}"))?;
    let (hidden, locked) = flag(m.get("hidden")).zip(flag(m.get("locked"))).ok_or("its hidden and locked must each be true or false")?;
    Ok(Sketch { id, on, strokes, hidden, locked })
}

/// A sketch as the file has it.
pub(super) fn write_sketch(s: &Sketch) -> Value {
    let on = s.on.as_ref().map_or_else(|| str_value("world"), |r| Out::new().put("reference", text_value(r)).done());
    let strokes = match &s.strokes {
        Strokes::Flat(l) => l.iter().map(|st| Value::List(st.iter().map(|p| num_list(p)).collect())).collect(),
        Strokes::World(l) => l.iter().map(|st| Value::List(st.iter().map(|p| num_list(p)).collect())).collect(),
    };
    let flags = Out::new().put("hidden", Value::Bool(s.hidden)).put("locked", Value::Bool(s.locked));
    flags.put("id", text_value(&s.id)).put("on", on).put("strokes", Value::List(strokes)).done()
}
