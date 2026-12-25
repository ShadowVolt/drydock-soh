// SPDX-License-Identifier: MIT
//! The ops the module answers, by name. Each module of the crate adds its own with a `register(ops: &mut Ops)`, and
//! the table is made once, at the module's start (dd_abi, which the loader calls first). A name added twice panics
//! there, so the module fails to load rather than answer with the wrong op.
//!
//! The ops here are the boundary's own: `abi.ported` (every op's name, sorted) and `abi.simd` (a check that the
//! module runs wasm's 128-bit SIMD).

use crate::boundary::AlignedBuf;
use crate::js::json::Map;
use crate::wire::{encode_into, encoded_end, SohError, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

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

/// Every module's ops.
fn build() -> Ops {
    let mut ops = Ops::new();
    register(&mut ops);
    crate::kernels::register(&mut ops);
    crate::format::ops::register(&mut ops);
    crate::api::ops::register(&mut ops);
    #[cfg(feature = "harness")]
    crate::harness::register(&mut ops);
    ops
}

/// The table, made on first use.
pub fn table() -> &'static Ops {
    static TABLE: OnceLock<Ops> = OnceLock::new();
    TABLE.get_or_init(build)
}

/// Adds the boundary's own ops.
pub fn register(ops: &mut Ops) {
    ops.add("abi.ported", ported);
    ops.add("abi.simd", simd);
}

/// `abi.ported() -> string[]`: every op's name, sorted.
fn ported(_: Value) -> Result<Value, SohError> {
    Ok(Value::List(table().names().map(|n| Value::Str(n.to_owned())).collect()))
}

/// `abi.simd({ a: Uint32Array(4), b: Uint32Array(4) }) -> Uint32Array(4)`: (a + b) * 3 lane by lane, wrapping, with
/// wasm's i32x4 instructions in the module (and plain integers in a host build, for cargo test).
fn simd(args: Value) -> Result<Value, SohError> {
    let lanes = |k: &str| -> Result<[u32; 4], SohError> {
        match &args {
            Value::Obj(m) => match m.get(k) {
                Some(Value::U32s(a)) if a.len() == 4 => Ok([a[0], a[1], a[2], a[3]]),
                _ => Err(SohError::arg(format!("abi.simd takes {k} as a Uint32Array of 4"))),
            },
            _ => Err(SohError::arg("abi.simd takes { a, b }")),
        }
    };
    let out = simd_lanes(lanes("a")?, lanes("b")?);
    Ok(Value::U32s(Arc::from(&out[..])))
}

#[cfg(target_arch = "wasm32")]
fn simd_lanes(a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
    use core::arch::wasm32::{u32x4, u32x4_extract_lane, u32x4_splat, i32x4_add, i32x4_mul};
    let v = i32x4_mul(i32x4_add(u32x4(a[0], a[1], a[2], a[3]), u32x4(b[0], b[1], b[2], b[3])), u32x4_splat(3));
    [u32x4_extract_lane::<0>(v), u32x4_extract_lane::<1>(v), u32x4_extract_lane::<2>(v), u32x4_extract_lane::<3>(v)]
}

#[cfg(not(target_arch = "wasm32"))]
fn simd_lanes(a: [u32; 4], b: [u32; 4]) -> [u32; 4] {
    [0, 1, 2, 3].map(|i| a[i].wrapping_add(b[i]).wrapping_mul(3))
}

/// Status words of a result's envelope (wire.rs).
const OK: u32 = 0;
const ERROR: u32 = 1;

/// An envelope: the status, four zero bytes, then the value.
fn envelope(status: u32, v: &Value) -> AlignedBuf {
    let mut buf = AlignedBuf::zeroed(encoded_end(v, 8));
    let b = buf.as_bytes_mut();
    b[0..4].copy_from_slice(&status.to_le_bytes());
    encode_into(v, b, 8);
    buf
}

/// An error as the envelope's object: `{ kind, message, suggest?, edit?, noRoom? }`.
fn error_value(e: SohError) -> Value {
    let mut m = Map::new();
    m.insert("kind".to_owned(), Value::Str(e.kind.to_owned()));
    m.insert("message".to_owned(), Value::Str(e.message));
    if let Some(s) = e.suggest {
        m.insert("suggest".to_owned(), s);
    }
    if let Some(e) = e.edit {
        let mut edit = Map::new();
        edit.insert("number".to_owned(), Value::Num(f64::from(e.number)));
        edit.insert("op".to_owned(), e.op.map_or(Value::Null, Value::Str));
        edit.insert("reason".to_owned(), Value::Str(e.reason));
        m.insert("edit".to_owned(), Value::Obj(edit));
    }
    if let Some(n) = e.no_room {
        m.insert("noRoom".to_owned(), Value::Num(n as f64));
    }
    Value::Obj(m)
}

/// Runs the op named on its argument's wire bytes: the result's envelope.
pub fn call(op: &str, input: &[u8]) -> AlignedBuf {
    let result = match table().get(op) {
        None => Err(SohError { kind: "UnknownOp", message: format!("the module has no op {op}"), suggest: None, edit: None, no_room: None }),
        Some(f) => crate::wire::decode(input).and_then(f),
    };
    crate::handles::settle();
    match result {
        Ok(v) => envelope(OK, &v),
        Err(e) => envelope(ERROR, &error_value(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{decode, encode};

    fn result(buf: &AlignedBuf) -> (u32, Value) {
        let b = buf.as_bytes();
        (u32::from_le_bytes([b[0], b[1], b[2], b[3]]), decode(&b[8..]).unwrap())
    }

    #[test]
    #[should_panic(expected = "the op x.y is registered twice")]
    fn a_name_twice_panics() {
        let mut ops = Ops::new();
        fn f(v: Value) -> Result<Value, SohError> {
            Ok(v)
        }
        ops.add("x.y", f);
        ops.add("x.z", f);
        ops.add("x.y", f);
    }

    #[test]
    fn the_table_names_every_op_sorted() {
        let names: Vec<&str> = table().names().collect();
        assert!(names.contains(&"abi.ported") && names.contains(&"abi.simd") && names.contains(&"kernels.planArrangement"));
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted);
        let (status, v) = result(&call("abi.ported", &encode(&Value::Null)));
        assert_eq!(status, OK);
        assert_eq!(v, Value::List(names.iter().map(|n| Value::Str((*n).to_owned())).collect()));
    }

    #[test]
    fn errors_come_back_in_the_envelope() {
        let (status, v) = result(&call("no.such", &encode(&Value::Null)));
        assert_eq!(status, ERROR);
        let Value::Obj(m) = v else { panic!("not an object") };
        assert_eq!(m.get("kind"), Some(&Value::Str("UnknownOp".to_owned())));
        assert_eq!(m.get("message"), Some(&Value::Str("the module has no op no.such".to_owned())));
        assert_eq!(m.get("suggest"), None);
        // A broken argument buffer is the wire's error.
        let (status, v) = result(&call("abi.ported", &[200]));
        assert_eq!(status, ERROR);
        let Value::Obj(m) = v else { panic!("not an object") };
        assert_eq!(m.get("kind"), Some(&Value::Str("WireError".to_owned())));
        // A refusal keeps its suggest.
        let e = SohError::with_suggest("Too wide.", Value::Num(2.5));
        let Value::Obj(m) = error_value(e) else { panic!("not an object") };
        assert_eq!(m.iter().map(|(k, _)| k).collect::<Vec<_>>(), ["kind", "message", "suggest"]);
        assert_eq!(m.get("suggest"), Some(&Value::Num(2.5)));
    }

    #[test]
    fn simd_lanes_add_and_multiply_wrapping() {
        let mut a = Map::new();
        a.insert("a".to_owned(), Value::U32s(Arc::from(&[1u32, 2, 3, u32::MAX][..])));
        a.insert("b".to_owned(), Value::U32s(Arc::from(&[10u32, 20, 30, 2][..])));
        assert_eq!(simd(Value::Obj(a)).unwrap(), Value::U32s(Arc::from(&[33u32, 66, 99, 3][..])));
        assert_eq!(simd(Value::Null).unwrap_err().kind, "ArgError");
    }
}
