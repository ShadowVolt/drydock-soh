// SPDX-License-Identifier: MIT
//! drydock_core: Drydock's core in Rust, built to one WebAssembly module (core-rs.wasm) with plain exports over its
//! linear memory. The TypeScript loader (src/index.ts) calls ops by name with values in the wire format (wire.rs)
//! through the boundary (boundary.rs, the only unsafe code). Each part of the crate adds its ops to the table
//! (ops.rs). There is no wasm-bindgen and no generated glue.
//!
//! It is the whole core: the file format, the design's document and its edits (model), the companion, geometry, checks,
//! the build and hull tools, textures, renders, import and export, and the api's ops over them (api). JavaScript's number,
//! math and string rules are in js, the plan arrangement of room outlines in kernels. It was ported file by file from a core in TypeScript,
//! which the repository has in its release e679c7df; where a comment names a .ts file, it is that core's.
//! The `harness` feature builds core-rs-harness.wasm, with the harness's ops beside the rest.

#![deny(unsafe_code)]
// The port keeps the TypeScript core's signatures and the digits of its constants.
#![allow(clippy::too_many_arguments, clippy::type_complexity, clippy::ptr_arg, clippy::excessive_precision)]

extern crate alloc;

#[macro_use]
pub mod given;

pub mod api;
pub mod boundary;
pub mod companion;
pub mod format;
pub mod handles;
pub mod host;
#[cfg(feature = "harness")]
mod harness;
pub mod js;
pub mod kernels;
pub mod mesh;
pub mod model;
pub mod ops;
pub mod rev;
pub mod vec3;
pub mod wire;

// The layers still to come (planned.rs).
pub mod build;
pub mod checks;
pub mod export;
pub mod figure;
pub mod fit;
pub mod geometry;
pub mod import;
pub mod interior;
pub mod knowledge;
pub mod preview;
pub mod render;
pub mod texture;
pub mod planned;

// The plan's float rules, held by the compiler: whatever flags reach the build (a `[target.'cfg(...)']` section of a
// cargo config, an environment variable, a `--config` on the command line), the wasm build has 128-bit SIMD and never
// relaxed SIMD, whose results may differ between engines. target-features.test.ts reads the flags too.
#[cfg(all(target_arch = "wasm32", target_feature = "relaxed-simd"))]
compile_error!("drydock_core is never built with relaxed SIMD (its results may differ between engines); remove the flag that turns on target-feature relaxed-simd");
#[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
compile_error!("drydock_core's wasm build needs target-feature +simd128 (rust/.cargo/config.toml)");
