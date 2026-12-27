// SPDX-License-Identifier: MIT
//! Where rooms and parts are in the ship, in boxes and corners: from the record alone where it has shapes, from the parts it names
//! where it has a model. Bounds, never the shape itself: shape.rs has that.

use super::filled::filled;
use super::work::Work;
use crate::build::path_frames::{path_at, path_steps};
use crate::companion::{Ceiling, Companion, Corner, Piece, RoomRecord, Run, Slope, Space, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{Part, PartId};
use crate::js::jsmath::{atan, atan2, hypot2};
use crate::model::edit::State;
use crate::model::mat4::{apply_point, Mat4};
use crate::vec3::{box_of, Bounds, Vec2, Vec3};
use std::f64::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

/// The box of all corners of a part, in every state; None for one without faces.
pub fn part_bounds(p: &Part) -> Option<Bounds> {
    joined(p.meshes().filter_map(|m| box_of(m.shape.pos.view().iter())))
}

/// The box round several.
pub fn joined(all: impl IntoIterator<Item = Bounds>) -> Option<Bounds> {
    all.into_iter().reduce(|a, b| Bounds { min: std::array::from_fn(|k| a.min[k].min(b.min[k])), max: std::array::from_fn(|k| a.max[k].max(b.max[k])) })
}

/// A vector turned as M turns it, its length kept with it: model/mat4.rs `apply_vector` makes what it gives a unit long.
pub fn turned(m: &Mat4, v: &Vec3) -> Vec3 {
    std::array::from_fn(|k| m[k * 4] * v[0] + m[k * 4 + 1] * v[1] + m[k * 4 + 2] * v[2])
}

pub fn grown(b: &Bounds, by: f64) -> Bounds {
    Bounds { min: b.min.map(|x| x - by), max: b.max.map(|x| x + by) }
}

pub fn holds(b: &Bounds, p: &Vec3) -> bool {
    (0..3).all(|k| p[k] >= b.min[k] && p[k] <= b.max[k])
}

pub fn meets(a: &Bounds, b: &Bounds) -> bool {
    (0..3).all(|k| a.min[k] <= b.max[k] && a.max[k] >= b.min[k])
}

pub fn middle_of(b: &Bounds) -> Vec3 {
    crate::vec3::mid(&b.min, &b.max)
}

/// The space people are in: the seen one, another, or none for a look-only room.
pub fn walked_space(r: &RoomRecord) -> Option<&Space> {
    match &r.walked {
        Walked::Seen => Some(&r.seen),
        Walked::Space(s) => Some(s),
        Walked::Nowhere => None,
    }
}

/// Whether people have all of a hull part's inside there. The walls are the hull's then, though what one sees may be a lining of the room's own.
pub fn is_filled(r: &RoomRecord) -> bool {
    matches!(walked_space(r), Some(Space::Filled { .. }))
}

/// How the space of a room from a hull part was worked out, and how far from the hull people stop in it.
#[derive(Clone, PartialEq, Debug)]
pub struct FilledAs {
    /// 'faces' or 'rings'.
    pub way: String,
    pub farthest_ft: f64,
}

/// The same for a room of the ship; None for any other room, and where its part can't be filled any more.
pub fn filled_as(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Option<FilledAs>, SohError> {
    let w = Work::reading(&State::new(d.clone(), c.clone()))?;
    let r = w.room(key)?;
    if !is_filled(&r) {
        return Ok(None);
    }
    Ok(filled(&w, &r)?.ok().map(|f| FilledAs { way: f.way.name().to_owned(), farthest_ft: f.farthest_ft }))
}

/// An outline's corners with its arcs cut every 15 degrees or so: enough for a box or a rough test.
pub fn rough_outline(outline: &[Corner]) -> Vec<Vec2> {
    let steps = path_steps(outline, true, None);
    let mut out = vec![];
    for s in &steps {
        let n = if s.k == 0.0 { 1.0 } else { ((s.k * s.len).abs() / 0.26).ceil().max(1.0) };
        for i in 0..n as usize {
            if let Ok((p, _)) = path_at(&steps, s.at + s.len * i as f64 / n, false) {
                out.push(p);
            }
        }
    }
    out
}

pub fn slope_at(s: &Slope, at: &Vec2) -> f64 {
    s.z + s.x * at[0] + s.y * at[1]
}

/// The corners of a piece, floor and top, in the room's frame. A dome counts at its full rise.
pub fn piece_corners(p: &Piece) -> Vec<Vec3> {
    let top = |at: &Vec2| match &p.ceiling {
        Ceiling::Slope(s) => slope_at(s, at),
        Ceiling::Dome { z, rise } => z + rise,
    };
    rough_outline(&p.outline).iter().flat_map(|at| [[at[0], at[1], slope_at(&p.floor, at)], [at[0], at[1], top(at)]]).collect()
}

/// The box in plan and height round some pieces, in the room's frame.
pub fn extent_box(pieces: &[Piece]) -> Option<(Vec3, Vec3)> {
    let all: Vec<Vec3> = pieces.iter().flat_map(piece_corners).collect();
    box_of(&all).map(|b| (b.min, b.max))
}

/// Places round a run: every corner, and the farthest an arc goes each way, a width out on all sides.
fn run_corners(r: &Run) -> Vec<Vec3> {
    let (mut at, mut line) = (r.start, vec![r.start]);
    for l in &r.legs {
        let (dx, dy) = (l.to[0] - at[0], l.to[1] - at[1]);
        if let Some(b) = l.bulge.filter(|b| *b != 0.0 && (dx, dy) != (0.0, 0.0)) {
            // Its middle is on the chord's left for a turn to the left under half a circle (runs.rs `Path::new`).
            let h = (1.0 - b * b) / (4.0 * b);
            let mid = [(at[0] + l.to[0]) / 2.0 - dy * h, (at[1] + l.to[1]) / 2.0 + dx * h];
            let from = [at[0] - mid[0], at[1] - mid[1]];
            let (radius, begin, bend) = (hypot2(from[0], from[1]), atan2(from[1], from[0]), 4.0 * atan(b));
            for (k, way) in [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]].iter().enumerate() {
                let on = ((k as f64 * FRAC_PI_2 - begin) * bend.signum()).rem_euclid(TAU);
                if on < bend.abs() {
                    let z = at[2] + (l.to[2] - at[2]) * on / bend.abs();
                    line.push([mid[0] + way[0] * radius, mid[1] + way[1] * radius, z]);
                }
            }
        }
        at = l.to;
        line.push(at);
    }
    // Bent up or down its path lies in the plane it is bent in: its width goes along the axis and its height toward that or away from it.
    if let Some(down) = r.down.as_ref().filter(|_| r.legs.iter().all(|l| l.roll.is_none())) {
        let out = if matches!(down, crate::companion::GravityDown::Line { inward: false, .. }) { 0.0 } else { r.height };
        let half = r.width / 2.0;
        // A leg of less than half a circle has its ceiling at its ends beside its floor.
        let ends = [r.start, at].into_iter().flat_map(|p| [[p[0] - r.height, p[1] - r.height, p[2]], [p[0] + r.height, p[1] + r.height, p[2]]]).filter(|_| !r.closed);
        return line.iter().flat_map(|p| [[p[0] - out, p[1] - out, p[2]], [p[0] + out, p[1] + out, p[2]]]).chain(ends).flat_map(|p| [[p[0], p[1], p[2] - half], [p[0], p[1], p[2] + half]]).collect();
    }
    let out = if r.legs.iter().any(|l| l.roll.is_some()) { r.width.max(r.height) } else { r.width / 2.0 };
    // A shape of its own may go under the path.
    let under = r.shape.iter().flat_map(|s| &s.sections).flat_map(|s| &s.places).fold(0.0_f64, |m, p| m.max(-p[1])) * r.height;
    let down = if out == r.width / 2.0 { under } else { out.max(under) };
    // Past a slanting corner the outer side goes farther out than the square round it.
    let tips = super::runs::outer_corners(r).unwrap_or_default();
    line.iter().flat_map(|p| [[p[0] - out, p[1] - out, p[2] - down], [p[0] + out, p[1] + out, p[2] + r.height.max(out)]]).chain(tips).collect()
}

/// The ship's corners of a space: what the record draws, or the corners of the boxes of the parts it names when `d` is given.
pub fn space_corners(d: Option<&Design>, frame: &Mat4, s: &Space) -> Vec<Vec3> {
    let drawn = |pieces: &[Piece]| -> Vec<Vec3> { pieces.iter().flat_map(piece_corners).map(|p| apply_point(frame, &p)).collect() };
    let of_parts = |ids: &[PartId]| -> Vec<Vec3> { ids.iter().filter_map(|id| part_bounds(d?.parts.held(*id)?)).flat_map(|b| [b.min, b.max]).collect() };
    match s {
        Space::Pieces(p) => drawn(p),
        Space::Fit { of, pieces, .. } => if pieces.is_empty() { of_parts(of) } else { drawn(pieces) },
        Space::Run(r) => run_corners(r).iter().map(|p| apply_point(frame, p)).collect(),
        Space::Parts(ids) => of_parts(ids),
        // A hallway's end finds the room by this box, so it is the part's and not one place in it.
        Space::Filled { of, .. } => of_parts(of),
        Space::Body(b) => super::body_room::body_corners(frame, b),
        // The hull is far more than the room inside it.
        Space::Hull { at, .. } => vec![apply_point(frame, at)],
    }
}

/// The places of a room's skin between its points, where that is shaped by them: a ball of eight points goes out nearly twice as far as those.
fn bowed_out(frame: &Mat4, s: &Space) -> Vec<Vec3> {
    let Space::Body(b) = s else { return vec![] };
    super::body_room::air_in(b).map_or_else(|_| vec![], |m| m.shape.pos.view().iter().map(|p| apply_point(frame, p)).collect())
}

/// The box round a room: its seen space, with the walked one for the hull's own inside.
pub fn room_bounds(d: Option<&Design>, r: &RoomRecord) -> Option<Bounds> {
    let mut all = [space_corners(d, &r.frame, &r.seen), bowed_out(&r.frame, &r.seen)].concat();
    if let (Space::Hull { .. }, Walked::Space(s)) = (&r.seen, &r.walked) {
        all.extend(space_corners(d, &r.frame, s));
    }
    box_of(&all)
}

/// The box round where people can be in a room.
pub fn walked_bounds(d: Option<&Design>, r: &RoomRecord) -> Option<Bounds> {
    let s = walked_space(r)?;
    box_of(&[space_corners(d, &r.frame, s), bowed_out(&r.frame, s)].concat())
}

/// Refused in the words every edit ends with.
pub fn refuse<T>(why: impl AsRef<str>) -> Result<T, SohError> {
    Err(SohError::new(format!("{}. Nothing was changed.", why.as_ref())))
}
