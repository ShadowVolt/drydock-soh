// SPDX-License-Identifier: MIT
//! Trial designs: edits run on a state with no document and no step. A preview, a dry run, a script's own copy.

use super::doc::{alone, command, of_alone};
use super::{ops, Kept, On};
use crate::api::plain_in::{wrong, Res};
use crate::api::plain_out::{event, plain, record, Plain};
use crate::format::view::object;
use crate::boundary::{within_stop, Bound};
use crate::handles::{self, Held, Kind, Mark};
use crate::model::change::{ChangeEvent, ChangeRecord, How, Who};
use crate::model::edit::Cx;
use crate::ops::Ops;
use crate::wire::{SohError, Value};

/// The most trials kept at once: past it `trial.make` refuses, since somebody forgot to drop theirs.
pub const MAX_TRIALS: u32 = 16;

pub fn register(ops: &mut Ops) {
    ops!(ops, "trial.make" => make);
}

pub struct TrialAsk {
    pub on: On,
    pub edits: Vec<Value>,
    pub companion: Option<Value>,
    pub follow: bool,
}
pub struct TrialOut {
    /// The state after the edits: a handle of the kind `State`, the caller's to drop (`handles.drop`).
    pub state: Kept,
    pub mark: Mark,
    pub changed: bool,
    pub record: ChangeRecord,
    pub event: ChangeEvent,
}
plain! { TrialAsk { on, edits, companion, follow } }
impl Plain for TrialOut {
    fn out(&self) -> Value {
        object([("state", self.state.out()), ("mark", self.mark.out()), ("changed", self.changed.out()), ("record", record(&self.record)), ("event", event(&self.event))])
    }
    fn read(_: &Value) -> Res<TrialOut> {
        wrong("anything Rust reads")
    }
}

/// Runs the edits as `doc.edit` would, and keeps the state they leave. A refusal has the edit's number (SohError.edit), a
/// single edit's too, and leaves no handle.
pub fn make(a: TrialAsk) -> Result<TrialOut, SohError> {
    let kept = handles::count()[Kind::State as usize];
    if kept >= MAX_TRIALS {
        return Err(SohError::arg(format!("{kept} trials are kept already: drop those that are done with")));
    }
    within_stop()?;
    let _stop = Bound::stop();
    let before = a.on.0;
    let alone = alone(&a.edits, a.companion.as_ref());
    let run = || command(&before, a.edits, a.companion, Some("Trial".to_owned()), a.follow, false)?.0.run(&before, &mut Cx::default());
    // Nobody keeps what a trial made, so what takes long is made roughly.
    let done = crate::interior::body_room::for_a_look(run).map_err(|e| of_alone(alone, e))?;
    within_stop()?;
    let record = ChangeRecord::between(&before, &done.state, How::Step, Who::USER, &done.told);
    let (mark, changed) = (Mark::of(&done.state), !done.state.same(&before));
    Ok(TrialOut { state: Kept(handles::hold(Held::State(done.state))?), mark, changed, record, event: done.told })
}
