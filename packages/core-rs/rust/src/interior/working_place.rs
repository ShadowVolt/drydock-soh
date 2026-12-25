// SPDX-License-Identifier: MIT
//! A whole working place in one act: `addUse` for a station puts in the screen with its operator's place, and here its desk, its seat and its module come with
//! it, in the same step (uses.rs `AddUse`, fields `desk`, `seat`, `module`). Each part is free afterward.
//!
//! - **The desk** is a block the station is attached to, under the screen and between it and the one who works there. A desk of the user's own goes in first as
//!   a prop, and the station is attached to that.
//! - **The seat** is a block from the floor to the hips, for those who sit, in the group its light has. For one who stands it is refused.
//! - **The module** only as it was given. Without one, and with none to choose, the note says what is still to choose: a drive or a bay without volume can keep a
//!   ship from launching. No berth is made.
//!
//! Everything goes by the up there is in the room at that place, so a working place stands in a ring, in a ball and in a tilted room as in an upright one, and on a slope the
//! blocks reach down to the floor.
//!
//! People walk through both blocks, as through any object that nobody made solid.

use super::arrange::{group_at, up_at};
use super::contact::level;
use super::extent::refuse;
use super::openings::skin_of;
use super::passage::frame_of;
use super::shape::long;
use super::uses::{attach, UseKind, UseSpec};
use super::work::Work;
use crate::build::clearances::clearances_ft::{OPERATOR_DISTANCE_FT, OPERATOR_DROP_FT, OPERATOR_MAX_DROP_FT, OPERATOR_SEAT_HEIGHT_FT, OPERATOR_STAND_DISTANCE_FT, OPERATOR_STAND_DROP_FT};
use crate::build::crew_spots::gravity_up_at;
use crate::build::fresh_look::{all_plain, laid_flat, Up, TILE_FT};
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::build::part_modules::set_part_module;
use crate::build::path_frames::col;
use crate::build::rooms::{list_mesh, num_setting};
use crate::checks::geometry_checks::{operator_loc, screen_center};
use crate::checks::operators::is_seated_posture;
use crate::checks::volumes::{allocations, VolumeKey};
use crate::companion::room_look::look_in;
use crate::companion::{OwnedJob, RoomRecord, Text};
use crate::format::build::box_faces;
use crate::format::errors::SohError;
use crate::format::part_types::{MESH, STATION_COMMAND, STATION_FIRE_CONTROL, STATION_TRANSPORTER};
use crate::format::parts::{part_type_name, Part, PartId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::rays::find_nearest_face;
use crate::given::TypeOrName;
use crate::js::json::Map;
use crate::model::commands::set_operator_place;
use crate::model::mat4::{apply_point, apply_vector, invert_affine, Mat4};
use crate::model::transform::transform_faces;
use crate::vec3::{add, add_scaled, cross, distance, dot, length, scale, sub, Vec3};
use crate::wire::Value;
use std::sync::Arc;

named! {
    /// What a working place's desk or seat is made as.
    pub enum Furniture { Block = "block" }
}
by_name!(Furniture);

/// A desk's least width, how far it comes toward the one who works at it and how far it reaches back behind the screen; and how high its top is at most, for
/// one who sits and for one who stands. The screen stands on it where it isn't higher.
const DESK_WIDE_FT: f64 = FEET_PER_METER;
const DESK_AHEAD_FT: f64 = 0.4 * FEET_PER_METER;
const DESK_BEHIND_FT: f64 = 0.2 * FEET_PER_METER;
const DESK_TOP_FT: [f64; 2] = [0.76 * FEET_PER_METER, 1.05 * FEET_PER_METER];
/// Lower than this is no desk.
const DESK_LEAST_FT: f64 = 0.3 * FEET_PER_METER;
/// A seat's width and depth.
const SEAT_FT: f64 = 1.5;
/// How far a block goes down after a floor that falls away under it.
const FOOT_FT: f64 = 1.5;
/// An up nearer than this to the ship's is the ship's.
const UPRIGHT: f64 = 0.999;

/// Puts in what `spec` asks for beside the station just added to room `key`. Nothing for a spec that asks for none of it, as all did before.
pub(super) fn complete(w: &mut Work, key: &Text, station: PartId, spec: &UseSpec) -> Result<(), SohError> {
    if spec.desk.is_none() && spec.seat.is_none() && spec.module.is_none() {
        return Ok(());
    }
    let held = |w: &Work| w.design().parts.held(station).cloned();
    let Some(p) = held(w).filter(|p| spec.kind == UseKind::Station && matches!(p.ty, STATION_COMMAND..=STATION_TRANSPORTER)) else {
        return refuse("a desk, a seat and a module come with a station alone");
    };
    if spec.desk.is_some() && spec.attach_to.is_some() {
        return refuse("a station is attached to one thing: give it a desk, or the part it goes on");
    }
    if let Some(module) = spec.module {
        let (design, told) = set_part_module(w.design(), station, module)?;
        w.after(design, &told)?;
    }
    if spec.desk.is_some() || spec.seat.is_some() {
        furnish(w, key, &p, spec)?;
    }
    // What it works needs volume, and the game asks for that of a fire control station whether it has a module or not (OpenShoresMain@063e763
    // src/lib/data/designs/auscparts.cpp:5642, auscreport.cpp:991).
    if p.ty == STATION_FIRE_CONTROL && allocations(w.design())?.iter().any(|a| a.key == VolumeKey::Bay(station) && a.m3 == 0.0) {
        w.note(if spec.module.is_some() {
            "Its weapon bay has no volume yet. The ship can't launch until it gets some, in the Systems workspace."
        } else {
            "It counts as a weapon bay already. The ship can't launch until it has a weapon and volume for it, both in the Systems workspace."
        });
    }
    Ok(())
}

/// Puts whoever works at a station just added on the floor there is by the room's own down. build/new_part.rs looks for that floor along the ship's, which is right in an upright
/// room alone: in a ring, a ball or a tilted room they would stand in a wall. `facing` is the way the screen looks. Nothing where up is the ship's.
pub(super) fn stand_by_down(w: &mut Work, key: &Text, station: PartId, facing: &Vec3) -> Result<(), SohError> {
    let Some(p) = w.design().parts.held(station).cloned() else { return Ok(()) };
    let Some(center) = screen_center(&p) else { return Ok(()) };
    // Off the surface it is on, where the room's walked parts are.
    let off = add_scaled(&center, facing, OPERATOR_STAND_DISTANCE_FT / 2.0);
    let up = up_at(w.design(), w.companion(), Some(key), &off)?;
    if up[2] > UPRIGHT {
        return Ok(());
    }
    // Before the side people see; before the foot of a screen that lies flat.
    let Some(before) = level(facing, &up).filter(|_| dot(facing, &up).abs() < 0.9).or_else(|| foot_way(&p, &center, &up)) else { return Ok(()) };
    let seated = is_seated_posture(num_setting(&p, "posture").unwrap_or(0.0));
    let front = add_scaled(&center, &before, if seated { OPERATOR_DISTANCE_FT } else { OPERATOR_STAND_DISTANCE_FT });
    // On a bent floor the up is another one where they are.
    let up = up_at(w.design(), w.companion(), Some(key), &front)?;
    let r = w.room(key)?;
    let floor = floor_under(w, &r, &front, &up)?.filter(|f| distance(f, &front) <= OPERATOR_MAX_DROP_FT);
    let at = match floor {
        Some(f) => add_scaled(&f, &up, if seated { OPERATOR_SEAT_HEIGHT_FT } else { 0.0 }),
        None => add_scaled(&front, &up, -(if seated { OPERATOR_DROP_FT } else { OPERATOR_STAND_DROP_FT })),
    };
    let mut to = Map::new();
    to.insert("at".to_owned(), Value::List(at.map(Value::Num).to_vec()));
    let (design, told) = set_operator_place(w.design(), station, &Value::Obj(to), &gravity_up_at, &|ty| part_type_name(ty).to_owned())?;
    w.after(design, &told)
}

/// The way from a flat screen's middle to its foot, level with the floor: whoever reads it stands there.
fn foot_way(p: &Arc<Part>, center: &Vec3, up: &Vec3) -> Option<Vec3> {
    let m = p.meshes().next()?;
    // Its first corner is the lower left one, its last triangle's second the lower right (build/new_part.rs `quad_face`).
    let tris: Vec<[Vec3; 3]> = m.shape.pos.view().tris_of(m.tris(0)).map(|t| t.map(|q| *q)).collect();
    let (a, b) = (tris.first()?[0], tris.get(1)?[1]);
    level(&sub(&scale(&add(&a, &b), 0.5), center), up)
}

/// Where a station stands: its screen, the one who works there, and the floor before it.
struct Post {
    /// From here to the ship: x to the left of the one who works there as they look at the screen, y from the screen to them, z up; on the floor under the screen's
    /// middle.
    frame: Mat4,
    /// The screen's half width and its lower edge, over the floor.
    half: f64,
    low: f64,
    /// Their place, from there.
    at: Vec3,
    seated: bool,
}

fn post_of(w: &Work, key: &Text, p: &Arc<Part>) -> Result<Post, SohError> {
    let r = w.room(key)?;
    let (Some(at), Some(center)) = (operator_loc(p)?, screen_center(p)) else { return refuse("Drydock can't tell where the one who works at this station is") };
    let up = up_at(w.design(), w.companion(), Some(key), &at)?;
    // The ship's own but for rounding is exactly that.
    let up = if up[2] > UPRIGHT { [0.0, 0.0, 1.0] } else { up };
    let seated = is_seated_posture(num_setting(p, "posture").unwrap_or(0.0));
    let floor = floor_under(w, &r, &at, &up)?.map_or(dot(&at, &up) - if seated { OPERATOR_SEAT_HEIGHT_FT } else { 0.0 }, |f| dot(&f, &up));
    let to = sub(&at, &center);
    let along = add_scaled(&to, &up, -dot(&to, &up));
    let l = length(&along);
    if l < 0.1 {
        return refuse("the one who works there is right under the screen, so there is no place for a desk or a seat");
    }
    let y = along.map(|x| x / l);
    let frame = frame_of(&cross(&y, &up), &y, &up, &add_scaled(&center, &up, floor - dot(&center, &up)));
    let back = invert_affine(&frame)?;
    let corners: Vec<Vec3> = p.meshes().flat_map(|m| m.shape.pos.view().iter().map(|q| apply_point(&back, q)).collect::<Vec<_>>()).collect();
    let half = corners.iter().map(|q| q[0].abs()).fold(0.0, f64::max);
    let low = corners.iter().map(|q| q[2]).fold(f64::INFINITY, f64::min);
    Ok(Post { frame, half, low: if low.is_finite() { low } else { dot(&center, &up) - floor }, at: apply_point(&back, &at), seated })
}

/// How far it is to the room's walls from a place, straight along `way`; none within reach is none.
fn to_wall(w: &Work, r: &RoomRecord, from: &Vec3, way: &Vec3) -> Option<f64> {
    let walls = r.parts.iter().filter(|p| p.job == OwnedJob::Surfaces).filter_map(|p| w.design().parts.held(p.part?)).filter_map(|p| list_mesh(p));
    walls.filter_map(|m| find_nearest_face(m, from, way)).map(|hit| distance(&hit.loc, from)).min_by(f64::total_cmp)
}

fn furnish(w: &mut Work, key: &Text, station: &Arc<Part>, spec: &UseSpec) -> Result<(), SohError> {
    let post = post_of(w, key, station)?;
    if spec.seat.is_some() && !post.seated {
        return refuse("whoever works at this station stands, so there is no seat to put under them");
    }
    if spec.desk.is_some() {
        let size = super::players::size(w.companion());
        let top = post.low.min(DESK_TOP_FT[usize::from(!post.seated)] * size);
        let least = DESK_LEAST_FT * size.min(1.0);
        if top < least {
            w.note(format!("The screen comes down to {} over the floor, so there is no desk under it.", long(post.low.max(0.0))));
        } else {
            // As far back as the wall, and never up to the one who works there.
            let r = w.room(key)?;
            let (from, way) = (apply_point(&post.frame, &[0.0, 0.0, post.low]), [-post.frame[1], -post.frame[5], -post.frame[9]]);
            let behind = to_wall(w, &r, &add_scaled(&from, &way, -0.01), &way).map_or(DESK_BEHIND_FT, |d| DESK_BEHIND_FT.min((d - 0.01).max(0.0)));
            let ahead = DESK_AHEAD_FT.min((post.at[1] - SEAT_FT / 2.0).max(0.5)).min(OPERATOR_STAND_DISTANCE_FT);
            let half = post.half.max(DESK_WIDE_FT / 2.0);
            let foot = foot_of(w, &r, &post.frame, [-half, -behind], [half, ahead])?;
            let desk = put_block(w, key, &post.frame, [-half, -behind, foot], [half, ahead, top])?;
            attach(w, key, station.id, desk)?;
        }
    }
    if spec.seat.is_some() {
        let [x, y, z] = post.at;
        let (lo, hi) = ([x - SEAT_FT / 2.0, y - SEAT_FT / 2.0], [x + SEAT_FT / 2.0, y + SEAT_FT / 2.0]);
        let r = w.room(key)?;
        let foot = foot_of(w, &r, &post.frame, lo, hi)?;
        put_block(w, key, &post.frame, [lo[0], lo[1], foot], [hi[0], hi[1], z.max(0.5)])?;
    }
    Ok(())
}

/// How low a block has to begin so that no corner of it hangs over a floor that slopes or bends: 0 on a level one, and never more than FOOT_FT under it.
fn foot_of(w: &Work, r: &RoomRecord, frame: &Mat4, lo: [f64; 2], hi: [f64; 2]) -> Result<f64, SohError> {
    let (up, back) = (col(frame, 2), invert_affine(frame)?);
    let mut low = 0.0_f64;
    for (x, y) in [(lo[0], lo[1]), (lo[0], hi[1]), (hi[0], lo[1]), (hi[0], hi[1])] {
        // From over the floor, so that one that rises there is met too.
        let from = apply_point(frame, &[x, y, FOOT_FT]);
        if let Some(f) = floor_under(w, r, &from, &up)? {
            let z = apply_point(&back, &f)[2];
            // A floor that is flat but for rounding, and one a story down, change nothing.
            if z < -1e-3 && z >= -FOOT_FT {
                low = low.min(z);
            }
        }
    }
    Ok(low)
}

/// A plain block of the room's, laid like any new shape.
fn put_block(w: &mut Work, key: &Text, frame: &Mat4, min: Vec3, max: Vec3) -> Result<PartId, SohError> {
    let r = w.room(key)?;
    let middle = apply_point(frame, &std::array::from_fn(|k| (min[k] + max[k]) / 2.0));
    let faces = laid_flat(&box_faces(&min, &max), Up::Z, TILE_FT);
    let faces = if look_in(&r.extra).is_some_and(|l| l.plain) { all_plain(&faces) } else { faces };
    let group = group_at(&r, &middle)?.map(|g| g.to_string()).filter(|g| !g.is_empty());
    let part = new_part(w.design(), &TypeOrName::Type(f64::from(MESH)), &PartGeometry::Faces { faces: transform_faces(&faces, frame)? }, None, &NewPartOptions { group, ..NewPartOptions::default() })?;
    let id = w.add(&part)?;
    belong(w, key, id)?;
    Ok(id)
}

/// The floor straight under a place of a room, by what encloses it; None where there is none.
fn floor_under(w: &Work, r: &RoomRecord, at: &Vec3, up: &Vec3) -> Result<Option<Vec3>, SohError> {
    let faces = &skin_of(w, r)?.faces;
    let to = invert_affine(&r.frame)?;
    let from = apply_point(&to, &add_scaled(at, up, 0.05));
    Ok(find_nearest_face(faces, &from, &apply_vector(&to, &up.map(|x| -x))).map(|hit| apply_point(&r.frame, &hit.loc)))
}

/// Says that a part is a room's, wherever its middle is.
fn belong(w: &mut Work, room: &Text, id: PartId) -> Result<(), SohError> {
    let mut r = (*w.room(room)?).clone();
    if !r.belongs.add.contains(&id) {
        r.belongs.add.push(id);
        w.set_room(room, r);
    }
    Ok(())
}
