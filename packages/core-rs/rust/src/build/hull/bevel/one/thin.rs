// SPDX-License-Identifier: MIT
//! Takes thin faces out of what a bevel made (one.rs). Nothing here is ported from the game. Units are feet.
//!
//! A line that passes a corner of the mesh close by leaves a side of a millimeter or two there, and so do two sections of a strip near
//! each other. A line that runs up to another at a small angle leaves a tip between them, and a strip's end at a slant a splinter. What
//! hangs on such a face stands out of the surface, or spoils its light.
//!
//! There are two ways to be rid of one. One of its corners is drawn along a side to the next one, an old corner of the part never; or the
//! face goes to its neighbor across its long side, which gets its third corner there (`Way`). Of all these the one is taken that leaves
//! the fewest thin faces, and of those alike the one that moves the surface the least. It may move by SNAP_FT at the most, and so may
//! a line between two paints or pictures. On an open rim a corner is drawn along the rim only, as where two faces that hardly part there
//! leave a crack.
//!
//! Where every way only leaves another thin one, two are taken one after the other (`by_two`). What can't go without turning a face stays,
//! and so does what the bevel isn't sound without: it is told which places those were, and is asked again.

use crate::build::hull::bevel::common::DEG;
use crate::build::hull::bevel::one::corners::lighting;
use crate::build::hull::bevel::one::{Edit, ROUNDS, TURN_DEG, long_side};
use crate::build::hull::kernel::{Corner, HullMesh, MeshTri, NEW_FACE, NO_GROUP, SNAP_FT, Tri, bary_corner, center, closest_on_tri, lerp_corner};
use crate::build::hull::recut::{same_carried, same_picture};
use crate::build::hull::surface_walk::{Around, key_of};
use crate::build::hull::thin::{FlatFaces, is_thin};
use crate::build::shapes::MIN_EDGE_FT;
use crate::js::jsmath::cos;
use crate::vec3::{Vec3, add, cross, distance, distance2_to_segment, dot, length as len, mid, sub, unit_recip_or_zero as unit};
use std::collections::BTreeSet;

/// A flat face of several triangles that turns by more than this in one of them loses that one, which is a face by itself then.
const FLAT_TURN_DEG: f64 = 0.5;
/// Two faces that come to lie this near to each other over an edge, back to back, are a blade.
const BLADE_DEG: f64 = 30.0;
/// No more thin faces than this are tried to be rid of in two changes: each takes many looks at all of the mesh.
const MOST_BY_TWO: usize = 6;
/// One that nothing else helps with may move the surface so many times as far.
const LAST_SHARE: f64 = 1.5;

fn places(m: &HullMesh, v: &[u32; 3]) -> Tri {
    v.map(|v| m.pos[v as usize])
}

/// Which way a stored triangle faces, as long as twice its area.
fn wound([a, b, c]: &Tri) -> Vec3 {
    cross(&sub(c, a), &sub(b, a))
}

fn longest([a, b, c]: &Tri) -> f64 {
    distance(a, b).max(distance(b, c)).max(distance(c, a))
}

/// A thin triangle that is gone, by its middle, with those that were changed for it.
pub(super) struct Gone {
    pub at: Vec3,
    pub now: Vec<Tri>,
    /// The open edge that a corner drawn along the rim leaves, which wasn't one before.
    pub rim: Option<[Vec3; 2]>,
}

/// The mesh with fewer thin faces, and which are gone, None where nothing could be done. `is_new`: whether a place wasn't one of the part
/// before. `spared`: the middles of those that have to stay.
pub(super) fn thickened(m: &HullMesh, is_new: &dyn Fn(&Vec3) -> bool, spared: &[Vec3]) -> Option<(HullMesh, Vec<Gone>)> {
    let mut m = m.clone();
    let mut out = vec![];
    for _ in 0..ROUNDS {
        let bad = at_fault(&m, is_new, spared);
        if bad.is_empty() {
            break;
        }
        let around = Around::of(&m);
        let mut edit = Edit::default();
        let had = out.len();
        for i in bad {
            let ways = Ways { m: &m, around: &around, is_new, edit: &edit };
            let Some(way) = ways.best(i) else { continue };
            out.push(way.gone_at(&m, i));
            way.done(&around, &mut edit);
        }
        if out.len() == had {
            break;
        }
        edit.done(&mut m);
    }
    let mut spared = spared.to_vec();
    for _ in 0..MOST_BY_TWO {
        let bad = at_fault(&m, is_new, &spared);
        let Some(i) = bad.first() else { break };
        match by_two(&m, *i, bad.len(), is_new, &spared) {
            Some((now, gone)) => {
                m = now;
                out.extend(gone);
            }
            None => spared.push(center(&places(&m, &m.tris[*i as usize].v))),
        }
    }
    (!out.is_empty()).then_some((m, out))
}

/// The thin triangles with a new corner that spoil the surface, but for those `spared`.
fn at_fault(m: &HullMesh, is_new: &dyn Fn(&Vec3) -> bool, spared: &[Vec3]) -> Vec<u32> {
    let slim = |i: &u32| { let t = places(m, &m.tris[*i as usize].v); is_thin(&t) && t.iter().any(is_new) && !spared.contains(&center(&t)) };
    let slim: Vec<u32> = (0..m.tris.len() as u32).filter(slim).collect();
    if slim.is_empty() {
        return slim;
    }
    let flat = FlatFaces::new(m);
    slim.into_iter().filter(|i| flat.fault(*i).is_some()).collect()
}

/// The mesh without a thin triangle that every way only gives on to another one, where that one can go then, or that goes only by moving the
/// surface a little further. `count`: how many there are.
fn by_two(m: &HullMesh, i: u32, count: usize, is_new: &dyn Fn(&Vec3) -> bool, spared: &[Vec3]) -> Option<(HullMesh, Vec<Gone>)> {
    let with = |m: &HullMesh, around: &Around, way: Way| {
        let (mut m, mut edit) = (m.clone(), Edit::default());
        way.done(around, &mut edit);
        edit.done(&mut m);
        m
    };
    let (around, edit) = (Around::of(m), Edit::default());
    let mut first: Vec<Way> = Ways { m, around: &around, is_new, edit: &edit }.all(i, LAST_SHARE * SNAP_FT).into_iter().filter(|w| w.thin < 0 || (w.thin == 0 && w.off <= SNAP_FT)).collect();
    first.sort_by(|a, b| a.off.total_cmp(&b.off));
    for way in first {
        let gone = way.gone_at(m, i);
        let next = with(m, &around, way);
        let left = at_fault(&next, is_new, spared);
        if left.len() < count {
            return Some((next, vec![gone]));
        }
        let around = Around::of(&next);
        for j in left {
            let own = places(&next, &next.tris[j as usize].v);
            if !gone.now.iter().any(|t| t.iter().any(|p| own.contains(p))) {
                continue;
            }
            let Some(way) = (Ways { m: &next, around: &around, is_new, edit: &edit }).best(j) else { continue };
            let after = way.gone_at(&next, j);
            let last = with(&next, &around, way);
            if at_fault(&last, is_new, spared).len() < count {
                return Some((last, vec![gone, after]));
            }
        }
    }
    None
}

/// A way to be rid of a thin triangle.
struct Way {
    gone: Vec<u32>,
    /// What takes the place of others, by their numbers.
    new: Vec<(u32, Vec<MeshTri>)>,
    /// Of these, those that are no more of the flat face they were in.
    loose: Vec<u32>,
    /// The corners round which nothing else may change in the same round.
    round: Vec<u32>,
    /// How many thin triangles it leaves where it changes something, less those that were there.
    thin: isize,
    /// How far it moves the surface.
    off: f64,
    rim: Option<[Vec3; 2]>,
}

impl Way {
    /// Tells what it comes to, by the triangles it takes, those it puts in their place, and others beside them.
    fn settle(&mut self, was: &[Tri], now: &[Tri], beside: &[Tri]) {
        let thin = |l: &[Tri]| l.iter().filter(|t| is_thin(t)).count() as isize;
        self.thin = thin(now) - thin(was);
        self.off = off(was, &[now, beside].concat()).max(off(now, &[was, beside].concat()));
    }

    /// What it is rid of, triangle `i` of the mesh, with what it puts there.
    fn gone_at(&self, m: &HullMesh, i: u32) -> Gone {
        let now = self.new.iter().flat_map(|(_, l)| l).map(|t| places(m, &t.v)).collect();
        Gone { at: center(&places(m, &m.tris[i as usize].v)), now, rim: self.rim }
    }

    fn done(self, around: &Around, edit: &mut Edit) {
        edit.gone.extend(self.gone);
        edit.loose.extend(self.loose);
        self.new.into_iter().for_each(|(i, l)| edit.put(i, l));
        edit.busy.extend(self.round.iter().flat_map(|v| around.round(*v)));
    }
}

struct Ways<'a> {
    m: &'a HullMesh,
    around: &'a Around,
    is_new: &'a dyn Fn(&Vec3) -> bool,
    /// What was changed in this round.
    edit: &'a Edit,
}

impl Ways<'_> {
    fn at(&self, v: u32) -> Vec3 {
        self.m.pos[v as usize]
    }

    fn free(&self, l: &[u32]) -> bool {
        !l.iter().any(|v| self.around.round(*v).iter().any(|t| self.edit.has(*t)))
    }

    fn thin(&self, v: &[u32; 3]) -> bool {
        is_thin(&places(self.m, v))
    }

    /// The ways to be rid of a triangle that move the surface no further than `far`.
    fn all(&self, i: u32, far: f64) -> Vec<Way> {
        let v = self.m.tris[i as usize].v;
        let sides = (0..3).flat_map(|k| [(v[k], v[(k + 1) % 3]), (v[(k + 1) % 3], v[k])]);
        sides.filter_map(|(keep, go)| self.drawn(keep, go)).chain(self.given_away(i)).filter(|w| w.off <= far).collect()
    }

    fn best(&self, i: u32) -> Option<Way> {
        self.all(i, SNAP_FT).into_iter().filter(|w| w.thin < 0).min_by(|a, b| a.thin.cmp(&b.thin).then(a.off.total_cmp(&b.off)))
    }

    /// Whether a triangle in another's place stays in its flat face; None where it turns too far. A bevel's own face may bend a little and
    /// is one still.
    fn stays(&self, t: &MeshTri, now: &[u32; 3]) -> Option<bool> {
        let (was, is) = (places(self.m, &t.v), places(self.m, now));
        // How a triangle hardly higher than a line faces says little: its light does.
        let high = len(&wound(&was)) > SNAP_FT * longest(&was);
        let facing = if high { wound(&was) } else { add(&add(&t.c[0].normal, &t.c[1].normal), &t.c[2].normal) };
        let turned = dot(&unit(&facing), &unit(&wound(&is)));
        if len(&wound(&is)) <= MIN_EDGE_FT * longest(&is) || turned < 0.0 || (high && turned < cos(TURN_DEG * DEG)) {
            return None;
        }
        Some((t.group == NO_GROUP && t.quad_of.is_none()) || !high || turned >= cos(FLAT_TURN_DEG * DEG) || t.v.iter().all(|v| (self.is_new)(&self.at(*v))))
    }

    /// Draws corner `go` along the edge between them to `keep`.
    fn drawn(&self, keep: u32, go: u32) -> Option<Way> {
        let (m, around) = (self.m, self.around);
        // An old corner stays where it is.
        if keep == go || !(self.is_new)(&self.at(go)) || !self.free(&[keep, go]) {
            return None;
        }
        let shared = around.on(key_of(keep, go));
        let beside = |v: u32| -> BTreeSet<u32> { around.round(v).iter().flat_map(|t| m.tris[*t as usize].v).filter(|w| *w != v).collect() };
        let (near, far) = (beside(keep), beside(go));
        // Else the surface would be tied to itself.
        if near.intersection(&far).count() != shared.len() || far.iter().any(|w| around.on(key_of(go, *w)).len() > 2) {
            return None;
        }
        let open: Vec<u32> = far.iter().copied().filter(|w| around.on(key_of(go, *w)).len() == 1).collect();
        let rim = match open[..] {
            [] => None,
            [a, b] if a == keep || b == keep => Some([keep, if a == keep { b } else { a }]),
            _ => return None,
        };
        let mut way = Way { gone: shared.to_vec(), new: vec![], loose: vec![], round: vec![keep, go], thin: 0, off: 0.0, rim: rim.map(|l| l.map(|v| self.at(v))) };
        for i in around.round(go).iter().filter(|i| !shared.contains(i)) {
            let t = &m.tris[*i as usize];
            let k = t.v.iter().position(|w| *w == go)?;
            let mut v = t.v;
            v[k] = keep;
            if !self.stays(t, &v)? {
                way.loose.push(*i);
            }
            let mut c = t.c.clone();
            c[k] = self.carried(shared, t, k, keep, go);
            way.new.push((*i, vec![self.lit(MeshTri { v, c, attr: t.attr.clone(), face: NEW_FACE, quad_of: None, group: t.group })]));
        }
        let new: Vec<[u32; 3]> = way.new.iter().map(|x| x.1[0].v).collect();
        let others: Vec<[u32; 3]> = around.round(keep).iter().filter(|i| !shared.contains(i)).map(|i| m.tris[*i as usize].v).collect();
        // Of an edge that is one, as a wedge's, only what is left of it.
        let ring = |v: u32| around.round(v).iter().map(|i| m.tris[*i as usize].v).collect::<Vec<_>>();
        if self.has_blade(keep, &[&new[..], &others].concat()) && !self.has_blade(keep, &ring(keep)) && !self.has_blade(go, &ring(go)) {
            return None;
        }
        let shapes = |l: &[[u32; 3]]| l.iter().map(|v| places(m, v)).collect::<Vec<Tri>>();
        let was: Vec<Tri> = around.round(go).iter().map(|i| places(m, &m.tris[*i as usize].v)).collect();
        way.settle(&was, &shapes(&new), &shapes(&others));
        way.off = way.off.max(self.lines_off(keep, go, &far)).max(rim.map_or(0.0, |[a, b]| distance2_to_segment(&self.at(go), &self.at(a), &self.at(b)).sqrt()));
        Some(way)
    }

    /// What corner `k` of a triangle, which is at `go`, carries at `keep`: what a triangle on the edge between them that goes on in it has
    /// there, else what it would have there itself, were it as large.
    fn carried(&self, shared: &[u32], t: &MeshTri, k: usize, keep: u32, go: u32) -> Corner {
        let own = &t.c[k];
        let next = shared.iter().map(|s| &self.m.tris[*s as usize]).find_map(|s| {
            let slot = |v: u32| s.v.iter().position(|w| *w == v);
            let (g, p) = (&s.c[slot(go)?], &s.c[slot(keep)?]);
            (t.attr == s.attr && same_picture(g, own)).then(|| if same_carried(g, own) { p.clone() } else { Corner { normal: own.normal, ..p.clone() } })
        });
        let pos = self.at(keep);
        let there = || {
            let p = places(self.m, &t.v);
            let n = wound(&p);
            let area2 = len(&n);
            if area2 <= SNAP_FT * longest(&p) {
                return own.clone();
            }
            let share = |j: usize| dot(&n, &wound(&[p[(j + 1) % 3], p[(j + 2) % 3], pos])) / (area2 * area2);
            Corner { normal: own.normal, extra: own.extra.clone(), ..bary_corner(&t.c, &[share(0), share(1), share(2)]) }
        };
        Corner { pos, ..next.unwrap_or_else(there) }
    }

    /// A triangle as it is, but none of its corners lit from behind for having moved.
    fn lit(&self, mut t: MeshTri) -> MeshTri {
        let facing = unit(&wound(&places(self.m, &t.v)));
        t.c.iter_mut().filter(|c| dot(&c.normal, &facing) < 0.0).for_each(|c| c.normal = lighting(&c.normal, &facing));
        t
    }

    /// Whether two of these triangles lie nearly back to back over an edge from `v`.
    fn has_blade(&self, v: u32, l: &[[u32; 3]]) -> bool {
        let facing: Vec<(Vec3, bool)> = l.iter().map(|t| (unit(&wound(&places(self.m, t))), self.thin(t))).collect();
        l.iter().enumerate().any(|(i, t)| {
            l[..i].iter().zip(&facing).any(|(u, (n, thin))| !thin && !facing[i].1 && t.iter().any(|w| *w != v && u.contains(w)) && dot(n, &facing[i].0) < -cos(BLADE_DEG * DEG))
        })
    }

    /// How far the lines between two paints or pictures move that come to `go`.
    fn lines_off(&self, keep: u32, go: u32, far: &BTreeSet<u32>) -> f64 {
        let is_line = |v: u32, w: u32| match self.around.on(key_of(v, w)) {
            [i, j] => {
                let [t, u] = [i, j].map(|i| &self.m.tris[*i as usize]);
                let on = |t: &MeshTri, v: u32| t.v.iter().position(|x| *x == v);
                t.attr != u.attr || [v, w].into_iter().any(|v| !matches!((on(t, v), on(u, v)), (Some(a), Some(b)) if same_picture(&t.c[a], &u.c[b])))
            }
            _ => false,
        };
        let (from, to) = (self.at(go), self.at(keep));
        let lines: Vec<u32> = far.iter().copied().filter(|w| *w != keep && is_line(go, *w)).collect();
        let near: BTreeSet<u32> = self.around.round(keep).iter().flat_map(|t| self.m.tris[*t as usize].v).filter(|w| *w != keep && *w != go && is_line(keep, *w)).collect();
        let now: Vec<Vec3> = lines.iter().chain(&near).map(|w| self.at(*w)).collect();
        let off = |p: &Vec3| now.iter().map(|q| distance2_to_segment(p, &to, q)).fold(f64::INFINITY, f64::min).sqrt();
        lines.iter().map(|w| off(&from).max(off(&mid(&from, &self.at(*w))))).fold(0.0, f64::max)
    }

    /// Gives a triangle that is hardly higher than a line to the one across its long side, which gets its third corner there.
    fn given_away(&self, i: u32) -> Option<Way> {
        let (m, around) = (self.m, self.around);
        let t = &m.tris[i as usize];
        let (k, _) = long_side(m, &t.v)?;
        let [a, b, c] = [0, 1, 2].map(|j| t.v[(k + j) % 3]);
        let j = match around.on(key_of(a, b)) {
            [x, y] => if *x == i { *y } else { *x },
            _ => return None,
        };
        let u = &m.tris[j as usize];
        // It runs the side the other way.
        let q = (0..3).find(|q| u.v[*q] == b && u.v[(q + 1) % 3] == a)?;
        let d = u.v[(q + 2) % 3];
        if d == c || !around.on(key_of(c, d)).is_empty() || !self.free(&[a, b, c, d]) {
            return None;
        }
        let to = |v: u32| sub(&self.at(v), &self.at(b));
        let share = (dot(&to(c), &to(a)) / dot(&to(a), &to(a))).clamp(0.0, 1.0);
        let [cb, ca, cd] = [0, 1, 2].map(|x| u.c[(q + x) % 3].clone());
        // It keeps what it had where the two show the same, else it takes what the other shows there.
        let own = [0, 1, 2].map(|j| &t.c[(k + j) % 3]);
        let alike = t.attr == u.attr && same_picture(own[0], &ca) && same_picture(own[1], &cb);
        let cc = if alike { own[2].clone() } else { Corner { pos: self.at(c), ..lerp_corner(&cb, &ca, share) } };
        let new = |v: [u32; 3], c: [Corner; 3]| MeshTri { v, c, attr: u.attr.clone(), face: NEW_FACE, quad_of: None, group: u.group };
        let two = vec![self.lit(new([b, c, d], [cb, cc.clone(), cd.clone()])), self.lit(new([c, a, d], [cc, ca, cd]))];
        let stay = [self.stays(u, &two[0].v)?, self.stays(u, &two[1].v)?];
        let was = [i, j].map(|i| places(m, &m.tris[i as usize].v));
        let is = [0, 1].map(|x| places(m, &two[x].v));
        let mut way = Way { gone: vec![i], new: vec![(j, two)], loose: if stay == [true; 2] { vec![] } else { vec![j] }, round: vec![a, b, c, d], thin: 0, off: 0.0, rim: None };
        way.settle(&was, &is, &[]);
        Some(way)
    }
}

/// How far these triangles are from others at the most: by their corners, the middles of their sides and their own.
fn off(was: &[Tri], now: &[Tri]) -> f64 {
    let to = |p: &Vec3| now.iter().map(|t| distance(p, &closest_on_tri(p, t))).fold(f64::INFINITY, f64::min);
    was.iter().flat_map(|t| [t[0], t[1], t[2], mid(&t[0], &t[1]), mid(&t[1], &t[2]), mid(&t[2], &t[0]), center(t)]).map(|p| to(&p)).fold(0.0, f64::max)
}
