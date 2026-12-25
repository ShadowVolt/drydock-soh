// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What stands outside the ship for its instruments: the one target, which the fight puts there (fight/mod.rs), and a small solar system for the navigation panel. `Outside` is what a person can tell of the surroundings;
//! this is what only a panel shows.
//!
//! The target stands in the world's frame (world.rs), in feet, and `Target::from_ship` has it as the ship does.

use super::frames::Lies;
use crate::vec3::Vec3;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Sees {
    pub target: Option<Target>,
}

/// A ship the user picked from their files, as the instruments have it: `fight::foe::Foe::seen` makes it anew whenever it was hit.
#[derive(Clone, PartialEq, Debug)]
pub struct Target {
    /// The ship's name, and its design's.
    pub name: String,
    pub class: String,
    /// TypeName: "Station", "Spaceship" or "Starship".
    pub kind: String,
    pub quality: u8,
    /// For a tractor bay's words.
    pub mass_kg: f64,
    /// Where it is aimed at, in the world's frame. It stands still there.
    pub at: Vec3,
    /// Whole m³.
    pub volume: u32,
    /// Of its structure alone, as the game reports them.
    pub hits: u32,
    pub hits_max: u32,
}

pub fn screen_name(name: &str, quality: u8) -> String {
    format!("{name} Q{quality}")
}

impl Target {
    /// Where the ship has it, for a scope, a turret and the ring on the view.
    pub fn from_ship(&self, lies: &Lies) -> Vec3 {
        lies.place_in(&self.at)
    }
    /// ScreenName (OpenShoresMain@063e763 src/lib/atom/systems/ausensorblip.cpp:2494-2497).
    pub fn screen_name(&self) -> String {
        screen_name(&self.name, self.quality)
    }
    /// InfoLines (OpenShoresMain@063e763 src/lib/atom/systems/ausensorblip.cpp:2499-2524), without the empire. The fifth is the one fire control writes beside the target.
    pub fn lines(&self) -> Vec<String> {
        let hits = if self.hits == self.hits_max { format!("{} hp", grouped(self.hits)) } else { format!("{}/{} hp", grouped(self.hits), grouped(self.hits_max)) };
        vec![self.kind.clone(), self.screen_name(), format!("{} class", self.class), format!("{}m\u{b3}", self.volume), hits]
    }
}

/// %L1: thousands apart, as an American PC writes them.
fn grouped(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    out
}
