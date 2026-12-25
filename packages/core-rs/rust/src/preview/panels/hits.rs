// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Which controls of a panel the pointer is on (DiControlInputArray::SampleControls, OpenShoresMain@063e763 src/lib/atom/controls/dicontrolinput.cpp:1224-1255). A panel's areas are a table; **every one that
//! holds the pixel fires**, in the table's order, whatever the game's own comments say of the first alone.

use crate::render::pane::{At, Rect, PANEL_PX};
use crate::render::sampler::game_image;

/// A pixel of a panel's picture, x from its left and y **from its bottom**.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pixel {
    pub x: i32,
    pub y: i32,
}

impl Pixel {
    /// `u` and `v`: 0 to 1 along the panel's lower and left edge, as a ray meets it.
    pub fn at(u: f64, v: f64) -> Pixel {
        Pixel { x: (u * f64::from(PANEL_PX[0])) as i32, y: (v * f64::from(PANEL_PX[1])) as i32 }
    }
}

/// DiPanelControl: a rectangle and what it does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Area<P> {
    /// Its lower left corner and its size.
    at: Rect,
    does: P,
    /// It is made to fire again for as long as the button is down (m_bContinuous). **The client never asks for that:** its one call for a panel is at the button's release, with `bContinuous` false
    /// (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:6380), so here too a click turns a scope by one step.
    repeats: bool,
    /// It is told where in it the pointer is.
    wants_place: bool,
}

pub(super) const fn area<P>(does: P, [x, y, w, h]: [i32; 4]) -> Area<P> {
    Area { at: Rect::new(x, y, w, h), does, repeats: false, wants_place: false }
}

impl<P: Copy> Area<P> {
    pub(super) const fn repeats(self) -> Area<P> {
        Area { repeats: true, ..self }
    }
    pub(super) const fn wants_place(self) -> Area<P> {
        Area { wants_place: true, ..self }
    }
}

/// A control that fired.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hit<P> {
    pub does: P,
    /// Where in its area, x from the left and y **from the top**, as a pane counts; for a key, and for an area that doesn't ask, None.
    pub place: Option<At>,
}

/// All that fire at `at`. `held`: the button was down before, so only those that repeat do.
pub fn hits<P: Copy>(areas: &[&'static [Area<P>]], at: Pixel, held: bool) -> Vec<Hit<P>> {
    let on = |a: &&Area<P>| (a.repeats || !held) && a.at.holds([at.x, at.y]);
    // bottom() of the QRect, which is its last row, less the pixel's.
    let place = |a: &Area<P>| a.wants_place.then(|| [at.x - a.at.x, a.at.y + a.at.h - 1 - at.y]);
    areas.iter().flat_map(|a| a.iter()).filter(on).map(|a| Hit { does: a.does, place: place(a) }).collect()
}

/// Whether a place on the scopes' screen shows, and not the frame round it: white in the mask (TestInsideScreenMask, OpenShoresMain@063e763 src/lib/atom/parts/dpstationweapon.cpp:2016-2033). The buttons in its
/// corners lie outside it.
pub fn in_screen([x, y]: At) -> bool {
    game_image("sc_ScreenMask.bmp").is_some_and(|m| {
        let inside = Rect::new(0, 0, m.w as i32, m.h as i32).holds([x, y]);
        inside && m.px.as_chunks::<4>().0[m.w as usize * y as usize + x as usize][..3] == [255; 3]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: &[Area<char>] = &[area('a', [4, 107, 16, 16]), area('r', [30, 20, 3, 3]).repeats()];
    const SCREEN: &[Area<char>] = &[area('s', [24, 5, 227, 119]).wants_place()];

    fn fired(x: i32, y: i32, held: bool) -> String {
        hits(&[LEFT, SCREEN], Pixel { x, y }, held).iter().map(|h| h.does).collect()
    }

    #[test]
    fn an_area_ends_before_its_size_and_all_that_hold_the_pixel_fire() {
        assert_eq!([fired(4, 107, false), fired(19, 122, false), fired(20, 122, false), fired(19, 123, false)], ["a", "a", "", ""]);
        assert_eq!([fired(31, 21, false), fired(31, 21, true), fired(100, 60, true)], ["rs", "r", ""]);
    }

    #[test]
    fn a_place_counts_from_the_top_of_its_area() {
        let place = |x, y| hits(&[SCREEN], Pixel { x, y }, false)[0].place;
        assert_eq!([place(24, 123), place(250, 5)], [Some([0, 0]), Some([226, 118])]);
        assert_eq!(Pixel::at(0.5, 0.999), Pixel { x: 128, y: 127 });
    }
}
