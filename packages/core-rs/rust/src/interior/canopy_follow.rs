// SPDX-License-Identifier: MIT
//! A window that cuts a hull, the shape it cuts with and its hole go together. The tools that work on whole shapes see to that themselves (cuts.rs
//! `with_walls_whole_then`, `moved_with_holes`). What any other edit did to one of them is put right here, right after it and in the same step:
//!
//! | the edit | what follows |
//! |---|---|
//! | moved the whole ship | the hole and the shape went along; the glass is taken as it is |
//! | moved a window or its hull alone | the old hole is closed, a new one cut, the glass made anew |
//! | gave a window another closed shape | that is what it cuts with from then on |
//! | put other faces in place of the hull | the hole is cut in those |
//! | joined the hull into another | the hole is in that one |
//! | copied a window | the copy cuts as well; a copied hull comes without the hole |
//! | took the window away | the hole is closed |
//! | reshaped a pane, or the faces round a hole | refused, with the way that works |

use super::canopy::{
    canopy_cutter_solid, canopy_records, heal_canopy_cuts, hulls_affected_by_canopies, is_glass_hand_edited, mesh_geom_hash, mesh_to_source_polys, outward_closed, project_affected_canopies, rooms_near_canopies, rooms_with_shafts,
    sync_deleted_canopies, write_canopy_records, CanopyRecord,
};
use super::cuts::{cut_again, hull_before_windows};
use super::make::{remake, Remake};
use super::room_hull::{found_sigs, heal_room_cut, sync_hull_parts, RoomHullCut};
use super::work::Work;
use crate::build::body::lies::one_surface;
use crate::build::rooms::list_mesh;
use crate::companion::links::group_key_of;
use crate::companion::Text;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, WINDOW};
use crate::format::parts::PartId;
use crate::geometry::voids::open_edges;
use crate::mesh::Mesh;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::hull_motion::MadeFrom;
use crate::model::transform::transform_faces;
use std::sync::Arc;

pub struct WindowsFollow {
    /// The ship before the edit that this follows.
    pub before: State,
    pub made_from: Vec<MadeFrom>,
    /// The edit moved every part alike.
    pub whole_ship: bool,
}

fn records(s: &State) -> Vec<CanopyRecord> {
    s.companion().rooms.as_ref().map_or_else(Vec::new, |e| canopy_records(e))
}

fn mesh(s: &State, id: PartId) -> Option<&Arc<Mesh>> {
    s.design().parts.held(id).and_then(|p| list_mesh(p))
}

/// Whether an edit left a part's shape alone.
fn same_shape(a: &State, b: &State, id: PartId) -> bool {
    match (mesh(a, id), mesh(b, id)) {
        (Some(x), Some(y)) => x.shape.rev == y.shape.rev,
        (x, y) => x.is_none() && y.is_none(),
    }
}

/// A hull with some of its holes closed, the last cut first. None when one of them isn't as it was cut.
fn all_healed(m: &Arc<Mesh>, cuts: &[&RoomHullCut]) -> Option<Arc<Mesh>> {
    cuts.iter().rev().try_fold(m.clone(), |m, c| heal_room_cut(&m, c))
}

fn no<T>(why: String) -> Result<T, SohError> {
    Err(SohError::new(format!("{why} Nothing was changed.")))
}

impl WindowsFollow {
    /// Whether there is a window that cuts, and the edit touched it, its hull or their records.
    pub fn is_asked(before: &State, now: &State, made_from: &[MadeFrom]) -> bool {
        if before.same(now) || !(super::canopy::any_canopies(before) || super::canopy::any_canopies(now)) {
            return false;
        }
        let (was, is) = (records(before), records(now));
        let touched = |r: &CanopyRecord| r.moved || !same_shape(before, now, r.window) || r.cuts.iter().any(|c| !same_shape(before, now, c.part)) || now.design().parts.held(r.window).is_none_or(|p| p.ty != WINDOW);
        was.len() != is.len() || was.iter().chain(&is).any(touched) || !made_from.is_empty()
    }

    /// Closes the holes of windows that went without them.
    fn gone(&self, w: &mut Work) -> Result<Vec<Text>, SohError> {
        let now = w.state();
        let is = records(&now);
        let open = |c: &RoomHullCut| {
            let Some(m) = mesh(&now, c.part) else { return false };
            same_shape(&self.before, &now, c.part) || heal_room_cut(m, c).is_some() && (!c.made.is_empty() || !open_edges(m).is_empty())
        };
        let was = records(&self.before);
        let left = |r: &&CanopyRecord| !is.iter().any(|x| x.window == r.window) && now.design().parts.held(r.window).is_none_or(|p| p.ty != WINDOW) && r.cuts.iter().any(open);
        let gone: Vec<PartId> = was.iter().filter(left).map(|r| r.window).collect();
        let mut links = vec![];
        if !gone.is_empty() {
            // In the order they were cut in, which is the order they close in.
            let mut all = is;
            all.extend(was.into_iter().filter(|r| gone.contains(&r.window)).map(|mut r| {
                r.cuts.retain(|c| now.design().parts.held(c.part).is_some());
                r
            }));
            all.sort_by_key(|r| r.window);
            write_canopy_records(w, &all);
            for win in gone {
                links.extend(heal_canopy_cuts(w, win, &[])?);
            }
        }
        links.extend(sync_deleted_canopies(w)?);
        Ok(links)
    }

    /// Has a window's hole follow its hull into the part that the hull was joined into.
    fn joined(&self, w: &mut Work) -> Result<(), SohError> {
        let now = w.state();
        let mut recs = records(&now);
        for was in records(&self.before) {
            let Some(rec) = recs.iter_mut().find(|r| r.window == was.window) else { continue };
            for cut in was.cuts.iter().filter(|c| now.design().parts.held(c.part).is_none()) {
                let has_hole = |id: PartId| !same_shape(&self.before, &now, id) && mesh(&now, id).is_some_and(|m| !cut.made.is_empty() && found_sigs(m, cut) == cut.made.len());
                let Some(into) = now.design().parts.iter().find(|p| has_hole(p.id)) else { continue };
                if into.ty != HULL {
                    return no(format!("Part {0} has the hole of window {1} in it, and part {2} isn't a hull, which a window can cut. Turn the window's hull cut off first (cutHull: false).", cut.part, was.window, into.id));
                }
                rec.cuts.push(RoomHullCut { part: into.id, ..cut.clone() });
            }
        }
        write_canopy_records(w, &recs);
        Ok(())
    }

    /// Has the copies of windows cut as those do, and closes the holes in copies of hulls. The windows it gave a record.
    fn copies(&self, w: &mut Work) -> Result<(), SohError> {
        let was = records(&self.before);
        let mut recs = records(&w.state());
        for x in self.made_from.iter().filter(|x| self.before.design().parts.held(x.new).is_none()) {
            let Some(ty) = w.design().parts.held(x.new).map(|p| p.ty) else { continue };
            if let (WINDOW, Some(of)) = (ty, was.iter().find(|r| r.window == x.of)) {
                let Some(shape) = canopy_cutter_solid(self.before.design(), self.before.companion(), of).filter(|_| !recs.iter().any(|r| r.window == x.new)) else { continue };
                let shape = transform_faces(&shape, &x.m)?;
                recs.push(CanopyRecord { window: x.new, skip: None, older: false, moved: true, source: Some(mesh_to_source_polys(&shape)), glass_hash: None, cuts: vec![], ..of.clone() });
            }
            if ty == HULL && was.iter().any(|r| r.cuts.iter().any(|c| c.part == x.of)) {
                if group_key_of(&w.companion().links, x.new).is_some() {
                    return no(format!("Part {0} has a window's hole in it, and a linked copy would have the hole without the window. Make copies that aren't linked, or turn the window's hull cut off first.", x.of));
                }
                let (Some(own), Some(copy)) = (mesh(&self.before, x.of), w.design().parts.held(x.new).and_then(|p| list_mesh(p))) else { continue };
                if own.faces() != copy.faces() || open_edges(copy).is_empty() {
                    continue;
                }
                if let Some(whole) = hull_before_windows(&self.before, x.of)? {
                    w.replace_faces(x.new, &transform_faces(&whole, &x.m)?)?;
                }
            }
        }
        write_canopy_records(w, &recs);
        Ok(())
    }

    /// Whether the edit gave a window another shape without a word to its record, and what it cuts with now.
    fn reshaped(&self, now: &State, r: &mut CanopyRecord) -> Result<bool, SohError> {
        let (id, b) = (r.window, &self.before);
        let (Some(m), Some(was)) = (mesh(now, id), mesh(b, id)) else { return Ok(false) };
        let by_hand = records(b).iter().any(|x| x.window == id && is_glass_hand_edited(b.design(), x));
        if same_shape(b, now, id) || by_hand || r.glass_hash.is_some_and(|h| h == mesh_geom_hash(m)) {
            return Ok(false);
        }
        if one_surface(was, m) {
            // Its faces are parted otherwise, or lie the other way round in the list.
            r.glass_hash = r.glass_hash.map(|_| mesh_geom_hash(m));
            return Ok(false);
        }
        let Some(solid) = outward_closed(m) else {
            return no(format!("Window {id} can't be reshaped like this: it is the glass in a hull's hole, not the shape that cuts it. Turn its hull cut off (cutHull: false), reshape it, and turn the cut on again."));
        };
        r.source = Some(mesh_to_source_polys(&solid));
        Ok(true)
    }

    /// The hulls that need their holes again: other faces took the place of those the holes were cut in. Refused where the faces round a hole were changed.
    fn hulls(&self, now: &State, recs: &mut [CanopyRecord]) -> Result<Vec<PartId>, SohError> {
        let mut parts: Vec<PartId> = recs.iter().flat_map(|r| &r.cuts).map(|c| c.part).collect();
        parts.sort_unstable();
        parts.dedup();
        parts.retain(|id| mesh(&self.before, *id).is_some() && !same_shape(&self.before, now, *id));
        let mut again = vec![];
        for id in parts {
            let Some(m) = mesh(now, id) else { continue };
            let cuts: Vec<&RoomHullCut> = recs.iter().flat_map(|r| &r.cuts).filter(|c| c.part == id).collect();
            let was = records(&self.before);
            let before: Vec<&RoomHullCut> = was.iter().flat_map(|r| &r.cuts).filter(|c| c.part == id).collect();
            // One that was changed by hand long ago stays as it is.
            if all_healed(m, &cuts).is_some() || mesh(&self.before, id).is_some_and(|m| all_healed(m, &before).is_none()) {
                continue;
            }
            if open_edges(m).is_empty() && cuts.iter().all(|c| found_sigs(m, c) == 0) {
                again.push(id);
                continue;
            }
            let wins: Vec<String> = recs.iter().filter(|r| r.cuts.iter().any(|c| c.part == id)).map(|r| r.window.to_string()).collect();
            return no(format!("Part {id} can't be changed like this: it would change the faces round the hole of window {}. Turn the window's hull cut off (cutHull: false), make the change, and turn the cut on again.", wins.join(" and ")));
        }
        for r in recs {
            r.cuts.retain(|c| !again.contains(&c.part));
        }
        Ok(again)
    }
}

impl Op for WindowsFollow {
    fn label(&self) -> String {
        "Windows".to_owned()
    }

    fn run<'a>(&'a self, now: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(now)?;
        let mut links = self.gone(&mut w)?;
        self.copies(&mut w)?;
        self.joined(&mut w)?;
        let mut recs = records(&w.state());
        let mut windows = vec![];
        for r in &mut recs {
            if !std::mem::take(&mut r.moved) {
                if self.reshaped(now, r)? {
                    windows.push(r.window);
                }
            } else if !self.whole_ship {
                windows.push(r.window);
            } else if !records(&self.before).iter().any(|x| x.window == r.window && is_glass_hand_edited(self.before.design(), x)) {
                r.glass_hash = r.glass_hash.and_then(|_| mesh(now, r.window)).map(|m| mesh_geom_hash(m));
            }
        }
        let again = if self.whole_ship { vec![] } else { self.hulls(now, &mut recs)? };
        write_canopy_records(&mut w, &recs);
        if !(windows.is_empty() && again.is_empty()) {
            let mut hulls = hulls_affected_by_canopies(&w, &windows);
            hulls.extend(again);
            let shafts = rooms_with_shafts(&Work::reading(&self.before)?, &hulls);
            links.extend(sync_hull_parts(&mut w, &hulls, &[])?);
            project_affected_canopies(&mut w, &windows, true, &[])?;
            // Where they were as well as where they are.
            let mut rooms = rooms_near_canopies(&w, &windows);
            rooms.extend(rooms_near_canopies(&Work::reading(&self.before)?, &windows));
            rooms.extend(shafts.into_iter().chain(rooms_with_shafts(&w, &hulls)));
            rooms.sort_by_key(|k| k.to_string());
            rooms.dedup();
            rooms.retain(|k| w.rooms().rooms.get(k).is_some());
            if !rooms.is_empty() {
                remake(&mut w, &Remake { rooms: rooms.clone(), quiet: rooms, ..Remake::default() })?;
            }
        }
        if !links.is_empty() {
            cut_again(&mut w, links)?;
        }
        if records(&w.state()) == records(now) && Arc::ptr_eq(w.design(), now.design()) {
            return Ok(Made::unchanged(now));
        }
        Ok(w.finish(now))
    }
}
