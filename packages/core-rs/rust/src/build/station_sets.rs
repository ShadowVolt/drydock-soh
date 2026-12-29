// SPDX-License-Identifier: MIT
//! Which parts go with a station, console or turret when it is moved (build/station-sets.ts): only explicit companion
//! `stationSets` entries (`add` / `remove`). Proximity auto-pairing is no longer performed.

use crate::build::clearances::clearances_ft::OPERATOR_STAND_DISTANCE_FT;
use crate::build::crew_spots::{crew_spots, gunner_screen, own_mesh, CrewSpot, CrewSpotKind};
use crate::companion::index::{stale_station_entries, StaleEntry, StaleEntryWhere};
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::TURRET;
use crate::format::parts::{part_family, Family, Part, PartId, PartKind};
use crate::format::units::FEET_PER_METER;
use crate::geometry::obstruction::live_parts;
use crate::js::jsnum::js_max;
use crate::model::state_parts::decode_turret;
use crate::model::transform::can_transform;
use crate::planned::Makers;
use crate::vec3::{box_of, distance_hypot, Vec3};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Legacy standing-distance constant retained for API parity: the community's median standing distance from screen to
/// operator, 3.5 ft (CLEARANCES.operatorStandDistanceFt). Station set pairing no longer uses proximity matching.
pub fn set_reach_ft() -> f64 {
    OPERATOR_STAND_DISTANCE_FT
}

/// The longest side a part's box may have and still join a set: 3 m.
pub const SET_PART_MAX_FT: f64 = 3.0 * FEET_PER_METER;

#[derive(Clone)]
pub struct StationSet {
    /// The station, console or turret the set is built round.
    pub station: PartId,
    /// What `station` is: a station or console, or a turret.
    pub kind: StationSetKind,
    /// The station first, then the other parts by ascending id, with the companion's adds and removes applied.
    pub members: Vec<PartId>,
    /// What the rule gives, the station left out, by id, before the companion.
    pub derived: Vec<PartId>,
    /// Parts the companion put in that the rule didn't, by id.
    pub added: Vec<PartId>,
    /// Parts the rule gave that the companion took out, by id.
    pub removed: Vec<PartId>,
    /// The station's operator, the console's seated user or the turret's gunner (not a medic's patient); null when it has none.
    pub spot: Option<CrewSpot>,
}

named! {
    pub enum StationSetKind {
        Station = "station",
        Turret = "turret",
    }
}

#[derive(Clone)]
pub struct StationSetsResult {
    pub sets: Vec<StationSet>,
    pub stale: Vec<StaleEntry>,
}

#[derive(Clone)]
pub struct TurretSetSidesResult {
    pub screen: Vec<PartId>,
    pub gunner: Vec<PartId>,
}

/// Every station's, console's and turret's set, by its id, with the companion's adds and removes applied, and the companion's station-set entries that can't be applied.
pub fn station_sets(d: &Arc<Design>, companion: Option<&Arc<Companion>>) -> Result<StationSetsResult, SohError> {
    let (anchors, derived) = derive(d)?;
    let mut stale: Vec<StaleEntry> = match companion {
        Some(c) => stale_station_entries(d, c)?.into_iter().filter(|e| e.where_ == StaleEntryWhere::StationSets).collect(),
        None => vec![],
    };
    let kind = |id: PartId| anchors.iter().find(|a| a.part.id == id).map(|a| if is_turret(&a.part) { StationSetKind::Turret } else { StationSetKind::Station });
    let stuck = |id: &&PartId| !d.parts.held(**id).is_some_and(|p| can_transform(p));
    let mut entries: Vec<(PartId, &crate::companion::StationSet)> = vec![];
    for (&id, e) in companion.iter().flat_map(|c| c.station_sets.iter()) {
        let key = crate::companion::Text::from(id.to_string());
        if stale.iter().any(|s| s.key == key) {
            continue;
        }
        let why = if kind(id).is_none() {
            format!("part {id} isn't a station, console or turret the design holds")
        } else if let Some((x, k)) = e.add.iter().find_map(|x| kind(*x).map(|k| (x, k))) {
            format!("part {x} is a {} with a set of its own", if k == StationSetKind::Turret { "turret" } else { "station or console" })
        } else if let Some(x) = e.add.iter().find(stuck) {
            format!("part {x} can't be moved with the set")
        } else if e.remove.contains(&id) {
            "a station can't be taken out of its own set".to_owned()
        } else {
            entries.push((id, e));
            continue;
        };
        stale.push(StaleEntry { where_: StaleEntryWhere::StationSets, key, missing: vec![], text: format!("The station set override for part {id} can't be applied: {why}.") });
    }
    let number = |k: &crate::companion::Text| k.as_str().map_or(f64::NAN, crate::js::jsnum::parse_js_number);
    stale.sort_by(|a, b| number(&a.key).total_cmp(&number(&b.key)));
    // Each part's set: the rule's, then the adds (the lower station id first, so it keeps a part two entries add), then each
    // entry's removes from its own set.
    let mut owner: BTreeMap<PartId, PartId> = derived.iter().flat_map(|(a, ids)| ids.iter().map(|id| (*id, *a))).collect();
    let mut added_by: BTreeMap<PartId, PartId> = BTreeMap::new();
    for (a, e) in &entries {
        for id in &e.add {
            added_by.entry(*id).or_insert(*a);
        }
    }
    owner.extend(added_by.iter().map(|(id, a)| (*id, *a)));
    let mut removed: BTreeMap<PartId, Vec<PartId>> = BTreeMap::new();
    for (a, e) in &entries {
        for id in &e.remove {
            if owner.get(id) == Some(a) && !added_by.contains_key(id) {
                owner.remove(id);
            }
            if derived.get(a).is_some_and(|own| own.contains(id)) {
                removed.entry(*a).or_default().push(*id);
            }
        }
    }
    let mut rests: BTreeMap<PartId, Vec<PartId>> = BTreeMap::new();
    for (id, a) in owner {
        rests.entry(a).or_default().push(id);
    }
    let sets = anchors
        .into_iter()
        .map(|x| {
            let a = x.part.id;
            let own = derived.get(&a).cloned().unwrap_or_default();
            let rest = rests.remove(&a).unwrap_or_default();
            let mut out: Vec<PartId> = removed.remove(&a).unwrap_or_default().into_iter().filter(|id| !rest.contains(id)).collect();
            out.sort_unstable();
            StationSet {
                station: a,
                kind: if is_turret(&x.part) { StationSetKind::Turret } else { StationSetKind::Station },
                members: std::iter::once(a).chain(rest.iter().copied()).collect(),
                added: rest.iter().copied().filter(|id| !own.contains(id)).collect(),
                removed: out,
                derived: own,
                spot: x.spot,
            }
        })
        .collect();
    Ok(StationSetsResult { sets, stale })
}

/// The set part `partId` is a member of (its own, for a station, console or turret); null when it is in none.
pub fn station_set_of(d: &Arc<Design>, part_id: PartId, companion: Option<&Arc<Companion>>) -> Result<Option<StationSet>, SohError> {
    Ok(station_sets(d, companion)?.sets.into_iter().find(|s| s.members.contains(&part_id)))
}

/// Which side of turret `id`'s own set each member (the turret left out) is on, by id: the gunner screen's side, the
/// members whose box center is nearer the center of the gunner screen's box than the gunner's place (the two points the
/// set is built round), and the gunner's side, the rest. A tie goes to the screen; with no gunner screen every member is
/// on the gunner's side, and a member with no faces goes with the screen when the turret has one. Moving one piece of a
/// turret (build/turret-pieces.ts) brings that piece's side, so a seat stays under its gunner while the screen moves, and
/// the set the rule gives afterwards is the one it gave before. Drydock's own rule. Null when `id` is no turret with a
/// set here.
pub fn turret_set_sides(d: &Arc<Design>, id: PartId, companion: Option<&Arc<Companion>>) -> Result<Option<TurretSetSidesResult>, SohError> {
    let set = station_sets(d, companion)?.sets.into_iter().find(|x| x.station == id && x.kind == StationSetKind::Turret);
    let (Some(set), Some(p)) = (set, d.parts.held(id).filter(|p| is_turret(p))) else { return Ok(None) };
    let screen = guarded(|| gunner_screen(p), None)?;
    let spot = guarded(|| Ok(crew_spots(d, Some(id))?.into_iter().find(|x| x.kind != CrewSpotKind::Patient)), None)?;
    let place = spot.map(|s| s.at).or_else(|| gunner_place(p));
    let mut out = TurretSetSidesResult { screen: vec![], gunner: vec![] };
    for m in set.members.into_iter().filter(|m| *m != id) {
        let middle = d.parts.held(m).and_then(|q| middle_and_longest(q)).map(|b| b.0);
        let on_screen = screen.is_some_and(|s| match (middle, place) {
            (Some(c), Some(p)) => distance_hypot(&c, &s) <= distance_hypot(&c, &p),
            _ => true,
        });
        if on_screen { &mut out.screen } else { &mut out.gunner }.push(m);
    }
    Ok(Some(out))
}

fn is_turret(p: &Part) -> bool {
    p.ty == TURRET && p.kind() == PartKind::State
}

fn is_anchor(p: &Part) -> bool {
    matches!(part_family(p.ty), Some(Family::Station | Family::Console)) || is_turret(p)
}

/// The center and longest side of the box round a part's faces; None for a part with none.
fn middle_and_longest(p: &Part) -> Option<(Vec3, f64)> {
    let b = box_of(own_mesh(p)?.shape.pos.view().iter())?;
    let side = |k: usize| b.max[k] - b.min[k];
    Some((std::array::from_fn(|k| (b.min[k] + b.max[k]) / 2.0), js_max(js_max(side(0), side(1)), side(2))))
}

struct Anchor {
    part: Arc<Part>,
    spot: Option<CrewSpot>,
}

/// The gunner's place, m_GunnerLocation, which crew_spots gives no spot for when the turret has no gunner screen.
fn gunner_place(p: &Part) -> Option<Vec3> {
    decode_turret(p).ok().map(|b| b.gunner_location)
}

/// Collects anchors (stations, consoles, and turrets) with their crew spots. Proximity auto-pairing is disabled so
/// `derived` is always empty; only explicit `companion.stationSets` entries populate a set.
fn derive(d: &Arc<Design>) -> Result<(Vec<Anchor>, BTreeMap<PartId, Vec<PartId>>), SohError> {
    let live = live_parts(d);
    let mut spots: BTreeMap<PartId, CrewSpot> = BTreeMap::new();
    for s in crew_spots(d, None)? {
        if s.kind != CrewSpotKind::Patient {
            spots.entry(s.part_id).or_insert(s);
        }
    }
    let mut anchors = vec![];
    for p in live.iter().filter(|p| is_anchor(p)) {
        let spot = spots.remove(&p.id);
        anchors.push(Anchor { part: p.clone(), spot });
    }
    anchors.sort_by_key(|a| a.part.id);
    Ok((anchors, BTreeMap::new()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
    use crate::companion::StationSet as CompanionStationSet;
    use crate::format::build::box_faces;
    use crate::format::part_types::{MESH, STATION_HELM, TURRET};
    use crate::format::parts::PartBody;
    use crate::given::TypeOrName;
    use crate::model::testing::{design, plain};

    fn mesh_part(id: u16, lo: Vec3, hi: Vec3) -> Arc<Part> {
        Arc::new(plain(id, MESH, 0, PartBody::List { mesh: box_faces(&lo, &hi), suffix: Arc::default() }))
    }

    fn with_id(p: &Part, id: u16) -> Arc<Part> {
        Arc::new(Part {
            rev: crate::rev::Rev::mint(),
            id: PartId(id),
            ty: p.ty,
            stored_ty: p.stored_ty,
            read_version: p.read_version,
            header: p.header.clone(),
            body: p.body.clone(),
            memo: std::sync::OnceLock::new(),
        })
    }

    fn helm_part(d: &Arc<Design>, id: u16, at: Vec3, facing: Vec3) -> Arc<Part> {
        let made = new_part(d, &TypeOrName::Type(f64::from(STATION_HELM)), &PartGeometry::AtFacing { at, facing, size: None, up: None }, None, &NewPartOptions::default()).unwrap();
        with_id(&made, id)
    }

    fn turret_part(d: &Arc<Design>, id: u16, lo: Vec3, hi: Vec3) -> Arc<Part> {
        let made = new_part(d, &TypeOrName::Type(f64::from(TURRET)), &PartGeometry::Faces { faces: box_faces(&lo, &hi) }, None, &NewPartOptions::default()).unwrap();
        with_id(&made, id)
    }

    #[test]
    fn station_sets_no_proximity_for_station_or_turret() {
        let empty = design(vec![]);
        let helm = helm_part(&empty, 1, [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let turret = turret_part(&empty, 2, [20.0, 0.0, 0.0], [22.0, 2.0, 2.0]);
        // Small meshes placed well within 3.5 ft of both anchors.
        let near_helm = mesh_part(3, [0.0, 1.0, 0.0], [1.0, 2.0, 1.0]);
        let near_turret = mesh_part(4, [20.5, 0.5, 0.5], [21.5, 1.5, 1.5]);
        let d = design(vec![helm, turret, near_helm, near_turret]);

        let res = station_sets(&d, None).unwrap();
        assert!(res.stale.is_empty());
        let h = res.sets.iter().find(|s| s.station == PartId(1)).unwrap();
        let t = res.sets.iter().find(|s| s.station == PartId(2)).unwrap();
        assert!(h.derived.is_empty());
        assert_eq!(h.members, vec![PartId(1)]);
        assert!(t.derived.is_empty());
        assert_eq!(t.members, vec![PartId(2)]);
    }

    #[test]
    fn station_sets_explicit_add_and_legacy_remove() {
        let empty = design(vec![]);
        let helm = helm_part(&empty, 1, [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let turret = turret_part(&empty, 2, [20.0, 0.0, 0.0], [22.0, 2.0, 2.0]);
        let helm_seat = mesh_part(3, [0.0, 1.5, 0.0], [1.0, 2.5, 1.0]);
        let turret_seat = mesh_part(4, [20.5, 0.5, 0.5], [21.5, 1.5, 1.5]);
        let legacy_removed = mesh_part(5, [0.0, 0.5, 0.0], [1.0, 1.0, 1.0]);
        let d = design(vec![helm, turret, helm_seat, turret_seat, legacy_removed]);

        let comp = Arc::new(Companion {
            station_sets: Arc::new(
                [
                    (PartId(1), CompanionStationSet { add: vec![PartId(3)], remove: vec![PartId(5)], extra: None }),
                    (PartId(2), CompanionStationSet { add: vec![PartId(4)], remove: vec![], extra: None }),
                ]
                .into_iter()
                .collect(),
            ),
            ..Companion::default()
        });

        let res = station_sets(&d, Some(&comp)).unwrap();
        assert!(res.stale.is_empty(), "legacy remove of non-derived part must not emit stale warnings: {:?}", res.stale.iter().map(|s| &s.text).collect::<Vec<_>>());
        let h = res.sets.iter().find(|s| s.station == PartId(1)).unwrap();
        assert!(h.derived.is_empty());
        assert_eq!(h.members, vec![PartId(1), PartId(3)]);
        assert_eq!(h.added, vec![PartId(3)]);
        assert!(h.removed.is_empty());

        let t = res.sets.iter().find(|s| s.station == PartId(2)).unwrap();
        assert_eq!(t.members, vec![PartId(2), PartId(4)]);
        let sides = turret_set_sides(&d, PartId(2), Some(&comp)).unwrap().unwrap();
        assert_eq!(sides.gunner, vec![PartId(4)]);
        assert!(sides.screen.is_empty());
    }
}
