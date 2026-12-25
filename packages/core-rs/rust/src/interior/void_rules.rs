// SPDX-License-Identifier: MIT
//! What is wrong with a walked space, a hull void or a barrier while the user shapes it by hand. It
//! reads the one part and its room, never the ship, so it can run at every move of the mouse. It never stops an edit.

use super::extent::refuse;
use super::given::RoomRef;
use super::runs::run_shells;
use super::shape::{coinciding, pieces_hold, pieces_of};
use super::work::room_key;
use crate::build::hull::kernel::signed_volume;
use crate::companion::{Companion, Space};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::part_types::{BARRIER, ROOM_VOID};
use crate::geometry::rasterise::{mesh_tris, tri_collapsed};
use crate::geometry::voids::{is_inside_faces, non_planar_faces, open_edges};
use crate::mesh::Mesh;
use crate::model::mat4::{apply_point, invert_affine};
use crate::vec3::{add_scaled, dot, length, sub, Segment, Vec3};
use std::sync::Arc;

named! {
    pub enum VoidFault {
        Open = "open",
        Bent = "bent",
        InsideOut = "inside-out",
        // Faces on one another: the game counts them once, and its inside test goes wrong.
        Coincides = "coincides",
        OutsideRoom = "outside-room",
    }
}

#[derive(Clone)]
pub struct VoidTrouble {
    pub kind: VoidFault,
    /// The faces to mark, by number in `faces`.
    pub faces: Vec<u32>,
    pub text: String,
}

/// How far a corner may stand out of its room and still count as on its wall.
const ON_WALL_FT: f64 = 0.02;

/// The troubles of part `id` with `faces` in place of its own, as the drag has them.
pub fn void_troubles(d: &Arc<Design>, c: &Arc<Companion>, id: PartId, faces: &Arc<Mesh>) -> Result<Vec<VoidTrouble>, SohError> {
    let Some(part) = d.parts.held(id) else { return refuse(format!("there is no part {id} in this ship")) };
    let mut out = vec![];
    let mut say = |kind: VoidFault, faces: Vec<u32>, text: &str| out.push(VoidTrouble { kind, faces, text: text.to_owned() });
    // A barrier stops a step at its faces, so a single sheet of them is right.
    let solid = part.ty != BARRIER;
    let open = if solid { open_edges(faces) } else { vec![] };
    if !open.is_empty() {
        let at: Vec<u32> = (0..faces.faces()).filter(|f| faces.shape.pos.view().tris_of(faces.tris(*f)).any(|t| open.iter().any(|e| (0..3).any(|k| along(t[k], t[(k + 1) % 3], e))))).collect();
        say(VoidFault::Open, at, "There is a gap between these faces. The game can't tell inside from outside until it is closed.");
    }
    let bent = non_planar_faces(faces);
    if !bent.is_empty() {
        say(VoidFault::Bent, bent, "These faces are bent. Each face of a hidden part has to be flat: split them, or move a corner back.");
    }
    if solid && open.is_empty() && faces.faces() > 0 && signed_volume(faces) < 0.0 {
        say(VoidFault::InsideOut, (0..faces.faces()).collect(), "The part is inside out. Turn its faces round.");
    }
    let twice = coinciding(faces);
    if !twice.is_empty() {
        say(VoidFault::Coincides, twice, "These faces lie on one another. The game counts them once, so people there can fall out of the room.");
    }
    let room = room_key(c, &RoomRef::Part(id)).ok().and_then(|k| c.rooms.as_ref()?.rooms.get(&k).cloned());
    if let Some(r) = room.filter(|_| part.ty == ROOM_VOID) {
        let held: Option<Box<dyn Fn(&Vec3) -> bool>> = match &r.seen {
            Space::Run(run) => {
                let shells = run_shells(run, 0.0)?.shells;
                Some(Box::new(move |p| shells.iter().any(|s| is_inside_faces(&s.faces, p))))
            }
            s if !pieces_of(s).is_empty() => {
                let pieces = pieces_of(s).to_vec();
                Some(Box::new(move |p| pieces_hold(&pieces, p)))
            }
            Space::Body(b) => {
                let air = super::body_room::air_in(b)?;
                Some(Box::new(move |p| is_inside_faces(&air, p)))
            }
            // A model or the hull: nothing here to hold it against.
            _ => None,
        };
        if let Some(held) = held {
            let to_room = invert_affine(&r.frame)?;
            let outside = |f: &u32| {
                faces.shape.pos.view().tris_of(faces.tris(*f)).any(|t| {
                    let t = t.map(|p| apply_point(&to_room, p));
                    let mid: Vec3 = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
                    !tri_collapsed(&t) && t.iter().any(|p| !near(&held, p, &mid))
                })
            };
            let out_there: Vec<u32> = (0..faces.faces()).filter(outside).collect();
            if !out_there.is_empty() {
                say(VoidFault::OutsideRoom, out_there, "Here people can walk outside the room you see.");
            }
        }
    }
    Ok(out)
}

/// Whether a corner is in the room, or on its wall: some place a hair from it is inside. `mid` is on its face.
fn near(held: &dyn Fn(&Vec3) -> bool, p: &Vec3, mid: &Vec3) -> bool {
    let d = sub(mid, p);
    let l = length(&d).max(1e-9);
    let step = ON_WALL_FT;
    let sides = [[0.0, 0.0], [step, step], [step, -step], [-step, step], [-step, -step]];
    held(p) || sides.iter().any(|[x, y]| [-step, 0.0, step].iter().any(|z| held(&add_scaled(&[p[0] + x, p[1] + y, p[2] + z], &d, step / l))))
}

/// Whether the edge from a to b lies on an open one.
fn along(a: &Vec3, b: &Vec3, e: &Segment) -> bool {
    let d = sub(&e.b, &e.a);
    let l2 = dot(&d, &d);
    let on = |p: &Vec3| {
        let w = sub(p, &e.a);
        let t = if l2 > 0.0 { dot(&w, &d) / l2 } else { 0.0 };
        (-1e-6..=1.0 + 1e-6).contains(&t) && length(&add_scaled(&w, &d, -t)) < 1e-3
    };
    on(a) && on(b)
}

/// Shells of a part that touch or stand in one another: more than one that faces outward, near each other or not, since each is a walked
/// space of its own. A hollow that touches nothing is right.
pub(super) fn stacked(faces: &Arc<Mesh>) -> bool {
    let sets = super::shape::separate(faces);
    let mut volume = vec![0.0; sets.iter().max().map_or(0, |m| m + 1)];
    for (t, set) in mesh_tris(faces).zip(&sets) {
        volume[*set] -= dot(&t[0], &crate::vec3::cross(&t[1], &t[2]));
    }
    volume.iter().filter(|v| **v > 0.0).count() > 1
}
