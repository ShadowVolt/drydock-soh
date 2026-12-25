// SPDX-License-Identifier: MIT
//! The 3D cursor (companion/cursor.ts).

use super::given::nums;
use crate::companion::UnusedEntries;
use crate::companion::Companion;
use crate::planned::Makers;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Why `v` can't be a stored cursor, or null: three finite numbers.
pub fn cursor_problem(v: &Value) -> Option<String> {
    if nums::<3>(Some(v)).is_some() { None } else { Some("the 3D cursor is a point [x, y, z] of three finite numbers in feet".to_owned()) }
}

/// The cursor's place in feet; [0, 0, 0] when the companion keeps none.
pub fn cursor_of(c: &Arc<Companion>) -> Vec3 {
    c.cursor.unwrap_or([0.0; 3])
}

/// `c` with the cursor at `at`.
pub fn with_cursor(c: &Arc<Companion>, at: &Vec3) -> Arc<Companion> {
    if cursor_of(c) == *at {
        return c.clone();
    }
    // A cursor kept as read because it couldn't be used goes: this one takes its place.
    let unused = match &c.unused {
        Some(u) if u.cursor.is_some() => Some(Arc::new(UnusedEntries { cursor: None, ..(**u).clone() })),
        u => u.clone(),
    };
    Arc::new(Companion { cursor: (*at != [0.0; 3]).then_some(*at), unused, ..(**c).clone() })
}
