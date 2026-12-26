// SPDX-License-Identifier: MIT
//! The faces of a mesh as the user has them: one stored face, or several in a group, each with its outline and its holes
//! (FACES.md). Every tool, pick and answer names a face by its lowest stored face, and any stored face of it names it too.

// A NaN is no yes.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::fold::{plane_of_loops, FacePlane, FACE_FLAT_FT};
use crate::build::hull::kernel::{HullMesh, NO_GROUP};
use crate::build::hull::welded_view::{welded_view, WeldedView};
use crate::geometry::rasterise::FUZZ;
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{add, cross, dot, length, newell, same_bytes, sub, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FaceKind {
    /// Every point of it lies within FACE_FLAT_FT of its plane.
    Flat,
    /// A quad, or a stored face, that isn't flat; and one with no area.
    Bent,
}

/// One face over the triangles of a welded mesh.
#[derive(Clone, Debug)]
pub struct Face {
    /// Its lowest stored face: the number everything outside uses.
    pub number: u32,
    /// Its stored faces, ascending.
    pub stored: Vec<u32>,
    /// Its triangles in the welded mesh, ascending.
    pub tris: Vec<u32>,
    /// Its outline as welded points: the outer loop, then the holes, each from its lowest point on. In stored winding, so the
    /// outer loop runs clockwise seen from outside and a hole the other way. Every point on the outline is in it, those on a
    /// straight side too. No loop has a point twice: an outline that meets itself in a point is two loops there. **A loop of
    /// two points is a slit:** an edge with the face on both sides and a third face standing on it, there and back. Empty for a
    /// face without an outline (one closed in itself, or of triangles with two corners in one point).
    pub loops: Vec<Vec<u32>>,
    /// Fitted to the loops. `off` counts the points inside too. A face with no area has no plane: `n` is 0 and `off` infinite.
    pub plane: FacePlane,
    pub kind: FaceKind,
}

impl Face {
    /// Whether it may bend as it is: a face of four corners, cut in two.
    pub fn four_cornered(&self) -> bool {
        self.tris.len() == 2 && matches!(&self.loops[..], [l] if l.len() == 4)
    }
}

/// All faces of a welded mesh. A stored polygon without a triangle has none.
pub struct Faces {
    /// Ascending by number.
    pub all: Vec<Face>,
    /// For each triangle of the welded mesh, its face's place in `all`.
    pub of_tri: Vec<u32>,
    /// For each stored face, its face's place in `all`; NONE for a polygon without a triangle.
    pub of_stored: Vec<u32>,
    /// For each welded point, the place in `all` of the face it lies inside of, on no outline; NONE for the others. Nobody can
    /// pick such a point: it goes where its face goes.
    pub inside: Vec<u32>,
    /// What lies across each side of each triangle.
    pub(crate) across: Across,
}

/// No face, no triangle.
pub(crate) const NONE: u32 = u32::MAX;

impl Faces {
    /// The face a stored face is of.
    pub fn of(&self, stored: u32) -> Option<&Face> {
        self.of_stored.get(stored as usize).and_then(|f| self.all.get(*f as usize))
    }
}

/// The faces of a welded view, worked out once and kept with it (`WeldedView::faces`). The one answer to what a face is, by
/// `face_numbers`.
pub(crate) fn faces_of(v: &WeldedView) -> &Faces {
    v.faces.get_or_init(|| {
        let numbers = face_numbers(v);
        let tris = &v.m.tris;
        let stored = tris.iter().map(|t| t.face + 1).max().unwrap_or(0) as usize;
        // Its triangles, by number.
        let mut by: Vec<Vec<u32>> = vec![vec![]; stored];
        numbers.iter().enumerate().for_each(|(i, n)| by[*n as usize].push(i as u32));
        let across = Across::of(v);
        let mut walk = Walk::new(&v.m, &across);
        let (mut of_tri, mut of_stored) = (vec![NONE; tris.len()], vec![NONE; stored]);
        let mut all = vec![];
        for (number, mine) in by.into_iter().enumerate().filter(|(_, l)| !l.is_empty()) {
            let place = all.len() as u32;
            mine.iter().for_each(|i| of_tri[*i as usize] = place);
            // The triangles are in the order of the stored faces.
            let mut its: Vec<u32> = mine.iter().map(|i| tris[*i as usize].face).collect();
            its.dedup();
            its.iter().for_each(|f| of_stored[*f as usize] = place);
            let (loops, plane) = walk.outline(&mine, &|j| numbers[j as usize] == number as u32);
            let kind = if plane.off <= FACE_FLAT_FT { FaceKind::Flat } else { FaceKind::Bent };
            all.push(Face { number: number as u32, stored: its, tris: mine, loops, plane, kind });
        }
        let inside = inside_of(&v.m, &all);
        Faces { all, of_tri, of_stored, inside, across }
    })
}

fn inside_of(m: &HullMesh, all: &[Face]) -> Vec<u32> {
    let mut out = vec![NONE; m.pos.len()];
    let mut outer = vec![false; m.pos.len()];
    for (f, face) in all.iter().enumerate() {
        face.loops.iter().flatten().for_each(|p| outer[*p as usize] = true);
        for p in face.tris.iter().flat_map(|i| m.tris[*i as usize].v) {
            let had = std::mem::replace(&mut out[p as usize], f as u32);
            // Two faces that meet in a point alone, or one without an outline.
            outer[p as usize] |= (had != NONE && had != f as u32) || face.loops.is_empty();
        }
    }
    out.iter_mut().zip(outer).filter(|(_, on)| *on).for_each(|(f, _)| *f = NONE);
    out
}

/// These stored faces with the rest of their faces, ascending, each once: the partner of a triangle that pairs too.
pub fn whole_faces(m: &Arc<Mesh>, named: &[u32]) -> Vec<u32> {
    let faces = faces_of(welded_view(m));
    let mut out: Vec<u32> = named.to_vec();
    out.extend(named.iter().filter_map(|f| faces.of(*f)).flat_map(|f| &f.stored));
    out.sort_unstable();
    out.dedup();
    out
}

/// These stored faces with the rest of their groups, ascending, each once. A loose triangle's partner is left out: for edits that
/// give stored faces something of their own (paint by number), after which two triangles no longer pair.
pub fn whole_groups(m: &Mesh, named: &[u32]) -> Vec<u32> {
    let mut out: Vec<u32> = named.to_vec();
    if let Some(g) = &m.groups {
        let mut picked = vec![false; g.of.len()];
        named.iter().filter_map(|f| g.of.get(*f as usize)).for_each(|low| picked[*low as usize] = true);
        out.extend((0..m.faces()).filter(|f| picked[g.of[*f as usize] as usize]));
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The flat surface a stored face lies in, as stored faces, ascending: the faces reached from it over edges of two faces that
/// lie in one plane with it within FACE_FLAT_FT and face its way. It goes on over borders of paint and texture. The double click.
/// The plane is the face's own, or for a narrow one that of a wider face beside it that it lies in.
pub fn flat_surface(m: &Arc<Mesh>, seed: u32) -> Vec<u32> {
    let v = welded_view(m);
    let faces = faces_of(v);
    let Some(seed_at) = faces.of_stored.get(seed as usize).copied().filter(|f| *f != NONE) else { return vec![seed] };
    let mut areas = Areas::new(v, faces.all.iter().map(|f| f.tris.clone()).collect(), Box::new(|_, _| true));
    let area = areas.round(seed_at, FACE_FLAT_FT);
    let mut out: Vec<u32> = area.iter().flat_map(|f| &faces.all[*f as usize].stored).copied().collect();
    out.sort_unstable();
    out
}

/// For each triangle of a view, its face's number. In this order: its group; else the stored quad or polygon it is of; else
/// the pair it makes with another loose triangle (`quad_pairs`); else itself.
pub(crate) fn face_numbers(v: &WeldedView) -> Vec<u32> {
    let tris = &v.m.tris;
    // A group's number in the welded mesh is its lowest face already (kernel.rs group_ids), and a polygon has one of its own.
    let number = |(i, t): (usize, &crate::build::hull::kernel::MeshTri)| {
        if t.group != NO_GROUP {
            return t.group;
        }
        if t.quad_of.is_some() {
            return t.face;
        }
        let partner = v.pairs.get(&(i as u32)).map(|j| &tris[*j as usize]).filter(|o| o.group == NO_GROUP && o.quad_of.is_none());
        partner.map_or(t.face, |o| o.face.min(t.face))
    };
    tris.iter().enumerate().map(number).collect()
}

/// The edges inside a face, by their two points, the lower first: those between two triangles of one face (`two_at`). The view
/// hides them until Show Triangles.
pub(crate) fn inner_edges(v: &WeldedView, numbers: &[u32]) -> Vec<[u32; 2]> {
    v.uses.iter().filter(|(e, users)| is_inner(&v.m, numbers, **e, users)).map(|((a, b), _)| [*a, *b]).collect()
}

/// Whether an edge lies inside a face, by its triangles' numbers.
pub(crate) fn is_inner(m: &HullMesh, numbers: &[u32], e: (u32, u32), users: &[u32]) -> bool {
    two_at(m, e, users).is_some_and(|[(i, _), (j, _)]| numbers[i as usize] == numbers[j as usize])
}

/// For each stored face, its face's number: its own for a polygon without a triangle.
pub(crate) fn number_by_stored(faces: &Faces, stored: u32) -> Vec<u32> {
    (0..stored).map(|f| faces.of(f).map_or(f, |x| x.number)).collect()
}

/// Where a face's outline is, with its points moved by `to`: to a thousandth of a foot, in no order and whatever its cut. For
/// finding a face's mirror image.
pub(crate) fn outline_key(m: &HullMesh, f: &Face, to: &dyn Fn(&Vec3) -> Vec3) -> Vec<[i64; 3]> {
    let at = |p: &u32| to(&m.pos[*p as usize]).map(|x| (x * 1000.0).round() as i64);
    // One without an outline goes by all of its points.
    let mut l: Vec<[i64; 3]> = if f.loops.is_empty() { f.tris.iter().flat_map(|i| &m.tris[*i as usize].v).map(at).collect() } else { f.loops.iter().flatten().map(at).collect() };
    l.sort_unstable();
    l.dedup();
    l
}

// ------------------------------------------------------------------ sides and outlines

/// The two triangles at an edge that two share, each with its side there (side k runs from corner k to the next). None at an open
/// edge, at one of three triangles or more, and where the two are wound against each other. A triangle with two corners in one
/// point counts for nothing.
pub(crate) fn two_at(m: &HullMesh, (a, b): (u32, u32), users: &[u32]) -> Option<[(u32, usize); 2]> {
    let mut live = users.iter().copied().filter(|i| has_three_points(m.tris[*i as usize].v));
    let (i, j) = (live.next()?, live.next()?);
    if live.next().is_some() {
        return None;
    }
    let side = |t: u32, x: u32, y: u32| {
        let v = m.tris[t as usize].v;
        (0..3).find(|k| v[*k] == x && v[(k + 1) % 3] == y)
    };
    let (k, l) = match side(i, a, b) {
        Some(k) => (k, side(j, b, a)?),
        None => (side(i, b, a)?, side(j, a, b)?),
    };
    Some([(i, k), (j, l)])
}

fn has_three_points([a, b, c]: [u32; 3]) -> bool {
    a != b && b != c && c != a
}

/// The side across each side of each triangle, as `two_at` pairs them.
pub(crate) struct Across(Vec<[u32; 3]>);

impl Across {
    pub(crate) fn of(v: &WeldedView) -> Across {
        let mut out = vec![[NONE; 3]; v.m.tris.len()];
        for (e, users) in v.uses.iter() {
            if let Some([(i, k), (j, l)]) = two_at(&v.m, *e, users) {
                out[i as usize][k] = j * 3 + l as u32;
                out[j as usize][l] = i * 3 + k as u32;
            }
        }
        Across(out)
    }

    /// The triangle across side k of triangle i, and its side.
    pub(crate) fn at(&self, i: u32, k: usize) -> Option<(u32, usize)> {
        Some(self.0[i as usize][k]).filter(|x| *x != NONE).map(|x| (x / 3, (x % 3) as usize))
    }
}

/// Walks the outlines of sets of triangles of one mesh.
pub(crate) struct Walk<'a> {
    m: &'a HullMesh,
    across: &'a Across,
    /// The sides walked, by triangle and side.
    walked: Vec<[bool; 3]>,
}

impl<'a> Walk<'a> {
    pub(crate) fn new(m: &'a HullMesh, across: &'a Across) -> Walk<'a> {
        Walk { m, across, walked: vec![[false; 3]; m.tris.len()] }
    }

    /// The loops round these triangles and the plane fitted to them, as `Face` has both. `ours`: whether a triangle is one of them.
    pub(crate) fn outline(&mut self, tris: &[u32], ours: &dyn Fn(u32) -> bool) -> (Vec<Vec<u32>>, FacePlane) {
        let (m, across) = (self.m, self.across);
        let next = |(i, k): (u32, usize)| across.at(i, k).filter(|(j, _)| ours(*j));
        let mut loops: Vec<Vec<u32>> = vec![];
        for &i in tris.iter().filter(|i| has_three_points(m.tris[**i as usize].v)) {
            for k in 0..3 {
                if self.walked[i as usize][k] || next((i, k)).is_some() {
                    continue;
                }
                let mut round = vec![];
                let mut at = (i, k);
                loop {
                    self.walked[at.0 as usize][at.1] = true;
                    round.push(m.tris[at.0 as usize].v[at.1]);
                    // From triangle to triangle round the point this side ends at, to the side that leaves it. Each side of the
                    // outline has one before it and one after it, so the walk comes back to where it began.
                    at.1 = (at.1 + 1) % 3;
                    while let Some((j, l)) = next(at) {
                        at = (j, (l + 1) % 3);
                    }
                    if at == (i, k) {
                        break;
                    }
                }
                parted(round, &mut loops);
            }
        }
        tris.iter().for_each(|i| self.walked[*i as usize] = [false; 3]);
        let at = |p: &u32| m.pos[*p as usize];
        let places: Vec<Vec<Vec3>> = loops.iter().map(|l| l.iter().map(at).collect()).collect();
        let Some(mut plane) = plane_of_loops(places.iter().map(|l| &l[..])) else {
            return (loops, FacePlane { n: [0.0; 3], at: 0.0, off: f64::INFINITY });
        };
        plane.off = tris.iter().flat_map(|i| m.tris[*i as usize].v).fold(plane.off, |most, p| most.max(plane.above(&at(&p)).abs()));
        // The outer one is the widest.
        let area: Vec<f64> = places.iter().map(|l| dot(&newell_near(l), &plane.n)).collect();
        if let Some(outer) = (0..loops.len()).reduce(|a, b| if area[b] > area[a] { b } else { a }) {
            loops[..=outer].rotate_right(1);
        }
        for l in &mut loops {
            let low = (0..l.len()).min_by_key(|k| l[*k]).unwrap_or(0);
            l.rotate_left(low);
        }
        (loops, plane)
    }
}

/// Twice a loop's area, square to it: worked out from its first point, so it keeps its digits far from the origin.
fn newell_near(l: &[Vec3]) -> Vec3 {
    newell(&l.iter().map(|p| sub(p, &l[0])).collect::<Vec<_>>())
}

/// A walk round an outline as loops that have no point twice: where it comes to a point again, what lies between is one.
fn parted(round: Vec<u32>, out: &mut Vec<Vec<u32>>) {
    let mut sorted = round.clone();
    sorted.sort_unstable();
    if sorted.windows(2).all(|w| w[0] != w[1]) {
        out.push(round);
        return;
    }
    let mut left: Vec<u32> = vec![];
    for p in round {
        if let Some(k) = left.iter().position(|q| *q == p) {
            out.push(left.split_off(k));
        }
        left.push(p);
    }
    out.push(left);
}

// ------------------------------------------------------------------ paint

/// The color a corner's trailer holds, spec and alpha with it (AuScPoint's QColor, OpenShoresMain@063e763
/// src/lib/math/auscface.h:506-533); empty for none.
fn corner_color(extra: &[u8]) -> &[u8] {
    let has = extra.first().copied().unwrap_or(0);
    if has & 0x10 == 0 {
        return &[];
    }
    let at = 1 + 8 * usize::from(has & 0x02 != 0) + 4 * usize::from(has & 0x04 != 0);
    extra.get(at..at + 11).unwrap_or(&[])
}

/// Whether two attribute blocks are the same to the game, which writes an empty one as the byte 0.
pub(crate) fn same_attr(a: &[u8], b: &[u8]) -> bool {
    let or_zero = |x: &[u8]| if x.is_empty() { [0].to_vec() } else { x.to_vec() };
    same_bytes(a, b) || (a.len() < 2 && b.len() < 2 && or_zero(a) == or_zero(b))
}

/// Whether paint and texture go on over the edge between side k of triangle i and side l of triangle j: one attribute block, and
/// one color in the corners' trailers at both ends. UVs, a second UV and an effect's strength may differ.
pub(crate) fn same_paint(m: &HullMesh, (i, k): (u32, usize), (j, l): (u32, usize)) -> bool {
    let (s, t) = (&m.tris[i as usize], &m.tris[j as usize]);
    let same = |a: usize, b: usize| corner_color(&s.c[a % 3].extra) == corner_color(&t.c[b % 3].extra);
    same_attr(&s.attr, &t.attr) && same(k, l + 1) && same(k + 1, l)
}

// ------------------------------------------------------------------ flat areas

type Goes<'a> = Box<dyn Fn((u32, usize), (u32, usize)) -> bool + 'a>;

/// Grows flat areas out of units (faces, or a face's stored ones, each a list of triangles): units joined over edges of two
/// triangles where `goes` allows it, each area within a tolerance of the plane fitted to its own outline, never measured from
/// neighbor to neighbor.
pub(crate) struct Areas<'a> {
    v: &'a WeldedView,
    units: Vec<Vec<u32>>,
    /// For each triangle, its unit.
    of: Vec<u32>,
    /// Each unit's area vector, twice as long as its area, and how much of it rounding may have made.
    wide: Vec<Vec3>,
    slack: Vec<f64>,
    /// The units in an area already.
    pub(crate) taken: Vec<bool>,
    goes: Goes<'a>,
    walk: Walk<'a>,
}

impl<'a> Areas<'a> {
    pub(crate) fn new(v: &'a WeldedView, units: Vec<Vec<u32>>, goes: Goes<'a>) -> Areas<'a> {
        let mut of = vec![NONE; v.m.tris.len()];
        for (u, l) in units.iter().enumerate() {
            l.iter().for_each(|i| of[*i as usize] = u as u32);
        }
        let wide = units.iter().map(|l| l.iter().fold([0.0; 3], |s, i| add(&s, &twice_area(&v.m, *i)))).collect();
        let slack = units.iter().map(|l| l.iter().fold(0.0, |s, i| s + rounding(&v.m, *i))).collect();
        Areas { v, taken: vec![false; units.len()], units, of, wide, slack, goes, walk: Walk::new(&v.m, &faces_across(v)) }
    }

    /// The units over the sides of a unit, but for those taken.
    fn beside(&self, u: u32) -> impl Iterator<Item = u32> + '_ {
        let sides = self.units[u as usize].iter().flat_map(|i| (0..3).map(move |k| (*i, k)));
        sides.filter_map(move |s| self.walk.across.at(s.0, s.1).filter(|t| (self.goes)(s, *t)).map(|t| self.of[t.0 as usize])).filter(move |w| *w != NONE && *w != u && !self.taken[*w as usize])
    }

    /// How many triangles a unit has.
    pub(crate) fn tris(&self, u: u32) -> usize {
        self.units[u as usize].len()
    }

    /// Whether a unit faces a plane's way. One with no area of its own faces every way.
    pub(crate) fn faces_way(&self, u: u32, plane: &FacePlane) -> bool {
        dot(&self.wide[u as usize], &plane.n) >= -self.slack[u as usize]
    }

    /// Whether a unit lies within `by` of a plane and faces its way.
    fn lies_in(&self, u: u32, plane: &FacePlane, by: f64) -> bool {
        self.faces_way(u, plane) && self.units[u as usize].iter().flat_map(|i| self.v.m.tris[*i as usize].v).all(|p| plane.above(&self.v.m.pos[p as usize]).abs() <= by)
    }

    /// The units reached from those given that lie in the plane, those given among them.
    fn reach(&self, from: &[u32], plane: &FacePlane, by: f64) -> Vec<u32> {
        let mut seen: std::collections::HashSet<u32> = from.iter().copied().collect();
        let mut out = from.to_vec();
        let mut k = 0;
        while k < out.len() {
            for w in self.beside(out[k]) {
                if !seen.contains(&w) && self.lies_in(w, plane, by) {
                    seen.insert(w);
                    out.push(w);
                }
            }
            k += 1;
        }
        out
    }

    /// The units reached from one, itself first: all that are of one piece with it.
    pub(crate) fn piece(&self, u: u32) -> Vec<u32> {
        let mut seen = std::collections::HashSet::from([u]);
        let mut out = vec![u];
        let mut k = 0;
        while k < out.len() {
            for w in self.beside(out[k]) {
                if seen.insert(w) {
                    out.push(w);
                }
            }
            k += 1;
        }
        out
    }

    /// The loops of these units together, and their plane.
    pub(crate) fn outline(&mut self, area: &[u32]) -> (Vec<Vec<u32>>, FacePlane) {
        let tris: Vec<u32> = area.iter().flat_map(|u| &self.units[*u as usize]).copied().collect();
        let mine: std::collections::HashSet<u32> = area.iter().copied().collect();
        let of = &self.of;
        self.walk.outline(&tris, &|j| mine.contains(&of[j as usize]))
    }

    /// The flat area that grows from a unit: the unit alone when it isn't flat itself.
    fn from(&mut self, seed: u32, by: f64) -> Vec<u32> {
        let own = self.outline(&[seed]).1;
        if !(own.off <= by) {
            return vec![seed];
        }
        // What lies near the seed's plane may still lie too far off its own: then only what lies nearer.
        let mut near = by;
        let mut area = self.reach(&[seed], &own, near);
        let mut plane = self.outline(&area).1;
        for _ in 0..6 {
            if plane.off <= by {
                break;
            }
            near /= 2.0;
            area = self.reach(&[seed], &own, near.max(own.off));
            plane = self.outline(&area).1;
        }
        if !(plane.off <= by) {
            return vec![seed];
        }
        // The plane of all of it is truer than the seed's: on from there, while it stays one.
        loop {
            let more = self.reach(&area, &plane, by);
            if more.len() == area.len() {
                return area;
            }
            let now = self.outline(&more).1;
            if !(now.off <= by) {
                return area;
            }
            (area, plane) = (more, now);
        }
    }

    /// The flat area round a unit. A narrow one says little of its plane, so the area grows from the widest unit beside it that
    /// it lies in the plane of.
    pub(crate) fn round(&mut self, seed: u32, by: f64) -> Vec<u32> {
        let wide = |a: &Areas<'_>, u: u32| length(&a.wide[u as usize]);
        let mut beside: Vec<u32> = self.beside(seed).filter(|u| wide(self, *u) > wide(self, seed)).collect();
        beside.sort_by(|a, b| wide(self, *b).total_cmp(&wide(self, *a)).then(a.cmp(b)));
        beside.dedup();
        for u in beside {
            let plane = self.outline(&[u]).1;
            if self.lies_in(seed, &plane, by) {
                let area = self.from(u, by);
                if area.contains(&seed) {
                    return area;
                }
            }
        }
        self.from(seed, by)
    }

    /// Every unit in one area, the widest units first.
    pub(crate) fn all(&mut self, by: f64) -> Vec<Vec<u32>> {
        let mut order: Vec<u32> = (0..self.units.len() as u32).filter(|u| !self.taken[*u as usize]).collect();
        let wide: Vec<f64> = self.wide.iter().map(length).collect();
        order.sort_by(|a, b| wide[*b as usize].total_cmp(&wide[*a as usize]).then(a.cmp(b)));
        let mut out = vec![];
        for u in order {
            if !self.taken[u as usize] {
                let mut area = self.from(u, by);
                area.iter().for_each(|w| self.taken[*w as usize] = true);
                area.sort_unstable();
                out.push(area);
            }
        }
        out
    }
}

/// A triangle's area vector, twice as long as its area, in stored winding: for a stored one it points into the hull, as
/// `FacePlane::n` does.
pub(crate) fn twice_area(m: &HullMesh, i: u32) -> Vec3 {
    let [a, b, c] = m.tris[i as usize].v.map(|p| m.pos[p as usize]);
    cross(&sub(&b, &a), &sub(&c, &a))
}

/// How far off a triangle's `twice_area` may be with its corners a weld apart: less than that says nothing of its side.
pub(crate) fn rounding(m: &HullMesh, i: u32) -> f64 {
    let [a, b, c] = m.tris[i as usize].v.map(|p| m.pos[p as usize]);
    FUZZ * (length(&sub(&b, &a)) + length(&sub(&c, &b)) + length(&sub(&a, &c)))
}

fn faces_across(v: &WeldedView) -> &Across {
    &faces_of(v).across
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::build::hull::decimate::{decimate_faces, DecimateOptions, DecimateTarget};
    use crate::build::hull::fillet::fillet_faces;
    use crate::build::hull::fillet_trim::{FilletOptions, FilletRadius};
    use crate::build::hull::kernel::{faces_from_corners, Corner, Poly};
    use crate::build::hull::shell::{shell_faces, ShellOptions};
    use crate::build::shapes::{mirror, reverse_facing};
    use crate::companion::Axis;
    use crate::format::build::box_faces;
    use crate::geometry::rasterise::tri_normal;
    use crate::given::OrAuto;
    use crate::mesh::Columns;
    use crate::texture::strips::divide_lengthwise;
    use crate::vec3::unit_recip;

    /// Quads a foot wide in the plane z = 0 seen from above, by their low corners, each of paint `attr`, all stored on their own.
    pub(crate) fn tiles(at: &[([f64; 2], u8)]) -> Arc<Mesh> {
        let corner = |x: f64, y: f64| Corner { pos: [x, y, 0.0], uv: [x, y], normal: [0.0, 0.0, 1.0], extra: vec![0] };
        let one = |([x, y], attr): &([f64; 2], u8)| Poly { corners: vec![corner(*x, *y), corner(x + 1.0, *y), corner(x + 1.0, y + 1.0), corner(*x, y + 1.0)], attr: vec![2, *attr] };
        faces_from_corners(&at.iter().map(one).collect::<Vec<_>>(), "test").unwrap()
    }

    /// The same mesh with these stored faces as one face.
    pub(crate) fn joined(m: &Arc<Mesh>, faces: &[u32]) -> Arc<Mesh> {
        let mut c = Columns::of(m);
        c.set_groups(faces.iter().map(|f| (*f, faces[0])));
        c.finish(Some(m))
    }

    /// Eight tiles round a window.
    pub(crate) fn frame(paint: impl Fn(usize) -> u8) -> Arc<Mesh> {
        let at = [[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [0.0, 1.0], [2.0, 1.0], [0.0, 2.0], [1.0, 2.0], [2.0, 2.0]];
        tiles(&at.iter().enumerate().map(|(i, p)| (*p, paint(i))).collect::<Vec<_>>())
    }

    /// A closed box 8 by 4 by 4 of six faces: the front (y = 0) is two quads joined, stored faces 0 and 1; then the back, the left
    /// and the right side, and the top and the bottom of three triangles each.
    pub(crate) fn joined_box() -> Arc<Mesh> {
        let poly = |ps: &[Vec3]| {
            let normal = unit_recip(&newell(ps));
            // Runs on evenly over each side.
            let uv = |p: &Vec3| if normal[1] != 0.0 { [p[0] / 8.0, p[2] / 8.0] } else if normal[0] != 0.0 { [p[1] / 8.0, p[2] / 8.0] } else { [p[0] / 8.0, p[1] / 8.0] };
            Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: uv(p), normal, extra: vec![0] }).collect(), attr: vec![0] }
        };
        let front = |a: f64, b: f64| poly(&[[a, 0.0, 0.0], [b, 0.0, 0.0], [b, 0.0, 4.0], [a, 0.0, 4.0]]);
        let polys = [
            front(0.0, 4.0),
            front(4.0, 8.0),
            poly(&[[8.0, 4.0, 0.0], [0.0, 4.0, 0.0], [0.0, 4.0, 4.0], [8.0, 4.0, 4.0]]),
            poly(&[[0.0, 4.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 4.0], [0.0, 4.0, 4.0]]),
            poly(&[[8.0, 0.0, 0.0], [8.0, 4.0, 0.0], [8.0, 4.0, 4.0], [8.0, 0.0, 4.0]]),
            poly(&[[8.0, 4.0, 4.0], [0.0, 4.0, 4.0], [0.0, 0.0, 4.0], [4.0, 0.0, 4.0], [8.0, 0.0, 4.0]]),
            poly(&[[0.0, 4.0, 0.0], [8.0, 4.0, 0.0], [8.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 0.0, 0.0]]),
        ];
        joined(&faces_from_corners(&polys, "test").unwrap(), &[0, 1])
    }

    fn count(m: &Arc<Mesh>) -> usize {
        faces_of(welded_view(m)).all.len()
    }

    /// Whether every corner is lit the way its triangle faces.
    fn lit_right(m: &Arc<Mesh>) -> bool {
        m.shape.pos.view().tris().zip(m.nrm.view().tris()).all(|(t, n)| n.iter().all(|n| dot(n, &tri_normal(&t.map(|p| *p))) > 0.999))
    }

    #[test]
    fn a_face_made_anew_by_another_tool_is_the_face_it_was() {
        let m = joined_box();
        assert_eq!(count(&m), 6);
        for made in [mirror(&m, &Axis::X, Some(-1.0)).unwrap(), reverse_facing(&m)] {
            assert_eq!((made.groups == m.groups, count(&made), lit_right(&made)), (true, 6, true));
        }
        // The right side in two strips: the top and the bottom beside it take a point each.
        let r = divide_lengthwise(&m, &[4], &[0.0, 0.0, 1.0], OrAuto::Is(2.0), None).unwrap();
        assert_eq!((r.split.len(), r.fitted.len() > 1, count(&r.faces), lit_right(&r.faces)), (1, true, 6, true));
    }

    #[test]
    fn a_shell_has_the_faces_of_its_surface_on_both_sides() {
        let m = joined(&frame(|_| 1), &[0, 1, 2, 3, 4, 5, 6, 7]);
        let made = shell_faces(&m, &ShellOptions { thickness: 0.25, side: None, rim: None }, "test", None, None).unwrap().faces;
        // Two sides, and a rim of twelve quads round it and four in the window.
        assert_eq!((count(&made), lit_right(&made)), (2 + 12 + 4, true));
    }

    #[test]
    fn a_face_no_fillet_came_to_stays_one() {
        let opts = FilletOptions { radius: FilletRadius::Fixed(0.3), segments: None, paint: None };
        let made = fillet_faces(&joined_box(), &box_faces(&[2.0, 1.0, 3.0], &[6.0, 3.0, 6.0]), &opts, "test").ok().unwrap().faces;
        let v = welded_view(&made);
        let front: Vec<&Face> = faces_of(v).all.iter().filter(|f| f.tris.iter().flat_map(|i| v.m.tris[*i as usize].v).all(|p| v.m.pos[p as usize][1] == 0.0)).collect();
        assert_eq!(front.iter().map(|f| f.loops[0].len()).collect::<Vec<_>>(), [6]);
    }

    #[test]
    fn a_flat_face_with_fewer_triangles_is_one_face() {
        let at: Vec<([f64; 2], u8)> = (0..16).map(|k| ([f64::from(k % 4), f64::from(k / 4)], 1)).collect();
        let m = joined(&tiles(&at), &(0..16).collect::<Vec<_>>());
        let opts = DecimateOptions { target: DecimateTarget::Triangles { triangles: 12.0 }, max_error_ft: None, crease_deg: None, locked: None };
        let r = decimate_faces(&m, &opts, "test").unwrap();
        assert_eq!((r.after < r.before, count(&r.faces), lit_right(&r.faces)), (true, 1, true));
    }

    #[test]
    fn a_plate_with_a_window_has_two_loops() {
        let m = joined(&frame(|_| 1), &[0, 1, 2, 3, 4, 5, 6, 7]);
        let faces = faces_of(welded_view(&m));
        let [f] = &faces.all[..] else { panic!("{} faces", faces.all.len()) };
        // Every point on the outline is there, those on straight sides too; the outer loop runs clockwise from above.
        assert_eq!((f.loops.iter().map(Vec::len).collect::<Vec<_>>(), f.kind, f.stored.len()), (vec![12, 4], FaceKind::Flat, 8));
        assert!(f.plane.n[2] == -1.0 && f.plane.off == 0.0);
        let at = |p: &u32| welded_view(&m).m.pos[*p as usize];
        let turn = |l: &[u32]| newell(&l.iter().map(at).collect::<Vec<_>>())[2];
        assert_eq!((turn(&f.loops[0]), turn(&f.loops[1])), (-18.0, 2.0));
        assert_eq!(whole_faces(&m, &[5]), (0..8).collect::<Vec<_>>());
    }

    #[test]
    fn an_outline_that_meets_itself_in_a_point_is_two_loops() {
        // Seven tiles in a ring whose ends meet in a corner, (1,2).
        let at = [[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [2.0, 2.0], [1.0, 2.0], [0.0, 1.0]];
        let m = joined(&tiles(&at.map(|p| (p, 1))), &[0, 1, 2, 3, 4, 5, 6]);
        let f = &faces_of(welded_view(&m)).all[0];
        // That corner is on the outer loop and on the window's.
        assert_eq!(f.loops.iter().map(Vec::len).collect::<Vec<_>>(), [12, 4]);
        assert!(f.loops.iter().all(|l| l.iter().collect::<std::collections::HashSet<_>>().len() == l.len()));
    }

    #[test]
    fn the_flat_surface_goes_on_over_paint_and_stops_at_a_bend() {
        let m = frame(|i| i as u8 % 2);
        assert_eq!(flat_surface(&m, 3).len(), 8);
        let mut c = Columns::of(&m);
        // The far side of tiles 2, 4 and 7 lifted by a hundredth of a foot.
        c.pos = c.pos.map(|p| if p[0] == 3.0 { [3.0, p[1], 0.01] } else { *p });
        let bent = c.finish(None);
        assert_eq!((flat_surface(&bent, 3), flat_surface(&bent, 4)), (vec![0, 1, 3, 5, 6], vec![2, 4, 7]));
    }
}
