// SPDX-License-Identifier: MIT
//! The plan arrangement of room outlines.
//!
//! Input, i32 words: the outline count, then per outline its id (read as u32), its corner count n, and n (x, y) pairs
//! in grid steps (thousandths of a foot), |x|, |y| <= 2^30. An outline is a simple polygon, either way round; repeated
//! corners are skipped. Since the corners are integers they are on the grid already.
//!
//! Result, i32 words: [status, word count of the whole result, faces..., regions...], where faces and regions are each
//! a count and then, per face, the cover count and the sorted, distinct ids covering it (as u32), the loop count, and
//! per loop its corner count and (x, y) pairs. The first loop is the outline, counterclockwise; the rest are holes,
//! clockwise. A loop starts at its least corner (by x, then y); holes go by their first corner; faces go by their
//! outline's corners. Status 0 is success; 1, an input word count that doesn't match; 2, a corner beyond 2^30.
//!
//! Faces: every face of the arrangement of the snapped edges inside at least one outline (its winding number is not
//! zero), with the ids of the outlines over it. Regions: those faces joined across every edge whose two faces have
//! the same cover. Every corner of every loop is a corner of the arrangement, so neighbors share corners exactly
//! (no corner of one loop lies on the middle of another's edge).

use crate::kernels::exact::Pt;
use crate::kernels::faces::{sweep, Edge};
use crate::kernels::loops::{area2, Graph, NO_LABEL};
use crate::kernels::snap::{snap_round, Piece};
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

const LIMIT: i64 = 1 << 30;

struct Out {
    words: Vec<i32>,
}

fn fail(status: i32) -> Vec<i32> {
    vec![status, 2]
}

/// Reads the input into edge pieces and the ids; None with a status on a bad input.
fn read(inp: &[i32]) -> Result<(Vec<Piece>, Vec<u32>), i32> {
    let mut at = 0usize;
    let mut next = || -> Result<i32, i32> {
        let v = *inp.get(at).ok_or(1)?;
        at += 1;
        Ok(v)
    };
    let count = next()?;
    if count < 0 {
        return Err(1);
    }
    let mut pieces = Vec::new();
    let mut ids = Vec::with_capacity(count as usize);
    let mut pts: Vec<Pt> = Vec::new();
    for poly in 0..count as u32 {
        ids.push(next()? as u32);
        let n = next()?;
        if n < 0 {
            return Err(1);
        }
        pts.clear();
        for _ in 0..n {
            let x = next()? as i64;
            let y = next()? as i64;
            if x.abs() > LIMIT || y.abs() > LIMIT {
                return Err(2);
            }
            let p = Pt { x, y };
            if pts.last() != Some(&p) {
                pts.push(p);
            }
        }
        while pts.len() > 1 && pts.first() == pts.last() {
            pts.pop();
        }
        if pts.len() < 3 {
            continue;
        }
        let a2 = area2_pts(&pts);
        let s: i32 = if a2 < 0 { -1 } else { 1 };
        for i in 0..pts.len() {
            let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
            let (a, b, w) = if p < q { (p, q, s) } else { (q, p, -s) };
            pieces.push(Piece { a, b, poly, w });
        }
    }
    if at != inp.len() {
        return Err(1);
    }
    Ok((pieces, ids))
}

fn area2_pts(p: &[Pt]) -> i128 {
    let mut s = 0i128;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        s += a.x as i128 * b.y as i128 - b.x as i128 * a.y as i128;
    }
    s
}

/// The snapped pieces merged into edges, each once, with the windings of every outline that runs along it.
fn merge(mut pieces: Vec<Piece>) -> (Vec<Edge>, Vec<(u32, i32)>) {
    pieces.sort_unstable_by(|p, q| p.a.cmp(&q.a).then(p.b.cmp(&q.b)).then(p.poly.cmp(&q.poly)));
    let mut edges = Vec::new();
    let mut contrib: Vec<(u32, i32)> = Vec::new();
    let mut i = 0;
    while i < pieces.len() {
        let (a, b) = (pieces[i].a, pieces[i].b);
        let c0 = contrib.len() as u32;
        while i < pieces.len() && pieces[i].a == a && pieces[i].b == b {
            let poly = pieces[i].poly;
            let mut w = 0;
            while i < pieces.len() && pieces[i].a == a && pieces[i].b == b && pieces[i].poly == poly {
                w += pieces[i].w;
                i += 1;
            }
            if w != 0 {
                contrib.push((poly, w));
            }
        }
        // An edge no outline crosses on balance (a collapsed spike) bounds nothing: it is left out.
        if contrib.len() as u32 > c0 {
            edges.push(Edge { a, b, c0, c1: contrib.len() as u32 });
        }
    }
    (edges, contrib)
}

fn find(uf: &mut [u32], mut x: u32) -> u32 {
    while uf[x as usize] != x {
        let p = uf[uf[x as usize] as usize];
        uf[x as usize] = p;
        x = p;
    }
    x
}

/// One output face or region: its cover and its loops (corner indices), the outline first.
struct Item {
    cover: (u32, u32),
    loops: Vec<Vec<u32>>,
}

/// The loops of a labeling, grouped by label, each started at its least corner, outlines first, in a fixed order.
fn items(g: &Graph, left: &[u32], labels: u32, cover_of: &[(u32, u32)]) -> Vec<Item> {
    let mut by: Vec<Vec<Vec<u32>>> = (0..labels).map(|_| Vec::new()).collect();
    for (label, mut lp) in g.loops(left) {
        // Corner indices follow the corners' order, so the least index is the least corner.
        let m = (0..lp.len()).min_by_key(|&i| lp[i]).unwrap();
        lp.rotate_left(m);
        by[label as usize].push(lp);
    }
    let mut out: Vec<Item> = Vec::new();
    for (label, mut lps) in by.into_iter().enumerate() {
        if lps.is_empty() {
            continue;
        }
        // The outline (the one counterclockwise loop) first, then the holes by their first corner.
        lps.sort_by(|p, q| {
            let (sp, sq) = (area2(&g.verts, p) > 0, area2(&g.verts, q) > 0);
            sq.cmp(&sp).then_with(|| p.cmp(q))
        });
        out.push(Item { cover: cover_of[label], loops: lps });
    }
    out
}

fn write(out: &mut Out, g: &Graph, ids: &[u32], items: &[Item]) {
    out.words.push(items.len() as i32);
    for it in items {
        let c = &ids[it.cover.0 as usize..it.cover.1 as usize];
        out.words.push(c.len() as i32);
        out.words.extend(c.iter().map(|&v| v as i32));
        out.words.push(it.loops.len() as i32);
        for lp in &it.loops {
            out.words.push(lp.len() as i32);
            for &v in lp {
                let p = g.verts[v as usize];
                out.words.push(p.x as i32);
                out.words.push(p.y as i32);
            }
        }
    }
}

pub fn run(inp: &[i32]) -> Vec<i32> {
    let (pieces, ids) = match read(inp) {
        Ok(r) => r,
        Err(s) => return fail(s),
    };
    let snapped = snap_round(&pieces);
    let (edges, contrib) = merge(snapped);
    let faces = sweep(&edges, &contrib);

    // Each face's cover: the distinct ids of the outlines whose winding there is not zero, sorted.
    let mut cover_pool: Vec<u32> = Vec::new();
    let mut cover: Vec<(u32, u32)> = Vec::with_capacity(faces.count as usize);
    for f in 0..faces.count as usize {
        let s = cover_pool.len();
        for &(poly, _) in &faces.wind[faces.w0[f] as usize..faces.w0[f + 1] as usize] {
            cover_pool.push(ids[poly as usize]);
        }
        cover_pool[s..].sort_unstable();
        let mut k = s;
        for j in s..cover_pool.len() {
            if j == s || cover_pool[j] != cover_pool[k - 1] {
                cover_pool[k] = cover_pool[j];
                k += 1;
            }
        }
        cover_pool.truncate(k);
        cover.push((s as u32, k as u32));
    }
    let covered = |f: u32| cover[f as usize].1 > cover[f as usize].0;
    let same = |f: u32, g: u32| {
        let (a, b) = (cover[f as usize], cover[g as usize]);
        cover_pool[a.0 as usize..a.1 as usize] == cover_pool[b.0 as usize..b.1 as usize]
    };

    let graph = Graph::new(&edges);
    // Half-edge 2i runs a -> b; its left face is `faces.left[i]`.
    let mut left_face = vec![NO_LABEL; edges.len() * 2];
    for i in 0..edges.len() {
        let (l, r) = (faces.left[i], faces.right[i]);
        left_face[2 * i] = if covered(l) { l } else { NO_LABEL };
        left_face[2 * i + 1] = if covered(r) { r } else { NO_LABEL };
    }

    // Regions: faces joined across edges between equal covers.
    let mut uf: Vec<u32> = (0..faces.count).collect();
    for i in 0..edges.len() {
        let (l, r) = (faces.left[i], faces.right[i]);
        if l != r && covered(l) && covered(r) && same(l, r) {
            let (a, b) = (find(&mut uf, l), find(&mut uf, r));
            if a != b {
                let (lo, hi) = if a < b { (a, b) } else { (b, a) };
                uf[hi as usize] = lo;
            }
        }
    }
    let left_region: Vec<u32> =
        left_face.iter().map(|&f| if f == NO_LABEL { NO_LABEL } else { find(&mut uf, f) }).collect();

    let mut face_items = items(&graph, &left_face, faces.count, &cover);
    let mut region_items = items(&graph, &left_region, faces.count, &cover);
    let order = |p: &Item, q: &Item| -> Ordering {
        p.loops[0].cmp(&q.loops[0]).then_with(|| {
            cover_pool[p.cover.0 as usize..p.cover.1 as usize].cmp(&cover_pool[q.cover.0 as usize..q.cover.1 as usize])
        })
    };
    face_items.sort_by(order);
    region_items.sort_by(order);

    let mut out = Out { words: vec![0, 0] };
    write(&mut out, &graph, &cover_pool, &face_items);
    write(&mut out, &graph, &cover_pool, &region_items);
    let n = out.words.len() as i32;
    out.words[1] = n;
    out.words
}
