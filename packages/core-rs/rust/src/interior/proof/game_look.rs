// SPDX-License-Identifier: MIT
//! The lights the view's look "As in game" is given, against the rules a render goes by (render/lighting.rs).

use super::room_edits::made;
use super::rooms::{hull, rect, room};
use crate::format::part_types::{HULL, ROOM};
use crate::render::lighting::{interior_ambient, interior_light, PREVIEW_AMBIENT};
use crate::render::scene::lit_ship;

const IDENTITY: &str = "[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]";

#[test]
fn each_room_has_its_own_light_and_the_hull_the_outsides() {
    for (name, light, sunlit) in [("Bright", interior_light::BRIGHT, false), ("Dim", interior_light::DIM, true), ("Dark", interior_light::DARK, false)] {
        let lit = format!(r#"{{"name":"Lounge","light":"{name}","sunlit":{sunlit}}}"#);
        let s = made(&[hull("[-30,-30,-30]", "[30,30,30]"), room("Lounge", IDENTITY, &[rect("p1", [-10.0, -8.0, 10.0, 8.0], 0.0, 10.0)]).replace(r#"{"name":"Lounge"}"#, &lit)]);
        let d = s.design();
        let (lights, parts) = lit_ship(d, false).unwrap();
        let of = |ty: u8| {
            let (_, l) = parts.iter().find(|(id, _)| d.parts.held(*id).is_some_and(|p| p.ty == ty)).unwrap();
            &lights[usize::from(*l)]
        };
        let (walls, outside) = (of(ROOM), of(HULL));
        assert_eq!(walls.lights.ambient, interior_ambient(light, sunlit, &[PREVIEW_AMBIENT; 3]), "{name}");
        assert_eq!(walls.lights.suns.len(), if sunlit { 3 } else { 0 }, "{name}");
        assert!(walls.lights.points.is_empty(), "the ship's own light is off in a room");
        assert_eq!((outside.lights.ambient, outside.lights.suns.len(), outside.lights.points.len()), ([PREVIEW_AMBIENT; 3], 3, 1));
        // Nothing of a room's own space is seen.
        assert!(parts.iter().all(|(id, _)| d.parts.held(*id).unwrap().ty != crate::format::part_types::ROOM_VOID));
    }
}
