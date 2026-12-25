// SPDX-License-Identifier: MIT
//! What the user did to a room's plain surfaces, handed on when an edit gives the room other parts: rooms joined, a room cut in two, a light
//! area with other pieces. Paint goes onto the surface that stands where the painted one stood. A surface changed by hand stays as the user has
//! it, in the room it stands in, and Drydock makes none in its place. Paint on a surface with nothing in its place goes, and the edit says so.
//!
//! The successor is told by place, never by key: a cut piece's sides are counted anew, and joined rooms' pieces get other numbers.
//!
//! In three steps round the edit's own change of the record: `worn` before it, `hand_on` after it and before `make::remake`, which then finds
//! each part as if it had written it and goes on from there, and `retie` after that.

use super::contents::owners;
use super::extent::{middle_of, part_bounds};
use super::make::{light_settings, some_faces, surfaces_wanted};
use super::shape::{listed, ROUND_WALL_FT};
use super::surfaces::corners_moved;
use super::uses::attach;
use super::work::Work;
use crate::build::hull::kernel::{closest_on_tri, corner_of};
use crate::build::hull::regions::field_corner;
use crate::build::room_owned::{laid_of, looks_of, matches_written, put_with_looks, room_parts, settings_text, written_of, Laid, WantedPart};
use crate::build::rooms::part_of_faces;
use crate::companion::{OwnedJob, OwnedPart, RoomUse, SurfaceMark, Text};
use crate::format::errors::SohError;
use crate::format::part_types::ROOM;
use crate::format::parts::{Part, PartHeader, PartId};
use crate::geometry::normals::flat_normals;
use crate::geometry::rasterise::{mesh_tris, tri_normal};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::change::ChangeEvent;
use crate::model::commands::{duplicate_part, replace_parts};
use crate::model::mat4::{apply_point, identity, invert_affine, Mat4};
use crate::model::transform::transform_faces;
use crate::vec3::{cross, distance, dot, length, lerp, sub, Vec3};
use std::collections::HashSet;
use std::sync::Arc;

/// A new surface stands where an old one stood when the middle of one of its triangles is this near it and looks the same way.
const SAME_PLACE_FT: f64 = 0.02;
/// How far off a wall what hangs on it may be and still be tied to it again.
const TIED_FT: f64 = 3.0;

type Tri = [Vec3; 3];

/// A Room part of Drydock's as the user left it, in the ship.
pub(super) struct Worn {
    room: Text,
    name: Text,
    part: PartId,
    key: Text,
    /// All of it is the user's: other settings, or no surface as Drydock made it.
    whole: bool,
    paint: Vec<(Text, Arc<Mesh>)>,
    /// The surfaces changed by hand, by key.
    changed: Vec<Text>,
    /// Where the surfaces changed by hand would stand, had nobody touched them.
    claims: Vec<Vec<Tri>>,
    /// The surfaces that take over from others wherever they lie, by old and new key.
    moved: Vec<(String, String)>,
    /// The user's own faces.
    users: Option<Arc<Mesh>>,
}

/// What `hand_on` leaves to be done.
#[derive(Default)]
pub(super) struct Left {
    /// The painted surfaces with nothing in their place, by name.
    pub gone: Vec<String>,
    untied: Vec<RoomUse>,
}

impl Worn {
    /// What of it goes with a room that is deleted, in words: the paint, and with `all` the surfaces changed by hand.
    pub(super) fn lost(&self, all: bool) -> Vec<String> {
        let paint = self.paint.iter().map(|p| format!("the paint on {}", p.0));
        let theirs = self.changed.iter().filter(|_| all).map(|k| format!("{k}, which was changed by hand"));
        paint.chain(theirs).collect()
    }

    /// Has these surfaces take over from others that lie elsewhere (sides.rs `Sides::moved`), by old and new key.
    pub(super) fn moving(self, moved: &[(String, String)]) -> Worn {
        Worn { moved: moved.to_vec(), ..self }
    }

    /// The same after its room was scaled by `m`, in the ship. The user's own faces keep their size.
    pub(super) fn scaled(self, m: &Mat4) -> Result<Worn, SohError> {
        let paint = self.paint.iter().map(|(k, x)| Ok((k.clone(), transform_faces(x, m)?))).collect::<Result<_, SohError>>()?;
        let claims = self.claims.iter().map(|l| l.iter().map(|t| t.map(|p| apply_point(m, &p))).collect()).collect();
        Ok(Worn { paint, claims, ..self })
    }
}

fn tris_of(m: &Arc<Mesh>) -> Vec<Tri> {
    mesh_tris(m).collect()
}

/// The Room parts of these rooms, when the user painted or changed any surface of them or hung something on one; none otherwise, and the
/// edit makes its parts as it always does.
pub(super) fn worn(w: &Work, rooms: &[Text]) -> Result<Vec<Worn>, SohError> {
    let mut out = vec![];
    let mut touched = false;
    for k in rooms {
        let r = w.room(k)?;
        if !r.parts.iter().any(|p| p.job == OwnedJob::Surfaces && p.surfaces.is_some()) {
            continue;
        }
        let o = w.owner(k)?;
        let parts = room_parts(w.design(), &o)?;
        let changed = |p: &crate::build::room_owned::RoomPart| !p.follows || !p.users.is_empty() || p.surfaces.iter().any(|s| !s.follows);
        let was = if parts.iter().any(changed) { surfaces_wanted(w, k, &r)? } else { vec![] };
        for p in parts {
            let Some(mesh) = w.design().parts.held(p.part).and_then(|x| x.meshes().next()) else { continue };
            let hung = || w.rooms().rooms.values().any(|r| r.uses.iter().any(|u| u.to == p.part));
            touched = touched || changed(&p) || p.surfaces.iter().any(|s| s.painted) || hung();
            let place = |key: &Text| -> Result<Option<Vec<Tri>>, SohError> {
                for x in &was {
                    if let (Some(faces), Some(of)) = (&x.faces, x.surfaces.as_ref().and_then(|s| s.get(&key.to_string()))) {
                        return Ok(Some(tris_of(&transform_faces(&some_faces(faces, of), &o.frame)?)));
                    }
                }
                Ok(None)
            };
            let mut claims = vec![];
            for s in p.surfaces.iter().filter(|s| !s.follows) {
                if let Some(c) = place(&s.key)? {
                    claims.push(c);
                }
            }
            out.push(Worn {
                room: k.clone(),
                name: r.name.clone(),
                part: p.part,
                key: o.parts[p.at].key.clone(),
                whole: !p.follows,
                paint: p.surfaces.iter().filter(|s| s.follows && s.painted).map(|s| (s.key.clone(), some_faces(mesh, &s.faces))).collect(),
                changed: p.surfaces.iter().filter(|s| !s.follows).map(|s| s.key.clone()).collect(),
                claims,
                moved: vec![],
                users: (!p.users.is_empty()).then(|| some_faces(mesh, &p.users)),
            });
        }
    }
    Ok(if touched { out } else { vec![] })
}

/// Takes the parts out of their rooms' lists, so that nothing makes them again or takes them away before `hand_on`.
pub(super) fn take_off(w: &mut Work, worn: &[Worn]) {
    for x in worn {
        if let Some(r) = w.rooms().rooms.get(&x.room) {
            let parts = without(&r.parts, worn);
            w.set_owned(&x.room, parts);
        }
    }
}

pub(super) fn without(parts: &[OwnedPart], worn: &[Worn]) -> Vec<OwnedPart> {
    parts.iter().filter(|p| !(p.job == OwnedJob::Surfaces && worn.iter().any(|x| p.part == Some(x.part)))).cloned().collect()
}

/// A plain surface a room is to have, in the room and in the ship.
struct Goal {
    key: String,
    own: Arc<Mesh>,
    ship: Arc<Mesh>,
    /// The painted surfaces in whose place it stands, by part and place in its list.
    paint: Vec<(usize, usize)>,
    /// The parts with a surface changed by hand in its place.
    claimed: Vec<usize>,
}

/// The middles of a surface's triangles, each with the way it faces.
fn middles_of(m: &Arc<Mesh>) -> Vec<(Vec3, Vec3)> {
    mesh_tris(m).map(|t| (std::array::from_fn(|j| (t[0][j] + t[1][j] + t[2][j]) / 3.0), tri_normal(&t))).collect()
}

/// Whether surface `now` takes over from `was`, by the names of the sides they are of.
fn takes_over(moved: &[(String, String)], was: &Text, now: &str) -> bool {
    moved.iter().any(|(from, to)| *was == *from.as_str() && *to == now)
}

fn stands_at(mids: &[(Vec3, Vec3)], old: &[Tri]) -> bool {
    // A curved wall cut anew has its flat stretches elsewhere on the curve, by no more than they are off it.
    let curved = old.iter().any(|t| dot(&tri_normal(t), &tri_normal(&old[0])) < 1.0 - 1e-4);
    let off = if curved { SAME_PLACE_FT + ROUND_WALL_FT } else { SAME_PLACE_FT };
    mids.iter().any(|(p, n)| old.iter().any(|t| dot(&tri_normal(t), n) > 0.9 && distance(&closest_on_tri(p, t), p) <= off))
}

/// Gives the rooms there are now what `worn` has: their Room parts are put in the record with the paint and the user's own faces on them.
/// `place` says which of the rooms a place in the ship is in; `groups` are the names of those whose parts have to take another.
pub(super) fn hand_on(w: &mut Work, worn: &[Worn], rooms: &[Text], place: &dyn Fn(&Vec3) -> usize, groups: &[Option<Text>]) -> Result<Left, SohError> {
    if worn.is_empty() {
        return Ok(Left::default());
    }
    take_off(w, worn);
    let mut found: Vec<Vec<HashSet<usize>>> = worn.iter().map(|x| vec![HashSet::new(); x.paint.len()]).collect();
    let mut wanted: Vec<Vec<(WantedPart, Vec<Goal>)>> = vec![];
    let paints: Vec<Vec<Vec<Tri>>> = worn.iter().map(|x| x.paint.iter().map(|p| tris_of(&p.1)).collect()).collect();
    for (i, k) in rooms.iter().enumerate() {
        let r = w.room(k)?;
        let mut parts = vec![];
        for x in surfaces_wanted(w, k, &r)?.into_iter().filter(|x| x.job == OwnedJob::Surfaces) {
            let (Some(faces), Some(of)) = (&x.faces, &x.surfaces) else { continue };
            let mut goals = vec![];
            for (key, of) in of.iter() {
                let own = some_faces(faces, of);
                let ship = transform_faces(&own, &r.frame)?;
                let mids = middles_of(&ship);
                let mut goal = Goal { key: key.clone(), own, ship, paint: vec![], claimed: vec![] };
                for (n, x) in worn.iter().enumerate() {
                    for m in (0..paints[n].len()).filter(|m| stands_at(&mids, &paints[n][*m]) || takes_over(&x.moved, &x.paint[*m].0, key)) {
                        found[n][m].insert(i);
                        goal.paint.push((n, m));
                    }
                    if x.claims.iter().any(|c| stands_at(&mids, c)) {
                        goal.claimed.push(n);
                    }
                }
                goals.push(goal);
            }
            if !goals.is_empty() {
                parts.push((x.clone(), goals));
            }
        }
        wanted.push(parts);
    }

    // The user's own faces, each in the room it stands in; a part that is all theirs stays one, with its settings.
    let mut loose: Vec<Vec<Arc<Mesh>>> = vec![vec![]; rooms.len()];
    let mut wholes: Vec<Vec<PartId>> = vec![vec![]; rooms.len()];
    for x in worn {
        let Some(m) = &x.users else { continue };
        let mut by: Vec<Vec<u32>> = vec![vec![]; rooms.len()];
        for f in 0..m.faces() {
            let all = m.shape.pos.view().iter_of(m.corners(f));
            let n = all.len() as f64;
            let mid = all.fold([0.0; 3], |a: Vec3, p| std::array::from_fn(|j| a[j] + p[j] / n));
            by[place(&mid).min(rooms.len() - 1)].push(f);
        }
        let mut kept = false;
        for (i, of) in by.iter().enumerate().filter(|(_, of)| !of.is_empty()) {
            let faces = some_faces(m, of);
            if !x.whole {
                loose[i].push(faces);
                continue;
            }
            let id = if std::mem::replace(&mut kept, true) {
                let (d, told) = duplicate_part(w.design(), x.part, None)?;
                let Some(id) = told.ids.as_ref().and_then(|t| t.added.first().copied()) else { continue };
                w.after(d, &told)?;
                w.made_from(id, x.part, &identity());
                id
            } else {
                x.part
            };
            if of.len() < m.faces() as usize {
                w.replace_faces(id, &faces)?;
            }
            if let Some(g) = groups.get(i).and_then(Option::as_ref) {
                in_group(w, id, g)?;
            }
            wholes[i].push(id);
        }
    }

    let mut used: HashSet<PartId> = worn.iter().filter(|x| x.whole).map(|x| x.part).collect();
    for (i, k) in rooms.iter().enumerate() {
        let r = w.room(k)?;
        let to_room = invert_affine(&r.frame)?;
        let had = |key: &str| worn.iter().find(|x| x.room == *k && !x.whole && x.key == *key).map(|x| x.part);
        let mut entries: Vec<OwnedPart> = vec![];
        // The user's faces go into the part that would have had the surface there, else the first.
        let first = wanted[i].iter().position(|(_, goals)| goals.iter().any(|g| g.claimed.iter().any(|n| !worn[*n].whole))).unwrap_or(0);
        for (n, (x, goals)) in wanted[i].iter().enumerate() {
            let mine: Vec<Arc<Mesh>> = if n == first { std::mem::take(&mut loose[i]) } else { vec![] };
            if had(&x.key).is_none() && mine.is_empty() && goals.iter().all(|g| g.paint.is_empty() && g.claimed.is_empty()) {
                continue;
            }
            let mark = |g: &Goal, users: bool| SurfaceMark { key: g.key.as_str().into(), users, written: Arc::new(written_of(&g.own, &identity())), looks: looks_of(&g.own).into() };
            let mut theirs = goals.iter().any(|g| g.claimed.is_empty()) || !mine.is_empty();
            if !theirs {
                if let Some(id) = wholes[i].pop() {
                    let marks = goals.iter().map(|g| mark(g, true)).collect();
                    entries.push(OwnedPart { part: Some(id), job: OwnedJob::Surfaces, key: x.key.as_str().into(), users: true, written: None, settings: Text::from(""), surfaces: Some(Arc::new(marks)) });
                    continue;
                }
                // The user took every face away: with none to keep, the surfaces are Drydock's again.
            }
            let mut b = MeshBuilder::new(0, 0);
            let mut marks = vec![];
            for g in goals {
                let users = theirs && !g.claimed.is_empty();
                if !users {
                    let of: Vec<&Arc<Mesh>> = g.paint.iter().map(|(n, m)| &worn[*n].paint[*m].1).collect();
                    let faces = if of.is_empty() { g.ship.clone() } else { wear(&g.ship, &of)? };
                    b.copy_faces(&faces, 0..faces.faces());
                }
                marks.push(mark(g, users));
            }
            theirs = marks.iter().all(|m| m.users);
            for m in &mine {
                b.copy_faces(m, 0..m.faces());
            }
            let id = put(w, had(&x.key), &b.finish(None), x)?;
            used.insert(id);
            entries.push(entry(w, id, x, marks, theirs, &to_room));
        }
        if !loose[i].is_empty() {
            // A room without plain surfaces: its light's part has them.
            let l = &r.light[0];
            let x = WantedPart { job: OwnedJob::Surfaces, key: "a1".to_owned(), ty: ROOM, faces: None, ends: None, facing: None, group: l.group.to_string(), settings: light_settings(l), surfaces: None };
            let mut b = MeshBuilder::new(0, 0);
            for m in &loose[i] {
                b.copy_faces(m, 0..m.faces());
            }
            let id = put(w, had("a1"), &b.finish(None), &x)?;
            used.insert(id);
            entries.push(entry(w, id, &x, vec![], true, &to_room));
        }
        for id in &wholes[i] {
            used.insert(*id);
            entries.push(OwnedPart { part: Some(*id), job: OwnedJob::Surfaces, key: format!("yours {id}").into(), users: true, written: None, settings: Text::from(""), surfaces: None });
        }
        if !entries.is_empty() {
            let mut parts = w.room(k)?.parts.clone();
            parts.extend(entries);
            parts.sort_by_key(|p| p.job as u8);
            w.set_owned(k, parts);
        }
    }

    let off: Vec<PartId> = worn.iter().map(|x| x.part).filter(|id| !used.contains(id)).collect();
    let mut left = Left { gone: vec![], untied: untie(w, &|u, _| off.contains(&u.to)) };
    for id in off {
        w.delete(id)?;
    }
    let many = worn.iter().any(|x| x.room != worn[0].room);
    for (x, found) in worn.iter().zip(&found) {
        for ((key, _), _) in x.paint.iter().zip(found).filter(|(_, at)| at.is_empty()) {
            left.gone.push(if many { format!("{key} of {}", x.name) } else { key.to_string() });
        }
    }
    Ok(left)
}

/// The record's entry for a Room part just put together. One with nothing but the user's faces says so by an empty `written`
/// (build/room_owned.rs `is_leftover`).
fn entry(w: &Work, id: PartId, x: &WantedPart, marks: Vec<SurfaceMark>, theirs: bool, to_room: &crate::model::mat4::Mat4) -> OwnedPart {
    let settings = w.design().parts.held(id).map_or_else(String::new, |p| settings_text(p, to_room));
    OwnedPart { part: Some(id), job: OwnedJob::Surfaces, key: x.key.as_str().into(), users: false, written: theirs.then(Arc::default), settings: settings.into(), surfaces: Some(Arc::new(marks)) }
}

/// Puts faces in the part a room has, or in a new one as `x` says.
fn put(w: &mut Work, id: Option<PartId>, faces: &Arc<Mesh>, x: &WantedPart) -> Result<PartId, SohError> {
    if let Some(id) = id {
        w.replace_faces(id, faces)?;
        return Ok(id);
    }
    let part = part_of_faces(w.design(), ROOM, faces, &x.settings, Some(&x.group))?;
    w.add(&part)
}

pub(super) fn in_group(w: &mut Work, id: PartId, group: &Text) -> Result<(), SohError> {
    let Some(p) = w.design().parts.held(id) else { return Ok(()) };
    let next: Arc<Part> = Arc::new(p.with_header(PartHeader { group: Some(group.to_units().into()), ..p.header.clone() }));
    let design = replace_parts(w.design(), &[next]);
    w.after(design, &ChangeEvent::parts(vec![], vec![], vec![id]))
}

/// What hangs on the walls of a room whose sides are numbered anew: the walls' corners are others, so a place taken from them says nothing.
/// It stays where it is, and `retie` ties it to the wall it is at.
pub(super) fn untie_walls(w: &mut Work, left: &mut Left, room: &Text) -> Result<(), SohError> {
    let walls: HashSet<PartId> = w.room(room)?.parts.iter().filter(|p| p.job == OwnedJob::Surfaces).filter_map(|p| p.part).collect();
    left.untied.extend(untie(w, &|u, _| walls.contains(&u.to)));
    Ok(())
}

/// Takes the uses `is` names out of the record, to be tied again.
fn untie(w: &mut Work, is: &dyn Fn(&RoomUse, &Text) -> bool) -> Vec<RoomUse> {
    let mut out = vec![];
    for (k, r) in w.rooms().rooms.iter() {
        if r.uses.iter().any(|u| is(u, k)) {
            let (off, uses) = r.uses.iter().cloned().partition(|u| is(u, k));
            let off: Vec<RoomUse> = off;
            out.extend(off);
            w.set_room(k, crate::companion::RoomRecord { uses, ..(**r).clone() });
        }
    }
    out
}

/// Once the rooms' parts are made: says what paint went, and ties what hung on a part that went, or on a wall that is another room's now, to
/// the wall it hangs on.
pub(super) fn retie(w: &mut Work, left: Left, rooms: &[Text]) -> Result<(), SohError> {
    say_gone(w, &left.gone);
    let mut all = left.untied;
    // On a wall of one of these rooms, and in another of them.
    let walls: Vec<(PartId, Text)> = rooms.iter().filter_map(|k| Some((k, w.room(k).ok()?))).flat_map(|(k, r)| r.parts.iter().filter(|p| p.job == OwnedJob::Surfaces).filter_map(|p| Some((p.part?, k.clone()))).collect::<Vec<_>>()).collect();
    all.extend(untie(w, &|u, k| walls.iter().any(|(id, of)| *id == u.to && of != k)));
    for u in all {
        let Some(at) = w.design().parts.held(u.part).and_then(|p| part_bounds(p)).map(|b| middle_of(&b)) else { continue };
        let room = owners(w.design(), w.companion())?.get(&u.part).map(|x| x.0.clone());
        let near = |id: PartId| w.design().parts.held(id).into_iter().flat_map(|p| p.meshes()).flat_map(|m| mesh_tris(m)).map(|t| distance(&closest_on_tri(&at, &t), &at)).fold(f64::INFINITY, f64::min);
        let best = walls.iter().filter(|x| Some(&x.1) == room.as_ref()).map(|x| (near(x.0), x)).filter(|x| x.0 <= TIED_FT).min_by(|a, b| a.0.total_cmp(&b.0));
        match best {
            Some((_, (to, k))) => attach(w, k, u.part, *to)?,
            None => w.note(super::work::not_attached(w.design(), &[u.part])),
        }
    }
    Ok(())
}

/// Says that painted surfaces are gone. A draft for the owner's text pass.
pub(super) fn say_gone(w: &mut Work, gone: &[String]) {
    if !gone.is_empty() {
        let (is, its, them) = if gone.len() == 1 { ("isn't", "its", "it") } else { ("aren't", "their", "them") };
        w.note(format!("The paint on {} is gone: {} there any more, and {its} paint went with {them}. Undo brings it back.", listed(gone), if gone.len() == 1 { format!("that surface {is}") } else { format!("those surfaces {is}") }));
    }
}

// ------------------------------------------------------------------ paint on another shape

/// A surface in the looks of the ones that stood there: those very faces when it has their shape, those faces cut to it when they cover it,
/// and where they leave a gap, as a door that went does, the paint beside it. Else its own faces in the paint nearest each. All in one frame.
pub(super) fn wear(goal: &Arc<Mesh>, of: &[&Arc<Mesh>]) -> Result<Arc<Mesh>, SohError> {
    let written = written_of(goal, &identity());
    let same = |m: &Arc<Mesh>| matches_written(m, &identity(), &written);
    if let [one] = of {
        if same(one) {
            return Ok((*one).clone());
        }
    }
    let cut = cut_to(goal, of);
    if cut.faces() > 0 && same(&cut) {
        return Ok(cut);
    }
    // A wall that is longer or higher than it was, as when the one beside it went.
    if let [one] = of {
        if let Some(moved) = corners_moved(&written_of(one, &identity()), &written) {
            return super::surfaces::carry_surface(one, goal, &moved);
        }
    }
    if cut.faces() > 0 {
        let whole = filled_up(goal, of, &cut);
        if same(&whole) {
            return Ok(whole);
        }
    }
    let mut b = MeshBuilder::new(0, 0);
    // One mesh for them all, since a face takes its paint by its number there.
    let mut all = MeshBuilder::new(0, 0);
    for m in of {
        all.copy_faces(m, 0..m.faces());
    }
    let all = all.finish(None);
    let laid: Vec<_> = (0..all.faces()).flat_map(|f| laid_of(&all, f)).collect();
    (0..goal.faces()).for_each(|f| put_with_looks(&mut b, goal, f, &laid, &all));
    Ok(flat_normals(&b.finish(None)))
}

/// The parts of painted faces that lie in a surface.
fn cut_to(goal: &Arc<Mesh>, of: &[&Arc<Mesh>]) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(0, 0);
    for f in 0..goal.faces() {
        for shape in outlines(goal, f) {
            let n = tri_normal(&[shape[0], shape[1], shape[2]]);
            for m in of {
                for g in 0..m.faces() {
                    let first = b.faces();
                    for l in laid_of(m, g).filter(|l| dot(&tri_normal(&l.tri), &n) > 1.0 - 1e-6 && dot(&sub(&l.tri[0], &shape[0]), &n).abs() < 0.005) {
                        let mut ring: Vec<Vec3> = l.tri.to_vec();
                        for (i, p) in shape.iter().enumerate() {
                            let inward = cross_in(p, &shape[(i + 1) % shape.len()], &n);
                            ring = half(&ring, p, &inward);
                        }
                        for i in 1..ring.len().saturating_sub(1) {
                            let t = [ring[0], ring[i], ring[i + 1]];
                            if length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) < 1e-9 {
                                continue;
                            }
                            let from = [0, 1, 2].map(|k| corner_of(m, l.at * 3 + k));
                            for p in &t {
                                let e = sub(p, &l.tri[0]);
                                b.corner(*p, n, [l.uv0[0] + dot(&e, &l.gu), l.uv0[1] + dot(&e, &l.gv)], &field_corner(&from, p).extra);
                            }
                            b.face(1, m.attr(g), &[], None);
                        }
                    }
                    if b.faces() > first {
                        b.pieces_in(first..b.faces(), m, g);
                    }
                }
            }
        }
    }
    b.finish(None)
}

/// The least area, and the least width, of a piece that counts.
const CRUMB_FT2: f64 = 1e-7;
const CRUMB_FT: f64 = 1e-3;

fn area(ring: &[Vec3]) -> f64 {
    if ring.len() < 3 { 0.0 } else { length(&crate::vec3::newell(ring)) / 2.0 }
}

/// `cut`, what painted faces cover of a surface, with the rest of the surface in the paint nearest to it. The rest is cut level, or upright,
/// where the edge of a color ends at it, so that a stripe goes on across a door that was filled in.
fn filled_up(goal: &Arc<Mesh>, of: &[&Arc<Mesh>], cut: &Arc<Mesh>) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(0, 0);
    b.copy_faces(cut, 0..cut.faces());
    for f in 0..goal.faces() {
        for shape in outlines(goal, f) {
            let n = tri_normal(&[shape[0], shape[1], shape[2]]);
            let flat = |l: &Laid| dot(&tri_normal(&l.tri), &n) > 1.0 - 1e-6 && dot(&sub(&l.tri[0], &shape[0]), &n).abs() < 0.005;
            let old: Vec<(&Arc<Mesh>, Laid)> = of.iter().flat_map(|m| (0..m.faces()).flat_map(|g| laid_of(m, g)).filter(|l| flat(l)).map(|l| (*m, l)).collect::<Vec<_>>()).collect();
            let mut rest = vec![shape.clone()];
            for (_, l) in &old {
                rest = rest.into_iter().flat_map(|r| outside(r, &l.tri, &n)).collect();
            }
            let wide = |r: &Vec<Vec3>| {
                let long = (0..r.len()).map(|i| distance(&r[i], &r[(i + 1) % r.len()])).fold(0.0, f64::max);
                area(r) > CRUMB_FT * long
            };
            rest.retain(wide);
            for way in super::surfaces::texture_axes(&n) {
                rest = across(rest, &old, &way);
            }
            for r in rest {
                let mid: Vec3 = std::array::from_fn(|k| r.iter().map(|p| p[k]).sum::<f64>() / r.len() as f64);
                let Some((m, l)) = old.iter().min_by(|x, y| distance(&closest_on_tri(&mid, &x.1.tri), &mid).total_cmp(&distance(&closest_on_tri(&mid, &y.1.tri), &mid))) else { continue };
                let from = [0, 1, 2].map(|k| corner_of(m, l.at * 3 + k));
                let first = b.faces();
                for i in 1..r.len() - 1 {
                    let t = [r[0], r[i], r[i + 1]];
                    if area(&t) < CRUMB_FT2 {
                        continue;
                    }
                    for p in &t {
                        let e = sub(p, &l.tri[0]);
                        // Its glow is what there was at the nearest place, not what a slope of it would come to farther on.
                        b.corner(*p, n, [l.uv0[0] + dot(&e, &l.gu), l.uv0[1] + dot(&e, &l.gv)], &field_corner(&from, &closest_on_tri(p, &l.tri)).extra);
                    }
                    b.face(1, m.attr(l.face), &[], None);
                }
                if b.faces() > first + 1 {
                    b.one_face(first..b.faces());
                }
            }
        }
    }
    b.finish(None)
}

/// What of a flat convex ring lies outside a triangle in its plane, in convex pieces.
fn outside(ring: Vec<Vec3>, t: &Tri, n: &Vec3) -> Vec<Vec<Vec3>> {
    let sides = [0, 1, 2].map(|i| (t[i], cross_in(&t[i], &t[(i + 1) % 3], n)));
    let within = sides.iter().fold(ring.clone(), |r, (p, inward)| half(&r, p, inward));
    if area(&within) < CRUMB_FT2 {
        return vec![ring];
    }
    let (mut out, mut left) = (vec![], ring);
    for (p, inward) in &sides {
        let off = half(&left, p, &inward.map(|x| -x));
        if area(&off) >= CRUMB_FT2 {
            out.push(off);
        }
        left = half(&left, p, inward);
    }
    out
}

/// Flat rings cut square to `way` where a corner of the old faces lies on a side of one that runs along it: there an edge of a color may end.
fn across(rings: Vec<Vec<Vec3>>, old: &[(&Arc<Mesh>, Laid)], way: &Vec3) -> Vec<Vec<Vec3>> {
    let mut at: Vec<Vec3> = vec![];
    for r in &rings {
        for i in 0..r.len() {
            let (p, q) = (r[i], r[(i + 1) % r.len()]);
            let d = sub(&q, &p);
            let long = length(&d);
            if long < CRUMB_FT || dot(&d, way).abs() < 0.7 * long {
                continue;
            }
            for c in old.iter().flat_map(|x| x.1.tri) {
                let t = dot(&sub(&c, &p), &d) / long;
                let on = t > CRUMB_FT && t < long - CRUMB_FT && distance(&c, &lerp(&p, &q, t / long)) < CRUMB_FT;
                if on && !at.iter().any(|x| dot(&sub(x, &c), way).abs() < CRUMB_FT) {
                    at.push(c);
                }
            }
        }
    }
    at.iter().fold(rings, |l, c| {
        let two = |r: Vec<Vec3>| [half(&r, c, way), half(&r, c, &way.map(|x| -x))].into_iter().filter(|x| area(x) >= CRUMB_FT2).collect::<Vec<_>>();
        l.into_iter().flat_map(two).collect()
    })
}

/// The way into a flat shape from its side `a` to `b`, whose front `n` points out of (the triangles are wound as `tri_normal` reads them).
fn cross_in(a: &Vec3, b: &Vec3, n: &Vec3) -> Vec3 {
    let c = cross(&sub(b, a), n);
    let l = length(&c);
    c.map(|x| if l > 0.0 { x / l } else { 0.0 })
}

/// What of a flat ring lies on the side of a line that `inward` points to.
fn half(ring: &[Vec3], on: &Vec3, inward: &Vec3) -> Vec<Vec3> {
    let far = |p: &Vec3| dot(&sub(p, on), inward);
    let mut out = vec![];
    for (i, p) in ring.iter().enumerate() {
        let q = &ring[(i + 1) % ring.len()];
        let (a, b) = (far(p), far(q));
        // A hair off is on it: a side that lies along the cut stays whole.
        const HAIR: f64 = 1e-7;
        if a >= -HAIR {
            out.push(*p);
        }
        if (a > HAIR && b < -HAIR) || (a < -HAIR && b > HAIR) {
            // From the same end always, so that two faces along one side are cut at the same place.
            let (p, q, a, b) = if (p[0], p[1], p[2]) < (q[0], q[1], q[2]) { (p, q, a, b) } else { (q, p, b, a) };
            out.push(lerp(p, q, a / (a - b)));
        }
    }
    out
}

/// A face as one outline where its triangles make a convex one, else its triangles: a wall's diagonal needn't cut a stripe on it.
fn outlines(m: &Arc<Mesh>, f: u32) -> Vec<Vec<Vec3>> {
    let tris: Vec<Tri> = m.shape.pos.view().tris_of(m.tris(f)).map(|t| t.map(|p| *p)).collect();
    if let [a, b] = &tris[..] {
        for i in 0..3 {
            let (p, q) = (a[i], a[(i + 1) % 3]);
            // The side of the first that the second has the other way round.
            if let Some(j) = (0..3).find(|j| b[*j] == q && b[(j + 1) % 3] == p) {
                let four = vec![p, b[(j + 2) % 3], q, a[(i + 2) % 3]];
                let n = tri_normal(a);
                let bends = (0..4).all(|k| dot(&cross_in(&four[k], &four[(k + 1) % 4], &n), &sub(&four[(k + 2) % 4], &four[(k + 1) % 4])) > 1e-9);
                if bends {
                    return vec![four];
                }
            }
        }
    }
    tris.into_iter().map(|t| t.to_vec()).collect()
}
