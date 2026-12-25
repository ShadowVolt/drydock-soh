// SPDX-License-Identifier: MIT
//! Which faces can be seen from outside (texture/visibility.ts), for unwrap for painting: a small orthographic z-buffer
//! swept from 26 directions round the picked parts (the cube's 6 faces, 12 edges and 8 corners), SWEEP_PX square each,
//! framed on their bounds. A face is seen when one of its triangles wins the depth test at a sample or more from any
//! direction, or, for a triangle smaller than a sample, when nothing lies in front of its middle. The texture layer sits
//! below render, so this is its own rasterizer, not the renderer's.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{PartId, StateId};
use crate::js::jsmath::hypot3;
use crate::js::jsnum::{js_max, js_min, js_round};
use crate::js::map::JsSet;
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::texture::uv::{resolve_selection, MeshSelection, UvSelection, UvSelectionInclude};
use crate::vec3::{box_of, cross, dot, unit_div_hypot, Bounds, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Samples added at each end of a row's stretch, against rounding.
const ROW_SLACK: f64 = 2.0;
/// A tile of samples whose deepest one is kept.
const TILE_PX: usize = 16;
/// Samples each way in one direction's picture.
pub const SWEEP_PX: usize = 512;

/// The 26 directions, each a unit vector.
pub fn sweep_directions() -> Vec<Vec3> {
    let mut out = vec![];
    for x in [-1.0, 0.0, 1.0] {
        for y in [-1.0, 0.0, 1.0] {
            for z in [-1.0, 0.0, 1.0] {
                if (x, y, z) != (0.0, 0.0, 0.0) {
                    let l = hypot3(x, y, z);
                    out.push([x / l, y / l, z / l]);
                }
            }
        }
    }
    out
}

/// The key seen_faces gives a face.
pub fn seen_key(part: PartId, state: Option<StateId>, face: u32) -> String {
    format!("{part}/{}/{face}", state.map_or_else(|| "-".to_owned(), |s| s.to_string()))
}

/// Two axes square to a direction and to each other.
fn basis_of(w: &Vec3) -> [Vec3; 2] {
    let t = if w[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let a = unit_div_hypot(&cross(w, &t));
    [a, cross(w, &a)]
}

type Tri = [Vec3; 3];

/// Triangles seen along a direction: x and y in the picture's plane, z away; with the box round them.
struct Projected {
    tris: Vec<Tri>,
    bounds: Bounds,
}

const EMPTY: Bounds = Bounds { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };

fn project(tris: &[Tri], [a, b]: &[Vec3; 2], w: &Vec3) -> Projected {
    let tris: Vec<Tri> = tris.iter().map(|t| t.map(|p| [dot(&p, a), dot(&p, b), dot(&p, w)])).collect();
    let bounds = box_of(tris.iter().flatten()).unwrap_or(EMPTY);
    Projected { tris, bounds }
}

fn together(a: &Bounds, b: &Bounds) -> Bounds {
    Bounds { min: std::array::from_fn(|k| js_min(a.min[k], b.min[k])), max: std::array::from_fn(|k| js_max(a.max[k], b.max[k])) }
}

/// Where a direction's samples lie, and its depths' tolerances.
#[derive(Clone, Copy)]
struct Frame {
    px: usize,
    x0: f64,
    y0: f64,
    k: f64,
    eps: f64,
    zslack: f64,
}

impl Frame {
    fn new(b: &Bounds, px: usize) -> Frame {
        let span = js_max(js_max(b.max[0] - b.min[0], b.max[1] - b.min[1]), 1e-9);
        let deep = b.max[2] - b.min[2];
        Frame { px, x0: b.min[0], y0: b.min[1], k: (px as f64 - 1.0) / span, eps: 1e-6 * js_max(deep, span) + 1e-9, zslack: 1e-7 * (deep + 1.0) }
    }

    fn placed(&self, t: &Tri) -> Placed {
        let x = t.map(|p| (p[0] - self.x0) * self.k);
        let y = t.map(|p| (p[1] - self.y0) * self.k);
        let most = self.px as f64 - 1.0;
        let range = |v: &[f64; 3]| [js_max(0.0, js_min(js_min(v[0], v[1]), v[2]).floor()), js_min(most, js_max(js_max(v[0], v[1]), v[2]).ceil())];
        Placed { xs: range(&x), ys: range(&y), x, y }
    }
}

/// A triangle in samples, and the samples its box covers.
struct Placed {
    x: [f64; 3],
    y: [f64; 3],
    xs: [f64; 2],
    ys: [f64; 2],
}

/// Goes through the samples a triangle covers, with its depth there; `each` says whether to stop, and so does the answer.
fn raster(t: &Tri, f: &Frame, mut each: impl FnMut(usize, f64) -> bool) -> bool {
    let Placed { x: [xa, xb, xc], y: [ya, yb, yc], xs, ys } = f.placed(t);
    let [za, zb, zc] = t.map(|p| p[2]);
    let dn = (xb - xa) * (yc - ya) - (xc - xa) * (yb - ya);
    if dn.abs() < 1e-12 {
        return false;
    }
    // Each weight is linear along a row of samples, so the samples a row can cover lie in one stretch: found from the three
    // weights' slopes, then every sample in it is tested.
    let (s1, s2) = ((yc - ya) / dn, -(yb - ya) / dn);
    let s0 = -s1 - s2;
    if !(ys[0] <= ys[1]) {
        return false;
    }
    for row in ys[0] as usize..=ys[1] as usize {
        let y = row as f64;
        let [mut xl, mut xh] = xs;
        let (c1, c2) = (-((xc - xa) * (y - ya)) / dn, ((xb - xa) * (y - ya)) / dn);
        let c0 = 1.0 - c1 - c2;
        for (s, c) in [(s0, c0), (s1, c1), (s2, c2)] {
            if s.abs() >= 1e-9 {
                let edge = xa + (-1e-9 - c) / s;
                if s > 0.0 {
                    xl = js_max(xl, edge.ceil() - ROW_SLACK);
                } else {
                    xh = js_min(xh, edge.floor() + ROW_SLACK);
                }
            }
        }
        if !(xl <= xh) {
            continue;
        }
        for col in xl as usize..=xh as usize {
            let x = col as f64;
            let l1 = ((x - xa) * (yc - ya) - (xc - xa) * (y - ya)) / dn;
            let l2 = ((xb - xa) * (y - ya) - (x - xa) * (yb - ya)) / dn;
            let l0 = 1.0 - l1 - l2;
            if l0 < -1e-9 || l1 < -1e-9 || l2 < -1e-9 {
                continue;
            }
            if each(row * f.px + col, l0 * za + l1 * zb + l2 * zc) {
                return true;
            }
        }
    }
    false
}

/// The nearest depth at each sample, over what `zbuf` holds.
fn fill(f: &Frame, zbuf: &mut [f64], s: &Projected) {
    for t in &s.tris {
        raster(t, f, |at, z| {
            if z < zbuf[at] {
                zbuf[at] = z;
            }
            false
        });
    }
}

/// The deepest sample of each tile of a depth picture.
fn deepest_of(zbuf: &[f64], px: usize) -> Vec<f64> {
    let tiles = px.div_ceil(TILE_PX);
    let mut deepest = vec![f64::NEG_INFINITY; tiles * tiles];
    for (y, row) in zbuf.chunks_exact(px).enumerate() {
        for (x, v) in row.iter().enumerate() {
            let t = &mut deepest[y / TILE_PX * tiles + x / TILE_PX];
            if *v > *t {
                *t = *v;
            }
        }
    }
    deepest
}

/// One direction's finished depths.
struct Depths {
    f: Frame,
    zbuf: Vec<f64>,
    deepest: Vec<f64>,
}

impl Depths {
    fn new(f: Frame, zbuf: Vec<f64>) -> Depths {
        Depths { deepest: deepest_of(&zbuf, f.px), f, zbuf }
    }

    /// Whether a triangle shows at a sample or more, or in its middle.
    fn shows(&self, t: &Tri) -> bool {
        let f = &self.f;
        let tiles = f.px.div_ceil(TILE_PX);
        let p = f.placed(t);
        // Deeper than anything held over its whole box: no sample can pass, so it is not scanned.
        let near = js_min(js_min(t[0][2], t[1][2]), t[2][2]) - f.zslack;
        let tile = |v: f64| (v / TILE_PX as f64).floor();
        let (tx, ty) = (p.xs.map(tile), p.ys.map(tile));
        let covered = tx[0] <= tx[1] && ty[0] <= ty[1] && {
            let over = |y: usize| (tx[0] as usize..=tx[1] as usize).all(|x| near > self.deepest[y * tiles + x] + f.eps);
            ty[1] >= 0.0 && tx[1] >= 0.0 && (ty[0] as usize..=ty[1] as usize).all(over)
        };
        if !covered && raster(t, f, |at, z| z <= self.zbuf[at] + f.eps) {
            return true;
        }
        // Smaller than a sample: seen when nothing lies in front of its middle there.
        let cx = js_round(((t[0][0] + t[1][0] + t[2][0]) / 3.0 - f.x0) * f.k);
        let cy = js_round(((t[0][1] + t[1][1] + t[2][1]) / 3.0 - f.y0) * f.k);
        let cz = (t[0][2] + t[1][2] + t[2][2]) / 3.0;
        let px = f.px as f64;
        cx >= 0.0 && cy >= 0.0 && cx < px && cy < px && cz <= self.zbuf[cy as usize * f.px + cx as usize] + f.eps
    }
}

fn empty(px: usize) -> Vec<f64> {
    vec![f64::INFINITY; px * px]
}

/// Which triangles are seen from direction `w` (they look along it), 1 each; those `skip` marks aren't asked.
pub fn seen_from(tris: &[[Vec3; 3]], w: &Vec3, px: usize, skip: Option<&[u8]>) -> Vec<u8> {
    if tris.is_empty() {
        return vec![];
    }
    let s = project(tris, &basis_of(w), w);
    let f = Frame::new(&s.bounds, px);
    let mut zbuf = empty(px);
    fill(&f, &mut zbuf, &s);
    let d = Depths::new(f, zbuf);
    s.tris.iter().enumerate().map(|(i, t)| u8::from(skip.is_none_or(|k| k[i] == 0) && d.shows(t))).collect()
}

/// Some meshes' faces: their triangles, each one's face, and which faces have been seen.
struct Faces {
    tris: Vec<Tri>,
    face: Vec<u32>,
    seen: Vec<bool>,
    /// Each face's key, for those picked.
    keys: Vec<Option<String>>,
}

impl Faces {
    fn new<'a>(list: impl Iterator<Item = &'a MeshSelection>) -> Faces {
        let mut out = Faces { tris: vec![], face: vec![], seen: vec![], keys: vec![] };
        for ms in list {
            let m: &Mesh = &ms.faces;
            let first = out.keys.len();
            out.keys.resize(first + m.faces() as usize, None);
            for i in &ms.picked {
                out.keys[first + *i as usize] = Some(seen_key(ms.part, ms.state, *i));
            }
            for f in 0..m.faces() {
                for t in m.shape.pos.view().tris_of(m.tris(f)) {
                    out.tris.push(t.map(|p| *p));
                    out.face.push(first as u32 + f);
                }
            }
        }
        out.seen = vec![false; out.keys.len()];
        out
    }

    fn look(&mut self, s: &Projected, d: &Depths) {
        for (t, f) in s.tris.iter().zip(&self.face) {
            let seen = &mut self.seen[*f as usize];
            *seen = *seen || d.shows(t);
        }
    }
}

/// One direction for the parts with no states and, one after another, each state's meshes among them. What the parts with
/// no states cover alone is drawn once for all the states that don't reach past it.
fn look_from(w: &Vec3, base: &mut Faces, others: &mut [Faces], px: usize) {
    let axes = basis_of(w);
    let pb = project(&base.tris, &axes, w);
    let mut shared: Option<Vec<f64>> = None;
    let mut one = |other: Option<&mut Faces>| {
        let po = other.as_ref().map(|o| project(&o.tris, &axes, w));
        let bounds = po.as_ref().map_or(pb.bounds, |o| together(&pb.bounds, &o.bounds));
        if pb.tris.is_empty() && po.as_ref().is_none_or(|o| o.tris.is_empty()) {
            return;
        }
        let f = Frame::new(&bounds, px);
        let from_base = || {
            let mut z = empty(px);
            fill(&f, &mut z, &pb);
            z
        };
        let mut zbuf = if !pb.tris.is_empty() && bounds == pb.bounds { shared.get_or_insert_with(from_base).clone() } else { from_base() };
        if let Some(o) = &po {
            fill(&f, &mut zbuf, o);
        }
        let d = Depths::new(f, zbuf);
        base.look(&pb, &d);
        if let (Some(o), Some(po)) = (other, &po) {
            o.look(po, &d);
        }
    };
    if others.is_empty() {
        one(None);
    }
    others.iter_mut().for_each(|o| one(Some(o)));
}

/// seenFaces(d, faces): the picked faces seen from outside their parts (sweep_directions, SWEEP_PX each), keys as seen_key
/// gives them. Only the picked parts stand in the way, each with all its faces; a part with states is looked at one state
/// at a time, with the parts that have none.
pub fn seen_faces(d: &Arc<Design>, sel: &[UvSelection]) -> Result<JsSet<String>, SohError> {
    let sel: Vec<UvSelection> = sel.iter().map(|s| UvSelection { include: Some(UvSelectionInclude::All), ..s.clone() }).collect();
    let meshes = resolve_selection(d, &sel, "seenFaces")?;
    let states: JsSet<StateId> = meshes.iter().filter_map(|m| m.state).collect();
    let mut base = Faces::new(meshes.iter().filter(|m| m.state.is_none()));
    let mut per: Vec<Faces> = states.iter().map(|s| Faces::new(meshes.iter().filter(|m| m.state == Some(*s)))).collect();
    for w in sweep_directions() {
        look_from(&w, &mut base, &mut per, SWEEP_PX);
    }
    let seen = |x: Faces| x.keys.into_iter().zip(x.seen).filter(|k| k.1).filter_map(|k| k.0).collect::<Vec<_>>();
    Ok(std::iter::once(base).chain(per).flat_map(seen).collect())
}
