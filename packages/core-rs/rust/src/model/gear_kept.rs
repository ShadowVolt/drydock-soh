// SPDX-License-Identifier: MIT
//! What an edit leaves of landing gear that folds: the steps Drydock made are made again from the landed mesh, and those the edit
//! changed by themselves are the user's (build/GEAR.md, "After an edit"). The runner (edit.rs) calls it last, once an edit.

use crate::build::gear_builder::{alike, as_the_part_has, is_made, landed_of, mesh_of, made_state, nothing_known, runs_of, same_places, state_ref, states_of, with_states_made};
use crate::build::pieces_motion::pieces_problem;
use crate::companion::face_marks::{marks_by_face, FacesFrom};
use crate::companion::folding::{folding_of, with_folding, Folding};
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::LANDING_GEAR;
use crate::format::parts::{Part, PartId};
use crate::model::edit::State;
use crate::model::hull_motion::FaceRun;
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub struct GearKept {
    pub design: Arc<Design>,
    pub companion: Arc<Companion>,
    /// The gear whose steps were made again.
    pub changed: Vec<PartId>,
    pub notes: Vec<String>,
}

/// `design` and `companion`, as an edit of `before` left them, with the steps of each folding gear whose meshes the edit changed made
/// again or handed to the user. The very same two when nothing is to be done, which a second call always finds: a wrapper's own
/// edits have each been through it before the wrapper is.
pub fn gear_kept(before: &State, design: &Arc<Design>, companion: &Arc<Companion>) -> Result<GearKept, SohError> {
    let mut out = GearKept { design: design.clone(), companion: companion.clone(), changed: vec![], notes: vec![] };
    let Some(all) = companion.folding.as_ref().filter(|_| !before.design().parts.same(&design.parts)) else { return Ok(out) };
    for id in all.keys() {
        let Some(now) = design.parts.held(*id).filter(|p| p.ty == LANDING_GEAR) else { continue };
        let was = before.design().parts.held(*id);
        if was.is_none_or(|w| w.rev != now.rev) {
            // With a record before the edit or none: a copy, or gear just made, is judged as one that moved.
            let was = was.filter(|_| folding_of(before.companion(), *id).is_some());
            keep(before, was, *id, &mut out)?;
            out.companion = steps_marked(before, *id, &out);
        }
    }
    Ok(out)
}

/// The companion with what is marked on the landed faces on those of each step Drydock made, face by face, for the steps this edit gave
/// another mesh. What a step had marked of its own stays: by its piece and its place in it, and on whatever it still lies.
fn steps_marked(before: &State, id: PartId, out: &GearKept) -> Arc<Companion> {
    let c = &out.companion;
    let (Some(now), Some(f)) = (out.design.parts.held(id), folding_of(c, id)) else { return c.clone() };
    let Some(landed) = landed_of(now).filter(|m| pieces_problem(&f.pieces, m.faces()).is_none()) else { return c.clone() };
    let was = before.design().parts.held(id);
    let same = |s: u8| was.and_then(|p| mesh_of(p, s)).zip(mesh_of(now, s)).is_some_and(|(a, b)| Arc::ptr_eq(a, b));
    let made: Vec<u8> = states_of(now).into_iter().filter(|s| f.makes(*s) && !same(*s)).collect();
    let whole = |from: u8, to: u8| FaceRun { from: state_ref(id, from), first: 0, to: state_ref(id, to), at: 0, faces: landed.faces() };
    let mut own: Vec<FaceRun> = vec![];
    if let Some(g) = folding_of(before.companion(), id) {
        let old: Vec<_> = g.pieces.iter().zip(runs_of(&g.pieces)).collect();
        for (p, run) in f.pieces.iter().zip(runs_of(&f.pieces)) {
            let Some((_, was)) = old.iter().find(|(o, _)| o.key == p.key && o.faces == p.faces) else { continue };
            own.extend(made.iter().filter(|s| g.makes(**s)).map(|s| FaceRun { first: was.start, at: run.start, faces: p.faces, ..whole(*s, *s) }));
        }
    }
    let from_landed: Vec<FaceRun> = made.iter().map(|s| whole(0, *s)).collect();
    let still: Vec<FaceRun> = made.iter().map(|s| whole(*s, *s)).collect();
    marks_by_face(c, &out.design, &[
        FacesFrom { companion: c, design: &out.design, runs: &from_landed },
        FacesFrom { companion: before.companion(), design: before.design(), runs: &own },
        FacesFrom { companion: c, design: &out.design, runs: &still },
    ])
}

/// One gear. `was`: the part before the edit, None for one that had no record then.
fn keep(before: &State, was: Option<&Arc<Part>>, id: PartId, out: &mut GearKept) -> Result<(), SohError> {
    let (Some(now), Some(f)) = (out.design.parts.held(id).cloned(), folding_of(&out.companion, id).cloned()) else { return Ok(()) };
    let Some(landed) = landed_of(&now) else {
        // Nothing is left to make the others from. A draft for the owner's text pass.
        out.companion = with_folding(&out.companion, id, None)?;
        out.notes.push(format!("Landing gear {id} has no faces where it is landed any more, so Drydock no longer knows how it folds."));
        return Ok(());
    };
    if pieces_problem(&f.pieces, landed.faces()).is_some() {
        out.companion = with_folding(&out.companion, id, Some(nothing_known(&now, Some(&f))))?;
        // A draft for the owner's text pass.
        out.notes.push(format!("The faces of landing gear {id} are others now, so it is one piece without moves, and its steps are yours. To change a piece and keep the motion, use Take Out Pieces."));
        return Ok(());
    }
    let mut next = as_the_part_has(&now, &f);
    // What this edit changed, against the record and the landed mesh from before it.
    let old = was.and_then(|p| Some((p, folding_of(before.companion(), id)?, landed_of(p)?)));
    let moved = old.is_none_or(|(_, g, _)| g.pieces != f.pieces);
    let changed = moved || old.is_none_or(|(_, _, m)| !Arc::ptr_eq(m, landed) && !alike(m, landed));
    let (mut again, mut stretched) = (false, false);
    for s in states_of(&now).into_iter().filter(|s| next.makes(*s)).collect::<Vec<_>>() {
        if mesh_of(&now, s).map_or(Ok(true), |m| is_made(m, landed, &f, s))? {
            continue;
        }
        let was_made = match old {
            Some((p, g, m)) => g.makes(s) && mesh_of(p, s).is_some_and(|x| is_made(x, m, g, s).unwrap_or(false)),
            // A copy: as the gear it was made of had it.
            None => !differed(before, &f, s),
        };
        if changed && was_made {
            again = true;
            stretched |= moved && !mesh_of(&now, s).zip(Some(made_state(landed, &f, s)?)).is_some_and(|(m, made)| same_places(m, &made));
        } else {
            next.yours.push(s);
        }
    }
    next.yours.sort_unstable();
    if again {
        out.design = with_states_made(&out.design, id, &next)?;
        out.changed.push(id);
        if stretched {
            // Moved whole and evenly scaled they would be where they are made by themselves. A draft for the owner's text pass.
            out.notes.push(format!("Landing gear {id} was stretched more one way than another, so Drydock made its steps again from the landed pose. Check how it folds."));
        }
    }
    if next != f {
        out.companion = with_folding(&out.companion, id, Some(next))?;
    }
    Ok(())
}

/// Whether a gear before the edit that `f` can be the copied record of had its state `s` other than Drydock makes it, as another program
/// left it: then the copy has the user's work too.
fn differed(before: &State, f: &Folding, s: u8) -> bool {
    let like = |g: &Folding| g.makes(s) && g.next_key == f.next_key && g.pieces.iter().map(|p| (p.key, p.faces)).eq(f.pieces.iter().map(|p| (p.key, p.faces)));
    before.companion().folding.iter().flat_map(|all| all.iter()).filter(|(_, g)| like(g)).any(|(id, g)| {
        let Some(p) = before.design().parts.held(*id) else { return false };
        mesh_of(p, s).zip(landed_of(p)).is_some_and(|(x, m)| !is_made(x, m, g, s).unwrap_or(true))
    })
}
