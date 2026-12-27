// SPDX-License-Identifier: MIT
//! Bevel (see bevel.rs) in parts: where the edges asked for can't be made as one, each connected group of them goes its own way, so
//! one hard corner costs no edge far from it.
//! Nothing here is ported from the game. Units are feet.
//!
//! Groups. Edges that share a corner are of one group, and so are edges in one plane so near each other that their strips would
//! meet there, as the two rims of a thin plate: of those, one must not take the room of the other. Only where they can't be made
//! together does each go alone. The longest group goes first.
//!
//! Ways, in turn: with the flat faces beside the edges, without the odd edge at each inner corner, over the surface (over.rs), then
//! eased: in fewer segments, or narrower down to LEAST_WIDTH of the width asked for. What is refused still loses the run of edges
//! nearest the place that was named, and is tried again. Where less than LEAST_PART of a group would be left, it is made narrower
//! still, down to LEAST_WIDTH_AT_ALL, or stays crisp whole. Where less than LEAST_OF_ALL of all that was asked for would be made,
//! nothing is.
//!
//! What is narrower, in fewer segments or crisp is told with its place.

use crate::build::hull::bevel::checks::{BevelWithInfo, Eased, Stopped, bevel_or_where, eased};
use crate::build::hull::bevel::common::{BevelOptionsResult, DEG};
use crate::build::hull::bevel::over::{Crisp, CrispWhy, Link, Over, links_of, near_faces, open_edges, over_surface, some_faces, through, turn_at, unfit_for, without_odd, at_corners};
use crate::build::hull::kernel::{HullMesh, edge_uses, mesh_faces, to_mesh};
use crate::build::hull::refusal::Stop;
use crate::build::hull::surface_walk::{key_of, on_segment};
use crate::geometry::rasterise::{tri_collapsed, tri_normal};
use crate::js::jsmath::cos;
use crate::js::jsnum::{js_max, js_min};
use crate::mesh::{Mesh, MeshBuilder};
use crate::vec3::{Vec3, distance, dot, mid};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

/// The least share of the width asked for that is still made in its place, before edges are left out for the sake of the rest; and
/// where leaving some out doesn't help either.
const LEAST_WIDTH: f64 = 0.2;
const LEAST_WIDTH_AT_ALL: f64 = 0.05;
/// The least share of a group's length worth beveling alone, and of the length of all edges asked for.
const LEAST_PART: f64 = 0.25;
const LEAST_OF_ALL: f64 = 0.1;
/// Edges that turn less than this from one to the next are left out together, so that no round rim loses a piece of itself.
const RUN_DEG: f64 = 40.0;
/// How near each other, in widths, two edges in one plane are one group.
const NEAR_WIDTHS: f64 = 2.0;
/// Two triangles are in one plane where they turn less than this and lie no farther off each other's.
const PLANE_DEG: f64 = 0.5;
const PLANE_FT: f64 = 2e-3;
/// How far from its place before the end of an edge may be found.
const FOUND_FT: f64 = 2e-3;
/// A refusal tells its place to a tenth of a foot: runs that much farther off than the nearest are at it too.
const PLACE_FT: f64 = 0.1;
/// A part of more triangles than this is worked on near the group alone.
const WHOLE_UP_TO: usize = 1500;
/// The most tries for one group, and for all of them together the most triangles tried on.
const GROUP_TRIES: usize = 40;
const MOST_WORK: usize = 1_500_000;

/// Edges made narrower, or in fewer segments, than asked for.
#[derive(Clone, Debug)]
pub(crate) struct Narrowed {
    pub at: Vec3,
    pub edges: u32,
    pub ft: f64,
    /// The segments, where they are fewer than asked for.
    pub segments: Option<f64>,
}

pub(crate) struct Apart {
    pub faces: Arc<Mesh>,
    pub edges: u32,
    pub segments: f64,
    /// How many of the edges were made over the surface.
    pub over: u32,
    pub least: Option<(f64, Vec3)>,
    pub narrowed: Vec<Narrowed>,
    pub crisp: Vec<Crisp>,
}

/// One group made.
struct Done {
    faces: Arc<Mesh>,
    edges: u32,
    segments: f64,
    over: bool,
    least: Option<(f64, Vec3)>,
    narrowed: Option<Narrowed>,
    crisp: Vec<Crisp>,
}

/// Sets of numbers that grow into one another.
struct Sets(Vec<usize>);

impl Sets {
    fn of(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.of(a), self.of(b));
        self.0[a.max(b)] = a.min(b);
    }

    fn all(mut self) -> Vec<Vec<usize>> {
        let mut out: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for i in 0..self.0.len() {
            out.entry(self.of(i)).or_default().push(i);
        }
        out.into_values().collect()
    }
}

fn long(m: &HullMesh, l: &Link) -> f64 {
    distance(&m.pos[l.ends[0] as usize], &m.pos[l.ends[1] as usize])
}

/// The least distance between two edges, by their ends and middles: near enough to tell whether strips meet.
fn apart(a: &[Vec3; 2], b: &[Vec3; 2]) -> f64 {
    let to = |p: &Vec3, [q, r]: &[Vec3; 2]| distance(p, &on_segment(p, q, r));
    let from = |x: &[Vec3; 2], y: &[Vec3; 2]| [x[0], x[1], mid(&x[0], &x[1])].iter().fold(f64::INFINITY, |d, p| js_min(d, to(p, y)));
    js_min(from(a, b), from(b, a))
}

/// The links sorted into groups, the longest first, each with the connected ones it is made of.
fn groups_of(m: &HullMesh, links: &[Link], width: f64) -> Vec<(Vec<usize>, Vec<Vec<usize>>)> {
    let mut sets = Sets((0..links.len()).collect());
    for l in at_corners(links).values() {
        l.iter().for_each(|i| sets.join(l[0], *i));
    }
    let hanging = Sets(sets.0.clone()).all();
    let uses = edge_uses(m);
    let ends: Vec<[Vec3; 2]> = links.iter().map(|l| l.ends.map(|v| m.pos[v as usize])).collect();
    // The planes beside each edge.
    let planes: Vec<Vec<(Vec3, f64)>> = links
        .iter()
        .map(|l| {
            let beside = uses.get(&key_of(l.ends[0], l.ends[1])).into_iter().flatten().map(|t| m.tris[*t as usize].v.map(|v| m.pos[v as usize]));
            beside.filter(|t| !tri_collapsed(t)).map(|t| (tri_normal(&t), dot(&tri_normal(&t), &t[0]))).collect()
        })
        .collect();
    let same = cos(PLANE_DEG * DEG);
    for i in 0..links.len() {
        for j in 0..i {
            let far = (0..3).any(|k| js_min(ends[i][0][k], ends[i][1][k]) - js_max(ends[j][0][k], ends[j][1][k]) > NEAR_WIDTHS * width || js_min(ends[j][0][k], ends[j][1][k]) - js_max(ends[i][0][k], ends[i][1][k]) > NEAR_WIDTHS * width);
            if far || sets.of(i) == sets.of(j) {
                continue;
            }
            let flat = |(n, _): &(Vec3, f64), (o, h): &(Vec3, f64)| dot(n, o) > same && ends[i].iter().all(|p| (dot(o, p) - h).abs() < PLANE_FT);
            if planes[i].iter().any(|p| planes[j].iter().any(|q| flat(p, q))) && apart(&ends[i], &ends[j]) < NEAR_WIDTHS * width {
                sets.join(i, j);
            }
        }
    }
    let mut out: BTreeMap<usize, (Vec<usize>, Vec<Vec<usize>>)> = BTreeMap::new();
    for h in hanging {
        let g = out.entry(sets.of(h[0])).or_default();
        g.0.extend(&h);
        g.1.push(h);
    }
    let mut out: Vec<_> = out.into_values().collect();
    let total = |g: &[usize]| g.iter().fold(0.0, |s, i| s + long(m, &links[*i]));
    out.sort_by(|a, b| total(&b.0).total_cmp(&total(&a.0)));
    out
}

/// Links that run on in one another, as a straight edge or a round rim.
fn runs(m: &HullMesh, links: &[Link]) -> Vec<Vec<usize>> {
    let mut sets = Sets((0..links.len()).collect());
    let on = -cos(RUN_DEG * DEG);
    for (v, all) in at_corners(links) {
        for outer in [true, false] {
            let l: Vec<usize> = all.iter().copied().filter(|i| links[*i].outer == outer).collect();
            if let Some([a, b]) = through(m, v, links, &l).filter(|[a, b]| turn_at(m, v, &links[*a], &links[*b]) < on) {
                sets.join(a, b);
            }
        }
    }
    sets.all()
}

/// The place on some links halfway along them, and how long they are.
fn middle(m: &HullMesh, links: &[Link], some: &[usize]) -> (Vec3, f64) {
    let total = some.iter().fold(0.0, |s, i| s + long(m, &links[*i]));
    let mut left = total / 2.0;
    let ends = |i: &usize| links[*i].ends.map(|v| m.pos[v as usize]);
    for i in some {
        let l = long(m, &links[*i]);
        if left <= l && l > 0.0 {
            let [a, b] = ends(i);
            return (if some.len() == 1 { mid(&a, &b) } else { a }, total);
        }
        left -= l;
    }
    (some.first().map_or([0.0; 3], |i| ends(i)[0]), total)
}

/// What is asked of every group, and the work left for all.
struct Ask<'a> {
    o: &'a BevelOptionsResult,
    what: &'a str,
    work: usize,
}

impl Ask<'_> {
    /// One try, counted.
    fn attempt(&mut self, m: &Arc<HullMesh>, list: &[[u32; 2]], info: &mut BevelWithInfo) -> Result<Result<HullMesh, Stopped>, Stop> {
        self.work = self.work.saturating_sub(m.tris.len());
        bevel_or_where(m, list, self.o, self.what, info)
    }

    /// One group beveled in the first way that builds; None where it stays crisp. `hanging`: whether all its edges hang together;
    /// those that only lie near each other are made together by the flat faces or not at all.
    fn group(&mut self, faces: &Arc<Mesh>, ids: &[[u32; 2]], hanging: bool) -> Result<Option<Done>, Stop> {
        let (o, what) = (self.o, self.what);
        let m = Arc::new(to_mesh(faces));
        let flat = |out: &HullMesh| mesh_faces(out, Some(faces), Some(what));
        let done = |faces: Arc<Mesh>, edges: usize, info: &BevelWithInfo, crisp: Vec<Crisp>| Done { faces, edges: edges as u32, segments: info.segments, over: false, least: info.least, narrowed: None, crisp };
        let mut info = BevelWithInfo::default();
        let mut stopped = match self.attempt(&m, ids, &mut info)? {
            Ok(out) => return Ok(Some(done(flat(&out)?, ids.len(), &info, vec![]))),
            Err(s) => s,
        };
        let (mut list, mut crisp) = (ids.to_vec(), vec![]);
        if let Some((rest, odd)) = without_odd(&m, ids) {
            (list, crisp) = (rest, odd);
            match self.attempt(&m, &list, &mut info)? {
                Ok(out) => return Ok(Some(done(flat(&out)?, list.len(), &info, crisp))),
                Err(s) => stopped = s,
            }
        }
        if hanging && unfit_for(&m, ids, o.width).is_none() {
            if let Ok(Over { faces, edges, segments, least, crisp }) = over_surface(faces, ids, o, what) {
                return Ok(Some(Done { faces, edges, segments, over: true, least, narrowed: None, crisp }));
            }
        }
        let width = stopped.width;
        if hanging {
            if let Some(d) = self.without_some(faces, &m, list.clone(), stopped, &crisp)? {
                return Ok(Some(d));
            }
        }
        Ok(if width { self.eased(faces, &m, &list, None, LEAST_WIDTH_AT_ALL)?.map(|d| Done { crisp, ..d }) } else { None })
    }

    /// These edges narrower than asked for, or in fewer segments, `at` the place that asks for it.
    fn eased(&mut self, faces: &Arc<Mesh>, m: &Arc<HullMesh>, list: &[[u32; 2]], at: Option<Vec3>, least: f64) -> Result<Option<Done>, Stop> {
        self.work = self.work.saturating_sub(20 * m.tris.len());
        let Some(Eased { mesh, width, segments, info }) = eased(m, list, self.o, self.what, least * self.o.width) else { return Ok(None) };
        let at = at.unwrap_or_else(|| mid(&m.pos[list[0][0] as usize], &m.pos[list[0][1] as usize]));
        let narrowed = Some(Narrowed { at, edges: list.len() as u32, ft: width, segments });
        Ok(Some(Done { faces: mesh_faces(&mesh, Some(faces), Some(self.what))?, edges: list.len() as u32, segments: info.segments, over: false, least: info.least, narrowed, crisp: vec![] }))
    }

    /// The edges eased, or without the runs that stop them. `odd`: what stays crisp already.
    fn without_some(&mut self, faces: &Arc<Mesh>, m: &Arc<HullMesh>, mut list: Vec<[u32; 2]>, mut stopped: Stopped, odd: &[Crisp]) -> Result<Option<Done>, Stop> {
        let mut info = BevelWithInfo::default();
        let Some(links) = links_of(m, &list) else { return Ok(None) };
        let runs = runs(m, &links);
        let length = |some: &[usize]| some.iter().flat_map(|r| &runs[*r]).fold(0.0, |s, i| s + long(m, &links[*i]));
        let mut kept: Vec<usize> = (0..runs.len()).collect();
        let all = length(&kept);
        let edges_of = |some: &[usize]| -> Vec<[u32; 2]> { some.iter().flat_map(|r| &runs[*r]).map(|i| links[*i].ends).collect() };
        let told = |out: &[(usize, bool)]| -> Vec<Crisp> {
            let one = |(r, width): &(usize, bool)| {
                let (at, length_ft) = middle(m, &links, &runs[*r]);
                Crisp { at, length_ft, why: if *width { CrispWhy::NoRoom } else { CrispWhy::Place } }
            };
            odd.iter().cloned().chain(out.iter().map(one)).collect()
        };
        let mut out: Vec<(usize, bool)> = vec![];
        let mut left = GROUP_TRIES;
        let mut made = loop {
            if stopped.width {
                if let Some(d) = self.eased(faces, m, &list, stopped.at, LEAST_WIDTH)? {
                    return Ok(Some(Done { crisp: told(&out), ..d }));
                }
            }
            // Without the run nearest the place; of several there the shortest.
            let Some(p) = stopped.at else { return Ok(None) };
            let far = |r: usize| runs[r].iter().map(|i| links[*i].ends.map(|v| m.pos[v as usize])).fold(f64::INFINITY, |d, [a, b]| js_min(d, distance(&p, &on_segment(&p, &a, &b))));
            let nearest = kept.iter().fold(f64::INFINITY, |d, r| js_min(d, far(*r)));
            let worst = kept.iter().copied().filter(|r| far(*r) <= nearest + PLACE_FT).min_by(|a, b| length(&[*a]).total_cmp(&length(&[*b])));
            let Some(worst) = worst else { return Ok(None) };
            kept.retain(|r| *r != worst);
            out.push((worst, stopped.width));
            left = left.saturating_sub(1);
            if left == 0 || self.work == 0 || kept.is_empty() || length(&kept) < LEAST_PART * all {
                return Ok(None);
            }
            list = edges_of(&kept);
            match self.attempt(m, &list, &mut info)? {
                Ok(made) => break made,
                Err(s) => stopped = s,
            }
        };
        // What was left out for the sake of another run may fit now that that one is out as well.
        if out.len() > 1 {
            out.sort_by(|a, b| length(&[b.0]).total_cmp(&length(&[a.0])));
            let mut still = vec![];
            for x in out {
                let with: Vec<usize> = kept.iter().copied().chain([x.0]).collect();
                let mut i = BevelWithInfo::default();
                left = left.saturating_sub(1);
                match if left > 0 && self.work > 0 { self.attempt(m, &edges_of(&with), &mut i)?.ok() } else { None } {
                    Some(better) => (made, kept, info) = (better, with, i),
                    None => still.push(x),
                }
            }
            out = still;
        }
        let edges = edges_of(&kept).len() as u32;
        Ok(Some(Done { faces: mesh_faces(&made, Some(faces), Some(self.what))?, edges, segments: info.segments, over: false, least: info.least, narrowed: None, crisp: told(&out) }))
    }

    /// group, on a large part with the faces near its edges alone, where that leaves the rest as it was.
    fn near(&mut self, faces: &Arc<Mesh>, m: &HullMesh, ids: &[[u32; 2]], hanging: bool) -> Result<Option<Done>, Stop> {
        if m.tris.len() > WHOLE_UP_TO {
            let places: Vec<[Vec3; 2]> = ids.iter().map(|e| e.map(|v| m.pos[v as usize])).collect();
            let near = near_faces(faces, m, &edge_uses(m), &places, self.o.width);
            if near.len() < faces.faces() as usize {
                let part = some_faces(faces, |f| near.contains(&f));
                let own: Option<Vec<[u32; 2]>> = found(&to_mesh(&part), &places).into_iter().collect();
                let made = match own {
                    Some(own) => self.group(&part, &own, hanging)?,
                    None => None,
                };
                let Some(x) = made else { return Ok(None) };
                if open_edges(&part) == open_edges(&x.faces) {
                    let far = some_faces(faces, |f| !near.contains(&f));
                    let mut all = MeshBuilder::new(0, 0);
                    [&far, &x.faces].into_iter().for_each(|m| { all.copy_faces(m, 0..m.faces()); });
                    return Ok(Some(Done { faces: all.finish(Some(faces)), ..x }));
                }
            }
        }
        self.group(faces, ids, hanging)
    }
}

/// Edges by their places in a mesh; None for one that is no longer there with a face on both sides.
fn found(m: &HullMesh, places: &[[Vec3; 2]]) -> Vec<Option<[u32; 2]>> {
    let uses = edge_uses(m);
    let mut ids: Vec<[(f64, u32); 2]> = vec![[(FOUND_FT, u32::MAX); 2]; places.len()];
    for (v, p) in m.pos.iter().enumerate() {
        for (e, id) in places.iter().zip(&mut ids) {
            for k in 0..2 {
                // Most are ruled out by one figure.
                if (e[k][0] - p[0]).abs() < FOUND_FT && distance(&e[k], p) < id[k].0 {
                    id[k] = (distance(&e[k], p), v as u32);
                }
            }
        }
    }
    ids.into_iter().map(|e| e.map(|x| x.1)).map(|e| uses.get(&key_of(e[0], e[1])).is_some_and(|l| l.len() == 2).then_some(e)).collect()
}

/// `faces` with `edges` (corners of `m`, its mesh) beveled group by group; None where too little of them can be.
pub(crate) fn by_groups(faces: &Arc<Mesh>, m: &Arc<HullMesh>, edges: &[[u32; 2]], o: &BevelOptionsResult, what: &str) -> Result<Option<Apart>, Stop> {
    let Some(links) = links_of(m, edges) else { return Ok(None) };
    let o = &BevelOptionsResult { more: true, ..o.clone() };
    let mut ask = Ask { o, what, work: MOST_WORK };
    let mut all = Apart { faces: faces.clone(), edges: 0, segments: 0.0, over: 0, least: None, narrowed: vec![], crisp: vec![] };
    let (mut kept, mut total) = (0.0, 0.0);
    let mut todo: VecDeque<_> = groups_of(m, &links, o.width).into();
    while let Some((g, hanging)) = todo.pop_front() {
        let (at, length_ft) = middle(m, &links, &g);
        let places: Vec<[Vec3; 2]> = g.iter().map(|i| links[*i].ends.map(|v| m.pos[v as usize])).collect();
        let now = to_mesh(&all.faces);
        let ids: Option<Vec<[u32; 2]>> = found(&now, &places).into_iter().collect();
        let done = match ids {
            Some(ids) if ask.work > 0 => ask.near(&all.faces, &now, &ids, hanging.len() == 1)?,
            _ => None,
        };
        let Some(d) = done else {
            // Edges that only lie near each other may each do alone what they can't together.
            if hanging.len() > 1 {
                hanging.into_iter().rev().for_each(|h| todo.push_front((h.clone(), vec![h])));
                continue;
            }
            total += length_ft;
            all.crisp.push(Crisp { at, length_ft, why: if g.len() == 1 { CrispWhy::Place } else { CrispWhy::Group(g.len() as u32) } });
            continue;
        };
        total += length_ft;
        kept += length_ft - d.crisp.iter().fold(0.0, |s, c| s + c.length_ft);
        all.faces = d.faces;
        all.edges += d.edges;
        all.segments = js_max(all.segments, d.segments);
        all.over += if d.over { d.edges } else { 0 };
        all.least = all.least.into_iter().chain(d.least).min_by(|a, b| a.0.total_cmp(&b.0));
        all.narrowed.extend(d.narrowed);
        all.crisp.extend(d.crisp);
    }
    Ok((all.edges > 0 && kept >= LEAST_OF_ALL * total).then_some(all))
}
