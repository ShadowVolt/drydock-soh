// SPDX-License-Identifier: MIT
//! Doors and openings that lead out through a hull, whatever way it leans. The hull void before one lets people out: whoever stands in it isn't aboard and is left behind in flight, whatever room is there
//! too (AuScParts::IsInsideHull, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5125-5143). So it ends where the hull does, and never reaches into the room. Walked by the game's own step rule.

use super::far_doors::{orders, shut, stopped};
use super::joints::standing;
use super::kit::{also, at, door, links, made};
use super::{after, edits_of, empty_ship};
use crate::companion::DesignState;
use crate::format::part_types::{HULL, HULL_VOID};
use crate::geometry::obstruction::{is_inside_hull, obstruction_model};
use crate::geometry::rays::find_nearest_face;
use crate::geometry::state::flight_state;
use crate::interior::extent::part_bounds;
use crate::mesh::Mesh;
use crate::model::edit::State;
use crate::vec3::{lerp, Vec3};
use std::sync::Arc;

const BALL: &str = r#"{"shape":"sphere","args":[[0,0,0],40,48,24]}"#;
const BOX: &str = r#"{"shape":"box","args":[[-20,-40,-14],[20,40,14]]}"#;
const DOWN: &str = r#"{"mode":"on","down":{"kind":"flat","dir":[0,0,-1]},"middle":"nobody","pieces":null}"#;
/// How far inside the hull's skin the way out begins, as in a straight wall: 0.3 m, and a step.
const AT_SKIN_FT: f64 = 0.3 / 0.3048 + 0.02;
const STEP_FT: f64 = 0.02;

/// A hull 80 ft long with a flat floor and ceiling, whose sides stand this far from its middle at the floor and at the ceiling.
fn leaning(low: f64, high: f64) -> String {
    format!(r#"{{"shape":"mesh","args":[[[-{low},-40,-14],[{low},-40,-14],[{low},40,-14],[-{low},40,-14],[-{high},-40,14],[{high},-40,14],[{high},40,14],[-{high},40,14]],[[3,2,1,0],[4,5,6,7],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]]]}}"#)
}

/// A ship of one hull, and that hull's skin while it is whole.
struct Ship {
    s: State,
    whole: Arc<Mesh>,
}

impl Ship {
    fn new(shape: &str) -> Ship {
        let s = after(&empty_ship().unwrap(), edits_of(&format!(r#"[{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{shape}]}}}}]}}]"#))).unwrap();
        let whole = s.design().parts.iter().find(|p| p.ty == HULL).unwrap().meshes().next().unwrap().clone();
        Ship { s, whole }
    }

    /// Where the hull's skin is at a place on its -x side.
    fn skin(&self, y: f64, z: f64) -> f64 {
        find_nearest_face(&self.whole, &[-90.0, y, z], &[1.0, 0.0, 0.0]).unwrap().loc[0]
    }

    /// The farthest in that the skin is over a door's height.
    fn wall(&self, z: f64) -> f64 {
        [0.01, 3.5, 7.0].map(|h| self.skin(0.3, z + h)).into_iter().fold(f64::NEG_INFINITY, f64::max) + 0.4
    }

    /// The room Room: a box behind the -x wall with its floor at z, or all of the hull's inside, floating or with gravity.
    fn room(&self, how: &str, z: f64) -> State {
        also(&self.s, &match how {
            "drawn" => made("box", "Room", [14.0, 12.0, 8.0], &at([self.wall(z) + 7.0, 0.3, z])),
            "floating" => r#"{"op":"makeRoom","args":[{"inside":1},{"name":"Room"}]}"#.to_owned(),
            _ => format!(r#"{{"op":"makeRoom","args":[{{"inside":1}},{{"name":"Room","gravity":[{DOWN}]}}]}}"#),
        })
    }

    /// A way out 4 ft wide and 7 high in the -x wall, its sill at z.
    fn way(&self, s: &State, kind: &str, z: f64) -> State {
        let place = door([self.wall(z), 0.3, z], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let outline = standing(4.0, 7.0);
        let s = also(s, &match kind {
            "entrance" => format!(r#"{{"op":"addEntrance","args":[{{"room":"$Room","at":{place:?},"outline":{outline}}},{{"by":"none"}}]}}"#),
            "hangar" => format!(r#"{{"op":"addEntrance","args":[{{"room":"$Room","at":{place:?},"outline":{outline}}},{{"by":"none","hangar":{{}}}}]}}"#),
            _ => format!(r#"{{"op":"addRoomLink","args":[{{"kind":"{kind}","from":"$Room","to":"outside","at":{place:?},"outline":{outline}}}]}}"#),
        });
        assert!(links(&s)[0].gap.is_none());
        s
    }

    /// Straight out from the room and in again, at both sides of the way and in its middle, from its foot up to `head`, with the parts in three orders: nobody is stopped, everybody is aboard as far as the
    /// hull's skin, and out there nobody is.
    #[track_caller]
    fn walks(&self, s: &State, z: f64, head: f64, what: &str) {
        let far = [-0.5, 3.5, 7.5].map(|h| self.skin(0.3, z + h)).into_iter().fold(f64::INFINITY, f64::min);
        for (i, d) in orders(s.design()).iter().enumerate() {
            for (y, up) in [-1.2, 0.0, 1.2].into_iter().flat_map(|y| [0.3, 3.0, head].map(|up| (y + 0.3, z + up))) {
                let (from, to) = ([self.wall(z) + 5.0, y, up], [far - 7.0, y, up]);
                let open: &DesignState = flight_state();
                assert_eq!([stopped(d, &from, &to, STEP_FT, open), stopped(d, &to, &from, STEP_FT, open)], [None, None], "{what}, order {i}: stopped");
                let skin = self.skin(y, up);
                for (with, name) in [(*open, "open"), (shut(), "shut")] {
                    let m = obstruction_model(d, &with).unwrap();
                    let aboard = |p: &Vec3| is_inside_hull(&m, p).unwrap();
                    let n = ((from[0] - to[0]) / STEP_FT).ceil() as u32;
                    let left = (0..=n).map(|k| lerp(&from, &to, f64::from(k) / f64::from(n))).find(|p| !aboard(p)).unwrap_or_else(|| panic!("{what}, order {i}: nobody gets out"));
                    assert!(left[0] < skin + AT_SKIN_FT, "{what}, order {i}, {name}: at {left:.2?} nobody is aboard, {:.2} ft inside the hull", left[0] - skin);
                    assert!(!aboard(&to), "{what}, order {i}, {name}: still aboard at {to:.2?}");
                }
            }
        }
    }
}

#[test]
fn everybody_is_aboard_as_far_as_the_skin() {
    // Round, leaning out and in as it goes up, and straight.
    for (name, shape, sills) in [("ball", BALL.to_owned(), &[-14.0, -3.0, 8.0][..]), ("leaning out", leaning(18.0, 34.0), &[-7.0]), ("leaning in", leaning(34.0, 18.0), &[-7.0]), ("box", BOX.to_owned(), &[-7.0])] {
        let ship = Ship::new(&shape);
        for z in sills {
            for how in ["drawn", "floating", "with gravity"] {
                let s = ship.room(how, *z);
                // A room that is the hull's inside begins farther from the wall up there, where the wall leans in: its way is walked as high as anybody's middle is.
                let head = if how == "drawn" { 6.5 } else { 5.0 };
                for kind in ["entrance", "door", "opening", "hangar"] {
                    ship.walks(&ship.way(&s, kind, *z), *z, head, &format!("{name}, {how}, {kind} at {z}"));
                }
            }
        }
    }
}

/// In a straight wall the way out is where it always was: 0.3 m inside the skin to past where the hull still holds people.
#[test]
fn a_straight_wall_has_the_way_out_it_had() {
    let ship = Ship::new(BOX);
    let s = ship.way(&ship.room("drawn", -7.0), "entrance", -7.0);
    let b = s.design().parts.iter().find(|p| p.ty == HULL_VOID).and_then(|p| part_bounds(p)).unwrap();
    let want = [[-20.0 - 2.0 - 0.5 / 0.3048 - 0.3 / 0.3048, -1.7, -7.0], [-20.0 + 0.3 / 0.3048, 2.3, 0.0]];
    for (is, want) in [b.min, b.max].iter().zip(&want) {
        assert!(is.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3), "{b:?}, not {want:?}");
    }
}
