// SPDX-License-Identifier: MIT
//! What lies on a part's skin, for a cut that has a choice where the skin under it goes: a straight seam (boolean.rs `leave_out_diagonals`) lets the skin beside it move by
//! as much as a bent side bends. Units are feet. Nothing here is the game's.
//!
//! - **Where something lies the skin stays,** and the seam keeps its points there. Panel lines are 0.03 ft off their hull, and a plate stands on it: neither can be laid again
//!   for every way it was made, by hand or by another program, and a line that is drawn anew may be refused.
//! - **What lies on a part:** panel lines, lettering and decals (overlay_follow.rs), and the plates and blocks that stand on it (bodies.rs), whether it is a form or not.
//! - **A cut that is made again** finds them where they were before the change. So they are carried along with the skin first. What lay on it as it was drawn wants the points to
//!   stay; what was laid over a straight seam later has the skin of that, and wants it again (`Spot::drawn`).

use super::bodies::{tris_standing_on, SkinWays};
use super::kernel::{closest_on_tri, Tri, TriGrid};
use super::symmetry::Symmetry;
use super::overlay_follow::{always_follows, apart_from, box_of, boxes_apart, host_tris, hulls_in, laid_on, marks_of, BoxArea, HostTri, TriCells};
use crate::checks::report::box_of_faces;
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::part_types::MESH;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::geometry::rasterise::part_faces;
use crate::mesh::Mesh;
use crate::model::commands::{replace_geometry, ReplaceGeometryOpts};
use crate::model::mat4::apply_point;
use crate::vec3::{add, distance, dot, length, lerp, scale, sub, Vec3};
use std::cell::OnceCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

/// What lies on a skin is no further over it or under it than this: 10 cm, twice the reach at which a body stands on a form.
pub(super) const REACH_FT: f64 = 0.1 * FEET_PER_METER;
/// The skin under it may move by this much, a sixth of the height that panel lines are laid at.
pub(super) const STAYS_FT: f64 = 0.005;
/// The cosine of the most that the way from a triangle to a place over it leans from the triangle's normal: past it the place is beside the triangle.
const OVER: f64 = 0.9;
/// An edge is asked about at its ends, in its middle and once each so many feet, and no more often than this.
const STEP_FT: f64 = 2.0;
const MOST_STEPS: f64 = 8.0;

/// A place of what lies on a part.
#[derive(Clone, Copy)]
pub(crate) struct Spot {
    pub at: Vec3,
    /// The skin under it is where the part's own sides have it, and not where a straight seam moved it to.
    pub drawn: bool,
}

/// Those near some triangles of the part's skin.
type Places = dyn Fn(&[Tri]) -> Vec<Spot>;

/// What becomes of the points that the diagonals of bent sides put in a seam.
#[derive(Clone)]
pub(crate) enum Diagonals {
    /// They all stay, as they did in every cut of an earlier version.
    Stay,
    /// They stay where the skin would move under one of these places, and are left out elsewhere.
    StayUnder(Rc<Places>),
}

impl Diagonals {
    /// Those of a cut in the parts `on` as they stand in the ship. `but`: parts that go with the cut, as its cutter does.
    pub(crate) fn under_things(d: &Arc<Design>, c: &Arc<Companion>, on: &[PartId], but: &[PartId]) -> Diagonals {
        let (d, c, on, but) = (d.clone(), c.clone(), on.to_vec(), but.iter().copied().collect::<HashSet<_>>());
        Diagonals::StayUnder(Rc::new(move |changed| {
            let things = things_on(&d, &c, &on, &but, &box_of(&changed.iter().flatten().collect::<Vec<_>>()));
            if things.is_empty() {
                return vec![];
            }
            let grid = TriGrid::new(changed);
            let near = |t: &&Tri| {
                let own = box_of(&[&t[0], &t[1], &t[2]]);
                !grid.near(&own.lo.map(|x| x - REACH_FT), &own.hi.map(|x| x + REACH_FT)).is_empty()
            };
            places_of(things.iter().filter(near)).into_iter().map(|at| Spot { at, drawn: true }).collect()
        }))
    }

    /// Those of a cut that is made again in part `part`, which has its new faces in `d` while all that lies on it is still where it was. `was`: the faces it had; `bare`: those
    /// it had before any cut, asked for once and only by a cut that has a choice; `ways`: how its skin went, None where it stayed.
    pub(super) fn under_carried(d: &Arc<Design>, c: &Arc<Companion>, part: PartId, was: &Arc<Mesh>, bare: Rc<dyn Fn() -> Vec<HostTri>>, ways: Option<Rc<SkinWays>>) -> Diagonals {
        let (d, c, was) = (d.clone(), c.clone(), was.clone());
        let carried = OnceCell::new();
        Diagonals::StayUnder(Rc::new(move |changed| {
            let all: &Vec<Spot> = carried.get_or_init(|| carried_along(&d, &c, part, &was, &bare(), ways.as_deref()));
            let grid = TriGrid::new(changed);
            all.iter().filter(|s| !grid.near(&s.at.map(|x| x - REACH_FT), &s.at.map(|x| x + REACH_FT)).is_empty()).copied().collect()
        }))
    }

    /// The same for a cut of one half that is then made whole across the plane `s`: what lies on the other half counts too.
    pub(crate) fn on_both_sides(self, s: &Symmetry) -> Diagonals {
        let Diagonals::StayUnder(places) = self else { return self };
        let (k, at) = (s.k, s.at);
        let across = move |p: &Vec3| -> Vec3 { std::array::from_fn(|i| if i == k { 2.0 * at - p[i] } else { p[i] }) };
        Diagonals::StayUnder(Rc::new(move |changed| {
            let both: Vec<Tri> = changed.iter().copied().chain(changed.iter().map(|t| t.each_ref().map(across))).collect();
            let found = places(&both);
            found.iter().map(|s| Spot { at: across(&s.at), ..*s }).chain(found.iter().copied()).collect()
        }))
    }
}

/// The triangles of what lies on the parts `on` and comes near `area`, but for the parts `but`.
fn things_on(d: &Arc<Design>, c: &Arc<Companion>, on: &[PartId], but: &HashSet<PartId>, area: &BoxArea) -> Vec<Tri> {
    let (marks, on_set) = (marks_of(c), on.iter().copied().collect::<HashSet<_>>());
    let near = |m: &Arc<Mesh>| box_of_faces(m).is_some_and(|b| !boxes_apart(area, &b.min, &b.max, REACH_FT));
    let (close, far): (Vec<_>, Vec<_>) = d.parts.iter().partition(|p| !on_set.contains(&p.id) && !but.contains(&p.id) && part_faces(p).is_some_and(near));
    if close.is_empty() {
        return vec![];
    }
    let hulls = hulls_in(d);
    let mut out = vec![];
    for p in close {
        if always_follows(marks, p) || p.ty == MESH && laid_on(d, c, p.id, &hulls, &on_set).is_some() {
            out.extend(part_faces(p).into_iter().flat_map(|m| m.shape.pos.view().tris().map(|t| t.map(|p| *p))));
        }
    }
    out.extend(tris_standing_on(d, c, on, &far.iter().map(|p| p.id).collect()).unwrap_or_default());
    out
}

/// Places on some triangles, near enough to each other to tell what is under them.
fn places_of<'t>(tris: impl Iterator<Item = &'t Tri>) -> Vec<Vec3> {
    let mut seen = HashSet::new();
    let mut out = vec![];
    for t in tris {
        for k in 0..3 {
            let (a, b) = (&t[k], &t[(k + 1) % 3]);
            let steps = (distance(a, b) / STEP_FT).ceil().clamp(2.0, MOST_STEPS);
            out.extend((0..steps as u32).map(|i| lerp(a, b, f64::from(i) / steps)));
        }
        out.push(scale(&add(&add(&t[0], &t[1]), &t[2]), 1.0 / 3.0));
    }
    out.retain(|p| seen.insert(p.map(|x| (x + 0.0).to_bits())));
    out
}

/// `Diagonals::under_carried`: the places of what lay on the skin, where they go with it.
fn carried_along(d: &Arc<Design>, c: &Arc<Companion>, part: PartId, was: &Arc<Mesh>, bare: &[HostTri], ways: Option<&SkinWays>) -> Vec<Spot> {
    let Some(area) = box_of_faces(was).map(|b| BoxArea { lo: b.min, hi: b.max }) else { return vec![] };
    let Ok((old, _)) = replace_geometry(d, part, was, &ReplaceGeometryOpts::default()) else { return vec![] };
    let things = things_on(&old, c, &[part], &HashSet::new(), &area);
    if things.is_empty() {
        return vec![];
    }
    let own = host_tris(&old, [part], None);
    let cells = [&own[..], bare].map(|l| TriCells::new(l, REACH_FT));
    let mut room = vec![];
    let mut over = |p: &Vec3, k: usize| {
        let l = if k == 0 { &own[..] } else { bare };
        height_over(p, cells[k].near(p, &mut room).iter().map(|i| &l[*i as usize]).map(|t| (&t.tri, t.n)), REACH_FT)
    };
    let to = |p: &Vec3| ways.map_or(Some(*p), |w| w.at(p).map(|m| apply_point(&m, p)));
    places_of(things.iter())
        .iter()
        .filter_map(|p| {
            let (now, own) = (over(p, 0)?, over(p, 1)?);
            Some(Spot { at: to(p)?, drawn: (now - own).abs() <= STAYS_FT })
        })
        .collect()
}

/// How far a place is over the nearest of some triangles, each with its unit normal, under 0 beneath it. None where it is over none of them within `reach`.
pub(super) fn height_over<'t>(p: &Vec3, tris: impl Iterator<Item = (&'t Tri, Vec3)>, reach: f64) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None;
    for (t, n) in tris {
        if apart_from(p, t, best.map_or(reach, |b| b.0)) {
            continue;
        }
        let way = sub(p, &closest_on_tri(p, t));
        let (off, up) = (length(&way), dot(&way, &n));
        // On the triangle itself the way to it says nothing.
        if off <= reach && best.is_none_or(|b| off < b.0) && (off < 1e-6 || up.abs() >= OVER * off) {
            best = Some((off, if up < 0.0 { -off } else { off }));
        }
    }
    best.map(|b| b.1)
}
