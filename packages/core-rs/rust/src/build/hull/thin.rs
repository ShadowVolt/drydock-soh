// SPDX-License-Identifier: MIT
//! Which thin triangles are at fault. A sliver (checks/diagnostics_shape.rs is_sliver) is only a sign: a flat face cut into
//! needles looks, lights and collides as the same face cut well, since all of its triangles lie in one plane with one field
//! of normals. So a thin triangle is judged by the flat face it lies in, not by its own shape. It is at fault when
//! - a side of it under SNAP_FT lies on the face's outline (the shape itself has an edge that short there),
//! - the face is under SNAP_FT wide where the triangle lies (the shape itself is that narrow there),
//! - it lies in no flat face but its own (a facet of a bent surface, a fold), or
//! - its corners lie on one line to LEAST_FT, whatever the face: it closes the gap at a corner in the middle of a
//!   neighbor's side, has no side it faces, and the game may drop it (AuScTri::Collapsed, OpenShoresMain@063e763
//!   src/lib/math/auscface.cpp).
//!
//! The tools ask this only where they would refuse: what they mend, and how, goes by is_sliver, so a result that has no thin
//! triangle never depends on this file.

use crate::build::hull::kernel::{counted, face_faults, plane_axes, to_mesh, FaceFaults, HullMesh, Tri, SNAP_FT};
use crate::build::hull::regions::{neighbors, Neighbors};
use crate::checks::diagnostics_shape::is_sliver;
use crate::geometry::rasterise::{fuzzy_eq, tri_collapsed, tri_normal, FUZZ};
use crate::geometry::relight::behind_dot;
use crate::js::jsnum::{js_max, js_min};
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{cross, distance, dot, length, scale, sub, Vec2, Vec3};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Under this height a triangle's corners lie on one line, as far as the file's 32-bit places can tell: 1e-4 ft, 0.03 mm.
///.
pub const LEAST_FT: f64 = 1e-4;
/// The most a corner may lie off its face's plane, however far it is from the triangle the plane is taken from.
///.
pub const FACE_OFF_FT: f64 = 1e-3;

/// Why a thin triangle is at fault.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThinFault {
    /// Its three corners lie on one line.
    Line,
    /// A side of it under SNAP_FT is a side of its face.
    Short,
    /// Its face is under SNAP_FT wide there.
    Narrow,
    /// It lies in no flat face with another triangle.
    Alone,
}

/// A triangle's height over its longest side, and that side's length.
fn height(t: &Tri) -> (f64, f64) {
    let longest = js_max(js_max(distance(&t[1], &t[0]), distance(&t[2], &t[1])), distance(&t[0], &t[2]));
    (if longest > 0.0 { length(&wound(t)) / longest } else { 0.0 }, longest)
}

/// The way a stored triangle (clockwise seen from outside) faces, as long as twice its area.
fn wound(t: &Tri) -> Vec3 {
    cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]))
}

/// Whether a triangle is a sliver as face_faults counts one.
pub fn is_thin(t: &Tri) -> bool {
    let (h, longest) = height(t);
    is_sliver(h, longest)
}

fn tri_of(m: &HullMesh, i: u32) -> Tri {
    m.tris[i as usize].v.map(|g| m.pos[g as usize])
}

/// The paint color in a corner's trailer (format/geometry.rs: a second UV's two floats, a glow's one, then the color's nine
/// bytes).
fn paint(extra: &[u8]) -> Option<&[u8]> {
    let has = *extra.first()?;
    let at = 1 + 8 * usize::from(has & 0x02 != 0) + 4 * usize::from(has & 0x04 != 0);
    if has & 0x10 != 0 { extra.get(at..at + 9) } else { None }
}

fn key(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

/// A flat face's outline: its sides by their corners, the corners on it, and both in the face's plane.
struct Outline {
    axes: [Vec3; 2],
    sides: HashSet<(u32, u32)>,
    corners: HashSet<u32>,
    lines: Vec<[Vec2; 2]>,
}

impl Outline {
    fn flat(&self, p: &Vec3) -> Vec2 {
        self.axes.each_ref().map(|e| dot(p, e))
    }

    /// How wide the face is at `p`, inside it, along `d` (a unit direction).
    fn width(&self, p: &Vec2, d: &Vec2) -> f64 {
        let (mut up, mut down) = (f64::INFINITY, f64::INFINITY);
        for [a, b] in &self.lines {
            let (e, w) = ([b[0] - a[0], b[1] - a[1]], [a[0] - p[0], a[1] - p[1]]);
            let det = d[1] * e[0] - d[0] * e[1];
            if det == 0.0 {
                continue;
            }
            let t = (w[1] * e[0] - w[0] * e[1]) / det;
            let s = (d[0] * w[1] - d[1] * w[0]) / det;
            if (-1e-9..=1.0 + 1e-9).contains(&s) {
                if t >= 0.0 {
                    up = js_min(up, t);
                } else {
                    down = js_min(down, -t);
                }
            }
        }
        up + down
    }
}

/// A mesh's flat faces, for judging its thin triangles by.
///
/// A face is the triangles that lie in one plane, joined by edges two of them share, up to where the paint changes: another
/// attribute block, or another paint color in the corners' trailers. UVs, normals, a glow and a second UV that differ end
/// nothing: they don't change the shape. The plane is a triangle's, the highest first, since a high one says its plane best.
/// A corner may be FUZZ off it, and outside that triangle as much as its corners, each FUZZ off, can move the plane there
/// (the file's 32-bit places leave a slanted face that uneven), but never more than FACE_OFF_FT. A triangle folded back over
/// its neighbors isn't of their face.
pub struct FlatFaces<'m> {
    m: &'m HullMesh,
    next: Neighbors,
    /// For each triangle, the one its face's plane is from. NONE for one with no plane that lies in no face.
    of: Vec<u32>,
    members: HashMap<u32, Vec<u32>>,
    outlines: RefCell<HashMap<u32, Rc<Outline>>>,
}

const NONE: u32 = u32::MAX;

impl<'m> FlatFaces<'m> {
    pub fn new(m: &'m HullMesh) -> FlatFaces<'m> {
        FlatFaces::without(m, &|_| false)
    }

    /// The flat faces the mesh has once the triangles `gone` names are taken away.
    pub fn without(m: &'m HullMesh, gone: &dyn Fn(u32) -> bool) -> FlatFaces<'m> {
        let count = m.tris.len();
        let next = neighbors(m);
        let high: Vec<f64> = (0..count as u32)
            .map(|i| {
                let t = tri_of(m, i);
                if gone(i) || tri_collapsed(&t) { 0.0 } else { height(&t).0 }
            })
            .collect();
        let mut seeds: Vec<u32> = (0..count as u32).filter(|i| high[*i as usize] >= LEAST_FT).collect();
        seeds.sort_by(|a, b| high[*b as usize].total_cmp(&high[*a as usize]).then(a.cmp(b)));
        let mut of = vec![NONE; count];
        let mut members: HashMap<u32, Vec<u32>> = HashMap::new();
        for seed in seeds {
            if of[seed as usize] != NONE {
                continue;
            }
            let t = tri_of(m, seed);
            let whole = wound(&t);
            let twice = length(&whole);
            let n = scale(&whole, 1.0 / twice);
            let in_plane = |p: &Vec3| {
                let off = dot(&n, &sub(p, &t[0])).abs();
                // The triangle's weights at p, whose sizes add up to 1 inside it and to more outside.
                let weight = |k: usize| (dot(&n, &wound(&[t[(k + 1) % 3], t[(k + 2) % 3], *p])) / twice).abs();
                off <= FUZZ || off <= js_min(FACE_OFF_FT, FUZZ * (weight(0) + weight(1) + weight(2)))
            };
            of[seed as usize] = seed;
            let mut mine = vec![seed];
            let mut k = 0;
            while k < mine.len() {
                let i = mine[k];
                k += 1;
                for side in 0..3 {
                    let Some(j) = next.across(i, side).filter(|j| of[*j as usize] == NONE && !gone(*j)) else { continue };
                    let q = tri_of(m, j);
                    if !same_paint(m, i, side, j) || !q.iter().all(in_plane) || (high[j as usize] >= LEAST_FT && !(dot(&wound(&q), &n) > 0.0)) {
                        continue;
                    }
                    of[j as usize] = seed;
                    mine.push(j);
                }
            }
            members.insert(seed, mine);
        }
        FlatFaces { m, next, of, members, outlines: RefCell::default() }
    }

    fn outline(&self, face: u32) -> Rc<Outline> {
        if let Some(o) = self.outlines.borrow().get(&face) {
            return o.clone();
        }
        let n = wound(&tri_of(self.m, face));
        let mut o = Outline { axes: plane_axes(&scale(&n, 1.0 / length(&n))), sides: HashSet::new(), corners: HashSet::new(), lines: vec![] };
        for &i in &self.members[&face] {
            let v = self.m.tris[i as usize].v;
            for k in 0..3 {
                let (a, b) = (v[k], v[(k + 1) % 3]);
                if self.next.across(i, k).is_some_and(|j| self.of[j as usize] == face) || a == b || !o.sides.insert(key(a, b)) {
                    continue;
                }
                o.corners.extend([a, b]);
                let line = [a, b].map(|g| o.flat(&self.m.pos[g as usize]));
                o.lines.push(line);
            }
        }
        let o = Rc::new(o);
        self.outlines.borrow_mut().insert(face, o.clone());
        o
    }

    /// What is wrong with triangle `i`, thin or with no area: None where it is neither, or is thin only by the way its face is cut.
    pub fn fault(&self, i: u32) -> Option<ThinFault> {
        let p = tri_of(self.m, i);
        if tri_collapsed(&p) {
            return Some(ThinFault::Line);
        }
        if !is_thin(&p) {
            return None;
        }
        if !(height(&p).0 >= LEAST_FT) {
            return Some(ThinFault::Line);
        }
        let face = self.of[i as usize];
        if self.members.get(&face).is_none_or(|l| l.len() < 2) {
            return Some(ThinFault::Alone);
        }
        let o = self.outline(face);
        let v = self.m.tris[i as usize].v;
        let side = |k: usize| distance(&p[k], &p[(k + 1) % 3]);
        for k in (0..3).filter(|k| side(*k) < SNAP_FT) {
            let (a, b) = (v[k], v[(k + 1) % 3]);
            if o.sides.contains(&key(a, b)) {
                return Some(ThinFault::Short);
            }
            // A short line across the face from one side of it to another.
            if o.corners.contains(&a) && o.corners.contains(&b) {
                return Some(ThinFault::Narrow);
            }
        }
        // How wide the face is square to the triangle's longest side, through its middle.
        let long = (1..3).fold(0, |best, k| if side(k) > side(best) { k } else { best });
        let [a, b, c] = [0, 1, 2].map(|k| o.flat(&p[(long + k) % 3]));
        let l = distance(&[a[0], a[1], 0.0], &[b[0], b[1], 0.0]);
        let across = [-(b[1] - a[1]) / l, (b[0] - a[0]) / l];
        let middle = [0, 1].map(|k| (a[k] + b[k] + c[k]) / 3.0);
        (o.width(&middle, &across) < SNAP_FT).then_some(ThinFault::Narrow)
    }

    /// The way triangle `i`'s face faces (a unit normal); None where it is in no face. A thin triangle's own normal says
    /// little, as its places are 32-bit.
    pub fn normal(&self, i: u32) -> Option<Vec3> {
        let face = self.of[i as usize];
        if face == NONE {
            return None;
        }
        let n = wound(&tri_of(self.m, face));
        Some(scale(&n, 1.0 / length(&n)))
    }

    /// Whether a corner of triangle `i` with normal `lit` is lit from behind: by the triangle's own facing and, for a thin
    /// one, by its face's too.
    pub fn lit_behind(&self, i: u32, lit: &Vec3) -> bool {
        let t = tri_of(self.m, i);
        dot(lit, &tri_normal(&t)) < behind_dot() && !(is_thin(&t) && self.normal(i).is_some_and(|n| dot(lit, &n) >= behind_dot()))
    }
}

/// Whether triangle `j`, over side `k` of triangle `i`, is painted as it is there.
fn same_paint(m: &HullMesh, i: u32, k: usize, j: u32) -> bool {
    let (t, u) = (&m.tris[i as usize], &m.tris[j as usize]);
    t.attr == u.attr
        && [k, (k + 1) % 3].into_iter().all(|x| {
            let y = u.v.iter().position(|v| *v == t.v[x]);
            y.is_none_or(|y| paint(&t.c[x].extra) == paint(&u.c[y].extra))
        })
}

/// The first thin triangle at fault among those `judged` names (by the triangle's number in the mesh and its face's): its
/// number. The flat faces are worked out only where one of them is thin.
pub fn first_fault(faces: &Arc<Mesh>, judged: &dyn Fn(u32, u32) -> bool) -> Option<u32> {
    let pos = faces.shape.pos.view();
    let thin: Vec<u32> = (0..faces.faces()).flat_map(|f| faces.tris(f).map(move |t| (t, f))).filter(|(t, f)| is_thin(&pos.tri(*t).map(|p| *p)) && judged(*t, *f)).map(|x| x.0).collect();
    if thin.is_empty() {
        return None;
    }
    // to_mesh has the mesh's triangles, by their numbers.
    let m = to_mesh(faces);
    let flat = FlatFaces::new(&m);
    thin.into_iter().find(|i| flat.fault(*i).is_some())
}

/// For a tool that goes another way when one refuses (the fillet): whether thin triangles are judged by their faces, and, where
/// they aren't, whether one stopped it that would have been no fault. So every way is tried with no thin triangle first, and
/// what could be built that way is built the same; only then are they tried again with `on`.
#[derive(Clone, Default)]
pub struct ThinWays {
    pub on: bool,
    pub stopped: Rc<Cell<bool>>,
    /// What is left of the work the tool may do in all, in corners cut into triangles; None for one that isn't held to any. The imprint counts its own and refuses past it.
    pub work: Option<Rc<Cell<f64>>>,
}

impl ThinWays {
    /// Whether thin triangles that are no fault are let through; where they aren't, notes that they stopped it.
    pub fn lets(&self) -> bool {
        if !self.on {
            self.stopped.set(true);
        }
        self.on
    }
}

/// Whether two triangles have the same three places, to the weld.
pub fn same_places(a: &Tri, b: &Tri) -> bool {
    a.iter().all(|p| b.iter().any(|q| fuzzy_eq(p, q)))
}

/// Of thin triangles `noted` while `faces` were made, by their places: whether each is at fault in them. One that is no
/// longer there is no fault.
pub fn noted_faults(faces: &Arc<Mesh>, noted: &[Tri]) -> Vec<bool> {
    let mut out = vec![false; noted.len()];
    if noted.is_empty() {
        return out;
    }
    let m = to_mesh(faces);
    let flat = FlatFaces::new(&m);
    for i in 0..m.tris.len() as u32 {
        let t = tri_of(&m, i);
        if !is_thin(&t) && !tri_collapsed(&t) {
            continue;
        }
        let mut fault = None;
        for (_, bad) in noted.iter().zip(&mut out).filter(|x| same_places(&t, x.0)) {
            *bad |= *fault.get_or_insert_with(|| flat.fault(i).is_some());
        }
    }
    out
}

/// The refusal of the first of `noted` at fault in `faces` (noted_faults), each with the refusal it would be.
pub fn first_noted<T>(faces: &Arc<Mesh>, noted: Vec<(Tri, T)>) -> Option<T> {
    let bad = noted_faults(faces, &noted.iter().map(|x| x.0).collect::<Vec<_>>());
    noted.into_iter().zip(bad).find(|x| x.1).map(|x| x.0 .1)
}

/// face_faults with its thin triangles, and the corners of thin ones lit from behind, judged by the faces they lie in:
/// never more faults than face_faults counts.
pub fn faults_by_face(faces: &Arc<Mesh>) -> FaceFaults {
    let all = face_faults(faces);
    if all.slivers == 0.0 && all.lit_behind == 0.0 {
        return all;
    }
    let m = to_mesh(faces);
    let flat = FlatFaces::new(&m);
    counted(faces, &|i, _| flat.fault(i).is_some(), &|i, _, lit| flat.lit_behind(i, lit))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::build::hull::kernel::{mesh_faces, Corner, MeshTri, NEW_FACE};
    use crate::build::hull::slice::{slice_faces, Plane, SliceOptions, SliceOptionsMode};

    /// A mesh over points in the plane z = 0, or as given, each triangle counter-clockwise seen from above (outside).
    fn mesh(pos: &[Vec3], tris: &[[u32; 3]]) -> HullMesh {
        let corner = |g: u32| Corner { pos: pos[g as usize], uv: [0.0; 2], normal: [0.0, 0.0, 1.0], extra: vec![0] };
        let tri = |t: &[u32; 3]| { let v = [t[0], t[2], t[1]]; MeshTri { v, c: v.map(corner), attr: vec![0], face: NEW_FACE, quad_of: None, group: crate::build::hull::kernel::NO_GROUP } };
        HullMesh { pos: pos.to_vec(), tris: tris.iter().map(tri).collect() }
    }

    /// A 10 by 4 plate with a corner 0.02 ft along its lower side: triangle 0 is a needle from there to the far corner.
    pub(crate) fn plate(left: Vec3) -> HullMesh {
        mesh(&[[0.0, 0.0, 0.0], [0.02, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 4.0, 0.0], left], &[[0, 1, 3], [1, 2, 3], [0, 3, 4]])
    }

    #[test]
    fn a_needle_inside_a_sound_flat_face_is_no_fault() {
        let m = plate([0.0, 4.0, 0.0]);
        assert!(is_thin(&tri_of(&m, 0)));
        assert_eq!(FlatFaces::new(&m).fault(0), None);
    }

    #[test]
    fn uvs_and_normals_end_no_face_and_paint_does() {
        let mut m = plate([0.0, 4.0, 0.0]);
        m.tris[0].c.iter_mut().for_each(|c| (c.uv, c.normal) = ([0.7, 0.2], [0.6, 0.0, 0.8]));
        assert_eq!(FlatFaces::new(&m).fault(0), None);
        m.tris[0].attr = vec![1, 3];
        assert_eq!(FlatFaces::new(&m).fault(0), Some(ThinFault::Alone));
    }

    #[test]
    fn a_short_side_a_narrow_face_and_a_line_are_faults() {
        // The corner 0.004 ft along the side.
        let mut short = plate([0.0, 4.0, 0.0]);
        short.pos[1] = [0.004, 0.0, 0.0];
        assert_eq!(FlatFaces::new(&short).fault(0), Some(ThinFault::Short));
        // A neck 0.005 ft wide that widens past its end.
        let neck = mesh(&[[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [5.0, 0.005, 0.0], [0.0, 0.005, 0.0], [10.0, 2.0, 0.0]], &[[0, 1, 2], [0, 2, 3], [2, 1, 4]]);
        assert_eq!(FlatFaces::new(&neck).fault(0), Some(ThinFault::Narrow));
        // Three corners on the plate's lower side, closing the gap a neighbor's corner leaves.
        let line = mesh(&[[0.0, 0.0, 0.0], [5.0, -1e-6, 0.0], [10.0, 0.0, 0.0], [10.0, 4.0, 0.0]], &[[0, 1, 2], [0, 2, 3]]);
        assert_eq!(FlatFaces::new(&line).fault(0), Some(ThinFault::Line));
    }

    #[test]
    fn a_split_through_a_needle_builds_and_a_short_side_still_refuses() {
        let split = |along: f64| {
            let mut m = plate([0.0, 4.0, 0.0]);
            m.pos[1] = [along, 0.0, 0.0];
            let faces = mesh_faces(&m, None, None).unwrap();
            slice_faces(&faces, &Plane { point: [5.0, 0.0, 0.0], normal: [1.0, 0.0, 0.0] }, &SliceOptions { mode: Some(SliceOptionsMode::Split), ..Default::default() }).ok()
        };
        // Each half is cut again as one face, which may leave no needle at all.
        let made = split(0.02).unwrap().faces;
        assert_eq!(first_fault(&made, &|_, _| true), None);
        assert!(split(0.008).is_none());
    }

    #[test]
    fn a_needle_on_a_bend_or_folded_back_is_a_fault() {
        // Two needles side by side, one bent a tenth of a radian from the other.
        let bent = mesh(&[[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [5.0, 0.009, 0.0], [5.0, 0.018, 0.0009]], &[[0, 1, 2], [0, 2, 3]]);
        assert_eq!(FlatFaces::new(&bent).fault(1), Some(ThinFault::Alone));
        // Turned over onto the plate: it runs back over the triangle beside it.
        let fold = mesh(&[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [5.0, 4.0, 0.0], [5.0, 0.005, 0.0]], &[[0, 1, 2], [1, 0, 3]]);
        assert_eq!(FlatFaces::new(&fold).fault(1), Some(ThinFault::Alone));
    }
}
