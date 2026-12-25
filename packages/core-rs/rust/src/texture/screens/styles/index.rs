// SPDX-License-Identifier: MIT
//! The screen styles there are, and how to write one.
//!
//! A style is the look of a screen, apart from its structure. The layouts (../layouts.rs) say where things go: a frame, a row of
//! buttons, a column of readouts. A style says how each is drawn. It is data (palettes, a font, metrics) and a handful of
//! small drawing functions, all of the trait `ScreenStyle` (../draw.rs), so a new look needs a new style and never a new layout.
//!
//! 1. Copy model.rs, the least a style can be, and rename it. plain.rs and lcars.rs are fuller. Draw from scratch: no studio
//!    artwork, fonts or logos.
//! 2. Give it a `name` and a `description` of one line.
//! 3. Give it `palettes`, at least one (`palette` names the default), and one for each alert. A palette is a background, the
//!    accents that shapes go through in turn, `text` for lettering on the background, `ink` for lettering on a filled shape,
//!    and `dim` for faint detail. Users may put accents of their own in their place.
//! 4. Pick a `font`: Lcars (Antonio, condensed) or Sans (Inter). Users may choose another.
//! 5. Set the `metrics`, in grid units (`ctx.u`: a 32nd of the screen's shorter side, and up to a 20th of a long one's).
//! 6. Write the `filler`: titles, labels and values for a screen that was given none, drawn from the random numbers it is
//!    handed, never empty, in original and generic words. Values of at most seven characters and labels of eleven fit every layout.
//! 7. Write the drawing functions. Each draws into `ctx.img` inside the area it is given and nowhere else, and takes every random
//!    choice from `ctx.rand`, so that a seed always gives the same screen. An area may be small: shrink what goes in it and
//!    never let a size come out negative. A screen is refused, naming the style and the function, when one of them fails.
//!    - `frame`: the border round a pane, with the title on its top edge; `title_optional` lets it out where it can't be read.
//!      `top`, `bottom` and `side` say which edges to draw, `joins` which of them lie against another pane. It gives the area for
//!      the content: inside its own, in whole pixels, at least one each way.
//!    - `bar`: a bar, its ends capped as asked. `dir` says which way it runs (else its shape does), and `outer` that a capped
//!      end closes a corner of the screen.
//!    - `corner`: a corner piece that fills its area.
//!    - `button_text`: where a button puts its lettering, and its largest cap height; layouts letter a row of buttons alike by
//!      it. `key`: one of a pad of keys, best lettered large and in its middle.
//!    - `button`: a button with its text in that place, no larger than `max_cap`. One that draws nothing is refused.
//!    - `label`: lettering on the background.
//!    - `readout`: a labeled value. With `optional`, show the label whole at `min_cap` or more and the value whole at `min_value`
//!      or more, or draw nothing and give false. A value always has the role `ReadoutValue`: the notes tell by it which were shown.
//!    Draw shapes with `fill_shape` and every piece of lettering with `draw_text`. That fits the text to its space by its ink,
//!    accents and all: it shrinks to the style's least size first and shortens the words only past that. It records where the
//!    lettering went against the shape it sits on (from `fill_shape`, or `rect_shape` for the background). Body lettering is
//!    `body_cap` pixels high, and nothing meant to be read is under `readable`. `text_width_at` measures before anything is drawn.
//! 8. A style that rounds the art's corners says so with `rounds_corner` wherever it does: those at the screen's own corners
//!    become its outline, which plates are cut to. One that rounds nothing never calls it.
//! 9. Add it to `screen_styles` below.

use crate::planned::Makers;
use crate::texture::screens::draw::ScreenStyle;
use crate::texture::screens::styles::{lcars::lcars_style, plain::plain_style};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The screen styles by name, in the order they are listed.
pub fn screen_styles() -> [(&'static str, Arc<dyn ScreenStyle>); 2] {
    [("lcars", lcars_style()), ("plain", plain_style())]
}
