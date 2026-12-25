// SPDX-License-Identifier: MIT
//! Loops cut round a ring of four-sided faces (build/hull/loop-cut.ts), and the ring's walk, which the face loop of the
//! selection takes too.

use crate::build::hull::arrange::ekey;
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{edge_uses, faces_from_corners, lerp_corner, mesh_faces, snap_text, to_mesh, Corner, EdgeUses, HullMesh, MeshTri, Poly, Tri, NEW_FACE, NO_GROUP};
use crate::build::hull::push_pull::{center, tri_of};
use crate::build::hull::quads::{quad_faces, quad_of, quad_pairs, BadEdges, Quad};
use crate::build::hull::recut::{cut_again, hidden_lines, loops_in, split_sides, NewOutline, OldFace};
use crate::build::hull::select::{check_edge_ref, resolve_edge, EdgeRef};
use crate::build::hull::slice::{json_text, thin3};
use crate::build::hull::surface_walk::flat_face;
use crate::build::hull::thin::first_noted;
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangles};
use crate::format::errors::SohError;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::FromValue;
use crate::model::names::{by_fields, check_options};
use crate::planned::Makers;
use crate::vec3::{cross, dot, length, lerp_weighted, mid, newell, sub, Vec3};
use crate::wire::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The most loops one loop cut may make.
pub const MAX_LOOP_CUTS: u32 = 64;

/// How many loops a loop cut makes, or where one goes.
#[derive(Clone, Default)]
pub struct LoopCutOptions {
    pub count: Option<f64>,
    pub at: Option<f64>,
}

/// What loopCutAs did, for the edit's notes.
#[derive(Clone)]
pub struct LoopCut {
    pub faces: Arc<Mesh>,
    /// Loops cut.
    pub rings: f64,
    /// Quads crossed.
    pub quads: f64,
    /// Whether the ring closed on itself. Else it runs from an open edge, or the first of `ends`, to another.
    pub closed: bool,
    /// The sides where it ended at a face it can't cross: the middle of each, and what the face is.
    pub ends: Vec<(Vec3, String)>,
}

impl LoopCut {
    /// How the ring runs, for the edit's note.
    pub fn way(&self) -> String {
        match &self.ends[..] {
            _ if self.closed => "round a closed ring".into(),
            [] => "from one open edge to another".into(),
            [(at, face)] => format!("from an open edge to {}, where the ring ends at {face}", point_text(at)),
            [(a, one), (b, other), ..] => format!("from {}, where the ring ends at {one}, to {}, where it ends at {other}", point_text(a), point_text(b)),
        }
    }
}

/// One quad the ring crosses: entered across edge (s, t) and left across (s2, t2), s2 beside s and t2 beside t.
#[derive(Clone)]
pub struct RingStep {
    pub quad: Quad,
    pub s: u32,
    pub t: u32,
    pub s2: u32,
    pub t2: u32,
}

#[derive(Clone, Default)]
pub struct QuadRingOpts {
    pub stop: Option<bool>,
}

#[derive(Clone)]
pub struct QuadRingResult {
    pub tris: Vec<u32>,
    pub closed: bool,
    pub steps: Vec<RingStep>,
    /// Where it ended at a face that isn't four-sided: the side it came to, its points in the order of the steps' s and t, and
    /// the triangle there. Left empty with `stop`.
    pub ends: Vec<RingEnd>,
}

#[derive(Clone, Copy)]
pub struct RingEnd {
    pub side: [u32; 2],
    pub tri: u32,
}

#[derive(Clone)]
pub struct LoopCutFacesResult {
    pub faces: Arc<Mesh>,
    pub rings: f64,
}

/// The fractions along each crossed edge, from its kept end, at which the loops go; the options checked.
pub fn loop_fractions(o: &LoopCutOptions, what: &str) -> Result<Vec<f64>, SohError> {
    let shown = |x: f64| json_text(Some(&Value::Num(x)));
    if let Some(at) = o.at {
        if o.count.is_some() {
            return Err(SohError::new(format!("{what}: give count or at, not both")));
        }
        if !(at > 0.0 && at < 1.0) {
            return Err(SohError::new(format!("{what}: at must be a number between 0 and 1 (the fraction of each crossed edge), got {}", shown(at))));
        }
        return Ok(vec![at]);
    }
    let n = o.count.unwrap_or(1.0);
    if !(n.fract() == 0.0 && n >= 1.0 && n <= f64::from(MAX_LOOP_CUTS)) {
        return Err(SohError::new(format!("{what}: count must be a whole number from 1 to {MAX_LOOP_CUTS}, got {}", shown(n))));
    }
    Ok((0..n as u32).map(|k| f64::from(k + 1) / (n + 1.0)).collect())
}

/// The options as a caller gives them; `what` begins the refusal.
fn read_options(opts: &Value, what: &str) -> Result<LoopCutOptions, SohError> {
    check_options(Some(opts), &["count", "at"], "the options", what, &[], None)?;
    let opts = by_fields(opts);
    if let Cow::Owned(_) = opts {
        // An empty typed array: what the original reads as its `at` is the array's own method of that name.
        return Err(SohError::new(format!("{what}: at must be a number between 0 and 1 (the fraction of each crossed edge), got undefined")));
    }
    let opts = &*opts;
    let given = |k: &str| if let Value::Obj(o) = opts { o.get(k).filter(|v| !matches!(v, Value::Null | Value::Undef)) } else { None };
    let (count, at) = (given("count"), given("at"));
    let not_a_number = |v: Option<&Value>| v.is_some_and(|v| !matches!(v, Value::Num(_)));
    if count.is_none() && not_a_number(at) {
        return Err(SohError::new(format!("{what}: at must be a number between 0 and 1 (the fraction of each crossed edge), got {}", json_text(at))));
    }
    if at.is_none() && not_a_number(count) {
        return Err(SohError::new(format!("{what}: count must be a whole number from 1 to {MAX_LOOP_CUTS}, got {}", json_text(count))));
    }
    // With both given the numbers don't matter: that is refused as such.
    let number = |v: Option<&Value>| v.map(|v| if let Value::Num(x) = v { *x } else { f64::NAN });
    let o = LoopCutOptions { count: number(count), at: number(at) };
    loop_fractions(&o, what)?;
    Ok(o)
}

/// Checks a loop cut's edge and options when the edit is made, before anything runs.
pub fn check_loop_cut_args(edge: &Value, opts: &Value, what: &str) -> Result<(), SohError> {
    check_edge_ref(edge, what)?;
    read_options(opts, what).map(drop)
}

/// `place` begins the refusal: "can't cut a loop round part 5".
impl FromValue for LoopCutOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        read_options(v, place)
    }
}

/// The walk round a ring from its start edge.
struct Walk<'a> {
    m: &'a HullMesh,
    pairs: &'a HashMap<u32, u32>,
    uses: &'a EdgeUses,
    what: &'a str,
    stop: bool,
    start: [u32; 2],
    /// The quads crossed, by their lower triangle.
    visited: HashSet<u32>,
    ends: Vec<RingEnd>,
}

impl Walk<'_> {
    fn refuse<T>(&self, text: String) -> Result<T, SohError> {
        Err(SohError::new(format!("{}: {text}", self.what)))
    }

    fn at(&self, v: u32) -> String {
        point_text(&self.m.pos[v as usize])
    }

    /// What the face of triangle `ti` is, which the ring can't cross.
    fn no_quad(&self, ti: u32) -> String {
        if self.m.tris[ti as usize].group == NO_GROUP {
            return "a triangle".into();
        }
        match loops_in(self.m, self.uses, &face_at(self.m, ti)).as_deref() {
            Some([l]) if l.len() == 3 => "a triangle".into(),
            Some([l]) if l.len() == 4 => "a face with four points that a loop can't cross evenly".into(),
            Some([l]) => format!("a face with {} points on its outline", l.len()),
            Some([_, _, ..]) => "a face with a hole or an edge inside it".into(),
            _ => "a face that isn't four-sided".into(),
        }
    }

    /// The quad triangle `ti` is half of, come to over `side`. None where it is of no quad: the ring ends at that side, as
    /// modeling tools end one at a triangle and at a face with more sides (the Blender manual, "Loop Cut").
    fn quad(&mut self, ti: u32, side: [u32; 2]) -> Option<Quad> {
        let quad = self.pairs.get(&ti).and_then(|j| quad_of(self.m, ti, *j));
        if quad.is_none() && !self.stop {
            self.ends.push(RingEnd { side, tri: ti });
        }
        quad
    }

    /// The quads crossed from triangle `first`'s, entered across the start edge, until the ring meets an open edge or a face that is no quad, or comes back to it; and whether it did.
    fn go(&mut self, first: u32) -> Result<(Vec<RingStep>, bool), SohError> {
        let [s0, t0] = self.start;
        let [mut s, mut t] = self.start;
        let mut steps = vec![];
        let mut next = self.quad(first, self.start);
        while let Some(q) = next {
            if !self.visited.insert(q.tris[0]) {
                if self.stop {
                    break;
                }
                let middle = center(&q.v.map(|v| self.m.pos[v as usize]));
                return self.refuse(format!("the ring runs through the four-sided face at {} twice; select an edge on a ring that doesn't cross itself", point_text(&middle)));
            }
            let place = |x: u32| q.v.iter().position(|v| *v == x).unwrap_or(0);
            let (is, it) = (place(s), place(t));
            // s and t are neighbors round the quad; s2 is s's other neighbor, t2 t's.
            let forward = (it + 4 - is) % 4 == 1;
            let s2 = q.v[if forward { (is + 3) % 4 } else { (is + 1) % 4 }];
            let t2 = q.v[if forward { (it + 1) % 4 } else { (it + 3) % 4 }];
            let tris = q.tris;
            steps.push(RingStep { quad: q, s, t, s2, t2 });
            if ekey(s2, t2) == ekey(s0, t0) {
                if s2 == s0 {
                    return Ok((steps, true));
                }
                if self.stop {
                    break;
                }
                return self.refuse(format!("the ring through the edge at {} comes back turned over, so its loops can't run parallel; select another edge", self.at(s0)));
            }
            let on: Vec<u32> = self.uses.get(&ekey(s2, t2)).into_iter().flatten().copied().filter(|ti| !tris.contains(ti)).collect();
            if on.is_empty() || (self.stop && on.len() > 1) {
                break;
            }
            // Ending there would leave the other faces on that edge without the loops' points.
            if on.len() > 1 {
                let middle = point_text(&mid(&self.m.pos[s2 as usize], &self.m.pos[t2 as usize]));
                return self.refuse(format!("the ring comes to the edge at {middle}, which is on {} faces, so it can't go on there; delete the extra face there first, or select an edge of another ring", on.len() + 1));
            }
            next = self.quad(on[0], [s2, t2]);
            (s, t) = (s2, t2);
        }
        Ok((steps, false))
    }
}

/// The ring of four-sided faces through `edge` (welded corner ids of an edge of `m`), walked across each quad's opposite edge, over the quads `pairs` (quad_faces of `m`) names: from the edge's first face on until the ring closes on itself, meets an open edge or comes to a face that isn't four-sided, and then, if it didn't close, from its second face the other way. Gives the triangles crossed (both halves of each quad, in ring order), whether the ring closed, each step, every step turned to run the same way, and the sides where it ended at a face (`ends`). Refused, with `what` first ("can't walk the ring" when left out), where the edge is the diagonal across a quad, it is on three faces or more, there is no four-sided face on either side of it, the ring comes to an edge on three faces or more, runs through a quad twice, or comes back turned over. `uses` is the mesh's edges, computed when not given. With `opts.stop` (selection's face loop, Blender's rule) the walk refuses none of the last four (it is empty where there is no quad): it ends there, keeping what it has crossed, and at an edge on three faces or more.
pub fn quad_ring(m: &HullMesh, edge: [u32; 2], pairs: &HashMap<u32, u32>, what: Option<&str>, uses: Option<&EdgeUses>, opts: &QuadRingOpts) -> Result<QuadRingResult, SohError> {
    let made;
    let uses = match uses {
        Some(u) => u,
        None => {
            made = edge_uses(m);
            &made
        }
    };
    let stop = opts.stop == Some(true);
    let mut w = Walk { m, pairs, uses, what: what.unwrap_or("can't walk the ring"), stop, start: edge, visited: HashSet::new(), ends: vec![] };
    let users: &[u32] = uses.get(&ekey(edge[0], edge[1])).map_or(&[], |l| l);
    let from_to = || format!("the edge from {} to {}", w.at(edge[0]), w.at(edge[1]));
    if users.len() > 2 {
        return w.refuse(format!("{} is on {} faces, so no single ring of faces runs through it; select an edge on two faces", from_to(), users.len()));
    }
    if users.len() == 2 && pairs.get(&users[0]) == Some(&users[1]) {
        return w.refuse(format!("{} runs corner to corner across a four-sided face; select one of its sides", from_to()));
    }
    let Some(&first) = users.first() else { return Ok(QuadRingResult { tris: vec![], closed: false, steps: vec![], ends: vec![] }) };
    let (mut steps, closed) = w.go(first)?;
    if !closed && users.len() == 2 {
        // From the far open edge back to the start edge, then on to the near one: each step turned to run the same way.
        let mut all: Vec<RingStep> = w.go(users[1])?.0.into_iter().rev().map(|x| RingStep { quad: x.quad, s: x.s2, t: x.t2, s2: x.s, t2: x.t }).collect();
        all.append(&mut steps);
        steps = all;
    }
    if let (true, Some(end)) = (steps.is_empty(), w.ends.first()) {
        let [s, t] = end.side.map(|v| m.pos[v as usize]);
        return w.refuse(format!("there is no four-sided face to cut at {}: the edge is a side of {}; select an edge of a four-sided face", point_text(&mid(&s, &t)), w.no_quad(end.tri)));
    }
    Ok(QuadRingResult { tris: steps.iter().flat_map(|x| x.quad.tris).collect(), closed, steps, ends: w.ends })
}

/// The triangles of the face triangle `ti` is of: its group's, or itself.
fn face_at(m: &HullMesh, ti: u32) -> Vec<u32> {
    match m.tris[ti as usize].group {
        NO_GROUP => vec![ti],
        g => (0..m.tris.len() as u32).filter(|i| m.tris[*i as usize].group == g).collect(),
    }
}

/// The face of triangles `tris` cut again with new points on its sides, still one face: each side with its points in order
/// from its first end. A flat face is cut over its new outline. One that isn't, or can't be cut so, keeps its cut, and its
/// triangles on those sides are split at the points.
fn with_points(m: &HullMesh, uses: &EdgeUses, tris: &[u32], sides: &[([u32; 2], Vec<Vec3>)], what: &str) -> Result<Arc<Mesh>, SohError> {
    let mut pos = m.pos.clone();
    let mut on: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    let mut points: Vec<([u32; 2], u32)> = vec![];
    for ([s, t], new) in sides {
        let ids: Vec<u32> = (0..new.len()).map(|k| (pos.len() + k) as u32).collect();
        pos.extend(new);
        points.extend(ids.iter().map(|g| ([*s, *t], *g)));
        on.insert((*t, *s), ids.iter().rev().copied().collect());
        on.insert((*s, *t), ids);
    }
    let again = || -> Option<Vec<MeshTri>> {
        if !flat_face(m, uses, tris) {
            return None;
        }
        let loops: Vec<Vec<u32>> = loops_in(m, uses, tris)?.iter().map(|l| {
            (0..l.len()).flat_map(|k| std::iter::once(l[k]).chain(on.get(&(l[k], l[(k + 1) % l.len()])).into_iter().flatten().copied())).collect()
        }).collect();
        let lines = hidden_lines(m, tris);
        let cut = cut_again(&OldFace { m, tris }, &NewOutline { loops: &loops, lines: &lines, pos: &pos }, what).ok()?;
        cut.border.is_empty().then_some(cut.tris)
    };
    // No two triangles of it are a quad: with a point on a side it has a corner that doesn't turn.
    let loose = |t: MeshTri| MeshTri { quad_of: None, face: NEW_FACE, ..t };
    let mut out = HullMesh { pos: vec![], tris: vec![] };
    if let Some(cut) = again() {
        out.tris = cut.into_iter().map(loose).collect();
        out.pos = pos;
    } else {
        out.tris = tris.iter().map(|i| loose(m.tris[*i as usize].clone())).collect();
        out.pos = pos;
        split_sides(&mut out, &points);
    }
    mesh_faces(&out, None, Some(what))
}

/// The faces of a mesh with four corners and nothing else on their outline that are cut in more than two triangles, over points
/// inside them: each one's triangles, and its corners as stored. Only flat ones whose corners all turn out and whose picture
/// goes on evenly, so that two triangles show the same.
fn fours_in(m: &HullMesh, uses: &EdgeUses) -> Vec<(Vec<u32>, Vec<u32>)> {
    let mut faces: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    m.tris.iter().enumerate().filter(|(_, t)| t.group != NO_GROUP).for_each(|(i, t)| faces.entry(t.group).or_default().push(i as u32));
    faces.into_values().filter(|tris| tris.len() > 2).filter_map(|tris| {
        let mut loops = loops_in(m, uses, &tris)?;
        let outline = loops.pop().filter(|l| loops.is_empty() && l.len() == 4)?;
        let ps: Vec<Vec3> = outline.iter().map(|g| m.pos[*g as usize]).collect();
        let near: Vec<Vec3> = ps.iter().map(|p| sub(p, &ps[0])).collect();
        let n = newell(&near);
        let turns = (0..4).all(|k| {
            let (e, f) = (sub(&ps[(k + 1) % 4], &ps[k]), sub(&ps[(k + 2) % 4], &ps[(k + 1) % 4]));
            dot(&cross(&e, &f), &n) > 1e-3 * length(&e) * length(&f) * length(&n)
        });
        (turns && flat_face(m, uses, &tris) && hidden_lines(m, &tris).is_empty()).then_some((tris, outline))
    }).collect()
}

/// `faces` with these of its faces (fours_in) cut in two triangles each, and all others as they were.
fn as_quads(faces: &Arc<Mesh>, m: &HullMesh, fours: &[&(Vec<u32>, Vec<u32>)], what: &str) -> Result<Arc<Mesh>, SohError> {
    let mut out = m.clone();
    let mut gone = vec![false; m.tris.len()];
    for (tris, outline) in fours {
        // One that can't be cut again stays as it is: it may be nowhere near the ring, and where it isn't, the ring ends there.
        let Ok(cut) = cut_again(&OldFace { m, tris }, &NewOutline { loops: std::slice::from_ref(outline), lines: &[], pos: &m.pos }, what) else { continue };
        // Each new triangle takes the place of an old one, so the faces keep their order.
        for (k, i) in tris.iter().enumerate() {
            match cut.tris.get(k) {
                Some(t) => out.tris[*i as usize] = MeshTri { quad_of: t.quad_of.map(|q| tris[q as usize]), ..t.clone() },
                None => gone[*i as usize] = true,
            }
        }
    }
    let mut kept = 0;
    let place: Vec<u32> = gone.iter().map(|g| {
        kept += u32::from(!g);
        kept - u32::from(!g)
    }).collect();
    let mut i = 0;
    out.tris.retain_mut(|t| {
        t.quad_of = t.quad_of.map(|q| place[q as usize]);
        i += 1;
        !gone[i - 1]
    });
    mesh_faces(&out, Some(faces), Some(what))
}

/// A mesh ready for the cut, and the ring through it.
struct Ringed {
    faces: Arc<Mesh>,
    m: HullMesh,
    uses: EdgeUses,
    ring: QuadRingResult,
}

fn ring_through(faces: &Arc<Mesh>, edge: &EdgeRef, what: &str, name: &str) -> Result<Ringed, SohError> {
    let m = to_mesh(faces);
    let uses = edge_uses(&m);
    // Four-sided faces alone: a ring never goes by how a larger face is cut inside.
    let pairs = quad_faces(&m, &quad_pairs(&m));
    let start = resolve_edge(&m, edge, what, Some(&pairs))?;
    let ring = quad_ring(&m, start, &pairs.iter().map(|(a, b)| (*a, *b)).collect(), Some(what), Some(&uses), &QuadRingOpts::default())?;
    // The faces the ring crosses and those it ends at are changed; the others are copied as they are.
    BadEdges::of(&m, &uses).check(ring.tris.iter().copied().chain(ring.ends.iter().map(|e| e.tri)), name, what)?;
    Ok(Ringed { faces: faces.clone(), m, uses, ring })
}

/// The ring through `edge`, for which a four-sided face is one however it is cut. Those the ring crosses are cut in two
/// triangles in the mesh given back; the others are left as they were.
fn ring_of(faces: &Arc<Mesh>, edge: &EdgeRef, what: &str, name: &str) -> Result<Ringed, SohError> {
    let m = to_mesh(faces);
    let fours = fours_in(&m, &edge_uses(&m));
    if fours.is_empty() {
        return ring_through(faces, edge, what, name);
    }
    let all = ring_through(&as_quads(faces, &m, &fours.iter().collect::<Vec<_>>(), what)?, edge, what, name)?;
    // Which of them it crosses, by the places of their corners: the two meshes number their points each their own way.
    let places = |m: &HullMesh, v: &[u32]| {
        let mut l: Vec<[u64; 3]> = v.iter().map(|g| m.pos[*g as usize].map(|x| (x + 0.0).to_bits())).collect();
        l.sort_unstable();
        l
    };
    let crossed: HashSet<Vec<[u64; 3]>> = all.ring.steps.iter().map(|s| places(&all.m, &s.quad.v)).collect();
    let needed: Vec<_> = fours.iter().filter(|f| crossed.contains(&places(&m, &f.1))).collect();
    if needed.len() == fours.len() {
        return Ok(all);
    }
    ring_through(&as_quads(faces, &m, &needed, what)?, edge, what, name)
}

/// Cuts `faces` (one part's welded mesh) along the ring of quads through `edge`, as loop_cut_faces does, with `what` beginning each refusal and `name` naming the faces in it ("part 5", "the mesh"). `others` is how many triangles the rest of the design holds (0 when left out), so the result is counted against the design's total before anything is built.
pub fn loop_cut_as(faces: &Arc<Mesh>, edge: &EdgeRef, opts: Option<&LoopCutOptions>, what: &str, name: &str, others: Option<f64>) -> Result<LoopCut, SohError> {
    let fracs = loop_fractions(opts.unwrap_or(&LoopCutOptions::default()), what)?;
    let source = faces;
    let Ringed { faces, m, uses, ring } = &ring_of(faces, edge, what, name)?;
    let steps = &ring.steps;

    // Budget, from the counts, before any face is built: each crossed quad's up to two triangles become up to
    // 2 (loops + 1), and a face the ring ends at gets one more for each loop.
    let others = others.unwrap_or(0.0);
    let total = others + m.tris.len() as f64 + (steps.len() * 2 + ring.ends.len()) as f64 * fracs.len() as f64;
    if total > max_shape_triangles() {
        let whose = if others != 0.0 { "the design" } else { "the faces" };
        return Err(over_budget(what, &format!("the loop cut could leave {whose} with {}", triangles(total)), None, None));
    }

    // Each crossed edge's new points, once, from its kept end: the same doubles in both quads that share the edge.
    let mut cut_points: HashMap<(u32, u32), Vec<Vec3>> = HashMap::new();
    let mut points_on = |s: u32, t: u32| cut_points.entry(ekey(s, t)).or_insert_with(|| fracs.iter().map(|f| lerp_weighted(&m.pos[s as usize], &m.pos[t as usize], *f)).collect()).clone();
    // What each crossed quad became, and the quad each of its triangles is of.
    let mut built: Vec<Arc<Mesh>> = vec![];
    let mut cut_of: Vec<Option<usize>> = vec![None; m.tris.len()];
    // The triangles left thin, each with its refusal: judged at the end, by the flat face each lies in.
    let mut thin: Vec<(Tri, SohError)> = vec![];
    for st in steps {
        let q = &st.quad;
        let corner = |v: u32| &q.c[q.v.iter().position(|x| *x == v).unwrap_or(0)];
        // The corners across the strips from the s side to the t side, on the side entered and on the one left.
        let mut row = |s: u32, t: u32| {
            let at = points_on(s, t);
            let (cs, ct) = (corner(s), corner(t));
            let mut row = vec![cs.clone()];
            row.extend(fracs.iter().zip(at).map(|(f, pos)| Corner { pos, ..lerp_corner(cs, ct, *f) }));
            row.push(ct.clone());
            row
        };
        let (a, b) = (row(st.s, st.t), row(st.s2, st.t2));
        // The quad is stored clockwise seen from outside; a Poly runs counterclockwise. If s -> t runs the stored way,
        // each strip is in stored order and is reversed; otherwise it already runs counterclockwise.
        let forward = q.v[(q.v.iter().position(|x| *x == st.s).unwrap_or(0) + 1) % 4] == st.t;
        let attr = &m.tris[q.tris[0] as usize].attr;
        let polys: Vec<Poly> = (0..=fracs.len()).map(|k| {
            let mut corners = vec![a[k].clone(), a[k + 1].clone(), b[k + 1].clone(), b[k].clone()];
            if forward {
                corners.reverse();
            }
            Poly { corners, attr: attr.clone() }
        }).collect();
        let made = faces_from_corners(&polys, what)?;
        // A loop that leaves a face thinner than the sliver line, where the quad wasn't, is refused where that is at fault.
        if !q.tris.iter().any(|ti| thin3(&tri_of(&m.pos, m.tris[*ti as usize].v))) {
            for t in made.shape.pos.view().tris().map(|t| t.map(|p| *p)).filter(thin3) {
                thin.push((t, SohError::new(format!("{what}: a loop would leave a face under {} wide at {}; cut nearer the middle of the edge, or make fewer loops", snap_text(), point_text(&center(&t))))));
            }
        }
        for ti in q.tris {
            cut_of[ti as usize] = Some(built.len());
        }
        built.push(made);
    }
    // The faces the ring ends at get the loops' points on the sides it came to, or a T-junction would be left there. A ring
    // may end at one face twice.
    let mut last: Vec<(Vec<u32>, Vec<([u32; 2], Vec<Vec3>)>)> = vec![];
    for end in &ring.ends {
        let [s, t] = end.side;
        let side = (end.side, points_on(s, t));
        match last.iter_mut().find(|(tris, _)| tris.contains(&end.tri)) {
            Some((_, sides)) => sides.push(side),
            None => last.push((face_at(m, end.tri), vec![side])),
        }
    }
    for (tris, sides) in &last {
        let made = with_points(m, uses, tris, sides, what)?;
        if !tris.iter().any(|ti| thin3(&tri_of(&m.pos, m.tris[*ti as usize].v))) {
            for t in made.shape.pos.view().tris().map(|t| t.map(|p| *p)).filter(thin3) {
                thin.push((t, SohError::new(format!("{what}: a loop would leave a face under {} wide at {}, where the ring ends; cut nearer the middle of the edge, or make fewer loops", snap_text(), point_text(&center(&t))))));
            }
        }
        for ti in tris {
            cut_of[*ti as usize] = Some(built.len());
        }
        built.push(made);
    }
    let words = Walk { m, pairs: &HashMap::new(), uses, what, stop: false, start: [0, 0], visited: HashSet::new(), ends: vec![] };
    let ends = ring.ends.iter().map(|e| (mid(&m.pos[e.side[0] as usize], &m.pos[e.side[1] as usize]), words.no_quad(e.tri))).collect();

    // The faces in order: an untouched face as it was; a touched one replaced, where its first triangle was, by the
    // faces its crossed quads became, and any of its triangles no quad holds as tri faces of their own.
    let mut out = MeshBuilder::new(total as usize - others as usize, faces.faces() as usize + steps.len() * fracs.len());
    let mut emitted = vec![false; built.len()];
    for f in 0..faces.faces() {
        // A face's triangles have the same numbers in the welded mesh as in the stored one.
        if faces.tris(f).all(|ti| cut_of[ti as usize].is_none()) {
            out.copy_face(faces, f);
            continue;
        }
        for ti in faces.tris(f) {
            if let Some(k) = cut_of[ti as usize] {
                if !std::mem::replace(&mut emitted[k], true) {
                    out.copy_faces(&built[k], 0..built[k].faces());
                }
                continue;
            }
            let t = &m.tris[ti as usize];
            let corners = [0, 2, 1].map(|k: usize| Corner { pos: m.pos[t.v[k] as usize], ..t.c[k].clone() }).to_vec();
            let own = faces_from_corners(&[Poly { corners, attr: t.attr.clone() }], what)?;
            out.copy_faces(&own, 0..own.faces());
        }
    }
    let out = out.finish(Some(source));
    if let Some(e) = first_noted(&out, thin) {
        return Err(e);
    }
    Ok(LoopCut { faces: out, rings: fracs.len() as f64, quads: steps.len() as f64, closed: ring.closed, ends })
}

/// `faces` (one part's welded mesh) with loops cut round the ring of quads through `edge` (EdgeRef: its two corners, or a point near it). (`what` is "can't cut a loop" when left out.) The ring closes on itself, or ends each way at an open edge or at a face that isn't four-sided; such a face gets the loops' points on that side and stays one face. `opts.count` evenly spaced loops (1 by default, at most MAX_LOOP_CUTS), or one loop at fraction `opts.at` of each crossed edge, measured from the side the walk keeps (the edge's `a` end; for { near }, the end of the picked edge nearer the point), so the loop runs parallel. Each crossed quad becomes count + 1 quads (flat when it was; two triangles each where bent), each a face of its own; a face with four corners is one quad however it is cut; faces the ring doesn't cross come back as they were.
pub fn loop_cut_faces(faces: &Arc<Mesh>, edge: &EdgeRef, opts: &LoopCutOptions, what: Option<&str>) -> Result<LoopCutFacesResult, SohError> {
    let r = loop_cut_as(faces, edge, Some(opts), what.unwrap_or("can't cut a loop"), "the mesh", None)?;
    Ok(LoopCutFacesResult { faces: r.faces, rings: r.rings })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::push_pull::tests::{finned_box, kept_up_to, AT_FIN};
    use crate::build::hull::recut::tests::mesh;

    /// A strip of three squares, 4 by 4 each, open at its ends. The middle one is cut in four triangles round its middle point;
    /// with `third`, the last square's outline has a point more, on its long side.
    fn strip(third: bool) -> Arc<Mesh> {
        let mut pos: Vec<Vec3> = (0..4).flat_map(|x| [[4.0 * f64::from(x), 0.0, 0.0], [4.0 * f64::from(x), 4.0, 0.0]]).collect();
        pos.extend([[6.0, 2.0, 0.0], [10.0, 4.0, 0.0]]);
        let last = if third { vec![[4, 5, 9], [4, 9, 6], [9, 7, 6]] } else { vec![[4, 5, 7], [4, 7, 6]] };
        let tris: Vec<[u32; 3]> = [[0, 1, 3], [0, 3, 2], [2, 3, 8], [3, 5, 8], [5, 4, 8], [4, 2, 8]].into_iter().chain(last).collect();
        let mut m = mesh(&pos, &tris, |_, p| [p[0] / 12.0, p[1] / 4.0]);
        m.tris.iter_mut().enumerate().for_each(|(i, t)| t.group = [0, 0, 1, 1, 1, 1, 2, 2, 2][i] + (1 << 31));
        mesh_faces(&m, None, None).unwrap()
    }

    fn cut(m: &Arc<Mesh>) -> Result<LoopCut, SohError> {
        loop_cut_as(m, &EdgeRef::Near { near: [0.0, 2.0, 0.0] }, None, "test", "the mesh", None)
    }

    #[test]
    fn a_four_sided_face_is_crossed_however_it_is_cut() {
        let r = cut(&strip(false)).unwrap();
        assert_eq!((r.quads, r.closed, r.faces.faces()), (3.0, false, 6));
        assert!((0..6).all(|f| r.faces.kind(f) == 2) && r.faces.groups.is_none());
    }

    #[test]
    fn a_ring_ends_at_a_larger_face_which_gets_the_point_and_stays_one() {
        let r = cut(&strip(true)).unwrap();
        assert_eq!((r.quads, r.closed), (2.0, false));
        assert_eq!(r.way(), format!("from an open edge to {}, where the ring ends at a face with 5 points on its outline", point_text(&[8.0, 2.0, 0.0])));
        // Four quads, and the larger face in four triangles over six points: one group, and no T-junction.
        assert_eq!((r.faces.faces(), (4..8).map(|f| r.faces.group_of(f)).collect::<Vec<_>>()), (8, vec![4; 4]));
        let m = to_mesh(&r.faces);
        let open = edge_uses(&m).iter().filter(|(_, u)| u.len() == 1).count();
        assert_eq!((m.pos.len(), open), (12, 10));
    }

    #[test]
    fn an_edge_with_no_four_sided_face_is_refused_by_place() {
        let e = loop_cut_as(&strip(true), &EdgeRef::Near { near: [12.0, 2.0, 0.0] }, None, "test", "the mesh", None).err().unwrap().message;
        assert!(e.contains("a face with 5 points on its outline") && e.contains(&point_text(&[12.0, 2.0, 0.0])), "{e}");
    }

    #[test]
    fn a_ring_far_from_a_fin_is_cut_and_one_that_comes_to_it_is_refused_by_place() {
        let m = finned_box(3);
        let at = |near: Vec3| loop_cut_as(&m, &EdgeRef::Near { near }, None, "test", "the mesh", None);
        // Round the last length.
        let r = at([10.0, 0.0, 4.0]).unwrap();
        assert_eq!((r.quads, r.closed, r.faces.faces()), (4.0, true, m.faces() + 4));
        assert!(kept_up_to(8.0, &m, &r.faces));
        // Over the first top to the fin's edge; from that edge; and along the box, over the fin's top.
        for (near, says) in [([2.0, 4.0, 4.0], "the ring comes to the edge at (2.0, 0.0, 4.0), which is on 3 faces"), ([2.0, 0.0, 4.0], "is on 3 faces"), ([4.0, 2.0, 4.0], AT_FIN)] {
            let e = at(near).err().unwrap().message;
            assert!(e.contains(says), "{e}");
        }
    }
}
