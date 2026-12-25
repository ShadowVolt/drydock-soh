// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Readers for the part body fields the geometry and the checks both need (model/bodies.ts): a door's stop name, a lift's
//! stops and gravity, a path's segment. Each answers for the bytes as they are and never refuses a body it can't decode:
//! it gives the "nothing there" value instead. The design's parts by id are the part list's own (`PartList::held`), and
//! `is_omitted` is beside the index that asks it of every part.

use crate::format::binary::{QStr, Reader};
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, FENCE, LIFT, PATH_LADDER, PATH_WALK};
use crate::format::parts::{Part, PartBody};
use crate::mesh::Mesh;
use crate::model::body_common::body_version;
use crate::model::index::is_omitted;
use crate::model::mat4::{identity, Mat4};
use crate::model::state_parts::{decode_door, decode_lift, is_decor_access, LiftBody, LIFT_CAR, LIFT_ROOM_VOID};
use crate::model::transform::transform_faces;
use crate::vec3::Vec3;
use std::sync::Arc;

/// Whether Parts::Finalize keeps the part (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7076-7094): every
/// part's Finalize returns false when it is omitted (the jigs and sketches always), so Finalize deletes it;
/// AuScLift::Finalize also drops a lift with no room void state (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:13579-13588). What survives is what a tied void looks up when it checks its part's
/// state (AuScVoid::IsInsideVoid, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:23551-23568) and what the
/// report counts.
pub fn kept_at_finalize(p: &Part) -> bool {
    let has_void = || matches!(&p.body, PartBody::State(s) if s.meshes.iter().any(|m| m.state == LIFT_ROOM_VOID));
    !is_omitted(p) && (p.ty != LIFT || has_void())
}

/// A door's m_StopName and DOOR_ACCESS, as the game holds them after reading: before part version 0x0E a hull-door flag and
/// a stop name imply the access. Empty and 0 when it isn't a door or doesn't decode.
pub fn door_fields(p: &Part) -> (&[u16], u8) {
    if p.ty != DOOR {
        return (&[], 0);
    }
    decode_door(p).map_or((&[], 0), |b| (&b.stop[..], b.access))
}

/// A door's StopName(): empty when it has none, and always for a decor door, whatever it stores (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.h:4714-4719). The lift checks and AuScLift::Finalize match stops by this, so a decor door
/// is never a lift stop's door. `door_fields` keeps the stored name, which PartName shows.
pub fn door_stop_name(p: &Part) -> &[u16] {
    let (stop, access) = door_fields(p);
    if is_decor_access(access) { &[] } else { stop }
}

/// A door with access Decor or Decor Automatic (AuScDoor::IsDecorDoor).
pub fn is_decor_door(p: &Part) -> bool {
    p.ty == DOOR && is_decor_access(door_fields(p).1)
}

/// A lift's fields, or None when it isn't a lift or its body doesn't decode.
pub fn lift_body(p: &Part) -> Option<&LiftBody> {
    (p.ty == LIFT).then(|| decode_lift(p).ok()).flatten()
}

/// A lift's stop names in file order.
pub fn lift_stop_names(p: &Part) -> impl Iterator<Item = &QStr> {
    lift_body(p).into_iter().flat_map(|b| b.stops.iter().map(|s| &s.name))
}

/// Where the design has a lift's car: at the stop it stores, for every mesh of it (AuScLift::StopMatrixDesign, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.h:5280-5293). The identity for a stop that isn't in its list, and for any other part.
pub fn design_stop(p: &Part) -> Mat4 {
    let at = lift_body(p).and_then(|b| b.stops.iter().rev().find(|s| s.name == b.current_stop));
    // Stored column by column.
    at.map_or_else(identity, |s| std::array::from_fn(|i| s.matrix[i % 4 * 4 + i / 4]))
}

/// `mesh`, one of `p`'s own, where the ship has it: a lift's at the stop the design stores, since the file keeps a lift's faces in the
/// stops' own frame; any other part's as it is. The game's designer draws, picks and measures a lift so (AuScLift::RenderTriangles,
/// FaceDistance and Faces, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:13171-13191, 13263-13277), and a ship sets the car
/// at the stop it stands at, the stored one first (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:3514-3527).
/// The faces keep their numbers. A stop no mesh can be moved by leaves it as stored.
pub fn in_ship(p: &Part, mesh: &Arc<Mesh>) -> Arc<Mesh> {
    if p.ty != LIFT {
        return mesh.clone();
    }
    let at = design_stop(p);
    let moved = || if at == identity() { mesh.clone() } else { transform_faces(mesh, &at).unwrap_or_else(|_| mesh.clone()) };
    let car = matches!(&p.body, PartBody::State(s) if s.meshes.iter().any(|m| m.state == LIFT_CAR && Arc::ptr_eq(&m.mesh, mesh)));
    if car { p.memo.get_or_init(Box::default).lift_car.get_or_init(moved).clone() } else { moved() }
}

/// A walk or ladder path's AuScPathSeg, or a fence's AuSegment.
#[derive(Clone, PartialEq, Debug)]
pub struct PathSegment {
    /// The has-what byte (0 before version 0x09 and for fences).
    pub has: u8,
    pub ends: [Vec3; 2],
    /// The two stop names (has-what 0x04 and 0x08), each None when absent; None when they don't decode.
    pub stops: Option<[Option<QStr>; 2]>,
}

/// A walk or ladder path's segment (AuScPath::operator<<): at part version 0x09 and later the has-what byte, the optional
/// cost (0x01) and lift id (0x02), the two ends and the optional stop names (0x04, 0x08); before that the two ends alone. A
/// fence has its AuSegment's two ends. None for any other part or a body that doesn't decode.
pub fn path_segment(p: &Part) -> Option<&PathSegment> {
    p.memo.get_or_init(Box::default).path.get_or_init(|| read_segment(p).ok().flatten()).as_ref()
}

fn read_segment(p: &Part) -> Result<Option<PathSegment>, SohError> {
    let walk = matches!(p.ty, PATH_WALK | PATH_LADDER);
    let PartBody::Path(b) = &p.body else { return Ok(None) };
    if !walk && p.ty != FENCE {
        return Ok(None);
    }
    let mut r = Reader::new(b);
    let mut has = 0;
    if walk && body_version(p) >= 0x09 {
        has = r.u8()?;
        r.skip(2 * (has & 0x03).count_ones() as usize)?;
    }
    let ends = [r.point()?, r.point()?];
    let mut stop = |bit: u8| if has & bit != 0 { r.qstring() } else { Ok(None) };
    let stops = match (stop(0x04), stop(0x08)) {
        (Ok(a), Ok(b)) => Some([a, b]),
        _ => None,
    };
    Ok(Some(PathSegment { has, ends, stops }))
}

/// A walk path's, ladder path's or fence's two ends.
pub fn path_ends(p: &Part) -> Option<&[Vec3; 2]> {
    path_segment(p).map(|s| &s.ends)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::parts::StateId;
    use crate::model::state_parts::{encode_lift, LiftBody, LiftStop};
    use crate::model::testing::{mesh_of, state_boxes, state_part};

    /// The file keeps a lift's faces in the stops' own frame; the ship has them at the stop the design stores.
    #[test]
    fn a_lift_is_at_its_stored_stop() {
        let name = |s: &str| -> QStr { s.encode_utf16().collect() };
        // Stored column by column: the move is the last four but one.
        let stop = |s: &str, z: f64| LiftStop { name: name(s), matrix: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 30.0, 0.0, z, 1.0] };
        let body = |at: &str| LiftBody { current_stop: name(at), stops: vec![stop("Low", 0.0), stop("High", 24.0)], gravity: 1, up: [0.0, 0.0, 1.0], extra: Default::default() };
        let car = |at: &str| {
            let p = encode_lift(&state_part(LIFT, 0x11, 0, &[0], &[]), StateId(0), state_boxes(&[0]), &body(at)).unwrap_or_else(|e| panic!("{}", e.message));
            let (was, is) = (mesh_of(&p), in_ship(&p, mesh_of(&p)));
            let (a, b) = (was.shape.pos.view().tri(0)[0], is.shape.pos.view().tri(0)[0]);
            [0, 1, 2].map(|k| b[k] - a[k])
        };
        assert_eq!([car("Low"), car("High"), car("None of them")], [[30.0, 0.0, 0.0], [30.0, 0.0, 24.0], [0.0; 3]]);
    }
}
