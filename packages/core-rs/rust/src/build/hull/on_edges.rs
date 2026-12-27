// SPDX-License-Identifier: MIT
//! Corners that lie on a loose edge of a neighbor without being joined to it, as another program or an older cut leaves them: the surface
//! is closed there only for as long as the corner stays on the edge. Two ways keep it closed when points move, and both change as
//! little as they can:
//!
//! - **The edge moves and the corner doesn't:** the corner goes along, by its share of the way between the edge's ends.
//! - **The corner moves by itself,** or lies on two edges that part: the face with the edge gets the corner first, so the two are joined from
//!   then on.

use crate::build::hull::kernel::{mesh_faces, to_mesh, HullMesh};
use crate::build::hull::move_elements::clipped;
use crate::build::hull::recut::split_sides;
use crate::build::hull::symmetry::Symmetry;
use crate::build::hull::welded_view::{welded_view, WeldedView};
use crate::checks::diagnostics_shape::{corners_on, T_JUNCTION_TOL_FT};
use crate::format::errors::SohError;
use crate::geometry::normals::Welder;
use crate::geometry::rasterise::FUZZ;
use crate::mesh::Mesh;
use crate::vec3::{add, cross, distance, length, lerp, sub, Segment, Vec3};
use std::collections::HashMap;
use std::sync::Arc;

/// A corner on an edge, both by their welded points.
pub(crate) struct OnEdge {
    pub corner: u32,
    pub edge: [u32; 2],
    /// How far along the edge it is, from its first end.
    pub share: f64,
}

/// The corners that lie on a loose edge, past its ends, with a loose edge of their own along it. One that only touches an edge with its
/// tip isn't among them, nor is one of the edge's own face, as a needle's is, nor one that is about as far from the edge as from its end: on an edge no
/// longer than T_JUNCTION_TOL_FT nearly every corner beside it would be, and of two edges each would have the other's end on it. Kept with the mesh, as a
/// drag asks each frame.
pub(crate) fn on_edges(v: &WeldedView) -> &[OnEdge] {
    v.on_edges.get_or_init(|| found(v))
}

/// A corner is so many times as far from both ends of its edge as from the edge, or further.
const FROM_ENDS: f64 = 10.0;

fn found(v: &WeldedView) -> Vec<OnEdge> {
    // Each with the triangle that has it.
    let (loose, of): (Vec<[u32; 2]>, Vec<u32>) = v.uses.iter().filter(|x| x.1.len() == 1).map(|x| ([x.0.0, x.0.1], x.1[0])).unzip();
    if loose.len() < 3 {
        return vec![];
    }
    let at = |p: u32| v.m.pos[p as usize];
    let mut goes_to: HashMap<u32, Vec<u32>> = HashMap::new();
    for [a, b] in &loose {
        goes_to.entry(*a).or_default().push(*b);
        goes_to.entry(*b).or_default().push(*a);
    }
    let mut ends: Vec<u32> = goes_to.keys().copied().collect();
    ends.sort_unstable();
    let edges: Vec<Segment> = loose.iter().map(|[a, b]| Segment { a: at(*a), b: at(*b) }).collect();
    let places: Vec<Vec3> = ends.iter().map(|p| at(*p)).collect();
    let mut out = vec![];
    corners_on(&edges, &places, |e, k, share| {
        let (corner, s) = (ends[k], &edges[e]);
        let way = sub(&s.b, &s.a);
        let along = |q: &u32| length(&cross(&sub(&at(*q), &s.a), &way)) <= T_JUNCTION_TOL_FT * length(&way);
        let off = distance(&places[k], &lerp(&s.a, &s.b, share));
        let beside = off * FROM_ENDS <= share.min(1.0 - share) * length(&way);
        let t = &v.m.tris[of[e] as usize];
        let own = t.v.contains(&corner) || t.quad_of.is_some_and(|o| v.m.tris[o as usize].v.contains(&corner));
        if beside && !own && goes_to[&corner].iter().any(along) {
            out.push(OnEdge { corner, edge: loose[e], share });
        }
    });
    out
}

/// A move with what keeps corners on their edges.
pub(crate) struct Kept {
    /// The faces to move, and as `to_mesh` gives them: those given, but for the ones that got a corner.
    pub faces: Arc<Mesh>,
    pub mesh: HullMesh,
    /// Where each point goes, ascending: those asked for, and the corners that go along.
    pub to: Vec<(u32, Vec3)>,
    pub along: u32,
    pub joined: u32,
}

/// `to` says where the welded points of `mesh`, which is `to_mesh(faces)`, are to go, ascending. The same, with the corners that lie on edges
/// going along or joined first. What has none comes back as it is.
pub(crate) fn kept_on_edges(faces: &Arc<Mesh>, mesh: HullMesh, to: Vec<(u32, Vec3)>, clip: &[Symmetry], what: &str) -> Result<Kept, SohError> {
    // Corners on edges whose ends lie on others may take a few rounds to come to rest; joining makes shorter edges, which have fewer.
    const ROUNDS: usize = 32;
    let mut out = Kept { faces: faces.clone(), mesh, to, along: 0, joined: 0 };
    for _ in 0..ROUNDS {
        let faces = out.faces.clone();
        let all = on_edges(welded_view(&faces));
        if all.is_empty() {
            break;
        }
        let was = &out.mesh.pos;
        let mut now = was.clone();
        let mut asked = vec![false; was.len()];
        for (i, q) in &out.to {
            (now[*i as usize], asked[*i as usize]) = (*q, true);
        }
        // Where the edge takes the corner. One that stands still leaves it where it is, to the bit.
        let taken = |now: &[Vec3], x: &OnEdge| {
            let [a, b] = x.edge.map(|p| sub(&now[p as usize], &was[p as usize]));
            let at = &was[x.corner as usize];
            clipped(at, add(at, &lerp(&a, &b, x.share)), clip)
        };
        for _ in 0..ROUNDS {
            let mut rests = true;
            for x in all.iter().filter(|x| !asked[x.corner as usize]) {
                let q = taken(&now, x);
                rests &= distance(&q, &now[x.corner as usize]) < 1e-9;
                now[x.corner as usize] = q;
            }
            if rests {
                break;
            }
        }
        let apart: Vec<([u32; 2], u32)> = all.iter().filter(|x| distance(&taken(&now, x), &now[x.corner as usize]) > FUZZ).map(|x| (x.edge, x.corner)).collect();
        if apart.is_empty() {
            let more = (0..was.len() as u32).filter(|i| !asked[*i as usize] && now[*i as usize] != was[*i as usize]).map(|i| (i, now[i as usize]));
            let mut to = std::mem::take(&mut out.to);
            let n = to.len();
            to.extend(more);
            out.along = (to.len() - n) as u32;
            to.sort_unstable_by_key(|x| x.0);
            out.to = to;
            break;
        }
        // Joined first, where they are, and all of it once more.
        out.joined += apart.len() as u32;
        let mut mesh = out.mesh;
        split_sides(&mut mesh, &apart);
        out.faces = mesh_faces(&mesh, Some(&faces), Some(what))?;
        out.mesh = to_mesh(&out.faces);
        let mut number = Welder::new();
        out.mesh.pos.iter().for_each(|p| {
            number.id(p);
        });
        out.to = out.to.iter().filter_map(|(i, q)| Some((number.find(&mesh.pos[*i as usize])?, *q))).collect();
        out.to.sort_unstable_by_key(|x| x.0);
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::build::hull::elements::MeshElements;
    use crate::build::hull::kernel::{faces_from_corners, Corner, Poly};
    use crate::build::hull::move_elements::{move_elements_faces, MoveElementsFacesResult, MoveElementsOptionsUv, MoveOptions};
    use crate::geometry::relight::stale_normal_corners;
    use crate::geometry::voids::open_edges;
    use crate::model::mat4::translation;
    use crate::vec3::{newell, unit_recip_or_zero as unit};

    /// A box 4 feet wide whose lid is of two halves: their corners at x = 2 lie on the upper edges of the front and the back, which don't have them.
    pub(crate) fn halved() -> Arc<Mesh> {
        let rings: [&[Vec3]; 7] = [
            &[[0.0, 0.0, 0.0], [0.0, 4.0, 0.0], [4.0, 4.0, 0.0], [4.0, 0.0, 0.0]],
            &[[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 0.0, 4.0], [0.0, 0.0, 4.0]],
            &[[4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [4.0, 4.0, 4.0], [4.0, 0.0, 4.0]],
            &[[4.0, 4.0, 0.0], [0.0, 4.0, 0.0], [0.0, 4.0, 4.0], [4.0, 4.0, 4.0]],
            &[[0.0, 4.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 4.0], [0.0, 4.0, 4.0]],
            &[[0.0, 0.0, 4.0], [2.0, 0.0, 4.0], [2.0, 4.0, 4.0], [0.0, 4.0, 4.0]],
            &[[2.0, 0.0, 4.0], [4.0, 0.0, 4.0], [4.0, 4.0, 4.0], [2.0, 4.0, 4.0]],
        ];
        let poly = |r: &&[Vec3]| {
            let normal = unit(&newell(r));
            Poly { corners: r.iter().map(|p| Corner { pos: *p, uv: [p[0] + p[1], p[2]], normal, extra: vec![0] }).collect(), attr: vec![0] }
        };
        faces_from_corners(&rings.iter().map(poly).collect::<Vec<_>>(), "test").unwrap()
    }

    fn moved(m: &Arc<Mesh>, points: &[Vec3], by: Vec3) -> MoveElementsFacesResult {
        let o = MoveOptions { clip: vec![], uv: MoveElementsOptionsUv::Keep, falloff: None };
        let r = move_elements_faces(m, &MeshElements::Points { points: points.to_vec() }, &translation(&by), &o, "test").unwrap_or_else(|e| panic!("{}", e.message));
        assert!(open_edges(&r.faces).is_empty(), "open at {:?}", open_edges(&r.faces).iter().map(|e| [e.a, e.b]).collect::<Vec<_>>());
        assert_eq!(stale_normal_corners(&r.faces).unwrap(), 0.0);
        r
    }

    fn has(m: &Arc<Mesh>, p: Vec3) -> bool {
        m.shape.pos.view().iter().any(|q| distance(q, &p) < 1e-9)
    }

    #[test]
    fn a_corner_on_a_moved_edge_goes_along() {
        let m = halved();
        assert_eq!((on_edges(welded_view(&m)).len(), open_edges(&m).len()), (2, 0));
        // Both ends of the front's upper edge, then one of them.
        let r = moved(&m, &[[0.0, 0.0, 4.0], [4.0, 0.0, 4.0]], [0.0, -1.0, 1.0]);
        assert_eq!((r.moved, r.along, r.joined, r.moves.len()), (2.0, 1, 0, 3));
        assert!(has(&r.faces, [2.0, -1.0, 5.0]) && !has(&r.faces, [2.0, 0.0, 4.0]) && has(&r.faces, [2.0, 4.0, 4.0]));
        let r = moved(&m, &[[4.0, 0.0, 4.0]], [0.0, 0.0, 1.0]);
        assert!((r.along, r.joined) == (1, 0) && has(&r.faces, [2.0, 0.0, 4.5]));
    }

    #[test]
    fn a_corner_that_leaves_its_edge_is_joined_to_it_first() {
        let m = halved();
        let r = moved(&m, &[[2.0, 0.0, 4.0]], [0.0, 0.0, 1.0]);
        assert_eq!((r.along, r.joined, on_edges(welded_view(&r.faces)).len()), (0, 1, 1));
        // Half of the lid: one corner of it leaves the middle of an edge in front and one behind.
        let r = moved(&m, &[[0.0, 0.0, 4.0], [2.0, 0.0, 4.0], [2.0, 4.0, 4.0], [0.0, 4.0, 4.0]], [0.0, 0.0, 1.0]);
        assert_eq!((r.along, r.joined, on_edges(welded_view(&r.faces)).len()), (0, 2, 0));
    }

    fn sheet(tris: &[[Vec3; 3]]) -> Arc<Mesh> {
        let poly = |r: &[Vec3; 3]| Poly { corners: r.iter().map(|p| Corner { pos: *p, uv: [p[0], p[1]], normal: [0.0, 0.0, 1.0], extra: vec![0] }).collect(), attr: vec![0] };
        faces_from_corners(&tris.iter().map(poly).collect::<Vec<_>>(), "test").unwrap()
    }

    #[test]
    fn two_short_edges_side_by_side_dont_have_each_others_ends_on_them() {
        // Their ends are 0.0009 ft apart, so each is that near to the other's edge.
        for long in [0.002, 0.01, 0.03, 0.06] {
            let (a, b, c) = ([0.0; 3], [long, 0.0, 0.0], [f64::sqrt(long * long - 8.1e-7), 9e-4, 0.0]);
            let m = sheet(&[[a, b, [0.0, -4.0, 0.0]], [a, [0.0, 4.0, 0.0], c]]);
            assert!(on_edges(welded_view(&m)).is_empty(), "{long}");
            let o = MoveOptions { clip: vec![], uv: MoveElementsOptionsUv::Keep, falloff: None };
            let r = move_elements_faces(&m, &MeshElements::Points { points: vec![b, c] }, &translation(&[0.0, 0.0, 1.0]), &o, "test").unwrap_or_else(|e| panic!("{}", e.message));
            assert_eq!((r.joined, r.faces.faces()), (0, 2));
        }
    }

    #[test]
    fn the_tip_of_a_needle_isnt_on_its_own_long_side() {
        let tip = [2.0, 0.0005, 0.0];
        let m = sheet(&[[[0.0; 3], [4.0, 0.0, 0.0], tip]]);
        let o = MoveOptions { clip: vec![], uv: MoveElementsOptionsUv::Keep, falloff: None };
        let r = move_elements_faces(&m, &MeshElements::Points { points: vec![tip] }, &translation(&[0.0, 1.0, 0.0]), &o, "test").unwrap_or_else(|e| panic!("{}", e.message));
        assert!((r.joined, r.faces.faces()) == (0, 1) && has(&r.faces, [2.0, 1.0005, 0.0]));
    }

    #[test]
    fn what_goes_with_its_edge_and_what_only_touches_one_is_left_alone() {
        let m = halved();
        let all: Vec<Vec3> = welded_view(&m).m.pos.clone();
        let r = moved(&m, &all, [1.0, 2.0, 3.0]);
        assert_eq!((r.along, r.joined, r.faces.faces()), (0, 0, m.faces()));
        // Away from the edges the corners lie on nothing is asked of them.
        let r = moved(&m, &[[0.0, 0.0, 0.0]], [0.0, 0.0, -1.0]);
        assert_eq!((r.along, r.joined), (0, 0));
        // A flag that stands on the middle of a sheet's edge with its tip alone.
        let two = sheet(&[[[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0]], [[2.0, 0.0, 0.0], [1.0, -2.0, 0.0], [3.0, -2.0, 0.0]]]);
        assert!(on_edges(welded_view(&two)).is_empty());
    }
}
