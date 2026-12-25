// SPDX-License-Identifier: MIT
//! The parts that lie over others (job 3): what a mark, a line or a copy of the hull never takes for the hull.

use crate::build::belongs::belongings;
use crate::companion::{Companion, OverlayMode};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::DECAL;
use crate::format::parts::PartId;
use crate::planned::Makers;
use crate::rev::Rev;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError, Weak};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Panel lines, marks and decals: every Decal part and every part marked to follow, wherever it lies, and the Mesh parts that
/// build/belongs.rs takes for panel lines. A Mesh part marked never to follow is none, a Decal part so marked still is one.
pub fn overlay_parts(d: &Arc<Design>, c: &Arc<Companion>) -> Result<BTreeSet<PartId>, SohError> {
    Ok((*overlays_kept(d, c)?).clone())
}

/// The last answer, by the design's number and the companion itself.
type Last = (Rev, Weak<Companion>, Arc<BTreeSet<PartId>>);
static LAST: Mutex<Option<Last>> = Mutex::new(None);

/// The same, kept: a pointer that moves over the hull asks for it at each step.
pub(crate) fn overlays_kept(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Arc<BTreeSet<PartId>>, SohError> {
    let held = || LAST.lock().unwrap_or_else(PoisonError::into_inner);
    // A Weak holds the companion's address, so no other can take it.
    if let Some((_, _, set)) = held().as_ref().filter(|(rev, of, _)| *rev == d.rev && of.as_ptr() == Arc::as_ptr(c)) {
        return Ok(set.clone());
    }
    let mut out: BTreeSet<PartId> = d.parts.iter().filter(|p| p.ty == DECAL).map(|p| p.id).collect();
    let marks = c.surface.as_ref().and_then(|s| s.overlays.as_ref());
    out.extend(marks.iter().flat_map(|m| m.iter()).filter(|(_, mode)| **mode == OverlayMode::Follow).map(|(id, _)| *id));
    let b = belongings(d, c)?;
    out.extend(b.of.iter().flat_map(|x| &x.lines));
    out.extend(b.shared.iter().map(|x| x.part));
    let out = Arc::new(out);
    *held() = Some((d.rev, Arc::downgrade(c), out.clone()));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;
    use crate::format::part_types::{HULL, MESH};
    use crate::format::parts::{Part, PartBody};
    use crate::mesh::MeshBuilder;
    use crate::model::testing::{design, plain};
    use crate::vec3::Vec3;

    fn boxed(id: u16, ty: u8, lo: Vec3, hi: Vec3) -> Arc<Part> {
        Arc::new(plain(id, ty, 0, PartBody::List { mesh: box_faces(&lo, &hi), suffix: Arc::default() }))
    }

    #[test]
    fn a_decal_and_a_sheet_that_hugs_the_hull_lie_over_it_and_a_block_does_not() {
        // One face that looks the hull's way: a closed plate has points under it that lie on nothing, so it needs its mark.
        let whole = box_faces(&[2.0, 2.0, 10.02], &[4.0, 4.0, 10.05]);
        let mut sheet = MeshBuilder::new(2, 1);
        let top = (0..whole.faces()).find(|f| whole.corners(*f).all(|k| whole.shape.pos.view().at(k)[2] == 10.05)).unwrap();
        sheet.copy_face(&whole, top);
        let d = design(vec![
            boxed(1, HULL, [0.0; 3], [10.0; 3]),
            boxed(2, DECAL, [50.0; 3], [51.0; 3]),
            Arc::new(plain(3, MESH, 0, PartBody::List { mesh: sheet.finish(None), suffix: Arc::default() })),
            boxed(4, MESH, [5.0, 5.0, 10.0], [7.0, 7.0, 12.0]),
        ]);
        assert_eq!(overlay_parts(&d, &Arc::default()).unwrap().into_iter().map(|p| p.0).collect::<Vec<_>>(), [2, 3]);
    }
}
