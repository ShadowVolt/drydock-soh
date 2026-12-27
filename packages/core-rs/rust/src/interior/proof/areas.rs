// SPDX-License-Identifier: MIT
//! Areas of light and gravity in a room with something cut out of it (light.rs): each part closed, and one space, not two and not none, at
//! every place on, beside and under what stands there. And the checks that name what ships from before have wrong there, where rooms are
//! cut out of each other, trimmed or made from a hull part.

use super::room_edits::{is_sound, key, made, named, then};
use super::rooms::{at, hull, rect, room};
use crate::build::room_owned::written_of;
use crate::build::shapes::reverse_facing;
use crate::companion::{FixBox, OwnedJob, OwnedPart, RoomRecord, Space, Text, Walked};
use crate::format::parts::PartId;
use crate::geometry::state::flight_state;
use crate::geometry::voids::is_inside_void;
use crate::interior::checks::interior_problems;
use crate::interior::extent::part_bounds;
use crate::interior::light::box_faces;
use crate::interior::platforms::{with_platform, Platform, Reach};
use crate::interior::shape::shell_fault;
use crate::interior::work::Work;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::commands::{replace_geometry, ReplaceGeometryOpts};
use crate::model::edit::State;
use crate::model::mat4::{invert_affine, translation};
use crate::vec3::{mid, sub, Bounds, Vec3};
use std::sync::Arc;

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
fn area_box(s: &State, name: &str, area: usize) -> Bounds {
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
                    let b = area_box(&s, "Hall", platform);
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
    // The lower piece goes up into the upper one: two that only touch are two rooms' worth of space, with the lower one's ceiling between them.
    let round = |id: &str, floor: f64, top: f64| format!(r#"{{"id":"{id}","outline":[{{"at":[15,0],"bulge":0.41421356}},{{"at":[0,15],"bulge":0.41421356}},{{"at":[-15,0],"bulge":0.41421356}},{{"at":[0,-15],"bulge":0.41421356}}],"floor":{{"z":{floor},"x":0,"y":0}},"ceiling":{{"z":{top},"x":0,"y":0}}}}"#);
    let bare = made(&[hull("[-40,-40,-10]", "[40,40,50]"), room("Drum", &at(0.0, 0.0, 0.0), &[round("p1", 0.0, 8.5), round("p2", 8.0, HIGH)])]);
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
    assert_eq!(said(&step, "walked-short"), Vec::<String>::new());
    assert!(area_box(&step, "Hall", 1).min[2].abs() < 1e-6, "on the lower floor too, where both hold");
    let ledge = areas(&two(6.0), "Hall", "gravity", false, r#"["p2"]"#);
    assert_eq!(faults(&ledge, "Hall"), Vec::<String>::new());
    assert!((area_box(&ledge, "Hall", 1).min[2] - 6.0).abs() < 1e-6);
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
        assert_eq!(said(&s, "walked-short"), Vec::<String>::new(), "{named:?}");
    }
}

// ------------------------------------------------------------------ what ships from before have

/// What one check of the interior finds.
fn said(s: &State, id: &str) -> Vec<String> {
    interior_problems(s.design(), s.companion()).unwrap().into_iter().filter(|p| p.id == id).map(|p| p.title).collect()
}

/// A room's record changed by hand, as another version could have written it.
fn with_record(s: &State, name: &str, change: impl FnOnce(&RoomRecord) -> RoomRecord) -> State {
    let mut w = Work::begin(s).unwrap();
    w.set_room(&Text::from(key(s, name).as_str()), change(&named(s, name)));
    w.state()
}

/// The ship with other faces for the walked part of one area of a room, which the record takes for Drydock's own.
fn made_before(s: &State, name: &str, area: usize, faces: &Arc<Mesh>) -> State {
    let id = walked(s, name).into_iter().find(|x| x.0 == area).unwrap().1;
    let s = State::new(replace_geometry(s.design(), id, faces, &ReplaceGeometryOpts::default()).unwrap().0, s.companion().clone());
    with_record(&s, name, |r| {
        let written = Some(Arc::new(written_of(faces, &invert_affine(&r.frame).unwrap())));
        let parts = r.parts.iter().map(|p| if p.part == Some(id) { OwnedPart { written: written.clone(), ..p.clone() } } else { p.clone() }).collect();
        RoomRecord { parts, ..r.clone() }
    })
}

fn faces_of(s: &State, id: PartId) -> Arc<Mesh> {
    s.design().parts.held(id).unwrap().meshes().next().unwrap().clone()
}

fn block(min: Vec3, max: Vec3) -> Arc<Mesh> {
    box_faces(&FixBox { at: translation(&mid(&min, &max)), size: sub(&max, &min) }).unwrap()
}

#[test]
fn a_platform_room_from_before_is_named_and_mended() {
    let bare = hall(21.0, 18.0);
    let whole = faces_of(&bare, walked(&bare, "Hall")[0].1);
    for by in ["gravity", "light"] {
        let s = areas(&bare, "Hall", by, true, r#"["p1","p2"]"#);
        assert_eq!(said(&s, "walked-short"), Vec::<String>::new(), "by {by}");
        // Closed, with the platform in both spaces.
        let both = made_before(&s, "Hall", 1, &whole);
        assert!(faults(&both, "Hall").is_empty());
        assert_eq!(said(&both, "walked-short"), ["Two walkable spaces of Hall share a place."], "by {by}");
        // The upper story gone.
        let b = part_bounds(s.design().parts.held(walked(&bare, "Hall")[0].1).unwrap()).unwrap();
        let low = made_before(&s, "Hall", 1, &block(b.min, [b.max[0], b.max[1], 16.0]));
        assert_eq!(said(&low, "walked-short"), ["The walkable space of Hall leaves out part of the room."], "by {by}");
        for old in [both, low] {
            let mended = then(&old, r#"{"op":"refitWalked","args":["@Hall"]}"#);
            assert_eq!((said(&mended, "walked-short"), there(&mended, "Hall", [0.0, -5.0, 21.0])), (vec![], vec![0]), "by {by}");
        }
    }
}

/// A hall with a stage in it, 1 ft over its floor, whose hall was cut round it `by` ft larger than it is.
fn staged(by: f64, walls: &str) -> State {
    let stage = format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[8,10,6],"frame":{}}},{{"name":"Stage","surfaces":{{"floor":"none","walls":"{walls}","ceiling":"none"}}}}]}}"#, at(0.0, 0.0, 1.0));
    let s = made(&[hull("[-40,-40,-10]", "[40,40,50]"), room("Hall", &at(0.0, 0.0, 0.0), &[rect("p1", [-15.0, -15.0, 15.0, 15.0], 0.0, 12.0)]), stage, r#"{"op":"keepInside","args":["@Stage","@Hall"]}"#.to_owned()]);
    let [round, inner] = ["Hall", "Stage"].map(|name| area_box(&s, name, 0));
    let mut b = MeshBuilder::new(0, 0);
    for m in [block(round.min, round.max), reverse_facing(&block(inner.min.map(|x| x - by), inner.max.map(|x| x + by)))] {
        b.copy_faces(&m, 0..m.faces());
    }
    made_before(&s, "Hall", 0, &b.finish(None))
}

#[test]
fn a_gap_round_a_room_is_named_and_an_overlap_by_a_hair_is_none() {
    let apart = staged(0.1, "none");
    assert_eq!(said(&apart, "rooms-apart"), ["People are stopped between Stage and Hall."]);
    assert_eq!(said(&then(&apart, r#"{"op":"refitWalked","args":["@Hall"]}"#), "rooms-apart"), Vec::<String>::new());
    // Its own walls stand in the gap.
    assert_eq!(said(&staged(0.1, "plain"), "rooms-apart"), Vec::<String>::new());
    let met = staged(-0.05, "none");
    assert_eq!([said(&met, "rooms-apart"), said(&met, "rooms-overlap")], [const { Vec::<String>::new() }; 2]);
    // A platform with a held edge has such a gap on purpose.
    let platform = with_record(&apart, "Stage", |r| RoomRecord { extra: with_platform(r.extra.clone(), Some(&Platform { reach: Reach::JumpOut, whole: false })), ..r.clone() });
    assert_eq!(said(&platform, "rooms-apart"), Vec::<String>::new());
    // Half a foot of both is still too much.
    assert_eq!(said(&staged(-0.5, "none"), "rooms-overlap").len(), 1);
}

#[test]
fn a_trimmed_room_whose_people_are_not_is_named_and_mended() {
    // Its sides lean together: x is at most 15 - y / 2.
    let ship = r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"extrude","args":[[[-20,-10],[20,-10],[10,10],[-10,10]],-6,20,"z"]}]}}]}"#.to_owned();
    let trim = r#"{"op":"setRoom","args":["@Hold",{"atHull":"trim"}]}"#;
    let hold = |wide: f64| made(&[ship.clone(), room("Hold", &at(0.0, 0.0, 0.0), &[rect("p1", [-wide, -8.0, wide, 8.0], 0.0, 10.0)])]);
    let wide = hold(15.0);
    let old = made_before(&then(&wide, trim), "Hold", 0, &faces_of(&wide, walked(&wide, "Hold")[0].1));
    assert_eq!(said(&old, "trim-short"), ["The walkable space of Hold goes on outside the hull."]);
    assert_eq!(said(&then(&old, r#"{"op":"refitWalked","args":["@Hold"]}"#), "trim-short"), Vec::<String>::new());
    // Whole, it goes on outside on purpose, and one that is all inside has nothing to trim.
    assert_eq!([said(&wide, "trim-short"), said(&then(&hold(8.0), trim), "trim-short")], [const { Vec::<String>::new() }; 2]);
}

#[test]
fn a_room_whose_hull_part_is_gone_or_open_is_named() {
    let s = made(&[hull("[-20,-20,0]", "[20,20,20]"), r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"mesh","args":[[[30,0,0],[40,0,0],[40,10,0],[30,10,9]],[[0,1,2],[0,2,3]]]}]}}]}"#.to_owned(), room("Pod", &at(0.0, 0.0, 0.0), &[rect("p1", [-15.0, -15.0, 15.0, 15.0], 0.0, 12.0)])]);
    let from = |part: u16| with_record(&s, "Pod", |r| RoomRecord { walked: Walked::Space(Box::new(Space::Filled { of: vec![PartId(part)], inset_ft: 0.6562 })), ..r.clone() });
    assert_eq!([999, 2, 1].map(|part| said(&from(part), "filled-kept").len()), [1, 1, 0]);
}

#[test]
fn a_platform_is_named_when_it_is_out_of_its_room_alone() {
    let stage = |x: f64| {
        let s = made(&[hull("[-60,-40,-10]", "[60,40,50]"), room("Hall", &at(0.0, 0.0, 0.0), &[rect("p1", [-15.0, -15.0, 15.0, 15.0], 0.0, 30.0)]), room("Stage", &at(x, 0.0, 10.0), &[rect("p1", [-5.0, -5.0, 5.0, 5.0], 0.0, 20.0)])]);
        with_record(&s, "Stage", |r| RoomRecord { extra: with_platform(r.extra.clone(), Some(&Platform { reach: Reach::JumpOut, whole: false })), ..r.clone() })
    };
    let inside = |s: &State| with_record(s, "Hall", |r| RoomRecord { inside: vec![Text::from(key(s, "Stage").as_str())], ..r.clone() });
    assert_eq!([0.0, 9.9].map(|x| said(&inside(&stage(x)), "platform-outside")), [const { Vec::<String>::new() }; 2], "up to the wall too");
    assert_eq!(said(&inside(&stage(14.0)), "platform-outside"), ["Stage reaches out of Hall."]);
    assert_eq!(said(&stage(0.0), "platform-outside"), ["Stage isn't cut out of Hall."]);
    assert_eq!(said(&stage(30.0), "platform-outside"), ["Stage stands in no room."]);
    // It is reached from its room.
    assert_eq!(said(&inside(&stage(0.0)), "room-no-way-in"), ["Nobody can get into Hall."]);
}
