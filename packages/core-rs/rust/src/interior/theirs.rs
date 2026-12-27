// SPDX-License-Identifier: MIT
//! Doors of a ship that was made without Drydock, kept track of with the rooms they join (read.rs `adopt_joints`). Such a door is right as it
//! is: it stands in walls that Drydock's measures weren't made for, and its doorway and path are the user's. So whether it still joins
//! its rooms is asked of what it does, and never of Drydock's own rules: beside it, on either side, people are in the walked space of the room there. That
//! is also how it was found. Nothing is made for it that the user didn't ask for, and no wall is cut.

use super::contents::RoomSpace;
use super::extent::{refuse, walked_space};
use super::keep::made_of;
use super::moves::piece_by;
use super::read::pieces_of_void;
use super::runs::run_of_shell;
use super::shape::{ceiling_at, floor_at, pieces_of, shells_of, walked_shells, Shell, ShellOptions};
use super::slabs::{slab_between, Walk, SHARED_FT};
use super::work::Work;
use crate::build::path_frames::{col, frame_of};
use crate::build::new_part::void_faces;
use crate::build::room_owned::{owned_states, OwnedState, WantedPart};
use crate::companion::{Companion, Gap, GapReason, LinkEnd, OwnedJob, OwnedPart, Piece, RoomLink, RoomLinkKind, RoomRecord, Space, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::DOOR;
use crate::format::parts::{Part, PartBody, PartHeader, PartId};
use crate::geometry::leaf_frame::{leaf_frame, LeafFrame};
use crate::geometry::rasterise::mesh_tris;
use crate::geometry::voids::is_inside_stored_faces;
use crate::mesh::Mesh;
use crate::model::change::ChangeEvent;
use crate::model::commands::{duplicate_part, replace_parts};
use crate::model::mat4::{apply_point, identity, invert_affine, multiply, Mat4};
use crate::model::state_parts::DOOR_CLOSED;
use crate::model::transform::transform_faces;
use crate::vec3::{add_scaled, box_of, cross, distance, dot, length, sub, Vec3};
use std::sync::Arc;

/// How far off a leaf's face people are looked for on either side.
const BESIDE_FT: [f64; 3] = [1.5, 2.5, 3.5];

/// Whether a link's door came with the ship. One Drydock made, or was told to use for a joint of its own, rides with the link (keep.rs Held).
pub(super) fn is_theirs(l: &RoomLink) -> bool {
    l.kind == RoomLinkKind::Door && l.part.is_some_and(|id| made_of(l).held.iter().all(|h| h.part != id)) && l.parts.iter().any(is_users)
}

/// A part of the ship as it was found, not one Drydock wrote.
pub(super) fn is_users(p: &OwnedPart) -> bool {
    p.users && p.written.is_none() && p.surfaces.is_none()
}

/// The room's walked parts that the user made or changed: a remake leaves them as they are.
pub(super) fn users_walked(w: &Work, key: &Text) -> Result<Vec<PartId>, SohError> {
    users_walked_in(w.design(), w.companion(), key)
}

pub(super) fn users_walked_in(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Vec<PartId>, SohError> {
    let all = owned_states(d, c, &key.to_string())?;
    Ok(all.iter().filter(|x| x.job == OwnedJob::Walked && matches!(x.state, OwnedState::NotMadeHere | OwnedState::Edited)).filter_map(|x| x.part).collect())
}

/// How far a part's corner may be from its drawing's.
const SAME_CORNER_FT: f64 = 0.01;

/// The walked space of a room's record where it is drawn, as pieces or as a run: what the user's own walked parts can be compared with.
fn is_drawn(r: &RoomRecord) -> bool {
    matches!(walked_space(r), Some(Space::Pieces(_) | Space::Run(_)))
}

/// The walked parts made elsewhere that no longer fit their room: the record has another shape than the walked parts together, in plan or in height. Such a part goes
/// along with its room and is never reshaped (the design, section 5.3), so the room's own check and the edit's answer say it. Empty when they fit.
pub(super) fn outgrown_walked<'a>(d: &Arc<Design>, r: &'a Arc<RoomRecord>) -> Result<Vec<&'a OwnedPart>, SohError> {
    let walked = || r.parts.iter().filter(|p| p.job == OwnedJob::Walked && p.part.is_some_and(|id| d.parts.held(id).is_some()));
    let own: Vec<&OwnedPart> = walked().filter(|p| is_users(p)).collect();
    if own.is_empty() || !is_drawn(r) {
        return Ok(vec![]);
    }
    let to_room = invert_affine(&r.frame)?;
    let there = walked().filter_map(|p| d.parts.held(p.part?)).flat_map(|p| p.meshes()).map(|m| transform_faces(m, &to_room)).collect::<Result<Vec<_>, _>>()?;
    let drawn = drawn_faces(r)?;
    let round = |l: &[Arc<Mesh>]| box_of(l.iter().flat_map(|m| m.shape.pos.view().iter()));
    let (Some(a), Some(b)) = (round(&there), round(&drawn)) else { return Ok(vec![]) };
    let one_box = (0..3).all(|k| (a.min[k] - b.min[k]).abs() <= FITS_FT && (a.max[k] - b.max[k]).abs() <= FITS_FT);
    let fits = one_box && (same_space(&there, &drawn) || as_read(d, r)?.is_some_and(|read| same_space(&read, &drawn)));
    Ok(if fits { vec![] } else { own })
}

fn drawn_faces(r: &Arc<RoomRecord>) -> Result<Vec<Arc<Mesh>>, SohError> {
    Ok(shells_of(r)?.shells.iter().map(|s| s.faces.clone()).collect())
}

/// The outline or the corridor's path that walked parts of a room stand for together, in its frame; None when one has none on the room's up.
pub(super) fn space_of_parts(d: &Arc<Design>, r: &RoomRecord, ids: &[PartId]) -> Result<Option<Space>, SohError> {
    let to_room = invert_affine(&r.frame)?;
    if matches!(r.seen, Space::Run(_)) {
        let [id] = ids else { return Ok(None) };
        let faces = d.parts.held(*id).and_then(|p| p.meshes().next()).map(|m| transform_faces(m, &to_room)).transpose()?;
        return Ok(faces.and_then(|faces| run_of_shell(&Shell { key: "run".to_owned(), faces })).map(Space::Run));
    }
    let mut pieces: Vec<Piece> = vec![];
    for id in ids {
        let Some((f, l)) = pieces_of_void(d, *id)?.filter(|(f, _)| dot(&col(f, 2), &col(&r.frame, 2)) > 1.0 - 1e-6) else { return Ok(None) };
        let m = multiply(&to_room, &f);
        for p in &l {
            pieces.push(Piece { id: format!("p{}", pieces.len() + 1).into(), ..piece_by(p, &m) });
        }
    }
    Ok((!pieces.is_empty()).then_some(Space::Pieces(pieces)))
}

/// A room with this walked space. Behind plain walls or a plain ceiling it is a walked space of its own, as those stand off from it.
pub(super) fn with_walked(r: &RoomRecord, space: Space) -> RoomRecord {
    let (seen, walked) = if r.walked == Walked::Seen && !r.surfaces.walls && !r.surfaces.ceiling { (space, Walked::Seen) } else { (r.seen.clone(), Walked::Space(Box::new(space))) };
    RoomRecord { seen, walked, ..r.clone() }
}

/// The walked space a room would be drawn with if its parts were read again now, as when it was found. Reading rounds a little, and a
/// corridor's path is only near the part it was read from, so a room nobody reshaped is known by coming out the same.
fn as_read(d: &Arc<Design>, r: &Arc<RoomRecord>) -> Result<Option<Vec<Arc<Mesh>>>, SohError> {
    let ids = r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| p.part).filter(|id| d.parts.held(*id).is_some()).collect::<Vec<_>>();
    let Some(space) = space_of_parts(d, r, &ids)? else { return Ok(None) };
    drawn_faces(&Arc::new(with_walked(r, space))).map(Some)
}

/// Whether two sets of closed faces hold the same places, each set as one space, to within `FITS_FT`: a little to either side of every face
/// of one, both are inside or both outside. So how a face is cut into triangles, and a wall between two parts side by side, count for nothing.
pub(super) fn same_space(a: &[Arc<Mesh>], b: &[Arc<Mesh>]) -> bool {
    let holds = |l: &[Arc<Mesh>], p: &Vec3| l.iter().any(|m| is_inside_stored_faces(m, p));
    let same_at = |t: &[Vec3; 3]| {
        let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
        let size = length(&n);
        // A sliver has no side.
        if size < 1e-6 {
            return true;
        }
        let mid: Vec3 = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        let at = |q: &Vec3| [1.0, -1.0].iter().all(|side| {
            let p = add_scaled(q, &n, side * FITS_FT / size);
            holds(a, &p) == holds(b, &p)
        });
        // Its middle, and near each corner: a wall that turned about its own middle is off at its ends.
        at(&mid) && t.iter().all(|c| at(&add_scaled(&mid, &sub(c, &mid), 0.8)))
    };
    a.iter().chain(b).all(|m| mesh_tris(m).all(|t| same_at(&t)))
}

/// A part made elsewhere fits its room within this.
const FITS_FT: f64 = 0.05;

/// Says at once that a part of the user's stayed as it was. A draft for the owner's text pass.
pub(super) fn say_outgrown(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let r = w.room(key)?;
    let n = outgrown_walked(w.design(), &r)?.len();
    if n > 0 {
        let (was, it) = if n == 1 { ("is a part of your own, so it", "it") } else { ("is parts of your own, so they", "them") };
        w.note(format!("The walkable space of {} {was} stayed as before, and people don't walk in the room's new shape. Let Drydock keep {it}, or make the room fit {it}.", r.name));
    }
    Ok(())
}

/// Whether two walked parts share a place, by more than the overlap two patches of one room have.
pub(super) fn share(d: &Arc<Design>, a: PartId, b: &Walk) -> Result<bool, SohError> {
    let Some(a) = Walk::of_void(d, a)? else { return Ok(false) };
    Ok(slab_between(&a, b, 0.0)?.is_some_and(|s| s.ft < -SHARED_FT))
}

/// The wanted walked parts without those for a place that a part of the user's serves already: Drydock makes none over it.
pub(super) fn not_over_theirs(w: &Work, key: &Text, wanted: Vec<WantedPart>) -> Result<Vec<WantedPart>, SohError> {
    let own = users_walked(w, key)?;
    if own.is_empty() {
        return Ok(wanted);
    }
    let r = w.room(key)?;
    let mut out = vec![];
    for x in wanted {
        let known = x.job != OwnedJob::Walked || r.parts.iter().any(|p| p.job == x.job && p.key == *x.key.as_str());
        let mut over = false;
        if let (false, Some(faces)) = (known, &x.faces) {
            let up = col(&r.frame, 2);
            let there = Walk::new(vec![transform_faces(faces, &r.frame)?], up);
            for id in &own {
                over = over || there.as_ref().map(|t| share(w.design(), *id, t)).transpose()? == Some(true);
            }
        }
        if !over {
            out.push(x);
        }
    }
    Ok(out)
}

/// Whether a walked part of the user's and one that Drydock keeps for the same room share a place.
pub(super) fn is_over_theirs(w: &Work, key: &Text) -> Result<bool, SohError> {
    let (r, own) = (w.room(key)?, users_walked(w, key)?);
    for p in r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| p.part).filter(|id| !own.contains(id)) {
        let Some(walk) = Walk::of_void(w.design(), p)? else { continue };
        for id in &own {
            if share(w.design(), *id, &walk)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// The pieces a walked part is, when each of its corners is a corner of one of them, on its floor or under its ceiling, and it has every corner
/// of each; None for a part that is more than a drawing.
fn drawn_by<'a>(m: &Mesh, to_room: &Mat4, pieces: &'a [Piece]) -> Option<Vec<&'a Piece>> {
    let mine: Vec<Vec3> = m.shape.pos.view().iter().map(|p| apply_point(to_room, p)).collect();
    let corners = |p: &Piece| -> Vec<Vec3> { p.outline.iter().flat_map(|c| [[c.at[0], c.at[1], floor_at(&p.floor, &c.at)], [c.at[0], c.at[1], ceiling_at(p, &c.at)]]).collect() };
    let has = |l: &[Vec3], q: &Vec3| l.iter().any(|p| distance(p, q) <= SAME_CORNER_FT);
    let of: Vec<&Piece> = pieces.iter().filter(|p| corners(p).iter().all(|q| has(&mine, q))).collect();
    let all: Vec<Vec3> = of.iter().flat_map(|p| corners(p)).collect();
    (!of.is_empty() && mine.iter().all(|q| has(&all, q))).then_some(of)
}

/// What a room's half gets of the parts that are the user's: `left` and `right` are its pieces cut along the line, `side` tells how far left of
/// it a place in the room is, `group` is the new room's. A part on one side goes there whole; a walked part the line crosses is cut in two that
/// both stay the user's, with its settings. Refused where the cut can't be told. Gives the owned parts of the half that stays and of the new one.
pub(super) fn split_theirs(w: &mut Work, key: &Text, [left, right]: [&[Piece]; 2], origin: &dyn Fn(&Piece) -> Text, side: &dyn Fn(&Vec3) -> f64, group: &Text) -> Result<[Vec<OwnedPart>; 2], SohError> {
    let r = w.room(key)?;
    let to_room = invert_affine(&r.frame)?;
    let walked = users_walked(w, key)?;
    let (mut a, mut b): (Vec<OwnedPart>, Vec<OwnedPart>) = (vec![], vec![]);
    let mut moved: Vec<PartId> = vec![];
    for p in &r.parts {
        let held = p.part.and_then(|id| w.design().parts.held(id).cloned());
        let theirs = is_users(p) || p.part.is_some_and(|id| walked.contains(&id));
        let (Some(part), true) = (held, theirs) else {
            a.push(p.clone());
            continue;
        };
        let Some(m) = part.meshes().next().cloned() else {
            a.push(p.clone());
            continue;
        };
        let sides = || m.shape.pos.view().iter().map(|q| side(&apply_point(&to_room, q)));
        let (lo, hi) = (sides().fold(f64::INFINITY, f64::min), sides().fold(f64::NEG_INFINITY, f64::max));
        if lo >= -SAME_CORNER_FT || p.job != OwnedJob::Walked && lo + hi >= 0.0 {
            a.push(p.clone());
            continue;
        }
        if hi <= SAME_CORNER_FT || p.job != OwnedJob::Walked {
            moved.push(part.id);
            b.push(p.clone());
            continue;
        }
        let cant = || refuse(format!("the walkable space of {} is a part of your own that isn't shaped as the room's outline, so it can't be cut along that line. Let Drydock keep it first, then split the room", r.name));
        let Some(of) = drawn_by(&m, &to_room, walked_space(&r).map_or(&[], pieces_of)) else { return cant() };
        let half = |l: &[Piece]| -> Result<Vec<Arc<Mesh>>, SohError> {
            let l: Vec<Piece> = l.iter().filter(|q| of.iter().any(|p| p.id == q.id || p.id == origin(q))).cloned().collect();
            let o = ShellOptions { set_in_ft: Some(0.0), under_ft: Some(0.0), ..ShellOptions::default() };
            walked_shells(&l, &o)?.shells.iter().map(|s| void_faces(&transform_faces(&s.faces, &r.frame)?)).collect()
        };
        let (l, rest) = (half(left)?, half(right)?);
        let ([first, more @ ..], false) = (&l[..], rest.is_empty()) else { return cant() };
        w.replace_faces(part.id, first)?;
        a.push(theirs_as(Some(part.id), p));
        for (faces, new, first) in more.iter().map(|m| (m, false, false)).chain(rest.iter().enumerate().map(|(i, m)| (m, true, i == 0))) {
            let (design, told) = duplicate_part(w.design(), part.id, None)?;
            let Some(id) = told.ids.as_ref().and_then(|i| i.added.first().copied()) else { return cant() };
            w.after(design, &told)?;
            w.made_from(id, part.id, &identity());
            w.replace_faces(id, faces)?;
            // One entry a room has the key the whole had; every other has one of its own, since no two of a room may be alike.
            let own = theirs_as(Some(id), p);
            let own = if first { own } else { OwnedPart { key: format!("yours {id}").into(), ..own } };
            if new {
                moved.push(id);
                b.push(own);
            } else {
                a.push(own);
            }
        }
    }
    // Two rooms of one name are one to the game.
    let next: Vec<Arc<Part>> = moved.iter().filter_map(|id| w.design().parts.held(*id)).map(|p| Arc::new(p.with_header(PartHeader { group: Some(group.to_units().into()), ..p.header.clone() }))).collect();
    if !next.is_empty() {
        let design = replace_parts(w.design(), &next);
        w.after(design, &ChangeEvent::parts(vec![], vec![], moved))?;
    }
    Ok([a, b])
}

/// An entry for a part of the user's as it is, under the key another had.
fn theirs_as(part: Option<PartId>, p: &OwnedPart) -> OwnedPart {
    OwnedPart { part, users: true, written: None, settings: Text::from(""), surfaces: None, ..p.clone() }
}

/// The closed leaf of a door; None for one that can't be read.
pub(super) fn leaf_of(p: &Part) -> Option<LeafFrame> {
    let PartBody::State(body) = &p.body else { return None };
    let closed = body.meshes.iter().find(|m| m.state == DOOR_CLOSED).filter(|_| p.ty == DOOR)?;
    leaf_frame(&closed.mesh, None, None, None).ok()
}

/// Whether people beside a leaf, on its front (1) or its back (-1), are in a room's walked space.
pub(super) fn walked_beside(leaf: &LeafFrame, side: f64, space: &RoomSpace) -> bool {
    BESIDE_FT.iter().any(|s| space.in_walked(&add_scaled(&leaf.center, &leaf.n, side * (leaf.thick / 2.0 + s))))
}

/// A door's place in the ship as a link has it: on the middle of the sill, +z toward its front.
pub(super) fn place_of_leaf(leaf: &LeafFrame) -> Mat4 {
    frame_of(&add_scaled(&leaf.center, &leaf.up, -leaf.height / 2.0), &cross(&leaf.up, &leaf.n), &leaf.up, &leaf.n)
}

/// A link's own door, read as it stands.
fn leaf_of_link(w: &Work, l: &RoomLink) -> Option<LeafFrame> {
    leaf_of(w.design().parts.held(l.part?)?)
}

/// Whether their door still joins its two rooms: None when it does, else the gap. Outer None where the door can't be read or a room is gone,
/// which is for the measures every joint has.
pub(super) fn their_gap(w: &Work, l: &RoomLink) -> Result<Option<Option<Gap>>, SohError> {
    let Some(leaf) = leaf_of_link(w, l) else { return Ok(None) };
    let e = w.rooms();
    let [LinkEnd::Room { room: a, .. }, LinkEnd::Room { room: b, .. }] = &l.ends[..] else { return Ok(None) };
    let (Some(a), Some(b)) = (e.rooms.get(a), e.rooms.get(b)) else { return Ok(None) };
    let (a, b) = (RoomSpace::new(w.design(), a)?, RoomSpace::new(w.design(), b)?);
    let joins = walked_beside(&leaf, 1.0, &a) && walked_beside(&leaf, -1.0, &b);
    Ok(Some((!joins).then_some(Gap { why: GapReason::NoWall, at: leaf.center })))
}

/// The ends of their joined door where the door stands now; None when the record says so already.
pub(super) fn ends_at_door(w: &Work, l: &RoomLink) -> Result<Option<Vec<LinkEnd>>, SohError> {
    let Some(leaf) = leaf_of_link(w, l) else { return Ok(None) };
    let (place, e) = (place_of_leaf(&leaf), w.rooms());
    let mut off = false;
    let mut out = vec![];
    for x in &l.ends {
        out.push(match x {
            LinkEnd::Room { room, at, on } => {
                let Some(r) = e.rooms.get(room) else { return Ok(None) };
                let now = multiply(&invert_affine(&r.frame)?, &place);
                if now.iter().zip(at).all(|(p, q)| (p - q).abs() < 1e-4) {
                    x.clone()
                } else {
                    off = true;
                    LinkEnd::Room { room: room.clone(), at: now, on: on.clone() }
                }
            }
            x => x.clone(),
        });
    }
    Ok(off.then_some(out))
}
