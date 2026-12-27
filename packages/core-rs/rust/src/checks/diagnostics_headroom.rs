// SPDX-License-Identifier: MIT
//! Doorways so low that a person walking through sees past their head. The camera draws nothing nearer than its near plane, which stands up at the face and reaches 0.87 ft over level eyes
//! (preview/camera.rs), so where the head of a doorway hangs lower than that, it is cut open for as long as one is under it. Met on a ship built here: a door whose head was 0.77 ft over the eyes.
//!
//! It asks for the game's default human alone, in the environment suit: a check's answer can't depend on a character file on one PC. Preview shows what one's own character sees.
//! Doorways without a door aren't asked about, as nothing in a design says where they are.
//!
//! Quick on any ship: what is drawn round the doors goes into one tree of boxes, and each door asks for the few faces over it. The answer is kept until a part of a kind it reads changes.

use crate::checks::diagnostics_collision::{live_of, once_each, told};
use crate::checks::diagnostics_door_motion::{at, bounds_of, faces_in, inches};
use crate::checks::kept::{changed, Kept, WHOLE};
use crate::checks::problem::{Problem, Severity};
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::{DOOR, HULL, MESH, ROOM, WINDOW};
use crate::format::parts::{Part, PartBody, PartId, StateId};
use crate::geometry::leaf_frame::{leaf_frame, LeafFrame};
use crate::geometry::movement::height_above_floor;
use crate::geometry::rasterise::{part_faces, state_mesh};
use crate::geometry::rays::{face_intersect_ray, face_list_extents, face_normal};
use crate::geometry::state::landed_state;
use crate::js::jsmath::{hypot2, tan};
use crate::mesh::Mesh;
use crate::model::index::{Box3, BoxTree, Kind};
use crate::model::state_parts::{decode_door, is_decor_access, DOOR_CLOSED, DOOR_OPEN};
use crate::planned::Makers;
use crate::vec3::Vec3;
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub const LOW_DOORWAY: &str = "doorway-low";

/// The near plane's distance from the camera on foot (`preview::camera::Camera::near`), ft, and half the angle the picture has from top to bottom.
const NEAR_FT: f64 = 1.5;
const HALF_VIEW: f64 = 30.0 * PI / 180.0;
/// Over the floor, the head of a doorway is looked for from here up.
const FROM_FT: f64 = 3.0;
/// A door that begins higher over the floor than this is no doorway to walk through.
const STEP_FT: f64 = 2.0;
/// The head is measured this far to either side of the middle, and under the leaf, just beside it and at the edge of its frame: over a leaf that slides up there is a slot.
const ASIDE_FT: [f64; 3] = [0.0, 0.5, -0.5];
const BESIDE_LEAF_FT: [f64; 2] = [0.1, 0.4];
/// A leaf this thick is one read a quarter round.
const LEAF_FT: f64 = 1.0;

/// The kinds the note doesn't read: it reads doors, what is drawn round them, and the floor.
const NOT_READ: [Kind; 6] = [Kind::Path, Kind::Station, Kind::Crew, Kind::Turret, Kind::Light, Kind::Other];

/// Eye height (ft) of the game's default human walking in an environment suit (`preview::figure::measures`, pinned by a
/// test in `preview/figure.rs` so it cannot drift).
pub const DEFAULT_WALKER_EYES_FT: f64 = f64::from_bits(0x4016_6fcf_1cff_4482);

/// How high over the floor the default human's eyes are as they walk, and what they see reaches, ft.
fn walker() -> &'static (f64, f64) {
    static WALKER: std::sync::OnceLock<(f64, f64)> = std::sync::OnceLock::new();
    WALKER.get_or_init(|| {
        let eyes = DEFAULT_WALKER_EYES_FT;
        (eyes, eyes + NEAR_FT * tan(HALF_VIEW))
    })
}

/// A part's faces that hang over a doorway: the part, and its lowest place there.
struct Head {
    part: PartId,
    at: Vec3,
}

/// The parts that are drawn round the doors.
struct Walls<'d> {
    all: Vec<(PartId, &'d Arc<Mesh>)>,
    tree: BoxTree,
}

impl<'d> Walls<'d> {
    fn new(d: &'d Design) -> Walls<'d> {
        let (mut all, mut boxes) = (vec![], vec![]);
        for p in live_of(d, &[HULL, ROOM, MESH, WINDOW]) {
            let Some(mesh) = part_faces(p) else { continue };
            if let Some(b) = face_list_extents(mesh).filter(|b| b.min[0] <= b.max[0]) {
                boxes.push((Box3::around(&b), all.len() as u32));
                all.push((p.id, mesh));
            }
        }
        Walls { all, tree: BoxTree::new(boxes) }
    }

    /// The first face straight over `from`, up to `top`, that is drawn from below. `own`: the door's own open leaf.
    fn over(&self, from: &Vec3, top: f64, own: Option<(PartId, &'d Arc<Mesh>)>) -> Option<Head> {
        let way = bounds_of([from, &[from[0], from[1], top]]);
        let mut found = vec![];
        self.tree.meeting(&Box3::around(&way), &mut found);
        let mut best: Option<Head> = None;
        for (part, mesh) in found.into_iter().map(|i| self.all[i as usize]).chain(own) {
            let mut near = vec![];
            faces_in(mesh, &way, &mut near);
            for f in near.iter().filter(|f| face_normal((f.mesh, f.face))[2] < 0.0) {
                let Some(hit) = face_intersect_ray((f.mesh, f.face), from, &[0.0, 0.0, 1.0]) else { continue };
                if hit[2] < best.as_ref().map_or(top, |b| b.at[2]) {
                    best = Some(Head { part, at: hit });
                }
            }
        }
        best
    }
}

/// The note on each door whose doorway is too low for the default human's eyes.
pub fn headroom_diagnostics(d: &Arc<Design>) -> Result<Vec<Problem>, SohError> {
    static KEPT: Kept<Arc<[Problem]>> = Kept::new(4);
    let notes = KEPT.get_or(WHOLE, changed(d, &NOT_READ), || {
        let doors = live_of(d, &[DOOR]);
        let mut out = vec![];
        if !doors.is_empty() {
            let walls = Walls::new(d);
            for door in doors {
                out.extend(guarded(|| low_doorway(d, door, &walls), None)?);
            }
        }
        Ok(out.into())
    })?;
    Ok(notes.to_vec())
}

/// What hangs lowest over the way through a doorway, if it hangs into what the walker sees.
fn lowest<'d>(leaf: &LeafFrame, floor: f64, walls: &Walls<'d>, own: Option<(PartId, &'d Arc<Mesh>)>) -> Option<Head> {
    let long = hypot2(leaf.n[0], leaf.n[1]);
    if long <= 1e-9 {
        return None;
    }
    let ahead = [leaf.n[0] / long, leaf.n[1] / long];
    let half = leaf.thick.min(LEAF_FT) / 2.0;
    let along = BESIDE_LEAF_FT.iter().flat_map(|x| [half + x, -half - x]).chain([0.0]);
    let mut low: Option<Head> = None;
    for a in along {
        for s in ASIDE_FT {
            let from = [leaf.center[0] + ahead[0] * a - ahead[1] * s, leaf.center[1] + ahead[1] * a + ahead[0] * s, floor + FROM_FT];
            let top = low.as_ref().map_or(floor + walker().1, |l| l.at[2]);
            low = walls.over(&from, top, own).or(low);
        }
    }
    low
}

fn low_doorway<'d>(d: &'d Arc<Design>, door: &'d Arc<Part>, walls: &Walls<'d>) -> Result<Option<Problem>, SohError> {
    if !matches!(door.body, PartBody::State(_)) || is_decor_access(decode_door(door)?.access) {
        return Ok(None);
    }
    let mesh = |state: StateId| state_mesh(door, state).filter(|m| m.faces() > 0);
    let Some(closed) = mesh(DOOR_CLOSED) else { return Ok(None) };
    let leaf = leaf_frame(closed, None, None, None)?;
    // A hatch in a floor has no head.
    if leaf.level {
        return Ok(None);
    }
    // 0: no void holds the place, so nobody walks there.
    let fall = height_above_floor(d, &leaf.center, landed_state(), None)?;
    if fall <= 0.0 || fall - leaf.height / 2.0 > STEP_FT {
        return Ok(None);
    }
    let floor = leaf.center[2] - fall;
    let (eyes, sees) = *walker();
    let low = lowest(&leaf, floor, walls, mesh(DOOR_OPEN).map(|m| (door.id, m)));
    Ok(low.map(|head| {
        let high = head.at[2] - floor;
        let seen = if high < eyes { "stands in front of their eyes" } else { "is cut open as they pass under it, and they see into the wall" };
        let what = if head.part == door.id { "the open leaf".to_owned() } else { format!("part {}", head.part) };
        told(
            LOW_DOORWAY,
            Severity::Note,
            format!("Door {}'s doorway is low.", door.id),
            format!(
                "At {}, {what} hangs {} in over the floor. For the game's default human, whose eyes are at {} in, it {seen}. Taller characters see it sooner, shorter ones may not.",
                at(&head.at),
                inches(high),
                inches(eyes)
            ),
            format!("Raise the head of the doorway to {} in over the floor or more, or lower the floor there.", inches(sees)),
            &once_each([door.id, head.part]),
            vec![head.at],
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;
    use crate::model::testing::{design, plain};

    /// The door of the measured case has its head 0.77 ft over the walker's eyes, under the 0.87 ft that the picture reaches. The same head a little higher is not seen into.
    #[test]
    fn a_head_under_the_top_of_the_picture_is_found() {
        let (eyes, sees) = *walker();
        assert!((sees - eyes - 0.87).abs() < 0.01 && (eyes - 5.61).abs() < 0.05, "{eyes}, {sees}");
        let leaf = leaf_frame(&box_faces(&[-1.6, -0.1, 0.0], &[1.6, 0.1, 6.0]), None, None, None).unwrap();
        let found = |over_eyes: f64| {
            let head = box_faces(&[-2.0, -0.4, eyes + over_eyes], &[2.0, 0.4, 9.0]);
            let d = design(vec![Arc::new(plain(1, MESH, 0x11, PartBody::List { mesh: head, suffix: [].into() }))]);
            lowest(&leaf, 0.0, &Walls::new(&d), None).map(|h| (h.part, (h.at[2] - eyes - over_eyes).abs() < 1e-6))
        };
        assert_eq!([found(0.77), found(0.95)], [Some((PartId(1), true)), None]);
    }
}
