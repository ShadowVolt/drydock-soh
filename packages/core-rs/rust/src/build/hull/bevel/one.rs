// SPDX-License-Identifier: MIT
//! The one bevel, for every edge between two faces, whatever meets at its ends.
//!
//! The picked edges become a graph (graph.rs). The room beside them tells how wide a strip may be at every place (room.rs), and so does
//! what lies behind the surface under them (depth.rs). The lines of all strips are cut into the surface in one go, and the band between
//! them is taken out (lines.rs). Strips fill it along the edges (strips.rs), and what stays open round a corner is closed from its
//! outline (corners.rs). This file puts the pieces together and tells what was made. mend.rs looks at it, and where it isn't sound the
//! bevel is made again, narrower at that place alone.
//!
//! **Made ready** first is the mesh (`Ready`). A triangle on an open rim with two corners at one point goes at once (`without_lines`). Solids that touch along an edge get points of their own (solids.rs). Near the picked edges
//! triangles without height go, and needles are drawn back from the
//! edges (needles.rs): no line can be drawn over them. An edge under SNAP_FT that touches a picked one is drawn together to a point: a
//! piece of 2 mm in a straight edge would stop the strip on both sides of it, or stay sharp.
//!
//! **Round a corner** the ring to close is made of the strips' ends, and of the faces' corners where a face just ends (`Ring`). All of it
//! has one paint and picture: that of the strips as they are, where they go on in each other, else that which most of the strips have.
//! Nothing here is ported from the game. Units are feet.

pub(crate) mod corners;
mod depth;
pub(crate) mod graph;
#[cfg(test)]
mod kept_cases;
pub(crate) mod lines;
mod mend;
pub(crate) mod room;
#[cfg(test)]
mod room_cases;
mod solids;
pub(crate) mod sound;
pub(crate) mod strips;
mod thin;

use crate::build::cdt::{middle, triangulate};
use crate::build::hull::bevel::apart::Narrowed;
use crate::build::hull::bevel::checks::width_is;
use crate::build::hull::bevel::common::{BevelOptionsResult, DEG, PosKey, pos_key};
use crate::build::hull::bevel::needles::{blunt, draw_back};
use crate::build::hull::bevel::one::corners::{Closed, close, light_as_before, lighting};
use crate::build::hull::bevel::one::depth::Depths;
use crate::build::hull::bevel::one::graph::{Graph, LeftWhy, Link, NodeKind, graph_of};
use crate::build::hull::bevel::one::lines::{Section, Side, Trimmed, trim};
use crate::build::hull::bevel::one::mend::{NEAR_WIDTHS, Soundness, known, mended};
use crate::build::hull::bevel::one::room::{LEAST_SHARE, RUN_OUT, Width, joint, widths_under};
use crate::build::hull::bevel::one::solids::{Apart, solids_apart};
use crate::build::hull::bevel::one::strips::{Look, Strips, strips};
use crate::build::hull::bevel::over::{Crisp, CrispWhy};
use crate::build::hull::fillet::place_in;
use crate::build::hull::frames::point_text as at;
use crate::build::hull::kernel::{Corner, HullMesh, MeshTri, NEW_FACE, NO_GROUP, Poly, SNAP_FT, Tri, a_figure, center, closest_on_tri, edge_uses, faces_of_polys, inside2, lerp_corner, mesh_faces, new_group, plane_axes, segment_distance, snap_text, to_mesh};
use crate::build::hull::push_pull::{metres, metres_below};
use crate::build::hull::recut::{same_carried, same_picture, split_sides};
use crate::build::hull::refusal::{Caught, Stop};
use crate::build::hull::surface_walk::{Around, key_of};
use crate::build::shapes::MIN_EDGE_FT;
use crate::format::errors::SohError;
use crate::geometry::normals::{SMOOTH_CREASE_DEG, with_normals};
use crate::geometry::rasterise::fuzzy_eq;
use crate::js::jsmath::cos;
use crate::mesh::{Mesh, MeshBuilder};
use crate::vec3::{Vec2, Vec3, add, add_scaled, cross, distance, distance2_to_segment, dot, length as len, lerp, newell, sub, unit_recip_or_zero as unit};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

/// How often the mesh is gone over for short edges: drawing one together can leave the next.
const ROUNDS: usize = 8;
/// A short edge is drawn together only where edges this many times as long meet both its ends: else the part itself is that small.
const LONG_BESIDE: f64 = 4.0;
/// Drawing one together may turn no triangle by more than this, and bring no two sharp edges closer than BLADE_DEG at the point: they
/// would be the two rims of a plate as thin as the edge was long.
const TURN_DEG: f64 = 30.0;
const BLADE_DEG: f64 = 5.0;
/// An edge that bends more than this is sharp, for that.
const SHARP_DEG: f64 = 12.0;
/// A width counts as the one asked for from this share of it on.
const FULL_SHARE: f64 = 0.99;
/// A strip narrows, for its user, where it gets less than this share of its widest, and is narrower than asked for from there on.
const NARROWS_SHARE: f64 = 0.95;
/// A stretch without a strip that is shorter than this share of the width asked for, as in the last corner of a narrow place, isn't told,
/// but where it is all of an edge.
const TOLD_SHARE: f64 = 0.25;
/// A strip that widens at least so much a foot runs out to a point where it begins; no other changes as fast (room.rs RUN_OUT, CHANGE).
const RUNS_OUT: f64 = 0.8 * RUN_OUT;
/// How often the thin faces are taken out again, with those left that spoiled it.
const THIN_TRIES: usize = 6;
/// The most tries for a width that fits.
const HALVINGS: usize = 8;
/// A corner's outline that is nowhere this wide across is a gap between strips, and nobody sees how it is closed.
const GAP_FT: f64 = 2.0 * SNAP_FT;

/// What bevel_one made, as Bevelled tells it (bevel.rs).
pub(crate) struct One {
    pub faces: Arc<Mesh>,
    pub edges: u32,
    pub segments: f64,
    /// The edges that are nowhere as wide as asked for, by their narrowest place, and those in fewer segments. Each edge is told once: here,
    /// by `least`, or in `crisp` where a part of it stays sharp.
    pub narrowed: Vec<Narrowed>,
    /// The narrowest place of the others, which narrow only here and there.
    pub least: Option<(f64, Vec3)>,
    /// At how many places they do, that one among them.
    pub narrow: u32,
    pub crisp: Vec<Crisp>,
    /// Where a corner of a round bevel is closed flat.
    pub flat: Vec<Vec3>,
}

/// `faces` with the edges `picked` of `m`, its triangles over welded corners, beveled. Refused where there is no edge between two faces
/// that bend, or none of them can be beveled at all.
pub(crate) fn bevel_one(faces: &Arc<Mesh>, m: &HullMesh, picked: &[[u32; 2]], o: &BevelOptionsResult, what: &str) -> Result<Option<One>, Stop> {
    let own = without_lines(m);
    let m = own.as_ref().unwrap_or(m);
    let sound = Soundness::of(m, o.width);
    let mut work = Work::of(faces, Ready::of(faces, m, picked, &sound, o.width), o, what);
    let mended = mended(&mut work, &sound, 1);
    let Some(made) = mended.made else { return Err(refused(&work, m, &sound, picked, mended.stuck).into()) };
    Ok(Some(Told { work: &work, made: &made }.told(&mended.left)))
}

/// The mesh without the triangles on its open rims that have two corners at one point; None where it has none. Such a one is a line and shows
/// nothing, but it counts as a second face at the edge it lies on: the rim would be taken for an edge between two faces, and a bevel that ends
/// there for one that tears the part open. One between two faces stays: its corners may lie a hair apart, and it closes what is between them.
fn without_lines(m: &HullMesh) -> Option<HullMesh> {
    let sides = |t: &MeshTri| [0, 1, 2].map(|k| (t.v[k], t.v[(k + 1) % 3])).into_iter().filter(|(a, b)| a != b).map(|(a, b)| key_of(a, b));
    let is_line = |t: &MeshTri| t.v[0] == t.v[1] || t.v[1] == t.v[2] || t.v[2] == t.v[0];
    // How many faces that show something lie at each edge.
    let mut faces: HashMap<(u32, u32), u32> = HashMap::new();
    for t in m.tris.iter().filter(|t| !is_line(t)) {
        sides(t).for_each(|e| *faces.entry(e).or_default() += 1);
    }
    let mut edit = Edit::default();
    edit.gone.extend((0..).zip(&m.tris).filter(|(_, t)| is_line(t) && sides(t).all(|e| faces.get(&e).is_none_or(|n| *n < 2))).map(|(i, _): (u32, _)| i));
    if edit.gone.is_empty() {
        return None;
    }
    let mut out = m.clone();
    edit.done(&mut out);
    Some(out)
}

/// The refusal where nothing at all is made: why there is no edge to bevel, or the widest bevel that fits. It names the edge nearest to
/// where it failed last, `stuck`.
fn refused(work: &Work, m: &HullMesh, sound: &Soundness, picked: &[[u32; 2]], stuck: Option<Vec3>) -> SohError {
    let what = work.what;
    let edges: Vec<[u32; 2]> = work.ready.edges.iter().map(|e| e.0).collect();
    let plan = work.plan(&edges, &[]);
    let middle = |e: &[u32; 2]| at(&lerp(&work.pos(e[0]), &work.pos(e[1]), 0.5));
    let Some(first) = plan.graph.links.first() else {
        let shared = || work.ready.shared.first().map(|(e, _)| (*e, LeftWhy::ManyFaces));
        let Some((e, why)) = plan.graph.left.first().copied().or_else(shared) else { return SohError::new(format!("{what}: these edges are too short to bevel")) };
        let place = middle(&e);
        return SohError::new(match why {
            LeftWhy::NoFaces if work.around.on(key_of(e[0], e[1])).len() == 1 => format!("{what}: the edge at {place} is on an open rim, with a face on one side only; there is no second face to bevel to"),
            LeftWhy::NoFaces => format!("{what}: the faces beside the edge at {place} don't fit each other, so it can't be beveled"),
            LeftWhy::Flat => format!("{what}: the faces at {place} are flat across this edge; there is nothing to bevel"),
            LeftWhy::ManyFaces => format!("{what}: more than two faces share the edge at {place}, so it can't be beveled"),
            LeftWhy::Short => format!("{what}: the edge at {place} is under {} long, too short to bevel", snap_text()),
            LeftWhy::Shut => format!("{what}: the faces at {place} lie on each other; there is no room for a bevel between them"),
        });
    };
    let off = |l: &Link| stuck.map_or(0.0, |p| distance2_to_segment(&p, &work.pos(l.ends[0]), &work.pos(l.ends[1])));
    let there = plan.graph.links.iter().fold(first, |b, l| if off(l) < off(b) { l } else { b });
    let head = format!("{what}: {} bevel is wider than the faces next to the edge at {}", a_figure(&metres(work.o.width, None)), middle(&there.ends));
    match widest(work, m, sound, picked) {
        Some(ft) => {
            let (text, ft) = metres_below(ft);
            SohError { suggest: Some(width_is(ft)), ..SohError::new(format!("{head}; the widest that fits is {text}")) }
        }
        None => SohError::new(format!("{head}; found no width that fits there")),
    }
}

/// How wide the bevel gets that is made when a narrower one is asked for, by halving what is asked: at its narrowest, so that it has
/// that width all along. Each is mended as one that was asked for is, for a share of the work.
fn widest(work: &Work, m: &HullMesh, sound: &Soundness, picked: &[[u32; 2]]) -> Option<f64> {
    let (mut fits, mut wide) = (None, work.o.width);
    let mut least = 0.0;
    for _ in 0..HALVINGS {
        let o = BevelOptionsResult { width: (least + wide) / 2.0, ..work.o.clone() };
        let mut own = Work::of(work.faces, Ready::of(work.faces, m, picked, sound, o.width), &o, work.what);
        match mended(&mut own, sound, HALVINGS).made {
            Some(made) => {
                let all = || made.plan.widths.iter().flatten().filter(|w| w.segments > 0).map(|w| w.ft);
                fits = Some(all().fold(f64::INFINITY, f64::min));
                // Narrower than asked for it holds no more, however much is asked.
                if all().fold(0.0, f64::max) < FULL_SHARE * o.width {
                    break;
                }
                least = o.width;
            }
            None => wide = o.width,
        }
    }
    fits
}

/// A part with edges to bevel, made ready.
struct Work<'a> {
    faces: &'a Arc<Mesh>,
    ready: Ready,
    around: Around,
    depths: Depths,
    o: &'a BevelOptionsResult,
    what: &'a str,
}

/// Some of the edges as a graph, and how wide their strips are to be.
struct Plan {
    graph: Graph,
    widths: Vec<Vec<Width>>,
    /// The edges that get a strip, by their ends.
    strips: Vec<[Vec3; 2]>,
}

/// A bevel put together, sound or not.
struct Made {
    faces: Arc<Mesh>,
    /// `faces` over welded corners.
    mesh: HullMesh,
    plan: Plan,
    /// By link, as `Trimmed` has them.
    strips: Vec<Vec<Vec<Section>>>,
    /// Where a corner is closed flat that was to be round.
    flat: Vec<Vec3>,
    /// The points of each end of a strip, and of each corner on a rim: where the part is open there may be new open edges.
    ends: Vec<Vec<Vec3>>,
    /// Triangles that face against their own light, by a point of each: a strip that runs back over itself between two corners.
    turned: Vec<Vec3>,
}

impl<'a> Work<'a> {
    fn of(faces: &'a Arc<Mesh>, ready: Ready, o: &'a BevelOptionsResult, what: &'a str) -> Work<'a> {
        let around = Around::of(&ready.mesh);
        let edges: Vec<[u32; 2]> = ready.edges.iter().map(|e| e.0).collect();
        let depths = Depths::of(&ready.mesh, &around, &edges, o.width, o.segments, o.round);
        Work { faces, ready, around, depths, o, what }
    }
}

impl Work<'_> {
    fn m(&self) -> &HullMesh {
        &self.ready.mesh
    }

    fn pos(&self, v: u32) -> Vec3 {
        self.m().pos[v as usize]
    }

    /// Parts an edge so far along it, in a new point, which it gives.
    fn part(&mut self, e: [u32; 2], far: f64) -> u32 {
        let (a, b) = (self.pos(e[0]), self.pos(e[1]));
        let (v, long) = (self.m().pos.len() as u32, distance(&a, &b));
        self.ready.mesh.pos.push(lerp(&a, &b, far / long));
        self.depths.part(e, far, long, v);
        split_sides(&mut self.ready.mesh, &[(e, v)]);
        self.around = Around::of(&self.ready.mesh);
        self.ready.part(key_of(e[0], e[1]), v);
        v
    }

    /// `tight`: places of edges, each twice, and stretches of them, where a strip may be no wider than so much.
    fn plan(&self, picked: &[[u32; 2]], tight: &[([Vec3; 2], f64)]) -> Plan {
        let graph = graph_of(self.m(), &self.around, picked);
        let (tight, mut lids) = known(self.m(), &graph, tight);
        lids.append(&mut self.depths.lids(self.m(), &graph));
        let widths = widths_under(self.m(), &self.around, &graph, self.o, &tight, &lids);
        let strips = graph.links.iter().zip(&widths).filter(|(_, w)| w.iter().any(|w| w.ft > 0.0)).map(|(l, _)| l.ends.map(|v| self.pos(v))).collect();
        Plan { graph, widths, strips }
    }

    /// Where a refusal points: the place it carries, or that in its words, else the middle of the first link.
    fn place(&self, g: &Graph, e: Stop) -> Vec3 {
        let named = match &e {
            Stop::Refused(e) => place_in(&e.message),
            Stop::Caught(c) => match &**c {
                Caught::Thin(t) => Some(t.p),
                Caught::Folded(p) => Some(*p),
                _ => None,
            },
        };
        named.unwrap_or_else(|| g.links.first().map_or([0.0; 3], |l| lerp(&self.pos(l.ends[0]), &self.pos(l.ends[1]), 0.5)))
    }

    /// The bevel as planned, put together, or the places where it can't be made so.
    fn make(&self, plan: Plan) -> Result<Made, (Plan, Vec<Vec3>)> {
        match self.pieces(&plan) {
            Ok(p) => Ok(Made { mesh: to_mesh(&p.faces), faces: p.faces, strips: p.strips, flat: p.flat, ends: p.ends, turned: p.turned, plan }),
            Err(at) => Err((plan, at)),
        }
    }

    /// A sound bevel with its thin faces taken out (thin.rs), as far as it stays sound.
    fn thickened(&self, mut made: Made, sound: &Soundness) -> Made {
        // What the part had lit from behind before is no fault of this.
        let old: Vec<Tri> = lit_behind(&made.faces);
        let mut spared: Vec<Vec3> = vec![];
        for _ in 0..THIN_TRIES {
            let Some((m, gone)) = thin::thickened(&made.mesh, &|p| sound.is_new(p), &spared) else { break };
            let Ok(faces) = mesh_faces(&m, Some(&made.faces), Some(self.what)) else { break };
            let at = |p: &Vec3, l: &[Tri]| l.iter().any(|t| distance(p, &closest_on_tri(p, t)) <= SNAP_FT);
            let turned: Vec<Vec3> = turned(&faces).into_iter().filter(|p| !at(p, &old)).collect();
            let was = (std::mem::replace(&mut made.mesh, to_mesh(&faces)), std::mem::replace(&mut made.faces, faces), std::mem::replace(&mut made.turned, turned));
            // Where a crack in the rim is drawn together, its one side is the other.
            let ends = made.ends.len();
            made.ends.extend(gone.iter().filter_map(|g| g.rim).map(|l| l.to_vec()));
            let faults = sound.faults(&made);
            if faults.is_empty() {
                break;
            }
            (made.mesh, made.faces, made.turned) = was;
            made.ends.truncate(ends);
            // Those stay that had to do with it, and the others go.
            let had = spared.len();
            spared.extend(gone.iter().filter(|g| faults.iter().any(|p| at(p, &g.now))).map(|g| g.at));
            if spared.len() == had {
                break;
            }
        }
        made
    }

    fn pieces(&self, plan: &Plan) -> Result<Pieces, Vec<Vec3>> {
        let (g, o, what) = (&plan.graph, self.o, self.what);
        let at = |e: Stop| vec![self.place(g, e)];
        let t = trim(self.m(), &self.around, g, &plan.widths, what)?;
        let Strips { polys: mut new, ends, looks, light } = strips(self.m(), &t, g, o, what).map_err(at)?;
        let faces_at = faces_at(&t);
        let (mut patches, mut flat, mut bad) = (vec![], vec![], vec![]);
        let mut open: Vec<Vec<Vec3>> = ends.values().map(|l| l.iter().map(|c| c.pos).collect()).collect();
        for (n, sides) in &t.outlines {
            let node = &g.nodes[*n];
            let Some(ring) = Ring::of(&t, g, &ends, &looks, &faces_at, sides) else {
                bad.push(self.pos(node.v));
                continue;
            };
            if node.kind == NodeKind::Rim {
                open.push(ring.corners.iter().map(|c| c.pos).collect());
            }
            if ring.is_shut() {
                continue;
            }
            let closed = close(&ring.corners, &ring.lead, &ring.up, o.round, &ring.attr, what).or_else(|e| {
                // Where the rim is a crack between two faces, the two sides of it may lie across each other: it goes on up to the corner.
                let whole = ring.without_crack().filter(|_| node.kind == NodeKind::Rim).ok_or(e)?;
                let n = ring.corners.len();
                open.push([n - 1, n - 2, 0].map(|i| ring.corners[i].pos).to_vec());
                close(&whole.corners, &whole.lead, &whole.up, o.round, &whole.attr, what)
            });
            match closed {
                Ok((mut polys, how)) => {
                    let lit = |s: &Side| Some(ends.get(&s.strip?)?.iter().map(|c| c.pos).zip(light.get(&s.strip?)?.iter().copied()));
                    let lit: Vec<(Vec3, Vec3)> = sides.iter().filter_map(lit).flatten().collect();
                    if !lit.is_empty() {
                        light_as_before(&mut polys, &lit, self.m(), self.around.round(node.v), node.v);
                    }
                    if o.round && how == Closed::Flat && ring.shows_flat() {
                        flat.push(self.pos(node.v));
                    }
                    patches.extend(polys);
                }
                Err(_) => bad.push(self.pos(node.v)),
            }
        }
        if !bad.is_empty() {
            return Err(bad);
        }
        if o.round {
            light_alike(&mut patches, &new, ends.values().flat_map(|l| [l[0].pos, l[l.len() - 1].pos]));
        }
        new.append(&mut patches);
        let (new, joined) = parted(new, what);
        let (made, of) = faces_of_polys(&new, what).map_err(|_| {
            // Where one can't be a face, by itself.
            let bad = new.iter().filter(|p| faces_of_polys(std::slice::from_ref(p), what).is_err());
            bad.map(|p| center(&p.corners.iter().map(|c| c.pos).collect::<Vec<Vec3>>())).collect::<Vec<Vec3>>()
        })?;
        let turned = turned(&made);
        let made = if o.round { lit_from_before(&made) } else { made };
        let rest = mesh_faces(&t.mesh, Some(self.faces), Some(what)).map_err(|e| at(e.into()))?;
        let mut all = MeshBuilder::new((rest.corners_len() + made.corners_len()) / 3, (rest.faces() + made.faces()) as usize);
        all.copy_faces(&rest, 0..rest.faces());
        let first = all.copy_faces(&made, 0..made.faces());
        for pieces in joined {
            let place = |k: usize| of.partition_point(|p| (*p as usize) < k) as u32;
            all.one_face(first + place(pieces.start)..first + place(pieces.end));
        }
        Ok(Pieces { faces: all.finish(Some(self.faces)), strips: t.strips, flat, ends: open, turned })
    }
}

/// What `Work::pieces` puts together, as `Made` has it.
struct Pieces {
    faces: Arc<Mesh>,
    strips: Vec<Vec<Vec<Section>>>,
    flat: Vec<Vec3>,
    ends: Vec<Vec<Vec3>>,
    turned: Vec<Vec3>,
}

/// The new faces, those of more than four corners as triangles, and which of these are one face each. A strip's segment has more where
/// its line crosses edges of the mesh, all on one straight side. Cut as any polygon is, in a fan, it would be needles.
fn parted(polys: Vec<Poly>, what: &str) -> (Vec<Poly>, Vec<Range<usize>>) {
    let (mut out, mut joined) = (Vec::with_capacity(polys.len()), vec![]);
    for p in polys {
        let n = p.corners.len();
        let places: Vec<Vec3> = p.corners.iter().map(|c| c.pos).collect();
        let normal = newell(&places);
        if n > 4 && len(&normal) > 0.0 {
            let axes = plane_axes(&unit(&normal));
            let flat: Vec<Vec2> = places.iter().map(|q| axes.each_ref().map(|a| dot(q, a))).collect();
            let sides: Vec<[u32; 2]> = (0..n).map(|i| [i as u32, ((i + 1) % n) as u32]).collect();
            let mut tris = triangulate(&flat, &sides, what).map_or(vec![], |t| t.tris);
            tris.retain(|t| inside2(&middle(t, &flat), &flat));
            if tris.len() == n - 2 {
                joined.push(out.len()..out.len() + tris.len());
                out.extend(tris.iter().map(|t| Poly { corners: t.map(|v| p.corners[v as usize].clone()).to_vec(), attr: p.attr.clone() }));
                continue;
            }
        }
        out.push(p);
    }
    (out, joined)
}

/// The middles of the triangles that face against the light at their corners. The light of a strip and of a patch is that of the surface
/// they are to be, however their triangles lie, so where one is turned over it tells. One without height says nothing.
fn turned(m: &Arc<Mesh>) -> Vec<Vec3> {
    lit_behind(m).iter().map(|t| center(t)).collect()
}

/// Those triangles themselves.
fn lit_behind(m: &Arc<Mesh>) -> Vec<Tri> {
    let (pos, light) = (m.shape.pos.view(), m.nrm.view());
    let is = |t: &u32| {
        let ([a, b, c], n) = (pos.tri(*t), light.tri(*t));
        // Stored clockwise seen from outside.
        let area = cross(&sub(c, a), &sub(b, a));
        let longest = distance(a, b).max(distance(b, c)).max(distance(c, a));
        len(&area) > MIN_EDGE_FT * longest && dot(&area, &add(&add(n[0], n[1]), n[2])) < 0.0
    };
    (0..m.corners_len() as u32 / 3).filter(is).map(|t| pos.tri(t).map(|p| *p)).collect()
}

/// Faces with each corner's light no further from the way its triangle faces than a patch has it (corners.rs `lighting`). Where a face
/// lit smooth meets a sharp edge, a narrow strip of a segment or two would have light there that comes from behind it.
fn lit_from_before(m: &Arc<Mesh>) -> Arc<Mesh> {
    let (pos, light) = (m.shape.pos.view(), m.nrm.view());
    let own = |t: u32| {
        let ([a, b, c], n) = (pos.tri(t), light.tri(t));
        let facing = unit(&cross(&sub(c, a), &sub(b, a)));
        n.map(|n| if facing == [0.0; 3] { *n } else { lighting(n, &facing) })
    };
    with_normals(m, (0..m.corners_len() as u32 / 3).flat_map(own).collect())
}

// ------------------------------------------------------------------ round a corner

/// The faces' corners at the places of the outlines where no strip ends, each with the light of all faces there together.
fn faces_at(t: &Trimmed) -> HashMap<u32, Corner> {
    let asked: HashSet<u32> = t.outlines.iter().flat_map(|o| &o.1).filter(|s| s.strip.is_none()).map(|s| s.id).collect();
    let mut out: HashMap<u32, Corner> = HashMap::new();
    if asked.is_empty() {
        return out;
    }
    for tri in &t.mesh.tris {
        for (v, c) in tri.v.iter().zip(&tri.c).filter(|x| asked.contains(x.0)) {
            let here = out.entry(*v).or_insert_with(|| Corner { pos: t.mesh.pos[*v as usize], normal: [0.0; 3], ..c.clone() });
            here.normal = add(&here.normal, &unit(&c.normal));
        }
    }
    out.values_mut().for_each(|c| c.normal = unit(&c.normal));
    out
}

/// An outline as `close` takes it: its corners in one look, the way each side's strip comes in, and its own mean direction.
struct Ring {
    corners: Vec<Corner>,
    lead: Vec<Option<Vec3>>,
    up: Vec3,
    attr: Vec<u8>,
}

impl Ring {
    /// The ring over an outline's sides. None where a side names a strip that has no end there.
    fn of(t: &Trimmed, g: &Graph, ends: &HashMap<(usize, usize), Vec<Corner>>, looks: &HashMap<(usize, usize), Look>, faces: &HashMap<u32, Corner>, sides: &[Side]) -> Option<Ring> {
        let n = sides.len();
        let mut own: Vec<Option<(&[Corner], &Look)>> = Vec::with_capacity(n);
        for s in sides {
            own.push(match s.strip {
                Some(at) => Some((&ends.get(&at)?[..], looks.get(&at)?)),
                None => None,
            });
        }
        let shown: Vec<&Look> = own.iter().flatten().map(|e| e.1).collect();
        // As the strips are, where each goes on in the next.
        let goes_on = |j: usize| match (&own[j], &own[(j + 1) % n]) {
            (Some((a, x)), Some((b, y))) => x.attr == y.attr && same_picture(&a[a.len() - 1], &b[0]),
            _ => false,
        };
        let one = (0..n).all(goes_on);
        // Else as most of them are, the first of several alike.
        let look = shown.iter().rev().max_by_key(|l| shown.iter().filter(|o| l.is(o)).count())?;
        let has = |l: &Look| one || look.is(l);
        let (mut corners, mut lead) = (vec![], vec![]);
        for (j, side) in sides.iter().enumerate() {
            let before = own[(j + n - 1) % n].map(|(l, x)| (&l[l.len() - 1], x));
            let here = own[j].map(|(l, x)| (&l[0], x));
            // A place that two sides share is as the strip has it whose look the ring takes.
            let first = match (here, before) {
                (Some((c, x)), _) if has(x) => c.clone(),
                (_, Some((c, x))) if has(x) => c.clone(),
                (Some((c, _)), _) | (None, Some((c, _))) => look.laid(c),
                (None, None) => look.laid(faces.get(&side.id)?),
            };
            let way = side.strip.map(|(link, end)| {
                let e = g.links[link].ends.map(|v| t.mesh.pos[v as usize]);
                unit(&sub(&e[end], &e[1 - end]))
            });
            corners.push(first);
            if let Some((l, x)) = own[j] {
                corners.extend(l[1..l.len() - 1].iter().map(|c| if has(x) { c.clone() } else { look.laid(c) }));
            }
            lead.resize(corners.len(), way);
        }
        let m = corners.len();
        // A strip that ends alone is closed flat across its edge, whichever way the faces beside it look.
        let alone = shown.len() == 1 && sides.len() > 1;
        let up = if alone { newell(&corners.iter().map(|c| c.pos).collect::<Vec<Vec3>>()) } else {
            (0..m).fold([0.0; 3], |s, i| {
                let (a, b): (&Corner, &Corner) = (&corners[i], &corners[(i + 1) % m]);
                add_scaled(&s, &add(&a.normal, &b.normal), distance(&a.pos, &b.pos))
            })
        };
        Some(Ring { corners, lead, up, attr: look.attr.clone() })
    }

    /// The ring without its last corner, where the open side from there to the first is no longer than SNAP_FT.
    fn without_crack(&self) -> Option<Ring> {
        let n = self.corners.len();
        let is = n > 3 && self.lead[n - 1].is_none() && self.lead[n - 2].is_some() && distance(&self.corners[n - 1].pos, &self.corners[0].pos) <= SNAP_FT;
        is.then(|| Ring { corners: self.corners[..n - 1].to_vec(), lead: self.lead[..n - 1].to_vec(), up: self.up, attr: self.attr.clone() })
    }

    /// Whether it leads back to its beginning over its own points, as where two strips end in one section on a rim: that is closed.
    fn is_shut(&self) -> bool {
        let n = self.corners.len();
        let places: Vec<Vec3> = (0..n).map(|i| self.corners[i].pos).filter({ let mut last = self.corners[n - 1].pos; move |p| !fuzzy_eq(&std::mem::replace(&mut last, *p), p) }).collect();
        let n = places.len();
        (0..n).any(|at| (1..=n / 2).all(|i| fuzzy_eq(&places[(at + i) % n], &places[(at + n - i) % n])))
    }

    /// Whether its user sees it when it is closed flat: not at the end of a strip that ends alone, which is flat anyway, nor in a gap.
    fn shows_flat(&self) -> bool {
        let n = self.corners.len();
        let strips = (0..n).filter(|i| self.lead[*i].is_some() && self.lead[*i] != self.lead[(i + n - 1) % n]).count();
        let places: Vec<Vec3> = self.corners.iter().map(|c| c.pos).collect();
        let long = places.iter().flat_map(|p| places.iter().map(move |q| distance(p, q))).fold(0.0, f64::max);
        strips > 1 && n > 3 && len(&newell(&places)) > GAP_FT * long
    }
}

/// Lights the patches at the corners where strips meet the faces as the strips are lit there. A strip has the light of a face lit smooth
/// up to SMOOTH_CREASE_DEG off its own, the ring only a little of that, as the patch goes by it: between the two the light would break.
fn light_alike(patches: &mut [Poly], strips: &[Poly], corners: impl Iterator<Item = Vec3>) {
    // The strips' light at each, None where two have it unlike.
    let mut light: HashMap<PosKey, Option<Vec3>> = corners.map(|p| (pos_key(&p), Some([0.0; 3]))).collect();
    for c in strips.iter().flat_map(|p| &p.corners) {
        if let Some(l) = light.get_mut(&pos_key(&c.pos)) {
            *l = l.filter(|n| *n == [0.0; 3] || distance(n, &c.normal) < 1e-3).map(|_| c.normal);
        }
    }
    let near = cos(SMOOTH_CREASE_DEG * DEG);
    for c in patches.iter_mut().flat_map(|p| &mut p.corners) {
        if let Some(Some(n)) = light.get(&pos_key(&c.pos)).filter(|n| n.is_some_and(|n| dot(&n, &c.normal) >= near)) {
            c.normal = *n;
        }
    }
}

// ------------------------------------------------------------------ made ready

/// The part made ready for its bevel. The points keep their numbers.
#[derive(Clone)]
struct Ready {
    mesh: HullMesh,
    /// The picked edges as they are now, each with the number of the one asked for that it is or is a piece of. One that was drawn
    /// together to a point is none any more.
    edges: Vec<([u32; 2], usize)>,
    /// How many different edges were asked for.
    asked: usize,
    /// Those among them that more than two faces share, each with its number: they stay sharp.
    shared: Vec<([u32; 2], usize)>,
}

impl Ready {
    fn of(faces: &Arc<Mesh>, m: &HullMesh, picked: &[[u32; 2]], sound: &Soundness, width: f64) -> Ready {
        let mut had = HashSet::new();
        let picked: Vec<[u32; 2]> = picked.iter().filter(|e| had.insert(key_of(e[0], e[1]))).copied().collect();
        let (mesh, now) = solids_apart(m, &picked);
        let mut best = Ready { mesh, asked: picked.len(), edges: vec![], shared: vec![] };
        for (i, e) in now.into_iter().enumerate() {
            match e {
                Apart::Edge(e) => best.edges.push((e, i)),
                Apart::Shared(e) => best.shared.push((e, i)),
            }
        }
        // Each step only where all edges stay on the surface, and where that is as sound as what is made of it has to be: a fault that came
        // from here would be held against every strip.
        let takes = |m: &HullMesh| mesh_faces(m, Some(faces), None).is_ok_and(|f| sound.takes(&to_mesh(&f)));
        let steps: [fn(&mut Ready, f64) -> bool; 3] = [Ready::without_flat, |r, _| r.drawn_together(), Ready::without_needles];
        for step in steps {
            let mut next = best.clone();
            if step(&mut next, width) && next.has_edges() && takes(&next.mesh) {
                best = next;
            }
        }
        best
    }

    /// Whether every picked edge is still one of the mesh.
    fn has_edges(&self) -> bool {
        let mut left: HashSet<(u32, u32)> = self.edges.iter().map(|(e, _)| key_of(e[0], e[1])).collect();
        for t in &self.mesh.tris {
            (0..3).for_each(|k| {
                left.remove(&key_of(t.v[k], t.v[(k + 1) % 3]));
            });
        }
        left.is_empty() && !self.edges.is_empty()
    }

    /// A picked edge that has a new point on it is two.
    fn part(&mut self, e: (u32, u32), v: u32) {
        if let Some(k) = self.edges.iter().position(|(o, _)| key_of(o[0], o[1]) == e) {
            let ([a, b], i) = self.edges[k];
            self.edges.splice(k..=k, [([a, v], i), ([v, b], i)]);
        }
    }

    fn places(&self) -> Vec<[Vec3; 2]> {
        self.edges.iter().map(|(e, _)| e.map(|v| self.mesh.pos[v as usize])).collect()
    }

    /// Needles drawn back from the edges, or turned.
    fn without_needles(&mut self, width: f64) -> bool {
        let rim = self.places();
        let drawn = draw_back(&mut self.mesh, &rim, width);
        blunt(&mut self.mesh, &rim, width) || drawn
    }

    /// Triangles without height near the edges taken out, as a union leaves them where one side has more points than the other: the
    /// corner on the long side becomes a corner of the face across. Whether there were any.
    fn without_flat(&mut self, width: f64) -> bool {
        let (m, near) = (&self.mesh, self.places());
        let is_near = |t: &MeshTri| {
            let [a, b, c] = t.v.map(|v| m.pos[v as usize]);
            near.iter().any(|[p, q]| [[a, b], [b, c]].iter().any(|[a, b]| segment_distance(a, b, p, q).d <= NEAR_WIDTHS * width))
        };
        let mut todo: Vec<u32> = (0..m.tris.len() as u32).filter(|i| long_side(m, &m.tris[*i as usize].v).is_none_or(|x| x.1) && is_near(&m.tris[*i as usize])).collect();
        if todo.is_empty() {
            return false;
        }
        // The triangles as they change, each new one with the old one it is a piece of, and those at each edge.
        let mut tris: Vec<(u32, Option<MeshTri>)> = (0..).zip(m.tris.iter().cloned().map(Some)).collect();
        let mut at: HashMap<(u32, u32), Vec<u32>> = edge_uses(m).iter().map(|(k, l)| (*k, l.clone())).collect();
        let mut edit = Edit::default();
        let mut changed: BTreeSet<u32> = BTreeSet::new();
        let mut points: Vec<((u32, u32), u32)> = vec![];
        let mut waiting: HashSet<u32> = HashSet::new();
        while let Some(i) = todo.pop() {
            let (of, Some(t)) = &tris[i as usize] else { continue };
            let mut parts: Option<(u32, [MeshTri; 2])> = None;
            if let Some((k, flat)) = long_side(m, &t.v) {
                if !flat {
                    continue;
                }
                let [a, b, c] = [0, 1, 2].map(|j| t.v[(k + j) % 3]);
                let across: Vec<u32> = at.get(&key_of(a, b)).into_iter().flatten().copied().filter(|j| *j != i).collect();
                match across[..] {
                    [] => {}
                    [j] => {
                        let Some(u) = &tris[j as usize].1 else { continue };
                        // One that has no height either goes first, and this one again after it.
                        if long_side(m, &u.v).is_none_or(|x| x.1) {
                            if waiting.insert(i) {
                                todo.extend([i, j]);
                            }
                            continue;
                        }
                        // The face across runs its side the other way.
                        let Some(q) = (0..3).find(|q| u.v[*q] == b && u.v[(q + 1) % 3] == a) else { continue };
                        let to = |v: u32| sub(&m.pos[v as usize], &m.pos[b as usize]);
                        let share = dot(&to(c), &to(a)) / dot(&to(a), &to(a));
                        let [cb, ca, cd] = [0, 1, 2].map(|x| u.c[(q + x) % 3].clone());
                        let cc = Corner { pos: m.pos[c as usize], ..lerp_corner(&cb, &ca, share.clamp(0.0, 1.0)) };
                        let new = |v: [u32; 3], c: [Corner; 3]| MeshTri { v, c, attr: u.attr.clone(), face: NEW_FACE, quad_of: None, group: u.group };
                        let d = u.v[(q + 2) % 3];
                        parts = Some((j, [new([b, c, d], [cb, cc.clone(), cd.clone()]), new([c, a, d], [cc, ca, cd])]));
                        points.push((key_of(a, b), c));
                    }
                    _ => continue,
                }
            }
            changed.insert(*of);
            let mut take = |i: u32, tris: &mut Vec<(u32, Option<MeshTri>)>| {
                if let Some(t) = tris[i as usize].1.take() {
                    for k in 0..3 {
                        at.entry(key_of(t.v[k], t.v[(k + 1) % 3])).or_default().retain(|j| *j != i);
                    }
                }
            };
            take(i, &mut tris);
            if let Some((j, new)) = parts {
                let of = tris[j as usize].0;
                take(j, &mut tris);
                changed.insert(of);
                for t in new {
                    (0..3).for_each(|k| at.entry(key_of(t.v[k], t.v[(k + 1) % 3])).or_default().push(tris.len() as u32));
                    tris.push((of, Some(t)));
                }
            }
        }
        if changed.is_empty() {
            return false;
        }
        for (of, t) in tris.into_iter().filter(|x| changed.contains(&x.0)) {
            edit.new.entry(of).or_default().extend(t);
        }
        edit.done(&mut self.mesh);
        points.into_iter().for_each(|(e, v)| self.part(e, v));
        true
    }

    /// Edges under SNAP_FT that touch a picked one drawn together to a point. Whether there were any that could be.
    fn drawn_together(&mut self) -> bool {
        let mut changed = false;
        for _ in 0..ROUNDS {
            let mut ends: HashMap<u32, usize> = HashMap::new();
            self.edges.iter().flat_map(|e| e.0).for_each(|v| *ends.entry(v).or_insert(0) += 1);
            let m = &self.mesh;
            let mut short: BTreeSet<(u32, u32)> = BTreeSet::new();
            for t in m.tris.iter().filter(|t| t.v.iter().any(|v| ends.contains_key(v))) {
                for (a, b) in (0..3).map(|k| (t.v[k], t.v[(k + 1) % 3])) {
                    if a != b && (ends.contains_key(&a) || ends.contains_key(&b)) && distance(&m.pos[a as usize], &m.pos[b as usize]) < SNAP_FT {
                        short.insert(key_of(a, b));
                    }
                }
            }
            if short.is_empty() {
                break;
            }
            let around = Around::of(m);
            let mut edit = Edit::default();
            let mut now: HashMap<u32, u32> = HashMap::new();
            for (a, b) in short {
                // The point stays where more of the picked edges end.
                let count = |v: u32| ends.get(&v).copied().unwrap_or(0);
                let (keep, go) = if count(b) > count(a) { (b, a) } else { (a, b) };
                if [keep, go].iter().any(|v| around.round(*v).iter().any(|t| edit.has(*t))) {
                    continue;
                }
                let Some((tris, keep, go)) = [(keep, go), (go, keep)].into_iter().find_map(|(k, g)| Some((drawn(m, &around, k, g)?, k, g))) else { continue };
                edit.gone.extend(around.on(key_of(keep, go)));
                tris.into_iter().for_each(|(i, t)| edit.put(i, vec![t]));
                // What else is there is as it was, but no other edge may be drawn to it now.
                edit.busy.extend(around.round(keep));
                now.insert(go, keep);
            }
            if now.is_empty() {
                break;
            }
            edit.done(&mut self.mesh);
            let mut had = HashSet::new();
            let moved = |v: u32| now.get(&v).copied().unwrap_or(v);
            self.edges = self.edges.iter().map(|(e, i)| (e.map(moved), *i)).filter(|(e, _)| e[0] != e[1] && had.insert(key_of(e[0], e[1]))).collect();
            changed = true;
        }
        changed
    }
}

/// Which side of a triangle is its longest, and whether it has no height over that; None for one welded into a line.
fn long_side(m: &HullMesh, v: &[u32; 3]) -> Option<(usize, bool)> {
    if v[0] == v[1] || v[1] == v[2] || v[2] == v[0] {
        return None;
    }
    let p = v.map(|v| m.pos[v as usize]);
    let long = [0, 1, 2].map(|k| distance(&p[k], &p[(k + 1) % 3]));
    let k = (0..3).fold(0, |k, j| if long[j] > long[k] { j } else { k });
    Some((k, len(&cross(&sub(&p[1], &p[0]), &sub(&p[2], &p[0]))) <= MIN_EDGE_FT * long[k]))
}

/// The triangles round corner `go` as they are with it drawn to `keep` over the edge between the two. None where that would tie the
/// surface to itself, turn a triangle, make a blade of a thin plate, or move an open rim.
fn drawn(m: &HullMesh, around: &Around, keep: u32, go: u32) -> Option<Vec<(u32, MeshTri)>> {
    let at = |v: u32| m.pos[v as usize];
    let shared = around.on(key_of(keep, go));
    let beside = |v: u32| -> BTreeSet<u32> { around.round(v).iter().flat_map(|t| m.tris[*t as usize].v).filter(|w| *w != v).collect() };
    let (near, far) = (beside(keep), beside(go));
    let on_rim = far.iter().any(|w| *w != keep && around.on(key_of(go, *w)).len() == 1);
    if near.intersection(&far).count() != shared.len() || shared.len() > 2 || on_rim {
        return None;
    }
    let long = |v: u32, l: &BTreeSet<u32>| l.iter().map(|w| distance(&at(v), &at(*w))).fold(0.0, f64::max);
    if long(keep, &near).min(long(go, &far)) < LONG_BESIDE * distance(&at(keep), &at(go)) {
        return None;
    }
    let area = |v: [u32; 3]| {
        let [a, b, c] = v.map(at);
        cross(&sub(&c, &a), &sub(&b, &a))
    };
    // The sharp edges that will lead away from the point.
    let bends = |v: u32, w: u32| match around.on(key_of(v, w)) {
        [t, u] => dot(&unit(&area(m.tris[*t as usize].v)), &unit(&area(m.tris[*u as usize].v))) < cos(SHARP_DEG * DEG),
        _ => true,
    };
    let mut sharp: Vec<(u32, Vec3)> = vec![];
    for (v, l) in [(keep, &near), (go, &far)] {
        sharp.extend(l.iter().filter(|w| **w != keep && **w != go && bends(v, **w)).map(|w| (*w, unit(&sub(&at(*w), &at(keep))))));
    }
    if sharp.iter().enumerate().any(|(i, x)| sharp[..i].iter().any(|y| x.0 != y.0 && dot(&x.1, &y.1) > cos(BLADE_DEG * DEG))) {
        return None;
    }
    let slot = |t: &MeshTri, v: u32| t.v.iter().position(|w| *w == v);
    let mut out = vec![];
    for i in around.round(go).iter().filter(|i| !shared.contains(i)) {
        let t = &m.tris[*i as usize];
        let k = slot(t, go)?;
        let mut v = t.v;
        v[k] = keep;
        let (was, is) = (area(t.v), area(v));
        let longest = (0..3).map(|j| distance(&at(v[j]), &at(v[(j + 1) % 3]))).fold(0.0, f64::max);
        if len(&is) <= MIN_EDGE_FT * longest || (len(&was) > SNAP_FT * longest && dot(&unit(&was), &unit(&is)) < cos(TURN_DEG * DEG)) || dot(&was, &is) < 0.0 {
            return None;
        }
        // Its picture's place at the point is that of a triangle on the short edge that goes on in it.
        let own = &t.c[k];
        let mut c = t.c.clone();
        let next = shared.iter().map(|s| &m.tris[*s as usize]).find_map(|s| {
            let (g, p) = (&s.c[slot(s, go)?], &s.c[slot(s, keep)?]);
            same_picture(g, own).then(|| if same_carried(g, own) { p.clone() } else { Corner { normal: own.normal, ..p.clone() } })
        });
        c[k] = Corner { pos: at(keep), ..next.unwrap_or_else(|| own.clone()) };
        out.push((*i, MeshTri { v, c, attr: t.attr.clone(), face: NEW_FACE, quad_of: None, group: t.group }));
    }
    Some(out)
}

/// Triangles taken out of a mesh and others put in their place.
#[derive(Default)]
struct Edit {
    gone: BTreeSet<u32>,
    new: HashMap<u32, Vec<MeshTri>>,
    /// Those that stay as they are, but beside something changed.
    busy: HashSet<u32>,
    /// Those whose new triangles are each a face by itself.
    loose: BTreeSet<u32>,
}

impl Edit {
    fn has(&self, t: u32) -> bool {
        self.gone.contains(&t) || self.new.contains_key(&t) || self.busy.contains(&t)
    }

    fn put(&mut self, at: u32, tris: Vec<MeshTri>) {
        self.new.insert(at, tris);
    }

    /// Makes the change. What is left of a face is one face still, under a new number.
    fn done(mut self, m: &mut HullMesh) {
        let mut names: HashMap<u32, u32> = HashMap::new();
        for i in self.gone.iter().chain(self.new.keys()).copied().collect::<BTreeSet<u32>>() {
            let t = &mut m.tris[i as usize];
            let half = t.quad_of.take();
            if t.group == NO_GROUP {
                // Both halves of a quad, or the pieces of one triangle.
                let g = new_group();
                t.group = g;
                if let Some(o) = half {
                    m.tris[o as usize].group = g;
                }
            }
            if let Some(o) = half {
                m.tris[o as usize].quad_of = None;
            }
            names.entry(m.tris[i as usize].group).or_insert_with(new_group);
        }
        let mut now: Vec<Option<u32>> = Vec::with_capacity(m.tris.len());
        let old = std::mem::take(&mut m.tris);
        for (i, t) in (0..).zip(old) {
            now.push((!self.gone.contains(&i)).then_some(m.tris.len() as u32));
            if self.gone.contains(&i) {
                continue;
            }
            let group = names.get(&t.group).copied().unwrap_or(t.group);
            match self.new.remove(&i) {
                Some(l) => m.tris.extend(l.into_iter().map(|n| MeshTri { group: if self.loose.contains(&i) { NO_GROUP } else { group }, ..n })),
                None => m.tris.push(MeshTri { group, ..t }),
            }
        }
        for t in &mut m.tris {
            t.quad_of = t.quad_of.and_then(|q| now.get(q as usize).copied().flatten());
        }
    }
}

// ------------------------------------------------------------------ what was made, in figures

/// A place of an edge, by how far along it is, with the strip's width there.
struct Place {
    far: f64,
    at: Vec3,
    ft: f64,
    segments: u32,
    /// The edge ends here, and goes on as one that isn't beveled.
    stops: bool,
    /// The strip is on its way to a point here.
    runs_out: bool,
    /// How wide it could be here with nothing in its way: as asked for, but where it runs out to a point nearby.
    could: f64,
}

/// The links in runs: those that go on in each other are one edge to the eye. Each link in order, with whether the run goes
/// against it.
fn runs_of(g: &Graph) -> Vec<Vec<(usize, bool)>> {
    // The link that goes on where this one ends, with its end there.
    let next = |(l, end): (usize, usize)| {
        let n = &g.nodes[g.at[l][end]];
        let o = *n.links.iter().find(|o| **o != l).filter(|_| joint(n))?;
        Some((o, usize::from(g.links[o].ends[1] == n.v)))
    };
    let mut had = vec![false; g.links.len()];
    let mut out = vec![];
    for l in 0..g.links.len() {
        if had[l] {
            continue;
        }
        // Back to where it begins, or once round.
        let mut first = (l, 0);
        while let Some((o, there)) = next(first).filter(|x| x.0 != l) {
            first = (o, 1 - there);
        }
        let (mut run, mut here) = (vec![], Some(first));
        while let Some((l, end)) = here.filter(|x| !had[x.0]) {
            had[l] = true;
            run.push((l, end == 1));
            here = next((l, 1 - end));
        }
        out.push(run);
    }
    out
}

/// What was made of a part, to be told.
struct Told<'a> {
    work: &'a Work<'a>,
    made: &'a Made,
}

impl Told<'_> {
    /// `left`: edges that stay sharp for a reason of their own.
    fn told(&self, left: &[Vec<[u32; 2]>]) -> One {
        let (g, asked) = (&self.made.plan.graph, self.work.o.width);
        let of_edge: HashMap<(u32, u32), usize> = self.work.ready.edges.iter().chain(&self.work.ready.shared).map(|(e, i)| (key_of(e[0], e[1]), *i)).collect();
        let number = |e: &[u32; 2]| of_edge.get(&key_of(e[0], e[1])).copied();
        let mut crisp: Vec<Crisp> = left.iter().map(|l| self.sharp(l, CrispWhy::Place)).collect();
        let mut sharp: HashSet<usize> = left.iter().flatten().filter_map(number).collect();
        for (e, why) in g.left.iter().copied().chain(self.work.ready.shared.iter().map(|(e, _)| (*e, LeftWhy::ManyFaces))) {
            sharp.extend(number(&e));
            let why = match why {
                // Nothing is sharp there, and nothing stays so.
                LeftWhy::Flat => continue,
                LeftWhy::Shut => CrispWhy::NoRoom,
                LeftWhy::Short => CrispWhy::Short,
                _ => CrispWhy::Place,
            };
            crisp.push(self.sharp(&[e], why));
        }
        let (mut narrowed, mut least): (Vec<Narrowed>, Option<(f64, Vec3)>) = (vec![], None);
        let mut done: HashSet<usize> = HashSet::new();
        let mut narrow = 0;
        for run in runs_of(g) {
            let ends: Vec<[u32; 2]> = run.iter().map(|l| g.links[l.0].ends).collect();
            let own: HashSet<usize> = ends.iter().filter_map(number).collect();
            let places = self.places(&run);
            if places.iter().all(|p| p.ft <= 0.0) {
                crisp.push(self.sharp(&ends, CrispWhy::NoRoom));
                sharp.extend(own);
                continue;
            }
            // Of several that go on in each other one may have no strip at all.
            let has_strip = |l: &usize| self.made.plan.widths[*l].iter().any(|w| w.ft > 0.0);
            done.extend(run.iter().filter(|l| has_strip(&l.0)).filter_map(|l| number(&g.links[l.0].ends)));
            sharp.extend(own.iter().filter(|i| !done.contains(i)));
            // An edge that stays sharp in a part of it is told by that, and nothing more of it.
            let (gaps, others) = self.gaps(&run, &places);
            crisp.extend(gaps);
            let theirs = others.iter().filter_map(|(k, _)| number(&ends[*k])).collect::<HashSet<usize>>().len() as u32;
            let of_others = |p: &Place| others.iter().any(|(_, [from, to])| from - MIN_EDGE_FT <= p.far && p.far <= to + MIN_EDGE_FT);
            // What the strip has where it doesn't run out to a point: that it does is no lack of room.
            let level: Vec<&Place> = places.iter().filter(|p| p.ft > 0.0 && !p.runs_out && of_others(p)).collect();
            let Some(least_here) = level.iter().copied().min_by(|a, b| a.ft.total_cmp(&b.ft)) else { continue };
            let widest = level.iter().fold(0.0, |w: f64, p| w.max(p.ft));
            // A short edge that runs out is never as wide as asked for that alone.
            let full = widest >= NARROWS_SHARE * level.iter().fold(0.0, |w: f64, p| w.max(p.could));
            let (ft, segments) = if full {
                // Each place where it gets narrower and wide again.
                let dips = level.split(|p| p.ft >= NARROWS_SHARE * p.could.min(widest)).filter_map(|dip| dip.iter().min_by(|a, b| a.ft.total_cmp(&b.ft)));
                let before = narrow;
                for p in dips {
                    narrow += 1;
                    if least.is_none_or(|l| p.ft < l.0) {
                        least = Some((p.ft, p.at));
                    }
                }
                // In fewer segments only where a number was asked for: else it is Drydock's to choose.
                let most = level.iter().map(|p| p.segments).max().unwrap_or(1);
                if narrow > before || !self.work.o.round || self.work.o.segments.is_none_or(|n| f64::from(most) >= n) {
                    continue;
                }
                (asked, Some(f64::from(most)))
            } else {
                // One that runs evenly from a narrow corner to a wider one is told by its narrow end.
                (least_here.ft, None)
            };
            match narrowed.iter_mut().find(|n| n.segments == segments && (n.ft - ft).abs() <= (1.0 - FULL_SHARE) * ft) {
                Some(n) => n.edges += theirs,
                None => narrowed.push(Narrowed { at: least_here.at, edges: theirs, ft, segments }),
            }
        }
        // An edge that is sharp in a part of it counts among those made, and one that was drawn together to a point with its neighbors.
        let edges = (0..self.work.ready.asked).filter(|i| done.contains(i) || !sharp.contains(i)).count() as u32;
        let segments = self.made.strips.iter().flatten().flatten().map(|s| s.segments).max().unwrap_or(1).max(1);
        // The longest first: not all are told by name.
        crisp.sort_by(|a, b| b.length_ft.total_cmp(&a.length_ft));
        One { faces: self.made.faces.clone(), edges, segments: f64::from(segments), narrowed, least, narrow, crisp, flat: self.made.flat.clone() }
    }

    /// The widths along a run by their places.
    fn places(&self, run: &[(usize, bool)]) -> Vec<Place> {
        let (g, mut from) = (&self.made.plan.graph, 0.0);
        let mut out: Vec<Place> = vec![];
        for (l, turned) in run {
            let [a, b] = g.links[*l].ends.map(|v| self.work.pos(v));
            let long = distance(&a, &b);
            let mut own: Vec<Place> = self.made.plan.widths[*l].iter().map(|w| {
                let far = from + if *turned { long - w.at } else { w.at };
                Place { far, at: lerp(&a, &b, w.at / long), ft: w.ft, segments: w.segments, stops: false, runs_out: false, could: self.work.o.width }
            }).collect();
            if *turned {
                own.reverse();
            }
            // Where two links join both say the same.
            let again = out.last().is_some_and(|p| own[0].far - p.far <= MIN_EDGE_FT);
            out.extend(own.into_iter().skip(usize::from(again)));
            from += long;
        }
        let stops = |(l, turned): (usize, bool), last: bool| g.nodes[g.at[l][usize::from(turned != last)]].kind == NodeKind::Stop;
        let n = out.len();
        (out[0].stops, out[n - 1].stops) = (stops(run[0], false), stops(run[run.len() - 1], true));
        let none: Vec<f64> = out.iter().filter(|p| p.ft <= 0.0).map(|p| p.far).collect();
        for p in &mut out {
            p.could = none.iter().fold(p.could, |ft, far| ft.min(RUN_OUT * (p.far - far).abs()));
        }
        // From each place without a strip, both ways, as far as it widens as fast as only a strip does that runs out.
        let mut steep = [vec![false; n], vec![false; n]];
        for (way, steep) in steep.iter_mut().enumerate() {
            for k in 1..n {
                let (i, before) = if way == 0 { (k, k - 1) } else { (n - 1 - k, n - k) };
                let (a, b) = (&out[before], &out[i]);
                steep[i] = (a.ft <= 0.0 || steep[before]) && b.ft - a.ft >= RUNS_OUT * (b.far - a.far).abs();
            }
        }
        // Its far end is as wide as the strip is there, but where it runs out both ways at once.
        for i in 0..n {
            let on = |way: usize, next: Option<usize>| steep[way][i] && next.is_some_and(|k| k < n && steep[way][k]);
            out[i].runs_out = on(0, Some(i + 1)) || on(1, i.checked_sub(1)) || (steep[0][i] && steep[1][i]);
        }
        out
    }

    /// Where a run has no strip, but for a point at an end where it has to stop: each as far as the strip has less than the least width.
    /// And the edges of the run without such a stretch, each by its number there and from where to where it goes.
    fn gaps(&self, run: &[(usize, bool)], places: &[Place]) -> (Vec<Crisp>, Vec<(usize, [f64; 2])>) {
        let least = LEAST_SHARE * self.work.o.width;
        // From where to where along the run each of its edges goes.
        let mut from = 0.0;
        let edges: Vec<[f64; 2]> = run.iter().map(|(l, _)| {
            let [a, b] = self.made.plan.graph.links[*l].ends.map(|v| self.work.pos(v));
            from += distance(&a, &b);
            [from - distance(&a, &b), from]
        }).collect();
        let mut others: Vec<(usize, [f64; 2])> = edges.iter().copied().enumerate().collect();
        let n = places.len();
        let mut out = vec![];
        let mut i = 0;
        while i < n {
            let zeros = places[i..].iter().take_while(|p| p.ft <= 0.0).count();
            if zeros == 0 {
                i += 1;
                continue;
            }
            let (a, b) = (i, i + zeros - 1);
            i += zeros;
            if zeros == 1 && ((a == 0 && places[a].stops) || (b == n - 1 && places[b].stops)) {
                continue;
            }
            let reach = |from: &Place, to: Option<&Place>| to.map_or(0.0, |to| (to.far - from.far).abs() * (least / to.ft).min(1.0));
            let before = reach(&places[a], a.checked_sub(1).map(|k| &places[k]));
            let after = reach(&places[b], places.get(b + 1));
            let length_ft = places[b].far - places[a].far + before + after;
            let (first, last) = (places[a].far, places[b].far);
            let whole = edges.iter().any(|[lo, hi]| first <= lo + MIN_EDGE_FT && hi - MIN_EDGE_FT <= last);
            if whole || length_ft >= TOLD_SHARE * self.work.o.width {
                // A stretch that only comes up to an edge isn't in it; a single place where two edges meet is in both.
                let beside = if last - first > MIN_EDGE_FT { MIN_EDGE_FT } else { -MIN_EDGE_FT };
                others.retain(|(_, [lo, hi])| last.min(*hi) - first.max(*lo) <= beside);
                out.push(Crisp { at: lerp(&places[a].at, &places[b].at, 0.5), length_ft, why: CrispWhy::NoRoom });
            }
        }
        (out, others)
    }

    /// Edges that stay sharp, told by a place halfway along them and their length together.
    fn sharp(&self, edges: &[[u32; 2]], why: CrispWhy) -> Crisp {
        let places: Vec<[Vec3; 2]> = edges.iter().map(|e| e.map(|v| self.work.pos(v))).collect();
        let length_ft: f64 = places.iter().map(|[a, b]| distance(a, b)).sum();
        let mut left = length_ft / 2.0;
        let mut at = places.first().map_or([0.0; 3], |e| e[0]);
        for [a, b] in &places {
            let long = distance(a, b);
            if left <= long && long > 0.0 {
                at = lerp(a, b, left / long);
                break;
            }
            left -= long;
        }
        Crisp { at, length_ft, why }
    }
}
