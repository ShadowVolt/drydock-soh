// SPDX-License-Identifier: MIT
//! The plan arrangement as the interior uses it: outlines seen from above in feet in, one map of points and faces out. The
//! work is the kernel's (kernels/arrangement.rs), all in thousandths of a foot as whole numbers, so neighbors share their
//! corners exactly and nothing is welded afterward. Snap first, join second: corners that differ by under a step are one
//! before anything is joined.

use crate::format::errors::SohError;
use crate::js::jsmath::hypot2;
use crate::js::jsnum::js_round;
use crate::kernels::arrangement;
use crate::vec3::{area_twice, Vec2};
use std::collections::HashMap;

/// Steps to a foot. Outlines may reach 2^30 steps, over a million feet, from the origin.
pub const STEPS_PER_FT: f64 = 1000.0;

/// A closed outline with a number of its own. Several may share one: their areas count as one.
#[derive(Clone, PartialEq, Debug)]
pub struct PlanOutline {
    pub id: u32,
    pub points: Vec<Vec2>,
}

/// One area of the map: which outlines lie over it, its outline counterclockwise, then its holes clockwise, each as places in
/// `PlanMap.points`.
#[derive(Clone, PartialEq, Debug)]
pub struct PlanArea {
    pub over: Vec<u32>,
    pub loops: Vec<Vec<u32>>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct PlanMap {
    /// Every corner once, in feet: the shared corners a shell is built on.
    pub points: Vec<Vec2>,
    /// The smallest areas, and those joined across every side whose two areas have the same outlines over them.
    pub cells: Vec<PlanArea>,
    pub regions: Vec<PlanArea>,
}

/// The farthest a corner may be from the origin, in steps (kernels/arrangement.rs).
const REACH: f64 = (1u32 << 30) as f64;

/// A corner in steps.
fn step(p: &Vec2) -> Option<[i32; 2]> {
    let s = p.map(|x| js_round(x * STEPS_PER_FT));
    s.iter().all(|x| x.abs() <= REACH).then(|| s.map(|x| x as i32))
}

/// The map of some outlines. Refused for a corner past the kernel's reach.
pub fn arrange(outlines: &[PlanOutline]) -> Result<PlanMap, SohError> {
    let far = || SohError::new("an outline has a corner too far away, or one that isn't a number. Nothing was changed.");
    let mut words: Vec<i32> = vec![outlines.len() as i32];
    for o in outlines {
        words.extend([o.id as i32, o.points.len() as i32]);
        for p in &o.points {
            words.extend(step(p).ok_or_else(far)?);
        }
    }
    let out = arrangement::run(&words);
    if out[0] != 0 {
        return Err(far());
    }
    let mut read = out[2..].iter().copied();
    let mut next = || read.next().unwrap_or(0);
    let (mut points, mut at) = (vec![], HashMap::new());
    let mut areas = || -> Vec<PlanArea> {
        let count = next();
        let mut all = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let n = next();
            let over = (0..n).map(|_| next() as u32).collect();
            let n = next();
            let mut loops = Vec::with_capacity(n as usize);
            for _ in 0..n {
                let n = next();
                let mut l = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    let p = [next(), next()];
                    l.push(*at.entry(p).or_insert_with(|| {
                        points.push(p.map(|x| f64::from(x) / STEPS_PER_FT));
                        points.len() as u32 - 1
                    }));
                }
                loops.push(l);
            }
            all.push(PlanArea { over, loops });
        }
        all
    };
    let (cells, regions) = (areas(), areas());
    Ok(PlanMap { points, cells, regions })
}

/// The unit way from `a` to `b`, or None when they are one point.
pub(super) fn way(a: &Vec2, b: &Vec2) -> Option<Vec2> {
    let l = hypot2(b[0] - a[0], b[1] - a[1]);
    (l > 1e-9).then(|| [(b[0] - a[0]) / l, (b[1] - a[1]) / l])
}

/// The outline moved inward by `by_ft` where `inward` says so of a side, by its number: a side that joins another piece isn't set
/// in. None when nothing is left.
pub fn set_in(points: &[Vec2], by_ft: f64, inward: &dyn Fn(usize) -> bool) -> Option<Vec<Vec2>> {
    let turn = if area_twice(points) < 0.0 { -1.0 } else { 1.0 };
    let n = points.len();
    // Each side's way, its inward normal and how far it goes in; one of no length is left out.
    let sides: Vec<(Vec2, Vec2, Vec2, f64)> = (0..n)
        .filter_map(|i| {
            let (a, b) = (&points[i], &points[(i + 1) % n]);
            let d = way(a, b)?;
            Some((*a, d, [-d[1] * turn, d[0] * turn], if inward(i) { by_ft } else { 0.0 }))
        })
        .collect();
    let m = sides.len();
    if m < 3 {
        return None;
    }
    // The corners at the start of each side: one, or two where a straight run goes in for a part of its length.
    let mut out = vec![];
    let mut first = Vec::with_capacity(m);
    let mut last = Vec::with_capacity(m);
    for i in 0..m {
        let ((_, d0, n0, k0), (p, d1, n1, k1)) = (&sides[(i + m - 1) % m], &sides[i]);
        let sin = d0[0] * d1[1] - d0[1] * d1[0];
        if sin.abs() < 1e-6 {
            let ends = [[p[0] + n0[0] * k0, p[1] + n0[1] * k0], [p[0] + n1[0] * k1, p[1] + n1[1] * k1]];
            last.push(ends[0]);
            first.push(ends[1]);
            out.push(ends[0]);
            if (k0 - k1).abs() > 1e-9 {
                out.push(ends[1]);
            }
            continue;
        }
        // Where the two moved lines meet: p + x with x on both.
        let t = (n1[0] * k1 - n0[0] * k0) * d1[1] - (n1[1] * k1 - n0[1] * k0) * d1[0];
        let q = [p[0] + n0[0] * k0 + d0[0] * t / sin, p[1] + n0[1] * k0 + d0[1] * t / sin];
        last.push(q);
        first.push(q);
        out.push(q);
    }
    // Every side keeps its way, or the outline has turned over somewhere.
    let kept = (0..m).all(|i| {
        let (a, b, d) = (&first[i], &last[(i + 1) % m], &sides[i].1);
        (b[0] - a[0]) * d[0] + (b[1] - a[1]) * d[1] > 0.0
    });
    (kept && area_twice(&out) * turn > 0.0).then_some(out)
}
