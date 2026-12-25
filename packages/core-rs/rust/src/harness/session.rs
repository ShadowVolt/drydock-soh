// SPDX-License-Identifier: MIT
//! `harness.step({ session, step }) -> Outcome`: a stream of the corpus run in Rust, a step at a time, as the oracle's
//! session runs it. A session is a document, kept by its number; the harness
//! gives each stream an instance of its own, so none is ever closed.
//!
//! - A part a step gives (a replay's patch) that equals one given earlier in the stream is the very same `Arc`, since what
//!   a step did is told by which parts are the same.
//! - What needs a unit that isn't ported fails the call with the kind NotPorted, which the harness reports as skipped.

use crate::api::bind::common::told;
use crate::api::edits_in::read_edits;
use crate::api::plain_in::{field, int, list, map, opt, raw, word, wrong, Res};
use crate::api::ops::{doc, mirror, save};
use crate::api::plain_out::{event, Plain};
use crate::api::plain_patch::{patch, with_patch, PartsGiven};
use crate::build::systems_edits::SettleHullVolume;
use crate::checks::index::{check_design, CheckOptions};
use crate::companion::text::{read_companion, write_companion};
use crate::format::container::{unpack_file, FileVersion};
use crate::format::design::{load_soh, Design};
use crate::format::view::{bytes, num, object, or_null, or_undef, qstr, text};
use crate::js::json::Map;
use crate::model::change::{ChangeEvent, Who};
use crate::model::document::DesignDocument;
use crate::model::edit::{Budget, Command, Cx, Edit, Made, Op, State};
use crate::model::op_table::{ported, Side, NOT_PORTED};
use crate::ops::Ops;
use crate::texture::paint::commit::CommitSheets;
use crate::wire::{SohError, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops.add("harness.step", step);
    for name in ["step.open", "step.save", "step.edit", "step.companionEdit", "step.undo", "step.redo", "step.takeBack", "step.amend", "step.settle", "step.replay", "step.check", "step.call", "settle.commitSheets", "settle.settleHullVolume"] {
        ops.add(name, |_| Err(SohError::arg("a name for abi.ported: a stream's steps run through harness.step")));
    }
    for row in ported() {
        let name = format!("{}.{}", if row.side == Side::Design { "edit" } else { "companion" }, row.name);
        ops.add(name.leak(), |_| Err(SohError::arg("a name for abi.ported: a stream's steps run through harness.step")));
    }
}

struct Session {
    doc: DesignDocument,
    /// What the stream's steps gave.
    parts: PartsGiven,
}

thread_local! {
    static SESSIONS: RefCell<HashMap<u64, Session>> = RefCell::new(HashMap::new());
}

fn step(args: Value) -> Res<Value> {
    let m = map(&args)?;
    let id: u64 = int(field(m, "session"))?;
    let step = map(field(m, "step"))?;
    let kind = word(field(step, "kind"))?;
    if kind == "call" {
        return super::calls::call(id, step);
    }
    SESSIONS.with_borrow_mut(|all| {
        if kind == "open" {
            let design = load_soh(raw(field(step, "design"))?)?;
            let companion = read_companion(word(field(step, "companion"))?)?;
            let doc = DesignDocument::new(design, Some(companion))?;
            let d = doc.design();
            let result = object([
                ("designType", num(d.head.design_type as u8)),
                ("name", qstr(&d.head.name)),
                ("parts", num(d.parts.len() as f64)),
                ("readable", Value::Bool(true)),
                ("warnings", Value::List(vec![])),
            ]);
            let out = outcome(&doc, [("result", result), ("companionText", text(write_companion(doc.companion())?))]);
            all.insert(id, Session::of(doc));
            return Ok(out);
        }
        let s = all.get_mut(&id).ok_or_else(|| SohError::arg("the stream used its document before an open step"))?;
        if kind == "save" {
            let file = s.doc.save(FileVersion::Compressed)?;
            // A host's save keeps the pieces of the last file (api/ops/save.rs): over a stream's saves, the very same file.
            if *save::bytes(&mut s.doc, save::BytesAsk { version: 2 })? != *file {
                return wrong("the same file with pieces of the last one kept as without");
            }
            let soh = object([("header", bytes(&file[..2])), ("payload", bytes(&unpack_file(&file)?.0))]);
            return Ok(outcome(&s.doc, [("soh", soh), ("companionText", text(write_companion(s.doc.companion())?))]));
        }
        if kind == "check" {
            return Ok(match check_design(s.doc.design(), &CheckOptions { shape_notes: Some(false), exact_compressed: Some(true), ..Default::default() }) {
                Ok(found) => outcome(&s.doc, [("checks", found.out())]),
                Err(e) if e.kind != "SohError" => return Err(e),
                Err(e) => outcome(&s.doc, [("refusal", refused(e))]),
            });
        }
        let before = s.doc.state().clone();
        let out = match s.run(kind, step) {
            Ok(change) => {
                let after = s.doc.state();
                // What another copy of the state comes to with what is sent of the step (api/ops/mirror.rs): the outcome is told from
                // it, so each step of a stream proves the patch's bytes and the companion's sections.
                let copy = mirror::after(&before, &mirror::sent(&before, after)?)?;
                let written = (!Arc::ptr_eq(before.companion(), after.companion())).then(|| write_companion(copy.companion())).transpose()?;
                outcome(&s.doc, [("change", or_null(change.as_deref(), event)), ("patch", patch(before.design(), copy.design())?), ("companionText", or_undef(written, text))])
            }
            Err(e) if e.kind == crate::ops::ARG_ERROR || e.kind == NOT_PORTED => return Err(e),
            Err(e) => {
                outcome(&s.doc, [("refusal", refused(e))])
            }
        };
        // The host's quiet moment, so a history never depends on timing.
        while s.doc.tidy().more {}
        Ok(out)
    })
}

/// A refusal as an outcome has it.
pub(super) fn refused(e: SohError) -> Value {
    object([("message", text(e.message)), ("suggest", e.suggest.unwrap_or(Value::Undef))])
}

/// The step of the core's own that a settle runs.
pub(super) fn settling(what: &str) -> Command {
    Command::one(Edit::internal(if what == "commitSheets" { Arc::new(CommitSheets { only: None }) } else { Arc::new(SettleHullVolume) }))
}

/// These fields of an outcome, with the labels of the next undo and redo.
fn outcome<const N: usize>(doc: &DesignDocument, fields: [(&'static str, Value); N]) -> Value {
    let label = |l: Option<&Arc<str>>| or_null(l, |l| text(&**l));
    object(fields.into_iter().chain([("undo", label(doc.undo_label())), ("redo", label(doc.redo_label()))]))
}

impl Session {
    fn of(doc: DesignDocument) -> Session {
        Session { doc, parts: PartsGiven::default() }
    }

    fn run(&mut self, kind: &str, step: &Map) -> Res<Option<Arc<ChangeEvent>>> {
        let who = Who::USER;
        let cx = &mut Cx::default();
        let budget = &mut Budget::default();
        let mut edits = || read_edits(list(field(step, "edits"))?, budget);
        Ok(match kind {
            "edit" => {
                let mut cmd = Command::list(edits()?, word(field(step, "label"))?)?;
                if let Some(e) = opt(field(step, "companion"), |v| Ok(v.clone()))? {
                    cmd = cmd.then(Edit::read(e, Side::Companion, &mut Budget::default())?);
                }
                Some(self.doc.apply(&cmd, who, cx)?.event)
            }
            "companionEdit" => {
                let cmd = Command::one(Edit::read(field(step, "edit").clone(), Side::Companion, &mut Budget::default())?);
                Some(self.doc.apply(&cmd, who, cx)?.event)
            }
            "replay" => {
                // A state an amend made, whose edits aren't ported. The amend ran on the state before the last step, so what
                // equals that state's is that state's own.
                let amends = opt(field(step, "amends"), |_| Ok(()))?.is_some();
                let at = self.doc.history_states().1;
                let base = if amends && at > 0 { self.doc.state_at(at - 1).map(|s| s.design().clone()) } else { None };
                let (design, companion) = self.replayed(step, base.as_deref())?;
                let told = opt(field(step, "change"), told)?.unwrap_or_else(ChangeEvent::unknown);
                let op = Replay { label: word(field(step, "label"))?.to_owned(), design, companion, told };
                let cmd = Command::one(Edit::internal(Arc::new(op)));
                if amends { self.doc.amend_last(&cmd, who, cx)?.map(|m| m.event) } else { Some(self.doc.apply(&cmd, who, cx)?.event) }
            }
            "amend" => self.doc.amend_last(&Command::list(edits()?, "amend")?, who, cx)?.map(|m| m.event),
            "settle" => match word(field(step, "what"))? {
                "commitSheets" if !self.doc.companion().surface.as_ref().is_some_and(|s| s.stacks.is_some()) => None,
                what => {
                    let what = if what == "commitSheets" { doc::Settling::CommitSheets(None) } else { doc::Settling::HullVolume };
                    doc::settle(&mut self.doc, doc::SettleAsk { what, who, send: false })?.answer.map(|a| a.event)
                }
            },
            "undo" => self.doc.undo().map(|m| m.event),
            "redo" => self.doc.redo().map(|m| m.event),
            "takeBack" => self.doc.take_back()?.map(|m| m.event),
            _ => return Err(SohError::arg(format!("no step is a {kind}"))),
        })
    }

    /// The state a replay step puts in, from the oracle's patch of the state shown.
    fn replayed(&mut self, step: &Map, base: Option<&Design>) -> Res<(Arc<Design>, Option<Arc<crate::companion::Companion>>)> {
        let companion = opt(field(step, "companion"), |t| read_companion(word(t)?))?;
        Ok((with_patch(self.doc.design(), map(field(step, "patch"))?, base, Some(&mut self.parts))?, companion))
    }
}

/// A recorded state put in as one undo step.
struct Replay {
    label: String,
    design: Arc<Design>,
    companion: Option<Arc<crate::companion::Companion>>,
    /// What the step says it did: a corpus's replay says nothing but that the design changed.
    told: ChangeEvent,
}

impl Op for Replay {
    fn label(&self) -> String {
        self.label.clone()
    }
    fn run<'a>(&'a self, _: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let made = Made::new(self.design.clone(), self.told.clone());
        Ok(match &self.companion {
            Some(c) => made.recording(|_, _| Ok(c.clone())),
            None => made,
        })
    }
}
