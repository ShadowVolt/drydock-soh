// SPDX-License-Identifier: MIT
//! A transporter station's or console's pad locations (model/pads.ts): AuScStationTransporter / AuScConsoleTransporter
//! m_PadLocs, a count byte and that many points after the module (and the facing, when stored), before the effect byte
//! (m_PadLocs, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:7166; the station's stream, OpenShoresMain@5972fc2
//! src/lib/data/designs/auscparts.cpp:16731-16754; the offsets are station_layout's, format/parts.rs). A transporter with no
//! module in SYS_Transporter or no pads is no transporter to the game (OpenShoresMain@5972fc2
//! src/lib/data/designs/auscdesign.cpp:2084-2094).

use crate::format::errors::SohError;
use crate::format::parts::{station_layout, station_role, Part, PartBody, Role, StationLayout};
use crate::mesh::Mesh;
use crate::model::body_common::body_version;
use crate::model::transform::point_of;
use crate::planned::Makers;
use crate::vec3::Vec3;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

const POINT: usize = 24;

/// A transporter's quad, its fields and where they are.
fn layout(p: &Part) -> Option<(&Arc<Mesh>, &[u8], StationLayout)> {
    let PartBody::Quad { mesh, suffix } = &p.body else { return None };
    if station_role(p.ty) != Some(Role::Transporter) {
        return None;
    }
    Some((mesh, suffix, station_layout(p.ty, body_version(p), suffix)?))
}

/// The pads of a transporter station or console, in order; [] for any other part or when it has none.
pub fn read_pads(p: &Arc<Part>) -> Vec<Vec3> {
    let Some((_, b, s)) = layout(p) else { return vec![] };
    s.pads.iter().filter(|o| **o + POINT <= b.len()).map(|o| point_of(b, *o)).collect()
}

/// The part with these pads in place of its own (at most 255); everything else in its suffix is kept.
pub fn set_pads(p: &Arc<Part>, pads: &[Vec3]) -> Result<Arc<Part>, SohError> {
    let no = |why: String| Err(SohError::new(format!("part {}: {why}", p.id)));
    let Some((mesh, b, s)) = layout(p) else { return no("only a transporter station or console has pads".to_owned()) };
    let Ok(count) = u8::try_from(pads.len()) else { return no(format!("at most 255 pads (the count is one byte), not {}", pads.len())) };
    if !pads.iter().flatten().all(|x| x.is_finite()) {
        return no("each pad is an [x, y, z] of numbers".to_owned());
    }
    // A suffix cut short before the count is filled up with zeros.
    let at = s.extras;
    let old = b.get(at).map_or(0, |n| 1 + POINT * *n as usize);
    let mut out = b[..at.min(b.len())].to_vec();
    out.resize(at, 0);
    out.push(count);
    out.extend(pads.iter().flatten().flat_map(|x| x.to_be_bytes()));
    out.extend_from_slice(b.get(at + old..).unwrap_or(&[]));
    Ok(Arc::new(p.with_body(PartBody::Quad { mesh: mesh.clone(), suffix: out.into() })))
}
