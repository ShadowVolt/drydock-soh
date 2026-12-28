// SPDX-License-Identifier: MIT
//! The lines over one face as a net: where they cross or touch they share a place, a stretch that has the same piece of the face
//! on both sides is left out, and what the rest part the face into comes as outlines.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use super::walk::{clockwise, key, sides_of, turn, On, Surface, Unit, Way};
use crate::build::cdt::orient;
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{inside2, SNAP_FT};
use crate::format::errors::SohError;
use crate::vec3::{area_twice, distance, distance2_to_segment, dot, lerp_weighted, sub, Vec2, Vec3};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// How often lines over one face are looked through for places they share. Each time only what the last one split can be new.
pub(super) const MOST_ROUNDS: usize = 64;

/// How far along the segment a place within SNAP_FT of it lies, as a share; None for one further off or beyond its ends.
pub(super) fn beside(p: &Vec3, a: &Vec3, b: &Vec3) -> Option<f64> {
    beside_by(p, a, b, SNAP_FT)
}

/// `beside` for a place within `by` of the segment.
pub(super) fn beside_by(p: &Vec3, a: &Vec3, b: &Vec3, by: f64) -> Option<f64> {
    if !(distance2_to_segment(p, a, b) < by * by) {
        return None;
    }
    let way = sub(b, a);
    Some(dot(&sub(p, a), &way) / dot(&way, &way)).filter(|t| *t > 0.0 && *t < 1.0)
}

/// Where two segments cross inside both, as a share of the first.
pub(super) fn crossing([a, b]: &[Vec2; 2], [c, d]: &[Vec2; 2]) -> Option<f64> {
    let (x, y) = (orient(c, d, a), orient(c, d, b));
    (x * y < 0.0 && orient(a, b, c) * orient(a, b, d) < 0.0).then(|| x / (x - y))
}

/// Gives the lines over each unit the places they share, and marks a step that then runs along an edge as one.
pub(super) fn share_places(s: &mut Surface<'_>, ways: &mut [Way], what: &str) -> Result<(), SohError> {
    along_edges(s, ways);
    let units: BTreeSet<u32> = ways.iter().flat_map(|w| w.over.iter().flatten().copied()).collect();
    for id in units {
        let Some(u) = s.unit(id) else { continue };
        let mut rounds = 0;
        while share_once(s, &u, ways, SNAP_FT).is_some() {
            along_edges(s, ways);
            rounds += 1;
            if rounds == MOST_ROUNDS {
                let at = ways.iter().find_map(|w| w.over.iter().position(|o| *o == Some(id)).map(|k| point_text(s.place(w.nodes[k]))));
                return Err(SohError::new(format!("{what}: the lines run too close together at {}", at.unwrap_or_default())));
            }
        }
    }
    Ok(())
}

pub(super) fn along_edges(s: &Surface<'_>, ways: &mut [Way]) {
    for w in ways {
        for k in 0..w.over.len() {
            if w.over[k].is_some() && s.shared_edge(w.nodes[k], w.nodes[k + 1]).is_some() {
                w.over[k] = None;
            }
        }
    }
}

/// One round over a unit: steps are split at places within `by` beside them, and if there are none, where two cross. Gives one of the
/// places put in a step, None where there was neither.
pub(super) fn share_once(s: &mut Surface<'_>, u: &Unit, ways: &mut [Way], by: f64) -> Option<u32> {
    let steps: Vec<(usize, usize, [u32; 2])> = ways.iter().enumerate().flat_map(|(w, x)| {
        (0..x.over.len()).filter(|k| x.over[*k] == Some(u.id)).map(move |k| (w, k, [x.nodes[k], x.nodes[k + 1]]))
    }).collect();
    let nodes: BTreeSet<u32> = steps.iter().flat_map(|x| x.2).collect();
    // For each step, the places to put in it, by how far along they are.
    let mut put: Vec<Vec<(f64, u32)>> = vec![vec![]; steps.len()];
    for ((_, _, [a, b]), put) in steps.iter().zip(&mut put) {
        put.extend(nodes.iter().filter(|n| *n != a && *n != b).filter_map(|n| beside_by(s.place(*n), s.place(*a), s.place(*b), by).map(|t| (t, *n))));
    }
    if put.iter().all(Vec::is_empty) {
        let nodes: Vec<u32> = nodes.into_iter().collect();
        let flat: Vec<[Vec2; 2]> = steps.iter().map(|x| x.2.map(|n| u.flat(s.place(n)))).collect();
        for i in 0..steps.len() {
            for j in i + 1..steps.len() {
                let ([a, b], [c, d]) = (steps[i].2, steps[j].2);
                if [c, d].contains(&a) || [c, d].contains(&b) {
                    continue;
                }
                let (Some(t), Some(r)) = (crossing(&flat[i], &flat[j]), crossing(&flat[j], &flat[i])) else { continue };
                let p = lerp_weighted(s.place(a), s.place(b), t);
                let n = s.nearest_by(&nodes, &p, by).unwrap_or_else(|| s.node_in_by(u.id, p, by));
                for (k, t, ends) in [(i, t, [a, b]), (j, r, [c, d])] {
                    if !ends.contains(&n) {
                        put[k].push((t, n));
                    }
                }
            }
        }
    }
    let mut any = None;
    // From the last on, so the numbers of the steps before stay.
    for ((w, k, _), mut l) in steps.into_iter().zip(put).rev() {
        l.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        l.dedup_by_key(|x| x.1);
        any = l.first().map(|x| x.1).or(any);
        let way = &mut ways[w];
        way.over.splice(k..k, l.iter().map(|_| Some(u.id)));
        way.nodes.splice(k + 1..k + 1, l.iter().map(|x| x.1));
    }
    any
}

/// The steps over a unit, each once, the lower place first.
pub(super) fn chords(ways: &[Way]) -> BTreeMap<u32, BTreeSet<[u32; 2]>> {
    let mut out: BTreeMap<u32, BTreeSet<[u32; 2]>> = BTreeMap::new();
    for w in ways {
        for (k, u) in w.over.iter().enumerate() {
            if let Some(u) = u {
                out.entry(*u).or_default().insert(key([w.nodes[k], w.nodes[k + 1]]));
            }
        }
    }
    out
}

/// Things joined two at a time.
#[derive(Default)]
struct Joined(HashMap<u32, u32>);

impl Joined {
    fn root(&mut self, k: u32) -> u32 {
        let mut r = k;
        while let Some(up) = self.0.get(&r).filter(|up| **up != r) {
            r = *up;
        }
        self.0.insert(k, r);
        r
    }

    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.root(a), self.root(b));
        self.0.insert(a.max(b), a.min(b));
    }
}

/// Of the lines over a unit, those that part it: the ones that lie on a way round. Any other has one piece on both its sides, as a
/// loose end has, or a single line from the outline to a hole. Each loop of the outline counts as one place.
pub(super) fn parting(s: &Surface<'_>, u: &Unit, chords: &BTreeSet<[u32; 2]>) -> Vec<[u32; 2]> {
    let mut place = Joined::default();
    u.sides().for_each(|[a, b]| place.join(a, b));
    for n in chords.iter().flatten() {
        if let On::Edge(e) = s.on(*n) {
            place.join(*n, e[0]);
        }
    }
    let ends: Vec<[u32; 2]> = chords.iter().map(|c| c.map(|n| place.root(n))).collect();
    let mut at: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (k, [a, b]) in ends.iter().enumerate() {
        at.entry(*a).or_default().push(k);
        at.entry(*b).or_default().push(k);
    }
    // Tarjan's bridges: a line is one where nothing reached over it leads back to before it.
    let mut order: HashMap<u32, (usize, usize)> = HashMap::new();
    let mut bridge = vec![false; ends.len()];
    for &start in at.keys() {
        if order.contains_key(&start) {
            continue;
        }
        order.insert(start, (order.len(), order.len()));
        // A place, the line it was reached by, and how many of its lines are done.
        let mut path: Vec<(u32, Option<usize>, usize)> = vec![(start, None, 0)];
        while let Some(top) = path.last_mut() {
            let (p, by, k) = *top;
            top.2 += 1;
            if let Some(&line) = at[&p].get(k) {
                if Some(line) == by {
                    continue;
                }
                let [a, b] = ends[line];
                let q = if a == p { b } else { a };
                if let Some(&(n, _)) = order.get(&q) {
                    if let Some(o) = order.get_mut(&p) {
                        o.1 = o.1.min(n);
                    }
                } else {
                    order.insert(q, (order.len(), order.len()));
                    path.push((q, Some(line), 0));
                }
                continue;
            }
            path.pop();
            if let (Some(line), Some(&(up, _, _))) = (by, path.last()) {
                let low = order[&p].1;
                bridge[line] = low > order[&up].0;
                if let Some(o) = order.get_mut(&up) {
                    o.1 = o.1.min(low);
                }
            }
        }
    }
    chords.iter().zip(bridge).filter(|x| !x.1).map(|x| *x.0).collect()
}

/// What the lines part a face into: for each piece its outer loop, then its holes and slits, in stored winding. `rings` is the
/// face's outline with every place on its sides in it. None where the walks round the pieces don't close, as for an outline that
/// crosses itself.
pub(super) fn pieces(rings: &[Vec<u32>], lines: &[[u32; 2]], flat: &dyn Fn(u32) -> Vec2) -> Option<Vec<Vec<Vec<u32>>>> {
    let sides: Vec<[u32; 2]> = rings.iter().flat_map(|l| sides_of(l)).chain(lines.iter().flat_map(|[a, b]| [[*a, *b], [*b, *a]])).collect();
    let mut hang = Joined::default();
    let mut leaving: HashMap<u32, Vec<(usize, f64)>> = HashMap::new();
    let way = |a: u32, b: u32| {
        let (p, q) = (flat(a), flat(b));
        turn(&[q[0] - p[0], q[1] - p[1]])
    };
    for (i, [a, b]) in sides.iter().enumerate() {
        hang.join(*a, *b);
        leaving.entry(*a).or_default().push((i, way(*a, *b)));
    }
    let area = |l: &[u32]| area_twice(&l.iter().map(|g| flat(*g)).collect::<Vec<_>>());
    let mut walked = vec![false; sides.len()];
    // Each piece with its area and what it hangs together with; and loops with no piece of their own round them.
    let mut out: Vec<(f64, u32, Vec<Vec<u32>>)> = vec![];
    let mut alone: Vec<Vec<u32>> = vec![];
    for i in 0..sides.len() {
        if walked[i] {
            continue;
        }
        let (mut path, mut loops): (Vec<u32>, Vec<Vec<u32>>) = (vec![], vec![]);
        let mut at = i;
        loop {
            if std::mem::replace(&mut walked[at], true) {
                return None;
            }
            let [a, b] = sides[at];
            // Back at a point of the walk: what lies between is a loop of its own.
            if let Some(k) = path.iter().position(|p| *p == a) {
                loops.push(path.split_off(k));
            }
            path.push(a);
            // The first side clockwise from the one it came along has the piece between them.
            let back = way(b, a);
            at = leaving.get(&b)?.iter().min_by(|x, y| clockwise(back, x.1).total_cmp(&clockwise(back, y.1)))?.0;
            if at == i {
                break;
            }
        }
        loops.push(path);
        let (outer, inner): (Vec<_>, Vec<_>) = loops.into_iter().partition(|l| l.len() > 2 && area(l) > 0.0);
        match <[Vec<u32>; 1]>::try_from(outer) {
            Ok([o]) => out.push((area(&o), hang.root(o[0]), std::iter::once(o).chain(inner).collect())),
            Err(l) if l.is_empty() => alone.extend(inner),
            Err(_) => return None,
        }
    }
    // One is in the smallest piece round it. What it hangs together with lies on its other side.
    for l in alone {
        let (p, own) = (flat(l[0]), hang.root(l[0]));
        let round = |o: &[u32]| inside2(&p, &o.iter().map(|g| flat(*g)).collect::<Vec<_>>());
        out.iter_mut().filter(|x| x.1 != own && round(&x.2[0])).min_by(|a, b| a.0.total_cmp(&b.0))?.2.push(l);
    }
    Some(out.into_iter().map(|x| x.2).collect())
}

/// Lines and a face's hidden lines (recut.rs `hidden_lines`) with the places they share: where one crosses the other both get the
/// place, so the pieces on both sides of the line end their hidden lines in one point.
pub(super) fn with_hidden(u: &Unit, lines: Vec<[u32; 2]>, hidden: &[[u32; 2]], pos: &mut Vec<Vec3>) -> (Vec<[u32; 2]>, Vec<[u32; 2]>) {
    let mut lines = lines;
    let mut split = vec![];
    let rim: HashSet<u32> = u.rings.iter().flatten().copied().collect();
    for &[a, b] in hidden {
        // An end inside the face that lies on a line, or as good as.
        for g in [a, b].into_iter().filter(|g| !rim.contains(g)) {
            lines = split_lines(lines, |[c, d]| (c != g && d != g && beside(&pos[g as usize], &pos[c as usize], &pos[d as usize]).is_some()).then_some(g));
        }
        let mut on: Vec<(f64, u32)> = vec![];
        let ends: Vec<u32> = lines.iter().flatten().copied().collect();
        lines = split_lines(lines, |[c, d]| {
            if [c, d].contains(&a) || [c, d].contains(&b) {
                return None;
            }
            let [fa, fb, fc, fd] = [a, b, c, d].map(|g| u.flat(&pos[g as usize]));
            let t = crossing(&[fa, fb], &[fc, fd])?;
            let p = lerp_weighted(&pos[c as usize], &pos[d as usize], crossing(&[fc, fd], &[fa, fb])?);
            let near = ends.iter().map(|g| (distance(&pos[*g as usize], &p), *g)).filter(|x| x.0 < SNAP_FT).min_by(|x, y| x.0.total_cmp(&y.0));
            let g = near.map_or_else(|| {
                pos.push(p);
                pos.len() as u32 - 1
            }, |x| x.1);
            on.push((t, g));
            Some(g).filter(|g| *g != c && *g != d)
        });
        on.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut from = a;
        for g in on.into_iter().map(|x| x.1).chain([b]) {
            if g != from {
                split.push([from, g]);
                from = g;
            }
        }
    }
    (lines, split)
}

/// Each line in two where `at` gives a place for it.
fn split_lines(lines: Vec<[u32; 2]>, mut at: impl FnMut([u32; 2]) -> Option<u32>) -> Vec<[u32; 2]> {
    let mut out = Vec::with_capacity(lines.len());
    for [a, b] in lines {
        match at([a, b]) {
            Some(g) => out.extend([key([a, g]), key([g, b])]),
            None => out.push([a, b]),
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}
