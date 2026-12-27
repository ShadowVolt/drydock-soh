// SPDX-License-Identifier: MIT
//! Cases to hold:
//! - two boxes with a gap: each in its own color, the ground between them, the colors by the order of the section
//! - two boxes into each other: hatched where both are, and nowhere else
//! - a shelled box: its hole is ground
//! - the ruler's marks are at round places, and the mark at y 50 lies where 50 is drawn
//! - a reference whose outline is the box's own lies on its edge, to a pixel; one seen from another side is refused
//! - an empty section and a section of open lines: no crash
//! - a loft of two squares: eight numbers, one color each; four sections alike are one line of the key
//! - a profile the loft refuses is refused in the same words
