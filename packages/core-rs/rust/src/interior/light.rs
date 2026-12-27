// SPDX-License-Identifier: MIT
//! Light areas: some of a room's pieces with a group, a Room part and a walked part of their own, since a
//! person takes the light of the walked part they stand in.

use super::costs::PATCH_OVERLAP_FT;
use super::extent::{refuse, walked_space};
use super::gravity::Together;
use super::platforms::light_follows;
use super::shape::{floor_at, pieces_of, straight_outline, Shell, MIDDLE_FT, ROUND_WALL_FT};
use super::solid::{Build, Solid};
use super::split::bodies;
use super::surfaces::plain_surfaces;
use crate::build::hull::kernel::inside2;
use crate::build::room_owned::WantedPart;
use crate::build::new_part::void_faces;
use crate::build::rooms::{f2, group_text, settings};
use crate::build::shapes::faces_from_polygons;
use crate::companion::{Ceiling, Companion, FixBox, InteriorLight, LightArea, LightFixKind, OwnedJob, Piece, RoomRecord, RoomSurfaces, Slope, Space, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{ROOM, ROOM_VOID};
use crate::format::units::FEET_PER_METER;
use crate::geometry::voids::open_edges;
use crate::js::jsmath::hypot2;
use crate::mesh::Mesh;
use crate::model::mat4::{apply_point, multiply};
use crate::model::settings::SettingValue;
use crate::model::state_parts::G_ARTIFICIAL;
use crate::vec3::{area_twice, clamp, dot, mid, scale, Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// How far one light area's walked part reaches into its neighbor's.
pub const LIGHT_OVERLAP_FT: f64 = 0.3 * FEET_PER_METER;

/// How far below its floor and over its ceiling a named piece reaches, where another area's piece is over or under it.
const STORY_FT: f64 = 0.1;
/// The longest way a border goes round a seat and its last path joint.
const MOST_DETOUR_FT: f64 = 12.0;

/// The shells of each light area, by its place in the room's `light`: the first has what the others don't name. One entry when
/// the room has one light. Borders give way to `together` as patches' do.
pub fn cut_to_lights(r: &Arc<RoomRecord>, shells: &[Shell], together: &[Together]) -> Result<Vec<(usize, Vec<Shell>)>, SohError> {
    share_out(r, shells, by_light(r, together))
}

/// The same by the room's `gravity`.
pub(super) fn cut_to_areas(r: &Arc<RoomRecord>, shells: &[Shell], together: &[Together]) -> Result<Vec<(usize, Vec<Shell>)>, SohError> {
    share_out(r, shells, by_gravity(r, together))
}

fn by_light<'a>(r: &'a RoomRecord, together: &[Together]) -> Option<Areas<'a>> {
    let boxes: Vec<&[FixBox]> = r.light.iter().map(|l| l.fix.as_ref().filter(|f| f.kind == LightFixKind::Seat).map_or(&[][..], |f| &f.boxes)).collect();
    areas_of(r, &r.light.iter().map(|l| l.pieces.as_deref()).collect::<Vec<_>>(), boxes, LIGHT_OVERLAP_FT / 2.0, together)
}

fn by_gravity<'a>(r: &'a RoomRecord, together: &[Together]) -> Option<Areas<'a>> {
    areas_of(r, &r.gravity.iter().map(|g| g.pieces.as_deref()).collect::<Vec<_>>(), vec![], PATCH_OVERLAP_FT, together)
}

/// How a room is divided, for whoever compares its walked parts with it.
pub(super) struct Divided<'a>([Option<Areas<'a>>; 2]);

impl Divided<'_> {
    /// The one area of light and the one of gravity that a place in the room's frame is in, by their places in the record. None on a border, where two hold.
    pub fn at(&self, p: &Vec3) -> Option<[usize; 2]> {
        let mut out = [0; 2];
        for (out, areas) in out.iter_mut().zip(&self.0) {
            let Some(areas) = areas else { continue };
            let mut in_it = (0..areas.count).filter(|i| areas.has(*i, p));
            *out = in_it.next()?;
            if in_it.next().is_some() {
                return None;
            }
        }
        Some(out)
    }
}

/// None for a room with one light and one gravity all through.
pub(super) fn divided<'a>(r: &'a RoomRecord, together: &[Together]) -> Option<Divided<'a>> {
    let both = [by_light(r, together), by_gravity(r, together)];
    both.iter().any(|a| a.is_some()).then_some(Divided(both))
}

/// A straight side of an outline, counterclockwise: its ends, and its line with the normal outward.
struct Side {
    a: Vec2,
    b: Vec2,
    n: Vec2,
    d: f64,
}

impl Side {
    /// How far a place is out over its line; less than 0 inside.
    fn off(&self, p: &Vec3) -> f64 {
        p[0] * self.n[0] + p[1] * self.n[1] - self.d
    }
}

fn sides_of(outline: &[Vec2]) -> Vec<Side> {
    let n = outline.len();
    (0..n)
        .filter_map(|i| {
            let (a, b) = (outline[i], outline[(i + 1) % n]);
            let l = hypot2(b[0] - a[0], b[1] - a[1]);
            let out = [(b[1] - a[1]) / l, -(b[0] - a[0]) / l];
            (l > 1e-6).then(|| Side { a, b, n: out, d: out[0] * a[0] + out[1] * a[1] })
        })
        .collect()
}

/// An outline with every side moved out by `by` feet, in when it is less than 0; counterclockwise.
fn moved_out(outline: &[Vec2], by: f64) -> Vec<Vec2> {
    let mut p: Vec<Vec2> = vec![];
    for q in outline {
        if p.last().is_none_or(|l| hypot2(l[0] - q[0], l[1] - q[1]) > 1e-6) {
            p.push(*q);
        }
    }
    if area_twice(&p) < 0.0 {
        p.reverse();
    }
    let n = p.len();
    let out = |i: usize| -> Vec2 {
        let d = [p[(i + 1) % n][0] - p[i][0], p[(i + 1) % n][1] - p[i][1]];
        let l = hypot2(d[0], d[1]).max(1e-9);
        [d[1] / l, -d[0] / l]
    };
    (0..n)
        .map(|i| {
            let (a, b) = (out((i + n - 1) % n), out(i));
            // The corner's share: both sides stand `by` out from it.
            let k = by / (1.0 + a[0] * b[0] + a[1] * b[1]).max(0.2);
            [p[i][0] + (a[0] + b[0]) * k, p[i][1] + (a[1] + b[1]) * k]
        })
        .collect()
}

/// A piece of the room as the areas are told apart by it.
struct Plot {
    /// The first area that names it, else 0.
    area: usize,
    outline: Vec<Vec2>,
    sides: Vec<Side>,
    floor: Slope,
    /// A dome's is its highest place.
    top: Slope,
    /// A piece of another area is over or under it.
    stacked: bool,
    /// The box round its outline.
    min: Vec2,
    max: Vec2,
}

impl Plot {
    fn new(p: &Piece, area: usize, stacked: bool) -> Plot {
        let outline = moved_out(&straight_outline(&p.outline, ROUND_WALL_FT).0, 0.0);
        let min = [0, 1].map(|k| outline.iter().map(|q| q[k]).fold(f64::INFINITY, f64::min));
        let max = [0, 1].map(|k| outline.iter().map(|q| q[k]).fold(f64::NEG_INFINITY, f64::max));
        let top = match p.ceiling {
            Ceiling::Slope(s) => s,
            Ceiling::Dome { z, rise } => Slope { z: z + rise, x: 0.0, y: 0.0 },
        };
        Plot { area, sides: sides_of(&outline), outline, floor: p.floor, top, stacked, min, max }
    }

    fn near(&self, at: &Vec2, by: f64) -> bool {
        (0..2).all(|k| at[k] >= self.min[k] - by && at[k] <= self.max[k] + by)
    }

    fn over(&self, at: &Vec2) -> bool {
        self.near(at, 0.0) && inside2(at, &self.outline)
    }

    /// Whether a place is between the planes of its floor and its top, or `more` past them.
    fn between(&self, p: &Vec3, more: f64) -> bool {
        let at = [p[0], p[1]];
        p[2] >= floor_at(&self.floor, &at) - more && p[2] <= floor_at(&self.top, &at) + more
    }

    /// The places just over those sides of it that `p` is within `by` of, square corners and all.
    fn across(&self, p: &Vec3, by: f64, mut each: impl FnMut(Vec2) -> bool) -> bool {
        const PAST: f64 = 1e-3;
        let n = self.sides.len();
        (0..n).any(|i| {
            let s = &self.sides[i];
            if s.off(p).abs() > by {
                return false;
            }
            let (d, w) = ([s.b[0] - s.a[0], s.b[1] - s.a[1]], [p[0] - s.a[0], p[1] - s.a[1]]);
            let t = (w[0] * d[0] + w[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]);
            // Past an end it is near the corner only when it is near the next side's line too.
            let next = if t < 0.0 { Some((i + n - 1) % n) } else if t > 1.0 { Some((i + 1) % n) } else { None };
            if next.is_some_and(|k| self.sides[k].off(p).abs() > by) {
                return false;
            }
            let t = clamp(t, 0.0, 1.0);
            let c = [s.a[0] + d[0] * t, s.a[1] + d[1] * t];
            let way = [c[0] - p[0], c[1] - p[1]];
            let l = hypot2(way[0], way[1]);
            l > 1e-9 && each([c[0] + way[0] / l * PAST, c[1] + way[1] / l * PAST])
        })
    }
}

/// The planes a fix's box lies between, normals outward, each with its distance: its four sides out by `by`, its top and bottom by `lap`.
fn planes_of_box(b: &FixBox, by: f64, lap: f64) -> Vec<(Vec3, f64)> {
    let at = [b.at[3], b.at[7], b.at[11]];
    let side = |k: usize, s: f64| -> (Vec3, f64) {
        let n = scale(&[b.at[k], b.at[4 + k], b.at[8 + k]], s);
        (n, dot(&n, &at) + b.size[k] / 2.0 + if k == 2 { lap } else { by })
    };
    (0..3).flat_map(|k| [side(k, 1.0), side(k, -1.0)]).collect()
}

fn in_planes(planes: &[(Vec3, f64)], p: &Vec3) -> bool {
    planes.iter().all(|(n, d)| dot(p, n) <= *d)
}

/// Where each area of a room is. Every answer is the same all over a cell between the planes of `borders`.
struct Areas<'a> {
    count: usize,
    plots: Vec<Plot>,
    /// The boxes of each area's fix.
    fixes: Vec<&'a [FixBox]>,
    /// Where a border runs between two places that belong together: the area that takes in both, and the outline round them.
    detours: Vec<(usize, [Vec2; 4])>,
    /// How far an area reaches over its border.
    by: f64,
}

impl Areas<'_> {
    /// Whether a place in plan is an area's at the height of `p`. Pieces of one area over and beside each other are as one here, with
    /// nothing left between them.
    fn owns(&self, area: usize, at: &Vec2, p: &Vec3) -> bool {
        let of = |q: &Plot, more: f64| q.over(at) && (!q.stacked || q.between(p, more));
        // An area begins this far past the end of the piece under or over it, which reaches out PATCH_OVERLAP_FT more.
        let before = |last: usize| self.plots.iter().any(|q| (1..last).contains(&q.area) && of(q, STORY_FT - PATCH_OVERLAP_FT));
        if area == 0 { !before(usize::MAX) } else { self.plots.iter().any(|q| q.area == area && of(q, STORY_FT)) && !before(area) }
    }

    /// Whether an area goes on over its border to `p`, from the place `at` beside it. Only where the room itself goes on there, so what
    /// reaches past a platform's edge ends at the platform's floor. A floor or a top that is no more than a step off is gone on over: people
    /// walk it.
    fn reaches(&self, area: usize, at: &Vec2, p: &Vec3) -> bool {
        if self.plots.iter().any(|q| q.between(p, 0.0) && q.over(at)) {
            return self.owns(area, at, p);
        }
        let here = [p[0], p[1]];
        let ends = |s: fn(&Plot) -> &Slope| self.plots.iter().filter(move |q| q.over(at)).map(move |q| floor_at(s(q), &here));
        let (low, high) = (ends(|q| &q.floor).fold(f64::INFINITY, f64::min), ends(|q| &q.top).fold(f64::NEG_INFINITY, f64::max));
        let goes_on = |to: &dyn Fn(&Plot) -> bool| self.plots.iter().any(|q| q.between(p, 0.0) && to(q) && q.over(&here));
        let z = if p[2] < low && low - p[2] <= MIDDLE_FT && goes_on(&|q| floor_at(&q.floor, &here) >= low - MIDDLE_FT) {
            low + 2.0 * STORY_FT
        } else if p[2] > high && p[2] - high <= MIDDLE_FT && goes_on(&|q| floor_at(&q.top, &here) <= high + MIDDLE_FT) {
            high - 2.0 * STORY_FT
        } else {
            return false;
        };
        self.owns(area, at, &[p[0], p[1], z])
    }

    fn detours_hold(&self, area: usize, own: bool, p: &Vec3) -> bool {
        let by = if own { self.by } else { -self.by };
        self.detours.iter().filter(|d| (d.0 == area) == own).any(|d| inside2(&[p[0], p[1]], &moved_out(&d.1, by)))
    }

    /// Whether a place is in what an area gets.
    fn has(&self, area: usize, p: &Vec3) -> bool {
        if self.detours_hold(area, false, p) {
            return false;
        }
        if self.detours_hold(area, true, p) {
            return true;
        }
        let boxes = |i: usize, by: f64, lap: f64| self.fixes.get(i).is_some_and(|l| l.iter().any(|b| in_planes(&planes_of_box(b, by, lap), p)));
        if (1..if area == 0 { self.fixes.len() } else { area }).any(|i| boxes(i, -self.by, -PATCH_OVERLAP_FT)) {
            return false;
        }
        let here = [p[0], p[1]];
        self.owns(area, &here, p)
            || self.plots.iter().filter(|q| q.near(&here, self.by)).any(|q| q.across(p, self.by, |at| self.reaches(area, &at, p)))
            || area > 0 && boxes(area, self.by, 0.0) && !self.plots.iter().any(|q| (1..area).contains(&q.area) && q.over(&here) && (!q.stacked || q.between(p, 0.0)))
    }

    /// The area a place is in, borders sharp.
    fn at(&self, p: &Vec3) -> usize {
        let here = [p[0], p[1]];
        let holds = |i: usize| self.plots.iter().any(|q| q.area == i && q.over(&here) && (!q.stacked || q.between(p, STORY_FT))) || self.fixes.get(i).is_some_and(|l| l.iter().any(|b| in_planes(&planes_of_box(b, 0.0, 0.0), p)));
        let last = self.plots.iter().map(|q| q.area).fold(self.fixes.len(), usize::max);
        (1..=last).find(|i| holds(*i)).unwrap_or(0)
    }

    /// A height in every story at a place in plan: between each two floors and tops there, one under them all and one over them.
    fn stories(&self, at: &Vec2) -> Vec<f64> {
        let mut z: Vec<f64> = self.plots.iter().filter(|q| q.near(at, 2.0 * self.by)).flat_map(|q| [floor_at(&q.floor, at), floor_at(&q.top, at)]).collect();
        z.sort_by(f64::total_cmp);
        z.dedup_by(|a, b| *a - *b < 1e-6);
        let (Some(first), Some(last)) = (z.first().copied(), z.last().copied()) else { return vec![0.0] };
        std::iter::once(first - 1.0).chain(z.windows(2).map(|w| (w[0] + w[1]) / 2.0)).chain([last + 1.0]).collect()
    }

    /// The planes along which what an area gets ends somewhere. A side is asked about in every story at each place along it: in the middle of
    /// a piece alone, a platform beside it that begins higher is never seen.
    fn borders(&self, area: usize) -> Vec<(Vec3, f64)> {
        const ASIDE: f64 = 1e-3;
        let mut out: Vec<(Vec3, f64)> = vec![];
        let there = |out: &[(Vec3, f64)], n: &Vec3, d: f64| out.iter().any(|o| dot(&o.0, n).abs() > 1.0 - 1e-12 && (o.1 - d * dot(&o.0, n).signum()).abs() < 1e-6);
        for (i, l) in self.fixes.iter().enumerate().skip(1) {
            let (by, lap) = if i == area { (self.by, 0.0) } else { (-self.by, -PATCH_OVERLAP_FT) };
            for (n, d) in l.iter().filter(|_| i <= area || area == 0).flat_map(|b| planes_of_box(b, by, lap)) {
                if !there(&out, &n, d) {
                    out.push((n, d));
                }
            }
        }
        // Only what is near a piece of the area has a border of it; of the first area, what is near a named one.
        let by_it = |q: &Plot| self.plots.iter().any(|o| (if area == 0 { o.area > 0 } else { o.area == area }) && (0..2).all(|k| q.min[k] - self.by <= o.max[k] && o.min[k] <= q.max[k] + self.by));
        let near: Vec<&Plot> = self.plots.iter().filter(|q| by_it(q)).collect();
        let steps = |s: &Side, ft: f64| -> Vec<Vec2> {
            let n = clamp((hypot2(s.b[0] - s.a[0], s.b[1] - s.a[1]) / ft).ceil(), 2.0, 200.0);
            (0..n as usize).map(|k| (k as f64 + 0.5) / n).map(|t| [s.a[0] + (s.b[0] - s.a[0]) * t, s.a[1] + (s.b[1] - s.a[1]) * t]).collect()
        };
        let aside = |q: &Vec2, s: &Side, by: f64| [q[0] + s.n[0] * by, q[1] + s.n[1] * by];
        let mut side = |s: &Side, by: f64| {
            let n = [s.n[0], s.n[1], 0.0];
            let changes = |q: &Vec2| {
                let (a, b) = (aside(q, s, by + ASIDE), aside(q, s, by - ASIDE));
                self.stories(&aside(q, s, by)).iter().any(|z| self.has(area, &[a[0], a[1], *z]) != self.has(area, &[b[0], b[1], *z]))
            };
            if !there(&out, &n, s.d + by) && steps(s, 1.0).iter().any(changes) {
                out.push((n, s.d + by));
            }
        };
        for s in near.iter().flat_map(|q| &q.sides) {
            [0.0, self.by, -self.by].iter().for_each(|by| side(s, *by));
        }
        for (a, o) in &self.detours {
            sides_of(&moved_out(o, if *a == area { self.by } else { -self.by })).iter().for_each(|s| side(s, 0.0));
        }
        // Floors and tops: to either side of every outline, since each stretch of floor ends at one.
        let spots: Vec<Vec2> = near.iter().flat_map(|q| &q.sides).flat_map(|s| steps(s, 4.0).into_iter().flat_map(|q| [aside(&q, s, self.by / 2.0), aside(&q, s, -self.by / 2.0)]).collect::<Vec<_>>()).collect();
        for q in &near {
            let more: &[f64] = if q.stacked { &[0.0, STORY_FT - PATCH_OVERLAP_FT, STORY_FT] } else { &[0.0] };
            for (s, way) in [(&q.floor, -1.0), (&q.top, 1.0)] {
                let l = crate::vec3::length(&[s.x, s.y, 1.0]);
                let n = scale(&[-s.x, -s.y, 1.0], 1.0 / l);
                for more in more {
                    let z = s.z + way * more;
                    let changes = |at: &Vec2| {
                        let h = z + s.x * at[0] + s.y * at[1];
                        q.near(at, self.by) && self.has(area, &[at[0], at[1], h + ASIDE]) != self.has(area, &[at[0], at[1], h - ASIDE])
                    };
                    if !there(&out, &n, z / l) && spots.iter().any(changes) {
                        out.push((n, z / l));
                    }
                }
            }
        }
        out
    }
}

/// A room's areas, by the pieces each of them names; None where there is one all through.
fn areas_of<'a>(r: &'a RoomRecord, areas: &[Option<&[Text]>], fixes: Vec<&'a [FixBox]>, by: f64, together: &[Together]) -> Option<Areas<'a>> {
    let pieces = walked_space(r).map_or(&[][..], pieces_of);
    if areas.len() <= 1 || (pieces.is_empty() && fixes.iter().all(|b| b.is_empty())) {
        return None;
    }
    let boxes = |p: &Piece| straight_outline(&p.outline, 1.0).0.iter().fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |b, q| [[b[0][0].min(q[0]), b[0][1].min(q[1])], [b[1][0].max(q[0]), b[1][1].max(q[1])]]);
    // A piece named twice is the first area's.
    let area_of = |p: &Piece| (1..areas.len()).find(|i| areas[*i].is_some_and(|a| a.contains(&p.id))).unwrap_or(0);
    let all: Vec<(&Piece, usize, [Vec2; 2])> = pieces.iter().map(|p| (p, area_of(p), boxes(p))).collect();
    let stacked = |area: usize, a: &[Vec2; 2]| all.iter().any(|(_, o, b)| *o != area && (0..2).all(|k| a[0][k] < b[1][k] - 0.1 && b[0][k] < a[1][k] - 0.1));
    let plots = all.iter().map(|(p, area, b)| Plot::new(p, *area, stacked(*area, b))).collect();
    let mut map = Areas { count: areas.len(), plots, fixes, detours: vec![], by };
    // Where a border runs between two places that belong together, the first one's area takes in the second.
    let mut detours: Vec<(usize, [Vec2; 4])> = vec![];
    for t in together {
        let a = map.at(&t.at);
        let d = [t.with[0] - t.at[0], t.with[1] - t.at[1]];
        let l = hypot2(d[0], d[1]);
        if a == map.at(&t.with) || !(1e-6..=MOST_DETOUR_FT).contains(&l) {
            continue;
        }
        let u = [d[0] / l * 1.5, d[1] / l * 1.5];
        let (p, q) = (t.at, t.with);
        detours.push((a, [[p[0] - u[0] + u[1], p[1] - u[1] - u[0]], [q[0] + u[0] + u[1], q[1] + u[1] - u[0]], [q[0] + u[0] - u[1], q[1] + u[1] + u[0]], [p[0] - u[0] - u[1], p[1] - u[1] + u[0]]]));
    }
    map.detours = detours;
    Some(map)
}

/// What each area gets of some shells: cut along its borders, and put together again on each side.
fn share_out(r: &RoomRecord, shells: &[Shell], areas: Option<Areas>) -> Result<Vec<(usize, Vec<Shell>)>, SohError> {
    let Some(map) = areas else { return Ok(vec![(0, shells.to_vec())]) };
    let mut out = vec![];
    for area in 0..map.count {
        let none = area > 0 && !map.plots.iter().any(|q| q.area == area) && map.fixes.get(area).is_none_or(|b| b.is_empty()) && !map.detours.iter().any(|d| d.0 == area);
        if none {
            out.push((area, vec![]));
            continue;
        }
        let planes = map.borders(area);
        let here = |p: &Vec3| map.has(area, p);
        let mut mine: Vec<Shell> = vec![];
        for s in shells {
            let whole = Solid::of_mesh(&s.faces);
            // A platform that touches no side of its room is a hollow in the space, which stays with it.
            let some: Vec<Solid> = bodies(&glued(&whole, &planes, &here)?).into_iter().filter(|x| x.volume() > 0.5).collect();
            for (i, x) in some.iter().enumerate() {
                let key = if i == 0 { s.key.clone() } else { format!("{}.{}", s.key, i + 1) };
                let faces = x.mesh("the walkable space")?;
                if let Some(e) = open_edges(&faces).first().filter(|_| open_edges(&s.faces).is_empty()) {
                    let at = apply_point(&r.frame, &mid(&e.a, &e.b)).map(f2);
                    return refuse(format!("the walkable space of {} can't be divided between its areas: it would be left open at ({}, {}, {}) ft. Put the pieces that meet there in one area, or move the border between them", r.name, at[0], at[1], at[2]));
                }
                mine.push(Shell { key, faces });
            }
        }
        out.push((area, mine));
    }
    Ok(out)
}

/// What of a solid is `here`: cut by all the planes, the cells that are kept put together again without the cuts between them. Each cell is
/// asked about once and is known by the sides of the planes it lies on, so two neighbors always agree on what is between them, and
/// what comes out is closed.
fn glued(s: &Solid, planes: &[(Vec3, f64)], here: &dyn Fn(&Vec3) -> bool) -> Result<Solid, SohError> {
    let mut cells: Vec<(Vec<bool>, Solid)> = vec![(vec![], s.clone())];
    for (n, d) in planes {
        let mut next = Vec::with_capacity(cells.len() + 4);
        for (on, c) in cells {
            for (far, part) in [(false, c.clip(n, *d)?), (true, c.clip(&scale(n, -1.0), -d)?)] {
                if !part.is_empty() {
                    next.push(([&on[..], &[far]].concat(), part));
                }
            }
        }
        cells = next;
    }
    let mut kept: HashMap<&[bool], bool> = HashMap::new();
    for (on, c) in &cells {
        if kept.contains_key(&on[..]) {
            continue;
        }
        // A place inside: a little in from the middle of a face.
        let mid = [1e-3, 1e-5].iter().find_map(|by| c.faces.iter().map(|f| c.middle_of(f, -by)).find(|p| c.holds(p)));
        if let Some(p) = mid {
            kept.insert(on, here(&p));
        }
    }
    let is_kept = |on: &[bool]| kept.get(on).copied().unwrap_or(false);
    let mut b = Build::default();
    for (on, c) in cells.iter().filter(|c| is_kept(&c.0)) {
        for f in &c.faces {
            let ring: Vec<Vec3> = f.ring.iter().map(|i| c.at[*i as usize]).collect();
            // A cut with the same space beyond it isn't a wall.
            let cut = planes.iter().position(|(n, d)| dot(&f.n, n).abs() > 1.0 - 1e-9 && (dot(&ring[0], n) - d).abs() < 1e-5);
            let goes_on = cut.is_some_and(|k| {
                let mut beyond = on.clone();
                beyond[k] = !beyond[k];
                is_kept(&beyond) && s.holds(&c.middle_of(f, 1e-3))
            });
            if !goes_on {
                b.add(&ring);
            }
        }
    }
    Ok(b.done())
}

/// Whether an area of a room has plain surfaces, which carry its light.
fn has_surfaces(r: &RoomRecord, l: &LightArea) -> bool {
    let s = &r.surfaces;
    let shaped = !pieces_of(&r.seen).is_empty() || matches!(r.seen, Space::Run(_) | Space::Body(_));
    shaped && (s.floor || s.walls || s.ceiling) && l.pieces.as_ref().is_none_or(|p| !p.is_empty())
}

/// The Room parts that only carry a light: an area with no pieces (I2's), and an area whose group another room's Room part
/// doesn't carry already. One Room part a group in the whole ship.
pub fn light_carriers(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Vec<WantedPart>, SohError> {
    let Some((e, r)) = c.rooms.as_ref().and_then(|e| Some((e, e.rooms.get(key)?))) else { return Ok(vec![]) };
    // Parts some room's record keeps as nothing but a light: whether they are needed is asked here.
    let ours: HashSet<_> = e.rooms.iter().flat_map(|(_, r)| r.parts.iter()).filter(|p| p.job == OwnedJob::Light).filter_map(|p| p.part).collect();
    let mut out = vec![];
    for (i, l) in r.light.iter().enumerate() {
        // A platform in its room's light has it by that one's part.
        if has_surfaces(r, l) || i == 0 && light_follows(r) {
            continue;
        }
        if let Some(f) = l.fix.as_ref().filter(|f| f.kind == LightFixKind::Window) {
            out.extend(f.boxes.first().map(|b| window_carrier(r, l, b)).transpose()?);
            continue;
        }
        let mut before = r.light[..i].iter().any(|o| o.group == l.group);
        let mut mine = false;
        for (k, o) in e.rooms.iter().filter(|(_, o)| !light_follows(o)) {
            mine = mine || k == key;
            // A room with walls carries it; else the first room that has the group.
            before = before || o.light.iter().any(|x| x.group == l.group && (has_surfaces(o, x) || !mine));
        }
        let group = l.group.to_string();
        let others = || d.parts.iter().any(|p| p.ty == ROOM && !ours.contains(&p.id) && group_text(p) == group && !r.parts.iter().any(|o| o.part == Some(p.id)));
        if before || others() {
            continue;
        }
        let light = match l.light {
            InteriorLight::Dark => 0.0,
            InteriorLight::Bright => 1.0,
            InteriorLight::Dim => 2.0,
        };
        let bare = Arc::new(RoomRecord { surfaces: RoomSurfaces { floor: false, walls: false, ceiling: false }, ..(**r).clone() });
        let settings = settings([("light", SettingValue::Num(light)), ("sunlit", SettingValue::Bool(l.sunlit))]);
        out.push(WantedPart { job: OwnedJob::Light, key: format!("light a{}", i + 1), ty: ROOM, faces: Some(plain_surfaces(&bare)?.faces), ends: None, facing: None, group, settings, surfaces: None });
    }
    Ok(out)
}

/// The sealed walked space that gives a window's own group a light: a group has one when a room void has its name, and it is Bright when no
/// Room part does (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:14103-14112;
/// src/lib/data/designs/auscparts.cpp:6279-6296).
fn window_carrier(r: &RoomRecord, l: &LightArea, b: &FixBox) -> Result<WantedPart, SohError> {
    let up = crate::model::mat4::apply_vector(&multiply(&r.frame, &b.at), &[0.0, 0.0, 1.0]).map(|x| x + 0.0);
    let settings = settings([
        ("gravity", SettingValue::Num(f64::from(G_ARTIFICIAL))),
        ("gravity_up", SettingValue::Vec3(up)),
        ("access", SettingValue::Num(f64::from(r.access))),
    ]);
    let faces = Some(void_faces(&box_faces(b)?)?);
    // By its group, not its place among the areas: another fix taken away must not make it another's.
    Ok(WantedPart { job: OwnedJob::Light, key: format!("carrier {}", l.group), ty: ROOM_VOID, faces, ends: None, facing: None, group: l.group.to_string(), settings, surfaces: None })
}

/// A box's faces, seen from outside.
pub(super) fn box_faces(b: &FixBox) -> Result<Arc<Mesh>, SohError> {
    let c = |i: usize| apply_point(&b.at, &std::array::from_fn(|k| if i >> k & 1 == 1 { b.size[k] / 2.0 } else { -b.size[k] / 2.0 }));
    let sides = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    faces_from_polygons(&sides.map(|s| s.map(c).to_vec()), Some("the light's space"))
}

/// The other rooms whose light goes on and off with this one's, by name, for the answer.
pub fn rooms_on_one_light(c: &Companion, key: &Text) -> Vec<Text> {
    let Some((e, r)) = c.rooms.as_ref().and_then(|e| Some((e, e.rooms.get(key)?))) else { return vec![] };
    let shares = |o: &RoomRecord| o.light.iter().any(|x| r.light.iter().any(|l| l.group == x.group));
    e.rooms.iter().filter(|(k, o)| *k != key && shares(o)).map(|(_, o)| o.name.clone()).collect()
}
