// SPDX-License-Identifier: MIT
//! The space people have in a closed hull part: all of its inside, moved in by the step the game stops people at. It is worked out from the part as it is without the holes Drydock
//! cut into it, in the room's frame, before anything is cut out of it, and it is kept by the part's faces there, so a part that moved with its room costs nothing.
//!
//! A part of few flat faces has its own faces moved in. Any other has rings of one outline along its longest line, larger and smaller so that they stay inside. What comes out is
//! closed, crosses neither itself nor the hull, and lies nowhere outside the part; a part that gives no such space is refused with the reason (`NoSpace`).
//!
//! Pitfall: `Build::done` turns a solid the right way out, so a shape that folded through itself comes out of it looking sound. Its volume is asked for before that.

use super::costs::{hull_inset_ft, LEAST_HULL_INSET_FT, PATCH_OVERLAP_FT, WALKED_FACES};
use super::cuts::whole_for_rooms;
use super::extent::walked_space;
use super::fit::FIT_DEFAULTS;
use super::gravity::MIDDLE_FROM_FT;
use super::kept::{Print, PrintKept};
use super::players;
use super::shape::{separate, Shell, MIDDLE_FT};
use super::solid::{Build, Flat, Solid};
use super::solids::directions;
use super::split::bodies;
use super::stand::{long_way, stands_in, wall_way, Stands};
use super::work::Work;
use crate::build::hull::kernel::{plane_axes, signed_volume, Tri, TriGrid};
use crate::build::hull::rings::goes_through;
use crate::build::shapes::reverse_facing;
use crate::companion::{GravityDown, RoomRecord, Space};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::rasterise::mesh_tris;
use crate::geometry::voids::open_edges;
use crate::geometry::walls::{skin_distance, skin_of_faces, skin_segment_hits, skin_winding, skin_within, Skin};
use crate::js::jsmath::{cos, sin};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::mat4::{apply_point, invert_affine, Mat4};
use crate::model::transform::transform_faces;
use crate::texture::charts::eigen_sym;
use crate::vec3::{add, add_scaled, box_of, cross, dot, length, lerp, mid, newell, scale, sub, unit_div_or_x, Bounds, Vec2, Vec3};
use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::Arc;

/// How far from the hull somebody's middle needs to be, beside the step the space is moved in by: 1 ft for the default human.
pub(super) const PERSON_FT: f64 = 1.0;
/// The least of what lies the step in from the hull that a space may keep.
const LEAST_KEPT: f64 = 2.0 / 3.0;
/// And as much of it as is good enough to look no further.
const GOOD: f64 = 0.9;
/// A ring's corners, the stretches between rings, and the places a ring may be at.
const POINTS: usize = 12;
const STRETCHES: usize = 5;
/// What is tried where those hold too little, as in a hull with a waist or a notch: more stretches, and rings each of an outline of its own, whose sides are bent and take two faces each.
const FINER: [(usize, bool); 2] = [(10, false), (9, true)];
/// How large a ring may be there, of what it could be: where a hull is narrower between two rings than at either, smaller ones have their straight sides clear of it.
const SMALLER: [f64; 3] = [1.0, 0.88, 0.76];
const STATIONS: usize = 24;
/// A ring stretch may come this much nearer to the hull than its corners do, as a share.
const NEARER: f64 = 0.95;
/// Rings stay this far from the hull at the least, so that they don't go through it by a hair.
const NEAREST_FT: f64 = 0.01;

named! {
    /// How a space was worked out: from the part's own faces, or by rings along it.
    pub enum Way { Faces = "faces", Rings = "rings" }
}

/// The space, in the room's frame.
#[derive(Clone)]
pub(super) struct FilledSpace {
    /// One, "in". With gravity over a round hull the floors under it as well, "f1" or "p1" and on, as a fit has them.
    pub shells: Vec<Shell>,
    pub way: Way,
    /// The share of the part's inside that it is, 0 to 1.
    #[allow(dead_code)]
    pub kept_share: f64,
    /// How far from the hull people stop at most.
    pub farthest_ft: f64,
    /// The roomiest place in it.
    pub at: Vec3,
}

/// Why a part gives no space.
#[derive(Clone, Debug)]
pub(super) enum NoSpace {
    /// It has an open edge there.
    Open { at: Vec3 },
    InsideOut,
    Narrow { wide_ft: f64 },
    /// Neither way gives a sound space that is large enough.
    NoWay,
    /// The part isn't in the ship any more.
    Gone,
}

/// The space of a room whose walked space is `Space::Filled`, before anything is cut out of it. With no gravity, and under a down that turns, it is the whole form.
pub(super) fn filled(w: &Work, r: &RoomRecord) -> Result<Result<Arc<FilledSpace>, NoSpace>, SohError> {
    let Some(Space::Filled { inset_ft, .. }) = walked_space(r) else { return Ok(Err(NoSpace::NoWay)) };
    let shell = match shell_of(w, r)? {
        Ok(s) => s,
        Err(why) => return Ok(Err(why)),
    };
    filled_kept(&shell, *inset_ft, down_of(r), PERSON_FT * players::size(w.companion()))
}

/// Whether a part has a space for a room with this down and this distance to the hull: its whole faces in the room's frame, and which of its shells. What is worked out for that is kept, and the room
/// made then finds it.
pub(super) fn gives_space(m: &Arc<Mesh>, inset_ft: f64, down: Vec3, at: &Vec3, w: &Work) -> Result<bool, SohError> {
    let Ok(shell) = shell_at(m, Some(at)) else { return Ok(false) };
    Ok(filled_kept(&shell, inset_ft, Some(down), PERSON_FT * players::size(w.companion()))?.is_ok())
}

fn filled_kept(shell: &Arc<Mesh>, inset_ft: f64, down: Option<Vec3>, person: f64) -> Result<Result<Arc<FilledSpace>, NoSpace>, SohError> {
    static SPACES: PrintKept<Result<Arc<FilledSpace>, NoSpace>> = PrintKept::new(64);
    let mut print = Print::new();
    shell.shape.pos.view().iter().chain(&down).for_each(|p| print.near(p));
    // Which of the two there is.
    print.put(f64::from(u8::from(down.is_some())));
    print.put(inset_ft);
    print.put(person);
    SPACES.get_or(print.0, || Ok(filled_for(shell, inset_ft, down, person)?.map(Arc::new)))
}

/// The shell of its hull parts that a room fills, in its frame.
fn shell_of(w: &Work, r: &RoomRecord) -> Result<Result<Arc<Mesh>, NoSpace>, SohError> {
    let Some(Space::Filled { of, .. }) = walked_space(r) else { return Ok(Err(NoSpace::NoWay)) };
    let mut all = MeshBuilder::new(0, 0);
    for id in of {
        if let Some(m) = whole_for_rooms(w, *id)? {
            all.copy_faces(&m, 0..m.faces());
        }
    }
    let all = all.finish(None);
    if all.faces() == 0 {
        return Ok(Err(NoSpace::Gone));
    }
    let m = transform_faces(&all, &invert_affine(&r.frame)?)?;
    let at = if let Space::Hull { at, .. } = &r.seen { Some(*at) } else { None };
    // What a room keeps is in its own frame; what is told is in the ship.
    let in_ship = |why: NoSpace| if let NoSpace::Open { at } = why { NoSpace::Open { at: apply_point(&r.frame, &at) } } else { why };
    Ok(shell_at(&m, at.as_ref()).map_err(in_ship))
}

/// The roomiest place in the hull parts a room fills, in its frame, also where no walkable space comes of them.
pub(super) fn roomiest_in(w: &Work, r: &RoomRecord) -> Result<Result<Vec3, NoSpace>, SohError> {
    Ok(shell_of(w, r)?.and_then(|m| Hull::new(&m).map(|h| h.roomiest().0).ok_or(NoSpace::NoWay)))
}

/// The down of a room with gravity, in its frame. None where people float, and under one that turns.
pub(super) fn down_of(r: &RoomRecord) -> Option<Vec3> {
    match r.gravity.first() {
        None => Some([0.0, 0.0, -1.0]),
        Some(g) if !g.on => None,
        Some(g) => match &g.down {
            GravityDown::Flat { dir } => Some(unit_div_or_x(dir)),
            GravityDown::Floor => Some([0.0, 0.0, -1.0]),
            _ => None,
        },
    }
}

/// How far from the hull a new room in a part ends, for its record: by how wide the part is where it is widest. `at`: a place in the ship in the shell that is meant.
#[allow(dead_code)]
pub(super) fn inset_for(w: &Work, part: PartId, at: Option<&Vec3>) -> Result<f64, SohError> {
    let shell = whole_for_rooms(w, part)?.and_then(|m| shell_at(&m, at).ok());
    let deep = shell.and_then(|m| Hull::new(&m)).map_or(0.0, |h| h.roomiest().1);
    // Larger people have room no farther from the hull than this.
    let most = deep - 1.02 * PERSON_FT * players::size(w.companion());
    Ok(hull_inset_ft(2.0 * deep).min(most.max(LEAST_HULL_INSET_FT)))
}

/// The space of a part's whole faces, in the frame they are given in, `inset_ft` from them: 0 is the hull's own faces, or rings up to them. `floors_at`: the down of a room with gravity, whose floor sides stay where they are; `at`: which shell of a
/// part that has several.
pub(super) fn filled_of(m: &Arc<Mesh>, inset_ft: f64, floors_at: Option<Vec3>, at: Option<&Vec3>) -> Result<Result<FilledSpace, NoSpace>, SohError> {
    match shell_at(m, at) {
        Ok(shell) => filled_for(&shell, inset_ft, floors_at, PERSON_FT),
        Err(why) => Ok(Err(why)),
    }
}

/// The same of one closed shell, for people of a size.
fn filled_for(shell: &Arc<Mesh>, inset: f64, down: Option<Vec3>, person_ft: f64) -> Result<Result<FilledSpace, NoSpace>, SohError> {
    let Some(h) = Hull::new(shell) else { return Ok(Err(NoSpace::NoWay)) };
    let (at, deep) = h.roomiest();
    if deep < person_ft + inset {
        return Ok(Err(NoSpace::Narrow { wide_ft: 2.0 * deep }));
    }
    let own = h.areas <= WALKED_FACES.note as usize;
    let done = |shells: Vec<Shell>, form: &Arc<Mesh>, way: Way| FilledSpace { shells, way, kept_share: signed_volume(form) / h.volume, farthest_ft: h.farthest(form), at };
    let all = |l: Vec<Arc<Mesh>>| -> Vec<Shell> { l.into_iter().enumerate().map(|(i, faces)| Shell { key: if i == 0 { "in".to_owned() } else { format!("in {}", i + 1) }, faces }).collect() };
    // Its own floors, exactly.
    if let (Some(down), true) = (&down, own) {
        if let Some(form) = moved_in(shell, &|f| if is_floor(&f.n, down) { 0.0 } else { inset })?.filter(|f| h.enough(f, inset)) {
            if let Some(l) = upright(&form, down)? {
                return Ok(Ok(done(all(l), &form, Way::Faces)));
            }
        }
    }
    let faces = if own { moved_in(shell, &|_| inset)?.filter(|f| h.enough(f, inset) && h.clear(f, inset)) } else { None };
    let (form, way) = match faces {
        Some(f) => (f, Way::Faces),
        None => match h.rings(inset.max(NEAREST_FT))?.filter(|f| h.enough(f, inset)) {
            Some(f) => (f, Way::Rings),
            None => return Ok(Err(NoSpace::NoWay)),
        },
    };
    let shells = match &down {
        Some(down) => with_floors(shell, &form, down, inset, person_ft / PERSON_FT)?,
        None => all(vec![form.clone()]),
    };
    Ok(Ok(done(shells, &form, way)))
}

/// The reason in words, `part` being the part's name.
pub(super) fn refusal(why: &NoSpace, part: &str) -> String {
    match why {
        NoSpace::Open { at: [x, y, z] } => format!("{part} isn't closed: it has an open edge at ({x:.1}, {y:.1}, {z:.1})"),
        NoSpace::InsideOut => format!("{part} is inside out: its faces face inward"),
        NoSpace::Narrow { wide_ft } => format!("{part} is only {} wide inside, too narrow for a person", super::shape::long(*wide_ft)),
        NoSpace::NoWay => format!("{part} is too complex to fill in one piece. Draw a room in it"),
        NoSpace::Gone => format!("{part} was made from a hull part that isn't in this ship any more"),
    }
}

/// The same for one who asks for a room of the part, with what works for it as it is. A part that isn't closed may still have floors, and may have none, so nothing is promised.
pub(super) fn refusal_to_make(why: &NoSpace, part: &str) -> String {
    let why_not = refusal(why, part);
    if let NoSpace::Open { .. } = why { format!("{why_not}. Close it there, or Shift+click the part to fit a room to the floors it has, or draw a room in it") } else { why_not }
}

// ------------------------------------------------------------------ the part

/// The shell of a part whose inside is meant, its faces facing away from that: the smallest round a place, else the largest. A hollow in a shell, as in a hull with two skins, is a
/// space of its own.
fn shell_at(m: &Arc<Mesh>, at: Option<&Vec3>) -> Result<Arc<Mesh>, NoSpace> {
    let sets = separate(m);
    let n = sets.iter().max().map_or(0, |k| k + 1);
    let mut each: Vec<MeshBuilder> = (0..n).map(|_| MeshBuilder::new(0, 0)).collect();
    let mut t = 0;
    for f in 0..m.faces() {
        // A face's triangles are of one set.
        if let Some(b) = sets.get(t).and_then(|k| each.get_mut(*k)) {
            b.copy_face(m, f);
        }
        t += m.tris(f).len();
    }
    let (mut shells, mut open): (Vec<Arc<Mesh>>, Vec<Arc<Mesh>>) = each.into_iter().map(|b| b.finish(Some(m))).partition(|s| open_edges(s).is_empty());
    if !open.is_empty() && open_edges(m).is_empty() {
        // Shells that close only with one another.
        (shells, open) = (vec![m.clone()], vec![]);
    }
    let shells: Vec<(Arc<Mesh>, f64)> = shells.into_iter().map(|s| (s.clone(), signed_volume(&s))).collect();
    let holds = |s: &Arc<Mesh>, p: &Vec3| skin_of_faces(s).is_some_and(|k| skin_winding(&k, p, false).abs() > 0.5);
    let corner = |s: &Arc<Mesh>| s.shape.pos.view().iter().next().copied();
    let size = |x: &&(Arc<Mesh>, f64)| x.1.abs();
    let round = |p: &Vec3| shells.iter().filter(|s| holds(&s.0, p)).min_by(|a, b| size(a).total_cmp(&size(b)));
    let (shell, volume) = match at.and_then(round) {
        Some(s) => s,
        None => {
            let largest = shells.iter().max_by(|a, b| size(a).total_cmp(&size(b)));
            // An open one that is larger is what somebody means, and a bolt in it isn't.
            let across = |s: &Arc<Mesh>| box_of(s.shape.pos.view().iter()).map_or(0.0, |b| length(&sub(&b.max, &b.min)));
            if let Some(o) = open.iter().max_by(|a, b| across(a).total_cmp(&across(b))).filter(|o| largest.is_none_or(|s| across(&s.0) < across(o))) {
                let near = |e: &Vec3| at.map_or(0.0, |p| length(&sub(e, p)));
                let edge = open_edges(o).iter().map(|e| mid(&e.a, &e.b)).min_by(|a, b| near(a).total_cmp(&near(b)));
                return Err(edge.map_or(NoSpace::NoWay, |at| NoSpace::Open { at }));
            }
            let Some(s) = largest else { return Err(NoSpace::NoWay) };
            // A hull of two skins: people are in the inner one.
            let inner = shells.iter().filter(|x| s.1 > 0.0 && x.1 < -0.5 * s.1 && corner(&x.0).is_some_and(|p| holds(&s.0, &p)));
            inner.max_by(|a, b| size(a).total_cmp(&size(b))).unwrap_or(s)
        }
    };
    if *volume > 0.0 {
        return Ok(shell.clone());
    }
    let within_another = corner(shell).is_some_and(|p| shells.iter().any(|x| x.1 > -volume && holds(&x.0, &p)));
    if within_another { Ok(reverse_facing(shell)) } else { Err(NoSpace::InsideOut) }
}

/// One closed shell, looked at from inside.
struct Hull {
    mesh: Arc<Mesh>,
    skin: Skin,
    /// Counterclockwise from outside.
    tris: Vec<Tri>,
    grid: TriGrid,
    volume: f64,
    surface: f64,
    /// How many flat areas it has.
    areas: usize,
    /// It bulges everywhere, so what lies between two places in it is in it.
    bulges: bool,
    size: Bounds,
    /// What `deeper` found, by the inset it was asked for.
    held: RefCell<Vec<(f64, f64)>>,
}

impl Hull {
    fn new(m: &Arc<Mesh>) -> Option<Hull> {
        let tris: Vec<Tri> = mesh_tris(m).map(|[a, b, c]| [c, b, a]).collect();
        let s = Solid::of_mesh(m);
        // Each flat area once, by one of its faces.
        let mut planes: HashMap<u32, (Vec3, f64)> = HashMap::new();
        for f in &s.faces {
            planes.entry(f.of).or_insert_with(|| (f.n, dot(&f.n, &s.at[f.ring[0] as usize])));
        }
        let bulges = planes.values().all(|(n, d)| s.at.iter().all(|p| dot(n, p) <= d + 1e-3));
        Some(Hull {
            skin: skin_of_faces(m)?,
            grid: TriGrid::new(&tris),
            volume: signed_volume(m),
            surface: tris.iter().map(|[a, b, c]| length(&cross(&sub(b, a), &sub(c, a))) / 2.0).sum(),
            areas: planes.len(),
            bulges,
            size: box_of(m.shape.pos.view().iter())?,
            held: RefCell::default(),
            tris,
            mesh: m.clone(),
        })
    }

    fn holds(&self, p: &Vec3) -> bool {
        skin_winding(&self.skin, p, false).abs() > 0.5
    }

    /// How deep in the hull a place is; under 0 outside.
    fn deep(&self, p: &Vec3) -> f64 {
        if self.holds(p) { skin_distance(&self.skin, p, f64::INFINITY) } else { -1.0 }
    }

    /// The place farthest from the hull, and how far that is.
    fn roomiest(&self) -> (Vec3, f64) {
        const SIDE: usize = 8;
        let Bounds { min, max } = self.size;
        let wide = sub(&max, &min);
        let share = |i: usize| (i as f64 + 0.5) / SIDE as f64;
        let grid = (0..SIDE.pow(3)).map(|i| [i % SIDE, i / SIDE % SIDE, i / SIDE / SIDE]).map(|c| std::array::from_fn(|k| min[k] + wide[k] * share(c[k])));
        // Half way from a face to the one across from it, for a part so thin that the grid misses it.
        let across = self.tris.iter().step_by(self.tris.len() / 256 + 1).filter_map(|t| {
            let n = unit_div_or_x(&cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0])));
            let from: Vec3 = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0 + n[k] * 1e-3);
            let (far, _) = crate::geometry::walls::skin_ray_hit(&self.skin, &from, &n, length(&wide))?;
            Some(add_scaled(&from, &n, far / 2.0))
        });
        let (mut at, mut deep) = grid.chain(across).fold((min, -1.0), |best, p| {
            let d = self.deep(&p);
            if d > best.1 { (p, d) } else { best }
        });
        // From there on uphill, in smaller and smaller steps, aslant too: between two walls as near as one another no straight one gets on.
        let mut step = wide.iter().copied().fold(0.0, f64::max) / SIDE as f64;
        let mut left = 200;
        while step > 0.005 && left > 0 {
            left -= 1;
            let next = (0..27_i32).map(|i| [i % 3, i / 3 % 3, i / 9]).map(|c| std::array::from_fn(|k| at[k] + step * f64::from(c[k] - 1))).map(|p| (p, self.deep(&p))).fold((at, deep), |a, b| if b.1 > a.1 { b } else { a });
            if next.1 > deep + 1e-6 {
                (at, deep) = next;
            } else {
                step /= 2.0;
            }
        }
        (at, deep)
    }

    /// Whether a space keeps enough of what lies the inset in from the hull.
    fn enough(&self, form: &Arc<Mesh>, inset: f64) -> bool {
        signed_volume(form) >= self.least(inset)
    }

    /// The least a space may hold.
    fn least(&self, inset: f64) -> f64 {
        LEAST_KEPT * self.deeper(inset)
    }

    /// What lies the inset in from the hull, measured along lines across the part's thinnest way: the volume less the inset times the surface comes to nothing in a thin part, whatever there
    /// is in it, and is counted only where it is more.
    fn deeper(&self, inset: f64) -> f64 {
        const LINES: usize = 24;
        const PLACES: usize = 6;
        let mut held = self.held.borrow_mut();
        if let Some(x) = held.iter().find(|x| x.0 == inset) {
            return x.1;
        }
        let Bounds { min, max } = self.size;
        let wide = sub(&max, &min);
        let k = (0..3).min_by(|a, b| wide[*a].total_cmp(&wide[*b])).unwrap_or(0);
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        let part = wide[i] * wide[j] / (LINES * LINES) as f64;
        let mut deeper = 0.0;
        for n in 0..LINES * LINES {
            let mut a = min;
            // Off the round numbers, where a part's own edges are.
            a[i] += wide[i] * ((n % LINES) as f64 + 0.4983) / LINES as f64;
            a[j] += wide[j] * ((n / LINES) as f64 + 0.5021) / LINES as f64;
            a[k] -= 1.0;
            let mut b = a;
            b[k] = max[k] + 1.0;
            let mut met: Vec<f64> = vec![];
            skin_segment_hits(&self.skin, &a, &b, false, |w, _| met.push(w));
            met.sort_by(f64::total_cmp);
            for w in met.chunks_exact(2) {
                let one = (w[1] - w[0]) / PLACES as f64;
                let free = (0..PLACES).map(|q| lerp(&a, &b, w[0] + one * (q as f64 + 0.5))).filter(|p| !skin_within(&self.skin, p, inset)).count();
                deeper += free as f64 * one * (wide[k] + 2.0) * part;
            }
        }
        // A little less than was measured, for the lines there are not.
        let deeper = f64::max(0.95 * deeper, self.volume - inset * self.surface);
        held.push((inset, deeper));
        deeper
    }

    /// Whether a space is as far from the hull as it has to be, asked at its corners and the middles of its triangles.
    fn clear(&self, form: &Arc<Mesh>, inset: f64) -> bool {
        inset < NEAREST_FT || places_on(form).all(|p| !skin_within(&self.skin, &p, inset * NEARER))
    }

    fn farthest(&self, form: &Arc<Mesh>) -> f64 {
        places_on(form).map(|p| skin_distance(&self.skin, &p, f64::INFINITY)).fold(0.0, f64::max)
    }

    /// Whether a triangle goes through one of the hull's.
    fn crosses(&self, t: &Tri) -> bool {
        box_of(t).is_some_and(|b| self.grid.near(&b.min, &b.max).into_iter().map(|j| &self.tris[j as usize]).any(|o| goes_through(t, o).is_some() || goes_through(o, t).is_some()))
    }
}

/// The corners of a mesh and the middles of its triangles.
fn places_on(m: &Arc<Mesh>) -> impl Iterator<Item = Vec3> + '_ {
    m.shape.pos.view().iter().copied().chain(mesh_tris(m).map(|t| std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0)))
}

// ------------------------------------------------------------------ its own faces, moved in

/// The least move x with n·x = r for each side (n, r) that meets in a corner: exact where three meet, the nearest to it where more do.
pub(super) fn corner_move(sides: &[(Vec3, f64)]) -> Vec3 {
    // (Σ n nᵀ + a tiny share of one) x = Σ r n: the tiny share picks the least move where fewer than three sides meet.
    let mut a = [[1e-9, 0.0, 0.0], [0.0, 1e-9, 0.0], [0.0, 0.0, 1e-9]];
    let mut b = [0.0; 3];
    for (n, r) in sides {
        for i in 0..3 {
            (0..3).for_each(|j| a[i][j] += n[i] * n[j]);
            b[i] += n[i] * r;
        }
    }
    let of = cross(&a[1], &a[2]);
    let det = dot(&a[0], &of);
    if det == 0.0 {
        return [0.0; 3];
    }
    // By Cramer's rule, the rows being the columns too.
    let x = [dot(&b, &of) / det, dot(&b, &cross(&a[2], &a[0])) / det, dot(&b, &cross(&a[0], &a[1])) / det];
    // The point of a needle would go by any length.
    let (far, most) = (length(&x), 8.0 * sides.iter().map(|s| s.1.abs()).fold(0.0, f64::max));
    if far > most { scale(&x, most / far) } else { x }
}

/// A closed solid with every flat side moved in by what `by` says of it, each corner to where its sides meet then. A side too narrow to be left, as a bevel's, closes up. None when
/// no sound solid comes of it: one that runs through itself or through what it was made of, or that lies outside of it.
pub(super) fn moved_in(m: &Arc<Mesh>, by: &dyn Fn(&Flat) -> f64) -> Result<Option<Arc<Mesh>>, SohError> {
    let Ok(s) = Solid::of_mesh(m).tidy() else { return Ok(None) };
    let Some(moved) = sides_moved(&s, by) else { return Ok(None) };
    // Asked for before `done`, which turns a solid inside out the right way.
    if moved.volume() <= 0.0 {
        return Ok(None);
    }
    let mut b = Build::default();
    for f in &moved.faces {
        let q: Vec<Vec3> = f.ring.iter().map(|i| moved.at[*i as usize]).collect();
        match &q[..] {
            [p, q, r, s] => b.add_bent(&[*p, *q, *r, *s]),
            q => b.add(q),
        }
    }
    let Ok(out) = b.done().mesh("the walkable space") else { return Ok(None) };
    Ok(lies_within(&out, m).then_some(out))
}

fn sides_moved(s: &Solid, by: &dyn Fn(&Flat) -> f64) -> Option<Solid> {
    let mut at = s.at.clone();
    let mut faces = s.faces.clone();
    // Where each side has to go: n·x = d.
    let mut goal: HashMap<u32, (Vec3, f64)> = HashMap::new();
    for f in &faces {
        goal.entry(f.of).or_insert_with(|| (f.n, dot(&f.n, &at[f.ring[0] as usize]) - by(f)));
    }
    for _ in 0..12 {
        let mut meet: Vec<Vec<u32>> = vec![vec![]; at.len()];
        for f in &faces {
            for i in &f.ring {
                let l = &mut meet[*i as usize];
                // Two areas of one plane that is moved alike are one side.
                if !l.iter().any(|o| dot(&goal[o].0, &f.n) > 1.0 - 1e-9 && (goal[o].1 - goal[&f.of].1).abs() < 1e-6) {
                    l.push(f.of);
                }
            }
        }
        let to: Vec<Vec3> = at
            .iter()
            .zip(&meet)
            .map(|(p, l)| {
                let sides: Vec<(Vec3, f64)> = l.iter().map(|o| (goal[o].0, goal[o].1 - dot(&goal[o].0, p))).collect();
                let x = corner_move(&sides);
                // Where more than three meet, none may be nearer than it was to be.
                let short = if sides.len() > 3 { sides.iter().map(|(n, r)| (r, dot(n, &x))).filter(|(r, d)| **r < 0.0 && *d < 0.0).map(|(r, d)| r / d).fold(1.0, f64::max) } else { 1.0 };
                add_scaled(p, &x, short.min(1.5))
            })
            .collect();
        // Edges between two sides that would be turned round: their ends become one corner.
        let mut of: HashMap<(u32, u32), u32> = HashMap::new();
        for f in &faces {
            for (i, a) in f.ring.iter().enumerate() {
                of.insert((*a, f.ring[(i + 1) % f.ring.len()]), f.of);
            }
        }
        let mut one: Vec<u32> = (0..at.len() as u32).collect();
        let mut any = false;
        for f in &faces {
            for (i, a) in f.ring.iter().enumerate() {
                let b = f.ring[(i + 1) % f.ring.len()];
                if of.get(&(b, *a)) == Some(&f.of) || a > &b || one[*a as usize] != *a || one[b as usize] != b {
                    continue;
                }
                if dot(&sub(&to[b as usize], &to[*a as usize]), &sub(&at[b as usize], &at[*a as usize])) <= 0.0 {
                    one[b as usize] = *a;
                    at[*a as usize] = mid(&at[*a as usize], &at[b as usize]);
                    any = true;
                }
            }
        }
        if !any {
            let sound = |f: &Flat| {
                let n = newell(&f.ring.iter().map(|i| to[*i as usize]).collect::<Vec<_>>());
                dot(&n, &f.n) >= 0.5 * length(&n)
            };
            let mut out = s.clone();
            if !faces.iter().all(sound) {
                return None;
            }
            (out.at, out.faces) = (to, faces);
            return Some(out);
        }
        // A corner taken in by one that another took in goes along.
        let root = |i: u32| { let j = one[i as usize]; one[j as usize] };
        faces.retain_mut(|f| {
            f.ring.iter_mut().for_each(|i| *i = root(*i));
            f.ring.dedup();
            while f.ring.len() > 1 && f.ring.first() == f.ring.last() {
                f.ring.pop();
            }
            f.ring.len() >= 3
        });
    }
    None
}

/// Whether a shape is closed, runs neither through itself nor through a hull, and lies in that hull.
pub(super) fn lies_within(m: &Arc<Mesh>, hull: &Arc<Mesh>) -> bool {
    Around::new(hull).holds(m)
}

/// A hull looked at once for all the shapes that are asked for in it.
pub(super) struct Around {
    round: Vec<Tri>,
    other: TriGrid,
    skin: Option<Skin>,
}

impl Around {
    pub fn new(hull: &Arc<Mesh>) -> Around {
        let round: Vec<Tri> = mesh_tris(hull).collect();
        Around { other: TriGrid::new(&round), skin: skin_of_faces(hull), round }
    }

    /// `lies_within`, of this hull.
    pub fn holds(&self, m: &Arc<Mesh>) -> bool {
        in_hull(m, self)
    }
}

fn in_hull(m: &Arc<Mesh>, Around { round, other, skin }: &Around) -> bool {
    /// More pairs than this are nobody's walked space.
    const MOST_PAIRS: usize = 4_000_000;
    if m.faces() == 0 || !open_edges(m).is_empty() {
        return false;
    }
    let tris: Vec<Tri> = mesh_tris(m).collect();
    let own = TriGrid::new(&tris);
    let mut pairs = 0;
    for (i, t) in tris.iter().enumerate() {
        let Some(b) = box_of(t) else { continue };
        let near = own.near(&b.min, &b.max).into_iter().filter(|j| *j as usize > i).map(|j| &tris[j as usize]);
        for o in near.chain(other.near(&b.min, &b.max).into_iter().map(|j| &round[j as usize])) {
            pairs += 1;
            if pairs > MOST_PAIRS || goes_through(t, o).is_some() || goes_through(o, t).is_some() {
                return false;
            }
        }
    }
    let Some(skin) = skin else { return false };
    // Of each of its shells the corner farthest from the hull tells for all of it, as none of it crosses.
    Solid::of_mesh(m).separate().iter().all(|s| {
        let far = s.corners().map(|p| (p, skin_distance(skin, p, f64::INFINITY))).fold(None, |a: Option<(&Vec3, f64)>, b| if a.is_none_or(|a| b.1 > a.1) { Some(b) } else { a });
        far.is_some_and(|(p, d)| d < 1e-6 || skin_winding(skin, p, true).abs() > 0.5)
    })
}

// ------------------------------------------------------------------ rings along it

/// Where a ring may be: how far its corners are from the middle of the section, and the ring.
struct Station {
    along: f64,
    out: [f64; POINTS],
    ring: [Vec3; POINTS],
}

/// The sections along a line at which there is room for a ring: how far along, the middle, and how far from it the ring's corners may be.
struct Sections {
    dirs: [Vec3; POINTS],
    /// Twice the area between two ways next to one another, 1 long each.
    between: [f64; POINTS],
    found: Vec<(f64, Vec3, [f64; POINTS])>,
}

/// Rings along one line, and what of them may be used: asked for only where the best way through them goes.
struct Line<'a> {
    hull: &'a Hull,
    inset: f64,
    stations: Vec<Station>,
    /// The most stretches.
    most: usize,
    /// What the stretch from one station to a later one holds, by both their numbers.
    held: Vec<f64>,
    /// For two stations whether what lies between them is clear of the hull; for one alone, whether its end is. None where it wasn't asked.
    clear: Vec<Option<bool>>,
}

impl Hull {
    /// The directions in which the part's surface is spread out the most and the least, and square to both. Round forms have no flat side that `directions` could go by to a hair, and on
    /// a long one a hair is much.
    fn spread(&self) -> [Vec3; 3] {
        let size = |[a, b, c]: &Tri| length(&cross(&sub(b, a), &sub(c, a))) / 2.0;
        let mut mid = [0.0; 3];
        for t in &self.tris {
            t.iter().for_each(|p| mid = add_scaled(&mid, p, size(t) / (3.0 * self.surface)));
        }
        let mut m = [[0.0; 3]; 3];
        for t in &self.tris {
            let [a, b, c] = t.map(|p| sub(&p, &mid));
            let all = add(&a, &add(&b, &c));
            for i in 0..3 {
                (0..3).for_each(|j| m[i][j] += size(t) / 12.0 * (a[i] * a[j] + b[i] * b[j] + c[i] * c[j] + all[i] * all[j]));
            }
        }
        let [long, across, _] = eigen_sym(&m).1;
        [long, across, cross(&long, &across)]
    }

    /// The largest space of rings along one of the part's own directions, else along the room's.
    fn rings(&self, inset: f64) -> Result<Option<Arc<Mesh>>, SohError> {
        let own = directions(&self.mesh);
        let plain = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let (least, good) = (self.least(inset), GOOD * self.deeper(inset));
        // Along the part's longest way first: in a long part nothing else comes near it.
        let ways: Vec<[Vec3; 3]> = [own, self.spread(), plain]
            .iter()
            .flat_map(|axes| {
                let long = |a: &Vec3| self.tris.iter().flatten().map(|p| dot(p, a)).fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], x| [lo.min(x), hi.max(x)]);
                let mut l: Vec<(f64, [Vec3; 3])> = (0..3).map(|k| { let [lo, hi] = long(&axes[k]); (hi - lo, [axes[k], axes[(k + 1) % 3], axes[(k + 2) % 3]]) }).collect();
                l.sort_by(|a, b| b.0.total_cmp(&a.0));
                l.into_iter().map(|x| x.1)
            })
            .collect();
        let mut best: Option<(f64, Vec<[Vec3; POINTS]>)> = None;
        let holds = |b: &Option<(f64, Vec<[Vec3; POINTS]>)>, x: f64| b.as_ref().is_some_and(|b| b.0 >= x);
        let mut all: Vec<Option<Sections>> = vec![];
        for (i, axes) in ways.iter().enumerate() {
            if holds(&best, good) || i == 6 && holds(&best, least) {
                break;
            }
            all.push(self.sections(axes, inset));
            if let Some(x) = all[i].as_ref().and_then(|s| self.line(s, inset, STRETCHES, false).best()).filter(|x| !holds(&best, x.0)) {
                best = Some(x);
            }
        }
        for (most, alone) in FINER {
            if holds(&best, least) {
                break;
            }
            // What each could hold at the most is known before the hull is asked, and only the two best are.
            let mut lines: Vec<(f64, Line<'_>)> = all.iter().flatten().map(|s| self.line(s, inset, most, alone)).filter_map(|l| Some((l.longest()?.0, l))).filter(|x| x.0 >= least).collect();
            lines.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (_, l) in lines.iter_mut().take(2) {
                if let Some(x) = l.best().filter(|x| !holds(&best, x.0)) {
                    best = Some(x);
                }
            }
        }
        let Some((_, rings)) = best else { return Ok(None) };
        let mut b = Build::default();
        if let [first, .., last] = &rings[..] {
            b.add_outline(&first.iter().rev().copied().collect::<Vec<_>>())?;
            b.add_outline(last)?;
        }
        for w in rings.windows(2) {
            for k in 0..POINTS {
                let n = (k + 1) % POINTS;
                b.add_bent(&[w[0][k], w[0][n], w[1][n], w[1][k]]);
            }
        }
        let out = b.done().mesh("the walkable space")?;
        Ok(lies_within(&out, &self.mesh).then_some(out))
    }

    /// The sections along the first of three directions square to each other. None where fewer than two places on the line are inside.
    fn sections(&self, axes: &[Vec3; 3], inset: f64) -> Option<Sections> {
        let ends = axes.map(|a| self.tris.iter().flatten().map(|p| dot(p, &a)).fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], x| [lo.min(x), hi.max(x)]));
        let [from, to] = [ends[0][0] + 1.02 * inset, ends[0][1] - 1.02 * inset];
        let wide = [ends[1][1] - ends[1][0], ends[2][1] - ends[2][0]];
        // As a round ring stretched to the part's own box.
        let ways: [Vec2; POINTS] = std::array::from_fn(|k| {
            let a = 2.0 * PI * (k as f64 + 0.5) / POINTS as f64;
            let (x, y) = (cos(a) * wide[0], sin(a) * wide[1]);
            let l = crate::js::jsmath::hypot2(x, y).max(1e-9);
            [x / l, y / l]
        });
        let dirs = ways.map(|[x, y]| add(&scale(&axes[1], x), &scale(&axes[2], y)));
        let between = std::array::from_fn(|k| { let (a, b) = (ways[k], ways[(k + 1) % POINTS]); a[0] * b[1] - a[1] * b[0] });
        let mut found: Vec<(f64, Vec3, [f64; POINTS])> = vec![];
        for i in 0..STATIONS {
            // Closer together toward the ends.
            let along = from + (to - from) * (0.5 - 0.5 * cos(PI * i as f64 / (STATIONS - 1) as f64));
            let Some(mut c) = self.middle(axes, along) else { continue };
            let mut deep = self.deep(&c);
            // By a notch, or beside a hole, the middle of a section is no place to look round from.
            if deep < 0.1 * wide[0].min(wide[1]) {
                (c, deep) = self.roomier(&c, deep, axes, wide[0].max(wide[1]) / 6.0);
            }
            if deep < inset {
                continue;
            }
            let out = dirs.map(|d| self.reach(&c, &d, deep, inset));
            if out.iter().all(|r| *r > 0.05) {
                found.push((along, c, out));
            }
        }
        (found.len() >= 2).then_some(Sections { dirs, between, found })
    }

    /// Rings in these sections. `alone`: each as large as it can be; else all of one outline, larger and smaller, so that the sides between two are flat.
    fn line(&self, s: &Sections, inset: f64, most: usize, alone: bool) -> Line<'_> {
        // For each way the middle one of its shares.
        let shape: [f64; POINTS] = std::array::from_fn(|k| {
            let mut l: Vec<f64> = s.found.iter().map(|x| x.2[k] / (x.2.iter().sum::<f64>() / POINTS as f64)).collect();
            l.sort_by(f64::total_cmp);
            l[l.len() / 2]
        });
        let sizes = if most > STRETCHES || alone { &SMALLER[..] } else { &SMALLER[..1] };
        let stations: Vec<Station> = s
            .found
            .iter()
            .flat_map(|(along, c, r)| {
                let size = (0..POINTS).map(|k| r[k] / shape[k]).fold(f64::INFINITY, f64::min);
                let out = if alone { *r } else { shape.map(|x| size * x) };
                sizes.iter().map(move |by| out.map(|x| by * x)).map(move |out| Station { along: *along, out, ring: std::array::from_fn(|k| add_scaled(c, &s.dirs[k], out[k])) })
            })
            .collect();
        // Between two rings the outline goes over from one to the other.
        let twice = |a: &[f64; POINTS], b: &[f64; POINTS]| (0..POINTS).map(|k| s.between[k] * a[k] * b[(k + 1) % POINTS]).sum::<f64>();
        let own: Vec<f64> = stations.iter().map(|x| twice(&x.out, &x.out)).collect();
        let n = stations.len();
        let (mut held, mut clear) = (vec![0.0; n * n], vec![None; n * n]);
        for i in 0..n {
            for j in i + 1..n {
                let (a, b) = (&stations[i], &stations[j]);
                held[i * n + j] = (b.along - a.along) * (own[i] + own[j] + (twice(&a.out, &b.out) + twice(&b.out, &a.out)) / 2.0) / 6.0;
                if a.along >= b.along {
                    // Two sizes of one ring have nothing between them.
                    clear[i * n + j] = Some(false);
                }
            }
        }
        Line { hull: self, inset, stations, most, held, clear }
    }

    /// From a place on to where there is more room, square to the first direction, in steps that get smaller.
    fn roomier(&self, from: &Vec3, deep: f64, axes: &[Vec3; 3], mut step: f64) -> (Vec3, f64) {
        let (mut at, mut deep) = (*from, deep);
        let least = step / 40.0;
        for _ in 0..60 {
            if step < least {
                break;
            }
            let round = (0..8).map(|k| PI * f64::from(k) / 4.0).map(|a| add(&at, &add(&scale(&axes[1], step * cos(a)), &scale(&axes[2], step * sin(a)))));
            let next = round.map(|p| (p, self.deep(&p))).fold((at, deep), |a, b| if b.1 > a.1 { b } else { a });
            if next.1 > deep + 1e-6 {
                (at, deep) = next;
            } else {
                step /= 2.0;
            }
        }
        (at, deep)
    }

    /// The middle of the section square to the first direction.
    fn middle(&self, axes: &[Vec3; 3], along: f64) -> Option<Vec3> {
        let mut area = 0.0;
        let mut sum = [0.0; 2];
        let mut from: Option<Vec2> = None;
        for t in &self.tris {
            let off = t.map(|p| dot(&p, &axes[0]) - along);
            let mut q: Vec<Vec2> = Vec::with_capacity(2);
            for k in 0..3 {
                let (a, b) = (off[k], off[(k + 1) % 3]);
                if (a > 0.0) != (b > 0.0) {
                    let p = lerp(&t[k], &t[(k + 1) % 3], a / (a - b));
                    q.push([dot(&p, &axes[1]), dot(&p, &axes[2])]);
                }
            }
            let [mut a, mut b] = q[..] else { continue };
            // With the inside on the left.
            let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
            if (b[0] - a[0]) * dot(&n, &axes[2]) - (b[1] - a[1]) * dot(&n, &axes[1]) > 0.0 {
                (a, b) = (b, a);
            }
            let o = *from.get_or_insert(a);
            let z = (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
            area += z;
            (0..2).for_each(|k| sum[k] += z * (o[k] + a[k] + b[k]) / 3.0);
        }
        if area < 1e-6 {
            return None;
        }
        Some(add(&scale(&axes[0], along), &add(&scale(&axes[1], sum[0] / area), &scale(&axes[2], sum[1] / area))))
    }

    /// How far one gets from a place along a way before the hull is `inset` near. No step is longer than what is free all round.
    fn reach(&self, from: &Vec3, way: &Vec3, deep: f64, inset: f64) -> f64 {
        let (mut r, mut free) = (0.0, deep - inset);
        for _ in 0..60 {
            if free < 0.01 {
                break;
            }
            r += free;
            free = skin_distance(&self.skin, &add_scaled(from, way, r), f64::INFINITY) - inset;
        }
        r
    }
}

impl Line<'_> {
    /// What the most of the line's rings hold in a few stretches, and those rings, each stretch and both ends clear of the hull.
    fn best(&mut self) -> Option<(f64, Vec<[Vec3; POINTS]>)> {
        /// No hull that can be filled takes nearly as many tries.
        const TRIES: usize = 400;
        for _ in 0..TRIES {
            let (volume, way) = self.longest()?;
            let ends = [(way[0], way[0]), (way[way.len() - 1], way[way.len() - 1])];
            let stretches = way.windows(2).map(|w| (w[0], w[1]));
            // Each new answer takes one more away, or ends it.
            let n = self.stations.len();
            let new: Vec<(usize, usize)> = ends.into_iter().chain(stretches).filter(|x| self.clear[x.0 * n + x.1].is_none()).collect();
            if new.is_empty() {
                return Some((volume, way.iter().map(|i| self.stations[*i].ring).collect()));
            }
            for x in new {
                let free = self.hull.bulges || if x.0 == x.1 { self.end_clear(x.0) } else { self.stretch_clear(x.0, x.1) };
                self.clear[x.0 * n + x.1] = Some(free);
            }
        }
        None
    }

    /// The way through the stations that holds the most, by what is known of them.
    fn longest(&self) -> Option<(f64, Vec<usize>)> {
        let n = self.stations.len();
        let may = |i: usize, j: usize| self.clear[i * n + j] != Some(false);
        // best[m][j]: the most held by m stretches up to station j, and the station before it.
        let mut best = vec![vec![(f64::NEG_INFINITY, 0usize); n]; self.most + 1];
        (0..n).filter(|i| may(*i, *i)).for_each(|i| best[0][i].0 = 0.0);
        for m in 1..=self.most {
            for j in 0..n {
                for i in 0..j {
                    let v = best[m - 1][i].0 + self.held[i * n + j];
                    if v > best[m][j].0 && may(i, j) {
                        best[m][j] = (v, i);
                    }
                }
            }
        }
        // Another ring has to be worth it, and more so where there are many.
        let worth = if self.most > STRETCHES { 1.01 } else { 1.0001 };
        let mut top = (0.0, 0, 0);
        for m in 1..=self.most {
            for j in (0..n).filter(|j| may(*j, *j)) {
                if best[m][j].0 > top.0 * if m > top.1 { worth } else { 1.0 } {
                    top = (best[m][j].0, m, j);
                }
            }
        }
        let (volume, mut m, mut j) = top;
        if m == 0 {
            return None;
        }
        let mut way = vec![j];
        while m > 0 {
            j = best[m][j].1;
            way.push(j);
            m -= 1;
        }
        way.reverse();
        Some((volume, way))
    }

    fn free(&self, p: &Vec3) -> bool {
        !skin_within(&self.hull.skin, p, self.inset * NEARER)
    }

    fn stretch_clear(&self, i: usize, j: usize) -> bool {
        const STEPS: usize = 8;
        let (a, b) = (&self.stations[i].ring, &self.stations[j].ring);
        (0..POINTS).all(|k| {
            let n = (k + 1) % POINTS;
            let place = |u: usize, v: usize| {
                let [u, v] = [u, v].map(|x| x as f64 / STEPS as f64);
                lerp(&lerp(&a[k], &b[k], u), &lerp(&a[n], &b[n], u), v)
            };
            (0..=STEPS).all(|u| (0..STEPS).all(|v| self.free(&place(u, v)))) && ![[a[k], a[n], b[n]], [a[k], b[n], b[k]]].iter().any(|t| self.hull.crosses(t))
        })
    }

    fn end_clear(&self, i: usize) -> bool {
        let ring = &self.stations[i].ring;
        let c: Vec3 = std::array::from_fn(|k| ring.iter().map(|p| p[k]).sum::<f64>() / POINTS as f64);
        (0..POINTS).all(|k| {
            let n = (k + 1) % POINTS;
            [0.25, 0.5, 0.75].iter().all(|u| self.free(&lerp(&c, &ring[k], *u))) && self.free(&mid(&ring[k], &ring[n])) && !self.hull.crosses(&[c, ring[k], ring[n]])
        })
    }
}

// ------------------------------------------------------------------ gravity between leaning sides

/// Whether people under a down stand on a side: one no steeper than a fit's floors. `n` is out of the space.
pub(super) fn is_floor(n: &Vec3, down: &Vec3) -> bool {
    dot(n, down) >= cos(FIT_DEFAULTS.max_slope_deg.to_radians())
}

/// A space whose sides nobody is carried up: the game takes whatever face of a walked space is under somebody for their floor, however steep it is
/// (OpenShoresMain@3ec0212 src/lib/data/designs/auscdesign.cpp:2929-2976), so whoever ran at a side that leans outward was lifted along it. Over its floors the space goes straight up,
/// and from out of reach on all of it is there. One without such a side stays as it is.
pub(super) fn held_upright(form: &Arc<Mesh>, down: &Vec3) -> Result<Vec<Arc<Mesh>>, SohError> {
    if let Some(l) = upright(form, down)? {
        return Ok(l);
    }
    Ok(with_floors(form, form, down, 0.0, 1.0)?.into_iter().map(|s| s.faces).collect())
}

/// The same by its own floors' edges, exactly: what is over the floors first, then what is out of reach. None for a space that turns inward somewhere, where an edge's plane would cut
/// off more than what lies over its side.
fn upright(form: &Arc<Mesh>, down: &Vec3) -> Result<Option<Vec<Arc<Mesh>>>, SohError> {
    /// A side leaning less than this carries nobody far before they are stopped at it.
    const LEAN: f64 = 0.05;
    let s = Solid::of_mesh(form);
    let leans = |n: &Vec3| dot(n, down) > LEAN && !is_floor(n, down);
    if !s.faces.iter().any(|f| leans(&f.n)) {
        return Ok(Some(vec![form.clone()]));
    }
    if !s.faces.iter().all(|f| { let d = dot(&f.n, &s.at[f.ring[0] as usize]); s.at.iter().all(|p| dot(&f.n, p) <= d + 1e-3) }) {
        return Ok(None);
    }
    let sides = |f: &Flat| (0..f.ring.len()).map(|i| (f.ring[i], f.ring[(i + 1) % f.ring.len()])).collect::<Vec<_>>();
    let steep: HashMap<(u32, u32), Vec3> = s.faces.iter().filter(|f| leans(&f.n)).flat_map(|f| sides(f).into_iter().map(|e| (e, f.n))).collect();
    let up = scale(down, -1.0);
    let (mut low, mut high) = (s.clone(), f64::NEG_INFINITY);
    for f in s.faces.iter().filter(|f| is_floor(&f.n, down)) {
        for (i, j) in sides(f) {
            let (a, b) = (&s.at[i as usize], &s.at[j as usize]);
            high = high.max(dot(&up, a));
            if let Some(out) = steep.get(&(j, i)) {
                let n = unit_div_or_x(&cross(&sub(b, a), down));
                let n = if dot(&n, out) < 0.0 { scale(&n, -1.0) } else { n };
                low = low.clip(&n, dot(&n, a))?;
            }
        }
    }
    // With hardly a floor it is no place to stand, whatever is done.
    if !high.is_finite() || box_of(low.corners()).is_none_or(|b| (0..3).any(|k| b.max[k] - b.min[k] < PERSON_FT)) {
        return Ok(Some(vec![form.clone()]));
    }
    // As high as a fit's floors go: farther up than anybody jumps.
    let top = high + MIDDLE_FROM_FT;
    if s.at.iter().all(|p| dot(&up, p) < top + MIDDLE_FT) {
        return Ok(Some(vec![low.mesh("the walkable space")?]));
    }
    Ok(Some(vec![low.clip(&up, top)?.mesh("the walkable space")?, s.clip(down, PATCH_OVERLAP_FT - top)?.mesh("the walkable space")?]))
}

/// People on the floors of a closed hull (stand.rs), and the form over them from out of reach on. Both have one gravity, so it makes no difference which the game picks where they
/// overlap. A hull that nobody could stand in gives the form alone.
fn with_floors(faces: &Arc<Mesh>, form: &Arc<Mesh>, down: &Vec3, inset_ft: f64, people: f64) -> Result<Vec<Shell>, SohError> {
    /// With less of its floor than this a hull is tried once more, along its walls and in pieces. Any other keeps the floor it has.
    const FLOOR_ENOUGH: f64 = 0.5;
    let up = scale(down, -1.0);
    let flat = plane_axes(&up);
    // The floors go along x with down at -z.
    let along = |[c, s]: Vec2, in_pieces: bool| -> Result<(Mat4, Arc<Mesh>, Option<Stands>), SohError> {
        let x = add_scaled(&scale(&flat[0], c), &flat[1], s);
        let y = cross(&up, &x);
        let to: Mat4 = [x[0], x[1], x[2], 0.0, y[0], y[1], y[2], 0.0, up[0], up[1], up[2], 0.0, 0.0, 0.0, 0.0, 1.0];
        let back: Mat4 = [x[0], y[0], up[0], 0.0, x[1], y[1], up[1], 0.0, x[2], y[2], up[2], 0.0, 0.0, 0.0, 0.0, 1.0];
        let turned = transform_faces(form, &to)?;
        let stands = stands_in(&transform_faces(faces, &to)?, &turned, inset_ft, people, in_pieces)?;
        Ok((back, turned, stands))
    };
    let long = long_way(faces, &flat);
    let (mut back, mut turned, mut stands) = along(long, false)?;
    if let Some(had) = stands.as_ref().map(|s| s.share).filter(|x| *x < FLOOR_ENOUGH) {
        let again = along(wall_way(faces, &flat, &long), true)?;
        if again.2.as_ref().is_some_and(|s| s.share > had) {
            (back, turned, stands) = again;
        }
    }
    let stands = stands.filter(|s| !s.floors.is_empty());
    let mut over = Solid::of_mesh(&turned);
    if let Some(s) = &stands {
        over = s.over.of(&over)?;
    }
    let mut out: Vec<Shell> = vec![];
    for (i, s) in bodies(&over).iter().enumerate() {
        let key = if i == 0 { "in".to_owned() } else { format!("in {}", i + 1) };
        out.push(Shell { key, faces: transform_faces(&s.mesh("the walkable space")?, &back)? });
    }
    for (i, m) in stands.iter().flat_map(|s| &s.floors).enumerate() {
        out.push(Shell { key: format!("f{}", i + 1), faces: transform_faces(m, &back)? });
    }
    Ok(out)
}
