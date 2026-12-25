// SPDX-License-Identifier: MIT
//! The most triangles one call may build, Drydock's safety limit (checks/triangle-budget.ts): the builders that multiply
//! their input (array, mesh, loft's strips, place_kit, split_lengthwise) work out their output from their arguments and
//! refuse past it before building anything, so a short request can't use up the module's memory.

use crate::checks::data::MAX_MEMORY_BYTES;
use crate::format::errors::SohError;
use crate::js::jsnum::to_locale_en_us;
use crate::mesh::Mesh;
use crate::wire::Value;
use std::sync::Arc;
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The fewest bytes the game gives one triangle: half a flat quad face, the face fields 35 + sizeof(AuScQuadPack) 200 over
/// its two triangles (AuScFaceQuad::MemoryUsage, OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:3463-3468; memory.rs
/// QUAD_FACE_BYTES), counted as the 235 bytes of two triangles so the sum stays whole.
const TWO_TRIANGLE_BYTES: f64 = 235.0;

/// Drydock's safety limit, not the game's: 1000 % of the game's memory limit, 1,200,000,000 bytes by the game's count (the
/// owner's ruling of 2026-12-14). The game's own limit, 120,000,000 bytes (MAX_MEMORY_BYTES), is held only at Finalize and
/// library save; edits and imports never refuse for it. Past this, Drydock refuses a call so large it could fail itself (a
/// hostile file, or a request that multiplies into millions of faces).
pub const SAFETY_MEMORY_BYTES: f64 = 10.0 * MAX_MEMORY_BYTES;

/// The most triangles one builder call, one list of faces as shapes, or one edit call in all may build, and the most a
/// design may hold after an edit: SAFETY_MEMORY_BYTES at the fewest bytes a triangle takes (TWO_TRIANGLE_BYTES for two),
/// 10,212,765.
pub fn max_shape_triangles() -> f64 {
    ((2.0 * SAFETY_MEMORY_BYTES) / TWO_TRIANGLE_BYTES).floor()
}

/// The first memory figure the game's Finalize refuses: it takes perc = memSize / SizeLimitPerc() in whole numbers and
/// errors only when perc > 100 (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:350-359, 389-397), so from
/// 101 x 1,200,000 = 121,200,000 bytes.
pub fn finalize_refuses_from() -> f64 {
    101.0 * (MAX_MEMORY_BYTES / 100.0).trunc()
}

fn grouped(x: f64) -> String {
    to_locale_en_us(x, 0, 3)
}

/// What an edit's or import's note adds about a design of `bytes` (the game's memory figure): nothing within the game's
/// limit; past it, that Finalize will refuse it (from `finalize_refuses_from`), or that it is over the limit though
/// Finalize still takes it. Edits never refuse for this: the game's limit is held at Finalize and library save.
pub fn over_game_limit_note(bytes: f64) -> String {
    let (limit, refuses) = (grouped(MAX_MEMORY_BYTES), grouped(finalize_refuses_from()));
    if bytes >= finalize_refuses_from() {
        return format!("; that is over the game's {limit}-byte limit, so Finalize will refuse the design until it is under {refuses} bytes");
    }
    if bytes > MAX_MEMORY_BYTES {
        return format!("; that is over the game's {limit}-byte limit, though Finalize, which drops the fraction of a percent, still takes it under {refuses} bytes");
    }
    String::new()
}

/// `n` as a message writes it: "1 triangle", "10,212,765 triangles".
pub fn triangles(n: f64) -> String {
    format!("{} triangle{}", grouped(n), if n == 1.0 { "" } else { "s" })
}

/// The triangles in `faces`.
pub fn triangle_count(faces: &Arc<Mesh>) -> u32 {
    (faces.corners_len() / 3) as u32
}

/// The refusal for a call that would build past `limit` triangles: `what`, then `makes` ("these polygons make 1,000
/// triangles"), then `after`; `suggest` is the value a hint in `after` names, as data.
pub fn over_budget_at(limit: f64, what: &str, makes: &str, after: Option<&str>, suggest: Option<&Value>) -> SohError {
    let after = after.unwrap_or("");
    let message = format!("{what}: {makes}, and one call may build at most {}, Drydock's safety limit (ten times what the game can hold){after}", triangles(limit));
    match suggest {
        Some(s) => SohError::with_suggest(message, s.clone()),
        None => SohError::new(message),
    }
}

/// `over_budget_at` for a call that would build past `max_shape_triangles`. (`after` is '' when left out.)
pub fn over_budget(what: &str, makes: &str, after: Option<&str>, suggest: Option<&Value>) -> SohError {
    over_budget_at(max_shape_triangles(), what, makes, after, suggest)
}
