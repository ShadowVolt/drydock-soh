// SPDX-License-Identifier: MIT
//! The op table type and `ARG_ERROR` shared by `drydock_engine` and `drydock_core`, plus the thread-local flag telling
//! whether results are returned by handle (main module callers) or whole (harness).

use crate::wire::{SohError, Value};
use std::cell::Cell;
use std::collections::BTreeMap;

/// The kind of an argument of the wrong shape: a bug of the caller, never a refusal.
pub const ARG_ERROR: &str = "ArgError";

/// An op: its argument in, its result or error out.
pub type OpFn = fn(Value) -> Result<Value, SohError>;

/// The ops by name.
#[derive(Default)]
pub struct Ops {
    map: BTreeMap<&'static str, OpFn>,
}

impl Ops {
    pub fn new() -> Ops {
        Ops::default()
    }

    /// Adds an op. A name added twice panics: two modules claiming one name is a bug to find at load.
    pub fn add(&mut self, name: &'static str, f: OpFn) {
        if self.map.insert(name, f).is_some() {
            panic!("the op {name} is registered twice");
        }
    }

    pub fn get(&self, name: &str) -> Option<OpFn> {
        self.map.get(name).copied()
    }

    /// Every op's name, sorted.
    pub fn names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.map.keys().copied()
    }
}

thread_local! {
    static BY_HANDLE: Cell<bool> = const { Cell::new(false) };
}

/// Runs `f` so that the designs and companions in what it makes are given by their handles, as every op of the main
/// module gives them. Without it they are given whole, as the harness compares them.
pub fn by_handle<T>(f: impl FnOnce() -> T) -> T {
    let was = BY_HANDLE.replace(true);
    let out = f();
    BY_HANDLE.set(was);
    out
}

/// Whether what is made now goes to a caller of the main module, not to the harness.
pub fn for_callers() -> bool {
    BY_HANDLE.get()
}
