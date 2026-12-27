// SPDX-License-Identifier: MIT
//! JavaScript number, math, string and collection rules (compiled as its own workspace crate so edits elsewhere never
//! rebuild it). `json.rs` stays in `drydock_engine` because it uses `wire::{SohError, Value}`, and `harness_ops.rs`
//! stays in `drydock_core` behind `feature = "harness"`.

#![deny(unsafe_code)]
#![allow(clippy::too_many_arguments, clippy::type_complexity, clippy::ptr_arg, clippy::excessive_precision)]

pub mod jsmath;
pub mod jsnum;
pub mod jsstr;
pub mod map;

/// Re-export under `crate::js` so `jsmath`, `jsnum` and `jsstr` keep their existing paths unchanged.
pub mod js {
    pub use crate::{jsmath, jsnum, jsstr, map};
}
