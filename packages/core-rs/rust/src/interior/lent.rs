// SPDX-License-Identifier: MIT
//! Palette slots lent to the default pictures of rooms (build/fresh_look.rs): those that show nothing but floors, ceilings and steps as
//! Drydock made them. They are for a ship that nobody textures, so they never stand in the way of a texture: such a slot counts as free,
//! and is given back when something needs it (texture/make_room.rs). Its faces then show what the walls do, at the same size and place.

use super::make::{look_now, some_faces};
use super::mirrored::{LaidAgain, NewLooks};
use crate::build::fresh_look::{plain_attr, CEILING, FLOOR};
use crate::build::room_owned::{laid_of, looks_of, owner_of, room_parts, states_of, OwnedState};
use crate::companion::room_look::{look_in, with_look, RoomLook};
use crate::companion::{Companion, OwnedJob, RoomRecord, RoomsEntry, SurfaceEntry, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::{masked_tex_index, PALETTE_SIZE};
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::parts::{Part, PartId};
use crate::mesh::{Columns, Mesh};
use crate::model::commands::{replace_parts, with_mesh};
use crate::model::edit::State;
use crate::texture::surface_state::{has_image, held_parts, meshes_of, placed_on, slot_of_face, slot_use};
use crate::vec3::length_hypot;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Where the faces go: the walls' slot, as every face that names none.
const WALLS: u8 = 0;

/// Whose a part with default pictures is.
#[derive(Clone, Copy)]
enum Of<'a> {
    Room(&'a Text),
    Steps(&'a Text),
}

/// A room's surface with a default picture: its room, its part's place in that one's list, and its own in the part's.
struct Plain {
    room: Text,
    at: usize,
    mark: usize,
    part: PartId,
    faces: Vec<u32>,
}

pub(crate) struct Lent {
    pub(crate) slot: u8,
    faces: BTreeMap<PartId, Vec<u32>>,
    surfaces: Vec<Plain>,
}

fn stored(c: &Companion) -> Option<&SurfaceEntry> {
    c.surface.as_deref()
}

/// Whether the walls' slot has a picture that repeats: one of a sheet, or a sign, would show whole on a floor.
fn walls_repeat(d: &Design, c: &Companion) -> bool {
    let image = has_image(&d.head.header.slots[usize::from(WALLS)]);
    !stored(c).is_some_and(|e| placed_on(e, u16::from(WALLS)).any(|t| image && (!t.repeats || t.place.is_some_and(|p| p.rect.is_some()))))
}

/// The slots lent, ceilings before floors: a ceiling is missed least.
pub(crate) fn lent_slots(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<Lent>, SohError> {
    let Some(e) = c.rooms.as_ref().filter(|_| walls_repeat(d, c)) else { return Ok(vec![]) };
    let shows = |s: u8| [&CEILING, &FLOOR].iter().position(|p| p.shows_on(d, s));
    let mut asked: Vec<u8> = (2..PALETTE_SIZE as u8).filter(|s| shows(*s).is_some() && !stored(c).is_some_and(|x| x.pins.contains(s))).collect();
    if asked.is_empty() {
        return Ok(vec![]);
    }
    let mut whose: HashMap<PartId, Of> = HashMap::new();
    for (k, r) in e.rooms.iter().filter(|(_, r)| look_in(&r.extra).is_some()) {
        whose.extend(r.parts.iter().filter(|p| p.job == OwnedJob::Surfaces && !p.users).filter_map(|p| Some((p.part?, Of::Room(k)))));
    }
    for (k, l) in e.links.iter().filter(|(_, l)| look_in(&l.extra).is_some()) {
        whose.extend(l.parts.iter().filter(|p| p.job == OwnedJob::Steps && !p.users).filter_map(|p| Some((p.part?, Of::Steps(k)))));
    }
    // By slot and part, the faces there. One face of any other part, and the slot is somebody's.
    let mut on: BTreeMap<u8, BTreeMap<PartId, Vec<u32>>> = BTreeMap::new();
    for p in held_parts(d) {
        // A part that can't be read could show any slot.
        let Some(meshes) = meshes_of(p) else { return Ok(vec![]) };
        for (_, m) in meshes {
            if !names_any(m, &asked) {
                continue;
            }
            for f in 0..m.faces() {
                let s = slot_of_face((m, f))?;
                if !asked.contains(&s) {
                    continue;
                }
                if whose.contains_key(&p.id) {
                    on.entry(s).or_default().entry(p.id).or_default().push(f);
                } else {
                    asked.retain(|x| *x != s);
                }
            }
        }
    }
    on.retain(|s, _| asked.contains(s));
    if on.is_empty() {
        return Ok(vec![]);
    }
    let mut plain: Vec<(u8, Plain)> = vec![];
    let mut steps: HashSet<(u8, PartId, u32)> = HashSet::new();
    let parts: BTreeSet<PartId> = on.values().flat_map(|l| l.keys().copied()).collect();
    let mut done: HashSet<&Text> = HashSet::new();
    for id in parts {
        match whose[&id] {
            Of::Room(k) if done.insert(k) => plain.extend(plain_surfaces(d, c, e, k)?),
            Of::Room(_) => {}
            Of::Steps(k) => {
                let owner = owner_of(c, &k.to_string())?;
                let feet = e.links.get(k).and_then(|l| look_in(&l.extra)).map_or(0.0, |l| l.feet);
                let follows = states_of(d, &owner)?.iter().any(|s| s.part == Some(id) && s.state == OwnedState::Follows);
                if let Some(m) = d.parts.held(id).and_then(|p| p.meshes().next()).filter(|_| follows) {
                    let made = |s: u8, f: u32| m.attr(f) == &plain_attr(s)[..] && laid_of(m, f).all(|l| [l.gu, l.gv].iter().all(|g| (length_hypot(g) * feet - 1.0).abs() < 1e-2));
                    steps.extend(on.iter().flat_map(|(s, l)| l.get(&id).into_iter().flatten().filter(|f| made(*s, **f)).map(|f| (*s, id, *f))));
                }
            }
        }
    }
    let made: HashSet<(u8, PartId, u32)> = plain.iter().flat_map(|(s, x)| x.faces.iter().map(|f| (*s, x.part, *f))).chain(steps).collect();
    on.retain(|s, l| l.iter().all(|(id, faces)| faces.iter().all(|f| made.contains(&(*s, *id, *f)))));
    let mut out: Vec<Lent> = on.into_iter().map(|(slot, faces)| Lent { slot, faces, surfaces: vec![] }).collect();
    for (s, x) in plain {
        if let Some(l) = out.iter_mut().find(|l| l.slot == s) {
            l.surfaces.push(x);
        }
    }
    out.sort_by_key(|l| (shows(l.slot), l.slot));
    Ok(out)
}

fn names_any(m: &Mesh, slots: &[u8]) -> bool {
    (0..m.attrs.blocks()).any(|b| decode_face_attr(m.attrs.block(b)).map_or(true, |a| slots.contains(&masked_tex_index(a.tex_index))))
}

/// A room's floors and ceilings that are as Drydock made them, each with the slot of its picture.
fn plain_surfaces(d: &Arc<Design>, c: &Arc<Companion>, e: &RoomsEntry, key: &Text) -> Result<Vec<(u8, Plain)>, SohError> {
    let Some(r) = e.rooms.get(key) else { return Ok(vec![]) };
    let Some(look) = look_now(d, &r.extra, &r.parts) else { return Ok(vec![]) };
    let mut out = vec![];
    for p in room_parts(d, &owner_of(c, &key.to_string())?)?.into_iter().filter(|p| p.follows) {
        for (mark, s) in p.surfaces.into_iter().enumerate().filter(|(_, s)| s.follows && !s.painted) {
            let slot = match s.key.to_string().split(' ').next() {
                Some("floor") => look.floor,
                Some("ceiling") => look.ceiling,
                _ => continue,
            };
            out.push((slot, Plain { room: key.clone(), at: p.at, mark, part: p.part, faces: s.faces }));
        }
    }
    Ok(out)
}

impl Lent {
    /// The ship with this slot's faces on the walls' picture, and the records of it: they stay Drydock's, and what is made of those rooms
    /// next is the same.
    pub(crate) fn given_back(&self, s: &State) -> State {
        let (d, c) = (s.design(), s.companion());
        // A ceiling goes on glowing.
        let bare = |m: &Mesh, f: u32| decode_face_attr(m.attr(f)).map_or_else(|_| plain_attr(WALLS), |a| encode_face_attr(&FaceAttr { self_illumination: a.self_illumination, ..FaceAttr::default() }));
        let mut new: BTreeMap<PartId, Arc<Mesh>> = BTreeMap::new();
        for (id, faces) in &self.faces {
            let Some(m) = d.parts.held(*id).and_then(|p| p.meshes().next()) else { continue };
            let attr: Vec<(u32, Vec<u8>)> = faces.iter().map(|f| (*f, bare(m, *f))).collect();
            let mut c = Columns::of(m);
            c.set_attrs(attr.iter().map(|(f, a)| (*f, &a[..])));
            new.insert(*id, c.finish(Some(m)));
        }
        let looks = |x: &Plain| -> Option<NewLooks> { Some((x.room.clone(), x.at, x.mark, Text::from(looks_of(&some_faces(new.get(&x.part)?, &x.faces))))) };
        let looks: Vec<NewLooks> = self.surfaces.iter().filter_map(looks).collect();
        let parts: Vec<Arc<Part>> = new.into_iter().filter_map(|(id, mesh)| Some(Arc::new(with_mesh(d.parts.held(id)?, mesh)))).collect();
        let laid = LaidAgain { design: replace_parts(d, &parts), looks };
        let c = laid.record(&self.off_the_records(d, c));
        s.with(laid.design, c)
    }

    /// Every room whose floor or ceiling begins on this slot begins on the walls' from now on: another picture comes here.
    fn off_the_records(&self, d: &Design, c: &Arc<Companion>) -> Arc<Companion> {
        let Some(e) = &c.rooms else { return c.clone() };
        let mut next: RoomsEntry = (**e).clone();
        for (k, r) in e.rooms.iter() {
            let (Some(kept), Some(now)) = (look_in(&r.extra), look_now(d, &r.extra, &r.parts)) else { continue };
            let new = RoomLook { floor: if now.floor == self.slot { WALLS } else { kept.floor }, ceiling: if now.ceiling == self.slot { WALLS } else { kept.ceiling }, ..kept };
            if new != kept {
                next.rooms.insert(k.clone(), Arc::new(RoomRecord { extra: with_look(r.extra.clone(), &new), ..(**r).clone() }));
            }
        }
        Arc::new(Companion { rooms: Some(Arc::new(next)), ..(**c).clone() })
    }
}

/// How many slots a ship's faces keep from a new texture: a lent one isn't among them. None when a part can't be read.
pub(crate) fn slots_kept(d: &Arc<Design>, c: Option<&Arc<Companion>>) -> Result<Option<usize>, SohError> {
    let Some(n) = slot_use(d)? else { return Ok(None) };
    let lent = c.map_or(Ok(vec![]), |c| lent_slots(d, c))?;
    Ok(Some(kept_of(&n.iter().map(|n| *n as usize).collect::<Vec<_>>(), &lent)))
}

/// The same from the faces counted by slot. Where no face shows the walls' slot yet, those given back would.
pub(crate) fn kept_of(faces: &[usize], lent: &[Lent]) -> usize {
    faces.iter().filter(|n| **n > 0).count() - lent.len() + usize::from(!lent.is_empty() && faces[usize::from(WALLS)] == 0)
}
