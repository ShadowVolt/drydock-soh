// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The target that stands still: another ship of the user's, made from its design file. **The design isn't kept.** What a fight needs of it is worked out once, here: the faces that stop a line, the shapes that say what is inside its hull
//! (`Inside`), its bubble, its hit points by system and the place it is aimed at. What the page draws of it the page has by itself.
//!
//! It stands still where it was put, whatever hits it, in the world's frame; it does nothing, repairs nothing and never fires. Its doors are shut, its gear is up, and its shields are up and full: a choice of ours. They have
//! all the power they need for as long as their own system has a hit point left, as in the estimate.

use super::hurt::{Hurt, Sides};
use super::meet::Shape;
use super::party::Known;
use crate::checks::calc::calculate;
use crate::checks::data::{cid, sys};
use crate::checks::geometry_checks::operator_loc;
use crate::checks::report::{build_ship_report, live, BuildShipReportO, ShipReport};
use crate::format::design::{Design, DesignType};
use crate::format::errors::SohError;
use crate::format::part_types::{CONSOLE_HELM, HULL, OLD_PLAN, STATION_HELM};
use crate::format::parts::{Part, PartId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::obstruction::{in_build_zone, is_inside_hull, obstruction_model};
use crate::geometry::rasterise::part_faces;
use crate::geometry::rays::face_list_extents;
use crate::geometry::silhouette::{is_inside_silhouette, Silhouette};
use crate::geometry::voids::{is_inside_stored_faces, void_data};
use crate::js::jsmath::{cos, sin};
use crate::mesh::Mesh;
use crate::preview::asks::{Hit, Seen, GEAR_UP};
use crate::preview::finalized::{running_copy, RunningCopy};
use crate::preview::frames::Lies;
use crate::preview::given::{Ms, DEG2RAD};
use crate::preview::works::{charge_sides, SysId};
use crate::preview::world::World;
use crate::vec3::{add, add_scaled, cross, dot, length, mid, scale, sub, Bounds, Vec3};
use std::sync::Arc;

/// Where the user wants it: from their own ship as it lies when they say so, and level with it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    /// From origin to origin.
    pub range_m: f64,
    /// Degrees clockwise from the bow, seen from above: 90 is starboard.
    pub bearing: f64,
}

/// So far apart, at the least, are the two hulls' farthest reaches; and so high it stands over the ground or the sea.
const APART_FT: f64 = 100.0;
const OVER_GROUND_FT: f64 = 100.0;

pub struct Foe {
    pub known: Known,
    pub lies: Lies,
    pub shape: Shape,
    skin: Seen,
    inside: Inside,
    pub hurt: Hurt,
    /// Units by side, as `Works::shield_charge`.
    pub charge: [f64; 6],
}

impl Foe {
    /// The target of a design. The inner refusal is in words for the user: a ship that can't be one, or whose figures can't be worked out.
    ///
    /// `quality`: of all its parts; None for the design's own. It takes seconds for a large ship, as its hull is measured.
    pub fn of_design(d: &Arc<Design>, name: String, quality: Option<u8>, lies: Lies) -> Result<Result<Foe, String>, SohError> {
        let (RunningCopy { design: copy, .. }, r, hurt) = match copy_of(d, quality)? {
            Ok(of) => of,
            Err(why) => return Ok(Err(why)),
        };
        let mut foe = Foe {
            known: known_of(name, &copy, &r)?,
            lies,
            shape: Shape::of(&r, &hurt),
            skin: Seen::standing(&copy, &GEAR_UP)?,
            inside: Inside::of(&copy)?,
            hurt,
            charge: [0.0; 6],
        };
        foe.charge = [foe.full_side(); 6];
        Ok(Ok(foe))
    }

    /// As it was picked: whole, its shields full, where it stands.
    pub fn mend(&mut self, now: Ms) {
        self.hurt.mend(now);
        self.charge = [self.full_side(); 6];
    }

    /// ShieldUnitsWorking: what a side can hold now, less with each hit point its system loses.
    pub fn full_side(&self) -> f64 {
        self.hurt.of.shield.map_or(0.0, |_| f64::from(self.hurt.left_of(SysId { system: sys::SHIELD, which: PartId(0) })).min(self.hurt.of.side_units))
    }
    /// None without shields that work.
    pub fn sides(&self) -> Option<Sides> {
        (self.full_side() > 0.0).then_some(Sides { charge: self.charge, down: self.hurt.down })
    }
    /// The part of its second that is its shields' (`works::second` has the user's ship's): a 6,000th of what a side holds, 6 units at the least, shared among all six. None while it is stunned.
    pub fn charge_second(&mut self, now: Ms) {
        let max = self.full_side();
        if max > 0.0 && !self.hurt.stun.is_on(now) {
            charge_sides(&mut self.charge, max, ((max / 600.0).max(60.0) / 10.0) as f32);
        }
    }

    /// The first face between two places of its own frame. Everything in the skin stands as it is, so the states asked are any.
    pub fn sight(&self, from: &Vec3, to: &Vec3) -> Result<Option<Hit>, SohError> {
        self.skin.sight(&GEAR_UP, from, to)
    }
    /// IsInOrOnHull (atom/entities/vehicles/dasc.cpp:7304-7323), of a place in its own frame.
    pub fn holds(&self, p: &Vec3) -> bool {
        self.inside.holds(p)
    }
}

/// The running copy of a design that is to be the other ship, its figures and what it has to take. The inner refusal is in words for the user, the same for one with a crew and one without.
pub(super) fn copy_of(d: &Arc<Design>, quality: Option<u8>) -> Result<Result<(RunningCopy, Arc<ShipReport>, Hurt), String>, SohError> {
    // Drafts for the owner's text pass.
    if d.head.design_type != DesignType::Spacecraft {
        return Ok(Err("That design is a building. Choose a ship.".into()));
    }
    if live(d).any(|p| p.ty == OLD_PLAN) {
        return Ok(Err("That ship still has an old plan part, and Drydock can't work out what shots hit on it. Choose another ship.".into()));
    }
    if !live(d).any(|p| p.ty == HULL) {
        return Ok(Err("That ship has no hull to fire at. Choose another ship.".into()));
    }
    let copy = running_copy(d)?;
    let Some(r) = build_ship_report(&copy.design, &BuildShipReportO { quality: quality.map(f64::from) })? else { return Ok(Err("That ship's properties can't be read.".into())) };
    Ok(Hurt::whole(&r)?.map(|hurt| (copy, r, hurt)))
}

/// What there is to know of a ship from its design.
pub(super) fn known_of(name: String, copy: &Arc<Design>, r: &ShipReport) -> Result<Known, SohError> {
    Ok(Known {
        name,
        class: r.design_name.clone().unwrap_or_default(),
        kind: kind_of(r),
        quality: r.quality.clamp(1.0, 255.0) as u8,
        mass_kg: calculate(r).mass_kg,
        volume: r.hull_volume as u32,
        aim: target_loc(copy)?,
    })
}

/// What is inside the hull, as `Asks::in_hull` answers it for the user's ship: its solids' shadows less the voids and build zones that count, all with the doors shut and the gear up. It is a place's question; a line's is the skin's.
struct Inside {
    /// Of all the solids: a place outside is asked no more.
    bounds: Option<Bounds>,
    solids: Vec<Arc<Silhouette>>,
    voids: Vec<Arc<Mesh>>,
    zones: Vec<Arc<Part>>,
}

impl Inside {
    fn of(copy: &Arc<Design>) -> Result<Inside, SohError> {
        let m = obstruction_model(copy, &GEAR_UP)?;
        let mut voids = vec![];
        for v in m.hull_voids.iter().filter_map(void_data) {
            if v.gate_open(copy, &GEAR_UP)? {
                voids.extend(v.places(&GEAR_UP).iter().cloned());
            }
        }
        let solids: Vec<Arc<Silhouette>> = m.solids.iter().map(|x| x.silhouette.clone()).collect();
        let both = |a: Bounds, b: Bounds| Bounds { min: std::array::from_fn(|k| a.min[k].min(b.min[k])), max: std::array::from_fn(|k| a.max[k].max(b.max[k])) };
        Ok(Inside { bounds: solids.iter().map(|s| s.extents()).reduce(both), solids, voids, zones: m.build_zones.to_vec() })
    }
    fn holds(&self, p: &Vec3) -> bool {
        self.bounds.as_ref().is_some_and(|b| (0..3).all(|k| p[k] >= b.min[k] && p[k] <= b.max[k]))
            && self.solids.iter().any(|s| is_inside_silhouette(s, p))
            && !self.zones.iter().any(|z| in_build_zone(z, p, None))
            && !self.voids.iter().any(|v| is_inside_stored_faces(v, p))
    }
}

/// How it lies where the user wants it: upright by the world, its bow the way theirs points. No nearer than the two ships need, and clear of ground and sea. `reach_ft`: how far each ship reaches from its origin.
pub fn lies_at(place: &Place, ship: &Lies, world: &World, reach_ft: [f64; 2]) -> Lies {
    let up = world.here(&ship.place).up;
    let level = |v: &Vec3| add_scaled(v, &up, -dot(v, &up));
    // For a ship that stands on its tail its belly's way will do.
    let ahead = [[0.0, 1.0, 0.0], [0.0, 0.0, -1.0]].map(|v| level(&ship.way_out(&v))).into_iter().find(|v| length(v) > 0.1).unwrap_or([0.0, 1.0, 0.0]);
    let y = scale(&ahead, 1.0 / length(&ahead));
    let x = cross(&y, &up);
    let turn = place.bearing * DEG2RAD;
    let way = add(&scale(&y, cos(turn)), &scale(&x, sin(turn)));
    let range = (place.range_m * FEET_PER_METER).max(reach_ft[0] + reach_ft[1] + APART_FT);
    let mut at = add_scaled(&ship.place, &way, range);
    let up_there = world.here(&at).up;
    if let Some(over) = world.over(&at) {
        // The ground beside its middle may be higher.
        let uneven = world.uneven(&at, reach_ft[1]).unwrap_or(0.0);
        at = add_scaled(&at, &up_there, (reach_ft[1] + OVER_GROUND_FT + uneven - over).max(0.0));
    }
    Lies { attitude: [x[0], y[0], up[0], 0.0, x[1], y[1], up[1], 0.0, x[2], y[2], up[2], 0.0, 0.0, 0.0, 0.0, 1.0], place: at }
}

/// By its drives, as the scopes know it.
fn kind_of(r: &ShipReport) -> &'static str {
    let has_drive = r.maneuver_drive.volume > 0.0 && r.maneuver_drive.module != cid::INVALID;
    match (has_drive, r.ftl_drives.is_empty()) {
        (false, _) => "Station",
        (true, true) => "Spaceship",
        (true, false) => "Starship",
    }
}

/// AuScParts::TargetLoc (data/designs/auscparts.cpp:6816-6874): the middle of the hull part with the largest box if that is inside the hull, else the first middle of another that is, else the mean of all; then the
/// helm, then the origin. In part order where the game walks a hash.
pub(super) fn target_loc(copy: &Arc<Design>) -> Result<Vec3, SohError> {
    let hulls: Vec<(Vec3, u32)> = live(copy)
        .filter(|p| p.ty == HULL)
        .filter_map(|p| face_list_extents(part_faces(p)?))
        .map(|b| {
            let v = sub(&b.max, &b.min);
            (mid(&b.min, &b.max), (v[0] * v[1] * v[2]).ceil() as u32)
        })
        .collect();
    // The first of two as large.
    let largest = hulls.iter().enumerate().fold(None, |best: Option<(usize, u32)>, (i, h)| if h.1 > best.map_or(0, |b| b.1) { Some((i, h.1)) } else { best });
    if let Some((first, _)) = largest {
        let model = obstruction_model(copy, &GEAR_UP)?;
        let others = hulls.iter().enumerate().filter(|x| x.0 != first).map(|x| x.1 .0);
        for at in std::iter::once(hulls[first].0).chain(others) {
            if is_inside_hull(&model, &at)? {
                return Ok(at);
            }
        }
        let mean = scale(&hulls.iter().fold([0.0; 3], |s, h| add(&s, &h.0)), 1.0 / hulls.len() as f64);
        if is_inside_hull(&model, &mean)? {
            return Ok(mean);
        }
    }
    let helm = live(copy).find(|p| matches!(p.ty, STATION_HELM | CONSOLE_HELM));
    Ok(helm.map(operator_loc).transpose()?.flatten().unwrap_or([0.0; 3]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::outside::Setting;
    use crate::vec3::distance;

    #[test]
    fn it_stands_level_at_its_bearing_and_clear_of_the_ground() {
        let world = World::of(Setting::Space, 0.0);
        let ship = Lies::at(world.start);
        let at = lies_at(&Place { range_m: 1_000.0, bearing: 90.0 }, &ship, &world, [100.0, 100.0]);
        let from = ship.place_in(&at.place);
        assert!(distance(&from, &[1_000.0 * FEET_PER_METER, 0.0, 0.0]) < 1e-6, "{from:?}");
        // On the ground it is raised, and never stands in the ship.
        let world = World::of(Setting::Ground, -10.0);
        let at = lies_at(&Place { range_m: 1.0, bearing: 0.0 }, &Lies::at(world.start), &world, [100.0, 50.0]);
        assert!((at.place[1] - 250.0).abs() < 1e-6 && (at.place[2] - 150.0).abs() < 1e-6, "{at:?}");
    }
}
