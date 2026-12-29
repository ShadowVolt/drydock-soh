// SPDX-License-Identifier: MIT
//! Smoothing by hand: Shade Smooth and Shade Flat on faces, Mark Sharp and Clear Sharp on edges. They write normals and
//! nothing else, so the view and the game light the same, and the normals are the only record: an edge is sharp where the
//! corners on its two sides differ, smooth where they share a normal (geometry/relight.rs reads them back at every edit).
//!
//! The rules are Blender's, as far as normals can carry them:
//! - Shade Smooth joins the faces named over the edges between them. An edge between two faces that are both smooth
//!   already is sharp because somebody marked it, and stays so. There is no crease angle; smoothParts has one.
//! - Shade Flat gives each triangle its own normal, and the faces round it no longer lean towards it.
//! - An edge to a face that isn't named keeps what it shows.
//! - Clear Sharp makes an edge smooth between flat faces too, where Blender would show nothing: a flat face here is one
//!   whose edges are all sharp.
//!
//! Where a mark can't be kept, since nothing in the normals would show it, the notes say so: between two faces in one plane,
//! and on edges that end where the surface runs on smoothly round them.

use crate::build::body::make::body_here;
use crate::build::hull::arrange::ekey;
use crate::build::hull::edits::{editable_part_state, take_state_opt};
use crate::build::hull::elements::{resolve_points, MeshElements};
use crate::build::hull::quads::quad_pairs;
use crate::build::hull::select::{edge_resolver, edges_in, resolve_faces, FaceSelector};
use crate::build::hull::welded_view::{welded_view, WeldedView};
use crate::format::errors::SohError;
use crate::format::parts::{PartId, StateId};
use crate::geometry::rasterise::{tri_collapsed, tri_normal};
use crate::geometry::relight::{cos_same, lit_flat, relight_marked, Remark};
use crate::given::plural;
use crate::js::map::JsSet;
use crate::mesh::Mesh;
use crate::model::args::{quoted, FromValue};
use crate::model::change::{ChangeEvent, NoteWarning};
use crate::model::commands::{motions_by_place, write_mesh_faces, MeshFaces};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::names::{by_fields, check_options};
use crate::planned::Makers;
use crate::vec3::{dot, unit_div_hypot as unit, Vec3};
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("shadeFaces", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't shade faces of part {id}");
        let (state, opts) = take_state_opt(&a.value(2)?.unwrap_or(Value::Undef), &what)?;
        Ok(Arc::new(ShadeFaces { id, elements: a.typed(1, &what)?, opts: ShadeOptions::from_value(&opts, &what)?, state }))
    });
    makers.own("markEdges", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't mark edges of part {id}");
        let (state, opts) = take_state_opt(&a.value(2)?.unwrap_or(Value::Undef), &what)?;
        Ok(Arc::new(MarkEdges { id, elements: a.typed(1, &what)?, opts: MarkOptions::from_value(&opts, &what)?, state }))
    });
}

named! {
    /// How Shade Smooth and Shade Flat leave faces.
    pub enum ShadeHow {
        Smooth = "smooth",
        Flat = "flat",
    }
}

named! {
    /// How Mark Sharp and Clear Sharp leave edges.
    pub enum MarkHow {
        Sharp = "sharp",
        Smooth = "smooth",
    }
}

#[derive(Clone)]
pub struct ShadeOptions {
    pub how: ShadeHow,
}

#[derive(Clone)]
pub struct MarkOptions {
    pub how: MarkHow,
}

/// The option `how` of a bag that has it alone.
fn how_of<T>(v: &Value, place: &str, read: impl Fn(&str) -> Option<T>, names: &str) -> Result<T, SohError> {
    let v = &*by_fields(v);
    check_options(Some(v), &["how"], "the options", place, &[], None)?;
    let how = if let Value::Obj(o) = v { o.get("how") } else { None };
    let named = if let Some(Value::Str(s)) = how { read(s) } else { None };
    named.ok_or_else(|| SohError::new(format!("{place}: how must be {names}, got {}", quoted(how))))
}

impl FromValue for ShadeOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        Ok(ShadeOptions { how: how_of(v, place, |s| ShadeHow::from_name(s), "'smooth' or 'flat'")? })
    }
}

impl FromValue for MarkOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        Ok(MarkOptions { how: how_of(v, place, |s| MarkHow::from_name(s), "'sharp' or 'smooth'")? })
    }
}

// ------------------------------------------------------------------ faces

/// `m` with the faces `sel` names shaded smooth or flat, and how many they are. The same mesh when nothing changes.
pub fn shade_faces(m: &Arc<Mesh>, sel: &FaceSelector, how: ShadeHow, what: &str) -> Result<(Arc<Mesh>, usize), SohError> {
    let v = welded_view(m);
    let named = resolve_faces(&v.m, m, sel, what)?;
    let mut whole = vec![false; m.faces() as usize];
    named.iter().for_each(|f| whole[*f as usize] = true);
    let mut r = Remark { flat: vec![false; whole.len()], whole, sharp: vec![], smooth: vec![] };
    let cos = cos_same();
    let is_flat: Vec<bool> = (0..m.faces()).map(|f| lit_flat((m, f), cos)).collect();
    for ((a, b), users) in v.uses.iter() {
        let faces = || users.iter().map(|t| v.m.tris[*t as usize].face as usize);
        if !faces().any(|f| r.whole[f]) {
            continue;
        }
        let ends = [v.m.pos[*a as usize], v.m.pos[*b as usize]];
        if how == ShadeHow::Flat {
            r.sharp.push(ends);
        } else if faces().all(|f| r.whole[f]) {
            if faces().any(|f| is_flat[f]) {
                r.smooth.push(ends);
            }
        } else if faces().any(|f| r.whole[f] && is_flat[f]) && faces().any(|f| !r.whole[f] && is_flat[f]) {
            // Two flat faces in one plane show no edge between them; the one that isn't named stays flat.
            r.sharp.push(ends);
        }
    }
    if how == ShadeHow::Flat {
        r.flat.clone_from(&r.whole);
    }
    Ok((relight_marked(m, &r)?, named.len()))
}

// ------------------------------------------------------------------ edges

/// What marking edges did, counted by edge.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Marked {
    /// They are now as asked.
    pub done: usize,
    /// Not sharp, as their faces lie in one plane.
    pub in_plane: usize,
    /// Not sharp, as the surface runs on smoothly round both ends.
    pub run_round: usize,
    /// Still sharp, as their faces turn too far to share a normal.
    pub too_far: usize,
    /// They have one face, so there is nothing to mark.
    pub open: usize,
}

/// The edges `sel` names, by their welded points: the edges themselves, those between two points named, or all those of the faces named.
fn edges_named(m: &Arc<Mesh>, v: &WeldedView, sel: &MeshElements, what: &str) -> Result<Vec<(u32, u32)>, SohError> {
    let pair = |i: u32| v.pairs.get(&i).copied();
    let mut out: JsSet<(u32, u32)> = JsSet::new();
    match sel {
        MeshElements::Edges { edges } => {
            let pairs = quad_pairs(&v.m);
            let resolver = edge_resolver(&v.m, Some(&pairs));
            for e in edges {
                let [a, b] = resolver.edge(e, what)?;
                out.add(ekey(a, b));
            }
        }
        MeshElements::Points { .. } => {
            let ids: HashSet<u32> = resolve_points(&v.m, m, sel, what)?.into_iter().collect();
            for [a, b] in edges_in(&v.m, &v.uses, Some(&pair)).into_iter().filter(|e| e.iter().all(|p| ids.contains(p))) {
                out.add(ekey(a, b));
            }
        }
        MeshElements::FaceSelector(s) => {
            let faces = resolve_faces(&v.m, m, s, what)?;
            for [a, b] in edges_in(&v.m, &v.uses, Some(&pair)) {
                if v.uses.get(&ekey(a, b)).into_iter().flatten().any(|t| faces.has(&v.m.tris[*t as usize].face)) {
                    out.add(ekey(a, b));
                }
            }
        }
    }
    if out.is_empty() {
        return Err(SohError::new(format!("{what}: there is no edge between the points named; name both ends of an edge")));
    }
    Ok(out.iter().copied().collect())
}

/// `m` with the edges `sel` names made sharp or smooth, and what came of each. The same mesh when nothing changes.
pub fn mark_edges(m: &Arc<Mesh>, sel: &MeshElements, how: MarkHow, what: &str) -> Result<(Arc<Mesh>, Marked), SohError> {
    let v = welded_view(m);
    let edges = edges_named(m, v, sel, what)?;
    let ends: Vec<[Vec3; 2]> = edges.iter().map(|(a, b)| [v.m.pos[*a as usize], v.m.pos[*b as usize]]).collect();
    let none = || vec![false; m.faces() as usize];
    let (sharp, smooth) = if how == MarkHow::Sharp { (ends, vec![]) } else { (vec![], ends) };
    let lit = relight_marked(m, &Remark { flat: none(), whole: none(), sharp, smooth })?;

    // What the normals show now. The points are the same ones, in the same order.
    let now = welded_view(&lit);
    let cos = cos_same();
    let apart = |ns: &[Vec3]| ns.iter().enumerate().any(|(i, x)| ns[i + 1..].iter().any(|y| !(dot(x, y) >= cos)));
    let mut told = Marked::default();
    for (a, b) in edges {
        let users: Vec<_> = now.uses.get(&(a, b)).into_iter().flatten().map(|t| &now.m.tris[*t as usize]).filter(|t| !tri_collapsed(&t.v.map(|p| now.m.pos[p as usize]))).collect();
        if users.len() < 2 {
            told.open += 1;
            continue;
        }
        let shows = [a, b].iter().any(|p| apart(&users.iter().flat_map(|t| (0..3).filter(|k| t.v[*k] == *p).map(|k| unit(&t.c[k].normal))).collect::<Vec<_>>()));
        let facings: Vec<Vec3> = users.iter().map(|t| tri_normal(&t.v.map(|p| now.m.pos[p as usize]))).collect();
        *match how {
            MarkHow::Sharp if shows => &mut told.done,
            MarkHow::Sharp if !apart(&facings) => &mut told.in_plane,
            MarkHow::Sharp => &mut told.run_round,
            MarkHow::Smooth if shows => &mut told.too_far,
            MarkHow::Smooth => &mut told.done,
        } += 1;
    }
    Ok((lit, told))
}

// ------------------------------------------------------------------ the edits

fn count(n: usize, one: &str) -> String {
    plural(n as f64, one, &format!("{one}s"))
}

/// Refuses a body that keeps its lines: whether one is hard is the line's own there, and normals set by hand would be gone with the next change.
fn by_faces_alone(before: &State, id: PartId, what: &str) -> Result<(), SohError> {
    if body_here(before, id).is_none() {
        return Ok(());
    }
    Err(SohError::new(format!("{what}: it keeps the edges it was shaped with, and each of those is hard or soft itself. Use setLines with hard true or false")))
}

/// Part `id` (or its state `state`) with the normals of `lit`; the design as it was when they are the part's own.
fn written<'a>(before: &State, id: PartId, state: Option<StateId>, was: &Arc<Mesh>, lit: Arc<Mesh>, notes: Vec<String>, warnings: Vec<NoteWarning>) -> Result<Made<'a>, SohError> {
    let d = before.design();
    let same = lit.nrm.same_bits(&was.nrm);
    let writes = if same { vec![] } else { vec![MeshFaces { part: id, state, faces: lit }] };
    let r = write_mesh_faces(d, &writes)?;
    let mut told: ChangeEvent = r.change.with_notes(notes);
    told.notes.extend(warnings.iter().map(|w| w.note.clone()));
    told.warnings.extend(warnings);
    let motions = motions_by_place(d, &r.design, false);
    Ok(Made::new(r.design, told).moving(motions))
}

/// Shades the faces `elements` names (a face selector) of part `id` smooth or flat. Normals alone change. Edges to faces that
/// aren't named keep what they show, and so does an edge between two faces that are smooth already.
#[derive(Clone)]
pub struct ShadeFaces {
    pub id: PartId,
    pub elements: FaceSelector,
    pub opts: ShadeOptions,
    pub state: Option<StateId>,
}

impl Op for ShadeFaces {
    fn label(&self) -> String {
        if self.opts.how == ShadeHow::Smooth { "Shade Smooth" } else { "Shade Flat" }.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let id = self.id;
        let what = format!("can't shade faces of part {id}");
        by_faces_alone(before, id, &what)?;
        let (faces, st) = editable_part_state(before.design(), id, self.state, &what)?;
        let how = self.opts.how;
        let (lit, n) = shade_faces(faces, &self.elements, how, &what)?;
        let mut warnings = vec![];
        let mut notes = vec![];
        if !lit.nrm.same_bits(&faces.nrm) {
            notes.push(format!("shaded {} {}", count(n, "face"), how.name()));
        } else if how == ShadeHow::Flat {
            let note = "nothing changed: the faces are flat already".to_owned();
            warnings.push(NoteWarning { note, short: "Those faces are flat already".to_owned(), parts: None });
        } else {
            let note = "nothing changed: no edge between the faces named can be made smoother. Name the faces on both sides of an edge, or clear the sharp edges with markEdges".to_owned();
            warnings.push(NoteWarning { note, short: "Nothing to smooth between those faces. Select the faces next to them too, or use Clear Sharp on the edges".to_owned(), parts: None });
        }
        written(before, id, st, faces, lit, notes, warnings)
    }
}

/// Makes the edges `elements` names (a MeshElements: edges, the edges between points, or all edges of faces) of part `id`
/// sharp or smooth. Normals alone change; the notes count the edges where a mark can't be kept, and why.
#[derive(Clone)]
pub struct MarkEdges {
    pub id: PartId,
    pub elements: MeshElements,
    pub opts: MarkOptions,
    pub state: Option<StateId>,
}

impl Marked {
    fn warnings(&self) -> Vec<NoteWarning> {
        let mut out = vec![];
        let mut warn = |n: usize, note: &str, short: &str| {
            if n > 0 {
                let edges = count(n, "edge");
                out.push(NoteWarning { note: format!("{edges} {note}"), short: format!("{edges} {short}"), parts: None });
            }
        };
        warn(
            self.in_plane,
            "not marked: the faces on both sides lie in one plane, where a sharp edge and a smooth one look the same, so the mark can't be kept. Bend the edge first, then mark it",
            "in a flat surface can't keep a mark. Bend the edge first",
        );
        warn(
            self.run_round,
            "not marked: the surface runs on smoothly round both ends, so nothing would show. Mark a whole line of edges at once, as far as a sharp edge, an open edge or back to its start",
            "can't show alone. Mark the whole line at once, up to another sharp edge",
        );
        warn(self.too_far, "still sharp: the faces on both sides turn too far from each other to be lit as one surface", "still sharp: the bend is too tight to light smoothly");
        warn(self.open, "with a face on one side only, so there is nothing to mark", "with a face on one side only: nothing to mark");
        out
    }
}

impl Op for MarkEdges {
    fn label(&self) -> String {
        if self.opts.how == MarkHow::Sharp { "Mark Sharp" } else { "Clear Sharp" }.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let id = self.id;
        let what = format!("can't mark edges of part {id}");
        by_faces_alone(before, id, &what)?;
        let (faces, st) = editable_part_state(before.design(), id, self.state, &what)?;
        let (lit, told) = mark_edges(faces, &self.elements, self.opts.how, &what)?;
        let mut notes = vec![];
        if told.done > 0 {
            let (are, already) = (if told.done == 1 { "is" } else { "are" }, if lit.nrm.same_bits(&faces.nrm) { " already" } else { "" });
            notes.push(format!("{} {are} {}{already}", count(told.done, "edge"), self.opts.how.name()));
        }
        written(before, id, st, faces, lit, notes, told.warnings())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::kernel::{faces_from_corners, Corner, Poly};
    use crate::build::hull::move_elements::{move_elements_faces, move_options};
    use crate::build::hull::select::EdgeRef;
    use crate::build::shapes::box_;
    use crate::geometry::normals::{flat_normals, smooth_normals, SmoothNormalsOpts};
    use crate::geometry::rasterise::fuzzy_eq;
    use crate::model::mat4::translation;

    const WHAT: &str = "test";

    /// Squares of a foot over [0, nx] by [0, ny] at the heights `z`, lit as one smooth surface.
    fn sheet(nx: u32, ny: u32, z: impl Fn(f64, f64) -> f64) -> Arc<Mesh> {
        let corner = |x: u32, y: u32| {
            let (x, y) = (f64::from(x), f64::from(y));
            Corner { pos: [x, y, z(x, y)], uv: [x, y], normal: [0.0, 0.0, 1.0], extra: vec![0] }
        };
        let square = |x, y| Poly { corners: vec![corner(x, y), corner(x + 1, y), corner(x + 1, y + 1), corner(x, y + 1)], attr: vec![0] };
        let polys: Vec<Poly> = (0..nx).flat_map(|x| (0..ny).map(move |y| (x, y))).map(|(x, y)| square(x, y)).collect();
        soft(&faces_from_corners(&polys, WHAT).unwrap_or_else(|e| panic!("{}", e.message)))
    }

    fn soft(m: &Arc<Mesh>) -> Arc<Mesh> {
        smooth_normals(m, &SmoothNormalsOpts { crease_deg: Some(180.0), ..Default::default() }).unwrap_or_else(|e| panic!("{}", e.message))
    }

    /// How many normals the corners at `p` have between them.
    fn normals_at(m: &Mesh, p: Vec3) -> usize {
        let mut seen: Vec<Vec3> = vec![];
        for (q, n) in m.shape.pos.view().iter().zip(m.nrm.view().iter()) {
            if fuzzy_eq(q, &p) && !seen.iter().any(|s| dot(s, &unit(n)) >= cos_same()) {
                seen.push(unit(n));
            }
        }
        seen.len()
    }

    fn mark(m: &Arc<Mesh>, a: Vec3, b: Vec3, how: MarkHow) -> (Arc<Mesh>, Marked) {
        mark_edges(m, &MeshElements::Edges { edges: vec![EdgeRef::AB { a, b }] }, how, WHAT).unwrap_or_else(|e| panic!("{}", e.message))
    }

    fn moved(m: &Arc<Mesh>, points: Vec<Vec3>, by: Vec3) -> Arc<Mesh> {
        let o = move_options(&Value::Undef, WHAT).unwrap_or_else(|e| panic!("{}", e.message));
        move_elements_faces(m, &MeshElements::Points { points }, &translation(&by), &o, WHAT).unwrap_or_else(|e| panic!("{}", e.message)).faces
    }

    fn done(n: usize) -> Marked {
        Marked { done: n, ..Default::default() }
    }

    #[test]
    fn an_edge_keeps_what_it_shows_however_far_it_bends() {
        // A roof with a ridge of 23 degrees, bent to 83 and back.
        let roof = sheet(2, 1, |x, _| -0.2 * (x - 1.0).abs());
        let (a, b) = ([1.0, 0.0, 0.0], [1.0, 1.0, 0.0]);
        let (sharp, told) = mark(&roof, a, b, MarkHow::Sharp);
        assert_eq!((told, normals_at(&roof, a), normals_at(&sharp, a)), (done(1), 1, 2));
        for (m, n) in [(&roof, 1), (&sharp, 2)] {
            let down = moved(m, vec![[2.0, 0.0, -0.2], [2.0, 1.0, -0.2]], [0.0, 0.0, -2.8]);
            assert_eq!([normals_at(&down, a), normals_at(&down, b)], [n; 2]);
            let back = moved(&down, vec![[2.0, 0.0, -3.0], [2.0, 1.0, -3.0]], [0.0, 0.0, 2.8]);
            assert_eq!([normals_at(&back, a), normals_at(&back, b)], [n; 2]);
        }
        let (again, told) = mark(&sharp, a, b, MarkHow::Smooth);
        assert_eq!((told, normals_at(&again, a)), (done(1), 1));
    }

    #[test]
    fn a_flat_edge_keeps_no_mark_and_the_angle_decides_when_it_is_bent() {
        let flat = sheet(2, 1, |_, _| 0.0);
        let (a, b) = ([1.0, 0.0, 0.0], [1.0, 1.0, 0.0]);
        let (same, told) = mark(&flat, a, b, MarkHow::Sharp);
        assert_eq!(told, Marked { in_plane: 1, ..Default::default() });
        assert!(same.nrm.same_bits(&flat.nrm));
    }

    #[test]
    fn a_line_marked_piece_by_piece_parts_the_faces_where_its_pieces_meet() {
        let dome = sheet(4, 4, |x, y| -0.1 * ((x - 2.0) * (x - 2.0) + (y - 2.0) * (y - 2.0)));
        let (top, mid, rim) = ([2.0, 2.0, 0.0], [3.0, 2.0, -0.1], [4.0, 2.0, -0.4]);
        // Alone in the middle of the surface it can't show.
        let (same, told) = mark(&dome, top, mid, MarkHow::Sharp);
        assert_eq!(told, Marked { run_round: 1, ..Default::default() });
        assert!(same.nrm.same_bits(&dome.nrm));
        let (one, told) = mark(&dome, mid, rim, MarkHow::Sharp);
        assert_eq!((told, normals_at(&one, rim), normals_at(&one, mid)), (done(1), 2, 1));
        let (two, told) = mark(&one, top, mid, MarkHow::Sharp);
        assert_eq!((told, normals_at(&two, mid), normals_at(&two, top)), (done(1), 2, 1));
    }

    #[test]
    fn faces_shaded_smooth_and_flat_again_are_as_they_were() {
        let cube = flat_normals(&box_(&[0.0; 3], &[2.0; 3]).unwrap_or_else(|e| panic!("{}", e.message)));
        let shade = |m: &Arc<Mesh>, faces: Vec<u32>, how| shade_faces(m, &FaceSelector::Faces { faces }, how, WHAT).unwrap_or_else(|e| panic!("{}", e.message)).0;
        let all: Vec<u32> = (0..cube.faces()).collect();
        let round = shade(&cube, all.clone(), ShadeHow::Smooth);
        assert_eq!((normals_at(&cube, [0.0; 3]), normals_at(&round, [0.0; 3])), (3, 1));
        assert!(shade(&round, all, ShadeHow::Flat).nrm.same_bits(&cube.nrm));
        // One face alone has nothing to be smooth with; one made flat leaves the others joined.
        assert!(shade(&cube, vec![0], ShadeHow::Smooth).nrm.same_bits(&cube.nrm));
        let first = *round.shape.pos.view().at(round.corners(0).start);
        assert_eq!(normals_at(&shade(&round, vec![0], ShadeHow::Flat), first), 2);
    }
}
