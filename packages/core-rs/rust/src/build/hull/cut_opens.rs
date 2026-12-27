// SPDX-License-Identifier: MIT
//! Whether a cut opens a side of the part it probably wasn't meant to: a recess wider than the side it is cut in where a corner of that side
//! is trimmed off, or so deep that its floor comes out at the back. Told in a note; the cut is made as asked.
//!
//! What is meant and what isn't look alike in part, and a false note on an everyday cut is worse than a missed one. So:
//! - A notch cut in from an edge, and a slot that runs out at a side, leave the part **squarely**: the cutter's walls run on through the
//!   side they open. A slip leaves it **closing**: the cutter's walls face out of the side they come through, as a corner poking out does.
//! - A hole meant to go through leaves the far side squarely too, or as wide as it went in.
//! - The way out is **small** beside the opening the cut is made in, however deep the cut is. A cut laid over an edge takes about as much of either side.
//! - Between the two is a sharp edge. On a curved hull there is one side only.
//! - The side faces out. A wall's inner side, in a shell, is opened by every window.
//!
//! A box that runs past a straight side leaves it squarely, slip or notch, and gets no note.

use crate::build::hull::boolean::BooleanResult;
use crate::build::hull::kernel::{edge_crossing, Tri};
use crate::geometry::normals::Welder;
use crate::geometry::rasterise::tri_normal;
use crate::mesh::Mesh;
use crate::vec3::{add_scaled, distance, dot, length, mid, scale, Vec3};
use std::collections::HashMap;
use std::sync::Arc;

/// Two faces whose normals' product is under this lie on two sides: 60 degrees or more apart.
const OTHER_SIDE: f64 = 0.5;
/// The most of the seam on the side cut into that the way out over an edge may be wide, or the seam on the far side long, for a slip.
const SMALL: f64 = 1.0 / 3.0;
/// How far the cutter's walls face out of the side they come through, at both ends of the opening: the sine of about 12 degrees.
const CLOSING: f64 = 0.2;
/// The same for a floor that comes out at the back, which faces it: about 45 degrees.
const FLOOR: f64 = 0.7;
/// The least of such an opening's seam that a floor must make.
const FLOOR_SHARE: f64 = 0.25;

/// A stretch of the line where cutter and part meet: its start, middle and length, the part's normal there, and the cutter's.
struct Bit {
    from: Vec3,
    at: Vec3,
    len: f64,
    part: Vec3,
    cutter: Vec3,
}

fn long(bits: &[&Bit]) -> f64 {
    bits.iter().map(|b| b.len).sum()
}

/// The way a run of bits faces: the mean of the part's normals along it.
fn faces(bits: &[&Bit]) -> Vec3 {
    let sum = bits.iter().fold([0.0; 3], |s, b| add_scaled(&s, &b.part, b.len));
    let l = length(&sum);
    if l > 0.0 { scale(&sum, 1.0 / l) } else { sum }
}

/// Where a difference `r` of `part` and a cutter opens another side of the part, probably by a slip. None for any other cut.
pub fn opened_by_slip(part: &Arc<Mesh>, r: &BooleanResult) -> Option<Vec3> {
    let loops = bits_of(r);
    let all: Vec<Vec<&Bit>> = loops.iter().map(|l| l.iter().collect()).collect();
    let main = (0..all.len()).fold(0, |m, i| if long(&all[i]) > long(&all[m]) { i } else { m });
    let (whole, way) = (long(all.get(main)?), faces(all.get(main)?));
    let floor_out = all.iter().enumerate().filter(|(i, _)| *i != main).find_map(|(_, l)| {
        let out = faces(l);
        let floor: f64 = l.iter().filter(|b| dot(&b.cutter, &b.part) > FLOOR).map(|b| b.len).sum();
        (dot(&out, &way) < OTHER_SIDE && long(l) <= SMALL * whole && floor >= FLOOR_SHARE * long(l)).then(|| (middle(l), out))
    });
    all.iter().filter_map(|l| edge_out(l)).chain(floor_out).find(|(at, out)| faces_out(part, at, out)).map(|(at, _)| at)
}

/// Where one seam leaves the side it is cut in over a sharp edge and comes back, closing.
fn edge_out(l: &[&Bit]) -> Option<(Vec3, Vec3)> {
    let n = l.len();
    // Where the seam passes a sharp edge: before these bits.
    let turns: Vec<usize> = (0..n).filter(|i| dot(&l[(i + n - 1) % n].part, &l[*i].part) < OTHER_SIDE).collect();
    if turns.len() < 2 {
        return None;
    }
    // Each run between two turns, and how far apart its ends are.
    let runs: Vec<(Vec<&Bit>, f64)> = turns
        .iter()
        .enumerate()
        .map(|(k, &from)| {
            let to = turns[(k + 1) % turns.len()];
            ((0..(to + n - from) % n).map(|j| l[(from + j) % n]).collect(), distance(&l[from].from, &l[to].from))
        })
        .collect();
    let most = runs.iter().fold(&runs[0], |m, x| if long(&x.0) > long(&m.0) { x } else { m });
    let way = faces(&most.0);
    let on_side = |x: &[&Bit]| dot(&faces(x), &way) >= OTHER_SIDE;
    let side: f64 = runs.iter().filter(|x| on_side(&x.0)).map(|x| long(&x.0)).sum();
    runs.iter().filter(|x| !on_side(&x.0)).find_map(|(x, wide)| {
        let closing = [x.first()?, x.last()?].iter().all(|b| dot(&b.cutter, &b.part) > CLOSING);
        (closing && *wide <= SMALL * side).then(|| (middle(x), faces(x)))
    })
}

/// The bit halfway along a run.
fn middle(l: &[&Bit]) -> Vec3 {
    let (half, mut gone) = (long(l) / 2.0, 0.0);
    for b in l {
        gone += b.len;
        if gone >= half {
            return b.at;
        }
    }
    l.last().map_or([0.0; 3], |b| b.at)
}

/// Whether nothing of the part is over `at`, looking along `out`.
fn faces_out(part: &Arc<Mesh>, at: &Vec3, out: &Vec3) -> bool {
    let pos = part.shape.pos.view();
    let far = pos.iter().fold(0.0_f64, |m, p| m.max(distance(p, at))) + 1.0;
    let (from, to) = (add_scaled(at, out, 0.05), add_scaled(at, out, far));
    !pos.tris().any(|t| edge_crossing(&from, &to, &t.map(|p| *p)).is_some())
}

/// The seams of a result, each as its bits in order.
fn bits_of(r: &BooleanResult) -> Vec<Vec<Bit>> {
    // The same ids as the seams have: corners welded in the order of the faces.
    let mut w = Welder::new();
    let mut sides: HashMap<(u32, u32), [Option<Vec3>; 2]> = HashMap::new();
    let pos = r.faces.shape.pos.view();
    for (f, from) in r.origin.iter().enumerate() {
        for t in pos.tris_of(r.faces.tris(f as u32)) {
            let t: Tri = t.map(|p| *p);
            let v = t.each_ref().map(|p| w.id(p));
            for k in 0..3 {
                let (x, y) = (v[k], v[(k + 1) % 3]);
                if x != y {
                    sides.entry((x.min(y), x.max(y))).or_default()[*from as usize] = Some(tri_normal(&t));
                }
            }
        }
    }
    r.seams
        .iter()
        .map(|s| {
            let n = s.ids.len();
            (0..n)
                .filter_map(|i| {
                    let j = (i + 1) % n;
                    let (x, y) = (s.ids[i], s.ids[j]);
                    let [Some(part), Some(cut)] = *sides.get(&(x.min(y), x.max(y)))? else { return None };
                    // The cut's faces look into what was taken out: the cutter's own look the other way.
                    Some(Bit { from: s.pos[i], at: mid(&s.pos[i], &s.pos[j]), len: distance(&s.pos[i], &s.pos[j]), part, cutter: cut.map(|x| -x) })
                })
                .collect()
        })
        .collect()
}
