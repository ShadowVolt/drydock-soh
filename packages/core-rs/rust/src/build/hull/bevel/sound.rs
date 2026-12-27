// SPDX-License-Identifier: MIT
//! Bevel (see bevel.rs): whether what was built is sound. Strips or patches that run back over each other leave every edge with two
//! faces and the skin folded: an edge that both of its faces run the same way, a face turned over onto the one beside it, or
//! triangles that go through each other. The next cut on such a part is refused. Only what the bevel made is looked at, against what
//! lies near it, and a fault that was there before is none of the bevel's.
//! Nothing here is ported from the game. Units are feet.

use crate::build::hull::bevel::common::DEG;
use crate::build::hull::kernel::{HullMesh, Tri, TriGrid};
use crate::geometry::normals::Welder;
use crate::js::jsmath::cos;
use crate::js::jsnum::{js_max, js_min};
use crate::model::index::QuickMap;
use crate::vec3::{Vec3, cross, distance, distance2_to_segment, dot, length as len, lerp, mid, sub};
use std::cell::OnceCell;

/// Triangles go through each other where an edge of one passes the other by more than this, on both sides and inside its outline.
const THROUGH_FT: f64 = 5e-4;
/// Two faces lie on each other where they turn this near to 180 degrees over their edge. Of thinner ones than FOLD_FT the way they
/// face says nothing. Beside an edge that was a blade before, of less than BLADE_DEG, they may.
const SHUT_DEG: f64 = 1.0;
const BLADE_DEG: f64 = 30.0;
const FOLD_FT: f64 = 2e-3;

/// Each way an edge is run by triangles, by its two points: how many do, and the first that does.
type Runs = QuickMap<u64, (u32, u32)>;

fn way(a: u32, b: u32) -> u64 {
    u64::from(a) << 32 | u64::from(b)
}

fn whole(t: &[u32; 3]) -> bool {
    t[0] != t[1] && t[1] != t[2] && t[2] != t[0]
}

fn runs_of(tris: &[[u32; 3]]) -> Runs {
    let mut out = Runs::default();
    for (i, t) in tris.iter().enumerate().filter(|(_, t)| whole(t)) {
        for k in 0..3 {
            out.entry(way(t[k], t[(k + 1) % 3])).or_insert((0, i as u32)).0 += 1;
        }
    }
    out
}

/// The surface as it was before the bevel.
pub(crate) struct Skin {
    places: Welder,
    tris: Vec<[u32; 3]>,
    shapes: Vec<Tri>,
    runs: Runs,
    /// Every edge has a triangle on both sides.
    closed: bool,
    /// The lines along which its triangles go through each other, and its blades, as a cut leaves them that goes by just under a face; each found when
    /// it is first asked for.
    crossed: OnceCell<Vec<[Vec3; 2]>>,
    blades: OnceCell<Vec<[Vec3; 2]>>,
}

impl Skin {
    pub(crate) fn of(m: &HullMesh) -> Skin {
        let mut places = Welder::new();
        let ids: Vec<u32> = m.pos.iter().map(|p| places.id(p)).collect();
        let tris: Vec<[u32; 3]> = m.tris.iter().map(|t| t.v.map(|v| ids[v as usize])).collect();
        let runs = runs_of(&tris);
        let closed = open_edge(&tris, &runs).is_none();
        Skin { places, tris, shapes: shapes_of(m), runs, closed, crossed: OnceCell::new(), blades: OnceCell::new() }
    }

    /// Where `m`, made of this surface, is folded; None where it is sound. Triangles that went through each other before within
    /// `near` of a place may do so still, and those beside a blade there may lie on each other.
    pub(crate) fn fold(&self, m: &HullMesh, near: f64) -> Option<Vec3> {
        let (mut new, had) = (Welder::new(), self.places.count() as u32);
        let ids: Vec<u32> = m.pos.iter().map(|p| self.places.find(p).unwrap_or_else(|| had + new.id(p))).collect();
        let tris: Vec<[u32; 3]> = m.tris.iter().map(|t| t.v.map(|v| ids[v as usize])).collect();
        let (runs, shapes) = (runs_of(&tris), shapes_of(m));
        let middle = |i: usize, k: usize| mid(&shapes[i][k], &shapes[i][(k + 1) % 3]);
        if let Some((i, k)) = self.closed.then(|| open_edge(&tris, &runs)).flatten() {
            return Some(middle(i, k));
        }
        let kept = |t: &[u32; 3]| self.runs.get(&way(t[0], t[1])).is_some_and(|x| third(&self.tris[x.1 as usize], t[0], t[1]) == t[2]);
        let fresh: Vec<u32> = (0..tris.len() as u32).filter(|i| whole(&tris[*i as usize]) && !kept(&tris[*i as usize])).collect();
        for i in fresh.iter().map(|i| *i as usize) {
            for k in 0..3 {
                let (a, b) = (tris[i][k], tris[i][(k + 1) % 3]);
                let again = runs.get(&way(a, b)).map_or(0, |x| x.0);
                if again > 1 && again > self.runs.get(&way(a, b)).map_or(0, |x| x.0) {
                    return Some(middle(i, k));
                }
                if runs.get(&way(b, a)).is_some_and(|x| lie_on(&shapes[i], &shapes[x.1 as usize], SHUT_DEG)) {
                    // A long thin one is out of place at its short side.
                    let long = |k: usize| distance(&shapes[i][k], &shapes[i][(k + 1) % 3]);
                    let p = middle(i, (1..3).fold(0, |b, k| if long(k) < long(b) { k } else { b }));
                    let far = |[a, b]: &[Vec3; 2]| [p, middle(i, k)].iter().all(|q| distance2_to_segment(q, a, b) > near * near);
                    if self.blades().iter().all(far) {
                        return Some(p);
                    }
                }
            }
        }
        each_crossing(&shapes, &tris, &fresh, &mut |line| {
            let before = self.crossed.get_or_init(|| {
                let (mut all, mut found) = ((0..self.tris.len() as u32).collect::<Vec<u32>>(), vec![]);
                all.retain(|i| whole(&self.tris[*i as usize]));
                each_crossing(&self.shapes, &self.tris, &all, &mut |line| {
                    found.push(line);
                    false
                });
                found
            });
            before.iter().all(|[a, b]| line.iter().all(|p| distance2_to_segment(p, a, b) > near * near))
        })
    }
}

impl Skin {
    fn blades(&self) -> &[[Vec3; 2]] {
        self.blades.get_or_init(|| {
            let edges = self.tris.iter().enumerate().filter(|(_, t)| whole(t)).flat_map(|(i, t)| (0..3).map(move |k| (i, k, way(t[(k + 1) % 3], t[k]))));
            let on = |(i, k, back): (usize, usize, u64)| {
                let blade = self.runs.get(&back).is_some_and(|x| i < x.1 as usize && lie_on(&self.shapes[i], &self.shapes[x.1 as usize], BLADE_DEG));
                blade.then(|| [self.shapes[i][k], self.shapes[i][(k + 1) % 3]])
            };
            edges.filter_map(on).collect()
        })
    }
}

/// Whether two triangles on an edge lie on each other, to so many degrees.
fn lie_on(a: &Tri, b: &Tri, deg: f64) -> bool {
    matches!((facing(a), facing(b)), (Some(n), Some(o)) if dot(&n, &o) < -cos(deg * DEG))
}

fn shapes_of(m: &HullMesh) -> Vec<Tri> {
    m.tris.iter().map(|t| t.v.map(|v| m.pos[v as usize])).collect()
}

/// The corner of a triangle that is neither of these.
fn third(t: &[u32; 3], a: u32, b: u32) -> u32 {
    t.iter().copied().find(|v| *v != a && *v != b).unwrap_or(a)
}

/// The first edge no triangle runs the other way: its triangle, and which of its edges.
fn open_edge(tris: &[[u32; 3]], runs: &Runs) -> Option<(usize, usize)> {
    let open = |(i, t): (usize, &[u32; 3])| (0..3).find(|k| !runs.contains_key(&way(t[(k + 1) % 3], t[*k]))).map(|k| (i, k));
    tris.iter().enumerate().filter(|(_, t)| whole(t)).find_map(open)
}

/// The way a triangle faces, None for a thin one.
fn facing(t: &Tri) -> Option<Vec3> {
    let n = cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]));
    let (area2, longest) = (len(&n), js_max(js_max(distance(&t[0], &t[1]), distance(&t[1], &t[2])), distance(&t[2], &t[0])));
    (area2 > FOLD_FT * longest).then(|| n.map(|x| x / area2))
}

/// Calls `found` with the ends of each line along which a triangle of `some` goes through any other, until it says true, and gives
/// the first end of that one.
fn each_crossing(shapes: &[Tri], ids: &[[u32; 3]], some: &[u32], found: &mut dyn FnMut([Vec3; 2]) -> bool) -> Option<Vec3> {
    let least = |t: &Tri| -> Vec3 { std::array::from_fn(|k| js_min(js_min(t[0][k], t[1][k]), t[2][k])) };
    let most = |t: &Tri| -> Vec3 { std::array::from_fn(|k| js_max(js_max(t[0][k], t[1][k]), t[2][k])) };
    let of: Vec<Tri> = some.iter().map(|i| shapes[*i as usize]).collect();
    let lo = of.iter().map(least).reduce(|a, b| std::array::from_fn(|k| js_min(a[k], b[k])))?;
    let hi = of.iter().map(most).reduce(|a, b| std::array::from_fn(|k| js_max(a[k], b[k])))?;
    let mut one_of = vec![false; shapes.len()];
    some.iter().for_each(|i| one_of[*i as usize] = true);
    let grid = TriGrid::new(&of);
    for (j, t) in shapes.iter().enumerate() {
        let (l, h) = (least(t), most(t));
        if !whole(&ids[j]) || (0..3).any(|k| l[k] > hi[k] || h[k] < lo[k]) {
            continue;
        }
        for i in grid.near(&l, &h).into_iter().map(|n| some[n as usize] as usize) {
            // Each two once, and none that share an edge.
            if i == j || (one_of[j] && i > j) || ids[i].iter().filter(|v| ids[j].contains(v)).count() > 1 {
                continue;
            }
            let mut ends = through(&shapes[i], t).chain(through(t, &shapes[i]));
            let Some(first) = ends.next() else { continue };
            if found([first, ends.last().unwrap_or(first)]) {
                return Some(first);
            }
        }
    }
    None
}

/// Where edges of `a` go through `b`; nowhere where that one has no area.
fn through<'a>(a: &'a Tri, b: &'a Tri) -> impl Iterator<Item = Vec3> + 'a {
    let n = cross(&sub(&b[1], &b[0]), &sub(&b[2], &b[0]));
    let l = len(&n);
    let n = n.map(|x| x / l);
    let high = a.each_ref().map(|p| dot(&sub(p, &b[0]), &n));
    (0..3).filter_map(move |k| {
        let (p, q) = (high[k], high[(k + 1) % 3]);
        if !(js_min(p, q) < -THROUGH_FT && js_max(p, q) > THROUGH_FT) {
            return None;
        }
        let x = lerp(&a[k], &a[(k + 1) % 3], p / (p - q));
        let inside = |j: usize| {
            let side = sub(&b[(j + 1) % 3], &b[j]);
            dot(&cross(&n, &side), &sub(&x, &b[j])) > THROUGH_FT * len(&side)
        };
        (0..3).all(inside).then_some(x)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::kernel::{center, to_mesh};
    use crate::format::build::box_faces;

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
    fn a_fold_is_found_and_what_was_there_before_is_none() {
        let m = cube([0.0; 3], [4.0, 4.0, 2.0]);
        let skin = Skin::of(&m);
        assert!(skin.fold(&m, 1.0).is_none());
        // A corner lowered is a sound solid; one pushed down through the floor isn't.
        let moved = |z: f64| {
            let mut m = m.clone();
            m.pos.iter_mut().filter(|p| **p == [4.0, 4.0, 2.0]).for_each(|p| p[2] = z);
            m
        };
        assert!(skin.fold(&moved(1.5), 1.0).is_none());
        assert!(skin.fold(&moved(-1.5), 1.0).is_some());
        // A face turned about, and one left out.
        let mut turned = m.clone();
        turned.tris[0].v.reverse();
        assert!(skin.fold(&turned, 1.0).is_some());
        let mut open = m.clone();
        open.tris.pop();
        assert!(skin.fold(&open, 1.0).is_some());
        // A surface that was open stays so, and solids that went through each other still may, there and no further off.
        assert!(Skin::of(&open).fold(&open, 1.0).is_none());
        let bar = |x: f64| both(&m, &cube([x, 1.0, 1.0], [x + 1.0, 3.0, 3.0]));
        assert!(Skin::of(&bar(1.0)).fold(&bar(1.1), 1.0).is_none());
        assert!(skin.fold(&bar(1.0), 1.0).is_some());
        assert!(Skin::of(&bar(0.2)).fold(&bar(2.8), 0.5).is_some());
    }

    #[test]
    fn a_face_turned_over_onto_its_neighbor_is_a_fold() {
        // A step in the middle of a flat top, drawn out past the edge it comes from: closed, every edge run once each way.
        let m = cube([0.0; 3], [4.0, 4.0, 2.0]);
        let top: Vec<usize> = (0..m.tris.len()).filter(|i| m.tris[*i].v.iter().all(|v| m.pos[*v as usize][2] == 2.0)).collect();
        // The top's first triangle in three about a point; inside it that is sound, outside it one of the three is turned over.
        let about = |p: Vec3| {
            let mut out = m.clone();
            let t = out.tris.remove(top[0]);
            out.pos.push(p);
            let v = out.pos.len() as u32 - 1;
            for k in 0..3 {
                let mut n = t.clone();
                n.v[k] = v;
                out.tris.push(n);
            }
            out
        };
        let t: Tri = m.tris[top[0]].v.map(|v| m.pos[v as usize]);
        let inside = center(&t);
        let skin = Skin::of(&m);
        assert!(skin.fold(&about(inside), 1.0).is_none());
        let other = [4.0 - inside[0], 4.0 - inside[1], 2.0];
        assert!(skin.fold(&about(other), 1.0).is_some());
        // Where it lay so before, it may still.
        let was = about(other);
        assert!(Skin::of(&was).fold(&m, 1.0).is_none() && Skin::of(&was).fold(&about([other[0] + 0.1, other[1], 2.0]), 1.0).is_none());
    }
}
