// SPDX-License-Identifier: MIT
//! Where people stop being aboard. The game keeps a person only inside some part's three-view
//! silhouette and outside every hull void, or near a ladder (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:5335-5378): the
//! ported `is_inside_hull` (geometry/obstruction.rs) answers it. A closed barrier shell round a walkway keeps them, at no hull volume.

use super::extent::turned;
use super::given::RoomRef;
use super::openings::{cut_openings, openings_of};
use super::paths::standing_places;
use super::shape::{pieces_of, shells_of};
use super::solids::barrier;
use super::surfaces::Surfaces;
use super::work::Work;
use crate::build::room_owned::WantedPart;
use crate::build::shapes::reverse_facing;
use crate::companion::{Companion, DesignState, OwnedJob, RoomRecord, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{LANDING_GEAR, PATH_LADDER};
use crate::format::units::FEET_PER_METER;
use crate::geometry::movement::path_blocked;
use crate::geometry::normals::flat_normals;
use crate::geometry::obstruction::{is_inside_hull, live_of, obstruction_model};
use crate::geometry::paths::path_segment_ends;
use crate::geometry::rays::face_normal;
use crate::geometry::state::{flight_state, landed_state};
use crate::geometry::volume::hull_volume;
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_point, invert_affine};
use crate::planned::Makers;
use crate::vec3::{add, add_scaled, clamp01, distance, dot, sub, Vec3};
use std::sync::Arc;

/// How far the shell stands off the walked space and the hull under it.
pub const SHELL_OFF_FT: f64 = 0.5;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("keepAboard", |a, _| Ok(Arc::new(KeepAboard { room: a.typed(0, "keepAboard: room")? })));
}

/// "Keep people aboard here": a barrier shell round a room that walks off the ship, open where a door, hatch or ladder meets it.
#[derive(Clone)]
pub struct KeepAboard {
    pub room: RoomRef,
}

impl Op for KeepAboard {
    fn label(&self) -> String {
        "Add Outer Barrier".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let key = w.key(&self.room)?;
        let wanted = aboard_shell(&w, &key)?;
        if wanted.is_empty() {
            return Err(SohError::new(format!("{} has no space people walk in, so there is nothing to put a shell round. Nothing was changed.", w.room(&key)?.name)));
        }
        let was = hull_volume(w.design())?;
        let back: Vec<String> = wanted.iter().map(|x| x.key.clone()).collect();
        w.rebuild_jobs(&key, &[OwnedJob::Aboard], &wanted, &back)?;
        if let (Some(a), Some(b)) = (was, hull_volume(w.design())?) {
            let m3 = |x: f64| crate::js::jsnum::to_fixed(x / (FEET_PER_METER * FEET_PER_METER * FEET_PER_METER), 1);
            w.note(format!("Hull volume was {} m³ and is {} m³: barriers don't count.", m3(a), m3(b)));
        }
        let left = overboard(w.design(), w.companion(), &key)?.len();
        if left > 0 {
            w.note(format!("People still leave the ship at {left} of the places tried. A hull void cuts the ship away there, shell or not."));
        }
        Ok(w.finish(before))
    }
}

/// A place in a walked space where people leave the ship, and in which state.
#[derive(Clone)]
pub struct Overboard {
    pub at: Vec3,
    pub state: DesignState,
}

/// Those places of a room, at a body's middle, landed and flying. For a look-only room on the hull's outside, over its floor.
pub fn overboard(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Vec<Overboard>, SohError> {
    let Some(r) = c.rooms.as_ref().and_then(|e| e.rooms.get(key)) else { return Ok(vec![]) };
    let places = if r.walked == Walked::Nowhere { places_over(r) } else { standing_places(d, r)? };
    let mut ladders = vec![];
    for p in live_of(d, &[PATH_LADDER]) {
        ladders.extend(path_segment_ends(p)?);
    }
    let states = if d.parts.index().of_type(LANDING_GEAR).is_empty() { vec![flight_state()] } else { vec![flight_state(), landed_state()] };
    let mut out = vec![];
    for s in states {
        let m = obstruction_model(d, s)?;
        'place: for at in &places {
            if is_inside_hull(&m, at)? {
                continue;
            }
            // Whoever can grab a ladder isn't let go (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:1872-1888).
            for [a, b] in &ladders {
                let way = sub(b, a);
                let near = add_scaled(a, &way, clamp01(dot(&sub(at, a), &way) / dot(&way, &way).max(1e-9)));
                if distance(at, &near) <= FEET_PER_METER && !path_blocked(d, at, &near, s)? {
                    continue 'place;
                }
            }
            out.push(Overboard { at: *at, state: *s });
        }
    }
    Ok(out)
}

/// Places over the floors a look-only room is drawn with, 3 ft up.
fn places_over(r: &RoomRecord) -> Vec<Vec3> {
    let mut out = vec![];
    for p in pieces_of(&r.seen) {
        let n = p.outline.len() as f64;
        let mid = p.outline.iter().fold([0.0; 2], |m, c| [m[0] + c.at[0] / n, m[1] + c.at[1] / n]);
        // The middle, and halfway from it to every corner.
        let all = std::iter::once(mid).chain(p.outline.iter().map(|c| [(mid[0] + c.at[0]) / 2.0, (mid[1] + c.at[1]) / 2.0]));
        out.extend(all.map(|q| apply_point(&r.frame, &[q[0], q[1], super::shape::floor_at(&p.floor, &q) + 3.0])));
    }
    out
}

/// A closed shell with every face moved out by `by`: each corner goes where its faces' new planes meet.
fn moved_out(m: &Arc<Mesh>, by: f64) -> Result<Arc<Mesh>, SohError> {
    let pos = m.shape.pos.view();
    let normal = |f: u32| face_normal((&**m, f));
    let mut at: Vec<(Vec3, Vec<Vec3>)> = vec![];
    let mut of = vec![0usize; m.corners_len()];
    for f in 0..m.faces() {
        let n = normal(f);
        for c in m.corners(f) {
            let p = pos.at(c);
            let i = at.iter().position(|x| distance(&x.0, p) < 1e-3).unwrap_or_else(|| {
                at.push((*p, vec![]));
                at.len() - 1
            });
            of[c as usize] = i;
            if !at[i].1.iter().any(|x| dot(x, &n) > 0.9999) {
                at[i].1.push(n);
            }
        }
    }
    let moved: Vec<Vec3> = at
        .iter()
        .map(|(p, ns)| {
            // The least squares answer of n . x = by over its faces, held short where they nearly lie in one plane.
            let mut a = [0.0; 16];
            let mut b = [0.0; 3];
            for n in ns {
                for i in 0..3 {
                    (0..3).for_each(|j| a[i * 4 + j] += n[i] * n[j]);
                    b[i] += n[i] * by;
                }
            }
            (0..3).for_each(|i| a[i * 5] += 1e-9);
            a[15] = 1.0;
            let x = invert_affine(&a).map_or(ns[0].map(|x| x * by), |inv| turned(&inv, &b));
            add(p, &x)
        })
        .collect();
    let mut cols = crate::mesh::Columns::of(m);
    cols.pos = cols.pos.set(of.iter().enumerate().map(|(c, i)| (c as u32, moved[*i])));
    cols.hints = None;
    Ok(flat_normals(&cols.finish(None)))
}

/// The shell round a room's walked space, one part for each shell of it, open where a door, hatch or ladder meets it.
pub fn aboard_shell(w: &Work, key: &Text) -> Result<Vec<WantedPart>, SohError> {
    let r = w.room(key)?;
    if r.walked == Walked::Nowhere {
        return Ok(vec![]);
    }
    let holes: Vec<_> = openings_of(w.companion(), key)?.into_iter().map(|x| x.1).collect();
    let mut out = vec![];
    for s in shells_of(&r)?.shells {
        let faces = moved_out(&s.faces, SHELL_OFF_FT)?;
        let faces = if holes.is_empty() {
            faces
        } else {
            let mut of = JsMap::new();
            (0..faces.faces()).for_each(|f| drop(of.set(f.to_string(), vec![f])));
            // An opening looks into the room, and is cut out of faces that do too: the shell's look out.
            reverse_facing(&cut_openings(&Surfaces { faces: reverse_facing(&faces), of }, &holes)?.faces)
        };
        out.push(barrier(OwnedJob::Aboard, s.key, faces));
    }
    Ok(out)
}
