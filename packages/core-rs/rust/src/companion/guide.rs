// SPDX-License-Identifier: MIT
//! Which steps of the building guide the user ticked for this ship (top-level `guide`). It goes with the .SoH, so it holds
//! the steps' ids and nothing the user wrote.
//!
//! - In the file: `"guide": { "hull-form": { "done": true } }`, an object a step, so that a later version can say more of one.
//! - The ids are the api's GUIDE_STEPS'. A well-formed one that this version doesn't have is kept and counted like any other:
//!   a newer guide has it. What can't be used is kept as it was and never written over.

use super::given::{flag, is_id, obj, rest, some_map, Out};
use super::rec::{Rec, Text};
use super::types::{Companion, Extra, UnusedEntries};
use crate::format::errors::SohError;
use crate::js::json::Map;
use crate::wire::Value;
use std::sync::Arc;

/// What the file has of one step.
#[derive(Clone, PartialEq, Debug)]
pub struct GuideMark {
    pub done: bool,
    /// Keys this version doesn't know, kept on write.
    pub extra: Extra,
}

/// By step id.
pub type GuideMarks = Rec<GuideMark>;

/// The step id of an edit, or why it isn't one.
pub(super) fn step_id(t: Option<Text>) -> Option<Text> {
    t.filter(|t| t.as_str().is_some_and(is_id))
}

/// `guide` as read: what can be used, the steps that can't by key as they were, the whole when it isn't an object, and a warning for each.
#[derive(Default)]
pub(super) struct Read {
    pub marks: Option<Arc<GuideMarks>>,
    pub unused: Extra,
    pub value: Option<Value>,
    pub warnings: Vec<String>,
}

pub(super) fn read(v: &Value) -> Read {
    let Some(m) = obj(v) else {
        return Read { value: Some(v.clone()), warnings: vec!["Left out the guide's steps: they aren't an object.".to_owned()], ..Read::default() };
    };
    let (mut marks, mut unused, mut warnings) = (GuideMarks::new(), Map::new(), vec![]);
    for (k, v) in m.iter() {
        let mark = obj(v).filter(|_| k.as_str().is_some_and(is_id)).and_then(|m| {
            // A mark without `done` is one a newer version made for something else: it isn't done, and stays.
            let done = if m.get("done").is_some() { flag(m.get("done"))? } else { false };
            Some(GuideMark { done, extra: rest(m, &["done"]) })
        });
        match mark {
            Some(x) => marks.insert(k.clone(), x),
            None => {
                warnings.push(format!("Left out the guide's step \"{k}\": a step is {{ done: true }} by its id."));
                unused.insert_key(k.clone(), v.clone());
            }
        }
    }
    Read { marks: (!marks.is_empty()).then(|| Arc::new(marks)), unused: some_map(unused), value: None, warnings }
}

pub(super) fn write_mark(m: &GuideMark) -> Value {
    Out::over(&m.extra).maybe("done", m.done.then_some(Value::Bool(true))).done()
}

/// setGuideStep on `c`: `step` ticked or not, or `c` itself when it is so already.
pub fn apply_set_guide_step(c: &Arc<Companion>, step: &Text, done: bool) -> Result<Arc<Companion>, SohError> {
    let kept = |u: &UnusedEntries| u.guide_value.is_some() || u.guide.as_ref().is_some_and(|m| m.iter().any(|(k, _)| k == step));
    if c.unused.as_deref().is_some_and(kept) {
        return Err(SohError::new("can't tick the step: this ship's guide was saved in a way this version of Drydock can't read. Nothing was changed."));
    }
    let had = c.guide.as_ref().and_then(|g| g.get(step));
    if had.is_some_and(|m| m.done) == done {
        return Ok(c.clone());
    }
    let extra = had.and_then(|m| m.extra.clone());
    let mut next = c.guide.as_ref().map_or_else(GuideMarks::new, |g| (**g).clone());
    if done || extra.is_some() {
        next.insert(step.clone(), GuideMark { done, extra });
    } else {
        next.remove(step);
    }
    Ok(Arc::new(Companion { guide: (!next.is_empty()).then(|| Arc::new(next)), ..(**c).clone() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::index::{read_companion, write_companion, ReadCompanionO};

    fn of(text: &str) -> Arc<Companion> {
        read_companion(text, &ReadCompanionO::default()).companion
    }

    /// What a newer version wrote comes back from a save, beside a step ticked here.
    #[test]
    fn steps_are_ticked_and_the_unknown_is_kept() {
        let c = of(r#"{ "drydock": 1, "guide": { "hull-form": { "done": true, "when": 3 }, "a-newer-step": { "done": true }, "volume": 7, "notes": { "text": "x" } } }"#);
        let c = apply_set_guide_step(&c, &"memory".into(), true).unwrap();
        let c = apply_set_guide_step(&c, &"hull-form".into(), false).unwrap();
        let again = of(&write_companion(&c, None));
        let g = again.guide.as_ref().unwrap();
        let done: Vec<String> = g.iter().filter(|(_, m)| m.done).map(|(k, _)| k.to_string()).collect();
        assert!(done.len() == 2 && done.contains(&"a-newer-step".to_owned()) && done.contains(&"memory".to_owned()));
        assert!(g.get(&"hull-form".into()).unwrap().extra.is_some() && g.get(&"notes".into()).is_some());
        assert!(again.unused.as_ref().unwrap().guide.as_ref().unwrap().get("volume").is_some());
        assert!(apply_set_guide_step(&again, &"volume".into(), true).is_err());
    }

    #[test]
    fn the_last_tick_taken_off_leaves_nothing() {
        let c = apply_set_guide_step(&crate::companion::empty_companion(), &"memory".into(), true).unwrap();
        assert!(apply_set_guide_step(&c, &"memory".into(), false).unwrap().guide.is_none());
        assert!(step_id(Some("Hull Form".into())).is_none() && step_id(Some("a--b".into())).is_none());
    }
}
