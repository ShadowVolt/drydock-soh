// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The marks before the eye of the one who sits: the helm's head-up display, the ring round the target locked on to, fire control's own marks. They lie over everything, on the view and not on the panel,
//! and the page draws them; it knows the window's shape and the eye, and this doesn't.
//!
//! **The measure** is half the view's height: y goes from -1 to 1 up it, and x is as long, from the middle. It is the game's own in every call that draws these: RenderNumber, RenderSprite and RenderAircraftHud
//! put their x and their widths through a projection that takes them times the window's height over its width (WindowAspectRatio, OpenShoresMain@063e763 src/lib/graphics/augleffects.h:723-732; augleffects.cpp:1780-1781,
//! :2258-2259, :2514-2515). So their numbers go over as they stand, and nothing is stretched by a wide window. A sprite's size is its whole side (:2243-2250).

use super::Desk;
use crate::format::units::FEET_PER_METER;
use crate::vec3::{distance, Vec3};

/// Where a mark's own places are counted from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum From {
    /// The middle of the view.
    Middle,
    /// The same, for what belongs to the head-up display: **the page dims it by the strength the user has set,** alpha times 0 to 10 tenths, and at 0 it isn't there (hudIntensity, augleffects.cpp:2289, :2521).
    Hud,
    /// Where this place of the ship's frame is seen. Out of view it stays at the edge, `edge` of the way out, and behind the viewer at the left or right edge, x turned about, and at the middle's height
    /// (OpenShoresMain@063e763 src/lib/atom/parts/dpstation.cpp:545-573).
    Place { at: Vec3, edge: f32 },
}

#[derive(Clone, PartialEq, Debug)]
pub enum What {
    /// A piece of a picture. Corners in the order lower left, lower right, upper right, upper left; `uv` the same, v = 0 at the picture's bottom row.
    Piece { picture: &'static str, corners: [[f32; 2]; 4], uv: [[f32; 2]; 4] },
    Line { from: [f32; 2], to: [f32; 2] },
    /// `high`: of its digits. `at`: where the first begins, on its baseline.
    Text { words: String, at: [f32; 2], high: f32 },
}

#[derive(Clone, PartialEq, Debug)]
pub struct Mark {
    pub from: From,
    pub what: What,
    pub color: [f32; 4],
    /// Laid on as light, each color by its own strength (GL_SRC_COLOR, GL_ONE_MINUS_SRC_COLOR), and not by its alpha.
    pub glows: bool,
    /// How much of its size it has with its place before the viewer, 1 as a rule, and with it behind (0.6 for the ring: .06 against .1). At 0 it isn't drawn there, so what looks otherwise behind is two marks.
    pub ahead: f32,
    pub behind: f32,
}

/// The picture every number and the whole head-up display come from, and its size.
const ITEMS: &str = "HudItems.png";
const ITEMS_PX: [f32; 2] = [1024.0, 64.0];

/// Where a number is counted from: its left end or its right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Ends {
    Begins,
    Ends,
}

/// What stands with a number (`sign` of RenderNumber).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Sign {
    /// A minus where it is one.
    Minus,
    /// Always, plus or minus, before it.
    Always,
    /// N or S after it, and no minus.
    NorthSouth,
    /// E or W after it.
    EastWest,
}

/// How a run of marks is laid on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Ink {
    pub from: From,
    pub color: [f32; 4],
    pub glows: bool,
}

impl Ink {
    /// A part of `HudItems.png`, `[left, bottom, right, top]` in its pixels with 0 at the bottom, on four corners as `What::Piece` has them.
    pub fn item(&self, corners: [[f32; 2]; 4], [s, t, u, v]: [f32; 4]) -> Mark {
        let at = |x: f32, y: f32| [x / ITEMS_PX[0], y / ITEMS_PX[1]];
        self.of(What::Piece { picture: ITEMS, corners, uv: [at(s, t), at(u, t), at(u, v), at(s, v)] })
    }
    pub fn of(&self, what: What) -> Mark {
        Mark { from: self.from, what, color: self.color, glows: self.glows, ahead: 1.0, behind: 1.0 }
    }

    /// RenderNumber (augleffects.cpp:1773-2032): `value` in the picture's own digits, `high` each, on `base`. How wide it came out.
    pub fn number(&self, out: &mut Vec<Mark>, value: i32, [x, base]: [f32; 2], high: f32, ends: Ends, sign: Sign) -> f32 {
        // Each digit has 21 by 32 pixels, and they stand 23 apart.
        let wide = high * 21.0 / 32.0;
        let digits = value.unsigned_abs().to_string();
        let signed = sign != Sign::Minus || value < 0;
        let full = wide * (digits.len() + usize::from(signed)) as f32;
        let mut left = if ends == Ends::Ends { x - full } else { x };
        let mut put = |[s, t, w, h]: [f32; 4]| {
            out.push(self.item(upright([left, base], [left + wide, base + high]), [s, t, s + w, t + h]));
            left += wide;
        };
        if signed && matches!(sign, Sign::Minus | Sign::Always) {
            put([if value < 0 { 160.5 } else { 176.5 }, 0.5, 15.0, 15.0]);
        }
        for d in digits.bytes() {
            put([f32::from(d - b'0') * 23.0 + 0.5, 16.5, 20.0, 31.0]);
        }
        // The letters are 6 and 5 pixels wide, and are drawn as wide as a digit.
        match (sign, value >= 0) {
            (Sign::NorthSouth, true) => put([47.5, 0.0, 5.0, 6.5]),
            (Sign::NorthSouth, false) => put([53.5, 0.0, 4.0, 6.5]),
            (Sign::EastWest, true) => put([58.5, 0.0, 4.0, 6.5]),
            (Sign::EastWest, false) => put([63.5, 0.0, 5.0, 6.5]),
            _ => {}
        }
        full
    }
}

/// A rectangle's corners in the order of `What::Piece`.
pub(super) fn upright([left, bottom]: [f32; 2], [right, top]: [f32; 2]) -> [[f32; 2]; 4] {
    [[left, bottom], [right, bottom], [right, top], [left, top]]
}

/// PoliticalStanceColor of a ship that is neutral and not a civilian's (OpenShoresMain@063e763 src/lib/data/core/dgdata.h:1268-1306): the one target is nobody's.
const NEUTRAL: [f32; 4] = [192.0 / 255.0, 192.0 / 255.0, 192.0 / 255.0, 1.0];

/// RenderSensorLock (OpenShoresMain@063e763 src/lib/atom/parts/dpstation.cpp:509-593): the ring and the meters, in the color of the target's stance, while the ship is locked on to it. For every station but the
/// engineer's, the power relay's and surgery's. Whether the sensors still have the target is the caller's to ask.
///
/// The meters are from the operator's place, where the game has the eye's: this doesn't know the eye. That is a meter or two.
pub fn lock(d: &Desk<'_>) -> Vec<Mark> {
    let Some(target) = d.sees.target.as_ref().filter(|_| d.ship.works.locked) else { return vec![] };
    let at = target.from_ship(&d.ship.works.motion.lies());
    let ink = Ink { from: From::Place { at, edge: 0.98 }, color: NEUTRAL, glows: true };
    let ring = What::Piece { picture: "txLockOn.png", corners: upright([-0.05; 2], [0.05; 2]), uv: upright([0.0; 2], [1.0; 2]) };
    // Behind the viewer the ring is smaller, and the number isn't.
    let mut out = vec![Mark { behind: 0.6, ..ink.of(ring) }];
    ink.number(&mut out, (distance(&at, &d.at) / FEET_PER_METER).ceil() as i32, [0.02, 0.02], 0.025, Ends::Begins, Sign::Minus);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where each piece begins and ends, and the pixel of the picture it begins at.
    fn number(value: i32, ends: Ends, sign: Sign) -> Vec<(f32, f32, f32)> {
        let ink = Ink { from: From::Hud, color: [1.0; 4], glows: false };
        let mut out = vec![];
        ink.number(&mut out, value, [1.0, 0.0], 0.32, ends, sign);
        let round = |x: f32| (x * 100.0).round() / 100.0;
        out.iter().map(|m| if let What::Piece { corners, uv, .. } = &m.what { (round(corners[0][0]), round(corners[1][0]), round(uv[0][0] * 1024.0)) } else { panic!() }).collect()
    }

    #[test]
    fn a_number_ends_or_begins_at_its_place_and_its_letter_counts() {
        assert_eq!(number(107, Ends::Begins, Sign::Minus), [(1.0, 1.21, 23.5), (1.21, 1.42, 0.5), (1.42, 1.63, 161.5)]);
        assert_eq!(number(-5, Ends::Ends, Sign::Always), [(0.58, 0.79, 160.5), (0.79, 1.0, 115.5)]);
        assert_eq!(number(0, Ends::Begins, Sign::Minus), [(1.0, 1.21, 0.5)]);
        assert_eq!(number(-9, Ends::Ends, Sign::EastWest), [(0.58, 0.79, 207.5), (0.79, 1.0, 63.5)]);
    }
}
