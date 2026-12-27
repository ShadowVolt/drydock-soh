// SPDX-License-Identifier: MIT
//! Cases to hold, on shapes with sizes known by hand:
//! - a box across each axis is a rectangle in the ship's own numbers, counter-clockwise, with its area
//! - a slanted plane through a box: the outline's points lie on the box and on the plane
//! - a shelled box has an outer outline and a hole; a box with a pocket, and with a hole through it, show it
//! - an open box is lines, not closed, with no area
//! - a plane that lies in a face of the box, and one that only touches it
//! - two boxes 0.3 ft apart, touching, and 1 ft into each other: gap, touch and overlap to 0.05 ft, in the section and by `apart`
//! - a plate 0.5 ft proud of a hull stands out by 0.5 ft
//! - a part between two others: no gap is told across it
//! - `apart` with no point finds the nearest places; at a point, the places beside it
//! - parts one inside the other, open parts, and a plane that misses everything: no crash
use crate::geometry::section::slice::SectionPlane;

#[test]
fn a_plane_across_an_axis_has_the_ships_own_numbers() {
    for (normal, on) in [([1.0, 0.0, 0.0], [2.0, 3.0]), ([0.0, -2.0, 0.0], [1.0, 3.0]), ([0.0, 0.0, 5.0], [1.0, 2.0])] {
        let p = SectionPlane::new([1.0, 2.0, 3.0], normal).unwrap();
        assert_eq!(p.on(&[1.0, 2.0, 3.0]), on);
        assert_eq!(p.in_ship(&on), [1.0, 2.0, 3.0]);
    }
    assert!(SectionPlane::new([0.0; 3], [0.0; 3]).is_err());
}
