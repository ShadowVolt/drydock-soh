// SPDX-License-Identifier: MIT
//! Rooms whose floor is a piece of terrain: a mesh of thousands of triangles with terraces, ramps and a stream bed, under a flat roof.

use crate::format::errors::SohError;
use crate::interior::columns::LOOKED;
use crate::interior::fit::{fit_walked, FitTrouble, CELL_FT, FIT_DEFAULTS};
use crate::interior::shape::shell_fault;
use crate::mesh::{Mesh, MeshBuilder};
use crate::vec3::Vec3;
use std::sync::Arc;

pub type T = [Vec3; 3];

fn sm(a: f64, b: f64, v: f64) -> f64 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The ground's height at a place: east of the middle terraces 13 ft high with a ramp every 240 ft, west of it a stream bed, and all of it in waves.
pub fn ground(x: f64, y: f64) -> f64 {
    let mut h = 5.0 * (x / 47.0 + 1.0).sin() * (y / 61.0).sin();
    for k in 0..6 {
        let edge = 40.0 + 96.0 * f64::from(k) + 9.0 * (y / 55.0).sin();
        let (steep, ramp) = (sm(edge, edge + 8.0, x), ((x - edge + 32.0) / 72.0).clamp(0.0, 1.0));
        let on = 1.0 - sm(9.0, 14.0, ((y + 120.0).rem_euclid(240.0) - 120.0).abs());
        h += 13.0 * (steep + (ramp - steep) * on);
    }
    h - 6.0 * (1.0 - sm(14.0, 26.0, (x + 60.0 + 20.0 * (y / 70.0).sin()).abs()))
}

/// A room of `n` by `n` squares of `step` feet, the ground's middle at the origin: its ground, walls and roof, counterclockwise seen from the room.
pub fn valley(n: usize, step: f64) -> Vec<T> {
    let at = |i: usize| (i as f64 - n as f64 / 2.0) * step;
    let p = |i: usize, j: usize| -> Vec3 { [at(i), at(j), ground(at(i), at(j))] };
    let roof = 40.0 + (0..=n).flat_map(|j| (0..=n).map(move |i| (i, j))).map(|(i, j)| p(i, j)[2]).fold(f64::NEG_INFINITY, f64::max);
    let up = |q: Vec3| -> Vec3 { [q[0], q[1], roof] };
    let mut out = vec![];
    for (i, j) in (0..n).flat_map(|j| (0..n).map(move |i| (i, j))) {
        let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1));
        out.extend([[a, b, c], [a, c, d]]);
    }
    // The walls, each with the room on its left as one goes round.
    for k in 0..n {
        for (a, b) in [(p(k, 0), p(k + 1, 0)), (p(n, k), p(n, k + 1)), (p(n - k, n), p(n - k - 1, n)), (p(0, n - k), p(0, n - k - 1))] {
            out.extend([[b, a, up(a)], [b, up(a), up(b)]]);
        }
    }
    let (a, b, c, d) = (up(p(0, 0)), up(p(n, 0)), up(p(n, n)), up(p(0, n)));
    out.extend([[a, c, b], [a, d, c]]);
    out
}

pub fn mesh_of(t: &[T]) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(t.len(), t.len());
    for t in t {
        // The game's winding: clockwise from the side that shows.
        for p in [t[2], t[1], t[0]] {
            b.corner(p, [0.0, 0.0, 1.0], [0.0; 2], &[0]);
        }
        b.face(1, &[0], &[], None);
    }
    b.finish(None)
}

/// The height of the lowest face over or under a place.
fn lowest(t: impl Iterator<Item = T>, at: &Vec3) -> Option<f64> {
    t.filter_map(|[a, b, c]| {
        let side = |p: &Vec3, q: &Vec3| (q[0] - p[0]) * (at[1] - p[1]) - (q[1] - p[1]) * (at[0] - p[0]);
        let [u, v, w] = [side(&b, &c), side(&c, &a), side(&a, &b)];
        let all = u + v + w;
        (all.abs() > 1e-9 && [u, v, w].iter().all(|x| x / all >= -1e-9)).then(|| (u * a[2] + v * b[2] + w * c[2]) / all)
    })
    .min_by(f64::total_cmp)
}

fn faces_of(m: &Mesh) -> impl Iterator<Item = T> + '_ {
    m.shape.pos.view().tris().map(|t| t.map(|p| *p))
}

/// The work of a fit hangs on how large its floor is, not on that times how many corners it gets: each cell is looked at some dozens of times, and
/// was at hundreds of corners twice in each of seven rounds.
#[test]
fn the_work_of_a_fit_grows_with_its_floor_alone() -> Result<(), SohError> {
    for n in [12, 22] {
        LOOKED.with(|l| l.set(0));
        let t = valley(n, 8.0);
        let f = fit_walked(&mesh_of(&t), &FIT_DEFAULTS, CELL_FT, &mut |_, _| true)?;
        let cells = (n as f64 * 8.0 / CELL_FT).powi(2);
        let looks = LOOKED.with(std::cell::Cell::get) as f64 / cells;
        println!("{n} by {n}: {looks:.0} looks a cell, {:.2} ft off", f.floor_error_ft);
        assert!(looks < 500.0, "{n} by {n}: {looks:.0} looks a cell");
    }
    Ok(())
}

/// A terrain larger than anything that ever got an answer gets one, and with it how far the floor is off, and where that is.
#[test]
fn a_large_terrain_is_fitted_and_says_where_it_is_off() -> Result<(), SohError> {
    let t = valley(47, 8.0);
    let f = fit_walked(&mesh_of(&t), &FIT_DEFAULTS, CELL_FT, &mut |_, _| true)?;
    assert!(f.shells.len() == 1 && f.kept_share > 0.9, "{} shells, {}", f.shells.len(), f.kept_share);
    assert!(shell_fault(&f.shells[0].faces).is_none());
    let at = f.floor_error_at.expect("a floor that is off is off somewhere");
    let (model, floor) = (lowest(t.iter().copied(), &at), lowest(faces_of(&f.shells[0].faces), &at));
    println!("{:.2} ft off at {at:?}: the ground {model:?}, the floor {floor:?}, {:?}", f.floor_error_ft, f.poor);
    assert!((model.unwrap() - at[2]).abs() < 1e-6, "the place is on the ground");
    assert!(((floor.unwrap() - at[2]).abs() - f.floor_error_ft).abs() < 1e-6, "and the floor is as far off there as is said");
    assert!(f.floor_error_ft > 0.5 && f.poor.contains(&FitTrouble::RoughFloor), "one space of a few hundred corners can't follow it, and says so");
    Ok(())
}

/// More faces over one another than there is memory for are refused before there is any work done.
#[test]
fn too_many_faces_over_one_another_are_refused() {
    let mut t = vec![];
    for k in 0..45 {
        let (w, z) = (450.0, 10.0 * f64::from(k));
        let (a, b, c, d) = ([-w, -w, z], [w, -w, z], [w, w, z], [-w, w, z]);
        t.extend([[a, b, c], [a, c, d]]);
        t.extend([[a, b, c], [a, c, d]].map(|[a, b, c]| [c, b, a].map(|p| [p[0], p[1], p[2] + 8.0])));
    }
    let mut heard = 0.0_f64;
    let r = fit_walked(&mesh_of(&t), &FIT_DEFAULTS, CELL_FT, &mut |k, _| {
        heard = heard.max(k);
        true
    });
    assert!(r.is_err_and(|e| e.message.starts_with("this model is too large")));
    assert!(heard < 0.25, "{heard}");
}

/// A flat face over the whole of a room `x` by `y` feet half size, seen from over it (`up`) or from under it.
fn flat(x: f64, y: f64, z: f64, up: bool) -> [T; 2] {
    let (a, b, c, d) = ([-x, -y, z], [x, -y, z], [x, y, z], [-x, y, z]);
    if up { [[a, b, c], [a, c, d]] } else { [[a, c, b], [a, d, c]] }
}

/// Whether a fit gets past the counting, which is where a model is refused for its size: it is stopped there.
fn past_the_count(t: &[T]) -> Result<(), String> {
    match fit_walked(&mesh_of(t), &FIT_DEFAULTS, CELL_FT, &mut |k, _| k < 0.5) {
        Err(e) if e.message == crate::given::stopped().message => Ok(()),
        Err(e) => Err(e.message),
        Ok(_) => Err("not stopped".to_owned()),
    }
}

/// A closed hangar with a deck plate over its floor is fitted however large it is, though its columns don't pair up anywhere.
#[test]
fn a_large_hangar_with_a_deck_plate_is_not_refused() {
    let (x, y) = (1150.0, 115.0);
    let mut t = vec![];
    t.extend(flat(x, y, 0.0, true));
    t.extend(flat(x, y, 0.5, true));
    t.extend(flat(x, y, 40.0, false));
    let (a, b, c, d) = ([-x, -y, 0.0], [x, -y, 0.0], [x, y, 0.0], [-x, y, 0.0]);
    for (p, q) in [(a, b), (b, c), (c, d), (d, a)] {
        let up = |p: Vec3| -> Vec3 { [p[0], p[1], 40.0] };
        t.extend([[q, p, up(p)], [q, up(p), up(q)]]);
    }
    assert_eq!(past_the_count(&t), Ok(()));
}

/// Decks over one another with more standing places than there is memory for are refused by their count: of 900 by 900 ft, six are and
/// five aren't.
#[test]
fn too_many_decks_at_once_are_refused() {
    let decks = |n: u32| -> Vec<T> { (0..n).flat_map(|k| [flat(450.0, 450.0, 10.0 * f64::from(k), true), flat(450.0, 450.0, 10.0 * f64::from(k) + 8.0, false)]).flatten().collect() };
    assert_eq!(past_the_count(&decks(5)), Ok(()));
    let six = past_the_count(&decks(6)).unwrap_err();
    assert!(six.starts_with("this model has too many decks"), "{six}");
}
