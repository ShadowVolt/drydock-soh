// SPDX-License-Identifier: MIT
//! Rooms mirrored whole. A mirror leaves every corner its texture, so on a wall that Drydock laid the texture lies the wrong way round after
//! it, where Drydock never lays one, and the wall would read as painted by the user (build/room_owned.rs `lies_as_made`). So the walls that were
//! as Drydock makes them are laid as it would lay them in the mirrored room. What the user painted stays as they see it.

use crate::build::room_owned::{is_run_surface, looks_of, one_picture, owner_of, room_parts, PICTURE};
use crate::companion::drop::link_part_ids;
use crate::companion::room_look::look_in;
use crate::companion::rooms::{mirrors, room_members};
use crate::companion::{Companion, OwnedPart, RoomLink, RoomRecord, RoomsEntry, SurfaceMark, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{Part, PartId};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::commands::{replace_parts, with_mesh};
use crate::model::edit::State;
use crate::model::mat4::Mat4;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// The looks of one surface: its room or link, the part's place in that one's list, and the surface's in the part's.
pub(crate) type NewLooks = (Text, usize, usize, Text);

/// The ship with its plain walls laid again, and what its record has to say of them.
pub(crate) struct LaidAgain {
    pub(crate) design: Arc<Design>,
    pub(crate) looks: Vec<NewLooks>,
}

/// `after` is the ship once `m` moved the parts `ids` of `before`. None when `m` is no mirror, or no wall of Drydock's went whole.
pub(crate) fn walls_laid_again(before: &State, after: &Arc<Design>, ids: &[PartId], m: &Mat4) -> Result<Option<LaidAgain>, SohError> {
    let Some(e) = before.companion().rooms.as_ref().filter(|_| mirrors(m)) else { return Ok(None) };
    // Those that go along (companion/rooms.rs `follow_rooms`).
    let moved: HashSet<PartId> = ids.iter().copied().collect();
    let goes = |l: Vec<PartId>| !l.is_empty() && l.iter().all(|id| moved.contains(id));
    let rooms = e.rooms.iter().filter(|(_, r)| goes(room_members(r))).map(|x| x.0);
    let links = e.links.iter().filter(|(_, l)| l.parts.iter().any(|p| p.surfaces.is_some()) && goes(link_part_ids(l).collect())).map(|x| x.0);
    let mut new: BTreeMap<PartId, Arc<Mesh>> = BTreeMap::new();
    let mut looks: Vec<NewLooks> = vec![];
    for key in rooms.chain(links) {
        // A link whose place can't be told has no walls to compare with.
        let Ok(owner) = owner_of(before.companion(), &key.to_string()) else { continue };
        for p in room_parts(before.design(), &owner)?.into_iter().filter(|p| p.follows) {
            let plain: Vec<_> = p.surfaces.iter().enumerate().filter(|(_, s)| s.follows && !s.painted && !s.faces.is_empty()).collect();
            let held = || after.parts.held(p.part).and_then(|x| x.meshes().next().cloned());
            let Some(mesh) = new.get(&p.part).cloned().or_else(held).filter(|_| !plain.is_empty()) else { continue };
            // A mirror keeps the faces' order, so their numbers are what they were.
            // A corridor with a look of its own is laid by feet, as a room is.
            let by_feet = e.rooms.get(&key).is_some_and(|r| look_in(&r.extra).is_some());
            let turn = |key: &Text| if !by_feet && is_run_surface(&key.to_string()) { Turn::Run } else { Turn::About(0.0) };
            let faces: HashMap<u32, Turn> = plain.iter().flat_map(|(_, s)| s.faces.iter().map(|f| (*f, turn(&s.key)))).collect();
            let laid = turned_back(&mesh, &faces);
            looks.extend(plain.iter().map(|(i, s)| (key.clone(), p.at, *i, Text::from(looks_of(&super::make::some_faces(&laid, &s.faces))))));
            new.insert(p.part, laid);
        }
    }
    if new.is_empty() {
        return Ok(None);
    }
    let parts: Vec<Arc<Part>> = new.into_iter().filter_map(|(id, mesh)| Some(Arc::new(with_mesh(after.parts.held(id)?, mesh)))).collect();
    Ok(Some(LaidAgain { design: replace_parts(after, &parts), looks }))
}

/// How the texture of a mirrored face is turned back.
#[derive(Clone, Copy, PartialEq)]
enum Turn {
    /// One picture from corner to corner, as a corridor's faces have it.
    Run,
    /// Across, about half of this.
    About(f64),
}

/// Some faces of a mirrored mesh as Drydock lays them: a room's by the room's own feet, where only the way across is turned round
/// (surfaces.rs `texture_axes`), and a corridor's with one picture from corner to corner, in the order that a mirrored corridor has them.
fn turned_back(m: &Arc<Mesh>, faces: &HashMap<u32, Turn>) -> Arc<Mesh> {
    // A mirror turned each triangle round: A B C, C D A are C B A, A D C now. A mirrored corridor's picture begins at D: D C B, B A D.
    const FROM_D: [u32; 6] = [4, 5, 1, 1, 2, 4];
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    let mut b = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    for f in 0..m.faces() {
        let Some(turn) = faces.get(&f) else {
            b.copy_face(m, f);
            continue;
        };
        let c = m.corners(f);
        if *turn == Turn::Run && one_picture(m, f, true) {
            for (k, uv) in FROM_D.iter().zip(PICTURE) {
                let c = c.start + k;
                b.corner(*pos.at(c), *nrm.at(c), uv, m.trailer(c));
            }
        } else {
            // What a door left of a corridor's face shows its piece of that picture.
            let whole = m.kind(f) == 2 && c.len() == 6;
            for c in c {
                let [u, v] = m.uv.at(c);
                let uv = match turn {
                    Turn::Run if !whole => [u, 1.0 - v],
                    Turn::Run => [0.0 - u, v],
                    Turn::About(by) => [by - u, v],
                };
                b.corner(*pos.at(c), *nrm.at(c), uv, m.trailer(c));
            }
        }
        b.face(m.kind(f), m.attr(f), m.face_edges(f), None);
        b.as_in(m, f);
    }
    b.finish(Some(m))
}

impl LaidAgain {
    /// `c`, whose rooms went along already, with these walls written as Drydock's own.
    pub(crate) fn record(&self, c: &Arc<Companion>) -> Arc<Companion> {
        let Some(e) = &c.rooms else { return c.clone() };
        let mut next: RoomsEntry = (**e).clone();
        let written = |parts: &[OwnedPart], at: usize, i: usize, looks: &Text| -> Vec<OwnedPart> {
            let mut parts = parts.to_vec();
            if let Some(marks) = parts.get_mut(at).and_then(|p| p.surfaces.as_mut()) {
                let mut l: Vec<SurfaceMark> = (**marks).clone();
                if let Some(mark) = l.get_mut(i) {
                    mark.looks = looks.clone();
                }
                *marks = Arc::new(l);
            }
            parts
        };
        for (key, at, i, looks) in &self.looks {
            if let Some(r) = next.rooms.get(key).cloned() {
                next.rooms.insert(key.clone(), Arc::new(RoomRecord { parts: written(&r.parts, *at, *i, looks), ..(*r).clone() }));
            } else if let Some(l) = next.links.get(key).cloned() {
                next.links.insert(key.clone(), Arc::new(RoomLink { parts: written(&l.parts, *at, *i, looks), ..(*l).clone() }));
            }
        }
        Arc::new(Companion { rooms: Some(Arc::new(next)), ..(**c).clone() })
    }
}
