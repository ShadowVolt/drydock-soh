// SPDX-License-Identifier: MIT
//! Continue from neighbors (texture/continue-uv.ts): faces a modeling tool made (a bevel's strip, push-pull's walls, a
//! fillet's strip, an extruded edge's quads, a bevel's corner patch) take UVs that carry on their textured neighbors'
//! texture, so no seam shows where they meet. Nothing here is ported from the game.
//!
//! The idea is a conformal fill with fixed boundary, as Blender's unwrap with pinned UVs: the new faces' corners shared
//! with a textured neighbor are pinned to that neighbor's UV there, LSCM lays the rest (Levy et al. 2002), and the
//! as-rigid-as-possible relax evens out the stretch with the pins held (lscm.rs). The pitfalls:
//! - Two neighbors whose UVs differ at a shared corner (a seam among the neighbors): each new face is pinned to the
//!   neighbor it shares an edge with, and the new faces are cut apart where their pins disagree, so a closed ring (a bevel
//!   round a tube) breaks at the neighbors' own seam and nowhere else.
//! - A neighbor of another texture (another palette slot) is no neighbor: its UVs mean another image.
//! - A flat-color neighbor (every UV 0) has no texture to carry on.
//! - A piece with fewer than two pinned corners has nothing to fix its scale or turn: it keeps its UVs.
//! - LSCM keeps the turning sense of each triangle as its winding faces; a texture laid mirrored to that (the game's own
//!   projections lay some that way) is solved mirrored, its u turned over and back, so the fill isn't torn.
//! - The neighbors' texels may be square, or a repeat the same feet both ways (the game's methods), or neither (a trim
//!   sheet). So each piece is solved through its own neighbors' map from feet to UV (uv_map.rs), as a chart is extended by
//!   the affine map of the triangles beside it.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::kernel::closest_on_tri;
use crate::format::clamp::FaceOf;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::js::jsmath::{cos, log};
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Columns, Mesh};
use crate::planned::Makers;
use crate::texture::charts::pos_key;
use crate::texture::pack_islands::tri_area;
use crate::texture::lscm::{arap_relax, find, lscm, mesh_of_faces, FlatMesh};
use crate::texture::surface_state::image_aspect;
use crate::texture::uv_map::{frames_of, resized, square_texel_map, unevenness, uv_map_of, Frames, UvMapOfResult};
use crate::vec3::{cross, distance_hypot, length_hypot, sub, Vec2, Vec3};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How uneven (uv_map.rs unevenness) the neighbors' map may be and still count as square texels on a square image: one side
/// 0.1% longer. Above what By Facing itself leaves (a face 2 degrees off its reference is laid 0.06% short) and what floats
/// round to on small faces far from the origin, so faces the game's methods laid count as even. Two scales this near each
/// other count as one.
pub const EVEN_MAP: f64 = 1e-3;

/// continue_uv's options: which faces pin (all when left out), and the image's width over its height (1 when left out).
#[derive(Default)]
pub struct ContinueOptions<'a> {
    pub from: Option<Box<dyn Fn(u32) -> bool + 'a>>,
    pub aspect: Option<f64>,
}

#[derive(Default)]
pub struct ContinueUVOnO<'a> {
    pub from: Option<Box<dyn Fn(u32) -> bool + 'a>>,
}

#[derive(Clone)]
pub struct ContinueUVOnResult {
    pub faces: Arc<Mesh>,
    pub continued: f64,
    pub skipped: f64,
}

/// Every UV 0: a flat-color face (paint only), with no texture to carry on.
fn flat(m: &Mesh, f: u32) -> bool {
    m.corners(f).all(|c| m.uv.at(c) == [0.0, 0.0])
}

fn slot_of(m: &Mesh, f: u32) -> Result<u8, SohError> {
    Ok(decode_face_attr(m.attr(f))?.tex_index.unwrap_or(0))
}

/// The places of a mesh's corners, by number: one for each posKey. An edge is its two places, the lesser text first.
struct Places {
    /// Each corner's place.
    of: Vec<u32>,
    text: Vec<String>,
    /// Where the made faces last have it.
    at: Vec<Vec3>,
}

type EdgeKey = (u32, u32);

impl Places {
    fn new(m: &Mesh) -> Places {
        let mut seen: HashMap<String, u32> = HashMap::new();
        let mut p = Places { of: Vec::with_capacity(m.corners_len()), text: vec![], at: vec![] };
        for at in m.shape.pos.view().iter() {
            let k = pos_key(at);
            let n = *seen.entry(k).or_insert_with_key(|k| {
                p.text.push(k.clone());
                p.at.push(*at);
                p.text.len() as u32 - 1
            });
            p.of.push(n);
        }
        p
    }

    fn edge(&self, a: u32, b: u32) -> EdgeKey {
        if self.text[a as usize] < self.text[b as usize] { (a, b) } else { (b, a) }
    }

    /// The three edges of a triangle.
    fn edges(&self, t: u32) -> [EdgeKey; 3] {
        let at = |k: u32| self.of[(3 * t + k % 3) as usize];
        [0, 1, 2].map(|k| self.edge(at(k), at(k + 1)))
    }
}

/// The face numbers a piece reads its map from: those it shares an edge with, and those it only touches at a corner.
#[derive(Default)]
struct Readers {
    edge: JsSet<u32>,
    touch: JsSet<u32>,
}

/// A piece's way from UV to the plane it is solved in, and back.
#[derive(Clone, Copy)]
struct Through {
    frames: Frames,
    flip: f64,
}

type Pins = JsMap<u32, Vec2>;

/// The new UVs of the faces `made` of `m`, a corner each, by face; a made face that keeps its UVs has none
/// (`continue_uv`).
fn lay(m: &Mesh, made: &[u32], from: &dyn Fn(u32) -> bool, aspect: f64) -> Result<Vec<(u32, Vec<Vec2>)>, SohError> {
    let mut mine: Vec<u32> = made.iter().copied().filter(|i| *i < m.faces()).collect();
    mine.sort_unstable();
    mine.dedup();
    if mine.is_empty() {
        return Ok(vec![]);
    }
    let is_made: HashSet<u32> = mine.iter().copied().collect();
    let pos = m.shape.pos.view();
    let mut places = Places::new(m);

    // The textured neighbors' corners by place: their UV, slot, and the face they belong to.
    struct Near {
        uv: Vec2,
        slot: u8,
        face: u32,
    }
    let mut near: HashMap<u32, Vec<Near>> = HashMap::new();
    // Each textured neighbor's edges, by place pair, so a made face can find the neighbor it shares an edge with.
    let mut edges_of: HashMap<EdgeKey, Vec<u32>> = HashMap::new();
    // Only what lies at the made faces' own places is ever asked for.
    let own_places: HashSet<u32> = mine.iter().flat_map(|f| m.corners(*f)).map(|c| places.of[c as usize]).collect();
    for i in 0..m.faces() {
        if is_made.contains(&i) || flat(m, i) || !from(i) {
            continue;
        }
        let slot = slot_of(m, i)?;
        for t in m.tris(i) {
            for (c, e) in (3 * t..3 * t + 3).zip(places.edges(t)) {
                let at = places.of[c as usize];
                if own_places.contains(&at) {
                    let uv = m.uv.at(c);
                    let l = near.entry(at).or_default();
                    if !l.iter().any(|x| x.face == i && x.uv == uv) {
                        l.push(Near { uv, slot, face: i });
                    }
                }
                if own_places.contains(&e.0) && own_places.contains(&e.1) {
                    let fs = edges_of.entry(e).or_default();
                    if !fs.contains(&i) {
                        fs.push(i);
                    }
                }
            }
        }
    }

    // Which way a pinning neighbor's texture turns against its winding: the sign of its UV area, by area.
    let sense_of = |i: u32| {
        let mut s = 0.0;
        for t in m.tris(i) {
            let [a, b, c] = [0, 1, 2].map(|k| m.uv.at(3 * t + k));
            s += (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
        }
        s
    };
    let mut turning = 0.0;
    // The same by made face, for each piece's own: of the neighbors it shares an edge with, and of those it only touches.
    let mut turn_of = vec![[0.0; 2]; mine.len()];
    // The pinning neighbors' texture scale: UV area over area in feet, summed, for the relax (which works in feet).
    let mut sources: JsSet<u32> = JsSet::new();
    // Each made face's pin at each of its places: the UV of the neighbor (same slot) sharing an edge with it, else any;
    // with that neighbor, and whether it shares an edge.
    struct Pin {
        uv: Vec2,
        face: u32,
        edge: bool,
    }
    let mut pin_of: Vec<HashMap<u32, Pin>> = Vec::with_capacity(mine.len());
    for (j, &f) in mine.iter().enumerate() {
        let slot = slot_of(m, f)?;
        let sharing: HashSet<u32> = m.tris(f).flat_map(|t| places.edges(t)).filter_map(|e| edges_of.get(&e)).flatten().copied().collect();
        let mut pins: HashMap<u32, Pin> = HashMap::new();
        for c in m.corners(f) {
            let at = places.of[c as usize];
            if pins.contains_key(&at) {
                continue;
            }
            let there = || near.get(&at).into_iter().flatten().filter(|x| x.slot == slot);
            if let Some(pick) = there().find(|x| sharing.contains(&x.face)).or_else(|| there().next()) {
                let edge = sharing.contains(&pick.face);
                pins.insert(at, Pin { uv: pick.uv, face: pick.face, edge });
                let s = sense_of(pick.face);
                turning += s;
                turn_of[j][usize::from(!edge)] += s;
                sources.add(pick.face);
            }
        }
        pin_of.push(pins);
    }

    // The made faces cut apart where two sharing an edge are pinned differently at one of its ends.
    let mut by_edge: JsMap<EdgeKey, Vec<usize>> = JsMap::new();
    for (j, &f) in mine.iter().enumerate() {
        for e in m.tris(f).flat_map(|t| places.edges(t)) {
            let l = by_edge.get_or_set(e, Vec::new);
            if !l.contains(&j) {
                l.push(j);
            }
        }
        for c in m.corners(f) {
            places.at[places.of[c as usize] as usize] = *pos.at(c);
        }
    }
    let pairs = |js: &[usize], test: &dyn Fn(usize, usize) -> bool| js.iter().any(|a| js.iter().any(|b| a < b && test(*a, *b)));
    let mut cut: JsSet<EdgeKey> = JsSet::new();
    for (e, js) in by_edge.iter() {
        let differ = |a: usize, b: usize| [e.0, e.1].iter().any(|p| pin_of[a].get(p).zip(pin_of[b].get(p)).is_some_and(|(x, y)| x.uv[0] != y.uv[0] || x.uv[1] != y.uv[1]));
        if pairs(js, &differ) {
            cut.add(*e);
        }
    }
    // Made faces meeting at a fold sharper than SMOOTH_CREASE_DEG are laid apart (push-pull's walls at a square corner).
    let normal_of = |f: u32| {
        let mut n = [0.0; 3];
        for [a, b, c] in pos.tris_of(m.tris(f)) {
            let x = cross(&sub(b, a), &sub(c, a));
            for k in 0..3 {
                n[k] += x[k];
            }
        }
        let l = Some(length_hypot(&n)).filter(|l| *l > 0.0).unwrap_or(1.0);
        [n[0] / l, n[1] / l, n[2] / l]
    };
    let normals: Vec<Vec3> = mine.iter().map(|f| normal_of(*f)).collect();
    let cos_fold = cos((SMOOTH_CREASE_DEG * PI) / 180.0);
    for (e, js) in by_edge.iter() {
        let folds = |a: usize, b: usize| (0..3).fold(0.0, |x, k| x + normals[a][k] * normals[b][k]) < cos_fold;
        if !cut.has(e) && pairs(js, &folds) {
            cut.add(*e);
        }
    }
    // A cut ending at a corner no neighbor pins (a rounded bevel's rows) runs on to the nearest pinned corner across the
    // made faces, along the shortest way between faces (Dijkstra over the edges two made faces share), so the pieces come
    // apart all the way across.
    let pinned: HashSet<u32> = pin_of.iter().flat_map(|p| p.keys().copied()).collect();
    let mut inner: HashMap<u32, Vec<(u32, EdgeKey, f64)>> = HashMap::new();
    for (e, js) in by_edge.iter() {
        if js.len() < 2 || cut.has(e) {
            continue;
        }
        let l = distance_hypot(&places.at[e.0 as usize], &places.at[e.1 as usize]);
        inner.entry(e.0).or_default().push((e.1, *e, l));
        inner.entry(e.1).or_default().push((e.0, *e, l));
    }
    let mut on_cut: HashSet<u32> = cut.iter().flat_map(|e| [e.0, e.1]).collect();
    for e0 in cut.iter().copied().collect::<Vec<_>>() {
        for start in [e0.0, e0.1] {
            if pinned.contains(&start) {
                continue;
            }
            // Dijkstra from the open end through corners no neighbor pins, to the first pinned corner or another cut. Of two
            // as near, the one met first: a distance is 0 or more, so its bits order it.
            let mut dist: HashMap<u32, (f64, usize)> = HashMap::from([(start, (0.0, 0))]);
            let mut via: HashMap<u32, (u32, EdgeKey)> = HashMap::new();
            let mut done: HashSet<u32> = HashSet::new();
            let mut open = BinaryHeap::from([Reverse((0u64, 0usize, start))]);
            let mut end = None;
            while let Some(Reverse((_, _, p))) = open.pop() {
                if !done.insert(p) {
                    continue;
                }
                if p != start && (pinned.contains(&p) || on_cut.contains(&p)) {
                    end = Some(p);
                    break;
                }
                let so_far = dist[&p].0;
                for (to, e, len) in inner.get(&p).into_iter().flatten() {
                    if cut.has(e) || done.contains(to) {
                        continue;
                    }
                    let d = so_far + len;
                    let met = dist.len();
                    if d < dist.get(to).map_or(f64::INFINITY, |x| x.0) {
                        let order = dist.entry(*to).and_modify(|x| x.0 = d).or_insert((d, met)).1;
                        via.insert(*to, (p, *e));
                        open.push(Reverse((d.to_bits(), order, *to)));
                    }
                }
            }
            let mut p = end;
            while let Some((from, e)) = p.filter(|p| *p != start).and_then(|p| via.get(&p)) {
                cut.add(*e);
                on_cut.extend([e.0, e.1]);
                p = Some(*from);
            }
        }
    }

    let cut: JsSet<String> = cut.iter().map(|e| format!("{}|{}", places.text[e.0 as usize], places.text[e.1 as usize])).collect();
    let whole = mesh_of_faces(m, &mine, Some(&cut));
    let (mesh, n) = (&whole.mesh, whole.mesh.pos.len() / 3);
    let corner: Vec<Vec<usize>> = whole.corner.iter().map(|ids| ids.iter().map(|i| *i as usize).collect()).collect();
    let mut pins: Pins = JsMap::new();
    for (j, &f) in mine.iter().enumerate() {
        for (c, id) in m.corners(f).zip(&corner[j]) {
            if let Some(p) = pin_of[j].get(&places.of[c as usize]) {
                pins.get_or_set(*id as u32, || p.uv);
            }
        }
    }
    // The pieces of the made faces' mesh, and how many distinct pinned places each has.
    let mut up: Vec<usize> = (0..n).collect();
    for t in mesh.tris.as_chunks::<3>().0 {
        for v in &t[1..] {
            let (a, b) = (find(&mut up, t[0] as usize), find(&mut up, *v as usize));
            if a != b {
                up[a.max(b)] = a.min(b);
            }
        }
    }
    let root: Vec<usize> = (0..n).map(|i| find(&mut up, i)).collect();
    let mut pin_count: HashMap<usize, HashSet<[u64; 2]>> = HashMap::new();
    for (id, uv) in pins.iter() {
        // -0 and 0 are one, as their text is.
        pin_count.entry(root[*id as usize]).or_default().insert(uv.map(|x| (x + 0.0).to_bits()));
    }
    let laid_ok = |id: usize| pin_count.get(&root[id]).is_some_and(|s| s.len() >= 2);
    if !pin_count.values().any(|s| s.len() >= 2) {
        return Ok(vec![]);
    }

    // A mirrored texture is solved with u turned over, and turned back after; the relax works in feet, so the pins are
    // taken to feet by the neighbors' scale and the result back to UVs.
    // Neighbors' scale, UV a foot: their UV area over their area in feet; None when they have none to read.
    let scale_of = |of: &JsSet<u32>| {
        let (mut uv_area, mut ft_area) = (0.0, 0.0);
        for i in of.iter() {
            // Triangle by triangle, as the halves of a face folded in UV would cancel.
            uv_area += m.tris(*i).fold(0.0, |a, t| {
                let [p, q, s] = [0, 1, 2].map(|k| m.uv.at(3 * t + k));
                a + tri_area(&p, &q, &s)
            });
            for [a, b, c] in pos.tris_of(m.tris(*i)) {
                ft_area += length_hypot(&cross(&sub(b, a), &sub(c, a))) / 2.0;
            }
        }
        (uv_area > 0.0 && ft_area > 0.0).then(|| (uv_area / ft_area).sqrt())
    };
    let k = scale_of(&sources).unwrap_or(1.0);
    // Each piece's pinning neighbors.
    let mut readers: JsMap<usize, Readers> = JsMap::new();
    for (j, &f) in mine.iter().enumerate() {
        for (c, id) in m.corners(f).zip(&corner[j]) {
            let Some(by) = pin_of[j].get(&places.of[c as usize]) else { continue };
            let l = readers.get_or_set(root[*id], Readers::default);
            if by.edge { &mut l.edge } else { &mut l.touch }.add(by.face);
        }
    }
    let read = |l: &Readers| {
        let of = |s: &JsSet<u32>| {
            let mut faces: Vec<u32> = s.iter().copied().collect();
            faces.sort_unstable();
            uv_map_of(m, &faces)
        };
        of(&l.edge).or_else(|| of(&l.touch))
    };
    let uv = if aspect == 1.0 {
        let flip = if turning < 0.0 { -1.0 } else { 1.0 };
        let mut uv = solve(mesh, &pins.iter().map(|(id, p)| (*id, [(flip * p[0]) / k, p[1] / k])).collect());
        for p in uv.iter_mut().flat_map(|uv| uv.as_chunks_mut::<2>().0) {
            *p = [flip * k * p[0], k * p[1]];
        }
        // The pieces that solve doesn't suit go through their own neighbors' map instead: those beside stretched or skewed
        // neighbors, or ones laid the other way round, and those whose neighbors' scale isn't the one all the pieces share
        // (k, an average over every pinning neighbor, those only touched at a corner too). The rest keep it.
        // Which way round a piece goes is read where its map is: on the neighbors it shares an edge with, else on those it
        // only touches.
        let mut turn: HashMap<usize, [f64; 2]> = HashMap::new();
        for (ids, t) in corner.iter().zip(&turn_of) {
            // A face with no corners is in no piece.
            if let Some(id) = ids.first() {
                let sum = turn.entry(root[*id]).or_default();
                (0..2).for_each(|k| sum[k] += t[k]);
            }
        }
        let mut odd: HashSet<usize> = HashSet::new();
        let plain = frames_of(&square_texel_map(1.0, k));
        let mut through: HashMap<usize, Through> = HashMap::new();
        for (r, l) in readers.iter() {
            let own = read(l);
            let [edge, touch] = turn.get(r).copied().unwrap_or_default();
            let way = if (if edge != 0.0 { edge } else { touch }) * flip < 0.0 { -flip } else { flip };
            let frames = match (own, scale_of(&l.edge).or_else(|| scale_of(&l.touch))) {
                (Some(own), _) if way != flip || unevenness(&own.map) > EVEN_MAP => {
                    odd.insert(*r);
                    frames_of(&own.map)
                }
                // Its scale measured as k is, on the neighbors it reads its map from, so a piece laid with others gets the
                // size it gets alone.
                (own, Some(size)) if !(log(size / k).abs() <= EVEN_MAP) => {
                    odd.insert(*r);
                    frames_of(&own.map_or_else(|| square_texel_map(1.0, size), |own| resized(&own.map, size)))
                }
                _ => plain,
            };
            through.insert(*r, Through { frames, flip: way });
        }
        let own = if odd.is_empty() { None } else { solve_through(mesh, &pins, &root, &through) };
        if let (Some(own), Some(uv)) = (own, &mut uv) {
            for i in (0..n).filter(|i| odd.contains(&root[*i])) {
                uv[2 * i..2 * i + 2].copy_from_slice(&own[2 * i..2 * i + 2]);
            }
        }
        uv
    } else {
        // Each piece through its own neighbors' map and turning sense.
        // With no neighbor to read, the size comes from how far apart the piece's pins lie, in UV against in feet.
        let root = &root;
        let size_by_pins = |r: usize| {
            let own = || pins.iter().filter(move |p| root[*p.0 as usize] == r);
            let square = frames_of(&square_texel_map(aspect, 1.0));
            fn spread<const N: usize>(ps: Vec<[f64; N]>) -> f64 {
                ps.iter().fold(0.0, |s, p| s + (0..N).fold(0.0, |a, i| a + (p[i] - ps[0][i]) * (p[i] - ps[0][i])))
            }
            let in_uv = spread(own().map(|(_, p)| square.to_feet(p[0], p[1])).collect());
            let in_feet = spread(own().map(|(id, _)| [0, 1, 2].map(|i| mesh.pos[3 * *id as usize + i])).collect());
            Some((in_uv / in_feet).sqrt()).filter(|s| *s > 0.0 && s.is_finite()).unwrap_or(k)
        };
        let through = readers
            .iter()
            .map(|(r, l)| {
                let own = read(l).unwrap_or_else(|| UvMapOfResult { map: square_texel_map(aspect, size_by_pins(*r)), mirrored: turning < 0.0 });
                (*r, Through { frames: frames_of(&own.map), flip: if own.mirrored { -1.0 } else { 1.0 } })
            })
            .collect();
        solve_through(mesh, &pins, root, &through)
    };
    let Some(uv) = uv else { return Ok(vec![]) };
    let laid = mine.iter().zip(&corner).filter(|(_, ids)| ids.iter().all(|i| laid_ok(*i)));
    Ok(laid.map(|(f, ids)| (*f, ids.iter().map(|i| pins.get(&(*i as u32)).copied().unwrap_or([uv[2 * i], uv[2 * i + 1]])).collect())).collect())
}

fn solve(mesh: &FlatMesh, held: &Pins) -> Option<Vec<f64>> {
    let first = lscm(mesh, held, None)?;
    Some(arap_relax(mesh, &first, held, None, None, None))
}

/// Every piece solved through its own map (`through`, by its root).
fn solve_through(mesh: &FlatMesh, pins: &Pins, root: &[usize], through: &HashMap<usize, Through>) -> Option<Vec<f64>> {
    let held = pins.iter().map(|(id, p)| {
        let m = &through[&root[*id as usize]];
        let q = m.frames.to_feet(p[0], p[1]);
        (*id, [m.flip * q[0], q[1]])
    });
    let mut x = solve(mesh, &held.collect())?;
    for (p, r) in x.as_chunks_mut::<2>().0.iter_mut().zip(root) {
        if let Some(m) = through.get(r) {
            *p = m.frames.to_uv(m.flip * p[0], p[1]);
        }
    }
    Some(x)
}

/// `m` with the laid faces' UVs, as the game's floats. A face laid is a new one, so its mapping hint goes.
fn with_laid(m: &Arc<Mesh>, mut laid: Vec<(u32, Vec<Vec2>)>) -> Arc<Mesh> {
    if laid.is_empty() {
        return m.clone();
    }
    laid.sort_by_key(|l| l.0);
    let mut c = Columns::of(m);
    c.uv = m.uv.set(laid.iter().flat_map(|(f, uvs)| m.corners(*f).zip(uvs.iter().map(|uv| uv.map(|x| f64::from(x as f32))))));
    c.set_hints(laid.iter().map(|l| (l.0, None)));
    c.finish(Some(m))
}

fn distinct(made: &[u32], faces: u32) -> Vec<u32> {
    let all: JsSet<u32> = made.iter().copied().filter(|i| *i < faces).collect();
    all.iter().copied().collect()
}

/// `faces` with the faces numbered `made` given UVs carrying on their textured neighbors' texture: each of their corners at
/// the place of a corner of a textured face not in `made` (one of the same palette slot, not flat color) is pinned to that
/// corner's UV (from a neighbor sharing an edge with the made face first); the made faces are cut apart where two of them
/// sharing an edge are pinned differently at its ends, or meet at a fold sharper than SMOOTH_CREASE_DEG (each side of a fold
/// is laid flat on its own, as on any textured box); each piece with two pinned places or more is laid by LSCM with its pins
/// held, then relaxed (arap_relax). UVs are stored as the game's floats. A made face in a piece with fewer than two pins
/// keeps its UVs and counts as `skipped`; `continued` counts the rest. With `o.from`, only the faces it passes pin
/// (push-pull's walls carry on the faces round the region, not the moved face, so they keep their true scale and their one
/// seam falls at the fold). `o.aspect` is the width over the height of the image they show. At 1, or left out, a piece whose
/// neighbors show square texels (within EVEN_MAP), laid the way round most of the pins are and at the scale all the pinning
/// neighbors average (as a single piece's always are), is solved in plain UV with the others like it. Otherwise each piece
/// is solved at the proportion of the neighbors that pin it, measured on their own faces: those it shares an edge with, else
/// those it only touches at a corner. Neighbors of one piece that disagree are averaged by their area (uv_map_of), and the
/// piece stays whole: every pin holds whatever the average, so no seam shows along any neighbor. Two pieces meeting at a fold
/// may come apart along it past the neighbors, when theirs differ in scale or proportion: each is laid at its own neighbors'.
/// Only a piece whose neighbors can't be read (no UV area, or too thin) is solved with the image's texels square.
pub fn continue_uv(faces: &Arc<Mesh>, made: &[u32], o: &ContinueOptions<'_>) -> Result<ContinueUVOnResult, SohError> {
    let laid = lay(faces, made, &|i| o.from.as_ref().is_none_or(|f| f(i)), o.aspect.unwrap_or(1.0))?;
    let (all, continued) = (distinct(made, faces.faces()).len(), laid.len());
    Ok(ContinueUVOnResult { faces: with_laid(faces, laid), continued: continued as f64, skipped: (all - continued) as f64 })
}

/// continue_uv on faces of design `d`, told the shape of the image each shows. Made faces on square images are laid as
/// continue_uv lays all the made faces together; those on images of each other shape in a run of their own (faces of two
/// shapes show two slots, so they never pin one another).
pub fn continue_uv_on(d: &Arc<Design>, faces: &Arc<Mesh>, made: &[u32], o: Option<&ContinueUVOnO<'_>>) -> Result<ContinueUVOnResult, SohError> {
    let from = |i: u32| o.and_then(|o| o.from.as_ref()).is_none_or(|f| f(i));
    let all = distinct(made, faces.faces());
    let mut groups: Vec<(f64, HashSet<u32>)> = vec![];
    for i in &all {
        let a = image_aspect(d, (&**faces, *i))?;
        match groups.iter_mut().find(|g| g.0 == a) {
            Some(g) => drop(g.1.insert(*i)),
            None => groups.push((a, HashSet::from([*i]))),
        }
    }
    let every: HashSet<u32> = all.iter().copied().collect();
    let mut laid = vec![];
    for (aspect, mine) in &groups {
        let run = if *aspect == 1.0 {
            lay(faces, &all, &from, 1.0)?
        } else {
            lay(faces, &mine.iter().copied().collect::<Vec<_>>(), &|i| !every.contains(&i) && from(i), *aspect)?
        };
        laid.extend(run.into_iter().filter(|l| mine.contains(&l.0)));
    }
    let continued = laid.len();
    Ok(ContinueUVOnResult { faces: with_laid(faces, laid), continued: continued as f64, skipped: (all.len() - continued) as f64 })
}

/// How far off the old surface, in feet, a face a tool gave back must lie to count as one it made (a bevel's strip, a
/// fillet's strip) rather than an old face trimmed or split in place..
pub const MADE_OFF_FT: f64 = 1e-4;

/// The faces of `after` (a tool's result on the faces `before`) that it made off the old surface: not one of `before`'s own
/// (one whose corners have the same places, normals and UVs: a tool that writes a normal makes a new face), and more than
/// MADE_OFF_FT from every triangle of `before`: its center, and the centers of its own triangles over more than half its
/// area. (The center of a bent face alone lies off its own triangles, though the face is where it was.) A face trimmed or
/// split in place keeps the UVs the tool read from the old surface; these are the ones with nothing to read there.
pub fn made_off_surface(before: &Arc<Mesh>, after: &Arc<Mesh>) -> Vec<u32> {
    if before.shape.pos.same(&after.shape.pos) && Arc::ptr_eq(&before.shape.topo, &after.shape.topo) && before.nrm.same(&after.nrm) && before.uv.same(&after.uv) {
        return vec![];
    }
    fn bits((m, f): FaceOf<'_>) -> Vec<u64> {
        let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
        m.corners(f).flat_map(|c| pos.at(c).iter().chain(nrm.at(c)).copied().chain(m.uv.at(c)).map(f64::to_bits)).collect()
    }
    let old: HashSet<Vec<u64>> = (0..before.faces()).map(|f| bits((before, f))).collect();
    let tris: Vec<[Vec3; 3]> = before.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect();
    let least = |t: &[Vec3; 3]| -> Vec3 { std::array::from_fn(|k| js_min(js_min(t[0][k], t[1][k]), t[2][k])) };
    let most = |t: &[Vec3; 3]| -> Vec3 { std::array::from_fn(|k| js_max(js_max(t[0][k], t[1][k]), t[2][k])) };
    // Triangles in cells by their boxes, so a center is tested against the few near it.
    let sizes = tris.iter().fold(0.0, |s, t| {
        let d = sub(&most(t), &least(t));
        s + js_max(js_max(d[0], d[1]), d[2])
    });
    let size = js_max(1e-3, sizes / js_max(1.0, tris.len() as f64));
    let key = |p: [f64; 3]| p.map(|x| (x + 0.0).to_bits());
    let mut cells: HashMap<[u64; 3], Vec<u32>> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        let lo = least(t).map(|x| ((x - MADE_OFF_FT) / size).floor());
        let hi = most(t).map(|x| ((x + MADE_OFF_FT) / size).floor());
        let steps = |k: usize| std::iter::successors(Some(lo[k]), |x| Some(x + 1.0)).take_while(move |x| *x <= hi[k]);
        for x in steps(0) {
            for y in steps(1) {
                for z in steps(2) {
                    cells.entry(key([x, y, z])).or_default().push(i as u32);
                }
            }
        }
    }
    let off = |f: &u32| {
        if old.contains(&bits((after, *f))) {
            return false;
        }
        let far = |p: &Vec3| {
            let near = cells.get(&key(p.map(|x| (x / size).floor())));
            !near.is_some_and(|l| l.iter().any(|i| distance_hypot(p, &closest_on_tri(p, &tris[*i as usize])) <= MADE_OFF_FT))
        };
        let mut area = 0.0;
        let mut c = [0.0; 3];
        for [a, b, d] in after.shape.pos.view().tris_of(after.tris(*f)) {
            let ar = length_hypot(&cross(&sub(b, a), &sub(d, a))) / 2.0;
            area += ar;
            for k in 0..3 {
                c[k] += ((a[k] + b[k] + d[k]) / 3.0) * ar;
            }
        }
        if !(area > 0.0) {
            return false;
        }
        far(&c.map(|x| x / area)) && {
            let off = after.shape.pos.view().tris_of(after.tris(*f)).fold(0.0, |s, [a, b, d]| {
                let middle: Vec3 = std::array::from_fn(|k| (a[k] + b[k] + d[k]) / 3.0);
                if far(&middle) { s + length_hypot(&cross(&sub(b, a), &sub(d, a))) / 2.0 } else { s }
            });
            off > area / 2.0
        }
    };
    (0..after.faces()).filter(off).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::fillet::fillet_faces;
    use crate::build::hull::fillet_trim::{FilletOptions, FilletRadius};
    use crate::mesh::MeshBuilder;

    /// A block between a lower and an upper outline of four corners, each anticlockwise from above, its UVs a repeat every 4 ft
    /// from above.
    fn block(low: [Vec3; 4], high: [Vec3; 4]) -> Arc<Mesh> {
        let mut faces = vec![[low[3], low[2], low[1], low[0]], high];
        faces.extend((0..4).map(|k| [low[k], low[(k + 1) % 4], high[(k + 1) % 4], high[k]]));
        let mut b = MeshBuilder::new(12, 6);
        for f in &faces {
            let n = crate::vec3::unit_div(&cross(&sub(&f[1], &f[0]), &sub(&f[2], &f[0])));
            for i in [0, 3, 2, 2, 1, 0] {
                b.corner(f[i], n, [f[i][0] / 4.0, f[i][1] / 4.0], &[0]);
            }
            b.face(2, &[0], &[], None);
        }
        b.finish(None)
    }
    fn square(half: f64, z: f64, turn: f64) -> [Vec3; 4] {
        [0.25, 0.75, 1.25, 1.75].map(|a| {
            let a = a * PI + turn;
            [half * 2f64.sqrt() * cos(a), half * 2f64.sqrt() * crate::js::jsmath::sin(a), z]
        })
    }
    /// A slab with one corner of its top raised, and a block standing in it whose sides rise at `slope` degrees.
    fn pair(raised: f64, slope: f64) -> [Arc<Mesh>; 2] {
        let mut top = square(8.0, 0.0, 0.0);
        top[0][2] = raised;
        let run = if slope == 90.0 { 0.0 } else { 1.5 };
        let high = if slope == 90.0 { 2.0 } else { run * crate::js::jsmath::sin(slope * PI / 180.0) / cos(slope * PI / 180.0) };
        // Down under the slab's top the sides go on, so that they meet it at their slope.
        let below = if slope == 90.0 { 0.0 } else { 1.5 };
        [block(square(8.0, -2.0, 0.0), top), block(square(3.0 + below, -high, 0.35), square(3.0 - run, high, 0.35))]
    }
    fn both(p: &[Arc<Mesh>; 2]) -> Arc<Mesh> {
        let mut b = MeshBuilder::new(24, 12);
        for m in p {
            b.copy_faces(m, 0..m.faces());
        }
        b.finish(None)
    }

    #[test]
    fn a_new_face_goes_the_way_round_of_the_neighbor_at_its_edge() {
        let mut b = MeshBuilder::new(6, 3);
        // A repeat every 4 ft left of the new face; past its far corner one every foot, laid the other way round.
        let quads: [(f64, f64, fn(f64, f64) -> Vec2); 3] = [(0.0, 0.0, |x, y| [x / 4.0, y / 4.0]), (1.0, 0.0, |_, _| [0.0, 0.0]), (2.0, 1.0, |x, y| [0.5 - (x - 2.0), 0.25 + y - 1.0])];
        for (x, y, uv) in quads {
            let c = [[x, y], [x, y + 1.0], [x + 1.0, y + 1.0], [x + 1.0, y]];
            for i in [0, 1, 2, 2, 3, 0] {
                b.corner([c[i][0], c[i][1], 0.0], [0.0, 0.0, 1.0], uv(c[i][0], c[i][1]), &[0]);
            }
            b.face(2, &[0], &[], None);
        }
        let r = continue_uv(&b.finish(None), &[1], &ContinueOptions::default()).unwrap();
        let at = r.faces.shape.pos.view();
        for c in r.faces.corners(1) {
            let ([x, y, _], uv) = (*at.at(c), r.faces.uv.at(c));
            assert!((uv[0] - x / 4.0).abs() < 1e-3 && (uv[1] - y / 4.0).abs() < 1e-3, "{x}, {y}: {uv:?}");
        }
    }

    #[test]
    fn a_bent_face_with_other_normals_isnt_new_and_a_fillets_strip_is() {
        // A face whose middle lies off its own two triangles, its normals written again as a fillet does.
        let [slab, _] = pair(0.3, 90.0);
        let mut c = Columns::of(&slab);
        c.nrm = slab.nrm.set((0..slab.corners_len() as u32).map(|v| (v, [0.6, 0.0, 0.8])));
        assert_eq!(made_off_surface(&slab, &c.finish(Some(&slab))), Vec::<u32>::new());
        let mut built = 0;
        for slope in [5.0, 10.0, 20.0, 45.0, 90.0] {
            for raised in [0.0, 0.3] {
                let p = pair(raised, slope);
                let old = both(&p);
                let tris: Vec<[Vec3; 3]> = old.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect();
                let far = |q: &Vec3| !tris.iter().any(|t| distance_hypot(q, &closest_on_tri(q, t)) <= MADE_OFF_FT);
                let Ok(r) = fillet_faces(&p[0], &p[1], &FilletOptions { radius: FilletRadius::Fixed(0.3), segments: Some(4.0), paint: None }, "fillet") else { continue };
                built += 1;
                let new: HashSet<u32> = made_off_surface(&old, &r.faces).into_iter().collect();
                assert!(!new.is_empty(), "{slope}, {raised}");
                for f in 0..r.faces.faces() {
                    let (mut area, mut mid, mut off) = (0.0, [0.0; 3], false);
                    for [a, b, d] in r.faces.shape.pos.view().tris_of(r.faces.tris(f)) {
                        let (ar, c): (f64, Vec3) = (length_hypot(&cross(&sub(b, a), &sub(d, a))), std::array::from_fn(|k| (a[k] + b[k] + d[k]) / 3.0));
                        area += ar;
                        (0..3).for_each(|k| mid[k] += c[k] * ar);
                        off |= far(&c);
                    }
                    // Its middle alone off the old surface: not new when each of its triangles lies on it, else new as ever.
                    if far(&mid.map(|x| x / area)) {
                        assert_eq!(new.contains(&f), off, "{slope}, {raised}: face {f}");
                    }
                }
            }
        }
        assert!(built >= 4, "{built} fillets built");
    }
}
