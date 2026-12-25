// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The obstruction model (geometry/obstruction.ts): which parts are solid in a state of the doors and landing gear, with
//! which silhouette, and whether a point is solid or inside the hull.

use super::movement::PathData;
use super::rasterise::{build_silhouette, fold, part_faces, silhouette_of_triangles, state_mesh, FoldTest};
use super::rays::{face_list_min, intersect_ray_faces};
use super::recent::once;
use super::silhouette::{gear_silhouette_states, is_inside_silhouette, silhouette_of, OBSTRUCT_MARGIN_FT};
use super::state::{door_state_in, finalized_state, flight_state, gear_state_in, DOOR_CLOSED, DOOR_LOCKED_OPEN, DOOR_OPEN, DOOR_STUCK_OPEN, GEAR_RETRACTED, PartStates};
use super::voids::{is_inside_void, tie_of, void_containing};
use crate::companion::{DoorsAre, GearIs};
use crate::format::errors::guarded;
use crate::format::part_types::{BARRIER, BUILD_ZONE, DOOR, ENVIRONMENT_VOID, HULL, HULL_VOID, LANDING_GEAR, WINDOW};
use crate::format::parts::{PartBody, PartId, StateId, BIT_OMIT};
use crate::format::units::FEET_PER_METER;
use crate::companion::DesignState;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::Part;
use crate::geometry::silhouette::Silhouette;
use crate::planned::Makers;
use crate::vec3::Vec3;
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// One solid part of the model with the silhouette it is tested with.
#[derive(Clone)]
pub struct Solid {
    pub part: Arc<Part>,
    pub silhouette: Arc<Silhouette>,
    /// A barrier: tested first in path blocking, refined against its faces, and gated on its associated state.
    pub barrier: bool,
}

/// The obstruction model of design `design` in state `state` (see obstructionModel).
#[derive(Clone)]
pub struct ObstructionModel {
    pub design: Arc<Design>,
    pub state: DesignState,
    /// The solid parts, in part order (see live_parts).
    pub solids: Arc<[Solid]>,
    /// Hull and environment voids (IsHullVoid), in part order.
    pub hull_voids: Arc<[Arc<Part>]>,
    /// Build zones, in part order.
    pub build_zones: Arc<[Arc<Part>]>,
    pub(crate) held: Arc<ModelParts>,
}

/// An obstruction model as the design keeps it: without the design itself, which would then keep itself alive.
pub struct ModelParts {
    solids: Arc<[Solid]>,
    hull_voids: Arc<[Arc<Part>]>,
    build_zones: Arc<[Arc<Part>]>,
    /// What movement asks it by.
    pub(crate) path: OnceLock<PathData>,
}

/// d_BuildZoneHeight, in feet (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:37): a build zone acts as a hull void this far above it.
pub const BUILD_ZONE_HEIGHT_FT: f64 = 2.0 * FEET_PER_METER;

/// Whether the omit bit is set. (model/index.rs `is_omitted` also counts the types that are always omitted.)
pub fn is_omitted(p: &Part) -> bool {
    p.header.bits & BIT_OMIT != 0
}

/// live_parts, by reference and with their places.
pub(crate) fn live(d: &Design) -> impl Iterator<Item = (u32, &Arc<Part>)> {
    let doubles = d.parts.index().has_doubles();
    let held = move |p: &Part| !doubles || d.parts.held(p.id).is_some_and(|q| q.rev == p.rev);
    d.parts.iter().enumerate().filter(move |(_, p)| !is_omitted(p) && held(p)).map(|(i, p)| (i as u32, p))
}

/// The live parts of some types, in part order.
pub(crate) fn live_of<'d>(d: &'d Design, types: &[u8]) -> Vec<&'d Arc<Part>> {
    let index = d.parts.index();
    let mut places: Vec<u32> = types.iter().flat_map(|t| index.of_type(*t)).copied().collect();
    places.sort_unstable();
    places.into_iter().filter_map(|i| d.parts.get(i as usize)).collect()
}

/// The types of the parts that can be solid.
pub(crate) const SOLID_TYPES: &[u8] = &[HULL, WINDOW, BARRIER, DOOR, LANDING_GEAR];

/// The silhouette a window, door or barrier is tested with: the stored one when valid, else the one
/// RefreshObstructionsCacheIfNeeded builds (`!IsValid()`, e.g. OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9785): a window's or
/// barrier's faces (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12100, 25393), a door's Closed state (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11547-11555,
/// none without that state). The game keeps a valid stored silhouette
/// even when the part's geometry has moved since; so does this.
fn own_silhouette(p: &Arc<Part>) -> Result<Option<Arc<Silhouette>>, SohError> {
    let make = || {
        Ok(match silhouette_of(p, None)? {
            Some(s) => Some(s),
            None => (if p.ty == DOOR { state_mesh(p, DOOR_CLOSED) } else { part_faces(p) }).and_then(|m| build_silhouette(m, OBSTRUCT_MARGIN_FT)),
        })
    };
    Ok(once(&p.memo.get_or_init(Box::default).own_silhouette, make)?.clone())
}

/// Landing gear's silhouette per state (m_StateSilhouettes): the stored ones when every one is valid, else one built
/// from each state mesh (AuScLandingGear::RefreshObstructionsCache and IfNeeded, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12348-12370). A state with no entry
/// has no silhouette.
fn gear_silhouettes(p: &Arc<Part>) -> Result<&[(StateId, Option<Arc<Silhouette>>)], SohError> {
    let make = || {
        let stored: Vec<_> = gear_silhouette_states(p)?.into_iter().map(|st| Ok((st, silhouette_of(p, Some(st))?))).collect::<Result<_, SohError>>()?;
        if stored.iter().all(|s| s.1.is_some()) {
            return Ok(stored.into());
        }
        let PartBody::State(s) = &p.body else { return Ok(Box::default()) };
        Ok(s.meshes.iter().map(|m| (m.state, build_silhouette(&m.mesh, OBSTRUCT_MARGIN_FT))).collect())
    };
    Ok(once(&p.memo.get_or_init(Box::default).gear_silhouettes, make)?)
}

/// hull_obstruction_silhouette, on a design by reference. The same hull and the same folded parts build the same
/// silhouette, so an edit elsewhere (or its undo) doesn't rebuild it.
pub(crate) fn obstruction_of_hull(d: &Design, hull: &Arc<Part>) -> Result<Option<Arc<Silhouette>>, SohError> {
    if let Some(s) = silhouette_of(hull, None)? {
        return Ok(Some(s));
    }
    let folded = fold(d, hull, FoldTest::Own);
    Ok(hull.memo.get_or_init(Box::default).rebuilt.get_or(folded.revs(), || silhouette_of_triangles(&folded.triangles(), OBSTRUCT_MARGIN_FT)))
}

const FINAL_CLOSED: DesignState = DesignState { doors: DoorsAre::Closed, gear: GearIs::Extended, can_unlock_doors: true, apart: None };
const FINAL_RETRACTED: DesignState = DesignState { doors: DoorsAre::Closed, gear: GearIs::Retracted, can_unlock_doors: true, apart: None };

/// finalized_solids, as the part list keeps them.
pub(crate) fn finalized_solid_list(d: &Arc<Design>) -> Result<&Arc<[Solid]>, SohError> {
    once(&d.parts.memo().finalized_solids, || {
        let mut out = vec![];
        for p in live_of(d, SOLID_TYPES) {
            if let Some(silhouette) = finalized_silhouette(d, p)? {
                out.push(Solid { part: p.clone(), silhouette, barrier: p.ty == BARRIER });
            }
        }
        Ok(out.into())
    })
}

/// AuScParts::IsInsideObstructionModel(loc) (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5145-5155) after Parts::Finalize: inside any solid's silhouette.
pub fn is_inside_obstruction_model(d: &Arc<Design>, p: &Vec3) -> Result<bool, SohError> {
    Ok(finalized_solid_list(d)?.iter().any(|x| is_inside_silhouette(&x.silhouette, p)))
}

/// The parts the game holds (the last of each id) that aren't omitted, in part order. AuScParts is a QHash
/// (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:337), so the game walks parts in hash order, which Qt seeds per process; the file keeps the order of
/// the session that saved it, and that is the order used here wherever the order matters.
pub fn live_parts(d: &Arc<Design>) -> Vec<Arc<Part>> {
    live(d).map(|x| x.1.clone()).collect()
}

/// A hull's obstruction silhouette (m_Silhouette): the stored one when valid, else AuScHull::RefreshObstructionsCache (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9735-9781), the hull's faces with the doors, windows, ...
pub fn hull_obstruction_silhouette(d: &Arc<Design>, hull: &Arc<Part>) -> Result<Option<Arc<Silhouette>>, SohError> {
    guarded(|| obstruction_of_hull(d, hull), None)
}

/// The silhouette part `p` is tested with in state `s`, or null when it isn't solid there (IsInsideObstructionModel with the state hashes): hulls (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9791), windows ...
pub fn solid_silhouette(d: &Arc<Design>, p: &Arc<Part>, s: &DesignState) -> Result<Option<Arc<Silhouette>>, SohError> {
    match (p.ty, &p.body) {
        (HULL, PartBody::List { .. }) => hull_obstruction_silhouette(d, p),
        (WINDOW | BARRIER, PartBody::List { .. }) => guarded(|| own_silhouette(p), None),
        // A door whose state can't be read counts as Open, here and in RouteToNode's skip test (paths.rs): nothing says
        // it is shut or locked, and both then agree that crew can pass it.
        (DOOR, PartBody::State(_)) => match guarded(|| door_state_in(p, s), DOOR_OPEN)? {
            DOOR_OPEN | DOOR_STUCK_OPEN | DOOR_LOCKED_OPEN => Ok(None),
            _ => guarded(|| own_silhouette(p), None),
        },
        (LANDING_GEAR, PartBody::State(_)) => {
            let st = guarded(|| gear_state_in(p, s).map(Some), None)?;
            Ok(gear_silhouettes(p)?.iter().rfind(|x| Some(x.0) == st).and_then(|x| x.1.clone()))
        }
        _ => Ok(None),
    }
}

/// The silhouette part `p` is tested with by the stateless AuScPart::IsInsideObstructionModel(loc) once Parts::Finalize has run, which is when the report calls it (OpenShoresMain@5972fc2 ...
pub fn finalized_silhouette(d: &Arc<Design>, p: &Arc<Part>) -> Result<Option<Arc<Silhouette>>, SohError> {
    let st = guarded(|| finalized_state(p), None)?;
    match p.ty {
        DOOR if st != Some(DOOR_CLOSED) => Ok(None),
        LANDING_GEAR if st.is_none() => Ok(None),
        LANDING_GEAR if st == Some(GEAR_RETRACTED) => solid_silhouette(d, p, &FINAL_RETRACTED),
        _ => solid_silhouette(d, p, &FINAL_CLOSED),
    }
}

/// The parts that aren't omitted and are solid to the stateless IsInsideObstructionModel after Parts::Finalize (see finalizedSilhouette), in part order.
pub fn finalized_solids(d: &Arc<Design>) -> Result<Vec<Solid>, SohError> {
    Ok(finalized_solid_list(d)?.to_vec())
}

/// The obstruction model of `d` in state `s`: every part that isn't omitted and is solid in `s` (see solidSilhouette), with the hull voids, environment voids and build zones that cut it.
pub fn obstruction_model(d: &Arc<Design>, s: &DesignState) -> Result<ObstructionModel, SohError> {
    let held = d.memo.get_or_init(Box::default).obstruction.get_or_try(*s, || {
        let mut solids = vec![];
        for p in live_of(d, SOLID_TYPES) {
            if let Some(silhouette) = solid_silhouette(d, p, s)? {
                solids.push(Solid { part: p.clone(), silhouette, barrier: p.ty == BARRIER });
            }
        }
        let hull_voids = live_of(d, &[HULL_VOID, ENVIRONMENT_VOID]).into_iter().cloned().collect();
        let build_zones = live_of(d, &[BUILD_ZONE]).into_iter().filter(|p| matches!(p.body, PartBody::List { .. })).cloned().collect();
        Ok(Arc::new(ModelParts { solids: solids.into(), hull_voids, build_zones, path: OnceLock::new() }))
    })?;
    Ok(ObstructionModel { design: d.clone(), state: *s, solids: held.solids.clone(), hull_voids: held.hull_voids.clone(), build_zones: held.build_zones.clone(), held })
}

/// AuScBuildZone::InBuildZone(loc, withinHeight) (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:28741-28750). (`within_height` is BUILD_ZONE_HEIGHT_FT when left out.)
pub fn in_build_zone(zone: &Arc<Part>, p: &Vec3, within_height: Option<f64>) -> bool {
    let within_height = within_height.unwrap_or(BUILD_ZONE_HEIGHT_FT);
    let (BUILD_ZONE, PartBody::List { mesh, .. }) = (zone.ty, &zone.body) else { return false };
    if p[2] < face_list_min(mesh)[2] {
        return false;
    }
    intersect_ray_faces(mesh, p, &[0.0, 0.0, -1.0]).is_some_and(|hit| p[2] - hit[2] <= within_height)
}

/// Whether `p` is solid in the model, tested in the order AuScParts::IsPathBlocked tests a step (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:4966-5010): inside the silhouette of a barrier that stops people, since ...
pub fn is_solid_in_model(m: &ObstructionModel, p: &Vec3) -> Result<bool, SohError> {
    let d = &m.design;
    for x in m.solids.iter().filter(|x| x.barrier) {
        if is_inside_silhouette(&x.silhouette, p) && barrier_gate_open(d, &x.part) {
            return Ok(true);
        }
    }
    if void_containing(d, p, &m.state, None, None)?.is_some() || m.build_zones.iter().any(|z| in_build_zone(z, p, None)) {
        return Ok(false);
    }
    Ok(m.solids.iter().any(|x| !x.barrier && is_inside_silhouette(&x.silhouette, p)))
}

/// Whether `p` is solid in design `d` in state `s` (default FLIGHT_STATE): isSolidInModel on the design's obstruction model, which is built once per design and state and cached. (`s` is FLIGHT_STATE when left out.)
pub fn is_solid(d: &Arc<Design>, p: &Vec3, s: Option<&DesignState>) -> Result<bool, SohError> {
    is_solid_in_model(&obstruction_model(d, s.unwrap_or(flight_state()))?, p)
}

/// Whether `p` is inside the hull.
pub fn is_inside_hull(m: &ObstructionModel, p: &Vec3) -> Result<bool, SohError> {
    // The model holds its state's solids alone, so every one counts.
    Ok(m.solids.iter().any(|x| is_inside_silhouette(&x.silhouette, p)) && !cut_from_hull(m, p)?)
}

/// The rest of isInsideHull, for a point that some solid's silhouette holds: whether a build zone or a hull or environment void in force takes `p` out of the hull.
pub fn cut_from_hull(m: &ObstructionModel, p: &Vec3) -> Result<bool, SohError> {
    cut_from_hull_in(m, p, &m.state)
}

/// cut_from_hull with the doors, gear and lifts as `s` has them, whatever state the model was made in: which voids there are doesn't
/// depend on it, only which are in force.
pub(crate) fn cut_from_hull_in(m: &ObstructionModel, p: &Vec3, s: &dyn PartStates) -> Result<bool, SohError> {
    if m.build_zones.iter().any(|z| in_build_zone(z, p, None)) {
        return Ok(true);
    }
    for v in m.hull_voids.iter() {
        if is_inside_void(&m.design, v, p, s)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a barrier stops a move (the first half of AuScBarrier::IsPathBlocked, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:25686-25712). The
/// one home of this rule: every question of what a barrier blocks comes here, Preview's too.
///
/// One tied to a door or landing gear that the ship has stops nobody, whatever state either is in. The game stores the state in a byte whose bit
/// 0x40 says that a silhouette follows, always sets that bit (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:25077-25079) and reads the
/// state back with it (`hasWhat & 0x7f`, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:25095). So no door or gear is ever in the state that
/// the barrier names (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:617-641). The game's own code gave the same answers when it was run
/// (a recorder of the game code (not in this repository)). If the game ever reads it with `& 0x3f`, the rule becomes `assoc_gate_open` with the barrier's tie, as for a void.
///
/// This is about moves alone. A tied barrier still catches a fall (AuScBarrier::BlockSegment, :25750), still stops a look (:25635) and its shape
/// still counts as ship (:25666), in every state.
pub fn barrier_gate_open(d: &Arc<Design>, barrier: &Arc<Part>) -> bool {
    !barrier_tied_part(d, barrier).is_some_and(|p| !is_omitted(&p) && matches!(p.ty, DOOR | LANDING_GEAR))
}

/// The part a barrier is tied to (settings assoc_part), or null: all barrierGateOpen reads besides the barrier.
pub fn barrier_tied_part(d: &Arc<Design>, barrier: &Arc<Part>) -> Option<Arc<Part>> {
    let (part, _) = barrier_tie(barrier);
    (part.0 != 0).then(|| d.parts.held(part)).flatten().cloned()
}

/// A barrier's tie (assoc_part, assoc_state), kept with the part: movement asks for it at every step of every move.
fn barrier_tie(barrier: &Part) -> (PartId, StateId) {
    *barrier.memo.get_or_init(Box::default).tie.get_or_init(|| tie_of(barrier))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::new_part::{add_part_of_type, NewPartOptions, PartGeometry};
    use crate::format::build::box_faces;
    use crate::model::settings::SettingValue;
    use crate::model::testing::{design, state_part};

    /// A barrier tied to a door stops nobody, in the state it names too; one tied to nothing, or to a part that isn't there, does.
    #[test]
    fn a_barrier_tied_to_a_door_is_open() {
        let door = Arc::new(state_part(DOOR, 0x11, 10, &[0, 10], &[]));
        let stops = |to: Option<u16>| {
            let tie = to.map(|id| [("assoc_part".to_owned(), SettingValue::Num(f64::from(id))), ("assoc_state".to_owned(), SettingValue::Num(10.0))].into_iter().collect());
            let faces = PartGeometry::Faces { faces: box_faces(&[0.0; 3], &[4.0; 3]) };
            let (d, _) = add_part_of_type(&design(vec![door.clone()]), &crate::given::TypeOrName::Type(f64::from(BARRIER)), &faces, tie.as_ref(), &NewPartOptions::default()).unwrap_or_else(|e| panic!("{}", e.message));
            let barrier = d.parts.iter().find(|p| p.ty == BARRIER).unwrap().clone();
            barrier_gate_open(&d, &barrier)
        };
        assert_eq!([stops(Some(9)), stops(Some(77)), stops(None)], [false, true, true]);
    }
}
