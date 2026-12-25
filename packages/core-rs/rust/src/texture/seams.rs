// SPDX-License-Identifier: MIT
//! Texture seams: where two faces share an edge and the same palette slot, does the texture run on across it?
//!
//! The client draws a ship face's surface texture at the UVs stored at its corners, interpolated across the triangle,
//! with nothing projected or offset at draw time (OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.v.glsl:23
//! and 78: "Surface texture does not get offset"; OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:44-73 samples texSurface[slot] at them). So a texture runs
//! on across an edge exactly when the two faces give its ends the same UVs, or UVs a whole number of repeats apart (the
//! palette images repeat). This measures, for every edge two faces share, how far apart their UVs are at its ends once
//! whole repeats are taken off (the offset jump), and how much longer the edge is in one face's UVs than in the other's
//! (the scale jump).

// A comparison is written as the original has it: a NaN goes where it went.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::format::design::Design;
use crate::format::parts::{part_type_name, Part, PartBody, PartId};
use crate::js::jsmath::{acos, hypot2, hypot3};
use crate::js::jsnum::{js_max, js_min, js_round};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::texture::density::{one_uv, slot_of};
use crate::vec3::{cross, dot, lerp, sub, Vec2, Vec3};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// An offset jump smaller than this, in repeats of the texture, isn't counted: a hundredth of a tile (a choice).
pub const SEAM_OFFSET: f64 = 0.01;
/// A scale jump smaller than this share isn't counted (a choice).
pub const SEAM_SCALE: f64 = 0.02;

#[derive(Clone)]
pub struct Seam {
    pub a: SeamA,
    pub b: SeamB,
    pub slot: u8,
    /// The edge's ends.
    pub ends: [Vec3; 2],
    /// The larger of the two ends' UV differences, whole repeats taken off, in repeats.
    pub offset: f64,
    /// |la - lb| / max(la, lb), with l the edge's length in each face's UVs.
    pub scale: f64,
    /// The angle between the faces, in degrees: 0 when flat to each other, 90 at a square corner, 180 back to back.
    pub angle_deg: f64,
}

#[derive(Clone)]
pub struct SeamA {
    pub part: PartId,
    pub face: u32,
}

#[derive(Clone)]
pub struct SeamB {
    pub part: PartId,
    pub face: u32,
}

/// A position's key: equal within 1e-4 ft. (Its numbers are kept as bits, a -0 as 0.)
type Key = [u64; 3];

fn key(p: &Vec3) -> Key {
    p.map(|x| (js_round(x * 1e4) + 0.0).to_bits())
}

/// A textured face: its UV at each position, and its normal.
struct Side {
    part: PartId,
    face: u32,
    slot: u8,
    uv: HashMap<Key, Vec2>,
    n: Vec3,
}

/// An edge of a side.
#[derive(Clone, Copy)]
struct SideEdge {
    side: usize,
    a: Vec3,
    b: Vec3,
}

fn faces_shown(p: &Part) -> Option<&Arc<Mesh>> {
    let t = part_type_name(p.ty);
    if t.ends_with("Void") || t.starts_with("Path") || t == "Barrier" || t == "Decal" {
        return None;
    }
    match &p.body {
        PartBody::List { mesh, .. } => Some(mesh),
        PartBody::State(s) => s.meshes.iter().find(|m| m.state == s.current).or(s.meshes.first()).map(|m| &m.mesh),
        PartBody::Quad { .. } | PartBody::Path(_) => None,
    }
}

/// Every edge that two textured faces of the chosen parts (all when left out) share (one part or two, the same slot)
/// where the texture doesn't run on: an offset jump of SEAM_OFFSET or more, or a scale jump of SEAM_SCALE or more. A
/// face whose corners all hold one UV (painted flat color) isn't textured and is left out. Edges are matched by their
/// ends' positions along their lines, so an edge split on one side only (a T-junction) is compared over the stretch the
/// two share.
pub fn texture_seams(d: &Design, parts: Option<&dyn Fn(&Arc<Part>) -> bool>) -> Vec<Seam> {
    let mut sides: Vec<Side> = Vec::new();
    let mut edges: JsMap<(Key, Key), Vec<SideEdge>> = JsMap::new();
    for p in d.parts.iter() {
        if parts.is_some_and(|f| !f(p)) {
            continue;
        }
        let Some(m) = faces_shown(p) else { continue };
        let pos = m.shape.pos.view();
        for face in 0..m.faces() {
            if one_uv(m, face) {
                continue;
            }
            let uv = m.corners(face).map(|c| (key(pos.at(c)), m.uv.at(c))).collect();
            let [a, b, c] = pos.tri(m.tris(face).start);
            let n = cross(&sub(b, a), &sub(c, a));
            let l = match hypot3(n[0], n[1], n[2]) {
                l if l == 0.0 || l.is_nan() => 1.0,
                l => l,
            };
            let side = sides.len();
            sides.push(Side { part: p.id, face, slot: slot_of(m, face), uv, n: [n[0] / l, n[1] / l, n[2] / l] });
            // The face's outline: its triangles' edges that no other of its triangles has.
            let mut count: JsMap<(Key, Key), (Vec3, Vec3, u32)> = JsMap::new();
            for t in pos.tris_of(m.tris(face)) {
                for k in 0..3 {
                    let (a, b) = (t[k], t[(k + 1) % 3]);
                    let (ka, kb) = (key(a), key(b));
                    count.get_or_set((ka.min(kb), ka.max(kb)), || (*a, *b, 0)).2 += 1;
                }
            }
            for (k, (a, b, n)) in count.into_entries() {
                if n == 1 {
                    edges.get_or_set(k, Vec::new).push(SideEdge { side, a, b });
                }
            }
        }
    }
    // Edges are matched along their lines, so an edge one face splits and the other doesn't (a T-junction) is still
    // compared, over the stretch the two share.
    let mut lines: JsMap<[u64; 6], Vec<SideEdge>> = JsMap::new();
    for e in edges.values().flatten() {
        let v = sub(&e.b, &e.a);
        let l = hypot3(v[0], v[1], v[2]);
        if l < 1e-6 {
            continue;
        }
        let mut d = [v[0] / l, v[1] / l, v[2] / l];
        let k = if d[0].abs() > 1e-6 {
            d[0]
        } else if d[1].abs() > 1e-6 {
            d[1]
        } else {
            d[2]
        };
        if k < 0.0 {
            d = [-d[0], -d[1], -d[2]];
        }
        let t = dot(&e.a, &d);
        let foot = [e.a[0] - d[0] * t, e.a[1] - d[1] * t, e.a[2] - d[2] * t];
        let whole = |x: f64| (js_round(x * 1e3) + 0.0).to_bits();
        let line = [whole(d[0]), whole(d[1]), whole(d[2]), whole(foot[0]), whole(foot[1]), whole(foot[2])];
        lines.get_or_set(line, Vec::new).push(*e);
    }
    let mut out = Vec::new();
    for list in lines.values() {
        for (i, ea) in list.iter().enumerate() {
            for eb in &list[i + 1..] {
                if ea.side != eb.side && sides[ea.side].slot == sides[eb.side].slot {
                    out.extend(seam_between(ea, eb, &sides[ea.side], &sides[eb.side]));
                }
            }
        }
    }
    out
}

/// The seam where two edges on one line lie side by side; None where the texture runs on, or they share no stretch.
fn seam_between(ea: &SideEdge, eb: &SideEdge, a: &Side, b: &Side) -> Option<Seam> {
    let v = sub(&ea.b, &ea.a);
    let l = hypot3(v[0], v[1], v[2]);
    let d = [v[0] / l, v[1] / l, v[2] / l];
    let par = |p: &Vec3| dot(p, &d);
    let (a0, a1, b0, b1) = (par(&ea.a), par(&ea.b), par(&eb.a), par(&eb.b));
    let (lo, hi) = (js_max(js_min(a0, a1), js_min(b0, b1)), js_min(js_max(a0, a1), js_max(b0, b1)));
    if hi - lo < 1e-3 {
        return None;
    }
    let uv_at = |e: &SideEdge, s: &Side, t: f64| -> Option<Vec2> {
        let (ua, ub) = (s.uv.get(&key(&e.a))?, s.uv.get(&key(&e.b))?);
        let (t0, t1) = (par(&e.a), par(&e.b));
        let f = (t - t0) / (t1 - t0);
        Some([ua[0] + (ub[0] - ua[0]) * f, ua[1] + (ub[1] - ua[1]) * f])
    };
    let (ua, ub) = ([uv_at(ea, a, lo)?, uv_at(ea, a, hi)?], [uv_at(eb, b, lo)?, uv_at(eb, b, hi)?]);
    // Whole repeats off, the same at both ends (a jump of whole repeats along the edge still breaks it).
    let d0 = [ua[0][0] - ub[0][0], ua[0][1] - ub[0][1]];
    let d1 = [ua[1][0] - ub[1][0], ua[1][1] - ub[1][1]];
    let w = d0.map(js_round);
    let offset = js_max(js_max(js_max((d0[0] - w[0]).abs(), (d0[1] - w[1]).abs()), (d1[0] - w[0]).abs()), (d1[1] - w[1]).abs());
    let (la, lb) = (hypot2(ua[1][0] - ua[0][0], ua[1][1] - ua[0][1]), hypot2(ub[1][0] - ub[0][0], ub[1][1] - ub[0][1]));
    let scale = (la - lb).abs() / js_max(js_max(la, lb), 1e-12);
    if offset < SEAM_OFFSET && scale < SEAM_SCALE {
        return None;
    }
    let c = js_max(-1.0, js_min(1.0, dot(&a.n, &b.n)));
    let at = |t: f64| lerp(&ea.a, &ea.b, (t - a0) / (a1 - a0));
    Some(Seam {
        a: SeamA { part: a.part, face: a.face },
        b: SeamB { part: b.part, face: b.face },
        slot: a.slot,
        ends: [at(lo), at(hi)],
        offset,
        scale,
        angle_deg: (acos(c) * 180.0) / PI,
    })
}
