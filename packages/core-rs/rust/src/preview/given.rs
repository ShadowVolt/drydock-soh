// SPDX-License-Identifier: MIT
//! What every file of Preview uses.

/// Milliseconds since the run began. There is no other clock in here: nothing asks for the time of day, so a walk can be played again.
pub type Ms = u64;

/// The player's tick: the client's loop aims at this (d_SyncInterval, OpenShoresMain@063e763 src/lib/client/core/aumodel.cpp:23, :174, :340-343).
pub const PLAYER_TICK_MS: Ms = 10;
/// The crew's tick, 30 a second on the server (OpenShoresMain@063e763 src/lib/atom/simulation/dttick.h:52-55).
pub const CREW_TICK_MS: Ms = 33;
pub const DEG2RAD: f64 = std::f64::consts::PI / 180.0;
/// GravityStandard, ft/s² (OpenShoresMain@063e763 src/lib/util/audef.h:1126).
pub const GRAVITY: f64 = 32.0;
