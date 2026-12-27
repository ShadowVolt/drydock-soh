// SPDX-License-Identifier: MIT
//! What a section says of two parts beside each other: the gap between them, how deep one lies in the other, and how far one stands above the other.

use crate::format::parts::PartId;
use crate::geometry::joins::solid::Solid;
use crate::geometry::section::flat::{apart, area_of_cell, border, rect_gap, Flat, Near};
use crate::geometry::section::slice::{SectionLoop, SectionPart, SectionPlane};
use crate::geometry::section::TOUCH_FT;
use crate::interior::plan::{arrange, PlanArea, PlanMap, PlanOutline};
use crate::js::jsnum::{js_max, js_min};
use crate::vec3::{area_twice, Vec2, Vec3};
use std::collections::BTreeMap;

named! {
    pub enum RelationKind {
        /// The two don't meet at this plane.
        Gap = "gap",
        /// They touch, to 0.01 ft.
        Touch = "touch",
        /// One lies in the other.
        Overlap = "overlap",
    }
}

/// How two parts of a section sit against each other. Told of neighbors alone: of two that overlap or touch, and of two with a gap under
/// 10 ft and nothing else in it. Two that touch, or stand less than a foot apart, can have a second one, of a gap: the widest one where they face each other.
#[derive(Clone, Debug)]
pub struct Relation {
    pub kind: RelationKind,
    /// `a` is before `b` in the section's parts.
    pub a: PartId,
    pub b: PartId,
    /// Feet: the narrowest gap, or the widest in a pair's second relation; how deep the overlap goes at the most, square to the surface; 0 where they touch.
    /// An open part's line in a closed part is an overlap too, with no area.
    pub ft: f64,
    /// Where that is, from `a`'s surface to `b`'s, in the ship's coordinates.
    pub from: Vec3,
    pub to: Vec3,
    /// Of an overlap: the area both cover, as outlines like a part's. Empty for the others.
    pub loops: Vec<SectionLoop>,
    pub area_ft2: f64,
    /// Which one stands out beyond the other beside the place where they meet, and by how much there: a plate on a hull stands out by what is seen of it. Of
    /// several places where they meet, the one with the most.
    /// None where the two surfaces are level (0.01 ft), and for a gap.
    pub stands_out: Option<PartId>,
    pub out_ft: f64,
    /// How far the other one stands out too, somewhere else or another way: a block set back on another stands above it and has a ledge beside it. 0 for none, and never more than `out_ft`.
    pub other_out_ft: f64,
}

/// Two with a wider gap are no neighbors.
const NEIGHBORS_FT: f64 = 10.0;
/// Two this near each other are told of their widest gap too, when it is wider than the narrowest by `WIDER_FT`.
const NEARLY_FT: f64 = 1.0;
const WIDER_FT: f64 = 0.05;

/// The most pairs looked at: a pair takes a tenth of a millisecond, and a lot more where the two overlap.
const MOST_PAIRS: usize = 4000;

/// Every two parts of a section that are neighbors, and how many pairs were left out for time, those that are farthest apart. The overlaps first, the deepest first, then those that touch, then the gaps, the narrowest first.
pub fn relate(parts: &[(Solid, SectionPart)], plane: &SectionPlane) -> (Vec<Relation>, u32) {
    let flats: Vec<Flat> = parts.iter().map(|(_, p)| Flat::of(p)).collect();
    let mut out = vec![];
    let mut pairs: Vec<(f64, usize, usize)> = (0..flats.len()).flat_map(|j| (0..j).map(move |i| (i, j))).map(|(i, j)| (rect_gap(&flats[i].rect, &flats[j].rect), i, j)).filter(|p| p.0 < NEIGHBORS_FT).collect();
    let left = pairs.len().saturating_sub(MOST_PAIRS) as u32;
    if left > 0 {
        pairs.sort_by(|x, y| x.0.total_cmp(&y.0));
        pairs.truncate(MOST_PAIRS);
        pairs.sort_by_key(|p| (p.2, p.1));
    }
    for (_, i, j) in pairs {
        let (a, b) = (&flats[i], &flats[j]);
        let two = [&parts[i].1, &parts[j].1];
        let relation = |kind, n: &Near| Relation {
            kind,
            a: two[0].part,
            b: two[1].part,
            ft: n.ft,
            from: plane.in_ship(&n.here),
            to: plane.in_ship(&n.there),
            loops: vec![],
            area_ft2: 0.0,
            stands_out: None,
            out_ft: 0.0,
            other_out_ft: 0.0,
        };
        let with_out = |r: Relation, m: &Both| {
            let [first, second] = m.stands_out(plane);
            let who = if js_max(first, second) <= TOUCH_FT { None } else { Some(usize::from(second > first)) };
            let of = |x: f64| if x > TOUCH_FT { x } else { 0.0 };
            Relation { stands_out: who.map(|k| two[k].part), out_ft: of(js_max(first, second)), other_out_ft: of(js_min(first, second)), ..r }
        };
        let overlap = |n: &Near, m: Option<&Both>| {
            let r = relation(RelationKind::Overlap, n);
            let Some(m) = m else { return r };
            let (loops, area_ft2) = m.shared();
            with_out(Relation { loops, area_ft2, ..r }, m)
        };
        let filled = a.filled && b.filled;

        let deep = [a.deepest_in(b), b.deepest_in(a).map(Near::turned)].into_iter().flatten().max_by(|x, y| x.ft.total_cmp(&y.ft));
        if let Some(n) = deep {
            let map = filled.then(|| Both::of(two, [0.0; 2])).flatten();
            // Of two that lie far in each other the nearest way out is through the far side: how far one would have to move is what counts.
            let n = map.as_ref().filter(|_| a.is_ahead(&n) || b.is_ahead(&n.turned())).and_then(Both::across_shared).unwrap_or(n);
            out.push(overlap(&n, map.as_ref()));
            continue;
        }
        let near = a.nearest_to(b);
        if !(near.ft < NEIGHBORS_FT) {
            continue;
        }
        // What can be between them at all lies in the box round both.
        let both = [[0, 1].map(|k| js_min(a.rect[0][k], b.rect[0][k])), [0, 1].map(|k| js_max(a.rect[1][k], b.rect[1][k]))];
        let between: Vec<&Flat> = flats.iter().enumerate().filter(|(k, f)| *k != i && *k != j && rect_gap(&f.rect, &both) == 0.0).map(|x| x.1).collect();
        let free = |n: &Near| !between.iter().any(|f| f.lies_between(n));
        if near.ft <= TOUCH_FT {
            // Put together where they are a hair apart, so that their outlines meet.
            let moved = [near.here[0] - near.there[0], near.here[1] - near.there[1]];
            let map = filled.then(|| Both::of(two, moved)).flatten();
            // Two with the same outline lie in each other, though no side of one is inside the other.
            if let Some(n) = map.as_ref().and_then(Both::same_place) {
                out.push(overlap(&n, map.as_ref()));
                continue;
            }
            let r = relation(RelationKind::Touch, &Near { ft: 0.0, ..near });
            out.push(match &map {
                Some(m) => with_out(r, m),
                None => r,
            });
        } else if free(&near) {
            out.push(relation(RelationKind::Gap, &near));
        } else {
            continue;
        }
        if near.ft < NEARLY_FT {
            let wide = a.widest_to(b, NEIGHBORS_FT, free).filter(|w| w.ft > near.ft + WIDER_FT);
            out.extend(wide.map(|w| relation(RelationKind::Gap, &w)));
        }
    }
    let place = |r: &Relation| match r.kind {
        RelationKind::Overlap => (0, -r.ft),
        RelationKind::Touch => (1, 0.0),
        RelationKind::Gap => (2, r.ft),
    };
    out.sort_by(|x, y| place(x).0.cmp(&place(y).0).then(place(x).1.total_cmp(&place(y).1)));
    (out, left)
}

/// The parts an area of the map is in: the first, the second, or both.
const FIRST: u8 = 1;
const SECOND: u8 = 2;
const BOTH: u8 = FIRST | SECOND;

/// Two closed sections as one map.
struct Both {
    map: PlanMap,
    /// For each outline of the map: the part it is of, and whether it is a hole's.
    of: Vec<(u8, bool)>,
    outlines: Vec<Vec<Vec2>>,
}

impl Both {
    /// None for a corner past the map's reach. The second is moved first.
    fn of(two: [&SectionPart; 2], moved: Vec2) -> Option<Both> {
        let (mut of, mut outlines) = (vec![], vec![]);
        for (part, name, by) in [(two[0], FIRST, [0.0; 2]), (two[1], SECOND, moved)] {
            for l in part.loops.iter().filter(|l| l.closed) {
                outlines.push(PlanOutline { id: of.len() as u32, points: l.corners().iter().map(|p| [p[0] + by[0], p[1] + by[1]]).collect() });
                of.push((name, l.hole));
            }
        }
        let map = arrange(&outlines).ok()?;
        Some(Both { map, of, outlines: outlines.into_iter().map(|o| o.points).collect() })
    }

    fn parts_at(&self, c: &PlanArea) -> u8 {
        let within = |name: u8| c.over.iter().map(|i| self.of[*i as usize]).filter(|o| o.0 == name).map(|o| if o.1 { -1 } else { 1 }).sum::<i32>() > 0;
        [FIRST, SECOND].into_iter().filter(|n| within(*n)).fold(0, |all, n| all | n)
    }

    fn points(&self, ring: &[(u32, u8)]) -> Vec<Vec2> {
        ring.iter().map(|(p, _)| self.map.points[*p as usize]).collect()
    }

    /// What both cover: its outlines and area.
    fn shared(&self) -> (Vec<SectionLoop>, f64) {
        let rings = border(&self.map, |c| u8::from(self.parts_at(c) == BOTH));
        let area = self.map.cells.iter().filter(|c| self.parts_at(c) == BOTH).map(|c| area_of_cell(&self.map, c)).sum();
        (rings.iter().map(|r| SectionLoop::round(&self.points(r))).collect(), area)
    }

    /// Of two whose sides nowhere lie in each other: whether they are in one place all the same, and then the shorter way across what they share, which is
    /// how far one would have to move to be clear of the other.
    fn same_place(&self) -> Option<Near> {
        let (loops, area) = self.shared();
        if loops.is_empty() {
            return None;
        }
        let points: Vec<Vec2> = loops.iter().flat_map(|l| l.corners()).collect();
        let on = |k: usize| points.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], p| [js_min(lo, p[k]), js_max(hi, p[k])]);
        let [u, v] = [on(0), on(1)];
        let (w, h) = (u[1] - u[0], v[1] - v[0]);
        // Less is what two that touch share by rounding.
        if !(area > 2.0 * TOUCH_FT * (w + h)) {
            return None;
        }
        let mid = [(u[0] + u[1]) / 2.0, (v[0] + v[1]) / 2.0];
        let (here, there) = if w < h { ([u[0], mid[1]], [u[1], mid[1]]) } else { ([mid[0], v[0]], [mid[0], v[1]]) };
        Some(Near { ft: js_min(w, h), here, there })
    }

    /// Of two that lie in each other, neither of them wholly: the shortest way across what they share, along a way square to one of its sides. Of several places
    /// the longest.
    fn across_shared(&self) -> Option<Near> {
        let whole = |name: u8| self.map.cells.iter().all(|c| self.parts_at(c) != name);
        if whole(FIRST) || whole(SECOND) {
            return None;
        }
        let one = |l: &SectionLoop| -> Option<Near> {
            let p = l.corners();
            let across = |s: usize| {
                let (a, b) = (&p[s], &p[(s + 1) % p.len()]);
                let n = apart(a, b);
                (n >= LEAST_SIDE_FT).then(|| [(b[1] - a[1]) / n, (a[0] - b[0]) / n]).map(|way| {
                    let on = |q: &Vec2| q[0] * way[0] + q[1] * way[1];
                    let (lo, hi) = p.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (js_min(lo, on(q)), js_max(hi, on(q))));
                    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                    let at = |x: f64| [0, 1].map(|k| mid[k] + way[k] * (x - on(&mid)));
                    Near { ft: hi - lo, here: at(lo), there: at(hi) }
                })
            };
            (0..p.len()).filter_map(across).min_by(|x, y| x.ft.total_cmp(&y.ft))
        };
        self.shared().0.iter().filter(|l| !l.hole).filter_map(one).max_by(|x, y| x.ft.total_cmp(&y.ft))
    }

    /// How far each of the two stands out beyond the other beside a place where they meet; where they meet in several, the most.
    ///
    /// Round the outline of both together, one part's surface goes over into the other's at each such place. From there each climbs away from the other's
    /// surface, square to it, until it runs level with it again: a plate on a hull by its thickness, and the hull beside the plate by all it has. The smaller one is
    /// what is seen as standing out. The larger is told too when it is no more than `LEDGE` times that, as then neither is a plate on the other, and always when it goes up or down on
    /// the ship: a block that is 8 ft above another stands out by that, however narrow the ledge beside it. Where the two have a side in one plane, one goes on past the end of the
    /// other there, and that is told only up or down: two boxes in a row, with one level top, are level.
    fn stands_out(&self, plane: &SectionPlane) -> [f64; 2] {
        let mut rings = border(&self.map, |c| self.parts_at(c));
        rings.retain(|r| r.iter().any(|x| x.1 != r[0].1));
        // What is seen from outside, unless they meet only in a hollow.
        let outer = |r: &Vec<(u32, u8)>| area_twice(&self.points(r)) > 0.0;
        let any_outer = rings.iter().any(outer);
        let hidden = self.hidden();
        let is_up = |way: &Vec2| (plane.u[2] * way[0] + plane.v[2] * way[1]).abs() > UPRIGHT;
        let mut most = [0.0; 2];
        let mut told = |who: u8, ft: f64| {
            let k = usize::from(who == SECOND);
            most[k] = js_max(most[k], ft);
        };
        for r in rings.iter().filter(|r| outer(r) == any_outer) {
            let (points, n) = (self.points(r), r.len());
            for i in 0..n {
                let (came, goes) = (r[(i + n - 1) % n].1, r[i].1);
                if came == goes {
                    continue;
                }
                let ahead: Vec<Vec2> = (0..n).take_while(|k| r[(i + k) % n].1 == goes).map(|k| points[(i + k + 1) % n]).collect();
                let behind: Vec<Vec2> = (1..=n).take_while(|k| r[(i + n - k) % n].1 == came).map(|k| points[(i + n - k) % n]).collect();
                let c = &points[i];
                // How far a part goes from the other's surface, which faces `up`.
                let rise = |who: u8, path: &[Vec2], up: &Vec2| if is_up(up) { js_max(climb(c, path, up), self.over(who, c, path, up)) } else { climb(c, path, up) };
                if came == BOTH || goes == BOTH {
                    let (who, path) = if came == BOTH { (goes, &ahead) } else { (came, &behind) };
                    for (_, up) in hidden.iter().filter(|h| h.0 == (r[i].0, who)).filter(|h| is_up(&h.1)) {
                        told(who, rise(who, path, up));
                    }
                    continue;
                }
                // The part is on the left of its outline, so its surface faces right.
                let (on, back) = (way_along(c, &ahead), way_along(c, &behind));
                let (from_came, from_goes) = ([-back[1], back[0]], [on[1], -on[0]]);
                let (up_goes, up_came) = (rise(goes, &ahead, &from_came), rise(came, &behind, &from_goes));
                let [low, high] = if up_goes < up_came { [(goes, up_goes, from_came), (came, up_came, from_goes)] } else { [(came, up_came, from_goes), (goes, up_goes, from_came)] };
                told(low.0, low.1);
                if low.1 > TOUCH_FT && high.1 <= LEDGE * low.1 || is_up(&high.2) {
                    told(high.0, high.1);
                }
            }
        }
        most
    }

    /// Where the surface of one part goes into the other: by the corner and the part it goes into, which way it faces there.
    fn hidden(&self) -> Vec<((u32, u8), Vec2)> {
        let mut of: BTreeMap<(u32, u32), u8> = BTreeMap::new();
        for c in &self.map.cells {
            let l = self.parts_at(c);
            for ring in &c.loops {
                of.extend(ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| ((*a, *b), l)));
            }
        }
        let mut out = vec![];
        for ((a, b), _) in of.iter().filter(|x| *x.1 == BOTH) {
            let Some(who) = of.get(&(*b, *a)).filter(|l| matches!(**l, FIRST | SECOND)) else { continue };
            let way = way_along(&self.map.points[*a as usize], &[self.map.points[*b as usize]]);
            out.extend([*a, *b].map(|p| ((p, *who), [way[1], -way[0]])));
        }
        out
    }

    /// The most that a part's outline along `path` is straight above the other's surface, as `up` goes, with nothing but the part between.
    fn over(&self, who: u8, from: &Vec2, path: &[Vec2], up: &Vec2) -> f64 {
        let other = BOTH & !who;
        let sides = |name: u8| {
            let of = &self.of;
            self.outlines.iter().zip(of).filter(move |(_, o)| o.0 == name).flat_map(|(l, _)| l.iter().zip(l.iter().cycle().skip(1)))
        };
        // How far down from `p` a part's outline is first met, from `least` on.
        let below = |name: u8, p: &Vec2, least: f64| {
            let across = |q: &Vec2| (q[0] - p[0]) * up[1] - (q[1] - p[1]) * up[0];
            let down = |q: &Vec2| -(q[0] - p[0]) * up[0] - (q[1] - p[1]) * up[1];
            let hit = |(a, b): (&Vec2, &Vec2)| {
                let (x, y) = (across(a), across(b));
                ((x > 0.0) != (y > 0.0)).then(|| down(a) + (down(b) - down(a)) * x / (x - y)).filter(|d| *d > least)
            };
            sides(name).filter_map(hit).fold(f64::INFINITY, js_min)
        };
        let mut most = 0.0;
        for s in [*from].iter().chain(path).collect::<Vec<_>>().windows(2) {
            let l = apart(s[0], s[1]);
            if l < LEAST_SIDE_FT {
                continue;
            }
            // A hair off the corners, where a side may run straight down.
            for t in [TOUCH_FT / 10.0 / l, 1.0 - TOUCH_FT / 10.0 / l] {
                let p = [0, 1].map(|k| s[0][k] + (s[1][k] - s[0][k]) * t);
                let ft = below(other, &p, -TOUCH_FT);
                if ft.is_finite() && ft <= below(who, &p, TOUCH_FT) + TOUCH_FT {
                    most = js_max(most, ft);
                }
            }
        }
        most
    }
}

/// Sides shorter than this say nothing of the way a surface runs: the map rounds to a thousandth of a foot.
const LEAST_SIDE_FT: f64 = 0.05;
/// A surface that looks this much up or down on the ship is a top or an underside.
const UPRIGHT: f64 = 0.7;
/// Of two that each stand out of the other, neither is a plate when one does no more than this many times as far as the other.
const LEDGE: f64 = 3.0;
/// A side that rises less than this, a foot, is level.
const LEVEL: f64 = 0.25;

/// The unit way an outline takes from `c`.
fn way_along(c: &Vec2, path: &[Vec2]) -> Vec2 {
    let to = path.iter().find(|p| apart(c, p) >= LEAST_SIDE_FT).or(path.last()).unwrap_or(c);
    let l = apart(c, to);
    if l > 0.0 { [(to[0] - c[0]) / l, (to[1] - c[1]) / l] } else { [0.0; 2] }
}

/// How high along `up` an outline goes from `c` before it runs level or goes down. A stretch counts as level once it is as long as the way up to it, so that a round
/// top is climbed to its crown.
fn climb(c: &Vec2, path: &[Vec2], up: &Vec2) -> f64 {
    let (mut at, mut high, mut level) = (*c, 0.0, 0.0);
    for p in path {
        let l = apart(&at, p);
        let rise = (p[0] - at[0]) * up[0] + (p[1] - at[1]) * up[1];
        at = *p;
        if l == 0.0 {
            continue;
        }
        if rise < LEVEL * l {
            let left = js_max(high, LEAST_SIDE_FT) - level;
            if rise < 0.0 && (high > 0.0 || l >= left) {
                break;
            }
            if l >= left {
                return high + js_max(rise, 0.0) * if high > 0.0 { left / l } else { 0.0 };
            }
            level += l;
        } else {
            level = 0.0;
        }
        high += js_max(rise, 0.0);
    }
    high
}
