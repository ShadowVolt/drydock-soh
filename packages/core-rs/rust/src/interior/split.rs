// SPDX-License-Identifier: MIT
//! Walked spaces of many faces cut into several, since the game takes 64 faces a part well and more badly. A space is cut along flat planes through heights at which it has corners,
//! the one first that leaves the fewest faces, and each half goes a hair past the plane, so that people step from one to the other. What touches nothing, as the place of a platform
//! that stands free, stays in its piece as a shell of its own: the game counts the faces under a place, so that is right for it
//! (OpenShoresMain@3ec0212 src/lib/math/auscface.cpp:3995-4026).
//!
//! **Lower ends.** Where two pieces stand side by side, one ends a little lower at every lower end. The game looks for the floor from walked space to walked space and gives up when it
//! comes back to the one it was in just before (OpenShoresMain@3ec0212 src/lib/data/designs/auscdesign.cpp:2929-2998). Over a cut both hold the place, so if both ended at one
//! height it would stop there, take that for the floor, and lift whoever is near it (OpenShoresMain@3ec0212 src/lib/atom/entities/base/daatom.cpp:627-655). Which it asks first is chance.

use super::costs::PATCH_OVERLAP_FT;
use super::filled::corner_move;
use super::kept::{Print, PrintKept};
use super::shape::Shell;
use super::solid::{Build, Solid};
use super::solids::directions;
use crate::format::errors::SohError;
use crate::mesh::Mesh;
use crate::vec3::{add, box_of, dot, scale, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// How much lower one of two pieces side by side ends.
pub(super) const STAGGER_FT: f64 = 0.02;
/// What holds less than this is no place to be, in cubic feet.
const CRUMB: f64 = 0.01;
/// A cut goes past a side that lies along it by the overlap or by this much, so that no thin leaf is left.
const LEAF_FT: f64 = 0.75;
/// The least share of a piece's length on either side of a cut.
const LEAST_SIDE: f64 = 0.05;
/// How many heights a direction is tried at, and how many of the cuts that look best are made to see.
const HEIGHTS: usize = 32;
const MADE: usize = 6;
/// How many first cuts are followed to the end where the best looking one leaves more than one piece over the fewest there could be.
const FOLLOWED: usize = 3;
/// Cuts one after another.
const DEEPEST: usize = 7;

/// The same space in shells of `most` faces or fewer each, those that have as few already as they are.
pub(super) fn split_wide(shells: Vec<Shell>, most: f64) -> Result<Vec<Shell>, SohError> {
    split_under(shells, most, &[0.0, 0.0, 1.0])
}

/// The same for a room whose down isn't its own frame's: the lower ends are those against `up`.
pub(super) fn split_under(shells: Vec<Shell>, most: f64, up: &Vec3) -> Result<Vec<Shell>, SohError> {
    static SPLIT: PrintKept<Arc<Vec<Arc<Mesh>>>> = PrintKept::new(256);
    let mut out = vec![];
    for s in shells {
        if f64::from(s.faces.faces()) <= most {
            out.push(s);
            continue;
        }
        let mut print = Print::new();
        s.faces.shape.pos.view().iter().chain([up]).for_each(|p| print.near(p));
        print.put(most);
        let pieces = SPLIT.get_or(print.0, || pieces_of(&s.faces, most as usize, up).map(Arc::new))?;
        for (i, faces) in pieces.iter().enumerate() {
            out.push(Shell { key: if i == 0 { s.key.clone() } else { format!("{} part {}", s.key, i + 1) }, faces: faces.clone() });
        }
    }
    Ok(out)
}

/// A piece with the cuts that made it: the plane, and the side of it that it is on.
#[derive(Clone)]
struct Part {
    solid: Solid,
    cuts: Vec<(Vec3, f64, bool)>,
}

/// The pieces of a space, the largest first. A flat area may come to a face more once it is made, so where one does the pieces are made a little smaller.
fn pieces_of(m: &Arc<Mesh>, most: usize, up: &Vec3) -> Result<Vec<Arc<Mesh>>, SohError> {
    let first = pieces_aimed(m, most, up)?;
    for spare in [2, 6] {
        if first.iter().any(|p| p.faces() as usize > most) {
            let l = pieces_aimed(m, most.saturating_sub(spare), up)?;
            if l.iter().all(|p| p.faces() as usize <= most) {
                return Ok(l);
            }
        }
    }
    Ok(first)
}

fn pieces_aimed(m: &Arc<Mesh>, most: usize, up: &Vec3) -> Result<Vec<Arc<Mesh>>, SohError> {
    let whole = Solid::of_mesh(m).tidy()?;
    let mut ways = vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for n in directions(m).into_iter().chain([*up]) {
        if !ways.iter().any(|w| dot(w, &n).abs() > 1.0 - 1e-6) {
            ways.push(n);
        }
    }
    let fewest = whole.faces.len().div_ceil(most) + 1;
    let all = Part { solid: whole, cuts: vec![] };
    let mut parts = vec![];
    for first in 0..FOLLOWED {
        let mut l = vec![];
        cut_up(all.clone(), most, &ways, first, &mut l);
        let wide = |l: &[Part]| l.iter().filter(|p| p.solid.faces.len() > most).count();
        if parts.is_empty() || (wide(&l), l.len()) < (wide(&parts), parts.len()) {
            parts = l;
        }
        if parts.len() <= fewest {
            break;
        }
    }
    let mut steps: Vec<usize> = vec![];
    for (i, p) in parts.iter().enumerate() {
        let taken: HashSet<usize> = (0..i).filter(|j| beside(p, &parts[*j], up)).map(|j| steps[j]).collect();
        steps.push((0..).find(|k| !taken.contains(k)).unwrap_or(0));
    }
    let mut out: Vec<Solid> = parts.iter().zip(steps).flat_map(|(p, k)| bodies(&if k == 0 { p.solid.clone() } else { lowered(&p.solid, up, STAGGER_FT * k as f64) })).collect();
    out.sort_by(|a, b| b.volume().total_cmp(&a.volume()));
    out.iter().map(|s| s.mesh("the walkable space")).collect()
}

/// Whether two pieces stand side by side: the first cut on whose two sides they are isn't level, and their boxes meet.
fn beside(a: &Part, b: &Part, up: &Vec3) -> bool {
    let upright = a.cuts.iter().zip(&b.cuts).find(|(x, y)| x.2 != y.2).is_some_and(|(x, _)| dot(&x.0, up).abs() < 0.999);
    let (Some(p), Some(q)) = (box_of(a.solid.corners()), box_of(b.solid.corners())) else { return false };
    upright && (0..3).all(|k| p.min[k] <= q.max[k] && q.min[k] <= p.max[k])
}

/// Cuts a piece until each has `most` faces, or no cut helps. `first`: which of the cuts to begin with, the best being 0; the best ones follow it.
fn cut_up(p: Part, most: usize, ways: &[Vec3], first: usize, out: &mut Vec<Part>) {
    let now = p.solid.faces.len();
    if now <= most || p.cuts.len() >= DEEPEST {
        out.push(p);
        return;
    }
    let mut made: Vec<(f64, Solid, Solid, Vec3, f64)> = vec![];
    for (n, d) in cuts_for(&p.solid, ways).into_iter().take(MADE) {
        // One that can't be made is left out: there are others.
        let half = |n: &Vec3, d: f64| p.solid.clip(n, d + PATCH_OVERLAP_FT / 2.0).and_then(|s| one_again(&s)).ok().filter(|s| s.volume() > CRUMB);
        let (Some(a), Some(b)) = (half(&n, d), half(&scale(&n, -1.0), -d)) else { continue };
        let (x, y) = (a.faces.len(), b.faces.len());
        if x.max(y) < now {
            made.push((cost_of(x, y), a, b, n, d));
        }
    }
    made.sort_by(|a, b| a.0.total_cmp(&b.0));
    if made.is_empty() {
        out.push(p);
        return;
    }
    let (_, a, b, n, d) = made.swap_remove(first.min(made.len() - 1));
    for (solid, side) in [(a, false), (b, true)] {
        let cuts = p.cuts.iter().copied().chain([(n, d, side)]).collect();
        cut_up(Part { solid, cuts }, most, ways, 0, out);
    }
}

fn cost_of(a: usize, b: usize) -> f64 {
    a.max(b) as f64 + a.min(b) as f64 / 2.0
}

/// A cut solid with flat areas that run on into the cut's own joined to it, and as few faces as there can be.
fn one_again(s: &Solid) -> Result<Solid, SohError> {
    let t = s.tidy()?;
    let mut b = Build::default();
    t.faces.iter().for_each(|f| b.add(&f.ring.iter().map(|i| t.at[*i as usize]).collect::<Vec<_>>()));
    b.done().tidy()
}

/// The planes a solid may be cut along, the best first, going by the faces that each would leave.
fn cuts_for(s: &Solid, ways: &[Vec3]) -> Vec<(Vec3, f64)> {
    // Each flat area's own border.
    let mut face: HashMap<(u32, u32), u32> = HashMap::new();
    for f in &s.faces {
        (0..f.ring.len()).for_each(|i| _ = face.insert((f.ring[i], f.ring[(i + 1) % f.ring.len()]), f.of));
    }
    let mut borders: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
    for f in &s.faces {
        for i in 0..f.ring.len() {
            let (a, b) = (f.ring[i], f.ring[(i + 1) % f.ring.len()]);
            if face.get(&(b, a)) != Some(&f.of) {
                borders.entry(f.of).or_default().push((a, b));
            }
        }
    }
    let used: HashSet<u32> = s.faces.iter().flat_map(|f| f.ring.iter().copied()).collect();
    let mut out: Vec<(f64, Vec3, f64)> = vec![];
    for n in ways {
        let off: Vec<f64> = s.at.iter().map(|p| dot(p, n)).collect();
        let mut at: Vec<f64> = used.iter().map(|i| off[*i as usize]).collect();
        at.sort_by(f64::total_cmp);
        at.dedup_by(|a, b| *a - *b < 1e-3);
        let (Some(lo), Some(hi)) = (at.first().copied(), at.last().copied()) else { continue };
        // Sides that lie along the cut.
        let along: Vec<f64> = s.faces.iter().filter(|f| dot(&f.n, n).abs() > 1.0 - 1e-6).map(|f| off[f.ring[0] as usize]).collect();
        let every = at.len().div_ceil(HEIGHTS);
        let mut tries: Vec<f64> = at.iter().step_by(every).flat_map(|z| [z - PATCH_OVERLAP_FT / 2.0, z + PATCH_OVERLAP_FT / 2.0]).collect();
        tries.extend(at.windows(2).filter(|w| w[1] - w[0] > 2.0 * LEAF_FT).map(|w| (w[0] + w[1]) / 2.0));
        let least = (LEAST_SIDE * (hi - lo)).max(2.0 * PATCH_OVERLAP_FT);
        for d in tries {
            if d < lo + least || d > hi - least || along.iter().any(|z| (z - d).abs() < LEAF_FT && (z - d).abs() > 0.51 * PATCH_OVERLAP_FT) {
                continue;
            }
            // What is left of an area of n corners is n less 2 triangles, two by two; the cut's own area has a corner on each edge it goes through.
            let (mut below, mut above, mut through) = (0, 0, 0);
            for l in borders.values() {
                let side = |i: &u32, up: bool| if up { off[*i as usize] > d - PATCH_OVERLAP_FT / 2.0 } else { off[*i as usize] < d + PATCH_OVERLAP_FT / 2.0 };
                for up in [false, true] {
                    let corners = l.iter().filter(|e| side(&e.0, up)).count();
                    let cut = l.iter().filter(|e| side(&e.0, up) != side(&e.1, up)).count();
                    if corners + cut > 2 {
                        *(if up { &mut above } else { &mut below }) += (corners + cut - 1) / 2;
                    }
                    if !up {
                        through += cut;
                    }
                }
            }
            let own = (through / 2).saturating_sub(1) / 2;
            out.push((cost_of(below + own, above + own), *n, d));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Of cuts a hair apart only the better one is made.
    let mut best: Vec<(Vec3, f64)> = vec![];
    for (_, n, d) in out {
        if !best.iter().any(|b| b.0 == n && (b.1 - d).abs() < 1e-3) {
            best.push((n, d));
        }
    }
    best
}

/// A piece with its flat lower ends `ft` lower. One at whose corner more than three sides meet stays: its neighbors would not stay flat, and only a hull's own round underside is
/// like that, with nothing under it.
fn lowered(s: &Solid, up: &Vec3, ft: f64) -> Solid {
    let mut meet: Vec<Vec<(u32, Vec3)>> = vec![vec![]; s.at.len()];
    for f in &s.faces {
        for i in &f.ring {
            let l = &mut meet[*i as usize];
            if !l.iter().any(|x| dot(&x.1, &f.n) > 1.0 - 1e-9) {
                l.push((f.of, f.n));
            }
        }
    }
    let lower = |n: &Vec3| dot(n, up) < -0.2;
    let by = |n: &Vec3, stays: bool| if stays || !lower(n) { 0.0 } else { -ft * dot(n, up) };
    let moves = |l: &[(u32, Vec3)], stays: &HashSet<u32>| corner_move(&l.iter().map(|(of, n)| (*n, by(n, stays.contains(of)))).collect::<Vec<_>>());
    let mut stays: HashSet<u32> = s.faces.iter().filter(|f| lower(&f.n) && f.ring.iter().any(|i| meet[*i as usize].len() > 3)).map(|f| f.of).collect();
    // Nor one that would drag a corner along a side that lies nearly level itself.
    let far: Vec<u32> = s.faces.iter().filter(|f| lower(&f.n) && f.ring.iter().any(|i| dot_self(&moves(&meet[*i as usize], &stays)) > 16.0 * ft * ft)).map(|f| f.of).collect();
    stays.extend(far);
    let mut out = s.clone();
    for (p, l) in out.at.iter_mut().zip(&meet) {
        if l.iter().any(|(of, n)| lower(n) && !stays.contains(of)) {
            *p = add(p, &moves(l, &stays));
        }
    }
    out
}

fn dot_self(a: &Vec3) -> f64 {
    dot(a, a)
}

/// The separate spaces of a cut solid, the largest first, each with the hollows in it.
pub(super) fn bodies(s: &Solid) -> Vec<Solid> {
    let (mut outer, hollows): (Vec<Solid>, Vec<Solid>) = s.separate().into_iter().partition(|s| s.volume() > 0.0);
    outer.retain(|s| s.volume() > CRUMB);
    outer.sort_by(|a, b| b.volume().total_cmp(&a.volume()));
    for h in hollows.into_iter().filter(|h| h.volume() < -CRUMB) {
        // The smallest that holds it.
        let round = h.corners().next().and_then(|p| outer.iter().rposition(|o| o.holds(p)));
        if let Some(o) = round.and_then(|i| outer.get_mut(i)) {
            o.faces.extend(h.faces);
        }
    }
    outer
}
