// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The shields' panel: their switch, what each of the six sides gets, and the cloak (OpenShoresMain@063e763 src/lib/atom/parts/dpstationshield.cpp: painting :207-432, controls :495-768).

use super::hits::{area, Area, Hit};
use super::marks::Mark;
use super::{Desk, Panel};
use crate::format::errors::SohError;
use crate::preview::works::{Shields, Share, Side};
use crate::render::pane::{solid, Pane, Rect, Screen};

/// Its controls, by the game's names (CI_...).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    PowerOnOff,
    Reset,
    /// CI_FrontAll and the 23 like it.
    Give(Side, Share),
    CloakOnOff,
}

/// OpenShoresMain@063e763 src/lib/atom/parts/dpstationshield.cpp:783-810.
const AREAS: &[Area<Press>] = &[
    area(Press::PowerOnOff, [4, 108, 16, 16]),
    area(Press::Reset, [236, 4, 16, 16]),
    area(Press::Give(Side::Front, Share::All), [243, 104, 9, 9]),
    area(Press::Give(Side::Front, Share::Less), [243, 84, 9, 9]),
    area(Press::Give(Side::Front, Share::More), [243, 94, 9, 9]),
    area(Press::Give(Side::Front, Share::Nothing), [243, 74, 9, 9]),
    area(Press::Give(Side::Back, Share::All), [15, 46, 9, 9]),
    area(Press::Give(Side::Back, Share::Less), [15, 26, 9, 9]),
    area(Press::Give(Side::Back, Share::More), [15, 36, 9, 9]),
    area(Press::Give(Side::Back, Share::Nothing), [15, 16, 9, 9]),
    area(Press::Give(Side::Left, Share::All), [33, 96, 9, 9]),
    area(Press::Give(Side::Left, Share::Less), [33, 76, 9, 9]),
    area(Press::Give(Side::Left, Share::More), [33, 86, 9, 9]),
    area(Press::Give(Side::Left, Share::Nothing), [33, 66, 9, 9]),
    area(Press::Give(Side::Right, Share::All), [225, 54, 9, 9]),
    area(Press::Give(Side::Right, Share::Less), [225, 34, 9, 9]),
    area(Press::Give(Side::Right, Share::More), [225, 44, 9, 9]),
    area(Press::Give(Side::Right, Share::Nothing), [225, 24, 9, 9]),
    area(Press::Give(Side::Top, Share::All), [179, 115, 9, 9]),
    area(Press::Give(Side::Top, Share::Less), [179, 95, 9, 9]),
    area(Press::Give(Side::Top, Share::More), [179, 105, 9, 9]),
    area(Press::Give(Side::Top, Share::Nothing), [179, 85, 9, 9]),
    area(Press::Give(Side::Bottom, Share::All), [79, 34, 9, 9]),
    area(Press::Give(Side::Bottom, Share::Less), [79, 14, 9, 9]),
    area(Press::Give(Side::Bottom, Share::More), [79, 24, 9, 9]),
    area(Press::Give(Side::Bottom, Share::Nothing), [79, 4, 9, 9]),
];
/// OpenShoresMain@063e763 src/lib/atom/parts/dpstationshield.cpp:818.
const CLOAK: &[Area<Press>] = &[
    area(Press::CloakOnOff, [236, 46, 16, 16]),
];

/// By `Side`: where its bar and its picture are put, and the picture's name but for the strength, 0 to 10 (dpstationshield.cpp:319-347).
const SIDES: [([i32; 2], [i32; 2], &str); 6] = [
    ([234, 75], [193, 74], "txShieldFront"),
    ([6, 17], [26, 18], "txShieldBack"),
    ([24, 67], [44, 66], "txShieldLeft"),
    ([216, 25], [172, 25], "txShieldRight"),
    ([170, 86], [91, 79], "txShieldTop"),
    ([70, 5], [90, 24], "txShieldBottom"),
];
const BAR: [i32; 2] = [5, 37];

/// The bar's lit pixels and the picture's strength for a side's charge, of `units` the ship was built with and `working` that have power. The game counts the share of working units twice: a charge ends
/// at that share already. And `working` is whole and `units` isn't, so full shields can be a little over 1: their strength is then past 10, for which there is no picture, and the last one stays.
fn lit(charge: f64, working: f64, units: f64) -> Option<(i32, i32)> {
    let share = (charge / units) as f32 * (working / units) as f32;
    share.is_finite().then(|| ((share * BAR[1] as f32).ceil() as i32, (share * 10.0).ceil() as i32))
}

/// The panel of one station.
#[derive(Clone, PartialEq, Debug)]
pub struct ShieldPanel {
    /// m_CloakButtonLive: the ship can cloak, so there is a button for it.
    pub cloak: bool,
}

impl Panel for ShieldPanel {
    type Press = Press;
    const BASE: &'static str = "txConsoleShield.bmp";

    fn new(d: &Desk<'_>) -> ShieldPanel {
        ShieldPanel { cloak: d.ship.works.of.cloaks }
    }
    fn areas(&self) -> Vec<&'static [Area<Press>]> {
        if self.cloak { vec![AREAS, CLOAK] } else { vec![AREAS] }
    }
    fn keys() -> &'static [(&'static str, Press)] {
        // dpstationshield.cpp:30-37.
        &[("shieldsPower", Press::PowerOnOff), ("shieldsBalance", Press::Reset)]
    }

    fn press(&mut self, d: &mut Desk<'_>, hit: Hit<Press>) -> Result<(), SohError> {
        if d.ship.power.is_new {
            return Ok(());
        }
        match hit.does {
            Press::PowerOnOff => d.ship.set_shields(match d.ship.works.shields {
                Shields::Up => Shields::Down,
                Shields::Down => Shields::Off,
                Shields::Off => Shields::Up,
            }),
            Press::Reset => d.ship.balance_shields(),
            Press::Give(side, share) => d.ship.give_shield(side, share),
            Press::CloakOnOff => d.ship.toggle_cloak(d.outside, d.now),
        }
        Ok(())
    }

    fn paint(&mut self, d: &Desk<'_>, to: &mut Screen) -> Result<(), SohError> {
        let w = &d.ship.works;
        let [button, light] = match w.shields {
            Shields::Up => ["ec_PowerOn.bmp", "ec_StatusLightGreen.bmp"],
            Shields::Down => ["ec_PowerPark.bmp", "ec_StatusLightPurple.bmp"],
            Shields::Off => ["ec_PowerOff.bmp", "ec_StatusLightOff.bmp"],
        };
        to.put_picture(4, 108, button);
        to.put_picture(5, 91, light);

        if self.cloak {
            // CloakPanelState (dpstationshield.cpp:420-431).
            let [button, light] = if w.cloak_refused > d.now {
                ["ec_CloakReady.bmp", "ec_StatusLightPurple.bmp"]
            } else if w.cloaked {
                ["ec_CloakOn.bmp", "ec_StatusLightGreen.bmp"]
            } else if w.cloak_cools > d.now {
                ["ec_CloakCooling.bmp", "ec_StatusLightPurple.bmp"]
            } else {
                ["ec_CloakReady.bmp", "ec_StatusLightOff.bmp"]
            };
            to.put_picture(236, 46, button);
            to.put_picture(237, 29, light);
        }

        for ((bar, picture, name), charge) in SIDES.into_iter().zip(w.shield_charge) {
            let mut p = Pane::new(BAR[0], BAR[1], [61, 75, 77]);
            // Down, they hold their charge and shield nothing.
            let strength = match (w.shields, lit(charge, w.shield_units(), w.of.shield_units)) {
                (Shields::Off, _) => Some(0),
                (state, Some((high, strength))) => {
                    p.fill(Rect::new(0, BAR[1] - high, BAR[0], high), solid([195, 241, 247]));
                    Some(if state == Shields::Up { strength } else { 0 })
                }
                // A ship without shields.
                (state, None) => (state == Shields::Down).then_some(0),
            };
            to.put(bar[0], bar[1], &p);
            if let Some(s) = strength.filter(|s| (0..=10).contains(s)) {
                to.put_picture(picture[0], picture[1], &format!("{name}{s}.png"));
            }
        }
        Ok(())
    }

    fn marks(&self, d: &Desk<'_>) -> Vec<Mark> {
        super::marks::lock(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_is_rounded_up_and_can_pass_the_last_picture() {
        assert_eq!([lit(0.0, 8.0, 8.0), lit(0.1, 8.0, 8.0), lit(4.0, 8.0, 8.0), lit(8.0, 8.0, 8.0)], [Some((0, 0)), Some((1, 1)), Some((19, 5)), Some((37, 10))]);
        // Half the units work: full is a quarter.
        assert_eq!(lit(4.0, 4.0, 8.0), Some((10, 3)));
        assert_eq!(lit(101.0, 101.0, 100.3), Some((38, 11)));
        assert_eq!(lit(0.0, 0.0, 0.0), None);
    }
}
