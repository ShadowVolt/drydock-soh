// SPDX-License-Identifier: MIT
//! Rooms from a hull part (filled.rs, split.rs): a ball, a pill, a box, a wedge, a flat hall and one with a corner, each made in the test, closed, inside its part and as far from it as the
//! game's step needs; what can't be filled, refused each for its own reason; and spaces of many faces in several pieces, in which nobody is stopped or lifted.
//!
//! The game asks spaces that overlap by chance, so whatever is walked is walked with the parts in three orders.

use super::joints::{facing, standing};
use super::kit::{also, at, made, room, rooms, ship as ship_of, UPRIGHT};
use crate::build::hull::boolean::{boolean_faces, BooleanMode, BooleanOptions};
use crate::build::hull::kernel::signed_volume;
use crate::build::new_part::{add_part_of_type, NewPartOptions, PartGeometry};
use crate::build::shapes::{box_, reverse_facing};
use crate::companion::index::write_companion;
use crate::companion::rooms::read_space;
use crate::companion::text::read_companion;
use crate::companion::{Companion, GravityArea, GravityDown, RoomRecord, RoomsEntry, Space, Walked};
use crate::format::design::{Design, DesignType};
use crate::format::new_design::new_design;
use crate::format::part_types::{BARRIER, HULL, ROOM_VOID};
use crate::format::parts::PartId;
use crate::geometry::movement::{height_above_floor, path_blocked};
use crate::geometry::rasterise::{mesh_tris, tri_normal};
use crate::geometry::state::flight_state;
use crate::geometry::voids::{is_inside_stored_faces, open_edges};
use crate::geometry::walls::{skin_distance, skin_of_faces, skin_winding};
use crate::given::TypeOrName;
use crate::interior::costs::{hull_inset_ft, WALKED_FACES};
use crate::interior::filled::{filled, filled_of, refusal, refusal_to_make, FilledSpace, NoSpace, Way};
use crate::interior::shape::{shell_fault, Shell};
use crate::interior::solid::Build;
use crate::interior::solids::sheet_of;
use crate::interior::split::{split_wide, STAGGER_FT};
use crate::interior::work::Work;
use crate::js::jsmath::{cos, sin};
use crate::js::json::parse;
use crate::js::map::JsMap;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::edit::State;
use crate::model::mat4::{multiply, rotation, Mat4};
use crate::model::settings::SettingValue;
use crate::model::state_parts::G_ARTIFICIAL;
use crate::model::transform::transform_faces;
use crate::vec3::{add, add_scaled, box_of, distance, lerp, scale, sub, unit_div, Bounds, Vec2, Vec3};
use std::f64::consts::PI;
use std::sync::Arc;

/// AuScDesign's gravity type of a weightless space.
const G_ZERO: u8 = 2;
const DOWN: Vec3 = [0.0, 0.0, -1.0];

// ------------------------------------------------------------------ shapes

/// Rings of `n` places round the x axis, each at an x with a radius, closed by a flat end or a point.
fn turned(rows: &[Vec2], n: usize) -> Arc<Mesh> {
    let at = |i: usize, k: usize| {
        let a = 2.0 * PI * (k % n) as f64 / n as f64;
        [rows[i][0], rows[i][1] * cos(a), rows[i][1] * sin(a)]
    };
    let mut b = Build::default();
    for k in 1..n - 1 {
        b.add(&[at(0, 0), at(0, k + 1), at(0, k)]);
        b.add(&[0, k, k + 1].map(|k| at(rows.len() - 1, k)));
    }
    for i in 1..rows.len() {
        for k in 0..n {
            b.add(&[at(i - 1, k), at(i - 1, k + 1), at(i, k + 1), at(i, k)]);
        }
    }
    b.done().mesh("a shape").unwrap()
}

/// A pill along x, half its length and its radius given; as long as it is wide, a ball.
fn pill(half: f64, r: f64, n: usize, caps: usize) -> Arc<Mesh> {
    let cap: Vec<Vec2> = (0..=caps).map(|i| PI / 2.0 * i as f64 / caps as f64).map(|a| [half - r + r * sin(a), if a > PI / 2.0 - 1e-9 { 0.0 } else { r * cos(a) }]).collect();
    let mut rows: Vec<Vec2> = cap.iter().rev().map(|[x, r]| [-x, *r]).collect();
    rows.extend(cap.iter().skip(usize::from(half - r < 1e-9)));
    turned(&rows, n)
}

/// An outline in plan, counterclockwise, between two heights.
fn raised(o: &[Vec2], low: f64, high: f64) -> Arc<Mesh> {
    let at = |i: usize, z: f64| [o[i % o.len()][0], o[i % o.len()][1], z];
    let mut b = Build::default();
    b.add_outline(&(0..o.len()).map(|i| at(i, high)).collect::<Vec<_>>()).unwrap();
    b.add_outline(&(0..o.len()).rev().map(|i| at(i, low)).collect::<Vec<_>>()).unwrap();
    (0..o.len()).for_each(|i| b.add(&[at(i, low), at(i + 1, low), at(i + 1, high), at(i, high)]));
    b.done().mesh("a shape").unwrap()
}

fn a_box(min: Vec3, max: Vec3) -> Arc<Mesh> {
    box_(&min, &max).unwrap()
}

/// All of some meshes in one.
fn both(all: &[&Arc<Mesh>]) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(0, 0);
    all.iter().for_each(|m| _ = b.copy_faces(m, 0..m.faces()));
    b.finish(None)
}

/// Three arms of 100 ft from one middle, their ends round: too many sides to be moved in one by one.
fn three_arms() -> Arc<Mesh> {
    let (long, w) = (100.0, 6.0);
    let mut o: Vec<Vec2> = vec![];
    for arm in 0..3 {
        let a = 2.0 * PI * f64::from(arm) / 3.0;
        let place = |x: f64, y: f64| [x * cos(a) - y * sin(a), x * sin(a) + y * cos(a)];
        o.extend((0..=48).map(|i| -PI / 2.0 + PI * f64::from(i) / 48.0).map(|t| place(long + w * cos(t), w * sin(t))));
        // Where this arm meets the next.
        o.push(place(w / (PI / 3.0).tan(), w));
    }
    raised(&o, 0.0, 12.0)
}

fn ring() -> Arc<Mesh> {
    let at = |i: usize, k: usize| {
        let (a, b) = (2.0 * PI * (i % 48) as f64 / 48.0, 2.0 * PI * (k % 16) as f64 / 16.0);
        let r = 80.0 + 12.0 * cos(b);
        [r * cos(a), r * sin(a), 12.0 * sin(b)]
    };
    let mut b = Build::default();
    (0..48).for_each(|i| (0..16).for_each(|k| b.add(&[at(i, k), at(i + 1, k), at(i + 1, k + 1), at(i, k + 1)])));
    b.done().mesh("a ring").unwrap()
}

// ------------------------------------------------------------------ what is asked of a space

/// A distance to the hull for a shape this wide where it is narrowest. What a shape keeps is measured at these.
fn distance_for(wide: f64) -> f64 {
    (wide / 20.0).clamp(0.6562, 1.5)
}

fn tried(m: &Arc<Mesh>, down: Option<Vec3>, at: Option<&Vec3>) -> Result<FilledSpace, NoSpace> {
    let b = round(m);
    let least = (0..3).map(|k| b.max[k] - b.min[k]).fold(f64::INFINITY, f64::min);
    filled_of(m, distance_for(least), down, at).unwrap()
}

fn space_at(m: &Arc<Mesh>, inset_ft: f64) -> Result<FilledSpace, NoSpace> {
    filled_of(m, inset_ft, None, None).unwrap()
}

fn space(m: &Arc<Mesh>, down: Option<Vec3>, at: Option<&Vec3>) -> FilledSpace {
    tried(m, down, at).unwrap_or_else(|why| panic!("{}", refusal(&why, "it")))
}

/// Places all over a mesh's triangles.
fn over(m: &Arc<Mesh>) -> Vec<Vec3> {
    const N: usize = 6;
    let of = |t: [Vec3; 3]| (0..=N).flat_map(move |i| (0..=N - i).map(move |j| [i, j].map(|x| x as f64 / N as f64))).map(move |[u, v]| add(&t[0], &add(&scale(&sub(&t[1], &t[0]), u), &scale(&sub(&t[2], &t[0]), v))));
    mesh_tris(m).flat_map(of).collect()
}

/// How near a space comes to its hull; under 0 where some of it is outside.
fn nearest(space: &Arc<Mesh>, hull: &Arc<Mesh>) -> f64 {
    let skin = skin_of_faces(hull).unwrap();
    over(space).iter().map(|p| if skin_winding(&skin, p, true).abs() > 0.5 { skin_distance(&skin, p, f64::INFINITY) } else { -1.0 }).fold(f64::INFINITY, f64::min)
}

/// The next of a row of numbers from 0 to 1 that look like chance and are the same each time.
struct Chance(u32);

impl Chance {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0) / 4_294_967_296.0
    }

    fn within(&mut self, b: &Bounds) -> Vec3 {
        [0, 1, 2].map(|k| b.min[k] + (b.max[k] - b.min[k]) * self.next())
    }
}

/// What share of a hull's inside lies in any of some spaces, by places all over it.
fn share_in(l: &[Shell], hull: &Arc<Mesh>) -> f64 {
    let skins: Vec<_> = l.iter().map(|s| skin_of_faces(&s.faces).unwrap()).collect();
    let (skin, b, mut chance) = (skin_of_faces(hull).unwrap(), round(hull), Chance(5));
    let within: Vec<Vec3> = (0..20_000).map(|_| chance.within(&b)).filter(|p| skin_winding(&skin, p, false).abs() > 0.5).collect();
    within.iter().filter(|p| skins.iter().any(|s| skin_winding(s, p, false).abs() > 0.5)).count() as f64 / within.len() as f64
}

fn round(m: &Arc<Mesh>) -> Bounds {
    box_of(m.shape.pos.view().iter()).unwrap()
}

/// A ship of a hull and some spaces, each with gravity or not, and some barriers.
fn ship(hull: &Arc<Mesh>, spaces: &[(Arc<Mesh>, bool)], barriers: &[Arc<Mesh>]) -> Arc<Design> {
    let mut d = new_design(DesignType::Spacecraft, None).unwrap();
    let mut put = |ty: u8, faces: &Arc<Mesh>, settings: Option<&JsMap<String, SettingValue>>| {
        d = add_part_of_type(&d, &TypeOrName::Type(f64::from(ty)), &PartGeometry::Faces { faces: faces.clone() }, settings, &NewPartOptions::default()).unwrap().0;
    };
    put(HULL, hull, None);
    for (faces, gravity) in spaces {
        let mut s = JsMap::new();
        s.set("gravity".to_owned(), SettingValue::Num(f64::from(if *gravity { G_ARTIFICIAL } else { G_ZERO })));
        put(ROOM_VOID, faces, Some(&s));
    }
    barriers.iter().for_each(|m| put(BARRIER, m, None));
    d
}

/// A list in three orders.
fn orders<T: Clone>(l: &[T]) -> [Vec<T>; 3] {
    let k = l.len() / 3;
    [l.to_vec(), l.iter().rev().cloned().collect(), l[k..].iter().chain(&l[..k]).cloned().collect()]
}

/// The first place at which somebody is stopped on a straight way, in steps of 0.02 ft.
fn stopped(d: &Arc<Design>, from: &Vec3, to: &Vec3) -> Option<Vec3> {
    let n = (distance(from, to) / 0.02).ceil();
    let at = |i: f64| lerp(from, to, i / n);
    (0..n as usize).map(|i| i as f64).find(|i| path_blocked(d, &at(*i), &at(i + 1.0), flight_state()).unwrap()).map(at)
}

// ------------------------------------------------------------------ the space

#[test]
fn a_ball_a_pill_a_box_a_wedge_a_flat_hall_and_a_hall_with_a_corner() {
    let corner = [[0.0, 0.0], [80.0, 0.0], [80.0, 60.0], [60.0, 60.0], [60.0, 20.0], [0.0, 20.0]];
    // How wide each is, and a point less than what it keeps.
    for (what, m, wide, least, way) in [
        ("a ball", pill(40.0, 40.0, 48, 12), 80.0, 0.789, Way::Rings),
        ("a pill", pill(98.4, 65.6, 48, 12), 131.2, 0.846, Way::Rings),
        ("a small pill", pill(9.84, 6.56, 48, 12), 13.12, 0.684, Way::Rings),
        ("a box", a_box([0.0; 3], [60.0, 30.0, 12.0]), 12.0, 0.823, Way::Faces),
        ("a wedge", raised(&[[0.0, 0.0], [60.0, 0.0], [0.0, 30.0]], 0.0, 14.0), 14.0, 0.78, Way::Faces),
        ("a flat hall", a_box([0.0; 3], [200.0, 120.0, 9.0]), 9.0, 0.829, Way::Faces),
        ("a hall with a corner", raised(&corner, 0.0, 12.0), 12.0, 0.813, Way::Faces),
        // Its cut corners are narrower than what they are moved in by, so they close up.
        ("a box with its corners cut", raised(&[[0.3, 0.0], [59.7, 0.0], [60.0, 0.3], [60.0, 29.7], [59.7, 30.0], [0.3, 30.0], [0.0, 29.7], [0.0, 0.3]], 0.0, 12.0), 12.0, 0.823, Way::Faces),
    ] {
        let s = space(&m, None, None);
        assert_eq!(s.way, way, "{what}");
        let [one] = &s.shells[..] else { panic!("{what} has {} shells", s.shells.len()) };
        assert_eq!(shell_fault(&one.faces), None, "{what}");
        let near = nearest(&one.faces, &m);
        let inset = distance_for(wide);
        assert!((0.94 * inset..=1.07 * inset).contains(&near), "{what} comes {near} ft from its hull, and {inset} are wanted");
        assert!((s.kept_share - signed_volume(&one.faces) / signed_volume(&m)).abs() < 1e-9 && s.kept_share > least, "{what} keeps {}", s.kept_share);
        assert!(s.farthest_ft >= near && is_inside_stored_faces(&one.faces, &s.at), "{what}");
    }
}

#[test]
fn it_ends_where_its_record_says() {
    let (hall, round) = (a_box([0.0; 3], [60.0, 30.0, 20.0]), pill(98.4, 65.6, 48, 12));
    let near = |m: &Arc<Mesh>, asked: f64| nearest(&space_at(m, asked).unwrap_or_else(|why| panic!("{}", refusal(&why, "it"))).shells[0].faces, m);
    for asked in [0.3, 0.7, 3.0] {
        assert!((near(&hall, asked) - asked).abs() < 0.01 && (near(&round, asked) - asked).abs() < 0.05 * asked, "{asked}");
    }
    // At none it is the hull's own faces, or rings up to them.
    let own = space_at(&hall, 0.0).unwrap_or_else(|why| panic!("{}", refusal(&why, "it")));
    assert!((signed_volume(&own.shells[0].faces) - 36_000.0).abs() < 1e-6);
    assert!((-1e-6..0.05).contains(&near(&round, 0.0)));
    // Where nobody has room at that number it says how wide the part is.
    let Err(NoSpace::Narrow { wide_ft }) = space_at(&hall, 9.5) else { panic!("a person needs a foot") };
    assert!((wide_ft - 20.0).abs() < 0.05, "{wide_ft}");
}

#[test]
fn a_turned_pill_keeps_as_much() {
    let m = pill(98.4, 65.6, 48, 12);
    let turn = multiply(&rotation(&[1.0, 0.0, 0.0], 20.0).unwrap(), &rotation(&[0.0, 0.0, 1.0], 33.0).unwrap());
    let [a, b] = [&m, &transform_faces(&m, &turn).unwrap()].map(|m| space(m, None, None).kept_share);
    assert!((a - b).abs() < 0.01, "{a} and {b}");
}

#[test]
fn a_large_round_part_keeps_85_percent() {
    let m = pill(98.4, 65.6, 48, 12);
    let s = space(&m, None, None);
    assert!(s.kept_share >= 0.846, "{}", s.kept_share);
    assert!(f64::from(s.shells[0].faces.faces()) <= 70.0, "{} faces", s.shells[0].faces.faces());
}

#[test]
fn the_shell_that_was_asked_for() {
    let (small, large) = (a_box([200.0, 0.0, 0.0], [260.0, 30.0, 12.0]), a_box([0.0; 3], [100.0, 60.0, 20.0]));
    let m = both(&[&small, &large]);
    let west = |s: &FilledSpace| round(&s.shells[0].faces).min[0];
    assert!(west(&space(&m, None, Some(&[230.0, 15.0, 6.0]))) > 200.0);
    assert!(west(&space(&m, None, Some(&[50.0, 30.0, 10.0]))) < 1.0);
    assert!(west(&space(&m, None, None)) < 1.0, "the largest where none is asked for");
    // A hull of two skins: people are within the inner one.
    let skins = both(&[&large, &reverse_facing(&a_box([2.0; 3], [98.0, 58.0, 18.0]))]);
    let inset = distance_for(20.0);
    for at in [None, Some([50.0, 30.0, 10.0])] {
        let b = round(&space(&skins, None, at.as_ref()).shells[0].faces);
        assert!((b.min[0] - 2.0 - inset).abs() < 1e-3 && (b.max[2] - 18.0 + inset).abs() < 1e-3, "{b:?}");
    }
}

#[test]
fn refused_each_for_its_own_reason() {
    let hall = a_box([0.0; 3], [60.0, 30.0, 12.0]);
    let mut open = MeshBuilder::new(0, 0);
    open.copy_faces(&hall, 1..hall.faces());
    let open = open.finish(None);
    let why = |m: &Arc<Mesh>| tried(m, None, None).err().unwrap_or_else(|| panic!("it was filled"));
    assert!(matches!(why(&ring()), NoSpace::NoWay));
    let NoSpace::Open { at } = why(&open) else { panic!("an open shell") };
    assert!(open_edges(&open).iter().any(|e| distance(&at, &lerp(&e.a, &e.b, 0.5)) < 1e-9), "{at:?}");
    // Whoever asks for a room of it is told as well what can be done with it as it is.
    let (short, long) = (refusal(&NoSpace::Open { at }, "it"), refusal_to_make(&NoSpace::Open { at }, "it"));
    assert!(long.starts_with(&short) && long.len() > short.len() + 40, "{long}");
    assert_eq!(refusal(&NoSpace::NoWay, "it"), refusal_to_make(&NoSpace::NoWay, "it"));
    assert!(matches!(why(&reverse_facing(&hall)), NoSpace::InsideOut));
    let NoSpace::Narrow { wide_ft } = why(&a_box([0.0; 3], [60.0, 30.0, 2.0])) else { panic!("a crawl space") };
    assert!((wide_ft - 2.0).abs() < 0.05, "{wide_ft}");
}

#[test]
fn a_part_that_keeps_too_little_is_refused() {
    let m = three_arms();
    assert!(m.faces() > 128);
    assert!(matches!(tried(&m, None, None), Err(NoSpace::NoWay)), "rings along one arm hold a third of it");
}

/// A round ring 240 ft across and 13 ft thick, 3.5 ft in from its hull: a straight space in it is a scrap of it, however little the ring holds that far in.
#[test]
fn a_scrap_is_no_space() {
    let at = |i: usize, k: usize| {
        let (a, b) = (2.0 * PI * (i % 48) as f64 / 48.0, 2.0 * PI * (k % 12) as f64 / 12.0);
        let r = 120.0 + 6.5 * cos(b);
        [r * cos(a), r * sin(a), 6.5 * sin(b)]
    };
    let mut b = Build::default();
    (0..48).for_each(|i| (0..12).for_each(|k| b.add(&[at(i, k), at(i + 1, k), at(i + 1, k + 1), at(i, k + 1)])));
    let m = b.done().mesh("a ring").unwrap();
    for inset in [1.0, 2.35, 3.5, 4.5] {
        assert!(matches!(space_at(&m, inset), Err(NoSpace::NoWay)), "{inset}");
    }
}

/// A hull that is narrow in its middle, one with a slot across its top, and one with a shaft from its top down to its middle: rings of one outline in a few stretches hold too little of them.
#[test]
fn a_hull_with_a_waist_or_a_notch_is_filled() {
    let rows: Vec<Vec2> = (0..=40).map(|i| -1.0 + f64::from(i) / 20.0).map(|u| [60.0 * u, if u.abs() > 0.99 { 0.0 } else { 7.0 + 15.0 * sin(PI * (u.abs() * 1.15).min(1.0)).powi(2) }]).collect();
    let round = pill(98.4, 65.6, 48, 12);
    let less = |min: Vec3, max: Vec3| boolean_faces(&round, &a_box(min, max), BooleanMode::Difference, &BooleanOptions::default()).unwrap().faces;
    let (slot, shaft) = (less([-5.0, -100.0, 50.0], [5.0, 100.0, 80.0]), less([-5.0, -5.0, 0.0], [5.0, 5.0, 80.0]));
    for (what, m) in [("a waist", turned(&rows, 36)), ("a slot", slot), ("a shaft", shaft)] {
        for down in [None, Some(DOWN)] {
            let s = filled_of(&m, 2.35, down, None).unwrap().unwrap_or_else(|why| panic!("{what}: {}", refusal(&why, "it")));
            assert!(s.shells.iter().all(|x| shell_fault(&x.faces).is_none() && nearest(&x.faces, &m) >= 0.0), "{what}");
            // In all its pieces together: with gravity the space over the floors is one of several.
            let held = share_in(&s.shells, &m);
            assert!(held > 0.45, "{what} keeps {held}");
            if let ("a waist", Some(_)) = (what, down) {
                // From one wide end to the other, through the narrow middle, on their feet all the way.
                let all: Vec<(Arc<Mesh>, bool)> = split_wide(s.shells, WALKED_FACES.quiet).unwrap().into_iter().map(|s| (s.faces, true)).collect();
                for d in orders(&all).map(|l| ship(&m, &l, &[])) {
                    let up = height_above_floor(&d, &[-33.0, 0.3, 0.0], flight_state(), None).unwrap();
                    let end = walks(&d, &[-33.0, 0.3, 3.0 - up], &[1.0, 0.0], 90.0).expect("the hull is there");
                    assert!(end[0] > 36.0, "stopped at {end:?}");
                }
            }
        }
    }
}

/// At the distance a room starts with nobody gets out of a thin plate that lies askew, nor of a small pod: the game stops a step by a coarse picture of the hull.
#[test]
fn nobody_gets_out_where_a_room_starts() {
    let askew = multiply(&rotation(&[1.0, 0.0, 0.0], 38.0).unwrap(), &rotation(&[0.0, 1.0, 0.0], 27.0).unwrap());
    let plate = transform_faces(&a_box([-24.0, -20.0, -3.6], [24.0, 20.0, 3.6]), &askew).unwrap();
    for (what, m, wide) in [("a plate", plate, 7.2), ("a pod", pill(10.0, 5.0, 32, 10), 10.0)] {
        let s = space_at(&m, hull_inset_ft(wide)).unwrap_or_else(|why| panic!("{what}: {}", refusal(&why, "it")));
        let all: Vec<(Arc<Mesh>, bool)> = split_wide(s.shells, WALKED_FACES.quiet).unwrap().into_iter().map(|s| (s.faces, false)).collect();
        let d = ship(&m, &all, &[]);
        let (b, mut chance) = (round(&all[0].0), Chance(11));
        let mut flown = 0;
        while flown < 600 {
            let from = chance.within(&b);
            if !all.iter().any(|x| is_inside_stored_faces(&x.0, &from)) {
                continue;
            }
            flown += 1;
            let (a, z) = (2.0 * PI * chance.next(), 2.0 * chance.next() - 1.0);
            let r = (1.0 - z * z).sqrt();
            let end = stopped(&d, &from, &add_scaled(&from, &[r * cos(a), r * sin(a), z], 90.0));
            assert!(end.is_some_and(|e| is_inside_stored_faces(&m, &e)), "out of {what} from {from:?} by {a} and {z}: {end:?}");
        }
    }
}

#[test]
fn an_opening_leaves_the_space_as_it_was() {
    let s = ship_of([-20.0, -10.0, -6.0], [20.0, 10.0, 20.0], &[made("box", "Hold", [30.0, 16.0, 10.0], &at([0.0; 3]))]);
    let way = format!(r#"{{"op":"addEntrance","args":[{{"room":"$Hold","at":{},"outline":{}}},{{"by":"none"}}]}}"#, facing([0.0, 1.0], [0.0, -9.0, 0.0]), standing(4.0, 7.5));
    let open = also(&s, &way);
    let skin = |s: &State| s.design().parts.held(PartId(1)).unwrap().meshes().next().unwrap().clone();
    assert!(!open_edges(&skin(&open)).is_empty(), "the way out is cut through a hull of one skin");
    // The hull's inside as a room, by hand.
    let hold = room(&s, "Hold");
    let none = GravityArea { on: false, down: GravityDown::Floor, weightless: false, pieces: None, turn_deg: None };
    let belly = |frame: Mat4| RoomRecord { frame, seen: Space::Hull { ids: vec![PartId(1)], at: [0.0, 0.0, 3.0] }, walked: Walked::Space(Box::new(Space::Filled { of: vec![PartId(1)], inset_ft: 1.0 })), gravity: vec![none.clone()], ..(*hold).clone() };
    let of = |s: &State, frame: Mat4| filled(&Work::reading(s).unwrap(), &belly(frame)).unwrap().unwrap_or_else(|why| panic!("{}", refusal(&why, "it")));
    let (whole, cut) = (of(&s, UPRIGHT), of(&open, UPRIGHT));
    let (a, b) = (&whole.shells[0].faces, &cut.shells[0].faces);
    assert!((signed_volume(a) - 38.0 * 18.0 * 24.0).abs() < 1e-3 && (signed_volume(a) - signed_volume(b)).abs() < 1e-6, "{} and {}", signed_volume(a), signed_volume(b));
    // Moved along with its part it is the same one, and nothing is worked out again.
    let away = also(&s, r#"{"op":"transformParts","args":[[1],[1,0,0,40,0,1,0,-7,0,0,1,12,0,0,0,1]]}"#);
    assert!(Arc::ptr_eq(&whole, &of(&away, at([40.0, -7.0, 12.0]))));
}

// ------------------------------------------------------------------ gravity

#[test]
fn with_gravity_the_box_stands_on_the_hull() {
    let m = a_box([0.0; 3], [60.0, 30.0, 12.0]);
    let s = space(&m, Some(DOWN), None);
    assert_eq!((s.shells.len(), s.way), (1, Way::Faces));
    let b = round(&s.shells[0].faces);
    let inset = distance_for(12.0);
    assert!(b.min[2].abs() < 1e-9 && (b.max[2] - 12.0 + inset).abs() < 1e-3 && (b.min[0] - inset).abs() < 1e-3, "{b:?}");
}

/// A hull with a flat bottom whose two long sides lean outward: whoever runs at one is stopped over the floor, and not carried up it. Out of reach the space goes out to the hull.
#[test]
fn with_gravity_nobody_is_carried_up_a_leaning_side() {
    let lies = raised(&[[-8.0, -10.0], [8.0, -10.0], [18.0, 10.0], [-18.0, 10.0]], -25.0, 25.0);
    let m = transform_faces(&lies, &[0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]).unwrap();
    let s = space(&m, Some(DOWN), None);
    assert_eq!(s.way, Way::Faces);
    let all: Vec<(Arc<Mesh>, bool)> = s.shells.into_iter().map(|s| (s.faces, true)).collect();
    for l in orders(&all) {
        let d = ship(&m, &l, &[]);
        for side in [-1.0, 1.0] {
            let end = stopped(&d, &[0.3, 0.0, -7.0], &[4.3, 17.0 * side, -7.0]).expect("the hull is there");
            assert!((6.5..7.0).contains(&end[1].abs()), "stopped at {end:?}");
            for i in 0..=100 {
                let p = lerp(&[0.3, 0.0, -7.0], &end, f64::from(i) / 100.0);
                let up = height_above_floor(&d, &p, flight_state(), None).unwrap();
                assert!((up - 3.0).abs() < 1e-3, "{up} ft over a floor at {p:?}");
            }
        }
    }
    assert!(all.iter().any(|x| is_inside_stored_faces(&x.0, &[0.0, 13.0, 5.0])), "for a platform up there");
}

/// A hull shaped like a T, all of its sides leaning outward: people stand on its bottom in every arm, go from one into the other, and are carried up no side. However the hull
/// is turned.
#[test]
fn with_gravity_nobody_is_carried_up_beside_a_wing() {
    let side = [[-8.0, -10.0], [8.0, -10.0], [18.0, 10.0], [-18.0, 10.0]];
    let along_x = transform_faces(&raised(&side, -30.0, 30.0), &[0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]).unwrap();
    let along_y = transform_faces(&raised(&side, -45.0, 0.0), &[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]).unwrap();
    let upright = boolean_faces(&along_x, &along_y, BooleanMode::Union, &BooleanOptions::default()).unwrap().faces;
    for turn in [0.0_f64, 17.0] {
        let m = transform_faces(&upright, &rotation(&[0.0, 0.0, 1.0], turn).unwrap()).unwrap();
        let there = |x: f64, y: f64| -> Vec2 { let (c, s) = (cos(turn.to_radians()), sin(turn.to_radians())); [x * c - y * s, x * s + y * c] };
        let s = filled_of(&m, 2.35, Some(DOWN), None).unwrap().unwrap_or_else(|why| panic!("{}", refusal(&why, "it")));
        assert!(s.shells.iter().all(|x| shell_fault(&x.faces).is_none() && nearest(&x.faces, &m) >= 0.0), "turned {turn}");
        let all: Vec<(Arc<Mesh>, bool)> = split_wide(s.shells, WALKED_FACES.quiet).unwrap().into_iter().map(|s| (s.faces, true)).collect();
        for d in orders(&all).map(|l| ship(&m, &l, &[])) {
            // Goes from a place in the hull as it lies upright along a way there, and says how far.
            let far = |x: f64, y: f64, way: Vec2| {
                let [a, b] = there(x, y);
                let end = walks(&d, &[a, b, -7.0], &there(way[0], way[1]), 90.0).expect("the hull is there");
                assert!((end[2] + 7.0).abs() < 0.1, "turned {turn}: carried to {end:?}");
                distance(&[a, b, 0.0], &[end[0], end[1], 0.0])
            };
            let [a, b] = there(0.3, 0.2);
            let up = height_above_floor(&d, &[a, b, -7.0], flight_state(), None).unwrap();
            assert!((up - 3.0).abs() < 0.1, "{up} ft over a floor, and not 3 ft over the hull");
            for deg in (0..360).step_by(15).map(|a| (f64::from(a) + 1.0).to_radians()) {
                far(0.3, 0.2, [cos(deg), sin(deg)]);
            }
            // To the ends of the arms, and out of the wing into the hull.
            assert!(far(0.3, 0.2, [1.0, 0.0]) > 26.0 && far(0.3, 0.2, [-1.0, 0.0]) > 26.0 && far(0.3, 0.2, [0.0, 1.0]) > 41.0, "short of an end");
            assert!(far(0.3, 40.0, [0.0, -1.0]) > 45.0, "stopped where the wing begins");
        }
    }
}

#[test]
fn with_gravity_a_ball_has_the_fits_floor_and_goes_up_to_the_hull() {
    let r = 40.0;
    let m = pill(r, r, 48, 12);
    let s = space(&m, Some(DOWN), None);
    assert!(s.shells.len() > 1, "the floors and the form over them");
    let all: Vec<(Arc<Mesh>, bool)> = split_wide(s.shells, WALKED_FACES.quiet).unwrap().into_iter().map(|s| (s.faces, true)).collect();
    // Off the middle, where the ball's own corners are.
    let (x, y) = (3.3, 2.1);
    let floor = -(r * r - x * x - y * y).sqrt();
    let top = r - 4.0;
    for l in orders(&all) {
        let d = ship(&m, &l, &[]);
        let up = height_above_floor(&d, &[x, y, floor + 3.0], flight_state(), None).unwrap();
        // A fit's floor lies up to a quarter of a meter off a round one.
        assert!((up - 3.0).abs() < 0.85, "the floor is {up} ft under a body's middle 3 ft over the hull");
        assert_eq!(stopped(&d, &[x, y, floor + 3.0], &[x, y, top]), None, "up to the hull");
        assert_eq!(stopped(&d, &[x, y, top], &[x + 9.0, y + 5.0, floor + 5.0]), None, "and down again at a slant");
        // From anywhere over the line between the two one falls to the floor.
        for z in 0..40 {
            let z = floor + 4.0 + f64::from(z);
            let h = height_above_floor(&d, &[x, y, z], flight_state(), None).unwrap();
            assert!((z - h - floor).abs() < 0.85, "from {z} one falls {h} ft");
        }
    }
}

/// Halls of 360 to 600 ft, in which floors laid in steps of the part's length hung out through the hull: a spindle, a long pill, and one under a ridge, whose roof comes down to both sides.
fn long_hulls() -> Vec<(&'static str, Arc<Mesh>)> {
    let spindle: Vec<Vec2> = (0..=40).map(|i| -1.0 + f64::from(i) / 20.0).map(|u| [180.0 * u, 24.0 * (1.0 - u.abs().powf(1.6))]).collect();
    let mut b = Build::default();
    let at = |i: usize, k: usize| {
        let u = -1.0 + i as f64 / 20.0;
        let wide = 1.0 - 0.35 * u * u;
        let [y, z] = [[-26.0, 0.0], [26.0, 0.0], [26.0, 9.0], [0.0, 30.0], [-26.0, 9.0]][k % 5];
        [240.0 * u, y * wide, z * (1.0 - 0.1 * u * u)]
    };
    (0..40).for_each(|i| (0..5).for_each(|k| b.add_bent(&[at(i, k), at(i + 1, k), at(i + 1, k + 1), at(i, k + 1)])));
    // Its two ends face the way its sides do: with them the other way round, a place next to an end counts as outside.
    b.add_outline(&(0..5).rev().map(|k| at(40, k)).collect::<Vec<_>>()).unwrap();
    b.add_outline(&(0..5).map(|k| at(0, k)).collect::<Vec<_>>()).unwrap();
    vec![("a spindle", turned(&spindle, 32)), ("a long pill", pill(300.0, 25.0, 36, 10)), ("a hall under a ridge", b.done().mesh("a hall").unwrap())]
}

/// Somebody whose middle is 3 ft over the floor goes level from a place, their feet on whatever floor the game finds under them, up as well as down. Where they are stopped, if they are.
pub(super) fn walks(d: &Arc<Design>, from: &Vec3, way: &Vec2, far: f64) -> Option<Vec3> {
    let mut p = *from;
    for _ in 0..(far / 0.05) as usize {
        let q = add(&p, &[way[0] * 0.05, way[1] * 0.05, 0.0]);
        if path_blocked(d, &p, &q, flight_state()).unwrap() {
            return Some(p);
        }
        let up = height_above_floor(d, &q, flight_state(), None).unwrap();
        p = add(&q, &[0.0, 0.0, if up > 0.0 { 3.0 - up } else { 0.0 }]);
    }
    None
}

/// Whatever the size of a part, nothing of its space is outside, and whoever walks up to a wall in it is stopped as far from the hull as was asked for.
#[test]
fn with_gravity_a_long_hull_keeps_people_in() {
    let inset = 2.35;
    for (what, m) in long_hulls() {
        let s = filled_of(&m, inset, Some(DOWN), None).unwrap().unwrap_or_else(|why| panic!("{what}: {}", refusal(&why, "it")));
        for x in &s.shells {
            let near = nearest(&x.faces, &m);
            assert!(near >= 0.0, "{what}: {} hangs out", x.key);
        }
        let all: Vec<(Arc<Mesh>, bool)> = split_wide(s.shells, WALKED_FACES.quiet).unwrap().into_iter().map(|s| (s.faces, true)).collect();
        let skin = skin_of_faces(&m).unwrap();
        let mut stood = 0;
        for d in orders(&all).map(|l| ship(&m, &l, &[])) {
            for x in [-150.3, -60.7, 0.4, 90.6] {
                // The middle of somebody who stands on the hull's bottom there, where the hull is high enough for one.
                let low = [x, 0.3, if what == "a hall under a ridge" { 3.5 } else { 0.0 }];
                let up = height_above_floor(&d, &low, flight_state(), None).unwrap();
                if up == 0.0 {
                    continue;
                }
                stood += 1;
                let from = add(&low, &[0.0, 0.0, 3.0 - up]);
                for deg in (0..360).step_by(20).map(|a| (f64::from(a) + 3.0).to_radians()) {
                    let Some(end) = walks(&d, &from, &[cos(deg), sin(deg)], 60.0) else {
                        // Only along it does nobody come to a wall in 60 ft.
                        assert!(sin(deg).abs() < 0.8, "{what}: not stopped from {from:?} at {deg}");
                        continue;
                    };
                    assert!(is_inside_stored_faces(&m, &end) && skin_distance(&skin, &end, 9.0) > 0.6 * inset, "{what}: out at {end:?}");
                }
            }
        }
        assert!(stood >= 9, "{what}: hardly a place to stand");
    }
}

/// Whoever comes in over the floor, out of a hallway, comes down onto the hull and along it to the floor, and is at no place far over it. From the floor nobody gets up there.
#[test]
fn who_comes_in_over_the_floor_comes_down_to_the_hull() {
    let r = 40.0;
    let m = pill(r, r, 48, 12);
    let s = filled_of(&m, 2.35, Some(DOWN), None).unwrap().unwrap_or_else(|why| panic!("{}", refusal(&why, "it")));
    let all: Vec<(Arc<Mesh>, bool)> = split_wide(s.shells, WALKED_FACES.quiet).unwrap().into_iter().map(|s| (s.faces, true)).collect();
    for d in orders(&all).map(|l| ship(&m, &l, &[])) {
        for deg in (0..360).step_by(15).map(|a| (f64::from(a) + 2.0).to_radians()) {
            let out = |far: f64, z: f64| [far * cos(deg), far * sin(deg), z];
            let hull = |far: f64| -(r * r - far * far).sqrt();
            let mut last = f64::INFINITY;
            for i in 0..=130 {
                let far = 34.0 - f64::from(i) * 0.1;
                let p = out(far, -10.0);
                let feet = p[2] - height_above_floor(&d, &p, flight_state(), None).unwrap();
                assert!(feet - hull(far) < 9.0, "{} ft over the hull {far} ft out at {deg}", feet - hull(far));
                assert!(feet < last + 0.1, "it goes up again {far} ft out at {deg}");
                last = feet;
            }
            assert!(last - hull(21.0) < 1.0, "on the floor in the end");
            let end = walks(&d, &out(2.0, hull(2.0) + 3.0), &[cos(deg), sin(deg)], 60.0).expect("the hull is there");
            let (far, feet) = ((end[0] * end[0] + end[1] * end[1]).sqrt(), end[2] - 3.0);
            assert!(far > 20.0 && far < 29.0 && feet - hull(far) < 1.0, "from the floor one gets to {far} ft out and {} over the hull at {deg}", feet - hull(far));
        }
    }
}

/// Whoever goes level through a round hull, at any height, is in the room all the way to its side: between the space over the floor and what lies along the hull there is no gap.
#[test]
fn with_gravity_the_space_in_a_round_hull_is_whole() {
    let r = 40.0;
    let s = filled_of(&pill(r, r, 48, 12), 2.35, Some(DOWN), None).unwrap().unwrap_or_else(|why| panic!("{}", refusal(&why, "it")));
    let skins: Vec<_> = s.shells.iter().map(|x| skin_of_faces(&x.faces).unwrap()).collect();
    for deg in (0..360).step_by(30).map(|a| (f64::from(a) + 4.0).to_radians()) {
        for z in (0..50).map(|i| -34.3 + 0.7 * f64::from(i)) {
            let there: Vec<bool> = (0..200).map(|i| 20.0 + 0.1 * f64::from(i)).map(|far| skins.iter().any(|s| skin_winding(s, &[far * cos(deg), far * sin(deg), z], false).abs() > 0.5)).collect();
            let Some(last) = there.iter().rposition(|x| *x) else { continue };
            let gap = there[..last].iter().position(|x| !*x);
            assert!(gap.is_none(), "in no space {} ft out at {deg}, z {z}", 20.0 + 0.1 * gap.unwrap_or(0) as f64);
        }
    }
}

// ------------------------------------------------------------------ in several pieces

/// Ten platforms in a pill of 60 by 40 m: outlines from the pill's middle, and heights.
fn platforms() -> Vec<(Vec<Vec2>, f64)> {
    let rect = |[a, b, c, d]: [f64; 4]| vec![[a, b], [c, b], [c, d], [a, d]];
    let askew = |o: Vec<Vec2>, at: Vec2, deg: f64| -> Vec<Vec2> {
        let (c, s) = (cos(deg.to_radians()), sin(deg.to_radians()));
        o.into_iter().map(|[x, y]| [at[0] + x * c - y * s, at[1] + x * s + y * c]).collect()
    };
    vec![
        (rect([-4.0, -63.0, 4.0, -7.0]), -5.6),
        (rect([12.0, -32.0, 30.0, -2.0]), -5.6),
        (rect([-6.0, -42.0, 8.0, -12.0]), 12.4),
        (askew(rect([-9.0, -12.0, 9.0, 12.0]), [-36.0, 2.0], 30.0), -12.6),
        (vec![[34.0, 8.0], [64.0, 8.0], [64.0, 18.0], [46.0, 18.0], [46.0, 34.0], [34.0, 34.0]], 1.4),
        (rect([-30.0, -12.0, 0.0, 14.0]), -39.6),
        (rect([-18.0, -6.0, 12.0, 14.0]), 37.4),
        ((0..8).map(|k| (f64::from(k) + 0.5) * PI / 4.0).map(|a| [-62.0 + 10.0 * cos(a), 18.0 + 10.0 * sin(a)]).collect(), 15.4),
        (rect([36.0, 4.0, 60.0, 30.0]), -24.6),
        (rect([70.0, -16.0, 78.0, -8.0]), -8.6),
    ]
}

const GRAVITY_FT: f64 = 3.937;

/// An outline with each side moved in.
fn drawn_in(o: &[Vec2], by: f64) -> Vec<Vec2> {
    let n = o.len();
    let out = |a: &Vec2, b: &Vec2| unit_div(&[b[1] - a[1], a[0] - b[0], 0.0]);
    (0..n).map(|i| {
        let (p, q) = (out(&o[(i + n - 1) % n], &o[i]), out(&o[i], &o[(i + 1) % n]));
        let k = by / (1.0 + p[0] * q[0] + p[1] * q[1]);
        [o[i][0] - k * (p[0] + q[0]), o[i][1] - k * (p[1] + q[1])]
    }).collect()
}

struct Ten {
    hull: Arc<Mesh>,
    form: Arc<Mesh>,
    holes: Vec<Arc<Mesh>>,
    /// The form with the holes, as one shell and hollows.
    whole: Arc<Mesh>,
    own: Vec<Arc<Mesh>>,
    outlines: Vec<(Vec<Vec2>, f64)>,
}

fn ten() -> Ten {
    let hull = pill(98.4, 65.6, 48, 12);
    let form = space(&hull, None, None).shells[0].faces.clone();
    let outlines = platforms();
    let holes: Vec<Arc<Mesh>> = outlines.iter().map(|(o, z)| raised(&drawn_in(o, 0.05), z - 1.0, z + GRAVITY_FT - 0.05)).collect();
    // The first goes out through the side; the others hang free.
    let mut whole = boolean_faces(&form, &holes[0], BooleanMode::Difference, &BooleanOptions::default()).unwrap().faces;
    for h in &holes[1..] {
        whole = both(&[&whole, &reverse_facing(h)]);
    }
    let own = outlines.iter().map(|(o, z)| raised(o, *z, z + GRAVITY_FT)).collect();
    Ten { hull, form, holes, whole, own, outlines }
}

fn split(m: &Arc<Mesh>) -> Vec<Arc<Mesh>> {
    split_wide(vec![Shell { key: "in".to_owned(), faces: m.clone() }], WALKED_FACES.quiet).unwrap().into_iter().map(|s| s.faces).collect()
}

/// An outline like the edge of a comb.
fn comb(teeth: usize) -> Vec<Vec2> {
    let mut o: Vec<Vec2> = vec![[0.0, 0.0], [10.0 * teeth as f64, 0.0]];
    for i in (0..teeth).rev() {
        let x = 10.0 * i as f64;
        o.extend([[x + 10.0, 30.0], [x + 5.0, 30.0], [x + 5.0, 20.0], [x, 20.0]]);
    }
    o.dedup();
    o
}

#[test]
fn a_space_of_64_is_left_alone() {
    let m = pill(40.0, 30.0, 12, 2);
    assert!(f64::from(m.faces()) <= WALKED_FACES.quiet, "{}", m.faces());
    let s = split_wide(vec![Shell { key: "in".to_owned(), faces: m.clone() }], WALKED_FACES.quiet).unwrap();
    assert!(s.len() == 1 && Arc::ptr_eq(&s[0].faces, &m) && s[0].key == "in");
}

#[test]
fn no_part_over_64() {
    let t = ten();
    for (what, m) in [("a form", &t.form), ("ten platforms", &t.whole), ("a comb", &raised(&comb(14), 0.0, 12.0)), ("a fine pill", &pill(40.0, 20.0, 24, 4))] {
        let l = split(m);
        assert!(l.iter().all(|p| f64::from(p.faces()) <= WALKED_FACES.quiet && open_edges(p).is_empty()), "{what}: {:?}", l.iter().map(|p| p.faces()).collect::<Vec<_>>());
    }
}

#[test]
fn no_more_than_five_for_140_faces() {
    let m = raised(&comb(14), 0.0, 12.0);
    assert!((130..=150).contains(&m.faces()), "{}", m.faces());
    let l = split(&m);
    assert!(l.len() <= 5, "{:?}", l.iter().map(|p| p.faces()).collect::<Vec<_>>());
}

#[test]
fn ten_platforms_in_six_pieces() {
    let l = split(&ten().whole);
    assert!(l.len() <= 6, "{:?}", l.iter().map(|p| p.faces()).collect::<Vec<_>>());
}

#[test]
fn every_place_is_in_one_of_them() {
    let t = ten();
    let l = split(&t.whole);
    let mut chance = Chance(5);
    let (mut there, mut missed, mut beyond) = (0, vec![], vec![]);
    for _ in 0..20_000 {
        let p = chance.within(&round(&t.form));
        let wanted = is_inside_stored_faces(&t.form, &p) && !t.holes.iter().any(|h| is_inside_stored_faces(h, &p));
        let held = l.iter().any(|m| is_inside_stored_faces(m, &p));
        there += usize::from(wanted);
        if wanted && !held {
            missed.push(p);
        }
        if held && !wanted {
            beyond.push(p);
        }
    }
    assert!(there > 5000 && missed.is_empty(), "{} of {there} places are in no piece: {:?}", missed.len(), missed.first());
    // A piece's lower end may go into a platform's place by the little that keeps it apart from its neighbor's.
    assert!(beyond.len() < 20, "{} places are outside: {:?}", beyond.len(), beyond.first());
    let sum: f64 = l.iter().map(signed_volume).sum();
    let whole = signed_volume(&t.whole);
    assert!(sum >= whole && sum < 1.01 * whole, "{sum} of {whole}");
}

#[test]
fn nobody_is_lifted_at_a_cut() {
    /// How high somebody's middle stands: who is nearer to a floor than this is put up on it.
    const STANDS_FT: f64 = 2.95;
    let t = ten();
    let pieces = split(&t.whole);
    let boxes: Vec<Bounds> = pieces.iter().map(round).collect();
    // Where two pieces hold one place.
    let pairs: Vec<Bounds> = (0..pieces.len())
        .flat_map(|i| (0..i).map(move |j| (i, j)))
        .map(|(i, j)| Bounds { min: [0, 1, 2].map(|k| boxes[i].min[k].max(boxes[j].min[k])), max: [0, 1, 2].map(|k| boxes[i].max[k].min(boxes[j].max[k])) })
        .filter(|b| (0..3).all(|k| b.min[k] < b.max[k]))
        .collect();
    // The heights at which pieces end below: at a level cut and over a platform.
    let ends: Vec<f64> = pieces.iter().flat_map(|m| mesh_tris(m).filter(|t| tri_normal(t)[2] < -1.0 + 1e-9).map(|t| t[0][2]).collect::<Vec<_>>()).collect();
    // The floor that is really there: a platform's, or the form's own.
    let floor = |p: &Vec3| {
        let under = t.outlines.iter().zip(&t.own).filter(|((_, z), m)| *z <= p[2] && is_inside_stored_faces(m, &[p[0], p[1], z + 1.0])).map(|((_, z), _)| *z);
        let (mut a, mut b) = (p[2], p[2] - 200.0);
        for _ in 0..40 {
            let m = (a + b) / 2.0;
            if is_inside_stored_faces(&t.form, &[p[0], p[1], m]) { a = m } else { b = m }
        }
        under.fold(a, f64::max)
    };
    let spaces: Vec<(Arc<Mesh>, bool)> = pieces.iter().map(|m| (m.clone(), false)).chain(t.own.iter().map(|m| (m.clone(), true))).collect();
    let ships = orders(&spaces).map(|l| ship(&t.hull, &l, &[]));
    let mut chance = Chance(11);
    let (mut asked, mut flown) = (0, 0);
    while asked < 3000 {
        let b = &pairs[(chance.next() * pairs.len() as f64) as usize];
        let mut p = chance.within(b);
        if chance.next() < 0.75 {
            p[2] = ends[(chance.next() * ends.len() as f64) as usize] + STANDS_FT * chance.next();
        }
        if pieces.iter().filter(|m| is_inside_stored_faces(m, &p)).count() < 2 || p[2] - floor(&p) < STANDS_FT {
            continue;
        }
        asked += 1;
        for d in &ships {
            let h = height_above_floor(d, &p, flight_state(), None).unwrap();
            assert!(h > STANDS_FT - 0.05, "at {p:?} one is lifted: a floor {h} ft under one, and the true one is {} ft", p[2] - floor(&p));
        }
        // 120 of them are flown through, level and low over the cut.
        let way = unit_div(&[chance.next() - 0.5, chance.next() - 0.5, 0.1 * (chance.next() - 0.5)]);
        let (from, to) = (add_scaled(&p, &way, -3.0), add_scaled(&p, &way, 3.0));
        let free = (0..=60).map(|i| lerp(&from, &to, f64::from(i) / 60.0)).all(|q| is_inside_stored_faces(&t.form, &q) && !t.holes.iter().any(|h| is_inside_stored_faces(h, &q)));
        if free && flown < 120 {
            flown += 1;
            ships.iter().for_each(|d| assert_eq!(stopped(d, &from, &to), None, "from {from:?} to {to:?}"));
        }
    }
    assert_eq!(flown, 120);
    // The largest step between two ends is still well within what they overlap a platform's own space by.
    assert!(STAGGER_FT * 2.0 < 0.05);
}

// ------------------------------------------------------------------ another hull part in it

#[test]
fn a_beam_through_the_room_stops_people_and_its_doorway_does_not() {
    let hull = pill(98.4, 65.6, 48, 12);
    let s = space(&hull, None, None);
    // Across the room, 8 ft thick, with a way through it.
    let beam = boolean_faces(&a_box([-4.0, -90.0, -20.0], [4.0, 90.0, 20.0]), &a_box([-6.0, -4.0, -5.0], [6.0, 4.0, 4.0]), BooleanMode::Difference, &BooleanOptions::default()).unwrap().faces;
    let shells: Vec<&Arc<Mesh>> = s.shells.iter().map(|s| &s.faces).collect();
    let sheet = sheet_of(&beam, Some(&beam), &shells).unwrap().unwrap();
    assert!(over(&sheet).iter().all(|p| p[1].abs() < 65.6), "none of it is outside the room");
    assert!(sheet.faces() < 40, "{} faces", sheet.faces());
    let pieces: Vec<(Arc<Mesh>, bool)> = split_wide(s.shells.clone(), WALKED_FACES.quiet).unwrap().into_iter().map(|s| (s.faces, false)).collect();
    for l in orders(&pieces) {
        let d = ship(&hull, &l, std::slice::from_ref(&sheet));
        for (y, z) in [(-30.0, 3.1), (17.3, -12.0), (25.0, 11.7), (0.3, 12.0), (0.3, -12.0)] {
            for way in [1.0, -1.0] {
                // Off the round numbers: a step that begins on a face's own plane is stopped wherever that face is.
                let at = stopped(&d, &[-30.003 * way, y, z], &[30.0 * way, y, z]);
                assert!(at.is_some_and(|p| (p[0] * way + 4.0).abs() < 0.03), "at y {y} and z {z}: {at:?}");
            }
        }
        assert_eq!(stopped(&d, &[-30.003, 0.3, -0.4], &[30.0, 0.3, -0.4]), None, "through its doorway");
    }
    let away = a_box([200.0, 0.0, 0.0], [210.0, 10.0, 10.0]);
    assert!(sheet_of(&away, Some(&away), &shells).unwrap().is_none());
}

// ------------------------------------------------------------------ the record

#[test]
fn the_kind_is_read_and_written() {
    let file = r#"{"kind":"filled","of":[25],"insetFt":0.6562}"#;
    let filled = Space::Filled { of: vec![PartId(25)], inset_ft: 0.6562 };
    assert_eq!(read_space(Some(&parse(file).unwrap()), "walked"), Ok(filled.clone()));
    for wrong in [r#"{"kind":"filled","of":[25]}"#, r#"{"kind":"filled","of":[25],"insetFt":-1}"#, r#"{"kind":"filled","of":25,"insetFt":1}"#, r#"{"kind":"filled","of":[25],"insetFt":1,"at":[0,0,0]}"#] {
        assert!(read_space(Some(&parse(wrong).unwrap()), "walked").is_err(), "{wrong}");
    }
    // In a room's record, there and back.
    let s = ship_of([-20.0; 3], [20.0; 3], &[made("box", "Hall", [10.0, 10.0, 8.0], &at([0.0; 3]))]);
    let e = rooms(&s);
    let (key, r) = e.rooms.iter().next().unwrap();
    let mut next: RoomsEntry = (*e).clone();
    next.rooms.insert(key.clone(), Arc::new(RoomRecord { seen: Space::Hull { ids: vec![PartId(25)], at: [0.0; 3] }, walked: Walked::Space(Box::new(filled.clone())), ..(**r).clone() }));
    let text = write_companion(&Arc::new(Companion { rooms: Some(Arc::new(next)), ..(**s.companion()).clone() }), None);
    let back = read_companion(&text).unwrap();
    assert!(back.unused.is_none(), "{text}");
    assert_eq!(back.rooms.as_ref().unwrap().rooms.get(key).unwrap().walked, Walked::Space(Box::new(filled)));
    assert_eq!(write_companion(&back, None), text);
}
