// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The game designer's Unwrap by Face and Unwrap Edges, ported number for number (texture/edges-uv.ts): each face on its
//! own plane frame, and By Facing followed by the pass that slides each neighbor across a shared edge so the texture runs
//! on. The Effects layer's EffectUnwrapByFace and EffectUnwrapEdges (OpenShoresMain@1c4a45c
//! src/lib/math/auscface.cpp:6280-6287, :6363-6448, called from DaDesigner::EffectUnwrap, OpenShoresMain@1c4a45c
//! src/lib/atom/entities/design/dadesigner.cpp:4263) are the same numbers on the effect UVs: AuScTri::EffectProject is
//! TextureProject's math (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:913-925 against :778-790), and EffectMove
//! TextureMove's. So each function here gives one layer's UVs and the caller writes them to the base or the effect UVs.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::format::clamp::FaceOf;
use crate::format::errors::SohError;
use crate::geometry::rasterise::{fuzzy_eq, FUZZ};
use crate::js::jsnum::fround;
use crate::planned::Makers;
use crate::texture::game_projections::{arc_tangent2_d, check_size, game_face_normal, polar_incline, FrameOptions};
use crate::vec3::{sub, Segment, Vec2, Vec3};
use std::f64::consts::PI;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// AuScFaceList::TextureUnwrapByFace (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:5909-5916): every picked face by
/// AuScFace::TextureUnwrap (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:1619-1659), the plane frame of its own
/// FacePlane, flipped and turned to grid axis `align_axis` exactly as By Facing frames its reference face
/// (game_projections.rs facing_frame_uv), `size_ft` feet a repeat. Each face is an island of its own. `grid` is the
/// designer's grid plane, as facing_frame_uv takes it.
pub fn by_face_uv(faces: &[FaceOf<'_>], size_ft: f64, o: &FrameOptions) -> Result<Vec<Vec<Vec2>>, SohError> {
    check_size("byFaceUV", size_ft)?;
    // One face at a time, so no angle is compared (180: a face's normal against itself can read a hair off 0).
    faces.iter().map(|f| Ok(o.frame_uv(&[*f], size_ft, 180.0)?.swap_remove(0))).collect()
}

/// The face's EdgeSegments, in the game's order: a triangle's V0-V1, V1-V2, V2-V0 (OpenShoresMain@1c4a45c
/// src/lib/math/auscface.h:2410-2415); a quad's Tri1 V0-V1, V1-V2, then Tri2 V0-V1, V1-V2 (:2692-2698); a polygon's
/// stored m_Edges (:3017-3020), as the file keeps them.
pub fn edge_segments((m, f): FaceOf<'_>) -> Vec<Segment> {
    if m.kind(f) == 3 {
        let point = |b: &[u8; 48], at: usize| -> Vec3 { std::array::from_fn(|k| f64::from_le_bytes(std::array::from_fn(|i| b[at + 8 * k + i]))) };
        return m.face_edges(f).iter().map(|b| Segment { a: point(b, 0), b: point(b, 24) }).collect();
    }
    let mut tris = m.shape.pos.view().tris_of(m.tris(f));
    let seg = |a: &Vec3, b: &Vec3| Segment { a: *a, b: *b };
    match (tris.next(), tris.next()) {
        (Some(t1), Some(t2)) if m.kind(f) == 2 => vec![seg(t1[0], t1[1]), seg(t1[1], t1[2]), seg(t2[0], t2[1]), seg(t2[1], t2[2])],
        (Some(t), _) => vec![seg(t[0], t[1]), seg(t[1], t[2]), seg(t[2], t[0])],
        _ => vec![],
    }
}

/// A face as the pass reads it: its corners' places, its edge list, and which of its edges may join.
struct Sided {
    corners: Vec<Vec3>,
    edges: Vec<Segment>,
    keep: Vec<bool>,
}

impl Sided {
    /// AuScFacePolygon::VertexAt (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:3880-3897): the first corner, in tris
    /// order, fuzzily at `p`.
    fn vertex_at(&self, p: &Vec3) -> Option<usize> {
        self.corners.iter().position(|c| fuzzy_eq(c, p))
    }
}

/// AuScFace::CommonEdgeVertices (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:1701-1727): the first of `a`'s edge
/// segments that `b` has too (either way round, fuzzily: AuSegment::IsSegment), as `a`'s two corners there (by
/// VertexAt); null when they share none.
fn common_edge(a: &Sided, b: &Sided) -> Option<[Option<usize>; 2]> {
    let same = |s: &Segment, o: &Segment| (fuzzy_eq(&o.a, &s.a) && fuzzy_eq(&o.b, &s.b)) || (fuzzy_eq(&o.a, &s.b) && fuzzy_eq(&o.b, &s.a));
    let (s, _) = a.edges.iter().zip(&a.keep).find(|(s, keep)| **keep && b.edges.iter().any(|o| same(s, o)))?;
    Some([a.vertex_at(&s.a), a.vertex_at(&s.b)])
}

/// Which of a reference face's edge segments may join (its normal `n`): all for Edges; Horizontal's and Vertical's filters.
type EdgeKeep = fn(&Segment, &Vec3) -> bool;

/// The face is flat: its normal fuzzily (0, 0, 1) or (0, 0, -1), AuPoint::FuzzyEquals.
fn is_flat(n: &Vec3) -> bool {
    fuzzy_eq(n, &[0.0, 0.0, 1.0]) || fuzzy_eq(n, &[0.0, 0.0, -1.0])
}

/// AuScFace::CommonEdgeVerticesHorizontal's filter (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:1729-1777): only
/// edges making a horizontal connection join. On a flat face an edge whose ZRotation's size is under π/4 or over 3π/4
/// (running along x) is skipped; on any other face an edge whose PolarIncline's size is under π/4 (near level).
fn horizontal_keep(s: &Segment, n: &Vec3) -> bool {
    let e = sub(&s.b, &s.a);
    if is_flat(n) {
        let zrot = arc_tangent2_d(e[0], e[1]).abs();
        return !(zrot < PI / 4.0 || zrot > (PI * 3.0) / 4.0);
    }
    !(polar_incline(&e).abs() < PI / 4.0)
}

/// AuScFace::CommonEdgeVerticesVertical's filter (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:1779-1827): only
/// edges making a vertical connection join. On a flat face an edge whose ZRotation's size is from π/4 to 3π/4 (running
/// along y) is skipped; on any other face an edge whose PolarIncline's size is π/4 or more (steep).
fn vertical_keep(s: &Segment, n: &Vec3) -> bool {
    let e = sub(&s.b, &s.a);
    if is_flat(n) {
        let zrot = arc_tangent2_d(e[0], e[1]).abs();
        return !(PI / 4.0..=(PI * 3.0) / 4.0).contains(&zrot);
    }
    !(polar_incline(&e).abs() >= PI / 4.0)
}

/// The Edges pass of AuScFaceList::TextureUnwrapEdges (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:6000-6077) over
/// the By Facing UVs `uv`, with the faces where the design has them (By Facing has moved them back from the grid plane
/// by then, OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:5989, so Horizontally's and Vertically's filters read the
/// design's own axes whatever the plane): from the first face not done, each next face not done that shares an edge with
/// the last one done, whose UV offset across that edge (theirs less ours) is the same at both ends (fuzzily), is slid by
/// that offset as floats (AuScTri::TextureMove, OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:827-842) and becomes
/// the reference; a face with no such neighbor starts again from the next face not done. `sign` is the slide's
/// direction: the game slides by +offset (theirs less ours, added to theirs), which doubles the break rather than
/// closing it; -1 closes it.
fn edges_pass(faces: &[FaceOf<'_>], mut out: Vec<Vec<Vec2>>, sign: f64, keep: Option<EdgeKeep>) -> Vec<Vec<Vec2>> {
    let sided: Vec<Sided> = faces
        .iter()
        .map(|(m, f)| {
            let edges = edge_segments((m, *f));
            let n = game_face_normal((m, *f));
            Sided { corners: m.shape.pos.view().iter_of(m.corners(*f)).copied().collect(), keep: edges.iter().map(|s| keep.is_none_or(|k| k(s, &n))).collect(), edges }
        })
        .collect();
    let mut done = vec![false; faces.len()];
    // The face slid last. From it the pass goes on to the first of its neighbors that isn't done; when there is none, it
    // starts again from the first face that isn't.
    let mut from: Option<usize> = None;
    loop {
        let fi = match from {
            Some(fi) => fi,
            None => {
                let Some(fi) = done.iter().position(|d| !d) else { return out };
                done[fi] = true;
                fi
            }
        };
        from = (0..faces.len()).filter(|j| !done[*j]).find_map(|j| {
            let [Some(c1), Some(c2)] = common_edge(&sided[fi], &sided[j])? else { return None };
            let (o1, o2) = (sided[j].vertex_at(&sided[fi].corners[c1])?, sided[j].vertex_at(&sided[fi].corners[c2])?);
            // A face by Facing couldn't lay (game_projections.rs) has nothing to run on from, or to.
            if out[fi].is_empty() || out[j].is_empty() {
                return None;
            }
            let gap = |o: usize, c: usize| [out[j][o][0] - out[fi][c][0], out[j][o][1] - out[fi][c][1]];
            let (t1, t2) = (gap(o1, c1), gap(o2, c2));
            let one = (t1[0] - t2[0]).abs() <= FUZZ && (t1[1] - t2[1]).abs() <= FUZZ;
            one.then_some((j, t1))
        })
        .map(|(j, t1)| {
            let (mx, my) = (fround(t1[0]) * sign, fround(t1[1]) * sign);
            for p in &mut out[j] {
                *p = [fround(p[0] + mx), fround(p[1] + my)];
            }
            done[j] = true;
            j
        });
    }
}

fn unwrap(what: &str, faces: &[FaceOf<'_>], size_ft: f64, o: &FrameOptions, sign: f64, keep: Option<EdgeKeep>) -> Result<Vec<Vec<Vec2>>, SohError> {
    check_size(what, size_ft)?;
    Ok(edges_pass(faces, o.frame_uv(faces, size_ft, o.angle_tol_deg.unwrap_or(2.0))?, sign, keep))
}

/// Unwrap Edges as Drydock lays it (Surface B Task 1): AuScFaceList::TextureUnwrapEdges (OpenShoresMain@1c4a45c
/// src/lib/math/auscface.cpp:5992-6077), By Facing (facing_frame_uv, within `angle_tol_deg`, the dialog's 2 degrees,
/// framed to grid axis `align_axis`) and then the Edges pass, ported number for number except for the slide's direction:
/// the game adds the offset where it means to take it away (its own comment: "Adjust textures so they continue from one
/// face to the next"), so the break doubles; here it closes, and the texture runs on across each joined edge.
/// gameEdgesUV keeps the game's direction. No stretch is solved.
pub fn edges_uv(faces: &[FaceOf<'_>], size_ft: f64, o: &FrameOptions) -> Result<Vec<Vec<Vec2>>, SohError> {
    unwrap("edgesUV", faces, size_ft, o, -1.0, None)
}

/// AuScFaceList::TextureUnwrapEdges exactly as the game runs it, the slide by +offset included (see edges_uv): for
/// parity.
pub fn game_edges_uv(faces: &[FaceOf<'_>], size_ft: f64, o: &FrameOptions) -> Result<Vec<Vec<Vec2>>, SohError> {
    unwrap("gameEdgesUV", faces, size_ft, o, 1.0, None)
}

/// Unwrap by Edges Horizontally as Drydock lays it: AuScFaceList::TextureUnwrapHorizontal (OpenShoresMain@1c4a45c
/// src/lib/math/auscface.cpp:6079-6164), By Facing and then the Edges pass across only the edges that make a horizontal
/// connection (CommonEdgeVerticesHorizontal, OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:1729-1777: steep edges of
/// a wall, edges running along y on a flat face), so the texture runs on round a ring of walls and not up them. Ported
/// number for number but for the slide's direction, fixed as edges_uv's is (the game's own: gameHorizontalUV).
pub fn horizontal_uv(faces: &[FaceOf<'_>], size_ft: f64, o: &FrameOptions) -> Result<Vec<Vec<Vec2>>, SohError> {
    unwrap("horizontalUV", faces, size_ft, o, -1.0, Some(horizontal_keep))
}

/// Unwrap by Edges Vertically as Drydock lays it: AuScFaceList::TextureUnwrapVertical (OpenShoresMain@1c4a45c
/// src/lib/math/auscface.cpp:6166-6251), By Facing and then the Edges pass across only the edges that make a vertical
/// connection (CommonEdgeVerticesVertical, OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:1779-1827: near-level edges
/// of a wall, edges running along x on a flat face), so the texture runs on up a stack of faces. The slide's direction
/// fixed as edges_uv's (the game's own: gameVerticalUV).
pub fn vertical_uv(faces: &[FaceOf<'_>], size_ft: f64, o: &FrameOptions) -> Result<Vec<Vec<Vec2>>, SohError> {
    unwrap("verticalUV", faces, size_ft, o, -1.0, Some(vertical_keep))
}

/// AuScFaceList::TextureUnwrapHorizontal exactly as the game runs it, the slide by +offset included: for parity.
pub fn game_horizontal_uv(faces: &[FaceOf<'_>], size_ft: f64, o: &FrameOptions) -> Result<Vec<Vec<Vec2>>, SohError> {
    unwrap("gameHorizontalUV", faces, size_ft, o, 1.0, Some(horizontal_keep))
}

/// AuScFaceList::TextureUnwrapVertical exactly as the game runs it, the slide by +offset included: for parity.
pub fn game_vertical_uv(faces: &[FaceOf<'_>], size_ft: f64, o: &FrameOptions) -> Result<Vec<Vec<Vec2>>, SohError> {
    unwrap("gameVerticalUV", faces, size_ft, o, 1.0, Some(vertical_keep))
}
