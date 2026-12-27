// SPDX-License-Identifier: MIT
//! Every limit that exists only because of what the game does today, in one place, so that a fix in the game raises it
//! here and nowhere else. None of them refuses anything: Drydock aims, notes, loosens or chooses a default by them.
//! Whole numbers a caller compares with counts are f64, as counts are.

/// Faces of one walked part. The game tests every face of a void once a point is in its box
/// (OpenShoresMain@063e763 src/lib/math/auscface.cpp:4453-4480; look-ups §1.4 has the estimate behind the three).
pub struct FaceLimits {
    /// What a shape is made for.
    pub aim: f64,
    /// Up to here nothing is said.
    pub quiet: f64,
    /// Past here curves are cut coarser and fits loosened by themselves, with the error said.
    pub note: f64,
}
pub const WALKED_FACES: FaceLimits = FaceLimits { aim: 24.0, quiet: 64.0, note: 128.0 };

/// Faces, in all, of the barriers that make one object solid.
pub const SOLID_FACES: f64 = 24.0;

/// Room parts for one light group: the first the game finds sets the group's light
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:6277-6293; look-ups §2.2).
pub const ROOM_PARTS_PER_LIGHT: f64 = 1.0;

/// More walked parts than this, and a room starts as a player space: crew off.
pub const PLAYER_SPACE_PATCHES: f64 = 24.0;

/// The turns per patch Drydock writes, in degrees. Another one read from a file is kept and used. The first is the default
/// (companion/rooms.rs DEFAULT_TURN_DEG); 45 is the ceiling.
pub const TURNS_PER_PATCH_DEG: [f64; 4] = [15.0, 22.5, 30.0, 45.0];

/// The parts a design can number: QHash<quint16, ...> (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:358).
pub const MOST_PARTS: f64 = 65535.0;

/// How far two patches overlap, in feet. Patches that only touch leave a slit of 0.28 in at a seam; build's usual overlap,
/// 0.98 ft, makes the floor jump 3 in (look-ups §1.7).
pub const PATCH_OVERLAP_FT: f64 = 0.05;

/// A route longer than this is said to be long, in feet: the game tests sight in steps of 1 ft, each over every part
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:5030-5090).
pub const LONG_ROUTE_FT: f64 = 1000.0;

/// How far inside the hull a walked space made from it ends, in feet. The game stops a step into a solid only if 2.33 ft further on is still in the part's picture, which ends about 2 ft past the skin in
/// pixels of 1.64 ft (OpenShoresMain@063e763 src/lib/math/auscsilhouette.cpp:114-148). From here on that place is in the hull itself, so it holds on any wall, met at any slant.
pub const HULL_INSET_FT: f64 = 2.35;
/// The least of it in a narrow part (0.2 m).
pub const LEAST_HULL_INSET_FT: f64 = 0.6562;
/// What a narrow part leaves the middle of somebody from side to side: 1 ft each way, and a hair.
const LEFT_EACH_WAY_FT: f64 = 1.02;

/// The same for a part `least_width_ft` wide at its narrowest: all of it from 6.74 ft on, and in a narrower one as much as leaves a person room. Walked in hulls 5 to 20 ft wide, nobody got out at 2 ft and
/// over, while some did at 1.75 ft and many at 1 ft: so a thin part gives up room before distance.
pub fn hull_inset_ft(least_width_ft: f64) -> f64 {
    (least_width_ft / 2.0 - LEFT_EACH_WAY_FT).max(LEAST_HULL_INSET_FT).min(HULL_INSET_FT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_part_has_people_nearer_its_hull() {
        assert_eq!([6.8, 12.0, 300.0].map(hull_inset_ft), [HULL_INSET_FT; 3]);
        assert_eq!([1.0, 3.3].map(hull_inset_ft), [LEAST_HULL_INSET_FT; 2]);
        // As near as nobody got out, wherever a person has room at that.
        assert!(hull_inset_ft(6.1) > 2.0 && hull_inset_ft(5.0) < 2.0);
    }
}
