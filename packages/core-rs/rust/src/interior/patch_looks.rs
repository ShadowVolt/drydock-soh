// SPDX-License-Identifier: MIT
//! How the faces look that close a hole again. A cut keeps the faces it took out with the look they had then (`Whole::looks`). What was painted
//! or mapped since is on what is left of them round the hole, and the faces that come back take it from there:
//!
//! | of a face | its look |
//! |---|---|
//! | nothing round the hole looks otherwise | as it was kept, to the bit |
//! | there are pieces left | its largest piece's |
//! | none is left | what became of the look it had, where faces with pieces had it too; else the one look they all have now |
//!
//! A texture that lies otherwise on the pieces goes on from them over the edges, at the same size, as if the faces were folded flat.
//! A door's hole asks its pieces itself (cuts.rs `closed`).

use super::cuts::corner_on;
use super::keep::{Looks, Whole};
use crate::build::hull::kernel::{corner_of, Corner};
use crate::build::hull::regions::{field_corner, field_weights};
use crate::geometry::rasterise::{tri_collapsed, tri_normal};
use crate::mesh::Mesh;
use crate::vec3::{add, add_scaled, cross, dot, length, sub, Vec2, Vec3};
use std::collections::{BTreeMap, HashMap, VecDeque};

/// How far a piece may lie from the face it is of, in feet; and how far a texture's place may be from where it was, of its size, and still be the same.
const ON_FT: f64 = 5e-3;
const SAME_UV: f64 = 1e-3;
/// A triangle with less than this says little of how the texture lies, in square feet.
const SLIVER_FT2: f64 = 1e-3;

fn area(t: &[Vec3; 3]) -> f64 {
    length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / 2.0
}

/// The largest triangle of a face, by its corners.
fn largest(tris: impl Iterator<Item = [Corner; 3]>) -> Option<([Corner; 3], f64)> {
    let of = |t: &[Corner; 3]| area(&[t[0].pos, t[1].pos, t[2].pos]);
    tris.map(|t| { let a = of(&t); (t, a) }).max_by(|a, b| a.1.total_cmp(&b.1))
}

/// A kept face's triangles as they looked.
fn kept_tris<'a>(w: &'a Whole, looks: &'a Looks) -> impl Iterator<Item = [Corner; 3]> + 'a {
    (0..w.corners.len() / 3).map(move |t| [0, 1, 2].map(|k| { let (normal, uv, extra) = looks.corners[3 * t + k].clone(); Corner { pos: w.corners[3 * t + k], normal, uv, extra } }))
}

fn holds(t: &[Vec3; 3], n: &Vec3, p: &Vec3) -> bool {
    if tri_collapsed(t) || dot(&sub(p, &t[0]), n).abs() > ON_FT {
        return false;
    }
    let [a, b] = field_weights(t, p);
    [a, b, 1.0 - a - b].iter().all(|x| *x >= -1e-3)
}

fn same_uv(a: &Vec2, b: &Vec2) -> bool {
    (0..2).all(|i| (a[i] - b[i]).abs() <= SAME_UV * b[i].abs().max(1.0))
}

/// The looks of the faces that a cut took out of `m`, in their order, where they aren't as they were kept. `made`: the faces of `m` that the cut left of them.
pub(super) fn looks_now(m: &Mesh, made: &[u32], whole: &[Whole]) -> Vec<Option<Looks>> {
    let as_kept = vec![None; whole.len()];
    let pos = m.shape.pos.view();
    // The pieces of each face.
    let flat: Vec<Vec<([Vec3; 3], Vec3)>> = whole.iter().map(|w| w.corners.as_chunks::<3>().0.iter().map(|t| (*t, tri_normal(t))).collect()).collect();
    let boxes: Vec<Option<crate::vec3::Bounds>> = whole.iter().map(|w| crate::vec3::box_of(w.corners.iter())).collect();
    let mut pieces: Vec<Vec<(f64, u32)>> = vec![vec![]; whole.len()];
    for f in made {
        let Some((t, size)) = m.tris(*f).map(|t| pos.tri(t).map(|p| *p)).map(|t| (t, area(&t))).max_by(|a, b| a.1.total_cmp(&b.1)) else { continue };
        let (n, p): (Vec3, Vec3) = (tri_normal(&t), std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0));
        let near = |b: &crate::vec3::Bounds| (0..3).all(|k| p[k] >= b.min[k] - ON_FT && p[k] <= b.max[k] + ON_FT);
        if let Some(i) = (0..whole.len()).find(|i| boxes[*i].as_ref().is_some_and(near) && flat[*i].iter().any(|(q, qn)| dot(&n, qn) > 0.995 && holds(q, qn, &p))) {
            pieces[i].push((size, *f));
        }
    }
    for l in &mut pieces {
        l.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    }
    // What became of each look, by how much there is of it; and whether the texture lies as it did.
    let mut became: BTreeMap<&[u8], BTreeMap<&[u8], f64>> = BTreeMap::new();
    let mut moved = vec![false; whole.len()];
    let mut painted = false;
    for (i, w) in whole.iter().enumerate() {
        let (Some((_, f)), Some(was)) = (pieces[i].first(), &w.looks) else { continue };
        let size: f64 = pieces[i].iter().map(|x| x.0).sum();
        *became.entry(&was.attr[..]).or_default().entry(m.attr(*f)).or_default() += size;
        painted |= m.attr(*f) != &was.attr[..];
        let tris: Vec<[Corner; 3]> = kept_tris(w, was).collect();
        moved[i] = m.corners(*f).map(|c| corner_of(m, c)).any(|c| {
            let on = tris.iter().filter(|t| { let q = [t[0].pos, t[1].pos, t[2].pos]; holds(&q, &tri_normal(&q), &c.pos) });
            let mut any = false;
            let same = on.map(|t| field_corner(t, &c.pos).uv).any(|uv| { any = true; same_uv(&c.uv, &uv) });
            any && !same
        });
    }
    if !painted && !moved.contains(&true) {
        return as_kept;
    }
    let most = |l: &BTreeMap<&[u8], f64>| l.iter().max_by(|a, b| a.1.total_cmp(b.1)).map(|x| x.0.to_vec());
    let mut all: Vec<&&[u8]> = became.values().flat_map(|l| l.keys()).collect();
    all.sort_unstable();
    all.dedup();
    let one = (painted && all.len() == 1).then(|| all[0].to_vec());
    let attr = |i: usize, was: &Looks| match pieces[i].first() {
        Some((_, f)) => m.attr(*f).to_vec(),
        None => became.get(&was.attr[..]).and_then(most).or_else(|| one.clone()).unwrap_or_else(|| was.attr.clone()),
    };

    // The texture's places: a face with pieces has them from there, the others one after another from a face beside them.
    let key = |p: &Vec3| p.map(|x| (x * 1e4).round() as i64);
    let mut beside: HashMap<[[i64; 3]; 2], Vec<(usize, [Vec3; 3])>> = HashMap::new();
    let sides = |t: &[Vec3; 3]| [0, 1, 2].map(|k| [t[k], t[(k + 1) % 3], t[(k + 2) % 3]]);
    let of = |a: &Vec3, b: &Vec3| { let (a, b) = (key(a), key(b)); if a < b { [a, b] } else { [b, a] } };
    for (i, l) in flat.iter().enumerate() {
        for s in l.iter().filter(|(t, _)| !tri_collapsed(t)).flat_map(|(t, _)| sides(t)) {
            beside.entry(of(&s[0], &s[1])).or_default().push((i, s));
        }
    }
    let mut uvs: Vec<Option<Vec<Vec2>>> = vec![None; whole.len()];
    let mut todo: VecDeque<usize> = VecDeque::new();
    for (i, w) in whole.iter().enumerate() {
        let Some((_, f)) = pieces[i].first() else { continue };
        let Some(was) = &w.looks else { continue };
        uvs[i] = Some(if moved[i] { w.corners.iter().map(|p| corner_on(m, &[*f], p).uv).collect() } else { was.corners.iter().map(|c| c.1).collect() });
        todo.push_back(i);
    }
    while let Some(i) = todo.pop_front() {
        let Some(mine) = uvs[i].clone() else { continue };
        let own: Vec<[Corner; 3]> = (0..whole[i].corners.len() / 3).map(|t| [0, 1, 2].map(|k| Corner { pos: whole[i].corners[3 * t + k], normal: [0.0, 0.0, 1.0], uv: mine[3 * t + k], extra: vec![] })).collect();
        let Some((plan, size)) = largest(own.into_iter()) else { continue };
        if size < SLIVER_FT2 {
            continue;
        }
        for (t, _) in flat[i].iter().filter(|(t, _)| !tri_collapsed(t)) {
            for [a, b, c] in sides(t) {
                for (j, [.., over]) in beside.get(&of(&a, &b)).into_iter().flatten() {
                    let (Some(was), true) = (&whole[*j].looks, uvs[*j].is_none()) else { continue };
                    uvs[*j] = Some(if moved[i] {
                        // The other face laid flat beside this one, over the edge they share.
                        let along = sub(&b, &a);
                        let e = along.map(|x| x / length(&along).max(1e-12));
                        let off = |p: &Vec3| { let r = sub(p, &a); (dot(&r, &e), add_scaled(&r, &e, -dot(&r, &e))) };
                        let unit = |v: Vec3| v.map(|x| x / length(&v).max(1e-12));
                        let (out, up) = (unit(off(&c).1), unit(off(over).1));
                        whole[*j].corners.iter().map(|p| { let (t, r) = off(p); field_corner(&plan, &add(&a, &add_scaled(&e.map(|x| x * t), &out, -dot(&r, &up)))).uv }).collect()
                    } else {
                        was.corners.iter().map(|c| c.1).collect()
                    });
                    moved[*j] = moved[i];
                    todo.push_back(*j);
                }
            }
        }
    }
    whole
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let was = w.looks.as_ref()?;
            let corners = was.corners.iter().enumerate().map(|(k, c)| (c.0, uvs[i].as_ref().map_or(c.1, |l| l[k]), c.2.clone())).collect();
            let now = Looks { attr: attr(i, was), corners };
            (now != *was).then_some(now)
        })
        .collect()
}
