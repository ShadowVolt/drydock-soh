// SPDX-License-Identifier: MIT
//! drydock_engine: Drydock's core domain, geometry, hull, interior, checks, texture, render, import/export, and
//! design document layers, compiled separately from `drydock_js`, `drydock_preview`, and `drydock_core`.

#![deny(unsafe_code)]
#![allow(clippy::too_many_arguments, clippy::type_complexity, clippy::ptr_arg, clippy::excessive_precision)]

extern crate alloc;

#[macro_use]
pub mod given;

pub mod ops_table;
pub mod runtime;

/// Re-export under `crate::ops` and `crate::boundary` so existing engine modules keep their paths unchanged.
pub use crate::ops_table as ops;
pub use crate::runtime as boundary;

/// JavaScript rules re-exported from `drydock_js`, plus `json.rs` (which depends on `wire`).
pub mod js {
    pub use drydock_js::{jsmath, jsnum, jsstr, map};
    #[path = "json.rs"]
    pub mod json;
}

/// The small subset of `api` modules that engine files (and proof tests) call directly.
pub mod plain_api {
    #[path = "../api/hand_edits.rs"]
    pub mod hand_edits;
    #[path = "../api/live_symmetry.rs"]
    pub mod live_symmetry;
    #[path = "../api/plain.rs"]
    pub mod plain;
}
pub use crate::plain_api as api;

pub mod build;
pub mod checks;
pub mod companion;
pub mod export;
pub mod fit;
pub mod format;
pub mod geometry;
pub mod handles;
pub mod import;
pub mod interior;
pub mod kernels;
pub mod knowledge;
pub mod mesh;
pub mod model;
pub mod planned;
pub mod render;
pub mod rev;
pub mod texture;
pub mod vec3;
pub mod wire;
