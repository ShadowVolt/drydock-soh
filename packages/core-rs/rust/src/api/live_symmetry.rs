// SPDX-License-Identifier: MIT
//! Live symmetry over a list of edits as data: the edits that change a linked part's mesh in place go in one withSymmetry,
//! so both halves are changed alike (api/live-symmetry.ts).

use crate::companion::rec::IdMap;
use crate::companion::types::{Axis, LiveSymmetry};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::json::Map;
use crate::js::map::JsMap;
use crate::wire::Value;
use std::collections::BTreeSet;

/// The edits that change a part's mesh in place, which live symmetry follows. Moving, turning or scaling a whole part
/// (transformParts) and the edits that make new parts are not among them: they leave the part's own shape as it was. Nor are those that make a
/// form from its sections again, setForm, redraw and addSectionLoft's `replace`: they keep it symmetric themselves, by drawing it as a half
/// (build/hull/forms.rs), as a side parted along the plane would no longer be the form's.
///
/// A body that keeps its lines isn't parted either: its tools do both halves themselves when they run in this wrapper (build/body/tools.rs). setCutter isn't among
/// them, as the step it changes knows whether the cut was done on both.
pub const LIVE_SYMMETRY_OPS: [&str; 25] = [
    "moveElements", "mergePoints", "mergeByDistance", "dissolve", "deleteElements", "slicePart", "cutPart", "loopCut", "pushPull", "inset", "bevelEdges", "bridge", "deformPart", "subdivideParts", "decimateParts", "shellPart",
    "extrudeEdges", "shadeFaces", "markEdges", "slideElements", "knifeCut", "setPiece", "setPoints", "setLines", "setAreas",
];

/// The edits that move points with a clip among their options, each with the place of those options: live symmetry holds the
/// points on a part's plane there.
pub(super) const CLIPPED_OPS: [(&str, usize); 2] = [("moveElements", 3), ("slideElements", 2)];

/// The edits that move parts whole and take their live symmetry planes with them (model/symmetry_follow.rs).
const WHOLE_MOVES: [&str; 3] = ["transformParts", "transformDesign", "scaleShip"];

pub(super) const WRAPPER: &str = "withSymmetry";

/// A part id as a caller gives one. A number no part can have is none.
pub(super) fn id_of(v: &Value) -> Option<PartId> {
    if let Value::Num(x) = v { (x.trunc() == *x && (0.0..=65535.0).contains(x)).then_some(PartId(*x as u16)) } else { None }
}

pub(super) fn ids_in(v: Option<&Value>) -> Vec<PartId> {
    if let Some(Value::List(l)) = v { l.iter().filter_map(id_of).collect() } else { vec![] }
}

pub(super) fn op_of(e: &Value) -> &str {
    if let Value::Obj(m) = e { if let Some(Value::Str(op)) = m.get("op") { return op } }
    ""
}

pub(super) fn args_of(e: &Value) -> &[Value] {
    if let Value::Obj(m) = e { if let Some(Value::List(l)) = m.get("args") { return l } }
    &[]
}

/// The parts an edit of LIVE_SYMMETRY_OPS works on: its first argument, a part id or a list of them. Others: none.
fn parts_of(e: &Value) -> Vec<PartId> {
    if !LIVE_SYMMETRY_OPS.contains(&op_of(e)) {
        return vec![];
    }
    let first = args_of(e).first();
    first.and_then(id_of).map_or_else(|| ids_in(first), |id| vec![id])
}

fn plane_of(s: &LiveSymmetry, mut m: Map) -> Value {
    let axis = match s.axis {
        Axis::X => "x",
        Axis::Y => "y",
        Axis::Z => "z",
    };
    m.insert("axis".to_owned(), Value::Str(axis.to_owned()));
    m.insert("at".to_owned(), Value::Num(s.at));
    m.insert("keep".to_owned(), Value::Str(if s.keep_positive { "positive" } else { "negative" }.to_owned()));
    Value::Obj(m)
}

/// Refuses a list that moves a linked part whole and also edits it in place. The move takes the plane with the part, but
/// withSymmetry rebuilds about one plane per link, so one of the two edits would use the wrong plane.
fn refuse_whole_moves(edits: &[Value], linked: &JsMap<PartId, LiveSymmetry>) -> Result<(), SohError> {
    let ascending: BTreeSet<PartId> = linked.keys().copied().collect();
    for e in edits.iter().filter(|e| WHOLE_MOVES.contains(&op_of(e))) {
        let ids = (op_of(e) == "transformParts").then(|| ids_in(args_of(e).first()));
        if let Some(hit) = ascending.iter().find(|id| ids.as_ref().is_none_or(|l| l.contains(id))) {
            return Err(SohError::new(format!("part {hit} has live symmetry on, and its plane moves with the part. Send the move in its own call.")));
        }
    }
    Ok(())
}

/// `edits` as one withSymmetry when any of them is one of LIVE_SYMMETRY_OPS on a part with a live entry: a link
/// { part, axis, at, keep } for each such part, in the order the edits first name them, and every edit of CLIPPED_OPS on a linked
/// part given that plane in its clip, beside the options it already has. Otherwise `edits` itself. A list that already holds
/// a withSymmetry is returned as it is, never nested and never merged; `live_symmetry_skipped` says which live parts such a
/// list leaves out. Refuses a list that also moves one of the linked parts whole.
pub fn live_symmetry_edits(edits: Vec<Value>, live: &IdMap<LiveSymmetry>) -> Result<Vec<Value>, SohError> {
    if edits.iter().any(|e| op_of(e) == WRAPPER) {
        return Ok(edits);
    }
    let mut linked: JsMap<PartId, LiveSymmetry> = JsMap::new();
    for id in edits.iter().flat_map(parts_of) {
        if let Some(s) = live.get(&id).filter(|_| !linked.has(&id)) {
            linked.set(id, *s);
        }
    }
    if linked.is_empty() {
        return Ok(edits);
    }
    refuse_whole_moves(&edits, &linked)?;
    let links = linked
        .iter()
        .map(|(part, s)| {
            let mut m = Map::new();
            m.insert("part".to_owned(), Value::Num(f64::from(part.0)));
            plane_of(s, m)
        })
        .collect();
    let inner = edits.into_iter().map(|e| with_clip(e, &linked)).collect();
    let mut wrapped = Map::new();
    wrapped.insert("op".to_owned(), Value::Str(WRAPPER.to_owned()));
    wrapped.insert("args".to_owned(), Value::List(vec![Value::List(links), Value::List(inner)]));
    Ok(vec![Value::Obj(wrapped)])
}

/// An edit of CLIPPED_OPS on a linked part with the part's plane in its clip; any other edit as it is.
fn with_clip(e: Value, linked: &JsMap<PartId, LiveSymmetry>) -> Value {
    let Some((_, at)) = CLIPPED_OPS.iter().find(|(op, _)| *op == op_of(&e)) else { return e };
    let Some(s) = args_of(&e).first().and_then(id_of).and_then(|id| linked.get(&id)) else { return e };
    let mut args = args_of(&e).to_vec();
    if args.len() <= *at {
        args.resize(at + 1, Value::Undef);
    }
    let mut opts = if let Value::Obj(m) = &args[*at] { m.clone() } else { Map::new() };
    let mut clip = if let Some(Value::List(l)) = opts.get("clip") { l.clone() } else { vec![] };
    clip.push(plane_of(s, Map::new()));
    opts.insert("clip".to_owned(), Value::List(clip));
    args[*at] = Value::Obj(opts);
    let Value::Obj(mut m) = e else { return e };
    m.insert("args".to_owned(), Value::List(args));
    Value::Obj(m)
}

/// The parts with a live entry that `edits` changes with one of LIVE_SYMMETRY_OPS (at the top or inside a withSymmetry of its
/// own) and that no withSymmetry in it links, ascending: what `live_symmetry_edits` left alone because the list already held a
/// withSymmetry. Empty when the list holds none.
pub fn live_symmetry_skipped(edits: &[Value], live: &IdMap<LiveSymmetry>) -> Vec<PartId> {
    let (mut linked, mut edited) = (BTreeSet::new(), BTreeSet::new());
    let mut wrapped = false;
    for e in edits {
        if op_of(e) != WRAPPER {
            edited.extend(parts_of(e));
            continue;
        }
        wrapped = true;
        if let Some(Value::List(links)) = args_of(e).first() {
            linked.extend(links.iter().filter_map(|l| if let Value::Obj(l) = l { l.get("part").and_then(id_of) } else { None }));
        }
        if let Some(Value::List(inner)) = args_of(e).get(1) {
            edited.extend(inner.iter().flat_map(parts_of));
        }
    }
    if !wrapped {
        return vec![];
    }
    edited.into_iter().filter(|id| !linked.contains(id) && live.get(id).is_some()).collect()
}
