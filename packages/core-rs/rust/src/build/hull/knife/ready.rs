// SPDX-License-Identifier: MIT
//! Lines whose places are known before the knife comes, cut into the surface in one go, and what they enclose taken out of it: how a
//! bevel makes room for its strips (bevel/one/lines.rs). It is the knife's own cut (`Surface`, `pieces`, `Cutting`), without a view:
//! nothing is hidden, and a line goes where its places say.
//!
//! What is taken out is told by places on edges inside it. From there it spreads over the pieces, whole faces too, as far as the
//! lines, the nearest first. Every line has to have it on the one side it was given for, and not on the other. So a line that doesn't
//! close, or two that cross, are found before anything is made of them, and where they are. The pieces taken out aren't cut at all.
//!
//! Sharp edges go with it only where they hang together with the edges it is told by, as the plain ones at a corner do that is cut
//! off. Others are the foot of something that stands there, or the mouth of a hole, and nobody asked for that to go: they are refused.
//!
//! **A refusal names the places of the trouble,** all that can be told apart at that step, since who asked gives way there and nowhere else:
//! on a hull with a hundred hard places it would else be asked a hundred times.
//!
//! What stays of a face stays one face, where it hangs together. Its picture, paint, glow and light come from `cut_again`.

use super::net::{along_edges, beside, chords, crossing, parting, pieces, share_once, with_hidden, MOST_ROUNDS};
use super::walk::{key, sides_of, On, Surface, Unit, Way};
use super::Cutting;
use crate::build::hull::kernel::{new_group, HullMesh, MeshTri, NO_GROUP};
use crate::build::hull::recut::{hidden_lines, pieces_of, split_sides};
use crate::build::hull::surface_walk::cos_crease;
use crate::build::hull::welded_view::WeldedView;
use crate::vec3::{distance2_to_segment, dot, lerp_weighted, mid, sub, Vec2, Vec3};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::ops::Range;

/// Two lines nearer to each other than this touch. The knife joins the user's lines within SNAP_FT; these are told apart much further.
const TOUCH_FT: f64 = 1e-3;

/// Where a place of a line is, by the mesh's own points and triangles.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ReadyOn {
    Point(u32),
    /// How far along an edge from its first point, as a share.
    Edge([u32; 2], f64),
    /// In a triangle.
    Tri(u32),
}

/// A place of a line.
#[derive(Clone, Debug)]
pub(crate) struct Ready {
    pub at: Vec3,
    pub on: ReadyOn,
    /// How near a corner, an edge or another line's place may lie to be taken in its stead: SNAP_FT at most, as the knife has it.
    pub pull: f64,
    /// Whether the answer names it. One that isn't named is only where the line crosses an edge of the mesh.
    pub named: bool,
}

/// A line, its first and last place named.
#[derive(Clone, Debug, Default)]
pub(crate) struct ReadyLine {
    pub places: Vec<Ready>,
    /// For each step from a place to the next the triangle it goes over.
    pub over: Vec<u32>,
    /// Whether what is taken out lies on the left of the line, seen from outside.
    pub left: bool,
}

/// A corner of a flat face that gives way to places outside the face, so that the face grows: `from` and `to` lie on its two sides
/// there, `from` on the one that comes first going to the left round the corner from where something is taken out.
pub(crate) struct Grown {
    pub corner: u32,
    /// A triangle of the face.
    pub tri: u32,
    pub from: Ready,
    pub between: Vec<Vec3>,
    pub to: Ready,
}

/// Where the lines can't be cut in, and why.
#[derive(Debug)]
pub(crate) struct Halt {
    pub at: Vec3,
    /// For who looks into it: a bevel tells its user something else.
    #[cfg_attr(not(test), allow(dead_code))]
    pub why: String,
}

impl Halt {
    pub fn new(at: Vec3, why: impl Into<String>) -> Halt {
        Halt { at, why: why.into() }
    }
}

pub(crate) struct TakenOut {
    /// The mesh without what was taken out. Its points begin with those of the mesh before, under their numbers.
    pub mesh: HullMesh,
    /// Each line by all of its points.
    pub lines: Vec<Vec<u32>>,
    /// The point of each named place of each line.
    pub named: Vec<Vec<u32>>,
}

/// A piece of a face that lines part.
struct Part {
    loops: Vec<Vec<u32>>,
    /// The way its face looks.
    up: Vec3,
    out: bool,
}

/// A piece of a parted face, or a whole face, of those the surface is walked over by.
#[derive(Clone, Copy)]
enum Item {
    Part(usize),
    Unit(u32),
}

/// Cuts lines into a mesh and takes out what they enclose, which is what hangs together with the places `inside`, each an edge and a
/// share along it.
pub(crate) fn take_out(m: &HullMesh, lines: &[ReadyLine], grown: &[Grown], inside: &[([u32; 2], f64)], what: &str) -> Result<TakenOut, Vec<Halt>> {
    let v = WeldedView::of(numbered(m));
    let mut s = Surface::new(&v);
    // An edge inside a flat face is on no outline until the face is taken by its triangles.
    for (e, _) in inside {
        if let [i, j] = s.users(key(*e)) {
            let f = s.faces.of_tri[*i as usize];
            if f == s.faces.of_tri[*j as usize] {
                s.apart.insert(f);
            }
        }
    }
    let held: HashSet<u32> = inside.iter().flat_map(|x| x.0).collect();
    let (mut ways, named): (Vec<Way>, Vec<Vec<u32>>) = every(lines.iter().map(|l| s.lay(l, &held)))?.into_iter().unzip();
    let corners = every(grown.iter().map(|g| GrownCorner::of(&mut s, g)))?;
    share_all(&mut s, &mut ways)?;
    apart(&s, &ways, &held)?;

    let mut c = Cutting::new(&s, what);
    // Every face has its points before the first is parted.
    for n in ways.iter().flat_map(|w| &w.nodes).chain(corners.iter().flat_map(|g| &g.by)) {
        if let On::Edge(e) = s.on(*n) {
            c.put_on(e, [*n]);
        }
    }
    let net = Net::of(&mut c, &ways, &corners)?;
    // The lines' steps, each so that what is taken out is on its left.
    let mut fence: Vec<[u32; 2]> = vec![];
    for (w, l) in ways.iter().zip(lines) {
        for k in 0..w.over.len() {
            let step = c.step(w.nodes[k], w.nodes[k + 1], w.over[k]);
            fence.extend(step.windows(2).map(|p| if l.left { [p[0], p[1]] } else { [p[1], p[0]] }));
        }
    }
    let (net, out) = net.taken(&c, &fence, &corners, inside)?;

    let mut made: BTreeMap<u32, Range<usize>> = BTreeMap::new();
    let mut bad = vec![];
    for (id, own) in &net.of_unit {
        let Some(u) = s.unit(*id) else { continue };
        let stay: Vec<Vec<Vec<u32>>> = own.parts.clone().filter(|p| !net.parts[*p].out).map(|p| net.parts[p].loops.clone()).collect();
        let from = c.made.tris.len();
        for part in stay {
            let part = [part];
            if let Err(e) = c.cut_parts(&u, &part, &own.hidden) {
                bad.push(Halt::new(narrow(&c, &u, &part[0]), e.message));
            }
        }
        u.tris.iter().for_each(|i| c.gone[*i as usize] = true);
        made.insert(*id, from..c.made.tris.len());
    }
    if !bad.is_empty() {
        return Err(bad);
    }
    for u in &out {
        s.tris_of(*u).iter().for_each(|i| c.gone[*i as usize] = true);
    }
    // A flat face beside that only gets a point on a side is cut again whole; where that can't be, its triangles are split.
    let whole = |u: &u32| (*u as usize) < s.faces.all.len() && !net.of_unit.contains_key(u) && !out.contains(u);
    let beside: BTreeSet<u32> = c.sides.keys().flat_map(|(a, b)| s.units_at_edge([*a, *b])).filter(whole).collect();
    for u in beside.into_iter().filter_map(|u| s.unit(u)) {
        c.cut(&u, vec![]).ok();
    }
    let lines = ways.iter().map(|w| {
        let mut l: Vec<u32> = w.nodes[..1].to_vec();
        for k in 0..w.over.len() {
            l.extend(&c.step(w.nodes[k], w.nodes[k + 1], w.over[k])[1..]);
        }
        l
    }).collect();
    let mesh = put_together(m, &s, c, &made, &out);
    Ok(TakenOut { mesh, lines, named })
}

/// All that came out, or all that didn't.
pub(crate) fn every<T>(l: impl Iterator<Item = Result<T, Halt>>) -> Result<Vec<T>, Vec<Halt>> {
    let (mut out, mut bad) = (vec![], vec![]);
    l.for_each(|x| match x {
        Ok(x) => out.push(x),
        Err(h) => bad.push(h),
    });
    if bad.is_empty() { Ok(out) } else { Err(bad) }
}

/// Where a part that can't be cut is too narrow, as far as its new sides have to do with it. One it had before is no fault of the lines.
fn narrow(c: &Cutting<'_>, u: &Unit, part: &[Vec<u32>]) -> Vec3 {
    let old: HashSet<[u32; 2]> = u.sides().map(key).collect();
    let sides: Vec<[u32; 2]> = part.iter().flat_map(|l| sides_of(l)).collect();
    let new: Vec<[u32; 2]> = sides.iter().copied().filter(|e| !old.contains(&key(*e))).collect();
    trouble(&c.made.pos, &|g| u.flat(&c.made.pos[g as usize]), &sides, &new)
}

/// Where new lines and the other sides of a face are at odds: where one crosses another, else the corner that lies nearest to a side it
/// is no end of.
fn trouble(pos: &[Vec3], flat: &dyn Fn(u32) -> Vec2, sides: &[[u32; 2]], new: &[[u32; 2]]) -> Vec3 {
    let at = |g: u32| &pos[g as usize];
    let all = || sides.iter().chain(new);
    let across = |[a, b]: &[u32; 2]| {
        let t = all().filter(|e| !e.contains(a) && !e.contains(b)).find_map(|e| crossing(&[flat(*a), flat(*b)], &e.map(flat)))?;
        Some(lerp_weighted(at(*a), at(*b), t))
    };
    if let Some(p) = new.iter().find_map(across) {
        return p;
    }
    let corners: BTreeSet<u32> = all().flatten().copied().collect();
    let ends: BTreeSet<u32> = new.iter().flatten().copied().collect();
    let pairs = new.iter().flat_map(|e| corners.iter().map(move |g| (e, g))).chain(sides.iter().flat_map(|e| ends.iter().map(move |g| (e, g))));
    let off = pairs.filter(|(e, g)| !e.contains(g)).map(|(e, g)| (distance2_to_segment(at(*g), at(e[0]), at(e[1])), *g));
    let nearest = off.min_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1))).map(|x| x.1);
    *at(nearest.unwrap_or_else(|| all().next().map_or(0, |e| e[0])))
}

/// The mesh with its faces named by its own triangles, for a tool that is halfway through an edit: a triangle that is new has no
/// stored face yet, and a new group's number is no face's (faces.rs `face_numbers`).
fn numbered(m: &HullMesh) -> HullMesh {
    let half = |i: u32| {
        let t = &m.tris[i as usize];
        t.quad_of.filter(|j| m.tris.get(*j as usize).is_some_and(|o| o.quad_of == Some(i) && o.group == t.group))
    };
    let mut out = m.clone();
    let mut lowest: HashMap<u32, u32> = HashMap::new();
    for (i, t) in (0..).zip(&mut out.tris) {
        t.quad_of = half(i);
        t.face = t.quad_of.map_or(i, |j| i.min(j));
        if t.group != NO_GROUP {
            t.group = *lowest.entry(t.group).or_insert(t.face);
        }
    }
    out
}

/// A grown corner's face, the corner, and the points it gives way to.
struct GrownCorner {
    unit: u32,
    corner: u32,
    by: Vec<u32>,
}

impl GrownCorner {
    fn of(s: &mut Surface<'_>, g: &Grown) -> Result<GrownCorner, Halt> {
        let unit = s.unit_of_tri(g.tri);
        let mut by = vec![];
        for (r, more) in [(&g.from, &g.between[..]), (&g.to, &[])] {
            let line = ReadyLine { places: vec![r.clone()], over: vec![], left: true };
            by.extend(s.lay(&line, &HashSet::new())?.1);
            by.extend(more.iter().map(|p| s.node_in_by(unit, *p, 0.0)));
        }
        Ok(GrownCorner { unit, corner: g.corner, by })
    }

    /// The face's outline with the new points in the corner's place. False where they aren't beside it there.
    fn put_in(&self, rings: &mut [Vec<u32>]) -> bool {
        let Some((ring, k)) = rings.iter_mut().find_map(|l| l.iter().position(|g| *g == self.corner).map(|k| (l, k))) else { return false };
        let n = ring.len();
        // Stored winding comes to the corner along the side that is first to the left.
        if [ring[(k + n - 1) % n], ring[(k + 1) % n]] != [self.by[0], self.by[self.by.len() - 1]] {
            return false;
        }
        ring.splice(k..=k, self.by[1..self.by.len() - 1].iter().copied());
        true
    }

    /// The stretches of the face's two sides that go with the corner.
    fn covers(&self, pair: [u32; 2]) -> bool {
        [self.by[0], self.by[self.by.len() - 1]].iter().any(|g| key([*g, self.corner]) == key(pair))
    }
}

/// Gives the lines the places they share where they meet, and those where they cross the hidden lines of a flat face. Each face is
/// looked at with the lines over it alone: a bevel has thousands. One that a single step goes over has nothing to share and is passed by:
/// beside an edge of a hull in small triangles nearly all are such, and every look goes through the whole of a line.
fn share_all(s: &mut Surface<'_>, ways: &mut [Way]) -> Result<(), Vec<Halt>> {
    // A step from a side to a corner it passes (`lay`) may be along that side.
    along_edges(s, ways);
    // For each face how many steps go over it, and of which lines.
    let mut over: BTreeMap<u32, (usize, Vec<usize>)> = BTreeMap::new();
    for (i, w) in ways.iter().enumerate() {
        for u in w.over.iter().flatten() {
            let (steps, l) = over.entry(*u).or_default();
            *steps += 1;
            if l.last() != Some(&i) {
                l.push(i);
            }
        }
    }
    let mut bad = vec![];
    for (id, (steps, at)) in over {
        let Some(u) = s.unit(id) else { continue };
        let mut own: Vec<Way> = at.iter().map(|i| std::mem::take(&mut ways[*i])).collect();
        let mut rounds = 0;
        while let Some(n) = (steps > 1).then(|| share_once(s, &u, &mut own, TOUCH_FT)).flatten() {
            along_edges(s, &mut own);
            rounds += 1;
            if rounds == MOST_ROUNDS {
                bad.push(Halt::new(*s.place(n), "the lines run too close together"));
                break;
            }
        }
        share_hidden(s, &u, &mut own);
        for (i, w) in at.iter().zip(own) {
            ways[*i] = w;
        }
    }
    if bad.is_empty() { Ok(()) } else { Err(bad) }
}

/// Refuses lines that touch anywhere but at their ends: the hole between them would be parted there.
fn apart(s: &Surface<'_>, ways: &[Way], held: &HashSet<u32>) -> Result<(), Vec<Halt>> {
    // For each place whether a line goes on through it.
    let mut through: HashMap<u32, bool> = HashMap::new();
    let mut bad = vec![];
    for w in ways {
        for (k, n) in w.nodes.iter().enumerate().filter(|x| !held.contains(x.1)) {
            let on = 0 < k && k + 1 < w.nodes.len();
            if through.insert(*n, on).is_some_and(|had| had || on) {
                bad.push(Halt::new(*s.place(*n), "two lines touch"));
            }
        }
    }
    if bad.is_empty() { Ok(()) } else { Err(bad) }
}

/// Gives the lines over a flat face the places where they cross its hidden lines (recut.rs `hidden_lines`), and hidden lines' ends that
/// lie on them.
fn share_hidden(s: &mut Surface<'_>, u: &Unit, ways: &mut [Way]) {
    let hidden = if u.tris.len() > 1 { hidden_lines(&s.v.m, &u.tris) } else { vec![] };
    let rim: HashSet<u32> = u.rings.iter().flatten().copied().collect();
    for w in ways.iter_mut().filter(|_| !hidden.is_empty()) {
        for k in (0..w.over.len()).rev().filter(|k| w.over[*k] == Some(u.id)).collect::<Vec<_>>() {
            let [c, d] = [w.nodes[k], w.nodes[k + 1]];
            let mut on: Vec<(f64, u32)> = vec![];
            for [a, b] in &hidden {
                for g in [*a, *b].into_iter().filter(|g| !rim.contains(g) && *g != c && *g != d) {
                    on.extend(beside(s.place(g), s.place(c), s.place(d)).map(|t| (t, g)));
                }
                if [c, d].contains(a) || [c, d].contains(b) {
                    continue;
                }
                let [fa, fb, fc, fd]: [Vec2; 4] = [*a, *b, c, d].map(|g| u.flat(s.place(g)));
                let Some(t) = crossing(&[fc, fd], &[fa, fb]) else { continue };
                let p = lerp_weighted(s.place(c), s.place(d), t);
                let near: Vec<u32> = [c, d].into_iter().chain(on.iter().map(|x| x.1)).collect();
                let n = s.nearest(&near, &p).unwrap_or_else(|| s.node_in(u.id, p));
                if n != c && n != d {
                    on.push((t, n));
                }
            }
            on.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
            on.dedup_by_key(|x| x.1);
            w.over.splice(k..k, on.iter().map(|_| Some(u.id)));
            w.nodes.splice(k + 1..k + 1, on.iter().map(|x| x.1));
        }
    }
}

impl Cutting<'_> {
    /// A step of a line with every point put on it, both ends among them.
    fn step(&self, a: u32, b: u32, over: Option<u32>) -> Vec<u32> {
        let mut l = vec![];
        if let Some(e) = self.s.shared_edge(a, b).filter(|_| over.is_none()) {
            self.filled(e[0], e[1], &mut l);
            l.push(e[1]);
            let place = |g: u32| l.iter().position(|x| *x == g);
            return match (place(a), place(b)) {
                (Some(i), Some(j)) if i <= j => l[i..=j].to_vec(),
                (Some(i), Some(j)) => l[j..=i].iter().rev().copied().collect(),
                _ => vec![a, b],
            };
        }
        self.filled(a, b, &mut l);
        l.push(b);
        l
    }
}

/// What lines make of a face: which of the net's parts, and its hidden lines.
struct Parted {
    parts: Range<usize>,
    hidden: Vec<[u32; 2]>,
}

/// All pieces the lines make, and which has a side: each runs its sides one way.
struct Net {
    parts: Vec<Part>,
    of_unit: BTreeMap<u32, Parted>,
    of_side: HashMap<[u32; 2], usize>,
}

impl Net {
    fn of(c: &mut Cutting<'_>, ways: &[Way], grown: &[GrownCorner]) -> Result<Net, Vec<Halt>> {
        let s = c.s;
        let chords = chords(ways);
        let none = BTreeSet::new();
        let mut net = Net { parts: vec![], of_unit: BTreeMap::new(), of_side: HashMap::new() };
        let units: BTreeSet<u32> = chords.keys().copied().chain(grown.iter().map(|g| g.unit)).collect();
        let mut bad = vec![];
        'units: for id in units {
            let Some(u) = s.unit(id) else { continue };
            let own = chords.get(&id).unwrap_or(&none);
            let lines = parting(s, &u, own);
            let hidden = if u.tris.len() > 1 { hidden_lines(&s.v.m, &u.tris) } else { vec![] };
            let (split, hidden) = with_hidden(&u, lines.clone(), &hidden, &mut c.made.pos);
            if split != lines {
                // The place put in, which is no end of the line it is in.
                let ends: HashSet<u32> = lines.iter().filter(|l| !split.contains(l)).flatten().copied().collect();
                let new = split.iter().filter(|l| !lines.contains(l)).flatten();
                let at = new.copied().min_by_key(|g| (ends.contains(g), *g)).unwrap_or(u.rings[0][0]);
                bad.push(Halt::new(c.made.pos[at as usize], "a line runs too close beside where the picture of a face breaks off"));
                continue;
            }
            let mut rings: Vec<Vec<u32>> = u.rings.iter().map(|l| c.ring(l)).collect();
            for g in grown.iter().filter(|g| g.unit == id) {
                if !g.put_in(&mut rings) {
                    bad.push(Halt::new(*s.place(g.corner), "the face at an edge's end can't be made larger there"));
                    continue 'units;
                }
            }
            let flat = |g: u32| u.flat(&c.made.pos[g as usize]);
            let parts = if lines.is_empty() { Some(vec![rings.clone()]) } else { pieces(&rings, &lines, &flat) };
            let Some(parts) = parts else {
                let sides: Vec<[u32; 2]> = rings.iter().flat_map(|l| sides_of(l)).collect();
                bad.push(Halt::new(trouble(&c.made.pos, &flat, &sides, &lines), "the lines over a face cross its outline or each other"));
                continue;
            };
            let from = net.parts.len();
            for loops in parts {
                for side in loops.iter().flat_map(|l| sides_of(l)) {
                    net.of_side.insert(side, net.parts.len());
                }
                net.parts.push(Part { loops, up: u.out, out: false });
            }
            net.of_unit.insert(id, Parted { parts: from..net.parts.len(), hidden });
        }
        if bad.is_empty() { Ok(net) } else { Err(bad) }
    }

    /// The piece or whole face that runs from `x` to `y` along one of its sides, so that it lies on the right of the two.
    fn runs(&self, s: &Surface<'_>, x: u32, y: u32) -> Option<Item> {
        if let Some(p) = self.of_side.get(&[x, y]) {
            return Some(Item::Part(*p));
        }
        let [a, b] = s.shared_edge(x, y)?;
        let ahead = dot(&sub(s.place(y), s.place(x)), &sub(s.place(b), s.place(a))) > 0.0;
        let way = if ahead { [a, b] } else { [b, a] };
        let there = s.users([a, b]).iter().filter(|i| sides_of(&s.v.m.tris[**i as usize].v).any(|e| e == way));
        there.map(|i| s.unit_of_tri(*i)).find(|u| !self.of_unit.contains_key(u)).map(Item::Unit)
    }

    /// The way a piece or a whole face looks; None for a triangle without area.
    fn up(&self, s: &Surface<'_>, i: Item) -> Option<Vec3> {
        match i {
            Item::Part(p) => Some(self.parts[p].up),
            Item::Unit(u) => s.unit(u).map(|u| u.out),
        }
    }

    /// The net with the parts to take out marked, and the whole faces to take out, triangles without area among them.
    ///
    /// It goes from the places inside from piece to piece, those come to first being gone on from first. So where it comes out over a way
    /// that nobody meant, or to a line from the wrong side, it hasn't been further than there. What set out from one edge ends at the first
    /// trouble it comes to, and the rest goes on.
    fn taken(mut self, c: &Cutting<'_>, fence: &[[u32; 2]], grown: &[GrownCorner], inside: &[([u32; 2], f64)]) -> Result<(Net, HashSet<u32>), Vec<Halt>> {
        let s = c.s;
        let between = |x: u32, y: u32| mid(&c.made.pos[x as usize], &c.made.pos[y as usize]);
        let nothing = |l: &[u32; 2]| Halt::new(between(l[0], l[1]), "a line there bounds nothing");
        // One that parts nothing would let everything out, to lines anywhere.
        let left: Vec<Item> = every(fence.iter().map(|l| self.runs(s, l[1], l[0]).ok_or_else(|| nothing(l))))?;
        let lines: HashSet<[u32; 2]> = fence.iter().copied().collect();
        let on: HashSet<u32> = fence.iter().flatten().copied().collect();
        let held: HashSet<u32> = inside.iter().flat_map(|x| x.0).collect();
        let mut own: Option<HashSet<u32>> = None;
        let mut whole: HashSet<u32> = HashSet::new();
        // Each with the way the last piece with area before it looks, and the edge it set out from.
        let mut todo: VecDeque<(Item, Option<Vec3>, usize)> = VecDeque::new();
        let mut bad: BTreeMap<usize, Halt> = BTreeMap::new();
        for (k_edge, (e, share)) in inside.iter().enumerate() {
            let [a, b] = e.map(|g| *s.place(g));
            let (p, way) = (lerp_weighted(&a, &b, *share), sub(&b, &a));
            let l = c.step(e[0], e[1], None);
            let ahead = |g: &u32| dot(&sub(s.place(*g), &p), &way) > 0.0;
            let k = l.iter().position(ahead).unwrap_or(l.len() - 1).max(1);
            todo.extend([[l[k - 1], l[k]], [l[k], l[k - 1]]].iter().filter_map(|[x, y]| Some((self.runs(s, *x, *y)?, None, k_edge))));
        }
        while let Some((item, before, first)) = todo.pop_front() {
            if bad.contains_key(&first) {
                continue;
            }
            let up = self.up(s, item).or(before);
            let sides: Vec<[u32; 2]> = match item {
                Item::Part(p) => {
                    if std::mem::replace(&mut self.parts[p].out, true) {
                        continue;
                    }
                    self.parts[p].loops.iter().flat_map(|l| sides_of(l)).collect()
                }
                Item::Unit(u) => {
                    if !whole.insert(u) {
                        continue;
                    }
                    let step = |[a, b]: [u32; 2]| c.step(a, b, None).windows(2).map(|p| [p[0], p[1]]).collect::<Vec<_>>();
                    match s.unit(u) {
                        Some(u) => u.sides().flat_map(step).collect(),
                        None => s.tris_of(u).iter().flat_map(|i| sides_of(&s.v.m.tris[*i as usize].v)).filter(|e| e[0] != e[1]).flat_map(step).collect(),
                    }
                }
            };
            for [x, y] in sides {
                if lines.contains(&[x, y]) {
                    bad.insert(first, Halt::new(between(x, y), "the lines don't close, or cross"));
                    break;
                }
                if lines.contains(&[y, x]) {
                    continue;
                }
                let users = s.shared_edge(x, y).map_or(0, |e| s.users(e).len());
                match self.runs(s, y, x) {
                    Some(next) if users == 2 => {
                        let sharp = up.zip(self.up(s, next)).is_some_and(|(a, b)| dot(&a, &b) < cos_crease());
                        // A whole edge that no line comes to.
                        let inner = [x, y].iter().all(|g| matches!(s.on(*g), On::Point(_)) && !on.contains(g));
                        if sharp && inner && ![x, y].iter().any(|g| held.contains(g)) {
                            let own = own.get_or_insert_with(|| hanging(c, &held, &on));
                            if ![x, y].iter().any(|g| own.contains(g)) {
                                bad.insert(first, Halt::new(between(x, y), "something stands there, or goes in, that the lines would take away"));
                                break;
                            }
                        }
                        todo.push_back((next, up, first));
                    }
                    // The surface ends there, or a face that grows has given up its corner.
                    _ if users == 1 || grown.iter().any(|g| g.covers([x, y])) => {}
                    _ => {
                        bad.insert(first, Halt::new(between(x, y), "the lines leave a way out over an edge that two faces don't simply share"));
                        break;
                    }
                }
            }
        }
        if !bad.is_empty() {
            return Err(bad.into_values().collect());
        }
        let is_out = |i: &Item| match i {
            Item::Part(p) => self.parts[*p].out,
            Item::Unit(u) => whole.contains(u),
        };
        // (None has it on its other side, or that would have been met on the way.)
        let bad: Vec<Halt> = fence.iter().zip(&left).filter(|x| !is_out(x.1)).map(|x| nothing(x.0)).collect();
        if !bad.is_empty() {
            return Err(bad);
        }
        Ok((self, whole))
    }
}

/// The corners that hang together with those `held` over sharp edges that no line crosses or comes to. `on`: what is on a line.
fn hanging(c: &Cutting<'_>, held: &HashSet<u32>, on: &HashSet<u32>) -> HashSet<u32> {
    let s = c.s;
    let up = |i: u32| s.unit(s.unit_of_tri(i)).map(|u| u.out);
    let mut out: HashSet<u32> = held.difference(on).copied().collect();
    let mut todo: Vec<u32> = out.iter().copied().collect();
    while let Some(v) = todo.pop() {
        for w in s.at[v as usize].iter().flat_map(|i| s.v.m.tris[*i as usize].v) {
            let [a, b] = key([v, w]);
            if w == v || out.contains(&w) || on.contains(&w) || c.sides.contains_key(&(a, b)) {
                continue;
            }
            // One beside a triangle without area may be sharp.
            let sharp = match s.users([a, b]) {
                [i, j] => up(*i).zip(up(*j)).is_none_or(|(p, q)| dot(&p, &q) < cos_crease()),
                _ => true,
            };
            if sharp {
                out.insert(w);
                todo.push(w);
            }
        }
    }
    out
}

/// The triangles of `m` that stay, and then the new ones. `made`: which of these are of which unit; `out`: units taken out whole.
fn put_together(m: &HullMesh, s: &Surface<'_>, c: Cutting<'_>, made: &BTreeMap<u32, Range<usize>>, out: &HashSet<u32>) -> HullMesh {
    let Cutting { made: new, gone, sides, .. } = c;
    let mut mesh = HullMesh { pos: new.pos, tris: Vec::with_capacity(m.tris.len() + new.tris.len()) };
    let mut now: Vec<Option<u32>> = Vec::with_capacity(m.tris.len());
    for (t, gone) in m.tris.iter().zip(&gone) {
        now.push((!gone).then_some(mesh.tris.len() as u32));
        if !gone {
            mesh.tris.push(t.clone());
        }
    }
    for t in &mut mesh.tris {
        t.quad_of = t.quad_of.and_then(|q| now.get(q as usize).copied().flatten());
    }
    let base = mesh.tris.len() as u32;
    mesh.tris.extend(new.tris.into_iter().map(|t| MeshTri { quad_of: t.quad_of.map(|q| base + q), ..t }));
    // A bent face was cut by its triangles: what is left of it is one face again.
    let mut bent: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let by_tri = |u: &u32| (*u as usize).checked_sub(s.faces.all.len()).map(|i| s.faces.of_tri[i]);
    for u in made.keys().chain(out) {
        if let Some(f) = by_tri(u) {
            bent.entry(f).or_insert_with(|| s.faces.all[f as usize].tris.iter().filter_map(|i| now[*i as usize]).collect());
        }
    }
    for (u, own) in made {
        if let Some(l) = by_tri(u).and_then(|f| bent.get_mut(&f)) {
            l.extend(own.clone().map(|i| base + i as u32));
        }
    }
    for piece in bent.values().flat_map(|l| pieces_of(&mesh, l)).collect::<Vec<_>>() {
        let group = new_group();
        piece.iter().for_each(|i| mesh.tris[*i as usize].group = group);
    }
    let points: Vec<([u32; 2], u32)> = sides.iter().flat_map(|((a, b), l)| l.iter().map(|g| ([*a, *b], *g))).collect();
    split_sides(&mut mesh, &points);
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::kernel::{closest_on_tri, faces_from_corners, to_mesh, Corner, Poly};
    use crate::vec3::{cross, distance, length};

    /// Places in a sheet.
    type Flat = Vec<[f64; 2]>;

    /// Where the faces of a sheet join along x.
    const COLUMNS: [[f64; 2]; 3] = [[0.0, 1.0], [1.0, 4.0], [4.0, 8.0]];

    /// A sheet of 8 by 4 ft in the plane z = 0, seen from above: two faces in each column, which meet at y = 2, but for the last one,
    /// which has `last` above that, one face whose picture breaks off between them.
    fn sheet(last: &[Flat]) -> HullMesh {
        let flat = |[a, b]: [f64; 2], y: f64| vec![[a, y], [b, y], [b, y + 2.0], [a, y + 2.0]];
        let mut faces: Vec<Flat> = COLUMNS.iter().map(|c| flat(*c, 0.0)).chain(COLUMNS[..2].iter().map(|c| flat(*c, 2.0))).collect();
        let first = faces.len() as u32;
        faces.extend_from_slice(last);
        let corner = |[x, y]: &[f64; 2], i: usize| Corner { pos: [*x, *y, 0.0], uv: [x / 8.0 + 0.5 * i as f64, y / 8.0], normal: [0.0, 0.0, 1.0], extra: vec![0] };
        let polys: Vec<Poly> = faces.iter().enumerate().map(|(i, l)| Poly { corners: l.iter().map(|p| corner(p, i)).collect(), attr: vec![0] }).collect();
        let mut m = to_mesh(&faces_from_corners(&polys, "test").unwrap());
        m.tris.iter_mut().filter(|t| t.face >= first).for_each(|t| t.group = first);
        m
    }

    fn tri_at(m: &HullMesh, p: &Vec3) -> u32 {
        let off = |i: &u32| distance(p, &closest_on_tri(p, &m.tris[*i as usize].v.map(|g| m.pos[g as usize])));
        (0..m.tris.len() as u32).min_by(|i, j| off(i).total_cmp(&off(j))).unwrap()
    }

    /// The edge of a sheet at y = 2 that has x on it, and how far along that is.
    fn on_seam(m: &HullMesh, x: f64) -> ([u32; 2], f64) {
        let [a, b] = *COLUMNS.iter().find(|c| x < c[1]).unwrap();
        ([a, b].map(|x| m.pos.iter().position(|p| *p == [x, 2.0, 0.0]).unwrap() as u32), (x - a) / (b - a))
    }

    /// A line straight from place to place, with what is taken out on its left.
    fn line(m: &HullMesh, l: &[[f64; 2]]) -> ReadyLine {
        let place = |[x, y]: &[f64; 2]| {
            let at = [*x, *y, 0.0];
            let (e, share) = on_seam(m, *x);
            Ready { at, on: if *y == 2.0 { ReadyOn::Edge(e, share) } else { ReadyOn::Tri(tri_at(m, &at)) }, pull: 1e-8, named: true }
        };
        let over = l.windows(2).map(|w| tri_at(m, &[(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0, 0.0])).collect();
        ReadyLine { places: l.iter().map(place).collect(), over, left: true }
    }

    /// Round a stretch of y = 2, `high` ft off it.
    fn round(lo: f64, hi: f64, high: f64) -> Flat {
        vec![[hi, 2.0], [hi, 2.0 + high], [lo, 2.0 + high], [lo, 2.0], [lo, 2.0 - high], [hi, 2.0 - high], [hi, 2.0]]
    }

    fn cut(m: &HullMesh, lines: &[Flat], inside: &[f64]) -> Result<TakenOut, Vec<Halt>> {
        let lines: Vec<ReadyLine> = lines.iter().map(|l| line(m, l)).collect();
        take_out(m, &lines, &[], &inside.iter().map(|x| on_seam(m, *x)).collect::<Vec<_>>(), "test")
    }

    #[test]
    fn what_two_lines_enclose_is_taken_out() {
        let m = sheet(&[vec![[4.0, 2.0], [8.0, 2.0], [8.0, 4.0], [4.0, 4.0]]]);
        let t = cut(&m, &[round(4.4, 4.7, 0.2), round(6.0, 6.8, 0.25)], &[4.5, 6.4]).unwrap();
        let area = |t: &MeshTri, pos: &[Vec3]| {
            let [a, b, c] = t.v.map(|g| pos[g as usize]);
            length(&cross(&sub(&b, &a), &sub(&c, &a))) / 2.0
        };
        assert!((t.mesh.tris.iter().map(|x| area(x, &t.mesh.pos)).sum::<f64>() - 32.0 + 0.12 + 0.4).abs() < 1e-6);
        assert!(t.lines.iter().all(|l| l.len() == 7 && l[0] == l[6]) && t.named == t.lines);
    }

    #[test]
    fn a_refusal_names_the_place_of_the_trouble() {
        let whole = || vec![vec![[4.0, 2.0], [8.0, 2.0], [8.0, 4.0], [4.0, 4.0]]];
        // A notch from the far side down to `tip`.
        let notched = |tip: f64| vec![vec![[4.0, 2.0], [8.0, 2.0], [8.0, 4.0], [6.625, 4.0], [6.5, tip], [6.375, 4.0], [4.0, 4.0]]];
        // Every time a loop that is in order comes first, in the same face.
        let first = || round(4.4, 4.7, 0.2);
        // Each with words of its refusal, and the place, or a stretch, where it is.
        let mut cases: Vec<(&str, HullMesh, Vec<Flat>, Vec<f64>, [Vec3; 2])> = vec![];

        // Over the notch from one of its sides to the other.
        let aside = 0.125 * 0.25 / 1.75;
        let over = vec![[6.8, 2.0], [6.8, 2.5], [6.5 + aside, 2.5], [6.5 - aside, 2.5], [6.0, 2.5], [6.0, 2.0], [6.0, 1.75], [6.8, 1.75], [6.8, 2.0]];
        cases.push(("cross its outline", sheet(&notched(2.25)), vec![first(), over], vec![4.5, 6.4], [[6.5, 2.5, 0.0]; 2]));
        cases.push(("cross or touch itself", sheet(&notched(2.25)), vec![first(), round(6.0, 6.8, 0.5)], vec![4.5, 6.4], [[6.5, 2.5, 0.0]; 2]));
        // Nearer to the notch than a face can be cut.
        cases.push(("cross or touch itself", sheet(&notched(2.25 + 5e-7)), vec![first(), round(6.0, 6.8, 0.25)], vec![4.5, 6.4], [[6.5, 2.25, 0.0]; 2]));

        // A picture that breaks off at two corners beside the line: led over the one, it comes by the other. And at one beside the first
        // loop, which does no harm.
        let (o, p, q) = ([4.55, 2.205], [6.4, 2.268], [6.5, 2.2595]);
        let broken = vec![
            vec![[4.5, 4.0], o, [4.6, 4.0]],
            vec![[6.4, 4.0], p, q, [6.6, 4.0]],
            vec![[4.0, 2.0], [8.0, 2.0], [8.0, 4.0], [6.6, 4.0], q, p, [6.4, 4.0], [4.6, 4.0], o, [4.5, 4.0], [4.0, 4.0]],
        ];
        cases.push(("picture of a face breaks off", sheet(&broken), vec![first(), round(5.5, 7.5, 0.25)], vec![4.5, 6.4], [[6.4, 2.268, 0.0]; 2]));

        // Places in a bow over a line, each only near it once it goes over the one before.
        let (mut bow, mut x, mut y) = (vec![], 3.5, 0.0);
        for _ in 0..75 {
            (x, y) = (0.96 * x, 0.96 * y + 0.0008);
            bow.push([4.2 + x, 2.5 + y]);
        }
        cases.push(("too close together", sheet(&whole()), vec![first(), vec![[4.2, 2.5], [7.7, 2.5]], bow], vec![4.5], [[4.2, 2.5, 0.0], [7.7, 2.5, 0.0]]));

        // A loop with a gap, and one that is open to the face below.
        let gap = round(6.0, 6.8, 0.25)[..3].to_vec();
        cases.push(("bounds nothing", sheet(&whole()), vec![first(), gap], vec![4.5, 6.4], [[6.8, 2.25, 0.0], [6.0, 2.25, 0.0]]));
        let half = round(6.0, 6.8, 0.25)[..4].to_vec();
        cases.push(("don't close", sheet(&whole()), vec![round(0.4, 0.7, 0.2), half], vec![0.5, 6.4], [[6.8, 2.0, 0.0], [6.0, 2.0, 0.0]]));

        let mut wrong = vec![];
        for (why, m, lines, inside, [a, b]) in cases {
            match cut(&m, &lines, &inside) {
                Ok(_) => wrong.push(format!("{why}: cut")),
                Err(l) if l.iter().all(|h| h.why.contains(why) && distance2_to_segment(&h.at, &a, &b) < 0.3 * 0.3) => {}
                Err(l) => wrong.push(format!("{why}: {l:?}")),
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        // Two troubles far from each other are told at once, at whatever step.
        let halves = [round(0.4, 0.7, 0.2)[..4].to_vec(), round(6.0, 6.8, 0.25)[..4].to_vec()];
        let through = [vec![[0.4, 2.0], [0.4, 2.2], [0.6, 2.2], [0.6, 2.0]], vec![[0.5, 2.0], [0.5, 2.2], [0.7, 2.2], [0.7, 2.0]], round(5.0, 5.6, 0.2), round(5.6, 6.2, 0.2)];
        for (lines, inside, at) in [(&halves[..], vec![0.5, 6.4], [0.55, 6.4]), (&through[..], vec![0.45, 5.3, 5.9], [0.55, 5.6])] {
            let l = cut(&sheet(&whole()), lines, &inside).err().unwrap();
            assert!(at.iter().all(|x| l.iter().any(|h| (h.at[0] - x).abs() < 0.5 && (h.at[1] - 2.0).abs() < 0.3)), "{l:?}");
        }
    }
}
