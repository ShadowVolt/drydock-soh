// SPDX-License-Identifier: MIT
//! The solids that a part is made of. A part may be many: boxes that stand on each other, bars side by side. Where two touch along an edge
//! its points are welded, and more than two triangles have that side. Those hang together that have the inside of one solid between them
//! (`paired`), so each solid can be told from the others, and is beveled by itself.
//! Nothing here is ported from the game. Units are feet.

use crate::build::hull::bevel::one::sound::{SHUT_DEG, facing, lie_on, way, whole};
use crate::build::hull::kernel::{HullMesh, Tri};
use crate::js::jsmath::atan2;
use crate::model::index::QuickMap;
use crate::vec3::{add_scaled, dot, length as len, sub};
use std::collections::{BTreeMap, HashMap, HashSet};

/// For each triangle the body it is of, by a number: those that hang together over sides.
pub(super) fn bodies_of(tris: &[[u32; 3]], shapes: &[Tri]) -> Vec<u32> {
    let sides = Sides::of(tris);
    let mut sets = Sets::new(tris.len());
    for l in sides.two.values().filter(|x| x.0 == 2).map(|x| &x.1[..]).chain(sides.more.values().map(|l| &l[..])) {
        paired(l, tris, shapes).into_iter().for_each(|(a, b)| sets.join(a.0, b.0));
    }
    (0..tris.len() as u32).map(|i| sets.of(i)).collect()
}

/// Numbers put together in sets, each told by its lowest.
struct Sets(Vec<u32>);

impl Sets {
    fn new(n: usize) -> Sets {
        Sets((0..n as u32).collect())
    }

    fn of(&mut self, mut i: u32) -> u32 {
        while self.0[i as usize] != i {
            self.0[i as usize] = self.0[self.0[i as usize] as usize];
            i = self.0[i as usize];
        }
        i
    }

    fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.of(a), self.of(b));
        self.0[a.max(b) as usize] = a.min(b);
    }
}

/// A triangle with the number of one of its sides.
type At = (u32, u8);

/// The sides of a mesh by their two points (`way`, the lower first), with the triangles at each: how many, and the first and the last of
/// them; and all of them where there are more than two.
struct Sides {
    two: QuickMap<u64, (u32, [At; 2])>,
    more: BTreeMap<u64, Vec<At>>,
}

impl Sides {
    fn of(tris: &[[u32; 3]]) -> Sides {
        let mut two: QuickMap<u64, (u32, [At; 2])> = QuickMap::default();
        let on = |t: &[u32; 3], k: usize| { let (a, b) = (t[k], t[(k + 1) % 3]); way(a.min(b), a.max(b)) };
        let all = || tris.iter().enumerate().filter(|(_, t)| whole(t)).flat_map(|(i, t)| (0..3).map(move |k| (i as u32, t, k)));
        for (i, t, k) in all() {
            let (n, l) = two.entry(on(t, k)).or_insert((0, [(i, k as u8); 2]));
            l[usize::from(*n > 0)] = (i, k as u8);
            *n += 1;
        }
        let mut more: BTreeMap<u64, Vec<At>> = BTreeMap::new();
        if two.values().any(|x| x.0 > 2) {
            for (i, t, k) in all().filter(|(_, t, k)| two[&on(t, *k)].0 > 2) {
                more.entry(on(t, k)).or_default().push((i, k as u8));
            }
        }
        Sides { two, more }
    }
}

/// The mesh with points of their own for the solids that touch along an edge, and a list of edges as they are in it.
///
/// Four faces share such an edge, two of each solid. No line can be cut over it, and a strip that comes to it would have to run out before
/// it, though each solid by itself just ends there or goes on. So each gets its own point where they share one, for as long as the bevel is
/// made; saved, they are at one place again. A side whose faces don't all pair off stays as it is.
pub(super) fn solids_apart(m: &HullMesh, edges: &[[u32; 2]]) -> (HullMesh, Vec<Apart>) {
    let tris: Vec<[u32; 3]> = m.tris.iter().map(|t| t.v).collect();
    let sides = Sides::of(&tris);
    let count = |e: &[u32; 2]| sides.two.get(&way(e[0].min(e[1]), e[0].max(e[1]))).map_or(0, |x| x.0);
    let shapes: Vec<Tri> = if sides.more.is_empty() { vec![] } else { tris.iter().map(|t| t.map(|v| m.pos[v as usize])).collect() };
    let more: Vec<(&Vec<At>, Vec<(At, At)>)> = sides.more.values().map(|l| (l, paired(l, &tris, &shapes))).filter(|(l, p)| 2 * p.len() == l.len()).collect();
    if more.is_empty() {
        return (m.clone(), edges.iter().map(|e| if count(e) > 2 { Apart::Shared(*e) } else { Apart::Edge(*e) }).collect());
    }
    // The corners of the triangles, three to each, put together that are one point of one solid.
    let mut sets = Sets::new(3 * tris.len());
    let mut join = |a: At, b: At| {
        let corners = |(i, k): At| [k, (k + 1) % 3].map(|k| (tris[i as usize][usize::from(k)], 3 * i + u32::from(k)));
        for (v, x) in corners(a) {
            corners(b).iter().filter(|c| c.0 == v).for_each(|c| sets.join(x, c.1));
        }
    };
    sides.two.values().filter(|x| x.0 == 2).for_each(|x| join(x.1[0], x.1[1]));
    let split: HashSet<u64> = more.iter().map(|(l, _)| { let (i, k) = l[0]; let t = tris[i as usize]; let (a, b) = (t[usize::from(k)], t[(usize::from(k) + 1) % 3]); way(a.min(b), a.max(b)) }).collect();
    sides.more.iter().filter(|(w, _)| !split.contains(w)).for_each(|(_, l)| l.windows(2).for_each(|w| join(w[0], w[1])));
    more.iter().flat_map(|x| &x.1).for_each(|(a, b)| join(*a, *b));
    let touched: HashSet<u32> = split.iter().flat_map(|w| [(w >> 32) as u32, *w as u32]).collect();
    let mut out = m.clone();
    let mut now: HashMap<(u32, u32), u32> = HashMap::new();
    let mut had: HashSet<u32> = HashSet::new();
    for (i, t) in out.tris.iter_mut().enumerate().filter(|(i, _)| whole(&tris[*i])) {
        for k in (0..3).filter(|k| touched.contains(&tris[i][*k])) {
            let v = tris[i][k];
            t.v[k] = *now.entry((v, sets.of(3 * i as u32 + k as u32))).or_insert_with(|| {
                // The first of them keeps the point.
                if had.insert(v) {
                    return v;
                }
                out.pos.push(m.pos[v as usize]);
                out.pos.len() as u32 - 1
            });
        }
    }
    let moved = |e: &[u32; 2]| match sides.two.get(&way(e[0].min(e[1]), e[0].max(e[1]))) {
        Some((n, _)) if *n > 2 => Apart::Shared(*e),
        Some((_, [(i, _), _])) => {
            let at = |v: u32| (0..3).find(|k| tris[*i as usize][*k] == v).map_or(v, |k| out.tris[*i as usize].v[k]);
            Apart::Edge(e.map(at))
        }
        None => Apart::Edge(*e),
    };
    let edges = edges.iter().map(moved).collect();
    (out, edges)
}

/// What an edge is once the solids are apart: an edge of one of them, or one that more than two faces share, by its old points.
pub(super) enum Apart {
    Edge([u32; 2]),
    Shared([u32; 2]),
}

/// Of the triangles at one side, each with the number of its own side there, those that hang together: two that run it against each other,
/// with the solid's inside between them and no third one in it. Two that lie on each other are of two solids that touch there, whatever else
/// hangs on the side: a bevel may have taken all else away.
fn paired(l: &[At], tris: &[[u32; 3]], shapes: &[Tri]) -> Vec<(At, At)> {
    let runs = |(i, k): At| { let t = &tris[i as usize]; t[usize::from(k)] < t[(usize::from(k) + 1) % 3] };
    let shut = |a: u32, b: u32| lie_on(&shapes[a as usize], &shapes[b as usize], SHUT_DEG);
    if let [x, y] = *l {
        return if runs(x) != runs(y) && !shut(x.0, y.0) { vec![(x, y)] } else { vec![] };
    }
    // How far one is from another, turned about the side through the inside of the first.
    let turn = |x: At, y: At| -> Option<f64> {
        let ways = [x, y].map(|(i, k)| {
            let (t, k) = (&shapes[i as usize], usize::from(k));
            let along = sub(&t[(k + 1) % 3], &t[k]);
            let out = sub(&t[(k + 2) % 3], &t[k]);
            add_scaled(&out, &along, -dot(&out, &along) / dot(&along, &along))
        });
        let inward = facing(&shapes[x.0 as usize])?.map(|v| -v);
        facing(&shapes[y.0 as usize])?;
        let turn = atan2(dot(&ways[1], &inward), dot(&ways[1], &ways[0]) / len(&ways[0]));
        Some(if turn <= 0.0 { turn + std::f64::consts::TAU } else { turn })
    };
    let mut left = l.to_vec();
    let mut out = vec![];
    loop {
        let next = |x: At| {
            let near = left.iter().filter(|y| runs(**y) != runs(x) && !shut(x.0, y.0)).filter_map(|y| Some((turn(x, *y)?, *y)));
            near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
        };
        let Some((x, y)) = left.iter().find_map(|x| next(*x).filter(|y| next(*y) == Some(*x)).map(|y| (*x, y))) else { return out };
        out.push((x, y));
        left.retain(|z| *z != x && *z != y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::bevel::one::sound::Skin;
    use crate::build::hull::kernel::to_mesh;
    use crate::format::build::box_faces;
    use crate::vec3::Vec3;

    fn cube(lo: Vec3, hi: Vec3) -> HullMesh {
        to_mesh(&box_faces(&lo, &hi))
    }

    /// Two solids as one part.
    fn both(a: &HullMesh, b: &HullMesh) -> HullMesh {
        let n = a.pos.len() as u32;
        let mut out = a.clone();
        out.pos.extend(&b.pos);
        out.tris.extend(b.tris.iter().cloned().map(|mut t| {
            t.v = t.v.map(|v| v + n);
            t
        }));
        out
    }

    #[test]
    fn solids_that_touch_are_told_apart_by_their_insides() {
        let bodies = |m: &HullMesh| Skin::of(m).bodies().to_vec();
        let (a, b) = (cube([0.0; 3], [4.0, 4.0, 2.0]), cube([4.0, 0.0, 0.0], [8.0, 4.0, 2.0]));
        // Face on face, along one edge, and one inside the other in its corner: each is one body, whichever comes first.
        for c in [b.clone(), cube([4.0, 4.0, 0.0], [8.0, 8.0, 2.0]), cube([2.0, 2.0, 0.0], [4.0, 4.0, 2.0])] {
            for m in [both(&a, &c), both(&c, &a)] {
                let l = bodies(&m);
                assert!(l[..12].iter().all(|x| *x == l[0]) && l[12..].iter().all(|x| *x == l[12]) && l[0] != l[12], "{l:?}");
            }
        }
        // Where something has taken faces of both away, what is left on the edge of the one is none of the other: the faces between the two
        // solids, which lie on each other, or one of these and the top beside it.
        let m = both(&a, &b);
        let at = |i: usize, k: usize, x: f64| m.tris[i].v.iter().all(|v| m.pos[*v as usize][k] == x);
        let (top, side) = (|i: usize| at(i, 2, 2.0), |i: usize| at(i, 0, 4.0));
        let ways: [&dyn Fn(usize) -> bool; 3] = [&top, &|i| if i < 12 { side(i) } else { top(i) }, &|i| if i < 12 { top(i) } else { side(i) }];
        for gone in ways {
            let kept: Vec<usize> = (0..24).filter(|i| !gone(*i)).collect();
            let l = bodies(&HullMesh { tris: kept.iter().map(|i| m.tris[*i].clone()).collect(), ..m.clone() });
            let of = |first: bool| -> HashSet<u32> { kept.iter().zip(&l).filter(|x| (*x.0 < 12) == first).map(|x| *x.1).collect() };
            assert!(of(true).is_disjoint(&of(false)), "{l:?}");
        }
    }

    #[test]
    fn solids_that_touch_along_an_edge_get_points_of_their_own() {
        let weld = |m: &HullMesh| to_mesh(&crate::build::hull::kernel::mesh_faces(m, None, None).unwrap());
        let a = cube([0.0; 3], [4.0, 4.0, 2.0]);
        let at = |m: &HullMesh, p: Vec3| m.pos.iter().position(|q| *q == p).unwrap() as u32;
        let users = |m: &HullMesh| crate::build::hull::kernel::edge_uses(m).iter().map(|(_, l)| l.len()).fold((usize::MAX, 0), |(lo, hi), n| (lo.min(n), hi.max(n)));
        // Face on face, and along one edge: each edge has two faces then. An edge of one of them is that solid's; the one they share is told.
        for (b, points) in [(cube([4.0, 0.0, 0.0], [8.0, 4.0, 2.0]), 16), (cube([4.0, 4.0, 0.0], [8.0, 8.0, 2.0]), 16)] {
            let m = weld(&both(&a, &b));
            assert!(users(&m).1 == 4 && m.pos.len() < points);
            let (own, shared) = ([at(&m, [0.0, 4.0, 2.0]), at(&m, [4.0, 4.0, 2.0])], [at(&m, [4.0, 4.0, 0.0]), at(&m, [4.0, 4.0, 2.0])]);
            let (apart, edges) = solids_apart(&m, &[own, shared]);
            assert!(users(&apart) == (2, 2) && apart.pos.len() == points, "{:?} {}", users(&apart), apart.pos.len());
            let [Apart::Edge(e), Apart::Shared(s)] = edges[..] else { panic!() };
            assert!(s == shared && e.iter().zip(own).all(|(v, w)| apart.pos[*v as usize] == m.pos[w as usize]));
            assert_eq!(apart.tris.iter().filter(|t| e.iter().all(|v| t.v.contains(v))).count(), 2);
            assert!(apart.tris.iter().zip(&m.tris).all(|(x, y)| (0..3).all(|k| apart.pos[x.v[k] as usize] == m.pos[y.v[k] as usize])));
        }
        // One solid stays as it is, and so do solids that touch in a corner; and an edge of three faces, which don't pair off.
        let mut fin = both(&a, &cube([4.0, 4.0, 2.0], [8.0, 8.0, 4.0]));
        assert_eq!(solids_apart(&weld(&fin), &[]).0.pos.len(), 15);
        fin = a.clone();
        fin.pos.push([2.0, 0.0, 5.0]);
        let mut t = fin.tris[0].clone();
        t.v = [at(&fin, [0.0, 0.0, 2.0]), at(&fin, [4.0, 0.0, 2.0]), 8];
        fin.tris.push(t);
        let e = [fin.tris[12].v[0], fin.tris[12].v[1]];
        let (same, edges) = solids_apart(&fin, &[e]);
        assert!(same.pos.len() == 9 && matches!(edges[..], [Apart::Shared(x)] if x == e));
    }
}
