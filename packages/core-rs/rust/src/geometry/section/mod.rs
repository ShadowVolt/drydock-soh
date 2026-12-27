// SPDX-License-Identifier: MIT
//! A slice through the ship's parts at a plane, and how two parts sit against each other: the outlines (slice.rs), what they say of gaps, depths and
//! heights (relate.rs), and the distance of two parts at a point in space (apart.rs). The solids and what is inside one: geometry/joins/solid.rs.
//! Nothing is drawn here (render/section/) and nothing is put in words (packages/tools/src/tools/see/section-words.ts).

pub mod apart;
pub mod relate;
pub mod slice;
#[cfg(test)]
mod tests;
