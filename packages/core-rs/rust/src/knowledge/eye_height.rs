// SPDX-License-Identifier: MIT
//! The standing eye height Drydock's first-person views use by default (Stand here, and the walk built on it).

use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The default eye height, in feet: the Eye Height the game's character screen shows for its default character, 1.68 m (read
/// from that screen, 2026-12; it prints it to 0.01 m, OpenShoresMain@ae5f268 src/lib/client/player/auintrobase.cpp:2205). The
/// game derives it as the standing body's CG height plus its head's camera point (OpenShoresMain@ae5f268
/// src/lib/atom/ui/aubodyrenderwidget.cpp:913-919), which needs the pose code and the head and foot models, so Drydock takes
/// the screen's reading instead of computing it.
pub const DEFAULT_EYE_FT: f64 = 1.68 / 0.3048;
