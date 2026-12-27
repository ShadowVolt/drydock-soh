// SPDX-License-Identifier: MIT
//! The door of a joint, a lift stop or an entrance: a leaf in the opening's own outline, moving as the door builder moves one
//! (build/door_motion.rs), however the wall leans. It is worked out standing upright, which is how the door builder reads a leaf, and
//! then put where the wall is.

use super::keep::Held;
use super::openings::{at_z, box2, solid_between};
use super::passage::Place;
use super::surfaces::{on_grid, Grid};
use crate::build::path_frames::col;
use super::work::Work;
use crate::build::clearances::clearances_ft::{DOOR_THICKNESS_FT, SWITCH_HEIGHT_FT, SWITCH_REACH_FT};
use crate::build::door_builder::{door_narrow_note, DoorNarrowNoteSize, MakeDoorOptions, DOOR_NO_POCKET_NOTE};
use crate::build::door_motion::{default_motion, motion_states};
use crate::build::doors::closed_with;
use crate::build::fresh_look::{laid_flat, Up, TILE_FT};
use crate::build::doorway::{solids_near, void_ahead, SolidsNearF, SWITCH_OFF_FACE_FT};
use crate::companion::doors::with_door_record;
use crate::companion::{DoorMade, DoorMotion, DoorPreset, DoorRecord, Edge, Text};
use crate::format::errors::SohError;
use crate::format::parts::{Part, PartBody, PartId, StateMesh};
use crate::geometry::leaf_frame::leaf_frame;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::build::{make_door, DoorOptions};
use crate::model::change::ChangeEvent;
use crate::model::commands::free_part_id;
use crate::model::mat4::{apply_point, apply_vector, invert_affine, multiply, Mat4};
use crate::model::state_parts::DOOR_CLOSED;
use crate::model::transform::transform_faces;
use crate::vec3::{distance, Vec2, Vec3};
use std::sync::Arc;

/// Walls further apart than this hold a leaf of the usual thickness, not one as thick as the gap.
const THICKEST_FT: f64 = 1.5;

pub(super) struct LeafSpec<'a> {
    pub place: &'a Place,
    /// Where the bare walls it stands between are along the axis: the far one's, then the first room's.
    pub walls: Vec2,
    /// It stands at the far wall (a hull door) when they are far apart, else at the first room's.
    pub at_far: bool,
    /// The floor before it, up the place's y.
    pub floor: Option<f64>,
    /// The walked parts on both sides, for a hatch's switches.
    pub voids: [Vec<Arc<Part>>; 2],
    pub opts: &'a MakeDoorOptions,
    pub hull: bool,
    /// The game's access when the user gave none.
    pub access: u8,
    pub stop: Option<String>,
    pub bits: u8,
    pub group: String,
    /// The looks it is drawn in: the wall's.
    pub attr: Option<Vec<u8>>,
    /// How that wall's texture lies, which goes on over the leaf. None: tiles of the usual size from the leaf's own corner.
    pub grid: Option<Grid>,
}

/// Where the middle of a leaf stands along the axis, and how thick it is: by the walls it is in.
pub(super) fn leaf_middle(walls: &Vec2, at_far: bool) -> (f64, f64) {
    let gap = walls[1] - walls[0];
    let thick = if (DOOR_THICKNESS_FT..=THICKEST_FT).contains(&gap) { gap } else { DOOR_THICKNESS_FT };
    (middle_for(walls, at_far, thick), thick)
}

/// Where the middle of a leaf of some thickness stands along the axis.
pub(super) fn middle_for(walls: &Vec2, at_far: bool, thick: f64) -> f64 {
    // Between near walls it stands proud of both by the same, so none of its faces lies in a wall's plane.
    if walls[1] - walls[0] <= THICKEST_FT {
        (walls[0] + walls[1]) / 2.0
    } else if at_far {
        walls[0] + thick / 2.0
    } else {
        walls[1] - thick / 2.0
    }
}

fn painted(m: &Arc<Mesh>, attr: Option<&[u8]>) -> Arc<Mesh> {
    let Some(attr) = attr else { return m.clone() };
    let mut out = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    for f in 0..m.faces() {
        for c in m.corners(f) {
            out.corner(*pos.at(c), *nrm.at(c), m.uv.at(c), m.trailer(c));
        }
        out.face(m.kind(f), attr, m.face_edges(f), None);
        out.as_in(m, f);
    }
    out.finish(None)
}

/// Makes the door, or makes `old` again under its own number, with its record. Its notes go to the work.
pub(super) fn make_leaf(w: &mut Work, old: Option<PartId>, s: &LeafSpec) -> Result<PartId, SohError> {
    let p = s.place;
    let (mid, thick) = leaf_middle(&s.walls, s.at_far);
    let (back, front) = (mid - thick / 2.0, mid + thick / 2.0);
    // Upright: its up along z, its front along y. A hatch lies as it is.
    let upright: Mat4 = if p.level { crate::model::mat4::identity() } else { [-1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0] };
    let to_ship = multiply(&p.frame, &upright);
    let to_upright = invert_affine(&to_ship)?;
    let stand = invert_affine(&upright)?;
    let faces = if p.level { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
    // Laid shut, and carried along by every state.
    let leaf_of = |a: &[Vec3], b: &[Vec3]| -> Result<Arc<Mesh>, SohError> {
        let m = painted(&solid_between(a, b, &stand, "can't make the door")?, s.attr.as_deref());
        s.grid.as_ref().map_or_else(|| Ok(laid_flat(&m, Up::Z, TILE_FT)), |g| on_grid(&m, &to_ship, g))
    };
    let mut leaf = leaf_of(&at_z(&p.outline, front), &at_z(&p.outline, back))?;
    let mut frame = leaf_frame(&leaf, None, Some(&faces), None)?;
    let motion = match s.opts.motion.clone() {
        Some(m) => m.map_err(|why| SohError::new(format!("can't make the door: {why}. Nothing was changed.")))?,
        None => {
            let center = apply_point(&to_ship, &frame.center);
            let solids = solids_near(w.design(), &SolidsNearF { center }, 20.0 + frame.width.max(frame.height) * 3.0);
            let m = default_motion(std::slice::from_ref(&leaf), &frame, &transform_faces(&solids, &to_upright)?)?;
            if m.no_pocket {
                w.note(DOOR_NO_POCKET_NOTE);
            }
            m.motion
        }
    };
    let [lo, hi] = box2(&p.outline);
    let wide = hi[0] - lo[0];
    if let DoorMotion::Swing { hinge: hinge @ (Edge::Left | Edge::Right), opens_to_front, .. } = motion {
        if thick <= wide / 2.0 && !p.level {
            // Its back edge is drawn in on the free side, so it clears the jamb as it turns.
            let k = (wide * wide - thick * thick).sqrt() / wide;
            let from = if hinge == Edge::Left { lo[0] } else { hi[0] };
            let drawn: Vec<Vec2> = p.outline.iter().map(|q| [from + (q[0] - from) * k, q[1]]).collect();
            leaf = if opens_to_front { leaf_of(&at_z(&p.outline, front), &at_z(&drawn, back))? } else { leaf_of(&at_z(&drawn, front), &at_z(&p.outline, back))? };
            frame = leaf_frame(&leaf, None, Some(&faces), None)?;
        }
    }
    let mut states = vec![];
    for m in motion_states(&[leaf], &frame, &motion)?.into_iter() {
        states.push(StateMesh { state: m.state, mesh: transform_faces(&m.faces, &to_ship)? });
    }
    let Some(closed) = states.first().map(|m| m.mesh.clone()) else { return Err(SohError::new("can't make the door. Nothing was changed.")) };
    // The switches: off each face, at hand height over the floor, inside the opening's own height.
    let x = (lo[0] + hi[0]) / 2.0;
    let switch = |i: usize| -> Vec3 {
        let k = [1.0, -1.0][i];
        let z = if i == 0 { front + SWITCH_OFF_FACE_FT } else { back - SWITCH_OFF_FACE_FT };
        let y = if p.level { (lo[1] + hi[1]) / 2.0 } else { (s.floor.unwrap_or(lo[1]) + SWITCH_HEIGHT_FT).clamp(lo[1], hi[1]) };
        let at = apply_point(&p.frame, &[x, y, z]);
        if !p.level {
            return at;
        }
        // Straight on from the hatch, where someone on that side's floor reaches it.
        let way = col(&p.frame, 2).map(|a| a * k);
        match void_ahead(&s.voids[i], &at, &way) {
            Some(r) if r.exit > SWITCH_REACH_FT => std::array::from_fn(|j| at[j] + way[j] * (r.exit - SWITCH_HEIGHT_FT)),
            _ => at,
        }
    };
    let id = old.unwrap_or_else(|| free_part_id(w.design()));
    let opts = DoorOptions {
        group: Some(s.group.clone()).filter(|g| !g.is_empty()),
        switch1: Some(switch(0)),
        switch2: Some(switch(1)),
        access: Some(if s.hull || s.stop.is_some() { f64::from(s.access) } else { s.opts.access.unwrap_or(f64::from(s.access)) }),
        stop: s.stop.clone(),
        door_bits: (s.bits != 0).then_some(f64::from(s.bits)),
    };
    let door = closed_with(&*make_door(id, &closed, &opts)?, states.into())?;
    match old.and_then(|id| w.design().parts.place_of(id)) {
        Some(place) => {
            let d = w.design().clone();
            w.after(d.with_parts(d.parts.with_replaced(&[(place, door)])), &ChangeEvent::parts(vec![], vec![], vec![id]))?;
        }
        None => drop(w.add(&door)?),
    }
    let preset = s.opts.preset.unwrap_or(if s.hull { DoorPreset::Hatch } else { DoorPreset::Interior });
    if !p.level && s.stop.is_none() {
        w.notes(door_narrow_note(&DoorNarrowNoteSize { width_ft: wide, height_ft: hi[1] - lo[1] }, &preset));
    }
    let record = DoorRecord {
        motion: Some(motion),
        preset,
        sides: None,
        made: DoorMade { voids: vec![], paths: vec![], lining: vec![] },
        normal: Some(apply_vector(&to_ship, &frame.n)),
        along: Some(apply_vector(&to_ship, &frame.t)),
    };
    record_door(w, id, &record)?;
    Ok(id)
}

pub(super) fn record_door(w: &mut Work, id: PartId, r: &DoorRecord) -> Result<(), SohError> {
    let c = with_door_record(w.companion(), id, Some(r))?;
    if !Arc::ptr_eq(&c, w.companion()) {
        let doors = c.doors.clone();
        w.change_companion(|c| c.doors = doors);
    }
    Ok(())
}

// ------------------------------------------------------------------ parts that ride with a place

/// Two points of a part that say where it stands: the middle of its corners and its first corner, shut.
fn marks_of(p: &Part) -> Option<[Vec3; 2]> {
    let shut = if let PartBody::State(s) = &p.body { s.meshes.iter().find(|m| m.state == DOOR_CLOSED).map(|m| &m.mesh) } else { None };
    let m = shut.or_else(|| p.meshes().next())?;
    let pos = m.shape.pos.view();
    let n = pos.iter().len() as f64;
    let first = *pos.iter().next()?;
    Some([std::array::from_fn(|k| pos.iter().map(|q| q[k]).sum::<f64>() / n), first])
}

/// The entry of a part that stands at `at` now.
pub(super) fn held_at(w: &Work, part: PartId, at: &Mat4, stop: Option<Text>, shaped: bool) -> Option<Held> {
    let marks = marks_of(w.design().parts.held(part)?)?;
    Some(Held { part, at: *at, marks, stop, shaped, more: None })
}

/// Has a part go to where its place is now, unless it has gone there already with its room or the user moved it off. Gives its
/// entry again; None when the part is gone.
pub(super) fn ride(w: &mut Work, h: &Held, now: &Mat4) -> Result<Option<Held>, SohError> {
    const SAME_FT: f64 = 0.01;
    let Some(marks) = w.design().parts.held(h.part).and_then(|p| marks_of(p)) else { return Ok(None) };
    let m = multiply(now, &invert_affine(&h.at)?);
    let there = h.marks.map(|p| apply_point(&m, &p));
    let is = |at: &[Vec3; 2]| (0..2).all(|i| distance(&marks[i], &at[i]) < SAME_FT);
    if !is(&there) && is(&h.marks) {
        w.move_parts(&[h.part], &m)?;
    }
    Ok(held_at(w, h.part, now, h.stop.clone(), h.shaped).map(|x| Held { more: h.more.clone(), ..x }))
}
