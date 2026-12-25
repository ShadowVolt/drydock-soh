// SPDX-License-Identifier: MIT
//! Drydock's own kernels: pure math over plain arrays, all in integers, so the same bits on every machine. Moved here
//! from packages/kernels-wasm unchanged but for their paths.
//!
//! The kernel: `kernels.planArrangement`, the planar arrangement of room outlines (arrangement.rs has the format). Its
//! input and result are the arrangement's i32 words, carried as u32 words (the same bits) on the wire.

pub(crate) mod arrangement;
mod exact;
mod faces;
mod loops;
mod snap;

use crate::ops::Ops;
use crate::wire::{SohError, Value};
use std::sync::Arc;

/// Adds the kernels' ops.
pub fn register(ops: &mut Ops) {
    ops.add("kernels.planArrangement", plan_arrangement);
}

/// `kernels.planArrangement(words: Uint32Array) -> Uint32Array`: arrangement.rs's input words in, its result words out.
fn plan_arrangement(args: Value) -> Result<Value, SohError> {
    let Value::U32s(words) = args else {
        return Err(SohError::arg("kernels.planArrangement takes its input words as a Uint32Array"));
    };
    let inp: Vec<i32> = words.iter().map(|&w| w as i32).collect();
    let out = arrangement::run(&inp);
    Ok(Value::U32s(out.iter().map(|&w| w as u32).collect::<Arc<[u32]>>()))
}
