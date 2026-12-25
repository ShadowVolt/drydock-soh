// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The hull volume the game measures at finalize (geometry/volume.ts): AuScParts::HullVolume (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5287-5322) with
//! AuScHull::HullVolumeVoxels (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9867-9959) and AuScSilhouette3d::Volume and Area
//! (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:150-199). A design holding a compact Old Plan part takes that
//! plan's volume instead (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5254-5256, 5289-5291; model/old_plan.rs).
//! Cubic metres.
//!
//! The corners of a hull's grid are sampled and counted a line along z at a time, as words of bits: a corner is in when
//! three images say so, and along such a line one of them says the same everywhere (`sample_into`).

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use super::obstruction::{live_of, obstruction_of_hull};
use super::rasterise::{fold, part_faces, silhouette_of_triangles, FoldTest, SameSilhouette};
use super::rays::face_list_extents;
use super::recent::{once, Keyed};
use super::silhouette::{axis_of, Plane, Silhouette};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::HULL;
use crate::format::parts::{Part, PartBody, PartId};
use crate::format::units::{FEET_PER_METER, HULL_SIZE_LIMIT_FT};
use crate::js::jsnum::{fround as to_f32, js_max, js_min, js_round, js_sum, to_uint32};
use crate::model::mat4::Mat4;
use crate::model::old_plan::compact_old_plan;
use crate::planned::Makers;
use crate::rev::Rev;
use crate::vec3::{Bounds, Vec3};
use std::cmp::Ordering;
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// CubicMetersPerCubicFoot (OpenShoresMain@5972fc2 src/lib/util/audef.h:891-894).
const CUBIC_METERS_PER_CUBIC_FOOT: f64 = 0.0283168466;
/// voxelSize = FeetPerMeter() (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5295): 1 m voxels.
const VOXEL_FT: f64 = FEET_PER_METER;

/// The grid a hull is sampled on.
#[derive(Clone)]
pub struct GridSpec {
    /// The margin-0 silhouette the voxels are tested against; null when it has no triangles.
    pub sil: Option<Arc<Silhouette>>,
    /// The grid's first corner (the hull's face extents rounded to whole metres) and the corners per axis.
    pub min: [f64; 3],
    pub n: [f64; 3],
    /// The rounded extents are one point: that point is a voxel, untested (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9923-9927).
    pub single: bool,
}

/// @internal A hull's grid as the sampler takes it (GridSpec), for the tests' reference sampler.
pub type VoxelGrid = GridSpec;

/// The three estimates HullVolume takes the least of, m³ (for diagnostics and tests).
#[derive(Clone)]
pub struct HullVolumeParts {
    /// Sum over hulls of each one's margin-0 silhouette volume.
    pub silhouettes: f64,
    /// Distinct 1 m voxel corners inside some hull's silhouette.
    pub voxels: f64,
    /// The box of the hulls' extents.
    pub box_: f64,
    /// HullVolume: the least of the three, as the game picks it; null when it isn't computed (see `outOfBounds`).
    pub volume: Option<f64>,
    /// The compact Old Plan's volume, which AuScParts::HullVolume returns before it looks at a hull (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5254-5256, 5289-5291); null without one.
    pub old_plan: Option<f64>,
    /// The hulls whose own face extents reach past HULL_SIZE_LIMIT_FT on some axis, in part order. When there are any the
    /// volume isn't computed (the three estimates are 0): Finalize refuses such a design ("Hull is out of bounds",
    /// OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:665-702), and its 1 m voxel grid would be unbounded. The game itself would try.
    pub out_of_bounds: Vec<PartId>,
    /// The Hull parts that add no grid corner to `voxels`, in part order: those with no faces or no silhouette, and those whose every corner an earlier hull already holds (the game counts the hulls in part order).
    pub zero_parts: Vec<PartId>,
}

/// The hull pieces of one search, held by the search itself: when its host drops it, they go with it.
#[derive(Clone, Default)]
pub struct GridPieces {
    pub list: Option<Vec<DesignPiecesDesignPiece>>,
}

#[derive(Clone)]
pub struct DesignPiecesDesignPiece {
    pub faces: u32,
    pub piece: Arc<HullPiece>,
}

/// One hull's share: its silhouette volume (m³) and the voxel grid HullVolumeVoxels samples.
pub struct HullPiece {
    pub sil_vol: u32,
    pub grid: GridSpec,
    /// The hull's own face extents before rounding (m_Faces.Extents), which a moved grid is rounded from again.
    pub ext: Bounds,
    voxels: OnceLock<Arc<HullVoxels>>,
}

/// A hull's voxels: one bit per grid corner, x slowest and z fastest, with each axis's corner coordinates.
pub struct HullVoxels {
    rev: Rev,
    axes: [Vec<f64>; 3],
    bits: Arc<Vec<u32>>,
    /// The last counts of its new voxels, by the earlier hulls each was counted against.
    shares: Keyed<Box<[Rev]>, f64, 2>,
}

/// One hull's grid as HullVolumeVoxels samples it: its corner coordinates per axis and one bit per corner inside.
#[derive(Clone)]
pub struct HullGrid {
    pub part_id: PartId,
    /// Each axis's corner coordinates in feet, the game's doubles (`min + i * voxelSize`).
    pub axes: Vec<Vec<f64>>,
    pub n: Vec<f64>,
    /// One bit per corner, x slowest and z fastest: set when the corner is inside the hull's silhouette.
    pub bits: Arc<Vec<u32>>,
}

/// FROUND (OpenShoresMain@5972fc2 src/lib/math/aumath.h:46): `(int)((v + (v > 0 ? 0.5 r : -0.5 r)) / r) * r`.
fn fround(v: f64, r: f64) -> f64 {
    ((v + if v > 0.0 { 0.5 * r } else { -0.5 * r }) / r).trunc() * r
}

/// C round(): halves away from zero.
fn c_round(v: f64) -> f64 {
    if v < 0.0 { -(-v + 0.5).floor() } else { (v + 0.5).floor() }
}

/// AuScSilhouette3d::Area (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:186-199): solid pixels, each half a metre on a side, in ft².
fn area(img: &Plane) -> f64 {
    let n: u64 = img.px.words.iter().map(|w| u64::from(w.count_ones())).sum();
    n as f64 * (FEET_PER_METER / 2.0) * (FEET_PER_METER / 2.0)
}

/// AuScSilhouette3d::Volume (OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:150-183), ft³: the XY extrusion scaled by the other two outlines' fill.
pub fn silhouette_volume(s: Option<&Arc<Silhouette>>) -> f64 {
    let Some(s) = s else { return 0.0 }; // An invalid silhouette has zero extents.
    let (x, y, z) = (s.yz.max - s.yz.min, s.xz.max - s.xz.min, s.xy.max - s.xy.min);
    if x == 0.0 || y == 0.0 || z == 0.0 {
        return 0.0;
    }
    let (a_xy, a_xz, a_yz) = (area(&s.xy), area(&s.xz), area(&s.yz));
    if a_xy == 0.0 || a_xz == 0.0 || a_yz == 0.0 {
        return 0.0;
    }
    let mut vol = a_xy * z;
    vol *= a_xz / (x * z);
    vol *= a_yz / (y * z);
    vol
}

/// AuScHull::HullVolumeVoxels (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9867-9959) for one hull with voxelSize = FeetPerMeter
/// (HullVolume, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5295), up to the sampling:
/// - the hull's faces with the doors, windows, rooms and room voids that have a vertex inside its obstruction model
///   (m_Silhouette, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9898) folded in, built into a silhouette with margin 0
///   (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9915);
/// - its volume, ceilf(Volume() * CubicMetersPerCubicFoot) m³ (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9916);
/// - the 1 m grid over the hull's own face extents rounded to whole metres (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9920-9943).
///
/// The same hull, obstruction silhouette and folded parts make the same piece: an edit elsewhere in the design reuses
/// it, and its voxels.
fn hull_piece(d: &Design, hull: &Arc<Part>) -> Result<Arc<HullPiece>, SohError> {
    let own = obstruction_of_hull(d, hull)?;
    let folded = fold(d, hull, FoldTest::Given(own.as_ref()));
    let make = || {
        let tris = folded.triangles();
        let faces = part_faces(hull);
        let nowhere = Bounds { min: [0.0; 3], max: [0.0; 3] };
        if tris.is_empty() && faces.is_none_or(|m| m.faces() == 0) {
            let grid = GridSpec { sil: None, min: [0.0; 3], n: [0.0; 3], single: false };
            return Arc::new(HullPiece { sil_vol: 0, grid, ext: nowhere, voxels: OnceLock::new() });
        }
        let sil = silhouette_of_triangles(&tris, 0.0);
        let sil_vol = to_uint32(to_f32(silhouette_volume(sil.as_ref()) * CUBIC_METERS_PER_CUBIC_FOOT).ceil());
        // m_Faces.Extents: an empty list's extents are (0, 0, 0) (AuScFaceList::RecalcExtents,
        // OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:4457-4464).
        let ext = faces.and_then(face_list_extents).unwrap_or(nowhere);
        Arc::new(HullPiece { sil_vol, grid: grid_of(sil, &ext, &[0.0; 3]), ext, voxels: OnceLock::new() })
    };
    Ok(hull.memo.get_or_init(Box::default).hull_piece.get_or((own.clone().map(SameSilhouette), folded.revs()), make))
}

/// The grid of HullVolumeVoxels over extents `ext` moved by `t` feet (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:9920-9943): the moved extents rounded to whole metres (FROUND), and the corners
/// per axis. With `t` zero, the grid of the hull as it is.
fn grid_of(sil: Option<Arc<Silhouette>>, ext: &Bounds, t: &Vec3) -> GridSpec {
    let rounded = |v: &Vec3| -> Vec3 { std::array::from_fn(|a| fround(if t[a] == 0.0 { v[a] } else { v[a] + t[a] }, VOXEL_FT)) };
    let (min, max) = (rounded(&ext.min), rounded(&ext.max));
    if min == max {
        return GridSpec { sil, min, n: [1.0; 3], single: true };
    }
    // (int)round((max - min) / voxelSize) + 1 (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9940-9942).
    let n = std::array::from_fn(|a| c_round((max[a] - min[a]) / VOXEL_FT) + 1.0);
    GridSpec { sil, min, n, single: false }
}

// ------------------------------------------------------------------ sampling

/// The pixel index along one image axis that IsPointInSilhouette reads for the projected coordinate `t`
/// (OpenShoresMain@1c4a45c src/lib/math/auscsilhouette.cpp:248-267): FROUND to the nearest index, half away from zero;
/// -1 for below the image and `w` for past it (and for a NaN, -1). Non-decreasing in `t`: so is t ± 0.5 (the half is taken
/// away from zero), and so is trunc.
#[inline(always)]
fn pixel_key(t: f64, w: u32) -> i32 {
    let tx = t + if t > 0.0 { 0.5 } else { -0.5 };
    if tx > -1.0 {
        if tx < f64::from(w) { tx as i32 } else { w as i32 }
    } else {
        -1
    }
}

/// IsPointInSilhouette's pixel test at pixel coordinates.
#[inline(always)]
fn solid_at(img: &Plane, x: i32, y: i32) -> bool {
    x >= 0 && y >= 0 && img.px.get(x as u32, y as u32)
}

fn in_img(img: &Plane, [px, py]: [f64; 2]) -> bool {
    solid_at(img, pixel_key(px, img.px.w), pixel_key(py, img.px.h))
}

#[derive(Clone, Copy, PartialEq)]
enum Line {
    /// No corner on it is in a solid pixel.
    Out,
    /// Every one is.
    In,
    /// The ends fall in different pixels: each corner has to be tested.
    Ask,
}

/// What one image says for a line of corners along the axis it is seen down, from the pixels at the line's two ends.
///
/// Each image's matrix turns by quarter turns, whose sines and cosines leave a trace of about 1e-16 of the third axis in
/// the projection. Along the line, each projected coordinate is the same sums of the same doubles with only that axis's
/// term changing, and every step (the product, each sum in order, the half, trunc) is monotone, so each pixel index is
/// monotone along the line: when it is the same at both ends it is the same at every corner between. Where the ends
/// differ (a corner a trace away from a pixel edge), nothing is assumed.
#[inline(always)]
fn line_answer(img: &Plane, a: [f64; 2], b: [f64; 2]) -> Line {
    let (x, y) = (pixel_key(a[0], img.px.w), pixel_key(a[1], img.px.h));
    if x != pixel_key(b[0], img.px.w) || y != pixel_key(b[1], img.px.h) {
        Line::Ask
    } else if solid_at(img, x, y) {
        Line::In
    } else {
        Line::Out
    }
}

/// The first and one past the last index of the increasing coordinates `axis - shift` strictly inside (lo, hi).
fn open_range(axis: &[f64], shift: f64, lo: f64, hi: f64) -> std::ops::Range<usize> {
    let a = axis.iter().position(|x| x - shift > lo).unwrap_or(axis.len());
    let n = axis[a..].iter().position(|x| !(x - shift < hi)).unwrap_or(axis.len() - a);
    a..a + n
}

/// The products the lookup makes with one matrix, once a coordinate: m0 x + m4 y + m8 z + m12 is summed left to right, so
/// a corner gets the same answer as IsInside gives it.
struct Products {
    x: Vec<[f64; 2]>,
    y: Vec<[f64; 2]>,
    z: Vec<[f64; 2]>,
    shift: [f64; 2],
}

impl Products {
    fn new(m: &Mat4, [x, y, z]: &[Vec<f64>; 3]) -> Products {
        let by = |c: usize, v: &[f64]| v.iter().map(|v| [m[c] * v, m[c + 1] * v]).collect();
        Products { x: by(0, x), y: by(4, y), z: by(8, z), shift: [m[12], m[13]] }
    }

    #[inline(always)]
    fn at(&self, i: usize, j: usize, k: usize) -> [f64; 2] {
        let (x, y, z) = (&self.x[i], &self.y[j], &self.z[k]);
        [x[0] + y[0] + z[0] + self.shift[0], x[1] + y[1] + z[1] + self.shift[1]]
    }
}

/// An image's answers over a grid of lines, a row of words each: the lines that are in, and those to ask corner by
/// corner.
struct Answers {
    stride: usize,
    held: Vec<u64>,
    ask: Vec<u64>,
}

impl Answers {
    fn new(rows: usize, n: usize, of: impl Fn(usize, usize) -> Line) -> Answers {
        let stride = n.div_ceil(64);
        let mut a = Answers { stride, held: vec![0; rows * stride], ask: vec![0; rows * stride] };
        for r in 0..rows {
            for k in 0..n {
                let (at, bit) = (r * stride + k / 64, 1 << (k % 64));
                match of(r, k) {
                    Line::Out => {}
                    Line::In => a.held[at] |= bit,
                    Line::Ask => a.ask[at] |= bit,
                }
            }
        }
        a
    }

    fn row(&self, r: usize) -> impl Iterator<Item = (u64, u64)> + '_ {
        let at = r * self.stride..(r + 1) * self.stride;
        self.held[at.clone()].iter().copied().zip(self.ask[at].iter().copied())
    }
}

/// Sets, from bit `at` on, the bits set in `w`.
#[inline(always)]
fn or_word(bits: &mut [u32], at: u64, w: u64) {
    let (from, wide) = ((at / 32) as usize, u128::from(w) << (at % 32));
    for k in 0..3 {
        let part = (wide >> (32 * k)) as u32;
        if part != 0 {
            bits[from + k] |= part;
        }
    }
}

/// The 64 bits from bit `at` on; those past the end are 0.
#[inline(always)]
fn word_at(bits: &[u32], at: u64) -> u64 {
    let from = (at / 32) as usize;
    let part = |k: usize| u128::from(bits.get(from + k).copied().unwrap_or(0)) << (32 * k);
    ((part(0) | part(1) | part(2)) >> (at % 32)) as u64
}

/// `g`'s corners inside its silhouette: HullVolumeVoxels' `vox = mymin + AuPoint(ix, iy, iz) * voxelSize`, then IsInside
/// (OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:9874-9966; IsInside,
/// OpenShoresMain@1c4a45c src/lib/math/auscsilhouette.cpp:77-112). With `shift`, the grid is the one of the hull moved
/// by `shift` feet and each corner is tested at its place less `shift` against the unmoved silhouette: the silhouette
/// moves with the hull (PaintSilhouette and IsPointInSilhouette both put its images' origin at Center(),
/// OpenShoresMain@1c4a45c src/lib/math/auscsilhouette.cpp:201-266), so this is the moved hull's test without drawing
/// it again, up to the last bit of the doubles. The corners keep their moved coordinates, which a voxel is keyed by.
fn compute_voxels(g: &GridSpec, shift: &Vec3) -> HullVoxels {
    let axes: [Vec<f64>; 3] = std::array::from_fn(|a| (0..g.n[a] as usize).map(|i| g.min[a] + i as f64 * VOXEL_FT).collect());
    let mut bits = vec![0; (g.n[0] * g.n[1] * g.n[2] / 32.0).ceil() as usize];
    if g.single {
        bits[0] = 1;
    } else if let Some(s) = &g.sil {
        sample_into(s, &axes, shift, &mut bits);
    }
    HullVoxels { rev: Rev::mint(), axes, bits: Arc::new(bits), shares: Keyed::default() }
}

/// Sets the bit of each corner of the grid `axes` (moved by `shift`) inside `s`.
///
/// IsInside is three image tests, each of which barely depends on one axis, so each image is asked once per cell of
/// the other two axes (line_answer), and a corner is in when all three say so. Only where an image's answer can change
/// along the line (its two ends fall in different pixels) is that image asked again at each corner. The extents tests
/// are hoisted per axis.
fn sample_into(s: &Arc<Silhouette>, axes: &[Vec<f64>; 3], shift: &Vec3, bits: &mut [u32]) {
    // IsInside's extents tests: z against the XY image's, y against the XZ image's, x against the YZ image's.
    let e = s.extents();
    let r: [_; 3] = std::array::from_fn(|a| open_range(&axes[a], shift[a], e.min[a], e.max[a]));
    let [nx, ny, nz] = std::array::from_fn(|a| r[a].len());
    if nx == 0 || ny == 0 || nz == 0 {
        return;
    }
    let inner: [Vec<f64>; 3] = std::array::from_fn(|a| axes[a][r[a].clone()].iter().map(|v| v - shift[a]).collect());
    let [a, b, c] = super::silhouette::lookup_matrices(s).map(|m| Products::new(&m, &inner));
    // The XZ image per (x, z), its line along y; the YZ image per (y, z), along x; the XY image per (x, y), along z.
    let in_b = Answers::new(nx, nz, |i, k| line_answer(&s.xz, b.at(i, 0, k), b.at(i, ny - 1, k)));
    let in_c = Answers::new(ny, nz, |j, k| line_answer(&s.yz, c.at(0, j, k), c.at(nx - 1, j, k)));
    let (n1, n2) = (axes[1].len() as u64, axes[2].len() as u64);
    for i in 0..nx {
        for j in 0..ny {
            let on_a = line_answer(&s.xy, a.at(i, j, 0), a.at(i, j, nz - 1));
            if on_a == Line::Out {
                continue;
            }
            let at = (((r[0].start + i) as u64) * n1 + (r[1].start + j) as u64) * n2 + r[2].start as u64;
            for (w, ((b_in, b_ask), (c_in, c_ask))) in in_b.row(i).zip(in_c.row(j)).enumerate() {
                let sure = if on_a == Line::In { b_in & c_in } else { 0 };
                let mut out = sure;
                // A corner a trace from a pixel edge: the image whose line it is on is asked at the corner itself.
                let mut ask = (b_in | b_ask) & (c_in | c_ask) & !sure;
                while ask != 0 {
                    let bit = ask.isolate_lowest_one();
                    ask ^= bit;
                    let k = w * 64 + bit.trailing_zeros() as usize;
                    let holds = (on_a == Line::In || in_img(&s.xy, a.at(i, j, k)))
                        && (b_in & bit != 0 || in_img(&s.xz, b.at(i, j, k)))
                        && (c_in & bit != 0 || in_img(&s.yz, c.at(i, j, k)));
                    if holds {
                        out |= bit;
                    }
                }
                if out != 0 {
                    or_word(bits, at + w as u64 * 64, out);
                }
            }
        }
    }
}

// ------------------------------------------------------------------ counting

/// How many distinct voxels the hulls add, as QMap<AuPoint, bool> keeps them (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5293): a voxel is
/// its exact corner (AuPoint operator<, OpenShoresMain@5972fc2 src/lib/math/aupoint.h:387, compares exactly), so two hulls share a voxel only where their corners are the
/// same doubles. Each hull's voxels count except those an earlier hull already has.
///
/// Counted per hull: a hull's share depends on its own voxels and those of the earlier hulls whose corners can meet
/// its own, so an edit recounts only the hulls it changed and the later hulls those reach. Gives the total and each
/// hull's share.
fn count_voxels(hulls: &[Arc<HullVoxels>], keep: bool) -> (f64, Vec<f64>) {
    let each: Vec<f64> = hulls
        .iter()
        .enumerate()
        .map(|(j, h)| {
            let earlier: Vec<&HullVoxels> = hulls[..j].iter().filter(|o| h.may_share(o)).map(|o| &**o).collect();
            if keep {
                h.shares.get_or(earlier.iter().map(|o| o.rev).collect(), || new_voxels(h, &earlier))
            } else {
                new_voxels(h, &earlier)
            }
        })
        .collect();
    (js_sum(each.iter().copied()), each)
}

impl HullVoxels {
    /// Whether two grids' corner ranges meet on every axis: a corner coordinate both have lies in both ranges (each grid's
    /// corners increase along an axis), so grids that fail this share no voxel.
    fn may_share(&self, o: &HullVoxels) -> bool {
        (0..3).all(|a| match (self.axes[a].first(), self.axes[a].last(), o.axes[a].first(), o.axes[a].last()) {
            (Some(h0), Some(h1), Some(o0), Some(o1)) => !(o1 < h0 || o0 > h1),
            _ => false,
        })
    }
}

/// Per coordinate of `axis`, the index of the same double in `other`. Both are corner coordinates on the metre
/// grid (`min + i * voxelSize`, increasing): a coordinate equal to other[j] is within rounding of other[0] + j metres,
/// so j is the nearest whole number of metres from other[0], and only it and its neighbors are compared, exactly.
fn same_corners(axis: &[f64], other: &[f64]) -> Vec<Option<usize>> {
    axis.iter()
        .map(|v| {
            let j = js_round((v - other[0]) / VOXEL_FT);
            [j, j - 1.0, j + 1.0].into_iter().find(|j| *j >= 0.0 && *j < other.len() as f64 && other[*j as usize] == *v).map(|j| j as usize)
        })
        .collect()
}

/// An earlier hull with corners at the same coordinates on every axis: this hull's corner to theirs on x and y, and along
/// z the runs of corners that go up together (from here, from there, how many).
struct Shared<'v> {
    h: &'v HullVoxels,
    x: Vec<Option<usize>>,
    y: Vec<Option<usize>>,
    z: Vec<(usize, usize, usize)>,
}

/// How many of `h`'s voxels no hull in `hulls` has.
fn new_voxels(h: &HullVoxels, hulls: &[&HullVoxels]) -> f64 {
    let earlier: Vec<Shared> = hulls
        .iter()
        .filter_map(|o| {
            let [x, y, z] = std::array::from_fn(|a| same_corners(&h.axes[a], &o.axes[a]));
            let mut runs: Vec<(usize, usize, usize)> = vec![];
            for (i, j) in z.iter().enumerate().filter_map(|(i, j)| Some((i, (*j)?))) {
                match runs.last_mut() {
                    Some(r) if r.0 + r.2 == i && r.1 + r.2 == j => r.2 += 1,
                    _ => runs.push((i, j, 1)),
                }
            }
            (x.iter().any(Option::is_some) && y.iter().any(Option::is_some) && !runs.is_empty()).then_some(Shared { h: o, x, y, z: runs })
        })
        .collect();
    if earlier.is_empty() {
        return h.bits.iter().map(|w| u64::from(w.count_ones())).sum::<u64>() as f64;
    }
    let [n0, n1, n2] = [0, 1, 2].map(|a| h.axes[a].len());
    let mut total = 0;
    let mut line = vec![0u64; n2.div_ceil(64)];
    for ix in 0..n0 {
        for iy in 0..n1 {
            let row = (ix as u64 * n1 as u64 + iy as u64) * n2 as u64;
            for (w, bits) in line.iter_mut().enumerate() {
                *bits = word_at(&h.bits, row + w as u64 * 64);
            }
            if n2 % 64 != 0 {
                line[n2 / 64] &= (1 << (n2 % 64)) - 1;
            }
            if line.iter().all(|w| *w == 0) {
                continue;
            }
            for e in &earlier {
                let (Some(ox), Some(oy)) = (e.x[ix], e.y[iy]) else { continue };
                let from = (ox as u64 * e.h.axes[1].len() as u64 + oy as u64) * e.h.axes[2].len() as u64;
                for &(i, j, n) in &e.z {
                    let mut k = 0;
                    while k < n {
                        // Up to the end of this word of the line.
                        let at = i + k;
                        let take = (64 - at % 64).min(n - k);
                        let theirs = word_at(&e.h.bits, from + (j + k) as u64) & (!0 >> (64 - take));
                        line[at / 64] &= !(theirs << (at % 64));
                        k += take;
                    }
                }
            }
            total += line.iter().map(|w| u64::from(w.count_ones())).sum::<u64>();
        }
    }
    total as f64
}

// ------------------------------------------------------------------ the volume

/// The Hull parts that count, in part order.
fn hulls(d: &Design) -> impl Iterator<Item = &Arc<Part>> {
    live_of(d, &[HULL]).into_iter().filter(|p| matches!(p.body, PartBody::List { .. }))
}

impl HullPiece {
    fn voxels(&self) -> Option<&Arc<HullVoxels>> {
        (self.grid.single || self.grid.sil.is_some()).then(|| self.voxels.get_or_init(|| Arc::new(compute_voxels(&self.grid, &[0.0; 3]))))
    }
}

fn past_limit(b: &Bounds, t: &Vec3) -> bool {
    (0..3).any(|a| !(b.min[a] + t[a] >= -HULL_SIZE_LIMIT_FT && b.max[a] + t[a] <= HULL_SIZE_LIMIT_FT))
}

fn volume_of(d: &Arc<Design>) -> Result<&HullVolumeParts, SohError> {
    once(&d.memo.get_or_init(Box::default).hull_volume, || {
        let ext = |p: &Arc<Part>| part_faces(p).and_then(face_list_extents);
        let out_of_bounds: Vec<PartId> = hulls(d).filter(|p| ext(p).is_some_and(|b| past_limit(&b, &[0.0; 3]))).map(|p| p.id).collect();
        let plan = compact_old_plan(d)?.map(|p| f64::from(p.hull_volume));
        if !out_of_bounds.is_empty() {
            return Ok(HullVolumeParts { silhouettes: 0.0, voxels: 0.0, box_: 0.0, volume: plan, old_plan: plan, out_of_bounds, zero_parts: vec![] });
        }
        let mut sum = 0u32;
        // AuScParts::HullExtents (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5561-5585) over AuScHull::HullExtents
        // (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9961-9968): hulls with faces.
        let mut all: Option<Bounds> = None;
        let mut voxels = vec![];
        // Each hull's place in `voxels`, when it has one.
        let mut places = vec![];
        for p in hulls(d) {
            let piece = hull_piece(d, p)?;
            sum = sum.wrapping_add(piece.sil_vol);
            places.push((p.id, piece.voxels().map(|_| voxels.len())));
            voxels.extend(piece.voxels().cloned());
            if part_faces(p).is_none_or(|m| m.faces() == 0) {
                continue;
            }
            let e = ext(p).unwrap_or(Bounds { min: [0.0; 3], max: [0.0; 3] });
            all = Some(all.map_or(e, |b| Bounds { min: std::array::from_fn(|a| js_min(b.min[a], e.min[a])), max: std::array::from_fn(|a| js_max(b.max[a], e.max[a])) }));
        }
        let size = all.map_or([0.0; 3], |b| std::array::from_fn(|a| b.max[a] - b.min[a]));
        let ext_vol = size[0] * size[1] * size[2];
        let box_ = f64::from(to_uint32((ext_vol * CUBIC_METERS_PER_CUBIC_FOOT).ceil()));
        let (vox, each) = count_voxels(&voxels, true);
        let sum = f64::from(sum);
        let least = if box_ < vox && box_ < sum {
            box_
        } else if vox < sum {
            vox
        } else {
            sum
        };
        let zero_parts = places.into_iter().filter(|(_, at)| at.is_none_or(|k| each[k] == 0.0)).map(|x| x.0).collect();
        Ok(HullVolumeParts { silhouettes: sum, voxels: vox, box_, volume: plan.or(Some(least)), old_plan: plan, out_of_bounds, zero_parts })
    })
}

/// HullVolume's three estimates and its pick (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5287-5322). Kept with the design.
pub fn hull_volume_parts(d: &Arc<Design>) -> Result<HullVolumeParts, SohError> {
    volume_of(d).cloned()
}

/// The hull volume in cubic metres, as the game measures it at finalize (AuScParts::HullVolume, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5287-5322): the least of the summed silhouette volumes, the 1 m voxel count
/// and the box of the hull extents. None when a hull reaches past the game's size limit, HULL_SIZE_LIMIT_FT
/// (hull_volume_parts' `out_of_bounds`): not computed. A compact Old Plan's volume when the design has one (:5289-5291),
/// whatever the hulls.
pub fn hull_volume(d: &Arc<Design>) -> Result<Option<f64>, SohError> {
    Ok(volume_of(d)?.volume)
}

/// The grid corners the hulls would hold if the whole design were moved by `offset_ft` feet: HullVolume's voxel count
/// (`hull_volume_parts(d).voxels`) for the moved design, without moving it. Each hull keeps its silhouette, which moves
/// with it (compute_voxels), and its grid is rounded again from its moved extents onto the game's whole-metre corners
/// (`min + i * voxelSize`), so two hulls share a corner only where the game's doubles would be the same: double counting
/// stays as the game has it. 0 when a moved hull would reach past the size limit (the volume isn't computed there). A
/// compact Old Plan doesn't enter: the count is the hulls' alone. The moved grids aren't kept; the design's own hull
/// pieces are, in `held`, for the next count (a search makes up to a thousand).
pub fn grid_count_at(d: &Arc<Design>, offset_ft: &Vec3, held: &mut GridPieces) -> Result<f64, SohError> {
    if *offset_ft == [0.0; 3] {
        // 0 past the size limit.
        return Ok(volume_of(d)?.voxels);
    }
    let Some(grids) = grids_at(d, offset_ft, held)? else { return Ok(0.0) };
    let voxels: Vec<_> = grids.iter().map(|g| Arc::new(compute_voxels(g, offset_ft))).collect();
    Ok(count_voxels(&voxels, false).0)
}

/// The grids of `d`'s hulls moved by `t` feet, in part order; None when a moved hull would reach past the size limit.
pub fn grids_at(d: &Arc<Design>, t: &Vec3, held: &mut GridPieces) -> Result<Option<Vec<GridSpec>>, SohError> {
    let list = match &mut held.list {
        Some(l) => l,
        none => none.insert(hulls(d).map(|p| Ok(DesignPiecesDesignPiece { faces: part_faces(p).map_or(0, |m| m.faces()), piece: hull_piece(d, p)? })).collect::<Result<_, SohError>>()?),
    };
    if list.iter().any(|x| x.faces > 0 && past_limit(&x.piece.ext, t)) {
        return Ok(None);
    }
    Ok(Some(list.iter().map(|x| &x.piece).filter(|p| p.grid.single || p.grid.sil.is_some()).map(|p| grid_of(p.grid.sil.clone(), &p.ext, t)).collect()))
}

/// A grid's bits as the sampler has them, moved by `shift` (`__voxelBits`): for the harness.
pub fn voxel_bits(g: &GridSpec, shift: &Vec3) -> Arc<Vec<u32>> {
    compute_voxels(g, shift).bits
}

/// The corners these grids hold together and what each adds, moved by `shift` (`__countGrids`): for the harness.
pub fn count_grids(grids: &[GridSpec], shift: &Vec3) -> (f64, Vec<f64>) {
    count_voxels(&grids.iter().map(|g| Arc::new(compute_voxels(g, shift))).collect::<Vec<_>>(), false)
}

/// A holder of hull pieces for one search (grid_count_at's `held`).
pub fn new_grid_pieces() -> GridPieces {
    GridPieces::default()
}

/// Where, along each axis, moving the design changes what grid_count_at counts: the offsets, in feet from 0 up to one
/// metre, at which a whole-metre grid plane meets one of a hull's
/// - pixel edges: IsPointInSilhouette rounds a corner's projection to the nearest pixel
///   (OpenShoresMain@1c4a45c src/lib/math/auscsilhouette.cpp:258-266), so with half-metre pixels the answer can change
///   twice a metre in each image that sees the axis;
/// - silhouette extents: IsInside's strict tests against the triangles' extents
///   (OpenShoresMain@1c4a45c src/lib/math/auscsilhouette.cpp:77-90);
/// - rounding ties of its grid: the rounded `min` or `max` of the hull's own face extents jumps a metre
///   (OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:9920-9943).
///
/// Between two neighboring events the count is the same (the grid corners all fall in the same pixels, inside the same
/// extents, on the same grid), so a search tests one offset inside each interval. Sorted, each one once.
pub fn grid_events(d: &Arc<Design>) -> Result<Vec<Vec<f64>>, SohError> {
    const VS: f64 = VOXEL_FT;
    let wrap = |v: f64, m: f64| ((v % m) + m) % m;
    let mut out: [Vec<f64>; 3] = Default::default();
    for p in hulls(d).filter(|p| part_faces(p).is_some_and(|m| m.faces() > 0)) {
        let piece = hull_piece(d, p)?;
        for (a, out) in out.iter_mut().enumerate() {
            out.extend([wrap(VS / 2.0 - piece.ext.min[a], VS), wrap(VS / 2.0 - piece.ext.max[a], VS)]);
        }
        let Some(s) = &piece.grid.sil else { continue };
        let e = s.extents();
        for (a, out) in out.iter_mut().enumerate() {
            out.extend([wrap(-e.min[a], VS), wrap(-e.max[a], VS)]);
        }
        for m in super::silhouette::lookup_matrices(s) {
            for row in 0..2 {
                // c * (g - t) + m = j + 1/2 for a corner g on the metre grid: t = -(1/2 - m) / c, every half pixel period.
                let (k, c) = axis_of(&m, row);
                let half = 1.0 / c.abs();
                let mut v = wrap(-(0.5 - m[12 + row]) / c, half);
                while v < VS {
                    out[k].push(v);
                    v += half;
                }
            }
        }
    }
    let tidy = |list: Vec<f64>| {
        let mut sorted: Vec<f64> = list.into_iter().map(|v| if v >= VS { v - VS } else { v }).collect();
        sorted.sort_by(|x, y| x.partial_cmp(y).unwrap_or(Ordering::Equal));
        let mut uniq: Vec<f64> = vec![];
        for v in sorted {
            if uniq.last().is_none_or(|u| v - u > 1e-9) {
                uniq.push(v);
            }
        }
        uniq
    };
    Ok(out.into_iter().map(tidy).collect())
}

/// The grid of every Hull part that has one, in part order, as hull_volume_parts counts them (kept with it). Empty when
/// the volume isn't computed (a hull past the size limit). For finding where the grid already holds corners.
pub fn hull_grids(d: &Arc<Design>) -> Result<Vec<HullGrid>, SohError> {
    if !volume_of(d)?.out_of_bounds.is_empty() {
        return Ok(vec![]);
    }
    let mut out = vec![];
    for p in hulls(d) {
        let piece = hull_piece(d, p)?;
        if let Some(v) = piece.voxels() {
            out.push(HullGrid { part_id: p.id, axes: v.axes.to_vec(), n: piece.grid.n.to_vec(), bits: v.bits.clone() });
        }
    }
    Ok(out)
}

/// A coordinate in feet rounded to the game's whole-metre grid as HullVolumeVoxels rounds a hull's extents (FROUND).
pub fn grid_round(v: f64) -> f64 {
    fround(v, VOXEL_FT)
}
