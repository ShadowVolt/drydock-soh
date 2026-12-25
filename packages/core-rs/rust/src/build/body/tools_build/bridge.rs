// SPDX-License-Identifier: MIT
//! Bridge inside one net: a tube between two rims, each round some areas, which go, or an open one.
//!
//! - **Point to point,** from where the two rims lie nearest to each other, turned by `twist`. Where one has fewer points, points are put on its lines across from the other's, so
//!   that every wall has four sides; the areas beside keep their shape, as a point in the middle of a side is no corner.
//! - **Straight walls** are straight from rim to rim, 'smooth' ones leave each end the way it faces, by one curved line. A number of segments makes so many rows of areas.
//! - **Hard or soft** goes by the angle at which the walls meet each other and what they stand on.

use super::sheet::{as_ring_goes, at, is_level, lerp_cubic, turned, plain, part, Cubic};
use super::work::{count, facing_all, said, Region, Work};
use super::super::net::{Net, OnLine};
use super::super::patch::Surfaces;
use super::super::skin::skin;
use super::super::draft::point_in;
use super::super::went::Changed;
use super::Rim;
use crate::build::hull::bridge::{best_turn, rail_controls, checked_options, folds, lengths_of, BridgeOptions, CheckedOptions};
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::edge_crossing;
use crate::companion::body::BodyDrawing;
use crate::format::errors::SohError;
use crate::model::mat4::{apply_point, Mat4};
use crate::vec3::{add, distance, dot, length, newell, scale, sub, unit_recip_or_zero as unit, Vec3};
use std::collections::HashSet;

/// Rims with more points than this can't be joined to one with fewer.
const MOST_POINTS: usize = 256;
/// The most rows of areas.
const MOST_ROWS: f64 = 64.0;
/// A point is the mirror image of another within this, as in net.rs.
const IMAGE_FT: f64 = 0.005;

/// One end: its rim as what filled it ran round it, so that the tube goes on from there.
struct End {
    /// Its points, and the line from each to the next.
    points: Vec<u32>,
    lines: Vec<u32>,
    /// The curves of those lines, that way round.
    curves: Vec<Cubic>,
    /// The areas that go.
    areas: Vec<u32>,
    /// The areas that stay beside each line, whose paint the walls take.
    beside: Vec<Option<u32>>,
    out: Vec3,
    centre: Vec3,
}

pub(super) fn bridged(b: &BodyDrawing, ends: &[Rim; 2], o: &BridgeOptions, across: Option<&Mat4>) -> Result<Changed, SohError> {
    let o = checked_options(o, "bridge")?;
    if o.segments.is_some_and(|n| n > MOST_ROWS) {
        return said(format!("segments must be a whole number from 1 to {MOST_ROWS} on a body"));
    }
    let net = Net::of(b)?;
    let mut work = Work::of(b, &net);
    let all = work.all.clone();
    let mut pairs = vec![[end_of(&all, &ends[0])?, end_of(&all, &ends[1])?]];
    if let Some(m) = across {
        let image = [image_of(&net, m, &ends[0]), image_of(&net, m, &ends[1])];
        let own = ends.each_ref().map(|e| ids(e));
        if let [Some(x), Some(y)] = &image {
            let (ix, iy) = (ids(x), ids(y));
            let same = (ix == own[0] && iy == own[1]) || (ix == own[1] && iy == own[0]);
            if !same {
                if ix == own[0] || iy == own[1] {
                    return said("one end lies across the middle and the other on one side, so the bridge can't be the same on both; turn Symmetry off, or select two ends of one kind".to_owned());
                }
                pairs.push([end_of(&all, x)?, end_of(&all, y)?]);
            }
        }
    }
    let mut walls = 0;
    let mut put = 0;
    for p in &pairs {
        let made = joined(&mut work, p, &o)?;
        (walls, put) = (walls + made.0, put + made.1);
    }
    let mut notes = vec![format!("{} joined by {}", if pairs.len() > 1 { "4 rims were" } else { "2 rims were" }, count(walls, "wall"))];
    if put > 0 {
        notes.push(format!("the rims had different numbers of points, so the one with fewer got {put} more"));
    }
    if o.patch.is_some() {
        notes.push("the walls took the paint beside them: attributes for the tube alone aren't set on a body, so paint its faces after".to_owned());
    }
    work.done(notes)
}

fn ids(e: &Rim) -> Vec<u32> {
    let mut out = match e {
        Rim::Areas(l) | Rim::Opening(l) => l.clone(),
    };
    out.sort_unstable();
    out
}

/// The same rim on the other side. None where the body has none there.
fn image_of(net: &Net, m: &Mat4, e: &Rim) -> Option<Rim> {
    let point = |p: u32| {
        let to = apply_point(m, &net.at(p));
        net.body.points.iter().map(|q| (distance(&q.at, &to), q.id)).filter(|x| x.0 <= IMAGE_FT).fold(None, |best: Option<(f64, u32)>, x| if best.is_none_or(|b| x.0 < b.0) { Some(x) } else { best }).map(|x| x.1)
    };
    let line = |l: u32| {
        let [p, q] = net.line_by(l)?.ends;
        net.line(point(p)?, point(q)?).map(|l| l.id)
    };
    Some(match e {
        Rim::Opening(l) => Rim::Opening(l.iter().map(|l| line(*l)).collect::<Option<_>>()?),
        Rim::Areas(l) => Rim::Areas(
            l.iter()
                .map(|a| {
                    let mut ring = net.area(*a)?.ring.iter().map(|p| point(*p)).collect::<Option<Vec<_>>>()?;
                    let first = net.line(ring[0], ring[1])?.id;
                    ring.sort_unstable();
                    net.beside(first).iter().copied().find(|x| {
                        let mut r = net.area(*x).map_or(vec![], |a| a.ring.clone());
                        r.sort_unstable();
                        r == ring
                    })
                })
                .collect::<Option<_>>()?,
        ),
    })
}

fn end_of(all: &Surfaces, e: &Rim) -> Result<End, SohError> {
    let net = all.net;
    let (mut points, mut lines, mut curves, mut beside, mut areas) = (vec![], vec![], vec![], vec![], vec![]);
    let out;
    match e {
        Rim::Areas(l) => {
            let region = Region::of(net, l, "a tube")?;
            let loops = region.loops();
            let [round] = &loops[..] else {
                let place = point_text(&net.at(region.rim[loops[0][0]].ends[0]));
                return said(format!("the faces at {place} have {} edges round them; a bridge needs one, so select faces whose edge goes round once", loops.len()));
            };
            for r in round.iter().map(|i| region.rim[*i]) {
                points.push(r.ends[0]);
                lines.push(r.line);
                curves.push(as_ring_goes(all, r.area, r.line));
                beside.push(net.beside(r.line).iter().copied().find(|a| !region.has(*a)));
            }
            out = facing_all(all, l);
            areas.extend(l);
        }
        Rim::Opening(l) => {
            let Some(first) = l.first().and_then(|l| net.line_by(*l)) else { return said("name an edge of the open rim".to_owned()) };
            let place = point_text(&crate::vec3::mid(&net.at(first.ends[0]), &net.at(first.ends[1])));
            let [_] = *net.beside(first.id) else {
                return said(format!("the edge at {place} isn't on an open rim: it has faces on both sides; name one with a face on one side only"));
            };
            // As what filled it would run, against the area that is there.
            let runs = |l: u32| net.line_by(l).map_or([0; 2], |x| if net.goes_along(net.beside(l)[0], l) { [x.ends[1], x.ends[0]] } else { x.ends });
            let mut l = first.id;
            loop {
                let [p, q] = runs(l);
                points.push(p);
                lines.push(l);
                curves.push(turned(as_ring_goes(all, net.beside(l)[0], l)));
                beside.push(Some(net.beside(l)[0]));
                if q == points[0] {
                    break;
                }
                let mut next = net.lines_at(q).iter().copied().filter(|x| net.beside(*x).len() == 1 && runs(*x)[0] == q);
                let (Some(one), None) = (next.next(), next.next()) else {
                    return said(format!("the open rim at {place} meets itself at {}; a bridge needs one that goes round once", point_text(&net.at(q))));
                };
                if points.contains(&q) {
                    return said(format!("the open rim at {place} meets itself at {}; a bridge needs one that goes round once", point_text(&net.at(q))));
                }
                l = one;
            }
            out = newell(&points.iter().map(|p| net.at(*p)).collect::<Vec<_>>());
        }
    }
    let centre = scale(&points.iter().fold([0.0; 3], |s, p| add(&s, &net.at(*p))), 1.0 / points.len() as f64);
    if !(length(&out) > 1e-9) {
        return said(format!("the rim at {} faces no way; choose another", point_text(&centre)));
    }
    Ok(End { points, lines, curves, areas, beside, out: unit(&out), centre })
}

/// One tube. Gives how many walls it has, and how many points were put on the rim with fewer.
fn joined(work: &mut Work, ends: &[End; 2], o: &CheckedOptions) -> Result<(usize, usize), SohError> {
    let net = work.net;
    let [a, b] = ends;
    if let Some(p) = a.points.iter().find(|p| b.points.contains(p)) {
        return said(format!("the two ends share a point at {}; select ends with no corner in common", point_text(&net.at(*p))));
    }
    let to = sub(&b.centre, &a.centre);
    if !(dot(&a.out, &to) > 0.0) || !(dot(&b.out, &to) < 0.0) {
        return said(format!("the ends face away from each other (the one at {} and the one at {}); select ends that face each other, or move them so each faces the other", point_text(&a.centre), point_text(&b.centre)));
    }
    // Both the same way round the tube: the second against its own.
    let mut one = Round { points: a.points.clone(), curves: a.curves.clone(), lines: a.lines.clone() };
    let n = b.points.len();
    let mut two = Round {
        points: (0..n).map(|i| b.points[(n - i) % n]).collect(),
        curves: (0..n).map(|i| turned(b.curves[n - 1 - i])).collect(),
        lines: (0..n).map(|i| b.lines[n - 1 - i]).collect(),
    };
    // The paint goes by the lines of the first end, before any is parted.
    let beside: Vec<([u32; 2], Option<u32>)> = (0..a.points.len()).map(|i| ([a.points[i], a.points[(i + 1) % a.points.len()]], a.beside[i])).collect();
    let mut put = 0;
    let turn = o.twist;
    let start = if one.points.len() == n {
        let (p, q) = (one.places(), two.places());
        let near = best_turn(n, &|r| (0..n).map(|i| square(&p[i], &q[(i + r) % n])).sum());
        ((near as f64 + turn).rem_euclid(n as f64)) as usize
    } else {
        let first_has_more = one.points.len() > n;
        let (more, fewer) = if first_has_more { (&mut one, &mut two) } else { (&mut two, &mut one) };
        if more.points.len() > MOST_POINTS {
            return said(format!("ends with different numbers of points can have at most {MOST_POINTS}, and one has {}", more.points.len()));
        }
        put = more.points.len() - fewer.points.len();
        let at = fewer.filled(work, more, if first_has_more { turn } else { -turn })?;
        // `at`: the point of the one with more that lies across from the first of the other.
        let m = more.points.len();
        if first_has_more { (m - at) % m } else { at }
    };
    let n = one.points.len();
    let two = Round { points: (0..n).map(|i| two.points[(i + start) % n]).collect(), curves: (0..n).map(|i| two.curves[(i + start) % n]).collect(), lines: vec![] };

    // The rails, and the rows of points along them.
    let span = distance(&a.centre, &b.centre);
    let (p, q) = (one.places(), two.places());
    let rails: Vec<Cubic> = (0..n).map(|i| if o.smooth { rail_controls(&p[i], &q[i], &a.out, &b.out, span, o.strength) } else { plain(p[i], q[i]) }).collect();
    let rows = o.segments.unwrap_or(1.0) as usize;
    let mut points = vec![one.points.clone()];
    for k in 1..rows {
        points.push(rails.iter().map(|c| work.point(at(c, k as f64 / rows as f64))).collect());
    }
    points.push(two.points.clone());
    for k in 0..rows {
        for i in 0..n {
            let j = (i + 1) % n;
            let corners = [points[k][i], points[k][j], points[k + 1][j], points[k + 1][i]].map(|p| work.draft.to.points.iter().find(|x| x.id == p).map_or([f64::NAN; 3], |x| x.at));
            if folds(&corners) {
                return said(format!("the bridge folds over at {}: the ends meet at too sharp an angle, or their points pair up askew; turn the ends to face each other more squarely, or try another twist", point_text(&corners[0])));
            }
        }
    }
    clear_way(work.b, &rails, ends)?;
    a.areas.iter().chain(&b.areas).for_each(|x| work.draft.parted(*x, vec![]));
    for (i, rail) in rails.iter().enumerate() {
        for k in 0..rows {
            let c = part(rail, k as f64 / rows as f64, (k + 1) as f64 / rows as f64);
            let id = work.line(points[k][i], points[k + 1][i], c);
            work.draft.change_line(id, |l| l.straight = is_level(&c));
            work.settle(id);
        }
    }
    for (k, row) in points.iter().enumerate() {
        for i in 0..n {
            let j = (i + 1) % n;
            let id = if k == 0 || k == rows {
                work.draft.line(row[i], row[j])
            } else {
                // Between the two rims the lines round the tube change evenly from one to the other.
                let t = k as f64 / rows as f64;
                let (x, y) = (at(&rails[i], t), at(&rails[j], t));
                let mut c = lerp_cubic(&one.curves[i], &two.curves[i], t);
                let (a, b) = (sub(&x, &c[0]), sub(&y, &c[3]));
                c = super::sheet::carried(&c, &a, &b);
                work.line(row[i], row[j], c)
            };
            work.settle(id);
        }
    }
    for k in 0..rows {
        for i in 0..n {
            let j = (i + 1) % n;
            // The area beside the line of the first end that this stretch is of.
            let of = beside.iter().rev().find(|x| x.0[0] == points[0][i]).or_else(|| (1..n).find_map(|back| beside.iter().find(|x| x.0[0] == points[0][(i + n - back) % n]))).and_then(|x| x.1);
            work.draft.area(&[points[k][i], points[k][j], points[k + 1][j], points[k + 1][i]], of);
        }
    }
    Ok((n * rows, put))
}

fn square(a: &Vec3, b: &Vec3) -> f64 {
    let d = sub(a, b);
    dot(&d, &d)
}

/// A rim: its points, and the line and curve from each to the next.
struct Round {
    points: Vec<u32>,
    curves: Vec<Cubic>,
    lines: Vec<u32>,
}

impl Round {
    fn places(&self) -> Vec<Vec3> {
        self.curves.iter().map(|c| c[0]).collect()
    }

    /// Puts points on this rim until it has as many as one with more. Each of its own goes to one of the other, in order, so that the squares of the ways are least; between them the
    /// new ones lie as far along as the other's do. Gives which of the other lies across from its first.
    fn filled(&mut self, work: &mut Work, more: &Round, twist: f64) -> Result<usize, SohError> {
        let (own, other) = (self.places(), more.places());
        let (n, m) = (own.len(), other.len());
        let mut best: (f64, Vec<usize>) = (f64::INFINITY, vec![]);
        for first in 0..m {
            // cost[i][g]: the least with point i at the g-th after `first`, and the place before it.
            let cost = |i: usize, g: usize| square(&own[i], &other[(first + g) % m]);
            let mut sums = vec![vec![(f64::INFINITY, 0); m]; n];
            sums[0][0] = (cost(0, 0), 0);
            for i in 1..n {
                let mut least = (f64::INFINITY, 0);
                for g in i..m {
                    if sums[i - 1][g - 1].0 < least.0 {
                        least = (sums[i - 1][g - 1].0, g - 1);
                    }
                    sums[i][g] = (least.0 + cost(i, g), least.1);
                }
            }
            let Some(end) = (n - 1..m).reduce(|x, y| if sums[n - 1][y].0 < sums[n - 1][x].0 { y } else { x }) else { continue };
            if sums[n - 1][end].0 < best.0 - 1e-9 * best.0.min(1e9) || best.1.is_empty() {
                let mut at = vec![end; n];
                for i in (1..n).rev() {
                    at[i - 1] = sums[i][at[i]].1;
                }
                best = (sums[n - 1][end].0, at.iter().map(|g| first + g).collect());
            }
        }
        let first = (best.1[0] as f64 + twist).rem_euclid(m as f64) as usize;
        let steps: Vec<usize> = (0..n).map(|i| if i + 1 < n { best.1[i + 1] - best.1[i] } else { m - (best.1[n - 1] - best.1[0]) }).collect();
        let far = lengths_of(&other);
        let gone = |g: usize| far[g % m] + far[m] * (g / m) as f64;
        let (mut points, mut curves) = (vec![], vec![]);
        let mut g = first;
        for i in 0..n {
            let whole = gone(g + steps[i]) - gone(g);
            let shares: Vec<f64> = (0..=steps[i]).map(|k| if k == steps[i] { 1.0 } else { (gone(g + k) - gone(g)) / whole }).collect();
            points.push(self.points[i]);
            let line = self.lines[i];
            let along = work.net.line_by(line).is_some_and(|l| l.ends[0] == self.points[i]);
            for s in &shares[1..steps[i]] {
                let new = point_in(work.net, &mut work.draft, OnLine { line, at: if along { *s } else { 1.0 - s } })?;
                points.push(new);
            }
            curves.extend(shares.windows(2).map(|s| part(&self.curves[i], s[0], s[1])));
            g += steps[i];
        }
        (self.points, self.curves, self.lines) = (points, curves, vec![]);
        Ok(first)
    }
}

/// Refuses a tube that has to go through the body.
fn clear_way(b: &BodyDrawing, rails: &[Cubic], ends: &[End; 2]) -> Result<(), SohError> {
    const STEPS: usize = 16;
    let gone: HashSet<u32> = ends.iter().flat_map(|e| e.areas.iter().copied()).collect();
    let skin = skin(b)?;
    let pos = skin.faces.shape.pos.view();
    let others: Vec<[Vec3; 3]> = skin.of.iter().enumerate().filter(|(_, of)| !gone.contains(&of.area)).flat_map(|(f, _)| pos.tris_of(skin.faces.tris(f as u32)).map(|t| t.map(|p| *p))).collect();
    for c in rails {
        for k in 0..STEPS {
            // Not where it leaves its own rim, on which the skin beside it ends.
            let t = |k: usize| 0.01 + 0.98 * k as f64 / STEPS as f64;
            let (x, y) = (at(c, t(k)), at(c, t(k + 1)));
            if others.iter().any(|t| edge_crossing(&x, &y, t).is_some()) {
                return said(format!("the bridge runs into the body at {}; move the ends or what is between them so the tube has a clear way", point_text(&crate::vec3::mid(&x, &y))));
            }
        }
    }
    Ok(())
}
