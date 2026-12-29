// SPDX-License-Identifier: MIT
//! Join Faces and Join Flat Faces: stored faces become one face, and nothing of the game's part changes (FACES.md, "Where a
//! face ends").

use crate::build::hull::edits::{editable_part_state, take_state_opt};
use crate::build::hull::faces::{faces_of, outline_key, same_attr, same_paint, Areas, Face, Faces, Walk, NONE};
use crate::build::hull::fold::FACE_FLAT_FT;
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::center;
use crate::build::hull::mirror::{mirror_point, side_of_plane, MirrorPlane, MirrorPointS};
use crate::build::hull::regions::widest;
use crate::build::hull::select::{resolve_faces, FaceSelector};
use crate::build::hull::welded_view::{welded_view, WeldedView};
use crate::companion::types::LiveSymmetry;
use crate::format::errors::SohError;
use crate::format::parts::{PartId, StateId};
use crate::given::plural;
use crate::js::jsnum::to_fixed;
use crate::mesh::{Columns, Mesh};
use crate::model::commands::{write_mesh_faces, MeshFaces};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::names::check_options;
use crate::planned::Makers;
use crate::vec3::{dot, mid, Vec3};
use crate::wire::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("joinFaces", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't join faces of part {id}");
        let (state, rest) = take_state_opt(&a.value(2)?.unwrap_or(Value::Undef), &what)?;
        check_options(Some(&rest), &[], "the options", &what, &[], None)?;
        Ok(Arc::new(JoinFaces { id, elements: a.typed(1, &what)?, state }))
    });
    makers.own("joinFlatFaces", |a, _| {
        let ids = a.ids(0)?;
        let what = "can't join flat faces";
        let (state, rest) = take_state_opt(&a.value(1)?.unwrap_or(Value::Undef), what)?;
        check_options(Some(&rest), &[], "the options", what, &[], None)?;
        Ok(Arc::new(JoinFlatFaces { ids, state }))
    });
}

/// What a join made: the mesh with its groups alone changed (the very same one when nothing was joined), how many faces went
/// into others, and how many faces they became.
#[derive(Clone)]
pub struct Joined {
    pub faces: Arc<Mesh>,
    pub joined: u32,
    pub into: u32,
}

/// The faces `sel` names as one face. Refused, by name and place: fewer than two faces, faces that don't touch, that differ in
/// paint, texture or a setting (attribute block, or paint color at a shared edge), that meet at an edge of three faces, or
/// that don't lie within FACE_FLAT_FT of one fitted plane, with how far off.
pub fn join_faces(m: &Arc<Mesh>, sel: &FaceSelector, what: &str) -> Result<Joined, SohError> {
    let v = welded_view(m);
    let faces = faces_of(v);
    let named = resolve_faces(&v.m, m, sel, what)?;
    // Their places among the faces, ascending.
    let mut picked: Vec<u32> = named.iter().map(|f| faces.of_stored.get(*f as usize).copied().unwrap_or(NONE)).filter(|f| *f != NONE).collect();
    picked.sort_unstable();
    picked.dedup();
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    if picked.len() < 2 {
        return refuse(if named.len() > 1 { "those are one face already; select the faces beside it too" } else { "select at least two faces that touch" }.into());
    }
    if let Some(why) = apart(v, &picked) {
        return refuse(why);
    }
    let tris: Vec<u32> = picked.iter().flat_map(|f| &faces.all[*f as usize].tris).copied().collect();
    let ours: HashSet<u32> = picked.iter().copied().collect();
    let plane = Walk::new(&v.m, &faces.across).outline(&tris, &|j| ours.contains(&faces.of_tri[j as usize])).1;
    // A face that lies back over the others is in their plane, and still no part of one face with them.
    let over = picked.iter().map(|f| &faces.all[*f as usize]).find(|f| dot(&f.plane.n, &plane.n) < 0.0);
    if let Some(f) = over {
        return refuse(format!("the face at {} faces the other way, so they aren't flat together; leave it out", point_text(&middle(v, f))));
    }
    if !(plane.off <= FACE_FLAT_FT) {
        let far = tris.iter().flat_map(|i| v.m.tris[*i as usize].v).map(|p| v.m.pos[p as usize]);
        let far = far.reduce(|a, b| if plane.above(&b).abs() > plane.above(&a).abs() { b } else { a });
        let (Some(p), true) = (far, plane.off.is_finite()) else { return refuse("those faces have no area together".into()) };
        return refuse(format!("the faces don't lie flat together: the corner at {} is {} off their plane, and it may be {} at most; flatten them first, or select fewer", point_text(&p), mm(plane.off), format!("{} mm", to_fixed(FACE_FLAT_FT * 304.8, 2))));
    }
    Ok(joined(m, faces, &[picked]))
}

/// A small distance in millimeters, to a hundredth and never too low, so that one past a limit doesn't read as the limit.
fn mm(ft: f64) -> String {
    format!("{} mm", to_fixed((ft * 304.8 * 100.0).ceil() / 100.0, 2))
}

/// Why these faces (two at least) can't be reached from one another over edges of two faces with one paint, or None when they can.
fn apart(v: &WeldedView, picked: &[u32]) -> Option<String> {
    let faces = faces_of(v);
    let ours: HashSet<u32> = picked.iter().copied().collect();
    let reached = |over_paint: bool| {
        let mut seen = HashSet::from([picked[0]]);
        let mut todo = vec![picked[0]];
        while let Some(f) = todo.pop() {
            for s in sides(&faces.all[f as usize]) {
                let Some(t) = faces.across.at(s.0, s.1).filter(|t| over_paint || same_paint(&v.m, s, *t)) else { continue };
                let g = faces.of_tri[t.0 as usize];
                if ours.contains(&g) && seen.insert(g) {
                    todo.push(g);
                }
            }
        }
        seen
    };
    let edge = |(i, k): (u32, usize)| {
        let t = v.m.tris[i as usize].v;
        [t[k], t[(k + 1) % 3]]
    };
    let place = |[a, b]: [u32; 2]| point_text(&mid(&v.m.pos[a as usize], &v.m.pos[b as usize]));
    let seen = reached(false);
    if seen.len() == picked.len() {
        return None;
    }
    let inside = || picked.iter().filter(|f| seen.contains(f)).flat_map(|f| sides(&faces.all[*f as usize]));
    // An edge from those reached to one that isn't.
    if let Some((s, t)) = inside().filter_map(|s| Some((s, faces.across.at(s.0, s.1)?))).find(|(_, (j, _))| ours.contains(&faces.of_tri[*j as usize]) && !seen.contains(&faces.of_tri[*j as usize])) {
        let same = same_attr(&v.m.tris[s.0 as usize].attr, &v.m.tris[t.0 as usize].attr);
        let how = if same { "are painted in different colors along" } else { "differ in paint, texture or a setting at" };
        return Some(format!("the faces {how} the edge at {}, and a face ends where its look changes; give them one look first", place(edge(s))));
    }
    let crowded = inside().map(edge).find(|[a, b]| {
        let users = v.uses.get(&(*a.min(b), *a.max(b))).map_or(&[][..], |l| l);
        users.iter().map(|i| faces.of_tri[*i as usize]).any(|g| ours.contains(&g) && !seen.contains(&g))
    });
    if let Some(e) = crowded {
        return Some(format!("the faces meet at {} on an edge of three faces or more, or face opposite ways there, so they can't be one face", place(e)));
    }
    let other = picked.iter().find(|f| !seen.contains(f))?;
    let [a, b] = [picked[0], *other].map(|f| point_text(&middle(v, &faces.all[f as usize])));
    Some(format!("the faces at {a} and {b} don't touch along an edge; select the faces between them too"))
}

/// Each side of a face's triangles.
fn sides(f: &Face) -> impl Iterator<Item = (u32, usize)> + '_ {
    f.tris.iter().flat_map(|i| (0..3).map(move |k| (*i, k)))
}

/// The middle of a face's widest triangle: a place that is on it.
fn middle(v: &WeldedView, f: &Face) -> Vec3 {
    center(&v.m.tris[widest(&v.m, &f.tris) as usize].v.map(|p| v.m.pos[p as usize]))
}

/// The mesh with each of these areas, lists of places in `Faces::all`, one face.
fn joined(m: &Arc<Mesh>, faces: &Faces, areas: &[Vec<u32>]) -> Joined {
    let mut c = Columns::of(m);
    let stored = |area: &Vec<u32>| {
        let low = faces.all[area[0] as usize].number;
        area.iter().flat_map(|f| &faces.all[*f as usize].stored).map(|f| (*f, low)).collect::<Vec<_>>()
    };
    c.set_groups(areas.iter().flat_map(stored));
    Joined { faces: c.finish(Some(m)), joined: areas.iter().map(|a| a.len() as u32).sum(), into: areas.len() as u32 }
}

/// `join_faces` on a part with live symmetry: the faces that mirror those named are joined alike. Where some are named together with
/// their own mirror images (or cross the plane), all of them are one face over the plane if they touch there, else one on each side.
/// Nothing is rebuilt, as no shape changes.
fn join_both_halves(m: &Arc<Mesh>, sel: &FaceSelector, s: &LiveSymmetry, what: &str) -> Result<Joined, SohError> {
    let v = welded_view(m);
    let faces = faces_of(v);
    let as_it_is = |p: &Vec3| *p;
    let across = |p: &Vec3| mirror_point(p, &MirrorPointS { axis: s.axis, at: s.at });
    let by_place: HashMap<Vec<[i64; 3]>, u32> = faces.all.iter().map(|f| (outline_key(&v.m, f, &as_it_is), f.number)).collect();
    let named: BTreeSet<u32> = resolve_faces(&v.m, m, sel, what)?.iter().filter_map(|f| faces.of(*f)).map(|f| f.number).collect();
    let twins: BTreeSet<u32> = named.iter().filter_map(|f| faces.of(*f)).filter_map(|f| by_place.get(&outline_key(&v.m, f, &across))).copied().collect();
    let pick = |l: &BTreeSet<u32>| FaceSelector::Faces { faces: l.iter().copied().collect() };
    if twins.is_disjoint(&named) {
        let one = join_faces(m, &pick(&named), what)?;
        // The other half may differ, so that its faces don't join: the next edit makes it like this one.
        let Some(other) = Some(&twins).filter(|t| t.len() > 1).and_then(|t| join_faces(&one.faces, &pick(t), what).ok()) else { return Ok(one) };
        return Ok(Joined { faces: other.faces, joined: one.joined + other.joined, into: one.into + other.into });
    }
    let all: BTreeSet<u32> = named.union(&twins).copied().collect();
    let places: Vec<u32> = all.iter().map(|f| faces.of_stored[*f as usize]).collect();
    if places.len() > 1 && apart(v, &places).is_some() {
        let plane = MirrorPlane { axis: s.axis, at: s.at, keep: true };
        let side = |f: &u32| side_of_plane(&faces.of(*f).map_or([s.at; 3], |f| middle(v, f)), &plane, Some(0.0)) >= 0.0;
        let (here, there): (BTreeSet<u32>, BTreeSet<u32>) = all.iter().partition(|f| side(f));
        if here.len() > 1 && there.len() > 1 {
            let one = join_faces(m, &pick(&here), what)?;
            let other = join_faces(&one.faces, &pick(&there), what)?;
            return Ok(Joined { faces: other.faces, joined: one.joined + other.joined, into: one.into + other.into });
        }
    }
    join_faces(m, &pick(&all), what)
}

/// Every flat area of one paint as one face, each measured from its own fitted plane. A quad that touches nothing flat stays.
pub fn join_flat_faces(m: &Arc<Mesh>) -> Joined {
    let v = welded_view(m);
    let faces = faces_of(v);
    let mut areas = Areas::new(v, faces.all.iter().map(|f| f.tris.clone()).collect(), Box::new(|s, t| same_paint(&v.m, s, t))).all(FACE_FLAT_FT);
    areas.retain(|a| a.len() > 1);
    joined(m, faces, &areas)
}

/// The design with the groups of some parts' meshes changed. Nothing the file has changes, so no silhouette goes stale.
fn regrouped<'a>(before: &State, new: &[(PartId, Option<StateId>, Arc<Mesh>)], notes: Vec<String>) -> Result<Made<'a>, SohError> {
    let meshes: Vec<MeshFaces> = new.iter().map(|(part, state, faces)| MeshFaces { part: *part, state: *state, faces: faces.clone() }).collect();
    let r = write_mesh_faces(before.design(), &meshes)?;
    Ok(Made::new(r.design, r.change.with_notes(notes)))
}

fn note(id: PartId, j: &Joined) -> String {
    format!("joined {} of part {id} into {}", plural(f64::from(j.joined), "face", "faces"), plural(f64::from(j.into), "face", "faces"))
}

/// Joins the faces `elements` names of a face-list or state-mesh part `id` into one.
#[derive(Clone)]
pub struct JoinFaces {
    pub id: PartId,
    pub elements: FaceSelector,
    pub state: Option<StateId>,
}

impl Op for JoinFaces {
    fn label(&self) -> String {
        format!("Join faces of part {}", self.id)
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let what = format!("can't join faces of part {}", self.id);
        let (m, st) = editable_part_state(before.design(), self.id, self.state, &what)?;
        let r = match before.companion().symmetry.get(&self.id) {
            None => join_faces(m, &self.elements, &what)?,
            Some(s) => join_both_halves(m, &self.elements, s, &what)?,
        };
        regrouped(before, &[(self.id, st, r.faces.clone())], vec![note(self.id, &r)])
    }
}

/// Joins the flat faces of each of these face-list or state-mesh parts, in one step.
#[derive(Clone)]
pub struct JoinFlatFaces {
    pub ids: Vec<PartId>,
    pub state: Option<StateId>,
}

impl Op for JoinFlatFaces {
    fn label(&self) -> String {
        match &self.ids[..] {
            [id] => format!("Join flat faces of part {id}"),
            l => format!("Join flat faces of {} parts", l.len()),
        }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        if self.ids.is_empty() {
            return Err(SohError::new("can't join flat faces: name at least one part"));
        }
        let (mut new, mut notes) = (vec![], vec![]);
        let mut seen = HashSet::new();
        for id in self.ids.iter().filter(|id| seen.insert(**id)) {
            let (m, st) = editable_part_state(before.design(), *id, self.state, &format!("can't join flat faces of part {id}"))?;
            let r = join_flat_faces(m);
            if r.into == 0 {
                notes.push(format!("part {id} has no two flat faces of one look that touch"));
                continue;
            }
            notes.push(note(*id, &r));
            new.push((*id, st, r.faces));
        }
        regrouped(before, &new, notes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::faces::tests::{frame, joined, tiles};

    #[test]
    fn a_join_names_why_it_cannot() {
        let named = |m: &Arc<Mesh>, faces: &[u32]| join_faces(m, &FaceSelector::Faces { faces: faces.to_vec() }, "test");
        let why = |m: &Arc<Mesh>, faces: &[u32]| named(m, faces).err().unwrap().message;
        let m = frame(|_| 1);
        let r = named(&m, &[0, 1, 2]).unwrap();
        assert!((r.joined, r.into, r.faces.group_of(2)) == (3, 1, 0) && Arc::ptr_eq(&r.faces.shape, &m.shape));
        // A joined face goes along whole.
        assert_eq!(named(&r.faces, &[1, 4]).unwrap().faces.group_of(4), 0);
        assert!(why(&r.faces, &[0, 2]).contains("one face already"));
        assert!(why(&m, &[0, 7]).contains("don't touch"));
        assert!(why(&frame(|i| i as u8 % 2), &[0, 1]).contains("differ in paint"));
        let mut c = Columns::of(&m);
        c.pos = c.pos.map(|p| if p[0] == 3.0 { [3.0, p[1], 0.01] } else { *p });
        assert!(why(&c.finish(None), &[0, 1, 2]).contains("off their plane"));
    }

    #[test]
    fn a_join_meets_its_mirror_image() {
        // The window's middle is at x = 1.5: tiles 0, 3 and 5 are mirrored by 2, 4 and 7, and 1 and 6 by themselves.
        let s = LiveSymmetry { axis: crate::companion::types::Axis::X, at: 1.5, keep_positive: true };
        let of = |faces: &[u32]| {
            let r = join_both_halves(&frame(|_| 1), &FaceSelector::Faces { faces: faces.to_vec() }, &s, "test").unwrap();
            (0..8).map(|f| r.faces.group_of(f)).collect::<Vec<_>>()
        };
        assert_eq!(of(&[0, 3]), [0, 1, 2, 0, 2, 5, 6, 7]);
        assert_eq!(of(&[0, 1]), [0, 0, 0, 3, 4, 5, 6, 7]);
        assert_eq!(of(&[0, 3, 2, 4]), [0, 1, 2, 0, 2, 5, 6, 7]);
    }

    #[test]
    fn flat_areas_of_one_paint_become_one_face_each() {
        // Tiles 0 to 2 in one paint, the rest in another; a tile alone stays.
        let r = join_flat_faces(&frame(|i| u8::from(i > 2)));
        assert_eq!(((0..8).map(|f| r.faces.group_of(f)).collect::<Vec<_>>(), r.joined, r.into), (vec![0, 0, 0, 3, 3, 3, 3, 3], 8, 2));
        let one = tiles(&[([0.0, 0.0], 1)]);
        assert!(Arc::ptr_eq(&join_flat_faces(&one).faces, &one) && joined(&one, &[0]).groups.is_none());
    }
}
