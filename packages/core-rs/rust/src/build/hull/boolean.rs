// SPDX-License-Identifier: MIT
//! The difference, intersection or union of two closed solids (build/hull/boolean.ts): contacts, then arrange, then each
//! region of the cut surface kept or dropped by where it lies in the other solid, then the repair of what the cut left
//! thin, then the checks. Faces the cut never touched come back as they are given, slivers and all.
//!
//! **The repair** splits T-junctions, then takes slivers away: by a flip, by a point of the meeting line moved onto an
//! edge or merged into a corner, or by triangulating the flat patch round one again with points added inside. No point
//! goes further than SNAP_FT in all from where it started, no face of the target leaves the plane it was cut from (the
//! cutter's may bend by under SNAP_FT), and nothing is moved onto or out of an untouched face. A thin triangle that is
//! left is kept and counted when it is at least THIN_FLOOR_FT across, has area and is lit from the front; else refused.
//!
//! **Straight seams** (`leave_out_diagonals`): a side whose four corners aren't in one plane is two triangles. The meeting line bends at
//! their diagonal and back at the side's edge, and a row of such sides gives a seam with teeth. So the points on the diagonals of bent sides
//! are left out after the repair, and the line runs straight from edge to edge. Those sides then leave the planes they were cut from, by no
//! more than they bend themselves; no other side does. Where something lies on the skin that would move, the points stay (lying.rs).
//!
//! **Faces** (FACES.md): what is left of a face the cut touched is one face again, or one for each piece of it. `boolean_joined`
//! also cuts each of these once more, whole, without the points that only the triangles inside the two faces put there: so cut
//! after cut leaves no more triangles than the shape needs.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::cdt::{refine, Fatten};
use crate::build::fresh_look::hides_uvs;
use crate::build::hull::arrange::{adjacency, arrange, ekey, Arranged, EdgeKey, Piece, PieceOn};
use crate::build::hull::bevel::cut::orient2;
use crate::build::hull::contacts::{contacts_or_near_miss, edges_of, metric, other, taken_first, ContactError, Contacts, NearMiss, PointKey, WedgeRelation, WALL_FT};
use crate::build::hull::faces::{faces_of, number_by_stored, two_at};
use crate::build::hull::fold::{flat_together, FACE_FLAT_FT};
use crate::build::hull::frames::point_text;
use crate::build::hull::lying::{height_over, Diagonals, Spot, REACH_FT, STAYS_FT};
use crate::build::hull::kernel::{bary_corner, closest_on_tri, corner_of, edge_crossing, edge_uses, face_faults, group_ids, lerp_corner, mesh_faces, new_group, plane_axes, segment_distance, signed_volume, to_mesh, winding_number, Corner, EdgeUses, FaceFaults, HullMesh, MeshTri, Tri, TriGrid, NO_GROUP, SNAP_FT};
use crate::build::hull::recut::{cut_again, hidden_lines, loops_in, pieces_of, NewOutline, OldFace, HIDDEN_UV};
use crate::build::hull::regions::sliver2;
use crate::build::hull::thin::{faults_by_face, first_noted, noted_faults, same_places, FlatFaces};
use crate::build::hull::welded_view::welded_view;
use crate::build::shapes::MIN_EDGE_FT;
use crate::checks::diagnostics_shape::is_sliver;
use crate::checks::report::box_of_faces;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::units::FEET_PER_METER;
use crate::geometry::normals::{fallback_min_dot, Welder};
use crate::geometry::relight::behind_dot;
use crate::geometry::rasterise::{tri_collapsed, tri_normal, FUZZ};
use crate::given::Which;
use crate::js::jsmath;
use crate::js::jsnum::{js_max, js_min, js_round, to_fixed};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::commands::{patched_attr, AttrPatch};
use crate::model::mat4::{multiply, scaling, translation};
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{add, add_scaled, box_of, cross, distance, dot, length, lerp, mid, same_bytes, scale, sub, unit_recip_or_zero as unit, Vec2, Vec3};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The narrowest a thin triangle the repair can't clear may be and still be kept: 0.1 mm, in feet.
pub const THIN_FLOOR_FT: f64 = 0.1 / 1000.0 * FEET_PER_METER;
/// How far off a face of the target, in feet, the union reads whether the target lies on its outer side too.
const INNER_STEP: f64 = 10.0 * FUZZ;
/// How far from a corner of the cutter, in feet, the cutter may come out of the target for the corner to be at the edge of the cut and not at
/// a thin wall: about 3 cm.
const EDGE_FT: f64 = 10.0 * SNAP_FT;
/// How many times the repair moves points and triangulates faces again, at most.
const REPAIR_ROUNDS: u32 = 3;
/// The most points one call of the retriangulation adds inside one face, past twice the points on its outline.
const STEINER_EXTRA: f64 = 16.0;
/// The most triangles one face may hold for the repair to triangulate it again: a bound on the work.
const PATCH_MOST: usize = 600;
/// How far a point left out of the meeting line may be, square to the bent side it is on, off the line without it: as far as the side's
/// fourth corner is off the plane of the other three, and at most this.
const BEND_MOST_FT: f64 = 1.0;
/// The most a triangle may turn, in degrees, where a point is left out of the meeting line.
const TURN_MOST_DEG: f64 = 25.0;
/// How near the cutter's wall an edge of the target runs along it, in feet.
const ALONG_FT: f64 = 0.5;
/// How far such an edge is off the wall, in feet, once the cutter is moved as advised.
const CLEAR_FT: f64 = 0.05;
const MOVE: &str = "move the cutter a little";

named! {
    pub enum BooleanMode {
        Difference = "difference",
        Intersect = "intersect",
        Union = "union",
    }
}

/// A boolean's faces and what it did.
#[derive(Clone)]
pub struct BooleanResult {
    pub faces: Arc<Mesh>,
    /// Which solid each face came from.
    pub origin: Vec<Which>,
    /// The closed loops of the line where the two solids met, as they are in the result: welded ids valid in `to_mesh(faces)` and their positions.
    pub seams: Vec<BooleanResultSeam>,
    /// The lowest index of a face of the target the meeting line crossed.
    pub first_cut_face: Option<u32>,
    /// Triangles split at a corner lying on their edge.
    pub repaired_t_junctions: f64,
    /// Points of the meeting line moved onto an edge of either solid to clear a sliver.
    pub moved_to_edge: f64,
    /// Sliver edges flipped.
    pub flipped: f64,
    /// Thin triangles left in faces the cut made or rebuilt (slivers as faceFaults counts them) that the repair couldn't clear and kept, since each is at least THIN_FLOOR_FT across at its narrowest, has area, and has every corner normal within 89 degrees of its own.
    pub thin_kept: f64,
    /// How far the cutter was moved, or its faces at most in making it a little larger or smaller, in feet, so that the cut could be made; 0 for a cutter kept where it is.
    pub cutter_moved: f64,
    /// Corners of the cutter just under the target's surface, at the edge of the cut, that were moved onto it.
    pub corners_moved: f64,
    /// Points on the diagonals of bent sides that were left out of the meeting line, with those beside them inside a side.
    pub left_out: f64,
    /// The edge of the target that all of the thin triangles kept come from, and what clears them; None where there are none, or no one move of the cutter does.
    pub thin_along: Option<ThinAlong>,
}

/// An edge of the target that a wall of the cutter runs along, so near that thin faces are left between the two.
#[derive(Clone, Debug)]
pub struct ThinAlong {
    /// From end to end, as far as it goes on beside the wall.
    pub edge: [Vec3; 2],
    /// The way to move the cutter, and how far, for the wall to be CLEAR_FT off that edge and those joined to it.
    pub clear: Vec3,
}

impl ThinAlong {
    /// "where the cutter's wall runs along the edge from (8.0, 10.0, 5.4) to (8.0, 40.0, 6.6); move it 0.06 ft toward +x"
    pub(crate) fn said(&self) -> String {
        let [a, b] = self.edge.each_ref().map(point_text);
        format!("where the cutter's wall runs along the edge from {a} to {b}; move it {} toward {}", metric(length(&self.clear)), way_text(&self.clear))
    }

    /// The same for the cutter as it was before it was moved by `delta`. None where it was clear there.
    fn before(self, delta: &Vec3) -> Option<ThinAlong> {
        let way = unit(&self.clear);
        let by = length(&self.clear) + dot(&way, delta);
        (by > 0.0).then(|| ThinAlong { clear: scale(&way, hundredths(by)), ..self })
    }
}

/// A length rounded up to a hundredth of a foot, as it is told.
fn hundredths(ft: f64) -> f64 {
    (ft * 100.0 - 1e-3).ceil() / 100.0
}

/// A direction for a message: "+x", or by its shares of the three axes where it runs along none of them.
fn way_text(way: &Vec3) -> String {
    let u = unit(way);
    match (0..3).find(|k| u[*k].abs() > 0.9998) {
        Some(k) => format!("{}{}", if u[k] > 0.0 { '+' } else { '-' }, ['x', 'y', 'z'][k]),
        None => format!("({})", u.map(|x| to_fixed(js_round(x * 100.0) / 100.0 + 0.0, 2)).join(", ")),
    }
}

#[derive(Clone)]
pub struct BooleanResultSeam {
    pub ids: Vec<u32>,
    pub pos: Vec<Vec3>,
}

/// Options for booleanFaces. `new_faces`: the cutter's faces in the result keep their own attribute bytes (`Own`, the default), or take those of the target's first cut face with `from_cut` applied over them (when the meeting line crossed no face of the target, the cutter's own). `what` begins every refusal ("can't cut the shapes" when left out).
#[derive(Clone, Default)]
pub struct BooleanOptions {
    pub new_faces: Option<BooleanOptionsNewFaces>,
    pub what: Option<String>,
}

/// Options for booleanFaces.
#[derive(Clone)]
pub enum BooleanOptionsNewFaces {
    Own,
    FromCut { from_cut: AttrPatch },
}

fn order(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

fn center3(t: &Tri) -> Vec3 {
    [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0, (t[0][2] + t[1][2] + t[2][2]) / 3.0]
}

/// Whether two corners at one point carry the same UV, normal and trailer, to rounding: a point on the edge two source triangles share is mixed from each triangle's corners, which can differ in the last bits.
fn same_corner(a: &Corner, b: &Corner) -> bool {
    same_values(a, b) && a.extra.len() == b.extra.len()
}

/// Whether two corners' UVs and normals are within 1e-6 of each other.
fn same_values(a: &Corner, b: &Corner) -> bool {
    (0..2).all(|k| (a.uv[k] - b.uv[k]).abs() <= 1e-6) && (0..3).all(|k| (a.normal[k] - b.normal[k]).abs() <= 1e-6)
}

/// Twice a triangle's area over its longest edge (its shortest altitude), and that edge's length.
fn altitude(t: &Tri) -> (f64, f64) {
    let longest = js_max(js_max(distance(&t[1], &t[0]), distance(&t[2], &t[1])), distance(&t[0], &t[2]));
    (if longest > 0.0 { length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / longest } else { 0.0 }, longest)
}

/// Whether a triangle is a sliver as faceFaults counts one.
fn sliver(t: &Tri) -> bool {
    let (h, longest) = altitude(t);
    is_sliver(h, longest)
}

/// A triangle's normal for the game's winding (clockwise seen from outside), not unit length.
fn facing(t: &Tri) -> Vec3 {
    cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]))
}

/// The corner a triangle's longest edge starts at (the first on a tie).
fn long_edge(t: &Tri) -> usize {
    let side = |j: usize| distance(&t[(j + 1) % 3], &t[j]);
    (1..3).fold(0, |k, j| if side(j) > side(k) { j } else { k })
}

/// A corner facing the other way: its normal negated (0 - x, so no -0 is stored).
fn turned(c: &Corner) -> Corner {
    Corner { normal: c.normal.map(|x| 0.0 - x), ..c.clone() }
}

/// Three corners wound the other way and facing it.
fn turned_over(c: &[Corner; 3]) -> [Corner; 3] {
    [turned(&c[2]), turned(&c[1]), turned(&c[0])]
}

/// A solid's mesh as faces of position-only triangles, for the winding number.
fn solid_faces(m: &HullMesh) -> Arc<Mesh> {
    let mut out = MeshBuilder::new(m.tris.len(), m.tris.len());
    for t in &m.tris {
        for v in t.v {
            out.corner(m.pos[v as usize], [0.0; 3], [0.0; 2], &[]);
        }
        out.face(1, &[], &[], None);
    }
    out.finish(None)
}

type Corners = [Corner; 3];

/// A triangle of the result being built: welded corner ids, corners, attributes, the solid and face it came from.
struct OTri {
    v: [u32; 3],
    c: Corners,
    attr: Rc<Vec<u8>>,
    from: Which,
    face: u32,
    quad_of: Option<usize>,
    dead: bool,
    /// Bit k set when the edge from corner k to the next lies on an edge of the solid's own triangles as given.
    rim: u8,
    /// The corners of the source triangle it lies in, as the result has them (a reversed cutter's turned): a corner added or moved inside it takes its UV, normal and trailer from these. None where they are its own (`c`), as they are on a fixed one and on one that left its source triangle's plane (leave_out_diagonals).
    src: Option<Rc<Corners>>,
    /// Whether it lies where the target's own shells overlap (kept more than once there, or an inner face of the target).
    overlap: bool,
    /// Whether it is a triangle of a face the cut never touched, kept as given: the repair leaves it alone, slivers too.
    fixed: bool,
    /// The face it is of in the result, by a number of `new_group`; NO_GROUP before `faces_again`, and for one that has the
    /// face it was given in, or none.
    group: u32,
}

impl OTri {
    fn src(&self) -> &Corners {
        self.src.as_deref().unwrap_or(&self.c)
    }

    fn src_shared(&self) -> Rc<Corners> {
        self.src.clone().unwrap_or_else(|| Rc::new(self.c.clone()))
    }

    fn rim(&self, k: usize) -> u8 {
        (self.rim >> k) & 1
    }

    /// A new triangle like this one (its solid, face and attributes), on corners v with corners c.
    fn like(&self, v: [u32; 3], c: Corners, rim: u8, src: Rc<Corners>) -> OTri {
        OTri { v, c, attr: self.attr.clone(), from: self.from, face: self.face, quad_of: None, dead: false, rim, src: Some(src), overlap: self.overlap, fixed: false, group: self.group }
    }
}

/// The difference (a less b), intersection or union of the closed solids `a` (the target) and `b` (the cutter), as faces in the game's winding, closed and wound outward. Faces of either solid the meeting line doesn't touch, that are kept as they are, come back as they were. Refuses, with `what` first: anything contacts or arrange refuse; for a difference, where the cutter's wedge round a line lies inside the target's (four faces would meet there); a cutter wholly inside the target in a difference or union (a hidden cavity); a difference that removes nothing or all of the target, and an intersection that keeps nothing; a difference that would cut through a wall or floor under SNAP_FT thick, where moving the cutter a few mm off it doesn't work; a sliver the repair can't clear that is under THIN_FLOOR_FT across, has no area or is lit from past 89 degrees; and a result that fails the final checks. A face of the target that was lit from behind before stays so and refuses nothing, in pieces too; the original refuses every cut of such a hull.
pub fn boolean_faces(a: &Arc<Mesh>, b: &Arc<Mesh>, mode: BooleanMode, opts: &BooleanOptions) -> Result<BooleanResult, SohError> {
    boolean_by(a, b, mode, opts, Ways { by_face: true, join: false, diagonals: None })
}

/// boolean_faces, and then each face the cut touched cut again as a whole: for the user's own cuts. Where that can't be, as
/// boolean_faces.
pub fn boolean_joined(a: &Arc<Mesh>, b: &Arc<Mesh>, mode: BooleanMode, opts: &BooleanOptions) -> Result<BooleanResult, SohError> {
    let by = |join| boolean_by(a, b, mode, opts, Ways { by_face: true, join, diagonals: None });
    by(true).or_else(|_| by(false))
}

/// boolean_joined, or with `join` false boolean_faces, for parts that something may lie on: `diagonals` says where the seam keeps its points for that.
pub(crate) fn boolean_under(a: &Arc<Mesh>, b: &Arc<Mesh>, mode: BooleanMode, opts: &BooleanOptions, join: bool, diagonals: &Diagonals) -> Result<BooleanResult, SohError> {
    let by = |join| boolean_by(a, b, mode, opts, Ways { by_face: true, join, diagonals: Some(diagonals) });
    if join { by(true).or_else(|_| by(false)) } else { by(false) }
}

/// boolean_faces, refused at any triangle too thin to keep, no fault or not: for a caller that then cuts another way.
pub(crate) fn boolean_faces_unless_thin(a: &Arc<Mesh>, b: &Arc<Mesh>, mode: BooleanMode, opts: &BooleanOptions) -> Result<BooleanResult, SohError> {
    boolean_by(a, b, mode, opts, Ways { by_face: false, join: false, diagonals: None })
}

/// How a boolean goes about it: whether a thin triangle is judged by its face or refused as such, and whether the faces it
/// touched are cut again whole. `diagonals`: where points stay in the seam on the diagonals of bent sides; None: nowhere.
#[derive(Clone, Copy)]
struct Ways<'a> {
    by_face: bool,
    join: bool,
    diagonals: Option<&'a Diagonals>,
}

enum BooleanAttemptError {
    NearMiss { err: SohError, miss: NearMiss },
    Other(SohError),
}

impl From<SohError> for BooleanAttemptError {
    fn from(err: SohError) -> Self {
        BooleanAttemptError::Other(err)
    }
}

impl From<ContactError> for BooleanAttemptError {
    fn from(err: ContactError) -> Self {
        match err {
            ContactError::NearMiss { err, miss } => BooleanAttemptError::NearMiss { err, miss },
            ContactError::Other(err) => BooleanAttemptError::Other(err),
        }
    }
}

/// Scales `m` around its bounding-box center by `factors` (each within [0.95, 1.05]).
fn micro_scale(m: &Arc<Mesh>, center: &Vec3, factors: &Vec3) -> Result<Arc<Mesh>, SohError> {
    let neg = translation(&center.map(|x| -x));
    let pos = translation(center);
    let mat = multiply(&pos, &multiply(&scaling(factors), &neg));
    transform_faces(m, &mat)
}

/// When a boolean hits a near miss within SNAP_FT (corners too close, or in a difference a wall too thin), retries with small moves of the cutter, so that cuts are not refused over millimeters. The full checks run on each try. The moves depend on where the two solids are and on nothing else, so a cutter and its mirror image across the ship are moved as mirror images. In a difference no move takes away a wall that the cutter as given leaves.
fn boolean_by(a: &Arc<Mesh>, b: &Arc<Mesh>, mode: BooleanMode, opts: &BooleanOptions, ways: Ways<'_>) -> Result<BooleanResult, SohError> {
    // Only a difference leaves walls: elsewhere the two are as close as they were given.
    let once = |b: &Arc<Mesh>| match boolean_once(a, b, mode, opts, ways) {
        Err(BooleanAttemptError::NearMiss { err, miss }) if miss.wall && mode != BooleanMode::Difference => Err(BooleanAttemptError::Other(err)),
        r => r,
    };
    let (orig_err, miss) = match once(b) {
        Ok(res) => return Ok(res),
        Err(BooleanAttemptError::Other(e)) => return Err(e),
        Err(BooleanAttemptError::NearMiss { err, miss }) => (err, miss),
    };
    const MAX_SHIFT: f64 = 2.5 * SNAP_FT;
    let given = to_mesh(b);
    let skin = Skin::of(a);
    let try_with = |moved: Arc<Mesh>| -> Result<BooleanResult, BooleanAttemptError> {
        let mut res = once(&moved)?;
        let now = to_mesh(&moved);
        if mode == BooleanMode::Difference && skin.loses_a_wall(&given, &now) {
            return Err(BooleanAttemptError::Other(orig_err.clone()));
        }
        res.cutter_moved = given.pos.iter().zip(&now.pos).fold(0.0, |far, (p, q)| js_max(far, distance(p, q)));
        Ok(res)
    };
    let try_shift = |delta: Vec3| -> Result<BooleanResult, BooleanAttemptError> {
        let mut res = try_with(transform_faces(b, &translation(&delta))?)?;
        res.thin_along = res.thin_along.and_then(|x| x.before(&delta));
        Ok(res)
    };

    // 1. Iterative exact micro-snap onto the near-missed corner/surface (preserves user alignment), or off a thin wall.
    let mut total = [0.0; 3];
    let mut cur = miss;
    for _ in 0..4 {
        let next = add(&total, &cur.snap);
        if length(&cur.snap) <= 1e-12 || length(&next) > MAX_SHIFT {
            break;
        }
        match try_shift(next) {
            Ok(res) => return Ok(res),
            Err(BooleanAttemptError::NearMiss { miss: m2, .. }) => {
                total = next;
                cur = m2;
            }
            Err(BooleanAttemptError::Other(_)) => break,
        }
    }

    // 2. Clearance shifts along the near-miss axis (preserves coplanarity on orthogonal axes); from a wall only further off it.
    let mut tried: Vec<Vec3> = vec![total];
    let seen = |list: &[Vec3], d: &Vec3| list.iter().any(|x| distance(x, d) <= 1e-9);
    let snap_len = length(&miss.snap);
    if snap_len > 1e-12 {
        let u = scale(&miss.snap, 1.0 / snap_len);
        let clear = js_max(0.5 * SNAP_FT, 1.25 * SNAP_FT - miss.dist);
        let far: &[f64] = if miss.wall { &[clear, 1.6 * SNAP_FT, 2.1 * SNAP_FT] } else { &[-clear, -1.6 * SNAP_FT, -2.1 * SNAP_FT, 1.6 * SNAP_FT] };
        for mag in far {
            let delta = scale(&u, *mag);
            if seen(&tried, &delta) {
                continue;
            }
            tried.push(delta);
            match try_shift(delta) {
                Ok(res) => return Ok(res),
                Err(BooleanAttemptError::NearMiss { miss: m2, .. }) => {
                    let follow = add(&delta, &m2.snap);
                    if length(&m2.snap) > 1e-12 && length(&follow) <= MAX_SHIFT && !seen(&tried, &follow) {
                        tried.push(follow);
                        if let Ok(res) = try_shift(follow) {
                            return Ok(res);
                        }
                    }
                }
                Err(BooleanAttemptError::Other(_)) => {}
            }
        }
    }

    // A cutter that only touched the target is never pushed into it.
    if miss.wall && miss.dist == 0.0 {
        return Err(orig_err);
    }

    // 3. Symmetric micro-scale along the offending axes around the cutter's center (handles symmetric double-sided near-misses); smaller
    // only, for walls.
    let (Some(of_b), Some(of_a)) = (box_of_faces(b), box_of_faces(a)) else { return Err(orig_err) };
    let c = mid(&of_b.min, &of_b.max);
    let half = [0, 1, 2].map(|k| (of_b.max[k] - of_b.min[k]) * 0.5);
    for sign in if miss.wall { &[-1.0][..] } else { &[-1.0, 1.0] } {
        let mut changed = false;
        let mut factors = [1.0; 3];
        for k in 0..3 {
            let off = miss.snap[k].abs();
            if off > FUZZ && half[k] > 4.0 * SNAP_FT {
                let delta_k = if *sign < 0.0 { off } else { 1.25 * SNAP_FT };
                let f = (half[k] + sign * delta_k) / half[k];
                if (0.95..=1.05).contains(&f) {
                    factors[k] = f;
                    changed = true;
                }
            }
        }
        if changed {
            if let Ok(res) = micro_scale(b, &c, &factors).map_err(BooleanAttemptError::from).and_then(&try_with) {
                return Ok(res);
            }
        }
    }

    // 4. Deterministic tiny axis and 3D micro-epsilon nudges for oblique edge-edge near-misses. Each axis goes first to the side of the
    // target the cutter is on, so that the two sides of a ship get mirrored nudges.
    let from = mid(&of_a.min, &of_a.max);
    let [x, y, z] = [0, 1, 2].map(|k| if c[k] < from[k] - FUZZ { -1.25 * SNAP_FT } else { 1.25 * SNAP_FT });
    for delta in [
        [x, 0.0, 0.0],
        [-x, 0.0, 0.0],
        [0.0, y, 0.0],
        [0.0, -y, 0.0],
        [0.0, 0.0, z],
        [0.0, 0.0, -z],
        [x, 0.7 * y, 0.5 * z],
        [-x, -0.7 * y, -0.5 * z],
    ] {
        if seen(&tried, &delta) {
            continue;
        }
        tried.push(delta);
        if let Ok(res) = try_shift(delta) {
            return Ok(res);
        }
    }

    Err(orig_err)
}

fn boolean_once(a: &Arc<Mesh>, b: &Arc<Mesh>, mode: BooleanMode, opts: &BooleanOptions, Ways { by_face, join, diagonals }: Ways<'_>) -> Result<BooleanResult, BooleanAttemptError> {
    let what = opts.what.as_deref().unwrap_or("can't cut the shapes");
    let refuse = |text: String| Err(BooleanAttemptError::Other(SohError::new(format!("{what}: {text}"))));
    let patch = match &opts.new_faces {
        Some(BooleanOptionsNewFaces::FromCut { from_cut }) => Some(from_cut),
        _ => None,
    };
    let c = contacts_or_near_miss(a, b, what)?;
    let corners_moved = if mode == BooleanMode::Difference { thin_floor(a, b, &c, what)? } else { 0.0 };
    let r = arrange(&c, what)?;
    if mode == BooleanMode::Difference {
        if let Some(l) = r.lines.iter().find(|l| l.wedge == WedgeRelation::BInA) {
            return refuse(format!("the cut would leave four faces meeting along the line at {}; {MOVE}", point_text(&mid(&l.pos[0], &l.pos[l.pos.len() - 1]))));
        }
    }

    // ---- classing: each region once
    let mut fates = Fates::of(&c, &r, a, b, mode, what)?;

    // ---- the faces the cutter's pieces and faces take
    let first_cut_face = c.segs.iter().filter(|s| s.tri.of == Which::A).map(|s| c.a.tris[s.tri.i as usize].face).min();
    let flip_b = mode == BooleanMode::Difference;
    // The cutter's faces as the result holds them: the same mesh when kept as they are.
    let b_out = if flip_b || patch.is_some() { cutter_faces(b, flip_b, patch, first_cut_face.map(|f| a.attr(f)))? } else { b.clone() };
    let original = [a, &b_out];
    let meshes = [&c.a, &c.b];

    // ---- the triangles kept, welded
    let mut w = Welder::new();
    let mut tris: Vec<OTri> = vec![];
    let mut pieces_of: [HashMap<u32, Vec<&Piece>>; 2] = Default::default();
    let mut per_tri: [HashMap<u32, u32>; 2] = Default::default();
    for p in &r.pieces {
        pieces_of[p.from as usize].entry(p.face).or_default().push(p);
        *per_tri[p.from as usize].entry(p.tri).or_default() += 1;
    }
    let mut untouched_region: [HashMap<u32, u32>; 2] = Default::default();
    for u in &r.untouched {
        untouched_region[u.from as usize].insert(u.face, u.region);
    }
    // For whole pieces (a source triangle left uncut and kept once), the index in `tris` of each source triangle's.
    let mut whole_at: [HashMap<u32, usize>; 2] = Default::default();
    // Which edges of a piece lie on its source triangle's edges (within FUZZ at both ends).
    let rim_of = |m: &HullMesh, tri: u32, cs: &Corners| {
        let v = m.tris[tri as usize].v.map(|v| &m.pos[v as usize]);
        let mut bits = 0;
        for k in 0..3 {
            let (p, q) = (&cs[k].pos, &cs[(k + 1) % 3].pos);
            if (0..3).any(|j| {
                let (s0, s1) = (v[j], v[(j + 1) % 3]);
                segment_distance(p, p, s0, s1).d <= FUZZ && segment_distance(q, q, s0, s1).d <= FUZZ
            }) {
                bits |= 1 << k;
            }
        }
        bits
    };
    for x in [Which::A, Which::B] {
        let xi = x as usize;
        let (own, m) = (original[xi], meshes[xi]);
        let flip = x == Which::B && flip_b;
        // Each source triangle's corners as the result has them (see OTri.src), once per triangle.
        let mut srcs: HashMap<u32, Rc<Corners>> = HashMap::new();
        for face in 0..own.faces() {
            if let Some(&region) = untouched_region[xi].get(&face) {
                let copies = fates.fate(x, region, None);
                if copies == 0 {
                    continue;
                }
                let over = fates.overlap(x, region);
                let attr = Rc::new(own.attr(face).to_vec());
                let quad = own.kind(face) == 2;
                for _ in 0..copies {
                    let base = tris.len();
                    for (ti, t) in own.tris(face).enumerate() {
                        let cs = [0, 1, 2].map(|k| corner_of(own, t * 3 + k));
                        let v = cs.each_ref().map(|c| w.id(&c.pos));
                        tris.push(OTri { v, c: cs, attr: attr.clone(), from: x, face, quad_of: quad.then_some(base + 1 - ti.min(1)), dead: false, rim: 7, src: None, overlap: over, fixed: true, group: NO_GROUP });
                    }
                }
                continue;
            }
            let Some(list) = pieces_of[xi].get(&face) else { continue };
            let attr = Rc::new(if x == Which::B { own.attr(face).to_vec() } else { list[0].attr.clone() });
            for p in list {
                let copies = fates.fate(x, p.region, p.on);
                if copies == 0 {
                    continue;
                }
                let cs = if flip { turned_over(&p.c) } else { p.c.clone() };
                let rim = rim_of(m, p.tri, &cs);
                let src = srcs.entry(p.tri).or_insert_with(|| {
                    let t = &m.tris[p.tri as usize];
                    let given = [0, 1, 2].map(|k: usize| Corner { pos: m.pos[t.v[k] as usize], ..t.c[k].clone() });
                    Rc::new(if flip { turned_over(&given) } else { given })
                });
                let over = fates.overlap(x, p.region);
                for _ in 0..copies {
                    let v = cs.each_ref().map(|c| w.id(&c.pos));
                    if copies == 1 && per_tri[xi].get(&p.tri) == Some(&1) {
                        whole_at[xi].insert(p.tri, tris.len());
                    }
                    tris.push(OTri { v, c: cs.clone(), attr: attr.clone(), from: x, face, quad_of: None, dead: false, rim, src: Some(src.clone()), overlap: over, fixed: false, group: NO_GROUP });
                }
            }
        }
    }
    // Two whole halves of a quad, both kept, are still a quad.
    for (m, whole) in meshes.iter().zip(&whole_at) {
        for (ti, k) in whole {
            if let Some(o) = m.tris[*ti as usize].quad_of.and_then(|q| whole.get(&q)) {
                tris[*k].quad_of = Some(*o);
            }
        }
    }
    let pos: Vec<Vec3> = (0..w.count() as u32).map(|i| w.at(i)).collect();

    // ---- the operation's own refusals, from what is kept
    let kept_from = |x: Which| tris.iter().any(|t| t.from == x);
    if mode == BooleanMode::Difference {
        let all_a = r.untouched.iter().all(|u| u.from != Which::A || fates.fate(Which::A, u.region, None) > 0) && r.pieces.iter().all(|p| p.from != Which::A || fates.fate(Which::A, p.region, p.on) > 0);
        if all_a && !kept_from(Which::B) {
            return refuse("the cutter doesn't reach the target, so the cut would remove nothing; move the cutter so it crosses the target's surface".into());
        }
        if !kept_from(Which::A) {
            return refuse("the cutter covers the whole target, so the cut would remove all of it; move the cutter so it crosses the target's surface".into());
        }
    }
    if mode == BooleanMode::Intersect && tris.is_empty() {
        return refuse("the cutter doesn't reach the target, so their intersection is empty; move the cutter so it crosses the target's surface".into());
    }

    // ---- repair
    // The target's own corners (as contacts left them), which the repair never moves.
    let count = pos.len() as u32;
    let mut corner: HashSet<u32> = HashSet::new();
    for p in &c.a.pos {
        let g = w.id(p);
        if g < count {
            corner.insert(g);
        }
    }
    // Which of arrange's seams each point of the meeting line is on: the repair never joins two of them.
    let mut seam_of: HashMap<u32, HashSet<u32>> = HashMap::new();
    for (si, s) in r.seams.iter().enumerate() {
        for p in &s.pos {
            let g = w.id(p);
            if g < count {
                seam_of.entry(g).or_default().insert(si as u32);
            }
        }
    }
    let numbers = [a, b].map(|m| number_by_stored(faces_of(welded_view(m)), m.faces()));
    let inner = inner_points(&c, [a, b].map(|m| &welded_view(m).uses), &numbers, &|p| w.find(p).filter(|g| *g < count));
    let mut mesh = Repair { origins: pos.iter().map(|p| vec![*p]).collect(), pos, tris, corner, seam_of, inner, what, moved: 0, flipped: 0 };
    let repaired_t_junctions = mesh.t_junctions()?;
    // Moves and flips first (a move can take away a thin strip that no triangulation could), then each face holding a
    // sliver triangulated again with points added inside; again while either changes something.
    for _ in 0..REPAIR_ROUNDS {
        let moved = mesh.slivers();
        let redone = mesh.retriangulate();
        if moved == 0 && redone == 0 {
            break;
        }
    }
    // The target's faces that were lit from behind before the cut: many ships have some, far from it, and a piece of one has its normals. Only
    // more of them would be this code's doing.
    let given_behind = faces_lit_behind(a);
    // The cutter's own corners, which are points of the shape as the target's are.
    let mut own = mesh.corner.clone();
    own.extend(c.b.pos.iter().map(|p| w.id(p)).filter(|g| *g < count));
    let left_out = mesh.leave_out_diagonals(&numbers, mode == BooleanMode::Union, diagonals);
    mesh.faces_again(&numbers, &own, &given_behind, join);
    // Those too thin to keep as they are, judged once the faces are made.
    let (kept, mut thinner) = mesh.thin_left();
    let thin_kept = kept.len() as u32;
    let too_thin = |t: TooThin| {
        let along = thin_along(&c, &numbers, &[t.at]);
        BooleanAttemptError::Other(t.refusal(along))
    };
    if !by_face && !thinner.is_empty() {
        return Err(too_thin(thinner.swap_remove(0).1));
    }
    let thinner_count = thinner.len();
    let given_thin = mesh.given_thin();

    // ---- faces back, the target's first
    let mut behind_kept = 0.0;
    let mut made_behind: Vec<(Tri, Vec3)> = vec![];
    let mut made = MeshBuilder::new(mesh.tris.len(), mesh.tris.len());
    let mut origin = vec![];
    for x in [Which::A, Which::B] {
        let mut index: Vec<Option<u32>> = vec![None; mesh.tris.len()];
        let mut list: Vec<MeshTri> = vec![];
        let live = |t: &OTri| !t.dead && t.from == x;
        let groups = group_ids(original[x as usize]);
        let mut n = 0;
        for (i, t) in mesh.tris.iter().enumerate() {
            if live(t) {
                index[i] = Some(n);
                n += 1;
            }
        }
        for t in mesh.tris.iter().filter(|t| live(t)) {
            let at = t.v.map(|v| mesh.pos[v as usize]);
            let behind = corners_behind(&at, [0, 1, 2].map(|k| &t.c[k].normal));
            if x == Which::A && given_behind.contains(&t.face) {
                behind_kept += behind.len() as f64;
            } else if let Some(k) = behind.first() {
                made_behind.push((at, at[*k]));
            }
            let group = if t.group == NO_GROUP { groups.get(t.face as usize).copied().unwrap_or(NO_GROUP) } else { t.group };
            list.push(MeshTri { v: t.v, c: t.c.clone(), attr: t.attr.to_vec(), face: t.face, group, quad_of: t.quad_of.and_then(|q| index[q]) });
        }
        let out = match mesh_faces(&HullMesh { pos: mesh.pos.clone(), tris: list }, Some(original[x as usize]), Some("the face")) {
            Ok(out) => out,
            Err(e) => return refuse(format!("the cut would leave a face it can't store ({}); {MOVE}", e.message.strip_prefix("the face: ").unwrap_or(&e.message))),
        };
        made.copy_faces(&out, 0..out.faces());
        origin.resize(origin.len() + out.faces() as usize, x);
    }
    let faces = made.finish(Some(a));

    if let Some(t) = first_noted(&faces, thinner) {
        return Err(too_thin(t));
    }

    // ---- the final checks (a guard on this code: what passed the repair should pass them)
    let faults = face_faults(&faces);
    let per_tri = faults.degenerate + faults.slivers + faults.lit_behind;
    let first = faults.points.first().copied();
    // faceFaults puts its points per triangle first (collapsed, thin and lit from behind), then the T-junctions, then the open edges.
    let place = |at: f64| point_text(&faults.points.get(at as usize).copied().or(first).unwrap_or([0.0; 3]));
    let FaceFaults { open, t_junctions, degenerate, lit_behind, slivers, .. } = faults;
    for (n, name, at) in [
        (open, "an open edge", per_tri + t_junctions),
        (t_junctions, "a corner lying on another face\u{2019}s edge", per_tri),
        (degenerate, "a face with no area", 0.0),
    ] {
        if n > 0.0 {
            return refuse(format!("the cut would leave {name} at {}; {MOVE}", place(at)));
        }
    }
    if lit_behind > behind_kept {
        // A thin triangle's own facing says little: its corners are judged by its face's (hull/thin.rs).
        let m = to_mesh(&faces);
        let flat = FlatFaces::new(&m);
        let behind = |i: usize| m.tris[i].c.iter().any(|c| flat.lit_behind(i as u32, &c.normal));
        let bad = made_behind.iter().find(|(t, _)| (0..m.tris.len()).any(|i| same_places(&m.tris[i].v.map(|v| m.pos[v as usize]), t) && behind(i)));
        if bad.is_some() || made_behind.is_empty() || !by_face {
            return refuse(format!("the cut would leave a corner lit from behind at {}; {MOVE}", bad.or(made_behind.first()).map_or_else(|| place(0.0), |x| point_text(&x.1))));
        }
    }
    // Thin faces only as the repair kept and counted them, as found no fault above, and as given in faces the cut never touched.
    if slivers != (thin_kept + given_thin) as f64 + thinner_count as f64 {
        return refuse(format!("the cut would leave a sliver at {}; {MOVE}", place(0.0)));
    }
    if !(signed_volume(&faces) > 0.0) {
        return refuse(format!("the cut would leave no volume; {MOVE}"));
    }
    mesh.check_manifold()?;

    let seams = seams_of(&faces, &origin);
    // Whole faces are cut as they are cut: only a thin triangle that is a fault of the shape is worth telling.
    let told: Vec<Tri> = if join { kept.iter().zip(noted_faults(&faces, &kept)).filter(|x| x.1).map(|x| *x.0).collect() } else { kept };
    let thin_kept = if join && thin_kept > 0 { js_min(thin_kept as f64, faults_by_face(&faces).slivers) } else { thin_kept as f64 };
    let thin_along = thin_along(&c, &numbers, &told);
    Ok(BooleanResult { faces, origin, seams, first_cut_face, repaired_t_junctions: repaired_t_junctions as f64, moved_to_edge: mesh.moved as f64, flipped: mesh.flipped as f64, thin_kept, cutter_moved: 0.0, corners_moved, left_out: left_out as f64, thin_along })
}

/// Which of a triangle's corners are lit from behind, as `face_faults` has it.
fn corners_behind(t: &Tri, normals: [&Vec3; 3]) -> Vec<usize> {
    if tri_collapsed(t) {
        return vec![];
    }
    let (n, behind) = (tri_normal(t), behind_dot());
    (0..3).filter(|k| dot(normals[*k], &n) < behind).collect()
}

/// The faces of a mesh with a corner lit from behind.
fn faces_lit_behind(m: &Mesh) -> HashSet<u32> {
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    (0..m.faces()).filter(|f| m.tris(*f).any(|t| !corners_behind(&pos.tri(t).map(|p| *p), nrm.tri(t)).is_empty())).collect()
}

/// The cutter's faces turned inside out for a difference, and with the attributes the result gives them.
fn cutter_faces(b: &Arc<Mesh>, flip: bool, patch: Option<&AttrPatch>, cut: Option<&[u8]>) -> Result<Arc<Mesh>, SohError> {
    let (pos, nrm) = (b.shape.pos.view(), b.nrm.view());
    let mut out = MeshBuilder::new(b.corners_len() / 3, b.faces() as usize);
    let shared = match (patch, cut) {
        (Some(p), Some(cut)) => Some(patched_attr(cut, p)?),
        _ => None,
    };
    for f in 0..b.faces() {
        for t in b.tris(f) {
            for k in 0..3 {
                let c = t * 3 + if flip { 2 - k } else { k };
                let n = nrm.at(c);
                out.corner(*pos.at(c), if flip { n.map(|x| 0.0 - x) } else { *n }, b.uv.at(c), b.trailer(c));
            }
        }
        let own;
        let attr = match (&shared, patch) {
            (Some(a), _) => a.as_slice(),
            (None, Some(p)) => {
                own = patched_attr(b.attr(f), p)?;
                &own
            }
            (None, None) => b.attr(f),
        };
        out.face(b.kind(f), attr, b.face_edges(f), None);
        out.as_in(b, f);
    }
    Ok(out.finish(Some(b)))
}

/// Refuses a difference where contacts moved a corner of the cutter that lay inside the target (winding above 1/2 at its place as given) onto the target's surface: the cutter came within SNAP_FT of the far side of a wall or floor, and the move would cut through it where the cutter as given leaves it that thin. The near miss it gives takes the cutter off the wall. A corner moved from outside the target only closes a gap, and one at the edge of the cut (`Skin::comes_out`) has no wall over it: both stay moved, and the latter are counted.
fn thin_floor(a: &Arc<Mesh>, b: &Arc<Mesh>, c: &Contacts, what: &str) -> Result<f64, BooleanAttemptError> {
    let given = to_mesh(b);
    let mut skin = None;
    let mut around = None;
    let mut at_edge = 0.0;
    let mut wall: Option<(f64, Vec3, Vec3)> = None;
    for (i, (p, now)) in given.pos.iter().zip(&c.b.pos).enumerate() {
        let d = distance(now, p);
        if d > 0.0 && winding_number(a, p) > 0.5 {
            let around = around.get_or_insert_with(|| neighbors(&given));
            if skin.get_or_insert_with(|| Skin::of(a)).comes_out(&given.pos, i, &around[i]) {
                at_edge += 1.0;
            } else if wall.is_none_or(|(e, q, _)| taken_first((d, p), (e, &q))) {
                wall = Some((d, *p, *now));
            }
        }
    }
    let Some((d, p, now)) = wall else { return Ok(at_edge) };
    let err = SohError::new(format!("{what}: the cut would leave a wall {} thick at {}; {MOVE}", metric(d), point_text(&p)));
    Err(BooleanAttemptError::NearMiss { err, miss: NearMiss { snap: scale(&sub(&p, &now), (WALL_FT - d) / d), dist: d, wall: true } })
}

/// For each corner of a mesh, those it shares an edge with.
fn neighbors(m: &HullMesh) -> Vec<Vec<u32>> {
    let mut out = vec![vec![]; m.pos.len()];
    for [x, y] in m.tris.iter().flat_map(|t| edges_of(t.v)) {
        for (x, y) in [(x, y), (y, x)] {
            if !out[x as usize].contains(&y) {
                out[x as usize].push(y);
            }
        }
    }
    out
}

/// The target's surface, for telling a thin wall from the edge of a cut.
struct Skin<'a> {
    of: &'a Arc<Mesh>,
    tris: Vec<Tri>,
    grid: TriGrid,
}

impl Skin<'_> {
    fn of(of: &Arc<Mesh>) -> Skin<'_> {
        let tris: Vec<Tri> = of.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect();
        Skin { of, grid: TriGrid::new(&tris), tris }
    }

    fn within(&self, p: &Vec3, far: f64) -> bool {
        self.grid.near(&p.map(|x| x - far), &p.map(|x| x + far)).into_iter().any(|i| distance(&closest_on_tri(p, &self.tris[i as usize]), p) <= far)
    }

    fn holds(&self, p: &Vec3) -> bool {
        winding_number(self.of, p) > 0.5
    }

    /// Whether the cutter comes out of the target right beside its corner `i`, which lies less than SNAP_FT inside it: along one of the
    /// corner's edges, within EDGE_FT, with no more than SNAP_FT of the target over the edge on the way. What is over the corner is then the
    /// thin edge the cut itself leaves, and no wall.
    fn comes_out(&self, pos: &[Vec3], i: usize, around: &[u32]) -> bool {
        let p = &pos[i];
        around.iter().any(|n| {
            let way = sub(&pos[*n as usize], p);
            let far = js_min(1.0, EDGE_FT / length(&way));
            let at = |t: f64| add_scaled(p, &way, far * t);
            !self.holds(&at(1.0)) && [0.25, 0.5, 0.75].iter().all(|t| self.within(&at(*t), SNAP_FT) || !self.holds(&at(*t)))
        })
    }

    /// Whether moving the cutter from `given` to `now` (the same mesh, a few mm on) takes away a wall: a corner that was inside the target
    /// is out of it, and wasn't at the edge of the cut.
    fn loses_a_wall(&self, given: &HullMesh, now: &HullMesh) -> bool {
        let mut around = None;
        given.pos.iter().zip(&now.pos).enumerate().any(|(i, (p, q))| {
            self.within(p, distance(p, q) + FUZZ) && self.holds(p) && !self.holds(q) && !self.comes_out(&given.pos, i, &around.get_or_insert_with(|| neighbors(given))[i])
        })
    }
}

/// The seams of a result: the edges where a face of the target meets a face of the cutter, as ids of to_mesh(faces), traced into loops. Each walk starts at the lowest id with an unused edge and takes the lowest unused neighbor; where it comes back to a point already in the loop, that loop is closed off as a seam of its own and the walk goes on (as arrange traces).
fn seams_of(faces: &Arc<Mesh>, origin: &[Which]) -> Vec<BooleanResultSeam> {
    let mut w = Welder::new();
    let mut sides: HashMap<EdgeKey, u8> = HashMap::new();
    let pos = faces.shape.pos.view();
    for (f, from) in origin.iter().enumerate() {
        for t in pos.tris_of(faces.tris(f as u32)) {
            let v = t.map(|p| w.id(p));
            for k in 0..3 {
                if v[k] != v[(k + 1) % 3] {
                    *sides.entry(ekey(v[k], v[(k + 1) % 3])).or_default() |= if *from == Which::A { 1 } else { 2 };
                }
            }
        }
    }
    let both: Vec<EdgeKey> = sides.into_iter().filter(|(_, s)| *s == 3).map(|(e, _)| e).collect();
    let adj = adjacency(&both);
    let seam = |ids: Vec<u32>| BooleanResultSeam { pos: ids.iter().map(|g| w.at(*g)).collect(), ids };
    let mut used: HashSet<EdgeKey> = HashSet::new();
    let unused = |used: &HashSet<EdgeKey>, g: u32| adj[&g].iter().copied().find(|y| !used.contains(&ekey(g, *y)));
    let mut seams = vec![];
    for &start in adj.keys() {
        while let Some(first) = unused(&used, start) {
            let mut ring = vec![start];
            let mut place: HashMap<u32, usize> = HashMap::from([(start, 0)]);
            used.insert(ekey(start, first));
            let mut cur = first;
            while cur != start {
                if let Some(&k) = place.get(&cur) {
                    let rest = ring.split_off(k + 1);
                    for g in &rest {
                        place.remove(g);
                    }
                    let mut closed = vec![cur];
                    closed.extend(rest);
                    seams.push(seam(closed));
                } else {
                    place.insert(cur, ring.len());
                    ring.push(cur);
                }
                // A closed result meets the other solid an even number of times round each point; a walk that stops
                // (only where a target's own shells overlap) ends its seam there.
                let Some(next) = unused(&used, cur) else { break };
                used.insert(ekey(cur, next));
                cur = next;
            }
            seams.push(seam(ring));
        }
    }
    seams
}

/// A region's best inner point: the incenter of its triangle with the largest inradius (`q`), and that triangle's facing.
struct Inner {
    from: Which,
    q: f64,
    p: Vec3,
    n: Vec3,
}

/// Each region's fate for the operation. A region of pieces lying in the other solid's surface goes by which way the two face; any other is classed by the other solid's winding number at an inner point: inside above 1/2.
struct Fates<'a> {
    c: &'a Contacts,
    mode: BooleanMode,
    best: BTreeMap<u32, Inner>,
    on: HashMap<u32, PieceOn>,
    /// The other solid's winding number at each region's inner point.
    wind: HashMap<u32, f64>,
    /// For the target's regions, whether the target lies outside the face too (an inner face of an overlapping shell): found for those inside the cutter in a union, and the rest when asked.
    inner: HashMap<u32, bool>,
    solid: [Option<Arc<Mesh>>; 2],
    /// Whether some cutter region is inside two or more of the target's shells.
    shared: bool,
}

impl Fates<'_> {
    /// Refuses a cutter wholly inside the target in a difference or a union.
    fn of<'a>(c: &'a Contacts, r: &Arranged, a: &Arc<Mesh>, b: &Arc<Mesh>, mode: BooleanMode, what: &str) -> Result<Fates<'a>, SohError> {
        let mut f = Fates { c, mode, best: BTreeMap::new(), on: HashMap::new(), wind: HashMap::new(), inner: HashMap::new(), solid: [None, None], shared: false };
        for p in &r.pieces {
            match p.on {
                Some(on) => drop(f.on.insert(p.region, on)),
                None => f.offer(p.from, p.region, &p.c.each_ref().map(|c| c.pos)),
            }
        }
        for u in &r.untouched {
            let m = if u.from == Which::A { a } else { b };
            for t in m.shape.pos.view().tris_of(m.tris(u.face)) {
                f.offer(u.from, u.region, &t.map(|p| *p));
            }
        }
        let regions: Vec<(u32, Which, Vec3)> = f.best.iter().map(|(g, x)| (*g, x.from, x.p)).collect();
        for (region, from, p) in regions {
            let wn = winding_number(f.solid_of(other(from)), &p);
            f.wind.insert(region, wn);
            if mode == BooleanMode::Union && from == Which::A && wn > 0.5 {
                // A face of the target with the target on its outer side too (where its own shells overlap) stays
                // inside the cutter: the union fills only where the target is absent.
                f.read_inner(region);
            }
        }
        // A cutter wholly inside the target: no seam, nothing lying in the other's surface, every cutter region inside.
        if r.seams.is_empty() && f.on.is_empty() && mode != BooleanMode::Intersect {
            let mut of_b = f.best.iter().filter(|(_, x)| x.from == Which::B).peekable();
            if of_b.peek().is_some() && of_b.all(|(g, _)| f.inside(*g)) {
                return Err(SohError::new(format!("{what}: the cutter is wholly inside the target, so it would make a hidden cavity; move it to cross the surface")));
            }
        }
        f.shared = f.best.iter().any(|(g, x)| x.from == Which::B && f.winding(*g) >= 1.5);
        Ok(f)
    }

    fn offer(&mut self, from: Which, region: u32, t: &Tri) {
        let (la, lb, lc) = (distance(&t[1], &t[2]), distance(&t[2], &t[0]), distance(&t[0], &t[1]));
        let per = la + lb + lc;
        if !(per > 0.0) {
            return;
        }
        let q = length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / per;
        if self.best.get(&region).is_some_and(|got| got.q >= q) {
            return;
        }
        let p = [0, 1, 2].map(|k| (la * t[0][k] + lb * t[1][k] + lc * t[2][k]) / per);
        self.best.insert(region, Inner { from, q, p, n: facing(t) });
    }

    fn solid_of(&mut self, x: Which) -> &Arc<Mesh> {
        let c = self.c;
        self.solid[x as usize].get_or_insert_with(|| solid_faces(if x == Which::A { &c.a } else { &c.b }))
    }

    /// Whether the target lies off the outer side of a region's face, read INNER_STEP out. None for a face with no area.
    fn read_inner(&mut self, region: u32) -> Option<bool> {
        let x = self.best.get(&region)?;
        let l = length(&x.n);
        if !(l > 0.0) {
            return None;
        }
        let p = add_scaled(&x.p, &x.n, INNER_STEP / l);
        let got = winding_number(self.solid_of(Which::A), &p) > 0.5;
        self.inner.insert(region, got);
        Some(got)
    }

    fn winding(&self, region: u32) -> f64 {
        self.wind.get(&region).copied().unwrap_or(0.0)
    }

    fn inside(&self, region: u32) -> bool {
        self.winding(region) > 0.5
    }

    /// How many times the result holds a region.
    fn fate(&self, from: Which, region: u32, on: Option<PieceOn>) -> u32 {
        if let Some(o) = on.or_else(|| self.on.get(&region).copied()) {
            let keeps = if self.mode == BooleanMode::Difference { PieceOn::Opposite } else { PieceOn::Same };
            return u32::from(from == Which::A && o == keeps);
        }
        let inside = self.inside(region);
        // The cutter's faces inside the target, once for each of the target's shells round them, so each shell stays closed.
        let shells = js_max(1.0, js_round(self.winding(region))) as u32;
        match (self.mode, from) {
            (BooleanMode::Difference, Which::A) => u32::from(!inside),
            (BooleanMode::Difference, Which::B) | (BooleanMode::Intersect, Which::B) => if inside { shells } else { 0 },
            (BooleanMode::Intersect, Which::A) => u32::from(inside),
            (BooleanMode::Union, Which::A) => u32::from(!inside || self.inner.get(&region) == Some(&true)),
            (BooleanMode::Union, Which::B) => u32::from(!inside),
        }
    }

    /// Whether a region lies where the target's shells overlap: a cutter region inside two or more of them (kept once per shell), and, when there is one, a target region with the target on its outer side too. The duplicated faces there meet the target's in more than two faces along an edge, as the target's own shells do; everywhere else every edge must have exactly two.
    fn overlap(&mut self, from: Which, region: u32) -> bool {
        if !self.shared {
            return false;
        }
        if from == Which::B {
            return self.winding(region) >= 1.5;
        }
        match self.inner.get(&region) {
            Some(got) => *got,
            None => self.read_inner(region).unwrap_or(false),
        }
    }
}

/// The corner at `p` (in the plane of `src`) mixed from the source triangle's corners.
fn corner_in(src: &Corners, p: &Vec3) -> Corner {
    let [a, b, c] = src.each_ref().map(|c| &c.pos);
    let n = cross(&sub(b, a), &sub(c, a));
    let n2 = dot(&n, &n);
    let wa = dot(&cross(&sub(c, b), &sub(p, b)), &n) / n2;
    let wb = dot(&cross(&sub(a, c), &sub(p, c)), &n) / n2;
    Corner { pos: *p, ..bary_corner(src, &[wa, wb, 1.0 - wa - wb]) }
}

/// A source triangle's plane: unit normal (the game's facing) and offset.
struct SrcPlane {
    n: Vec3,
    d: f64,
}

impl SrcPlane {
    fn of(src: &Corners) -> Option<SrcPlane> {
        let f = facing(&src.each_ref().map(|c| c.pos));
        let l = length(&f);
        if !(l > 0.0) {
            return None;
        }
        let n = scale(&f, 1.0 / l);
        Some(SrcPlane { d: dot(&n, &src[0].pos), n })
    }

    fn off(&self, p: &Vec3) -> f64 {
        (dot(&self.n, p) - self.d).abs()
    }
}

/// Whether two source triangles' corners describe one linear field over their plane: `q`'s corners are what `p`'s give at their places (UV and normal to 1e-6, trailers the same bytes). Two triangles of a flat quad with a planar map are; then one triangulation may run across both.
fn same_field(p: &OTri, q: &OTri) -> bool {
    if let (Some(a), Some(b)) = (&p.src, &q.src) {
        if Rc::ptr_eq(a, b) {
            return true;
        }
    }
    q.src().iter().all(|x| {
        let y = corner_in(p.src(), &x.pos);
        same_values(&y, x) && same_bytes(&y.extra, &x.extra)
    })
}

/// Distance from q to segment a-b, in the plane.
fn seg_dist2(q: &Vec2, a: &Vec2, b: &Vec2) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { js_max(0.0, js_min(1.0, ((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / l2)) } else { 0.0 };
    jsmath::hypot2(q[0] - a[0] - t * dx, q[1] - a[1] - t * dy)
}

/// A thin triangle that can't stay: where it is, the start of its refusal, and why it is there as far as its own shape tells.
struct TooThin {
    at: Tri,
    leaves: String,
    why: String,
}

impl TooThin {
    /// `along`: the edge of the target it comes from, where one was found. Only then is a distance advised.
    fn refusal(self, along: Option<ThinAlong>) -> SohError {
        SohError::new(format!("{}, {}", self.leaves, along.map_or(self.why, |x| format!("{} to clear it", x.said()))))
    }
}

/// The edge of the target the thin triangles `thin` come from, and the move of the cutter that clears them all: they all stand on one
/// wall of the cutter, and each is beside an edge that runs along it.
fn thin_along(c: &Contacts, numbers: &[Vec<u32>; 2], thin: &[Tri]) -> Option<ThinAlong> {
    // The cutter's sides a thin triangle stands on: with two corners, or with one where it runs along the side as a whole.
    let walls = |t: &Tri| -> BTreeSet<u32> {
        let mut on: BTreeMap<u32, u8> = BTreeMap::new();
        for s in &c.b.tris {
            let q = s.v.map(|g| c.b.pos[g as usize]);
            let there = (0..3).filter(|k| distance(&closest_on_tri(&t[*k], &q), &t[*k]) < SNAP_FT).fold(0, |bits, k| bits | 1 << k);
            if there != 0 {
                let n = unit(&facing(&q));
                let runs_along = t.iter().all(|p| dot(&n, &sub(p, &q[0])).abs() <= ALONG_FT);
                *on.entry(numbers[1][s.face as usize]).or_default() |= there | u8::from(runs_along) << 3;
            }
        }
        on.into_iter().filter(|x| x.1.count_ones() > 1).map(|x| x.0).collect()
    };
    let mut all = walls(thin.first()?);
    for t in &thin[1..] {
        if all.is_empty() {
            return None;
        }
        let its = walls(t);
        all.retain(|w| its.contains(w));
    }
    all.into_iter().find_map(|w| along_wall(c, numbers, w, thin))
}

/// The same for one wall of the cutter, by its side's number.
fn along_wall(c: &Contacts, numbers: &[Vec<u32>; 2], wall: u32, thin: &[Tri]) -> Option<ThinAlong> {
    let (m, at) = (&c.a, |g: u32| &c.a.pos[g as usize]);
    let face: Vec<Tri> = c.b.tris.iter().filter(|t| numbers[1][t.face as usize] == wall).map(|t| t.v.map(|g| c.b.pos[g as usize])).collect();
    let widest = face.iter().max_by(|x, y| order(length(&facing(x)), length(&facing(y))))?;
    let n = unit(&facing(widest));
    let off = |g: u32| dot(&n, &sub(at(g), &widest[0]));
    let apart = |[x, y]: [u32; 2], t: &Tri| {
        let sides = (0..3).map(|k| segment_distance(at(x), at(y), &t[k], &t[(k + 1) % 3]).d);
        sides.chain([x, y].map(|g| distance(&closest_on_tri(at(g), t), at(g)))).fold(f64::INFINITY, js_min)
    };
    // The target's edges beside the wall, and of them those beside the thin triangles and the ones joined to these.
    let number = |i: u32| numbers[0][m.tris[i as usize].face as usize];
    let uses = edge_uses(m);
    let edge = |e: &(u32, u32), users: &[u32]| two_at(m, *e, users).is_none_or(|[(i, _), (j, _)]| number(i) != number(j));
    let beside = |e: [u32; 2]| e.iter().all(|g| off(*g).abs() <= ALONG_FT) && face.iter().any(|t| apart(e, t) <= ALONG_FT);
    let all: Vec<[u32; 2]> = uses.iter().filter(|(e, users)| beside([e.0, e.1]) && edge(e, users)).map(|(e, _)| [e.0, e.1]).collect();
    if !thin.iter().all(|t| all.iter().any(|e| apart(*e, t) <= ALONG_FT)) {
        return None;
    }
    let (mut row, mut rest): (Vec<[u32; 2]>, Vec<[u32; 2]>) = all.into_iter().partition(|e| thin.iter().any(|t| apart(*e, t) <= ALONG_FT));
    loop {
        let ends: HashSet<u32> = row.iter().flatten().copied().collect();
        let more: Vec<[u32; 2]>;
        (more, rest) = rest.into_iter().partition(|e| e.iter().any(|g| ends.contains(g)));
        if more.is_empty() {
            break;
        }
        row.extend(more);
    }
    let (lo, hi) = row.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), g| (js_min(lo, off(*g)), js_max(hi, off(*g))));
    // The wall goes past all of them, the shorter way.
    let (up, down) = (hi + CLEAR_FT, CLEAR_FT - lo);
    if !(up > 0.0 && down > 0.0) {
        return None;
    }
    let clear = if up <= down { scale(&n, hundredths(up)) } else { scale(&n, -hundredths(down)) };
    // From the edge nearest the first of them, on both ways as long as it goes on in line.
    let middle = |e: &[u32; 2]| mid(at(e[0]), at(e[1]));
    let to_first = |e: &[u32; 2]| distance(&closest_on_tri(&middle(e), &thin[0]), &middle(e));
    let first = row.iter().copied().min_by(|x, y| order(to_first(x), to_first(y)))?;
    let end = |[mut from, mut to]: [u32; 2]| {
        let mut seen = HashSet::from([from, to]);
        loop {
            let way = unit(&sub(at(to), at(from)));
            let next = row.iter().filter_map(|[x, y]| if *x == to { Some(*y) } else { (*y == to).then_some(*x) }).filter(|g| !seen.contains(g));
            let ahead = next.map(|g| (dot(&unit(&sub(at(g), at(to))), &way), g)).filter(|x| x.0 > 0.7);
            let Some((_, g)) = ahead.max_by(|x, y| order(x.0, y.0).then(y.1.cmp(&x.1))) else { return *at(to) };
            seen.insert(g);
            (from, to) = (to, g);
        }
    };
    Some(ThinAlong { edge: [end([first[1], first[0]]), end(first)], clear })
}

/// The diagonal of a side the meeting line crosses: the way the side faces there, and how far its fourth corner is off the plane of the
/// other three.
#[derive(Clone)]
struct Bend {
    n: Vec3,
    off: f64,
}

/// The points of the meeting line that lie inside a side of either solid, by their welded ids, each with the diagonals it is on. Only the
/// triangles inside the sides ask for them. Not among them: a corner of either solid, and a point on an edge of one.
fn inner_points(c: &Contacts, uses: [&EdgeUses; 2], numbers: &[Vec<u32>; 2], id: &dyn Fn(&Vec3) -> Option<u32>) -> HashMap<u32, Vec<Bend>> {
    let on = |x: Which, e: [u32; 2]| diagonal(if x == Which::A { &c.a } else { &c.b }, uses[x as usize], &numbers[x as usize], (e[0], e[1]));
    let mut out: HashMap<u32, Option<Vec<Bend>>> = HashMap::new();
    for p in &c.points {
        let Some(g) = id(&p.pos) else { continue };
        let bends = match p.key {
            PointKey::Corner { .. } => None,
            PointKey::EdgeTri { of, edge, .. } => on(of, edge).map(|b| vec![b]),
            PointKey::EdgeEdge { a, b } => on(Which::A, a).zip(on(Which::B, b)).map(|(a, b)| vec![a, b]),
        };
        let had = out.entry(g).or_insert_with(|| Some(vec![]));
        *had = had.take().zip(bends).map(|(mut had, more)| {
            had.extend(more);
            had
        });
    }
    out.into_iter().filter_map(|(g, bends)| Some((g, bends?))).collect()
}

fn same_uv(a: &Corner, b: &Corner) -> bool {
    (0..2).all(|d| (a.uv[d] - b.uv[d]).abs() <= HIDDEN_UV)
}

/// An edge inside a side of a solid (`number`: each stored face's side). None for an edge between two sides, and for one the texture or the
/// paint breaks at: a point on that is seen. The UVs of a side in one flat color aren't, and a form that was made again a few times has them broken all over.
fn diagonal(m: &HullMesh, uses: &EdgeUses, number: &[u32], e: EdgeKey) -> Option<Bend> {
    let [(i, k), (j, l)] = two_at(m, e, uses.get(&e)?)?;
    let (t, u) = (&m.tris[i as usize], &m.tris[j as usize]);
    let hidden = || [t, u].iter().all(|x| decode_face_attr(&x.attr).is_ok_and(|a| hides_uvs(&a)));
    let goes_on = |x: usize, y: usize| same_bytes(&t.c[x].extra, &u.c[y].extra) && (same_uv(&t.c[x], &u.c[y]) || hidden());
    if number[t.face as usize] != number[u.face as usize] || !goes_on(k, (l + 1) % 3) || !goes_on((k + 1) % 3, l) {
        return None;
    }
    let [p, q] = [t, u].map(|t| t.v.map(|g| m.pos[g as usize]));
    let [n, o] = [&p, &q].map(|t| unit(&facing(t)));
    let off = js_min(dot(&n, &sub(&q[(l + 2) % 3], &p[0])).abs(), dot(&o, &sub(&p[(k + 2) % 3], &q[0])).abs());
    Some(Bend { n: unit(&add(&n, &o)), off })
}

/// The live triangles using each edge, each with the corner the edge starts at.
type Uses = HashMap<EdgeKey, Vec<(usize, usize)>>;

/// How a triangle was before a move: its facing, and whether it was a sliver.
type Before = Vec<(usize, Vec3, bool)>;

/// A triangle as it was before points of the meeting line beside it were left out, and the stretches of the line they were in.
struct Was {
    v: [u32; 3],
    c: Corners,
    rim: u8,
    src: Option<Rc<Corners>>,
    by: Vec<usize>,
}

/// The result's triangles being repaired.
struct Repair<'a> {
    pos: Vec<Vec3>,
    tris: Vec<OTri>,
    /// The ids of the target's own corners, which the repair never moves.
    corner: HashSet<u32>,
    /// For each point of the meeting line, which of arrange's seams it is on (merges carry it along).
    seam_of: HashMap<u32, HashSet<u32>>,
    /// The points of the meeting line inside a side of each solid (inner_points; merges carry their bends along).
    inner: HashMap<u32, Vec<Bend>>,
    /// Where each point was before the repair, and every point merged into it: a move or merge may take none of them further than SNAP_FT in all (fits).
    origins: Vec<Vec<Vec3>>,
    what: &'a str,
    moved: u32,
    flipped: u32,
}

impl Repair<'_> {
    fn at(&self, g: u32) -> &Vec3 {
        &self.pos[g as usize]
    }

    fn tri(&self, i: usize) -> Tri {
        self.tris[i].v.map(|g| self.pos[g as usize])
    }

    fn alive(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.tris.len()).filter(|i| !self.tris[*i].dead)
    }

    /// The live triangles at a point.
    fn around(&self, g: u32) -> Vec<usize> {
        self.alive().filter(|i| self.tris[*i].v.contains(&g)).collect()
    }

    /// Marks triangle i dead and frees its quad partner to stand alone.
    fn kill(&mut self, i: usize) {
        self.tris[i].dead = true;
        self.unquad(i);
    }

    fn unquad(&mut self, i: usize) {
        if let Some(q) = self.tris[i].quad_of.take() {
            if self.tris[q].quad_of == Some(i) {
                self.tris[q].quad_of = None;
            }
        }
    }

    /// Triangle i split at point g on its edge from corner k to the next, the corner there mixed along that edge.
    fn split_edge(&mut self, i: usize, k: usize, g: u32) {
        let (k1, k2) = ((k + 1) % 3, (k + 2) % 3);
        let t = &self.tris[i];
        let (p0, p1, pg) = (self.at(t.v[k]), self.at(t.v[k1]), *self.at(g));
        let d = sub(p1, p0);
        let s = dot(&sub(&pg, p0), &d) / dot(&d, &d);
        let cg = Corner { pos: pg, ..lerp_corner(&t.c[k], &t.c[k1], s) };
        let src = t.src_shared();
        // (v_k, g, v_k2): its first edge is half of the split edge, its last v_k2 to v_k; (g, v_k1, v_k2): the split
        // edge's other half, then v_k1 to v_k2. The edge from g to v_k2 is new.
        let one = t.like([t.v[k], g, t.v[k2]], [t.c[k].clone(), cg.clone(), t.c[k2].clone()], t.rim(k) | (t.rim(k2) << 2), src.clone());
        let two = t.like([g, t.v[k1], t.v[k2]], [cg, t.c[k1].clone(), t.c[k2].clone()], t.rim(k) | (t.rim(k1) << 1), src);
        self.kill(i);
        self.tris.extend([one, two]);
    }

    /// Splits each triangle with a corner of another lying within FUZZ of the inside of one of its edges, until none is left; gives how many splits.
    fn t_junctions(&mut self) -> Result<u32, SohError> {
        let mut count = 0;
        for _ in 0..64 {
            let live: Vec<usize> = self.alive().collect();
            let grid = TriGrid::new(&live.iter().map(|i| self.tri(*i)).collect::<Vec<Tri>>());
            let mut used: Vec<u32> = live.iter().flat_map(|i| self.tris[*i].v).collect();
            used.sort();
            used.dedup();
            let mut any = false;
            for g in used {
                let p = *self.at(g);
                for j in grid.near(&p.map(|x| x - FUZZ), &p.map(|x| x + FUZZ)) {
                    let i = live[j as usize];
                    let t = &self.tris[i];
                    if t.dead || t.v.contains(&g) {
                        continue;
                    }
                    let on = (0..3).find(|k| {
                        let (x, y) = (self.at(t.v[*k]), self.at(t.v[(k + 1) % 3]));
                        let off = segment_distance(&p, &p, x, y).d > FUZZ || distance(&p, x) <= FUZZ || distance(&p, y) <= FUZZ;
                        !off
                    });
                    if let Some(k) = on {
                        self.split_edge(i, k, g);
                        count += 1;
                        any = true;
                    }
                }
            }
            if !any {
                return Ok(count);
            }
        }
        Err(SohError::new(format!("{}: the cut's faces keep meeting edge to corner; {MOVE}", self.what)))
    }

    fn edge_map(&self) -> Uses {
        let mut m: Uses = HashMap::with_capacity(self.tris.len() * 3 / 2);
        for i in self.alive() {
            let v = self.tris[i].v;
            for k in 0..3 {
                m.entry(ekey(v[k], v[(k + 1) % 3])).or_default().push((i, k));
            }
        }
        m
    }

    /// The live slivers the cut made or rebuilt, the thinnest first.
    fn thin_ones(&self) -> Vec<usize> {
        let mut thin: Vec<(f64, usize)> = vec![];
        for i in self.alive().filter(|i| !self.tris[*i].fixed) {
            let (h, longest) = altitude(&self.tri(i));
            if is_sliver(h, longest) {
                thin.push((h, i));
            }
        }
        thin.sort_by(|p, q| order(p.0, q.0).then(p.1.cmp(&q.1)));
        thin.into_iter().map(|x| x.1).collect()
    }

    /// Tries each sliver once, the thinnest first (clearing it often clears the slivers beside it): (a) a flip of its long edge, (b) a point of the meeting line moved onto an edge of either solid, or merged into a corner on one. Gives how many it cleared; what is left goes to retriangulate and thin_left.
    fn slivers(&mut self) -> u32 {
        let mut done = 0;
        let mut tried: HashSet<usize> = HashSet::new();
        let limit = 4 * self.tris.len() + 64;
        // Taken again only after a sliver was cleared: a try that fails changes nothing.
        let mut thin = self.thin_ones();
        let mut edges: Option<Uses> = None;
        for _ in 0..limit {
            let Some(s) = thin.iter().copied().find(|i| !tried.contains(i)) else { break };
            tried.insert(s);
            let uses = edges.get_or_insert_with(|| self.edge_map());
            let t = self.tri(s);
            let side = |j: usize| distance(&t[(j + 1) % 3], &t[j]);
            // Each edge on a solid's edge, longest first, with the corner opposite as the point to move: a needle whose
            // two close corners are a point of the meeting line and a point on a solid's edge is cleared by merging them.
            let mut by_length = [0, 1, 2];
            by_length.sort_by(|x, y| order(side(*y), side(*x)).then(x.cmp(y)));
            if self.flip(s, long_edge(&t), uses) || by_length.into_iter().any(|j| self.move_onto(s, j, uses)) || self.merge_onto_edge(s, uses) {
                done += 1;
                thin = self.thin_ones();
                edges = None;
            }
        }
        done
    }

    /// The slivers left, each kept when it has area, is at least THIN_FLOOR_FT across and has every corner normal within 89 degrees of its own (the game's facing). And those that aren't, each with what its refusal says, should it be at fault by the face it lies in (hull/thin.rs).
    fn thin_left(&self) -> (Vec<Tri>, Vec<(Tri, TooThin)>) {
        let (mut kept, mut thinner) = (vec![], vec![]);
        for i in self.alive() {
            let t = &self.tris[i];
            let at = self.tri(i);
            if t.fixed || !sliver(&at) {
                continue;
            }
            let h = altitude(&at).0;
            if !tri_collapsed(&at) && h >= THIN_FLOOR_FT && t.c.iter().all(|c| dot(&c.normal, &tri_normal(&at)) >= fallback_min_dot()) {
                kept.push(at);
                continue;
            }
            let k = long_edge(&at);
            let place = point_text(&mid(&at[k], &at[(k + 1) % 3]));
            // Along an edge of the target the cutter's edge nearly lines up with it; inside a face, the two surfaces
            // meet at a shallow angle there.
            let why = if t.from == Which::A && t.rim(k) == 1 {
                format!("where the cutter's edge nearly lines up with the target's edge at {place}")
            } else {
                format!("where the cutter and the target meet at a shallow angle near {place}")
            };
            let leaves = format!("{}: the cut would leave a face {} wide at {}", self.what, metric(h), point_text(&center3(&at)));
            thinner.push((at, TooThin { at, leaves, why }));
        }
        (kept, thinner)
    }

    /// The slivers left in faces the cut never touched, as given (not counted as kept).
    fn given_thin(&self) -> u32 {
        self.alive().filter(|i| self.tris[*i].fixed && sliver(&self.tri(*i))).count() as u32
    }

    /// The other live triangle on triangle s's edge from corner k, when exactly two use it the opposite ways.
    fn across(&self, s: usize, k: usize, edges: &Uses) -> Option<(usize, usize)> {
        let v = self.tris[s].v;
        let (x, y) = (v[k], v[(k + 1) % 3]);
        let uses = edges.get(&ekey(x, y)).filter(|u| u.len() == 2)?;
        let o = *uses.iter().find(|u| u.0 != s)?;
        let u = self.tris[o.0].v;
        (u[o.1] == y && u[(o.1 + 1) % 3] == x).then_some(o)
    }

    /// (a) Flips sliver s's long edge (from corner k) where the triangle across lies in its plane within FUZZ/10, has the same attributes and solid and the same corners on the edge, and the flip leaves two triangles facing as before that aren't slivers; in the target, each new triangle's corners within FUZZ of its source triangle's plane.
    fn flip(&mut self, s: usize, k: usize, edges: &Uses) -> bool {
        let Some((o, ok)) = self.across(s, k, edges) else { return false };
        let (t, u) = (&self.tris[s], &self.tris[o]);
        if u.fixed || t.from != u.from || !same_bytes(&t.attr, &u.attr) {
            return false;
        }
        // t = (X, Y, P), u = (Y, X, Z) from their corners k and ok.
        let (kx, ky, kp) = (k, (k + 1) % 3, (k + 2) % 3);
        let (uy, ux, uz) = (ok, (ok + 1) % 3, (ok + 2) % 3);
        if !same_corner(&t.c[kx], &u.c[ux]) || !same_corner(&t.c[ky], &u.c[uy]) {
            return false;
        }
        let at = self.tri(o);
        let n = facing(&at);
        let nl = length(&n);
        let p = self.at(t.v[kp]);
        if !(nl > 0.0) || dot(&n, &sub(p, &at[0])).abs() / nl > FUZZ / 10.0 {
            return false;
        }
        // The target's new triangles keep their source triangles' planes: the first takes t's source and gains u's apex
        // Z, the second takes u's and gains t's apex P. Two source triangles of one curved face can lie in one plane
        // here and not there.
        if t.from == Which::A {
            let (Some(pt), Some(pu)) = (SrcPlane::of(t.src()), SrcPlane::of(u.src())) else { return false };
            if pt.off(self.at(u.v[uz])) > FUZZ || pu.off(p) > FUZZ {
                return false;
            }
        }
        let (x, y, pv, z) = (t.v[kx], t.v[ky], t.v[kp], u.v[uz]);
        if x == z || y == z || pv == z {
            return false;
        }
        let (n1, n2) = ([pv, x, z], [z, y, pv]);
        for v in [n1, n2] {
            let q = v.map(|g| *self.at(g));
            if tri_collapsed(&q) || sliver(&q) || !(dot(&facing(&q), &n) > 0.0) {
                return false;
            }
        }
        // The new diagonal mustn't be an edge already.
        if edges.contains_key(&ekey(pv, z)) {
            return false;
        }
        // n1 = (P, X, Z): P-X was t's edge from kp, X-Z u's from ux; n2 = (Z, Y, P): Z-Y u's from uz, Y-P t's from ky.
        let one = t.like(n1, [t.c[kp].clone(), t.c[kx].clone(), u.c[uz].clone()], t.rim(kp) | (u.rim(ux) << 1), t.src_shared());
        let two = u.like(n2, [u.c[uz].clone(), t.c[ky].clone(), t.c[kp].clone()], u.rim(uz) | (t.rim(ky) << 1), u.src_shared());
        self.kill(s);
        self.kill(o);
        self.tris.extend([one, two]);
        self.flipped += 1;
        true
    }

    /// Whether triangle s's edge from corner k runs inside one flat face: the triangle across is of the same solid, face and attributes, lies in s's source plane within FUZZ/10 and has a source triangle giving the same linear field (a flat quad's diagonal, say). Such an edge is no edge of the shape: nothing is moved onto it, and retriangulate takes a sliver along it away.
    fn flat_across(&self, s: usize, k: usize, edges: &Uses) -> bool {
        let Some((o, _)) = self.across(s, k, edges) else { return false };
        let (t, u) = (&self.tris[s], &self.tris[o]);
        let Some(pl) = SrcPlane::of(t.src()) else { return false };
        u.from == t.from && u.face == t.face && same_bytes(&u.attr, &t.attr) && u.v.iter().all(|g| pl.off(self.at(*g)) <= FUZZ / 10.0) && same_field(t, u)
    }

    /// Whether point g may go to `q`: every place it started from (origins) is within SNAP_FT of q, and q lies within FUZZ of the plane of the source triangle of every live triangle of the target using g. So no face of the target leaves the plane it was cut from; the cutter's faces at g may bend, each by under SNAP_FT.
    fn fits(&self, g: u32, q: &Vec3) -> bool {
        self.origins[g as usize].iter().all(|o| distance(q, o) < SNAP_FT)
            && self.alive().all(|i| {
                let t = &self.tris[i];
                t.from != Which::A || !t.v.contains(&g) || SrcPlane::of(t.src()).is_some_and(|pl| !(pl.off(q) > FUZZ))
            })
    }

    /// Whether p and w lie on two different seams of arrange's (a merge would make them touch at a point).
    fn apart(&self, p: u32, w: u32) -> bool {
        match (self.seam_of.get(&p), self.seam_of.get(&w)) {
            (Some(p), Some(w)) => p.is_disjoint(w),
            _ => false,
        }
    }

    /// The triangles as they are now, to compare with after a move.
    fn before(&self, around: &[usize]) -> Before {
        around.iter().map(|&i| (i, facing(&self.tri(i)), sliver(&self.tri(i)))).collect()
    }

    /// Whether every triangle of `before` but those in `skip` still faces as it did, has area and is no new sliver.
    fn holds(&self, before: &Before, skip: &[usize]) -> bool {
        before.iter().all(|(i, n, was)| {
            let q = self.tri(*i);
            skip.contains(i) || !(tri_collapsed(&q) || !(dot(&facing(&q), n) > 0.0) || (!was && sliver(&q)))
        })
    }

    /// After point g has moved: each live triangle using it takes its corner there again. Those of solid `s` on face `face` (whose edge g now lies on) take `on_edge`; every other takes its source triangle's at the new place.
    fn recorner(&mut self, g: u32, s: Which, face: u32, on_edge: &Corner) {
        let p = *self.at(g);
        for t in self.tris.iter_mut().filter(|t| !t.dead) {
            let Some(k) = t.v.iter().position(|v| *v == g) else { continue };
            t.c[k] = if t.from == s && t.face == face { Corner { pos: p, ..on_edge.clone() } } else { corner_in(t.src(), &p) };
        }
    }

    /// (b) Where the corner P of sliver s opposite its edge X-Y (from corner k) is a point of the meeting line (used by triangles of both solids, not one of the target's own corners) within SNAP_FT of that edge's line, and the edge lies on an edge of the sliver's own solid S: P goes onto the edge, in the first of these that works:
    /// - along the other solid's surface: merged into X or Y where that end is a point of the meeting line joined to P by a face of the other solid (skew edges passing close);
    /// - onto a point of X-Y with the triangle across split there: where the plane of a face of the other solid at P meets the edge (so that face keeps its plane), else the nearest point;
    /// - where no split works, merged into the nearer of X and Y.
    ///
    /// Each is undone, giving false, if a triangle using P would turn over, lose its area or become a sliver it wasn't, or if a merge would put an edge on more than two triangles. The corners at P are taken again at its new place.
    fn move_onto(&mut self, s: usize, k: usize, edges: &Uses) -> bool {
        let t = &self.tris[s];
        let (own, face) = (t.from, t.face);
        if t.rim(k) == 0 || self.flat_across(s, k, edges) {
            return false;
        }
        let Some((o, ok)) = self.across(s, k, edges).filter(|o| self.tris[o.0].from == own) else { return false };
        let (x, y, p) = (t.v[k], t.v[(k + 1) % 3], t.v[(k + 2) % 3]);
        if self.corner.contains(&p) {
            return false;
        }
        let around = self.around(p);
        // A point of a face the cut never touched stays where it is: that face comes back as given.
        if ![Which::A, Which::B].iter().all(|x| around.iter().any(|i| self.tris[*i].from == *x)) || around.iter().any(|i| self.tris[*i].fixed) {
            return false;
        }
        let (px, py, pp) = (*self.at(x), *self.at(y), *self.at(p));
        let d = segment_distance(&pp, &pp, &px, &py);
        // How far P is from the edge's line (the edge may go on past X or Y, split there by the meeting line).
        let e = sub(&py, &px);
        let off = length(&cross(&sub(&pp, &px), &e)) / length(&e);
        if !(off < SNAP_FT) {
            return false;
        }
        let on_edge_corners = [t.c[k].clone(), t.c[(k + 1) % 3].clone()];
        let nearer = if d.t < 0.5 { [x, y] } else { [y, x] };
        for w in nearer {
            if edges.get(&ekey(p, w)).is_some_and(|l| l.iter().any(|u| self.tris[u.0].from != own)) && self.merge(p, w, edges) {
                return true;
            }
        }
        // The places on X-Y to try: where each plane of the other solid's faces at P crosses it, then the nearest point.
        let mut along: Vec<f64> = vec![];
        for &i in around.iter().filter(|i| self.tris[**i].from != own) {
            let Some(pl) = SrcPlane::of(self.tris[i].src()) else { continue };
            let den = dot(&pl.n, &e);
            if den.abs() > 1e-12 * length(&e) {
                along.push((pl.d - dot(&pl.n, &px)) / den);
            }
        }
        along.push(d.t);
        // The triangle across, u = (Y, X, Z): split at P' into (Y, P', Z) and (P', X, Z), unless a half would be thin.
        let u = &self.tris[o];
        let z = u.v[(ok + 2) % 3];
        let pz = *self.at(z);
        let thin = |q: &Tri| tri_collapsed(q) || sliver(q) || js_min(js_min(distance(&q[1], &q[0]), distance(&q[2], &q[1])), distance(&q[0], &q[2])) < MIN_EDGE_FT;
        // The split's new edge P-Z mustn't be an edge already (it would then have four triangles), and u mustn't be a
        // triangle of a face the cut never touched: that face comes back as given, so P isn't moved onto its edge.
        if !u.fixed && !edges.contains_key(&ekey(p, z)) {
            let before = self.before(&around);
            for at in along {
                if !(at > 0.0 && at < 1.0) {
                    continue;
                }
                let onto = add_scaled(&px, &e, at);
                if !(distance(&onto, &pp) < SNAP_FT) || thin(&[py, onto, pz]) || thin(&[onto, px, pz]) || !self.fits(p, &onto) {
                    continue;
                }
                self.pos[p as usize] = onto;
                if !self.holds(&before, &[s]) {
                    self.pos[p as usize] = pp;
                    continue;
                }
                let on_edge = lerp_corner(&on_edge_corners[0], &on_edge_corners[1], at);
                self.kill(s);
                self.split_edge(o, ok, p);
                self.recorner(p, own, face, &on_edge);
                self.moved += 1;
                return true;
            }
        }
        // Merge P into the nearer end.
        self.merge(p, nearer[0], edges)
    }

    /// The points joined to a point by an edge.
    fn neighbors(&self, g: u32) -> HashSet<u32> {
        self.around(g).into_iter().flat_map(|i| self.tris[i].v).filter(|x| *x != g).collect()
    }

    /// Merges point P into W (P-W an edge of the live triangles), when W fits P, P and W aren't on two different seams of arrange's (that would make the seams touch at a point), and the two triangles on P-W are the only ones P and W share as neighbors (so no edge comes out on more than two triangles). The two triangles go; the others using P take W, with W's corner: that of a triangle of the same solid and face already at W, else their source triangle's there. Undone, giving false, if any of them would turn over, lose its area or become a sliver it wasn't. W then carries P's starting places and seams.
    fn merge(&mut self, p: u32, w: u32, edges: &Uses) -> bool {
        let at_w = *self.at(w);
        if self.corner.contains(&p) || self.apart(p, w) || !self.fits(p, &at_w) {
            return false;
        }
        let on: Vec<usize> = edges.get(&ekey(p, w)).into_iter().flatten().map(|e| e.0).collect();
        if on.len() != 2 {
            return false;
        }
        let near_w = self.neighbors(w);
        let common: Vec<u32> = self.neighbors(p).into_iter().filter(|x| near_w.contains(x)).collect();
        let is_apex = |x: &u32| on.iter().any(|i| self.tris[*i].v.iter().find(|v| **v != p && **v != w) == Some(x));
        if common.len() != 2 || !common.iter().all(is_apex) {
            return false;
        }
        let around = self.around(p);
        // A face the cut never touched comes back as given, so a point of it stays where it is.
        if around.iter().any(|i| self.tris[*i].fixed) {
            return false;
        }
        let before = self.before(&around);
        let old: Vec<[u32; 3]> = around.iter().map(|i| self.tris[*i].v).collect();
        for &i in &around {
            self.tris[i].v = self.tris[i].v.map(|x| if x == p { w } else { x });
        }
        if !self.holds(&before, &on) {
            for (i, v) in around.iter().zip(old) {
                self.tris[*i].v = v;
            }
            return false;
        }
        // W's corner, by solid and face, from the triangles already there.
        let mut corners: HashMap<(Which, u32), Corner> = HashMap::new();
        for i in self.around(w) {
            let q = &self.tris[i];
            if around.contains(&i) {
                continue;
            }
            if let Some(k) = q.v.iter().position(|v| *v == w) {
                corners.entry((q.from, q.face)).or_insert_with(|| q.c[k].clone());
            }
        }
        for &i in &on {
            self.kill(i);
        }
        for &i in around.iter().filter(|i| !on.contains(i)) {
            self.unquad(i);
            let q = &mut self.tris[i];
            if let Some(k) = q.v.iter().position(|v| *v == w) {
                let c = corners.get(&(q.from, q.face)).cloned().unwrap_or_else(|| corner_in(q.src(), &at_w));
                q.c[k] = Corner { pos: at_w, ..c };
            }
        }
        let from = self.origins[p as usize].clone();
        self.origins[w as usize].extend(from);
        if let Some(sp) = self.seam_of.get(&p).cloned() {
            self.seam_of.entry(w).or_default().extend(sp);
        }
        if let Some(bends) = self.inner.get(&p).cloned() {
            self.inner.entry(w).and_modify(|l| l.extend(bends));
        }
        self.moved += 1;
        true
    }

    /// (b) for a sliver of either solid: a point P of the meeting line (not one of the target's own corners) merged into a corner W of the same sliver under SNAP_FT away (the shortest such edge first) that is another point of the meeting line or lies on an edge of either solid (not one inside a flat face), as merge allows. Skew edges passing close leave two points of the meeting line close together, one on each solid's edge; this moves one onto the other's.
    fn merge_onto_edge(&mut self, s: usize, edges: &Uses) -> bool {
        let v = self.tris[s].v;
        let mut pairs: Vec<(f64, u32, u32)> = vec![];
        for k in 0..3 {
            let (x, y) = (v[k], v[(k + 1) % 3]);
            let l = distance(self.at(x), self.at(y));
            pairs.extend([(l, x, y), (l, y, x)]);
        }
        pairs.sort_by(|p, q| order(p.0, q.0).then(p.1.cmp(&q.1)).then(p.2.cmp(&q.2)));
        for (l, p, w) in pairs {
            if !(l < SNAP_FT) || !self.on_seam(p) {
                continue;
            }
            if (self.on_seam(w) || self.on_edge(w, edges)) && self.merge(p, w, edges) {
                return true;
            }
        }
        false
    }

    /// Whether triangles of both solids use g.
    fn on_seam(&self, g: u32) -> bool {
        let around = self.around(g);
        [Which::A, Which::B].iter().all(|x| around.iter().any(|i| self.tris[*i].from == *x))
    }

    /// Whether g lies on an edge of either solid (not a diagonal inside a flat face).
    fn on_edge(&self, g: u32, edges: &Uses) -> bool {
        self.around(g).into_iter().any(|i| {
            let q = &self.tris[i];
            (0..3).any(|k| q.rim(k) == 1 && (q.v[k] == g || q.v[(k + 1) % 3] == g) && !self.flat_across(i, k, edges))
        })
    }

    /// Triangulates again each face holding a sliver (the patch round it: see patch_of), by constrained Delaunay with points added inside where it would leave slivers. The outline stays as it is, so nothing next to the patch changes; the points added lie in its plane, so no shape changes, and their corners come from the source triangle they lie in. A patch is redone only when the new triangulation has fewer slivers, or as many and a thicker thinnest one. Gives how many patches were redone.
    fn retriangulate(&mut self) -> u32 {
        let mut redone = 0;
        let mut seen: HashSet<usize> = HashSet::new();
        let thin = self.thin_ones();
        if thin.is_empty() {
            return 0;
        }
        let mut edges = self.edge_map();
        for s in thin {
            if seen.contains(&s) || self.tris[s].dead {
                continue;
            }
            let patch = self.patch_of(s, &edges);
            seen.extend(&patch);
            if !patch.is_empty() && self.redo(&patch).is_some() {
                redone += 1;
                edges = self.edge_map();
            }
        }
        redone
    }

    /// The patch round triangle s: the live triangles reached from it across edges two triangles use the opposite ways, of the same solid, face and attributes, within FUZZ/10 of the plane of s's source triangle, with source triangles giving one linear field. None where s lies where the target's shells overlap, or past PATCH_MOST.
    fn patch_of(&self, s: usize, edges: &Uses) -> Vec<usize> {
        let t = &self.tris[s];
        let Some(pl) = SrcPlane::of(t.src()) else { return vec![] };
        let in_plane = |u: &OTri| u.v.iter().all(|g| pl.off(self.at(*g)) <= FUZZ / 10.0);
        if t.overlap || t.fixed || !in_plane(t) {
            return vec![];
        }
        let mut got = HashSet::from([s]);
        let mut todo = vec![s];
        while let Some(i) = todo.pop() {
            for k in 0..3 {
                let Some((o, _)) = self.across(i, k, edges) else { continue };
                let u = &self.tris[o];
                if got.contains(&o) || u.overlap || u.fixed || u.from != t.from || u.face != t.face || !same_bytes(&u.attr, &t.attr) || !in_plane(u) || !same_field(t, u) {
                    continue;
                }
                got.insert(o);
                todo.push(o);
                if got.len() > PATCH_MOST {
                    return vec![];
                }
            }
        }
        let mut out: Vec<usize> = got.into_iter().collect();
        out.sort();
        out
    }

    /// Triangulates a patch again (see retriangulate); None where it doesn't.
    fn redo(&mut self, patch: &[usize]) -> Option<()> {
        let seed = patch[0];
        let pl = SrcPlane::of(self.tris[seed].src())?;
        let [e1, e2] = plane_axes(&pl.n);
        let flat = |p: &Vec3| -> Vec2 { [dot(p, &e1), dot(p, &e2)] };
        // The patch's points, and its outline: the directed edges whose reverse isn't in the patch.
        let mut local: HashMap<u32, u32> = HashMap::new();
        let mut ids: Vec<u32> = vec![];
        let mut corners: Vec<Corner> = vec![];
        let mut directed: JsSet<(u32, u32)> = JsSet::new();
        for &i in patch {
            let t = &self.tris[i];
            for k in 0..3 {
                let g = t.v[k];
                local.entry(g).or_insert_with(|| {
                    ids.push(g);
                    corners.push(Corner { pos: *self.at(g), ..t.c[k].clone() });
                    ids.len() as u32 - 1
                });
                if !directed.add((g, t.v[(k + 1) % 3])) {
                    return None;
                }
            }
        }
        let p2: Vec<Vec2> = ids.iter().map(|g| flat(self.at(*g))).collect();
        // The old triangles in the plane, counterclockwise seen from outside (the game's are clockwise): (v0, v2, v1).
        let old: Vec<[Vec2; 3]> = patch.iter().map(|i| {
            let v = self.tris[*i].v;
            [v[0], v[2], v[1]].map(|g| p2[local[&g] as usize])
        }).collect();
        if old.iter().any(|[a, b, c]| !(orient2(a, b, c) > 0.0)) {
            return None;
        }
        let holding = |q: &Vec2| old.iter().position(|[a, b, c]| orient2(a, b, q) >= 0.0 && orient2(b, c, q) >= 0.0 && orient2(c, a, q) >= 0.0);
        let area = old.iter().fold(0.0, |m, [a, b, c]| m + orient2(a, b, c));
        // The outline as segments counterclockwise: a stored edge x -> y runs y -> x in the plane's turn.
        let segs: Vec<(u32, u32)> = directed.iter().filter(|(x, y)| !directed.has(&(*y, *x))).map(|(x, y)| (local[y], local[x])).collect();
        let thin_of = |ts: &mut dyn Iterator<Item = Tri>| {
            let (mut n, mut least) = (0, f64::INFINITY);
            for t in ts {
                let (h, longest) = altitude(&t);
                if is_sliver(h, longest) {
                    n += 1;
                    least = js_min(least, h);
                }
            }
            (n, least)
        };
        let before = thin_of(&mut patch.iter().map(|i| self.tri(*i)));
        let clear = |x: &Vec2, q: &Vec2| jsmath::hypot2(x[0] - q[0], x[1] - q[1]) >= SNAP_FT;
        let mut o = Fatten {
            thin: Box::new(sliver2),
            keeps: Box::new(|q| holding(q).is_some()),
            free: Box::new(|q, added| {
                holding(q).is_some() && segs.iter().all(|(x, y)| seg_dist2(q, &p2[*x as usize], &p2[*y as usize]) >= SNAP_FT) && p2.iter().all(|x| clear(x, q)) && added.iter().all(|x| clear(x, q))
            }),
            most: 2.0 * segs.len() as f64 + STEINER_EXTRA,
            work: None,
        };
        let r = refine(&p2, segs.iter().map(|(x, y)| [*x as _, *y as _]).collect::<Vec<_>>().as_slice(), self.what, &mut o).ok()?;
        drop(o);
        // The points added, in 3D in the old triangle holding each (so in the patch's plane), with their source corners.
        let given = ids.len();
        for q in &r.points[given..] {
            let h = holding(q)?;
            let [a, b, c] = &old[h];
            let all = orient2(a, b, c);
            let wa = orient2(q, b, c) / all;
            let wb = orient2(a, q, c) / all;
            let t = &self.tris[patch[h]];
            // old[h] is (v0, v2, v1) of t.
            let p = add(&add(&scale(self.at(t.v[0]), wa), &scale(self.at(t.v[2]), wb)), &scale(self.at(t.v[1]), 1.0 - wa - wb));
            corners.push(corner_in(t.src(), &p));
        }
        // The new triangles inside the patch, counterclockwise in the plane, kept as the game winds them (j0, j2, j1).
        let ccw: Vec<[u32; 3]> = r.tris.iter().copied().filter(|u| {
            let [a, b, c] = u.map(|j| r.points[j as usize]);
            holding(&[(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0]).is_some()
        }).collect();
        // It must cover the patch exactly: the same area, each outline edge once and the same way, every other edge twice.
        let covers = ccw.iter().fold(0.0, |m, u| m + orient2(&r.points[u[0] as usize], &r.points[u[1] as usize], &r.points[u[2] as usize]));
        if !((covers - area).abs() <= 1e-9 * area.abs()) {
            return None;
        }
        let want: HashSet<(u32, u32)> = segs.iter().copied().collect();
        let mut made: HashSet<(u32, u32)> = HashSet::new();
        for u in &ccw {
            for k in 0..3 {
                if !made.insert((u[k], u[(k + 1) % 3])) {
                    return None;
                }
            }
        }
        if made.iter().any(|e| !want.contains(e) && !made.contains(&(e.1, e.0))) || want.iter().any(|e| !made.contains(e)) {
            return None;
        }
        let kept: Vec<[u32; 3]> = ccw.iter().map(|u| [u[0], u[2], u[1]]).collect();
        let at: Vec<Tri> = kept.iter().map(|u| u.map(|j| corners[j as usize].pos)).collect();
        if at.iter().any(|t| tri_collapsed(t) || !(dot(&facing(t), &pl.n) > 0.0)) {
            return None;
        }
        let after = thin_of(&mut at.iter().copied());
        if !(after.0 < before.0 || (after.0 == before.0 && after.1 > before.1)) {
            return None;
        }

        // Commit: the old triangles go, the points added join pos, the new triangles take each corner from the patch (or
        // the point added) and the source triangle of the old triangle holding their middle.
        let mut srcs: Vec<Rc<Corners>> = vec![];
        for i in patch {
            let src = self.tris[*i].src_shared();
            if !srcs.iter().any(|s| Rc::ptr_eq(s, &src)) {
                srcs.push(src);
            }
        }
        let on_src_edge = |p: &Vec3, q: &Vec3| {
            srcs.iter().any(|src| {
                (0..3).any(|j| {
                    let (x, y) = (&src[j].pos, &src[(j + 1) % 3].pos);
                    segment_distance(p, p, x, y).d <= FUZZ && segment_distance(q, q, x, y).d <= FUZZ
                })
            })
        };
        let first_new = self.pos.len() as u32;
        let gid = |j: u32| if (j as usize) < given { ids[j as usize] } else { first_new + j - given as u32 };
        let mut news: Vec<OTri> = vec![];
        for (u, t) in kept.iter().zip(&at) {
            let h = holding(&flat(&center3(t))).unwrap_or(0);
            let mut rim = 0;
            for k in 0..3 {
                if on_src_edge(&t[k], &t[(k + 1) % 3]) {
                    rim |= 1 << k;
                }
            }
            news.push(self.tris[seed].like(u.map(gid), u.map(|j| corners[j as usize].clone()), rim, self.tris[patch[h]].src_shared()));
        }
        for c in &corners[given..] {
            self.pos.push(c.pos);
            self.origins.push(vec![c.pos]);
        }
        for i in patch {
            self.kill(*i);
        }
        self.tris.extend(news);
        Some(())
    }

    /// Leaves out the points of the meeting line that lie on the diagonals of bent sides, each merged into the next point of the line, so
    /// that the line runs straight from one edge of such a side to the next. Gives how many. `numbers` as in faces_again. Where two skins
    /// would cross after it, that stretch of the line keeps its points, and so does one where the skin would move under something that lies on it
    /// (`diagonals`): on the target, or in a union on either solid.
    fn leave_out_diagonals(&mut self, numbers: &[Vec<u32>; 2], union: bool, diagonals: Option<&Diagonals>) -> u32 {
        if matches!(diagonals, Some(Diagonals::Stay)) {
            return 0;
        }
        let mut stretches = self.bent_stretches(numbers);
        let mut lying: Option<Vec<Spot>> = None;
        while !stretches.is_empty() {
            // The triangles at each point of these stretches.
            let mut at: HashMap<u32, Vec<usize>> = stretches.iter().flatten().map(|g| (*g, vec![])).collect();
            for i in self.alive() {
                for g in self.tris[i].v {
                    if let Some(l) = at.get_mut(&g) {
                        l.push(i);
                    }
                }
            }
            let mut was: BTreeMap<usize, Was> = BTreeMap::new();
            let count = stretches.iter().enumerate().map(|(s, l)| self.straighten(l, s, &mut at, &mut was)).sum();
            let mut stay = self.newly_crossed(&was);
            if let Some(Diagonals::StayUnder(places)) = diagonals.filter(|_| !was.is_empty()) {
                let skin: BTreeMap<usize, &Was> = was.iter().filter(|(i, _)| union || self.tris[**i].from == Which::A).map(|(i, x)| (*i, x)).collect();
                // The first round has all the stretches there are, and so every place that any later one asks for.
                let lying = lying.get_or_insert_with(|| places(&skin.values().map(|x| x.v.map(|g| *self.at(g))).collect::<Vec<Tri>>()));
                stay.extend(self.moved_under(&skin, lying));
            }
            if stay.is_empty() {
                return count;
            }
            for (i, x) in was {
                let t = &mut self.tris[i];
                (t.v, t.c, t.rim, t.src, t.dead) = (x.v, x.c, x.rim, x.src, false);
            }
            let mut s = 0..;
            stretches.retain(|_| s.next().is_none_or(|s| !stay.contains(&s)));
        }
        0
    }

    /// The stretches of the meeting line that the diagonal of a bent side puts a tooth in: each from one point that stays to the next, with
    /// the points inside the sides between them. Those on the lines inside a flat side go too, or they would bend the line in their turn.
    fn bent_stretches(&self, numbers: &[Vec<u32>; 2]) -> Vec<Vec<u32>> {
        if !self.inner.values().flatten().any(|b| b.off > FACE_FLAT_FT) {
            return vec![];
        }
        // The meeting line as it is now, and the sides at each inner point: the repair may have moved it onto an edge, which has two.
        let mut next: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for ((x, y), on) in self.edge_map() {
            if matches!(on[..], [(i, _), (j, _)] if self.tris[i].from != self.tris[j].from) {
                next.entry(x).or_default().push(y);
                next.entry(y).or_default().push(x);
            }
        }
        next.values_mut().for_each(|l| l.sort_unstable());
        let mut sides: HashMap<u32, HashSet<(usize, u32)>> = HashMap::new();
        for t in self.tris.iter().filter(|t| !t.dead) {
            let side = (t.from as usize, numbers[t.from as usize][t.face as usize]);
            for g in t.v.iter().filter(|g| self.inner.contains_key(g)) {
                sides.entry(*g).or_default().insert(side);
            }
        }
        let inside = |g: u32| sides.get(&g).is_some_and(|s| s.len() == 2) && !self.corner.contains(&g) && next.get(&g).is_some_and(|l| l.len() == 2);
        let mut seen: HashSet<u32> = HashSet::new();
        let mut out = vec![];
        for (&from, l) in next.iter().filter(|x| !inside(*x.0)) {
            for &to in l {
                let (mut line, mut last) = (vec![from, to], to);
                while inside(last) && seen.insert(last) {
                    let before = line[line.len() - 2];
                    last = next[&last].iter().copied().find(|g| *g != before).unwrap_or(from);
                    line.push(last);
                }
                if self.has_tooth(&line) {
                    // From the same end for a cut and its mirror image across the ship.
                    if taken_first((0.0, self.at(last)), (0.0, self.at(from))) {
                        line.reverse();
                    }
                    out.push(line);
                }
            }
        }
        out
    }

    /// Whether the diagonal of a bent side takes a stretch of the meeting line off the straight line between its ends, by no more than that
    /// side bends itself. It is measured square to the side: where the solids meet at a shallow angle, a small bend makes a long tooth.
    fn has_tooth(&self, line: &[u32]) -> bool {
        let [first, points @ .., last] = line else { return false };
        let (a, b) = (self.at(*first), self.at(*last));
        let bends: Vec<&Bend> = points.iter().filter_map(|g| self.inner.get(g)).flatten().filter(|b| b.off > FACE_FLAT_FT).collect();
        let off: Vec<Vec3> = points.iter().map(|g| sub(self.at(*g), &lerp(a, b, segment_distance(self.at(*g), self.at(*g), a, b).t))).collect();
        first != last
            && !bends.is_empty()
            && off.iter().any(|d| length(d) > FUZZ)
            && off.iter().all(|d| bends.iter().all(|b| dot(d, &b.n).abs() <= js_min(b.off, BEND_MOST_FT)))
    }

    /// Leaves out what it can of the points inside a stretch, number `s`: each goes into the nearer of the two beside it, or else the other.
    /// Again while one goes, as that can make room for the next. Gives how many.
    fn straighten(&mut self, line: &[u32], s: usize, at: &mut HashMap<u32, Vec<usize>>, was: &mut BTreeMap<usize, Was>) -> u32 {
        let mut line = line.to_vec();
        let given = line.len();
        loop {
            let (had, mut k) = (line.len(), 1);
            while k + 1 < line.len() {
                let (a, p, b) = (line[k - 1], line[k], line[k + 1]);
                let far = |g: u32| distance(self.at(g), self.at(p));
                let near = if far(b) < far(a) { [b, a] } else { [a, b] };
                if near.into_iter().any(|w| self.leave_out(p, w, s, at, was)) {
                    line.remove(k);
                } else {
                    k += 1;
                }
            }
            if line.len() == had {
                return (given - had) as u32;
            }
        }
    }

    /// Merges point `p` of stretch `s` into `w`, the next point of it, where `without` allows it.
    fn leave_out(&mut self, p: u32, w: u32, s: usize, at: &mut HashMap<u32, Vec<usize>>, was: &mut BTreeMap<usize, Was>) -> bool {
        let Some((on, made)) = self.without(p, w, at, was) else { return false };
        let mut note = |i: usize, t: &OTri| {
            let x = was.entry(i).or_insert_with(|| Was { v: t.v, c: t.c.clone(), rim: t.rim, src: t.src.clone(), by: vec![] });
            if !x.by.contains(&s) {
                x.by.push(s);
            }
        };
        for i in on {
            note(i, &self.tris[i]);
            self.tris[i].dead = true;
        }
        for (i, k, c) in made {
            note(i, &self.tris[i]);
            let t = &mut self.tris[i];
            // One that leaves the plane it was cut from is of no source triangle any more: faces_again joins the others by theirs.
            if !SrcPlane::of(t.src()).is_some_and(|pl| pl.off(&c.pos) <= FUZZ) {
                t.src = None;
            }
            (t.v[k], t.c[k]) = (w, c);
            t.rim &= !(1 << k | 1 << ((k + 2) % 3));
            at.entry(w).or_default().push(i);
        }
        true
    }

    /// What merging point `p` into `w` does: the two triangles on the edge between them go, and each other one at `p` has its corner there (by
    /// its number) at `w`. None where it can't be: where `p` and `w` aren't joined by one edge of the seam alone, at a face the cut never
    /// touched or where the target's shells overlap, and where a triangle would turn by more than TURN_MOST_DEG from how it was, lose its
    /// area, become a sliver or be lit from behind.
    fn without(&self, p: u32, w: u32, at: &HashMap<u32, Vec<usize>>, was: &BTreeMap<usize, Was>) -> Option<(Vec<usize>, Vec<(usize, usize, Corner)>)> {
        let live = |g: u32| at.get(&g).into_iter().flatten().copied().filter(|i| !self.tris[*i].dead);
        let (on, rest): (Vec<usize>, Vec<usize>) = live(p).partition(|i| self.tris[*i].v.contains(&w));
        let stays = |i: &usize| self.tris[*i].fixed || self.tris[*i].overlap || self.tris[*i].quad_of.is_some();
        let beside = |g: u32| -> HashSet<u32> { live(g).flat_map(|i| self.tris[i].v).filter(|x| *x != p && *x != w).collect() };
        if on.len() != 2 || on.iter().chain(&rest).any(stays) || beside(p).intersection(&beside(w)).count() != 2 {
            return None;
        }
        let least = jsmath::cos(TURN_MOST_DEG * std::f64::consts::PI / 180.0);
        let to = *self.at(w);
        let moved = |i: usize| {
            let t = &self.tris[i];
            let corner = |t: &OTri, g: u32| t.v.iter().position(|v| *v == g);
            let k = corner(t, p)?;
            // The triangle of its side that has both points says what the side carries at `w`. Its own light goes on over its own half where
            // the two halves are lit apart, and so does its own texture.
            let half = on.iter().map(|j| &self.tris[*j]).find(|o| o.from == t.from)?;
            let (there, here) = (&half.c[corner(half, w)?], &half.c[corner(half, p)?]);
            let one_light = dot(&here.normal, &t.c[k].normal) > 1.0 - 1e-6;
            let own = || corner_in(t.src(), &to);
            let uv = if same_uv(here, &t.c[k]) { there.uv } else { own().uv };
            let c = Corner { pos: to, normal: if one_light { there.normal } else { own().normal }, uv, ..there.clone() };
            let (now, mut new) = (self.tri(i), self.tri(i));
            new[k] = to;
            let normals = [0, 1, 2].map(|x| &t.c[x].normal);
            let mut lit = normals;
            lit[k] = &c.normal;
            let (n, first) = (facing(&new), facing(&was.get(&i).map_or(now, |x| x.v.map(|g| *self.at(g)))));
            let sound = !tri_collapsed(&new)
                && dot(&n, &first) > least * length(&n) * length(&first)
                && (!sliver(&new) || sliver(&now))
                && (corners_behind(&new, lit).is_empty() || !corners_behind(&now, normals).is_empty());
            sound.then_some((i, k, c))
        };
        let made = rest.into_iter().map(moved).collect::<Option<Vec<_>>>()?;
        Some((on, made))
    }

    /// The stretches that moved the skin away under what lies there, by its places `lying`. `skin`: the triangles that they changed, as they were. Where one place wants the
    /// skin as it was and another as it is now, the one that is further off otherwise has it.
    fn moved_under(&self, skin: &BTreeMap<usize, &Was>, lying: &[Spot]) -> HashSet<usize> {
        if lying.is_empty() {
            return HashSet::new();
        }
        // Each with its stretch, and whether it is as it was or as it is now.
        let mut all: Vec<(Tri, Vec3, usize, bool)> = vec![];
        for (&i, x) in skin {
            let mut add = |t: Tri, now: bool| all.extend(x.by.iter().map(|s| (t, unit(&facing(&t)), *s, now)));
            add(x.v.map(|g| *self.at(g)), false);
            if !self.tris[i].dead {
                add(self.tri(i), true);
            }
        }
        let grid = TriGrid::new(&all.iter().map(|x| x.0).collect::<Vec<Tri>>());
        const FAR_FT: f64 = REACH_FT + BEND_MOST_FT;
        // Of each stretch how far the skin went at most under those that want it as it is now, and under the others.
        let mut far: HashMap<usize, [f64; 2]> = HashMap::new();
        for Spot { at: p, drawn } in lying {
            let near = grid.near(&p.map(|x| x - FAR_FT), &p.map(|x| x + FAR_FT));
            for s in near.iter().map(|i| all[*i as usize].2).collect::<BTreeSet<usize>>() {
                let over = |now: bool| height_over(p, near.iter().map(|i| &all[*i as usize]).filter(|x| (x.2, x.3) == (s, now)).map(|x| (&x.0, x.1)), FAR_FT);
                let Some((was, now)) = over(false).zip(over(true)).filter(|(was, now)| was.abs().min(now.abs()) <= REACH_FT) else { continue };
                let most = &mut far.entry(s).or_default()[usize::from(*drawn)];
                *most = js_max(*most, (was - now).abs());
            }
        }
        far.into_iter().filter(|(_, [now, was])| *was > STAYS_FT && was >= now).map(|x| x.0).collect()
    }

    /// The stretches whose triangles go through another one now that they didn't go through before.
    fn newly_crossed(&self, was: &BTreeMap<usize, Was>) -> HashSet<usize> {
        let mut out = HashSet::new();
        if was.is_empty() {
            return out;
        }
        let live: Vec<usize> = self.alive().collect();
        let grid = TriGrid::new(&live.iter().map(|i| self.tri(*i)).collect::<Vec<Tri>>());
        // An edge of one through the inside of the other, but for edges that end at a corner of it.
        let through = |x: [u32; 3], y: [u32; 3]| {
            let t = y.map(|g| *self.at(g));
            (0..3).map(|k| (x[k], x[(k + 1) % 3])).any(|(p, q)| !y.contains(&p) && !y.contains(&q) && edge_crossing(self.at(p), self.at(q), &t).is_some())
        };
        let meet = |x: [u32; 3], y: [u32; 3]| through(x, y) || through(y, x);
        let given = |i: usize| was.get(&i).map_or(self.tris[i].v, |x| x.v);
        for (&i, x) in was.iter().filter(|x| !self.tris[*x.0].dead) {
            let Some(round) = box_of(&self.tri(i)) else { continue };
            for j in grid.near(&round.min, &round.max).into_iter().map(|j| live[j as usize]).filter(|j| *j != i) {
                if meet(self.tris[i].v, self.tris[j].v) && !meet(given(i), given(j)) {
                    out.extend(x.by.iter().chain(was.get(&j).into_iter().flat_map(|y| &y.by)));
                }
            }
        }
        out
    }

    /// Names what is left of each face the cut touched as one face, or as one for each piece of it; `numbers` has the face of
    /// each stored face of the two solids. With `join`, each is then cut again whole (`Join`) where that leaves fewer triangles.
    fn faces_again(&mut self, numbers: &[Vec<u32>; 2], own: &HashSet<u32>, given_behind: &HashSet<u32>, join: bool) {
        let live: Vec<usize> = self.alive().collect();
        let tris = live.iter().map(|i| {
            let t = &self.tris[*i];
            MeshTri { v: t.v, c: t.c.clone(), attr: vec![], face: t.face, group: NO_GROUP, quad_of: None }
        });
        let m = HullMesh { pos: self.pos.clone(), tris: tris.collect() };
        let uses = edge_uses(&m);
        // The triangles left of each face, but for faces the cut never touched. Where the target's shells overlap, a face
        // can be there twice, and stays in triangles.
        let mut left: BTreeMap<(usize, u32), Vec<u32>> = BTreeMap::new();
        let mut touched: HashSet<(usize, u32)> = HashSet::new();
        for (k, i) in live.iter().enumerate() {
            let t = &self.tris[*i];
            let face = (t.from as usize, numbers[t.from as usize][t.face as usize]);
            left.entry(face).or_default().push(k as u32);
            if !t.fixed {
                touched.insert(face);
            }
        }
        left.retain(|f, l| touched.contains(f) && !l.iter().any(|k| self.tris[live[*k as usize]].overlap));
        let mut patches: Vec<Patch> = vec![];
        for piece in left.values().flat_map(|l| pieces_of(&m, l)) {
            match Patch::of(&m, &uses, piece) {
                Ok(p) => patches.push(p),
                // A bent face cut through: each of its triangles as given is flat. Those that left their planes for a straight seam
                // have none (null), and are one face where two of them make a four-sided one.
                Err(piece) => {
                    let mut by: JsMap<*const Corners, Vec<u32>> = JsMap::new();
                    for k in piece {
                        let from = self.tris[live[k as usize]].src.as_ref().map_or(std::ptr::null(), Rc::as_ptr);
                        by.get_or_set(from, Vec::new).push(k);
                    }
                    patches.extend(by.values().flat_map(|l| pieces_of(&m, l)).filter_map(|l| Patch::of(&m, &uses, l).ok()));
                }
            }
        }
        let made = if join { Join::new(&m, &uses, &patches, own).cut() } else { vec![] };
        let mut made = made.into_iter();
        for p in &patches {
            let old = p.tris.iter().map(|k| live[*k as usize]);
            let Some(new) = made.next().flatten() else {
                if p.tris.len() > 1 {
                    let group = new_group();
                    old.for_each(|i| self.tris[i].group = group);
                }
                continue;
            };
            // A piece of a face that was lit from behind has its normals.
            let like = old.clone().find(|i| self.tris[*i].from == Which::A && given_behind.contains(&self.tris[*i].face)).unwrap_or(live[p.tris[0] as usize]);
            let (attr, from, face) = (self.tris[like].attr.clone(), self.tris[like].from, self.tris[like].face);
            old.for_each(|i| self.kill(i));
            let base = self.tris.len();
            self.tris.extend(new.into_iter().map(|t| OTri {
                v: t.v,
                c: t.c,
                attr: attr.clone(),
                from,
                face,
                quad_of: t.quad_of.map(|q| base + q as usize),
                dead: false,
                rim: 0,
                src: None,
                overlap: false,
                fixed: false,
                group: t.group,
            }));
        }
    }

    /// Refuses unless every edge of the live triangles is used exactly twice, once each way, except edges with a triangle where the target's own shells overlap, where the faces kept once per shell meet in more.
    fn check_manifold(&self) -> Result<(), SohError> {
        let mut uses: JsMap<EdgeKey, (u32, u32, bool)> = JsMap::new();
        for t in self.tris.iter().filter(|t| !t.dead) {
            for k in 0..3 {
                let (x, y) = (t.v[k], t.v[(k + 1) % 3]);
                let u = uses.get_or_set(ekey(x, y), || (0, 0, false));
                if x < y {
                    u.0 += 1;
                } else {
                    u.1 += 1;
                }
                u.2 |= t.overlap;
            }
        }
        for (e, (there, back, shared)) in uses.iter() {
            if (*there, *back) != (1, 1) && !shared {
                return Err(SohError::new(format!("{}: the cut would leave {} faces meeting along the edge at {}; {MOVE}", self.what, there + back, point_text(&mid(self.at(e.0), self.at(e.1))))));
            }
        }
        Ok(())
    }
}

/// What is left of a face in one piece: its triangles in the mesh of the live ones, and its outline.
struct Patch {
    tris: Vec<u32>,
    loops: Vec<Vec<u32>>,
}

impl Patch {
    /// The triangles again where they can't be one face: not flat, and not a face of four corners.
    fn of(m: &HullMesh, uses: &EdgeUses, tris: Vec<u32>) -> Result<Patch, Vec<u32>> {
        let Some(loops) = loops_in(m, uses, &tris).filter(|l| !l.is_empty()) else { return Err(tris) };
        let four = tris.len() == 2 && loops.len() == 1;
        let at = |k: &u32| m.tris[*k as usize].v.map(|g| m.pos[g as usize]).to_vec();
        if four || tris.len() == 1 || flat_together(&tris.iter().map(at).collect::<Vec<_>>()) { Ok(Patch { tris, loops }) } else { Err(tris) }
    }
}

/// Cuts each patch again as a whole.
///
/// Where the meeting line crosses an edge inside a face, that face got a point there, and the other solid's face with it.
/// Between two faces the line is straight, so once both are cut whole such a point says nothing: it goes, from both or from
/// neither. A corner of either solid stays, and so does a point where three faces meet, where the line bends (the repair moved
/// it), or where a hidden line ends.
struct Join<'a> {
    m: &'a HullMesh,
    uses: &'a EdgeUses,
    patches: &'a [Patch],
    lines: Vec<Vec<[u32; 2]>>,
    /// For each run (a stretch of points on the meeting line that nothing but the triangles inside the two faces beside it asks
    /// for), whether it stays.
    stays: Vec<bool>,
    /// The run each point is of.
    run_of: HashMap<u32, usize>,
}

impl<'a> Join<'a> {
    fn new(m: &'a HullMesh, uses: &'a EdgeUses, patches: &'a [Patch], own: &HashSet<u32>) -> Join<'a> {
        let lines: Vec<Vec<[u32; 2]>> = patches.iter().map(|p| hidden_lines(m, &p.tris)).collect();
        let mut j = Join { m, uses, patches, lines, stays: vec![], run_of: HashMap::new() };
        // How many triangles use each point, in all and in patches of more than one.
        let mut all = vec![0_u32; m.pos.len()];
        m.tris.iter().flat_map(|t| t.v).for_each(|g| all[g as usize] += 1);
        let mut beside: Vec<Vec<u32>> = vec![vec![]; m.pos.len()];
        let mut mine = vec![0_u32; m.pos.len()];
        for (x, p) in patches.iter().enumerate().filter(|x| x.1.tris.len() > 1) {
            p.loops.iter().flatten().for_each(|g| beside[*g as usize].push(x as u32));
            p.tris.iter().flat_map(|k| m.tris[*k as usize].v).for_each(|g| mine[g as usize] += 1);
        }
        let ends: HashSet<u32> = j.lines.iter().flatten().flatten().copied().collect();
        // Two patches, each with the point on its outline once, and nothing else there.
        let free = |g: u32| {
            let k = g as usize;
            !own.contains(&g) && !ends.contains(&g) && all[k] == mine[k] && matches!(beside[k][..], [x, y] if x != y)
        };
        for l in patches.iter().filter(|p| p.tris.len() > 1).flat_map(|p| &p.loops) {
            // From a point that stays, round to it again.
            let Some(first) = l.iter().position(|g| !free(*g)) else { continue };
            let round: Vec<u32> = (0..=l.len()).map(|k| l[(first + k) % l.len()]).collect();
            let mut from = 0;
            for to in 1..round.len() {
                if free(round[to]) {
                    continue;
                }
                let points = &round[from + 1..to];
                if !points.is_empty() && !j.run_of.contains_key(&points[0]) {
                    let (a, b) = (round[from], round[to]);
                    let at = |g: u32| &m.pos[g as usize];
                    let same = points.iter().all(|g| beside[*g as usize] == beside[points[0] as usize]);
                    let straight = a != b && points.iter().all(|g| segment_distance(at(*g), at(*g), at(a), at(b)).d <= FUZZ);
                    points.iter().for_each(|g| {
                        j.run_of.insert(*g, j.stays.len());
                    });
                    j.stays.push(!same || !straight || uses.has(&ekey(a, b)));
                }
                from = to;
            }
        }
        j
    }

    /// For each patch its new triangles, by the mesh's points; None where it stays as it is.
    fn cut(mut self) -> Vec<Option<Vec<MeshTri>>> {
        // The runs beside each patch.
        let runs: Vec<Vec<usize>> = self.patches.iter().map(|p| {
            let mut l: Vec<usize> = p.loops.iter().flatten().filter_map(|g| self.run_of.get(g).copied()).collect();
            l.sort_unstable();
            l.dedup();
            l
        }).collect();
        // Each patch as last cut, and the runs it was cut without.
        let mut made: Vec<Option<(Vec<usize>, Option<Vec<MeshTri>>)>> = self.patches.iter().map(|_| None).collect();
        loop {
            let mut again = false;
            for x in 0..self.patches.len() {
                let gone: Vec<usize> = runs[x].iter().copied().filter(|r| !self.stays[*r]).collect();
                if made[x].as_ref().is_some_and(|(had, _)| *had == gone) {
                    continue;
                }
                let new = self.patch(x, !gone.is_empty());
                if new.is_none() && !gone.is_empty() {
                    // It needs its points, so the faces beside it do too.
                    gone.iter().for_each(|r| self.stays[*r] = true);
                    again = true;
                    continue;
                }
                made[x] = Some((gone, new));
            }
            // A patch cut without a run that stays after all is cut anew.
            if !again {
                return made.into_iter().map(|m| m.and_then(|x| x.1)).collect();
            }
        }
    }

    /// Patch `x` without the runs that go. With `fewer` any cut will do, as it has fewer points; else only one with fewer
    /// triangles, or as many and fewer thin ones.
    fn patch(&self, x: usize, fewer: bool) -> Option<Vec<MeshTri>> {
        let (m, p) = (self.m, &self.patches[x]);
        if p.tris.len() < 2 {
            return None;
        }
        let goes = |g: &u32| self.run_of.get(g).is_some_and(|r| !self.stays[*r]);
        let loops: Vec<Vec<u32>> = p.loops.iter().map(|l| l.iter().copied().filter(|g| !goes(g)).collect()).collect();
        let cut = cut_again(&OldFace { m, tris: &p.tris }, &NewOutline { loops: &loops, lines: &self.lines[x], pos: &m.pos }, "the cut").ok()?;
        let thin = |ts: &mut dyn Iterator<Item = [u32; 3]>| ts.filter(|v| sliver(&v.map(|g| m.pos[g as usize]))).count();
        let better = || {
            let (new, old) = (cut.tris.len(), p.tris.len());
            new < old || (new == old && thin(&mut cut.tris.iter().map(|t| t.v)) < thin(&mut p.tris.iter().map(|k| m.tris[*k as usize].v)))
        };
        if !cut.border.is_empty() || !(fewer || better()) {
            return None;
        }
        // An edge inside it mustn't be one of the shape elsewhere: four faces would meet there.
        let outline: HashSet<EdgeKey> = loops.iter().flat_map(|l| (0..l.len()).map(move |k| ekey(l[k], l[(k + 1) % l.len()]))).collect();
        let mine: HashSet<u32> = p.tris.iter().copied().collect();
        let taken = |e: EdgeKey| !outline.contains(&e) && self.uses.get(&e).is_some_and(|l| l.iter().any(|k| !mine.contains(k)));
        let clear = cut.tris.iter().all(|t| (0..3).all(|k| !taken(ekey(t.v[k], t.v[(k + 1) % 3]))));
        clear.then_some(cut.tris)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::fresh_look::all_plain;
    use crate::build::hull::faces::{face_numbers, is_inner};
    use crate::build::hull::kernel::{check_closed_solid, faces_from_corners, Poly};
    use crate::build::hull::loft::{section_loft, LoftCommon, LoftForm, LoftSection, SectionLoftSpec};
    use crate::build::hull::profiles::ProfileSpec;
    use crate::build::shapes::{mirror, Shading};
    use crate::companion::Axis;
    use crate::format::build::box_faces;
    use crate::mesh::Columns;
    use crate::vec3::{newell, unit_div};

    /// A box of six quads.
    fn block([x, y, z]: Vec3, [u, v, w]: Vec3) -> Arc<Mesh> {
        let sides = [
            [[x, y, z], [x, v, z], [u, v, z], [u, y, z]],
            [[x, y, w], [u, y, w], [u, v, w], [x, v, w]],
            [[x, y, z], [u, y, z], [u, y, w], [x, y, w]],
            [[u, y, z], [u, v, z], [u, v, w], [u, y, w]],
            [[u, v, z], [x, v, z], [x, v, w], [u, v, w]],
            [[x, v, z], [x, y, z], [x, y, w], [x, v, w]],
        ];
        let poly = |s: &[Vec3; 4]| {
            let n = unit_div(&newell(s));
            Poly { corners: s.map(|p| Corner { pos: p, uv: [p[0] + p[2], p[1] - p[2]], normal: n, extra: vec![0] }).to_vec(), attr: vec![0] }
        };
        faces_from_corners(&sides.each_ref().map(poly), "test").unwrap()
    }

    fn largest(m: &Mesh) -> u32 {
        m.groups.as_ref().map_or(1, |g| g.sizes().into_iter().max().unwrap_or(1))
    }

    #[test]
    fn a_face_cut_again_and_again_stays_one_face_with_no_more_triangles_than_its_outline_needs() {
        // Pockets in the top of a plate, none with a corner on a line inside the top.
        let plate = block([0.0; 3], [10.0, 10.0, 2.0]);
        let cut = |m: &Arc<Mesh>, f: fn(&Arc<Mesh>, &Arc<Mesh>, BooleanMode, &BooleanOptions) -> Result<BooleanResult, SohError>, at: [f64; 2]| {
            let cutter = block([at[0], at[1], 1.0], [at[0] + 2.0, at[1] + 2.0, 3.0]);
            f(m, &cutter, BooleanMode::Difference, &BooleanOptions::default()).unwrap().faces
        };
        let tris = |m: &Mesh| m.corners_len() / 3;
        let one = cut(&plate, boolean_joined, [4.0, 3.0]);
        // The top with its hole 8, five sides and five of the pocket 2 each; the pocket's top is gone.
        assert_eq!((tris(&one), largest(&one)), (28, 8));
        let two = cut(&one, boolean_joined, [1.0, 6.5]);
        assert_eq!((tris(&two), largest(&two)), (44, 14));
        // Uncut, the pieces are one face all the same.
        let plain = cut(&plate, boolean_faces, [4.0, 3.0]);
        assert!(tris(&plain) > 28 && largest(&plain) > 8);
    }

    /// A corner that was lit from behind before a cut, far from the hole, neither refuses the cut nor is changed by it.
    #[test]
    fn a_corner_lit_from_behind_before_stays_so() {
        let hull = box_faces(&[0.0; 3], &[20.0, 10.0, 10.0]);
        // The first corner of a face at the end x = 0, turned about: the hole is at the other end.
        let pos = hull.shape.pos.view();
        let far = (0..hull.faces()).find(|f| hull.tris(*f).all(|t| pos.tri(t).iter().all(|p| p[0] == 0.0))).unwrap();
        let at = hull.corners(far).next().unwrap();
        let mut c = Columns::of(&hull);
        c.nrm = c.nrm.set([(at as u32, [1.0, 0.0, 0.0])]);
        let hull = c.finish(Some(&hull));
        assert_eq!(faces_lit_behind(&hull), HashSet::from([far]));
        let cutter = box_faces(&[15.0, 3.0, 3.0], &[25.0, 7.0, 7.0]);
        let cut = boolean_faces(&hull, &cutter, BooleanMode::Difference, &BooleanOptions { new_faces: None, what: None }).unwrap_or_else(|e| panic!("{}", e.message));
        assert_eq!(faces_lit_behind(&cut.faces).len(), 1);
    }

    #[test]
    fn corner_proximity_1_4mm_cut_succeeds() {
        // 0.0046 ft ≈ 1.4 mm (< SNAP_FT = 0.01 ft): target corner (0, 0, 0) lies on cutter's bottom face z=0 (so snap_band leaves it put),
        // while cutter's bottom quad diagonal y = x + 0.0046 crosses target's edge x=0, z=0 at (0, 0.0046, 0), 1.4 mm from the corner.
        let target = block([0.0, 0.0, 0.0], [10.0, 10.0, 4.0]);
        let cutter = block([-2.0, -2.0 + 0.0046, 0.0], [3.0, 3.0 + 0.0046, 2.0]);
        assert!(crate::build::hull::contacts::contacts(&target, &cutter, "test").is_err(), "raw contacts should flag 1.4 mm corner proximity");
        let cut = boolean_faces(&target, &cutter, BooleanMode::Difference, &BooleanOptions::default()).unwrap_or_else(|e| panic!("{}", e.message));
        assert!(signed_volume(&cut.faces) > 0.0);
        assert_eq!(face_faults(&cut.faces).open, 0.0);

        // Symmetric double-sided 1.4 mm corner proximity on both port (-5, 0, 0) and starboard (5, 10, 0) corners.
        let sym_target = block([-5.0, 0.0, 0.0], [5.0, 10.0, 4.0]);
        let sym_cutter = block([-7.0, -2.0 + 0.0046, 0.0], [7.0, 12.0 + 0.0046, 2.0]);
        assert!(crate::build::hull::contacts::contacts(&sym_target, &sym_cutter, "test").is_err(), "raw contacts should flag symmetric 1.4 mm corner proximity");
        let sym_cut = boolean_faces(&sym_target, &sym_cutter, BooleanMode::Difference, &BooleanOptions::default()).unwrap_or_else(|e| panic!("{}", e.message));
        assert!(signed_volume(&sym_cut.faces) > 0.0);
        assert_eq!(face_faults(&sym_cut.faces).open, 0.0);
    }

    #[test]
    fn cut_part_subtract_handles_notch_pocket_hole_and_deletes_cutter_by_default() {
        use crate::build::hull::edits::{CutOptions, CutOptionsMode, CutPart, CutterSpec};
        use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
        use crate::companion::Companion;
        use crate::given::TypeOrName;
        use crate::model::commands::add_part;
        use crate::model::edit::{Cx, Op, State};
        use crate::model::testing::design;

        let d = design(vec![]);
        let add_hull = |d: &Arc<crate::format::design::Design>, faces: Arc<Mesh>| {
            let p = new_part(d, &TypeOrName::Name("Hull".into()), &PartGeometry::Faces { faces }, None, &NewPartOptions::default()).unwrap();
            let id = p.id;
            let (d, _) = add_part(d, &p).unwrap();
            (d, id)
        };
        let (d, target_id) = add_hull(&d, box_faces(&[0.0, 0.0, 0.0], &[10.0, 10.0, 4.0]));
        let (d, notch_id) = add_hull(&d, box_faces(&[-1.0, -1.0, -1.0], &[3.0, 3.0, 5.0]));
        let (d, pocket_id) = add_hull(&d, box_faces(&[5.0, 5.0, 2.0], &[8.0, 8.0, 5.0]));
        let (d, hole_id) = add_hull(&d, box_faces(&[1.0, 6.0, -1.0], &[3.0, 8.0, 5.0]));
        let (d, pocket_explicit_id) = add_hull(&d, box_faces(&[6.0, 1.0, 2.0], &[8.0, 3.0, 5.0]));
        let s0 = State::new(d, Arc::new(Companion::default()));

        // 1. Open L-corner notch with mode: subtract and keep_cutter: None (must default to deleting cutter).
        let op_notch = CutPart {
            id: target_id,
            cutter: CutterSpec::Part { part: notch_id },
            opts: CutOptions { mode: CutOptionsMode::Subtract, face_attributes: None, keep_cutter: None, merge_flat: None },
        };
        let d1 = op_notch.run(&s0, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).of_the_parts().0;
        assert!(d1.parts.held(notch_id).is_none(), "subtract should delete cutter by default");
        let s1 = State::new(d1, s0.companion().clone());

        // 2. Blind pocket with mode: subtract and keep_cutter: None.
        let op_pocket = CutPart {
            id: target_id,
            cutter: CutterSpec::Part { part: pocket_id },
            opts: CutOptions { mode: CutOptionsMode::Subtract, face_attributes: None, keep_cutter: None, merge_flat: None },
        };
        let d2 = op_pocket.run(&s1, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).of_the_parts().0;
        assert!(d2.parts.held(pocket_id).is_none(), "subtract pocket should delete cutter by default");
        let s2 = State::new(d2, s1.companion().clone());

        // 3. Through-hole (2 seams) with mode: subtract.
        let op_hole = CutPart {
            id: target_id,
            cutter: CutterSpec::Part { part: hole_id },
            opts: CutOptions { mode: CutOptionsMode::Subtract, face_attributes: None, keep_cutter: None, merge_flat: None },
        };
        let d3 = op_hole.run(&s2, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).of_the_parts().0;
        assert!(d3.parts.held(hole_id).is_none(), "subtract hole should delete cutter by default");
        let s3 = State::new(d3, s2.companion().clone());

        // 4. Explicit keepCutter: false on pocket always deletes cutter.
        let op_pocket_del = CutPart {
            id: target_id,
            cutter: CutterSpec::Part { part: pocket_explicit_id },
            opts: CutOptions { mode: CutOptionsMode::Pocket, face_attributes: None, keep_cutter: Some(false), merge_flat: None },
        };
        let d4 = op_pocket_del.run(&s3, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).of_the_parts().0;
        assert!(d4.parts.held(pocket_explicit_id).is_none(), "explicit keepCutter: false must delete cutter");
    }

    // ------------------------------------------------------------------ straight seams

    fn lofted(shading: Option<Shading>, sections: Vec<LoftSection>) -> Arc<Mesh> {
        let common = LoftCommon { shading, ..LoftCommon::default() };
        section_loft(&SectionLoftSpec { common, form: LoftForm::Axis { axis: Axis::Y, sections } }).unwrap_or_else(|e| panic!("{}", e.message))
    }

    /// A bar along y through `n` sections `step` ft apart, `w` ft to either side of its middle in z and `h` in x, each turned `deg` degrees
    /// on from the last. Its sides are bent unless `deg` is 0.
    fn bar_of(n: u32, step: f64, [w, h]: Vec2, deg: f64, shading: Option<Shading>) -> Arc<Mesh> {
        let section = |i: u32| {
            let a = ((f64::from(i) - f64::from(n - 1) / 2.0) * deg).to_radians();
            let (c, s) = (jsmath::cos(a), jsmath::sin(a));
            let profile = ProfileSpec::Vec2s([[-w, -h], [w, -h], [w, h], [-w, h]].map(|[u, v]| [u * c - v * s, u * s + v * c]).to_vec());
            LoftSection { profile, at: f64::from(i) * step }
        };
        lofted(shading, (0..n).map(section).collect())
    }

    /// 10 ft wide and 16 ft high, 40 ft long.
    fn bar(deg: f64) -> Arc<Mesh> {
        bar_of(11, 4.0, [8.0, 5.0], deg, None)
    }

    /// Takes off all of the bar past x = 4.
    fn wall() -> Arc<Mesh> {
        block([4.0, -10.0, -30.0], [30.0, 60.0, 30.0])
    }

    /// A deck that twists a little, and a wedge that stands up through it.
    fn deck_and_wedge() -> [Arc<Mesh>; 2] {
        let t = jsmath::tan(40.0_f64.to_radians());
        let section = |at: f64| LoftSection { at, profile: ProfileSpec::Vec2s(vec![[-3.0, -14.0], [5.0 - 6.0 * t, -14.0], [5.0 + 24.0 * t, 16.0], [-3.0, 16.0]]) };
        [bar_of(13, 5.0, [5.0, 20.0], 1.5, None), lofted(None, vec![section(8.0), section(52.0)])]
    }

    #[track_caller]
    fn done(r: Result<BooleanResult, SohError>) -> BooleanResult {
        r.unwrap_or_else(|e| panic!("{}", e.message))
    }

    #[track_caller]
    fn cut_by(a: &Arc<Mesh>, b: &Arc<Mesh>) -> BooleanResult {
        done(boolean_joined(a, b, BooleanMode::Difference, &BooleanOptions::default()))
    }

    /// The seams' points, each with how far it is off the line between its neighbors.
    fn seam_points(r: &BooleanResult) -> Vec<(Vec3, f64)> {
        let off = |l: &[Vec3], i: usize| segment_distance(&l[i], &l[i], &l[(i + l.len() - 1) % l.len()], &l[(i + 1) % l.len()]).d;
        r.seams.iter().flat_map(|s| (0..s.pos.len()).map(|i| (s.pos[i], off(&s.pos, i)))).collect()
    }

    /// The points where a seam turns that are on no edge between two sides of either solid: the teeth.
    fn teeth(r: &BooleanResult, solids: [&Arc<Mesh>; 2]) -> Vec<Vec3> {
        let on_edge = |m: &Arc<Mesh>, p: &Vec3| {
            let v = welded_view(m);
            let numbers = face_numbers(v);
            v.uses.iter().any(|(e, users)| {
                let [x, y] = [e.0, e.1].map(|g| &v.m.pos[g as usize]);
                segment_distance(p, p, x, y).d < SNAP_FT && !is_inner(&v.m, &numbers, *e, users)
            })
        };
        seam_points(r).into_iter().filter(|(p, off)| *off > 1e-3 && !solids.iter().any(|m| on_edge(m, p))).map(|x| x.0).collect()
    }

    #[test]
    fn a_wall_through_a_twisted_side_leaves_a_straight_seam() {
        let (bar, wall) = (bar(8.0), wall());
        let r = cut_by(&bar, &wall);
        assert_eq!(teeth(&r, [&bar, &wall]), Vec::<Vec3>::new());
        assert!(r.left_out > 0.0);
        // Along the sides that lean least from the wall, where the line hardly curves: at each section from the middle to an end.
        let run: Vec<(Vec3, f64)> = seam_points(&r).into_iter().filter(|([_, y, z], _)| if *z > 0.0 { (19.0..37.0).contains(y) } else { (3.0..21.0).contains(y) }).collect();
        assert_eq!(run.len(), 10, "{run:?}");
        for (p, off) in run {
            assert!((p[1] / 4.0 - (p[1] / 4.0).round()).abs() < 1e-3 && off < 0.12, "{p:?} is {off} ft off");
        }
    }

    #[test]
    fn a_union_with_a_twisted_deck_has_no_teeth() {
        let [deck, wedge] = deck_and_wedge();
        let r = done(boolean_joined(&deck, &wedge, BooleanMode::Union, &BooleanOptions::default()));
        assert_eq!(teeth(&r, [&deck, &wedge]), Vec::<Vec3>::new());
        assert!(r.left_out > 0.0);
    }

    #[test]
    fn closed_and_the_same_volume_within_2_percent() {
        let [deck, wedge] = deck_and_wedge();
        let cut = |f: BooleanFn| [done(f(&bar(8.0), &wall(), BooleanMode::Difference, &BooleanOptions::default())), done(f(&deck, &wedge, BooleanMode::Union, &BooleanOptions::default()))];
        for f in [boolean_faces as BooleanFn, boolean_joined] {
            // The volumes with every point left in.
            for (r, was) in cut(f).iter().zip([5392.1, 34296.7]) {
                check_closed_solid("test", &r.faces, "the result").unwrap_or_else(|e| panic!("{}", e.message));
                let f = face_faults(&r.faces);
                assert_eq!((f.open, f.t_junctions, f.degenerate, f.lit_behind, f.odd_edges), (0.0, 0.0, 0.0, 0.0, 0.0), "{:?}", f.points);
                let now = signed_volume(&r.faces);
                assert!((now - was).abs() < 0.02 * was, "{now} and not {was}");
            }
        }
    }

    #[test]
    fn paint_and_uvs_at_the_seam_stay() {
        // Painted from one end to the other, so that the color at a place says where it was painted.
        let red = |y: f64| 6000.0 + 1000.0 * y;
        let bar = bar(8.0);
        let pos = bar.shape.pos.view();
        let paint: Vec<Vec<u8>> = pos.iter().map(|p| {
            let mut t = vec![0x10, 1, 0xff, 0xff];
            t.extend((red(p[1]) as u16).to_be_bytes());
            t.extend([0x20, 0, 0x40, 0]);
            t
        }).collect();
        let mut c = Columns::of(&bar);
        c.set_trailers(paint.iter().enumerate().map(|(k, t)| (k as u32, &t[..])));
        let bar = c.finish(Some(&bar));
        let r = cut_by(&bar, &wall());
        assert!(r.left_out > 0.0);
        let pos = bar.shape.pos.view();
        // What the bar carries at a place, by each of its triangles there.
        let carried = |p: &Vec3| -> Vec<Corner> {
            (0..bar.corners_len() as u32 / 3)
                .filter(|t| distance(&closest_on_tri(p, &pos.tri(*t).map(|q| *q)), p) < 1e-3)
                .map(|t| corner_in(&[0, 1, 2].map(|k| corner_of(&bar, t * 3 + k)), p))
                .collect()
        };
        let seam: Vec<Vec3> = r.seams.iter().flat_map(|s| s.pos.iter().copied()).collect();
        let mut seen = 0;
        for f in (0..r.faces.faces()).filter(|f| r.origin[*f as usize] == Which::A) {
            assert_eq!(r.faces.attr(f), bar.attr(0));
            for k in r.faces.corners(f) {
                let c = corner_of(&r.faces, k);
                let painted = f64::from(u16::from_be_bytes([c.extra[4], c.extra[5]]));
                assert!(c.extra[0] == 0x10 && (painted - red(c.pos[1])).abs() < 3.0, "{painted} at {:?}", c.pos);
                if seam.iter().any(|p| distance(p, &c.pos) < 1e-4) {
                    seen += 1;
                    let had = carried(&c.pos);
                    assert!(had.iter().any(|h| (0..2).all(|d| (h.uv[d] - c.uv[d]).abs() < 1e-3)), "{:?} at {:?}", c.uv, c.pos);
                }
            }
        }
        assert!(seen > 20);
    }

    #[test]
    fn uvs_that_nobody_sees_leave_the_seam_straight() {
        // The UVs of each triangle by themselves, as a form has them that was made again a few times.
        let bar = bar(8.0);
        let broken = |m: &Arc<Mesh>| {
            let mut c = Columns::of(m);
            c.uv = m.uv.set((0..m.corners_len() as u32).map(|k| (k, [f64::from(k / 3), f64::from(k % 3)])));
            c.finish(Some(m))
        };
        // In one flat color the seam turns where it does with whole ones. The triangles inside a face still meet along its breaks, so there may be more of them, and a point on
        // a straight run of the seam where a break ends.
        let [plain, with] = [all_plain(&bar), broken(&all_plain(&bar))].map(|m| cut_by(&m, &wall()));
        assert_eq!(teeth(&with, [&all_plain(&bar), &wall()]), Vec::<Vec3>::new());
        let turns = |r: &BooleanResult| seam_points(r).iter().filter(|x| x.1 > 1e-3).map(|x| x.0.map(|k| (k * 1e6).round() as i64)).collect::<BTreeSet<_>>();
        assert!(plain.left_out > 0.0);
        assert_eq!((with.left_out, turns(&with)), (plain.left_out, turns(&plain)));
        // On a picture, where each break is a line to be seen, the seam meets it.
        assert_eq!(cut_by(&broken(&bar), &wall()).left_out, 0.0);
    }

    #[test]
    fn a_side_lit_flat_keeps_the_light_of_its_halves() {
        let r = cut_by(&bar_of(11, 4.0, [8.0, 5.0], 8.0, Some(Shading::Flat)), &wall());
        assert!(r.left_out > 0.0);
        let (pos, nrm) = (r.faces.shape.pos.view(), r.faces.nrm.view());
        let least = jsmath::cos(TURN_MOST_DEG.to_radians()) - 1e-3;
        for t in 0..r.faces.corners_len() as u32 / 3 {
            let n = tri_normal(&pos.tri(t).map(|p| *p));
            assert!(nrm.tri(t).iter().all(|l| dot(l, &n) > least));
        }
    }

    #[test]
    fn mirror_images_on_both_sides() {
        // Two bars, one the mirror image of the other across the ship, and one cutter over both.
        let port = transform_faces(&bar(8.0), &translation(&[20.0, 0.0, 0.0])).unwrap();
        let hull = together(&[&port, &mirror(&port, &Axis::X, None).unwrap()]);
        let r = cut_by(&hull, &block([-60.0, -10.0, 4.0], [60.0, 60.0, 30.0]));
        assert!(r.left_out > 0.0);
        let points: Vec<Vec3> = seam_points(&r).into_iter().filter(|x| x.1 > 1e-3).map(|x| x.0).collect();
        assert!(points.len() > 40);
        for p in &points {
            assert!(points.iter().any(|q| distance(&[-p[0], p[1], p[2]], q) < 1e-3), "{p:?} has no mirror image");
        }
    }

    #[test]
    fn an_untwisted_side_is_cut_as_before() {
        // Nothing is left out, so nothing is touched: as many triangles as before there was anything to leave out.
        let r = done(boolean_faces(&bar(0.0), &wall(), BooleanMode::Difference, &BooleanOptions::default()));
        assert_eq!((r.left_out, r.faces.corners_len() / 3), (0.0, 132));
        assert!((signed_volume(&r.faces) - 5760.0).abs() < 1e-3);
    }

    #[test]
    fn a_stretch_keeps_its_points_where_the_skin_would_run_through_another() {
        let alone = cut_by(&bar(8.0), &wall());
        // A post whose foot is a little over the bent side, in the notch of one tooth.
        let r = cut_by(&together(&[&bar(8.0), &block([3.5, 25.9, 7.42], [3.9, 26.1, 9.5])]), &wall());
        assert_eq!(r.left_out, alone.left_out - 1.0);
        let notch = |r: &BooleanResult| seam_points(r).iter().any(|x| distance(&x.0, &[4.0, 26.89, 6.952]) < 0.01);
        assert!(notch(&r) && !notch(&alone));
    }

    #[test]
    fn a_stretch_keeps_its_points_where_something_lies_on_the_skin_that_would_move() {
        let (bar, wall) = (bar(8.0), wall());
        let cut = |d: &Diagonals| done(boolean_under(&bar, &wall, BooleanMode::Difference, &BooleanOptions::default(), true, d));
        let alone = cut_by(&bar, &wall);
        let under = |spots: Vec<Spot>| Diagonals::StayUnder(Rc::new(move |_| spots.clone()));
        // In the notch of one tooth, 0.03 ft over the skin as it is drawn: that tooth stays, and no other.
        let notch = [4.0, 26.89, 6.952];
        let skin = to_mesh(&bar);
        let [t, n] = skin.tris.iter().map(|t| t.v.map(|g| skin.pos[g as usize])).filter(|t| distance(&closest_on_tri(&notch, t), &notch) < 0.05).map(|t| [notch, unit(&facing(&t))]).next().unwrap();
        let at = add(&t, &scale(&n, 0.03));
        let r = cut(&under(vec![Spot { at: add(&at, &[-0.05, 0.0, 0.0]), drawn: true }]));
        assert_eq!(r.left_out, alone.left_out - 1.0);
        // Nothing stays for what is far from the skin, nor for what was laid on it as the straight seam has it.
        for spots in [vec![], vec![Spot { at: add(&t, &scale(&n, 3.0)), drawn: true }], vec![Spot { at, drawn: false }]] {
            assert_eq!(cut(&under(spots)).left_out, alone.left_out);
        }
        assert_eq!(cut(&Diagonals::Stay).left_out, 0.0);
    }

    /// Several solids in one mesh.
    fn together(parts: &[&Arc<Mesh>]) -> Arc<Mesh> {
        let mut out = MeshBuilder::new(0, 0);
        for p in parts {
            out.copy_faces(p, 0..p.faces());
        }
        out.finish(None)
    }

    type BooleanFn = fn(&Arc<Mesh>, &Arc<Mesh>, BooleanMode, &BooleanOptions) -> Result<BooleanResult, SohError>;

    // ------------------------------------------------------------------ thin faces, and the move that clears them

    /// A hull whose row of corners at x = 8 wanders by `bow` ft from section to section.
    fn row(bow: f64) -> Arc<Mesh> {
        let section = |i: u32| {
            let (n, x) = (f64::from(i), 8.0 + bow * jsmath::sin(f64::from(i) * 1.7));
            let z = 5.0 + 0.2 * n;
            LoftSection { at: n * 5.0, profile: ProfileSpec::Vec2s(vec![[-5.0, -20.0], [z - 1.0, -20.0], [z, x], [z - 2.5, 20.0], [-5.0, 20.0], [-6.0 - 0.3 * n, x]]) }
        };
        lofted(None, (0..9).map(section).collect())
    }

    #[test]
    fn the_advised_move_clears_the_thin_faces() {
        let mut advised = 0;
        for bow in [0.0003, 0.01, 0.03] {
            let hull = row(bow);
            for off in [0.0, 0.002, 0.004, 0.008, 0.01, 0.015, 0.02, 0.04] {
                let cut = |by: Vec3| cut_by(&hull, &block(add(&[8.0 + off, 12.0, -30.0], &by), add(&[40.0, 60.0, 30.0], &by)));
                let r = cut([0.0; 3]);
                let Some(x) = r.thin_along else {
                    assert_eq!(r.thin_kept, 0.0, "bow {bow}, wall {off} ft beside the row: no move is advised");
                    continue;
                };
                advised += 1;
                assert!(r.thin_kept > 0.0 && length(&x.clear) < 0.2 && x.edge.iter().all(|p| (p[0] - 8.0).abs() < 0.05), "{x:?}");
                assert_eq!(cut(x.clear).thin_kept, 0.0, "bow {bow}, wall {off} ft beside the row, moved by {:?}", x.clear);
            }
        }
        assert!(advised > 0);
    }

    #[test]
    fn a_thin_face_names_the_edge_and_the_shorter_way_off_it() {
        // The wall takes 0.02 ft off the plate's end; 0.03 ft further in, it is 0.05 ft from it.
        let (plate, cutter) = (block([0.0; 3], [10.0, 10.0, 4.0]), block([9.98, -1.0, -1.0], [12.0, 11.0, 5.0]));
        let c = crate::build::hull::contacts::contacts(&plate, &cutter, "test").unwrap_or_else(|e| panic!("{}", e.message));
        let numbers = [&plate, &cutter].map(|m| number_by_stored(faces_of(welded_view(m)), m.faces()));
        let thin = [[10.0, 0.0, 4.0], [10.0, 10.0, 4.0], [9.98, 0.0, 4.0]];
        let x = thin_along(&c, &numbers, &[thin]).unwrap();
        assert!(distance(&x.clear, &[-0.03, 0.0, 0.0]) < 1e-9, "{x:?}");
        assert!(x.edge == [[10.0, 0.0, 4.0], [10.0, 10.0, 4.0]] || x.edge == [[10.0, 10.0, 4.0], [10.0, 0.0, 4.0]], "{x:?}");
        assert!(x.said().ends_with("move it 0.03 ft toward -x"), "{}", x.said());
        // A cutter that was moved 0.01 ft that way for the cut has 0.04 ft to go from where it was given.
        assert!(distance(&x.clone().before(&[-0.01, 0.0, 0.0]).unwrap().clear, &[-0.04, 0.0, 0.0]) < 1e-9);
        // One in the middle of the plate comes from no edge: its refusal gives no distance.
        let inside = [[5.0, 5.0, 4.0], [5.0, 6.0, 4.0], [5.001, 5.0, 4.0]];
        assert!(thin_along(&c, &numbers, &[inside]).is_none() && thin_along(&c, &numbers, &[thin, inside]).is_none());
        let refused = |along| TooThin { at: thin, leaves: "a thin face".into(), why: "at a shallow angle".into() }.refusal(along).message;
        assert_eq!(refused(None), "a thin face, at a shallow angle");
        assert_eq!(refused(Some(x.clone())), format!("a thin face, {} to clear it", x.said()));
    }

    #[test]
    fn a_way_is_told_by_its_axis_or_its_shares_of_them() {
        assert_eq!(way_text(&[0.0, 0.06, 0.0]), "+y");
        assert_eq!(way_text(&[0.0, 0.0, -2.0]), "-z");
        assert_eq!(way_text(&[1.0, 0.0, -1.0]), "(0.71, 0.00, -0.71)");
    }
}
