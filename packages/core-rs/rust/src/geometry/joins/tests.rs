// SPDX-License-Identifier: MIT
//! Cases to hold, on shapes with sizes known by hand:
//! - `holds` and `off` in and round a box, on its face, and for an open box (never inside)
//! - `solids_of(Joining)` leaves out Mesh parts, open parts, parts the game omits, and overlays; `Built` has them
//! - `solids_named` refuses a part that isn't there, and one with no faces
//! - two boxes through each other cross in one closed line; two apart, and one inside the other, in none
//! - the lines of (a, b) are those of (b, a)
//! - a wedge whose thin end comes out of a slab is one tongue, with its length, width and height to 0.1 ft
//! - a row of points through a slab is told once, as teeth, with their number
//! - a face of two boxes in one plane over each other is told with its area's sides; two that only share an edge are not
//! - a fin on a hull, a spine against a drum and a spine against a tail are nothing
//! - parts that aren't closed, parts inside others, linked copies and mirrored twins: no crash
//! - a fault inside a third part is not seen from outside
//! - the two ways to look at a join are free of the other parts
