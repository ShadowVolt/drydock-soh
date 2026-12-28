// SPDX-License-Identifier: MIT
//! Hull Interior where the floor and the ceiling run up and down, as in a fuselage: the walked space lies in the room wherever one clicks, on the hull's own floor, people get as far as there is
//! room over their heads, and are held only where the space ends in the open. In one hull part, and between several.

use super::filled::walks;
use super::room_edits::{is_sound, made, named, then};
use crate::companion::{Ceiling, OwnedJob, Slope, Space};
use crate::format::parts::PartId;
use crate::geometry::movement::height_above_floor;
use crate::geometry::rasterise::mesh_tris;
use crate::geometry::state::flight_state;
use crate::geometry::voids::void_containing;
use crate::geometry::walls::{skin_distance, skin_of_faces, skin_segment_hits, skin_winding};
use crate::interior::read::{propose_room, Proposal};
use crate::mesh::Mesh;
use crate::model::edit::State;
use crate::vec3::{box_of, Vec3};
use std::sync::Arc;

/// Along y: half its width, its floor and its ceiling. A tail that rises, a waist, and a bow that comes to a point.
const SECTIONS: [[f64; 4]; 5] = [[-20.0, 7.0, 2.1, 12.5], [-3.0, 7.0, 1.0, 7.9], [12.0, 8.2, 0.1, 10.0], [23.0, 6.5, 1.6, 9.0], [37.0, 2.6, 3.3, 3.9]];

/// The fuselage at a place along it, smooth from section to section.
fn section(y: f64) -> [f64; 3] {
    let i = (0..3).rev().find(|i| SECTIONS[*i][0] <= y).unwrap_or(0) + usize::from(y >= SECTIONS[3][0]);
    let (a, b) = (SECTIONS[i], SECTIONS[i + 1]);
    let t = ((y - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    std::array::from_fn(|k| a[k + 1] + (b[k + 1] - a[k + 1]) * t)
}
pub(super) fn part(ty: &str, shape: &str, args: &str) -> String {
    format!(r#"{{"op":"addPartOfType","args":["{ty}",{{"faces":{{"shapes":[{{"shape":"{shape}","args":{args}}}]}}}}]}}"#)
}
/// Eight-sided: a flat floor, a side that rises from it, upright walls, and a round top.
pub(super) fn fuselage() -> String {
    const N: usize = 24;
    let ys: Vec<f64> = (0..=N).map(|i| -20.0 + 57.0 * i as f64 / N as f64).collect();
    let mut at: Vec<Vec3> = vec![];
    for y in &ys {
        let [w, low, high] = section(*y);
        let ring = [[0.6, 0.0], [1.0, 0.25], [1.0, 0.6], [0.6, 1.0], [-0.6, 1.0], [-1.0, 0.6], [-1.0, 0.25], [-0.6, 0.0]];
        at.extend(ring.map(|[x, z]| [x * w, *y, low + (high - low) * z]));
    }
    let mut faces: Vec<Vec<usize>> = vec![(0..8).collect(), (0..8).map(|k| 8 * N + 7 - k).collect()];
    for i in 0..N {
        for k in 0..8 {
            let (a, b) = (8 * i + k, 8 * i + (k + 1) % 8);
            faces.extend([vec![a, a + 8, b + 8], vec![a, b + 8, b]]);
        }
    }
    part("Hull", "mesh", &format!("[{at:?},{faces:?}]"))
}

/// The room that Hull Interior makes at a place, as the app makes it.
fn hull_interior(parts: &[String], at: Vec3) -> (State, Proposal) {
    asked_for(parts, at, true)
}

/// `lined`: with inner walls, which only a closed hull can have.
pub(super) fn asked_for(parts: &[String], at: Vec3, lined: bool) -> (State, Proposal) {
    let bare = made(parts);
    let p = propose_room(bare.design(), bare.companion(), &at).unwrap_or_else(|e| panic!("{at:?}: {}", e.message));
    let f = p.frame.unwrap();
    let slope = |s: &Slope| format!(r#"{{"z":{},"x":{},"y":{}}}"#, s.z, s.x, s.y);
    let pieces: Vec<String> = p
        .pieces
        .iter()
        .map(|q| {
            let Ceiling::Slope(top) = &q.ceiling else { panic!("no slope") };
            let outline: Vec<String> = q.outline.iter().map(|c| format!(r#"{{"at":{:?}}}"#, c.at)).collect();
            format!(r#"{{"id":"{}","outline":[{}],"floor":{},"ceiling":{}}}"#, q.id, outline.join(","), slope(&q.floor), slope(top))
        })
        .collect();
    let walked = match &p.walked {
        Some(Space::Filled { of, inset_ft }) => format!(r#"{{"kind":"filled","of":[{}],"insetFt":{inset_ft}}}"#, of[0]),
        Some(_) => panic!("another space"),
        None => format!(r#"{{"kind":"pieces","pieces":[{}]}}"#, pieces.join(",")),
    };
    let seen = format!(r#"{{"kind":"hull","ids":[1],"at":[{},{},{}]}}"#, at[0] - f[3], at[1] - f[7], at[2] - f[11]);
    let s = then(&bare, &format!(r#"{{"op":"makeRoom","args":[{{"seen":{seen},"walked":{walked},"frame":{f:?}}},{{"name":"Inside","line":{lined},"surfaces":{{"floor":"none","walls":"none","ceiling":"none"}}}}]}}"#));
    (s, p)
}

fn parts_of(s: &State, job: OwnedJob) -> Vec<Arc<Mesh>> {
    named(s, "Inside").parts.iter().filter(|p| p.job == job).filter_map(|p| s.design().parts.held(p.part?)).flat_map(|p| p.meshes()).cloned().collect()
}
/// The corners of a mesh, and the middles of its triangles and of their sides.
fn places(m: &Arc<Mesh>) -> Vec<Vec3> {
    let mid = |l: &[Vec3]| -> Vec3 { std::array::from_fn(|k| l.iter().map(|p| p[k]).sum::<f64>() / l.len() as f64) };
    mesh_tris(m).flat_map(|t| [t[0], t[1], t[2], mid(&t), mid(&[t[0], t[1]]), mid(&[t[1], t[2]]), mid(&[t[2], t[0]])]).collect()
}
/// How far out of the hull the farthest of these is.
fn out_of_hull(s: &State, of: &[Arc<Mesh>]) -> f64 {
    let hull = s.design().parts.held(PartId(1)).and_then(|p| p.meshes().next().cloned()).unwrap();
    let skin = skin_of_faces(&hull).unwrap();
    of.iter().flat_map(places).filter(|p| skin_winding(&skin, p, false).abs() < 0.5).map(|p| skin_distance(&skin, &p, f64::INFINITY)).fold(0.0, f64::max)
}
/// Where somebody who stands at a place in the middle comes to a halt, going forward or aft.
fn goes(s: &State, y: f64, floor: f64, way: f64) -> f64 {
    let from = [0.3, y, floor + 3.0];
    let up = height_above_floor(s.design(), &from, flight_state(), None).unwrap();
    assert!((up - 3.0).abs() < 0.5, "at {y} the floor is {up} ft under somebody's middle");
    walks(s.design(), &from, &[0.0, way], 80.0).unwrap_or_else(|| panic!("nothing stops them from {y} on"))[1]
}
/// The last place along the middle, forward or aft from a place, that is so high over a floor.
fn headroom_to(from: f64, way: f64, floor: &dyn Fn(f64) -> f64) -> f64 {
    let high = |y: &f64| section(*y)[2] - floor(*y) >= 6.23 && *y > -20.0;
    (0..).map(|i| from + way * f64::from(i) * 0.1).take_while(high).last().unwrap()
}
/// Few faces, few barriers, and all of it in the room.
#[track_caller]
fn is_in_the_room(what: &str, s: &State) {
    is_sound(what, s);
    let (space, held) = (parts_of(s, OwnedJob::Walked), parts_of(s, OwnedJob::Edge));
    assert!(!space.is_empty(), "{what}: no space");
    let out = out_of_hull(s, &space);
    assert!(out < 0.05, "{what}: the space goes {out:.1} ft out of the hull");
    assert!(space.iter().all(|m| m.faces() <= 72), "{what}: {:?} faces", space.iter().map(|m| m.faces()).collect::<Vec<_>>());
    let out = out_of_hull(s, &held);
    assert!(out < 0.5 && held.len() <= 12, "{what}: {} barriers, as far as {out:.1} ft out of the hull", held.len());
}

/// How many square feet of the hull's floor people can walk on: places half a foot apart at which somebody who stands on the hull is in the room. Nobody stands more than a step over the hull there.
fn walkable(what: &str, s: &State) -> f64 {
    const EVERY: f64 = 0.5;
    const STEP: f64 = 1.64;
    let hull = s.design().parts.held(PartId(1)).and_then(|p| p.meshes().next().cloned()).unwrap();
    let (skin, b) = (skin_of_faces(&hull).unwrap(), box_of(hull.shape.pos.view().iter()).unwrap());
    let count = |k: usize| ((b.max[k] - b.min[k]) / EVERY) as usize;
    let mut held = 0;
    for i in 0..count(0) {
        for j in 0..count(1) {
            let [x, y] = [b.min[0] + EVERY * (i as f64 + 0.47), b.min[1] + EVERY * (j as f64 + 0.53)];
            let mut low = 1.0f64;
            skin_segment_hits(&skin, &[x, y, b.min[2] - 1.0], &[x, y, b.max[2] + 1.0], true, |w, _| low = low.min(w));
            let middle = [x, y, b.min[2] - 1.0 + low * (b.max[2] - b.min[2] + 2.0) + 3.0];
            if low == 1.0 || void_containing(s.design(), &middle, flight_state(), None, None).unwrap().is_none() {
                continue;
            }
            let up = height_above_floor(s.design(), &middle, flight_state(), None).unwrap();
            assert!(3.0 - up < STEP, "{what}: at ({x:.1}, {y:.1}) somebody stands {:.1} ft over the hull", 3.0 - up);
            held += 1;
        }
    }
    f64::from(held) * EVERY * EVERY
}

/// A hull part 60 ft long that is the same all along, its lowest place at 0.
fn prism(ring: &[[f64; 2]]) -> String {
    let n = ring.len();
    let low = ring.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let at: Vec<Vec3> = [-30.0, 30.0].iter().flat_map(|y| ring.iter().map(move |[x, z]| [*x, *y, z - low])).collect();
    let sides = (0..n).map(|k| vec![k, k + n, (k + 1) % n + n, (k + 1) % n]);
    // Its two ends in triangles from the last corner, which sees all the others.
    let ends = (0..n - 2).flat_map(|k| [vec![n - 1, k, k + 1], vec![2 * n - 1, n + k + 1, n + k]]);
    let faces: Vec<Vec<usize>> = sides.chain(ends).collect();
    part("Hull", "mesh", &format!("[{at:?},{faces:?}]"))
}
/// So many sides, one of them flat at the bottom.
fn round(sides: usize, across: f64) -> String {
    let turn = std::f64::consts::TAU / sides as f64;
    prism(&(0..sides).map(|k| (turn * (k as f64 + 0.5) - std::f64::consts::FRAC_PI_2).sin_cos()).map(|(s, c)| [across / 2.0 * c, across / 2.0 * s]).collect::<Vec<_>>())
}

/// In an ordinary hull of one part people have the floor there is, wherever one clicks: of the ways to hold the space the one with the most of it.
#[test]
fn a_plain_hull_gives_all_of_its_floor() {
    let cut = [[4.5, 0.0], [5.0, 0.5], [5.0, 8.5], [4.5, 9.0], [-4.5, 9.0], [-5.0, 8.5], [-5.0, 0.5], [-4.5, 0.0]];
    let hulls = [("a corridor with its corners cut", prism(&cut), 590.0), ("six sides", round(6, 14.0), 380.0), ("eight sides", round(8, 14.0), 380.0), ("a wide tube", round(24, 18.0), 500.0), ("a narrow tube", round(24, 10.0), 280.0)];
    for (what, hull, least) in hulls {
        let mut had: Vec<f64> = vec![];
        for at in [[0.1, 0.2, 3.0], [1.5, 20.0, 3.5]] {
            let (s, _) = hull_interior(&[hull.clone()], at);
            is_sound(what, &s);
            // The corners that are cut off the corridor are half a foot.
            let out = out_of_hull(&s, &parts_of(&s, OwnedJob::Walked));
            assert!(out < 0.4, "{what}: the space goes {out:.1} ft out of the hull");
            let ft2 = walkable(what, &s);
            assert!(ft2 >= least, "{what}, clicked at {at:?}: {ft2} square feet of floor, not {least}");
            assert!(void_containing(s.design(), &at, flight_state(), None, None).unwrap().is_some(), "{what}: the place that was clicked is in no space");
            had.push(ft2);
        }
        assert!((had[0] - had[1]).abs() < 0.12 * had[0], "{what}: {had:?} square feet by where one clicks");
    }
}

/// In a round hull too, whose space moved in from all of it has a part high up that looks like floor and that nobody gets to.
#[test]
fn a_round_hull_gives_the_same_floor_wherever_one_clicks() {
    let mut had: Vec<f64> = vec![];
    for at in [[0.1, 0.2, 3.2], [0.1, 25.0, 3.2], [-2.2, -12.0, 4.2], [3.1, 20.0, 3.7]] {
        let what = format!("clicked at {at:?}");
        let (s, p) = hull_interior(&[round(16, 18.0)], at);
        assert!(p.walked.is_none(), "{what}: the filled space");
        is_sound(&what, &s);
        let out = out_of_hull(&s, &parts_of(&s, OwnedJob::Walked));
        assert!(out < 0.05, "{what}: the space goes {out:.1} ft out of the hull");
        had.push(walkable(&what, &s));
    }
    let (least, most) = had.iter().fold((f64::INFINITY, 0.0f64), |(a, b), x| (a.min(*x), b.max(*x)));
    assert!(least >= 620.0 && most < 1.2 * least, "{had:?} square feet");
}

/// A shelf along one side, higher than anybody steps: the room is the floor under the place that was clicked, and nobody is over the shelf.
#[test]
fn a_shelf_nobody_gets_to_is_no_floor() {
    let ring = [[-7.0, 0.0], [3.0, 0.0], [3.0, 2.5], [7.0, 2.5], [7.0, 10.0], [-7.0, 10.0]];
    for at in [[0.1, 0.2, 3.0], [-4.0, 18.0, 3.0]] {
        let what = format!("clicked at {at:?}");
        let (s, _) = hull_interior(&[prism(&ring)], at);
        is_sound(&what, &s);
        let out = out_of_hull(&s, &parts_of(&s, OwnedJob::Walked));
        assert!(out < 0.05, "{what}: the space goes {out:.1} ft out of the hull");
        let ft2 = walkable(&what, &s);
        assert!((400.0..=610.0).contains(&ft2), "{what}: {ft2} square feet of floor");
        assert!(void_containing(s.design(), &[5.5, 0.3, 5.5], flight_state(), None, None).unwrap().is_none(), "{what}: somebody is over the shelf");
    }
}

const CLICKS: [Vec3; 7] = [[0.3, -12.0, 5.0], [0.3, -5.0, 4.0], [0.3, 1.0, 4.0], [0.3, 4.0, 4.0], [0.3, 9.0, 4.0], [0.3, 19.0, 4.5], [5.5, 14.0, 4.5]];

#[test]
fn a_fuselage_has_a_space_that_goes_along_with_it() {
    for at in CLICKS {
        let what = format!("clicked at {at:?}");
        let (s, _) = hull_interior(&[fuselage()], at);
        is_in_the_room(&what, &s);
        // Flat it is 8.5 ft wide, and from the waist to where the headroom ends some 46 ft long.
        let ft2 = walkable(&what, &s);
        assert!(ft2 > 300.0, "{what}: {ft2} square feet of floor");
        let floor = |y: f64| section(y)[1];
        for (from, way) in [(-10.0, 1.0), (15.0, -1.0)] {
            let (end, last) = (goes(&s, from, floor(from), way), headroom_to(from, way, &floor));
            // At the tail it is the wall that stops them, a step away.
            assert!((end - last) * way < 1.0 && (last - end) * way < 5.0, "{what}: from {from} they get to {end:.1}, and there is room as far as {last:.1}");
        }
    }
}

/// A deck, a hull part or a model, on which people stand over the hull's bottom: people stay on it, under the hull's ceiling.
#[test]
fn over_a_deck_it_goes_along_with_the_ceiling() {
    const DECK: f64 = 1.5;
    for ty in ["Hull", "Mesh"] {
        for y in [4.0, 9.0, -8.0] {
            let what = format!("over a deck of {ty}, clicked at {y}");
            let (s, _) = hull_interior(&[fuselage(), part(ty, "box", "[[-12,-30,1.1],[12,45,1.5]]")], [0.3, y, 4.0]);
            is_in_the_room(&what, &s);
            let low = parts_of(&s, OwnedJob::Walked).iter().flat_map(places).map(|p| p[2]).fold(f64::INFINITY, f64::min);
            assert!(low > DECK - 0.05, "{what}: it begins at {low:.1}");
            let floor = |y: f64| section(y)[1].max(DECK);
            let (end, last) = (goes(&s, 9.0, DECK, 1.0), headroom_to(9.0, 1.0, &floor));
            assert!(end - last < 1.0 && last - end < 5.0, "{what}: they get to {end:.1}, and there is room as far as {last:.1}");
        }
    }
}

/// Before a bulkhead it ends at that, and follows the floor and the ceiling as far.
#[test]
fn it_ends_at_a_bulkhead() {
    for (at, way) in [([0.3, 5.0, 4.0], -1.0), ([0.3, 19.0, 4.5], 1.0)] {
        let what = format!("clicked at {at:?}");
        let (s, _) = hull_interior(&[fuselage(), part("Mesh", "box", "[[-12,13.8,-5],[12,14.2,20]]")], at);
        is_sound(&what, &s);
        let past = parts_of(&s, OwnedJob::Walked).iter().flat_map(places).map(|p| (14.0 - p[1]) * way).fold(f64::NEG_INFINITY, f64::max);
        assert!(past < -0.15, "{what}: it goes {past:.1} ft past the middle of the bulkhead");
        goes(&s, at[1], section(at[1])[1], -way);
    }
}

/// Between upright walls, under one flat ceiling or a slanting one, the room is the outline up to the ceiling as it always was, a table in it or none.
#[test]
fn between_upright_walls_it_is_the_outline() {
    let wedge = "[[[-30,-45,-8],[30,-45,-8],[30,50,-2],[-30,50,-2],[-30,-45,14],[30,-45,14],[30,50,6],[-30,50,6]],[[3,2,1,0],[4,5,6,7],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]]]";
    let boxed = part("Hull", "box", "[[-20,-20,0],[20,20,10]]");
    let table = part("Mesh", "box", "[[4,4,0],[8,8,3]]");
    let deck = part("Mesh", "box", "[[-21,-21,4],[21,21,4.4]]");
    for (what, parts) in [("a box", vec![boxed.clone()]), ("a table", vec![boxed.clone(), table]), ("a deck", vec![boxed, deck]), ("a wedge", vec![part("Hull", "mesh", wedge)])] {
        let s = made(&parts);
        let p = propose_room(s.design(), s.companion(), &[0.1, 0.2, 7.0]).unwrap_or_else(|e| panic!("{what}: {}", e.message));
        assert!(p.walked.is_none() && p.pieces.len() == 1 && p.pieces[0].outline.len() == 4 && p.pieces[0].id == *"p1", "{what}: {} pieces", p.pieces.len());
    }
}

/// How far along y a room's space goes, and how much floor it has.
fn reaches(what: &str, s: &State) -> [f64; 3] {
    let at: Vec<Vec3> = parts_of(s, OwnedJob::Walked).iter().flat_map(places).collect();
    let ends = at.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], p| [a.min(p[1]), b.max(p[1])]);
    [ends[0], ends[1], walkable(what, s)]
}

/// A window that closes a hole in the roof is the ceiling there: the space goes on under it, from wherever it is asked for.
#[test]
fn it_goes_on_under_a_window_in_the_roof() {
    // A hull that rises toward its bow, so that two planes don't do, with a hole in its roof over a third of its length.
    let up = |y: f64| 0.03 * (y + 20.0);
    let [out, hole] = [[[-6.0, -20.0], [6.0, -20.0], [6.0, 20.0], [-6.0, 20.0]], [[-4.0, -1.0], [4.0, -1.0], [4.0, 14.0], [-4.0, 14.0]]];
    let high = |y: f64| 8.0 + 2.0 * (y / 9.0).sin();
    let mut at: Vec<Vec3> = out.iter().map(|[x, y]| [*x, *y, up(*y)]).collect();
    at.extend(out.iter().chain(&hole).map(|[x, y]| [*x, *y, up(*y) + high(*y)]));
    let mut faces: Vec<Vec<usize>> = vec![vec![2, 1, 0], vec![3, 2, 0]];
    for k in 0..4 {
        let l = (k + 1) % 4;
        faces.extend([vec![k, l, l + 4], vec![k, l + 4, k + 4], vec![k + 4, l + 4, l + 8], vec![k + 4, l + 8, k + 8]]);
    }
    let pane = |z: f64| hole.map(|[x, y]| [x * 1.02, y, up(y) + high(y) + z]);
    let glass: Vec<Vec3> = pane(0.0).into_iter().chain(pane(0.2)).collect();
    let sides = "[[2,1,0],[3,2,0],[4,5,6],[4,6,7],[0,1,5],[0,5,4],[1,2,6],[1,6,5],[2,3,7],[2,7,6],[3,0,4],[3,4,7]]";
    let ship = [part("Hull", "mesh", &format!("[{at:?},{faces:?}]")), part("Window", "mesh", &format!("[{glass:?},{sides}]"))];
    for at in [[0.3, -14.0, 4.0], [0.3, 6.0, 4.5], [0.3, 17.0, 5.0]] {
        let what = format!("clicked at {at:?}");
        let (s, _) = asked_for(&ship, at, false);
        is_sound(&what, &s);
        let [from, to, ft2] = reaches(&what, &s);
        assert!(from < -18.0 && to > 18.0 && ft2 > 340.0, "{what}: from {from:.1} to {to:.1}, {ft2} square feet of floor");
    }
}

/// People walk through a waist too low to stand upright in, so the space goes on through it.
#[test]
fn it_goes_on_through_a_low_waist() {
    for waist in [6.0, 5.0] {
        let sections = [[-20.0, 9.0, 1.0, 11.5], [-12.0, 6.5, 1.0, 9.5], [-4.0, 5.0, 1.2, 1.2 + waist], [6.0, 5.2, 0.4, 9.2], [18.0, 4.6, 0.3, 9.4], [28.0, 3.4, 1.5, 7.6]];
        let ring = [[0.6, 0.0], [1.0, 0.25], [1.0, 0.6], [0.6, 1.0], [-0.6, 1.0], [-1.0, 0.6], [-1.0, 0.25], [-0.6, 0.0]];
        let at: Vec<Vec3> = sections.iter().flat_map(|[y, w, a, b]| ring.map(|[x, z]| [x * w, *y, a + (b - a) * z])).collect();
        let last = sections.len() - 1;
        let mut faces: Vec<Vec<usize>> = vec![(0..8).collect(), (0..8).map(|k| 8 * last + 7 - k).collect()];
        for i in 0..last {
            for k in 0..8 {
                let (a, b) = (8 * i + k, 8 * i + (k + 1) % 8);
                faces.extend([vec![a, a + 8, b + 8], vec![a, b + 8, b]]);
            }
        }
        let ship = [part("Hull", "mesh", &format!("[{at:?},{faces:?}]"))];
        for at in [[0.2, -14.0, 4.5], [0.2, 12.0, 4.0]] {
            let what = format!("a waist of {waist} ft, clicked at {at:?}");
            let (s, _) = hull_interior(&ship, at);
            is_sound(&what, &s);
            let [from, to, ft2] = reaches(&what, &s);
            assert!(from < -16.0 && to > 24.0 && ft2 > 220.0, "{what}: from {from:.1} to {to:.1}, {ft2} square feet of floor");
        }
    }
}

/// A hull with a crease narrower than the room between it and its inner walls: they stay inside all the same.
#[test]
fn inner_walls_stay_inside_a_tight_crease() {
    // Its sides come in to a groove whose two faces meet at 8 degrees, half an inch wide at its mouth.
    let ring = [[-5.0, 0.0], [5.0, 0.0], [5.0, 4.0], [4.6, 4.028], [5.0, 4.056], [5.0, 9.0], [-5.0, 9.0]];
    let n = ring.len();
    let at: Vec<Vec3> = [-15.0, 15.0].iter().flat_map(|y| ring.map(|[x, z]| [x, *y, z])).collect();
    let mut faces: Vec<Vec<usize>> = vec![(0..n).collect(), (0..n).map(|k| 2 * n - 1 - k).collect()];
    for a in 0..n {
        let b = (a + 1) % n;
        faces.extend([vec![b, a, a + n], vec![b, a + n, b + n]]);
    }
    let s = made(&[part("Hull", "mesh", &format!("[{at:?},{faces:?}]")), r#"{"op":"makeRoom","args":[{"inside":1},{"name":"Inside"}]}"#.to_owned(), r#"{"op":"setRoom","args":["@Inside",{"innerWalls":true}]}"#.to_owned()]);
    let all: Vec<Arc<Mesh>> = s.design().parts.iter().skip(1).flat_map(|p| p.meshes().cloned().collect::<Vec<_>>()).collect();
    assert!(all.iter().any(|m| m.faces() > 10), "no inner walls");
    let out = out_of_hull(&s, &all);
    assert!(out < 0.005, "the inner walls come {out:.3} ft out of the hull");
}
