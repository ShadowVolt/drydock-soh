// SPDX-License-Identifier: MIT
//! drydock_preview: Preview simulation, crew, flight, planets, and drawn figures, compiled above `drydock_engine` so
//! edits to preview code never recompile the engine crate (and edits to `api/` never recompile preview).

#![deny(unsafe_code)]
#![allow(clippy::too_many_arguments, clippy::type_complexity, clippy::ptr_arg, clippy::excessive_precision)]

#[macro_use]
extern crate drydock_engine;

pub use drydock_engine::{build, checks, companion, format, geometry, given, import, interior, js, mesh, model, render, texture, vec3, wire};

pub mod figure;
pub mod preview;
