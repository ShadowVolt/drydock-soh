// SPDX-License-Identifier: MIT
//! Joints without a door, a wall or a frame between (interior/open_ends.rs, corridors.rs, openings.rs, links.rs).

use super::joints::passes;
use super::kit::{also, at, axes, door, ends, gaps, links, made, moves, room, says, ship, two_rooms};
use super::room_edits::key as kit_key;
use super::{after, edits_of, sound};
use crate::checks::diagnostics_pathing::explain_route;
use crate::companion::{OwnedJob, RoomLink, RoomLinkKind};
use crate::format::part_types::{MESH, ROOM};
use crate::geometry::rasterise::mesh_tris;
use crate::geometry::rays::{find_nearest_face, sight_hits};
use crate::interior::edges::{room_edges, Holds};
use crate::interior::openings::{size_of, Opening};
use crate::build::hull::kernel::inside2;
use crate::model::edit::State;
use crate::model::mat4::{apply_point, apply_vector};
use crate::vec3::{cross, length, sub, Vec3};

const UP: Vec3 = [0.0, 0.0, 1.0];

/// A hallway 8 ft wide and 9 ft high, with its last leg rolled by some degrees.
fn hallway(name: &str, from: Vec3, to: Vec3, roll_deg: f64) -> String {
    let roll = if roll_deg == 0.0 { String::new() } else { format!(r#","roll":{:?}"#, roll_deg.to_radians()) };
    format!(r#"{{"op":"addCorridor","args":[{{"run":{{"start":{from:?},"legs":[{{"id":"l1","to":{to:?}{roll}}}],"closed":false,"width":8,"height":9}},"name":"{name}"}}]}}"#)
}

pub(super) fn in_hull(edits: &[String]) -> State {
    ship([-80.0, -80.0, -40.0], [80.0, 80.0, 60.0], edits)
}

fn main_hall() -> String {
    hallway("Main", [-30.0, 0.0, 0.0], [30.0, 0.0, 0.0], 0.0)
}

/// What stands in the way through a link: how many of a grid of lines through its outline meet a face of a room or a lining within `ft` of its plane on either side.
fn in_the_way(s: &State, l: &RoomLink, ft: f64) -> usize {
    let o = Opening { at: ends(s, l)[0], outline: l.outline.clone() };
    let line = o.straight();
    let [x, y] = [0, 1].map(|k| line.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |m, p| [m[0].min(p[k]), m[1].max(p[k])]));
    let way = apply_vector(&o.at, &UP);
    let mut met = 0;
    for i in 1..12 {
        for j in 1..12 {
            let p = [x[0] + (x[1] - x[0]) * f64::from(i) / 12.0 + 0.013, y[0] + (y[1] - y[0]) * f64::from(j) / 12.0 + 0.017];
            if !inside2(&p, &line) {
                continue;
            }
            let from = apply_point(&o.at, &[p[0], p[1], -ft]);
            let hits = s.design().parts.iter().filter(|p| matches!(p.ty, ROOM | MESH)).flat_map(|p| p.meshes()).filter_map(|m| find_nearest_face(m, &from, &way));
            met += usize::from(hits.map(|h| length(&sub(&h.loc, &from))).any(|far| far < 2.0 * ft));
        }
    }
    met
}

/// How many square feet of a room's surfaces lie in a plane, given by a place on it and its normal.
pub(super) fn area_in(s: &State, name: &str, on: Vec3, n: Vec3) -> f64 {
    let r = room(s, name);
    let parts = r.parts.iter().filter(|p| p.job == OwnedJob::Surfaces).filter_map(|p| s.design().parts.held(p.part?));
    let tris: Vec<[Vec3; 3]> = parts.flat_map(|p| p.meshes()).flat_map(|m| mesh_tris(m).collect::<Vec<_>>()).collect();
    let flat = |t: &&[Vec3; 3]| t.iter().all(|p| crate::vec3::dot(&sub(p, &on), &n).abs() < 0.01);
    tris.iter().filter(flat).map(|t| length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / 2.0).sum()
}

fn has(l: &RoomLink, job: OwnedJob) -> bool {
    l.parts.iter().any(|p| p.job == job && p.part.is_some())
}

/// Every joint is open: joined, without a door, nothing in the way, its path clear, and nobody falls out of a room beside it.
pub(super) fn open(s: &State) {
    for l in links(s) {
        assert!(l.kind == RoomLinkKind::Opening && l.part.is_none() && l.gap.is_none(), "{:?}: {:?}", l.kind, l.gap);
        assert_eq!(in_the_way(s, &l, 0.1), 0, "a face stands in the opening");
        assert!(has(&l, OwnedJob::Edge), "nothing holds people at its sides");
    }
    let rooms = s.companion().rooms.clone().unwrap();
    for (key, r) in rooms.rooms.iter() {
        let loose: Vec<String> = room_edges(s.design(), s.companion(), key).unwrap().into_iter().filter(|e| e.holds == Holds::No).map(|e| e.key).collect();
        assert!(loose.is_empty(), "{}: nobody is held at {loose:?}", r.name);
    }
    assert_eq!(passes(s).unwrap(), Vec::<String>::new());
    assert_eq!(sound(s).unwrap(), Vec::<String>::new());
}

/// The ship with crew paths laid, in which crew get from each of these places to every other.
pub(super) fn walked_between(s: &State, places: &[Vec3]) {
    let s = after(s, edits_of(r#"[{"op":"layCrewPaths","args":[]}]"#)).unwrap();
    for a in places {
        for b in places.iter().filter(|b| *b != a) {
            assert!(explain_route(s.design(), a, b, None).unwrap().ok, "no route from {a:?} to {b:?}");
        }
    }
}

#[test]
fn a_hallway_opens_into_the_side_of_another() {
    let s = in_hull(&[main_hall(), hallway("Side", [0.0, 4.0, 0.0], [0.0, 34.0, 0.0], 0.0)]);
    let l = links(&s);
    assert_eq!(l.len(), 1);
    assert!(!has(&l[0], OwnedJob::Lining), "two walls that touch have nothing between them to line");
    assert_eq!(size_of(&l[0].outline).map(|x| (x * 100.0).round()), [800.0, 900.0]);
    open(&s);
    // The end wall is gone, and a strip as wide out of the other's side.
    assert!(area_in(&s, "Side", [0.0, 4.0, 0.0], [0.0, 1.0, 0.0]) < 1e-6);
    assert!((area_in(&s, "Main", [0.0, 4.0, 0.0], [0.0, 1.0, 0.0]) - 52.0 * 9.0).abs() < 0.1);
}

#[test]
fn a_cross_and_a_t() {
    let t = in_hull(&[main_hall(), hallway("North", [0.0, 4.0, 0.0], [0.0, 34.0, 0.0], 0.0)]);
    let s = also(&t, &hallway("South", [0.0, -4.0, 0.0], [0.0, -34.0, 0.0], 0.0));
    assert_eq!(gaps(&s), [None; 2]);
    open(&s);
    let h = 1.7;
    walked_between(&t, &[[-26.0, 0.0, h], [26.0, 0.0, h], [0.0, 30.0, h]]);
    walked_between(&s, &[[-26.0, 0.0, h], [26.0, 0.0, h], [0.0, 30.0, h], [0.0, -30.0, h]]);
}

#[test]
fn an_end_opens_into_a_room() {
    let s = in_hull(&[made("box", "Hall", [20.0, 20.0, 12.0], &at([-10.0, 0.0, 0.0])), hallway("Way", [0.0, 0.0, 0.0], [30.0, 0.0, 0.0], 0.0)]);
    assert_eq!(links(&s).len(), 1);
    open(&s);
    let x = [1.0, 0.0, 0.0];
    assert!(area_in(&s, "Way", [0.0; 3], x) < 1e-6);
    assert!((area_in(&s, "Hall", [0.0; 3], x) - (20.0 * 12.0 - 72.0)).abs() < 0.1);
    assert!((area_in(&s, "Hall", [-20.0, 0.0, 0.0], x) - 240.0).abs() < 0.1 && (area_in(&s, "Way", [30.0, 0.0, 0.0], x) - 72.0).abs() < 0.1);
    // Both keep to each other: a wider hallway has a wider opening, and a lower room a lower one.
    let wider = also(&s, r#"{"op":"editCorridor","args":["$Way",{"start":[0,0,0],"legs":[{"id":"l1","to":[30,0,0]}],"closed":false,"width":10,"height":9}]}"#);
    assert!((size_of(&links(&wider)[0].outline)[0] - 10.0).abs() < 0.01);
    open(&wider);
}

#[test]
fn lower_than_the_room() {
    // The room's ceiling is 3 ft lower than the hallway's: the opening is as high as the room, and the end has wall over it.
    let s = in_hull(&[made("box", "Low", [20.0, 20.0, 6.0], &at([-10.0, 0.0, 0.0])), hallway("Way", [0.0, 0.0, 0.0], [30.0, 0.0, 0.0], 0.0)]);
    assert!((size_of(&links(&s)[0].outline)[1] - 6.0).abs() < 0.01);
    assert!((area_in(&s, "Way", [0.0; 3], [1.0, 0.0, 0.0]) - 24.0).abs() < 0.1);
    open(&s);
    // And the other way about.
    let s = in_hull(&[made("box", "High", [20.0, 20.0, 12.0], &at([-10.0, 0.0, 0.0])), hallway("Way", [0.0, 0.0, 0.0], [30.0, 0.0, 0.0], 0.0)]);
    assert!((size_of(&links(&s)[0].outline)[1] - 9.0).abs() < 0.01);
}

#[test]
fn on_a_slope() {
    let rise = 30.0 * 14.0_f64.to_radians().tan();
    let s = in_hull(&[main_hall(), hallway("Up", [0.0, 4.0, 0.0], [0.0, 34.0, rise], 0.0)]);
    assert_eq!(links(&s).len(), 1);
    open(&s);
}

#[test]
fn rolled_at_the_end() {
    // The section turns about its own middle, so its lowest corner is under the floor of the room it comes to: what lies on the wall is open.
    let s = in_hull(&[made("box", "Hall", [20.0, 24.0, 14.0], &at([40.0, 0.0, 0.0])), hallway("Way", [0.0, 0.0, 0.0], [30.0, 0.0, 0.0], 30.0)]);
    let l = links(&s);
    assert_eq!(l.len(), 1);
    assert!(l[0].outline.len() > 4);
    open(&s);
    // High enough on the wall it is whole.
    let s = in_hull(&[made("box", "Hall", [20.0, 24.0, 16.0], &at([40.0, 0.0, -2.0])), hallway("Way", [0.0, 0.0, 0.0], [30.0, 0.0, 0.0], 30.0)]);
    assert!(area_in(&s, "Way", [30.0, 0.0, 0.0], [1.0, 0.0, 0.0]) < 1e-6);
    assert_eq!(gaps(&s), [None]);
}

#[test]
fn on_a_round_wall() {
    let s = in_hull(&[made("round", "Drum", [30.0, 30.0, 12.0], &at([-15.0, 0.0, 0.0])), hallway("Way", [0.0, 0.0, 0.0], [30.0, 0.0, 0.0], 0.0)]);
    assert_eq!(links(&s).len(), 1);
    open(&s);
    assert!(has(&links(&s)[0], OwnedJob::Lining), "what lies between the straight end and the round wall is lined");
}

#[test]
fn at_a_slant() {
    for deg in [15.0_f64, 30.0, 45.0, 60.0] {
        let (c, d) = (deg.to_radians().cos(), deg.to_radians().sin());
        let s = in_hull(&[main_hall(), hallway("Aslant", [0.0, 4.0, 0.0], [40.0 * d, 4.0 + 40.0 * c, 0.0], 0.0)]);
        assert_eq!(links(&s).len(), 1, "at {deg} degrees");
        open(&s);
        // No corner of it stands in the other hallway.
        let own = room(&s, "Aslant");
        let parts = own.parts.iter().filter(|p| p.job == OwnedJob::Surfaces).filter_map(|p| s.design().parts.held(p.part?));
        let low = parts.flat_map(|p| p.meshes()).flat_map(|m| m.shape.pos.view().iter().map(|q| q[1]).collect::<Vec<_>>()).fold(f64::INFINITY, f64::min);
        assert!(low > 4.0 - 0.02, "at {deg} degrees it reaches to {low}");
    }
}

#[test]
fn in_rooms_that_lie_any_way() {
    // The whole ship turned: on its side, upside down and askew, with each room's own up.
    let (c, d) = (0.6, 0.8);
    for [x, y, z] in [[[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]], [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]], [[c, 0.0, -d], [0.0, 1.0, 0.0], [d, 0.0, c]]] {
        let frame = axes(x, y, z, [0.0; 3]);
        let way = format!(r#"{{"op":"addCorridor","args":[{{"run":{{"start":[0,0,0],"legs":[{{"id":"l1","to":[30,0,0]}}],"closed":false,"width":8,"height":9}},"frame":{frame:?},"name":"Way"}}]}}"#);
        let hall = axes(x, y, z, apply_point(&frame, &[-10.0, 0.0, 0.0]));
        let s = in_hull(&[made("box", "Hall", [20.0, 20.0, 12.0], &hall), way]);
        assert_eq!(links(&s).len(), 1);
        open(&s);
    }
}

#[test]
fn a_joint_given_by_hand_is_the_same() {
    let rooms = [made("box", "Hall", [20.0, 20.0, 12.0], &at([-10.0, 0.0, 0.0])), hallway("Way", [6.0, 0.0, 0.0], [30.0, 0.0, 0.0], 0.0)];
    // Too far off to meet by itself: joined by hand, with the way between lined.
    let s = in_hull(&rooms);
    assert!(links(&s).is_empty());
    let s = in_hull(&[rooms[0].clone(), rooms[1].replace("6.0", "0.0")]);
    let place = ends(&s, &links(&s)[0])[0];
    let bare = also(&s, r##"{"op":"removeRoomLink","args":["#0"]}"##);
    assert!((area_in(&bare, "Way", [0.0; 3], [1.0, 0.0, 0.0]) - 72.0).abs() < 0.1);
    let by_hand = also(&bare, &format!(r#"{{"op":"addRoomLink","args":[{{"kind":"opening","from":"$Hall","to":"$Way","at":{place:?},"outline":[{{"at":[-4,0]}},{{"at":[4,0]}},{{"at":[4,9]}},{{"at":[-4,9]}}]}}]}}"#));
    open(&by_hand);
}

#[test]
fn a_door_put_in_and_taken_out() {
    let s = in_hull(&[main_hall(), hallway("Side", [0.0, 4.0, 0.0], [0.0, 34.0, 0.0], 0.0)]);
    let shut = also(&s, r##"{"op":"setRoomLink","args":["#0",{"door":{}}]}"##);
    let l = links(&shut)[0].clone();
    assert!(l.kind == RoomLinkKind::Door && l.part.is_some() && l.gap.is_none());
    let size = size_of(&l.outline);
    assert!(size[0] < 5.0 && size[1] < 8.0, "{size:?}");
    let y = [0.0, 1.0, 0.0];
    let wall = area_in(&shut, "Side", [0.0, 4.0, 0.0], y);
    assert!((wall - (72.0 - size[0] * size[1])).abs() < 0.1, "wall round the door: {wall}");
    assert_eq!(sound(&shut).unwrap(), Vec::<String>::new());
    // One of the user's own in place of Drydock's: the doorway and the path go on following.
    let slab = also(&shut, r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[-2,3.9,0],[2,4.1,7]]}]}}]}"#);
    let slab_id = slab.design().parts.iter().map(|p| p.id).find(|id| shut.design().parts.held(*id).is_none()).unwrap();
    let with_own = also(&slab, &format!(r#"{{"op":"makeDoorFromPart","args":[{slab_id}]}}"#));
    let id = with_own.design().parts.iter().filter(|p| p.ty == crate::format::part_types::DOOR).map(|p| p.id).find(|id| Some(*id) != l.part).unwrap();
    let theirs = also(&with_own, &format!(r##"{{"op":"setRoomLink","args":["#0",{{"door":{id}}}]}}"##));
    assert_eq!(links(&theirs)[0].part, Some(id));
    let key = theirs.companion().rooms.as_ref().unwrap().links.iter().next().unwrap().0.to_string();
    let states = crate::build::room_owned::owned_states(theirs.design(), theirs.companion(), &key).unwrap();
    assert!(states.iter().all(|x| x.state == crate::build::room_owned::OwnedState::Follows), "{:?}", states.iter().map(|x| (x.key.clone(), x.state.name())).collect::<Vec<_>>());
    let doors = |s: &State| s.design().parts.iter().filter(|p| p.ty == crate::format::part_types::DOOR).count();
    let out = also(&shut, r##"{"op":"setRoomLink","args":["#0",{"door":"none"}]}"##);
    let l = links(&out)[0].clone();
    assert!(l.kind == RoomLinkKind::Opening && l.part.is_none() && l.gap.is_none());
    assert_eq!((doors(&shut), doors(&out)), (1, 0));
    assert_eq!(size_of(&l.outline), size);
    assert!((area_in(&out, "Side", [0.0, 4.0, 0.0], y) - wall).abs() < 1e-6);
    assert_eq!(sound(&out).unwrap(), Vec::<String>::new());
    assert!(says(&out, r##"{"op":"setRoomLink","args":["#0",{"door":"none"}]}"##).is_ok());
}

#[test]
fn ships_from_before_keep_their_doors() {
    // `sound` makes every room and joint again and compares the bytes.
    let s = two_rooms();
    assert!(links(&s).iter().all(|l| l.kind == RoomLinkKind::Door && l.part.is_some() && !has(l, OwnedJob::Edge)));
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
    // An opening of a door's size, as hallways had at their ends, isn't taken for the whole end.
    let place = door([0.0; 3], [-1.0, 0.0, 0.0], UP);
    let bare = also(&s, r##"{"op":"removeRoomLink","args":["#0"]}"##);
    let small = also(&bare, &format!(r#"{{"op":"addRoomLink","args":[{{"kind":"opening","from":"$West","to":"$Hallway","at":{place:?},"outline":[{{"at":[-2.3,0]}},{{"at":[2.3,0]}},{{"at":[2.3,7.5]}},{{"at":[-2.3,7.5]}}]}}]}}"#));
    assert!(links(&small).iter().all(|l| !has(l, OwnedJob::Edge)));
    assert_eq!(sound(&small).unwrap(), Vec::<String>::new());
}

/// A room that is a model: its walls are the model's own faces, and the hole is cut in those.
#[test]
fn a_hallway_takes_the_whole_wall_of_a_model() {
    let shell = r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[-20,-4,0],[0,4,9]]}]}}]}"#;
    let bare = in_hull(&[shell.to_owned()]);
    let id = bare.design().parts.iter().find(|p| p.ty == MESH).unwrap().id;
    let den = format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"parts","ids":[{id}]}},"walked":{{"kind":"fit","of":[{id}],"options":{{"headroomFt":6.2336,"maxSlopeDeg":45,"insetFt":0.6562,"floorFt":0.2461,"sideFt":0.6562,"maxFaces":64}},"pieces":[]}}}},{{"name":"Den"}}]}}"#);
    let s = also(&also(&bare, &den), &hallway("Way", [0.0, 0.0, 0.0], [30.0, 0.0, 0.0], 0.0));
    let wall = |s: &State| -> f64 {
        let tris: Vec<[Vec3; 3]> = s.design().parts.held(id).unwrap().meshes().flat_map(|m| mesh_tris(m).collect::<Vec<_>>()).collect();
        tris.iter().filter(|t| t.iter().all(|p| p[0].abs() < 0.01)).map(|t| length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / 2.0).sum()
    };
    let whole = |s: &State, what: &str| {
        assert_eq!(gaps(s), [None], "{what}");
        assert_eq!(size_of(&links(s)[0].outline).map(|x| (x * 100.0).round()), [800.0, 900.0], "{what}");
        assert!(wall(s) < 1e-6, "{what}: {} square feet of the wall are left", wall(s));
        assert!(area_in(s, "Way", [0.0; 3], [1.0, 0.0, 0.0]) < 1e-6, "{what}");
    };
    whole(&s, "joined");
    // Made again with the hole there already.
    let longer = r#"{"op":"editCorridor","args":["$Way",{"start":[0,0,0],"legs":[{"id":"l1","to":[40,0,0]}],"closed":false,"width":8,"height":9}]}"#;
    whole(&also(&s, longer), "made again");
    // A narrower hallway leaves wall at its sides, and the wall is whole again without the joint.
    let narrow = also(&s, &longer.replace(r#""width":8"#, r#""width":6"#));
    assert_eq!(gaps(&narrow), [None]);
    assert!((wall(&narrow) - 18.0).abs() < 0.1, "wall beside the opening: {}", wall(&narrow));
    let apart = also(&s, r##"{"op":"removeRoomLink","args":["#0"]}"##);
    assert!((wall(&apart) - 72.0).abs() < 1e-6, "healed: {}", wall(&apart));
}

/// How many of a grid of lines through an opening in a wall square to y, from `inside` to `outside`, cross an edge barrier of some room. As wide as people walk in a hallway 8 ft wide.
fn barred(s: &State, x: f64, z: f64, [inside, outside]: [f64; 2]) -> usize {
    let rooms = s.companion().rooms.clone().unwrap();
    let held = rooms.rooms.values().flat_map(|r| r.parts.iter()).filter(|p| p.job == OwnedJob::Edge).filter_map(|p| s.design().parts.held(p.part?));
    let sheets: Vec<_> = held.flat_map(|p| p.meshes()).cloned().collect();
    let mut out = 0;
    for i in -2..=2 {
        for h in [0.5, 1.65, 3.0, 4.5, 7.0] {
            let at = |y: f64| [x + f64::from(i) + 0.013, y, z + h];
            out += usize::from(sheets.iter().any(|m| sight_hits(m, &at(inside), &at(outside))));
        }
    }
    out
}

/// A stage that stands 30 ft up in a hall, its back 2 ft in front of the hall's own back wall, with a hallway out of that back: the doorway lies in the hall's space as well, whose
/// floor is far below.
#[test]
fn no_barrier_across_its_own_opening() {
    let bare = |walls: &str| format!(r#""surfaces":{{"floor":"plain","walls":"{walls}","ceiling":"{walls}"}}"#);
    for floats in [false, true] {
        let gravity = if floats { r#","gravity":[{"mode":"none","down":{"kind":"flat","dir":[0,0,-1]},"middle":"nobody","pieces":null}]"# } else { "" };
        let hall = format!(r#"{{"op":"makeRoom","args":[{{"starter":"box","size":[60,60,60],"frame":{:?}}},{{"name":"Hall","surfaces":{{"floor":"none","walls":"none","ceiling":"none"}}{gravity}}}]}}"#, at([0.0; 3]));
        let stage = made("box", "Stage", [12.0, 30.0, 9.0], &at([0.0, -13.0, 30.0]));
        for first in [[&hall, &stage], [&stage, &hall]] {
            let rooms = ship([-60.0, -120.0, -30.0], [60.0, 60.0, 90.0], &[first[0].clone(), first[1].clone(), r#"{"op":"keepInside","args":["$Stage","$Hall"]}"#.to_owned()]);
            let s = also(&rooms, &hallway("Way", [0.0, -28.0, 30.0], [0.0, -68.0, 30.0], 0.0));
            assert_eq!((links(&s).len(), gaps(&s)), (1, vec![None]));
            let mut now = s;
            let walls = |on: &str| format!(r#"{{"op":"setRoom","args":["$Stage",{{{}}}]}}"#, bare(on));
            for (what, z, step) in [
                ("pulled", 30.0, None),
                ("walls off", 30.0, Some(walls("none"))),
                ("walls on", 30.0, Some(walls("plain"))),
                ("walls off again", 30.0, Some(walls("none"))),
                ("the hallway a foot up", 31.0, Some(moves("Way", [0.0, 0.0, 1.0]))),
                ("and back", 30.0, Some(moves("Way", [0.0, 0.0, -1.0]))),
            ] {
                if let Some(e) = &step {
                    now = also(&now, e);
                }
                assert_eq!(barred(&now, 0.0, z, [-27.0, -31.0]), 0, "{what}, floats {floats}: a barrier stands in the opening");
                assert_eq!(gaps(&now), [None], "{what}");
            }
            // Beside the opening, and at the other three sides, people are held over the hall as before.
            let edges = room_edges(now.design(), now.companion(), &crate::companion::Text::from(kit_key(&now, "Stage").as_str())).unwrap();
            assert!(edges.iter().all(|e| e.holds != Holds::No), "floats {floats}: {:?}", edges.iter().map(|e| (&e.key, e.holds)).collect::<Vec<_>>());
            assert!(barred(&now, 0.0, 30.0, [1.0, 4.0]) > 0, "floats {floats}: nobody is held at its front");
        }
    }
}
