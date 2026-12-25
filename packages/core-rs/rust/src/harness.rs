// SPDX-License-Identifier: MIT
//! The harness module's own ops (the `harness` feature; core-rs-harness.wasm): checks of the boundary itself, which
//! the main module leaves out. The port's per-function bindings go in this module too.
//!
//! - `harness.echo(v) -> v`: the value back, through the wire both ways.
//! - `harness.fail({ message, suggest?, kind? })`: an error result with that message, suggest and kind (SohError
//!   when none is given).
//! - `harness.grow({ bytes })`: a Uint8Array of that many bytes, byte i being i % 251, so memory grows inside a call.
//! - `harness.trap(message)`: a panic with that message (the module traps).
//! - `harness.sortInto({ inputs, writes? })`: a binding like the `h:` ones below, of a function that writes its argument:
//!   it copies the numbers of argument 0 to argument 1 (a Float64Array), sorted, and gives nothing back; at a NaN it
//!   refuses, with the numbers before it copied.
//! - `harness.take({ bytes, times })`: allocates `times` blocks of `bytes` bytes and keeps them; `harness.give({ keep })`:
//!   frees them, all, or all but every second one when `keep` is true, so the free room lies in pieces.
//! - `harness.zstdSize({ bytes, level })` and `harness.zlibSize({ bytes, level })`: the compressed size of the bytes, by the
//!   host's zstd_size and zlib_size imports; null when the compressor fails.
//!
//! The JavaScript rules' ops (`js.*`) are in js/harness_ops.rs.
//!
//! The port's per-function bindings: `h:<module>.<name>({ inputs }) -> results`, one per ported function or constant,
//! by its TypeScript name (`h:mat4.applyPoint`, `h:units.FEET_PER_METER`). `inputs` is a list of argument lists; the
//! result has one entry per input, `{ ok: value }` or `{ refusal: { message, suggest? } }`, so a refusal is compared
//! like a result. An argument of the wrong shape fails the whole call (a fault of the harness, not a refusal). The
//! harness calls each with the same inputs as the oracle's function.
//!
//! A function that writes into its arguments: the harness adds `writes`, the numbers of the arguments the oracle's
//! function writes (its table's mark), and each result then has `wrote` too: those arguments as the body left them in
//! `a`, after a refusal as well. So the body puts what the function wrote back where it came from, before it returns:
//! `|a| { let mut out = floats(a, 1)?; let r = fill(&nums::<3>(a, 0)?, &mut out); a[1] = Value::F64s(out.into()); r }`.

use crate::api::bind::h_ops;
use crate::ops::Ops;
use crate::wire::{SohError, Value};
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops.add("harness.echo", echo);
    ops.add("harness.fail", fail);
    ops.add("harness.grow", grow);
    ops.add("harness.trap", trap);
    ops.add("harness.take", take);
    ops.add("harness.give", give);
    ops.add("harness.zlibSize", |args| compressed_size("harness.zlibSize", &args, crate::boundary::zlib_size));
    ops.add("harness.zstdSize", |args| compressed_size("harness.zstdSize", &args, crate::boundary::zstd_size));
    crate::js::harness_ops::register(ops);
    h_ops!(ops, "harness.sortInto" => sort_into);
    crate::api::bind::register_harness(ops);
    fill::register(ops);
    session::register(ops);
    calls::register(ops);
    files::register(ops);
}

/// The painter's op (`harness.fill`).
mod fill;
/// What a save is made of, by the documents and texts it reads.
mod files;
/// The documents a stream runs in.
mod session;
/// The recorded calls of the api.
mod calls;

fn sort_into(a: &mut [Value]) -> Result<Value, SohError> {
    let Some(Value::List(from)) = a.first() else { return Err(SohError::arg("argument 0 is not a list")) };
    let xs = from.iter().map(|v| if let Value::Num(x) = v { Ok(*x) } else { Err(SohError::arg("argument 0 holds a value that is not a number")) }).collect::<Result<Vec<f64>, _>>()?;
    let Some(Value::F64s(to)) = a.get(1) else { return Err(SohError::arg("argument 1 is not a Float64Array")) };
    let mut to = to.to_vec();
    let nan = xs.iter().position(|x| x.is_nan());
    let mut sorted = xs[..nan.unwrap_or(xs.len())].to_vec();
    if nan.is_none() {
        sorted.sort_by(f64::total_cmp);
    }
    for (o, x) in to.iter_mut().zip(sorted) {
        *o = x;
    }
    a[1] = Value::F64s(to.into());
    if nan.is_some() { Err(SohError::new("A number is missing.")) } else { Ok(Value::Undef) }
}

fn echo(v: Value) -> Result<Value, SohError> {
    Ok(v)
}

fn field<'a>(args: &'a Value, op: &str, k: &str) -> Result<Option<&'a Value>, SohError> {
    match args {
        Value::Obj(m) => Ok(m.get(k)),
        _ => Err(SohError::arg(format!("{op} takes an object"))),
    }
}

fn fail(args: Value) -> Result<Value, SohError> {
    let Some(Value::Str(message)) = field(&args, "harness.fail", "message")? else {
        return Err(SohError::arg("harness.fail takes { message: string }"));
    };
    let mut e = SohError::new(message.clone());
    match field(&args, "harness.fail", "kind")? {
        // The kinds a test asks for, as the static names an error carries.
        Some(Value::Str(k)) if k == "ArgError" => e.kind = "ArgError",
        Some(Value::Str(k)) if k == "SohError" => {}
        None => {}
        Some(_) => return Err(SohError::arg("harness.fail's kind is ArgError or SohError")),
    }
    e.suggest = field(&args, "harness.fail", "suggest")?.cloned();
    Err(e)
}

fn grow(args: Value) -> Result<Value, SohError> {
    let Some(Value::Num(n)) = field(&args, "harness.grow", "bytes")? else {
        return Err(SohError::arg("harness.grow takes { bytes: number }"));
    };
    let n = *n as usize;
    Ok(Value::Bytes((0..n).map(|i| (i % 251) as u8).collect::<Arc<[u8]>>()))
}

fn trap(args: Value) -> Result<Value, SohError> {
    let Value::Str(message) = args else {
        return Err(SohError::arg("harness.trap takes a string"));
    };
    panic!("{message}");
}

thread_local! {
    /// The blocks harness.take holds.
    static HELD: std::cell::RefCell<Vec<Vec<u8>>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn take(args: Value) -> Result<Value, SohError> {
    let (Some(Value::Num(bytes)), Some(Value::Num(times))) = (field(&args, "harness.take", "bytes")?, field(&args, "harness.take", "times")?) else {
        return Err(SohError::arg("harness.take takes { bytes: number, times: number }"));
    };
    HELD.with_borrow_mut(|h| h.extend((0..*times as usize).map(|_| Vec::with_capacity(*bytes as usize))));
    Ok(Value::Null)
}

fn give(args: Value) -> Result<Value, SohError> {
    let half = matches!(field(&args, "harness.give", "keep")?, Some(Value::Bool(true)));
    HELD.with_borrow_mut(|h| {
        let mut n = 0;
        h.retain(|_| {
            n += 1;
            half && n % 2 == 0
        });
    });
    Ok(Value::Null)
}

fn compressed_size(op: &str, args: &Value, size: fn(&[u8], i32) -> Result<Option<usize>, SohError>) -> Result<Value, SohError> {
    let (Some(Value::Bytes(b)), Some(Value::Num(level))) = (field(args, op, "bytes")?, field(args, op, "level")?) else {
        return Err(SohError::arg(format!("{op} takes {{ bytes: Uint8Array, level: number }}")));
    };
    Ok(size(b, *level as i32)?.map_or(Value::Null, |n| Value::Num(n as f64)))
}
