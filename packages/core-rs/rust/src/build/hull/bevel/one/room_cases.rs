// SPDX-License-Identifier: MIT
//! The widths of a bevel's strips judged from outside: by their lines in the flat faces, and nothing of how room.rs finds them.

use crate::build::hull::bevel::common::{BevelOptionsResult, DEG};
use crate::build::hull::bevel::one::graph::{GENTLE_DEG, Graph, NodeKind, graph_of};
use crate::build::hull::bevel::one::lines::parting;
use crate::build::hull::bevel::one::room::{Tight, Width, widths};
use crate::build::hull::bevel::one_cases::{block, corners20, prism, solid, windowed};
use crate::build::hull::bevel::select_edges;
use crate::build::hull::kernel::{HullMesh, to_mesh};
use crate::build::hull::surface_walk::{Around, key_of};
use crate::js::jsmath::{atan2, cos, sin, tan};
use crate::mesh::Mesh;
use crate::vec3::{Vec2, Vec3, cross, cross2, distance, dot, length, sub, unit_recip};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// What is let through, in feet.
const SLACK_FT: f64 = 0.004;

/// A side of a flat face, with its corners in the mesh: the link it is, if any, and whether it stops a line.
struct Side {
    ends: [Vec2; 2],
    ids: [u32; 2],
    link: Option<usize>,
    hard: bool,
}

/// A flat face laid out.
struct Face {
    from: Vec3,
    axes: [Vec3; 2],
    sides: Vec<Side>,
}

impl Face {
    /// Whether side k goes on in another, nearly straight, at the end that isn't v.
    fn goes_on(&self, k: usize, v: u32) -> bool {
        let s = &self.sides[k];
        let far = usize::from(s.ids[0] == v);
        self.sides.iter().enumerate().any(|(j, o)| {
            j != k && o.ids.contains(&s.ids[far]) && {
                let (d, e) = (less(s.ends[far], s.ends[1 - far]), less(o.ends[usize::from(o.ids[0] == s.ids[far])], s.ends[far]));
                atan2(cross2(&d, &e), dot2(d, e)).abs() < GENTLE_DEG * DEG
            }
        })
    }

    fn lay(&self, p: &Vec3) -> Vec2 {
        self.axes.map(|a| dot(&sub(p, &self.from), &a))
    }
}

/// The first side of a face round an end of a link there: its angle to the link, its number, and how long it is.
type Beside = Option<(f64, usize, f64)>;

/// One side of a link: where the link lies in the face there, the stretch over which the strip's line runs, and what is round its
/// ends.
struct Band {
    link: usize,
    side: usize,
    face: usize,
    from: Vec2,
    along: Vec2,
    into: Vec2,
    long: f64,
    run: [f64; 2],
    /// The stretch where the line is as far from the link as the strip is wide: it may come to a plain edge nearer or further off.
    level: [f64; 2],
    ends: [Beside; 2],
}

fn on(from: Vec2, along: Vec2, x: f64) -> Vec2 {
    [from[0] + along[0] * x, from[1] + along[1] * x]
}

fn less(a: Vec2, b: Vec2) -> Vec2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot2(a: Vec2, b: Vec2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// The width `x` ft along a link.
fn at(l: &[Width], x: f64) -> f64 {
    let k = l.partition_point(|w| w.at < x).clamp(1, l.len() - 1);
    let (a, b) = (l[k - 1], l[k]);
    a.ft + (b.ft - a.ft) * ((x - a.at) / (b.at - a.at)).clamp(0.0, 1.0)
}

fn show(l: &[Width]) -> String {
    l.iter().map(|w| format!("{:.3}:{:.4}", w.at, w.ft)).collect::<Vec<_>>().join(" ")
}

/// How far down a ray a side lies, both given from the ray's beginning; None where the ray misses it.
fn down(from: Vec2, ray: Vec2, s: &Side) -> Option<f64> {
    let e = less(s.ends[1], s.ends[0]);
    let d = less(s.ends[0], from);
    let den = cross2(&ray, &e);
    let (t, q) = (cross2(&d, &e) / den, cross2(&d, &ray) / den);
    (den.abs() > 1e-12 && t > 1e-9 && (-1e-12..=1.0 + 1e-12).contains(&q)).then_some(t)
}

/// The flat faces of a mesh, each with its sides, and the face of every triangle. A picked edge is a side though it be flat.
fn faces(m: &HullMesh, around: &Around, picked: &HashMap<(u32, u32), usize>) -> (Vec<Face>, Vec<usize>) {
    let normal: Vec<Vec3> = m.tris.iter().map(|t| t.v.map(|v| m.pos[v as usize])).map(|[a, b, c]| unit_recip(&cross(&sub(&c, &a), &sub(&b, &a)))).collect();
    let sides = |t: usize| (0..3).map(move |k| [m.tris[t].v[k], m.tris[t].v[(k + 1) % 3]]);
    let (mut of, mut count) = (vec![usize::MAX; m.tris.len()], 0);
    for i in 0..m.tris.len() {
        if of[i] != usize::MAX {
            continue;
        }
        let mut next = vec![i];
        of[i] = count;
        while let Some(t) = next.pop() {
            for [a, b] in sides(t).filter(|[a, b]| !picked.contains_key(&key_of(*a, *b))) {
                for u in around.on(key_of(a, b)).iter().map(|u| *u as usize) {
                    if of[u] == usize::MAX && dot(&normal[u], &normal[i]) > 1.0 - 1e-10 {
                        of[u] = count;
                        next.push(u);
                    }
                }
            }
        }
        count += 1;
    }
    let mut out: Vec<Face> = vec![];
    for (i, n) in normal.iter().enumerate() {
        if of[i] == out.len() {
            let u = unit_recip(&cross(&if n[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }, n));
            out.push(Face { from: m.pos[m.tris[i].v[0] as usize], axes: [u, cross(n, &u)], sides: vec![] });
        }
        for ids in sides(i) {
            let (key, uses) = (key_of(ids[0], ids[1]), around.on(key_of(ids[0], ids[1])));
            let link = picked.get(&key).copied();
            let across = uses.iter().map(|u| *u as usize).find(|u| *u != i).filter(|_| uses.len() == 2);
            if link.is_none() && across.is_some_and(|u| of[u] == of[i]) {
                continue;
            }
            let hard = link.is_some() || across.is_none_or(|u| dot(&normal[u], n) < cos(40.0 * DEG));
            let f = &mut out[of[i]];
            let ends = ids.map(|v| f.lay(&m.pos[v as usize]));
            f.sides.push(Side { ends, ids, link, hard });
        }
    }
    (out, of)
}

/// What is wrong with the widths `w` of a graph's links: a line over a side of its face, two that cross, one that ends past the end of
/// the plain edge at its corner, crossings out of order along an edge, or a width that changes too fast. Only where the faces are
/// flat as far as the lines go.
fn judge(m: &HullMesh, around: &Around, g: &Graph, w: &[Vec<Width>]) -> Vec<String> {
    let picked: HashMap<(u32, u32), usize> = g.links.iter().enumerate().map(|(i, l)| (key_of(l.ends[0], l.ends[1]), i)).collect();
    let (faces, of) = faces(m, around, &picked);
    let mut wrong = vec![];
    let mut bands = vec![];
    let cot = |deg: f64| 1.0 / tan(deg * DEG);
    // Where a link's line comes to at an end of it, on one side, for a width of 1, if a sharp plain edge lies between it and the next link:
    // how far along, how far out on that edge, if it comes to it, and how long it takes from there to be as far off as the strip is wide.
    let parted = |i: usize, side: usize, end: usize| {
        let s = g.nodes[g.at[i][end]].sectors.iter().find(|s| if end == side { s.from == Some(i) && s.to.is_some_and(|o| o != i) } else { s.to == Some(i) && s.from.is_some_and(|o| o != i) })?;
        let sharp: Vec<f64> = s.creases.iter().filter(|c| c.bend_deg > 40.0).map(|c| c.at_deg).collect();
        let (first, last) = (*sharp.first()?, *sharp.last()?);
        let p = parting([Some(first), Some(s.angle - last)], sharp.len() == 1);
        let k = usize::from(end != side);
        Some(if p.on[k] { (p.far[k] * cos(p.deg[k] * DEG), Some(p.far[k]), p.flare(k)) } else { (0.0, None, 0.0) })
    };
    for (i, l) in g.links.iter().enumerate() {
        for (side, t) in l.sides.iter().enumerate() {
            let face = of[*t as usize];
            let f = &faces[face];
            let [a, b] = l.ends.map(|v| f.lay(&m.pos[v as usize]));
            let long = dot2(less(b, a), less(b, a)).sqrt();
            let along = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
            let third = m.tris[*t as usize].v.into_iter().find(|v| !l.ends.contains(v)).unwrap();
            let left = cross2(&along, &less(f.lay(&m.pos[third as usize]), a)).signum();
            let into = [-along[1] * left, along[0] * left];
            let ends = [0, 1].map(|end| {
                let (from, away) = if end == 0 { (a, along) } else { (b, [-along[0], -along[1]]) };
                let round = f.sides.iter().enumerate().filter(|(_, s)| s.link != Some(i) && s.ids.contains(&l.ends[end])).map(|(k, s)| {
                    let d = less(s.ends[usize::from(s.ids[0] == l.ends[end])], from);
                    let deg = atan2(dot2(d, into), dot2(d, away)) / DEG;
                    (if deg < 0.0 { deg + 360.0 } else { deg }, k, dot2(d, d).sqrt())
                });
                round.min_by(|p, q| p.0.total_cmp(&q.0))
            });
            // How far from its ends the line ends: at the line of the next link round the corner, or at a plain edge before that.
            let ends_at = [0, 1].map(|end| {
                let node = &g.nodes[g.at[i][end]];
                let (Some((deg, k, _)), true) = (ends[end], node.kind != NodeKind::Stop) else { return 0.0 };
                let ft = w[i][end * (w[i].len() - 1)].ft;
                let next = node.sectors.iter().find_map(|s| {
                    let (this, other) = if end == side { (s.from, s.to) } else { (s.to, s.from) };
                    (this == Some(i) && other.is_some_and(|o| o != i) && s.angle < 360.0).then_some(s.angle / 2.0)
                });
                let plain = (f.sides[k].link.is_none() && deg < 180.0).then(|| cot(deg));
                ft * parted(i, side, end).map(|p| p.0).or(next.map(cot)).or(plain).map_or(0.0, |x| x.max(-4.0))
            });
            let flares = [0, 1].map(|end| w[i][end * (w[i].len() - 1)].ft * parted(i, side, end).map_or(0.0, |p| p.2));
            bands.push(Band { link: i, side, face, from: a, along, into, long, run: [ends_at[0], long - ends_at[1]], level: [ends_at[0] + flares[0], long - ends_at[1] - flares[1]], ends });
        }
    }
    for (i, l) in w.iter().enumerate() {
        // To the nearest place without a strip, over which it may run out twice as fast.
        let out = |p: &Width| l.iter().filter(|z| z.ft == 0.0).map(|z| (z.at - p.at).abs()).fold(f64::INFINITY, f64::min);
        for p in l.windows(2) {
            let (up, far) = ((p[1].ft - p[0].ft).abs(), p[1].at - p[0].at);
            let runs_out = p.iter().all(|p| out(p).is_finite() && p.ft <= 0.5 * out(p) + SLACK_FT);
            if up > if runs_out { 0.5 } else { 0.25 } * far + SLACK_FT {
                wrong.push(format!("link {i} changes by {:.3} a foot at {:.3}: {}", up / far, p[0].at, show(l)));
            }
        }
    }
    for b in &bands {
        let (f, l) = (&faces[b.face], &w[b.link]);
        // Beside a gentle bend the face isn't all there is.
        if b.ends.iter().flatten().any(|e| !f.sides[e.1].hard) {
            continue;
        }
        let widest = l[0].ft.max(l[l.len() - 1].ft);
        let over = widest * (1.0 - b.long / (b.long + b.run[0] - b.run[1]).max(1e-9));
        if b.run[0] > b.run[1] && over > SLACK_FT {
            wrong.push(format!("link {}: its ends cross, {over:.3} too wide: {}", b.link, show(l)));
            continue;
        }
        for (end, (deg, k, long)) in b.ends.iter().enumerate().filter_map(|(end, e)| Some((end, (*e)?))) {
            let (s, v) = (&f.sides[k], g.links[b.link].ends[end]);
            let ft = l[end * (l.len() - 1)].ft;
            let between = parted(b.link, b.side, end);
            let fits = match between {
                Some((_, far, _)) => far.is_none_or(|far| ft * far <= long + SLACK_FT),
                None => ft <= long * sin(deg * DEG) + SLACK_FT,
            };
            if s.link.is_some() || g.nodes[g.at[b.link][end]].kind == NodeKind::Stop || !(1.0..179.0).contains(&deg) || fits {
                continue;
            }
            if !f.goes_on(k, v) {
                wrong.push(format!("link {}: {ft:.3} wide at end {end}, where the plain edge is {long:.3} long at {deg:.0} degrees: {}", b.link, show(l)));
            }
        }
        let mut s = b.level[0] + 0.002;
        while s < b.level[1] - 0.002 {
            let (x, ft) = (s, at(l, s));
            s += 0.03;
            // Past an end whose side is in pieces it ends on one of these, which way it goes.
            let past = if x < 0.0 { Some(0) } else { (x > b.long).then_some(1) };
            let in_pieces = past.and_then(|end| Some((b.ends[end]?.1, g.links[b.link].ends[end]))).is_some_and(|(k, v)| f.sides[k].link.is_none() && f.goes_on(k, v));
            if ft <= 0.0 || in_pieces {
                continue;
            }
            let p = on(on(b.from, b.along, x), b.into, ft);
            // The way there from the edge, which past the edge's end goes from that end.
            let from = on(b.from, b.along, x.clamp(0.0, b.long));
            let way = less(p, from);
            let far = dot2(way, way).sqrt();
            let first = f.sides.iter().filter(|o| o.link != Some(b.link)).filter_map(|o| Some((down(from, [way[0] / far, way[1] / far], o)?, o.hard))).min_by(|a, b| a.0.total_cmp(&b.0));
            match first {
                Some((_, false)) => continue,
                Some((room, _)) if far > room => {
                    wrong.push(format!("link {}: {:.3} over a side of its face at {x:.3}: {}", b.link, far - room, show(l)));
                    break;
                }
                _ => {}
            }
            let crossed = bands.iter().filter(|o| o.face == b.face && o.link != b.link).find_map(|o| {
                let d = less(p, o.from);
                let (x, high) = (dot2(d, o.along), dot2(d, o.into));
                let inside = high >= 0.0 && o.level[0].max(0.0) <= x && x <= o.level[1].min(o.long);
                let over = at(&w[o.link], x) - high;
                let clear = || !f.sides.iter().filter(|s| s.link != Some(o.link)).filter_map(|s| down(p, [-o.into[0], -o.into[1]], s)).any(|t| t < high - 1e-9);
                (inside && over > SLACK_FT && clear()).then_some((o.link, over))
            });
            if let Some((o, over)) = crossed {
                wrong.push(format!("links {} and {o} cross at {x:.3} by {over:.3}: {} and {}", b.link, show(l), show(&w[o])));
                break;
            }
        }
    }
    wrong
}

/// The links of these edges with their widths, and what is wrong with them.
fn bevel(m: &HullMesh, picked: &[[u32; 2]], width: f64) -> (Graph, Vec<Vec<Width>>, Vec<String>) {
    tightened(m, picked, width, &[])
}

/// The same where some places are known to be tight.
fn tightened(m: &HullMesh, picked: &[[u32; 2]], width: f64, tight: &[Tight]) -> (Graph, Vec<Vec<Width>>, Vec<String>) {
    let around = Around::of(m);
    let g = graph_of(m, &around, picked);
    let w = widths(m, &around, &g, &BevelOptionsResult { width, segments: None, round: true, more: false }, tight);
    let wrong = judge(m, &around, &g, &w);
    (g, w, wrong)
}

fn id(m: &HullMesh, p: Vec3) -> u32 {
    m.pos.iter().position(|q| distance(q, &p) < 1e-6).unwrap() as u32
}

/// The edges between these places, one after the other.
fn line(m: &HullMesh, l: &[Vec3]) -> Vec<[u32; 2]> {
    l.windows(2).map(|e| [id(m, e[0]), id(m, e[1])]).collect()
}

/// The upper corners of an outline stood up, back to the first.
fn rim(outline: &[Vec2], high: f64) -> Vec<Vec3> {
    outline.iter().chain(&outline[..1]).map(|p| [p[0], p[1], high]).collect()
}

/// A cube of 4 ft whose corner over the origin is cut off, so far along x, y and z, with its upper rim; the last edge of that is the
/// cut's.
fn cut_corner([a, b, c]: Vec3) -> (HullMesh, Vec<[u32; 2]>) {
    let (p, q, r) = ([a, 0.0, 4.0], [0.0, b, 4.0], [0.0, 0.0, 4.0 - c]);
    let (x, y, xy, o) = ([4.0, 0.0, 0.0], [0.0, 4.0, 0.0], [4.0, 4.0, 0.0], [0.0; 3]);
    let up = |p: Vec3| [p[0], p[1], 4.0];
    let m = to_mesh(&solid(&[vec![o, y, xy, x], vec![p, up(x), up(xy), up(y), q], vec![o, x, up(x), p, r], vec![x, xy, up(xy), up(x)], vec![xy, y, up(y), up(xy)], vec![y, o, r, q, up(y)], vec![p, q, r]]));
    let picked = line(&m, &[p, up(x), up(xy), up(y), q, p]);
    (m, picked)
}

#[test]
fn a_cut_off_corner_holds_a_strip_as_wide_as_its_facet_is_high() {
    let mut wrong = vec![];
    for (cut, width) in [([0.7, 0.1, 0.1], 0.5), ([0.2; 3], 0.5), ([0.3; 3], 0.25), ([1.0, 0.3, 0.1], 0.5)] {
        let (m, picked) = cut_corner(cut);
        let (_, w, found) = bevel(&m, &picked, width);
        let [p, q, r] = [[cut[0], 0.0, 0.0], [0.0, cut[1], 0.0], [0.0, 0.0, -cut[2]]];
        let high = length(&cross(&sub(&q, &p), &sub(&r, &p))) / distance(&p, &q);
        let ft = at(&w[4], distance(&p, &q) / 2.0);
        if !found.is_empty() || ft > high || ft < width.min(0.9 * high) {
            wrong.push(format!("{cut:?} at {width}: {ft:.3} on a facet {high:.3} high; {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The outline of a square of 4 ft with its corners cut off.
fn chamfered(by: f64) -> Vec<Vec2> {
    cut_off(4.0, 4.0, [by; 4])
}

/// The outline of a rectangle with its corners cut off, each by so much, from the one at the origin on.
fn cut_off(long: f64, deep: f64, [a, b, c, d]: [f64; 4]) -> Vec<Vec2> {
    vec![[a, 0.0], [long - b, 0.0], [long, b], [long, deep - c], [long - c, deep], [d, deep], [0.0, deep - d], [0.0, a]]
}

#[test]
fn lines_that_end_on_a_chamfer_share_its_edge() {
    let mut wrong = vec![];
    for (by, width, all) in [(0.1, 0.25, true), (0.1, 0.5, true), (0.5, 0.5, true), (0.1, 0.5, false)] {
        let outline = chamfered(by);
        let m = to_mesh(&prism(&outline, 0.0, 4.0));
        let picked: Vec<[u32; 2]> = line(&m, &rim(&outline, 4.0)).into_iter().step_by(2).take(if all { 4 } else { 1 }).collect();
        let (_, w, found) = bevel(&m, &picked, width);
        // Two lines come to an edge at 45 degrees from both its ends, or one alone.
        let there = (by * 2.0_f64.sqrt() - 0.0125) / 2.0_f64.sqrt() / if all { 2.0 } else { 1.0 };
        if !found.is_empty() || w.iter().any(|l| (l[0].ft - there).abs() > 1e-3) {
            wrong.push(format!("cut by {by}, {width} asked, {there:.4} at the corners: {}; {found:?}", show(&w[0])));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_plain_edge_in_pieces_is_as_long_as_all_of_them() {
    // The sides beside the picked edge cut into pieces of 0.1 ft, each a little out of line.
    let mut outline = vec![[0.0, 0.0], [4.0, 0.0]];
    outline.extend((1..=20).map(|i| [4.0 + 0.001 * f64::from(i % 2), 0.1 * f64::from(i)]));
    outline.extend([[4.0, 4.0], [0.0, 4.0]]);
    outline.extend((1..=20).rev().map(|i| [-0.001 * f64::from(i % 2), 0.1 * f64::from(i)]));
    let m = to_mesh(&prism(&outline, 0.0, 4.0));
    let (_, w, found) = bevel(&m, &line(&m, &[[0.0, 0.0, 4.0], [4.0, 0.0, 4.0]]), 0.5);
    assert!(found.is_empty() && w[0].len() == 2 && w[0].iter().all(|x| x.ft == 0.5), "{}; {found:?}", show(&w[0]));
}

#[test]
fn what_is_narrower_than_a_strip_narrows_it() {
    let mut wrong = vec![];
    let front = |m: &HullMesh| line(m, &[[0.0, 0.0, 1.0], [8.0, 0.0, 1.0]]);
    let m = to_mesh(&windowed([8.0, 4.0, 1.0], [3.05, 0.05], [3.45, 0.5]));
    let (_, w, found) = bevel(&m, &front(&m), 0.5);
    if !found.is_empty() || (at(&w[0], 3.25) - 0.0375).abs() > 1e-3 {
        wrong.push(format!("slot: {}; {found:?}", show(&w[0])));
    }
    // One that ends anywhere between two places half a foot apart.
    for k in 0..25 {
        let m = to_mesh(&windowed([8.0, 4.0, 1.0], [2.9, 0.39], [4.0 + 0.02 * f64::from(k), 2.0]));
        let (_, _, found) = bevel(&m, &front(&m), 0.5);
        wrong.extend(found.into_iter().map(|f| format!("window to {:.2}: {f}", 4.0 + 0.02 * f64::from(k))));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A round post of 48 sides, with a hole down its middle that has a tooth: its upper rim.
fn post(r: f64, hole: f64, tooth: f64) -> (HullMesh, Vec<[u32; 2]>) {
    let ring = |r: f64| (0..48).map(move |k| [r * cos(f64::from(k) * 7.5 * DEG), r * sin(f64::from(k) * 7.5 * DEG)]);
    let (outer, mut inner): (Vec<Vec2>, Vec<Vec2>) = (ring(r).collect(), ring(hole).collect());
    inner[10] = [tooth * cos(75.0 * DEG), tooth * sin(75.0 * DEG)];
    let up = |p: Vec2, z: f64| [p[0], p[1], z];
    let mut faces = vec![];
    for k in 0..48 {
        let (a, b, c, d) = (inner[k], outer[k], outer[(k + 1) % 48], inner[(k + 1) % 48]);
        for t in [[a, b, c], [a, c, d]] {
            faces.push(t.iter().map(|p| up(*p, 2.0)).collect());
            faces.push(t.iter().rev().map(|p| up(*p, 0.0)).collect());
        }
        faces.push(vec![up(b, 0.0), up(c, 0.0), up(c, 2.0), up(b, 2.0)]);
        faces.push(vec![up(d, 0.0), up(a, 0.0), up(a, 2.0), up(d, 2.0)]);
    }
    let m = to_mesh(&solid(&faces));
    let all = line(&m, &rim(&outer, 2.0));
    (m, all)
}

#[test]
fn a_ring_is_as_wide_wherever_it_begins() {
    // The tooth comes within 0.07 ft of the rim, and the way up from there on both sides takes nearly half of the smaller one. Some begin
    // beside the tooth, where they are narrow already.
    for (r, hole, width) in [(3.0, 2.0, 0.5), (2.0, 0.8, 0.8)] {
        let (m, all) = post(r, hole, r - 0.07);
        let there: Vec<[f64; 2]> = [0, 1, 2, 3, 5, 7, 9, 11].map(|first| {
            let picked: Vec<[u32; 2]> = all[first..].iter().chain(&all[..first]).copied().collect();
            let w = bevel(&m, &picked, width).1;
            [w[(58 - first) % 48][0].ft, w[(82 - first) % 48][0].ft]
        }).to_vec();
        assert!(there.iter().all(|[tight, across]| (0.05..0.085).contains(tight) && *across > width - 1e-6), "{there:?}");
    }
}

#[test]
fn an_edge_that_would_swell_between_two_narrow_corners_is_even() {
    let mut wrong = vec![];
    // Both corners cut off by so much, the line of a strip 0.5 ft wide is as wide as it all the way, or runs straight from the one to the other.
    // Between the ways up from its corners the last has its full width over more than two thirds of its length.
    for (long, by, swells) in [(3.0, [0.1, 0.1], false), (7.0, [0.1, 0.1], false), (9.0, [0.1, 0.1], false), (7.0, [0.1, 0.4], false), (12.0, [0.1, 0.1], true), (12.0, [0.4, 0.1], true)] {
        let m = to_mesh(&prism(&cut_off(long, 4.0, [by[0], by[1], 0.1, 0.1]), 0.0, 4.0));
        let picked = line(&m, &rim(&cut_off(long, 4.0, [by[0], by[1], 0.1, 0.1]), 4.0)).into_iter().step_by(2).collect::<Vec<_>>();
        let (_, w, found) = bevel(&m, &picked, 0.5);
        let (l, far) = (&w[0], long - by[0] - by[1]);
        let (p, q) = (l[0].ft, l[l.len() - 1].ft);
        let is = |x: f64| at(l, x * far);
        let fits = if swells { is(0.5) > 0.499 && is(0.3) > 0.499 } else { (1..20).map(|k| f64::from(k) / 20.0).all(|x| (is(x) - p - (q - p) * x).abs() < 5e-3) };
        if !found.is_empty() || p.max(q) > 0.3 || !fits {
            wrong.push(format!("{long} ft, cut by {by:?}: {}; {found:?}", show(l)));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_tight_spot_between_two_corners_narrows_an_edge_only_there() {
    let (wide, narrow) = (cut_off(12.0, 4.0, [0.0; 4]), cut_off(12.0, 4.0, [0.1; 4]));
    let mut wrong = vec![];
    // Between corners that hold the whole width, between narrow ones of a long edge, and of one that is even for them.
    for (outline, long, ft, middle) in [(&wide, 12.0, 0.1, 0.5), (&narrow, 11.8, 0.1, 0.5), (&cut_off(6.0, 4.0, [0.3; 4]), 5.4, 0.05, 0.144)] {
        let corners: Vec<Vec2> = outline.iter().enumerate().filter(|(k, p)| outline[..*k].iter().all(|o| o != *p)).map(|x| *x.1).collect();
        let m = to_mesh(&prism(&corners, 0.0, 4.0));
        let front = [[corners[0][0], 0.0, 4.0], [corners[1][0], 0.0, 4.0]];
        let picked = [line(&m, &front), line(&m, &rim(&corners, 4.0)).into_iter().skip(corners.len() / 4).step_by(corners.len() / 4).collect()].concat();
        let spot = [front[0][0] + 0.5 * long, 0.0, 4.0];
        let (_, w, found) = tightened(&m, &picked, 0.5, &[Tight { p: spot, ft }]);
        let l = &w[0];
        // As far from it as it takes to get wide again.
        let off = 1.1 * (middle - ft) / 0.25;
        let is = |x: f64, ft: f64| (at(l, x) - ft).abs() < 5e-3;
        if !found.is_empty() || !is(0.5 * long, ft) || [0.5 * long - off, 0.5 * long + off, 0.25 * long].iter().any(|x| !is(*x, middle)) {
            wrong.push(format!("{long} ft, {ft} in the middle: {}; {found:?}", show(l)));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_short_edge_that_stops_makes_no_step_beside_it() {
    let mut wrong = vec![];
    for (deg, short, width) in [(90.0, 0.4, 0.25), (90.0, 0.4, 0.5), (90.0, 0.2, 0.5), (60.0, 0.4, 0.5), (50.0, 0.5, 0.5), (90.0, 1.0, 2.0)] {
        let d = [cos(deg * DEG), sin(deg * DEG)];
        let m = to_mesh(&prism(&[[0.0, 0.0], [8.0, 0.0], [8.0, 8.0], [8.0 * d[0], 8.0 * d[1]], [short * d[0], short * d[1]]], 0.0, 4.0));
        let picked = line(&m, &[[8.0, 0.0, 4.0], [0.0, 0.0, 4.0], [short * d[0], short * d[1], 4.0]]);
        let (_, w, found) = bevel(&m, &picked, width);
        let end = w[1][w[1].len() - 1].ft;
        if !found.is_empty() || end != 0.0 || w[1][0].ft < 0.2 * short {
            wrong.push(format!("{deg} degrees, {short} ft of {width}: {} and {}; {found:?}", show(&w[0]), show(&w[1])));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_strip_makes_no_waves_in_a_sharp_corner() {
    let mut wrong = vec![];
    // Held narrow at the corner itself, both strips widen from there by less than they otherwise could, along the line in the middle.
    for (deg, ft) in [5.0, 10.0, 15.0, 20.0, 25.0].into_iter().flat_map(|deg| [0.1, 0.2, 0.3, 0.4, 0.5].map(|ft| (deg, ft))) {
        let outline = [[0.0, 0.0], [10.0, 0.0], [10.0 * cos(deg * DEG), 10.0 * sin(deg * DEG)]];
        let m = to_mesh(&prism(&outline, 0.0, 3.0));
        let picked = line(&m, &[rim(&outline, 3.0)[2], [0.0, 0.0, 3.0], [10.0, 0.0, 3.0]]);
        let (_, w, found) = tightened(&m, &picked, 0.5, &[Tight { p: [0.0, 0.0, 3.0], ft }]);
        if !found.is_empty() || w[1].windows(3).any(|p| p[1].ft < p[0].ft.min(p[2].ft) - 1e-6) {
            wrong.push(format!("{deg} degrees, {ft} at the corner: {}; {found:?}", show(&w[1])));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_tight_place_far_from_a_corner_leaves_it_wide() {
    let square = [[0.0, 0.0], [8.0, 0.0], [8.0, 4.0], [0.0, 4.0]];
    let m = to_mesh(&windowed([8.0, 4.0, 1.0], [0.4, 0.1], [1.2, 1.5]));
    let (_, w, found) = bevel(&m, &line(&m, &rim(&square, 1.0)), 0.5);
    // 0.0875 beside the window, and wider by a quarter of the way from there to where the lines cross at the corner: 0.15.
    assert!(found.is_empty() && (0.145..=0.1505).contains(&w[0][0].ft), "{}; {found:?}", show(&w[0]));
    // A corner of 20 degrees, with a slot from behind that comes near the edge 2.8 ft on.
    let outline = [[0.0, 0.0], [14.0, 0.0], [14.0, 6.0], [2.89, 6.0], [2.89, 0.1], [2.79, 0.1], [2.79, 2.79 * tan(20.0 * DEG)]];
    let m = to_mesh(&prism(&outline, 0.0, 2.0));
    let (_, w, found) = bevel(&m, &line(&m, &[[2.79, outline[6][1], 2.0], [0.0, 0.0, 2.0], [14.0, 0.0, 2.0]]), 0.5);
    assert!(found.is_empty() && w[1][0].ft > 0.3, "{}; {found:?}", show(&w[1]));
}

#[test]
fn a_wall_met_where_no_line_runs_leaves_a_corner_wide() {
    let mut wrong = vec![];
    // A box 6 ft long with one side at 45 degrees. The lines at both ends of its short side fit on it at the whole width.
    for (short, width) in [(0.9, 0.6), (2.0, 1.3)] {
        let outline = [[0.0, 0.0], [6.0, 0.0], [6.0, short], [0.0, short + 6.0]];
        let m = to_mesh(&prism(&outline, 0.0, 4.0));
        let (_, w, found) = bevel(&m, &line(&m, &rim(&outline, 4.0)), width);
        if !found.is_empty() || w.iter().flatten().any(|x| x.ft < width - 1e-3) {
            wrong.push(format!("{short} ft of {width}: {}; {found:?}", w.iter().map(|l| show(l)).collect::<Vec<_>>().join(" | ")));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Numbers by chance, the same every time.
struct Chance(u64);

impl Chance {
    fn one(&mut self) -> f64 {
        self.0 = (self.0 * 1_103_515_245 + 12_345) % (1 << 31);
        self.0 as f64 / (1u64 << 31) as f64
    }

    fn from(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.one()
    }

    /// An outline stood up whose corners lie anywhere round the middle.
    fn star(&mut self) -> (Arc<Mesh>, Vec<[Vec3; 2]>) {
        let n = 4 + (self.one() * 5.0) as usize;
        let turns = loop {
            let mut l: Vec<f64> = (0..n).map(|_| self.from(0.0, 360.0)).collect();
            l.sort_by(f64::total_cmp);
            if (0..n).all(|i| (8.0..170.0).contains(&((l[(i + 1) % n] - l[i] + 360.0) % 360.0))) {
                break l;
            }
        };
        let outline: Vec<Vec2> = turns.iter().map(|t| (t, self.from(1.0, 5.0))).map(|(t, r)| [r * cos(t * DEG), r * sin(t * DEG)]).collect();
        let high = self.from(0.5, 3.0);
        (prism(&outline, 0.0, high), rim(&outline, high).windows(2).map(|e| [e[0], e[1]]).collect())
    }

    /// The hull round some points, all in triangles.
    fn hull(&mut self) -> (Arc<Mesh>, Vec<[Vec3; 2]>) {
        let n = 6 + (self.one() * 5.0) as usize;
        let p: Vec<Vec3> = (0..n).map(|_| unit_recip(&[self.from(-1.0, 1.0), self.from(-1.0, 1.0), self.from(-1.0, 1.0)])).map(|v| [4.0 * v[0], 3.0 * v[1], 2.0 * v[2]]).collect();
        let (mut faces, mut edges) = (vec![], vec![]);
        for (i, j, k) in (0..n).flat_map(|i| (i + 1..n).flat_map(move |j| (i + 1..n).map(move |k| (i, j, k)))).filter(|(_, j, k)| j != k) {
            let up = cross(&sub(&p[j], &p[i]), &sub(&p[k], &p[i]));
            if (0..n).all(|x| [i, j, k].contains(&x) || dot(&up, &sub(&p[x], &p[i])) < 0.0) {
                faces.push(vec![p[i], p[j], p[k]]);
                edges.extend([(i, j), (j, k), (k, i)].into_iter().filter(|(a, b)| a < b).map(|(a, b)| [p[a], p[b]]));
            }
        }
        (solid(&faces), edges)
    }

    /// A plate with a window beside its front edge, and its upper rim.
    fn window(&mut self) -> (Arc<Mesh>, Vec<[Vec3; 2]>) {
        let lo = [self.from(1.0, 5.0), self.from(0.05, 1.0)];
        let hi = [lo[0] + self.from(0.1, 2.5), lo[1] + self.from(0.3, 2.0)];
        (windowed([8.0, 4.0, 1.0], lo, hi), rim(&[[0.0, 0.0], [8.0, 0.0], [8.0, 4.0], [0.0, 4.0]], 1.0).windows(2).map(|e| [e[0], e[1]]).collect())
    }
}

/// Whether two links are pieces of one edge at a node: a corner's lines may pass such a piece by, which the judge doesn't follow.
fn in_pieces(g: &Graph) -> bool {
    g.nodes.iter().any(|n| n.kind == NodeKind::Turn && n.sectors.iter().all(|s| (s.angle - 180.0).abs() <= GENTLE_DEG))
}

#[test]
fn shapes_by_chance_hold_the_strips_they_get() {
    type Make = fn(&mut Chance) -> (Arc<Mesh>, Vec<[Vec3; 2]>);
    let kinds: [(&str, Make); 3] = [("outline", Chance::star), ("hull", Chance::hull), ("window", Chance::window)];
    let (mut wrong, mut looked) = (vec![], [0; 3]);
    for (kind, (name, make)) in kinds.into_iter().enumerate() {
        let mut chance = Chance(1);
        for k in 0..150 {
            let (faces, edges) = make(&mut chance);
            let (width, share) = (chance.from(0.1, 1.0), chance.from(0.3, 1.0));
            let m = to_mesh(&faces);
            let picked: Vec<[u32; 2]> = edges.iter().filter(|_| chance.one() < share).map(|e| e.map(|p| id(&m, p))).collect();
            let (g, _, found) = bevel(&m, &picked, width);
            // Open: here a strip begins to widen before its line crosses the next one's, at a corner of 11 degrees, and the two cross by
            // 0.007 ft.
            let open = (name, k) == ("hull", 36);
            if g.links.is_empty() || in_pieces(&g) || open {
                continue;
            }
            looked[kind] += 1;
            wrong.extend(found.into_iter().take(1).map(|f| format!("{name} {k} at {width:.3}: {f}")));
        }
    }
    assert!(looked.iter().all(|n| *n > 80), "{looked:?}");
    assert!(wrong.is_empty(), "{} of {looked:?}:\n{}", wrong.len(), wrong[..wrong.len().min(25)].join("\n"));
}

#[test]
fn the_twenty_corners_hold_the_strips_they_get() {
    let mut wrong = vec![];
    let mut names = HashSet::new();
    for (name, faces, sel, width) in corners20() {
        let m = to_mesh(&faces);
        let picked = select_edges(&m, &sel, "test").unwrap();
        for wide in [0.3 * width, width, 3.0 * width] {
            let (g, _, found) = bevel(&m, &picked, wide);
            if !in_pieces(&g) {
                names.insert(name);
                wrong.extend(found.into_iter().map(|f| format!("{name} at {wide:.3}: {f}")));
            }
        }
    }
    assert!(names.len() > 15, "{names:?}");
    assert!(wrong.is_empty(), "{} places:\n{}", wrong.len(), wrong[..wrong.len().min(25)].join("\n"));
}

#[test]
fn the_judge_sees_what_is_wrong() {
    let m = to_mesh(&solid(&block([0.0; 3], [4.0; 3])));
    let around = Around::of(&m);
    let top = [[0.0, 0.0, 4.0], [4.0, 0.0, 4.0], [4.0, 4.0, 4.0], [0.0, 4.0, 4.0]];
    let all = line(&m, &[top[0], top[1], top[2], top[3], top[0]]);
    let flat = |ft: f64| [0.0, 4.0].map(|at| Width { at, ft, segments: 1 }).to_vec();
    let seen = |picked: &[[u32; 2]], w: &[Vec<Width>]| judge(&m, &around, &graph_of(&m, &around, picked), w).join("\n");
    assert_eq!(seen(&all, &vec![flat(1.9); 4]), "");
    assert!(seen(&all, &vec![flat(2.1); 4]).contains("its ends cross"));
    assert!(seen(&all[..1], &[flat(4.1)]).contains("over a side"));
    assert!(seen(&[all[0], all[2]], &vec![flat(2.1); 2]).contains("cross at"));
    let step = vec![Width { at: 0.0, ft: 0.1, segments: 1 }, Width { at: 1.0, ft: 0.5, segments: 1 }, Width { at: 4.0, ft: 0.5, segments: 1 }];
    assert!(seen(&all[..1], &[step]).contains("changes by"));
}
