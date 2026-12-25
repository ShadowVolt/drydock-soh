// SPDX-License-Identifier: MIT
//! The recorded calls of the api: `call.<fn>` in `abi.ported` for each function a
//! recording names, run by `harness.step` with a step `{ kind: 'call', fn, args }` as the oracle's session runs it
//!, which gives `{ result }` or `{ refusal }`.
//!
//! The functions are the main module's own (api/ops/call.rs), called without handles, so a design in an answer is whole. Here
//! is what a caller of the main module has ops for (doc.*): the documents and the commands of a recording.
//!
//! - A document is kept by its session and the number the calls name it by, `{ __doc: n }`.
//! - A command is `{ __command: { fn, args } }`, made again each time it is named.

use super::session::{refused, settling};
use crate::api::ask::{given, Ask::*};
use crate::api::composed::{edits, load, version};
use crate::api::edits_in::read_edit;
use crate::api::ops::call as api;
use crate::api::plain::must_be;
use crate::api::plain_companion::{companion as companion_at, Js};
use crate::api::plain_in::{at, design_of, field, float, floats, int, list, map, opt, word, Res};
use crate::api::plain_out::event;
use crate::companion::rec::Rec;
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::view::{self, bytes, num, object, or_null, text, whole_design};
use crate::js::json::Map;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Budget, Command, Cx};
use crate::model::history::Limits;
use crate::model::op_table::Side;
use crate::ops::Ops;
use crate::wire::{SohError, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

const MAKERS: [&str; 6] = ["commandOf", "commandOfEdits", "commandOfCompanionEdit", "commandWithCompanion", "commitSheets", "settleHullVolume"];
const METHODS: [&str; 15] = [
    "DesignDocument.new", "DesignDocument.load", "DesignDocument#apply", "DesignDocument#undo", "DesignDocument#redo", "DesignDocument#takeBack", "DesignDocument#amendLast",
    "DesignDocument#settle", "DesignDocument#save", "DesignDocument#historyStates", "DesignDocument#setCursor", "DesignDocument#renameReferenceFiles", "DesignDocument#part", "DesignDocument#loadPixels", "DesignDocument#layersOffRecord",
];

pub(super) fn register(ops: &mut Ops) {
    for name in api::functions().into_iter().chain(["sharedBufferViews"]).chain(MAKERS).chain(METHODS) {
        ops.add(format!("call.{name}").leak(), |_| Err(SohError::arg("a name for abi.ported: a recorded call runs through harness.step")));
    }
}

thread_local! {
    /// The documents the calls of each session made, by their numbers.
    static DOCS: RefCell<HashMap<(u64, u64), DesignDocument>> = RefCell::new(HashMap::new());
}

/// A call's outcome.
pub(super) fn call(session: u64, step: &Map) -> Res<Value> {
    let name = word(field(step, "fn"))?;
    let args = list(field(step, "args"))?.to_vec();
    match made(session, name, args) {
        Ok(v) => Ok(object([("result", v)])),
        Err(e) if e.kind == "SohError" => Ok(object([("refusal", refused(e))])),
        Err(e) => Err(SohError { message: format!("{name}: {}", e.message), ..e }),
    }
}

fn made(session: u64, name: &str, args: Vec<Value>) -> Res<Value> {
    if MAKERS.contains(&name) {
        let made = object([("fn", text(name)), ("args", Value::List(args))]);
        command(&made)?;
        return Ok(object([("__command", made)]));
    }
    if name.starts_with("DesignDocument") {
        return document(session, name, args);
    }
    match name {
        // A view into a buffer is nothing the wire has, so it always finds none.
        "sharedBufferViews" => Ok(Value::List(vec![])),
        _ => {
            let v = api::call(name, args)?;
            // A part or an edit given back is the caller's own argument.
            let edit = matches!(&v, Value::Obj(m) if matches!((field(m, "op"), field(m, "args")), (Value::Str(op), Value::List(_)) if op == name));
            Ok(if edit || name == "getPart" { in_files(v) } else { v })
        }
    }
}

/// What a call gives back of its own arguments, without the triangles that no file holds, as run.ts inFiles has the oracle's.
fn in_files(v: Value) -> Value {
    match v {
        Value::List(l) => Value::List(l.into_iter().map(in_files).collect()),
        Value::Obj(mut m) => {
            let most = if let (Value::Num(n), Value::List(_)) = (field(&m, "type"), field(&m, "edges")) { *n } else { 0.0 };
            if let (true, Value::List(l)) = (most == 1.0 || most == 2.0, field(&m, "tris")) {
                let tris = Value::List(l.iter().take(most as usize).cloned().collect());
                m.insert("tris".to_owned(), tris);
                return Value::Obj(m);
            }
            let mut out = Map::new();
            for (k, v) in m.into_entries() {
                out.insert_key(k, in_files(v));
            }
            Value::Obj(out)
        }
        v => v,
    }
}

/// The command that `{ fn, args }` stands for.
fn command(v: &Value) -> Res<Command> {
    let m = map(v)?;
    let a = list(field(m, "args"))?;
    match word(field(m, "fn"))? {
        "commandOf" => read_edit(at(a, 0), Side::Design, &mut Budget::default()).map(Command::one),
        "commandOfEdits" => {
            if !matches!(at(a, 0), Value::List(_)) {
                return Err(must_be("commandOfEdits: edits", "a list of edits"));
            }
            let label = if let Value::Str(s) = at(a, 1) { &s[..] } else { "" };
            Command::list(vec![], label)?;
            Command::list(edits(at(a, 0))?, label)
        }
        "commandOfCompanionEdit" => read_edit(at(a, 0), Side::Companion, &mut Budget::default()).map(Command::one),
        "commandWithCompanion" => {
            let first = command(field(map(at(a, 0))?, "__command"))?;
            Ok(first.then(read_edit(at(a, 1), Side::Companion, &mut Budget::default())?))
        }
        what => Ok(settling(what)),
    }
}

/// The options a document is opened with.
fn opened(d: Arc<Design>, o: &Value) -> Res<DesignDocument> {
    let mut limits = Limits::default();
    let mut companion: Option<Arc<Companion>> = None;
    if let Value::Obj(m) = o {
        if *field(m, "companion") != Value::Undef {
            C.check("DesignDocument", &mut field(m, "companion").clone())?;
            companion = Some(companion_at(std::slice::from_ref(field(m, "companion")), 0)?);
        }
        if let Some(n) = opt(field(m, "maxHistoryPixels"), float)? {
            limits.pixels = n as u64;
        }
    }
    DesignDocument::with_limits(d, companion, limits)
}

fn document(session: u64, name: &str, a: Vec<Value>) -> Res<Value> {
    let number: u64 = float(field(map(at(&a, 0))?, "__doc"))? as u64;
    if let "DesignDocument.new" | "DesignDocument.load" = name {
        let d = if name.ends_with("new") {
            D.check("DesignDocument", &mut at(&a, 1).clone())?;
            design_of(at(&a, 1))?
        } else {
            design_of(&load(vec![at(&a, 1).clone()])?)?
        };
        let doc = opened(d, at(&a, 2))?;
        DOCS.with_borrow_mut(|all| all.insert((session, number), doc));
        return Ok(object([("__doc", text("made"))]));
    }
    DOCS.with_borrow_mut(|all| {
        let doc = all.get_mut(&(session, number)).ok_or_else(|| SohError::arg("a call names a document that no earlier call made"))?;
        let told = |m: Option<crate::model::document::Moved>| or_null(m, |m| event(&m.event));
        let cmd = || command(field(map(at(&a, 1))?, "__command"));
        let (who, cx) = (Who::USER, &mut Cx::default());
        let out = match &name["DesignDocument#".len()..] {
            "apply" => event(&doc.apply(&cmd()?, who, cx)?.event),
            "amendLast" => told(doc.amend_last(&cmd()?, who, cx)?),
            "settle" => told(doc.settle(&cmd()?, who, cx)?),
            "undo" => told(doc.undo()),
            "redo" => told(doc.redo()),
            "takeBack" => told(doc.take_back()?),
            "save" => bytes(&doc.save(version("DesignDocument.save", at(&a, 1))?)?),
            "part" => doc.part(crate::format::parts::PartId(int(at(&a, 1))?)).map_or(Ok(Value::Undef), |p| view::part(p))?,
            "setCursor" => Value::Bool(doc.set_cursor(floats(at(&a, 1))?)?),
            "renameReferenceFiles" => told(doc.rename_reference_files(&Js::of(at(&a, 1))?)?),
            "loadPixels" => {
                let hashes = if given(at(&a, 2)) { Js::of(at(&a, 2))? } else { Rec::new() };
                told(doc.load_pixels(&Js::of(at(&a, 1))?, &hashes)?)
            }
            "layersOffRecord" => Value::Set(doc.layers_off_record().iter().map(|f| f.js()).collect()),
            "historyStates" => {
                let (states, shown) = doc.history_states();
                let states = states.iter().enumerate().map(|(i, s)| {
                    let at = doc.state_at(i).ok_or_else(|| SohError::arg("a state of the history that isn't there"))?;
                    Ok(object([("design", whole_design(at.design())?), ("companion", s.companion.js()), ("label", or_null(s.label.as_deref(), text))]))
                });
                object([("states", Value::List(states.collect::<Res<_>>()?)), ("at", num(shown as f64))])
            }
            m => return Err(SohError::arg(format!("Rust's document has no {m}"))),
        };
        // The host's quiet moment, so a history never depends on timing.
        while doc.tidy().more {}
        Ok(out)
    })
}
