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
}

/// Two with a wider gap are no neighbors.
const NEIGHBORS_FT: f64 = 10.0;
/// Two this near each other are told of their widest gap too, when it is wider than the narrowest by `WIDER_FT`.
const NEARLY_FT: f64 = 1.0;
const WIDER_FT: f64 = 0.05;

/// Every two parts of a section that are neighbors, the overlaps first, the deepest first, then those that touch, then the gaps, the narrowest first.
pub fn relate(parts: &[(Solid, SectionPart)], plane: &SectionPlane) -> Vec<Relation> {
    let flats: Vec<Flat> = parts.iter().map(|(_, p)| Flat::of(p)).collect();
    let mut out = vec![];
    for (j, b) in flats.iter().enumerate() {
        for (i, a) in flats[..j].iter().enumerate() {
            if !(rect_gap(&a.rect, &b.rect) < NEIGHBORS_FT) {
                continue;
            }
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
            };
            let with_out = |r: Relation, m: &Both| {
                let (who, out_ft) = m.stands_out();
                Relation { stands_out: who.map(|k| two[k].part), out_ft, ..r }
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
                out.push(overlap(&n, filled.then(|| Both::of(two, [0.0; 2])).flatten().as_ref()));
                continue;
            }
            let near = a.nearest_to(b);
            if !(near.ft < NEIGHBORS_FT) {
                continue;
            }
            let free = |n: &Near| !flats.iter().enumerate().any(|(k, f)| k != i && k != j && f.lies_between(n));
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
    }
    let place = |r: &Relation| match r.kind {
        RelationKind::Overlap => (0, -r.ft),
        RelationKind::Touch => (1, 0.0),
        RelationKind::Gap => (2, r.ft),
    };
    out.sort_by(|x, y| place(x).0.cmp(&place(y).0).then(place(x).1.total_cmp(&place(y).1)));
    out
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
        Some(Both { map: arrange(&outlines).ok()?, of })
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

    /// Which of the two stands out beyond the other beside a place where they meet, by its place, and by how much; where they meet in several, the most.
    ///
    /// Round the outline of both together, one part's surface goes over into the other's at each such place. From there each climbs away from the other's
    /// surface, square to it, until it runs level with it again: a plate on a hull by its thickness, and the hull beside the plate by all it has. The smaller one is
    /// what is seen as standing out. Where the two go over into each other without a step, or run on together, they are level.
    fn stands_out(&self) -> (Option<usize>, f64) {
        let mut rings = border(&self.map, |c| self.parts_at(c));
        rings.retain(|r| r.iter().any(|x| x.1 != r[0].1));
        // What is seen from outside, unless they meet only in a hollow.
        let outer = |r: &Vec<(u32, u8)>| area_twice(&self.points(r)) > 0.0;
        let any_outer = rings.iter().any(outer);
        let mut most = (None, TOUCH_FT);
        for r in rings.iter().filter(|r| outer(r) == any_outer) {
            let (points, n) = (self.points(r), r.len());
            for i in 0..n {
                let (came, goes) = (r[(i + n - 1) % n].1, r[i].1);
                if came == goes || came == BOTH || goes == BOTH {
                    continue;
                }
                let ahead: Vec<Vec2> = (0..n).take_while(|k| r[(i + k) % n].1 == goes).map(|k| points[(i + k + 1) % n]).collect();
                let behind: Vec<Vec2> = (1..=n).take_while(|k| r[(i + n - k) % n].1 == came).map(|k| points[(i + n - k) % n]).collect();
                let c = &points[i];
                // The part is on the left of its outline, so its surface faces right.
                let (on, back) = (way_along(c, &ahead), way_along(c, &behind));
                let (up_goes, up_came) = (climb(c, &ahead, &[-back[1], back[0]]), climb(c, &behind, &[on[1], -on[0]]));
                let (who, ft) = if up_goes < up_came { (goes, up_goes) } else { (came, up_came) };
                if ft > most.1 {
                    most = (Some(usize::from(who == SECOND)), ft);
                }
            }
        }
        if most.0.is_some() { most } else { (None, 0.0) }
    }
}

/// Sides shorter than this say nothing of the way a surface runs: the map rounds to a thousandth of a foot.
const LEAST_SIDE_FT: f64 = 0.05;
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
