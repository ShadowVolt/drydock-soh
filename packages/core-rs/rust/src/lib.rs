// SPDX-License-Identifier: MIT
//! drydock_core: Drydock's core in Rust, built to one WebAssembly module (core-rs.wasm) with plain exports over its
//! linear memory. The TypeScript loader (src/index.ts) calls ops by name with values in the wire format (wire.rs)
//! through the boundary (boundary.rs, the only unsafe code). Each part of the crate adds its ops to the table
//! (ops.rs). There is no wasm-bindgen and no generated glue.
//!
//! It is split into four workspace crates so unchanged layers stay cached: `drydock_js` (JS number/math/string rules),
//! `drydock_engine` (file format, document, companion, geometry, checks, build/hull, interior, texture, render,
//! import/export), `drydock_preview` (preview simulation and figures), and this root `drydock_core` (boundary, ops,
//! host, api bindings, and optional harness).
//! The `harness` feature builds core-rs-harness.wasm, with the harness's ops beside the rest.

#![deny(unsafe_code)]
// The port keeps the TypeScript core's signatures and the digits of its constants.
#![allow(clippy::too_many_arguments, clippy::type_complexity, clippy::ptr_arg, clippy::excessive_precision)]

extern crate alloc;
#[macro_use]
extern crate drydock_engine;

pub use drydock_engine::{
    build, checks, companion, export, fit, format, geometry, given, handles, import, interior, kernels, knowledge, mesh, model, planned, render, rev, texture,
    vec3, wire,
};
pub use drydock_preview::{figure, preview};

/// JavaScript rules re-exported from `drydock_engine` (and `drydock_js`), plus the harness ops when enabled.
pub mod js {
    pub use drydock_engine::js::{jsmath, jsnum, jsstr, json, map};
    #[cfg(feature = "harness")]
    #[path = "harness_ops.rs"]
    pub mod harness_ops;
}

pub mod api;
pub mod boundary;
pub mod host;
#[cfg(feature = "harness")]
mod harness;
pub mod ops;

// The plan's float rules, held by the compiler: whatever flags reach the build (a `[target.'cfg(...)']` section of a
// cargo config, an environment variable, a `--config` on the command line), the wasm build has 128-bit SIMD and never
// relaxed SIMD, whose results may differ between engines. target-features.test.ts reads the flags too.
#[cfg(all(target_arch = "wasm32", target_feature = "relaxed-simd"))]
compile_error!("drydock_core is never built with relaxed SIMD (its results may differ between engines); remove the flag that turns on target-feature relaxed-simd");
#[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
compile_error!("drydock_core's wasm build needs target-feature +simd128 (rust/.cargo/config.toml)");
