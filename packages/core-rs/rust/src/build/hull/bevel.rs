// SPDX-License-Identifier: MIT
//! Bevel on a finished mesh: a round or flat strip in place of each picked edge, every edge and corner made in one way. Nothing
//! here is ported from the game, whose designer has no bevel. Units are feet.
//!
//! **What comes out.** Every picked edge between two faces that bend gets a strip that begins and ends `width` from the edge,
//! measured over the surface on either side. Where a place holds less, the strip is narrower there and wide again after it, evenly;
//! a tight place costs nothing elsewhere. Corners of any number of edges are closed: rounded, else domed, else flat. A strip that
//! ends where its edge goes on, or before an edge of three faces, runs out to a point. Where there is truly no room the edge stays
//! sharp, and is named. An open part gets no new openings and a closed one stays closed. How it is made: bevel/one.rs.
//!
//! **What stays.** Faces the bevel doesn't reach come back as they were. Paint, texture places, light and faces joined to one are kept
//! on both sides of every seam.
//!
//! **What it tells** (Bevelled::note): edges that are narrower or in fewer segments than asked for, the narrowest spot, corners closed
//! flat, and edges that stay sharp, each with a place. The app reads these words (hull-tools.ts, bevelTold), so both change together.
//!
//! This file is the bevel's front: bevel_as and bevel_faces. select.rs chooses the edges (by name, or by angle within a box),
//! common.rs holds the options and what the others share.

// Of the older bevel, apart.rs and over.rs with what they call, only what tells of edges is still in use.
#[allow(dead_code)]
pub(crate) mod apart;
#[cfg(test)]
mod apart_cases;
pub mod checks;
pub mod common;
pub mod corners;
pub mod cut;
#[cfg(test)]
mod ends_cases;
mod needles;
pub(crate) mod one;
#[cfg(test)]
mod one_cases;
#[allow(dead_code)]
pub(crate) mod over;
#[cfg(test)]
mod over_cases;
pub mod plan;
pub mod select;
pub(crate) mod sound;
pub mod strips;

pub use crate::build::hull::bevel::common::{BevelOptions, MAX_BEVEL_SEGMENTS};
pub use crate::build::hull::bevel::select::{EdgeSelector, check_edge_selector, select_edges};

use crate::build::hull::bevel::apart::Narrowed;
use crate::build::hull::bevel::checks::{BevelWithInfo, bevel_with, corner_hint, most_added};
use crate::build::hull::bevel::common::{bevel_options, checked};
use crate::build::hull::bevel::over::{Crisp, crisp_text};
use crate::build::hull::frames::point_text as at;
use crate::build::hull::kernel::{HullMesh, to_mesh};
use crate::build::hull::push_pull::metres;
use crate::build::hull::refusal::{Caught, Stop};
use crate::build::hull::surface_walk::key_of;
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangles as triangles_text};
use crate::format::errors::SohError;
use crate::js::jsnum::{to_js_string, to_locale_en_us};
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The older bevel, which nothing in Drydock calls any more.
pub fn bevel_mesh(m: &Arc<HullMesh>, edges: &[[u32; 2]], opts: &BevelOptions, what: &str, info: Option<&mut BevelWithInfo>) -> Result<HullMesh, Stop> {
    let o = checked(opts, what)?;
    match bevel_with(m, edges, &o, what, info) {
        Err(Stop::Caught(c)) => match *c {
            Caught::Corner { said, v } => Err(SohError::new(format!("{}; {}", said.message, corner_hint(m, edges, &o, v, what)?)).into()),
            c => Err(c.into()),
        },
        r => r,
    }
}

/// How many times MAX_SHAPE_TRIANGLES a bevel may at most add, counted before building (most_added), for it to be tried.
const TRY_UP_TO: f64 = 4.0;

/// What bevel_as made: the faces, how many edges were bevelled, the segment count used (1 for a chamfer), and the triangles added.
#[derive(Clone)]
pub struct Bevelled {
    pub faces: Arc<Mesh>,
    pub edges: u32,
    pub segments: f64,
    pub added: f64,
    /// The width: the one asked for, or where every edge is narrower and all have the same narrowest width, that.
    pub width: f64,
    /// The edges that are nowhere as wide as asked for, by their narrowest place, or in fewer segments. Each edge is told once: here, by
    /// `least`, or in `crisp` where a part of it stays sharp.
    pub(crate) narrowed: Vec<Narrowed>,
    /// The narrowest place of the others, which narrow only here and there.
    pub(crate) least: Option<(f64, Vec3)>,
    /// At how many places they do, that one among them.
    pub(crate) narrow: u32,
    /// The edges asked for that stay crisp.
    pub(crate) crisp: Vec<Crisp>,
    /// Where a corner is closed flat that was to be round.
    pub(crate) flat: Vec<Vec3>,
}

impl Bevelled {
    /// Where it is narrower than asked for or in fewer segments, the corners it closed flat, and the edges it leaves crisp, for the user.
    pub(crate) fn note(&self) -> Option<String> {
        let more = match self.narrow {
            0 | 1 => String::new(),
            2 => ", and narrows at 1 more place".to_owned(),
            n => format!(", and narrows at {} more places", n - 1),
        };
        let least = self.least.map(|(ft, p)| format!("it narrows to {} near {}{more}", metres(ft, None), at(&p)));
        let said: Vec<String> = [narrowed_text(&self.narrowed, self.edges), least, flat_text(&self.flat), crisp_text(&self.crisp)].into_iter().flatten().collect();
        (!said.is_empty()).then(|| said.join("; "))
    }
}

/// The corners closed flat in words, the first few by place; None where there are none.
fn flat_text(l: &[Vec3]) -> Option<String> {
    const SHOWN: usize = 4;
    let mut said: Vec<String> = l.iter().take(SHOWN).map(at).collect();
    if l.len() > SHOWN {
        said.push(format!("{} more", l.len() - SHOWN));
    }
    (!said.is_empty()).then(|| format!("closed flat at {}", said.join(", ")))
}

/// The edges made narrower, or in fewer segments, in words, the narrowest few by place; None where there are none.
fn narrowed_text(l: &[Narrowed], edges: u32) -> Option<String> {
    const SHOWN: usize = 4;
    let one = |x: &Narrowed| {
        let which = if x.edges == edges { "the bevel is".to_owned() } else if x.edges == 1 { "1 edge is".to_owned() } else { format!("{} edges are", x.edges) };
        match x.segments {
            Some(n) => format!("{which} in {} segments, as more would leave slivers at {}", to_js_string(n), at(&x.at)),
            None => format!("{which} {} wide at the narrowest, as there is no room for more at {}", metres(x.ft, None), at(&x.at)),
        }
    };
    let mut by_width: Vec<&Narrowed> = l.iter().collect();
    by_width.sort_by(|a, b| a.ft.total_cmp(&b.ft));
    let mut said: Vec<String> = by_width.into_iter().take(SHOWN).map(one).collect();
    if l.len() > SHOWN {
        said.push(format!("{} more places are narrower or in fewer segments", l.len() - SHOWN));
    }
    (!said.is_empty()).then(|| said.join("; "))
}

/// `faces` (one part's mesh) with the edges `sel` picks bevelled, `opts.width` wide on either side; faces it doesn't reach come back
/// as they were. `others` (0 when left out) is how many triangles the rest of the design has. Refused, with `what` first: as
/// select_edges refuses; where none of the edges can be bevelled, saying why, or with the widest that fits; and where the design would have more
/// than MAX_SHAPE_TRIANGLES. A bevel whose count at most (most_added) is more than TRY_UP_TO times that isn't built at all.
pub fn bevel_as(faces: &Arc<Mesh>, sel: &EdgeSelector, opts: &BevelOptions, what: &str, others: Option<f64>) -> Result<Bevelled, Stop> {
    let others = others.unwrap_or(0.0);
    let o = checked(opts, what)?;
    let m = to_mesh(faces);
    let ids = select_edges(&m, sel, what)?;
    let less = if o.round { "; round the edges in fewer segments, or bevel fewer of them" } else { "; bevel fewer edges" };
    let most = most_added(&m, &ids, &o);
    if most.tris > TRY_UP_TO * max_shape_triangles() {
        let edges = ids.iter().map(|e| key_of(e[0], e[1])).collect::<HashSet<_>>().len();
        return Err(SohError::new(format!(
            "{what}: the bevel of {} could add up to {}, more than four times Drydock's safety limit of {} triangles, so it isn't built{less}",
            if edges == 1 { "1 edge".to_string() } else { format!("{edges} edges") },
            triangles_text(most.tris),
            to_locale_en_us(max_shape_triangles(), 0, 3)
        ))
        .into());
    }
    let Some(x) = one::bevel_one(faces, &m, &ids, &o, what)? else { return Err(SohError::new(format!("{what}: these edges can't be beveled")).into()) };
    let tris = x.faces.corners_len() as f64 / 3.0;
    if others + tris > max_shape_triangles() {
        return Err(over_budget(what, &format!("the bevel would leave the design with {}", triangles_text(others + tris)), Some(less), None).into());
    }
    let width = match &x.narrowed[..] {
        [n] if n.edges == x.edges => n.ft,
        _ => o.width,
    };
    Ok(Bevelled { faces: x.faces, edges: x.edges, segments: x.segments, added: tris - m.tris.len() as f64, width, narrowed: x.narrowed, least: x.least, narrow: x.narrow, crisp: x.crisp, flat: x.flat })
}

/// `faces` (one part's mesh) with the edges `edges` picks bevelled (see EdgeSelector), as bevel_as does with `opts`
/// ({ width, segments?, profile? }); faces it doesn't reach come back as they were. `what` begins each refusal.
pub fn bevel_faces(faces: &Arc<Mesh>, edges: &EdgeSelector, opts: &BevelOptions, what: &str) -> Result<Arc<Mesh>, Stop> {
    Ok(bevel_as(faces, edges, opts, what, None)?.faces)
}

/// The options checked, for an edit made ahead of running: bevel_as's own check (names, width, segments, profile).
pub fn check_bevel_options(opts: &Value, what: &str) -> Result<(), SohError> {
    bevel_options(opts, what).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::bevel::over::CrispWhy;
    use crate::build::hull::faces::{faces_of, tests::joined};
    use crate::build::hull::kernel::{faces_from_corners, signed_volume, Corner, Poly};
    use crate::build::hull::select::EdgeRef;
    use crate::build::hull::slice::{slice_faces, Plane, SliceOptions};
    use crate::build::hull::welded_view::welded_view;
    use crate::format::build::box_faces;
    use crate::mesh::MeshBuilder;
    use crate::vec3::{newell, unit_recip, Vec3};

    /// Word for word what the app's status bar reads (tool-handles.test.ts has the same note).
    #[test]
    fn a_note_tells_the_narrow_edges_the_narrow_spots_the_flat_corners_and_what_stays_sharp() {
        let narrow = |ft: f64, edges: u32, segments: Option<f64>, x: f64| Narrowed { at: [x, 2.0, 3.0], edges, ft, segments };
        let crisp = |x: f64, why: CrispWhy| Crisp { at: [x, 0.0, 1.0], length_ft: 1.0, why };
        let mut b = Bevelled {
            faces: box_faces(&[0.0; 3], &[1.0; 3]),
            edges: 9,
            segments: 5.0,
            added: 0.0,
            width: 0.5,
            narrowed: vec![narrow(0.5, 2, Some(3.0), 7.0), narrow(0.223, 1, None, 4.0), narrow(0.1575, 14, None, 1.0)],
            least: Some((0.04, [8.0, 0.0, 0.0])),
            narrow: 3,
            crisp: vec![crisp(0.0, CrispWhy::NoRoom), crisp(5.0, CrispWhy::Place), crisp(6.0, CrispWhy::Short)],
            flat: (0..5).map(|k| [f64::from(k), 1.0, 0.0]).collect(),
        };
        assert_eq!(b.note().unwrap(), "14 edges are 4.8 cm wide at the narrowest, as there is no room for more at (1.0, 2.0, 3.0); \
            1 edge is 6.8 cm wide at the narrowest, as there is no room for more at (4.0, 2.0, 3.0); 2 edges are in 3 segments, as more would leave slivers at (7.0, 2.0, 3.0); \
            it narrows to 1.2 cm near (8.0, 0.0, 0.0), and narrows at 2 more places; \
            closed flat at (0.0, 1.0, 0.0), (1.0, 1.0, 0.0), (2.0, 1.0, 0.0), (3.0, 1.0, 0.0), 1 more; \
            left crisp: 1 ft of the edge at (0.0, 0.0, 1.0), with no room for the width; the edge at (5.0, 0.0, 1.0), 1 ft long, where the faces beside it or at its end can't take it; \
            the edge at (6.0, 0.0, 1.0), 1 ft long and too short for the width");
        // One made as asked for has none.
        (b.narrowed, b.least, b.narrow, b.crisp, b.flat) = (vec![], None, 0, vec![], vec![]);
        assert_eq!(b.note(), None);
    }

    #[test]
    fn a_face_stored_as_a_fan_stays_one_face_without_its_inner_point() {
        // A box 4 by 4 by 2 whose top is a fan about a point near the bevelled edge.
        let (a, b, c, d) = ([0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [0.0, 4.0, 0.0]);
        let up = |p: Vec3| [p[0], p[1], 2.0];
        let (e, f, g, h, mid) = (up(a), up(b), up(c), up(d), [1.0, 0.3, 2.0]);
        let sides = [vec![d, c, b, a], vec![a, b, f, e], vec![b, c, g, f], vec![c, d, h, g], vec![d, a, e, h]];
        let top = [vec![e, f, mid], vec![f, g, mid], vec![g, h, mid], vec![h, e, mid]];
        let poly = |ps: &Vec<Vec3>| {
            let normal = unit_recip(&newell(ps));
            Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: [p[0] / 4.0, p[1] / 4.0], normal, extra: vec![0] }).collect(), attr: vec![0] }
        };
        let loose = faces_from_corners(&sides.iter().chain(&top).map(poly).collect::<Vec<_>>(), "test").unwrap();
        let faces = joined(&loose, &[5, 6, 7, 8]);
        let edge = EdgeSelector::SharperThanDeg { sharper_than_deg: 45.0, within: Some([e, f]) };
        let opts = BevelOptions { width: 0.5, segments: None, profile: Some(common::BevelOptionsProfile::Chamfer) };
        let made = bevel_as(&faces, &edge, &opts, "test", None).ok().unwrap();
        let v = welded_view(&made.faces);
        // The top, the chamfer, the front and the back, the bottom, and two ends of five corners.
        let mut corners: Vec<usize> = faces_of(v).all.iter().map(|f| f.loops[0].len()).collect();
        corners.sort_unstable();
        assert_eq!((made.edges, corners), (1, vec![4, 4, 4, 4, 4, 5, 5]));
        assert_eq!(v.m.tris.len(), 16);
        assert!((signed_volume(&made.faces) - 31.5).abs() < 1e-9);
    }

    #[test]
    fn every_side_of_a_box_is_one_face_after_a_chamfer_of_any_edge() {
        let (lo, hi) = ([0.0; 3], [4.0, 3.0, 2.0]);
        let quads = box_faces(&lo, &hi);
        // The same box of loose triangles, two of which are a side to the user as well.
        let mut b = MeshBuilder::new(12, 12);
        for t in 0..12 {
            (t * 3..t * 3 + 3).for_each(|c| b.corner(*quads.shape.pos.view().at(c), *quads.nrm.view().at(c), quads.uv.at(c), quads.trailer(c)));
            b.face(1, &[0], &[], None);
        }
        let opts = BevelOptions { width: 0.5, segments: None, profile: Some(common::BevelOptionsProfile::Chamfer) };
        for m in [quads.clone(), b.finish(None)] {
            for (k, i) in (0..3).flat_map(|k| (0..4).map(move |i| (k, i))) {
                let mut a = [lo[0], lo[1], lo[2]];
                for (j, bit) in [((k + 1) % 3, 1), ((k + 2) % 3, 2)] {
                    a[j] = if i & bit == 0 { lo[j] } else { hi[j] };
                }
                let mut b = a;
                b[k] = hi[k];
                let made = bevel_faces(&m, &EdgeSelector::Edges { edges: vec![EdgeRef::AB { a, b }] }, &opts, "test").map_err(SohError::from).unwrap();
                let all = &faces_of(welded_view(&made)).all;
                let mut corners: Vec<usize> = all.iter().map(|f| f.loops[0].len()).collect();
                corners.sort_unstable();
                assert_eq!(corners, [4, 4, 4, 4, 4, 5, 5], "the edge from {a:?} to {b:?}");
                // The two ends made again are lit as they lie, straight along the edge.
                for f in all.iter().filter(|f| f.loops[0].len() == 5).flat_map(|f| &f.stored) {
                    assert!(made.corners(*f).all(|c| (made.nrm.view().at(c)[k].abs() - 1.0).abs() < 1e-6));
                }
            }
        }
    }

    /// A plate 4 by 4 and 2 thick with a window 2 by 2 through it, its top and bottom one face each; its top's outer corners and
    /// the window's.
    fn windowed() -> (Arc<Mesh>, [Vec3; 4], [Vec3; 4]) {
        let ring = |r: f64, z: f64| [[-r, -r, z], [r, -r, z], [r, r, z], [-r, r, z]];
        let (a, b, c, d) = (ring(2.0, 0.0), ring(2.0, 2.0), ring(1.0, 0.0), ring(1.0, 2.0));
        let poly = |ps: [Vec3; 4]| {
            let normal = unit_recip(&newell(&ps));
            Poly { corners: ps.map(|pos| Corner { pos, uv: [0.0; 2], normal, extra: vec![0] }).to_vec(), attr: vec![0] }
        };
        let polys: Vec<Poly> = (0..4).map(|k| (k, (k + 1) % 4)).flat_map(|(k, l)| {
            [[a[k], a[l], b[l], b[k]], [c[l], c[k], d[k], d[l]], [b[k], b[l], d[l], d[k]], [a[l], a[k], c[k], c[l]]].map(poly)
        }).collect();
        let m = faces_from_corners(&polys, "test").unwrap();
        (joined(&joined(&m, &[2, 6, 10, 14]), &[3, 7, 11, 15]), b, d)
    }

    fn chamfered(m: &Arc<Mesh>, rim: &[Vec3; 4], width: f64) -> Result<Arc<Mesh>, SohError> {
        let edges = (0..4).map(|k| EdgeRef::AB { a: rim[k], b: rim[(k + 1) % 4] }).collect();
        let opts = BevelOptions { width, segments: None, profile: Some(common::BevelOptionsProfile::Chamfer) };
        bevel_faces(m, &EdgeSelector::Edges { edges }, &opts, "test").map_err(SohError::from)
    }

    /// The corners of each loop of each face with a hole.
    fn holed(m: &Arc<Mesh>) -> Vec<Vec<usize>> {
        faces_of(welded_view(m)).all.iter().filter(|f| f.loops.len() > 1).map(|f| f.loops.iter().map(Vec::len).collect()).collect()
    }

    #[test]
    fn a_plate_with_a_window_is_bevelled_at_either_rim() {
        let (m, outer, window) = windowed();
        // What a chamfer takes of the outer rim: a slab of the plate's size less a frustum. At the window's, the other way round.
        let frustum = |a: f64, b: f64| 0.25 / 3.0 * (a * a + b * b + a * b);
        for (rim, less) in [(outer, 0.25 * 16.0 - frustum(4.0, 3.5)), (window, frustum(2.0, 2.5) - 0.25 * 4.0)] {
            let made = chamfered(&m, &rim, 0.25).unwrap();
            assert_eq!(holed(&made), [[4, 4], [4, 4]]);
            assert!((signed_volume(&made) - (24.0 - less)).abs() < 1e-9);
        }
        // 1 ft from one to the other: wider, each is as wide as there is room for; and far wider, refused with that width.
        for rim in [outer, window] {
            assert_eq!(holed(&chamfered(&m, &rim, 1.5).unwrap()).len(), 2);
            let said = chamfered(&m, &rim, 25.0).err().unwrap().message;
            assert!(said.contains("the widest that fits is"), "{said}");
        }
    }

    #[test]
    fn a_sliced_tubes_cap_is_bevelled() {
        let (m, ..) = windowed();
        let cut = slice_faces(&m, &Plane { point: [0.0, 0.0, 1.0], normal: [0.0, 0.0, 1.0] }, &SliceOptions::default()).ok().unwrap().faces;
        let rim = [[-2.0, -2.0, 1.0], [2.0, -2.0, 1.0], [2.0, 2.0, 1.0], [-2.0, 2.0, 1.0]];
        let made = chamfered(&cut, &rim, 0.25).unwrap();
        assert_eq!(holed(&made), [[4, 4], [4, 4]]);
    }
}
