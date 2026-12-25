// SPDX-License-Identifier: MIT
//! Edges of a mesh extruded by an offset, a new face from each (build/hull/extrude-edges.ts).

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::arrange::ekey;
use crate::build::hull::elements::{check_elements, topology, resolve_points, CheckElementsResult, MeshElements};
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{faces_from_corners, snap_text, Corner, Poly, SNAP_FT};
use crate::build::hull::quads::quad_pairs;
use crate::build::hull::select::{edge_resolver, point_arg};
use crate::build::hull::slice::json_text;
use crate::build::hull::welded_view::welded_view;
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangles};
use crate::format::errors::SohError;
use crate::geometry::normals::Welder;
use crate::geometry::relight::relight_around;
use crate::js::map::JsMap;
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::args::FromValue;
use crate::model::names::{by_fields, check_options};
use crate::planned::Makers;
use crate::vec3::{add, dot, length, newell, same_point, scale, sub, Moved, Vec3};
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The note on an extrude that grows a fin from an edge with two faces.
pub const EXTRUDE_FIN_NOTE: &str = "the fin shows from one side only, since the game culls back faces; add a back face or Shell the part";

/// What extrudeEdges takes: the offset each picked edge's copy is moved by, in feet.
#[derive(Clone)]
pub struct ExtrudeEdgesOptions {
    pub offset: Vec3,
}

/// What extrudeEdgesAs did, for the edit's notes.
#[derive(Clone)]
pub struct ExtrudedEdges {
    pub faces: Arc<Mesh>,
    /// Edges extruded.
    pub edges: u32,
    /// Faces added: one per edge, or two tri faces where an edge's quad can't be one face.
    pub added: f64,
    /// Edges that had two faces or more, so grew fins.
    pub fins: f64,
}

const FACES_MOVE_OUT: &str = "this extrudes edges or points; faces move out with Push-pull (pushPull), so give their edges here";

/// The offset of an extrudeEdges option bag, checked for `what`: unknown names refused, offset three finite numbers, at least SNAP_FT long.
pub fn extrude_offset(opts: &Value, what: &str) -> Result<Vec3, SohError> {
    let opts = &*by_fields(opts);
    let Value::Obj(o) = opts else { return Err(SohError::new(format!("{what}: the options must be {{ offset: [x, y, z] }}, got {}", json_text(Some(opts))))) };
    check_options(Some(opts), &["offset"], "the options", what, &[], None)?;
    let Some(raw) = o.get("offset").filter(|v| !matches!(v, Value::Null | Value::Undef)) else {
        return Err(SohError::new(format!("{what}: the offset is needed: [x, y, z] in feet, how far and which way the edges go")));
    };
    let offset = point_arg(raw, "the offset", what)?;
    if !(length(&offset) >= SNAP_FT) {
        return Err(SohError::new(format!("{what}: the offset {} is shorter than {}, so the new faces would have no area; give a longer one", point_text(&offset), snap_text())));
    }
    Ok(offset)
}

/// Checks an extrudeEdges edit's elements and options when it is made, before anything runs.
pub fn check_extrude_args(elements: &Value, opts: &Value, what: &str) -> Result<Vec3, SohError> {
    if check_elements(elements, what)? == CheckElementsResult::Faces {
        return Err(SohError::new(format!("{what}: {FACES_MOVE_OUT}")));
    }
    extrude_offset(opts, what)
}

/// `place` begins the refusal: "can't extrude the edges of part 5".
impl FromValue for ExtrudeEdgesOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        Ok(ExtrudeEdgesOptions { offset: extrude_offset(v, place)? })
    }
}

/// `faces` (one part's welded mesh) with the edges `sel` names extruded by `offset`, as the extrudeEdges edit does, with `what` beginning each refusal. `others` is how many triangles the rest of the design holds (0 when left out). The original faces come first: a face with a corner at an edge point has those corners relit and every other corner as it was. The new faces follow, a quad face per edge (two tri faces where one can't be kept), in the order the edges were named (with points, in the part's edge order).
pub fn extrude_edges_as(faces: &Arc<Mesh>, sel: &MeshElements, offset: &Vec3, what: &str, others: Option<f64>) -> Result<ExtrudedEdges, SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    if matches!(sel, MeshElements::FaceSelector(_)) {
        return refuse(FACES_MOVE_OUT.into());
    }
    let v = welded_view(faces);
    let m = &v.m;
    let at = |g: u32| &m.pos[g as usize];
    let topo = topology(faces);

    // The edges, each once, as welded ids.
    let mut edges: Vec<[u32; 2]> = vec![];
    let mut seen: HashSet<(u32, u32)> = HashSet::new();
    if let MeshElements::Edges { edges: named } = sel {
        let is_edge: HashSet<(u32, u32)> = topo.edges.iter().map(|[x, y]| ekey(*x, *y)).collect();
        let pairs = quad_pairs(m);
        let resolver = edge_resolver(m, Some(&pairs));
        for e in named {
            let [a, b] = resolver.edge(e, what)?;
            if !is_edge.contains(&ekey(a, b)) {
                return refuse(format!("the edge from {} to {} runs corner to corner across a four-sided face; select one of its sides", point_text(at(a)), point_text(at(b))));
            }
            if seen.insert(ekey(a, b)) {
                edges.push([a, b]);
            }
        }
    } else {
        let picked: HashSet<u32> = resolve_points(m, faces, sel, what)?.into_iter().collect();
        edges.extend(topo.edges.iter().filter(|[x, y]| picked.contains(x) && picked.contains(y) && seen.insert(ekey(*x, *y))));
        if edges.is_empty() {
            return refuse("no edge runs between the selected points; select both ends of each edge to extrude".into());
        }
    }

    // An offset with no part square to an edge would give that edge's face no area.
    for &[a, b] in &edges {
        let e = sub(at(b), at(a));
        if !(length(&sub(offset, &scale(&e, dot(offset, &e) / dot(&e, &e)))) >= SNAP_FT) {
            return refuse(format!("the offset {} runs along the edge from {} to {}, so its face would have no area; move it at least {} off the edge's line", point_text(offset), point_text(at(a)), point_text(at(b)), snap_text()));
        }
    }

    // Budget, from the counts, before any face is built: each edge's quad is at most two triangles.
    let others = others.unwrap_or(0.0);
    let total = others + m.tris.len() as f64 + 2.0 * edges.len() as f64;
    if total > max_shape_triangles() {
        let whose = if others != 0.0 { "the design" } else { "the faces" };
        return Err(over_budget(what, &format!("the extrude could leave {whose} with {}", triangles(total)), None, None));
    }

    let mut moved: JsMap<u32, Moved> = JsMap::new();
    let mut polys: Vec<Poly> = vec![];
    let mut fins = 0;
    for &[a, b] in &edges {
        let users = v.uses.get(&ekey(a, b)).map_or(&[][..], |l| l);
        if users.len() >= 2 {
            fins += 1;
        }
        // The edge's first face in stored order: triangles are in face order, so the lowest triangle.
        let Some(t) = users.iter().min().map(|i| &m.tris[*i as usize]) else { continue };
        let place = |g: u32| t.v.iter().position(|x| *x == g).unwrap_or(0);
        // u -> w is the way the edge runs round that triangle as stored (clockwise from its front).
        let [u, w] = if t.v[(place(a) + 1) % 3] == b { [a, b] } else { [b, a] };
        let (cu, cw, pu, pw) = (&t.c[place(u)], &t.c[place(w)], *at(u), *at(w));
        let (nu, nw) = (add(&pu, offset), add(&pw, offset));
        moved.get_or_set(u, || Moved { from: pu, to: nu });
        moved.get_or_set(w, || Moved { from: pw, to: nw });
        // Stored w -> u -> u' -> w' (the shared edge the other way round, so the face continues t's); as a Poly,
        // counterclockwise from the front, that is reversed. Every corner starts with the new face's own facing, so the
        // relight judges it a flat face; the new corners take their edge corners' UVs and trailers.
        let facing = newell(&[nw, nu, pu, pw]);
        let n = scale(&facing, 1.0 / length(&facing));
        let corner = |c: &Corner, pos: Vec3| Corner { pos, normal: n, ..c.clone() };
        polys.push(Poly { corners: vec![corner(cw, nw), corner(cu, nu), corner(cu, pu), corner(cw, pw)], attr: t.attr.clone() });
    }
    let made = faces_from_corners(&polys, what)?;
    let mut all = MeshBuilder::new((faces.corners_len() + made.corners_len()) / 3, (faces.faces() + made.faces()) as usize);
    all.copy_faces(faces, 0..faces.faces());
    all.copy_faces(&made, 0..made.faces());
    // Each edge point stays where it is and also goes on to its new point: the stays first, so the edges the part had
    // there are read where they still are, and hard edges stay hard.
    // A corner that a new point lands on stays too, and is lit with it.
    let mut corners = Welder::new();
    m.pos.iter().for_each(|p| {
        corners.id(p);
    });
    let landed = moved.values().filter_map(|x| corners.find(&x.to)).map(|i| corners.at(i));
    let stays: Vec<Vec3> = moved.values().map(|x| x.from).chain(landed).collect();
    let moves: Vec<Moved> = stays.iter().map(|p| Moved { from: *p, to: *p }).chain(moved.values().copied()).collect();
    let lit = relight_around(faces, &all.finish(Some(faces)), &moves)?;
    // The stays make every face round the edge a relit one, so the relight reaches their other points too. Nothing
    // moved there, so only the corners at the points that stay (and the new faces) take the relit normal; every other corner
    // keeps its bytes.
    let mut edge_at = Welder::new();
    for p in &stays {
        edge_at.id(p);
    }
    let on_edge = edge_at.count() as u32;
    let (pos, was, now) = (faces.shape.pos.view(), faces.nrm.view(), lit.nrm.view());
    let mut relit: Vec<(u32, Vec3)> = vec![];
    let mut unhinted: Vec<u32> = vec![];
    for f in 0..faces.faces() {
        let had = relit.len();
        for c in faces.corners(f) {
            if edge_at.id(pos.at(c)) < on_edge && !same_point(now.at(c), was.at(c)) {
                relit.push((c, *now.at(c)));
            }
        }
        if relit.len() > had {
            unhinted.push(f);
        }
    }
    let mut own = Columns::of(faces);
    own.nrm = own.nrm.set(relit);
    // A face made again has no hint.
    own.set_hints(unhinted.into_iter().map(|f| (f, None)));
    let own = own.finish(Some(faces));
    let mut out = MeshBuilder::new(lit.corners_len() / 3, lit.faces() as usize);
    out.copy_faces(&own, 0..own.faces());
    out.copy_faces(&lit, faces.faces()..lit.faces());
    Ok(ExtrudedEdges { faces: out.finish(Some(faces)), edges: edges.len() as u32, added: f64::from(made.faces()), fins: f64::from(fins) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::faces::tests::tiles;
    use crate::build::hull::select::EdgeRef;
    use crate::geometry::normals::{smooth_normals, SmoothNormalsOpts};
    use crate::geometry::relight::stale_normal_corners;

    #[test]
    fn a_corner_that_a_new_point_lands_on_is_lit_again() {
        // A tile, and a foot from it two that curve up as one smooth surface: its side is extruded onto their low side.
        let flat = tiles(&[([0.0, 0.0], 1), ([2.0, 0.0], 1), ([3.0, 0.0], 1)]);
        let mut c = Columns::of(&flat);
        c.pos = c.pos.map(|p| [p[0], p[1], if p[0] == 3.0 { 0.4 } else if p[0] == 4.0 { 1.2 } else { 0.0 }]);
        let m = smooth_normals(&c.finish(None), &SmoothNormalsOpts { crease_deg: Some(180.0), ..Default::default() }).unwrap_or_else(|e| panic!("{}", e.message));
        let sel = MeshElements::Edges { edges: vec![EdgeRef::AB { a: [1.0, 0.0, 0.0], b: [1.0, 1.0, 0.0] }] };
        let out = extrude_edges_as(&m, &sel, &[1.0, 0.0, 0.0], "test", None).unwrap_or_else(|e| panic!("{}", e.message)).faces;
        // The bend of 22 degrees is under the crease angle, so the curved face runs on into the new one: its normals there lean
        // half as far as its own -0.37. The new face is lit flat.
        let there: Vec<Vec3> = out.shape.pos.view().iter().zip(out.nrm.view().iter()).filter(|(p, _)| p[0] == 2.0).map(|x| *x.1).collect();
        assert!(there.iter().any(|n| n[0] < -0.1) && there.iter().all(|n| n[0] > -0.3), "{there:?}");
        assert_eq!(stale_normal_corners(&out).unwrap_or(f64::NAN), 0.0);
    }
}
