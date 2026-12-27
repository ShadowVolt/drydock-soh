// SPDX-License-Identifier: MIT
//! Platforms (platforms.rs), walked by the game's own step rule and with the parts in several orders, since the game asks overlapping spaces by chance: off every side and back, up out of
//! one and down onto it, stopped from below; in every kind of room, turned, one over another; and the room as it was once they are gone.
//!
//! Each case says what somebody meets there. How a platform is kept and cut out isn't asked, but for the marks in the record.

pub(super) mod walk;

use self::walk::{Walks, STANDS_FT};
use super::following::{crate_at, with};
use super::hands::key;
use super::kit::{also, at, axes, bytes_but_next, holding, links, made, moves, room, rooms, says, ship};
use super::rooms::hull;
use super::{bytes, empty_ship, sound, there_and_back};
use crate::build::rooms::{group_text, list_mesh, num_setting};
use crate::checks::diagnostics_collision::collision_diagnostics;
use crate::checks::diagnostics_pathing::pathing_diagnostics;
use crate::checks::problem::Problem;
use crate::checks::report::build_ship_report;
use crate::checks::ship_parts::{check_ship_parts, PartCheckOptions};
use crate::companion::index::write_companion;
use crate::companion::text::read_companion;
use crate::companion::{Companion, LinkEnd, OwnedJob, RoomRecord, RoomsEntry, Text};
use crate::format::part_types::{HULL, MESH, ROOM, ROOM_VOID};
use crate::format::parts::{Part, PartId};
use crate::geometry::rays::find_nearest_face;
use crate::geometry::sightable::{stops_shots, StopsShots};
use crate::geometry::voids::open_edges;
use crate::interior::checks::{interior_problems, unanswered};
use crate::interior::costs::{HULL_INSET_FT, WALKED_FACES};
use crate::interior::extent::part_bounds;
use crate::interior::platforms::{extra_changed, held_edges, host_of, platform_height, platform_of, platforms_in, whole_floor, with_held_edges, with_platform, Platform, Reach};
use crate::interior::players::{middle_ft, JUMP_OUT_FT};
use crate::interior::read::room_list;
use crate::model::change::Who;
use crate::model::document::DesignDocument;
use crate::model::edit::{Command, Cx, State};
use crate::model::mat4::{apply_point, Mat4};
use crate::vec3::{add, box_of, distance, lerp, Bounds, Vec2, Vec3};
use std::sync::Arc;

// ------------------------------------------------------------------ the record

/// A ship's record with a stage in a hall, the stage marked so, as the file has it.
fn marked(p: &Platform, held: &[Text]) -> (Text, Text, String) {
    let s = ship([-40.0; 3], [40.0; 3], &[made("box", "Hall", [40.0, 40.0, 20.0], &at([0.0; 3])), made("box", "Stage", [8.0, 8.0, 12.0], &at([0.0, 0.0, 6.0]))]);
    let e = rooms(&s);
    let key = |name: &str| e.rooms.iter().find(|(_, r)| r.name == *name).unwrap().0.clone();
    let (hall, stage) = (key("Hall"), key("Stage"));
    let mut next: RoomsEntry = (*e).clone();
    let (h, r) = (e.rooms.get(&hall).unwrap(), e.rooms.get(&stage).unwrap());
    next.rooms.insert(hall.clone(), Arc::new(RoomRecord { inside: vec![stage.clone()], ..(**h).clone() }));
    next.rooms.insert(stage.clone(), Arc::new(RoomRecord { extra: with_held_edges(with_platform(r.extra.clone(), Some(p)), held), ..(**r).clone() }));
    (hall, stage, write_companion(&Arc::new(Companion { rooms: Some(Arc::new(next)), ..(**s.companion()).clone() }), None))
}

fn entry(text: &str) -> Arc<RoomsEntry> {
    let c = read_companion(text).unwrap();
    assert!(c.unused.is_none(), "{text}");
    c.rooms.clone().unwrap()
}

const HELD: &str = "p1.2";

#[test]
fn a_platform_is_read_and_written() {
    for (p, file) in [
        (Platform { reach: Reach::JumpOut, whole: false }, "\"gravity\": \"jump-out\""),
        (Platform { reach: Reach::Full, whole: true }, "\"gravity\": \"full\""),
        (Platform { reach: Reach::Feet(7.5), whole: false }, "\"gravity\": 7.5"),
    ] {
        let (hall, stage, text) = marked(&p, &[HELD.into()]);
        assert!(text.contains(file) && text.contains("\"heldEdges\"") && text.contains("\"whole\": true") == p.whole, "{text}");
        let e = entry(&text);
        let r = e.rooms.get(&stage).unwrap();
        assert_eq!((platform_of(r), held_edges(r)), (Some(p), vec![HELD.into()]));
        assert_eq!((host_of(&e, &stage), host_of(&e, &hall)), (Some(hall.clone()), None));
        assert_eq!((platforms_in(&e, &hall), platforms_in(&e, &stage)), (vec![stage.clone()], vec![]));
        assert_eq!(write_companion(&read_companion(&text).unwrap(), None), text);
        // Without the two marks nothing of them is left.
        let bare = with_held_edges(with_platform(r.extra.clone(), None), &[]);
        assert!(bare.as_ref().is_none_or(|x| x.get("platform").is_none() && x.get("heldEdges").is_none()));
    }
}

#[test]
fn an_older_reader_keeps_it() {
    let (_, stage, text) = marked(&Platform { reach: Reach::Feet(7.5), whole: true }, &[HELD.into()]);
    // Two keys that nobody knows, where the two stand in the file's order.
    let swaps = [("\"platform\"", "\"platforn\""), ("\"heldEdges\"", "\"heldEdgez\"")];
    let unknown = swaps.iter().fold(text.clone(), |t, (a, b)| t.replace(a, b));
    assert_ne!(unknown, text);
    assert_eq!(platform_of(entry(&unknown).rooms.get(&stage).unwrap()), None);
    assert_eq!(write_companion(&read_companion(&unknown).unwrap(), None), unknown);
    // A mark of a later version isn't a platform here, and stays as it is.
    let later = text.replace("\"gravity\": 7.5", "\"gravity\": \"tidal\"");
    assert_ne!(later, text);
    assert_eq!(platform_of(entry(&later).rooms.get(&stage).unwrap()), None);
    assert_eq!(write_companion(&read_companion(&later).unwrap(), None), later);
}

#[test]
fn the_marks_go_along_with_a_scale_and_a_mirror() {
    let feet = |x: f64| Platform { reach: Reach::Feet(x), whole: true };
    let extra = with_held_edges(with_platform(None, Some(&feet(6.0))), &["l1.left".into(), HELD.into()]);
    let swap = |k: &Text| if *k == *"l1.left" { "l1.right".into() } else { k.clone() };
    let now = extra_changed(extra.clone(), 2.0, &swap);
    assert_eq!(now, with_held_edges(with_platform(None, Some(&feet(12.0))), &["l1.right".into(), HELD.into()]));
    assert_eq!(extra_changed(extra.clone(), 1.0, &|k| k.clone()), extra);
    let high = with_platform(None, Some(&Platform { reach: Reach::JumpOut, whole: false }));
    assert_eq!(extra_changed(high.clone(), 2.0, &swap), high);
}

// ------------------------------------------------------------------ ships and platforms

/// No gravity, as a room's card writes it.
const FLOATS: &str = r#"[{"mode":"none","down":{"kind":"flat","dir":[0,0,-1]},"middle":"nobody","pieces":null}]"#;
/// All of the inside of the ship's first hull part, as one click makes it.
const CUPOLA: &str = r#"{"op":"makeRoom","args":[{"inside":1},{"name":"Cupola"}]}"#;

/// A room of a starter shape in which people float.
fn floating(kind: &str, name: &str, size: Vec3) -> String {
    format!(r#"{{"op":"makeRoom","args":[{{"starter":"{kind}","size":{size:?}}},{{"name":"{name}","gravity":{FLOATS}}}]}}"#)
}

/// A hull part of one shape with all of its inside a room.
fn cupola(shape: &str, args: &str) -> State {
    let hull = format!(r#"{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{{"shape":"{shape}","args":{args}}}]}}}}]}}"#);
    also(&also(&empty_ship().unwrap(), &hull), CUPOLA)
}

/// A ball of a hull part, 45 ft from its middle to its skin.
fn round_cupola() -> State {
    cupola("sphere", "[[0,0,0],45,48,24]")
}

fn box_cupola() -> State {
    cupola("box", "[[-40,-30,-20],[40,30,25]]")
}

/// Rooms well inside a hull.
fn aboard(edits: &[String]) -> State {
    ship([-90.0, -90.0, -30.0], [90.0, 90.0, 90.0], edits)
}

/// A hall 60 ft square and 40 high, in which people float.
fn hall() -> State {
    aboard(&[floating("box", "Hall", [60.0, 60.0, 40.0])])
}

/// A platform somebody puts into a room.
#[derive(Clone)]
struct Deck {
    name: &'static str,
    room: &'static str,
    frame: Mat4,
    /// Counterclockwise from above.
    outline: Vec<Vec2>,
    /// Somewhere well on it, off the round numbers.
    on: Vec2,
}

fn rect(x: f64, y: f64) -> Vec<Vec2> {
    [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]].map(|[a, b]| [a * x, b * y]).to_vec()
}

/// 16 by 12 ft in the middle of the hall, 15.2 ft up.
fn deck() -> Deck {
    Deck::new("Deck", "Hall", at([0.3, -0.4, 15.2]), rect(16.0, 12.0))
}

impl Deck {
    fn new(name: &'static str, room: &'static str, frame: Mat4, outline: Vec<Vec2>) -> Deck {
        Deck { name, room, frame, outline, on: [0.53, -0.37] }
    }

    /// The edit that makes it, with more of what a platform can be told.
    fn edit(&self, more: &str) -> String {
        let corners: Vec<String> = self.outline.iter().map(|p| format!(r#"{{"at":{p:?}}}"#)).collect();
        let piece = format!(r#"{{"id":"p1","outline":[{}],"floor":{{"z":0,"x":0,"y":0}},"ceiling":{{"z":8,"x":0,"y":0}}}}"#, corners.join(","));
        format!(
            r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"pieces","pieces":[{piece}]}},"frame":{:?}}},{{"name":"{}","platform":{{"in":"${}"{more}}}}}]}}"#,
            self.frame, self.name, self.room
        )
    }

    fn put_in(&self, s: &State) -> State {
        also(s, &self.edit(""))
    }

    /// Over a place of its floor, `h` ft along its own up.
    fn over(&self, p: Vec2, h: f64) -> Vec3 {
        apply_point(&self.frame, &[p[0], p[1], h])
    }

    /// The same platform where its room has it now.
    fn now(&self, s: &State) -> Deck {
        Deck { frame: room(s, self.name).frame, ..self.clone() }
    }

    /// Two places over one side, `t` of the way along it: on the platform, and off it. For somebody who stands there.
    fn at_side(&self, i: usize, t: f64) -> [Vec3; 2] {
        let (a, b) = (self.outline[i], self.outline[(i + 1) % self.outline.len()]);
        let long = (b[0] - a[0]).hypot(b[1] - a[1]);
        let out = [(b[1] - a[1]) / long, (a[0] - b[0]) / long];
        [-1.6137, 1.4071].map(|ft| self.over([0, 1].map(|k| a[k] + (b[k] - a[k]) * t + out[k] * ft), STANDS_FT))
    }

    /// Each of its sides at these shares of its length.
    fn sides(&self, along: &[f64]) -> Vec<(usize, f64)> {
        (0..self.outline.len()).flat_map(|i| along.iter().map(move |t| (i, *t))).collect()
    }
}

// ------------------------------------------------------------------ what somebody meets

/// Off the platform one floats, and back on it one stands.
#[track_caller]
fn lets_off_and_back(w: &Walks, k: &Deck, sides: &[(usize, f64)]) {
    for (i, t) in sides {
        let [on, off] = k.at_side(*i, *t);
        w.goes(&on, &off);
        w.floats(k.room, &off);
        w.goes(&off, &on);
        w.stands(k.name, &on);
    }
}

/// A jump takes one up out of its gravity, and down again one lands on it.
#[track_caller]
fn lets_out_above_and_lands(w: &Walks, k: &Deck) {
    let (on, up) = (k.over(k.on, STANDS_FT), k.over([k.on[0] + 0.41, k.on[1] + 0.33], 8.3137));
    w.goes(&on, &up);
    w.floats(k.room, &up);
    w.goes(&up, &on);
    w.stands(k.name, &on);
}

/// Who comes from below stops at its underside.
#[track_caller]
fn stops_from_below(w: &Walks, k: &Deck) {
    let under = k.over(k.on, -6.3137);
    w.floats(k.room, &under);
    let [least, most] = w.stopped(&under, &k.over(k.on, STANDS_FT)).map(|went| went - 6.3137);
    assert!(least > -1.3 && most < -0.9, "one comes to {least:.2} and {most:.2} ft over its floor, and its underside is 1 ft under it");
}

/// All of it for a platform that hangs free in a room where people float.
#[track_caller]
fn is_a_platform(s: &State, k: &Deck, along: &[f64]) {
    let w = Walks::of(s);
    lets_off_and_back(&w, k, &k.sides(along));
    lets_out_above_and_lands(&w, k);
    stops_from_below(&w, k);
}

/// How far people get on a level way from the platform's middle, with it and in the same room before it was there: as far, to a hand's breadth, and with weight all the way.
#[track_caller]
fn goes_to_the_wall(bare: &State, s: &State, k: &Deck, toward: Vec2) {
    const STEPS_FT: [f64; 2] = [0.05, 0.125];
    let w = Walks::of(s);
    let (on, past) = (k.over(k.on, STANDS_FT), k.over([k.on[0] + toward[0], k.on[1] + toward[1]], STANDS_FT));
    let (before, now) = (Walks::of(bare).stopped_in(&on, &past, &STEPS_FT), w.stopped_in(&on, &past, &STEPS_FT));
    assert!((0..2).all(|i| (before[i] - now[i]).abs() < 0.3), "toward {toward:.1?} one floated {before:.2?} ft and walks {now:.2?}");
    w.weighs_from(&on, &lerp(&on, &past, (now[0] - 0.1) / distance(&on, &past)));
}

/// The box round all one sees of a room.
fn seen(s: &State, name: &str) -> Bounds {
    let r = room(s, name);
    let parts = r.parts.iter().filter(|p| p.job == OwnedJob::Surfaces).filter_map(|p| s.design().parts.held(p.part?));
    let ends: Vec<Vec3> = parts.filter_map(|p| part_bounds(p)).flat_map(|b| [b.min, b.max]).collect();
    box_of(ends.iter()).unwrap()
}

#[track_caller]
fn sees(s: &State, name: &str, min: Vec3, max: Vec3, near_ft: f64) {
    let b = seen(s, name);
    assert!((0..3).all(|k| (b.min[k] - min[k]).abs() < near_ft && (b.max[k] - max[k]).abs() < near_ft), "one sees {name} from {:.2?} to {:.2?}, not from {min:.2?} to {max:.2?}", b.min, b.max);
}

/// Nothing was put there that nobody asked for: no barrier at an edge, no lining, no other part.
#[track_caller]
fn has_nothing_unasked(s: &State, name: &str) {
    // But for the sheet in the middle of its slab, which stops shots.
    let more: Vec<String> = room(s, name).parts.iter().filter(|p| p.part.is_some() && p.key != "under" && !matches!(p.job, OwnedJob::Walked | OwnedJob::Surfaces | OwnedJob::Light)).map(|p| format!("{:?} {}", p.job, p.key)).collect();
    assert!(more.is_empty(), "{name} has {more:?}");
}

fn doc(s: &State) -> DesignDocument {
    DesignDocument::new(s.design().clone(), Some(s.companion().clone())).unwrap()
}

/// One step of somebody's, with what the document has follow it.
#[track_caller]
fn step(d: &mut DesignDocument, edit: &str) {
    let e = super::kit::edit_on(d.state(), edit);
    d.apply(&Command::one(e), Who(0), &mut Cx::default()).unwrap_or_else(|why| panic!("{edit}: {}", why.message));
}

fn stepped(s: &State, edit: &str) -> State {
    let mut d = doc(s);
    step(&mut d, edit);
    d.state().clone()
}

fn problems(s: &State) -> Vec<String> {
    let mut l: Vec<String> = interior_problems(s.design(), s.companion()).unwrap().into_iter().map(|p| p.id).collect();
    l.sort();
    l
}

// ------------------------------------------------------------------ off it, over it, under it

#[test]
fn off_each_side_and_back() {
    let k = deck();
    let s = k.put_in(&hall());
    let w = Walks::of(&s);
    lets_off_and_back(&w, &k, &k.sides(&[0.18, 0.5, 0.83]));
    // From its middle over a corner, and far out.
    let (on, off) = (k.over(k.on, STANDS_FT), k.over([12.3, 9.1], STANDS_FT));
    w.goes(&on, &off);
    w.goes(&off, &on);
    has_nothing_unasked(&s, "Deck");
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());

    // Drawn by its corners, with one that turns inward.
    let k = Deck { on: [-4.47, -3.37], ..Deck::new("Deck", "Hall", at([0.3, -0.4, 15.2]), vec![[-10.0, -8.0], [10.0, -8.0], [10.0, 0.0], [0.0, 0.0], [0.0, 9.0], [-10.0, 9.0]]) };
    let s = k.put_in(&hall());
    is_a_platform(&s, &k, &[0.25, 0.7]);
    has_nothing_unasked(&s, "Deck");
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
}

#[test]
fn up_out_of_it_and_down_onto_it() {
    let k = deck();
    let s = k.put_in(&hall());
    let w = Walks::of(&s);
    lets_out_above_and_lands(&w, &k);
    // Down at a slant from beside it, over its edge.
    let (beside, on) = (k.over([14.1, 2.2], 11.3), k.over(k.on, STANDS_FT));
    w.floats("Hall", &beside);
    w.goes(&beside, &on);
    w.stands("Deck", &on);
}

#[test]
fn stopped_from_below() {
    let k = deck();
    let s = k.put_in(&hall());
    let w = Walks::of(&s);
    stops_from_below(&w, &k);
    // Near a corner too, and at a slant.
    for (from, to) in [([6.6, 4.7], [6.6, 4.7]), ([-3.1, 2.3], [2.9, -1.6])] {
        let from = k.over(from, -6.3137);
        let to = k.over(to, STANDS_FT);
        let [_, most] = w.stopped(&from, &to);
        assert!(lerp(&from, &to, most / distance(&from, &to))[2] < k.frame[11] - 0.9);
    }

    // Outside of a hull, between two that make the ship's box: there something unseen has to stop them. Straight up under its middle, where the game's rule for a sheet is sure.
    let open = ship([-60.0, -60.0, -30.0], [60.0, 60.0, -20.0], &[hull("[-60,-60,60]", "[60,60,70]"), floating("box", "Hall", [60.0, 60.0, 40.0])]);
    let s = k.put_in(&open);
    let w = Walks::of(&s);
    let [_, most] = w.stopped(&k.over([0.0, 0.0], -6.3137), &k.over([0.0, 0.0], STANDS_FT));
    assert!(most < 6.3137, "one comes {:.2} ft over its floor", most - 6.3137);
    // It is in nobody's way over the platform.
    lets_off_and_back(&w, &k, &k.sides(&[0.5]));
    lets_out_above_and_lands(&w, &k);
}

/// One sees a slab a foot thick, and over it nothing but the room.
#[test]
fn one_sees_a_slab() {
    let k = deck();
    let s = k.put_in(&hall());
    sees(&s, "Deck", k.over([-8.0, -6.0], -1.0), k.over([8.0, 6.0], 0.0), 0.02);
}

// ------------------------------------------------------------------ in every kind of room

#[test]
fn in_a_round_room_a_ball_a_hallway_and_a_filled_part() {
    let way = r#"{"op":"addCorridor","args":[{"run":{"start":[-40,0,0],"legs":[{"id":"l1","to":[40,0,0]}],"closed":false,"width":30,"height":26},"name":"Way"}]}"#;
    let still = format!(r#"{{"op":"setRoom","args":["$Way",{{"gravity":{FLOATS}}}]}}"#);
    let hung = |room: &'static str, z: f64, x: f64, y: f64| Deck::new("Deck", room, at([0.3, -0.4, z]), rect(x, y));
    for (what, bare, k) in [
        ("a round room", aboard(&[floating("round", "Drum", [60.0, 60.0, 30.0])]), hung("Drum", 12.2, 16.0, 12.0)),
        ("a ball in which people float", aboard(&[floating("ball", "Ball", [60.0; 3])]), hung("Ball", 28.2, 14.0, 10.0)),
        ("the middle of a ball with its floor all round", aboard(&[made("ball", "Ball", [60.0; 3], &at([0.0; 3]))]), hung("Ball", 28.2, 8.0, 7.0)),
        ("a hallway", aboard(&[way.to_owned(), still]), hung("Way", 11.2, 12.0, 10.0)),
        ("a round hull part", round_cupola(), hung("Cupola", -2.3, 16.0, 12.0)),
        ("a hull part like a box", box_cupola(), hung("Cupola", 1.7, 16.0, 12.0)),
    ] {
        println!("in {what}");
        let s = k.put_in(&bare);
        is_a_platform(&s, &k, &[0.5]);
        has_nothing_unasked(&s, "Deck");
    }
}

/// Out of a round wall, drawn past it or ending a little short of it: one walks up to the wall, and nowhere behind the platform is there a sliver of the room in which one floats.
#[test]
fn out_of_a_round_wall() {
    for (what, bare, name, z, wall) in [
        ("a round room", aboard(&[floating("round", "Drum", [60.0, 60.0, 30.0])]), "Drum", 12.2, 30.0),
        ("a ball", aboard(&[floating("ball", "Ball", [60.0; 3])]), "Ball", 28.2, 30.0),
        ("a hull part", round_cupola(), "Cupola", -2.3, 45.0),
    ] {
        for end in [wall + 4.0, wall - 0.8] {
            println!("in {what}, to {end}");
            let front = wall - 14.0;
            let k = Deck { on: [front + 3.1, 0.3], ..Deck::new("Deck", name, at([0.0, 0.0, z]), vec![[front, -6.0], [end, -6.0], [end, 6.0], [front, 6.0]]) };
            let s = k.put_in(&bare);
            let w = Walks::of(&s);
            // Its front, and its two sides near the front.
            let near = 4.3 / (end - front);
            lets_off_and_back(&w, &k, &[(3, 0.3), (3, 0.8), (0, near), (2, 1.0 - near)]);
            lets_out_above_and_lands(&w, &k);
            stops_from_below(&w, &k);
            goes_to_the_wall(&bare, &s, &k, [20.0, 0.0]);
            for i in 0..=15 {
                for y in [-5.6, -2.9, 0.2, 3.3, 5.6] {
                    for h in [0.3, 1.9, 3.6] {
                        let p = k.over([front + 0.4 + 0.9 * f64::from(i), y], h);
                        assert!(!holding(&s, &p).iter().any(|r| r == name), "one floats at {p:.2?}, over the platform");
                    }
                }
            }
        }
    }
}

#[test]
fn a_whole_floor_reaches_the_hull_and_follows_it() {
    let ground = |room: &'static str, frame: Mat4| Deck::new("Ground", room, frame, rect(4.0, 4.0));
    let whole = |bare: &State, k: &Deck| also(bare, &k.edit(r#","whole":true"#));
    let is_whole = |bare: &State, s: &State, k: &Deck| {
        for i in 0..4 {
            let a = (f64::from(i) * 90.0 + 23.0).to_radians();
            goes_to_the_wall(bare, s, k, [90.0 * a.cos(), 90.0 * a.sin()]);
        }
        let w = Walks::of(s);
        lets_out_above_and_lands(&w, k);
        stops_from_below(&w, k);
        has_nothing_unasked(s, "Ground");
    };
    // From wall to wall of a drawn hall, and after one of its walls was moved.
    let bare = aboard(&[floating("box", "Hall", [60.0, 44.0, 40.0])]);
    let k = ground("Hall", at([2.0, 1.0, 12.2]));
    let s = whole(&bare, &k);
    is_whole(&bare, &s, &k);
    sees(&s, "Ground", [-30.0, -22.0, 11.2], [30.0, 22.0, 12.2], 0.02);
    let wider = r#"{"op":"resizeRoom","args":["$Hall","p1.1",5]}"#;
    let (bare, s) = (also(&bare, wider), also(&s, wider));
    is_whole(&bare, &s, &k.now(&s));
    sees(&s, "Ground", [-30.0, -22.0, 11.2], [35.0, 22.0, 12.2], 0.02);

    // To the skin of a hull part, and after that was made longer.
    let bare = box_cupola();
    let k = ground("Cupola", at([2.0, 1.0, -4.8]));
    let s = whole(&bare, &k);
    is_whole(&bare, &s, &k);
    sees(&s, "Ground", [-40.0, -30.0, -5.8], [40.0, 30.0, -4.8], 0.02);
    let longer = r#"{"op":"transformParts","args":[[1],[1.25,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]]}"#;
    let (bare, s) = (stepped(&bare, longer), stepped(&s, longer));
    is_whole(&bare, &s, &k.now(&s));
    sees(&s, "Ground", [-50.0, -30.0, -5.8], [50.0, 30.0, -4.8], 0.02);

    // In a round one, and overhead with its floor down.
    let bare = round_cupola();
    let k = ground("Cupola", at([2.0, 1.0, -2.3]));
    let s = whole(&bare, &k);
    is_whole(&bare, &s, &k);
    let r = (45.0_f64 * 45.0 - 2.3 * 2.3).sqrt();
    sees(&s, "Ground", [-r, -r, -3.3], [r, r, -2.3], 0.4);
    let k = ground("Cupola", axes([1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0], [2.0, 1.0, 6.3]));
    is_whole(&bare, &whole(&bare, &k), &k);
}

/// What the pointer shows before the click: the room's outline at that height, and none where the room isn't.
#[test]
fn the_outline_of_a_whole_floor() {
    for (s, name, wide) in [(aboard(&[floating("box", "Hall", [60.0, 44.0, 40.0])]), "Hall", [30.0, 22.0]), (box_cupola(), "Cupola", [40.0, 30.0])] {
        let ask = |p: Vec3| whole_floor(s.design(), s.companion(), &key(&s, name), &p).unwrap();
        let ring = ask([2.0, 1.0, 9.3]).unwrap();
        let b = box_of(ring.iter()).unwrap();
        assert!((0..2).all(|k| (b.min[k] + wide[k]).abs() < 0.02 && (b.max[k] - wide[k]).abs() < 0.02) && ring.iter().all(|p| (p[2] - 9.3).abs() < 1e-6), "{ring:?}");
        assert!(ask([2.0, 1.0, 70.0]).is_none() && ask([75.0, 1.0, 9.3]).is_none());
    }
}

#[test]
fn turned_by_33_and_180_degrees() {
    for deg in [33.0_f64, 180.0] {
        println!("turned by {deg}");
        let (c, d) = (deg.to_radians().cos(), deg.to_radians().sin());
        let k = Deck { frame: axes([1.0, 0.0, 0.0], [0.0, c, d], [0.0, -d, c], [0.3, -0.4, 20.4]), ..deck() };
        let s = k.put_in(&hall());
        is_a_platform(&s, &k, &[0.2, 0.75]);
        has_nothing_unasked(&s, "Deck");
        assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
    }
}

/// Where the room's own down is the platform's too, stepping off is a fall and nothing holds one: weight everywhere, and no height to choose.
#[test]
fn where_the_room_has_the_same_down_nobody_floats() {
    let bare = aboard(&[made("box", "Hall", [60.0, 60.0, 40.0], &at([0.0; 3]))]);
    let k = deck();
    let s = k.put_in(&bare);
    let w = Walks::of(&s);
    for (i, t) in k.sides(&[0.5]) {
        let [on, off] = k.at_side(i, t);
        w.goes(&on, &off);
        let there = w.at(&off);
        assert!(there.room == "Hall" && there.weighs && (there.over_ft - 15.2 - STANDS_FT).abs() < 0.02, "{there:?}");
        w.goes(&off, &on);
        w.stands("Deck", &on);
        w.weighs_from(&on, &off);
    }
    let (on, up) = (k.over(k.on, STANDS_FT), k.over(k.on, 40.0));
    let [least, _] = w.stopped(&on, &up);
    w.weighs_from(&on, &k.over(k.on, STANDS_FT + least - 0.1));
    has_nothing_unasked(&s, "Deck");
    assert!(!platform_height(s.design(), s.companion(), &key(&s, "Deck")).unwrap().shown);
    assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
}

// ------------------------------------------------------------------ how high its gravity goes

#[test]
fn gravity_goes_as_high_as_it_is_set() {
    let (bare, k) = (hall(), deck());
    let set = |s: &State, to: &str| also(s, &format!(r#"{{"op":"setRoom","args":["$Deck",{{"gravityHeight":{to}}}]}}"#));
    let ends_at = |s: &State, ft: f64| {
        let w = Walks::of(s);
        assert!(w.at(&k.over(k.on, ft - 0.2)).weighs && !w.at(&k.over(k.on, ft + 0.2)).weighs, "its gravity doesn't end {ft:.2} ft up");
        let h = platform_height(s.design(), s.companion(), &key(s, "Deck")).unwrap();
        assert!(h.shown && (h.ft - ft).abs() < 0.01, "{h:?}");
    };
    // To begin with, so high that the largest player jumps out of it.
    let s = k.put_in(&bare);
    ends_at(&s, middle_ft(s.companion()) + JUMP_OUT_FT);
    let higher = set(&s, "7.5");
    ends_at(&higher, 7.5);
    lets_off_and_back(&Walks::of(&higher), &k, &k.sides(&[0.5]));
    ends_at(&also(&bare, &k.edit(r#","gravityHeight":7.5"#)), 7.5);
    // Up to where people get in the room, so nobody leaves by a jump.
    let full = set(&higher, r#""full""#);
    let w = Walks::of(&full);
    let (on, up) = (k.over(k.on, STANDS_FT), k.over(k.on, 40.0));
    let (before, now) = (Walks::of(&bare).stopped(&on, &up), w.stopped(&on, &up));
    assert!((before[0] - now[0]).abs() < 0.3, "one floated {before:?} ft up, and it is {now:?} now");
    w.weighs_from(&on, &k.over(k.on, STANDS_FT + now[0] - 0.1));
    lets_off_and_back(&w, &k, &k.sides(&[0.5]));
    assert!(platform_height(full.design(), full.companion(), &key(&full, "Deck")).unwrap().shown);
    assert!(bytes(&set(&full, r#""jump-out""#)).unwrap() == bytes(&s).unwrap(), "set back, all is as it was");
}

/// What the game goes by in a room: the group of its walked part, and the light of the first Room part in that group (AuScParts::RoomLight, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:6277-6293): Dark is
/// 0, Bright 1, Dim 2.
fn game_light(s: &State, name: &str) -> (String, f64) {
    let d = s.design();
    let walked = room(s, name).parts.iter().filter(|p| p.job == OwnedJob::Walked).find_map(|p| d.parts.held(p.part?).cloned()).unwrap();
    let g = group_text(&walked);
    let light = d.parts.iter().find(|p| p.ty == ROOM && group_text(p) == g).and_then(|p| num_setting(p, "light")).unwrap_or_else(|| panic!("nothing lights {name}"));
    (g, light)
}

/// The part one sees of a platform.
fn slab_of(s: &State, name: &str) -> Arc<Part> {
    room(s, name).parts.iter().filter(|p| p.job == OwnedJob::Surfaces).find_map(|p| s.design().parts.held(p.part?).cloned()).unwrap()
}

fn lit(s: &State, name: &str, to: &str) -> State {
    let group = &room(s, name).light[0].group;
    also(s, &format!(r#"{{"op":"setRoom","args":["${name}",{{"light":[{{"group":"{group}","light":"{to}","sunlit":false,"pieces":null}}]}}]}}"#))
}

/// A platform has the light of its room and goes along with it, as one made there now would, until somebody gives it a light of its own.
#[test]
fn its_light_is_its_rooms_until_it_has_its_own() {
    let (bare, k) = (hall(), deck());
    let s = k.put_in(&bare);
    assert_eq!((game_light(&s, "Hall"), game_light(&s, "Deck")), (("Hall".to_owned(), 1.0), ("Hall".to_owned(), 1.0)));
    let dim = lit(&s, "Hall", "Dim");
    assert_eq!((game_light(&dim, "Hall").1, game_light(&dim, "Deck").1), (2.0, 2.0));
    assert!(bytes(&dim).unwrap() == bytes(&k.put_in(&lit(&bare, "Hall", "Dim"))).unwrap(), "as one made in the dim hall");
    let own = lit(&dim, "Deck", "Dark");
    assert_eq!((game_light(&own, "Hall"), game_light(&own, "Deck")), (("Hall".to_owned(), 2.0), ("Deck".to_owned(), 0.0)));
    assert_eq!(game_light(&lit(&own, "Hall", "Bright"), "Deck").1, 0.0);
    // One that was given a light when it was made keeps that too.
    let told = also(&bare, &k.edit("").replace(r#""name":"Deck""#, r#""name":"Deck","light":"Dim""#));
    assert_eq!((game_light(&told, "Deck").1, game_light(&lit(&told, "Hall", "Dark"), "Deck").1), (2.0, 2.0));
    // The game draws every Mesh of a group once more with each Room part of it, so there is one Room part; the slab is among what it lights.
    for (s, ty) in [(&s, MESH), (&dim, MESH), (&own, ROOM), (&told, ROOM)] {
        let slab = slab_of(s, "Deck");
        assert_eq!((slab.ty, group_text(&slab)), (ty, game_light(s, "Deck").0));
        assert_eq!(s.design().parts.iter().filter(|p| p.ty == ROOM && group_text(p) == "Hall").count(), 1);
        assert_eq!(sound(s).unwrap(), Vec::<String>::new());
    }
    // In a room from a hull part, which draws nothing, there is something to carry the light.
    let s = Deck::new("Deck", "Cupola", at([0.3, -0.4, 1.7]), rect(16.0, 12.0)).put_in(&box_cupola());
    assert_eq!((game_light(&s, "Cupola").1, game_light(&lit(&s, "Cupola", "Dark"), "Deck").1), (1.0, 0.0));
}

/// The room's name is the platform's in the game, so it goes along when the room is given another. The platform's own name is for Drydock alone, until it has a light of its own.
#[test]
fn it_goes_by_its_rooms_name_in_the_game() {
    let s = deck().put_in(&hall());
    let called = |s: &State, name: &str, to: &str| says(s, &format!(r#"{{"op":"setRoom","args":["${name}",{{"name":"{to}"}}]}}"#)).unwrap();
    let (tank, notes) = called(&s, "Hall", "Tank");
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!((game_light(&tank, "Tank").0, game_light(&tank, "Deck").0, group_text(&slab_of(&tank, "Deck"))), ("Tank".to_owned(), "Tank".to_owned(), "Tank".to_owned()));
    assert_eq!(sound(&tank).unwrap(), Vec::<String>::new());
    let (stage, notes) = called(&tank, "Deck", "Stage");
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!((game_light(&stage, "Tank").0, game_light(&stage, "Stage").0), ("Tank".to_owned(), "Tank".to_owned()));
    assert_eq!(game_light(&lit(&stage, "Stage", "Dim"), "Stage"), ("Stage".to_owned(), 2.0));
    // Given a name and a light in one step, it is a room of its own to the game, and nobody is told that it isn't.
    let (garden, notes) = says(&s, r#"{"op":"setRoom","args":["$Deck",{"name":"Garden","light":[{"group":"Hall","light":"Dim","sunlit":false,"pieces":null}]}]}"#).unwrap();
    assert!(!notes.iter().any(|n| n.contains("for one room")), "{notes:?}");
    assert_eq!((game_light(&garden, "Garden"), game_light(&garden, "Hall")), (("Garden".to_owned(), 2.0), ("Hall".to_owned(), 1.0)));
}

/// What stands on a platform is the platform's though its group is the room's: it goes along when that is moved, and into its light when it gets one of its own.
#[test]
fn what_stands_on_it_is_in_its_light() {
    let k = deck();
    let (s, on) = with(&k.put_in(&hall()), &crate_at(k.over([2.3, 1.2], 0.6), "Hall"));
    let (s, below) = with(&s, &crate_at([20.0, 20.0, 0.6], "Hall"));
    let place = |s: &State, id: PartId| part_bounds(s.design().parts.held(id).unwrap()).unwrap().min;
    let moved = also(&s, &moves("Deck", [2.0, 3.0, 0.7]));
    assert!(distance(&add(&place(&s, on), &[2.0, 3.0, 0.7]), &place(&moved, on)) < 1e-6 && distance(&place(&s, below), &place(&moved, below)) < 1e-9);
    let own = lit(&s, "Deck", "Dim");
    let group = |s: &State, id: PartId| group_text(s.design().parts.held(id).unwrap());
    assert_eq!((group(&own, on), group(&own, below)), ("Deck".to_owned(), "Hall".to_owned()));
}

/// The game lets every shot through a Mesh. A platform's floor stops it all the same.
#[test]
fn no_shot_goes_through_it() {
    for (s, z) in [(deck().put_in(&hall()), 15.2), (Deck::new("Deck", "Cupola", at([0.3, -0.4, 1.7]), rect(16.0, 12.0)).put_in(&box_cupola()), 1.7)] {
        let from = [2.1, 1.3, z - 4.0];
        let stops = |ty: u8| matches!(stops_shots(ty), StopsShots::Faces);
        let met = s.design().parts.iter().filter(|p| stops(p.ty)).filter_map(|p| list_mesh(p)).filter_map(|m| find_nearest_face(m, &from, &[0.0, 0.0, 1.0])).map(|f| f.loc[2]).fold(f64::INFINITY, f64::min);
        assert!(met < z && met > z - 1.1, "a shot from below gets to {met:.2}, and the floor is at {z}");
    }
}

// ------------------------------------------------------------------ several of them

#[test]
fn one_over_another() {
    let low = Deck::new("Low", "Hall", at([0.3, -0.4, 8.2]), rect(26.0, 24.0));
    let high = Deck::new("High", "Hall", at([1.3, 0.6, 22.4]), rect(12.0, 10.0));
    // Whichever of the two is there first.
    for order in [[&low, &high], [&high, &low]] {
        let s = order.iter().fold(hall(), |s, k| k.put_in(&s));
        is_a_platform(&s, &low, &[0.5]);
        is_a_platform(&s, &high, &[0.5]);
        assert_eq!(sound(&s).unwrap(), Vec::<String>::new());

        // With gravity all the way up from the lower one, it ends under the upper one's slab and goes on beside it.
        let s = also(&s, r#"{"op":"setRoom","args":["$Low",{"gravityHeight":"full"}]}"#);
        let w = Walks::of(&s);
        let (on, slab) = (low.over(low.on, STANDS_FT), 22.4 - 8.2 - 1.0);
        let went = w.stopped(&on, &low.over(low.on, 17.0)).map(|x| x + STANDS_FT);
        assert!(went[0] > slab - 0.3 && went[1] < slab + 0.1, "{went:?}, and the slab is {slab} ft up");
        w.weighs_from(&on, &low.over(low.on, went[0] - 0.1));
        let beside = low.over([10.4, 2.2], 20.0);
        w.weighs_from(&low.over([10.4, 2.2], STANDS_FT), &beside);
        assert_eq!(w.at(&beside).room, "Low");
        // Off the upper one one falls to the lower.
        for (i, t) in high.sides(&[0.5]) {
            let [on, off] = high.at_side(i, t);
            w.goes(&on, &off);
            let there = w.at(&off);
            assert!(there.room == "Low" && there.weighs && (there.over_ft - 14.2 - STANDS_FT).abs() < 0.02, "{there:?}");
            w.goes(&off, &on);
            w.stands("High", &on);
        }
    }
}

/// So many that the room's space takes several parts: each closed and of few faces, and nobody is stopped or lifted where they meet.
#[test]
fn ten_in_one_room() {
    const NAMES: [&str; 10] = ["P1", "P2", "P3", "P4", "P5", "P6", "P7", "P8", "P9", "P10"];
    const UP_FT: [f64; 10] = [9.2, 30.4, 17.6, 44.8, 25.1, 38.3, 12.9, 52.5, 21.9, 33.6];
    for (bare, name) in [(aboard(&[floating("box", "Hall", [170.0, 80.0, 70.0])]), "Hall"), (cupola("cylinder", "[[0,0,-5],90,85,48]"), "Cupola")] {
        println!("in {name}");
        let place = |i: usize| [28.0 * (i % 5) as f64 - 55.3, if i < 5 { -22.0 } else { 22.0 }];
        let decks: Vec<Deck> = (0..10).map(|i| Deck::new(NAMES[i], name, at([place(i)[0], place(i)[1], UP_FT[i]]), rect(12.0 + 2.0 * (i % 3) as f64, 10.0 + 3.0 * (i % 2) as f64))).collect();
        let s = decks.iter().fold(bare, |s, k| k.put_in(&s));
        assert_eq!(platforms_in(&rooms(&s), &key(&s, name)).len(), 10);
        for r in rooms(&s).rooms.values() {
            for p in r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| s.design().parts.held(p.part?)) {
                assert!(p.meshes().all(|m| f64::from(m.faces()) <= WALKED_FACES.quiet && open_edges(m).is_empty()), "{}: {:?} faces", r.name, p.meshes().map(|m| m.faces()).collect::<Vec<_>>());
            }
        }
        let w = Walks::of(&s);
        for k in &decks {
            lets_off_and_back(&w, k, &k.sides(&[0.5]));
            lets_out_above_and_lands(&w, k);
            stops_from_below(&w, k);
        }
        // Down the middle between the two rows, from the height of each to that of the next. Off the round numbers: whoever is in the very plane of some face, as of the underside of a platform far
        // away, stands on it by the game's rule (`ASKED_AT_FT`), and nobody ever is but in a test.
        let free = |i: usize| [place(i)[0], 0.3 * i as f64 - 1.4, UP_FT[i] + 4.2137];
        for i in 1..10 {
            w.floats(name, &free(i));
            // Up or down first, and then level: a way that climbs by a hair a step comes to lie in every such plane that it crosses.
            let turn = [free(i - 1)[0], free(i - 1)[1], free(i)[2]];
            w.goes(&free(i - 1), &turn);
            w.goes(&turn, &free(i));
        }
    }
}

#[test]
fn two_in_one_place_are_refused_by_name() {
    let k = deck();
    let s = k.put_in(&hall());
    let shelf = |x: f64, z: f64| Deck::new("Shelf", "Hall", at([x, 1.4, z]), rect(10.0, 8.0));
    let why = says(&s, &shelf(5.3, 15.6).edit("")).err().expect("their slabs run through each other");
    assert!(why.contains("Deck"), "{why}");
    // Over it and beside it there is room.
    for other in [shelf(5.3, 25.6), shelf(17.8, 15.2)] {
        let two = other.put_in(&s);
        is_a_platform(&two, &other, &[0.5]);
        // Moved into it, it is refused as well, and the ship stays as it is.
        let by = [5.3 - other.frame[3], 0.0, 15.6 - other.frame[11]];
        let mut d = doc(&two);
        let e = super::kit::edit_on(&two, &moves("Shelf", by));
        let why = d.apply(&Command::one(e), Who(0), &mut Cx::default()).err().expect("moved into the other").message;
        assert!(why.contains("Deck"), "{why}");
        assert!(bytes(d.state()).unwrap() == bytes(&two).unwrap() && d.undo().is_none());
    }
}

/// Laid nearer to a hull's bottom than people are kept off it, where that slopes, is round or comes to a keel, and overhead with its floor down: one stands on all of its slab, the room keeps all that
/// lies beside it, and one goes off it and back.
#[test]
fn low_over_a_hulls_bottom() {
    const HULL_BOX: &str = r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"box","args":[[-40,-30,-20],[40,30,25]]}]}}]}"#;
    let turned = |m: Mat4| also(&also(&also(&empty_ship().unwrap(), HULL_BOX), &format!(r#"{{"op":"transformParts","args":[[1],{m:?}]}}"#)), CUPOLA);
    let (c, s) = (8f64.to_radians().cos(), 8f64.to_radians().sin());
    let slope = turned([1.0, 0.0, 0.0, 0.0, 0.0, c, -s, 0.0, 0.0, s, c, 0.0, 0.0, 0.0, 0.0, 1.0]);
    // Its lowest edge at x 26, with a side of 28 degrees to port of it and one of 62 to starboard.
    let (c, s) = (28f64.to_radians().cos(), 28f64.to_radians().sin());
    let keel = turned([c, 0.0, s, 0.0, 0.0, 1.0, 0.0, 0.0, -s, 0.0, c, 0.0, 0.0, 0.0, 0.0, 1.0]);
    let overhead = axes([1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0], [3.0, 4.0, 0.0]);
    // The last is how far to starboard the room beside it is asked for: past that is a wall.
    for (what, bare, frame, [wide, long], ask_to) in [
        ("a sloping one", &slope, at([3.0, 4.0, 0.0]), [12.0, 12.0], 30.0),
        ("a round one", &round_cupola(), at([0.4, -0.3, 0.0]), [12.0, 12.0], 30.0),
        ("a side of a keel", &keel, at([15.0, 2.0, 0.0]), [4.0, 14.0], 5.0),
        ("a keel", &keel, at([22.0, 2.0, 0.0]), [4.0, 14.0], -2.0),
        ("a sloping one overhead", &slope, overhead, [12.0, 12.0], 30.0),
    ] {
        let there = |s: &State, p: &Vec3, name: &str| holding(s, p).iter().any(|n| n == name);
        // Where the room begins, up from the hull.
        let first = (0..1400).map(|i| -70.0 + f64::from(i) * 0.05).find(|z| there(bare, &apply_point(&frame, &[0.0, 0.0, *z]), "Cupola")).unwrap();
        for under in [-1.0, 0.3, 0.6, 0.9] {
            println!("{what}, {under} ft under the room's own foot");
            let k = Deck::new("Low", "Cupola", crate::model::mat4::multiply(&frame, &at([0.0, 0.0, first - under])), rect(wide, long));
            let s = k.put_in(bare);
            let w = Walks::of(&s);
            for (x, y) in (0..25).map(|i| (f64::from(i % 5) - 2.0, f64::from(i / 5) - 2.0)) {
                w.stands("Low", &k.over([x * wide * 0.23, y * long * 0.23], STANDS_FT));
            }
            let mut kept = 0;
            for (x, y) in (0..121).map(|i| (f64::from(i % 11) * 4.1 - 20.4, f64::from(i / 11) * 4.1 - 20.6)) {
                if x > ask_to || x.abs() < wide / 2.0 + 0.3 && y.abs() < long / 2.0 + 0.3 {
                    continue;
                }
                for h in [0.4, 2.3, 4.9] {
                    let p = k.over([x, y], h);
                    if there(bare, &p, "Cupola") {
                        kept += 1;
                        assert!(there(&s, &p, "Cupola") && !there(&s, &p, "Low"), "the room lost the place beside it at {p:.2?}, {h} ft over its floor");
                    }
                }
            }
            assert!(kept > 10, "only {kept} places beside it were asked");
            // Up, and off over each side where the room goes on, clear of the room's own foot there, which would put one up; and back.
            let up = |p: &Vec3, ft: f64| add(p, &crate::vec3::scale(&[frame[2], frame[6], frame[10]], ft));
            for (i, t) in k.sides(&[0.3, 0.6]) {
                let [on, off] = k.at_side(i, t);
                let (over, off) = (up(&on, 2.2 + under), up(&off, 2.2 + under));
                if there(bare, &up(&off, -STANDS_FT), "Cupola") {
                    w.goes(&on, &over);
                    w.goes(&over, &off);
                    w.floats("Cupola", &off);
                    w.goes(&off, &over);
                    w.goes(&over, &on);
                    w.stands("Low", &on);
                }
            }
            assert!(!problems(&s).iter().any(|id| id == "rooms-overlap" || id == "platform-outside"), "{:?}", problems(&s));
        }
    }
}

/// With no more than a corner in its room it has its gravity there, and the rest of the room none of it.
#[test]
fn with_a_corner_in_its_room_it_leaves_the_room_alone() {
    let s = Deck::new("Deck", "Hall", at([31.5, 31.5, 15.2]), rect(8.0, 8.0)).put_in(&hall());
    let w = Walks::of(&s);
    for p in [[0.4, 0.3, 16.5], [-25.0, 20.0, 18.0], [20.0, 26.0, 16.0], [26.0, 20.0, 16.0]] {
        w.floats("Hall", &p);
    }
}

/// One that touches no wall of its room is a hollow in the room's space, and stays one when that is divided: by a second area of gravity or of light, or between the patches of a down that turns.
#[test]
fn free_in_a_room_that_is_divided() {
    const HERE: &str = r#"{"mode":"none","down":{"kind":"flat","dir":[0,0,-1]},"middle":"nobody","pieces":null}"#;
    let k = deck();
    let pieces = [super::rooms::rect("p1", [-30.0, -30.0, 30.0, 30.0], 0.0, 40.0), super::rooms::rect("p2", [30.0, -30.0, 50.0, 30.0], 0.0, 40.0)];
    let long = also(&aboard(&[super::rooms::room("Hall", &format!("{:?}", at([0.0; 3])), &pieces)]), &format!(r#"{{"op":"setRoom","args":["$Hall",{{"gravity":[{HERE}]}}]}}"#));
    let gravity = format!(r#"{{"op":"setRoom","args":["$Hall",{{"gravity":[{HERE},{{"mode":"on","down":{{"kind":"floor"}},"middle":"nobody","pieces":["p2"]}}]}}]}}"#);
    let light = r#"{"op":"setRoom","args":["$Hall",{"light":[{"group":"Hall","light":"Bright","sunlit":false,"pieces":null},{"group":"Hall 2","light":"Dim","sunlit":false,"pieces":["p2"]}]}]}"#;
    let side = also(&hall(), &made("box", "Side", [20.0, 60.0, 40.0], &at([40.0, 0.0, 0.0])));
    for (what, s) in [
        ("an area with gravity", also(&k.put_in(&long), &gravity)),
        ("put into a room that has one", k.put_in(&also(&long, &gravity))),
        ("an area of light", also(&k.put_in(&long), light)),
        ("joined with a room that has gravity", also(&k.put_in(&side), r#"{"op":"mergeRooms","args":[["$Hall","$Side"]]}"#)),
    ] {
        println!("{what}");
        assert!(room(&s, "Hall").parts.iter().filter(|p| p.job == OwnedJob::Walked).count() > 1, "{what}: the hall isn't divided");
        assert_eq!(problems(&s).into_iter().filter(|id| id == "rooms-overlap").count(), 0, "{what}");
        is_a_platform(&s, &k, &[0.5]);
    }
    // Smaller than one patch of a room whose floor goes all round.
    let round = r#"[{"mode":"on","down":{"kind":"line","at":[0,0,30],"along":[0,1,0],"to":"out"},"middle":"weightless","pieces":null}]"#;
    let drum = aboard(&[floating("box", "Drum", [60.0; 3]).replace(FLOATS, round)]);
    let s = Deck::new("Shelf", "Drum", at([-3.5, 0.0, 3.0]), rect(3.0, 6.0)).put_in(&drum);
    for p in [[-3.5, 0.0, 4.0], [-4.6, 2.5, 6.5], [-2.4, -2.5, 3.5]] {
        assert_eq!(holding(&s, &p), ["Shelf"], "over it at {p:?}");
    }
    assert_eq!(problems(&s).into_iter().filter(|id| id == "rooms-overlap").count(), 0);
}

// ------------------------------------------------------------------ moved, deleted, undone

#[test]
fn moved_with_its_room() {
    let k = deck();
    let s = k.put_in(&hall());
    let by = [9.3, -6.1, 4.2];
    let moved = also(&s, &moves("Hall", by));
    let now = k.now(&moved);
    assert!(distance(&now.over([0.0; 2], 0.0), &add(&k.over([0.0; 2], 0.0), &by)) < 1e-9);
    is_a_platform(&moved, &now, &[0.5]);
    // Moved by itself in its room, its old place is the room's again.
    let aside = also(&s, &moves("Deck", [-15.0, 9.0, 7.0]));
    is_a_platform(&aside, &k.now(&aside), &[0.5]);
    Walks::of(&aside).floats("Hall", &k.over([5.1, -3.2], 1.0));
    assert_eq!(there_and_back(&s).unwrap(), Vec::<String>::new());
}

/// A crate on a platform goes with it, and one on the floor under it, or on a platform under it, stays.
#[test]
fn what_stands_on_it_goes_along() {
    let low = Deck::new("Low", "Hall", at([0.0, 0.0, 8.2]), rect(26.0, 24.0));
    let high = Deck::new("High", "Hall", at([0.0, 0.0, 22.4]), rect(12.0, 10.0));
    let s = high.put_in(&low.put_in(&hall()));
    let thing = |s: &State, z: f64, tall: f64| with(s, &format!(r#"{{"op":"addPartOfType","args":["Mesh",{{"faces":{{"shapes":[{{"shape":"box","args":[[-1,-1,{z:?}],[1,1,{:?}]]}}]}}}}]}}"#, z + tall));
    let (s, on_floor) = thing(&s, 0.0, 3.0);
    // Taller than the gravity it stands in.
    let (s, on_low) = thing(&s, 8.2, 6.0);
    let (s, on_high) = thing(&s, 22.4, 3.0);
    let all = [on_floor, on_low, on_high];
    for (name, goes) in [("Low", [false, true, false]), ("High", [false, false, true])] {
        let moved = also(&s, &moves(name, [2.0, 3.0, 0.7]));
        let went = all.map(|id| {
            let [a, b] = [&s, &moved].map(|s| part_bounds(s.design().parts.held(id).unwrap()).unwrap().min);
            distance(&add(&a, &[2.0, 3.0, 0.7]), &b) < 1e-6
        });
        assert_eq!(went, goes, "{name} moved");
    }
}

#[test]
fn deleted_and_the_room_is_as_it_was() {
    const GONE: &str = r#"{"op":"removeRoom","args":["$Deck"]}"#;
    for (bare, name, z) in [
        (hall(), "Hall", 15.2),
        (aboard(&[made("box", "Hall", [60.0, 60.0, 40.0], &at([0.0; 3]))]), "Hall", 15.2),
        (aboard(&[floating("ball", "Ball", [60.0; 3])]), "Ball", 28.2),
        (round_cupola(), "Cupola", -2.3),
        (box_cupola(), "Cupola", 1.7),
    ] {
        println!("in {name}");
        let k = Deck::new("Deck", name, at([0.3, -0.4, z]), rect(16.0, 12.0));
        let s = k.put_in(&bare);
        assert!(bytes(&s).unwrap() != bytes(&bare).unwrap());
        assert!(bytes_but_next(&also(&s, GONE)) == bytes_but_next(&bare), "{name} isn't as it was");
        // The later of two, and the other stays as it was.
        let two = Deck::new("Shelf", name, at([0.3, -0.4, z - 9.0]), rect(10.0, 8.0)).put_in(&s);
        assert!(bytes_but_next(&also(&two, &GONE.replace("Deck", "Shelf"))) == bytes_but_next(&s), "{name}: the first isn't as it was");
    }
}

/// The hull part of a room is gone, and people walk there by the parts that were left: a platform that is moved or deleted then isn't cut out of them anew, and the answer says so.
#[test]
fn a_walked_space_of_the_users_stays_and_that_is_said() {
    let shelf = Deck::new("Shelf", "Cupola", at([18.0, 10.0, -8.3]), rect(10.0, 8.0));
    let s = shelf.put_in(&Deck::new("Deck", "Cupola", at([0.3, -0.4, 1.7]), rect(16.0, 12.0)).put_in(&box_cupola()));
    const STAYED: &str = "Where people walk in Cupola is a part of your own, so it stayed as it was: ";
    let said = |s: &State, edit: &str| -> Vec<String> { says(s, edit).unwrap().1.into_iter().filter(|n| n.starts_with(STAYED)).collect() };
    const GONE: &str = r#"{"op":"removeRoom","args":["$Shelf"]}"#;
    // With its hull part the room is made anew each time.
    for edit in [moves("Deck", [2.0, 1.0, 0.0]), GONE.to_owned()] {
        assert!(said(&s, &edit).is_empty(), "{edit}");
    }
    let left = stepped(&s, r#"{"op":"deletePart","args":[1]}"#);
    let moved = said(&left, &moves("Deck", [2.0, 1.0, 0.0]));
    assert!(moved.len() == 1 && moved[0].contains("nobody can be where Deck was, and Deck isn't cut out of it where it is now"), "{moved:?}");
    let gone = said(&left, GONE);
    assert!(gone.len() == 1 && gone[0].contains("nobody can be where Shelf was. "), "{gone:?}");
    for edit in [moves("Cupola", [5.0, 0.0, 0.0]), r#"{"op":"setRoom","args":["$Deck",{"name":"Bridge"}]}"#.to_owned()] {
        assert!(said(&left, &edit).is_empty(), "{edit}");
    }
}

/// A slab that somebody changed by hand fits its room until the platform takes another shape.
#[test]
fn a_slab_changed_by_hand_fits_until_the_platform_is_changed() {
    let whole = also(&hall(), &deck().edit(r#","whole":true"#));
    // A Whole Floor takes its shape from its room.
    for (what, s, other) in [("in the open", deck().put_in(&hall()), r#"["$Deck","p1.1",-3]"#), ("wall to wall", whole, r#"["$Hall","p1.1",-5]"#)] {
        let outgrown = |s: &State| problems(s).iter().any(|id| id == "room-outgrown");
        let changed = also(&s, &format!(r#"{{"op":"transformParts","args":[[{}],{:?}]}}"#, slab_of(&s, "Deck").id, at([0.0, 0.0, 0.2])));
        assert!(!outgrown(&s) && !outgrown(&changed), "{what}: nothing took another shape");
        let narrower = also(&changed, &format!(r#"{{"op":"resizeRoom","args":{other}}}"#));
        assert!(outgrown(&narrower), "{what}: the slab stayed as it was");
    }
}

/// People walk on all of a platform. Asked for another walkable space, or for none, it says so, where it would have gone on as before.
#[test]
fn a_platform_has_no_walkable_space_of_its_own() {
    let s = deck().put_in(&hall());
    let piece = |x: f64, y: f64| format!(r#"{{"kind":"pieces","pieces":[{}]}}"#, super::rooms::rect("p1", [-x, -y, x, y], 0.0, 8.0));
    let shape = |walked: &str| format!(r#"{{"op":"reshapeRoom","args":["$Deck",{{"seen":{},"walked":{walked}}}]}}"#, piece(8.0, 6.0));
    for walked in ["null", &piece(3.0, 3.0)] {
        let why = says(&s, &shape(walked)).err().unwrap_or_else(|| panic!("{walked} was taken"));
        assert!(why.contains("walk on all of a platform"), "{why}");
    }
    let same = also(&s, &shape(&piece(8.0, 6.0)));
    is_a_platform(&same, &deck(), &[0.5]);
}

#[test]
fn a_room_that_is_deleted_takes_its_platforms_along() {
    let s = Deck::new("Shelf", "Hall", at([0.3, -0.4, 27.2]), rect(10.0, 8.0)).put_in(&deck().put_in(&hall()));
    let gone = also(&s, r#"{"op":"removeRoom","args":["$Hall"]}"#);
    assert_eq!(rooms(&gone).rooms.len(), 0);
    assert_eq!(gone.design().parts.iter().filter(|p| p.ty == ROOM_VOID).count(), 0);
    assert_eq!(gone.design().parts.len(), aboard(&[]).design().parts.len(), "the hull alone is left");
}

#[test]
fn one_step_of_undo() {
    let (bare, k) = (hall(), deck());
    let s = k.put_in(&bare);
    for (from, edit) in [
        (&bare, k.edit("")),
        (&bare, k.edit(r#","whole":true"#)),
        (&s, moves("Deck", [4.0, -3.0, 5.0])),
        (&s, moves("Hall", [4.0, -3.0, 5.0])),
        (&s, r#"{"op":"setRoom","args":["$Deck",{"gravityHeight":"full"}]}"#.to_owned()),
        (&s, r#"{"op":"resizeRoom","args":["$Deck","p1.1",3]}"#.to_owned()),
        (&s, r#"{"op":"removeRoom","args":["$Deck"]}"#.to_owned()),
        (&s, r#"{"op":"removeRoom","args":["$Hall"]}"#.to_owned()),
    ] {
        let mut d = doc(from);
        let was = bytes(d.state()).unwrap();
        step(&mut d, &edit);
        let now = bytes(d.state()).unwrap();
        assert!(now != was, "{edit}");
        assert!(d.undo().is_some() && bytes(d.state()).unwrap() == was, "{edit}: undone, the ship isn't what it was");
        assert!(d.undo().is_none(), "{edit}: it was more than one step");
        assert!(d.redo().is_some() && bytes(d.state()).unwrap() == now, "{edit}: done again, it isn't the same");
    }
}

// ------------------------------------------------------------------ joined, and at the hull

/// The mouth of a hallway pulled into the room: from the hallway one walks onto the platform, with weight all the way.
#[test]
fn a_hallway_opens_onto_it() {
    let way = r#"{"op":"addCorridor","args":[{"run":{"start":[30,0,15.2],"legs":[{"id":"l1","to":[70,0,15.2]}],"closed":false,"width":8,"height":9},"name":"Way"}]}"#;
    let bare = also(&hall(), way);
    assert_eq!(links(&bare).len(), 1);
    let k = Deck::new("Deck", "Hall", at([24.0, 0.0, 15.2]), rect(12.0, 8.0));
    let s = also(&bare, &k.edit(r##","joint":"#0""##));
    let l = &links(&s)[0];
    let ends: Vec<Text> = l.ends.iter().filter_map(|e| if let LinkEnd::Room { room, .. } = e { Some(room.clone()) } else { None }).collect();
    // The hallway leads into the hall as well: one steps off the platform there.
    assert_eq!((problems(&bare), problems(&s)), (vec![], vec![]));
    assert!(l.gap.is_none() && ends.contains(&key(&s, "Deck")) && ends.contains(&key(&s, "Way")) && !ends.contains(&key(&s, "Hall")), "{ends:?}, {:?}", l.gap);
    let w = Walks::of(&s);
    for y in [-1.7, 0.3, 1.4] {
        let (inside, on) = ([48.3, y, 15.2 + STANDS_FT], k.over([-2.1, y], STANDS_FT));
        w.goes(&inside, &on);
        w.goes(&on, &inside);
        w.weighs_from(&inside, &on);
        w.stands("Way", &inside);
        w.stands("Deck", &on);
    }
    lets_off_and_back(&w, &k, &[(3, 0.3), (3, 0.7), (0, 0.3), (2, 0.7)]);
}

/// What opens onto a platform is in the wall of its room. Once the platform is gone, or where a hallway can't follow it, one comes out of it into the room as before, and the hallway stays as it is; once it is back,
/// one walks onto it.
#[test]
fn a_mouth_is_the_rooms_again_when_its_platform_goes() {
    let way = r#"{"op":"addCorridor","args":[{"run":{"start":[30,0,15.2],"legs":[{"id":"l1","to":[70,0,15.2]}],"closed":false,"width":8,"height":9},"name":"Way"}]}"#;
    for (room_there, name) in [(floating("box", "Hall", [60.0, 60.0, 40.0]), "Hall"), (floating("round", "Drum", [60.0, 60.0, 30.0]), "Drum")] {
        println!("in {name}");
        let bare = aboard(&[room_there, way.to_owned()]);
        let on = |s: &State| -> (Vec<String>, bool) {
            let l = &links(s)[0];
            let mut names: Vec<String> = l.ends.iter().filter_map(|x| if let LinkEnd::Room { room, .. } = x { Some(rooms(s).rooms.get(room)?.name.to_string()) } else { None }).collect();
            names.sort();
            (names, l.gap.is_none() && links(s).len() == 1)
        };
        let joined = |other: &str| { let mut l = vec![other.to_owned(), "Way".to_owned()]; l.sort(); (l, true) };
        assert_eq!(on(&bare), joined(name));
        // What one sees of a room, and of the way between.
        let looks = |s: &State, name: &str| -> Vec<Vec3> {
            let of_link: Vec<_> = links(s)[0].parts.iter().filter(|p| p.job == OwnedJob::Lining).filter_map(|p| p.part).collect();
            let ids = room(s, name).parts.iter().filter(|p| p.job == OwnedJob::Surfaces).filter_map(|p| p.part).chain(of_link).collect::<Vec<_>>();
            ids.into_iter().filter_map(|id| s.design().parts.held(id)).flat_map(|p| p.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect::<Vec<_>>()).collect()
        };
        let same = |a: &[Vec3], b: &[Vec3]| a.len() == b.len() && a.iter().zip(b).all(|(p, q)| distance(p, q) < 1e-6);
        let k = Deck::new("Deck", name, at([24.0, 0.0, 15.2]), rect(12.0, 8.0));
        let s = also(&bare, &k.edit(r##","joint":"#0""##));
        assert_eq!(on(&s), joined("Deck"));
        assert!(same(&looks(&s, name), &looks(&bare, name)), "the wall is open there as before");
        let away = [-9.0, 3.0, 2.0];
        for edit in [r#"{"op":"removeRoom","args":["$Deck"]}"#.to_owned(), moves("Deck", away)] {
            let mut d = doc(&s);
            step(&mut d, &edit);
            let now = d.state().clone();
            assert_eq!(on(&now), joined(name), "{edit}");
            assert_eq!(room(&now, "Way").seen, room(&s, "Way").seen, "{edit}: the hallway stays as it is");
            assert!(same(&looks(&now, name), &looks(&bare, name)), "{edit}");
            let w = Walks::of(&now);
            for y in [-1.7, 0.3, 1.4] {
                let (inside, off) = ([48.3, y, 15.2 + STANDS_FT], [26.3, y, 15.2 + STANDS_FT]);
                w.goes(&inside, &off);
                w.floats(name, &off);
                w.goes(&off, &inside);
            }
            assert!(d.undo().is_some() && d.undo().is_none() && bytes(d.state()).unwrap() == bytes(&s).unwrap(), "{edit}: one step back");
        }
        let back = also(&also(&s, &moves("Deck", away)), &moves("Deck", away.map(|x| -x)));
        assert_eq!(on(&back), joined("Deck"));
        // The wall itself moved out takes the mouth along, platform or not.
        if name == "Hall" {
            let wider = also(&s, r#"{"op":"resizeRoom","args":["$Hall","p1.1",5]}"#);
            assert_eq!(on(&wider), joined("Hall"));
            assert!((links_x(&wider) - 35.0).abs() < 1e-6, "{}", links_x(&wider));
        }
        // Where the wall is gone as well there is nothing to be joined to.
        let none = also(&s, &format!(r#"{{"op":"removeRoom","args":["${name}"]}}"#));
        assert!(links(&none)[0].gap.is_some());
    }
}

/// A room, its platforms with a stair between them, and the hallway onto one of them go in any order, the platforms with their room; each is one step back.
#[test]
fn they_go_in_any_order() {
    let way = r#"{"op":"addCorridor","args":[{"run":{"start":[30,0,15.2],"legs":[{"id":"l1","to":[70,0,15.2]}],"closed":false,"width":8,"height":9},"name":"Way"}]}"#;
    let bare = aboard(&[floating("box", "Hall", [60.0, 60.0, 40.0]), way.to_owned()]);
    let low = also(&bare, &Deck::new("Low", "Hall", at([24.0, 0.0, 15.2]), rect(12.0, 8.0)).edit(r##","joint":"#0""##));
    let high = Deck::new("High", "Hall", at([4.0, 0.0, 20.2]), rect(12.0, 8.0)).put_in(&low);
    let s = also(&high, r#"{"op":"addSteps","args":[{"kind":"stairs","from":{"room":"$Low","at":[18,0,15.2]},"to":{"room":"$High","at":[10,0,20.2]},"width":4}]}"#);
    assert_eq!((links(&s).len(), super::kit::gaps(&s)), (2, vec![None, None]));
    let names = ["Way", "Hall", "Low", "High"];
    for order in (0..256_usize).map(|n| [n & 3, n >> 2 & 3, n >> 4 & 3, n >> 6]).filter(|o| (0..4).all(|k| o.contains(&k))) {
        let mut d = doc(&s);
        for name in order.map(|k| names[k]) {
            // A platform went with its room.
            if !rooms(d.state()).rooms.values().any(|r| r.name == *name) {
                continue;
            }
            let was = bytes(d.state()).unwrap();
            step(&mut d, &format!(r#"{{"op":"removeRoom","args":["${name}"]}}"#));
            assert!(d.undo().is_some() && bytes(d.state()).unwrap() == was, "{order:?}, {name}: undone, the ship isn't what it was");
            assert!(d.redo().is_some());
        }
        let left = rooms(d.state());
        assert!(left.rooms.is_empty() && left.links.is_empty(), "{order:?}: {:?}", left.links.iter().map(|x| x.0.clone()).collect::<Vec<_>>());
    }
    // With the stair's other end gone first, the stair goes with the platform, and one still comes out of the hallway into the hall.
    let gone = ["High", "Low"].iter().fold(s.clone(), |s, name| also(&s, &format!(r#"{{"op":"removeRoom","args":["${name}"]}}"#)));
    let ends: Vec<Text> = links(&gone)[0].ends.iter().filter_map(|e| if let LinkEnd::Room { room, .. } = e { Some(room.clone()) } else { None }).collect();
    assert!(links(&gone).len() == 1 && super::kit::gaps(&gone) == [None] && ends.contains(&key(&gone, "Hall")) && ends.contains(&key(&gone, "Way")), "{ends:?}, {:?}", super::kit::gaps(&gone));
}

/// Where the only joint of a ship is along x.
fn links_x(s: &State) -> f64 {
    super::kit::ends(s, &links(s)[0])[0][3]
}

/// Nobody is told that something is near the hull: what an edit says, and what the checks say after it, is the same in the middle of the hull and right against it.
#[test]
fn a_room_against_the_hull_is_made_and_nothing_said() {
    let same = |what: &str, s: &State, there: &str, near: &str| {
        let [(a, said), (b, said_near)] = [there, near].map(|e| says(s, e).unwrap_or_else(|why| panic!("{what}: {why}")));
        assert_eq!(said_near, said, "{what}");
        assert_eq!(problems(&b), problems(&a), "{what}");
        b
    };
    // A drawn room, its wall a hand's breadth from the skin and on it.
    let empty = aboard(&[]);
    for x in [79.7, 80.0] {
        same("a drawn room", &empty, &made("box", "Cabin", [20.0, 20.0, 10.0], &at([0.0; 3])), &made("box", "Cabin", [20.0, 20.0, 10.0], &at([x, 0.0, 0.0])));
    }
    // All of a hull part, with people right up to the skin.
    let bare = also(&empty_ship().unwrap(), &hull("[-40,-30,-20]", "[40,30,25]"));
    let near = same("a hull part", &bare, CUPOLA, &CUPOLA.replace(r#""inside":1"#, r#""inside":1,"insetFt":0"#));
    assert_eq!(holding(&near, &[39.9, 3.0, 2.0]), ["Cupola"]);
    // A platform whose side lies on the skin, and one that goes through it.
    for s in [box_cupola(), near] {
        for x in [32.0, 34.0] {
            let k = |x: f64| Deck::new("Deck", "Cupola", at([x, 0.4, 1.7]), rect(16.0, 12.0)).edit("");
            same("a platform", &s, &k(0.0), &k(x));
        }
    }
}

#[test]
fn the_distance_changes_and_comes_back() {
    // One platform free, and one that goes to the wall.
    let k = Deck { on: [29.3, 0.3], ..Deck::new("Shelf", "Cupola", at([0.0, 0.0, 1.7]), vec![[26.0, -6.0], [44.0, -6.0], [44.0, 6.0], [26.0, 6.0]]) };
    let s = k.put_in(&Deck::new("Deck", "Cupola", at([0.3, -0.4, 1.7]), rect(16.0, 12.0)).put_in(&box_cupola()));
    let set = |s: &State, ft: f64| says(s, &format!(r#"{{"op":"setRoom","args":["$Cupola",{{"insetFt":{ft:?}}}]}}"#));
    let farther = set(&s, 4.0).unwrap().0;
    for (s, ft) in [(&s, HULL_INSET_FT), (&farther, 4.0)] {
        let w = Walks::of(s);
        // Floating, and on the platform.
        for (from, to) in [([10.3, 20.2, -8.1], [50.0, 20.2, -8.1]), (k.over(k.on, STANDS_FT), k.over([50.0, 0.3], STANDS_FT))] {
            for went in w.stopped(&from, &to) {
                assert!((40.0 - ft - from[0] - went).abs() < 0.3, "{ft} ft from the hull, and one gets to {:.2}", from[0] + went);
            }
        }
    }
    let back = set(&farther, HULL_INSET_FT).unwrap().0;
    assert!(bytes(&back).unwrap() == bytes(&s).unwrap(), "the first distance again, and all is as it was");
    // More than there is room for is refused, and so is less than none.
    assert!(set(&s, 24.0).is_err() && set(&s, -1.0).is_err());
}

// ------------------------------------------------------------------ what the check says of it

/// The parts named by the notes of a room void in no Room part that are left once the record has had its say.
fn left_without_room(s: &State) -> Vec<PartId> {
    let all = collision_diagnostics(s.design()).unwrap();
    let left = unanswered(s.design(), s.companion(), all).unwrap();
    left.into_iter().filter(|p| p.id == "void-without-room").flat_map(|p| p.parts).collect()
}

/// A platform in its room's light belongs to its room, as the game counts it, so nothing says that its space is in no room. With a light of its own it has a Room part of its own, with its space over
/// that and not inside it: the designer's note says so, and the record answers it. One made by hand is told as before.
#[test]
fn a_platforms_space_is_no_void_left_outside_a_room() {
    let s = Deck::new("Deck", "Cupola", at([0.3, -0.4, 1.7]), rect(16.0, 12.0)).put_in(&box_cupola());
    let own = lit(&s, "Deck", "Dim");
    for (s, noted) in [(&s, false), (&own, true)] {
        assert_eq!(collision_diagnostics(s.design()).unwrap().iter().any(|p| p.id == "void-without-room"), noted, "the designer's own note, before the record answers it");
        assert_eq!(left_without_room(s), Vec::<PartId>::new());
    }
    let by_hand = also(&s, r#"{"op":"addPartOfType","args":["RoomVoid",{"faces":{"shapes":[{"shape":"box","args":[[20,10,10],[28,16,18]]}]}}]}"#);
    assert_eq!(left_without_room(&by_hand).len(), 1);
}

/// A room with a light of its own.
fn lit_alone(s: &State, name: &str) -> State {
    also(s, &format!(r#"{{"op":"setRoom","args":["${name}",{{"light":[{{"group":"{name} light","light":"Dim","sunlit":false,"pieces":null}}]}}]}}"#))
}

/// Side by side at one height two platforms go a hair into each other, so that one walks from one to the other: that is no place they share. One that reaches well into the other is told.
#[test]
fn two_side_by_side_share_no_place() {
    let two = |apart: f64| {
        let k = |name, x| Deck::new(name, "Cupola", at([x, 0.0, 1.7]), rect(12.0, 10.0));
        // With a light of its own, so that it matters which of the two somebody is in.
        lit_alone(&k("Port", -6.0 - apart / 2.0).put_in(&k("Starboard", 6.0 + apart / 2.0).put_in(&box_cupola())), "Port")
    };
    assert_eq!(problems(&two(0.0)), ["room-no-way-in"]);
    let hull = two(3.0);
    assert_eq!(problems(&hull), ["room-no-way-in"]);
    // They keep their size in a hull made smaller.
    let small = stepped(&hull, r#"{"op":"transformParts","args":[[1],[0.5,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]]}"#);
    assert_eq!(problems(&small), ["room-no-way-in", "rooms-overlap"]);
}

/// A room from a hull part draws no walls. The slab of a platform that hangs in its middle isn't them, and nobody is told that the room comes through it.
#[test]
fn a_slab_is_not_the_walls_of_the_room_round_it() {
    let bare = box_cupola();
    let past = |found: Vec<Problem>| found.into_iter().filter(|p| p.id == "void-past-wall").count();
    let mut raw = 0;
    for i in 0..24 {
        let s = Deck::new("Deck", "Cupola", at([0.3, -0.4, -1.0 + f64::from(i) * 0.3]), rect(16.0, 12.0)).put_in(&bare);
        for s in [lit_alone(&s, "Deck"), s] {
            let all = collision_diagnostics(s.design()).unwrap();
            raw += past(all.clone());
            assert_eq!(past(unanswered(s.design(), s.companion(), all).unwrap()), 0);
        }
    }
    assert!(raw > 0, "the slab was never taken for the room's walls");
    // A drawn room's own walls are asked about as before.
    let hall = aboard(&[made("box", "Cabin", [20.0, 20.0, 10.0], &at([0.0; 3]))]);
    let void = room(&hall, "Cabin").parts.iter().find(|p| p.job == OwnedJob::Walked).unwrap().part.unwrap();
    let out = also(&hall, &format!(r#"{{"op":"transformParts","args":[[{}],{:?}]}}"#, void.0, at([4.0, 0.0, 0.0])));
    let all = collision_diagnostics(out.design()).unwrap();
    assert_eq!(past(unanswered(out.design(), out.companion(), all).unwrap()), 1);
}

/// What the checks of crew paths say of some rooms: a line for each finding, by its walked parts.
fn of_crew(found: Vec<Problem>) -> Vec<(String, Vec<PartId>)> {
    let ids = ["room-uncovered", "room-node-dead-end", "network-split", "room-no-crossing"];
    found.into_iter().filter(|p| ids.contains(&p.id.as_str())).map(|p| (p.id, p.parts)).collect()
}

/// A hallway brings a path of its own. That alone says nothing of rooms crew have no place in; and where people float, crew walk nowhere, whatever is laid.
#[test]
fn crew_paths_are_missed_where_crew_go() {
    let way = r#"{"op":"addCorridor","args":[{"run":{"start":[30,0,15.2],"legs":[{"id":"l1","to":[70,0,15.2]}],"closed":false,"width":8,"height":9},"name":"Way"}]}"#;
    let s = Deck::new("Deck", "Hall", at([24.0, 0.0, 15.2]), rect(12.0, 8.0)).put_in(&also(&hall(), way));
    let s = Deck::new("Far", "Hall", at([-20.0, -20.0, 3.2]), rect(10.0, 10.0)).put_in(&s);
    let voids = |s: &State, name: &str| -> Vec<PartId> { room(s, name).parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| p.part).collect() };
    let both = |s: &State| {
        let all = pathing_diagnostics(s.design()).unwrap();
        (of_crew(all.clone()), of_crew(unanswered(s.design(), s.companion(), all).unwrap()))
    };
    let (raw, told) = both(&s);
    assert!(raw.iter().any(|x| voids(&s, "Hall").iter().any(|v| x.1.contains(v))), "{raw:?}");
    assert_eq!(told, vec![]);
    // Stairs bring a space and a path of their own too.
    let up = Deck::new("Up", "Hall", at([-20.0, 0.0, 8.2]), rect(10.0, 10.0)).put_in(&s);
    let stairs = also(&up, r#"{"op":"addSteps","args":[{"kind":"stairs","from":{"room":"$Far","at":[-20,-15.1,3.2]},"to":{"room":"$Up","at":[-20,-4.9,8.2]},"width":4}]}"#);
    let (raw, told) = both(&stairs);
    assert!(!raw.is_empty());
    assert_eq!(told, vec![]);
    // With a place for one of them on the far platform it is told of that one.
    let berth = also(&s, r#"{"op":"addUse","args":["$Far",{"kind":"berth","type":"BerthCrew","place":{"at":[-20,-20,4.2],"facing":[0,1,0],"posture":"Sit"}}]}"#);
    let (raw, told) = both(&berth);
    let of = |s: &State, name: &str, l: &[(String, Vec<PartId>)]| -> Vec<(String, Vec<PartId>)> { l.iter().filter(|x| x.0.starts_with("room-") && voids(s, name).iter().any(|v| x.1.contains(v))).cloned().collect() };
    assert!(!told.is_empty() && told == of(&berth, "Far", &raw), "{told:?} of {raw:?}");
    // With a path that somebody laid it is told of every room but the one people float in.
    let laid = [made("box", "Cabin", [20.0, 20.0, 10.0], &at([60.0, 0.0, 0.0])), made("box", "Store", [20.0, 20.0, 10.0], &at([-60.0, 0.0, 0.0])), r#"{"op":"addPartOfType","args":["PathWalk",{"from":[56,0,1.64],"to":[64,0,1.64]}]}"#.to_owned()].iter().fold(hall(), |s, e| also(&s, e));
    let (raw, told) = both(&laid);
    assert_eq!((of(&laid, "Hall", &raw).len(), of(&laid, "Store", &raw).len()), (1, 1), "{raw:?}");
    assert_eq!(told, of(&laid, "Store", &raw));
}

/// The game counts rooms by the group names of room voids (auscreport.cpp:1128-1134, 1659-1660): a ship of one room with platforms has one room, and isn't told that it has no doors. With a light of its own a
/// platform is a second room to it, as a light area is.
#[test]
fn the_game_counts_a_platform_to_its_room() {
    let no_doors = |s: &State| {
        let report = build_ship_report(s.design(), &Default::default()).unwrap().unwrap();
        check_ship_parts(s.design(), &report, true, &PartCheckOptions { encoded: None }).unwrap().problems.iter().any(|p| p.id == "no-doors")
    };
    let s = Deck::new("Deck", "Cupola", at([0.3, -0.4, 1.7]), rect(16.0, 12.0)).put_in(&box_cupola());
    assert!(!no_doors(&s) && no_doors(&lit(&s, "Deck", "Dim")));
}

// ------------------------------------------------------------------ out of its room, or in another's place

/// The walked parts of a room, by their corners.
fn spaces(s: &State, name: &str) -> Vec<Vec<Vec3>> {
    let r = room(s, name);
    r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| s.design().parts.held(p.part?)).flat_map(|p| p.meshes().map(|m| m.shape.pos.view().iter().copied().collect()).collect::<Vec<_>>()).collect()
}

/// A platform somewhere outside its room has nothing to do in it: no gravity, no slab, and people float through the room as if it weren't there. That is said once. Moved into the room it is a platform.
#[test]
fn outside_its_room_it_does_nothing() {
    let outside = "is outside its room, so nobody can stand on it. Move it into the room.";
    for (bare, name, from, by, middle) in [
        (hall(), "Hall", [20.3, -0.4, 15.2], [25.0, 0.0, 0.0], 15.2),
        (round_cupola(), "Cupola", [29.3, -0.4, -2.3], [21.0, 0.0, 0.0], -2.3),
        // Beside the foot of a wall that leans outward: the room is over it, but not where one would stand.
        (round_cupola(), "Cupola", [12.3, -0.4, -30.3], [30.0, 0.0, 0.0], -30.3),
    ] {
        println!("in {name}, from {from:?}");
        let k = Deck::new("Deck", name, at(from), rect(8.0, 8.0));
        let s = k.put_in(&bare);
        let is_out = |what: &str, bare: &State, s: &State, notes: &[String]| {
            assert_eq!(notes.iter().filter(|n| n.contains(outside)).count(), 1, "{what}: {notes:?}");
            assert_eq!(room(s, "Deck").parts.iter().filter(|p| p.part.is_some()).count(), 0, "{what}");
            assert!(spaces(s, name) == spaces(bare, name), "{what}: the room isn't as it was without it");
            Walks::of(s).floats(name, &[0.4, 0.3, middle + 1.3]);
        };
        let (gone, notes) = says(&s, &moves("Deck", by)).unwrap();
        is_out("moved out", &bare, &gone, &notes);
        // Made there it would be of no use to anybody.
        let why = says(&bare, &Deck { frame: at(add(&from, &by)), ..k.clone() }.edit("")).err().expect("nobody could stand on it");
        assert!(why.contains(&format!("outside {name}")), "{why}");
        let back = also(&gone, &moves("Deck", by.map(|x| -x)));
        // To the rounding of a move there and back.
        for of in [name, "Deck"] {
            let (now, was) = (spaces(&back, of), spaces(&s, of));
            assert_eq!(now.iter().map(Vec::len).collect::<Vec<_>>(), was.iter().map(Vec::len).collect::<Vec<_>>(), "{of}");
            assert!(now.iter().flatten().zip(was.iter().flatten()).all(|(p, q)| distance(p, q) < 1e-9), "{of}");
        }
        is_a_platform(&back, &k, &[0.5]);
    }
    // The check says it once, and not that the room is broken.
    let gone = also(&Deck::new("Deck", "Hall", at([20.3, -0.4, 15.2]), rect(8.0, 8.0)).put_in(&hall()), &moves("Deck", [25.0, 0.0, 0.0]));
    assert_eq!(problems(&gone), ["platform-outside", "room-no-way-in"]);
    // The wall comes in past it.
    let pulled = r#"{"op":"resizeRoom","args":["$Hall","p1.1",-25]}"#;
    let s = Deck::new("Deck", "Hall", at([20.3, -0.4, 15.2]), rect(8.0, 8.0)).put_in(&hall());
    let (now, notes) = says(&s, pulled).unwrap();
    assert_eq!(notes.iter().filter(|n| n.contains(outside)).count(), 1, "{notes:?}");
    assert!(spaces(&now, "Hall") == spaces(&also(&hall(), pulled), "Hall"));
}

/// A hull part that can't be filled any more leaves its room the space it had, out of which the platforms are cut already: none of them is taken for one outside its room then.
#[test]
fn an_open_hull_part_takes_no_platform_away() {
    let s = also(&round_cupola(), &Deck::new("Ground", "Cupola", at([1.0, 0.6, -14.0]), rect(4.0, 4.0)).edit(r#","whole":true"#));
    let s = Deck::new("Deck", "Cupola", at([3.0, -2.0, 9.3]), rect(8.0, 8.0)).put_in(&s);
    let hull = s.design().parts.iter().find(|p| p.ty == HULL).unwrap().id;
    let (open, _) = says(&s, &format!(r#"{{"op":"deleteElements","args":[{hull},{{"faces":[200]}}]}}"#)).unwrap();
    let (now, notes) = says(&open, &moves("Deck", [1.0, 0.0, 0.0])).unwrap();
    assert!(!notes.iter().any(|n| n.contains("is outside its room")), "{notes:?}");
    let w = Walks::of(&now);
    w.stands("Ground", &[2.1, 0.9, -14.0 + STANDS_FT]);
    w.stands("Deck", &[4.4, -1.7, 9.3 + STANDS_FT]);
}

/// Drawn edge to edge, as snapping puts them, two platforms at one height are made, whichever is first, and one walks across with weight all the way. Of sides of unlike length, where they touch.
#[test]
fn two_edge_to_edge_are_one_floor() {
    let a = deck();
    for (x, y, wide, long, common) in [(16.0, 0.0, 16.0, 12.0, [-5.0, 0.3, 5.0]), (13.0, 5.0, 10.0, 12.0, [-0.6, 2.1, 5.2]), (13.0, 2.0, 10.0, 30.0, [-5.0, 0.7, 5.0]), (12.0, 1.0, 8.0, 4.0, [-0.6, 0.9, 2.6])] {
        let b = Deck::new("Shelf", "Hall", at([a.frame[3] + x, a.frame[7] + y, 15.2]), rect(wide, long));
        for order in [[&a, &b], [&b, &a]] {
            println!("{wide} by {long} at {x}, {y}, first {}", order[0].name);
            let s = order.iter().fold(hall(), |s, k| k.put_in(&s));
            let w = Walks::of(&s);
            for y in common {
                // Not so that a step ends in the very plane between them.
                let (on, over) = (a.over([5.3, y], STANDS_FT), a.over([10.83, y + 0.17], STANDS_FT));
                for (p, q) in [(on, over), (over, on)] {
                    w.goes(&p, &q);
                    w.weighs_from(&p, &q);
                }
                w.stands("Deck", &on);
                w.stands("Shelf", &over);
            }
            // The other sides are as those of any platform.
            lets_off_and_back(&w, &a, &a.sides(&[0.5]).into_iter().filter(|x| x.0 != 1).collect::<Vec<_>>());
            lets_off_and_back(&w, &b, &b.sides(&[0.5]).into_iter().filter(|x| x.0 != 3).collect::<Vec<_>>());
            // And where one goes on past the end of the other: off it and back there too, and up out of it over its very rim, where the later one's space lies a hair past its slab.
            for (k, side, other) in [(&a, 1, &b), (&b, 3, &a)] {
                for t in [0.04, 0.96] {
                    let rim = k.over([k.outline[side][0], k.outline[side][1] + (k.outline[(side + 1) % 4][1] - k.outline[side][1]) * t], STANDS_FT);
                    if (rim[1] - other.frame[7]).abs() < other.outline[2][1] + 0.3 {
                        continue;
                    }
                    lets_off_and_back(&w, k, &[(side, t)]);
                    let out = if side == 1 { 1.0 } else { -1.0 };
                    let (hair, up) = ([rim[0] + out * 0.03, rim[1], rim[2]], [rim[0] + out * 0.031, rim[1] + 0.02, rim[2] + 6.0]);
                    w.goes(&hair, &up);
                    w.floats("Hall", &up);
                    w.goes(&up, &hair);
                }
            }
            assert_eq!(sound(&s).unwrap(), Vec::<String>::new());
        }
    }
}

/// A hull made smaller can put platforms into each other. Then all that doesn't put them farther in can be done, so that they can be brought apart; what does is refused as ever.
#[test]
fn two_that_came_to_overlap_can_be_brought_apart() {
    let put = |s: &State, name: &'static str, x: f64| Deck::new(name, "Cupola", at([x, 0.3, 1.7]), rect(10.0, 10.0)).put_in(s);
    let s = put(&put(&put(&round_cupola(), "Left", -12.0), "Deck", 0.0), "Right", 12.0);
    let s = stepped(&s, r#"{"op":"transformParts","args":[[1],[0.7,0,0,0,0,0.7,0,0,0,0,0.7,0,0,0,0,1]]}"#);
    let near = room(&s, "Right").frame[3] - room(&s, "Deck").frame[3];
    assert!((near - 8.4).abs() < 0.1, "{near}");
    let set = |what: &str| format!(r#"{{"op":"setRoom","args":["$Deck",{{{what}}}]}}"#);
    let away = |name: &str, x: f64| moves(name, [x, 0.0, 0.0]);
    for edit in [
        set(r#""light":[{"group":"Cupola","light":"Dim","sunlit":false,"pieces":null}]"#),
        set(r#""gravityHeight":6"#),
        set(r#""surfaces":{"floor":"none","walls":"none","ceiling":"none"}"#),
        r#"{"op":"setRoomEdge","args":["$Deck","all",false]}"#.to_owned(),
        r#"{"op":"resizeRoom","args":["$Deck","p1.1",-1]}"#.to_owned(),
        away("Right", 1.0),
        away("Left", -0.5),
        moves("Deck", [0.0, 1.0, 0.0]),
        moves("Deck", [0.0, 0.0, 0.3]),
        away("Right", 6.0),
    ] {
        says(&s, &edit).unwrap_or_else(|why| panic!("{edit}: {why}"));
    }
    for edit in [away("Right", -1.0), away("Deck", 0.5), r#"{"op":"resizeRoom","args":["$Deck","p1.1",1]}"#.to_owned()] {
        let why = says(&s, &edit).err().unwrap_or_else(|| panic!("{edit} puts one farther into another"));
        assert!(why.contains("would share a place with"), "{why}");
    }
}

/// On a floor from wall to wall under the middle of a round hull, where the wall leans outward, one walks up to its foot and stays on the floor. One leaves it by a jump alone.
#[test]
fn nobody_leaves_a_whole_floor_by_its_leaning_wall() {
    let bare = round_cupola();
    for z in [-14.0, -29.0] {
        for more in ["", r#","gravityHeight":7.5"#, r#","gravityHeight":"full""#] {
            println!("{z} ft over the middle{more}");
            let k = Deck::new("Ground", "Cupola", at([1.0, 0.6, z]), rect(4.0, 4.0));
            let s = also(&bare, &k.edit(&format!(r#","whole":true{more}"#)));
            let w = Walks::of(&s);
            let (on, low, floats) = (k.over(k.on, STANDS_FT), k.over(k.on, 0.1), Walks::of(&bare));
            for i in 0..12 {
                let a = (f64::from(i) * 30.0 + 11.0).to_radians();
                let past = [60.0 * a.cos(), 60.0 * a.sin(), on[2]];
                let [least, most] = w.stopped_in(&on, &past, &[0.05, 0.125]);
                let to = |ft: f64| lerp(&on, &past, ft / distance(&on, &past));
                // As far as the room itself goes at the height of the floor: the foot of the wall.
                let foot = floats.stopped_in(&low, &[past[0], past[1], low[2]], &[0.05, 0.125])[0];
                assert!(foot - least < 0.3 && most - least < 0.5, "one stops {:.2} ft before the foot of the wall", foot - least);
                w.goes(&on, &to(least - 0.15));
                w.weighs_from(&on, &to(least - 0.15));
                w.stands("Ground", &to(least - 0.15));
            }
            if more.is_empty() {
                lets_out_above_and_lands(&w, &k);
            }
            stops_from_below(&w, &k);
        }
    }
}

/// A hall as another tool would have left it, kept track of: where people walk in it is a part of the user's.
pub(super) fn found_hall() -> State {
    let s = aboard(&[made("box", "Hall", [60.0, 60.0, 40.0], &at([0.0; 3]))]);
    let s = State::new(s.design().clone(), Arc::new(Companion::default()));
    let ids: Vec<String> = room_list(s.design(), s.companion()).unwrap()[0].parts.iter().map(ToString::to_string).collect();
    also(&s, &format!(r#"{{"op":"adoptRoom","args":[[{}]]}}"#, ids.join(",")))
}

/// A walked part of the user's is cut for a platform only with their yes. Then the platform is alone in its place, as in any room.
#[test]
fn a_walked_part_of_the_users_is_cut_when_they_said_so() {
    let (s, k) = (found_hall(), deck());
    let name = room(&s, "Hall").name.to_string();
    let why = says(&s, &k.edit("")).err().expect("their part would lie over the platform's");
    assert!(why.contains("Rebuild walkable space") && why.contains(&name), "{why}");
    let (now, notes) = says(&s, &k.edit(r#","walkedToo":true"#)).unwrap();
    assert!(notes.iter().any(|n| n.contains("Drydock made it again in the same shape")), "{notes:?}");
    for (x, y) in [(0.3, 0.2), (-6.9, 4.8), (7.2, -5.1)] {
        assert_eq!(holding(&now, &k.over([x, y], 1.3)), ["Deck"]);
    }
    let w = Walks::of(&now);
    for (i, t) in k.sides(&[0.5]) {
        let [on, off] = k.at_side(i, t);
        w.goes(&on, &off);
        w.goes(&off, &on);
        w.stands("Deck", &on);
    }
    // Where the room has another shape than their part, it is first to be made to fit.
    let drawn = also(&s, r#"{"op":"resizeRoom","args":["$Hall","ceiling",4]}"#);
    for more in ["", r#","walkedToo":true"#] {
        let why = says(&drawn, &k.edit(more)).err().expect("their part isn't the room's shape");
        assert!(why.contains("Fit Room to Walkable Space"), "{why}");
    }
    assert!(says(&also(&drawn, r#"{"op":"fitRoomToWalked","args":["$Hall"]}"#), &k.edit(r#","walkedToo":true"#)).is_ok());
}

/// A walked part that Drydock made and somebody changed is cut with their yes as well, while it has the room's shape. In another shape it would come out as another space than they agreed to, so it is refused,
/// with what there is for it on the room's card.
#[test]
fn a_walked_part_changed_by_hand_is_cut_in_the_same_shape_or_not_at_all() {
    let k = deck();
    let s = aboard(&[made("box", "Hall", [60.0, 60.0, 40.0], &at([0.0; 3]))]);
    let id = room(&s, "Hall").parts.iter().find(|p| p.job == OwnedJob::Walked).and_then(|p| p.part).unwrap();
    let yes = k.edit(r#","walkedToo":true"#);
    let is_cut = |s: &State| {
        assert_eq!(holding(s, &k.over([0.3, 0.2], 1.3)), ["Deck"]);
        assert_eq!(holding(s, &[28.3, 1.2, 5.1]), ["Hall"]);
    };
    // Only what the part says of itself is changed.
    let set = also(&s, &format!(r#"{{"op":"setPartSettings","args":[{id},{{"access":3}}]}}"#));
    let why = says(&set, &k.edit("")).err().expect("their part would lie over the platform's");
    assert!(why.contains("Rebuild walkable space in Preferences"), "{why}");
    let (now, notes) = says(&set, &yes).unwrap();
    assert!(notes.iter().any(|n| n.contains("Drydock made it again in the same shape")), "{notes:?}");
    is_cut(&now);
    let narrow = also(&s, &format!(r#"{{"op":"transformParts","args":[[{id}],[0.8,0,0,0,0,0.8,0,0,0,0,1,0,0,0,0,1]]}}"#));
    assert_eq!(holding(&narrow, &[28.3, 1.2, 5.1]), Vec::<String>::new());
    for edit in [&k.edit(""), &yes] {
        let why = says(&narrow, edit).err().expect("the room is wider than their part");
        assert!(why.contains("Refit to Room") && !why.contains("same shape"), "{why}");
    }
    is_cut(&also(&also(&narrow, r#"{"op":"refitWalked","args":["$Hall"]}"#), &k.edit("")));
}

/// On the floor of its room, where people weigh the same way already, a platform would change nothing and nobody would see it. Where people float, a floor with gravity is something.
#[test]
fn on_the_floor_of_its_room_it_is_refused() {
    let (own, floats, found) = (aboard(&[made("box", "Hall", [60.0, 60.0, 40.0], &at([0.0; 3]))]), hall(), found_hall());
    let on = |z: f64| Deck::new("Deck", "Hall", at([0.3, -0.4, z]), rect(16.0, 12.0));
    for (s, z, more) in [(&own, 0.0, ""), (&own, 0.04, ""), (&own, 0.0, r#","whole":true"#), (&found, 0.0, r#","walkedToo":true"#)] {
        let why = says(s, &on(z).edit(more)).err().unwrap_or_else(|| panic!("made at {z} {more}"));
        assert!(why.contains("on the floor of Hall itself") && why.contains("Raised Floor"), "{why}");
    }
    for (s, z) in [(&own, 3.2), (&floats, 0.0)] {
        assert!(says(s, &on(z).edit("")).is_ok(), "at {z}");
    }
}

/// The number of feet that a sentence has after these words.
pub(super) fn feet_after(text: &str, words: &str) -> f64 {
    let rest = text.split_once(words).unwrap_or_else(|| panic!("no \"{words}\" in: {text}")).1;
    rest.split_whitespace().next().unwrap().parse().unwrap_or_else(|_| panic!("no number after \"{words}\" in: {text}"))
}

/// Nearer to a hull's floor than anybody in a room where people float gets, it isn't made, and the answer says by how much it is too low. So much higher somebody stands on it.
#[test]
fn too_low_over_a_hulls_floor_it_is_refused_with_what_would_do() {
    for (bare, bottom) in [(box_cupola(), -20.0), (round_cupola(), -44.8)] {
        for (up, more) in [(0.3, ""), (0.9, ""), (0.3, r#","whole":true"#)] {
            let k = |z: f64| Deck { on: [0.2, 0.1], ..Deck::new("Low", "Cupola", at([0.0, 0.0, z]), rect(6.0, 6.0)) };
            let why = says(&bare, &k(bottom + up).edit(more)).err().unwrap_or_else(|| panic!("made {up} ft over {bottom} {more}"));
            assert!(why.contains("lower than people in Cupola get") && why.contains("from the hull"), "{why}");
            let higher = k(bottom + up + feet_after(&why, "at least "));
            let s = also(&bare, &higher.edit(more));
            Walks::of(&s).stands("Low", &higher.over(higher.on, STANDS_FT));
        }
    }
    // One that is there is moved all the same, and the answer says why nobody stands on it.
    let k = Deck::new("Low", "Cupola", at([0.0, 0.0, -10.0]), rect(6.0, 6.0));
    let (_, notes) = says(&k.put_in(&box_cupola()), &moves("Low", [0.0, 0.0, -9.7])).unwrap();
    assert!(notes.iter().any(|n| n.starts_with("Nobody can stand on Low where it is now") && n.contains("lower than people in Cupola get")), "{notes:?}");
}

/// So near the ceiling that nobody can stand on it, which is said when it is made.
#[test]
fn too_little_height_over_it_is_told() {
    let s = aboard(&[made("box", "Hall", [60.0, 60.0, 40.0], &at([0.0; 3]))]);
    for (z, low) in [(37.0, true), (15.2, false)] {
        let (_, notes) = says(&s, &Deck::new("Deck", "Hall", at([0.3, -0.4, z]), rect(16.0, 12.0)).edit("")).unwrap();
        assert_eq!(notes.iter().filter(|n| n.contains("too little to stand upright")).count(), usize::from(low), "at {z}: {notes:?}");
    }
}
