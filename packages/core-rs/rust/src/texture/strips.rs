// SPDX-License-Identifier: MIT
//! Wide faces divided lengthwise. A four-sided face whose two ends differ in width is drawn as two triangles, and a
//! texture that follows its sides is bent where they meet: straight panel lines zig-zag. Divided into strips along its
//! length, each strip's two triangles nearly agree. The face stays one face (a polygon of more triangles), so its
//! index, attributes and whatever lies over it are untouched; every corner added is on an edge it already had, and the
//! faces across those edges take the same corners, so nothing comes apart.

// A comparison is written as the original has it: a NaN goes where it went.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::format::errors::SohError;
use crate::given::OrAuto;
use crate::js::jsmath::acos;
use crate::js::jsnum::{fround, js_max, js_min};
use crate::js::map::JsMap;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::commands::{effect_uv_of, with_effect_uv};
use crate::planned::Makers;
use crate::texture::charts::{edges_by_keys, pos_key};
use crate::vec3::{cross, distance, dot, length, length_hypot, lerp, scale, sub, unit_recip_or_zero as unit, Vec2, Vec3};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The most strips a face is divided into.
pub const MAX_STRIPS: f64 = 16.0;
/// 'auto' divides a face until no strip bends a texture by more than this, in degrees.
pub const STRIP_BEND_DEG: f64 = 5.0;
/// No strip is narrower than this, in feet.
const MIN_STRIP_FT: f64 = 0.05;
/// How far off one plane, in feet, a face's corners may be: past it the strips would change its shape.
const FLAT_FT: f64 = 1e-3;

#[derive(Clone)]
pub struct StripsResult {
    pub faces: Arc<Mesh>,
    /// The faces divided, and into how many strips each.
    pub split: JsMap<u32, u32>,
    /// The other faces that took corners on their edges.
    pub fitted: Vec<f64>,
    /// Chosen faces left as they were, and why.
    pub left: Vec<StripsResultLeft>,
}

#[derive(Clone)]
pub struct StripsResultLeft {
    pub face: u32,
    pub why: String,
}

/// At most `max` triangles in the result, counted before any face is made; else `refuse(count)` is thrown.
pub struct TriangleLimit<'a> {
    pub max: f64,
    pub refuse: Box<dyn Fn(f64) -> SohError + 'a>,
}

/// A corner as it is worked with here.
#[derive(Clone)]
struct Vertex {
    pos: Vec3,
    uv: Vec2,
    normal: Vec3,
    trailer: Arc<[u8]>,
}

/// A four-sided face: its corners in order, the first two on one of the edges to divide, and whether its triangles meet
/// on corners 0 and 2 (else 1 and 3).
struct Quad {
    c: [Vertex; 4],
    diag02: bool,
}

/// A face's triangles.
fn tris_of(m: &Mesh, f: u32) -> Vec<[Vertex; 3]> {
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    let at = |c: u32| Vertex { pos: *pos.at(c), uv: m.uv.at(c), normal: *nrm.at(c), trailer: m.trailer(c).into() };
    m.tris(f).map(|t| [at(3 * t), at(3 * t + 1), at(3 * t + 2)]).collect()
}

/// A face's four corners in its triangles' way round, the first and third on the edge its triangles share; or why not.
fn quad_of(tris: &[[Vertex; 3]]) -> Result<[Vertex; 4], String> {
    let [t, u] = tris else {
        return Err(if tris.len() == 1 { "it is a triangle".to_owned() } else { format!("it has {} triangles, not two", tris.len()) });
    };
    let keys = |t: &[Vertex; 3]| [0, 1, 2].map(|k: usize| pos_key(&t[k].pos));
    let (tk, uk) = (keys(t), keys(u));
    let alone = |a: &[String; 3], b: &[String; 3]| -> Vec<usize> { (0..3).filter(|k| !b.contains(&a[*k])).collect() };
    let ([k], [other]) = (&alone(&tk, &uk)[..], &alone(&uk, &tk)[..]) else { return Err("its two triangles share no edge".to_owned()) };
    // From the first triangle: corner k is alone, so (k+1, k+2) is the shared edge.
    let ring = [t[(k + 2) % 3].clone(), t[*k].clone(), t[(k + 1) % 3].clone(), u[*other].clone()];
    let n = unit(&cross(&sub(&ring[1].pos, &ring[0].pos), &sub(&ring[2].pos, &ring[0].pos)));
    if dot(&sub(&ring[3].pos, &ring[0].pos), &n).abs() > FLAT_FT {
        return Err("its corners aren't in one plane".to_owned());
    }
    for q in 0..4 {
        let (a, b, c) = (&ring[q].pos, &ring[(q + 1) % 4].pos, &ring[(q + 2) % 4].pos);
        if !(dot(&cross(&sub(b, a), &sub(c, b)), &n) > 0.0) {
            return Err("it isn't convex".to_owned());
        }
    }
    Ok(ring)
}

/// The way u grows over triangle a, b, c whose corners have those u's.
fn growth(p: [&Vec3; 3], u: [f64; 3]) -> Vec3 {
    let (e1, e2) = (sub(p[1], p[0]), sub(p[2], p[0]));
    let (a, b, c) = (dot(&e1, &e1), dot(&e1, &e2), dot(&e2, &e2));
    let d = a * c - b * b;
    let (d1, d2) = (u[1] - u[0], u[2] - u[0]);
    let (x, y) = ((d1 * c - d2 * b) / d, (d2 * a - d1 * b) / d);
    [x * e1[0] + y * e2[0], x * e1[1] + y * e2[1], x * e1[2] + y * e2[2]]
}

/// The most, in degrees, the two triangles of any of `n` strips of a quad (0-1 and 3-2 divided) bend a texture that
/// follows its sides.
pub fn strip_bend(c: &[Vec3; 4], diag02: bool, n: f64) -> f64 {
    let mut most = 0.0;
    let mut k = 0.0;
    while k < n {
        let (a, b) = (lerp(&c[0], &c[1], k / n), lerp(&c[0], &c[1], (k + 1.0) / n));
        let (e, d) = (lerp(&c[3], &c[2], (k + 1.0) / n), lerp(&c[3], &c[2], k / n));
        let (g, h) = if diag02 {
            (growth([&a, &b, &e], [0.0, 1.0, 1.0]), growth([&a, &e, &d], [0.0, 1.0, 0.0]))
        } else {
            (growth([&a, &b, &d], [0.0, 1.0, 0.0]), growth([&b, &e, &d], [1.0, 1.0, 0.0]))
        };
        let cos = dot(&g, &h) / (length(&g) * length(&h));
        most = js_max(most, (acos(js_max(-1.0, js_min(1.0, cos))) * 180.0) / PI);
        k += 1.0;
    }
    most
}

/// A vertex a fraction `f` from `a` to `b`, at `pos`: its UVs (the surface's and the effect's) and normal between theirs.
fn between(a: &Vertex, b: &Vertex, f: f64, pos: Vec3) -> Vertex {
    let n = lerp(&a.normal, &b.normal, f);
    let l = length(&n);
    let same = (0..3).all(|k| a.normal[k] == b.normal[k]);
    let (ea, eb) = (effect_uv_of(&a.trailer), effect_uv_of(&b.trailer));
    // Effect intensity and glow: the nearer end's.
    let near = if f <= 0.5 { a } else { b };
    let effect = [ea[0] + f * (eb[0] - ea[0]), ea[1] + f * (eb[1] - ea[1])];
    Vertex {
        pos,
        uv: [fround(a.uv[0] + f * (b.uv[0] - a.uv[0])), fround(a.uv[1] + f * (b.uv[1] - a.uv[1]))],
        normal: if same || !(l > 0.0) { near.normal } else { scale(&n, length_hypot(&a.normal) / l) },
        trailer: with_effect_uv(&near.trailer, &effect).map_or_else(|| near.trailer.clone(), Arc::from),
    }
}

/// An edge's added corners, from the end whose key sorts first.
type Cuts = HashMap<String, Vec<Vec3>>;

/// An edge's key, and whether it runs the other way.
fn key_of(a: &Vec3, b: &Vec3) -> (String, bool) {
    let (p, q) = (pos_key(a), pos_key(b));
    if p < q { (format!("{p}|{q}"), false) } else { (format!("{q}|{p}"), true) }
}

/// The vertices added on the edge from `a` to `b`, in that order.
fn added(cuts: &Cuts, a: &Vertex, b: &Vertex) -> Vec<Vertex> {
    let (key, turned) = key_of(&a.pos, &b.pos);
    let Some(ps) = cuts.get(&key) else { return Vec::new() };
    let n = (ps.len() + 1) as f64;
    (0..ps.len()).map(|k| between(a, b, (k as f64 + 1.0) / n, ps[if turned { ps.len() - 1 - k } else { k }])).collect()
}

/// Triangle (a, b, c) with corners added on its edges (`ab` from a to b, and so on), as triangles the same way round.
fn fill([a, b, c]: [&Vertex; 3], ab: &[Vertex], bc: &[Vertex], ca: &[Vertex], out: &mut Vec<[Vertex; 3]>) {
    if ab.is_empty() && bc.is_empty() && ca.is_empty() {
        out.push([a.clone(), b.clone(), c.clone()]);
        return;
    }
    if bc.len() > ab.len() && bc.len() >= ca.len() {
        return fill([b, c, a], bc, ca, ab, out);
    }
    if ca.len() > ab.len() {
        return fill([c, a, b], ca, ab, bc, out);
    }
    // A fan from c over a-b; its two outer triangles take the other edges' corners.
    let row: Vec<&Vertex> = std::iter::once(a).chain(ab).chain([b]).collect();
    for k in 0..row.len() - 1 {
        fill([row[k], row[k + 1], c], &[], if k == row.len() - 2 { bc } else { &[] }, if k == 0 { ca } else { &[] }, out);
    }
}

/// The triangles fill makes of one triangle with `ab`, `bc` and `ca` corners added on its edges, counted the way fill
/// splits it, without making any.
fn fill_count(ab: usize, bc: usize, ca: usize) -> usize {
    if ab == 0 && bc == 0 && ca == 0 {
        return 1;
    }
    if bc > ab && bc >= ca {
        return fill_count(bc, ca, ab);
    }
    if ca > ab {
        return fill_count(ca, ab, bc);
    }
    (0..=ab).map(|k| fill_count(0, if k == ab { bc } else { 0 }, if k == 0 { ca } else { 0 })).sum()
}

/// `faces` with those `chosen` divided into strips along `axis`: `strips` of them, or with 'auto' as few as keep each
/// strip from bending a texture by STRIP_BEND_DEG (a face as wide at both ends stays whole). Faces end to end are
/// divided alike. A chosen face that isn't a flat four-sided one is left, and said so.
pub fn divide_lengthwise(faces: &Arc<Mesh>, chosen: &[u32], axis: &Vec3, strips: OrAuto, limit: Option<&TriangleLimit<'_>>) -> Result<StripsResult, SohError> {
    let dir = unit(axis);
    let mut left = Vec::new();
    let mut quads: JsMap<u32, Quad> = JsMap::new();
    let mut want: HashMap<u32, f64> = HashMap::new();
    for &i in chosen {
        let r = match quad_of(&tris_of(faces, i)) {
            Ok(r) => r,
            Err(why) => {
                left.push(StripsResultLeft { face: i, why });
                continue;
            }
        };
        let run = |a: usize, b: usize| dot(&unit(&sub(&r[b].pos, &r[a].pos)), &dir).abs();
        let diag02 = run(0, 1) + run(3, 2) <= run(1, 2) + run(0, 3);
        let [r0, r1, r2, r3] = r;
        let c = if diag02 { [r0, r1, r2, r3] } else { [r1, r2, r3, r0] };
        let ps = [c[0].pos, c[1].pos, c[2].pos, c[3].pos];
        let (one, two) = (distance(&ps[1], &ps[0]), distance(&ps[2], &ps[3]));
        let most = js_max(1.0, js_min(MAX_STRIPS, (js_min(one, two) / MIN_STRIP_FT).floor()));
        if !(js_max(one, two) > 0.0) {
            continue;
        }
        let n = match strips {
            OrAuto::Auto => {
                let mut n = 1.0;
                while n < most && strip_bend(&ps, diag02, n) > STRIP_BEND_DEG {
                    n += 1.0;
                }
                n
            }
            OrAuto::Is(x) => js_min(x, most),
        };
        quads.set(i, Quad { c, diag02 });
        want.insert(i, n);
    }
    // Faces that share a divided edge take the same strips.
    fn find(up: &HashMap<u32, u32>, mut i: u32) -> u32 {
        while let Some(r) = up.get(&i) {
            i = *r;
        }
        i
    }
    let mut up: HashMap<u32, u32> = HashMap::new();
    let mut owner: HashMap<String, u32> = HashMap::new();
    for (&i, q) in quads.iter() {
        for (a, b) in [(0, 1), (3, 2)] {
            let o = *owner.entry(key_of(&q.c[a].pos, &q.c[b].pos).0).or_insert(i);
            let (x, y) = (find(&up, i), find(&up, o));
            if x != y {
                up.insert(x, y);
            }
        }
    }
    let mut most: HashMap<u32, f64> = HashMap::new();
    for i in quads.keys() {
        let m = most.entry(find(&up, *i)).or_insert(1.0);
        *m = js_max(*m, want[i]);
    }
    let mut cuts: Cuts = HashMap::new();
    let mut split: JsMap<u32, u32> = JsMap::new();
    for (&i, q) in quads.iter() {
        let n = most[&find(&up, i)];
        if n < 2.0 {
            continue;
        }
        split.set(i, n as u32);
        for (a, b) in [(0, 1), (3, 2)] {
            let (key, turned) = key_of(&q.c[a].pos, &q.c[b].pos);
            let (p, r) = if turned { (&q.c[b].pos, &q.c[a].pos) } else { (&q.c[a].pos, &q.c[b].pos) };
            cuts.entry(key).or_insert_with(|| (1..n as u32).map(|k| lerp(p, r, f64::from(k) / n)).collect());
        }
    }
    if cuts.is_empty() && limit.is_none_or(|l| faces.shape.topo.start[faces.faces() as usize] as f64 <= l.max) {
        return Ok(StripsResult { faces: faces.clone(), split, fitted: Vec::new(), left });
    }
    // Face i's triangles once divided (its own when it isn't), before its neighbors' corners are added.
    let stripped = |i: u32| -> Vec<[Vertex; 3]> {
        let (Some(&n), Some(Quad { c, diag02 })) = (split.get(&i), quads.get(&i)) else { return tris_of(faces, i) };
        let side = |a: usize, b: usize| -> Vec<Vertex> { std::iter::once(c[a].clone()).chain(added(&cuts, &c[a], &c[b])).chain([c[b].clone()]).collect() };
        let (near, far) = (side(0, 1), side(3, 2));
        (0..n as usize)
            .flat_map(|k| {
                let [a, b, e, d] = [&near[k], &near[k + 1], &far[k + 1], &far[k]].map(Vertex::clone);
                if *diag02 { [[a.clone(), b, e.clone()], [a, e, d]] } else { [[a, b.clone(), d.clone()], [b, e, d]] }
            })
            .collect()
    };
    let all: Vec<Vec<[Vertex; 3]>> = (0..faces.faces()).map(stripped).collect();
    if let Some(limit) = limit {
        // The result counted before any face is made: a split can multiply a face's triangles by up to MAX_STRIPS, and
        // fill adds more where a neighbor's corners land on an edge.
        let cuts_on = |a: &Vertex, b: &Vertex| cuts.get(&key_of(&a.pos, &b.pos).0).map_or(0, Vec::len);
        let count: usize = all.iter().flatten().map(|[a, b, c]| fill_count(cuts_on(a, b), cuts_on(b, c), cuts_on(c, a))).sum();
        if count as f64 > limit.max {
            return Err((limit.refuse)(count as f64));
        }
    }
    let mut fitted: Vec<f64> = Vec::new();
    let mut out = MeshBuilder::new(all.iter().map(Vec::len).sum(), all.len());
    let mut full: Vec<[Vertex; 3]> = Vec::new();
    for (i, tris) in (0..faces.faces()).zip(&all) {
        // Corners its neighbors' strips put on its edges.
        full.clear();
        for [a, b, c] in tris {
            fill([a, b, c], &added(&cuts, a, b), &added(&cuts, b, c), &added(&cuts, c, a), &mut full);
        }
        let whole = !split.has(&i);
        if whole && full.len() == tris.len() {
            out.copy_face(faces, i);
            continue;
        }
        if whole {
            fitted.push(f64::from(i));
        }
        // A polygon of these triangles, with their outline.
        for v in full.iter().flatten() {
            out.corner(v.pos, v.normal, v.uv, &v.trailer);
        }
        let keys: Vec<Vec<String>> = full.iter().map(|t| t.iter().map(|v| pos_key(&v.pos)).collect()).collect();
        let edges: Vec<[u8; 48]> = edges_by_keys(full.len(), |t, c| full[t][c].pos, &keys)
            .iter()
            .map(|e| {
                let mut b = [0; 48];
                for (at, x) in b.as_chunks_mut::<8>().0.iter_mut().zip(e.a.iter().chain(&e.b)) {
                    *at = x.to_be_bytes();
                }
                b
            })
            .collect();
        out.face(3, faces.attr(i), &edges, faces.hint(i));
        out.as_in(faces, i);
    }
    Ok(StripsResult { faces: out.finish(Some(faces)), split, fitted, left })
}
