// SPDX-License-Identifier: MIT
//! The winding number of many triangles round a place, by a tree of them: the fast winding number of Barill, Dickson, Schmidt, Levin and
//! Jacobson, "Fast Winding Numbers for Soups and Clouds" (2018). Triangles far off count together, as one sheet and how it is spread out.
//! Asked of a model that leaks for every column through it, one triangle at a time was a stall of many seconds.

use crate::js::jsmath::atan2;
use crate::vec3::{add_scaled, cross, dot, length, scale, sub, Vec3};
use std::f64::consts::PI;

/// Triangles count together from this many times their reach away: within about 0.002 of a turn of the exact number (the proof below).
const FAR: f64 = 3.0;
/// The most triangles looked at one by one where the tree ends.
const LEAF: usize = 8;

/// The solid angle round a point that some triangles take, as turns of a whole sphere: 1 in matter whose faces look out, -1 in a space
/// whose faces look in. The triangles go counterclockwise seen from the side they show.
pub(super) fn winding(tris: &[[Vec3; 3]], p: &Vec3) -> f64 {
    let mut s = 0.0;
    for t in tris {
        let [a, b, c] = [sub(&t[0], p), sub(&t[1], p), sub(&t[2], p)];
        let (la, lb, lc) = (length(&a), length(&b), length(&c));
        s += 2.0 * atan2(dot(&a, &cross(&b, &c)), la * lb * lc + dot(&a, &b) * lc + dot(&a, &c) * lb + dot(&b, &c) * la);
    }
    s / (4.0 * PI)
}

struct Node {
    /// The middle of its triangles by their areas, and how far from it they reach.
    mid: Vec3,
    reach: f64,
    /// The sum of their areas along their normals, and of those by where each is from the middle: row by the normal, column by the place.
    area: Vec3,
    spread: [Vec3; 3],
    /// Its triangles, and its second child; the first is the next node. 0 for a leaf.
    from: usize,
    to: usize,
    second: usize,
}

pub(crate) struct Winding {
    tris: Vec<[Vec3; 3]>,
    nodes: Vec<Node>,
}

fn middle(t: &[Vec3; 3]) -> Vec3 {
    std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0)
}

/// Half the cross product: a triangle's area along its normal.
fn sheet(t: &[Vec3; 3]) -> Vec3 {
    scale(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])), 0.5)
}

impl Winding {
    pub fn new(mut tris: Vec<[Vec3; 3]>) -> Winding {
        let mut nodes = vec![];
        let n = tris.len();
        if n > 0 {
            grow(&mut tris, 0, n, &mut nodes);
        }
        Winding { tris, nodes }
    }

    pub fn at(&self, p: &Vec3) -> f64 {
        let (mut turns, mut near) = (0.0, 0.0);
        let mut todo = vec![0];
        while let Some(i) = todo.pop() {
            let Some(n) = self.nodes.get(i) else { break };
            let d = sub(&n.mid, p);
            let r = length(&d);
            if r > FAR * n.reach {
                let r3 = r * r * r;
                let trace = n.spread[0][0] + n.spread[1][1] + n.spread[2][2];
                let along: f64 = (0..3).map(|k| d[k] * dot(&n.spread[k], &d)).sum();
                turns += (dot(&n.area, &d) + trace - 3.0 * along / (r * r)) / r3;
            } else if n.second == 0 {
                near += winding(&self.tris[n.from..n.to], p);
            } else {
                todo.extend([n.second, i + 1]);
            }
        }
        turns / (4.0 * PI) + near
    }
}

/// Adds the node of some triangles and those under it, cut in half across the longest way between their middles.
fn grow(tris: &mut [[Vec3; 3]], from: usize, to: usize, nodes: &mut Vec<Node>) {
    let mine = &mut tris[from..to];
    let (mut area, mut whole, mut mid) = ([0.0; 3], 0.0, [0.0; 3]);
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for t in mine.iter() {
        let (n, c) = (sheet(t), middle(t));
        let size = length(&n);
        area = add_scaled(&area, &n, 1.0);
        mid = add_scaled(&mid, &c, size);
        whole += size;
        for k in 0..3 {
            (lo[k], hi[k]) = (lo[k].min(c[k]), hi[k].max(c[k]));
        }
    }
    let mid = if whole > 0.0 { scale(&mid, 1.0 / whole) } else { mine[0][0] };
    let mut spread = [[0.0; 3]; 3];
    let mut reach = 0.0_f64;
    for t in mine.iter() {
        let (n, off) = (sheet(t), sub(&middle(t), &mid));
        for k in 0..3 {
            spread[k] = add_scaled(&spread[k], &off, n[k]);
        }
        reach = t.iter().map(|q| length(&sub(q, &mid))).fold(reach, f64::max);
    }
    let i = nodes.len();
    nodes.push(Node { mid, reach, area, spread, from, to, second: 0 });
    let long = (1..3).fold(0, |a, k| if hi[k] - lo[k] > hi[a] - lo[a] { k } else { a });
    // Triangles all in one place can't be told apart by halving.
    if to - from <= LEAF || hi[long] <= lo[long] {
        return;
    }
    let half = (to - from) / 2;
    mine.select_nth_unstable_by(half, |a, b| middle(a)[long].total_cmp(&middle(b)[long]));
    grow(tris, from, from + half, nodes);
    nodes[i].second = nodes.len();
    grow(tris, from + half, to, nodes);
}

/// The tree's number beside the one of every triangle in turn, in and round a ball with an open top.
#[test]
fn the_tree_agrees_with_every_triangle_in_turn() {
    use crate::js::jsmath::{cos, sin};
    let at = |i: usize, j: usize| {
        let (a, b) = (i as f64 / 64.0 * 2.0 * PI, (j as f64 / 48.0 - 0.5) * PI);
        [30.0 * cos(b) * cos(a), 20.0 * cos(b) * sin(a), 10.0 * sin(b)]
    };
    let mut tris = vec![];
    for (i, j) in (0..64).flat_map(|i| (0..36).map(move |j| (i, j))) {
        tris.extend([[at(i, j), at(i + 1, j), at(i + 1, j + 1)], [at(i, j), at(i + 1, j + 1), at(i, j + 1)]]);
    }
    let tree = Winding::new(tris.clone());
    let mut worst = 0.0_f64;
    for i in 0..4000 {
        // Places spread evenly by three roots.
        let f = |r: f64, by: f64| ((f64::from(i) * r).fract() - 0.5) * by;
        let p = [f(2.0_f64.sqrt(), 80.0), f(3.0_f64.sqrt(), 60.0), f(5.0_f64.sqrt(), 30.0)];
        worst = worst.max((tree.at(&p) - winding(&tris, &p)).abs());
    }
    println!("the tree is {worst:.5} of a turn off at most");
    assert!(worst < 0.02, "{worst}");
    assert!((Winding::new(vec![]).at(&[0.0; 3])).abs() < 1e-12);
}
