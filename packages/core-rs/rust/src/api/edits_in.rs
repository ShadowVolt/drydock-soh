// SPDX-License-Identifier: MIT
//! Edits as a caller gives them, `{ op, args }`, made ready for `Edit::read`: what every way in reads edits with.

use super::plain::check_design as looks_a_design;
use super::plain_companion::companion;
use super::plain_in::{check_parts, design_of, field, Res};
use crate::handles::{self, Held};
use crate::js::json::Map;
use crate::model::edit::{read_list, Budget, Edit};
use crate::model::op_table::Side;
use crate::wire::Value;

/// The handles made for one reading of edits. They are let go with it, read or refused.
#[derive(Default)]
struct Lent(Vec<Value>);

impl Drop for Lent {
    fn drop(&mut self) {
        // One that won't close was never kept.
        self.0.iter().for_each(|h| drop(handles::close(h)));
    }
}

/// An edit a caller gave, of a side, read with the designs in it: each by its handle or whole, and a library's companion too.
pub fn read_edit(v: &Value, side: Side, budget: &mut Budget) -> Res<Edit> {
    let mut lent = Lent::default();
    Edit::read(handed(v, &mut lent.0)?, side, budget)
}

/// A list of edits of either side, each refused by its number and its name (model/edit.rs `read_list`).
pub fn read_edits(edits: &[Value], budget: &mut Budget) -> Res<Vec<Edit>> {
    let mut lent = Lent::default();
    read_list(edits.iter().map(|e| handed(e, &mut lent.0)).collect::<Res<_>>()?, budget)
}

/// A design with a building's kind is one too: the op refuses it.
fn by_handle(v: &Value, held: &mut Vec<Value>) -> Res<Value> {
    if looks_a_design(v, "").is_err() {
        return Ok(v.clone());
    }
    check_parts(v)?;
    let h = handles::keep(design_of(v)?)?;
    held.push(h.clone());
    Ok(h)
}
fn library_by_handle(v: &Value, held: &mut Vec<Value>) -> Res<Value> {
    let Value::Obj(m) = v else { return Ok(v.clone()) };
    let mut m = m.clone();
    let (d, c) = (by_handle(field(&m, "design"), held)?, companion(&[field(&m, "companion").clone()], 0));
    m.insert("design".to_owned(), d);
    if let Ok(c) = c {
        // By its handle, for the pixels of its layers, which its text has no place for.
        let h = handles::hold(Held::Companion(c))?;
        held.push(h.clone());
        m.insert("companion".to_owned(), h);
    }
    Ok(Value::Obj(m))
}
/// An edit as `Edit::read` takes it: a design in its arguments and a library's companion by their handles.
fn handed(e: &Value, held: &mut Vec<Value>) -> Res<Value> {
    let Value::Obj(m) = e else { return Ok(e.clone()) };
    let (Value::Str(op), Value::List(args)) = (field(m, "op"), field(m, "args")) else { return Ok(e.clone()) };
    let place = match &op[..] {
        "placeKit" | "pasteParts" | "placeProps" | "updateProps" | "placeRoom" => 0,
        "saveRoom" => 2,
        "withSymmetry" | "withLinked" => 1,
        _ => return Ok(e.clone()),
    };
    let Some(v) = args.get(place) else { return Ok(e.clone()) };
    let given = match (&op[..], v) {
        ("placeKit" | "pasteParts", v) => by_handle(v, held)?,
        ("placeProps" | "placeRoom", v) => library_by_handle(v, held)?,
        // The ship a room is saved from.
        ("saveRoom", Value::Obj(o)) if o.get("from").is_some() => {
            let mut out = o.clone();
            out.insert("from".to_owned(), library_by_handle(field(o, "from"), held)?);
            Value::Obj(out)
        }
        ("updateProps", Value::Obj(libs)) => {
            let mut out = Map::new();
            for (k, v) in libs.iter() {
                out.insert_key(k.clone(), library_by_handle(v, held)?);
            }
            Value::Obj(out)
        }
        (_, Value::List(l)) => Value::List(l.iter().map(|e| handed(e, held)).collect::<Res<_>>()?),
        (_, v) => v.clone(),
    };
    let mut args = args.clone();
    args[place] = given;
    let mut m = m.clone();
    m.insert("args".to_owned(), Value::List(args));
    Ok(Value::Obj(m))
}
