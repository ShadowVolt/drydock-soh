// SPDX-License-Identifier: MIT
//! How faces' UVs map feet (texture/uv-map.ts): the stretch and skew of the affine map from each triangle's own plane to
//! UV, read on the faces themselves, and averaged over several. Continue from neighbors and live unwrap solve in feet and
//! come back to UV through it, so new UVs keep the proportion the old ones have, whatever it is. Nothing here is ported
//! from the game. A map is a symmetric 2 x 2 matrix [[a, b], [b, c]], as [a, b, c].
//!
//! The faces are some of one mesh's, by their numbers.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::companion::surface_uv::{PIN_FT, PIN_UV};
use crate::js::jsmath::{atan2, cos, exp, hypot2, log, sin};
use crate::js::jsnum::{js_max, js_min};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::texture::charts::pos_key;
use crate::texture::lscm::{find, rest_of, FlatMesh};
use crate::vec3::{cross, dot, length, sub, unit_div, Segment, Vec2, Vec3};
use std::f64::consts::PI;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A triangle thinner than this (its height over its longest side), in feet or in UV, isn't read: its map is mostly the
/// rounding of its corners.
pub const MAP_MIN_THIN: f64 = 1e-4;

#[derive(Clone, Copy)]
pub struct UvMapOfResult {
    pub map: Vec3,
    pub mirrored: bool,
}

#[derive(Clone, Copy)]
pub struct HandsHeldResult {
    pub wound: bool,
    pub turned: bool,
}

#[derive(Clone)]
pub struct FoldInResult {
    pub over: Vec<u8>,
    pub frame: Vec3,
}

/// A triangle's places and UVs.
struct Tri {
    pos: [Vec3; 3],
    uv: [Vec2; 3],
}

fn tris_of<'a>(m: &'a Mesh, faces: &'a [u32]) -> impl Iterator<Item = Tri> + 'a {
    let pos = m.shape.pos.view();
    faces.iter().flat_map(|f| m.tris(*f)).map(move |t| Tri { pos: pos.tri(t).map(|p| *p), uv: [0, 1, 2].map(|k| m.uv.at(3 * t + k)) })
}

/// `f` of the symmetric matrix `m`, taken on its eigenvalues.
fn sym_fn(m: &Vec3, f: fn(f64) -> f64) -> Vec3 {
    let (h, half) = ((m[0] + m[2]) / 2.0, (m[0] - m[2]) / 2.0);
    let d = (half * half + m[1] * m[1]).sqrt();
    if !(d > 0.0) {
        return [f(h), 0.0, f(h)];
    }
    let (hi, lo) = (f(h + d), f(h - d));
    let (mid, k) = ((hi + lo) / 2.0, (hi - lo) / (2.0 * d));
    [mid + k * half, k * m[1], mid - k * half]
}

struct TriMap {
    log: Vec3,
    area: f64,
    turns: bool,
}

/// A triangle's map, as the logarithm of J Jt (J takes feet in its plane to UV), with its area in feet and whether its UVs
/// turn as it winds; None when it can't be read (no area in feet or UV, or thinner than MAP_MIN_THIN).
fn tri_map_of(t: &Tri) -> Option<TriMap> {
    let [s0, s1, s2] = &t.uv;
    let (e, g) = (sub(&t.pos[1], &t.pos[0]), sub(&t.pos[2], &t.pos[0]));
    let (ee, gg, eg) = (dot(&e, &e), dot(&g, &g), dot(&e, &g));
    let n = cross(&e, &g);
    let cross2 = dot(&n, &n);
    let crossed = cross2.sqrt();
    if !(crossed > MAP_MIN_THIN * js_max(js_max(ee, gg), ee + gg - 2.0 * eg)) {
        return None;
    }
    let (u1, v1, u2, v2) = (s1[0] - s0[0], s1[1] - s0[1], s2[0] - s0[0], s2[1] - s0[1]);
    if !((u1 * v2 - u2 * v1).abs() > MAP_MIN_THIN * uv_long(u1, v1, u2, v2)) {
        return None;
    }
    let l = sym_fn(
        &[
            (u1 * u1 * gg - 2.0 * u1 * u2 * eg + u2 * u2 * ee) / cross2,
            (u1 * v1 * gg - (u1 * v2 + u2 * v1) * eg + u2 * v2 * ee) / cross2,
            (v1 * v1 * gg - 2.0 * v1 * v2 * eg + v2 * v2 * ee) / cross2,
        ],
        log,
    );
    l.iter().all(|x| x.is_finite()).then_some(TriMap { log: l, area: crossed / 2.0, turns: u1 * v2 - u2 * v1 > 0.0 })
}

/// The square of the longest side of a triangle in UV.
fn uv_long(u1: f64, v1: f64, u2: f64, v2: f64) -> f64 {
    js_max(js_max(u1 * u1 + v1 * v1, u2 * u2 + v2 * v2), (u2 - u1) * (u2 - u1) + (v2 - v1) * (v2 - v1))
}

/// The map of the faces, as tri_map_of gives a triangle's, averaged over their triangles by area in feet; None when none
/// can be read. Averaged as logarithms, one stretched sliver can't outweigh the rest, and a stretch one way balances the
/// same stretch the other way. The map holds no turn and no mirroring; `mirrored` says most of the area read is laid
/// against its winding (more than half by a hair, so rounding never decides for an island folded in two equal halves).
pub fn uv_map_of(m: &Mesh, faces: &[u32]) -> Option<UvMapOfResult> {
    let (mut w, mut a, mut b, mut c, mut turn) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for t in tris_of(m, faces) {
        let Some(m) = tri_map_of(&t) else { continue };
        w += m.area;
        turn += if m.turns { m.area } else { -m.area };
        a += m.log[0] * m.area;
        b += m.log[1] * m.area;
        c += m.log[2] * m.area;
    }
    (w > 0.0).then(|| UvMapOfResult { map: [a / w, b / w, c / w], mirrored: turn < -1e-9 * w })
}

/// How far map `m` is from the same scale both ways: the logarithm of its longest stretch over its shortest (0: a foot is
/// as long in u as in v, square to each other).
pub fn unevenness(m: &Vec3) -> f64 {
    hypot2((m[0] - m[2]) / 2.0, m[1])
}

/// The most unevenness rounding alone can give a triangle: a float's step at its corners' places over its height in feet,
/// and at their UVs over its height in UV. A speck far from the origin reads as skewed by that much, however it was laid.
fn rounding_of(t: &Tri) -> f64 {
    fn over<const N: usize>(ps: &[[f64; N]; 3]) -> f64 {
        let side = |i: usize, j: usize| -> [f64; N] { std::array::from_fn(|k| ps[i][k] - ps[j][k]) };
        let sq = |x: &[f64; N], y: &[f64; N]| x.iter().zip(y).fold(0.0, |s, (v, w)| s + v * w);
        let (a, b, c) = (side(1, 0), side(2, 0), side(2, 1));
        let (aa, bb, cc, ab) = (sq(&a, &a), sq(&b, &b), sq(&c, &c), sq(&a, &b));
        let height = (js_max(0.0, aa * bb - ab * ab) / js_max(js_max(aa, bb), cc)).sqrt();
        let most = ps.iter().flatten().fold(f64::NEG_INFINITY, |m, x| js_max(m, x.abs()));
        (f64::from(f32::EPSILON) * most) / height
    }
    over(&t.pos) + over(&t.uv)
}

/// The skew rounding alone can give the faces, as unevenness measures it: rounding_of averaged over their triangles that
/// can be read, by area.
pub fn rounding_skew(m: &Mesh, faces: &[u32]) -> f64 {
    let (mut sum, mut area) = (0.0, 0.0);
    for t in tris_of(m, faces) {
        let Some(x) = tri_map_of(&t) else { continue };
        sum += x.area * rounding_of(&t);
        area += x.area;
    }
    if area > 0.0 { sum / area } else { 0.0 }
}

/// Which way a triangle's UVs turn against its winding: 1 as it winds, -1 mirrored, 0 when its UVs have no area to tell by.
fn hand_of(t: &Tri) -> i8 {
    let [s0, s1, s2] = &t.uv;
    let (u1, v1, u2, v2) = (s1[0] - s0[0], s1[1] - s0[1], s2[0] - s0[0], s2[1] - s0[1]);
    let a = u1 * v2 - u2 * v1;
    if a.abs() > MAP_MIN_THIN * uv_long(u1, v1, u2, v2) { if a > 0.0 { 1 } else { -1 } } else { 0 }
}

/// How far apart maps `a` and `b` are: the logarithm of the most one stretches over the other, either way.
fn maps_apart(a: &Vec3, b: &Vec3) -> f64 {
    let d = sub(a, b);
    (((d[0] + d[2]) / 2.0).abs() + hypot2((d[0] - d[2]) / 2.0, d[1])) / 2.0
}

/// The directions a plane through every place of `line` and between the corners `plus` and `minus` may face, the surest
/// first: the design's axes, then square to the places themselves when they bend (a curved keel), then, for places on one
/// straight line, the middle of the directions that keep the two sets apart (a V's own middle, or a wall and floor's
/// bisector). The caller checks each one.
fn planes_through(line: &[Vec3], plus: &[Vec3], minus: &[Vec3]) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let farthest = |from: &Vec3, how: &dyn Fn(&Vec3) -> f64| -> Vec3 {
        let mut b = line[0];
        for p in line {
            if how(&sub(p, from)) > how(&sub(&b, from)) {
                b = *p;
            }
        }
        b
    };
    let o = farthest(&line[0], &|d| dot(d, d));
    let far = farthest(&o, &|d| dot(d, d));
    let along = unit_div(&sub(&far, &o));
    if !along.iter().all(|x| x.is_finite()) {
        return out;
    }
    let off = |d: &Vec3| {
        let k = dot(d, &along);
        [d[0] - k * along[0], d[1] - k * along[1], d[2] - k * along[2]]
    };
    let bend = off(&sub(&farthest(&o, &|d| dot(&off(d), &off(d))), &o));
    if length(&bend) > PIN_FT {
        out.push(unit_div(&cross(&along, &bend)));
    }
    // Seen along the line, every place is at its foot: the plane shows as a line through it, with `plus` to one side.
    let mut least = 0;
    for k in 1..3 {
        if along[k].abs() < along[least].abs() {
            least = k;
        }
    }
    let mut axis = [0.0; 3];
    axis[least] = 1.0;
    let x = unit_div(&cross(&along, &axis));
    let y = cross(&along, &x);
    let mut turns: Vec<f64> = vec![];
    for (ps, s) in [(plus, 1.0), (minus, -1.0)] {
        for p in ps {
            let d = sub(p, &o);
            let (a, b) = (s * dot(&d, &x), s * dot(&d, &y));
            if hypot2(a, b) > PIN_FT {
                turns.push(atan2(b, a));
            }
        }
    }
    turns.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    // All of them within half a turn (`minus` taken to the other side): the plane faces the middle of that half.
    let (mut gap, mut mid) = (-1.0, 0.0);
    for (i, a) in turns.iter().enumerate() {
        let next = turns.get(i + 1).copied().unwrap_or(turns[0] + 2.0 * PI);
        if next - a > gap {
            gap = next - a;
            mid = (a + next) / 2.0 + PI;
        }
    }
    if gap >= PI - 1e-6 {
        let (c, s) = (cos(mid), sin(mid));
        out.push([c * x[0] + s * y[0], c * x[1] + s * y[1], c * x[2] + s * y[2]]);
    }
    out
}

/// Which triangles of the faces (an island) lie on the mirrored side of a plane that parts those laid as they wind from
/// those laid mirrored: 1 for each there, in order; None when no plane does. The plane is read off the places where the two
/// hands meet: all of them lie on it, with one hand to each side. A hull and its mirror image whose UVs meet along the
/// center line are parted so, and so are a corner or a row pulled back over the line before it: fold_in tells them apart.
/// A far drag may turn a triangle over inside one half, so where no plane parts every triangle, each half is asked as a
/// whole (meeting_halves).
pub fn parted_hands(m: &Mesh, faces: &[u32]) -> Option<Vec<u8>> {
    let tris: Vec<Tri> = tris_of(m, faces).collect();
    let hands: Vec<i8> = tris.iter().map(hand_of).collect();
    if !hands.contains(&1) || !hands.contains(&-1) {
        return None;
    }
    parted(&tris, &hands).or_else(|| parted(&tris, &meeting_halves(&tris, &hands)?))
}

/// The longest edges tried as part of the line two hands meet along (meeting_halves).
const LINES_TRIED: usize = 64;

/// Each triangle's hand as most of its half has it, when the two hands meet along a straight line: the island cut along
/// every edge on the line that the longest run of edges between the hands lies on, and each piece given the hand of most of
/// its area in feet. None when the hands share no edge.
fn meeting_halves(tris: &[Tri], hands: &[i8]) -> Option<Vec<i8>> {
    struct Shared {
        at: Segment,
        of: Vec<usize>,
    }
    let mut edges: JsMap<String, Shared> = JsMap::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t.pos[k], t.pos[(k + 1) % 3]);
            let (ka, kb) = (pos_key(&a), pos_key(&b));
            let key = if ka < kb { format!("{ka}|{kb}") } else { format!("{kb}|{ka}") };
            edges.get_or_set(key, || Shared { at: Segment { a, b }, of: vec![] }).of.push(i);
        }
    }
    let long = |e: &Segment| length(&sub(&e.b, &e.a));
    let mut between: Vec<Segment> = edges.values().filter(|e| e.of.iter().any(|i| hands[*i] == 1) && e.of.iter().any(|i| hands[*i] == -1)).map(|e| e.at).collect();
    between.sort_by(|x, y| long(y).partial_cmp(&long(x)).unwrap_or(std::cmp::Ordering::Equal));
    let on = |l: &Segment, e: &Segment| {
        let along = unit_div(&sub(&l.b, &l.a));
        [&e.a, &e.b].iter().all(|p| length(&cross(&sub(p, &l.a), &along)) <= PIN_FT)
    };
    let (mut line, mut most) = (None, 0.0);
    for l in between.iter().take(LINES_TRIED) {
        let sum = between.iter().fold(0.0, |s, e| s + if on(l, e) { long(e) } else { 0.0 });
        if sum > most {
            (line, most) = (Some(*l), sum);
        }
    }
    let line = line?;
    let mut up: Vec<usize> = (0..tris.len()).collect();
    for e in edges.values().filter(|e| !on(&line, &e.at)) {
        for i in &e.of {
            let r = find(&mut up, *i);
            up[r] = find(&mut up, e.of[0]);
        }
    }
    let mut turn = vec![0.0; tris.len()];
    for (i, t) in tris.iter().enumerate() {
        let n = cross(&sub(&t.pos[1], &t.pos[0]), &sub(&t.pos[2], &t.pos[0]));
        turn[find(&mut up, i)] += f64::from(hands[i]) * length(&n);
    }
    Some((0..tris.len()).map(|i| if turn[find(&mut up, i)] < 0.0 { -1 } else { 1 }).collect())
}

/// parted_hands for `hands` as given; a triangle of hand 0 takes its side's.
fn parted(tris: &[Tri], hands: &[i8]) -> Option<Vec<u8>> {
    // Each hand's corners by place, with the UVs shown there: those laid as they wind, then those laid mirrored.
    let mut corners: [JsMap<String, (Vec3, Vec<Vec2>)>; 2] = Default::default();
    for (t, h) in tris.iter().zip(hands).filter(|x| *x.1 != 0) {
        for (p, uv) in t.pos.iter().zip(&t.uv) {
            corners[usize::from(*h < 0)].get_or_set(pos_key(p), || (*p, vec![])).1.push(*uv);
        }
    }
    let meet = |a: &[Vec2], b: &[Vec2]| b.iter().any(|q| a.iter().any(|p| (p[0] - q[0]).abs() <= PIN_UV && (p[1] - q[1]).abs() <= PIN_UV));
    let line: Vec<Vec3> = corners[0].iter().filter(|(k, a)| corners[1].get(k).is_some_and(|b| meet(&a.1, &b.1))).map(|(_, a)| a.0).collect();
    if line.len() < 2 {
        return None;
    }
    let [plus, minus] = [0, 1].map(|i| corners[i].values().map(|x| x.0).collect::<Vec<Vec3>>());
    for n in planes_through(&line, &plus, &minus) {
        let at = dot(&n, &line[0]);
        let side = |p: &Vec3| dot(&n, p) - at;
        if !line.iter().all(|p| side(p).abs() <= PIN_FT) {
            continue;
        }
        let way = [1.0, -1.0].into_iter().find(|s| plus.iter().all(|p| s * side(p) >= -PIN_FT) && minus.iter().all(|p| s * side(p) <= PIN_FT));
        let Some(way) = way.filter(|_| [&plus, &minus].iter().all(|ps| ps.iter().any(|p| side(p).abs() > PIN_FT))) else { continue };
        let mid = |t: &Tri| side(&std::array::from_fn(|k| (t.pos[0][k] + t.pos[1][k] + t.pos[2][k]) / 3.0));
        let mirrored = |(t, h): (&Tri, &i8)| u8::from(if *h != 0 { *h < 0 } else { !(way * mid(t) > 0.0) });
        return Some(tris.iter().zip(hands).map(mirrored).collect());
    }
    None
}

/// The most a layout may be off rest (rest_of) and still count as the relax's own work or an even projection. The relax
/// leaves up to about 0.002; a row pulled back over its line by 0.95 of a face is 0.01 off, and one by 0.6 is 0.09 off.
const AT_REST: f64 = 0.005;
/// With a corner pinned in each hand the user holds both halves as they lie, and a fold dragged far can rest up to 0.1 off.
/// It still counts when laid all one way round it would be this many times farther off.
const HELD_BETTER: f64 = 3.0;

/// How far a frame found may lie from the average of the triangles' own maps, as the ratio of their stretches.
const FRAME_APART: f64 = 2.0;

/// Whether `frame` lies near `map`, the average of the triangles' own.
pub fn frame_near(frame: &Vec3, map: &Vec3) -> bool {
    maps_apart(&map_of_frame(frame), map) <= log(FRAME_APART)
}

/// The frame, skewed or not, that layout `uv` is at rest in (rest_of, AT_REST), sought from `map`, the average of its
/// triangles' own (uv_map_of's). None when there is none, or when it lies far from that average: with few corners free,
/// nearly any frame would do.
fn own_frame(mesh: &FlatMesh, uv: &[f64], held: &JsSet<u32>, map: &Vec3, over: &[u8]) -> Option<Vec3> {
    let rest = rest_of(mesh, uv, held, &frame_of(map), Some(over), None)?;
    (rest.off <= AT_REST && frame_near(&rest.frame, map)).then_some(rest.frame)
}

/// Which hands (`over` as parted_hands gives it) hold one of the corners `held`; a corner on the line between them is in
/// neither.
pub fn hands_held(mesh: &FlatMesh, over: &[u8], held: impl IntoIterator<Item = u32>) -> HandsHeldResult {
    let mut of = vec![0u8; mesh.pos.len() / 3];
    for (k, v) in mesh.tris.iter().enumerate() {
        of[*v as usize] |= if over[k / 3] != 0 { 2 } else { 1 };
    }
    let (mut wound, mut turned) = (false, false);
    for i in held {
        wound |= of[i as usize] == 1;
        turned |= of[i as usize] == 2;
    }
    HandsHeldResult { wound, turned }
}

/// Whether an island is folded on a line, both its hands wanted as they lie: a plane parts them (parted_hands) and the
/// layout is at rest with each half kept its own way round (rest_of, with the corners `held` pinned). An unwrap that keeps
/// both hands leaves it so wherever its pins are then dragged, and so does a projection square to the fold, while triangles
/// pulled over a line pull back. `aspect` is the image's width over its height (1 when left out). `over` is parted_hands of
/// the faces when left out; who knows there is none needn't ask. Answers the triangles laid mirrored and the frame the
/// halves rest in.
pub fn fold_in(m: &Mesh, faces: &[u32], mesh: &FlatMesh, uv: &[f64], held: &JsSet<u32>, aspect: Option<f64>, over: Option<&[u8]>) -> Option<FoldInResult> {
    let over = match over {
        Some(o) => o.to_vec(),
        None => parted_hands(m, faces)?,
    };
    let own = uv_map_of(m, faces)?;
    // Square texels first: with few corners free, a frame free to skew rests nearly anywhere.
    let even = frame_of(&square_texel_map(aspect.unwrap_or(1.0), exp((own.map[0] + own.map[2]) / 4.0)));
    let square = rest_of(mesh, uv, held, &even, Some(&over), Some(true));
    if let Some(s) = square.filter(|s| s.off <= AT_REST) {
        return Some(FoldInResult { over, frame: s.frame });
    }
    if let Some(frame) = own_frame(mesh, uv, held, &own.map, &over) {
        return Some(FoldInResult { over, frame });
    }
    let square = square?;
    let hands = hands_held(mesh, &over, held.iter().copied());
    if !hands.wound || !hands.turned {
        return None;
    }
    let turned = vec![1; over.len()];
    let flat = [None, Some(&turned[..])].map(|all| rest_of(mesh, uv, held, &even, all, Some(true)).map_or(f64::INFINITY, |r| r.off));
    (HELD_BETTER * square.off < js_min(flat[0], flat[1])).then_some(FoldInResult { over, frame: square.frame })
}

/// The UVs of the faces at the corners of their mesh (mesh_of_faces'), interleaved.
pub fn corner_uvs(m: &Mesh, faces: &[u32], mesh: &FlatMesh, corner: &[Vec<f64>]) -> Vec<f64> {
    let mut uv = vec![0.0; (mesh.pos.len() / 3) * 2];
    for (f, ids) in faces.iter().zip(corner) {
        for (c, id) in m.corners(*f).zip(ids) {
            let at = 2 * *id as usize;
            uv[at..at + 2].copy_from_slice(&m.uv.at(c));
        }
    }
    uv
}

/// The map of square texels on an image `aspect` times as wide as it is high, at `size` UV a foot (a mean of both ways).
pub fn square_texel_map(aspect: f64, size: f64) -> Vec3 {
    [2.0 * log(size) - log(aspect), 0.0, 2.0 * log(size) + log(aspect)]
}

/// The map `m` with its stretch and skew kept and its size made `size` UV a foot (a mean of both ways).
pub fn resized(m: &Vec3, size: f64) -> Vec3 {
    let k = 2.0 * log(size) - (m[0] + m[2]) / 2.0;
    [m[0] + k, m[1], m[2] + k]
}

/// Map `m` as the matrix taking feet, in a plane where the map has no stretch, to UV.
pub fn frame_of(m: &Vec3) -> Vec3 {
    sym_fn(&[m[0] / 2.0, m[1] / 2.0, m[2] / 2.0], exp)
}

/// The map frame `f` makes: frame_of's other way round.
pub fn map_of_frame(f: &Vec3) -> Vec3 {
    sym_fn(&[f[0] * f[0] + f[1] * f[1], f[1] * (f[0] + f[2]), f[1] * f[1] + f[2] * f[2]], log)
}

/// The two ways through a map: UV to a plane in feet where the map has no stretch, and back.
#[derive(Clone, Copy)]
pub struct Frames {
    feet: Vec3,
    uv: Vec3,
}

impl Frames {
    pub fn to_feet(&self, u: f64, v: f64) -> Vec2 {
        [self.feet[0] * u + self.feet[1] * v, self.feet[1] * u + self.feet[2] * v]
    }

    pub fn to_uv(&self, x: f64, y: f64) -> Vec2 {
        [self.uv[0] * x + self.uv[1] * y, self.uv[1] * x + self.uv[2] * y]
    }
}

/// The two ways through map `m`.
pub fn frames_of(m: &Vec3) -> Frames {
    Frames { feet: sym_fn(&[-m[0] / 2.0, -m[1] / 2.0, -m[2] / 2.0], exp), uv: frame_of(m) }
}
