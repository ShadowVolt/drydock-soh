// SPDX-License-Identifier: MIT
//! One face cut into triangles again for a new outline, its picture staying where it was (FACES.md, "Cut again"). The one
//! cutter of every tool: it adds no point inside, and equal outlines give equal cuts whatever the order of their corners.
//!
//! A tool that changes a face's outline goes: `loops_of` for the outline as it is, `hidden_lines` for its hidden lines (all of
//! them may be given on, those outside the new outline are left out), `cut_again`, `Cut::put_in`, and at the end `split_sides`
//! once with every cut's border points.

use crate::build::cdt::{orient, triangulate, MAX_CDT_POINTS};
use crate::build::hull::fold::plane_of_loops;
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{bary_corner, center, edge_uses, lerp_corner, new_group, placed, plane_axes, Corner, EdgeUses, HullMesh, MeshTri, NEW_FACE, NO_GROUP, SNAP_FT};
use crate::build::hull::regions::{corners_of, field_weights, held_corner, holder_of, segment_dist, NORMAL_BEND, PLANE_FT};
use crate::build::hull::thin::LEAST_FT;
use crate::build::shapes::MIN_EDGE_FT;
use crate::format::errors::SohError;
use crate::geometry::rasterise::tri_collapsed;
use crate::planned::Makers;
use crate::vec3::{add, area_twice, cross, dot, length, lerp_weighted, mid, newell, scale, sub, Vec2, Vec3};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How far UVs may be from going on evenly over an edge and still count as even: an eighth of a texel of the largest image
/// (2048), which nobody sees. The 32-bit places of a corner 100 ft out alone move a UV by up to a tenth of that.
pub const HIDDEN_UV: f64 = 1.0 / (8.0 * 2048.0);
/// The same for two normals at one corner: 0.06 degrees.
const HIDDEN_NORMAL: f64 = 1e-3;
/// The same for a glow or a paint color's channel, each from 0 to 1: half a step of 8 bits.
const HIDDEN_SHADE: f64 = 0.5 / 255.0;
/// How far toward a triangle's middle, as a share of the way, the side of a hidden line is read from.
const NUDGE: f64 = 1e-3;

/// The face as it was: what its corners carry is read from these triangles, never from a new cut.
#[derive(Clone, Copy)]
pub struct OldFace<'a> {
    /// Its points where they were before the edit.
    pub m: &'a HullMesh,
    pub tris: &'a [u32],
}

/// The face as it is to be.
///
/// A point of the old face keeps what it carried there, wherever `pos` has it now: its picture stretches. For a picture that
/// stays where it is, give the new place as a new point: what isn't a point of the old face is read by its place.
#[derive(Clone, Copy)]
pub struct NewOutline<'a> {
    /// The outer loop, then the holes, by places in `pos`, in stored winding as `Face::loops` has them. A loop of two points is
    /// a slit: an edge inside that another face stands on, which the cut keeps.
    pub loops: &'a [Vec<u32>],
    /// Edges inside to keep, by places in `pos`: `hidden_lines` of the old face. What of them lies outside the new outline is
    /// left out here. Without a line, the corners it parted keep what they have, and the picture stretches between them.
    pub lines: &'a [[u32; 2]],
    /// Every point the two name. The old mesh's come first, by their old numbers, moved ones where they are now.
    pub pos: &'a [Vec3],
}

pub struct Cut {
    /// The new triangles, all of one new group, by `NewOutline::pos`; a point of `border` k has the number `pos.len() + k`.
    /// The two halves of a plain four-cornered face name each other in `quad_of`, by their places here.
    pub tris: Vec<MeshTri>,
    /// Points put on a side where a hidden line meets it: the side's two ends as `loops` has them, and the place. In order
    /// along each side. The caller gives each to the face on the side's other side too, or a T-junction is left
    /// (`split_sides`).
    pub border: Vec<([u32; 2], Vec3)>,
}

impl Cut {
    /// Puts the triangles after those of `m`, and the border points after its points. `given` is how many points
    /// `NewOutline::pos` had, which `m` has under the same numbers. Gives the border points as `split_sides` takes them.
    pub fn put_in(self, m: &mut HullMesh, given: usize) -> Vec<([u32; 2], u32)> {
        let (points, tris) = (m.pos.len() as u32, m.tris.len() as u32);
        let given = given as u32;
        let id = |g: u32| if g < given { g } else { points + g - given };
        m.tris.extend(self.tris.into_iter().map(|t| MeshTri { v: t.v.map(id), quad_of: t.quad_of.map(|q| tris + q), ..t }));
        self.border.into_iter().enumerate().map(|(k, (side, p))| {
            m.pos.push(p);
            (side, points + k as u32)
        }).collect()
    }
}

/// The outline of some triangles as closed loops: the outer one first, in stored winding, every point on it named. A loop that
/// comes back to a point is two loops there, and a slit (an edge between two of them that another triangle stands on) a loop of
/// two points. None where two of the triangles run the same way along an edge (a fold); empty for a closed surface.
pub fn loops_of(m: &HullMesh, tris: &[u32]) -> Option<Vec<Vec<u32>>> {
    loops_in(m, &edge_uses(m), tris)
}

/// `loops_of` for a mesh whose edges are known: for more than one set of triangles of a mesh.
pub fn loops_in(m: &HullMesh, uses: &EdgeUses, tris: &[u32]) -> Option<Vec<Vec<u32>>> {
    let mut directed: HashSet<(u32, u32)> = HashSet::with_capacity(tris.len() * 3);
    for i in tris {
        let v = m.tris[*i as usize].v;
        for k in 0..3 {
            let e = (v[k], v[(k + 1) % 3]);
            if e.0 != e.1 && !directed.insert(e) {
                return None;
            }
        }
    }
    let mut sides: Vec<(u32, u32)> = directed.iter().copied().filter(|(a, b)| {
        !directed.contains(&(*b, *a)) || uses.get(&(*a.min(b), *a.max(b))).is_some_and(|l| l.iter().filter(|i| three_points(m, **i)).count() > 2)
    }).collect();
    // Descending, so that the lowest end is taken first.
    sides.sort_unstable_by(|a, b| b.cmp(a));
    let mut next: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    sides.iter().for_each(|(a, b)| next.entry(*a).or_default().push(*b));
    let starts: Vec<u32> = next.keys().copied().collect();
    let mut loops: Vec<Vec<u32>> = vec![];
    for start in starts {
        while let Some(first) = next.get_mut(&start).and_then(Vec::pop) {
            let mut path = vec![start];
            let mut at: HashMap<u32, usize> = HashMap::from([(start, 0)]);
            let mut cur = first;
            loop {
                if let Some(k) = at.get(&cur).copied() {
                    let closed = path.split_off(k);
                    closed.iter().for_each(|g| {
                        at.remove(g);
                    });
                    loops.push(closed);
                    if path.is_empty() {
                        break;
                    }
                }
                at.insert(cur, path.len());
                path.push(cur);
                // Every point has as many sides that come to it as leave it.
                cur = next.get_mut(&cur).and_then(Vec::pop)?;
            }
        }
    }
    let Some(from) = loops.first().map(|l| m.pos[l[0] as usize]) else { return Some(loops) };
    let area: Vec<Vec3> = loops.iter().map(|l| newell(&l.iter().map(|g| sub(&m.pos[*g as usize], &from)).collect::<Vec<_>>())).collect();
    let n = area.iter().fold([0.0; 3], |s, a| add(&s, a));
    let outer = (1..loops.len()).fold(0, |best, k| if dot(&area[k], &n) > dot(&area[best], &n) { k } else { best });
    loops[..=outer].rotate_right(1);
    Some(loops)
}

/// Whether a triangle's corners are three points. One with two corners in one counts for nothing at an edge.
fn three_points(m: &HullMesh, i: u32) -> bool {
    let [a, b, c] = m.tris[i as usize].v;
    a != b && b != c && c != a
}

/// Whether some triangles hang together by edges two of them share, not by points alone.
pub fn in_one_piece(m: &HullMesh, tris: &[u32]) -> bool {
    pieces_of(m, tris).len() < 2
}

/// Some triangles sorted into the pieces that hang together by edges two of them share, each in the order given.
pub fn pieces_of(m: &HullMesh, tris: &[u32]) -> Vec<Vec<u32>> {
    let place: HashMap<u32, u32> = tris.iter().enumerate().map(|(k, i)| (*i, k as u32)).collect();
    let mut up = Union::new(tris.len());
    inner_edges(m, tris).iter().for_each(|(_, [i, j])| up.join(place[i], place[j]));
    let (of, count) = up.numbers();
    let mut out = vec![vec![]; count];
    tris.iter().zip(of).for_each(|(i, k)| out[k as usize].push(*i));
    out
}

/// What a trailer says in numbers (format/geometry.rs: a second UV's two floats, a glow's one, then the color's eleven bytes):
/// each with how far apart two of it may be and be even. Its other bytes have to be the same.
fn trailer_numbers(extra: &[u8]) -> Option<(Vec<u8>, Vec<(f64, f64)>)> {
    let Some(&has) = extra.first() else { return Some((vec![], vec![])) };
    let (mut at, mut same, mut out) = (1, vec![has], vec![]);
    let mut float = |at: &mut usize, by: f64| -> Option<()> {
        let b = extra.get(*at..*at + 4)?;
        out.push((f64::from(f32::from_be_bytes([b[0], b[1], b[2], b[3]])), by));
        *at += 4;
        Some(())
    };
    if has & 0x02 != 0 {
        float(&mut at, HIDDEN_UV)?;
        float(&mut at, HIDDEN_UV)?;
    }
    if has & 0x04 != 0 {
        float(&mut at, HIDDEN_SHADE)?;
    }
    if has & 0x10 != 0 {
        let b = extra.get(at..at + 9)?;
        same.extend(&b[..3]);
        out.extend([3, 5, 7].map(|p| (f64::from(u16::from_be_bytes([b[p], b[p + 1]])) / 65535.0, HIDDEN_SHADE)));
        at += 9;
    }
    same.extend(&extra[at..]);
    Some((same, out))
}

/// Whether trailer `x` is what those of a triangle's corners, mixed at weights `w`, give. One that can't be read has to be the same.
fn even_trailers(c: [&Corner; 3], w: &Vec3, x: &Corner) -> bool {
    if c.iter().all(|c| c.extra == x.extra) {
        return true;
    }
    let (Some(x), [Some(a), Some(b), Some(c)]) = (trailer_numbers(&x.extra), c.map(|c| trailer_numbers(&c.extra))) else { return false };
    let all = [&a, &b, &c];
    all.iter().all(|t| t.0 == x.0 && t.1.len() == x.1.len())
        && x.1.iter().enumerate().all(|(k, (v, by))| (all[0].1[k].0 * w[0] + all[1].1[k].0 * w[1] + all[2].1[k].0 * w[2] - v).abs() <= *by)
}

fn near(a: &[f64], b: &[f64], by: f64) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= by)
}

/// Whether two corners at one point carry the same, as far as anyone sees.
pub(crate) fn same_carried(a: &Corner, b: &Corner) -> bool {
    same_picture(a, b) && near(&a.normal, &b.normal, HIDDEN_NORMAL)
}

/// The same but for their light.
pub(crate) fn same_picture(a: &Corner, b: &Corner) -> bool {
    near(&a.uv, &b.uv, HIDDEN_UV) && even_trailers([a; 3], &[1.0, 0.0, 0.0], b)
}

/// Whether UVs, shading and trailers go on evenly from triangle `i` over the edge `e` to triangle `j`.
fn goes_on(m: &HullMesh, i: u32, j: u32, e: [u32; 2]) -> bool {
    // Read from the triangle that is higher over the edge: its numbers say more about its field.
    let high = |i: u32| {
        let at = m.tris[i as usize].v.map(|g| m.pos[g as usize]);
        length(&cross(&sub(&at[1], &at[0]), &sub(&at[2], &at[0]))) / length(&sub(&m.pos[e[1] as usize], &m.pos[e[0] as usize]))
    };
    let (hi, hj) = (high(i), high(j));
    let (i, j, h) = if hj > hi { (j, i, hj) } else { (i, j, hi) };
    let (ti, tj) = (&m.tris[i as usize], &m.tris[j as usize]);
    let at = |t: &MeshTri, g: u32| t.v.iter().position(|v| *v == g);
    if !e.iter().all(|g| matches!((at(ti, *g), at(tj, *g)), (Some(x), Some(y)) if same_carried(&ti.c[x], &tj.c[y]))) {
        return false;
    }
    let Some(far) = (0..3).find(|k| !e.contains(&tj.v[*k])).filter(|_| h >= LEAST_FT) else { return true };
    let (x, [a, b, c]) = (&tj.c[far], &ti.c);
    let [wa, wb] = field_weights(&ti.v.map(|g| m.pos[g as usize]), &m.pos[tj.v[far] as usize]);
    let w = [wa, wb, 1.0 - wa - wb];
    let normal: Vec3 = std::array::from_fn(|k| w[0] * a.normal[k] + w[1] * b.normal[k] + w[2] * c.normal[k]);
    let l = length(&normal);
    l > 0.0
        && near(&[0, 1].map(|k| w[0] * a.uv[k] + w[1] * b.uv[k] + w[2] * c.uv[k]), &x.uv, HIDDEN_UV)
        && near(&scale(&normal, 1.0 / l), &x.normal, NORMAL_BEND)
        && even_trailers([a, b, c], &w, x)
}

/// The edges inside a face, by welded points, the lower first, over which its UVs, shading or trailers don't go on evenly.
pub fn hidden_lines(m: &HullMesh, tris: &[u32]) -> Vec<[u32; 2]> {
    inner_edges(m, tris).into_iter().filter(|(e, [i, j])| !goes_on(m, *i, *j, *e)).map(|x| x.0).collect()
}

/// The edges two of the triangles share, the lower point first, ascending, with the two. An edge of more is left out.
fn inner_edges(m: &HullMesh, tris: &[u32]) -> Vec<([u32; 2], [u32; 2])> {
    let mut uses: BTreeMap<[u32; 2], Vec<u32>> = BTreeMap::new();
    for &i in tris {
        let v = m.tris[i as usize].v;
        for k in 0..3 {
            let (a, b) = (v[k], v[(k + 1) % 3]);
            if a != b {
                uses.entry([a.min(b), a.max(b)]).or_default().push(i);
            }
        }
    }
    uses.into_iter().filter_map(|(e, on)| Some((e, <[u32; 2]>::try_from(on).ok().filter(|[i, j]| i != j)?))).collect()
}

/// A plane's own two axes, from one of its points, so places far from the origin keep their digits.
struct Frame {
    from: Vec3,
    axes: [Vec3; 2],
}

impl Frame {
    fn new(from: Vec3, n: &Vec3) -> Frame {
        Frame { from, axes: plane_axes(n) }
    }

    fn flat(&self, p: &Vec3) -> Vec2 {
        let d = sub(p, &self.from);
        self.axes.each_ref().map(|e| dot(&d, e))
    }
}

/// Whether a counterclockwise triangle has a point in it, or as good as.
fn holds([a, b, c]: &[Vec2; 3], q: &Vec2) -> bool {
    let least = -1e-6 * orient(a, b, c);
    orient(a, b, q) >= least && orient(b, c, q) >= least && orient(c, a, q) >= least
}

fn middle_of(t: &[Vec2; 3]) -> Vec2 {
    [0, 1].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0)
}

/// By place: x, then y, then z.
fn by_place(a: &Vec3, b: &Vec3) -> Ordering {
    (0..3).map(|k| a[k].total_cmp(&b[k])).find(|o| o.is_ne()).unwrap_or(Ordering::Equal)
}

/// Groups that are joined two at a time, each by its lowest.
pub(crate) struct Union(Vec<u32>);

impl Union {
    pub fn new(n: usize) -> Union {
        Union((0..n as u32).collect())
    }

    fn root(&mut self, mut k: u32) -> u32 {
        while self.0[k as usize] != k {
            self.0[k as usize] = self.0[self.0[k as usize] as usize];
            k = self.0[k as usize];
        }
        k
    }

    pub fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b) as usize] = a.min(b);
    }

    /// Each one's group, numbered from 0 as they are first met, and how many there are.
    pub fn numbers(&mut self) -> (Vec<u32>, usize) {
        let mut names: HashMap<u32, u32> = HashMap::new();
        let of = (0..self.0.len() as u32).map(|k| {
            let (r, next) = (self.root(k), names.len() as u32);
            *names.entry(r).or_insert(next)
        }).collect();
        (of, names.len())
    }
}

/// What the old face carries, by place and by point.
struct Carried<'a> {
    old: &'a OldFace<'a>,
    n: Vec3,
    frame: Frame,
    /// Its triangles in its plane, counterclockwise.
    flat: Vec<[Vec2; 3]>,
    /// Its even areas, which hidden lines part: which each triangle is in, and each one's triangles with their places.
    area_of: Vec<u32>,
    areas: Vec<(Vec<u32>, Vec<[Vec2; 3]>)>,
    /// The triangles at each of its points, by their places in `flat`.
    at: HashMap<u32, Vec<u32>>,
}

impl<'a> Carried<'a> {
    /// None for a face without area.
    fn of(old: &'a OldFace<'a>) -> Option<Carried<'a>> {
        let m = old.m;
        let at = |i: &u32| m.tris[*i as usize].v.map(|g| m.pos[g as usize]);
        let n = old.tris.iter().map(at).fold([0.0; 3], |s, [a, b, c]| add(&s, &cross(&sub(&b, &a), &sub(&c, &a))));
        let l = length(&n);
        if !(l > 0.0) {
            return None;
        }
        let n = scale(&n, 1.0 / l);
        let frame = Frame::new(at(old.tris.first()?)[0], &n);
        let flat: Vec<[Vec2; 3]> = old.tris.iter().map(|i| at(i).map(|p| frame.flat(&p))).collect();
        let place: HashMap<u32, u32> = old.tris.iter().enumerate().map(|(k, i)| (*i, k as u32)).collect();
        let mut up = Union::new(old.tris.len());
        for (e, [i, j]) in inner_edges(m, old.tris) {
            if goes_on(m, i, j, e) {
                up.join(place[&i], place[&j]);
            }
        }
        let (area_of, count) = up.numbers();
        let mut areas = vec![(vec![], vec![]); count];
        let mut points: HashMap<u32, Vec<u32>> = HashMap::new();
        for (k, i) in old.tris.iter().enumerate() {
            let a = &mut areas[area_of[k] as usize];
            a.0.push(k as u32);
            a.1.push(flat[k]);
            m.tris[*i as usize].v.iter().for_each(|g| points.entry(*g).or_default().push(k as u32));
        }
        Some(Carried { old, n, frame, flat, area_of, areas, at: points })
    }

    /// Where point `g` of the new outline is on the face as it was: its old place for one of the old face's.
    fn place(&self, g: u32, now: &Vec3) -> Vec3 {
        if self.at.contains_key(&g) { self.old.m.pos[g as usize] } else { *now }
    }

    /// What point `g` carries in a new triangle over `area` whose middle was at `toward`. `parted`: a hidden line comes to it.
    fn corner(&self, area: u32, g: u32, now: &Vec3, toward: &Vec2, parted: bool) -> Corner {
        let m = self.old.m;
        let was = self.place(g, now);
        let p = self.frame.flat(&was);
        // A little inside the triangle, so that beside a line it is read from the line's right side.
        let q = [0, 1].map(|k| p[k] + NUDGE * (toward[k] - p[k]));
        let users = self.at.get(&g).map_or(&[][..], |l| l);
        let mut own: Vec<u32> = users.iter().copied().filter(|k| self.area_of[*k as usize] == area).collect();
        if own.is_empty() && !parted {
            own = users.to_vec();
        }
        if let Some(&first) = own.first() {
            let corner = |k: u32| {
                let t = &m.tris[self.old.tris[k as usize] as usize];
                &t.c[t.v.iter().position(|v| *v == g).unwrap_or(0)]
            };
            let one = own[1..].iter().all(|k| same_carried(corner(first), corner(*k)));
            let k = if one { first } else { own[holder_of(&own.iter().map(|k| self.flat[*k as usize]).collect::<Vec<_>>(), &q)] };
            return Corner { pos: *now, ..corner(k).clone() };
        }
        let (tris, flat) = &self.areas[area as usize];
        let h = holder_of(flat, &q);
        let i = self.old.tris[tris[h] as usize];
        let c = held_corner(m, i, &was, &self.n);
        // Outside the old face its picture goes on, but not its shading, which would turn over sooner or later.
        let [a, b, d] = &flat[h];
        let all = orient(a, b, d);
        let w = [orient(b, d, &p) / all, orient(d, a, &p) / all, orient(a, b, &p) / all];
        if w.iter().all(|x| *x >= -1e-6) {
            return Corner { pos: *now, ..c };
        }
        let w = w.map(|x| if x > 0.0 { x } else { 0.0 });
        let near = bary_corner(&corners_of(m, i), &scale(&w, 1.0 / (w[0] + w[1] + w[2])));
        Corner { pos: *now, uv: c.uv, ..near }
    }
}

/// The outline's sides, each once, by place; and which of them are slits, with the face on both sides. None where the outline
/// runs twice the same way along a side.
fn sides_of(loops: &[Vec<u32>], pos: &[Vec3]) -> Option<Vec<([u32; 2], bool)>> {
    let order = |a: &u32, b: &u32| by_place(&pos[*a as usize], &pos[*b as usize]).then(a.cmp(b));
    let mut at: HashMap<[u32; 2], usize> = HashMap::new();
    let mut out: Vec<([u32; 2], bool)> = vec![];
    for l in loops {
        for k in 0..l.len() {
            let [a, b] = [l[k], l[(k + 1) % l.len()]];
            if at.insert([a, b], out.len()).is_some() {
                return None;
            }
            match at.get(&[b, a]) {
                Some(&o) => out[o] = (if order(&a, &b).is_lt() { [a, b] } else { [b, a] }, true),
                None => out.push(([a, b], false)),
            }
        }
    }
    out.sort_by(|(s, _), (t, _)| order(&s[0], &t[0]).then_with(|| order(&s[1], &t[1])));
    Some(out)
}

/// A side or a line in the plane, by its two points.
type Seg = ([u32; 2], [Vec2; 2]);

/// Whether two segments cross inside both.
fn cross_inside([a, b]: &[Vec2; 2], [c, d]: &[Vec2; 2]) -> bool {
    orient(a, b, c) * orient(a, b, d) < 0.0 && orient(c, d, a) * orient(c, d, b) < 0.0
}

/// Whether two different sides have more in common than an end both name.
fn meet((v, s): &Seg, (w, t): &Seg) -> bool {
    let on = |p: &Vec2, s: &[Vec2; 2]| segment_dist(p, &s[0], &s[1]) <= PLANE_FT;
    (v.iter().all(|g| !w.contains(g)) && cross_inside(s, t))
        || (0..2).any(|k| (!v.contains(&w[k]) && on(&t[k], s)) || (!w.contains(&v[k]) && on(&s[k], t)))
}

/// The pairs of segments for which `hit` holds, by their places, the lower first. Only those whose boxes meet are asked.
fn pairs_where(segs: &[Seg], hit: impl Fn(&Seg, &Seg) -> bool) -> Vec<(usize, usize)> {
    let span = |s: &Seg, k: usize| (s.1[0][k].min(s.1[1][k]) - PLANE_FT, s.1[0][k].max(s.1[1][k]) + PLANE_FT);
    let mut order: Vec<usize> = (0..segs.len()).collect();
    order.sort_by(|a, b| span(&segs[*a], 0).0.total_cmp(&span(&segs[*b], 0).0).then(a.cmp(b)));
    let mut out = vec![];
    for (x, &i) in order.iter().enumerate() {
        let (right, up) = (span(&segs[i], 0).1, span(&segs[i], 1));
        for &j in order[x + 1..].iter().take_while(|j| span(&segs[**j], 0).0 <= right) {
            let v = span(&segs[j], 1);
            if v.0 <= up.1 && up.0 <= v.1 && hit(&segs[i], &segs[j]) {
                out.push((i.min(j), i.max(j)));
            }
        }
    }
    out.sort_unstable();
    out
}

/// Whether a point is inside the outline: its sides, but for the slits, go round it once.
fn inside(sides: &[Seg], q: &Vec2) -> bool {
    let turns = sides.iter().fold(0, |n, (_, [a, b])| {
        if a[1] <= q[1] {
            n + i32::from(b[1] > q[1] && orient(a, b, q) > 0.0)
        } else {
            n - i32::from(b[1] <= q[1] && orient(a, b, q) < 0.0)
        }
    });
    turns == 1
}

/// The hidden lines as they lie in the new outline.
struct Lines {
    /// By points; a border point k has the number `given + k`.
    pieces: Vec<[u32; 2]>,
    /// Each border point's side, how far along it, and its place; by side, then along.
    border: Vec<(usize, f64, Vec3)>,
}

/// Cuts the hidden lines at the outline: what is inside stays, and ends on a corner of the outline where one is within SNAP_FT
/// of where the line meets a side, else on a new point of that side. A line that then would cross the outline or another line
/// (which it can only where a corner was dragged over it) goes. `rim`: the sides that aren't slits.
fn lines_inside(sides: &[Seg], rim: &[Seg], lines: &[[u32; 2]], pos: &[Vec3], flat: &dyn Fn(u32) -> Vec2) -> Lines {
    let given = pos.len() as u32;
    let mut out = Lines { pieces: vec![], border: vec![] };
    let at_side: HashSet<[u32; 2]> = sides.iter().flat_map(|(v, _)| [*v, [v[1], v[0]]]).collect();
    // The sides each corner of the outline is an end of.
    let mut ends: HashMap<u32, Vec<usize>> = HashMap::new();
    for (k, (v, _)) in sides.iter().enumerate() {
        v.iter().for_each(|g| ends.entry(*g).or_default().push(k));
    }
    let mut corners: Vec<(u32, Vec2)> = sides.iter().flat_map(|(v, p)| [(v[0], p[0]), (v[1], p[1])]).collect();
    corners.sort_by(|a, b| by_place(&pos[a.0 as usize], &pos[b.0 as usize]).then(a.0.cmp(&b.0)));
    corners.dedup_by_key(|c| c.0);
    let place = |g: u32| &pos[g as usize];
    let mut lines: Vec<[u32; 2]> = lines.iter().map(|&[a, b]| if by_place(place(a), place(b)).then(a.cmp(&b)).is_gt() { [b, a] } else { [a, b] }).collect();
    lines.sort_by(|a, b| by_place(place(a[0]), place(b[0])).then(by_place(place(a[1]), place(b[1]))).then(a.cmp(b)));
    lines.dedup();
    let size = |k: usize| { let [a, b] = &sides[k].1; segment_dist(a, b, b) };
    for [a, b] in lines {
        if a == b || at_side.contains(&[a, b]) {
            continue;
        }
        let line = [flat(a), flat(b)];
        let along = |t: f64| [0, 1].map(|k| line[0][k] + t * (line[1][k] - line[0][k]));
        let long = segment_dist(&line[0], &line[1], &line[1]);
        // Where the line meets the outline, and its own ends.
        let mut on: Vec<(f64, u32)> = vec![];
        // The point for a place on side k: one there already, or near enough.
        let point = |border: &mut Vec<(usize, f64, Vec3)>, k: usize, s: f64| {
            let ([c, d], l) = (sides[k].0, size(k));
            if s * l < SNAP_FT || (1.0 - s) * l < SNAP_FT {
                return if s < 0.5 { c } else { d };
            }
            let there = border.iter().position(|(o, t, _)| *o == k && (s - t).abs() * l < SNAP_FT);
            given + there.unwrap_or_else(|| {
                border.push((k, s, lerp_weighted(place(c), place(d), s)));
                border.len() - 1
            }) as u32
        };
        // A border point made for a piece that is then left out goes again.
        let before = out.border.clone();
        for (t, g, p) in [(0.0, a, line[0]), (1.0, b, line[1])] {
            let off = |k: &usize| segment_dist(&p, &sides[*k].1[0], &sides[*k].1[1]);
            let side = if ends.contains_key(&g) { None } else { (0..sides.len()).find(|k| off(k) <= MIN_EDGE_FT) };
            on.push((t, side.map_or(g, |k| {
                let [c, d] = &sides[k].1;
                let e = [d[0] - c[0], d[1] - c[1]];
                let s = ((p[0] - c[0]) * e[0] + (p[1] - c[1]) * e[1]) / (e[0] * e[0] + e[1] * e[1]);
                point(&mut out.border, k, s.clamp(0.0, 1.0))
            })));
        }
        for (g, p) in corners.iter().filter(|c| c.0 != a && c.0 != b) {
            if segment_dist(p, &line[0], &line[1]) <= MIN_EDGE_FT {
                let t = ((p[0] - line[0][0]) * (line[1][0] - line[0][0]) + (p[1] - line[0][1]) * (line[1][1] - line[0][1])) / (long * long);
                on.push((t, *g));
            }
        }
        for (k, (v, s)) in sides.iter().enumerate() {
            if v.contains(&a) || v.contains(&b) || !cross_inside(&line, s) {
                continue;
            }
            let (c, d) = (orient(&line[0], &line[1], &s[0]), orient(&line[0], &line[1], &s[1]));
            let (e, f) = (orient(&s[0], &s[1], &line[0]), orient(&s[0], &s[1], &line[1]));
            on.push((e / (e - f), point(&mut out.border, k, c / (c - d))));
        }
        on.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        let sides_at = |g: u32| if g >= given { vec![out.border[(g - given) as usize].0] } else { ends.get(&g).cloned().unwrap_or_default() };
        let where_is = |g: u32| if g >= given { let (k, s, _) = &out.border[(g - given) as usize]; let [c, d] = &sides[*k].1; [0, 1].map(|x| c[x] + s * (d[x] - c[x])) } else { flat(g) };
        let mut mine = vec![];
        for w in on.windows(2) {
            let ((s, x), (t, y)) = (w[0], w[1]);
            let beside = sides_at(x).iter().any(|k| sides_at(y).contains(k));
            if x == y || (t - s) * long < MIN_EDGE_FT || beside || !inside(rim, &along((s + t) / 2.0)) {
                continue;
            }
            let piece: Seg = ([x, y], [where_is(x), where_is(y)]);
            let hits = |v: &[u32; 2], p: &[Vec2; 2]| !v.contains(&x) && !v.contains(&y) && cross_inside(&piece.1, p);
            if sides.iter().any(|(v, p)| hits(v, p)) || out.pieces.iter().any(|v| hits(v, &v.map(where_is))) {
                continue;
            }
            mine.push([x, y]);
        }
        // The border points this line alone made and doesn't end on after all. The last ones, so no number changes but theirs.
        let used: HashSet<u32> = mine.iter().flatten().copied().collect();
        let made: Vec<_> = out.border.drain(before.len()..).collect();
        let mut names: HashMap<u32, u32> = HashMap::new();
        for (k, b) in made.into_iter().enumerate() {
            let was = given + (before.len() + k) as u32;
            if used.contains(&was) {
                names.insert(was, given + out.border.len() as u32);
                out.border.push(b);
            }
        }
        out.pieces.extend(mine.into_iter().map(|p| p.map(|g| names.get(&g).copied().unwrap_or(g))));
    }
    // By side, then along it.
    let mut order: Vec<usize> = (0..out.border.len()).collect();
    order.sort_by(|a, b| (out.border[*a].0).cmp(&out.border[*b].0).then(out.border[*a].1.total_cmp(&out.border[*b].1)));
    let mut names = vec![0; order.len()];
    order.iter().enumerate().for_each(|(new, old)| names[*old] = given + new as u32);
    out.pieces.iter_mut().flatten().filter(|g| **g >= given).for_each(|g| *g = names[(*g - given) as usize]);
    out.border = order.iter().map(|k| out.border[*k]).collect();
    out
}

/// The loops from their first point by place, the holes by theirs: one form whatever order they came in.
fn in_one_form(loops: &[Vec<u32>], pos: &[Vec3]) -> Vec<Vec<u32>> {
    let order = |a: &u32, b: &u32| by_place(&pos[*a as usize], &pos[*b as usize]).then(a.cmp(b));
    let mut out: Vec<Vec<u32>> = loops.iter().map(|l| {
        let mut l = l.clone();
        let first = (0..l.len()).min_by(|a, b| order(&l[*a], &l[*b])).unwrap_or(0);
        l.rotate_left(first);
        l
    }).collect();
    if let Some(holes) = out.get_mut(1..) {
        holes.sort_by(|a, b| a.first().zip(b.first()).map_or(Ordering::Equal, |(x, y)| order(x, y)).then_with(|| a.cmp(b)));
    }
    out
}

/// Cuts a face again. Refused, naming a place, for an outline that crosses itself, turns inside out or has no area. An outline
/// that didn't change isn't sent here: its stored faces stay as they were.
///
/// Whether the outline is flat isn't asked: it is cut as it lies in its fitted plane. Nor whether a triangle is thin: that is
/// judged by the outline, in the finished mesh (thin.rs).
pub fn cut_again(old: &OldFace<'_>, new: &NewOutline<'_>, what: &str) -> Result<Cut, SohError> {
    let refuse = |text: String| SohError::new(format!("{what}: {text}"));
    let given = new.pos.len();
    let at = |g: u32| &new.pos[g as usize];
    let loops = in_one_form(new.loops, new.pos);
    let rings: Vec<Vec<Vec3>> = loops.iter().map(|l| l.iter().map(|g| *at(*g)).collect()).collect();
    let around = || rings.first().filter(|r| !r.is_empty()).map_or_else(|| "a place without points".to_owned(), |r| point_text(&center(r)));
    let no_area = || refuse(format!("it would leave a face with no area at {}", around()));
    let plane = plane_of_loops(rings.iter().map(|r| &r[..])).filter(|_| loops[0].len() > 2 && loops.iter().all(|l| l.len() > 1)).ok_or_else(no_area)?;
    let carried = Carried::of(old).ok_or_else(no_area)?;
    if !(dot(&carried.n, &plane.n) > 0.0) {
        return Err(refuse(format!("it would turn the face at {} inside out", around())));
    }
    let frame = Frame::new(rings[0][0], &plane.n);
    let flat = |g: u32| frame.flat(at(g));

    // The outline, which mustn't meet itself but in corners.
    let crosses = |p: &Vec3| refuse(format!("the outline of a face would cross or touch itself at {}", point_text(p)));
    let (sides, slit): (Vec<Seg>, Vec<bool>) = sides_of(&loops, new.pos).ok_or_else(|| crosses(&center(&rings[0])))?.into_iter().map(|(v, slit)| ((v, v.map(flat)), slit)).unzip();
    let rim: Vec<Seg> = sides.iter().zip(&slit).filter(|x| !x.1).map(|x| *x.0).collect();
    if let Some((i, _)) = pairs_where(&sides, meet).first() {
        let [a, b] = sides[*i].0;
        return Err(crosses(&mid(at(a), at(b))));
    }
    let area: f64 = loops.iter().map(|l| area_twice(&l.iter().map(|g| flat(*g)).collect::<Vec<_>>())).sum();
    if !(area > 0.0) {
        return Err(no_area());
    }
    let Lines { pieces, border } = lines_inside(&sides, &rim, new.lines, new.pos, &flat);
    let place = |g: u32| if (g as usize) < given { at(g) } else { &border[g as usize - given].2 };

    // The points by place, so that among equal cuts their places decide.
    let mut ids: Vec<u32> = loops.iter().flatten().chain(pieces.iter().flatten()).copied().collect();
    ids.extend((0..border.len()).map(|k| (given + k) as u32));
    ids.sort_by(|a, b| by_place(place(*a), place(*b)).then(a.cmp(b)));
    ids.dedup();
    let local: HashMap<u32, u32> = ids.iter().enumerate().map(|(k, g)| (*g, k as u32)).collect();
    let points: Vec<Vec2> = ids.iter().map(|g| frame.flat(place(*g))).collect();
    let mut segs: Vec<[u32; 2]> = vec![];
    // For each piece of a side, whether it is of a slit.
    let mut both: Vec<bool> = vec![];
    let mut next = 0;
    for (k, ([a, b], _)) in sides.iter().enumerate() {
        let mut from = local[a];
        while border.get(next).is_some_and(|b| b.0 == k) {
            let to = local[&((given + next) as u32)];
            segs.push([from, to]);
            (from, next) = (to, next + 1);
        }
        segs.push([from, local[b]]);
        both.resize(segs.len(), slit[k]);
    }
    let outline = segs.len();
    segs.extend(pieces.iter().map(|p| p.map(|g| local[&g])));
    let cut = triangulate(&points, &segs, what).map_err(|e| if points.len() > MAX_CDT_POINTS { e } else { crosses(&center(&rings[0])) })?;

    // Inside is what lies left of a side, on both sides of a slit, and what is reached from there without crossing one.
    let mut by_edge: HashMap<(u32, u32), u32> = HashMap::with_capacity(cut.tris.len() * 3);
    for (i, t) in cut.tris.iter().enumerate() {
        (0..3).for_each(|k| {
            by_edge.insert((t[k], t[(k + 1) % 3]), i as u32);
        });
    }
    let border_edges: HashSet<(u32, u32)> = segs[..outline].iter().flat_map(|[a, b]| [(*a, *b), (*b, *a)]).collect();
    let mut is_in: Vec<Option<bool>> = vec![None; cut.tris.len()];
    let mut todo = vec![];
    for ([a, b], both) in segs.iter().zip(&both) {
        let left = by_edge.get(&(*a, *b)).ok_or_else(|| crosses(place(ids[*a as usize])))?;
        for (i, yes) in [(Some(left), true), (by_edge.get(&(*b, *a)), *both)] {
            let Some(&i) = i else { continue };
            match is_in[i as usize] {
                None => {
                    is_in[i as usize] = Some(yes);
                    todo.push(i);
                }
                Some(was) if was != yes => return Err(crosses(place(ids[*a as usize]))),
                Some(_) => {}
            }
        }
    }
    while let Some(i) = todo.pop() {
        let t = cut.tris[i as usize];
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let Some(&j) = by_edge.get(&(b, a)).filter(|_| !border_edges.contains(&(a, b))) else { continue };
            if is_in[j as usize].is_none() {
                is_in[j as usize] = is_in[i as usize];
                todo.push(j);
            } else if is_in[j as usize] != is_in[i as usize] {
                return Err(crosses(place(ids[a as usize])));
            }
        }
    }
    let kept: Vec<[u32; 3]> = cut.tris.iter().zip(&is_in).filter(|x| *x.1 == Some(true)).map(|x| *x.0).collect();
    let size = |t: &[u32; 3]| { let [a, b, c] = t.map(|k| points[k as usize]); orient(&a, &b, &c) };
    if !((kept.iter().map(size).sum::<f64>() - area).abs() <= 1e-9 * area) {
        return Err(crosses(&center(&rings[0])));
    }

    // The new triangles between hidden lines go on with one even area of the old face: the one most of them lies in.
    let in_kept: HashMap<(u32, u32), u32> = kept.iter().enumerate().flat_map(|(i, t)| (0..3).map(move |k| ((t[k], t[(k + 1) % 3]), i as u32))).collect();
    let mut up = Union::new(kept.len());
    for (&(a, b), &i) in &in_kept {
        if let Some(&j) = in_kept.get(&(b, a)).filter(|_| !cut.fixed.contains(&(a.min(b), a.max(b)))) {
            up.join(i, j);
        }
    }
    let (part_of, parts) = up.numbers();
    let middles: Vec<Vec2> = kept.iter().map(|t| middle_of(&t.map(|k| {
        let g = ids[k as usize];
        carried.frame.flat(&carried.place(g, place(g)))
    }))).collect();
    let mut area_of = vec![0_u32; parts];
    if carried.areas.len() > 1 {
        // What lies on the old face goes before what grew out past it, however large: that is only near to one of its areas.
        let mut votes: Vec<BTreeMap<(bool, u32), f64>> = vec![BTreeMap::new(); parts];
        for ((t, q), part) in kept.iter().zip(&middles).zip(&part_of) {
            let on = holder_of(&carried.flat, q);
            *votes[*part as usize].entry((holds(&carried.flat[on], q), carried.area_of[on])).or_default() += size(t);
        }
        for (to, v) in area_of.iter_mut().zip(votes) {
            *to = v.into_iter().fold((0, (false, -1.0)), |best, ((on, area), much)| if (on, much) > best.1 { (area, (on, much)) } else { best }).0;
        }
    }
    let parted: HashSet<u32> = pieces.iter().flatten().copied().collect();
    let (group, attr) = (new_group(), &old.m.tris[old.tris[0] as usize].attr);
    let mut tris = Vec::with_capacity(kept.len());
    for ((t, q), part) in kept.iter().zip(&middles).zip(&part_of) {
        // Counterclockwise in the plane of stored loops, so as they are stored.
        let v = t.map(|k| ids[k as usize]);
        if tri_collapsed(&v.map(|g| *place(g))) {
            return Err(refuse(format!("it would leave a triangle with no area at {}", point_text(&center(&v.map(|g| *place(g)))))));
        }
        let c = v.map(|g| carried.corner(area_of[*part as usize], g, place(g), q, parted.contains(&g)));
        tris.push(MeshTri { v, c, attr: attr.clone(), face: NEW_FACE, group, quad_of: None });
    }
    if let ([a, b], true) = (&mut tris[..], pieces.is_empty() && loops.len() == 1 && ids.len() == 4) {
        (a.quad_of, b.quad_of) = (Some(1), Some(0));
    }
    let border = border.into_iter().map(|(k, _, p)| (sides[k].0, p)).collect();
    Ok(Cut { tris, border })
}

/// Gives points put on sides (`Cut::put_in`, of all the cuts of one edit together) to every triangle that has the side, or a
/// stretch of it past such a point, so that no T-junction is left. A triangle is split from its corner across, its corners
/// carrying what they did there, and the face it is of stays one face under a new number; a loose one becomes a face of its pieces.
///
/// It ends whatever the points are, also where they lie beside their sides and each other: a side is only split into shorter ones, and the new line across the
/// triangle, which both of its pieces have, isn't split.
pub fn split_sides(m: &mut HullMesh, points: &[([u32; 2], u32)]) {
    let mut on: BTreeMap<[u32; 2], Vec<u32>> = BTreeMap::new();
    for ([a, b], g) in points {
        on.entry([*a.min(b), *a.max(b)]).or_default().push(*g);
    }
    // For each stretch with points inside it, those points in order.
    let mut between: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    for ([a, b], mut l) in on {
        let (from, way) = (m.pos[a as usize], sub(&m.pos[b as usize], &m.pos[a as usize]));
        let far = |g: &u32| dot(&sub(&m.pos[*g as usize], &from), &way);
        l.sort_by(|x, y| far(x).total_cmp(&far(y)).then(x.cmp(y)));
        l.dedup();
        l.insert(0, a);
        l.push(b);
        for i in 0..l.len() {
            for j in i + 2..l.len() {
                between.insert((l[i], l[j]), l[i + 1..j].to_vec());
                between.insert((l[j], l[i]), l[i + 1..j].iter().rev().copied().collect());
            }
        }
    }
    let pos = &m.pos;
    let far = |a: u32, b: u32| length(&sub(&pos[b as usize], &pos[a as usize]));
    // The points that shorten each stretch, the first of them alone.
    let between: HashMap<(u32, u32), u32> = between.into_iter().filter_map(|((a, b), l)| {
        let shorter = |g: &u32| far(a, *g) < far(a, b) && far(*g, b) < far(a, b);
        Some(((a, b), l.into_iter().find(shorter)?))
    }).collect();
    let split = |t: &MeshTri, sides: &[bool; 3]| (0..3).filter(|k| sides[*k]).find_map(|k| between.get(&(t.v[k], t.v[(k + 1) % 3])).map(|g| (k, *g)));
    // Which groups had a triangle split, and their new numbers.
    let mut names: HashMap<u32, u32> = HashMap::new();
    for i in 0..m.tris.len() {
        if split(&m.tris[i], &[true; 3]).is_none() {
            continue;
        }
        if m.tris[i].group == NO_GROUP {
            m.tris[i].group = new_group();
            // A quad's other half is of the same face.
            if let Some(o) = m.tris[i].quad_of.filter(|o| m.tris[*o as usize].quad_of == Some(i as u32)) {
                m.tris[o as usize].group = m.tris[i].group;
            }
        }
        names.entry(m.tris[i].group).or_insert_with(new_group);
        if let Some(o) = m.tris[i].quad_of.take().filter(|o| m.tris[*o as usize].quad_of == Some(i as u32)) {
            m.tris[o as usize].quad_of = None;
        }
        // Each with which of its sides may still be split.
        let mut todo = vec![(m.tris[i].clone(), [true; 3])];
        let mut first = true;
        while let Some((t, sides)) = todo.pop() {
            let Some((k, g)) = split(&t, &sides) else {
                if std::mem::take(&mut first) { m.tris[i] = t } else { m.tris.push(t) }
                continue;
            };
            let (l, o) = ((k + 1) % 3, (k + 2) % 3);
            let (a, b) = (placed(m, &t, k), placed(m, &t, l));
            let (p, way) = (m.pos[g as usize], sub(&b.pos, &a.pos));
            let c = Corner { pos: p, ..lerp_corner(&a, &b, dot(&sub(&p, &a.pos), &way) / dot(&way, &way)) };
            let piece = |v: [u32; 3], c: [Corner; 3]| MeshTri { v, c, ..t.clone() };
            todo.push((piece([g, t.v[l], t.v[o]], [c.clone(), t.c[l].clone(), t.c[o].clone()]), [true, sides[l], false]));
            todo.push((piece([t.v[k], g, t.v[o]], [t.c[k].clone(), c, t.c[o].clone()]), [true, false, sides[o]]));
        }
    }
    m.tris.iter_mut().filter(|t| t.group != NO_GROUP).for_each(|t| t.group = names.get(&t.group).copied().unwrap_or(t.group));
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::build::hull::kernel::edge_uses;

    /// Triangles over points, as stored (clockwise seen from above, which is outside), with a corner's UV by triangle and point.
    pub(crate) fn mesh(pos: &[Vec3], tris: &[[u32; 3]], uv: impl Fn(usize, &Vec3) -> Vec2) -> HullMesh {
        let tri = |(i, v): (usize, &[u32; 3])| {
            let c = v.map(|g| Corner { pos: pos[g as usize], uv: uv(i, &pos[g as usize]), normal: [0.0, 0.0, 1.0], extra: vec![0] });
            MeshTri { v: *v, c, attr: vec![0], face: i as u32, group: 0, quad_of: None }
        };
        HullMesh { pos: pos.to_vec(), tris: tris.iter().enumerate().map(tri).collect() }
    }

    /// A plate 4 by 4 of four triangles, whose picture jumps by half along x = 2 (points 1 and 4).
    pub(crate) fn halves() -> HullMesh {
        let pos = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [2.0, 4.0, 0.0], [0.0, 4.0, 0.0]];
        mesh(&pos, &[[0, 5, 4], [0, 4, 1], [1, 4, 3], [1, 3, 2]], |i, p| [p[0] / 4.0 + if i > 1 { 0.5 } else { 0.0 }, p[1] / 4.0])
    }

    #[test]
    fn a_hidden_line_ends_on_the_new_side_and_the_picture_stays() {
        let m = halves();
        let all = [0, 1, 2, 3];
        assert_eq!(loops_of(&m, &all).unwrap(), [[0, 5, 4, 3, 2, 1]]);
        let lines = hidden_lines(&m, &all);
        assert_eq!(lines, [[1, 4]]);
        // The half below y = 2.
        let pos: Vec<Vec3> = m.pos.iter().copied().chain([[0.0, 2.0, 0.0], [4.0, 2.0, 0.0]]).collect();
        let cut = cut_again(&OldFace { m: &m, tris: &all }, &NewOutline { loops: &[vec![0, 6, 7, 2, 1]], lines: &lines, pos: &pos }, "test").unwrap();
        assert_eq!(cut.border, [([6, 7], [2.0, 2.0, 0.0])]);
        assert_eq!(cut.tris.len(), 4);
        for t in &cut.tris {
            let right = t.v.iter().any(|g| *g == 7 || *g == 2);
            for (g, c) in t.v.iter().zip(&t.c) {
                let p = pos.get(*g as usize).unwrap_or(&cut.border[0].1);
                assert!(near(&c.uv, &[p[0] / 4.0 + if right { 0.5 } else { 0.0 }, p[1] / 4.0], 1e-6), "{g} {:?}", c.uv);
            }
        }
        // The face above gets the point too: every edge but the outline's has two sides.
        let mut whole = HullMesh { pos: pos.clone(), tris: vec![] };
        let above = mesh(&pos, &[[6, 5, 3], [6, 3, 7]], |_, p| [p[0], p[1]]);
        whole.tris.extend(above.tris);
        let points = cut.put_in(&mut whole, pos.len());
        split_sides(&mut whole, &points);
        assert_eq!(whole.tris.len(), 7);
        assert_eq!(edge_uses(&whole).values().filter(|u| u.len() == 1).count(), 7);
        let above = whole.tris[0].group;
        assert_eq!(whole.tris.iter().filter(|t| t.group == above).count(), 3);
    }

    #[test]
    fn a_split_makes_a_side_shorter_and_leaves_the_line_across_alone() {
        let uv = |_: usize, p: &Vec3| [p[0], p[1]];
        let corners = |m: &HullMesh| m.tris.iter().map(|t| t.v).collect::<Vec<_>>();
        // The point is 0.0009 ft beside the side, and further from its one end than the other end is.
        let mut m = mesh(&[[0.0, 0.0, 0.0], [0.01, 0.0, 0.0], [0.0, -4.0, 0.0], [0.00999, 0.0009, 0.0]], &[[0, 1, 2]], uv);
        split_sides(&mut m, &[([0, 1], 3)]);
        assert_eq!(corners(&m), [[0, 1, 2]]);
        // The line across, from the point on the side to the corner over it, has a point on it as well.
        let mut m = mesh(&[[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0], [2.0, 0.0, 0.0], [1.0, 2.0, 0.0]], &[[0, 1, 2]], uv);
        split_sides(&mut m, &[([0, 1], 3), ([2, 3], 4)]);
        assert_eq!(corners(&m), [[0, 3, 2], [3, 1, 2]]);
    }

    #[test]
    fn a_half_that_grows_far_past_the_face_keeps_its_own_picture() {
        let m = halves();
        let all = [0, 1, 2, 3];
        // The left half goes on below the face, and there far out to the right, where the other half is nearer.
        let pos: Vec<Vec3> = m.pos.iter().copied().chain([[2.0, -1.0, 0.0], [40.0, -1.0, 0.0], [40.0, -20.0, 0.0], [0.0, -20.0, 0.0]]).collect();
        let lines = hidden_lines(&m, &all);
        let cut = cut_again(&OldFace { m: &m, tris: &all }, &NewOutline { loops: &[vec![0, 5, 4, 3, 2, 1, 6, 7, 8, 9]], lines: &lines, pos: &pos }, "test").unwrap();
        // On the line itself each half has its own.
        let on_line = |t: &&MeshTri| t.v.contains(&4) || t.v.contains(&1);
        assert!(cut.tris.iter().filter(on_line).count() > 3);
        for t in cut.tris.iter().filter(on_line) {
            let right = t.v.iter().any(|g| *g == 2 || *g == 3);
            for (g, c) in t.v.iter().zip(&t.c).filter(|x| *x.0 == 1 || *x.0 == 4) {
                assert!(near(&c.uv, &[if right { 1.0 } else { 0.5 }, pos[*g as usize][1] / 4.0], 1e-9), "{:?} {g} {:?}", t.v, c.uv);
            }
        }
    }

    #[test]
    fn equal_outlines_are_cut_alike_whatever_the_order_of_their_corners() {
        // A round plate of 16 sides with a square hole: every cut of its rim is as good as another.
        let round: Vec<Vec3> = (0..16).map(|k| -f64::from(k) * std::f64::consts::PI / 8.0).map(|a| [5.0 * crate::js::jsmath::cos(a), 5.0 * crate::js::jsmath::sin(a), 0.0]).collect();
        let pos: Vec<Vec3> = round.into_iter().chain([[1.0, 1.0, 0.0], [-1.0, 1.0, 0.0], [-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [3.0, 0.0, 0.0], [2.5, 0.5, 0.0], [2.0, 0.0, 0.0]]).collect();
        let m = mesh(&[&pos[..], &[[-9.0, -9.0, 0.0], [-9.0, 30.0, 0.0], [30.0, -9.0, 0.0]]].concat(), &[[23, 24, 25]], |_, p| [p[0], p[1]]);
        let cut = |loops: &[Vec<u32>]| {
            let c = cut_again(&OldFace { m: &m, tris: &[0] }, &NewOutline { loops, lines: &[], pos: &m.pos }, "test").unwrap();
            c.tris.iter().map(|t| t.v).collect::<Vec<_>>()
        };
        let rim: Vec<u32> = (0..16).collect();
        let first = cut(&[rim.clone(), vec![16, 17, 18, 19], vec![20, 21, 22]]);
        assert_eq!(first.len(), 23 + 2 * 2 - 2);
        let mut turned = rim;
        turned.rotate_left(7);
        assert_eq!(cut(&[turned, vec![21, 22, 20], vec![18, 19, 16, 17]]), first);
    }

    #[test]
    fn a_slit_stays_an_edge_and_meets_a_hidden_line_in_one_point() {
        // A fin stands on the plate from 6 to 7, over the line where its picture jumps.
        let m = halves();
        let mut pos = m.pos.clone();
        pos.extend([[1.0, 2.0, 0.0], [3.0, 2.0, 0.0], [2.0, 2.0, 5.0]]);
        let all = [0, 1, 2, 3];
        let new = NewOutline { loops: &[vec![0, 5, 4, 3, 2, 1], vec![6, 7]], lines: &hidden_lines(&m, &all), pos: &pos };
        let cut = cut_again(&OldFace { m: &m, tris: &all }, &new, "test").unwrap();
        assert_eq!(cut.border, [([6, 7], [2.0, 2.0, 0.0])]);
        // Six points round and three inside.
        assert_eq!(cut.tris.len(), 10);
        let mut whole = HullMesh { pos: pos.clone(), tris: mesh(&pos, &[[6, 7, 8]], |_, _| [0.0; 2]).tris };
        let points = cut.put_in(&mut whole, pos.len());
        split_sides(&mut whole, &points);
        let uses = edge_uses(&whole);
        assert_eq!([uses.get(&(6, 9)), uses.get(&(7, 9))].map(|u| u.map(Vec::len)), [Some(3); 2]);
        let face: Vec<u32> = (0..whole.tris.len() as u32).filter(|i| !whole.tris[*i as usize].v.contains(&8)).collect();
        assert_eq!(loops_of(&whole, &face).unwrap(), [vec![0, 5, 4, 3, 2, 1], vec![6, 9], vec![7, 9]]);
    }

    #[test]
    fn an_outline_that_crosses_itself_or_turns_over_is_refused() {
        let m = halves();
        let cut = |loops: &[Vec<u32>]| cut_again(&OldFace { m: &m, tris: &[0, 1, 2, 3] }, &NewOutline { loops, lines: &[], pos: &m.pos }, "test").err().map(|e| e.message);
        assert!(cut(&[vec![0, 5, 3, 4, 2]]).unwrap().contains("cross or touch itself"));
        assert!(cut(&[vec![0, 2, 3, 5]]).unwrap().contains("inside out"));
        assert!(cut(&[vec![0, 5, 3, 2]]).is_none());
    }
}
