// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Shape diagnostics (checks/diagnostics-shape.ts): corner normals the client lights from behind, corner normals far from the
//! ones their surface gives (normals-stale), faces the game drops as collapsed, T-junctions in hulls, sliver triangles, void shells
//! whose inner faces make the game's inside test misread them, ragged seams and shading lines (seam_lines.rs), and the triangle
//! budget. All are notes: source 'designer', `shown_by_game` false, never blocking Finalize. Each kind is one note for the whole design naming the parts, so a design with
//! hundreds of such faces gets one line, not hundreds. They describe what the game will do with the geometry, not how it was made:
//! odd-looking geometry in a community design is often deliberate. Game-source citations are to the official repo,
//! OpenShoresMain@5972fc2. Units are feet.

use crate::build::hull::frames::point_text as at;
use crate::build::hull::kernel::to_mesh;
use crate::build::hull::thin::{is_thin, FlatFaces};
use crate::checks::data::MAX_MEMORY_BYTES;
use crate::checks::memory::{estimate_memory_usage, JIG_TYPES, QUAD_FACE_BYTES, TRI_FACE_BYTES};
use crate::checks::problem::{designer, Problem, Severity};
use crate::checks::seam_lines::{seam_lines, Seam, SeamLines};
use crate::format::design::{Design, DesignType};
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::*;
use crate::format::parts::{part_type_name, Part, PartBody, PartId, BIT_OMIT};
use crate::geometry::obstruction::live_parts;
use crate::geometry::rasterise::{fuzzy_eq, tri_collapsed, FUZZ};
use crate::geometry::relight::{behind_dot, stale_corners, STALE_DEG};
use crate::geometry::voids::{vertical_crossings, welded_open_edges, WeldedOpenEdgesOpts};
use crate::js::jsmath::hypot3;
use crate::js::jsnum::{js_max, js_min, js_round, to_js_string, to_locale_en_us, to_precision};
use crate::mesh::Mesh;
use crate::model::state_parts::LIFT_ROOM_VOID;
use crate::vec3::{add, dot, length, scale, sub, Segment, Vec3};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Every id shape_diagnostics emits.
pub const SHAPE_DIAGNOSTIC_IDS: [&str; 12] = [
    "normal-against-facing",
    "normals-stale",
    "degenerate-faces",
    "hull-t-junctions",
    "sliver-faces",
    "void-shell-open",
    "inconsistent-winding",
    "ragged-seam",
    "thin-wedges",
    "flat-bands",
    "light-breaks",
    "triangle-budget",
];

/// A triangle whose shortest altitude (twice its area over its longest edge) is below this is a sliver, in feet. A choice: the game
/// has no such threshold; it only drops triangles that are collapsed outright (two corners within FUZZ, 1e-5 ft, or exactly
/// collinear: AuScTri::Collapsed, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:487-500). 0.01 ft is about 3 mm, far below
/// anything a player can see or select.
pub const SLIVER_ALTITUDE_FT: f64 = 0.01;
/// A sliver is also thin for its size: its longest edge more than this many times its shortest altitude. A choice, on the
/// calibration: a small triangle of good shape, such as the 0.04 ft rim of a screen plate or a finely modeled fitting, is not thin,
/// and nothing about it shades or collides oddly. 10 leaves a sharpest corner of about 6 to 11 degrees.
pub const SLIVER_ASPECT: f64 = 10.0;
/// How far off an edge's line a corner may be and still lie on it, for hull-t-junctions, in feet. The same 1e-3 ft the closed-shell
/// check pairs T-junctions with (geometry/voids.rs open_edges), so a hull and a void read alike. A choice: the game source has no
/// T-junction test.
pub const T_JUNCTION_TOL_FT: f64 = 1e-3;
/// Where void-shell-open's line through a triangle runs: these weights of its three corners, in plan. A choice: any point strictly
/// inside would do, and one off the middle and off simple fractions keeps clear of the edges of the other triangles of a regular mesh.
const SAMPLE_W: Vec3 = [0.2718281828, 0.3141592654, 1.0 - 0.2718281828 - 0.3141592654];
/// void-shell-open's second line through a triangle, which must agree with the first (a choice, as SAMPLE_W).
const SAMPLE_W2: Vec3 = [0.3819660113, 0.2360679775, 1.0 - 0.3819660113 - 0.2360679775];
/// void-shell-open skips a triangle whose facing's z part is under this (about 0.006 degrees off vertical): a line through its plan,
/// a sliver, runs within rounding of its edges. A choice.
const STEEP_NZ: f64 = 1e-4;
/// At most this many points per note, spread evenly; and the parts named in a note's detail.
const MAX_POINTS: usize = 24;
const MAX_NAMED: usize = 5;

/// What one check found in one part: how many faces, how many corners or triangles or edges, and sample points.
#[derive(Clone)]
pub struct Found {
    pub faces: f64,
    pub count: f64,
    /// At most MAX_POINTS, spread over the part's hits.
    pub points: Vec<Vec3>,
}

/// Whether a triangle of shortest altitude `h` (twice its area over its longest edge) and longest edge `longest`, both in feet, is a
/// sliver by the sliver-faces note: thinner than SLIVER_ALTITUDE_FT, and thin for its size.
pub fn is_sliver(h: f64, longest: f64) -> bool {
    h < SLIVER_ALTITUDE_FT && h * SLIVER_ASPECT < longest
}

// ------------------------------------------------------------------ small helpers

fn num(n: f64) -> String {
    to_locale_en_us(n, 0, 3)
}

fn plural(n: f64, one: &str) -> String {
    format!("{} {one}{}", num(n), if n == 1.0 { "" } else { "s" })
}

/// At most MAX_POINTS of `points`, spread evenly.
pub(crate) fn spread(points: &[Vec3]) -> Vec<Vec3> {
    let k = points.len().min(MAX_POINTS);
    (0..k).map(|i| points[i * points.len() / k]).collect()
}

fn centroid<'a>(ps: impl ExactSizeIterator<Item = &'a Vec3>) -> Vec3 {
    let n = ps.len() as f64;
    scale(&ps.fold([0.0; 3], |s, p| add(&s, p)), 1.0 / js_max(1.0, n))
}

/// Whether a face's stored opacity is 0: the attribute block's has-what byte, then color theme (0x01, u8), texture index (0x02, u8)
/// and opacity (0x04, big-endian f32), as format/geometry.rs decode_face_attr reads it; read in place.
pub(crate) fn invisible(a: &[u8]) -> bool {
    let has = a.first().copied().unwrap_or(0);
    let at = 1 + (has & 0x03).count_ones() as usize;
    has & 0x04 != 0 && a.get(at..).and_then(|b| b.first_chunk::<4>()).is_some_and(|b| f32::from_be_bytes(*b) == 0.0)
}

/// "Hull 12" or 'Hull 12 ("Saucer")', with the type's name as the game's class has it.
fn label(p: &Part) -> String {
    let name = format!("{} {}", part_type_name(p.ty), p.id);
    match p.header.group.as_ref().filter(|g| !g.is_empty()) {
        Some(g) => format!("{name} (\"{}\")", String::from_utf16_lossy(g)),
        None => name,
    }
}

// ------------------------------------------------------------------ per part

/// A part's findings, kept on it: an edit examines again only the parts it made.
pub(crate) struct PartShape {
    lit: Option<Found>,
    /// Corners whose stored normal is far from the one their surface gives (count: corners).
    stale: Option<Found>,
    degenerate: Option<Found>,
    slivers: Option<Found>,
    thinnest: f64,
    t_junctions: Option<Found>,
    /// A void's faces whose vertical line the inside test misreads (faces and count alike).
    shell: Option<Found>,
    /// Shared manifold edges traversed in the same vertex direction by both adjacent faces (count: edges, faces: bordering faces).
    winding: Option<Found>,
    /// Minimum number of flipped face islands bordering inconsistent winding edges.
    winding_islands: u32,
    seams: SeamLines,
}

/// Whether the part's corner normals are checked against facing (choices, made on the calibration). Not for:
/// - single-quad parts (screens, panels, stations, icons and the like). A choice, on two grounds of different strength. The client
///   draws "own texture things" (icons, screens and sketches) with culling off, from both sides (OpenShoresMain@5972fc2
///   src/lib/atom/entities/vehicles/dasc.cpp:17752-17760, 17917-17921); that covers those three only, and the source read doesn't
///   show stations, consoles or posts drawn there. For the rest the ground is the data: the stored normals of these quads on the
///   community designs are often not unit vectors at all (lengths up to 228), so they say nothing about which side is lit;
/// - Room parts: the game's own room tools reverse a room's faces and then its normals again (AuScRoom::MakeExtrusion and the rest,
///   OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:10107-10147), so they leave every room they make with its normals
///   against its facing. Whether that is meant, the source doesn't say, so they are left out rather than flagged on every design;
/// - Lift parts, for the same reason: the lift's generators reverse the faces and then the normals of every state but its room void
///   (AuScLift::MakeExtrusion and the rest, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12685-12724);
/// - barriers and voids, which are never drawn.
fn lit_checked(p: &Part) -> bool {
    !matches!(p.body, PartBody::Quad { .. }) && !matches!(p.ty, ROOM | LIFT | BARRIER)
}

/// A part's meshes, each with whether it is a void: its own faces, or every state's for a state part. Voids are never drawn; the game
/// tests them only by parity (AuScFaceList::TestInside, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:3995-4019). A lift's room void
/// is one (AuScLift::STATES, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:5005).
fn meshes_of(p: &Part) -> Vec<(&Arc<Mesh>, bool)> {
    match &p.body {
        PartBody::State(s) => s.meshes.iter().map(|m| (&m.mesh, p.ty == LIFT && m.state == LIFT_ROOM_VOID)).collect(),
        _ => p.meshes().map(|m| (m, matches!(p.ty, ENVIRONMENT_VOID | HULL_VOID | ROOM_VOID))).collect(),
    }
}

#[derive(Default)]
struct Tally {
    faces: u32,
    count: u32,
    points: Vec<Vec3>,
}

impl Tally {
    fn done(self) -> Option<Found> {
        (self.faces > 0 || self.count > 0).then(|| Found { faces: f64::from(self.faces), count: f64::from(self.count), points: spread(&self.points) })
    }
}

#[derive(Default)]
struct Scan {
    lit: Tally,
    degenerate: Tally,
    slivers: Tally,
    thinnest: Option<f64>,
}

/// One pass over a drawn mesh's faces:
/// - collapsed faces, which the game drops (AuScFace::Collapsed: a tri face's triangle, both of a quad's halves, all of a polygon's;
///   OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:487-500, 2420-2423, 3156-3159);
/// - with `lit`, corners lit from behind: a stored normal whose dot with its own triangle's normal (the side its clockwise winding
///   faces, AuScTri::RecalcNormal, OpenShoresMain@5972fc2 src/lib/math/auscface.h:797-805) is below behind_dot. Each triangle's own
///   normal rather than the face's facing, since the client draws and lights triangle by triangle;
/// - with `drawn`, sliver faces: a face whose facing triangle (a tri face's own, OpenShoresMain@5972fc2 src/lib/math/auscface.h:1986-1989;
///   a quad's Tri1, or Tri2 when Tri1 is collapsed, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2425-2431; a polygon's first,
///   OpenShoresMain@5972fc2 src/lib/math/auscface.h:2583-2589) has a shortest altitude under SLIVER_ALTITUDE_FT and under
///   1/SLIVER_ASPECT of its longest edge. Only that triangle: the game's Smooth Vertices averages the faces' facings
///   (AuScFaceList::SmoothVertices, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:4808-4882, FaceNormal at 4814), so the facing is
///   what reaches the faces around it. A thin one counts where it is at fault by the flat face it lies in (build/hull/thin.rs), so
///   one that is there only by the way a flat face is cut doesn't. Its corners are lit from behind where they are by that face's
///   facing too, as its own says little at 32-bit places.
///
/// Collapsed triangles have no side or width and count only towards collapsed faces; faces of opacity 0 show nothing, so they are left
/// out of the lighting and sliver counts.
fn scan_mesh(m: &Arc<Mesh>, lit: bool, drawn: bool, out: &mut Scan) {
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    let hidden: Vec<bool> = (0..m.attrs.blocks()).map(|b| (lit || drawn) && invisible(m.attrs.block(b))).collect();
    let limit = if lit { behind_dot() } else { 0.0 };
    let small = |v: &Vec3| v[0].abs() <= FUZZ && v[1].abs() <= FUZZ && v[2].abs() <= FUZZ;
    // The flat faces, worked out for the first thin triangle that needs them. to_mesh keeps the triangles' numbers.
    let hull = OnceCell::new();
    let flat = OnceCell::new();
    let flat = || flat.get_or_init(|| FlatFaces::new(hull.get_or_init(|| to_mesh(m))));
    for f in 0..m.faces() {
        let tris = m.tris(f);
        if tris.is_empty() {
            continue;
        }
        let hidden = hidden[m.attrs.block_of(f)];
        let (mut all, mut behind, mut thin, mut facing) = (true, 0, 0, tris.start);
        for t in tris.clone() {
            let [p0, p1, p2] = pos.tri(t);
            // geometry/rasterise.rs tri_collapsed and tri_normal (the game's AuScTri::Collapsed and RecalcNormal), inlined with the
            // same operations in the same order, so they judge exactly alike; this loop sees every triangle.
            let (a, b, c) = (sub(p1, p0), sub(p2, p0), sub(p2, p1));
            // Collapsed: two corners FuzzyEquals, or |unit(V1 - V0) . unit(V2 - V0)| == 1 exactly (OpenShoresMain@5972fc2
            // src/lib/math/auscface.cpp:487-500). Past the FUZZ tests both edges have length, so AuPoint::Unit's zero case
            // (OpenShoresMain@5972fc2 src/lib/math/aupoint.h:681-688) can't arise.
            let (la, lb) = (length(&a), length(&b));
            let u = [a[0] / la, a[1] / la, a[2] / la];
            let v = [b[0] / lb, b[1] / lb, b[2] / lb];
            if small(&a) || small(&c) || small(&b) || dot(&u, &v).abs() == 1.0 {
                if t == tris.start && m.kind(f) == 2 {
                    facing = t + 1;
                }
                continue;
            }
            all = false;
            if hidden {
                continue;
            }
            if lit {
                // RecalcNormal: unit(unit(V2 - V0) x unit(V1 - V0)). Should the cross round to zero, the comparisons below are with NaN
                // and false: no hit.
                let n = crate::vec3::unit_div(&crate::vec3::cross(&v, &u));
                for (p, normal) in [p0, p1, p2].into_iter().zip(nrm.tri(t)) {
                    if dot(normal, &n) < limit && (!is_thin(&[*p0, *p1, *p2]) || flat().lit_behind(t, normal)) {
                        behind += 1;
                        out.lit.points.push(*p);
                    }
                }
            }
            if drawn && t == facing {
                let longest = js_max(js_max(dot(&a, &a), dot(&b, &b)), dot(&c, &c)).sqrt();
                let h = length(&crate::vec3::cross(&a, &b)) / longest;
                if is_sliver(h, longest) && flat().fault(t).is_some() {
                    thin += 1;
                    out.thinnest = Some(js_min(out.thinnest.unwrap_or(f64::INFINITY), h));
                    out.slivers.points.push(centroid([p0, p1, p2].into_iter()));
                }
            }
        }
        if all {
            out.degenerate.faces += 1;
            out.degenerate.count += tris.len() as u32;
            out.degenerate.points.push(centroid(pos.iter_of(m.corners(f))));
        }
        if behind > 0 {
            out.lit.faces += 1;
            out.lit.count += behind;
        }
        if thin > 0 {
            out.slivers.faces += 1;
            out.slivers.count += thin;
        }
    }
}

/// The corners of a hull's faces lying on another face's edge, past its ends: T-junctions. Where a shell is otherwise joined, the edge
/// such a corner splits on one side is used by one triangle, and so are the pieces on the other side, so only open edges
/// (geometry/voids.rs welded_open_edges, the closed-shell check's welder) and their ends are searched, through a grid of their ends. A
/// corner counts once however many edges it lies on. For the hull tools' fault scan (build/hull/kernel.rs face_faults) too.
pub fn t_junctions(faces: &Arc<Mesh>) -> Option<Found> {
    let open = welded_open_edges(faces, &WeldedOpenEdgesOpts { same_first: Some(true) });
    if open.len() < 3 {
        return None; // a T-junction needs one long edge and two pieces
    }
    let mut ends: Vec<Vec3> = vec![];
    let mut seen = HashSet::new();
    for p in open.iter().flat_map(|e| [e.a, e.b]) {
        // + 0: -0 and 0 are one place.
        if seen.insert(p.map(|x| (x + 0.0).to_bits())) {
            ends.push(p);
        }
    }
    let mut found = vec![false; ends.len()];
    corners_on(&open, &ends, |_, i, _| found[i] = true);
    let pts: Vec<Vec3> = ends.iter().zip(&found).filter(|(_, f)| **f).map(|(p, _)| *p).collect();
    (!pts.is_empty()).then(|| Found { faces: 0.0, count: pts.len() as f64, points: spread(&pts) })
}

/// Tells of each of the points `ends` that lies on one of the edges `open`, past its ends: the edge, the point, both by their place in the
/// lists, and how far along the edge it is, from 0 at its `a` to 1.
pub(crate) fn corners_on(open: &[Segment], ends: &[Vec3], mut tell: impl FnMut(usize, usize, f64)) {
    // Grid cells about the mean open edge long, kept by a number hash (cells sharing one are told apart by the tests, which look at the
    // ends themselves). An edge no longer than MAX_SPAN cells looks in every cell of its box; a longer one walks its length a cell at a
    // time, looking in each step's cell and its neighbors, which holds every point within T_JUNCTION_TOL_FT (far under a cell) of it.
    let mean = open.iter().fold(0.0, |s, e| s + length(&sub(&e.b, &e.a))) / open.len() as f64;
    let h = js_max(mean, 1e-3);
    const MAX_SPAN: i64 = 4;
    let c = |x: f64| (x / h).floor() as i64;
    let key = |[x, y, z]: [i64; 3]| (x as i32).wrapping_mul(73856093) ^ (y as i32).wrapping_mul(19349663) ^ (z as i32).wrapping_mul(83492791);
    let mut grid: HashMap<i32, Vec<usize>> = HashMap::new();
    for (i, p) in ends.iter().enumerate() {
        grid.entry(key(p.map(c))).or_default().push(i);
    }
    let lies_on = |e: &Segment, u: &Vec3, l: f64, p: &Vec3| {
        if fuzzy_eq(p, &e.a) || fuzzy_eq(p, &e.b) {
            return None;
        }
        let w = sub(p, &e.a);
        let s = dot(&w, u);
        (s > FUZZ && s < l - FUZZ && length(&sub(&w, &scale(u, s))) <= T_JUNCTION_TOL_FT).then(|| s / l)
    };
    let mut looked = HashSet::new();
    for (n, e) in open.iter().enumerate() {
        let d = sub(&e.b, &e.a);
        let l = length(&d);
        if l.is_nan() || l <= 2.0 * FUZZ {
            continue;
        }
        let u = scale(&d, 1.0 / l);
        looked.clear();
        let mut look = |cell: [i64; 3]| {
            let k = key(cell);
            if looked.insert(k) {
                for i in grid.get(&k).into_iter().flatten() {
                    if let Some(share) = lies_on(e, &u, l, &ends[*i]) {
                        tell(n, *i, share);
                    }
                }
            }
        };
        let lo: [i64; 3] = std::array::from_fn(|k| c(js_min(e.a[k], e.b[k]) - T_JUNCTION_TOL_FT));
        let hi: [i64; 3] = std::array::from_fn(|k| c(js_max(e.a[k], e.b[k]) + T_JUNCTION_TOL_FT));
        if (0..3).all(|k| hi[k] - lo[k] <= MAX_SPAN) {
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    (lo[2]..=hi[2]).for_each(|z| look([x, y, z]));
                }
            }
            continue;
        }
        let steps = (l / h).ceil();
        let mut k = 0.0;
        while k <= steps {
            let [x, y, z] = add(&e.a, &scale(&d, k / steps)).map(c);
            for i in 0..27 {
                look([x + i / 9 - 1, y + i / 3 % 3 - 1, z + i % 3 - 1]);
            }
            k += 1.0;
        }
    }
}

/// Where a straight-down ray, as the game's inside test casts it, gives a void's inside the wrong parity. TestInside
/// (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:3995-4019) counts the void's faces below a point, a crossing at the same point once
/// (AuPointArray::AddIfUnique, OpenShoresMain@5972fc2 src/lib/math/aupoint.h:1952-1961; geometry/voids.rs vertical_crossings), odd being
/// inside. On a vertical line that crosses the void's faces an even number of times, the points between crossings alternate in and out,
/// as they should. On one that crosses them an odd number of times, three or more, the points between the second and third crossing (and
/// between the fourth and fifth, ...) have faces of the void above and below them, yet an even count below: the game takes them for
/// outside. An inner face lying across the void does this, and so do two closed shells stacked in one void, whose shared face counts once.
/// What doesn't: a doubled face (its crossing counts once, as a single face's would) and a face standing straight up (the ray never
/// crosses it), so neither is reported. Lines are tried through each triangle that isn't (nearly) vertical, at two fixed points inside it,
/// and a face counts when both its lines are misread. Choices, labeled:
/// - the points are off the triangle's middle and off simple fractions (SAMPLE_W), since lines through a regular mesh's middles tend to
///   run along other triangles' edges; and two must agree, so a line that only grazes an edge or corner, which no point a player stands at
///   sits on, isn't reported;
/// - a triangle steeper than STEEP_NZ is skipped: its plan is a sliver, and a line inside it runs within rounding of its edges, where the
///   face's crossing lands anywhere (on the community designs, at the very side of a void);
/// - a hole the line passes through also gives an odd count. With three or more crossings it is reported here (the span misread is the
///   same); with one, only void-not-closed reports it (diagnostics_collision.rs shell_gaps), which says what the game does at a hole;
/// - two inner faces across the void give an even count, which this test can't tell from a sound shell.
///
/// count: the faces whose lines are misread; points: on each such line, the middle of the first span the game misreads.
fn void_shell(m: &Arc<Mesh>) -> Option<Found> {
    let mut points = vec![];
    // The first misread span's middle on the line through a triangle at `w`, or None when the line's count is even or 1.
    let misread = |w: &Vec3, [a, b, c]: [&Vec3; 3]| -> Option<Vec3> {
        let along = |k: usize| w[0] * a[k] + w[1] * b[k] + w[2] * c[k];
        let (x, y) = (along(0), along(1));
        let zs = vertical_crossings(m, x, y);
        (zs.len() >= 3 && zs.len() % 2 == 1).then(|| [x, y, (zs[1] + zs[2]) / 2.0])
    };
    let pos = m.shape.pos.view();
    for f in 0..m.faces() {
        points.extend(pos.tris_of(m.tris(f)).find_map(|t| {
            let n = crate::vec3::cross(&sub(t[1], t[0]), &sub(t[2], t[0]));
            // Nearly vertical, or collapsed.
            if n[2].abs() < STEEP_NZ * hypot3(n[0], n[1], n[2]) || n.iter().any(|x| x.is_nan()) {
                return None;
            }
            let q = misread(&SAMPLE_W, t)?;
            misread(&SAMPLE_W2, t).map(|_| q)
        }));
    }
    let n = points.len() as f64;
    (!points.is_empty()).then(|| Found { faces: n, count: n, points: spread(&points) })
}

/// Whether a part's normals are checked against the ones their surface gives: Hull and Mesh parts only. Room and Lift parts store reversed
/// normals on purpose (see lit_checked); the rest are single quads, voids, barriers or state parts the game's own builders light.
fn stale_of(p: &Part) -> Result<Option<Found>, SohError> {
    let PartBody::List { mesh, .. } = &p.body else { return Ok(None) };
    if !matches!(p.ty, HULL | MESH) {
        return Ok(None);
    }
    let s = stale_corners(mesh)?;
    Ok((s.count > 0.0).then(|| Found { faces: s.faces, count: s.count, points: spread(&s.points) }))
}

/// Detects inconsistent winding across shared manifold edges of `m`: two non-collapsed, visible triangles sharing an
/// undirected edge `(u, v)` that both traverse it in the *same* vertex direction `(a -> b)` instead of opposite
/// `(a -> b)` and `(b -> a)`. Works on both open sheets and closed shells, and ignores non-manifold edges (3+ faces)
/// and back-to-back double-sided face pairs.
///
/// Returns `(found, flipped_islands)` where `found.count` is the number of inconsistent shared edges, `found.faces` is
/// the number of distinct bordering faces, `found.points` are midpoints of the inconsistent edges, and `flipped_islands`
/// is the minimum count of opposing consistently-wound face islands separated by those seams.
pub fn inconsistent_winding(m: &Arc<Mesh>) -> Option<(Found, u32)> {
    let hm = to_mesh(m);
    if hm.tris.len() < 2 {
        return None;
    }
    let hidden: Vec<bool> = (0..m.attrs.blocks()).map(|b| invisible(m.attrs.block(b))).collect();
    // Per undirected welded edge (min, max): list of (tri_index, traversed_lo_to_hi, opposite_vertex).
    let mut edge_uses: HashMap<(u32, u32), Vec<(usize, bool, u32)>> = HashMap::new();
    for (ti, t) in hm.tris.iter().enumerate() {
        if hidden[m.attrs.block_of(t.face)] {
            continue;
        }
        let [v0, v1, v2] = t.v;
        if v0 == v1 || v1 == v2 || v2 == v0 {
            continue;
        }
        let tri = [hm.pos[v0 as usize], hm.pos[v1 as usize], hm.pos[v2 as usize]];
        if tri_collapsed(&tri) {
            continue;
        }
        for (a, b, opp) in [(v0, v1, v2), (v1, v2, v0), (v2, v0, v1)] {
            let (key, forward) = if a < b { ((a, b), true) } else { ((b, a), false) };
            edge_uses.entry(key).or_default().push((ti, forward, opp));
        }
    }

    fn find(parent: &mut [usize], i: usize) -> usize {
        let mut r = i;
        while parent[r] != r {
            r = parent[r];
        }
        let mut i = i;
        while parent[i] != r {
            i = std::mem::replace(&mut parent[i], r);
        }
        r
    }
    let mut good_uf: Vec<usize> = (0..hm.tris.len()).collect();
    let mut all_uf: Vec<usize> = (0..hm.tris.len()).collect();
    let mut conflicts: Vec<((u32, u32), usize, usize)> = vec![];
    for (&key, uses) in &edge_uses {
        if uses.len() != 2 {
            continue;
        }
        let [(t0, dir0, opp0), (t1, dir1, opp1)] = [uses[0], uses[1]];
        if t0 == t1 || opp0 == opp1 {
            continue;
        }
        let (ra, rb) = (find(&mut all_uf, t0), find(&mut all_uf, t1));
        if ra != rb {
            all_uf[ra] = rb;
        }
        if dir0 == dir1 {
            conflicts.push((key, t0, t1));
        } else {
            let (ga, gb) = (find(&mut good_uf, t0), find(&mut good_uf, t1));
            if ga != gb {
                good_uf[ga] = gb;
            }
        }
    }
    if conflicts.is_empty() {
        return None;
    }
    conflicts.sort_unstable_by_key(|(k, _, _)| *k);
    let mut faces_hit: HashSet<u32> = HashSet::new();
    let mut by_comp: HashMap<usize, HashSet<usize>> = HashMap::new();
    let mut points: Vec<Vec3> = Vec::with_capacity(conflicts.len());
    for &((u, v), t0, t1) in &conflicts {
        points.push(scale(&add(&hm.pos[u as usize], &hm.pos[v as usize]), 0.5));
        faces_hit.insert(hm.tris[t0].face);
        faces_hit.insert(hm.tris[t1].face);
        let comp = find(&mut all_uf, t0);
        let entry = by_comp.entry(comp).or_default();
        entry.insert(find(&mut good_uf, t0));
        entry.insert(find(&mut good_uf, t1));
    }
    let islands: u32 = by_comp.values().map(|s| s.len().saturating_sub(1) as u32).sum();
    Some((Found { faces: faces_hit.len() as f64, count: conflicts.len() as f64, points: spread(&points) }, islands))
}

fn shape_of(p: &Part) -> Result<&PartShape, SohError> {
    let held = &p.memo.get_or_init(Box::default).shape;
    if let Some(s) = held.get() {
        return Ok(s);
    }
    let (mut t, mut shell) = (Scan::default(), None);
    let mut winding_faces = 0.0;
    let mut winding_count = 0.0;
    let mut winding_points: Vec<Vec3> = vec![];
    let mut winding_islands = 0u32;
    // Barriers collide but are never drawn.
    let (lit, drawn) = (lit_checked(p), p.ty != BARRIER);
    let check_winding = drawn && !matches!(p.body, PartBody::Quad { .. });
    for (m, is_void) in meshes_of(p) {
        if !is_void {
            scan_mesh(m, lit, drawn, &mut t);
            if check_winding {
                if let Some((w, islands)) = inconsistent_winding(m) {
                    winding_faces += w.faces;
                    winding_count += w.count;
                    winding_points.extend(w.points);
                    winding_islands += islands;
                }
            }
        } else if shell.is_none() {
            // A void is never drawn and the game tests it by parity, so only its shell matters.
            shell = void_shell(m);
        }
    }
    let made = PartShape {
        lit: t.lit.done(),
        degenerate: t.degenerate.done(),
        slivers: t.slivers.done(),
        thinnest: t.thinnest.unwrap_or(0.0),
        stale: guarded(|| stale_of(p), None)?,
        t_junctions: match &p.body {
            PartBody::List { mesh, .. } if p.ty == HULL => t_junctions(mesh),
            _ => None,
        },
        shell,
        winding: (winding_count > 0.0).then(|| Found { faces: winding_faces, count: winding_count, points: spread(&winding_points) }),
        winding_islands,
        // Doors, landing gear and the like are lit by the game's own builders, as for stale_of, and nobody cuts them: only a part that Model can edit gets advice on its seams.
        seams: if check_winding && matches!(p.ty, HULL | MESH | ROOM | WINDOW) { seam_lines(&meshes_of(p).iter().filter(|x| !x.1).map(|x| x.0).collect::<Vec<_>>(), matches!(p.ty, HULL | MESH)) } else { SeamLines::default() },
    };
    Ok(held.get_or_init(|| Box::new(made)))
}

// ------------------------------------------------------------------ the notes

/// The parts the checks look at: held, not omitted (Finalize removes those), and no jig (Finalize removes jigs too).
fn checked(d: &Arc<Design>) -> Vec<Arc<Part>> {
    let mut parts = live_parts(d);
    parts.retain(|p| !JIG_TYPES.contains(&p.ty) && p.header.bits & BIT_OMIT == 0);
    parts
}

type Hit<'a> = (&'a Part, &'a Found);

fn faces(f: &Found) -> String {
    plural(f.faces, "face")
}
fn corners(f: &Found) -> String {
    plural(f.count, "corner")
}
fn edges(f: &Found) -> String {
    plural(f.count, "edge")
}
fn wedges(f: &Found) -> String {
    plural(f.count, "thin wedge")
}
fn teeth(f: &Found) -> String {
    teeth_of(f.count)
}
fn teeth_of(n: f64) -> String {
    format!("{} {}", num(n), if n == 1.0 { "tooth" } else { "teeth" })
}

/// The parts with the most hits first (by count, then faces), at most MAX_NAMED, as "Hull 12 (40 faces)".
fn named(hits: &[Hit], what: fn(&Found) -> String) -> String {
    let mut top = hits.to_vec();
    top.sort_by(|a, b| b.1.count.total_cmp(&a.1.count).then(b.1.faces.total_cmp(&a.1.faces)).then(a.0.id.cmp(&b.0.id)));
    top.truncate(MAX_NAMED);
    let list = top.iter().map(|h| format!("{} ({})", label(h.0), what(h.1))).collect::<Vec<_>>().join(", ");
    let rest = hits.len() - top.len();
    if rest > 0 { format!("{list} and {}", plural(rest as f64, "more part")) } else { list }
}

fn sum(hits: &[Hit], of: fn(&Found) -> f64) -> f64 {
    hits.iter().fold(0.0, |s, h| s + of(h.1))
}

fn note(id: &str, title: String, detail: String, fix: String, hits: &[Hit], points: Vec<Vec3>) -> Problem {
    let parts: Vec<PartId> = hits.iter().map(|h| h.0.id).collect();
    Problem { points: (!points.is_empty()).then_some(points), ..designer(id, Severity::Note, title, detail, fix, &parts) }
}

/// The note of one kind, from its hits. `size_ft`: the thinnest sliver's width, or the largest size of a kind of seam_lines.rs.
fn note_of(id: &str, hits: &[Hit], size_ft: f64, winding_islands: u32) -> Problem {
    let (n_faces, count, n_parts) = (sum(hits, |f| f.faces), sum(hits, |f| f.count), hits.len() as f64);
    let pts = spread(&hits.iter().flat_map(|h| h.1.points.iter().copied()).collect::<Vec<_>>());
    let near = pts.first().map(at).unwrap_or_default();
    let one = |n: f64, a: &'static str, b: &'static str| if n == 1.0 { a } else { b };
    let (title, detail, fix) = match id {
        "normal-against-facing" => (
            format!("{} in {} lit from behind, near {near}.", plural(n_faces, "face"), plural(n_parts, "part")),
            format!(
                "{} ({}) store a normal pointing away from the side the face shows, the side its corners wind clockwise from: {}. The game draws a face \
                 from that side only (culling) and lights each point by its stored normals, whatever the light: sunlight and \
                 lamps only reach the side the normal faces, and the ambient light is strongest where the normal points up. So \
                 these corners light as if the face were turned the other way round: outside, dark when the sun is on the side \
                 the face shows and lit when it is behind; in a room the sun does not reach, which the client draws with the suns \
                 off, lamps and ambient light fall on them the same reversed way. \
                 This is read from the client's shaders, not seen in the game. Where they look right in the game, nothing needs doing.",
                plural(n_faces, "face"),
                plural(count, "corner"),
                named(hits, faces)
            ),
            "To light them from their own side, recompute the normals from the winding: smoothParts or flattenParts in Drydock, or Smooth Vertices or Flatten Vertices in the game's designer.".to_owned(),
        ),
        "normals-stale" => (
            format!("{} of {} {} a normal far from the one {} surface gives.", plural(count, "corner"), plural(n_parts, "part"), one(count, "stores", "store"), one(count, "its", "their")),
            format!(
                "By part: {}. {} a normal more than {} degrees from the one Drydock works out from the faces around it, with faces lit flat kept flat and the \
                 rest smoothed the way the part's corners already are. The game lights each point by its stored normal, so such \
                 corners can show as dark or bright patches. Imported models and designs from other tools often carry normals set \
                 this way on purpose; where they look right in the game, nothing needs doing.",
                named(hits, corners),
                one(count, "This corner stores", "Each of these corners stores"),
                to_js_string(STALE_DEG)
            ),
            "Run smoothParts or flattenParts on those parts (smoothParts with creaseDeg 180 smooths across every edge, as the \
             game's Smooth Vertices does; its default keeps edges that bend more than 40 degrees sharp), or move a point of each with an \
             edit-mode tool, which relights what it touches."
                .to_owned(),
        ),
        "degenerate-faces" => (
            format!("{} in {}, which the game drops on its next rebuild, near {near}.", plural(n_faces, "collapsed face"), plural(n_parts, "part")),
            format!(
                "{} {} no area: two corners within 0.00001 ft, or all three in a line, by the game's own test: {}. The game keeps them as loaded \
                 and drops them the next time it rebuilds the face list, for example on an edit to the part in its designer. \
                 Until then, in a part that collides (a hull, and the windows, doors and rooms a hull takes in), each still \
                 paints a line into the collision silhouette, so it blocks movement like any other face.",
                plural(n_faces, "face"),
                one(n_faces, "has", "have"),
                named(hits, faces)
            ),
            "Nothing breaks if they stay. To have the design behave the same before and after an edit in the game, delete them.".to_owned(),
        ),
        "hull-t-junctions" => (
            format!("{} in {}, near {near}.", plural(count, "T-junction"), plural(n_parts, "hull part")),
            format!(
                "{} of hull faces {} along another face's edge rather than at its ends (within {} ft of its line): {}. The faces either \
                 side don't share those corners, so the graphics card can leave hairline gaps along such an edge that flicker as \
                 the view moves, and smoothing (the game's or Drydock's) treats the edge as a seam. The game's own tools leave \
                 these too: Divide on some of a surface's faces, the join after a Punch, and the door and window jigs.",
                plural(count, "corner"),
                one(count, "lies", "lie"),
                to_js_string(T_JUNCTION_TOL_FT),
                named(hits, corners)
            ),
            "Where gaps show, split the long edge at the corner, or weld the corner onto the edge's ends, so both sides share it.".to_owned(),
        ),
        "sliver-faces" => (
            format!("{} in {}, near {near}.", plural(n_faces, "sliver face"), plural(n_parts, "part")),
            format!(
                "{} {} under {} ft across at the narrowest and under a tenth of {} length (the thinnest {} ft): \
                 {}. Too thin to see, each still takes memory ({} \
                 bytes a tri face) and, in a part that collides, blocks movement like any face. Its facing comes from its three corners alone, \
                 so a small move of one corner turns it a long way, and Smooth Vertices in the game's designer averages that \
                 facing into the faces around it. The game keeps a sliver until its corners are exactly in a line. \
                 The game's door and window jigs leave \
                 slivers too. The thresholds are Drydock's, not the game's.",
                plural(n_faces, "face"),
                one(n_faces, "is", "are"),
                to_js_string(SLIVER_ALTITUDE_FT),
                one(n_faces, "its", "their"),
                to_precision(size_ft, 2),
                named(hits, faces),
                to_js_string(TRI_FACE_BYTES)
            ),
            "Where the shading looks wrong, merge each sliver into its neighbor, or move its corner onto the opposite edge's end.".to_owned(),
        ),
        "inconsistent-winding" => {
            let islands_text = if winding_islands > 0 {
                format!(" ({})", plural(f64::from(winding_islands), "flipped face island"))
            } else {
                String::new()
            };
            (
                format!("{} of inconsistent winding in {}, near {near}.", plural(count, "shared edge"), plural(n_parts, "part")),
                format!(
                    "{} across {}{} {} shared by two adjacent faces wound in the same direction (a -> b on both sides instead of opposite): {}. \
                     Two faces meeting along a manifold edge must traverse it in opposite directions so their visible front sides face the same way; \
                     when an island of faces is flipped on an open sheet or shell, the game back-face culls those faces from outside and smoothing across \
                     the seam produces dark creases.",
                    plural(count, "shared edge"),
                    plural(n_faces, "face"),
                    islands_text,
                    one(count, "is", "are"),
                    named(hits, edges)
                ),
                "Flip the backwards face island with flipFaces (or turn an inside-out shell outward), then recompute normals with smoothParts or flattenParts.".to_owned(),
            )
        }
        "ragged-seam" => (
            format!("{} of up to {} ft along the seams of {}, near {near}.", teeth_of(count), num(size_ft), plural(n_parts, "part")),
            format!(
                "By part: {}. The points of such a line go to and fro where it should run straight, so the edge looks ragged close up. A cut or a \
                 union leaves this where it crosses sides whose four corners are not in one plane: each side is two triangles, and the line bends \
                 where it passes from one to the other. Nothing in play depends on it.",
                named(hits, teeth)
            ),
            "Make the cut or the union again, which leaves those points out, or merge each point that stands off the line into the next one along it (mergePoints).".to_owned(),
        ),
        "thin-wedges" => (
            format!("{} of up to {} ft in {}, near {near}.", plural(count, "thin wedge"), num(size_ft), plural(n_parts, "part")),
            format!(
                "By part: {}. Each is a triangle many times longer than it is wide, and the light changes over both of its long sides, so side by \
                 side they show as a fan of streaks. A cut or a union through a curved surface can leave them. Nothing in play depends on it.",
                named(hits, wedges)
            ),
            "Run smoothParts on those parts: it lights faces that bend by 40 degrees or less as one surface.".to_owned(),
        ),
        "flat-bands" => (
            format!("{} in the curves of {} lit flat, in bands up to {} ft wide, near {near}.", plural(count, "edge"), plural(n_parts, "part"), num(size_ft)),
            format!(
                "By part: {}. The surface bends only a little at each of these edges, and the rest of the part is lit smooth, but here every face is \
                 lit flat, so a round wall shows as a row of bands. A wall cut with a shape that is itself lit flat comes out this way. Where the \
                 bands are meant, nothing needs doing.",
                named(hits, edges)
            ),
            "Shade the faces of that wall smooth (shadeFaces), or the whole part (smoothParts).".to_owned(),
        ),
        "light-breaks" => (
            format!("{} in {} with a shading line where the surface hardly bends, up to {} ft in a row, near {near}.", plural(count, "edge"), plural(n_parts, "part"), num(size_ft)),
            format!(
                "By part: {}. The normals stored on the two sides of such an edge are further apart than the surface bends there, and the game lights \
                 each point by its stored normal, so a line shows where the surface has none. Two surfaces that were shaded apart and then joined \
                 can leave this. Where the line is meant, nothing needs doing.",
                named(hits, edges)
            ),
            "Run smoothParts on those parts: it lights faces that bend by 40 degrees or less as one surface.".to_owned(),
        ),
        _ => (
            format!("{} the game's inside test misreads, near {near}.", plural(n_parts, "void")),
            format!(
                "{} in {}: {}. A \
                 vertical line through each crosses the void's faces an odd number of times, three or more, counting crossings \
                 at the same point once, as the game does. The game finds whether a point is inside \
                 a void by counting the faces a ray straight down from it crosses, odd being inside, \
                 so on such a line it takes the points between the second and third crossing for outside, though the void's \
                 faces are both above and below them; the points marked are such points. An inner face lying across the void \
                 does this, and so do two closed shells stacked in one void, whose shared face counts once. Where those points \
                 should be inside, our model predicts they count as solid, as above a hole in a void's floor: players can be \
                 blocked there. Doubled \
                 faces and faces standing straight up don't change the count, and holes are in void-not-closed.",
                plural(n_faces, "face"),
                plural(n_parts, "void"),
                named(hits, faces)
            ),
            "Delete the inner faces lying across the void, so its faces wrap the whole space once, or make each space its own void.".to_owned(),
        ),
    };
    note(id, title, detail, fix, hits, pts)
}

/// The middle of the box around every corner of a part's meshes; None when it has none.
fn center_of(p: &Part) -> Option<Vec3> {
    // Not `box_of`, which passes over a coordinate that is no number: the original's middle is none then either.
    let mut all = p.meshes().flat_map(|m| m.shape.pos.view().iter()).peekable();
    all.peek()?;
    let (min, max) = all.fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi), q| (std::array::from_fn(|k| js_min(lo[k], q[k])), std::array::from_fn(|k| js_max(hi[k], q[k]))));
    Some(std::array::from_fn(|k| (min[k] + max[k]) / 2.0))
}

/// The triangle-budget note alone (none for a building, a design with no triangles, or one whose memory can't be estimated: the size
/// checks say so), for a caller that wants it without the other shape notes: the design's stored triangles, its memory (memory.rs), and
/// what is left of the limit, naming the parts with the most triangles (the note's parts and points: each one's middle).
pub fn triangle_budget(d: &Arc<Design>) -> Result<Vec<Problem>, SohError> {
    if d.head.design_type != DesignType::Spacecraft {
        return Ok(vec![]);
    }
    let parts = checked(d);
    let mut top: Vec<(&Part, f64)> = parts.iter().map(|p| (&**p, p.meshes().map(|m| m.corners_len() / 3).sum::<usize>() as f64)).filter(|c| c.1 > 0.0).collect();
    let tris = top.iter().fold(0.0, |s, c| s + c.1);
    if top.is_empty() {
        return Ok(vec![]);
    }
    let Some(used) = guarded(|| estimate_memory_usage(d).map(Some), None)? else { return Ok(vec![]) };
    let left = MAX_MEMORY_BYTES - used;
    let more = (left.abs() / TRI_FACE_BYTES).floor();
    let pct = js_round((used / MAX_MEMORY_BYTES) * 1000.0) / 10.0;
    let with_tris = top.len() as f64;
    top.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.id.cmp(&b.0.id)));
    top.truncate(MAX_NAMED);
    let tri_bytes = to_js_string(TRI_FACE_BYTES);
    let head = if left >= 0.0 {
        format!("{} bytes are left: room for at most about {} more flat triangle faces at {tri_bytes} bytes each, with nothing else added.", num(left), num(more))
    } else {
        format!("That is {} bytes over the limit, about {} flat triangle faces' worth at {tri_bytes} bytes each.", num(-left), num(more))
    };
    let points: Vec<Vec3> = top.iter().filter_map(|c| center_of(c.0)).collect();
    let problem = designer(
        "triangle-budget",
        Severity::Note,
        format!("{}; {}% of the memory limit used.", plural(tris, "triangle"), to_js_string(pct)),
        format!(
            "The design stores {} in {}, the most in {}. Its blueprint takes about {} \
             bytes in the game's memory, of the {}-byte limit. {head} \
             Faces are most of it: a flat tri face takes {tri_bytes} bytes and a flat quad {}; corners \
             with their own normals for smooth shading, glow or effect coordinates add more. Textures and hull silhouettes come out of the same budget. This is an \
             estimate, worked out the game's way.",
            plural(tris, "triangle"),
            plural(with_tris, "part"),
            top.iter().map(|c| format!("{} ({})", label(c.0), num(c.1))).collect::<Vec<_>>().join(", "),
            num(used),
            num(MAX_MEMORY_BYTES),
            to_js_string(QUAD_FACE_BYTES)
        ),
        "Nothing to do; this is for planning detail.".to_owned(),
        &top.iter().map(|c| c.0.id).collect::<Vec<_>>(),
    );
    Ok(vec![Problem { points: (!points.is_empty()).then_some(points), ..problem }])
}

/// The shape notes for `d`, at most one of each kind, in this order: normal-against-facing, normals-stale, degenerate-faces,
/// hull-t-junctions, sliver-faces, void-shell-open, inconsistent-winding, the four of seam_lines.rs, then triangle-budget for a spacecraft. Each part's findings
/// are kept on it, so an edit examines again only the parts it made. The whole check gives them only when asked (its `shape_notes`).
pub fn shape_diagnostics(d: &Arc<Design>) -> Result<Vec<Problem>, SohError> {
    let parts = checked(d);
    let shapes = parts.iter().map(|p| Ok((&**p, shape_of(p)?))).collect::<Result<Vec<_>, SohError>>()?;
    let kinds: [fn(&PartShape) -> Option<&Found>; 7] = [
        |s| s.lit.as_ref(),
        |s| s.stale.as_ref(),
        |s| s.degenerate.as_ref(),
        |s| s.t_junctions.as_ref(),
        |s| s.slivers.as_ref(),
        |s| s.shell.as_ref(),
        |s| s.winding.as_ref(),
    ];
    let thinnest = shapes.iter().filter(|s| s.1.slivers.is_some()).fold(f64::INFINITY, |m, s| js_min(m, s.1.thinnest));
    let winding_islands: u32 = shapes.iter().filter(|s| s.1.winding.is_some()).map(|s| s.1.winding_islands).sum();
    let mut out = vec![];
    for (id, of) in SHAPE_DIAGNOSTIC_IDS.iter().zip(kinds) {
        let hits: Vec<Hit> = shapes.iter().filter_map(|(p, s)| Some((*p, of(s)?))).collect();
        if !hits.is_empty() {
            out.push(note_of(id, &hits, thinnest, winding_islands));
        }
    }
    let seams: [(&str, fn(&SeamLines) -> Option<&Seam>); 4] = [
        ("ragged-seam", |s| s.ragged.as_ref()),
        ("thin-wedges", |s| s.wedges.as_ref()),
        ("flat-bands", |s| s.bands.as_ref()),
        ("light-breaks", |s| s.breaks.as_ref()),
    ];
    for (id, of) in seams {
        let found: Vec<(&Part, &Seam)> = shapes.iter().filter_map(|(p, s)| Some((*p, of(&s.seams)?))).collect();
        if !found.is_empty() {
            let hits: Vec<Hit> = found.iter().map(|(p, s)| (*p, &s.found)).collect();
            out.push(note_of(id, &hits, found.iter().fold(0.0, |m, x| js_max(m, x.1.size_ft)), 0));
        }
    }
    out.extend(triangle_budget(d)?);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::kernel::mesh_faces;
    use crate::build::hull::thin::tests::plate;
    use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
    use crate::build::shapes::box_;
    use crate::format::new_design::new_design;
    use crate::given::TypeOrName;
    use crate::mesh::MeshBuilder;
    use crate::model::commands::add_part;

    fn mesh_from_tris(tris: &[[Vec3; 3]]) -> Arc<Mesh> {
        let mut b = MeshBuilder::new(tris.len(), tris.len());
        for t in tris {
            let n = crate::geometry::rasterise::tri_normal(t);
            for p in t {
                b.corner(*p, n, [0.0, 0.0], &[0]);
            }
            b.face(1, &[0], &[], None);
        }
        b.finish(None)
    }

    #[test]
    fn a_needle_counts_where_the_shape_is_that_thin_and_not_by_the_cut_of_a_flat_face() {
        let thin = |along: f64| {
            let mut m = plate([0.0, 4.0, 0.0]);
            m.pos[1] = [along, 0.0, 0.0];
            let mut scan = Scan::default();
            scan_mesh(&mesh_faces(&m, None, None).unwrap(), true, true, &mut scan);
            scan.slivers.faces
        };
        assert_eq!((thin(0.02), thin(0.008)), (0, 1));
    }

    #[test]
    fn inconsistent_winding_clean_closed_box_and_open_sheet_pass() {
        let b = box_(&[0.0; 3], &[4.0; 3]).unwrap();
        assert!(inconsistent_winding(&b).is_none());

        // Two adjacent consistently-wound triangles on an open sheet sharing edge (1,0,0)-(0,1,0) in opposite directions.
        let sheet = mesh_from_tris(&[
            [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]],
        ]);
        assert!(inconsistent_winding(&sheet).is_none());
    }

    #[test]
    fn inconsistent_winding_detects_flipped_island_on_open_sheet() {
        // Two adjacent quads (4 triangles) on an open sheet; the right quad is flipped relative to the left quad.
        // Left quad (clockwise seen from +z): (0,0)-(0,1)-(1,1) and (0,0)-(1,1)-(1,0).
        // Right quad flipped (counter-clockwise seen from +z): (1,0)-(2,0)-(2,1) and (1,0)-(2,1)-(1,1).
        // Shared edge between quads is (1,1)-(1,0), traversed (1,1)->(1,0) by both adjacent triangles!
        let sheet = mesh_from_tris(&[
            [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]],
            [[0.0, 0.0, 0.0], [1.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
            [[1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0]],
            [[1.0, 0.0, 0.0], [2.0, 1.0, 0.0], [1.0, 1.0, 0.0]],
        ]);
        let (found, islands) = inconsistent_winding(&sheet).expect("expected inconsistent winding");
        assert_eq!(found.count, 1.0);
        assert_eq!(found.faces, 2.0);
        assert_eq!(islands, 1);

        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let part = new_part(&d, &TypeOrName::Name("Hull".into()), &PartGeometry::Faces { faces: sheet }, None, &NewPartOptions::default()).unwrap();
        let (d, _) = add_part(&d, &part).unwrap();
        let notes = shape_diagnostics(&d).unwrap();
        let w = notes.iter().find(|n| n.id == "inconsistent-winding").expect("expected inconsistent-winding note");
        assert!(w.detail.contains("1 flipped face island"), "{}", w.detail);
        assert!(w.parts.contains(&part.id));
    }

    #[test]
    fn inconsistent_winding_ignores_double_sided_back_to_back_faces() {
        let double = mesh_from_tris(&[
            [[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
            [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        ]);
        assert!(inconsistent_winding(&double).is_none());
    }
}
