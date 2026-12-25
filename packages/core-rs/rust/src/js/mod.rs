// SPDX-License-Identifier: MIT
//! JavaScript's rules where Drydock's stored text and figures depend on them, so the Rust core computes what the
//! TypeScript core does, bit for bit:
//!
//! - jsnum.rs: number text (`String(x)`, `toFixed`, `toPrecision`, `toExponential`, `toString(radix)`, en-US
//!   `toLocaleString` and `Intl.NumberFormat`), text to number, and the conversions and `Math` helpers whose meaning
//!   differs from Rust's (`Math.round`, `max`, `min`, `sign`, `fround`, `imul`, `x | 0`, `x >>> 0`).
//! - jsmath.rs: the transcendental `Math` functions and `**`, correctly rounded (one answer on every engine), and V8's
//!   `Math.hypot`.
//! - jsstr.rs: string order and length by UTF-16 code units, the default sorts, and case mapping.
//! - map.rs: `Map` and `Set`, walked in the order their keys were put in.
//! - json.rs: an object's key order (`Map`), `JSON.parse` and `JSON.stringify`.

#[cfg(feature = "harness")]
pub mod harness_ops;
pub mod jsmath;
pub mod jsnum;
pub mod jsstr;
pub mod json;
pub mod map;
