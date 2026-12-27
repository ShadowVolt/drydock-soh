// SPDX-License-Identifier: MIT
//! Areas of light and gravity in a room with something cut out of it (light.rs): each part closed, and one space, not two and not none, at
//! every place on, beside and under what stands there.

use super::room_edits::{is_sound, made, named, then};
use super::rooms::{at, hull, rect, room};
use crate::companion::OwnedJob;
use crate::format::parts::PartId;
use crate::geometry::state::flight_state;
use crate::geometry::voids::is_inside_void;
use crate::interior::extent::part_bounds;
use crate::interior::shape::shell_fault;
use crate::model::edit::State;
use crate::vec3::{Bounds, Vec3};

const WIDE: f64 = 40.0;
const LONG: f64 = 30.0;
const HIGH: f64 = 30.0;
/// The platform's width, and how thick it is.
const PLATFORM: f64 = 8.0;
const SLAB: f64 = 1.0;

/// A hall with a platform from its back wall, `long` ft into it and `floor` ft up: one piece round it, one under it and one over it.
fn hall(long: f64, floor: f64) -> State {
    let (x, back, end, p) = (WIDE / 2.0, -LONG / 2.0, -LONG / 2.0 + long, PLATFORM / 2.0);
    let round = [[-x, back], [-p, back], [-p, end], [p, end], [p, back], [x, back], [x, LONG / 2.0], [-x, LONG / 2.0]].map(|[x, y]| format!(r#"{{"at":[{x},{y}]}}"#)).join(",");
    let pieces = [
        format!(r#"{{"id":"p1","outline":[{round}],"floor":{{"z":0,"x":0,"y":0}},"ceiling":{{"z":{HIGH},"x":0,"y":0}}}}"#),
        rect("p2", [-p, back, p, end], 0.0, floor - SLAB),
        rect("p3", [-p, back, p, end], floor, HIGH),
    ];
    made(&[hull("[-40,-40,-10]", "[40,40,50]"), room("Hall", &at(0.0, 0.0, 0.0), &pieces)])
}

/// Two areas of a room by gravity, the first with it and the second without, or by light.
fn areas(s: &State, name: &str, by: &str, first: bool, second: &str) -> State {
    let set = if by == "gravity" {
        let area = |on: bool, pieces: &str| format!(r#"{{"mode":"{}","down":{{"kind":"flat","dir":[0,0,-1]}},"middle":"nobody","pieces":{pieces}}}"#, if on { "on" } else { "none" });
        format!(r#"{{"gravity":[{},{}]}}"#, area(first, "null"), area(!first, second))
    } else {
        format!(r#"{{"light":[{{"group":"One","light":"Bright","sunlit":false,"pieces":null}},{{"group":"Two","light":"Dark","sunlit":false,"pieces":{second}}}]}}"#)
    };
    then(s, &format!(r#"{{"op":"setRoom","args":["@{name}",{set}]}}"#))
}

/// A room's walked parts: the place of its area, 0 or 1, and the part.
fn walked(s: &State, name: &str) -> Vec<(usize, PartId)> {
    named(s, name).parts.iter().filter(|p| p.job == OwnedJob::Walked).map(|p| (usize::from(p.key.to_string().starts_with(['a', 'n'])), p.part.unwrap())).collect()
}

/// The areas whose walked parts hold a place, by the game's own test: one entry for each part.
fn there(s: &State, name: &str, p: Vec3) -> Vec<usize> {
    let d = s.design();
    walked(s, name).into_iter().filter(|(_, id)| is_inside_void(d, d.parts.held(*id).unwrap(), &p, flight_state()).unwrap()).map(|x| x.0).collect()
}

fn faults(s: &State, name: &str) -> Vec<String> {
    walked(s, name).iter().flat_map(|(_, id)| s.design().parts.held(*id).unwrap().meshes().filter_map(shell_fault).collect::<Vec<_>>()).collect()
}

/// The box round all walked parts of one area.
fn bounds(s: &State, name: &str, area: usize) -> Bounds {
    let all = walked(s, name).into_iter().filter(|x| x.0 == area).filter_map(|x| part_bounds(s.design().parts.held(x.1)?));
    crate::interior::extent::joined(all).unwrap()
}

/// A closed part can still have the platform in both spaces, and the game then takes either: so every place is asked, not the shells alone.
#[test]
fn one_space_at_every_place() {
    for (by, reach) in [("gravity", 0.051), ("light", 0.5)] {
        for long in [0.5, 0.65, 0.7, 0.9].map(|k| k * LONG) {
            for floor in [0.3, 0.55, 0.8].map(|k| k * HIGH) {
                let bare = hall(long, floor);
                // The platform is what the other area leaves, and then the one that is named.
                for (platform, second) in [(0, r#"["p1","p2"]"#), (1, r#"["p3"]"#)] {
                    let s = areas(&bare, "Hall", by, platform == 0, second);
                    let what = format!("by {by}, {long} ft long at {floor} ft, the platform's area {platform}");
                    assert_eq!(faults(&s, "Hall"), Vec::<String>::new(), "{what}");
                    let (y, under) = (-LONG / 2.0 + long / 2.0, (floor - SLAB) / 2.0);
                    let rest = 1 - platform;
                    for (place, p, area) in [
                        ("on it", [0.0, y, floor + 3.0], platform),
                        ("beside it", [10.0, y, floor + 3.0], rest),
                        ("beside it, on the hall's floor", [10.0, y, 3.0], rest),
                        ("before its end", [0.0, -LONG / 2.0 + long + 1.0, floor + 3.0], rest),
                        ("under it", [0.0, y, under], rest),
                        ("under its side", [PLATFORM / 2.0 - 0.01, y, under], rest),
                        ("under its end", [0.0, -LONG / 2.0 + long - 0.01, under], rest),
                        ("a hair past its side, under it", [PLATFORM / 2.0 + 0.03, y, under], rest),
                        ("a hair past its side, beside the slab", [PLATFORM / 2.0 + 0.03, y, floor - SLAB / 2.0], rest),
                    ] {
                        assert_eq!(there(&s, "Hall", p), [area], "{what}: {place}, {p:?}");
                    }
                    // Its own space ends at its own floor, and reaches no farther than its neighbor needs to take over.
                    let b = bounds(&s, "Hall", platform);
                    assert!((b.min[2] - floor).abs() < 1e-6 && b.max[0] < PLATFORM / 2.0 + reach, "{what}: from {:?} to {:?}", b.min, b.max);
                    // Where one goes on into the other both hold.
                    assert_eq!(there(&s, "Hall", [PLATFORM / 2.0 + 0.03, y, floor + 3.0]).len(), 2, "{what}: on its edge");
                }
            }
        }
    }
}

#[test]
fn areas_over_each_other_meet_without_a_slab() {
    let round = |id: &str, floor: f64, top: f64| format!(r#"{{"id":"{id}","outline":[{{"at":[-15,0],"bulge":1}},{{"at":[15,0],"bulge":1}}],"floor":{{"z":{floor},"x":0,"y":0}},"ceiling":{{"z":{top},"x":0,"y":0}}}}"#);
    let bare = made(&[hull("[-40,-40,-10]", "[40,40,50]"), room("Drum", &at(0.0, 0.0, 0.0), &[round("p1", 0.0, 8.0), round("p2", 8.0, HIGH)])]);
    let s = areas(&bare, "Drum", "gravity", true, r#"["p2"]"#);
    assert_eq!(faults(&s, "Drum"), Vec::<String>::new());
    assert_eq!([4.0, 7.8, 8.2, 20.0].map(|z| there(&s, "Drum", [1.0, 2.0, z])), [vec![0], vec![0], vec![1], vec![1]]);
}

/// A step is walked from either area; a ledge nobody steps onto isn't, and ends at its own floor.
#[test]
fn a_low_step_between_two_areas_is_walked_and_a_ledge_is_its_own() {
    let two = |z: f64| made(&[hull("[-40,-40,-10]", "[40,40,50]"), room("Hall", &at(0.0, 0.0, 0.0), &[rect("p1", [-15.0, -8.0, 0.0, 8.0], 0.0, 20.0), rect("p2", [0.0, -8.0, 15.0, 8.0], z, 20.0)])]);
    let step = areas(&two(1.5), "Hall", "light", true, r#"["p2"]"#);
    is_sound("a step between two lights", &step);
    assert!(bounds(&step, "Hall", 1).min[2].abs() < 1e-6, "on the lower floor too, where both hold");
    let ledge = areas(&two(6.0), "Hall", "gravity", false, r#"["p2"]"#);
    assert_eq!(faults(&ledge, "Hall"), Vec::<String>::new());
    assert!((bounds(&ledge, "Hall", 1).min[2] - 6.0).abs() < 1e-6);
    assert_eq!([[-5.0, 0.0, 3.0], [-0.03, 0.0, 3.0], [5.0, 0.0, 9.0]].map(|p| there(&ledge, "Hall", p)), [vec![0], vec![0], vec![1]]);
}

/// A floor that slopes beside a level one, and a third area across the ends of both.
#[test]
fn areas_meet_along_a_slope() {
    let slope = r#"{"id":"p2","outline":[{"at":[0,-8]},{"at":[14,-8]},{"at":[14,8]},{"at":[0,8]}],"floor":{"z":0,"x":0.5,"y":0},"ceiling":{"z":17,"x":0,"y":0}}"#.to_owned();
    let bare = made(&[hull("[-40,-40,-10]", "[40,40,50]"), room("Hall", &at(0.0, 0.0, 0.0), &[rect("p1", [-15.0, -8.0, 0.0, 8.0], 0.0, 12.0), slope, rect("p3", [14.0, -8.0, 30.0, 8.0], 7.0, 17.0), rect("p4", [-15.0, 8.0, 30.0, 20.0], 1.0, 12.0)])]);
    let light = |more: &str| format!(r#"{{"op":"setRoom","args":["@Hall",{{"light":[{{"group":"One","light":"Bright","sunlit":false,"pieces":null}}{more}]}}]}}"#);
    let area = |group: &str, piece: &str| format!(r#",{{"group":"{group}","light":"Dark","sunlit":false,"pieces":["{piece}"]}}"#);
    for named in [vec!["p2"], vec!["p3"], vec!["p4"], vec!["p2", "p4"], vec!["p4", "p2", "p3"]] {
        let s = then(&bare, &light(&named.iter().map(|p| area(&format!("Of {p}"), p)).collect::<String>()));
        assert_eq!(faults(&s, "Hall"), Vec::<String>::new(), "{named:?}");
        for p in [[-7.0, 0.0, 3.0], [7.0, 0.0, 7.0], [22.0, 0.0, 10.0], [7.0, 14.0, 4.0]] {
            assert_eq!(there(&s, "Hall", p).len(), 1, "{named:?} at {p:?}");
        }
    }
}
