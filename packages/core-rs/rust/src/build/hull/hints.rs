// SPDX-License-Identifier: MIT
//! A hint of a value that builds, found by trying (build/hull/hints.ts).

use crate::format::view::object;
use crate::planned::Makers;
use crate::wire::Value;
use std::cell::Cell;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

thread_local! {
    static TRYING: Cell<bool> = const { Cell::new(false) };
}

/// The first of `tries` that builds, trying at most `max_tries`. A try must not try hints of its own, or the tries would
/// multiply: that is a bug of the caller, and a trap.
pub fn builds_hint<T: Clone>(tries: &[T], build: &mut dyn FnMut(&T) -> bool, max_tries: &mut usize) -> Option<T> {
    for t in tries.iter().take(*max_tries) {
        assert!(!TRYING.replace(true), "buildsHint: called inside a try of another buildsHint; a try must not try hints of its own");
        let ok = build(t);
        TRYING.set(false);
        if ok {
            return Some(t.clone());
        }
    }
    None
}

/// A value a refusal names, as data (core's Suggestion): the edit, the path to the field, and the value that builds.
pub(crate) fn suggestion(op: &str, path: &[&str], value: Value) -> Value {
    let path = path.iter().map(|s| Value::Str((*s).to_string())).collect();
    object([("op", Value::Str(op.to_string())), ("path", Value::List(path)), ("value", value)])
}
