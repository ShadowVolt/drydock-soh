// SPDX-License-Identifier: MIT
//! A part's own left-right symmetry: which face is which other's mirror image, so charts can be made for one side and
//! given, mirrored, to the other.

// A comparison is written as the original has it: a NaN goes where it went.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::js::jsnum::{js_max, js_min};
use crate::js::jsstr::cmp_utf16;
use crate::js::map::JsMap;
use crate::planned::Makers;
use crate::texture::charts::{ChartFace, Neighbor};
use crate::vec3::{distance_hypot, dot, Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A corner this near, in feet, to where another's mirror image would be is it: well over what f32 rounding or a hull
/// built a side at a time leaves, and well under any feature.
pub const MATE_FT: f64 = 1e-3;
/// The share of the faces that must be, or have, a mirror image: below it, the few that happen to say nothing.
const MATED_SHARE: f64 = 0.6;

pub struct Mates<'a> {
    /// Each face's mirror image: itself, another, or -1.
    pub face: Vec<i32>,
    /// Each face's side: -1 left of the middle, 1 right, 0 its own image or no one's.
    pub side: Vec<i8>,
    /// Where the middle is, twice.
    pub twice: f64,
    /// An edge's key, mirrored.
    pub edge_key: Box<dyn Fn(&str) -> String + 'a>,
    /// Face i's UVs as its mirror image has them.
    pub uvs: Box<dyn Fn(u32, &[[Vec2; 3]]) -> Vec<[Vec2; 3]> + 'a>,
}

/// Each corner's mirror image across the middle of the faces' extent, left to right. Corners are by posKey, each key a number.
struct CornerImages<'a> {
    keys: Vec<&'a str>,
    number: HashMap<&'a str, usize>,
    image: Vec<Option<usize>>,
    /// Twice where the middle is.
    twice: f64,
}

fn corner_images(items: &[ChartFace]) -> CornerImages<'_> {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut keys, mut at): (Vec<&str>, Vec<Vec3>) = (Vec::new(), Vec::new());
    let mut number: HashMap<&str, usize> = HashMap::new();
    for it in items {
        for (ks, t) in it.keys.iter().zip(it.tris()) {
            for (key, p) in ks.iter().zip(t) {
                if number.contains_key(key.as_str()) {
                    continue;
                }
                number.insert(key, keys.len());
                keys.push(key);
                at.push(*p);
                lo = js_min(lo, p[0]);
                hi = js_max(hi, p[0]);
            }
        }
    }
    let twice = lo + hi;
    // A cell by its three whole numbers; adding 0 makes a -0 one with 0.
    let cell = |p: &Vec3| p.map(|x| (x / MATE_FT).floor());
    let name = |c: Vec3| c.map(|x| (x + 0.0).to_bits());
    let mut cells: HashMap<[u64; 3], Vec<usize>> = HashMap::new();
    for (k, p) in at.iter().enumerate() {
        cells.entry(name(cell(p))).or_default().push(k);
    }
    let mut image: Vec<Option<usize>> = at
        .iter()
        .map(|p| {
            let q = [twice - p[0], p[1], p[2]];
            let c = cell(&q);
            let (mut best, mut d) = (None, MATE_FT);
            for x in [-1.0, 0.0, 1.0] {
                for y in [-1.0, 0.0, 1.0] {
                    for z in [-1.0, 0.0, 1.0] {
                        for &k in cells.get(&name([c[0] + x, c[1] + y, c[2] + z])).into_iter().flatten() {
                            let e = distance_hypot(&at[k], &q);
                            if e < d {
                                d = e;
                                best = Some(k);
                            }
                        }
                    }
                }
            }
            best
        })
        .collect();
    // Two corners with one image between them: neither has it for certain.
    for k in 0..image.len() {
        if image[k].is_some_and(|q| image[q] != Some(k)) {
            image[k] = None;
        }
    }
    CornerImages { keys, number, image, twice }
}

impl CornerImages<'_> {
    /// A face's corners, each once, in the order they come.
    fn corners(&self, it: &ChartFace) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for k in it.keys.iter().flatten() {
            let k = self.number[k.as_str()];
            if !out.contains(&k) {
                out.push(k);
            }
        }
        out
    }

    /// The set of these corners' mirror images; None when one has none.
    fn mirror(&self, corners: &[usize]) -> Option<Vec<usize>> {
        corners.iter().map(|k| self.image[*k]).collect::<Option<Vec<usize>>>().map(set_of)
    }
}

fn set_of(mut corners: Vec<usize>) -> Vec<usize> {
    corners.sort_unstable();
    corners.dedup();
    corners
}

/// Pairs of triangles that are one four-sided patch whose mirror image is split the other way (a twisted quad is two
/// faces, and a hull's two sides are often split alike, not mirrored): no triangle of it has a mirror image, the patch
/// does. `flat`: whether two faces may be taken together.
pub fn split_patches(items: &[ChartFace], nb: &[Vec<Neighbor>], flat: impl Fn(usize, usize) -> bool) -> Vec<[usize; 2]> {
    let images = corner_images(items);
    let sets: Vec<Vec<usize>> = items.iter().map(|it| set_of(images.corners(it))).collect();
    let whole: HashSet<&Vec<usize>> = sets.iter().collect();
    let loose: Vec<bool> = items.iter().zip(&sets).map(|(it, s)| it.keys.len() == 1 && images.mirror(s).is_some_and(|m| !whole.contains(&m))).collect();
    let mut pairs: JsMap<Vec<usize>, Vec<[usize; 2]>> = JsMap::new();
    for i in 0..items.len() {
        if !loose[i] {
            continue;
        }
        for j in nb[i].iter().map(|x| x.j) {
            if j > i && loose[j] && flat(i, j) {
                let k = set_of([sets[i].as_slice(), sets[j].as_slice()].concat());
                pairs.get_or_set(k, Vec::new).push([i, j]);
            }
        }
    }
    let mut used: HashSet<usize> = HashSet::new();
    let mut out: Vec<[usize; 2]> = Vec::new();
    for (k, ps) in pairs.iter() {
        let Some(other) = images.mirror(k) else { continue };
        let ([p], Some([q])) = (ps.as_slice(), pairs.get(&other).map(Vec::as_slice)) else { continue };
        let own = *k == other;
        if p.iter().chain(q).any(|x| used.contains(x)) || (!own && p.iter().any(|x| q.contains(x))) {
            continue;
        }
        for x in std::iter::once(p).chain((!own).then_some(q)) {
            out.push(*x);
            used.extend(x);
        }
    }
    out
}

/// The faces' mirror images across the middle of their extent, left to right; None where there's no such symmetry.
pub fn mates_of(items: &[ChartFace]) -> Option<Mates<'_>> {
    let images = corner_images(items);
    let twice = images.twice;
    let n = items.len();
    let (mut face, mut side) = (vec![-1i32; n], vec![0i8; n]);
    let corners: Vec<Vec<usize>> = items.iter().map(|it| set_of(images.corners(it))).collect();
    let mut by_set: HashMap<&Vec<usize>, Vec<usize>> = HashMap::new();
    for (i, c) in corners.iter().enumerate() {
        by_set.entry(c).or_default().push(i);
    }
    let mut mated = 0;
    for i in 0..n {
        if face[i] >= 0 {
            continue;
        }
        let Some(c) = images.mirror(&corners[i]) else { continue };
        let g = &items[i].g;
        // As large, too: of two slivers within MATE_FT of each other's image, one may have no shape to give the other.
        let turned = [-g.normal[0], g.normal[1], g.normal[2]];
        let fits = |q: &usize| {
            let o = &items[*q];
            face[*q] < 0 && o.keys.len() == items[i].keys.len() && (o.g.area - g.area).abs() <= 0.01 * g.area && dot(&turned, &o.g.normal) > 0.99
        };
        let Some(j) = by_set.get(&c).and_then(|l| l.iter().copied().find(fits)) else { continue };
        let off = g.centroid[0] - twice / 2.0;
        // A face in the middle that isn't its own image has no side to be on.
        if j != i && off.abs() < MATE_FT {
            continue;
        }
        face[i] = j as i32;
        face[j] = i as i32;
        if i != j {
            side[i] = if off < 0.0 { -1 } else { 1 };
            side[j] = -side[i];
        }
        mated += if i == j { 1 } else { 2 };
    }
    if f64::from(mated) < MATED_SHARE * n as f64 || side.iter().all(|s| *s == 0) {
        return None;
    }
    let images = Rc::new(images);
    let (by_key, of) = (images.clone(), face.clone());
    let edge_key = move |key: &str| {
        let mut ends: Vec<&str> = key.split('|').map(|k| images.number.get(k).and_then(|k| images.image[*k]).map_or(k, |q| images.keys[q])).collect();
        ends.sort_by(|a, b| cmp_utf16(a, b));
        ends.join("|")
    };
    let uvs = move |i: u32, uv: &[[Vec2; 3]]| {
        let i = i as usize;
        let mut own: HashMap<usize, Vec2> = HashMap::new();
        for (ks, t) in items[i].keys.iter().zip(uv) {
            for (k, p) in ks.iter().zip(t) {
                if let Some(q) = by_key.image[by_key.number[k.as_str()]] {
                    own.insert(q, *p);
                }
            }
        }
        let at = |key: &String| own.get(&by_key.number[key.as_str()]).map_or([0.0; 2], |p| [0.0 - p[0], p[1]]);
        items[of[i] as usize].keys.iter().map(|t| [at(&t[0]), at(&t[1]), at(&t[2])]).collect()
    };
    Some(Mates { face, side, twice, edge_key: Box::new(edge_key), uvs: Box::new(uvs) })
}
