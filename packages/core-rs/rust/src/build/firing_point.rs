// SPDX-License-Identifier: MIT
//! Where a bay fires from: the place in the ship that a fire control station or console keeps (m_EmitLoc). A new one fires from its own middle; `setFiringPoint` puts the point anywhere,
//! for instance on the tip of a crystal in front of the bay, or back at the station.
//!
//! A point that was picked stays where it is when the station moves, and goes with the part it was picked on. The game has no place for that part, so the companion names it
//! (`Companion::firing_points`); when it is deleted the point stays, and is said to have lost its part. A point within a hair of the station's middle is the station's own and goes
//! with it, as it always did. In a ship from before, one that lies elsewhere was picked in open space.

use crate::companion::Companion;
use crate::format::binary::Bytes;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{station_layout, Part, PartBody, PartId};
use crate::geometry::rays::face_list_extents;
use crate::model::args::{field, FromValue};
use crate::model::body_common::{body_version, describe_part, kept_bytes};
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::hull_motion::HullMotion;
use crate::model::mat4::{apply_point, multiply, Mat4};
use crate::model::transform::{point_of, put_point};
use crate::planned::Makers;
use crate::vec3::{distance, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("setFiringPoint", |a, _| Ok(Arc::new(SetFiringPoint { station: a.id(0)?, to: a.typed(1, "setFiringPoint: to")? })));
}

/// Where a bay fires from, as its card has it.
#[derive(Clone, PartialEq, Debug)]
pub struct FiringPoint {
    /// In the ship.
    pub at: Vec3,
    /// It is the station's own middle.
    pub at_station: bool,
    /// The part it was picked on, and goes with.
    pub part: Option<PartId>,
    /// That part was deleted.
    pub lost: bool,
}

/// What `setFiringPoint` takes: `'station'`, or `{ at, part? }`.
#[derive(Clone, PartialEq, Debug)]
pub enum FireFrom {
    Station,
    Picked { at: Vec3, part: Option<PartId> },
}

impl FromValue for FireFrom {
    fn from_value(v: &Value, place: &str) -> Result<FireFrom, SohError> {
        if matches!(v, Value::Str(s) if s == "station") {
            return Ok(FireFrom::Station);
        }
        let Value::Obj(m) = v else { return Err(crate::api::plain::must_be(place, "'station' or { at, part? }")) };
        crate::interior::given::only_fields(m, &["at", "part"], place)?;
        let part = match field(m, "part") {
            None | Some(Value::Undef | Value::Null) => None,
            Some(v) => Some(PartId::from_value(v, &format!("{place}.part"))?),
        };
        Ok(FireFrom::Picked { at: crate::interior::given::needed(m, "at", place)?, part })
    }
}

/// As near the station's middle as this, ft, a point is the station's own.
const AT_STATION_FT: f64 = 0.01;

/// What a fire control station or console keeps: where it fires from (m_EmitLoc, set by the game's designer from a point its user picks: DdScStationFireControl::MakeIt, OpenShoresMain
/// src/lib/designer/commands/spacecraft/systems/ddscstationfirecontrol.cpp:289-305), and its own middle.
struct Gun<'a> {
    at: Vec3,
    middle: Vec3,
    /// Where `at` is in the suffix, as an offset.
    offset: usize,
    suffix: &'a Bytes,
}

impl Gun<'_> {
    fn at_station(&self) -> bool {
        distance(&self.at, &self.middle) <= AT_STATION_FT
    }
}

/// None for a part that fires nothing.
fn gun_of(p: &Part) -> Option<Gun<'_>> {
    let (PartBody::List { mesh, suffix } | PartBody::Quad { mesh, suffix }) = &p.body else { return None };
    let offset = station_layout(p.ty, body_version(p), suffix)?.emit?;
    if offset.checked_add(24).is_none_or(|end| end > suffix.len()) {
        return None;
    }
    let b = face_list_extents(mesh)?;
    let middle = std::array::from_fn(|k| (b.min[k] + b.max[k]) / 2.0);
    Some(Gun { at: point_of(suffix, offset), middle, offset, suffix })
}

/// The station with its point at `to`, or None when it is there already.
fn aimed(p: &Part, gun: &Gun<'_>, to: &Vec3) -> Option<Part> {
    let mut bytes = gun.suffix.to_vec();
    put_point(&mut bytes, gun.offset, to);
    if bytes[..] == gun.suffix[..] {
        return None;
    }
    let suffix = kept_bytes(gun.suffix, bytes);
    Some(match &p.body {
        PartBody::List { mesh, .. } => p.with_body(PartBody::List { mesh: mesh.clone(), suffix }),
        PartBody::Quad { mesh, .. } => p.with_body(PartBody::Quad { mesh: mesh.clone(), suffix }),
        _ => return None,
    })
}

fn no_part(id: PartId) -> SohError {
    SohError::new(format!("there is no part {id} in this design"))
}

fn no_point(p: &Part) -> SohError {
    SohError::new(format!("{} has no firing point: only a fire control station or console has one", describe_part(p)))
}

/// Moves the firing point of a fire control station or console.
#[derive(Clone)]
pub struct SetFiringPoint {
    pub station: PartId,
    pub to: FireFrom,
}

impl Op for SetFiringPoint {
    fn label(&self) -> String {
        "Move Firing Point".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, id) = (before.design(), self.station);
        let (i, p) = d.parts.iter().enumerate().find(|(_, p)| p.id == id).ok_or_else(|| no_part(id))?;
        let gun = gun_of(p).ok_or_else(|| no_point(p))?;
        let (to, on) = match &self.to {
            FireFrom::Station => (gun.middle, None),
            FireFrom::Picked { at, part } => {
                if !at.iter().all(|x| x.is_finite()) {
                    return Err(SohError::new("setFiringPoint: at must be a place, (x, y, z) in feet"));
                }
                if let Some(on) = part.filter(|on| d.parts.held(*on).is_none()) {
                    return Err(no_part(on));
                }
                if distance(at, &gun.middle) <= AT_STATION_FT { (gun.middle, None) } else { (*at, *part) }
            }
        };
        let (design, told) = match aimed(p, &gun, &to) {
            Some(next) => (d.with_parts(d.parts.with_replaced(&[(i as u32, Arc::new(next))])), ChangeEvent::parts(vec![], vec![], vec![id])),
            None => (d.clone(), ChangeEvent::nothing()),
        };
        Ok(Made::new(design, told).recording(move |c, _| {
            let mut points = (*c.firing_points).clone();
            match on {
                Some(on) => points.insert(id, Some(on)),
                None => points.remove(&id),
            };
            if points == *c.firing_points {
                return Ok(c);
            }
            let mut next = (*c).clone();
            next.firing_points = Arc::new(points);
            Ok(Arc::new(next))
        }))
    }
}

/// Puts picked points back where they belong after an edit that moved parts by the game's rule, which takes a station's point along with the station: the point stays where it
/// was, or goes with the part it was picked on. A point at the station's middle is left to go with it, and so is every point when the edit moved the whole ship.
///
/// `before` is the state before the edit, `design` what the edit made of it, `motions` how it moved parts.
#[allow(dead_code)]
pub fn follow_moves(before: &State, design: &mut Arc<Design>, told: &mut ChangeEvent, motions: &[HullMotion]) -> Result<(), SohError> {
    let was = before.design();
    if Arc::ptr_eq(was, design) {
        return Ok(());
    }
    // A part may have been moved more than once, one move after the other.
    let moved = |id: PartId| motions.iter().filter_map(|x| if let HullMotion::Rigid { part, m } = x { (*part == id).then_some(*m) } else { None }).reduce(|a: Mat4, b| multiply(&b, &a));
    let mut next = vec![];
    let mut ids = vec![];
    let mut whole = None;
    for (i, p) in design.parts.iter().enumerate() {
        let Some(gun) = gun_of(p) else { continue };
        let Some(old) = was.parts.held(p.id).filter(|old| old.ty == p.ty) else { continue };
        let Some(old_gun) = gun_of(old).filter(|g| !g.at_station()) else { continue };
        if *whole.get_or_insert_with(|| was.parts.iter().all(|q| moved(q.id).is_some())) {
            return Ok(());
        }
        let on = before.companion().firing_points.get(&p.id).copied().flatten();
        let to = match on.and_then(moved) {
            Some(m) => apply_point(&m, &old_gun.at),
            // The station's own shape moved, and the point goes back. One whose shape is the same was aimed by the edit.
            None if !old.meshes().zip(p.meshes()).all(|(a, b)| Arc::ptr_eq(a, b)) => old_gun.at,
            None => continue,
        };
        if let Some(q) = aimed(p, &gun, &to) {
            next.push((i as u32, Arc::new(q)));
            ids.push(p.id);
        }
    }
    if next.is_empty() {
        return Ok(());
    }
    *design = design.with_parts(design.parts.with_replaced(&next));
    if let Some(all) = &mut told.ids {
        ids.retain(|id| !all.added.contains(id) && !all.changed.contains(id));
        all.changed.extend(ids);
    }
    Ok(())
}

/// Where station or console `station` fires from; refused for a part that fires nothing.
pub fn firing_point(d: &Design, c: &Companion, station: PartId) -> Result<FiringPoint, SohError> {
    let p = d.parts.held(station).ok_or_else(|| no_part(station))?;
    let gun = gun_of(p).ok_or_else(|| no_point(p))?;
    let at_station = gun.at_station();
    // The record of a point that is back at the station says nothing.
    let entry = c.firing_points.get(&station).filter(|_| !at_station);
    let part = entry.copied().flatten().filter(|on| d.parts.held(*on).is_some());
    Ok(FiringPoint { at: gun.at, at_station, part, lost: entry.is_some() && part.is_none() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::new_part::{add_part_of_type, NewPartOptions, PartGeometry};
    use crate::given::TypeOrName;
    use crate::format::build::box_faces;
    use crate::model::change::Who;
    use crate::model::document::DesignDocument;
    use crate::model::edit::{Budget, Command, Edit};
    use crate::model::op_table::Side;
    use crate::model::mat4::{scaling, translation};
    use crate::model::testing::design;
    use crate::js::json::Map;

    const MIDDLE: Vec3 = [10.0, 20.0, 5.0];
    const TIP: Vec3 = [30.0, 40.0, 8.0];

    fn add(d: &Arc<Design>, ty: &str, geometry: PartGeometry) -> (Arc<Design>, PartId) {
        let (d, told) = add_part_of_type(d, &TypeOrName::Name(ty.into()), &geometry, None, &NewPartOptions::default()).unwrap();
        (d, told.ids.unwrap().added[0])
    }

    /// A ship with a station of this type and a block out in front of it, open in a document.
    fn ship(ty: &str) -> (DesignDocument, PartId, PartId) {
        let (d, station) = add(&design(vec![]), ty, PartGeometry::AtFacing { at: MIDDLE, facing: [0.0, -1.0, 0.0], size: None, up: None });
        let (d, block) = add(&d, "Hull", PartGeometry::Faces { faces: box_faces(&[28.0, 40.0, 6.0], &[32.0, 44.0, 10.0]) });
        (DesignDocument::new(d, None).unwrap(), station, block)
    }

    fn apply(doc: &mut DesignDocument, edit: Edit) {
        doc.apply(&Command::one(edit), Who::USER, &mut Cx::default()).unwrap();
    }

    fn call(doc: &mut DesignDocument, op: &str, args: Vec<Value>) {
        let mut edit = Map::new();
        edit.insert("op".to_owned(), Value::Str(op.to_owned()));
        edit.insert("args".to_owned(), Value::List(args));
        apply(doc, Edit::read(Value::Obj(edit), Side::Design, &mut Budget::default()).unwrap());
    }

    fn nums(n: &[f64]) -> Value {
        Value::List(n.iter().map(|x| Value::Num(*x)).collect())
    }

    fn shift(doc: &mut DesignDocument, ids: &[PartId], by: Vec3) {
        let ids: Vec<f64> = ids.iter().map(|id| f64::from(id.0)).collect();
        call(doc, "transformParts", vec![nums(&ids), nums(&translation(&by))]);
    }

    fn pick(doc: &mut DesignDocument, station: PartId, at: Vec3, part: Option<PartId>) {
        apply(doc, Edit::internal(Arc::new(SetFiringPoint { station, to: FireFrom::Picked { at, part } })));
    }

    fn read(doc: &DesignDocument, station: PartId) -> FiringPoint {
        firing_point(doc.design(), doc.companion(), station).unwrap()
    }

    fn near(a: Vec3, b: Vec3) {
        assert!(distance(&a, &b) < 1e-6, "{a:?} {b:?}");
    }

    #[test]
    fn at_the_station_as_today() {
        for ty in ["StationFireControl", "ConsoleFireControl"] {
            let (mut doc, station, block) = ship(ty);
            let now = read(&doc, station);
            assert!(now.at_station && now.part.is_none() && !now.lost);
            near(now.at, MIDDLE);
            shift(&mut doc, &[station], [1.0, 2.0, 3.0]);
            near(read(&doc, station).at, [11.0, 22.0, 8.0]);
            // A point within a hair of the middle is the station's own, and Station brings a picked one back.
            pick(&mut doc, station, [11.0, 22.005, 8.0], Some(block));
            assert!(read(&doc, station).at_station && doc.companion().firing_points.is_empty());
            pick(&mut doc, station, TIP, Some(block));
            apply(&mut doc, Edit::internal(Arc::new(SetFiringPoint { station, to: FireFrom::Station })));
            assert!(read(&doc, station).at_station && doc.companion().firing_points.is_empty());
            let e = firing_point(doc.design(), doc.companion(), block).unwrap_err();
            assert!(e.message.contains("has no firing point"), "{}", e.message);
        }
    }

    #[test]
    fn picked_and_the_station_moved() {
        let (mut doc, station, block) = ship("StationFireControl");
        pick(&mut doc, station, TIP, Some(block));
        shift(&mut doc, &[station], [1.0, 2.0, 3.0]);
        assert_eq!(read(&doc, station), FiringPoint { at: TIP, at_station: false, part: Some(block), lost: false });
        // The whole ship moved takes it along.
        shift(&mut doc, &[station, block], [0.0, 0.0, 4.0]);
        near(read(&doc, station).at, [30.0, 40.0, 12.0]);
        call(&mut doc, "transformDesign", vec![nums(&scaling(&[2.0; 3]))]);
        near(read(&doc, station).at, [60.0, 80.0, 24.0]);
    }

    #[test]
    fn goes_with_its_part() {
        let (mut doc, station, block) = ship("ConsoleFireControl");
        pick(&mut doc, station, TIP, Some(block));
        shift(&mut doc, &[block], [1.0, 2.0, 3.0]);
        near(read(&doc, station).at, [31.0, 42.0, 11.0]);
        doc.undo();
        near(read(&doc, station).at, TIP);
    }

    #[test]
    fn a_mirrored_station_gets_the_mirrored_point() {
        let (mut doc, station, block) = ship("StationFireControl");
        pick(&mut doc, station, TIP, Some(block));
        let had: Vec<PartId> = doc.design().parts.iter().map(|p| p.id).collect();
        call(&mut doc, "duplicatePart", vec![Value::Num(f64::from(station.0)), nums(&scaling(&[-1.0, 1.0, 1.0]))]);
        let copy = doc.design().parts.iter().map(|p| p.id).find(|id| !had.contains(id)).unwrap();
        near(read(&doc, copy).at, [-TIP[0], TIP[1], TIP[2]]);
        assert_eq!(read(&doc, copy).part, None);
        near(read(&doc, station).at, TIP);
    }

    #[test]
    fn its_part_deleted() {
        let (mut doc, station, block) = ship("StationFireControl");
        pick(&mut doc, station, TIP, Some(block));
        call(&mut doc, "deletePart", vec![Value::Num(f64::from(block.0))]);
        assert_eq!(read(&doc, station), FiringPoint { at: TIP, at_station: false, part: None, lost: true });
    }

    #[test]
    fn from_a_ship_before() {
        let (mut doc, station, block) = ship("StationFireControl");
        // Off its station with nothing kept of it, as the game's designer leaves one.
        pick(&mut doc, station, TIP, None);
        assert!(doc.companion().firing_points.is_empty());
        assert_eq!(read(&doc, station), FiringPoint { at: TIP, at_station: false, part: None, lost: false });
        shift(&mut doc, &[station], [1.0, 2.0, 3.0]);
        near(read(&doc, station).at, TIP);
        shift(&mut doc, &[block], [1.0, 2.0, 3.0]);
        near(read(&doc, station).at, TIP);
    }

    #[test]
    fn an_old_ship_keeps_its_bytes() {
        let (mut doc, station, block) = ship("StationFireControl");
        pick(&mut doc, station, TIP, None);
        let was = doc.design().parts.held(station).unwrap().clone();
        read(&doc, station);
        shift(&mut doc, &[block], [1.0, 2.0, 3.0]);
        assert!(Arc::ptr_eq(&was, doc.design().parts.held(station).unwrap()));
        assert!(doc.companion().firing_points.is_empty());
    }
}
