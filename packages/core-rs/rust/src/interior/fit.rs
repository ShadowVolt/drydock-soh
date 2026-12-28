// SPDX-License-Identifier: MIT
//! A walked space fitted to a model of any shape: floors first. Columns down through the model, the places
//! people can stand, floors made of few flat facets, raised into closed shells with upright sides and a flat top (columns.rs). The
//! method and its figures are look-ups §1.3 and §1.4; the four things they left open are in the plan.
//!
//! Under a down that turns, each patch is fitted along its own down (`sample_cell`): where one smooth floor fills the patch, on rays from
//! the middle, so neighbors meet at the same heights; anything else by columns, cut to the patch's sides.

use super::cells::Grid;
use super::columns::{fit_columns, Fitted, ROUGH_FT};
use super::gravity::{Patch, MIDDLE_FROM_FT};
use super::kept::Print;
use super::shape::Shell;
use super::solid::{Build, Solid};
use super::winding::winding;
use crate::companion::{Ceiling, Corner, FitOptions, Piece, Slope};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::geometry::ray_index::{build_ray_index, first_hits, RayIndex};
use crate::js::jsmath::cos;
use crate::mesh::Mesh;
use crate::model::mat4::{apply_point, invert_affine, Mat4};
use crate::vec3::{add_scaled, cross, dot, length, scale, sub, unit_across, unit_recip_or_zero, Vec2, Vec3};
use std::sync::{Arc, Mutex, PoisonError};

/// Look-ups §1.4: headroom 1.9 m, 45 degrees, 0.2 m from the walls, 7.5 cm on the floor, 20 cm at the sides, and the faces
/// nobody is told of.
pub const FIT_DEFAULTS: FitOptions = FitOptions {
    headroom_ft: 1.9 * FEET_PER_METER,
    max_slope_deg: 45.0,
    inset_ft: 0.2 * FEET_PER_METER,
    floor_ft: 0.075 * FEET_PER_METER,
    side_ft: 0.2 * FEET_PER_METER,
    max_faces: super::costs::WALKED_FACES.quiet,
};
/// The size of a cell, and of the coarse first pass that a preview shows.
pub const CELL_FT: f64 = 0.15 * FEET_PER_METER;
pub const COARSE_CELL_FT: f64 = 0.45 * FEET_PER_METER;
/// What `on_step` counts to.
const STEPS: f64 = 8.0;

named! {
    /// Why a fit is poor. It still comes back, and drawing the space by hand is offered.
    pub enum FitTrouble {
        LittleFloor = "little-floor",
        SplitFloors = "split-floors",
        RoughFloor = "rough-floor",
        Leaky = "leaky",
        NoFloor = "no-floor",
        // Told by edges.rs, which knows what holds an edge.
        Edge = "edge",
    }
}

#[derive(Clone, Default)]
pub struct FitResult {
    /// One closed shell a level, in the frame the model was given in. "f2" is the second level; one whose floors are planes is
    /// "p3", after the first of its pieces.
    pub shells: Vec<Shell>,
    /// The levels whose floors are planes, as ordinary pieces: a level whose floor has facets has none, and is edited as a hidden
    /// part.
    pub pieces: Vec<Piece>,
    pub floor_error_ft: f64,
    /// The place on the model's floor that is as far off, in the frame the model was given in.
    pub floor_error_at: Option<Vec3>,
    /// The share of the floor people can stand on that was kept, 0 to 1.
    pub kept_share: f64,
    /// Columns that needed the winding number or a hole filled.
    pub mended: f64,
    pub poor: Vec<FitTrouble>,
    /// What a fit of a room's parts was made from: their faces in the room's frame, the options and the size of a cell, as one number.
    /// It goes wherever the fit goes, whole; `keep_fit` asks for it. 0 for a fit of plain faces.
    pub made_from: u64,
}

/// Where the air is: inside a closed shape, or all round a body.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Air {
    Inside,
    Round,
}

/// A mesh's triangles, counterclockwise seen from the side its faces show.
fn tris_of(m: &Mesh) -> Vec<[Vec3; 3]> {
    // The game stores them clockwise.
    m.shape.pos.view().tris().map(|[a, b, c]| [*c, *b, *a]).collect()
}

fn turned_over(t: &[[Vec3; 3]]) -> Vec<[Vec3; 3]> {
    t.iter().map(|[a, b, c]| [*c, *b, *a]).collect()
}

fn volume(tris: &[[Vec3; 3]]) -> f64 {
    let Some(o) = tris.first().map(|t| t[0]) else { return 0.0 };
    tris.iter().map(|t| dot(&sub(&t[0], &o), &cross(&sub(&t[1], &o), &sub(&t[2], &o)))).sum::<f64>() / 6.0
}

/// Fits a walked space to closed or leaky faces. `on_step` hears how much is done, of how much; false stops the work with
/// `given::stopped()`. The same faces and options give the same shells. People are inside the faces, whichever way those show.
pub fn fit_walked(faces: &Arc<Mesh>, o: &FitOptions, cell_ft: f64, on_step: &mut dyn FnMut(f64, f64) -> bool) -> Result<FitResult, SohError> {
    let mut tris = tris_of(faces);
    if volume(&tris) > 0.0 {
        tris = turned_over(&tris);
    }
    told(fit_columns(&tris, Air::Inside, false, None, o, cell_ft, &mut |k| on_step(k, STEPS))?)
}

fn told(f: Fitted) -> Result<FitResult, SohError> {
    let mut out = FitResult { floor_error_ft: f.error_ft, floor_error_at: f.error_at, kept_share: f.kept_share, mended: f.mended, poor: f.poor, ..FitResult::default() };
    for (i, l) in f.levels.iter().enumerate() {
        let mut key = format!("f{}", i + 1);
        if let Some(flat) = &l.flat {
            key = format!("p{}", out.pieces.len() + 1);
            for (ring, [z, x, y], top) in flat {
                let outline = ring.iter().map(|p| Corner { at: *p, bulge: None }).collect();
                let id = format!("p{}", out.pieces.len() + 1).into();
                out.pieces.push(Piece { id, outline, floor: Slope { z: *z, x: *x, y: *y }, ceiling: Ceiling::Slope(Slope { z: *top, x: 0.0, y: 0.0 }) });
            }
        }
        out.shells.push(Shell { key, faces: l.solid.mesh("the walkable space")? });
    }
    Ok(out)
}

/// The fit of a room's space to the parts it is made of, in the room's frame, kept while neither changes. The app calls it with a
/// step of its own before the edit, so the edit finds it done.
pub fn fit_of(d: &Arc<Design>, of: &[PartId], frame: &Mat4, o: &FitOptions, on_step: &mut dyn FnMut(f64, f64) -> bool) -> Result<Arc<FitResult>, SohError> {
    let m = model_faces(d, of, frame)?;
    // A room moved with its model has the same one in its frame but for rounding.
    let same = |t: &[[Vec3; 3]]| t.len() == m.tris.len() && t.iter().flatten().zip(m.tris.iter().flatten()).all(|(p, q)| (0..3).all(|k| (p[k] - q[k]).abs() < 1e-6));
    if let Some(h) = held().iter().find(|h| h.1 == *o && same(&h.0)) {
        return Ok(h.2.clone());
    }
    if !on_step(0.0, STEPS) {
        return Err(crate::given::stopped());
    }
    let r = Arc::new(fit_at(&m, o, CELL_FT, on_step)?);
    hold(&m, o, r.clone());
    Ok(r)
}

/// `fit_of` in large cells, for a first look at it. Nothing is kept.
pub fn fit_coarse(d: &Arc<Design>, of: &[PartId], frame: &Mat4, o: &FitOptions) -> Result<FitResult, SohError> {
    fit_at(&model_faces(d, of, frame)?, o, COARSE_CELL_FT, &mut |_, _| true)
}

/// Keeps a fit made elsewhere, from the same design in a thread of its own, where `fit_of` looks first. Refused when it was made from other
/// faces, another frame, other options or in large cells: a late answer to a shape that has changed since.
pub fn keep_fit(d: &Arc<Design>, of: &[PartId], frame: &Mat4, o: &FitOptions, r: Arc<FitResult>) -> Result<(), SohError> {
    let m = model_faces(d, of, frame)?;
    if r.made_from != made_from(&m, o, CELL_FT) {
        return Err(SohError::new("this fit was made for another shape of the model, or with other options. Nothing was changed."));
    }
    hold(&m, o, r);
    Ok(())
}

type Held = (Arc<Vec<[Vec3; 3]>>, FitOptions, Arc<FitResult>);

/// The last fits made, each with the model it is of.
fn held() -> std::sync::MutexGuard<'static, Vec<Held>> {
    static HELD: Mutex<Vec<Held>> = Mutex::new(vec![]);
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

fn hold(m: &ModelFaces, o: &FitOptions, r: Arc<FitResult>) {
    let mut held = held();
    held.retain(|h| h.2.made_from != r.made_from);
    if held.len() >= 16 {
        held.remove(0);
    }
    held.push((m.tris.clone(), *o, r));
}

fn fit_at(faces: &ModelFaces, o: &FitOptions, cell_ft: f64, on_step: &mut dyn FnMut(f64, f64) -> bool) -> Result<FitResult, SohError> {
    let m = fit_model(faces, true, &|_| Some([0.0, 0.0, 1.0]));
    let made = told(fit_columns(&m.tris, m.air, false, None, o, cell_ft, &mut |k| on_step(k, STEPS))?)?;
    Ok(FitResult { made_from: made_from(faces, o, cell_ft), ..made })
}

fn made_from(m: &ModelFaces, o: &FitOptions, cell_ft: f64) -> u64 {
    // On from the model's own hash.
    let mut h = Print(m.print);
    [o.headroom_ft, o.max_slope_deg, o.inset_ft, o.floor_ft, o.side_ft, o.max_faces, cell_ft].iter().for_each(|x| h.put(*x));
    h.0
}

/// The triangles of some parts in a room's frame, counterclockwise seen from the side they show: cheap beside a `Model`, so what is kept is
/// looked for by them.
pub(super) struct ModelFaces {
    tris: Arc<Vec<[Vec3; 3]>>,
    /// A hash of their corners, the same for a model that moved with its room.
    pub print: u64,
}

pub(super) fn model_faces(d: &Arc<Design>, of: &[PartId], frame: &Mat4) -> Result<ModelFaces, SohError> {
    let to_room = invert_affine(frame)?;
    let mut tris: Vec<[Vec3; 3]> = vec![];
    for id in of {
        let p = d.parts.held(*id).ok_or_else(|| SohError::new(format!("the room is fitted to part {id}, which isn't in this ship. Nothing was changed.")))?;
        // A part with states is taken as it stands first.
        if let Some(m) = p.meshes().next() {
            tris.extend(tris_of(m).iter().map(|t| t.map(|q| apply_point(&to_room, &q))));
        }
    }
    let mut h = Print::new();
    tris.iter().flatten().for_each(|p| h.near(p));
    Ok(ModelFaces { tris: Arc::new(tris), print: h.0 })
}

/// The same of faces that are in the room's frame already.
pub(super) fn faces_as_model(m: &Mesh) -> ModelFaces {
    let tris = tris_of(m);
    let mut h = Print::new();
    tris.iter().flatten().for_each(|p| h.near(p));
    ModelFaces { tris: Arc::new(tris), print: h.0 }
}

/// A model to stand on: its triangles counterclockwise seen from the air, in the room's frame.
pub(super) struct Model {
    tris: Arc<Vec<[Vec3; 3]>>,
    air: Air,
    index: RayIndex,
}

/// The faces of some parts as a model, in a room's frame. `inside`: people walk within it, else on it. `up` gives the up at a place.
///
/// A model of a room shows its faces to the room, and a hull with an inner skin shows that; so the air is where faces show. A closed
/// shape that shows outward only stands for the space itself: it has no floor that way, and is turned over.
pub(super) fn fit_model(faces: &ModelFaces, inside: bool, up: &dyn Fn(&Vec3) -> Option<Vec3>) -> Model {
    let mut m = Model::new(faces.tris.clone(), Air::Round);
    if inside {
        if volume(&m.tris) < 0.0 {
            m.air = Air::Inside;
        } else if !m.has_floor_under_roof(up) {
            m = Model::new(Arc::new(turned_over(&m.tris)), Air::Inside);
        }
    }
    m
}

/// The same for people inside hull parts, whose faces look away from them: `within` are places where they are. A bay or a step on the hull's outside has a floor under a roof as well, and is no room
/// for that. Only a hull with an inner skin shows its faces to those inside.
pub(super) fn fit_in_hull(faces: &ModelFaces, within: &[Vec3], up: &dyn Fn(&Vec3) -> Option<Vec3>) -> Model {
    let away = within.iter().filter(|p| winding(&faces.tris, p) > 0.5).count();
    if 2 * away > within.len() && volume(&faces.tris) >= 0.0 {
        return Model::new(Arc::new(turned_over(&faces.tris)), Air::Inside);
    }
    fit_model(faces, true, up)
}

impl Model {
    fn new(tris: Arc<Vec<[Vec3; 3]>>, air: Air) -> Model {
        let flat: Vec<f64> = tris.iter().flatten().flatten().copied().collect();
        let owner: Vec<i32> = (0..tris.len() as i32).collect();
        Model { index: build_ray_index(&flat, &owner), tris, air }
    }

    fn normal(&self, t: usize) -> Vec3 {
        let t = &self.tris[t];
        unit_recip_or_zero(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])))
    }

    /// The first triangle on the way from a to b, and how far along.
    fn hit(&self, a: &Vec3, b: &Vec3) -> Option<(usize, f64)> {
        let (mut who, mut at) = (vec![], vec![]);
        first_hits(&self.index, a, b, &mut who, &mut at);
        (who[0] >= 0).then(|| (who[0] as usize, length(&sub(&[at[0], at[1], at[2]], a))))
    }

    /// Whether some face that shows upward has another over it that shows down.
    fn has_floor_under_roof(&self, up: &dyn Fn(&Vec3) -> Option<Vec3>) -> bool {
        (0..self.tris.len()).any(|i| {
            let t = &self.tris[i];
            let c: Vec3 = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
            let Some(u) = up(&c).filter(|u| dot(u, &self.normal(i)) > 0.7) else { return false };
            let from = add_scaled(&c, &u, 0.01);
            self.hit(&from, &add_scaled(&from, &u, 1000.0)).is_some_and(|h| h.1 > 3.0 && dot(&self.normal(h.0), &u) < 0.0)
        })
    }

    /// The triangles people could stand on, where `up` gives the up at a place.
    pub fn floors(&self, up: impl Fn(&Vec3) -> Option<Vec3>, max_slope_deg: f64) -> Vec<[Vec3; 3]> {
        let least = cos(max_slope_deg.to_radians());
        let stands = |i: &usize| {
            let t = &self.tris[*i];
            let c: Vec3 = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
            up(&c).is_some_and(|u| dot(&u, &self.normal(*i)) >= least)
        };
        (0..self.tris.len()).filter(stands).map(|i| self.tris[i]).collect()
    }
}

// ------------------------------------------------------------------ one patch at a time

/// Shares of a cell's rays each way: eight steps, so floors of 1, 2, 4 and 8 facets a side stand on the same ones.
const RAYS: usize = 8;
/// How far beside a ray its second goes, as a share of the cell.
const SLIP: f64 = 1e-6;

enum Laid {
    /// Rays from the middle, a floor corner on each.
    Rays { grid: Grid, m: usize, n: usize, at: Vec<Vec3> },
    /// Shells of columns along the cell's up, cut to its sides.
    Columns(Vec<Solid>),
}

/// The floor of one cell.
pub(super) struct CellFit {
    /// Its highest place, along the cell's up from the middle.
    pub high: f64,
    pub error_ft: f64,
    laid: Laid,
}

/// The floor of a cell, or None where it has none. `inward`: people stand on the model's outside, their up away from the middle.
pub(super) fn sample_cell(model: &Model, cell: &Patch, o: &FitOptions, inward: bool) -> Result<Option<CellFit>, SohError> {
    let (Some(grid), Some(up)) = (&cell.grid, cell.up) else { return Ok(None) };
    let far = model.tris.iter().flatten().map(|p| length(&sub(p, &cell.middle))).fold(1.0, f64::max) * 1.5 + 10.0;
    let way = if inward { -1.0 } else { 1.0 };
    // How far out the first floor on a ray is, and whether it is one: under a middle whatever is met first; on the outside the first face out
    // of the model with room over it, since the ray may go on into another side of the same model.
    let cast = |(from, out): (Vec3, Vec3)| -> Option<(f64, bool)> {
        let hit = |at: f64| model.hit(&add_scaled(&from, &out, at), &add_scaled(&from, &out, far)).map(|(t, d)| (dot(&model.normal(t), &out) * way < 0.0, at + d));
        let first = hit(0.0)?;
        if !inward {
            return Some((first.1, first.0));
        }
        let mut next = Some(first);
        for _ in 0..16 {
            let Some((floor, at)) = next else { break };
            next = hit(at + 0.02);
            if floor && next.is_none_or(|n| n.1 - at >= o.headroom_ft) {
                return Some((at, true));
            }
        }
        Some((first.1, false))
    };
    let reach = cast(grid.ray(0.5, 0.5)).map_or(far / 2.0, |h| h.0);
    let grid = grid.trimmed(&cell.open, o.inset_ft, super::costs::PATCH_OVERLAP_FT / 2.0, reach);
    let mut rays = vec![];
    let mut out: Vec<Option<(f64, bool)>> = vec![];
    for j in 0..=RAYS {
        for i in 0..=RAYS {
            let (u, v) = (i as f64 / RAYS as f64, j as f64 / RAYS as f64);
            let r = grid.ray(u, v);
            rays.push(r);
            // A model cut as evenly as the cells are has its edges right on the rays, and one may slip between two of its triangles, to meet
            // nothing or a floor far beyond. So a second goes a hair beside each, and the nearer floor is the one.
            let two = [cast(r), cast(grid.ray(u + SLIP, v - 0.3 * SLIP))];
            out.push(two.into_iter().flatten().min_by(|a, b| b.1.cmp(&a.1).then(a.0.total_cmp(&b.0))));
        }
    }
    if out.iter().all(Option::is_none) {
        return Ok(None);
    }
    let far_out: Vec<f64> = out.iter().flatten().filter(|h| h.1).map(|h| h.0).collect();
    if far_out.len() == out.len() {
        // Under the middle people need their height; standing outside there is always room.
        if !inward && far_out.iter().fold(f64::INFINITY, |a, b| a.min(*b)) < o.headroom_ft {
            return Ok(None);
        }
        let at: Vec<Vec3> = rays.iter().zip(&far_out).map(|((from, dir), r)| add_scaled(from, dir, *r)).collect();
        if smooth(&at, &up, o.max_slope_deg) && !walled(model, &at, &rays, way) && !more_below(model, cell, &rays, &far_out, way, o.headroom_ft, far) {
            let (m, n, error_ft) = facets(&rays, &at, o.floor_ft);
            if error_ft <= ROUGH_FT {
                let k = RAYS + 1;
                let corners: Vec<Vec3> = (0..=n).flat_map(|j| (0..=m).map(move |i| (i, j))).map(|(i, j)| at[j * (RAYS / n) * k + i * (RAYS / m)]).collect();
                let high = corners.iter().map(|p| dot(&sub(p, &cell.middle), &up)).fold(f64::NEG_INFINITY, f64::max);
                return Ok(Some(CellFit { high, error_ft, laid: Laid::Rays { grid, m, n, at: corners } }));
            }
        }
    }
    by_columns(model, cell, &up, o, inward, reach)
}

/// Whether neighbors on the grid of rays are one floor no steeper than people walk.
fn smooth(at: &[Vec3], up: &Vec3, max_slope_deg: f64) -> bool {
    let k = RAYS + 1;
    let most = crate::js::jsmath::tan((max_slope_deg + 15.0).min(80.0).to_radians());
    let near = |a: &Vec3, b: &Vec3| {
        let d = sub(b, a);
        let rise = dot(&d, up);
        rise.abs() <= 0.1 + most * length(&sub(&d, &scale(up, rise)))
    };
    (0..k * k).all(|i| (i % k == RAYS || near(&at[i], &at[i + 1])) && (i + k >= k * k || near(&at[i], &at[i + k])))
}

/// Whether something stands across the floor at a body's middle.
fn walled(model: &Model, at: &[Vec3], rays: &[(Vec3, Vec3)], way: f64) -> bool {
    let k = RAYS + 1;
    let place = |i: usize| add_scaled(&at[i], &rays[i].1, -way * 3.0);
    [0, RAYS / 2, RAYS].iter().any(|j| (0..RAYS).any(|i| model.hit(&place(j * k + i), &place(j * k + i + 1)).is_some() || model.hit(&place(i * k + j), &place((i + 1) * k + j)).is_some()))
}

/// Whether another floor of this cell, with room over it, lies past the first.
fn more_below(model: &Model, cell: &Patch, rays: &[(Vec3, Vec3)], out: &[f64], way: f64, headroom: f64, far: f64) -> bool {
    let k = RAYS + 1;
    [0, RAYS / 2, RAYS].iter().flat_map(|j| [0, RAYS / 2, RAYS].map(|i| j * k + i)).any(|i| {
        let (from, dir) = &rays[i];
        let hit = |at: f64| model.hit(&add_scaled(from, dir, at), &add_scaled(from, dir, far)).map(|(t, d)| (dot(&model.normal(t), dir) * way < 0.0, at + d));
        let mut at = out[i];
        for _ in 0..16 {
            let Some((floor, next)) = hit(at + 0.02) else { return false };
            // The room over it: what lies on toward the up, which is the way out on the outside, the way back under a middle.
            let over = if way > 0.0 { next - at } else { hit(next + 0.02).map_or(f64::INFINITY, |n| n.1 - next) };
            let p = add_scaled(from, dir, next);
            if floor && over >= headroom && cell.sides.iter().all(|s| dot(&sub(&p, &s.point), &s.normal) <= 0.05) {
                return true;
            }
            at = next;
        }
        false
    })
}

/// The fewest facets each way that keep the floor within `by` of every ray's own place, and how far off they are.
fn facets(rays: &[(Vec3, Vec3)], at: &[Vec3], by: f64) -> (usize, usize, f64) {
    let k = RAYS + 1;
    let error = |m: usize, n: usize| -> f64 {
        let (a, b) = (RAYS / m, RAYS / n);
        let mut most = 0.0_f64;
        for j in 0..k {
            for i in 0..k {
                let (p, q) = ((i / a).min(m - 1) * a, (j / b).min(n - 1) * b);
                let (u, v) = ((i - p) as f64 / a as f64, (j - q) as f64 / b as f64);
                let c = |x: usize, y: usize| &at[y * k + x];
                // The two triangles meet along the way from the first corner to the last.
                let t = if u >= v { [c(p, q), c(p + a, q), c(p + a, q + b)] } else { [c(p, q), c(p + a, q + b), c(p, q + b)] };
                let nrm = cross(&sub(t[1], t[0]), &sub(t[2], t[0]));
                let (from, dir) = &rays[j * k + i];
                let r = dot(&sub(t[0], from), &nrm) / dot(dir, &nrm);
                most = most.max(length(&sub(&add_scaled(from, dir, r), &at[j * k + i])));
            }
        }
        if most.is_nan() { f64::INFINITY } else { most }
    };
    let mut all: Vec<(usize, usize)> = [1, 2, 4, 8].iter().flat_map(|m| [1, 2, 4, 8].map(|n| (*m, n))).collect();
    all.sort_by_key(|(m, n)| (m * n, m.max(n) - m.min(n)));
    let mut best = (RAYS, RAYS, f64::INFINITY);
    for (m, n) in all {
        let e = error(m, n);
        if e <= by {
            return (m, n, e);
        }
        if e < best.2 {
            best = (m, n, e);
        }
    }
    best
}

/// A cell's floors by columns along its own up, for what isn't one smooth floor.
fn by_columns(model: &Model, cell: &Patch, up: &Vec3, o: &FitOptions, inward: bool, reach: f64) -> Result<Option<CellFit>, SohError> {
    let Some(grid) = &cell.grid else { return Ok(None) };
    let x = unit_across(up);
    let y = cross(up, &x);
    let m = &cell.middle;
    let frame: Mat4 = [x[0], y[0], up[0], m[0], x[1], y[1], up[1], m[1], x[2], y[2], up[2], m[2], 0.0, 0.0, 0.0, 1.0];
    let to_cell = invert_affine(&frame)?;
    // The cell from above, somewhat past the floor its middle ray found, and as far round it as its edges lose to the set-in.
    let reach = reach + MIDDLE_FROM_FT;
    let (mut lo, mut hi): (Vec2, Vec2) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for (u, v) in [(0.0, 0.0), (0.5, 0.0), (1.0, 0.0), (0.0, 0.5), (1.0, 0.5), (0.0, 1.0), (0.5, 1.0), (1.0, 1.0)] {
        let (from, dir) = grid.ray(u, v);
        for r in [0.0, reach] {
            let p = apply_point(&to_cell, &add_scaled(&from, &dir, r));
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    let more = o.inset_ft + 4.0 * CELL_FT;
    let within = [lo.map(|v| v - more), hi.map(|v| v + more)];
    // Floors past the middle are other cells'.
    let between = if inward { [0.0, f64::INFINITY] } else { [f64::NEG_INFINITY, 0.0] };
    let tris: Vec<[Vec3; 3]> = model.tris.iter().map(|t| t.map(|p| apply_point(&to_cell, &p))).collect();
    // On the outside the floors of the far side look up as well, but under the middle.
    let near = |t: &[Vec3; 3]| (0..2).all(|k| t.iter().any(|p| p[k] >= within[0][k]) && t.iter().any(|p| p[k] <= within[1][k]));
    let some: Vec<[Vec3; 3]> = if model.air == Air::Round && !inward { tris } else { tris.into_iter().filter(near).collect() };
    let f = fit_columns(&some, model.air, inward, Some((within, between)), o, CELL_FT, &mut |_| true)?;
    let mut parts = vec![];
    for l in &f.levels {
        let mut s = l.solid.moved(&frame);
        for p in &cell.sides {
            s = s.clip(&p.normal, dot(&p.point, &p.normal))?;
        }
        // The half of the space on this side of the middle.
        s = s.clip(&scale(up, if inward { -1.0 } else { 1.0 }), if inward { -dot(m, up) } else { dot(m, up) })?;
        if s.volume() > 0.5 {
            parts.push(s);
        }
    }
    let floors = parts.iter().flat_map(|s| s.faces.iter().filter(|x| dot(&x.n, up) < -0.7).flat_map(|x| x.ring.iter().map(|i| dot(&sub(&s.at[*i as usize], m), up))));
    let high = floors.fold(f64::NEG_INFINITY, f64::max);
    Ok(high.is_finite().then_some(CellFit { high, error_ft: f.error_ft, laid: Laid::Columns(parts) }))
}

/// A cell's walked space, from its floor to `top` along its up from the middle.
pub(super) fn raise_cell(f: &CellFit, cell: &Patch, top: f64) -> Result<Vec<Solid>, SohError> {
    let Some(up) = cell.up else { return Ok(vec![]) };
    let (grid, m, n, at) = match &f.laid {
        Laid::Columns(parts) => {
            return parts.iter().map(|s| s.clip(&up, dot(&cell.middle, &up) + top)).filter(|s| s.as_ref().map_or(true, |s| !s.is_empty())).collect();
        }
        Laid::Rays { grid, m, n, at } => (grid, *m, *n, at),
    };
    let p = |i: usize, j: usize| at[j * (m + 1) + i];
    let lid = |u: f64, v: f64| {
        let (from, dir) = grid.ray(u, v);
        add_scaled(&from, &dir, (top - dot(&sub(&from, &cell.middle), &up)) / dot(&dir, &up))
    };
    let (t00, t10, t01, t11) = (lid(0.0, 0.0), lid(1.0, 0.0), lid(0.0, 1.0), lid(1.0, 1.0));
    let mut b = Build::default();
    for j in 0..n {
        for i in 0..m {
            b.add(&[p(i, j), p(i + 1, j), p(i + 1, j + 1)]);
            b.add(&[p(i, j), p(i + 1, j + 1), p(i, j + 1)]);
        }
    }
    // The sides turn inward along a floor that bends, so they can't be fans.
    b.add_outline(&(0..=m).rev().map(|i| p(i, 0)).chain([t00, t10]).collect::<Vec<_>>())?;
    b.add_outline(&(0..=m).map(|i| p(i, n)).chain([t11, t01]).collect::<Vec<_>>())?;
    b.add_outline(&(0..=n).map(|j| p(0, j)).chain([t01, t00]).collect::<Vec<_>>())?;
    b.add_outline(&(0..=n).rev().map(|j| p(m, j)).chain([t10, t11]).collect::<Vec<_>>())?;
    b.add_bent(&[t00, t01, t11, t10]);
    Ok(vec![b.done()])
}
