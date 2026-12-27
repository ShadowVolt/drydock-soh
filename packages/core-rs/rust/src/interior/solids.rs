// SPDX-License-Identifier: MIT
//! Objects that stop people, and walls that block sight: both are barriers, and a barrier always blocks sight.
//! One tied to a door stops nobody and still blocks sight through the open doorway, so openings are cut out of them, never tied.
//!
//! Prior art: engines keep a few simple shapes beside a detailed one (boxes, capsules, convex hulls), and CoACD cuts a shape into
//! convex pieces by how far each is from its hull, in meters. We need four pieces at most, so ours cuts across the longest direction. Pitfall:
//! one block round an arch or a ring table.

use super::contents::owners;
use super::costs::SOLID_FACES;
use super::cuts::whole_kept;
use super::extent::{meets, part_bounds, refuse, walked_space};
use super::filled::FilledSpace;
use super::kept::{Print, PrintKept};
use super::links::rooms_of;
use super::openings::{cut_openings, openings_of, Opening};
use super::platforms::platforms_in;
use super::runs::run_surfaces;
use super::shape::pieces_of;
use super::solid::Solid;
use super::surfaces::{cut_to_hull, piece_surfaces, HullRound, Surfaces};
use super::work::Work;
use crate::build::hull::kernel::plane_axes;
use crate::build::path_frames::col;
use crate::build::room_owned::{KeptOwned, WantedPart};
use crate::build::shapes::{box_, faces_from_polygons};
use crate::companion::rooms::link_frame;
use crate::companion::{Companion, LinkEnd, OwnedJob, OwnedPart, RoomLinkKind, RoomRecord, RoomSurfaces, Space, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{BARRIER, HULL, ROOM_VOID};
use crate::format::parts::{Part, PartBody, PartId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::rasterise::mesh_tris;
use crate::geometry::rays::{face_normal, find_nearest_face};
use crate::geometry::voids::open_edges;
use crate::geometry::walls::{skin_of_faces, skin_winding};
use crate::js::map::JsMap;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::change::{merge_changes, ChangeEvent};
use crate::model::commands::delete_part;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::hull_motion::HullMotion;
use crate::model::mat4::{apply_point, invert_affine, translation, Mat4};
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{add_scaled, box_of, cross, cross2, distance, dot, length, mid, sub, unit_across, unit_div_or_x, Bounds, Vec2, Vec3};
use std::sync::Arc;

pub const MOST_PIECES: usize = 4;
/// A piece may be this much larger than the object, and a gap wider than this stays open.
pub const OUTWARD_FT: f64 = 0.1 * FEET_PER_METER;
pub const OPEN_GAP_FT: f64 = 0.6 * FEET_PER_METER;
/// How far outside the walked space a sight barrier stands, and how high people jump, by reading.
pub const SIGHT_OUTSIDE_FT: f64 = 0.1;
pub const JUMP_FT: f64 = 7.0;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("setSolid", |a, _| Ok(Arc::new(SetSolid { parts: a.ids(0)?, how: a.typed(1, "setSolid: how")? })));
}

named! {
    pub enum Solidity { Through = "through", Block = "block", Shape = "shape" }
}
by_name!(Solidity);

/// How objects meet people: walked through, one box in the object's own frame, or its shape in a few flat pieces.
#[derive(Clone)]
pub struct SetSolid {
    pub parts: Vec<PartId>,
    pub how: Solidity,
}

impl Op for SetSolid {
    fn label(&self) -> String {
        "Change what stops people".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let rooms = owners(w.design(), w.companion())?;
        let mut by_room: Vec<(Text, Vec<PartId>)> = vec![];
        for id in &self.parts {
            let Some(p) = w.design().parts.held(*id) else { return refuse(format!("there is no part {id} in this ship")) };
            if object_mesh(p).is_none() {
                return refuse(format!("part {id} has no shape of its own that could stop people"));
            }
            let Some((room, _)) = rooms.get(id) else { return refuse(format!("part {id} is in no room Drydock keeps track of, and what stops people is kept with the object's room")) };
            match by_room.iter_mut().find(|x| x.0 == *room) {
                Some(x) => x.1.push(*id),
                None => by_room.push((room.clone(), vec![*id])),
            }
        }
        for (key, ids) in by_room {
            // What is asked for comes, also where a barrier was deleted by hand.
            let how: Vec<(PartId, Solidity)> = ids.into_iter().map(|id| (id, self.how)).collect();
            keep_solid_with(&mut w, &key, &how, true)?;
        }
        if self.how != Solidity::Through {
            for id in &self.parts {
                if w.design().parts.held(*id).and_then(object_mesh).is_some_and(can_stand_on) {
                    w.note(format!("People can stand on part {id}: its top is within a jump."));
                }
            }
        }
        Ok(w.finish(before))
    }
}

/// Whether an object is low enough that people get on top of it.
fn can_stand_on(m: &Arc<Mesh>) -> bool {
    box_of(m.shape.pos.view().iter()).is_some_and(|b| b.max[2] - b.min[2] <= JUMP_FT)
}

fn object_mesh(p: &Arc<Part>) -> Option<&Arc<Mesh>> {
    match &p.body {
        PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => Some(mesh),
        PartBody::State(s) => s.meshes.iter().find(|m| m.mesh.faces() > 0).map(|m| &m.mesh),
        _ => None,
    }
    .filter(|m| m.faces() > 0)
}

// ------------------------------------------------------------------ a shape in a few flat pieces

/// The object's own directions: square to the most of its surface, and along the edge there whose box round the whole object is smallest, the
/// longer edge where two are as small. A flat side's diagonal is an edge of its triangles too, and lies askew. They turn with the object.
pub(super) fn directions(m: &Mesh) -> [Vec3; 3] {
    let mut sums: Vec<(Vec3, f64)> = vec![];
    for t in m.shape.pos.view().tris() {
        let Some((n, area)) = facing(&t.map(|p| *p)) else { continue };
        match sums.iter_mut().find(|s| dot(&s.0, &n).abs() > ONE_WAY) {
            Some(s) => s.1 += area,
            None => sums.push((n, area)),
        }
    }
    let Some(best) = sums.iter().fold(None, |a: Option<&(Vec3, f64)>, b| if a.is_none_or(|a| b.1 > a.1 * (1.0 + 1e-9)) { Some(b) } else { a }) else {
        return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    };
    let up = best.0;
    // The outline of all of it as seen from there.
    let [u, v] = plane_axes(&up);
    let round = hull_2d(m.shape.pos.view().iter().map(|p| [dot(p, &u), dot(p, &v)]).collect());
    let span = |x: &Vec3| {
        let (a, b) = (dot(x, &u), dot(x, &v));
        let ends = |f: &dyn Fn(&Vec2) -> f64| round.iter().map(f).fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], x| [lo.min(x), hi.max(x)]);
        let ([p, q], [r, s]) = (ends(&|c| c[0] * a + c[1] * b), ends(&|c| c[1] * a - c[0] * b));
        (q - p) * (s - r)
    };
    let mut along: Option<(Vec3, f64, f64)> = None;
    let mut tried: Vec<(Vec3, f64)> = vec![];
    for t in m.shape.pos.view().tris().map(|t| t.map(|p| *p)) {
        if facing(&t).is_none_or(|(n, _)| dot(&n, &up).abs() <= ONE_WAY) {
            continue;
        }
        for i in 0..3 {
            let edge = sub(&t[(i + 1) % 3], &t[i]);
            let long = dot(&edge, &edge);
            if long < 1e-12 {
                continue;
            }
            let x = unit_div_or_x(&edge);
            // The same way as one tried, or square to it, is the same box.
            let known = tried.iter().find(|(y, _)| { let c = dot(&x, y).abs(); c > 1.0 - 1e-9 || c < 1e-6 }).map(|y| y.1);
            let size = known.unwrap_or_else(|| {
                let size = span(&x);
                tried.push((x, size));
                size
            });
            if along.as_ref().is_none_or(|a| size < a.1 * (1.0 - 1e-6) || size < a.1 * (1.0 + 1e-6) && long > a.2 * (1.0 + 1e-9)) {
                along = Some((x, size, long));
            }
        }
    }
    let x = along.map_or_else(|| unit_across(&up), |a| a.0);
    [x, cross(&up, &x), up]
}

/// Two faces look one way, or right back, when their normals are this close.
const ONE_WAY: f64 = 0.9999;

/// A triangle's normal and twice its area; None for one without any.
fn facing(t: &[Vec3; 3]) -> Option<(Vec3, f64)> {
    let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
    let area = dot(&n, &n).sqrt();
    (area >= 1e-9).then(|| (n.map(|x| x / area), area))
}

/// The part of a polygon on one side of a plane square to an axis.
pub(super) fn clipped(poly: &[Vec3], k: usize, at: f64, keep_above: bool) -> Vec<Vec3> {
    let over = |p: &Vec3| if keep_above { p[k] - at } else { at - p[k] };
    let mut out = vec![];
    for (i, a) in poly.iter().enumerate() {
        let b = &poly[(i + 1) % poly.len()];
        let (x, y) = (over(a), over(b));
        if x >= 0.0 {
            out.push(*a);
        }
        if (x > 0.0 && y < 0.0) || (x < 0.0 && y > 0.0) {
            let t = x / (x - y);
            out.push(std::array::from_fn(|j| a[j] + (b[j] - a[j]) * t));
        }
    }
    out
}

/// The polygons of a shape within a box.
fn within(polys: &[Vec<Vec3>], b: &Bounds) -> Vec<Vec<Vec3>> {
    let cut = |p: &Vec<Vec3>| {
        let mut p = p.clone();
        for k in 0..3 {
            p = clipped(&clipped(&p, k, b.min[k], true), k, b.max[k], false);
        }
        p
    };
    polys.iter().map(cut).filter(|p| p.len() > 2).collect()
}

fn round_all(polys: &[Vec<Vec3>]) -> Option<Bounds> {
    box_of(polys.iter().flatten())
}

fn size(b: &Bounds) -> f64 {
    (0..3).map(|k| (b.max[k] - b.min[k]).max(0.05)).product()
}

/// The lumps of some polygons: apart where a gap people could pass runs right through, across either of the other directions.
fn lumps(polys: Vec<Vec<Vec3>>, along: usize) -> Vec<Vec<Vec<Vec3>>> {
    for k in (0..3).filter(|k| *k != along) {
        let mut spans: Vec<(f64, f64, usize)> = polys.iter().enumerate().map(|(i, p)| (p.iter().fold(f64::INFINITY, |m, v| m.min(v[k])), p.iter().fold(f64::NEG_INFINITY, |m, v| m.max(v[k])), i)).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut top = f64::NEG_INFINITY;
        for (n, s) in spans.iter().enumerate() {
            if n > 0 && s.0 - top > OPEN_GAP_FT {
                let first: std::collections::HashSet<usize> = spans[..n].iter().map(|s| s.2).collect();
                let (mut a, mut b) = (vec![], vec![]);
                polys.into_iter().enumerate().for_each(|(i, p)| if first.contains(&i) { a.push(p) } else { b.push(p) });
                let mut out = lumps(a, along);
                out.extend(lumps(b, along));
                return out;
            }
            top = top.max(s.1);
        }
    }
    vec![polys]
}

/// Places a shape may be cut at, evenly.
const CUTS: usize = 24;

/// The shape cut across its longest direction, and at gaps, into at most `MOST_PIECES` lumps whose boxes hold the least in all.
fn lumps_of(polys: &[Vec<Vec3>], b: &Bounds) -> Vec<Vec<Vec<Vec3>>> {
    let long = (0..3).fold(0, |a, k| if b.max[k] - b.min[k] > (b.max[a] - b.min[a]) * (1.0 + 1e-9) { k } else { a });
    let at = |i: usize| b.min[long] + (b.max[long] - b.min[long]) * i as f64 / CUTS as f64;
    let slab = |i: usize, j: usize| {
        let mut q = *b;
        (q.min[long], q.max[long]) = (at(i), at(j));
        lumps(within(polys, &q), long)
    };
    // best[p][j]: the least held by the first j steps in p pieces, and where the last slab begins.
    let mut best = vec![vec![(f64::INFINITY, 0usize, 0usize); CUTS + 1]; MOST_PIECES + 1];
    best[0][0].0 = 0.0;
    for j in 1..=CUTS {
        for i in 0..j {
            let l = slab(i, j);
            let holds: f64 = l.iter().filter_map(|x| round_all(x)).map(|b| size(&b)).sum();
            for p in l.len()..=MOST_PIECES {
                let x = best[p - l.len()][i].0 + holds;
                if x < best[p][j].0 {
                    best[p][j] = (x, i, l.len());
                }
            }
        }
    }
    // Another piece has to be worth it: a twentieth less held.
    let mut p = 0;
    for q in 1..=MOST_PIECES {
        if best[q][CUTS].0 < best[p][CUTS].0 * 0.95 || best[p][CUTS].0.is_infinite() && best[q][CUTS].0.is_finite() {
            p = q;
        }
    }
    if best[p][CUTS].0.is_infinite() {
        return vec![polys.to_vec()];
    }
    let (mut out, mut j) = (vec![], CUTS);
    while j > 0 {
        let (_, i, n) = best[p][j];
        out.extend(slab(i, j));
        (p, j) = (p - n, i);
    }
    out.retain(|l| !l.is_empty());
    out.reverse();
    out
}

/// The outline round some points, counterclockwise (Andrew's monotone chain).
pub(super) fn hull_2d(mut p: Vec<Vec2>) -> Vec<Vec2> {
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
    let turn = |o: &Vec2, a: &Vec2, b: &Vec2| cross2(&[a[0] - o[0], a[1] - o[1]], &[b[0] - o[0], b[1] - o[1]]);
    let half = |it: &mut dyn Iterator<Item = &Vec2>| {
        let mut h: Vec<Vec2> = vec![];
        for q in it {
            while h.len() > 1 && turn(&h[h.len() - 2], &h[h.len() - 1], q) <= 1e-9 {
                h.pop();
            }
            h.push(*q);
        }
        h.pop();
        h
    };
    let mut out = half(&mut p.iter());
    out.extend(half(&mut p.iter().rev()));
    out
}

/// An outline with fewer sides that holds the first: the side whose neighbors meet nearest beyond it goes, again and again, while it has
/// too many or the new corner stays near.
fn fewer_sides(mut h: Vec<Vec2>, most: usize) -> Vec<Vec2> {
    while h.len() > 3 {
        let n = h.len();
        let mut best: Option<(f64, usize, Vec2)> = None;
        for i in 0..n {
            let [a, b, c, d] = [h[(i + n - 1) % n], h[i], h[(i + 1) % n], h[(i + 2) % n]];
            let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - d[0], c[1] - d[1]]);
            let k = cross2(&u, &v);
            if k.abs() < 1e-9 {
                continue;
            }
            let t = cross2(&[c[0] - b[0], c[1] - b[1]], &v) / k;
            let at = [b[0] + u[0] * t, b[1] + u[1] * t];
            let side = [c[0] - b[0], c[1] - b[1]];
            let out = -cross2(&side, &[at[0] - b[0], at[1] - b[1]]) / (side[0] * side[0] + side[1] * side[1]).sqrt().max(1e-9);
            if t > 0.0 && out >= 0.0 && best.is_none_or(|b| out < b.0) {
                best = Some((out, i, at));
            }
        }
        let Some((out, i, at)) = best.filter(|b| h.len() > most || b.0 <= OUTWARD_FT / 4.0) else { break };
        let _ = out;
        h[i] = at;
        h.remove((i + 1) % n);
    }
    h
}

/// A convex outline drawn out along direction `k`, its corners given in the two directions after `k`. Its ends are cut into faces of
/// four corners, not three as build's `extrude` cuts them, since every face of a barrier costs.
fn prism(h: &[Vec2], k: usize, from: f64, to: f64) -> Result<Arc<Mesh>, SohError> {
    let at = |i: usize, z: f64| {
        let (mut p, q) = ([z; 3], h[i % h.len()]);
        (p[(k + 1) % 3], p[(k + 2) % 3]) = (q[0], q[1]);
        p
    };
    let mut polys: Vec<Vec<Vec3>> = (0..h.len()).map(|i| vec![at(i, from), at(i + 1, from), at(i + 1, to), at(i, to)]).collect();
    for i in (1..h.len() - 1).step_by(2) {
        let end: Vec<usize> = std::iter::once(0).chain(i..h.len().min(i + 3)).collect();
        polys.push(end.iter().map(|i| at(*i, to)).collect());
        polys.push(end.iter().rev().map(|i| at(*i, from)).collect());
    }
    faces_from_polygons(&polys, Some("solid"))
}

/// The convex closed pieces that stand for an object, `most_faces` in all (costs.rs SOLID_FACES).
pub fn solid_pieces(faces: &Arc<Mesh>, most_faces: f64) -> Result<Vec<Arc<Mesh>>, SohError> {
    let e = directions(faces);
    let own: Mat4 = [e[0][0], e[1][0], e[2][0], 0.0, e[0][1], e[1][1], e[2][1], 0.0, e[0][2], e[1][2], e[2][2], 0.0, 0.0, 0.0, 0.0, 1.0];
    let polys: Vec<Vec<Vec3>> = faces.shape.pos.view().tris().map(|t| t.map(|p| e.map(|a| dot(&a, p))).to_vec()).collect();
    let Some(b) = round_all(&polys) else { return Ok(vec![]) };
    let lumps = lumps_of(&polys, &b);
    // A prism of n sides, n even, has n faces round it and n - 2 at its ends (`prism`).
    let sides = (((most_faces / lumps.len() as f64 + 2.0) / 4.0).floor() * 2.0).max(4.0) as usize;
    let mut out = vec![];
    for l in lumps {
        let Some(mut b) = round_all(&l) else { continue };
        for k in 0..3 {
            if b.max[k] - b.min[k] < 0.05 {
                // A sheet gets a little thickness: the game's silhouettes need some.
                (b.min[k], b.max[k]) = (b.min[k] - 0.025, b.max[k] + 0.025);
            }
        }
        // A prism along the direction in which the least is held.
        let mut best: Option<(f64, usize, Vec<Vec2>)> = None;
        for k in 0..3 {
            let (i, j) = ((k + 1) % 3, (k + 2) % 3);
            let h = hull_2d(l.iter().flatten().map(|p| [p[i], p[j]]).collect());
            let h = if h.len() < 3 { vec![] } else { fewer_sides(h, sides) };
            let area = crate::vec3::area_twice(&h).abs() / 2.0;
            if h.len() <= sides && area > 1e-4 && best.as_ref().is_none_or(|x| area * (b.max[k] - b.min[k]) < x.0 * 0.999) {
                best = Some((area * (b.max[k] - b.min[k]), k, h));
            }
        }
        let made = match best {
            Some((held, k, h)) if held < size(&b) * 0.999 => prism(&h, k, b.min[k], b.max[k])?,
            _ => box_(&b.min, &b.max)?,
        };
        out.push(transform_faces(&made, &own)?);
    }
    Ok(out)
}

// ------------------------------------------------------------------ a room's barriers

/// How an object of a room is kept, by the keys of its barriers: "12.block", or "12.0" and on for its shape's pieces.
pub(super) fn solidity_in(r: &RoomRecord, part: PartId) -> Option<Solidity> {
    let head = format!("{part}.");
    r.parts.iter().filter(|p| p.job == OwnedJob::Solid && p.part.is_some()).find_map(|p| {
        let key = p.key.to_string();
        key.strip_prefix(&head).map(|k| if k == "block" { Solidity::Block } else { Solidity::Shape })
    })
}

static PIECES: PrintKept<Vec<Arc<Mesh>>> = PrintKept::new(512);

fn barriers_for(d: &Arc<Design>, r: &RoomRecord, id: PartId, how: Solidity) -> Result<Vec<WantedPart>, SohError> {
    let Some(m) = d.parts.held(id).and_then(object_mesh) else { return Ok(vec![]) };
    let own = transform_faces(m, &invert_affine(&r.frame)?)?;
    let pieces = match how {
        Solidity::Through => vec![],
        Solidity::Block => {
            let e = directions(&own);
            let to: Mat4 = [e[0][0], e[1][0], e[2][0], 0.0, e[0][1], e[1][1], e[2][1], 0.0, e[0][2], e[1][2], e[2][2], 0.0, 0.0, 0.0, 0.0, 1.0];
            let Some(mut b) = box_of(own.shape.pos.view().iter().map(|p| e.map(|a| dot(&a, p))).collect::<Vec<_>>().iter()) else { return Ok(vec![]) };
            for k in 0..3 {
                if b.max[k] - b.min[k] < 0.05 {
                    (b.min[k], b.max[k]) = (b.min[k] - 0.025, b.max[k] + 0.025);
                }
            }
            vec![transform_faces(&box_(&b.min, &b.max)?, &to)?]
        }
        Solidity::Shape => {
            // Its room may be on the move with it: the same shape in the room's frame, made anew at every step.
            let mut print = Print::new();
            own.shape.pos.view().iter().for_each(|p| print.near(p));
            PIECES.get_or(print.0, || solid_pieces(&own, SOLID_FACES))?
        }
    };
    let key = |i: usize| if how == Solidity::Block { format!("{id}.block") } else { format!("{id}.{i}") };
    Ok(pieces.into_iter().enumerate().map(|(i, m)| barrier(OwnedJob::Solid, key(i), m)).collect())
}

/// A barrier Drydock keeps for a room.
pub(super) fn barrier(job: OwnedJob, key: String, faces: Arc<Mesh>) -> WantedPart {
    WantedPart { job, key, ty: BARRIER, faces: Some(faces), ends: None, facing: None, group: "Barriers".to_owned(), settings: JsMap::new(), surfaces: None }
}

/// What of another hull part lies in the space of a room from a hull part, as one unseen sheet that people stop at: without it they would go through that part. It is made of the
/// part's own faces and not of blocks, which would stop people far from anything they see. The part is taken with its holes, so a way through it stays open. Where it goes on out of the
/// space the sheet is closed along the space's border: the game stops a step by the filled picture of a barrier from three sides, and one with open ends has only an outline in one of
/// them (OpenShoresMain@063e763 src/lib/math/auscsilhouette.cpp:114-148). None where nothing of it lies in the space.
pub(super) fn sheet_in(w: &Work, r: &RoomRecord, space: &FilledSpace, part: PartId) -> Result<Option<WantedPart>, SohError> {
    let Some(m) = w.design().parts.held(part).and_then(object_mesh) else { return Ok(None) };
    let to_room = invert_affine(&r.frame)?;
    let shells: Vec<&Arc<Mesh>> = space.shells.iter().map(|s| &s.faces).collect();
    let whole = whole_kept(w, part)?.map(|m| transform_faces(&m, &to_room)).transpose()?;
    Ok(sheet_of(&transform_faces(m, &to_room)?, whole.as_ref(), &shells)?.map(|faces| barrier(OwnedJob::Solid, format!("{part}.0"), faces)))
}

/// The same of faces in one frame: a part's, those it has without holes, and the space's.
pub(super) fn sheet_of(m: &Arc<Mesh>, whole: Option<&Arc<Mesh>>, shells: &[&Arc<Mesh>]) -> Result<Option<Arc<Mesh>>, SohError> {
    let Some(within) = faces_within(m, shells)? else { return Ok(None) };
    let mut b = MeshBuilder::new(0, 0);
    b.copy_faces(&within, 0..within.faces());
    if let Some(whole) = whole.filter(|m| open_edges(m).is_empty()) {
        for s in shells {
            if let Some(border) = faces_within(s, &[whole])? {
                b.copy_faces(&border, 0..border.faces());
            }
        }
    }
    Ok(Some(b.finish(None)))
}

/// What of a shape's faces lies in some closed shells, its flat areas joined.
fn faces_within(m: &Arc<Mesh>, shells: &[&Arc<Mesh>]) -> Result<Option<Arc<Mesh>>, SohError> {
    let (Some(a), Some(b)) = (box_of(m.shape.pos.view().iter()), box_of(shells.iter().flat_map(|s| s.shape.pos.view().iter()))) else { return Ok(None) };
    if !meets(&a, &b) {
        return Ok(None);
    }
    let joined = Solid::of_mesh(m).mesh("what stops people at a hull part")?;
    let mut near = MeshBuilder::new(0, 0);
    let pos = joined.shape.pos.view();
    let mut of = vec![];
    for f in 0..joined.faces() {
        if box_of(pos.tris_of(joined.tris(f)).flatten()).is_some_and(|x| meets(&x, &b)) {
            of.push(near.copy_face(&joined, f));
        }
    }
    let mut all = JsMap::new();
    all.set("in".to_owned(), of);
    let cut = cut_to_hull(&Surfaces { faces: near.finish(None), of: all }, &HullRound::of(shells.iter().copied()))?;
    Ok((cut.faces.faces() > 0).then_some(cut.faces))
}

/// Whether people come through a hull part in a room on purpose, so that nothing is to stop them at it: a joint of the room, or of a platform in it, opens in the part or leads through its
/// skin, a platform stands in the part, or `sheet`, what would stop them, runs through another walked space. A sheet with a way cut through it isn't made in its place: it would stand
/// before whoever leaves that way to one side. `sheet` is in the room's frame.
pub(super) fn led_through(w: &Work, key: &Text, r: &RoomRecord, part: PartId, sheet: &Arc<Mesh>) -> Result<bool, SohError> {
    /// How far before and behind a joint somebody is asked for, and how high over the ends of one without an outline.
    const BESIDE_FT: f64 = 2.0;
    const OVER_FT: f64 = 3.0;
    /// A sheet of which less than this lies in a space only touches it, in square feet.
    const LEAST_FT2: f64 = 1.0;
    let (d, e) = (w.design(), w.rooms());
    if let Some(whole) = whole_kept(w, part)? {
        let skin = skin_of_faces(&whole);
        let within = |p: &Vec3| skin.as_ref().is_some_and(|s| skin_winding(s, p, false).abs() > 0.5);
        let through = |a: &Vec3, b: &Vec3| within(a) || within(b) || find_nearest_face(&whole, a, &unit_div_or_x(&sub(b, a))).is_some_and(|f| distance(&f.loc, a) <= distance(a, b));
        let platforms = platforms_in(&e, key);
        let here = |k: &Text| k == key || platforms.contains(k);
        for l in e.links.values().filter(|l| !l.planned && l.gap.is_none() && l.kind != RoomLinkKind::Window && rooms_of(l).iter().any(here)) {
            let led = if l.outline.is_empty() {
                let ends: Vec<Vec3> = l.ends.iter().filter_map(|x| match x {
                    LinkEnd::Room { room, at, .. } => Some(apply_point(&e.rooms.get(room)?.frame, &add_scaled(&col(at, 3), &[0.0, 0.0, 1.0], OVER_FT))),
                    LinkEnd::Outside { at } => Some(col(at, 3)),
                }).collect();
                ends.windows(2).any(|x| through(&x[0], &x[1]))
            } else {
                let Some(at) = link_frame(&e, l) else { continue };
                let line = Opening { at, outline: l.outline.clone() }.straight();
                let middle: Vec2 = [0, 1].map(|k| line.iter().map(|p| p[k]).sum::<f64>() / line.len().max(1) as f64);
                // Its corners a little in from the rim, or one that only touches the part would be in it.
                let near = line.iter().map(|p| [0, 1].map(|k| p[k] + 0.1 * (middle[k] - p[k]))).chain([middle]).collect::<Vec<Vec2>>();
                near.iter().any(|p| through(&apply_point(&at, &[p[0], p[1], BESIDE_FT]), &apply_point(&at, &[p[0], p[1], -BESIDE_FT])))
            };
            if led {
                return Ok(true);
            }
        }
        for r in platforms.iter().filter_map(|k| e.rooms.get(k)) {
            let l: Vec<Vec3> = walked_meshes(d, r).flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect();
            if box_of(&l).is_some_and(|b| within(&mid(&b.min, &b.max))) {
                return Ok(true);
            }
        }
    }
    let sheet = transform_faces(sheet, &r.frame)?;
    let Some(b) = box_of(sheet.shape.pos.view().iter()) else { return Ok(false) };
    let own: Vec<PartId> = r.parts.iter().filter_map(|p| p.part).collect();
    for m in d.parts.iter().filter(|p| p.ty == ROOM_VOID && !own.contains(&p.id) && part_bounds(p).is_some_and(|x| meets(&x, &b))).flat_map(|p| p.meshes()) {
        let area = |m: &Arc<Mesh>| mesh_tris(m).map(|t| length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / 2.0).sum::<f64>();
        if faces_within(&sheet, &[m])?.is_some_and(|m| area(&m) > LEAST_FT2) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The faces of a room's walked parts, in the ship.
fn walked_meshes<'a>(d: &'a Design, r: &'a RoomRecord) -> impl Iterator<Item = &'a Arc<Mesh>> {
    r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| d.parts.held(p.part?)).flat_map(|p| p.meshes())
}

/// The barriers of every object of a room, each as `how` says.
fn solids_of(d: &Arc<Design>, r: &RoomRecord, how: &dyn Fn(PartId) -> Option<Solidity>) -> Result<Vec<WantedPart>, SohError> {
    let mut ids: Vec<PartId> = r.parts.iter().filter(|p| p.job == OwnedJob::Solid).filter_map(|p| p.key.to_string().split('.').next()?.parse().ok().map(PartId)).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut out = vec![];
    for id in ids {
        if let Some(how) = how(id) {
            out.extend(barriers_for(d, r, id, how)?);
        }
    }
    Ok(out)
}

/// Has some objects of a room stop people as `how` says, by the shapes they have now, and leaves the room's others as they are.
pub(super) fn keep_solid(w: &mut Work, key: &Text, how: &[(PartId, Solidity)]) -> Result<Vec<KeptOwned>, SohError> {
    keep_solid_with(w, key, how, false)
}

/// The same. `back`: the barriers of these objects that the user deleted come back.
fn keep_solid_with(w: &mut Work, key: &Text, how: &[(PartId, Solidity)], back: bool) -> Result<Vec<KeptOwned>, SohError> {
    let r = w.room(key)?;
    let new = |id: PartId| how.iter().find(|x| x.0 == id).map(|x| x.1);
    let mut wanted = solids_of(w.design(), &r, &|id| if new(id).is_some() { None } else { solidity_in(&r, id) })?;
    for (id, how) in how {
        wanted.extend(barriers_for(w.design(), &r, *id, *how)?);
    }
    let back: Vec<String> = if back { wanted.iter().map(|x| x.key.clone()).collect() } else { vec![] };
    wanted.extend(super::barrier_floor::slab_barriers(w, &r)?);
    w.rebuild_jobs(key, &[OwnedJob::Solid], &wanted, &back)
}

/// Has what stops people at moved objects stand where they are now. `but`: rooms that were made again already. Whether there was any.
pub(super) fn go_along(w: &mut Work, moved: &std::collections::HashSet<PartId>, but: &[Text]) -> Result<bool, SohError> {
    let mut any = false;
    for (k, r) in w.rooms().rooms.iter().filter(|(k, _)| !but.contains(k)) {
        let mut solid: Vec<(PartId, Solidity)> = moved.iter().filter_map(|id| Some((*id, solidity_in(r, *id)?))).collect();
        if solid.is_empty() {
            continue;
        }
        solid.sort_unstable_by_key(|x| x.0);
        let kept = keep_solid(w, k, &solid)?;
        super::make::say_kept(w, r, &kept);
        any = true;
    }
    Ok(any)
}

/// A join of parts into another where some of them stopped people: what stood for those goes with them, and the joined part stops people as it
/// did itself, or by its shape. In a Hull part the faces stop people by themselves. None when none did, or when they went into a room's own
/// walls: a block round a whole room would fill it, so there what stands for them stays, as the user's own.
pub(crate) fn joined<'a>(before: &State, design: &Arc<Design>, told: &ChangeEvent, motions: &[HullMotion], into: PartId, others: &[PartId], record: impl FnOnce(Arc<Companion>) -> Result<Arc<Companion>, SohError>) -> Result<Option<Made<'a>>, SohError> {
    let Some(e) = &before.companion().rooms else { return Ok(None) };
    let held = |id: &PartId| before.design().parts.held(*id).is_some();
    let of = |id: PartId| e.rooms.iter().find_map(|(k, r)| Some((k.clone(), solidity_in(r, id)?)));
    let stands: Vec<PartId> = e.rooms.values().flat_map(|r| others.iter().flat_map(|id| barriers_of(r, *id))).filter(held).collect();
    let owned = |l: &[OwnedPart]| l.iter().any(|p| p.part == Some(into));
    if stands.is_empty() || e.rooms.values().any(|r| owned(&r.parts)) || e.links.values().any(|l| owned(&l.parts)) {
        return Ok(None);
    }
    let was = others.iter().find_map(|id| of(*id));
    let own = of(into);
    let (mut design, mut told) = (design.clone(), told.clone());
    for id in stands {
        let (next, more) = delete_part(&design, id)?;
        (design, told) = (next, merge_changes(&told, &more));
    }
    let mut w = Work::begin(before)?;
    w.after_tool(Made::new(design, told).moving(motions.to_vec()))?;
    if w.design().parts.held(into).is_some_and(|p| p.ty != HULL) {
        let home = owners(w.design(), w.companion())?.get(&into).map(|x| x.0.clone());
        let how = own.as_ref().map_or(Solidity::Shape, |x| x.1);
        if let Some(key) = own.map(|x| x.0).or(home).or(was.map(|x| x.0)) {
            let kept = keep_solid(&mut w, &key, &[(into, how)])?;
            let r = w.room(&key)?;
            super::make::say_kept(&mut w, &r, &kept);
            w.note(format!("All of part {into} stops people now, as what was joined into it did."));
        }
    }
    w.finish_with(before, record).map(Some)
}

/// The barriers kept for an object of a room.
pub(super) fn barriers_of(r: &RoomRecord, part: PartId) -> impl Iterator<Item = PartId> + '_ {
    let head = format!("{part}.");
    r.parts.iter().filter(move |p| p.job == OwnedJob::Solid && !p.users && p.key.to_string().starts_with(&head)).filter_map(|p| p.part)
}

/// How a part meets people now, by the barriers kept for it.
pub fn solidity_of(_d: &Arc<Design>, c: &Arc<Companion>, part: PartId) -> Result<Solidity, SohError> {
    Ok(c.rooms.iter().flat_map(|e| e.rooms.values()).find_map(|r| solidity_in(r, part)).unwrap_or(Solidity::Through))
}

/// The barriers of a room's solid objects, in its frame, keyed by the object's part number and piece.
pub fn solid_barriers(w: &Work, key: &Text) -> Result<Vec<WantedPart>, SohError> {
    let r = w.room(key)?;
    let mut all = solids_of(w.design(), &r, &|id| solidity_in(&r, id))?;
    all.extend(super::barrier_floor::slab_barriers(w, &r)?);
    Ok(all)
}

/// The barriers along a room's seen walls when it blocks sight, for its surfaces set to none, with every link's opening cut.
pub fn sight_barriers(w: &Work, key: &Text, r: &Arc<RoomRecord>) -> Result<Vec<WantedPart>, SohError> {
    if !r.sight || r.surfaces.walls {
        return Ok(vec![]);
    }
    let walls = RoomSurfaces { floor: false, walls: true, ceiling: false };
    let drawn = match &r.seen {
        Space::Run(run) => run_surfaces(run, &walls)?,
        Space::Body(b) => super::body_room::body_surfaces(r, b, &walls)?,
        // A model has no outline of its own: the walls stand round where people walk.
        s if pieces_of(s).is_empty() => match walked_space(r) {
            Some(Space::Run(run)) => run_surfaces(run, &walls)?,
            Some(s) => piece_surfaces(pieces_of(s), &walls)?,
            None => return Ok(vec![]),
        },
        s => piece_surfaces(pieces_of(s), &walls)?,
    };
    let holes: Vec<_> = openings_of(w.companion(), key)?.into_iter().map(|x| x.1).collect();
    let cut = if holes.is_empty() { drawn } else { cut_openings(&drawn, &holes)? };
    let mut out = vec![];
    for (name, faces) in cut.of.iter().filter(|x| !x.1.is_empty()) {
        let mut b = MeshBuilder::new(0, 0);
        for f in faces {
            b.copy_face(&cut.faces, *f);
        }
        // The walls face into the room; each stands off a little, away from it.
        let off = face_normal((&*cut.faces, faces[0])).map(|x| -x * SIGHT_OUTSIDE_FT);
        out.push(barrier(OwnedJob::Sight, name.clone(), transform_faces(&b.finish(Some(&cut.faces)), &translation(&off))?));
    }
    Ok(out)
}
