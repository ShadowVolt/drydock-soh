// SPDX-License-Identifier: MIT
//! The edits as the user's hand and Claude's session make them: live symmetry and linked copies followed by the core itself
//! (api/index.ts handEdits). Edits are data here, since what wraps them is an edit over a list of them.

use super::live_symmetry::{args_of, id_of, ids_in, live_symmetry_edits, op_of, WRAPPER};
use super::plain::must_be;
use crate::companion::links::write_link_group;
use crate::companion::rec::IdMap;
use crate::companion::types::LiveSymmetry;
use crate::companion::{LinkGroup, Rec};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::view::{object, text};
use crate::model::op_table::{find, ArgKind, Side};
use crate::wire::Value;
use std::collections::BTreeSet;

/// Edits hand_edits never wraps for linked copies: they refuse a linked copy themselves, and that refusal is what the caller should hear; makeGear, makeTurret and useAsTurretPiece unlink it. setBothSides changes no shape: it makes or takes away a copy, or puts it back.
const OWN_REFUSAL_OPS: [&str; 7] = ["joinParts", "separateParts", "makeDoor", "makeGear", "makeTurret", "useAsTurretPiece", "setBothSides"];

const LINKED: &str = "withLinked";

/// `v` as a list of edits, or the refusal of one that isn't: "handEdits: edits must be ...". `f` names the function.
pub fn edits_arg(f: &str, v: Value) -> Result<Vec<Value>, SohError> {
    let is_edit = |e: &Value| matches!(e, Value::Obj(m) if matches!(m.get("op"), Some(Value::Str(_) | Value::Wtf16(_))) && matches!(m.get("args"), Some(Value::List(_))));
    match v {
        Value::List(l) if l.iter().all(is_edit) => Ok(l),
        _ => Err(must_be(&format!("{f}: edits"), "a list of edits, each { op, args }")),
    }
}

/// The part of a face reference, or those of a list of them.
fn references(v: &Value, out: &mut BTreeSet<PartId>) {
    match v {
        Value::List(l) => l.iter().for_each(|x| references(x, out)),
        Value::Obj(m) => out.extend(m.get("part").and_then(id_of)),
        _ => {}
    }
}

/// The edits that change a part their options name, each with the place of those options and the field: a loft in place of a part's faces, and plates
/// that go into a part that is there.
const IN_OPTIONS: [(&str, usize, &str); 2] = [("addSectionLoft", 1, "replace"), ("addPlates", 2, "into")];

/// The part an edit's options say it changes.
fn named_in_options(op: &str, args: &[Value]) -> Option<PartId> {
    let (_, at, field) = IN_OPTIONS.iter().find(|x| x.0 == op)?;
    if let Some(Value::Obj(o)) = args.get(*at) { o.get(field).and_then(id_of) } else { None }
}

/// The parts an edit names: its id and ids arguments, the `part` of each face reference it lists, the one its options change, and those of a wrapper's
/// edits.
fn named_parts(e: &Value, out: &mut BTreeSet<PartId>) {
    let (op, args) = (op_of(e), args_of(e));
    let Some(row) = find(op).filter(|r| r.side == Side::Design) else { return };
    for (p, v) in row.args.iter().zip(args) {
        match p.kind {
            ArgKind::Id => out.extend(id_of(v)),
            ArgKind::Ids => out.extend(ids_in(Some(v))),
            ArgKind::Any | ArgKind::Object => references(v, out),
            _ => {}
        }
    }
    out.extend(named_in_options(op, args));
    if op == WRAPPER || op == LINKED {
        inner(e).iter().for_each(|x| named_parts(x, out));
    }
}

/// A wrapper's edits.
fn inner(e: &Value) -> &[Value] {
    if let Some(Value::List(l)) = args_of(e).get(1) { l } else { &[] }
}

/// The parts the edits that change shapes in place name: every edit but a whole move, and those of OWN_REFUSAL_OPS.
fn edited_in_place(list: &[Value], out: &mut BTreeSet<PartId>) {
    for e in list {
        let op = op_of(e);
        if find(op).is_some_and(|r| r.moves_whole()) || OWN_REFUSAL_OPS.contains(&op) {
            continue;
        }
        if op == WRAPPER { edited_in_place(inner(e), out) } else { named_parts(e, out) }
    }
}

/// The parts edits move whole (companion/links.rs moved_whole_by, for edits as data), put in `out`; true for the whole design.
fn moved_whole(list: &[Value], out: &mut BTreeSet<PartId>) -> bool {
    list.iter().any(|e| match op_of(e) {
        "transformDesign" | "scaleShip" => true,
        "transformParts" => {
            out.extend(ids_in(args_of(e).first()));
            false
        }
        WRAPPER | LINKED => moved_whole(inner(e), out),
        _ => false,
    })
}

/// `live_symmetry_edits` with the companion's symmetry first, then, when they name a part that is a linked copy, the result as
/// one withLinked over the groups they name, so the shape every copy shares changes together. Otherwise the result of
/// `live_symmetry_edits` itself. A list that moves linked copies whole and edits nothing else in place is not wrapped: the
/// move's own step takes the copies' placements with them. A list that already holds a withLinked is returned as it is, and
/// those of OWN_REFUSAL_OPS are never wrapped. Refuses a list that moves a linked part whole, or the whole design,
/// and also edits a linked part in place, and an in-place edit of a linked part with no live symmetry when another copy of its
/// group has it (its plane went to a slant when it was turned whole).
pub fn hand_edits(edits: Vec<Value>, symmetry: &IdMap<LiveSymmetry>, links: &Rec<LinkGroup>) -> Result<Vec<Value>, SohError> {
    let list = live_symmetry_edits(edits, symmetry)?;
    if links.is_empty() || list.iter().any(|e| op_of(e) == LINKED) {
        return Ok(list);
    }
    let linked: BTreeSet<PartId> = links.values().flat_map(|g| g.parts.iter().map(|p| p.id)).collect();
    let mut hit = BTreeSet::new();
    edited_in_place(&list, &mut hit);
    hit.retain(|id| linked.contains(id));
    if hit.is_empty() {
        return Ok(list);
    }
    // A member kept symmetric on one side only (its plane went to a slant when it was turned whole) would carry a lopsided
    // change to a mate kept symmetric, and the mate's next edit would drop half of it.
    for id in hit.iter().filter(|id| symmetry.get(id).is_none()) {
        let group = links.values().find(|g| g.parts.iter().any(|p| p.id == *id));
        if let Some(mate) = group.and_then(|g| g.parts.iter().map(|p| p.id).find(|p| symmetry.get(p).is_some())) {
            return Err(SohError::new(format!(
                "part {id} is a linked copy of part {mate}, which is kept symmetric, but part {id} is turned so that its mirror plane would be at a slant. Edit part {mate} instead, unlink part {id}, or turn symmetry off on part {mate}"
            )));
        }
    }
    let mut moved = BTreeSet::new();
    let first = if moved_whole(&list, &mut moved) { linked.first() } else { moved.iter().find(|id| linked.contains(id)) };
    if let Some(id) = first {
        return Err(SohError::new(format!("part {id} is a linked copy, and this moves it whole while it changes the shape linked copies share. Send the move in its own call.")));
    }
    let groups = links.values().filter(|g| g.parts.iter().any(|p| hit.contains(&p.id))).map(write_link_group).collect();
    Ok(vec![object([("op", text(LINKED)), ("args", Value::List(vec![Value::List(groups), Value::List(list)]))])])
}
