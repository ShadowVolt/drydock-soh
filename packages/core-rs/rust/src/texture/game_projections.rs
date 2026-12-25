// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The game designer's texture projections on faces, ported number for number (texture/game-projections.ts): Project,
//! Cylindrical and Spherical (`project_uv`), and Unwrap by Facing's plane frame (`facing_frame_uv`). The game facts behind
//! the first three are listed in build/project_uv.rs's header. Faces that may come from several meshes are `&[FaceOf]`, and
//! each face's UVs come back a corner each, in the order of its triangles.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::format::clamp::FaceOf;
use crate::format::errors::SohError;
use crate::geometry::rasterise::{fuzzy_eq, FUZZ};
use crate::js::jsmath::{acos, atan2, cos, sin};
use crate::js::jsnum::{fround, js_max, to_js_string};
use crate::mesh::{Columns, Mesh};
use crate::model::args::{quoted, FromValue};
use crate::model::mat4::Mat4;
use crate::planned::Makers;
use crate::vec3::{cross, dot, sub, unit_div_or_same, Vec2, Vec3};
use crate::wire::Value;
use std::f64::consts::PI;
use std::ops::Range;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

named! {
    pub enum ProjectMode {
        Planar = "planar",
        Cylindrical = "cylindrical",
        Spherical = "spherical",
    }
}

/// The size and reps the projections take: `size` (feet) for planar and cylindrical, `reps` for the round two.
#[derive(Clone, Default)]
pub struct ProjectOptions {
    /// Feet per texture tile: along grid X and Y (planar), along the axis (cylindrical). Spherical takes none.
    pub size: Option<f64>,
    /// Tiles round the full turn (cylindrical, spherical) and pole to pole (spherical). 10 by default.
    pub reps: Option<f64>,
}

#[derive(Clone, Copy)]
pub struct CheckOptionsResult {
    pub size: f64,
    pub reps: f64,
}

/// What the plane frames take (by Facing, by Face, and the three by Edges).
#[derive(Clone, Default)]
pub struct FrameOptions {
    /// The dialog's degrees: 2 when left out.
    pub angle_tol_deg: Option<f64>,
    /// The grid axis v follows, 0 x, 1 y, 2 z: y when left out, as the dialog starts; `Some(None)` is Align to grid off.
    pub align_axis: Option<Option<u8>>,
    /// The designer's grid plane; the design's own axes when left out.
    pub grid: Option<Mat4>,
}

impl FrameOptions {
    pub(crate) fn frame_uv(&self, faces: &[FaceOf<'_>], size: f64, angle_tol_deg: f64) -> Result<Vec<Vec<Vec2>>, SohError> {
        facing_frame_uv(faces, size, angle_tol_deg, self.align_axis.unwrap_or(Some(1)), self.grid.as_ref())
    }
}

/// The size a frame's caller gives.
pub(crate) fn check_size(what: &str, size_ft: f64) -> Result<(), SohError> {
    if size_ft.is_finite() && size_ft > 0.0 { Ok(()) } else { Err(SohError::new(format!("{what}: the size is a number of feet above 0"))) }
}

/// The game dialogs' default reps (OpenShoresMain@1c4a45c
/// src/lib/designer/spacecraft/appearance/ausctexturecylindricaldlg.cpp:56, OpenShoresMain@1c4a45c
/// src/lib/designer/spacecraft/appearance/ausctexturesphericaldlg.cpp:56).
const DEFAULT_REPS: f64 = 10.0;

// ---- Ported from the game's maths. ----

/// PI as the float PIf (OpenShoresMain@1c4a45c src/lib/math/aumath.h:90-93); PI itself is a double
/// (OpenShoresMain@1c4a45c src/lib/math/aumath.h:40).
const PI_F: f64 = std::f32::consts::PI as f64;

/// IsFuzzyZero (OpenShoresMain@1c4a45c src/lib/math/aumath.h:154-157).
fn is_fuzzy_zero(r: f64) -> bool {
    r.abs() <= FUZZ
}

/// GreaterThanOrFuzzyEquals (OpenShoresMain@1c4a45c src/lib/math/aumath.h:217-220).
fn greater_than_or_fuzzy_eq(high: f64, low: f64) -> bool {
    high - low >= -FUZZ
}

/// AuPoint::ArcTangent_2D(x, y) (OpenShoresMain@1c4a45c src/lib/math/aupoint.h:534-557): atan2(y, x), except that a y
/// within FUZZ of 0 gives 0 (x at least −FUZZ) or π, and otherwise an x within FUZZ of 0 gives ±π/2. So a point on the
/// axis gets longitude 0.
pub fn arc_tangent2_d(x: f64, y: f64) -> f64 {
    if is_fuzzy_zero(y) {
        return if greater_than_or_fuzzy_eq(x, 0.0) { 0.0 } else { PI };
    }
    if is_fuzzy_zero(x) {
        return if greater_than_or_fuzzy_eq(y, 0.0) { PI / 2.0 } else { -PI / 2.0 };
    }
    atan2(y, x)
}

/// AuPoint::PolarIncline (OpenShoresMain@1c4a45c src/lib/math/aupoint.h:577-582): the angle above the XY plane,
/// ArcTangent_2D(Length_2D, z).
pub fn polar_incline(p: &Vec3) -> f64 {
    arc_tangent2_d((p[0] * p[0] + p[1] * p[1]).sqrt(), p[2])
}

/// An AuMatrix4x4's C[]: column-major, C[col·4 + row]. Our Mat4 is row-major, so this is its transpose.
type Cols = [f64; 16];

fn to_cols(m: &Mat4) -> Cols {
    std::array::from_fn(|i| m[(i % 4) * 4 + i / 4])
}

/// AuMatrix4x4::RotateY(a) (OpenShoresMain@1c4a45c src/lib/math/aumatrix4x4.h:1351-1417): this · Ry(a), in place, as the
/// game trims it.
fn rotate_y(m: &mut Cols, a: f64) {
    let (c, s) = (cos(a), sin(a));
    for r in 0..4 {
        let (x, z) = (m[r], m[8 + r]);
        m[r] = x * c + z * -s;
        m[8 + r] = x * s + z * c;
    }
}

/// AuMatrix4x4::inv (OpenShoresMain@1c4a45c src/lib/math/aumatrix4x4.h:1607-1673), which Inverse runs on a copy of C
/// (OpenShoresMain@1c4a45c src/lib/math/aumatrix4x4.h:401-445): Gauss-Jordan in place with partial pivoting. The game
/// goes on with a half-inverted matrix when a pivot is 0; here that is null.
fn inv(a: &mut Cols) -> bool {
    const N: usize = 4;
    let mut swap = [0usize; N];
    for l in 0..N {
        let (pr, pp) = (l * N, l * (N + 1));
        let mut j = 0;
        let mut p = a[pp].abs();
        for i in l + 1..N {
            let q = a[pp + (i - l) * N].abs();
            if q > p {
                p = q;
                j = i;
            }
        }
        if p == 0.0 {
            return false;
        }
        if j != 0 {
            swap[l] = j;
            for t in 0..N {
                a.swap(pr + t, N * j + t);
            }
        }
        let p = 1.0 / a[pp];
        for jj in 0..N {
            a[pr + jj] = if jj == l { p } else { a[pr + jj] * p };
        }
        for i in (0..N).filter(|i| *i != l) {
            let q = a[i * N + l];
            if q == 0.0 {
                continue;
            }
            for jj in 0..N {
                if jj == l {
                    a[i * N + jj] = -q * p;
                } else if a[pr + jj] != 0.0 {
                    a[i * N + jj] -= a[pr + jj] * q;
                }
            }
        }
    }
    for l in (0..N - 1).rev() {
        let j = swap[l];
        if j != 0 {
            for i in 0..N {
                a.swap(l + i * N, j + i * N);
            }
        }
    }
    true
}

/// AuMatrix4x4::Project (OpenShoresMain@1c4a45c src/lib/math/aumatrix4x4.h:857-938): C times the column (x, y, z, 1),
/// divided by w unless w is 0 or 1.
fn project(c: &Cols, p: &Vec3) -> Vec3 {
    let [x, y, z] = *p;
    let r: [f64; 4] = if x == 0.0 && y == 0.0 && z == 0.0 {
        [c[12], c[13], c[14], c[3] + c[7] + c[11] + c[15]]
    } else {
        let part = |k: usize, v: f64| if v == 0.0 { [0.0; 4] } else { [c[k] * v, c[k + 1] * v, c[k + 2] * v, c[k + 3] * v] };
        let (i, j, k) = (part(0, x), part(4, y), part(8, z));
        std::array::from_fn(|n| i[n] + j[n] + k[n] + c[12 + n])
    };
    let w = r[3];
    if w != 0.0 && w != 1.0 { [r[0] / w, r[1] / w, r[2] / w] } else { [r[0], r[1], r[2]] }
}

/// The longitudes of a triangle's three corners, fixed at the seam as AuScTri::TextureCylindrical and TextureSpherical
/// do (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:755-763, 804-812): a corner past +π/2 drops 2π when another
/// corner of the same triangle is below −π/2, the test made on the unfixed longitudes.
fn seam_fixed(ll: [f64; 3]) -> [f64; 3] {
    let low = |i: usize| ll[i % 3] < -PI / 2.0;
    std::array::from_fn(|i| if ll[i] > PI / 2.0 && (low(i + 1) || low(i + 2)) { ll[i] - PI * 2.0 } else { ll[i] })
}

/// A projection's inverse frame and its numbers. Each gives a triangle's three UVs (floats, as the game stores them,
/// OpenShoresMain@1c4a45c src/lib/math/aupoint.h:3180) from its three positions.
struct Projection {
    inverse: Cols,
    mode: ProjectMode,
    size: f64,
    reps: f64,
}

impl Projection {
    fn uvs(&self, p: [&Vec3; 3]) -> [Vec2; 3] {
        let g = p.map(|q| project(&self.inverse, q));
        match self.mode {
            ProjectMode::Planar => self.planar(&g),
            ProjectMode::Cylindrical => self.cylindrical(&g),
            ProjectMode::Spherical => self.spherical(&g),
        }
    }

    fn around(&self, g: &[Vec3; 3]) -> [f64; 3] {
        seam_fixed(g.map(|q| arc_tangent2_d(q[0], q[1]))).map(|ll| fround((ll / (PI * 2.0)) * self.reps))
    }

    /// AuScTri::TextureProject (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:778-790): g = grid⁻¹·p, divided by the
    /// size; u = g.x, v = g.y.
    fn planar(&self, g: &[Vec3; 3]) -> [Vec2; 3] {
        g.map(|g| [fround(g[0] / self.size), fround(g[1] / self.size)])
    }

    /// AuScTri::TextureCylindrical (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:737-776): t = grid · RotateY(π/2), so
    /// the local point l = t⁻¹·p is (−g.z, g.y, g.x) and the axis is grid X. u = longitude(l)/2π · reps, the longitude
    /// ArcTangent_2D(l.x, l.y) fixed at the seam on grid +Z; v = l.z/size, along the axis.
    fn cylindrical(&self, l: &[Vec3; 3]) -> [Vec2; 3] {
        let u = self.around(l);
        std::array::from_fn(|i| [u[i], fround(l[i][2] / self.size)])
    }

    /// AuScTri::TextureSpherical (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:792-825): g = grid⁻¹·p, the center the
    /// grid origin and the poles on grid Z. u = longitude/2π · reps, the longitude ArcTangent_2D(g.x, g.y) fixed at the seam
    /// on grid −X; v = (latitude + PIf/2)/PIf · reps, the latitude PolarIncline (AuGlobeLL::SetFromGlobeLocation,
    /// OpenShoresMain@1c4a45c src/lib/math/auglobell.h:528-532). v uses the float PIf where u uses PI
    /// (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:815-820), so a pole's v is 2.8e-8·reps off 0: a quirk kept. reps
    /// covers the whole turn in u but only pole to pole in v, so a square tile is drawn 2:1 wide at the equator.
    fn spherical(&self, g: &[Vec3; 3]) -> [Vec2; 3] {
        let u = self.around(g);
        std::array::from_fn(|i| [u[i], fround(((polar_incline(&g[i]) + PI_F / 2.0) / PI_F) * self.reps)])
    }
}

// ---- Drydock's own: checking the inputs and applying a projection to faces and parts. ----

/// The inverse of `grid` as the game works it out (Inverse, OpenShoresMain@1c4a45c src/lib/math/aumatrix4x4.h:401-445),
/// after `turn_y` when given.
pub fn inverse_of(grid: &Mat4, turn_y: bool) -> Result<[f64; 16], SohError> {
    if !grid.iter().all(|x| x.is_finite()) {
        return Err(SohError::new("the grid is a transform: 16 finite numbers, a 4×4 matrix row by row (see translation, rotation)"));
    }
    let mut c = to_cols(grid);
    if turn_y {
        rotate_y(&mut c, PI / 2.0);
    }
    if !inv(&mut c) {
        return Err(SohError::new("the grid has no inverse (a scale of zero flattens it), so nothing can be projected onto it"));
    }
    Ok(c)
}

/// The size and the reps a projection goes by, or why it can't.
pub fn check_options(mode: ProjectMode, opts: &ProjectOptions) -> Result<CheckOptionsResult, SohError> {
    let reps = opts.reps.unwrap_or(DEFAULT_REPS);
    if mode != ProjectMode::Spherical && !opts.size.is_some_and(|s| s.is_finite() && s != 0.0) {
        return Err(SohError::new(format!(
            "a {} projection needs a size: the feet per texture tile, a finite number that isn't 0, got {}",
            mode.name(),
            opts.size.map_or_else(|| "undefined".to_owned(), to_js_string)
        )));
    }
    if !(reps.fract() == 0.0 && (0.0..=65535.0).contains(&reps)) {
        return Err(SohError::new(format!("reps is the tiles round a full turn, a whole number from 0 to 65535 (the game's limit), got {}", to_js_string(reps))));
    }
    Ok(CheckOptionsResult { size: opts.size.unwrap_or(1.0), reps })
}

/// The game's texture projections, on copies of `faces`: every triangle of every face gets new UVs, worked out from its
/// corners in the coordinates of `grid` (the grid plane, mapping grid coordinates to the design's, as the game's
/// DesignPlane does), g = grid⁻¹·p, in feet:
/// - 'planar' (the designer's Project): u = g.x/size, v = g.y/size, straight along grid Z;
/// - 'cylindrical': round grid X. u = longitude/2π · reps, measured from grid −Z, with the seam on grid +Z; v = g.x/size
///   along the axis;
/// - 'spherical': round the grid origin, poles on grid Z. u = longitude/2π · reps from grid +X, the seam on grid −X; v =
///   (latitude + π/2)/π · reps. A square tile is drawn 2:1 wide at the equator. No size. Angles use the game's fuzzy
///   atan2, so a corner on the axis (within 1e-5 ft) gets longitude 0. Each triangle is mapped on its own: one that
///   crosses the seam has its corners past +π/2 moved back a turn, so its texture doesn't smear across the whole tile.
///   UVs are floats, as the game stores them. `opts.reps` is 10 by default, as in the game's dialogs. Positions,
///   normals, attributes, vertex trailers and polygon edges are copied unchanged. Refuses (SohError) a mode it doesn't
///   know, a missing or zero size for planar and cylindrical, reps that isn't a whole number 0 to 65535, a grid with no
///   inverse, and a corner that isn't a finite position.
pub fn project_uv(faces: &Arc<Mesh>, mode: ProjectMode, grid: &Mat4, opts: &ProjectOptions) -> Result<Arc<Mesh>, SohError> {
    let CheckOptionsResult { size, reps } = check_options(mode, opts)?;
    let p = Projection { inverse: inverse_of(grid, mode == ProjectMode::Cylindrical)?, mode, size, reps };
    let mut uvs: Vec<Vec2> = Vec::with_capacity(faces.corners_len());
    let pos = faces.shape.pos.view();
    for f in 0..faces.faces() {
        for t in pos.tris_of(faces.tris(f)) {
            if !t.iter().all(|q| q.iter().all(|x| x.is_finite())) {
                return Err(SohError::new(format!("face {f} has a corner that isn't a finite position")));
            }
            uvs.extend(p.uvs(t));
        }
    }
    let mut c = Columns::of(faces);
    c.uv = faces.uv.set((0u32..).zip(uvs));
    // New faces: the mapping hints of the old ones go.
    c.hints = None;
    Ok(c.finish(Some(faces)))
}

// ---- Unwrap by Facing's plane. ----

fn is_zero(v: &Vec3) -> bool {
    *v == [0.0; 3]
}

/// AuScTri::RecalcNormal (OpenShoresMain@1c4a45c src/lib/math/auscface.h:833-841): unit(unit(V2 − V0) × unit(V1 − V0)).
fn tri_normal_of(t: &[Vec3; 3]) -> Vec3 {
    unit_div_or_same(&cross(&unit_div_or_same(&sub(&t[2], &t[0])), &unit_div_or_same(&sub(&t[1], &t[0]))))
}

/// AuScTri::Collapsed's first test (two corners within FUZZ), as the quad's FaceNormal reads it; the exact-dot test
/// aside.
fn collapsed(t: &[Vec3; 3]) -> bool {
    if fuzzy_eq(&t[0], &t[1]) || fuzzy_eq(&t[1], &t[2]) || fuzzy_eq(&t[2], &t[0]) {
        return true;
    }
    dot(&unit_div_or_same(&sub(&t[1], &t[0])), &unit_div_or_same(&sub(&t[2], &t[0]))).abs() == 1.0
}

/// A face's kind and its triangles' places.
struct Placed<'a> {
    kind: u8,
    tris: &'a [[Vec3; 3]],
}

fn normal_of(f: &Placed) -> Vec3 {
    match f.tris {
        [] => [0.0, 0.0, 1.0],
        [first, second, ..] if f.kind == 2 && collapsed(first) => tri_normal_of(second),
        [first, ..] => tri_normal_of(first),
    }
}

/// The game's FaceNormal: a quad's first triangle's normal, its second's when the first is collapsed
/// (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:2873-2879); a triangle's or a polygon's first triangle's
/// (OpenShoresMain@1c4a45c src/lib/math/auscface.h:2441-2444, OpenShoresMain@1c4a45c src/lib/math/auscface.h:3046-3052).
pub fn game_face_normal((m, f): FaceOf<'_>) -> Vec3 {
    let mut tris = m.shape.pos.view().tris_of(m.tris(f)).map(|t| t.map(|p| *p));
    let first: Vec<[Vec3; 3]> = tris.by_ref().take(2).collect();
    normal_of(&Placed { kind: m.kind(f), tris: &first })
}

/// AuPoint::ArbitraryAxis (OpenShoresMain@1c4a45c src/lib/math/aupoint.h:259-276): (0,1,0) × n for a vector near
/// vertical, else (0,0,1) × n; unit, or null for zero.
fn arbitrary_axis(n: &Vec3) -> Option<Vec3> {
    let near = n[0].abs() < 1.0 / 64.0 && n[1].abs() < 1.0 / 64.0;
    let a = cross(&if near { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] }, n);
    (!is_zero(&a)).then(|| unit_div_or_same(&a))
}

/// The plane's x axis of FacePlane: a quad's V3 − V0, unit (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:3425-3433;
/// V3 is the second triangle's middle corner, OpenShoresMain@1c4a45c src/lib/math/auscface.h:2891-2897), any other
/// face's ArbitraryAxis of its normal (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:1609-1617). Null when there is
/// none: the game's then makes a plane of NaNs, so such a face gets zero UVs here.
fn face_plane_x(f: &Placed, n: &Vec3) -> Option<Vec3> {
    match f.tris {
        [first, second, ..] if f.kind == 2 => Some(unit_div_or_same(&sub(&second[1], &first[0]))),
        _ => arbitrary_axis(n),
    }
}

/// Column `k` of a column-major matrix (an AuMatrix4x4's C[]), its first three rows.
fn col(c: &Cols, k: usize) -> Vec3 {
    [c[k * 4], c[k * 4 + 1], c[k * 4 + 2]]
}

/// AuMatrix4x4::RotateX (OpenShoresMain@1c4a45c src/lib/math/aumatrix4x4.h:1278-1345): column 1 becomes c·col1 + s·col2,
/// column 2 −s·col1 + c·col2, in place.
fn rotate_x(m: &mut Cols, a: f64) {
    let (c, s) = (cos(a), sin(a));
    for r in 0..4 {
        let (y, z) = (m[4 + r], m[8 + r]);
        m[4 + r] = y * c + z * s;
        m[8 + r] = y * -s + z * c;
    }
}

/// AuMatrix4x4::RotateZ (OpenShoresMain@1c4a45c src/lib/math/aumatrix4x4.h:1424-1490): column 0 becomes c·col0 + s·col1,
/// column 1 −s·col0 + c·col1, in place.
fn rotate_z(m: &mut Cols, a: f64) {
    let (c, s) = (cos(a), sin(a));
    for r in 0..4 {
        let (x, y) = (m[r], m[4 + r]);
        m[r] = x * c + y * s;
        m[4 + r] = x * -s + y * c;
    }
}

/// AuPoint::CalculateRotation(vx, vy) (OpenShoresMain@1c4a45c src/lib/math/aupoint.cpp:599-640): the Euler angles (about
/// X, Y, then Z) of the plane of unit vectors vx and vy, with AuMatrix3x3(AuPoint) (OpenShoresMain@1c4a45c
/// src/lib/math/aumatrix3x3.h:20-61) and AuPoint / AuMatrix3x3 (OpenShoresMain@1c4a45c src/lib/math/aupoint.cpp:63-69)
/// for the Z angle. Each angle within FUZZ of 0 is snapped to 0, so a face a hair off an axis gets that axis's frame
/// exactly.
fn calculate_rotation(vx: &Vec3, vy: &Vec3) -> Vec3 {
    let x = if is_zero(vx) { [1.0, 0.0, 0.0] } else { unit_div_or_same(vx) };
    let y = if !is_zero(vy) {
        *vy
    } else if x == [0.0, 1.0, 0.0] {
        [-1.0, 0.0, 0.0]
    } else if x == [0.0, -1.0, 0.0] {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let y = unit_div_or_same(&y);
    let mut rot = [0.0; 3];
    let z = cross(&x, &y);
    if z[1] != 0.0 {
        rot[0] = -atan2(z[1], z[2]);
        if z[0] != 0.0 {
            rot[1] = atan2(z[0], (z[2] * z[2] + z[1] * z[1]).sqrt());
        }
    } else if z[0] != 0.0 {
        rot[1] = atan2(z[0], z[2]);
    } else if z[2] < 0.0 {
        rot[1] = PI;
    }
    // AuMatrix3x3(rot) with rot.z still 0: a sine or cosine of exactly ±1 zeroes its partner.
    let cs = |a: f64| {
        let c = cos(a);
        if c.abs() == 1.0 {
            return (c, 0.0);
        }
        let s = sin(a);
        (if s.abs() == 1.0 { 0.0 } else { c }, s)
    };
    let ((cx, sx), (cy, sy), (cz, sz)) = (cs(rot[0]), cs(rot[1]), cs(0.0));
    let v0 = [cy * cz, -cy * sz, sy];
    let v1 = [cx * sz + sx * sy * cz, cx * cz - sx * sy * sz, -sx * cy];
    let v2 = [sx * sz - cx * sy * cz, sx * cz + cx * sy * sz, cx * cy];
    // The x axis over the matrix.
    let tem = |k: usize| v0[k] * x[0] + v1[k] * x[1] + v2[k] * x[2];
    rot[2] = atan2(tem(1), tem(0));
    rot.map(|r| if r.abs() <= FUZZ { 0.0 } else { r })
}

/// DEG2RADf, the float degrees-to-radians factor (OpenShoresMain@1c4a45c src/lib/math/aumath.h:94).
fn deg2rad_f() -> f64 {
    fround(PI_F / 180.0)
}

/// AuPoint::AngleTo (OpenShoresMain@1c4a45c src/lib/math/aupoint.h:562-573).
fn angle_to(a: &Vec3, b: &Vec3) -> f64 {
    let d = dot(a, b);
    if d >= 1.0 {
        0.0
    } else if d <= -1.0 {
        PI
    } else if d == 0.0 {
        PI / 2.0
    } else {
        acos(d)
    }
}

/// The x and y axes of a reference face's frame, None where the game makes a plane of NaNs.
fn frame_of(f: &Placed, n: &Vec3, axis: Option<Vec3>) -> Option<[Vec3; 2]> {
    let x0 = face_plane_x(f, n)?;
    let y0 = unit_div_or_same(&cross(n, &x0));
    // fplane.Rotate(FacePlane().GetRotation()): the Euler angles of the plane (each within FUZZ snapped to 0), applied to
    // the identity about X, then Y, then Z.
    let rot = calculate_rotation(&x0, &y0);
    let mut c: Cols = crate::model::mat4::identity();
    rotate_x(&mut c, rot[0]);
    rotate_y(&mut c, rot[1]);
    rotate_z(&mut c, rot[2]);
    // RotateX(PI), the flip.
    rotate_x(&mut c, PI);
    // UnProjectVector(axis) in this frame (its transpose: the frame is a rotation), its ZRotation, less π/2.
    let zrot = axis.map_or(0.0, |a| arc_tangent2_d(dot(&a, &col(&c, 0)), dot(&a, &col(&c, 1))) - PI / 2.0);
    if zrot != 0.0 {
        rotate_z(&mut c, zrot);
    }
    Some([col(&c, 0), col(&c, 1)])
}

/// AuScFaceList::TextureUnwrapByFacing (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:5918-5990) on `faces`, size
/// `size` feet, with `grid` the designer's grid plane (grid coordinates to the design's; the design's own axes when left
/// out): the faces are taken to grid coordinates by its inverse and everything below is worked out there, normals
/// included (Transform(gridPlane.Inverse()), OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:5921; AuScTri::Transform
/// makes the normals again, OpenShoresMain@1c4a45c src/lib/math/auscface.h:927-933). The game then moves the faces back
/// (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:5989), which rounds their positions; here they are left as they
/// are. The first face not done is the reference, and every face not done whose normal is within `angle_tol_deg` (the
/// dialog's float degrees, DEG2RADf; OpenShoresMain@1c4a45c
/// src/lib/designer/spacecraft/appearance/ausctextureunwrapdlg.cpp:378-384) of its normal is projected on the
/// reference's plane. That plane is FacePlane's rotation (x as face_plane_x, y = n × x, z = n), turned half a turn about
/// its x (RotateX(PI): y and z flip), then about its z by zrot so that its y follows grid axis `align_axis` (0 x, 1 y, 2
/// z; zrot = ZRotation(UnProjectVector(axis)) − π/2 through ArcTangent_2D with its fuzz, so an axis along the normal
/// gives −π/2; no turn when zrot is 0). AuScTri::TextureProject then gives each corner u = its local x / size, v = its
/// local y / size (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:778-790), floats. The plane is built as the game
/// builds it: Rotate(FacePlane().GetRotation()), the plane's Euler angles out (CalculateRotation, which snaps an angle
/// within FUZZ to 0) and back in about X, Y, Z. FacePlane's axes are taken as worked out above, where the game reads
/// them back from its plane matrix (RotateToPlane), and each corner is unprojected through the frame's transpose, where
/// the game inverts it: both differ from the game's only in rounding.
///
/// The reference face is always in its own group: at a tolerance of 0 a normal whose length is a hair under 1 reads as off
/// itself, and the game then comes back to that face again and again until its count runs out, and leaves the rest
/// (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:5918-5990). A face whose first triangle has no area has no normal, so no
/// plane: it isn't laid, and its list comes back empty.
pub fn facing_frame_uv(design_faces: &[FaceOf<'_>], size: f64, angle_tol_deg: f64, align_axis: Option<u8>, grid: Option<&Mat4>) -> Result<Vec<Vec<Vec2>>, SohError> {
    let inverse = grid.map(|g| inverse_of(g, false)).transpose()?;
    let mut tris: Vec<[Vec3; 3]> = vec![];
    let of: Vec<Range<usize>> = design_faces
        .iter()
        .map(|(m, f)| {
            let from = tris.len();
            // Places only: what the frames read.
            tris.extend(m.shape.pos.view().tris_of(m.tris(*f)).map(|t| t.map(|p| inverse.as_ref().map_or(*p, |i| project(i, p)))));
            from..tris.len()
        })
        .collect();
    let faces: Vec<Placed> = design_faces.iter().zip(&of).map(|((m, f), r)| Placed { kind: m.kind(*f), tris: &tris[r.clone()] }).collect();
    let tol = fround(js_max(0.0, fround(angle_tol_deg)) * deg2rad_f());
    // The dialog's Align to grid off: the game's gridAlign false, so zrot stays 0 (OpenShoresMain@1c4a45c
    // src/lib/math/auscface.cpp:5948-5972).
    let axis = align_axis.map(|a| match a {
        0 => [1.0, 0.0, 0.0],
        1 => [0.0, 1.0, 0.0],
        _ => [0.0, 0.0, 1.0],
    });
    let normals: Vec<Vec3> = faces.iter().map(normal_of).collect();
    let mut out: Vec<Vec<Vec2>> = vec![vec![]; faces.len()];
    let mut done: Vec<bool> = normals.iter().map(is_zero).collect();
    for i in 0..faces.len() {
        if done[i] {
            continue;
        }
        let n = &normals[i];
        let frame = frame_of(&faces[i], n, axis);
        for j in i..faces.len() {
            if done[j] || (j != i && angle_to(&normals[j], n) > tol) {
                continue;
            }
            done[j] = true;
            let uv = |p: &Vec3| frame.map_or([0.0, 0.0], |[x, y]| [fround(dot(p, &x) / size), fround(dot(p, &y) / size)]);
            out[j] = faces[j].tris.iter().flatten().map(uv).collect();
        }
    }
    Ok(out)
}

impl FromValue for ProjectMode {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let mode = if let Value::Str(s) = v { ProjectMode::from_name(s) } else { None };
        mode.ok_or_else(|| SohError::new(format!("a projection is planar, cylindrical or spherical, got {}", quoted(Some(v)))))
    }
}
