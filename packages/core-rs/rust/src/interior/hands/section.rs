// SPDX-License-Identifier: MIT
//! A room's walls by their faces: where the record has none with a name and a foot, as in a room from a hull part, of a model or shaped by its points, and where the back of a platform has
//! to lie on the wall at one height, whatever form that has. In the room's frame.
//!
//! The pointer asks for a line at each of its moves. So it is walked from the place on, face by face and only as far as it is needed, and of a large hull only the faces near the place
//! are looked at, by the tree of boxes that rays go by too.

use super::skin::{nearest_on, Strip};
use crate::build::rooms::list_mesh;
use crate::companion::{Companion, RoomRecord, Space};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::walls::{skin_box_dist, skin_of_faces, skin_ray_hit, skin_winding, Skin};
use crate::interior::cuts::whole_kept;
use crate::interior::extent::joined;
use crate::interior::kept::{MeshKept, RoomKept};
use crate::interior::openings::skin_of;
use crate::interior::work::Work;
use crate::mesh::Mesh;
use crate::model::edit::State;
use crate::model::mat4::{apply_point, apply_vector, identity, invert_affine, Mat4};
use crate::vec3::{add, add_scaled, box_of, cross, distance, dot, length, lerp, scale, sub, Bounds, Vec3};
use std::sync::Arc;

/// Ends of two faces' cuts nearer than this are one place.
const JOINS_FT: f64 = 0.005;
/// A face that the height only touches at a corner is cut to a stretch shorter than this, which has no way of its own.
const TOUCHED_FT: f64 = 1e-6;
/// A wall ends at a corner, where it turns this far from the way it had: the cosine of 60 degrees.
const CORNER: f64 = 0.5;
/// A line is taken this far over its height, where a floor may lie.
const OVER_FT: f64 = 0.02;
/// A ray goes this far beside its place: one along the edge between two triangles meets neither.
const ASIDE_FT: Vec3 = [0.0113, 0.0071, 0.0053];

/// The parts whose faces are a space's walls, for one that nobody drew.
pub(super) fn model_of(s: &Space) -> Option<&[PartId]> {
    match s {
        Space::Parts(ids) | Space::Hull { ids, .. } | Space::Fit { of: ids, .. } | Space::Filled { of: ids, .. } => Some(ids),
        Space::Pieces(_) | Space::Run(_) | Space::Body(_) => None,
    }
}

/// The box round a part's faces, kept with them: most of a ship is nowhere near the pointer, and that much is asked of all of it at each move.
pub(super) fn mesh_box(m: &Arc<Mesh>) -> Option<Bounds> {
    static BOXES: MeshKept<Option<Bounds>> = MeshKept::new(8192);
    BOXES.get_or(m, 0, || Ok(box_of(m.shape.pos.view().iter()))).ok().flatten()
}

/// The box round a model's parts.
pub(super) fn model_box(d: &Design, ids: &[PartId]) -> Option<Bounds> {
    joined(ids.iter().filter_map(|id| mesh_box(list_mesh(d.parts.held(*id)?)?)))
}

/// Every face in the boxes of a skin's tree that come within `by` of a place.
pub(super) fn near(s: &Skin, p: &Vec3, by: f64, mut found: impl FnMut([Vec3; 3])) {
    let mut todo = vec![0u32];
    while let Some(n) = todo.pop() {
        if skin_box_dist(s, n, p) > by {
            continue;
        }
        // As walls.rs `SkinData` has them: a leaf's first face and how many, or -1 and the second node below, the first being the next one.
        let [from, more] = [0, 1].map(|k| s.kids[n as usize * 2 + k]);
        if from < 0 {
            todo.extend([more as u32, n + 1]);
            continue;
        }
        for i in &s.order[from as usize..(from + more) as usize] {
            let x = &s.tri[*i as usize * 9..][..9];
            found([[x[0], x[1], x[2]], [x[3], x[4], x[5]], [x[6], x[7], x[8]]]);
        }
    }
}

/// The walls, floors and ceilings of what one sees of a room.
pub(super) struct Walls {
    faces: Vec<Skin>,
    /// From the room's frame to that of the faces, and back.
    to: Mat4,
    back: Mat4,
}

impl Walls {
    /// `whole`: with the holes that Drydock keeps in a model closed. A line ends at one else.
    pub fn of(d: &Arc<Design>, c: &Arc<Companion>, r: &Arc<RoomRecord>, whole: bool) -> Result<Walls, SohError> {
        // What is drawn hangs on the record alone.
        static DRAWN: RoomKept<Option<Skin>> = RoomKept::new(2048);
        let w = Work::reading(&State::new(d.clone(), c.clone()))?;
        let Some(ids) = model_of(&r.seen) else {
            let faces = DRAWN.get_or(r, 0, || Ok(skin_of_faces(&skin_of(&w, r)?.faces)))?;
            return Ok(Walls { faces: faces.into_iter().collect(), to: identity(), back: identity() });
        };
        // As the parts have them, in the ship: what is worked out for a ray is kept with those faces.
        let mut faces = vec![];
        for id in ids {
            let m = if whole { whole_kept(&w, *id)? } else { d.parts.held(*id).and_then(|p| list_mesh(p)).cloned() };
            faces.extend(m.and_then(|m| skin_of_faces(&m)));
        }
        Ok(Walls { faces, to: r.frame, back: invert_affine(&r.frame)? })
    }

    /// How far it is from a place along a way to the first face, when it is less than `far`.
    pub fn free(&self, from: &Vec3, way: &Vec3, far: f64) -> Option<f64> {
        let (from, way) = (add(&apply_point(&self.to, from), &ASIDE_FT), apply_vector(&self.to, way));
        self.faces.iter().filter_map(|s| skin_ray_hit(s, &from, &way, far)).map(|hit| hit.0).reduce(f64::min)
    }

    /// Whether a place is within them.
    pub fn hold(&self, p: &Vec3) -> bool {
        let p = apply_point(&self.to, p);
        self.faces.iter().any(|s| skin_winding(s, &p, false).abs() > 0.5)
    }

    /// The line of the wall at the height of `at`: from the place nearest that at least to `reach` feet from it both ways, where the wall goes on so far. None where there is no wall within
    /// `reach`. It runs along `up x out`, as a `Strip` does. Without `corners` it ends at one.
    pub fn line(&self, at: &Vec3, up: &Vec3, out: &Vec3, reach: f64, corners: bool) -> Option<Vec<Vec3>> {
        let (at, up) = (apply_point(&self.to, at), apply_vector(&self.to, up));
        let left = cross(&up, &apply_vector(&self.to, out));
        let high = dot(&at, &up);
        let mut cuts: Vec<[Vec3; 2]> = vec![];
        for s in &self.faces {
            near(s, &at, reach, |t| cuts.extend(cut(&t, &up, high).filter(|[a, b]| distance(a, b) > TOUCHED_FT)));
        }
        let off = |i: &usize| nearest_on(&cuts[*i..=*i], &at).1;
        let first = (0..cuts.len()).min_by(|i, j| off(i).total_cmp(&off(j)))?;
        let [a, b] = cuts[first];
        let [a, b] = if dot(&sub(&b, &a), &left) < 0.0 { [b, a] } else { [a, b] };
        let along = sub(&b, &a);
        let mut done = vec![false; cuts.len()];
        done[first] = true;
        let mut walk = |from: Vec3, side: f64| {
            let (mut line, mut long) = (vec![from], distance(&at, &from));
            while long < reach {
                let end = line[line.len() - 1];
                let on = |i: usize| match cuts[i] {
                    [p, q] if distance(&p, &end) < JOINS_FT => Some((i, q)),
                    [p, q] if distance(&q, &end) < JOINS_FT => Some((i, p)),
                    _ => None,
                };
                let Some((i, p)) = (0..cuts.len()).filter(|i| !done[*i]).find_map(on) else { break };
                let way = sub(&p, &end);
                if !corners && length(&way) > JOINS_FT && dot(&way, &along) * side < CORNER * length(&way) * length(&along) {
                    break;
                }
                done[i] = true;
                long += length(&way);
                line.push(p);
            }
            line
        };
        let mut line = walk(a, -1.0);
        line.reverse();
        line.extend(walk(b, 1.0));
        Some(line.iter().map(|p| apply_point(&self.back, p)).collect())
    }

    /// The line of the wall by way of three of its places, the first and the last its ends, at the height of the one between. Where there is no wall, as before a bay, it goes straight on.
    /// `across`: its ends are straight across from the first and the last, which may lie off a wall that bends, as the corners of an opening do.
    pub fn between(&self, [a, mid, b]: &[Vec3; 3], up: &Vec3, out: &Vec3, across: bool) -> Vec<Vec3> {
        let level = |p: &Vec3| add_scaled(p, up, dot(&sub(mid, p), up));
        let reach = 2.0 * distance(a, mid).max(distance(mid, b)) + 1.0;
        let found = self.line(&add_scaled(mid, up, OVER_FT), up, out, reach, true).filter(|l| l.len() > 1);
        let Some(found) = found else { return vec![level(a), level(b)] };
        let s = Strip::over(found.iter().map(level).collect(), up, 1.0);
        let [from, to] = [a, b].map(|p| if across { s.across(p, &cross(up, out)) } else { s.nearest(p) });
        let mut line = if to - from > JOINS_FT { s.lines([from, to]).swap_remove(0) } else { vec![s.on(from).foot] };
        let past = |p: &Vec3, t: f64| s.half() - t.abs() < 1e-6 && distance(&level(p), &s.on(t).foot) > 0.05;
        if past(a, from) {
            line.insert(0, level(a));
        }
        if past(b, to) {
            line.push(level(b));
        }
        if line.len() > 1 { line } else { vec![level(a), level(b)] }
    }
}

/// Where a level plane cuts a triangle; None where it doesn't.
fn cut(t: &[Vec3; 3], up: &Vec3, high: f64) -> Option<[Vec3; 2]> {
    let over = t.map(|p| dot(&p, up) - high);
    let mut on = (0..3).filter_map(|i| {
        // Always from below, so that both triangles at an edge come to the very same place.
        let (a, b) = if over[i] < 0.0 { (i, (i + 1) % 3) } else { ((i + 1) % 3, i) };
        (over[a] < 0.0 && over[b] >= 0.0).then(|| lerp(&t[a], &t[b], over[a] / (over[a] - over[b])))
    });
    Some([on.next()?, on.next()?])
}

/// A line without the corners that are no farther than `by` from the straight way past them.
pub(super) fn plainer(line: &[Vec3], by: f64) -> Vec<Vec3> {
    let [first, between @ .., last] = line else { return line.to_vec() };
    let off = |p: &Vec3| nearest_on(&[[*first, *last]], p).1;
    match (1..).zip(between).map(|(i, p)| (i, off(p))).max_by(|a, b| a.1.total_cmp(&b.1)) {
        Some((i, far)) if far > by => {
            let mut out = plainer(&line[..=i], by);
            out.pop();
            out.extend(plainer(&line[i..], by));
            out
        }
        _ => vec![*first, *last],
    }
}

/// How far a line stands off the straight way between its ends, seen along `up`.
pub(super) fn bowed(line: &[Vec3], up: &Vec3) -> f64 {
    let flat = |p: &Vec3| sub(p, &scale(up, dot(p, up)));
    let [first, between @ .., last] = line else { return 0.0 };
    between.iter().map(|p| nearest_on(&[[flat(first), flat(last)]], &flat(p)).1).fold(0.0, f64::max)
}
