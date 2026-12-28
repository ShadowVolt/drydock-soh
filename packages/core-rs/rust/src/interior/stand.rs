// SPDX-License-Identifier: MIT
//! Where people stand under gravity in a hull part whose sides lean (filled.rs, trim.rs): its floors as closed spaces that go straight up, and the height from which on the rest of the
//! room's space may begin. Everything is found by lines through the hull, at whatever place is asked for, so how near a floor comes to the hull doesn't hang on the size of the part.
//!
//! **Down is -z here, and the floors run along x.** Sections across x give stretches in which one can stand; those that go on from section to section are one floor, laid in few facets.
//!
//! **The ledge.** The game takes whatever face of a walked space is under somebody for their floor, and lifts them onto it with nothing asked (OpenShoresMain@3ec0212
//! src/lib/atom/entities/base/daatom.cpp:627-655). So beside a floor's edge the space over it begins out of reach (`REACH_FT`) and no higher, since whoever comes in up there walks on
//! that. It goes up and down with the edge (`Over`).
//!
//! **The skirt.** Beyond that ledge the hull goes on up, steeper than one could stand on from below. Whoever comes in over it, out of a hallway, comes down onto the hull there and walks down along it to
//! the floor (`skirt`), and doesn't stand in the air as high over it as the rest of the space ends.
//!
//! **Wings.** Where a hull gets wider or narrower at once, as one shaped like a T or a cross, a floor straight from section to section would go out through it, and none came of it: people were carried up
//! the sides. There the floors go along the walls (`wall_way`) and are laid in pieces (`pieces`), all of them or none, since one left out is a hole.

use super::costs::PATCH_OVERLAP_FT;
use super::enclosed::Net;
use super::filled::{Around, PERSON_FT};
use super::fit::FIT_DEFAULTS;
use super::shape::MIDDLE_FT;
use super::solid::{Build, Solid};
use crate::format::errors::SohError;
use crate::format::units::FEET_PER_METER;
use crate::geometry::rasterise::mesh_tris;
use crate::geometry::walls::{skin_of_faces, skin_ray_hit, skin_segment_hits, skin_within, Skin};
use crate::js::jsmath::{atan2, cos, hypot2, sin};
use crate::mesh::Mesh;
use crate::vec3::{box_of, cross, dot, length, sub, Bounds, Vec2, Vec3};
use std::f64::consts::PI;
use std::sync::Arc;

/// Farther up than the middle of somebody as large as the default human gets by a jump from where they stand: 3.15 ft and 2 ft more (DaCreature::Jump, OpenShoresMain@063e763
/// src/lib/atom/entities/actors/dacreature.cpp:8197-8238). Less where the part is too low for it.
const REACH_FT: [f64; 3] = [1.75 * FEET_PER_METER, 1.5 * FEET_PER_METER, 1.1 * FEET_PER_METER];
/// Sections along a part, places across one, and those a floor's profile is kept at.
const SECTIONS: usize = 48;
const ACROSS: usize = 32;
const PROFILE: usize = 16;
/// The most stretches along and across a floor, and facets of four corners in all.
const MOST: usize = 9;
const MOST_FACETS: usize = 56;
/// The same for a floor whose space is drawn in pieces, one a facet or two.
const FEW_FACETS: usize = 12;
/// How far a floor's facets may be off the hull, tried in turn.
const OFF_FT: [f64; 6] = [0.35, 0.5, 0.7, 1.0, 1.5, 2.5];
const NEAR_FT: [f64; 7] = [0.1, 0.2, 0.35, 0.5, 0.8, 1.5, 2.5];
/// A floor lies this far over the hull, so that it doesn't go through it by a hair.
const OVER_HULL_FT: f64 = 0.02;
/// A floor smaller than this share of the largest is a scrap.
const SCRAP: f64 = 0.05;
/// How far over a steep side of the hull a skirt may lie, so that people's middles stay as far from it as they do from a wall: enough for it to go out as far as the space over it does.
const SKIRT_FT: f64 = 6.0;
/// The steepest there is of it, as the share of a face that looks up: 80 degrees.
const SHEER: f64 = 0.17;
/// The height over the floors goes in this many straight stretches at most.
const BENDS: usize = 4;
/// A side of a floor steps where it moves by more than this share of the floor's width at once.
const STEP: f64 = 0.15;
/// A floor that keeps this much of itself in one piece isn't tried in several.
const NEARLY_ALL: f64 = 0.95;
/// The same where the pieces are drawn as such, and few of them are worth more.
const MOST_OF_IT: f64 = 0.6;

/// The floors of a part, and over what the rest of its space begins.
pub(super) struct Stands {
    /// None where one could stand and no floor could be laid.
    pub floors: Vec<Arc<Mesh>>,
    pub over: Over,
    /// How much of what one can stand on they are.
    pub share: f64,
}

/// A height that changes along x alone and sags nowhere upward, so that what lies over it is what lies over each of its lines: height at x = 0, and rise.
pub(super) struct Over(Vec<Vec2>);

impl Over {
    pub fn at(&self, x: f64) -> f64 {
        self.0.iter().map(|[z, by]| z + by * x).fold(f64::NEG_INFINITY, f64::max)
    }

    /// What of a solid lies over it.
    pub fn of(&self, s: &Solid) -> Result<Solid, SohError> {
        let mut s = s.clone();
        for [z, by] in &self.0 {
            let l = (1.0 + by * by).sqrt();
            s = s.clip(&[by / l, 0.0, -1.0 / l], -z / l)?;
        }
        Ok(s)
    }
}

/// A place to stand: the floor, and the ceiling over it.
#[derive(Clone, Copy)]
struct Spot {
    z: f64,
    roof: f64,
}

/// A stretch across the part, at one x, all of which one can stand on.
#[derive(Clone)]
struct Run {
    x: f64,
    y: Vec2,
    /// The floor at `PROFILE` + 1 places from one end to the other.
    z: Vec<f64>,
    /// The lowest ceiling over it.
    roof: f64,
}

impl Run {
    fn wide(&self) -> f64 {
        self.y[1] - self.y[0]
    }

    fn floor(&self, y: f64) -> f64 {
        let t = ((y - self.y[0]) / self.wide().max(1e-9)).clamp(0.0, 1.0) * PROFILE as f64;
        let i = (t as usize).min(PROFILE - 1);
        self.z[i] + (self.z[i + 1] - self.z[i]) * (t - i as f64)
    }

    /// How far its sides are from another's, the farther of the two.
    fn sides_from(&self, o: &Run) -> f64 {
        (self.y[0] - o.y[0]).abs().max((self.y[1] - o.y[1]).abs())
    }

    /// Whether another one, next to it, is no wider on either side.
    fn holds(&self, o: &Run) -> bool {
        o.y[0] > self.y[0] - 0.1 && o.y[1] < self.y[1] + 0.1 && self.goes_on(o).is_some()
    }

    /// The higher of its two edges.
    fn rim(&self) -> f64 {
        self.z[0].max(self.z[PROFILE])
    }

    /// Whether somebody could go on from one to the other, by their places.
    fn goes_on(&self, o: &Run) -> Option<f64> {
        let (a, b) = (self.y[0].max(o.y[0]), self.y[1].min(o.y[1]));
        let mid = (a + b) / 2.0;
        (b - a > 0.3 * self.wide().min(o.wide()) && (self.floor(mid) - o.floor(mid)).abs() < 1.1 * (self.x - o.x).abs() + 1.0).then_some(b - a)
    }
}

/// A hull as somebody in it meets it.
struct Ground {
    hull: Around,
    skin: Skin,
    size: Bounds,
    inset: f64,
    /// The least from the floor to the ceiling.
    head: f64,
    ways: [Vec3; 8],
    steepest: f64,
    /// The most facets of four corners a floor is laid in, and how far they may be off the hull, tried in turn.
    facets: usize,
    off: &'static [f64],
    /// How far its sides come in at a time while it doesn't lie in the hull, as a share of its width, the least and the most of it, and how often.
    in_by: (f64, f64, f64, usize),
}

/// What `Ground::in_by` is for a hull part's own floors, and for those that are drawn in pieces.
const IN_BY: (f64, f64, f64, usize) = (0.05, 0.25, 1.0, 10);
const IN_BY_LITTLE: (f64, f64, f64, usize) = (0.01, 0.1, 0.4, 25);

/// The floors in a closed hull, `inset` from its walls, and where the space `form` may begin over them. None where nobody could stand. Both in a frame with down at -z. `people`: how
/// large they are beside the default human. `in_pieces`: a floor that doesn't come out well in one piece is laid in several.
pub(super) fn stands_in(hull: &Arc<Mesh>, form: &Arc<Mesh>, inset: f64, people: f64, in_pieces: bool) -> Result<Option<Stands>, SohError> {
    let (Some(skin), Some(size)) = (skin_of_faces(hull), box_of(hull.shape.pos.view().iter())) else { return Ok(None) };
    let mut g = Ground::new(hull, skin, size, inset, 0.0, (MOST_FACETS, &OFF_FT, IN_BY));
    let least = FIT_DEFAULTS.headroom_ft;
    let mut best: Option<([f64; 2], f64, Vec<Vec<Run>>)> = None;
    for reach in REACH_FT.map(|x| x * people.max(1.0)) {
        g.head = (reach + inset + PATCH_OVERLAP_FT).max(least);
        let floors = g.floors();
        let areas = || floors.iter().map(|l| area_of(l));
        // All of it, and the largest that hangs together: a waist that is a little lower parts a hull in two.
        let area = [areas().sum::<f64>(), areas().fold(0.0, f64::max)];
        // A lower one only where much more of the floor comes of it.
        if best.as_ref().is_none_or(|b| (0..2).any(|k| area[k] > 1.4 * b.0[k])) {
            best = Some((area, reach, floors));
        }
        if g.head <= least || !g.is_low() && best.as_ref().is_some_and(|b| b.2.len() < 2) {
            break;
        }
    }
    let Some((_, reach, mut floors)) = best.filter(|b| !b.2.is_empty()) else { return Ok(None) };
    let most = floors.iter().map(|l| area_of(l)).fold(0.0, f64::max);
    floors.retain(|l| area_of(l) > SCRAP * most);
    floors.sort_by(|a, b| area_of(b).total_cmp(&area_of(a)));
    let over = over(&floors[0], form, reach);
    let inner = skin_of_faces(form);
    let (mut out, mut skirts, mut held) = (vec![], vec![], 0.0);
    for (i, l) in floors.iter().enumerate() {
        // Another floor higher up has a space of its own height.
        let top = |r: &Run| {
            let high = if i == 0 || over.at(r.x) > r.rim() + reach { over.at(r.x) } else { r.rim() + reach };
            (high + PATCH_OVERLAP_FT).min(r.roof - inset.max(PATCH_OVERLAP_FT))
        };
        let mut laid: Vec<(Arc<Mesh>, Vec<Run>)> = g.laid(l, &top)?.into_iter().collect();
        if in_pieces {
            let area = |x: &[(Arc<Mesh>, Vec<Run>)]| x.iter().map(|x| area_of(&x.1)).sum::<f64>();
            if area(&laid) < NEARLY_ALL * area_of(l) {
                let pieces = g.pieces(l);
                let mut made: Vec<(Arc<Mesh>, Vec<Run>)> = vec![];
                for p in &pieces {
                    made.extend(g.laid(p, &top)?);
                }
                if made.len() == pieces.len() && area(&made) > area(&laid) {
                    laid = made;
                }
            }
            if laid.is_empty() {
                return Ok(Some(Stands { floors: vec![], over, share: 0.0 }));
            }
        }
        // Beside a piece of a floor there may be another one, and nothing to come down on.
        if let ([(_, rows)], 0) = (&laid[..], i) {
            skirts = g.skirt(rows, &over, inner.as_ref())?;
        }
        for (m, rows) in laid {
            held += area_of(&rows);
            out.push(m);
        }
    }
    let share = if out.is_empty() { 0.0 } else { held / floors.iter().map(|l| area_of(l)).sum::<f64>().max(1e-9) };
    out.append(&mut skirts);
    Ok(Some(Stands { floors: out, over, share }))
}

/// The floors of any closed space with down at -z, `inset` from its sides and with room over them of `head`: each a net of few facets, all of it in the space. Beside
/// those of each floor, how large it is, laid or not.
pub(super) fn floors_in(space: &Arc<Mesh>, inset: f64, head: f64) -> Result<Vec<(f64, Vec<Net>)>, SohError> {
    let (Some(skin), Some(size)) = (skin_of_faces(space), box_of(space.shape.pos.view().iter())) else { return Ok(vec![]) };
    let g = Ground::new(space, skin, size, inset, head, (FEW_FACETS, &NEAR_FT, IN_BY_LITTLE));
    // As low as people's middles let it be: how high it goes is asked later, of the ceiling.
    let top = |r: &Run| (r.z.iter().copied().fold(f64::NEG_INFINITY, f64::max) + MIDDLE_FT + 0.3).min(r.roof - PATCH_OVERLAP_FT);
    let mut out = vec![];
    for l in g.floors() {
        let area = |x: &[(Arc<Mesh>, Vec<Run>, Vec<usize>)]| x.iter().map(|x| area_of(&x.1)).sum::<f64>();
        let mut laid: Vec<_> = g.laid_on(&l, &top)?.into_iter().collect();
        if area(&laid) < MOST_OF_IT * area_of(&l) {
            let mut made = vec![];
            for p in &g.pieces(&l) {
                made.extend(g.laid_on(p, &top)?);
            }
            if area(&made) > area(&laid) {
                laid = made;
            }
        }
        let net = |(_, rows, columns): (Arc<Mesh>, Vec<Run>, Vec<usize>)| Net {
            xs: rows.iter().map(|r| r.x).collect(),
            ts: columns.iter().map(|k| *k as f64 / PROFILE as f64).collect(),
            sides: rows.iter().map(|r| r.y).collect(),
            z: rows.iter().map(|r| columns.iter().map(|k| r.z[*k] + OVER_HULL_FT).collect()).collect(),
        };
        out.push((area_of(&l), laid.into_iter().map(net).collect()));
    }
    Ok(out)
}

fn area_of(l: &[Run]) -> f64 {
    l.windows(2).map(|w| (w[1].x - w[0].x) * (w[0].wide() + w[1].wide()) / 2.0).sum()
}

/// The height over a floor's edges at which nobody gets at what is over it, and low enough in some place of each section for the form to be met there.
fn over(l: &[Run], form: &Arc<Mesh>, reach: f64) -> Over {
    let skin = skin_of_faces(form);
    let high = box_of(form.shape.pos.view().iter()).map_or([0.0; 2], |b| [b.min[2] - 1.0, b.max[2] + 1.0]);
    let bottom = |x: f64, y: f64| {
        let mut low = f64::INFINITY;
        if let Some(s) = &skin {
            skin_segment_hits(s, &[x, y, high[0]], &[x, y, high[1]], true, |w, _| low = low.min(high[0] + w * (high[1] - high[0])));
        }
        low
    };
    let least: Vec<Vec2> = l
        .iter()
        .map(|r| {
            let met = [0.5, 0.25, 0.75].map(|t| bottom(r.x, r.y[0] + t * r.wide())).into_iter().fold(f64::INFINITY, f64::min);
            [r.x, (r.rim() + reach).max(if met.is_finite() { met + 0.3 } else { f64::NEG_INFINITY })]
        })
        .collect();
    // The line under all of them that sags nowhere upward, lifted until none is over it.
    let mut low: Vec<Vec2> = vec![];
    for p in &least {
        while let [.., a, b] = low[..] {
            if (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) <= 0.0 { low.pop() } else { break };
        }
        low.push(*p);
    }
    let on = |l: &[Vec2], x: f64| {
        let i = l.iter().skip(1).position(|p| p[0] >= x).unwrap_or(l.len().saturating_sub(2));
        match (l.get(i), l.get(i + 1)) {
            (Some(a), Some(b)) => a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]).max(1e-9),
            (Some(a), None) => a[1],
            _ => 0.0,
        }
    };
    let lift = least.iter().map(|p| p[1] - on(&low, p[0])).fold(0.0, f64::max);
    // Few of its corners: a line between two of them lies over the rest.
    let cost = |i: usize, j: usize| (i + 1..j).map(|k| on(&[low[i], low[j]], low[k][0]) - low[k][1]).fold(0.0, f64::max);
    let kept: Vec<Vec2> = fewest(low.len(), BENDS, 0.5, &cost).into_iter().map(|i| [low[i][0], low[i][1] + lift]).collect();
    Over(match &kept[..] {
        [] => vec![],
        [one] => vec![[one[1], 0.0]],
        l => l.windows(2).map(|w| { let by = (w[1][1] - w[0][1]) / (w[1][0] - w[0][0]).max(1e-9); [w[0][1] - by * w[0][0], by] }).collect(),
    })
}

/// Of `n` places in a row those to keep, the first and the last among them, in as few stretches as keep every stretch's cost to `most`; else the `stretches` that cost the least at worst.
fn fewest(n: usize, stretches: usize, most: f64, cost: &dyn Fn(usize, usize) -> f64) -> Vec<usize> {
    if n < 2 {
        return (0..n).collect();
    }
    let all: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|j| if j > i { cost(i, j) } else { f64::INFINITY }).collect()).collect();
    // worst[m][j]: the least there is of the worst cost of m + 1 stretches up to j, and the place before it.
    let mut worst: Vec<Vec<(f64, usize)>> = vec![(0..n).map(|j| (all[0][j], 0)).collect()];
    while worst[worst.len() - 1][n - 1].0 > most && worst.len() < stretches.min(n - 1) {
        let last = &worst[worst.len() - 1];
        let next = (0..n).map(|j| (1..j).map(|i| (last[i].0.max(all[i][j]), i)).fold(last[j], |a, b| if b.0 < a.0 { b } else { a })).collect();
        worst.push(next);
    }
    let mut out = vec![n - 1];
    let (mut m, mut j) = (worst.len(), n - 1);
    while m > 0 && j > 0 {
        j = worst[m - 1][j].1;
        out.push(j);
        m -= 1;
    }
    out.reverse();
    out.dedup();
    out
}

impl Ground {
    fn new(hull: &Arc<Mesh>, skin: Skin, size: Bounds, inset: f64, head: f64, (facets, off, in_by): (usize, &'static [f64], (f64, f64, f64, usize))) -> Ground {
        let ways = std::array::from_fn(|k| [cos(PI * k as f64 / 4.0), sin(PI * k as f64 / 4.0), 0.0]);
        Ground { hull: Around::new(hull), skin, size, inset, head, ways, steepest: cos(FIT_DEFAULTS.max_slope_deg.to_radians()) - 1e-6, facets, off, in_by }
    }

    /// The floors on a line straight up, each with the ceiling over it, where the floor is no steeper than people stand on.
    fn column(&self, x: f64, y: f64) -> Vec<Spot> {
        self.column_to(x, y, self.steepest)
    }

    /// The same of floors up to any slope: `least` is the share of them that looks up.
    fn column_to(&self, x: f64, y: f64, least: f64) -> Vec<Spot> {
        let (lo, hi) = (self.size.min[2] - 1.0, self.size.max[2] + 1.0);
        let mut met: Vec<(f64, f64)> = vec![];
        skin_segment_hits(&self.skin, &[x, y, lo], &[x, y, hi], true, |w, n| met.push((lo + w * (hi - lo), n[2] / length(&n).max(1e-12))));
        met.sort_by(|a, b| a.0.total_cmp(&b.0));
        // A line through an edge meets both its faces.
        met.dedup_by(|b, a| (a.0 - b.0).abs() < 1e-5 && a.1 * b.1 > 0.0);
        let Some(first) = met.first().map(|m| m.1.signum()) else { return vec![] };
        let (mut out, mut deep, mut floor) = (vec![], 0_i32, (0.0, 0.0));
        for (z, n) in met {
            if n * first > 0.0 {
                deep += 1;
                if deep == 1 {
                    floor = (z, n.abs());
                }
            } else {
                deep -= 1;
                if deep == 0 && floor.1 >= least {
                    out.push(Spot { z: floor.0, roof: z });
                }
            }
        }
        out
    }

    /// Whether the hull is as far from a place as people stay from it, all round.
    fn clear(&self, p: &Vec3, by: f64) -> bool {
        by <= 0.0 || !skin_within(&self.skin, p, by) || self.ways.iter().all(|w| skin_ray_hit(&self.skin, p, w, by).is_none())
    }

    fn stands(&self, x: f64, y: f64, s: &Spot) -> bool {
        s.roof - s.z >= self.head && self.clear(&[x, y, s.z + MIDDLE_FT], self.inset) && self.clear(&[x, y, s.z + self.head - self.inset], self.inset)
    }

    /// Where one can stand at a place, near a height.
    fn near(&self, x: f64, y: f64, z: f64, by: f64) -> Option<Spot> {
        let s = self.column(x, y).into_iter().min_by(|a, b| (a.z - z).abs().total_cmp(&(b.z - z).abs()))?;
        ((s.z - z).abs() <= by && self.stands(x, y, &s)).then_some(s)
    }

    /// Whether much of the floor is left out for the ceiling alone.
    fn is_low(&self) -> bool {
        let (mut low, mut all) = (0, 0);
        for i in 0..12 {
            for j in 0..12 {
                let at = |k: usize, t: usize| self.size.min[k] + (self.size.max[k] - self.size.min[k]) * (t as f64 + 0.47) / 12.0;
                for s in self.column(at(0, i), at(1, j)).iter().filter(|s| s.roof - s.z >= FIT_DEFAULTS.headroom_ft) {
                    all += 1;
                    low += usize::from(s.roof - s.z < self.head);
                }
            }
        }
        low * 5 > all
    }

    fn runs(&self, x: f64) -> Vec<Run> {
        let (lo, hi) = (self.size.min[1], self.size.max[1]);
        let step = (hi - lo) / ACROSS as f64;
        let steep = 1.1 * step + 0.3;
        // Each with the number of its last place, and the first and the last spot.
        let mut open: Vec<(usize, Vec2, Vec2)> = vec![];
        for j in 0..ACROSS {
            let y = lo + step * (j as f64 + 0.4983);
            for s in self.column(x, y).iter().filter(|s| self.stands(x, y, s)) {
                match open.iter_mut().find(|r| r.0 + 1 == j && (r.2[1] - s.z).abs() <= steep) {
                    Some(r) => (r.0, r.2) = (j, [y, s.z]),
                    None => open.push((j, [y, s.z], [y, s.z])),
                }
            }
        }
        open.into_iter().filter_map(|(_, a, b)| {
            let ends = [(a, -step), (b, step)].map(|([mut y, mut z], mut by)| {
                for _ in 0..12 {
                    by /= 2.0;
                    if let Some(s) = self.near(x, y + by, z, 1.1 * by.abs() + 0.3) {
                        (y, z) = (y + by, s.z);
                    }
                }
                [y, z]
            });
            self.run(x, [ends[0][0], ends[1][0]], ends[0][1])
        }).collect()
    }

    /// The stretch between two places, `z` being the floor at the first.
    fn run(&self, x: f64, y: Vec2, z: f64) -> Option<Run> {
        if y[1] - y[0] < PERSON_FT {
            return None;
        }
        let (mut z, mut roof) = (z, f64::INFINITY);
        let profile = (0..=PROFILE).map(|i| {
            let all = self.column(x, y[0] + (y[1] - y[0]) * i as f64 / PROFILE as f64);
            if let Some(s) = all.iter().min_by(|a, b| (a.z - z).abs().total_cmp(&(b.z - z).abs())) {
                (z, roof) = (s.z, roof.min(s.roof));
            }
            z
        });
        let z = profile.collect();
        roof.is_finite().then_some(Run { x, y, z, roof })
    }

    /// The floors: stretches that go on from section to section, in order.
    fn floors(&self) -> Vec<Vec<Run>> {
        let (lo, hi) = (self.size.min[0], self.size.max[0]);
        let step = (hi - lo) / SECTIONS as f64;
        let mut done: Vec<Vec<Run>> = vec![];
        let mut open: Vec<Vec<Run>> = vec![];
        for i in 0..SECTIONS {
            let mut next: Vec<Vec<Run>> = vec![];
            for r in self.runs(lo + step * (i as f64 + 0.5017)) {
                // The one it has the most in common with goes on in it.
                let best = open.iter().enumerate().filter_map(|(k, l)| Some((k, l.last()?.goes_on(&r)?))).max_by(|a, b| a.1.total_cmp(&b.1));
                let mut l = best.map_or_else(Vec::new, |b| open.swap_remove(b.0));
                l.push(r);
                next.push(l);
            }
            done.append(&mut open);
            open = next;
        }
        done.append(&mut open);
        for l in &mut done {
            for way in [-1.0, 1.0] {
                let end = if way < 0.0 { l.first() } else { l.last() };
                let Some(mut end) = end.cloned() else { continue };
                let (from, mut by) = (end.x, step);
                for _ in 0..6 {
                    by /= 2.0;
                    let on = self.runs(end.x + way * by).into_iter().filter_map(|r| Some((end.goes_on(&r)?, r))).max_by(|a, b| a.0.total_cmp(&b.0));
                    if let Some((_, r)) = on {
                        end = r;
                    }
                }
                if end.x != from {
                    if way < 0.0 { l.insert(0, end) } else { l.push(end) }
                }
            }
        }
        done.retain(|l| l.len() > 1);
        done
    }

    /// A floor cut where a side of it steps in or out, as beside a wing, with a section on both sides of each step and at the corners where a side begins to slant. Of two pieces the narrower
    /// goes on a little into the wider one, so that people meet no gap between them.
    fn pieces(&self, l: &[Run]) -> Vec<Vec<Run>> {
        let (mut out, mut bridges): (Vec<Vec<Run>>, Vec<Vec<Run>>) = (vec![], vec![]);
        let mut now: Vec<Run> = l.first().cloned().into_iter().collect();
        for w in l.windows(2) {
            let least = (STEP * w[0].wide().min(w[1].wide())).max(PERSON_FT);
            if w[0].sides_from(&w[1]) > least {
                // Nearer and nearer to where the sides move the most.
                let (mut a, mut b) = (w[0].clone(), w[1].clone());
                for _ in 0..7 {
                    let on = |r: &Run| Some(a.goes_on(r)?.min(r.goes_on(&b)?));
                    let mid = self.runs((a.x + b.x) / 2.0).into_iter().filter_map(|r| Some((on(&r)?, r))).max_by(|p, q| p.0.total_cmp(&q.0));
                    let Some((_, r)) = mid else { break };
                    if a.sides_from(&r) > r.sides_from(&b) { b = r } else { a = r }
                }
                if a.x > w[0].x {
                    now.push(a.clone());
                }
                if a.sides_from(&b) > least / 2.0 {
                    let mut next: Vec<Run> = vec![];
                    if b.holds(&a) {
                        now.extend(self.on_into(&a, b.x, 1.0));
                    } else if a.holds(&b) {
                        next.extend(self.on_into(&b, a.x, -1.0));
                    } else if let Some(both) = self.run(a.x, [a.y[0].max(b.y[0]), a.y[1].min(b.y[1])], a.floor(a.y[0].max(b.y[0]))) {
                        // Each goes farther out than the other on one side.
                        bridges.push([self.on_into(&both, a.x, -1.0), self.on_into(&both, b.x, 1.0)].into_iter().flatten().collect::<Vec<Run>>());
                    }
                    out.push(std::mem::replace(&mut now, next));
                }
                if b.x < w[1].x {
                    now.push(b);
                }
            }
            now.push(w[1].clone());
        }
        out.push(now);
        out.retain(|p| p.len() > 1 && p[p.len() - 1].x - p[0].x > PERSON_FT);
        out.extend(bridges.into_iter().filter(|p| p.len() > 1));
        out
    }

    /// The same stretch again a little past `x`, where the floor there is wide enough for it.
    fn on_into(&self, r: &Run, x: f64, way: f64) -> Option<Run> {
        [0.5, 0.1, 0.0].into_iter().map(|e: f64| x + way * e).find(|x| self.runs(*x).iter().any(|o| o.holds(r))).and_then(|x| self.run(x, r.y, r.z[0]))
    }

    /// A floor in few facets, up to `top` at each section, as a closed space that lies in the hull, and the sections it was laid between. None where none comes of it.
    fn laid(&self, l: &[Run], top: &dyn Fn(&Run) -> f64) -> Result<Option<(Arc<Mesh>, Vec<Run>)>, SohError> {
        Ok(self.laid_on(l, top)?.map(|x| (x.0, x.1)))
    }

    /// The same with the places of `PROFILE` that its facets go between.
    fn laid_on(&self, l: &[Run], top: &dyn Fn(&Run) -> f64) -> Result<Option<(Arc<Mesh>, Vec<Run>, Vec<usize>)>, SohError> {
        let widest = l.iter().map(Run::wide).fold(0.0, f64::max);
        let narrower = (0.12 * widest).max(2.0);
        // A hull of flat faces gets too steep along their edges, so where one can stand ends in steps. A floor may go past them: that it lies in the hull and keeps its distance is asked at the end.
        let past = (0.05 * widest).max(0.5);
        let mut chosen: Option<(Vec<usize>, Vec<usize>)> = None;
        for off in self.off.iter().copied() {
            // How far the floor between two sections is off those between them, how much narrower it is, and how far outside.
            let along = |i: usize, j: usize| {
                let (a, b) = (&l[i], &l[j]);
                let mut worst = 0.0_f64;
                for r in &l[i + 1..j] {
                    let t = (r.x - a.x) / (b.x - a.x);
                    // In a narrow end there is less to see of it, and the stretches are wanted where it is wide.
                    let off = off * (widest / (2.0 * r.wide()).max(1e-9)).clamp(1.0, 3.0);
                    let at = |p: f64, q: f64| p + (q - p) * t;
                    let y = [at(a.y[0], b.y[0]), at(a.y[1], b.y[1])];
                    let out = (r.y[0] - y[0]).max(y[1] - r.y[1]);
                    worst = worst.max(out / past).max((r.wide() - (y[1] - y[0])) / narrower);
                    for k in (0..=PROFILE).step_by(2) {
                        let z = at(a.z[k], b.z[k]);
                        worst = worst.max((z - r.floor(y[0] + (y[1] - y[0]) * k as f64 / PROFILE as f64)).abs() / off);
                    }
                }
                worst
            };
            let rows = fewest(l.len(), MOST, 1.0, &along);
            let across = |i: usize, j: usize| {
                let worst = |r: &Run| (i + 1..j).map(|k| (r.z[i] + (r.z[j] - r.z[i]) * (k - i) as f64 / (j - i) as f64 - r.z[k]).abs() / off).fold(0.0, f64::max);
                rows.iter().map(|k| worst(&l[*k])).fold(0.0, f64::max)
            };
            let columns = fewest(PROFILE + 1, MOST, 1.0, &across);
            let facets = (rows.len() - 1) * (columns.len() - 1);
            chosen = Some((rows, columns));
            if facets <= self.facets {
                break;
            }
        }
        let Some((rows, columns)) = chosen else { return Ok(None) };
        let mut rows: Vec<Run> = rows.iter().map(|i| l[*i].clone()).collect();
        // What was between two sections and isn't as they are: the sides come in, and the floor up, until all of it is in the hull.
        let (share, least, most, rounds) = self.in_by;
        for _ in 0..rounds {
            let floor = |r: &Run, k: usize| -> Vec3 { [r.x, r.y[0] + r.wide() * columns[k] as f64 / PROFILE as f64, r.z[columns[k]] + OVER_HULL_FT] };
            let mut up = vec![0.0_f64; rows.len()];
            for (i, w) in rows.windows(2).enumerate() {
                for k in 0..columns.len() - 1 {
                    let q = [floor(&w[0], k), floor(&w[0], k + 1), floor(&w[1], k + 1), floor(&w[1], k)];
                    let by = self.sunk(&q);
                    (up[i], up[i + 1]) = (up[i].max(by), up[i + 1].max(by));
                }
            }
            for (r, by) in rows.iter_mut().zip(&up).filter(|x| *x.1 > 0.0) {
                r.z.iter_mut().for_each(|z| *z += by);
            }
            // A sliver at an end, as in a sharp corner of the hull, is no reason to leave the rest.
            while rows.len() > 2 && rows[0].wide() < PERSON_FT {
                rows.remove(0);
            }
            while rows.len() > 2 && rows[rows.len() - 1].wide() < PERSON_FT {
                rows.pop();
            }
            if rows.iter().any(|r| r.wide() < PERSON_FT || top(r) < r.z.iter().copied().fold(f64::NEG_INFINITY, f64::max) + MIDDLE_FT) {
                return Ok(None);
            }
            let m = space(&rows, &columns, top)?.mesh("the walkable space")?;
            if self.hull.holds(&m) && self.sides_clear(&rows) {
                return Ok(Some((m, rows, columns)));
            }
            for r in &mut rows {
                let by = (share * r.wide()).clamp(least, most);
                let y = [r.y[0] + by, r.y[1] - by];
                let z = (0..=PROFILE).map(|i| r.floor(y[0] + (y[1] - y[0]) * i as f64 / PROFILE as f64)).collect();
                (r.y, r.z) = (y, z);
            }
        }
        Ok(None)
    }

    /// How far a facet of four corners is under the hull at most.
    fn sunk(&self, q: &[Vec3; 4]) -> f64 {
        const N: usize = 5;
        let mut most = 0.0_f64;
        for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
            for i in 0..=N {
                for j in 0..=N - i {
                    let [u, v] = [i, j].map(|x| x as f64 / N as f64);
                    let p: Vec3 = std::array::from_fn(|k| t[0][k] + u * (t[1][k] - t[0][k]) + v * (t[2][k] - t[0][k]));
                    let floor = self.column(p[0], p[1]).into_iter().map(|s| s.z).min_by(|a, b| (a - p[2]).abs().total_cmp(&(b - p[2]).abs()));
                    if let Some(z) = floor.filter(|z| (z - p[2]).abs() < 6.0) {
                        most = most.max(z + OVER_HULL_FT / 2.0 - p[2]);
                    }
                }
            }
        }
        most
    }

    /// Whether the hull is far enough from both sides all along them.
    fn sides_clear(&self, rows: &[Run]) -> bool {
        const N: usize = 12;
        rows.windows(2).all(|w| {
            (0..=N).all(|i| {
                let t = i as f64 / N as f64;
                let at = |a: f64, b: f64| a + (b - a) * t;
                [0, 1].iter().all(|s| {
                    let z = at(w[0].z[s * PROFILE], w[1].z[s * PROFILE]);
                    self.clear(&[at(w[0].x, w[1].x), at(w[0].y[*s], w[1].y[*s]), z + MIDDLE_FT], 0.95 * self.inset)
                })
            })
        })
    }
}

/// The way out from a corner of a floor: the corner, where the hull comes up to the ledge, and how far on people may be, each with the bottom and the top of the space there.
type Spoke = [(Vec3, f64); 3];

impl Ground {
    /// The hull all round a floor from its ledge up, as far as people's middles have room over it: a closed space for each stretch of the floor's edge on which there is some.
    fn skirt(&self, rows: &[Run], over: &Over, form: Option<&Skin>) -> Result<Vec<Arc<Mesh>>, SohError> {
        // Counterclockwise from above.
        let ring: Vec<Vec3> = rows.iter().map(|r| [r.x, r.y[0], r.z[0]]).chain(rows.iter().rev().map(|r| [r.x, r.y[1], r.z[PROFILE]])).collect();
        let n = ring.len();
        let spokes: Vec<Option<Spoke>> = (0..n)
            .map(|i| {
                let out = |a: &Vec3, b: &Vec3| { let l = hypot2(b[0] - a[0], b[1] - a[1]).max(1e-9); [(b[1] - a[1]) / l, (a[0] - b[0]) / l] };
                let (a, b) = (out(&ring[(i + n - 1) % n], &ring[i]), out(&ring[i], &ring[(i + 1) % n]));
                let way = [a[0] + b[0], a[1] + b[1]];
                let l = hypot2(way[0], way[1]);
                (l > 0.2).then(|| self.spoke(&ring[i], &way.map(|x| x / l), over, form)).flatten()
            })
            .collect();
        // Those between two spokes that lie in the hull, and of them the ones in a row as one.
        let mut there = vec![];
        for i in 0..n {
            there.push(match (&spokes[i], &spokes[(i + 1) % n]) {
                (Some(a), Some(b)) => between(&[*a, *b], false)?.mesh("the walkable space").is_ok_and(|m| self.hull.holds(&m)),
                _ => false,
            });
        }
        let row = |from: usize, count: usize| (0..count).filter_map(|k| spokes[(from + k) % n]).collect::<Vec<Spoke>>();
        let mut out = vec![];
        if there.iter().all(|x| *x) {
            out.push(between(&row(0, n), true)?);
        } else {
            for i in (0..n).filter(|i| there[*i] && !there[(i + n - 1) % n]) {
                let count = (0..n).take_while(|k| there[(i + k) % n]).count();
                out.push(between(&row(i, count + 1), false)?);
            }
        }
        let made = out.iter().map(|s| s.mesh("the walkable space")).collect::<Result<Vec<_>, _>>()?;
        Ok(made.into_iter().filter(|m| self.hull.holds(m)).collect())
    }

    fn spoke(&self, from: &Vec3, way: &Vec2, over: &Over, form: Option<&Skin>) -> Option<Spoke> {
        let at = |r: f64| [from[0] + way[0] * r, from[1] + way[1] * r];
        let ends = [self.size.min[2] - 1.0, self.size.max[2] + 1.0];
        // The bottom of the space over the ledge, there.
        let inner = |x: f64, y: f64| {
            let mut low = f64::NEG_INFINITY;
            if let Some(s) = form {
                let mut first = 1.0;
                skin_segment_hits(s, &[x, y, ends[0]], &[x, y, ends[1]], true, |w, _| first = f64::min(first, w));
                low = if first < 1.0 { ends[0] + first * (ends[1] - ends[0]) } else { low };
            }
            low
        };
        let top = |x: f64, y: f64, z: f64| (z + MIDDLE_FT + 1.0).max(over.at(x) + 0.3).max(inner(x, y) + 0.3);
        // Level from the floor's edge out: at an end of the floor the space over it may begin higher and higher.
        let sill = over.at(from[0]);
        // How high people's feet are over the hull at a place, near a height, so that their middles keep their distance.
        let feet = |r: f64, z: f64, by: f64| {
            let [x, y] = at(r);
            let s = self.column_to(x, y, SHEER).into_iter().min_by(|a, b| (a.z - z).abs().total_cmp(&(b.z - z).abs())).filter(|s| (s.z - z).abs() <= by)?;
            let lift = (0..=24).map(|k| f64::from(k) * SKIRT_FT / 24.0).find(|k| self.clear(&[x, y, s.z + k + MIDDLE_FT], self.inset))?;
            let high = top(x, y, s.z + lift);
            (high < s.roof - self.inset && self.clear(&[x, y, high], self.inset)).then_some((s.z, s.z + lift + OVER_HULL_FT))
        };
        let (mut r, mut z, mut foot) = (0.0, from[2], from[2]);
        let mut step = ((self.size.max[1] - self.size.min[1]) / 100.0).clamp(0.5, 4.0);
        let mut ledge: Option<f64> = None;
        for _ in 0..400 {
            match feet(r + step, z, 6.0 * step + 0.5) {
                Some((hull, high)) => {
                    if ledge.is_none() && high >= sill {
                        // Between here and there, by how far each is from the ledge.
                        let (a, b) = (sill - foot, high - sill);
                        ledge = Some(r + step * (a / (a + b).max(1e-9)).clamp(0.0, 1.0));
                    }
                    (r, z, foot) = (r + step, hull, high);
                }
                None if step < 0.05 => break,
                None => step /= 2.0,
            }
        }
        let edge = ledge.filter(|e| r - e > 0.5)?;
        let spots = [(-PATCH_OVERLAP_FT, sill - OVER_HULL_FT), (edge, sill), (r, foot)].map(|(r, z)| { let [x, y] = at(r); ([x, y, z], top(x, y, z)) });
        // Level on top. The side of the space over the ledge goes out as it goes up, and between it and a lid that slants there would be a gap, in which people are in no space.
        let lid = spots.iter().map(|s| s.1).fold(f64::NEG_INFINITY, f64::max);
        Some(spots.map(|s| (s.0, lid)))
    }
}

/// The space between spokes that follow one another round a floor; `round`: the last goes on to the first.
fn between(l: &[Spoke], round: bool) -> Result<Solid, SohError> {
    let mut b = Build::default();
    let n = l.len();
    let low = |s: &Spoke, k: usize| s[k].0;
    let high = |s: &Spoke, k: usize| -> Vec3 { [s[k].0[0], s[k].0[1], s[k].1] };
    for i in 0..if round { n } else { n - 1 } {
        let (p, q) = (&l[i], &l[(i + 1) % n]);
        for k in 0..2 {
            b.add_bent(&[low(p, k), low(q, k), low(q, k + 1), low(p, k + 1)]);
            b.add_bent(&[high(p, k), high(p, k + 1), high(q, k + 1), high(q, k)]);
        }
        b.add_bent(&[low(p, 2), low(q, 2), high(q, 2), high(p, 2)]);
        b.add_bent(&[low(q, 0), low(p, 0), high(p, 0), high(q, 0)]);
    }
    if let ([p, .., q], false) = (l, round) {
        let end = |s: &Spoke| [low(s, 0), low(s, 1), low(s, 2), high(s, 2), high(s, 1), high(s, 0)];
        b.add_outline(&end(p))?;
        b.add_outline(&end(q).into_iter().rev().collect::<Vec<_>>())?;
    }
    Ok(b.done())
}

/// The space over a floor.
fn space(rows: &[Run], columns: &[usize], top: &dyn Fn(&Run) -> f64) -> Result<Solid, SohError> {
    let floor = |r: &Run, k: usize| -> Vec3 { [r.x, r.y[0] + r.wide() * columns[k] as f64 / PROFILE as f64, r.z[columns[k]] + OVER_HULL_FT] };
    let lid = |r: &Run, s: usize| -> Vec3 { [r.x, r.y[s], top(r)] };
    let last = columns.len() - 1;
    let mut b = Build::default();
    for w in rows.windows(2) {
        let (p, q) = (&w[0], &w[1]);
        for k in 0..last {
            b.add_bent(&[floor(p, k), floor(p, k + 1), floor(q, k + 1), floor(q, k)]);
        }
        b.add_bent(&[lid(p, 0), lid(q, 0), lid(q, 1), lid(p, 1)]);
        b.add_bent(&[floor(p, 0), floor(q, 0), lid(q, 0), lid(p, 0)]);
        b.add_bent(&[floor(q, last), floor(p, last), lid(p, 1), lid(q, 1)]);
    }
    if let [p, .., q] = rows {
        let end = |r: &Run| (0..=last).map(|k| floor(r, k)).chain([lid(r, 1), lid(r, 0)]).collect::<Vec<_>>();
        b.add_outline(&end(p).into_iter().rev().collect::<Vec<_>>())?;
        b.add_outline(&end(q))?;
    }
    Ok(b.done())
}

/// The way along which a shape seen from above is spread out the most, of length 1.
pub(super) fn long_way(m: &Arc<Mesh>, [x, y]: &[Vec3; 2]) -> Vec2 {
    let (mut mid, mut all) = ([0.0; 2], 0.0);
    let mut parts: Vec<(f64, Vec2)> = vec![];
    for t in mesh_tris(m) {
        let size = length(&crate::vec3::cross(&crate::vec3::sub(&t[1], &t[0]), &crate::vec3::sub(&t[2], &t[0])));
        for p in &t {
            let q = [dot(p, x), dot(p, y)];
            (mid, all) = ([mid[0] + size * q[0], mid[1] + size * q[1]], all + size);
            parts.push((size, q));
        }
    }
    let mid = mid.map(|v| v / f64::max(all, 1e-12));
    let (mut a, mut b, mut c) = (0.0, 0.0, 0.0);
    for (s, q) in parts {
        let [u, v] = [q[0] - mid[0], q[1] - mid[1]];
        (a, b, c) = (a + s * u * u, b + s * u * v, c + s * v * v);
    }
    let turn = atan2(2.0 * b, a - c) / 2.0;
    // As wide as long: no way is better than another.
    if hypot2(2.0 * b, a - c) < 1e-3 * (a + c) { [1.0, 0.0] } else { [cos(turn), sin(turn)] }
}

/// The way most of a hull's walls go, seen from above, or square to it: of the two the one nearer to `long`.
pub(super) fn wall_way(m: &Arc<Mesh>, [x, y]: &[Vec3; 2], long: &Vec2) -> Vec2 {
    /// Of a wall at least so much looks sideways.
    const SIDEWAYS: f64 = 0.3;
    // How far each is turned past a quarter turn, in degrees, and how much of it there is.
    let walls: Vec<Vec2> = mesh_tris(m)
        .filter_map(|t| {
            let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
            let [u, v] = [dot(&n, x), dot(&n, y)];
            let much = hypot2(u, v);
            (much > 1e-9 && much >= SIDEWAYS * length(&n)).then(|| [atan2(v, u).to_degrees().rem_euclid(90.0), much])
        })
        .collect();
    let mut sums = [0.0_f64; 90];
    for [deg, much] in &walls {
        sums[deg.round() as usize % 90] += much;
    }
    let most = (0..90).fold(0, |a, b| if sums[b] > sums[a] { b } else { a });
    let (mut off, mut all) = (0.0, 0.0);
    for [deg, much] in &walls {
        let by = (deg - most as f64 + 45.0).rem_euclid(90.0) - 45.0;
        if by.abs() <= 1.0 {
            (off, all) = (off + by * much, all + much);
        }
    }
    let way = (most as f64 + off / f64::max(all, 1e-12)).to_radians();
    let turn = way + PI / 2.0 * ((atan2(long[1], long[0]) - way) / (PI / 2.0)).round();
    [cos(turn), sin(turn)]
}
