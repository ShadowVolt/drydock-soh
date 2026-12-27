// SPDX-License-Identifier: MIT
//! The fillet's second part (plan, "The fillet (Tasks 21-24)"): the trim lines. Two closed shells are joined (the union,
//! boolean.rs), and along each seam the union leaves, each shell is trimmed back from the seam by the radius's setback,
//! walked across its surface square to the seam (surface_walk.rs walk). Both shells' trim loops are imprinted as edges in
//! one call (imprint_loops) and the band of faces between them, holding the seam, is taken away, leaving an opening that
//! the blend strip (Task 23) bridges. Nothing here is ported from the game. Units are feet.
//!
//! The setback. A circle of the radius touching both shells, square to the seam, touches each where it is
//! radius / tan(theta / 2) from the seam, theta the interior angle of the join (the angle between the two shells on the
//! open side, 180 degrees less the angle between their outward normals): 0.5 ft at a right angle for a 0.5 ft radius.

// `!(a > b)` is as the original has it: true for a NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::build::hull::boolean::{BooleanMode, BooleanOptions, BooleanResultSeam, boolean_faces};
use crate::build::hull::frames::point_text as at;
use crate::build::hull::hints::builds_hint;
use crate::build::hull::kernel::{EdgeUses, HullMesh, MeshTri, SNAP_FT, edge_uses, face_faults, renamed, segment_distance, to_mesh};
use crate::build::hull::refusal::{Caught, Stop};
use crate::build::hull::slice::SurfacePoint;
use crate::build::hull::surface_walk::{Around, ImprintOptions, ImprintOptionsNearlyFlat, Imprinted, NarrowTip, ROUTE_FT, TOO_MUCH, WalkResult, WalkResultStopped, imprint_loops, key_of, walk_on};
use crate::build::hull::thin::{ThinWays, is_thin};
use crate::format::errors::SohError;
use crate::format::units::FEET_PER_METER;
use crate::given::Which;
use crate::js::jsmath::{acos, atan2, cos, sin, tan};
use crate::js::jsnum::{js_max, js_min, js_round, js_sign, parse_js_number, to_fixed, to_js_string};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::args::{FromValue, quoted};
use crate::model::names::check_options;
use crate::planned::Makers;
use crate::vec3::{Vec3, add, cross, distance, dot, length as len, scale, sub, unit_recip as unit};
use crate::wire::Value;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::rc::Rc;
use std::sync::Arc;

/// Where a join has no room for the radius: a strip that narrows there, and ends on the seam where it comes to nothing.
pub(crate) mod narrow;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The paints a fillet's strip can take (FilletOptions.paint).
pub const FILLET_PAINTS: &[&str] = &["a", "b", "split"];

/// The smallest interior angle a fillet can round, in degrees: under it the shells fold almost shut.
pub const SHUT_DEG: f64 = 10.0;

/// The furthest a trim loop is moved to follow imprintLoops' advice for a cut across a narrow face's tip: a quarter of the setback there (TIP_MOVE_SHARE), and never more than 0.15 ft, about 4.6 cm.
pub const TIP_MOVE_FT: f64 = 0.15;

/// How a fillet's radius is given: a fixed radius in feet, or 'max' to find the largest radius that builds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FilletRadius {
    Fixed(f64),
    Max,
}

impl FilletRadius {
    /// The numeric radius in feet, or None for Max.
    pub fn fixed(self) -> Option<f64> {
        match self {
            FilletRadius::Fixed(r) => Some(r),
            FilletRadius::Max => None,
        }
    }
}

/// A fillet's radius (feet, or 'max') and, for the blend strip (Task 23), how many steps each cross-section takes and whose paint it takes: 'a' (the default) the first shell's, 'b' the second's, 'split' the first's on the half of each section ...
#[derive(Clone)]
pub struct FilletOptions {
    pub radius: FilletRadius,
    pub segments: Option<f64>,
    pub paint: Option<FilletOptionsPaint>,
}

named! {
    /// A fillet's radius (feet) and, for the blend strip (Task 23), how many steps each cross-section takes and whose paint it takes: 'a' (the default) the first shell's, 'b' the second's, 'split' the first's on the half of each section ...
    pub enum FilletOptionsPaint {
        A = "a",
        B = "b",
        Split = "split",
    }
}

named! {
    /// How a trim's stations were placed (see filletTrim): with fans at the corners the ball turns about, or all square to the seam.
    pub enum Placement {
        Corners = "corners",
        Square = "square",
    }
}

/// One station of a join: its trim point's id on each shell (in Trimmed.mesh), the direction at each that leaves its shell towards the seam (unit, in the surface there: an arc from A leaving along dirA arrives at B against dirB, as ...
#[derive(Clone)]
pub struct Station {
    pub a: u32,
    pub b: u32,
    pub dir_a: Vec3,
    pub dir_b: Vec3,
    pub turn: f64,
    /// At a corner of a rim given by width, whose section stands on the plane that halves the turn there.
    pub(crate) mitred: Option<Mitred>,
}

/// What a section on the plane that halves a turn of the rim is made of.
#[derive(Clone, Copy)]
pub(crate) struct Mitred {
    /// The angle between the sides square to the rim. The section is the round one of that angle as the plane cuts it.
    pub theta: f64,
    /// How far each trim point is from the rim over the surface.
    pub back: [f64; 2],
}

/// A join: its stations in order along the seam, and each shell's whole trim loop (the stations' points among the rest, in the same order; a point several stations share is in its loop once).
#[derive(Clone)]
pub struct Join {
    pub stations: Vec<Station>,
    pub loop_a: Vec<u32>,
    pub loop_b: Vec<u32>,
    /// The corners of its seam the ball turns about (see filletTrim), found whichever way the stations were placed.
    pub corners: Vec<JoinCorner>,
    /// Whether its stations are of different radii (narrow.rs).
    pub tapered: bool,
    /// For a strip that ends on the seam: the points it starts and ends at. Each of its trim lines runs from the one to the
    /// other, both in it.
    pub ends: Option<[u32; 2]>,
}

impl Join {
    /// The steps of one of its trim lines, from point to point: round to the first again, but not where the strip ends.
    pub fn steps<'l>(&self, line: &'l [u32]) -> impl Iterator<Item = (u32, u32)> + 'l {
        let n = if self.ends.is_some() { line.len().saturating_sub(1) } else { line.len() };
        (0..n).map(move |i| (line[i], line[(i + 1) % line.len()]))
    }
}

/// A corner of a seam the ball turns about: where it is (the seam's corner), and the path of the ball's center round it, from halfway along the seam edge before it to halfway along the one after, as points close enough to read as a ...
#[derive(Clone)]
pub struct JoinCorner {
    pub at: Vec3,
    pub centers: Vec<Vec3>,
    /// Which corner of its seam it is (the seam's corners counted from its first), for naming it to filletTrim's `squared`.
    pub index: u32,
    /// Whether its stations fan round it; false where they stand square to the seam and the trim line cuts across.
    pub fanned: bool,
}

/// Which corners a 'corners' trim leaves square: those named (cornerKey).
#[derive(Clone)]
pub struct SquaredCorners {
    pub keys: JsSet<String>,
    pub crowded: bool,
}

/// Two shells trimmed for a fillet: the union's mesh with every join's band taken away (open along each trim loop), the shell each triangle came from ('a' or 'b', indexed like mesh.tris), the joins, one per seam, and how the ...
#[derive(Clone)]
pub struct Trimmed {
    pub mesh: HullMesh,
    pub origin: Vec<Which>,
    pub joins: Vec<Join>,
    pub placement: Placement,
    /// For a rim of one solid (Joined::of_rim): that solid, whose faces the trim doesn't reach stay as they are.
    pub of: Option<Arc<Mesh>>,
    /// The open edges and T-junctions the solid had before.
    pub had: [f64; 2],
}

/// A seam corner's name for the trim's `squared`: its join and its place in that join's seam.
pub fn corner_key(join: u32, index: u32) -> String {
    format!("{join}:{index}")
}

/// The fewest stations a seam gets..
const MIN_STATIONS: usize = 8;
/// The most the ball's contact turns between two stations of a corner's fan, in degrees. The trim line across such a step is
/// a chord of the contact's curve, and stands off it by about (1 - cos 6°) of its radius, 0.55 %.
///.
const FAN_DEG: f64 = 12.0;
/// The least two neighboring trim points of one line may be apart: twice the sliver line, 0.02 ft, about 6 mm. imprint_loops
/// refuses points under SNAP_FT apart. Nearer than this, neighboring stations share the point.
///.
const NEAR_FT: f64 = 2.0 * SNAP_FT;
/// How many times a seam's stations are halved to keep both trim lines' steps within radius / 2.
///.
const SPACING_ROUNDS: usize = 5;
/// The largest interior angle a fillet can round, in degrees: past it the shells meet almost flat.
///.
const FLAT_DEG: f64 = 170.0;
/// TIP_MOVE_FT's share of the setback: a quarter..
pub const TIP_MOVE_SHARE: f64 = 0.25;
/// The least setback a trim line can have: one and a quarter times ROUTE_FT, 0.05 ft, about 15 mm. imprint_loops takes a loop
/// through any corner within ROUTE_FT (about 12 mm) of it, and the seam's corners are that near a trim line set back less.
/// The quarter again is for the seam's own corners: between two stations either side of one, the trim line runs straight and
/// passes nearer the corner than the setback (at a 16-sided cylinder's corners, by a tenth). Where the seam turns more
/// sharply still, a trim line can still reach the seam, and that refusal names a larger radius when one builds.
///.
const MIN_SETBACK_FT: f64 = 1.25 * ROUTE_FT;
/// MIN_SETBACK_FT (15.24 mm) in whole millimeters, rounded up: what a person is told, and what the least radius offered is
/// worked out from, so following the advice clears MIN_SETBACK_FT.
///.
const MIN_SETBACK_MM: f64 = 16.0;
/// The largest radius tried, as a multiple of the one asked for, before a refusal says a larger radius builds.
///.
const LARGER_MOST: f64 = 4.0;
/// How many times the imprint is tried again after taking loops through narrow tips' corners.
///.
const TIP_ROUNDS: usize = 4;

/// How nearly one plane a shell's two faces at a corner of the seam must be for the ball to roll on them as on one face: 1
/// degree..
fn cos_one_face() -> f64 {
    cos(PI / 180.0)
}

/// The most work, in corners cut into triangles (ThinWays::work), for a fillet of one radius all round with the others its refusal tries, and as much for the search of the
/// largest: about 2 s on a PC of 2020. Counted and not timed, so that the same join gives the same answer everywhere.
const TRY_WORK: f64 = 400_000.0;
/// The same for one that narrows, which is trimmed again for each place it is refused at: about 8 s.
pub(crate) const NARROW_WORK: f64 = 1_500_000.0;
/// The most stations a join gets by a radius that is looked for.
const MOST_STATIONS: f64 = 4000.0;

/// The least bend between a shell's two faces at a corner of the seam that counts as an edge the ball turns about: half a
/// degree..
fn sin_edge() -> f64 {
    sin(PI / 360.0)
}

/// A radius or another short length for a person, to a thousandth of a foot.
pub(crate) fn ft_text(ft: f64) -> String {
    format!("{} ft", to_js_string(parse_js_number(&to_fixed(ft, 3))))
}

/// `tries` as a person reads them.
fn fts(tries: &[f64], between: &str) -> String {
    tries.iter().map(|r| ft_text(*r)).collect::<Vec<_>>().join(between)
}

/// These multiples of a radius, each rounded up to a thousandth of a foot.
fn multiples(radius: f64, by: &[f64]) -> Vec<f64> {
    by.iter().map(|x| (radius * x * 1000.0).ceil() / 1000.0).collect()
}

fn deg(r: f64) -> f64 {
    (r * 180.0) / PI
}

/// The angle whose cosine is x, held to -1 to 1.
fn angle_of(x: f64) -> f64 {
    acos(js_max(-1.0, js_min(1.0, x)))
}

/// A side of a join: 0 the first shell, 1 the second.
pub(crate) type Side = usize;
const SIDES: [Side; 2] = [0, 1];

/// What a strip is given by: the radius of the ball that rolls along the seam, or how far each side is cut back from the seam,
/// as a bevel's width is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Reach {
    Radius(f64),
    Width(f64),
}

impl Reach {
    /// The setback, and the radius of the ball, where the sides meet at the angle `theta`.
    fn at(self, theta: f64) -> (f64, f64) {
        match self {
            Reach::Radius(r) => (r / tan(theta / 2.0), r),
            Reach::Width(w) => (w, w * tan(theta / 2.0)),
        }
    }
}

fn which(x: Side) -> Which {
    if x == 0 { Which::A } else { Which::B }
}

/// Whether another radius builds; None while one is being tried.
pub(crate) type Builds<'a> = Option<&'a dyn Fn(f64) -> bool>;

/// The first of `tries` that builds.
fn first_built(tries: &[f64], builds: Builds<'_>) -> Option<f64> {
    builds.and_then(|b| builds_hint(tries, &mut |r| b(*r), &mut tries.len()))
}

/// A triangle's outward facing, unit (triangles are stored clockwise seen from outside), or None for no area.
fn facing(m: &HullMesh, i: u32) -> Option<Vec3> {
    let [a, b, c] = m.tris[i as usize].v.map(|k| m.pos[k as usize]);
    let n = cross(&sub(&c, &a), &sub(&b, &a));
    let l = len(&n);
    (l > 0.0).then(|| scale(&n, 1.0 / l))
}

fn check_radius(opts: &FilletOptions, what: &str) -> Result<FilletRadius, SohError> {
    let radius = match opts.radius {
        FilletRadius::Max => FilletRadius::Max,
        FilletRadius::Fixed(r) if r.is_finite() && r > 0.0 => FilletRadius::Fixed(r),
        FilletRadius::Fixed(r) => {
            return Err(SohError::new(format!("{what}: the radius must be a number of feet over 0 or 'max', got {}", quoted(Some(&Value::Num(r))))));
        }
    };
    if let Some(s) = opts.segments.filter(|s| !(s.fract() == 0.0 && *s >= 1.0)) {
        return Err(SohError::new(format!("{what}: segments must be a whole number, 1 or more, got {}", quoted(Some(&Value::Num(s))))));
    }
    Ok(radius)
}

/// A point on the loop a fillet imprints: a station's trim point (several stations may share one, known by its number in
/// `Trim.points`) or a corner it is taken through; and the setback there.
#[derive(Clone)]
struct LoopPoint {
    s: SurfacePoint,
    p: Vec3,
    setback: f64,
}

/// Trims shells `a` and `b` for a fillet of `opts.radius` (see the file comment).
///
/// Stations. A seam is taken in stretches between the corners the ball turns about. Such a corner is a corner of the
/// seam where one shell is a single face, the seam turns away from it, and the other shell has an edge (a square post's
/// upright edge where it stands on a floor; each edge between two sides of a many-sided cylinder). Along a stretch the
/// stations are at most radius / 2 apart, evenly by length, and at each the interior angle theta is taken from the two
/// faces on the seam there, and from it the setback radius / tan(theta / 2); on each shell the walk goes that far, square
/// to the seam and away from it, on that shell's faces only. Round a corner the ball rests on the one shell's face and
/// turns about the other's edge, and the stations fan out from that edge (`fan` in trim_union): their trim points on the
/// face follow the ball's contact there (a quarter circle of the radius round a square post's corner, where stations
/// square to the seam would leave the trim line to cut straight across), and they share one trim point on the edge.
/// Each fan station's section lies in the plane of its two trim points and the ball's center there, and leaves each
/// trim point square to the line to that center, so the sections of a fan turn evenly with the ball whatever face of
/// the shell each trim point was walked onto and whatever normals the shell stores (`fan`).
/// Between a fan and the stretch beside it, where that edge leans along the seam, the ball still rests on the two faces
/// a little past the corner, and stations stand there too (`past`). Where one trim line runs longer than the seam,
/// stations are added until neither steps more than radius / 2, and neighbors whose trim points come within NEAR_FT on
/// one shell share the point. A seam with no such corner has its stations each half a step from the next, at least
/// MIN_STATIONS.
///
/// Both trim loops of every join are imprinted in one call; thin triangles in the band are not refused, as the band is
/// taken away (imprint_loops' `removed`). imprint_loops cuts each flat region whole, so the triangles the union left a
/// flat face in don't matter. Where the imprint is refused for a cut across a narrow face's tip, the loop is taken
/// through that tip's corner (follow_tips, with its bound) and the imprint tried again, up to TIP_ROUNDS times. The band
/// is flooded from the seam's corners up to the loops.
///
/// `placement`: 'corners' places stations as above; 'square' places every station square to the seam, radius / 2 apart
/// along it and no more (as this trim did before it knew corners), so a trim line cuts straight across at such a corner. Left out, 'corners' is
/// tried, and 'square' where that is refused: the fans put trim points on the shells' own edges and close together,
/// which the imprint can't always take, and a fillet with a cut corner is better than none. The refusal is then the
/// 'square' one. Trimmed.placement says which was built. (fillet_faces can still fall back to 'square' when the strip on
/// a 'corners' trim is refused; what it returns says which placement its strip was built on.) Either way each join lists
/// the corners the ball turns about (Join.corners).
///
/// `squared` (with 'corners' only) leaves some corners square and fans the rest: see SquaredCorners. A corner whose own
/// fan can't be walked is left square too. Join.corners says which corners were fanned.
///
/// Refuses (`what` first): a radius that isn't a number over 0; anything boolean_faces refuses; parts that don't meet; an
/// interior angle over FLAT_DEG or under SHUT_DEG at a station; a setback under MIN_SETBACK_FT at a station, naming the
/// least radius that clears it; a walk that stops before the setback (at an edge, running onto the other shell, or at a
/// triangle too nearly a line to walk across); a trim line on the seam; and what imprint_loops refuses. With `try_radii`
/// false no other radius is tried and no refusal names one: for a caller that is itself trying radii (fillet_faces), so
/// tries don't nest. What builds and what it makes are the same either way.
pub fn fillet_trim(a: &Arc<Mesh>, b: &Arc<Mesh>, opts: &FilletOptions, what: &str, placement: Option<Placement>, try_radii: Option<bool>) -> Result<Trimmed, Stop> {
    fillet_trim_by(a, b, opts, what, placement, try_radii, &ThinWays::default(), None)
}

/// fillet_trim, with thin triangles as `thin` has it, and an optional full-build verifier `verify` (testing both trim and blend) so any fallback radius suggested on refusal is guaranteed to build when retried.
pub(crate) fn fillet_trim_by(a: &Arc<Mesh>, b: &Arc<Mesh>, opts: &FilletOptions, what: &str, placement: Option<Placement>, try_radii: Option<bool>, thin: &ThinWays, verify: Builds<'_>) -> Result<Trimmed, Stop> {
    let u = Joined::union(a, b, opts, what)?;
    // The trim at radius r by the placement asked for, or with fans where they build and square stations where they don't.
    let trim = |r: f64, builds: Builds<'_>| -> Result<Trimmed, Stop> {
        match placement {
            Some(p) => trim_union(&u, r, what, builds, p, &SquaredCorners::none(), thin),
            None => trim_union(&u, r, what, None, Placement::Corners, &SquaredCorners::none(), thin).or_else(|_| trim_union(&u, r, what, builds, Placement::Square, &SquaredCorners::none(), thin)),
        }
    };
    let default_builds = |r: f64| trim(r, None).is_ok();
    let check: &dyn Fn(f64) -> bool = verify.unwrap_or(&default_builds);
    let radius = match opts.radius {
        FilletRadius::Fixed(r) => r,
        FilletRadius::Max => search_max_radius(&u, what, |r| check(r))?,
    };
    // A refusal may name another radius only when that radius has been built: `check` tries one on the same union (using
    // the caller's full trim+blend verifier when provided), and each refusal's list of radii goes through builds_hint.
    trim(radius, if try_radii.unwrap_or(true) { Some(check) } else { None })
}

/// fillet_trim by one placement, trying no other radius: its refusals name none. For a caller that is itself trying radii
/// (fillet_faces' note), so tries don't nest.
pub fn fillet_trim_only(a: &Arc<Mesh>, b: &Arc<Mesh>, opts: &FilletOptions, what: &str, placement: Placement) -> Result<Trimmed, Stop> {
    let u = Joined::union(a, b, opts, what)?;
    let thin = ThinWays::default();
    let radius = match opts.radius {
        FilletRadius::Fixed(r) => r,
        FilletRadius::Max => search_max_radius(&u, what, |r| trim_union(&u, r, what, None, placement, &SquaredCorners::none(), &thin).is_ok())?,
    };
    trim_union(&u, radius, what, None, placement, &SquaredCorners::none(), &thin)
}

/// A trim of one union, its corners fanned but for those left square.
pub type Trims = Box<dyn FnMut(&SquaredCorners) -> Result<Trimmed, Stop>>;

/// The two shells joined once, and a function that trims that union with fans at its corners but for those `squared` leaves
/// square (trying no other radius; a refusal is a Caught::Fan): for fillet_faces, which tries the trim several times with
/// more corners left square, on one union.
pub fn fillet_trims(a: &Arc<Mesh>, b: &Arc<Mesh>, opts: &FilletOptions, what: &str, thin: &ThinWays) -> Result<Trims, Stop> {
    let u = Joined::union(a, b, opts, what)?;
    let radius = match opts.radius {
        FilletRadius::Fixed(r) => r,
        FilletRadius::Max => search_max_radius(&u, what, |r| trim_union(&u, r, what, None, Placement::Corners, &SquaredCorners::none(), thin).is_ok())?,
    };
    let (what, thin) = (what.to_owned(), thin.clone());
    Ok(Box::new(move |squared| trim_union(&u, radius, &what, None, Placement::Corners, squared, &thin)))
}

impl SquaredCorners {
    /// Every corner keeps its fan.
    pub fn none() -> Self {
        SquaredCorners { keys: JsSet::new(), crowded: false }
    }
}

/// A shell's own faces as a mesh of their own, sharing the union's corners: a walk on one can't leave its shell (the seam is
/// an open edge of it). With each one's index in the union and back.
struct Shell {
    mesh: HullMesh,
    around: Around,
    index: Vec<u32>,
    local: HashMap<u32, u32>,
}

impl Shell {
    fn of(m: &HullMesh, side_of: &[Side], x: Side) -> Shell {
        let index: Vec<u32> = (0..m.tris.len() as u32).filter(|i| side_of[*i as usize] == x).collect();
        let mesh = HullMesh { pos: m.pos.clone(), tris: index.iter().map(|i| m.tris[*i as usize].clone()).collect() };
        let around = Around::of(&mesh);
        let local = index.iter().enumerate().map(|(k, i)| (*i, k as u32)).collect();
        Shell { mesh, around, index, local }
    }
}

/// The union of the two shells and its mesh, or a solid with a rim to round, and what a trim of it at any radius reads.
pub(crate) struct Joined {
    seams: Vec<BooleanResultSeam>,
    /// Whether the seam ends: its last corner isn't joined to its first.
    open: bool,
    /// Whether a strip's size is its width on each side, and not the ball's radius (Reach).
    by_width: bool,
    of: Option<Arc<Mesh>>,
    had: [f64; 2],
    m: HullMesh,
    side_of: Vec<Side>,
    own: [Shell; 2],
    uses: EdgeUses,
    seam_ids: HashSet<u32>,
    tris_at: HashMap<u32, Vec<u32>>,
    /// What is left of the work a fillet of it may do (TRY_WORK, NARROW_WORK).
    work: Rc<Cell<f64>>,
}

impl Joined {
    /// Or the refusal for invalid options or parts that don't meet.
    pub(crate) fn union(a: &Arc<Mesh>, b: &Arc<Mesh>, opts: &FilletOptions, what: &str) -> Result<Joined, SohError> {
        let _ = check_radius(opts, what)?;
        let u = boolean_faces(a, b, BooleanMode::Union, &BooleanOptions { what: Some(what.to_owned()), ..BooleanOptions::default() })?;
        if u.seams.is_empty() {
            return Err(SohError::new(format!("{what}: the parts don't meet; move them so they overlap")));
        }
        let m = to_mesh(&u.faces);
        let side_of: Vec<Side> = m.tris.iter().map(|t| if u.origin[t.face as usize] == Which::A { 0 } else { 1 }).collect();
        Ok(Joined::on(m, side_of, u.seams))
    }

    /// A rim of one solid, `rim` its corners in order (in the mesh `m` of `faces`) and `side_of` the side of it each triangle
    /// is on. An `open` one ends at its last corner. A strip's size is its width on each side.
    pub(crate) fn of_rim(faces: &Arc<Mesh>, m: HullMesh, side_of: Vec<Side>, rim: Vec<u32>, open: bool) -> Joined {
        let had = face_faults(faces);
        let pos = rim.iter().map(|v| m.pos[*v as usize]).collect();
        Joined { open, by_width: true, of: Some(faces.clone()), had: [had.open, had.t_junctions], ..Joined::on(m, side_of, vec![BooleanResultSeam { ids: rim, pos }]) }
    }

    fn on(m: HullMesh, side_of: Vec<Side>, seams: Vec<BooleanResultSeam>) -> Joined {
        let own = SIDES.map(|x| Shell::of(&m, &side_of, x));
        let uses = edge_uses(&m);
        let seam_ids = seams.iter().flat_map(|s| s.ids.iter().copied()).collect();
        let mut tris_at: HashMap<u32, Vec<u32>> = HashMap::new();
        for (i, t) in m.tris.iter().enumerate() {
            for k in 0..3 {
                if !t.v[..k].contains(&t.v[k]) {
                    tris_at.entry(t.v[k]).or_default().push(i as u32);
                }
            }
        }
        Joined { seams, open: false, by_width: false, of: None, had: [0.0; 2], m, side_of, own, uses, seam_ids, tris_at, work: Rc::new(Cell::new(TRY_WORK)) }
    }

    /// Whether the work is used up: nothing more is tried then.
    pub(crate) fn spent(&self) -> bool {
        !(self.work.get() > 0.0)
    }

    /// Work for another way of going about it; without a number, that of one radius.
    pub(crate) fn give_work(&self, work: Option<f64>) {
        self.work.set(work.unwrap_or(TRY_WORK));
    }

    /// Whether it is a rim of one solid (of_rim).
    pub(crate) fn is_rim(&self) -> bool {
        self.of.is_some()
    }

    /// What is left of it.
    pub(crate) fn left(&self) -> f64 {
        self.work.get()
    }

    fn spend(&self, n: usize) {
        self.work.set(self.work.get() - n as f64);
    }

    /// A triangle's outward facing. A thin one's says nothing of the surface it is of, so on a rim of one solid, which has those a
    /// cut or a union before left, it is the one its corners are lit by.
    fn facing(&self, i: u32) -> Option<Vec3> {
        let t = &self.m.tris[i as usize];
        if self.by_width && is_thin(&t.v.map(|v| self.m.pos[v as usize])) {
            let lit = t.c.iter().fold([0.0; 3], |s, c| add(&s, &c.normal));
            if len(&lit) > 0.0 {
                return Some(unit(&lit));
            }
        }
        facing(&self.m, i)
    }

    /// The triangle of shell x on the edge between two corners.
    fn on_edge(&self, a: u32, b: u32, x: Side) -> Option<u32> {
        self.uses.get(&key_of(a, b))?.iter().copied().find(|i| self.side_of[*i as usize] == x)
    }

    fn round(&self, v: u32) -> &[u32] {
        self.tris_at.get(&v).map_or(&[], |l| l)
    }

    /// The surface point at corner v of triangle i.
    fn at_corner(&self, i: u32, v: u32) -> SurfacePoint {
        SurfacePoint { tri: i, w: self.m.tris[i as usize].v.map(|x| if x == v { 1.0 } else { 0.0 }) }
    }
}

/// The trim of a union by one placement, exposed for `fillet.rs` so it can reuse one `Joined` union across placements, fallback verifications, and `FilletRadius::Max` searches.
pub(crate) fn trim_union_by(u: &Joined, radius: f64, what: &str, builds: Builds<'_>, placement: Placement, squared: &SquaredCorners, thin: &ThinWays) -> Result<Trimmed, Stop> {
    trim_union(u, radius, what, builds, placement, squared, thin)
}

/// The largest radius in feet that passes `can_build` on `u`, to 2 %: from what the smaller shell could hold at the most down, each try three quarters of the last, then between
/// the first that builds and the one before it. Bounded below by the least setback of the seams' widest angle.
pub(crate) fn search_max_radius(u: &Joined, what: &str, can_build: impl Fn(f64) -> bool) -> Result<f64, Stop> {
    let mut widest_theta = 0.0_f64;
    for sm in &u.seams {
        let n = sm.ids.len();
        for j in 0..n {
            let (e0, e1) = (sm.ids[j], sm.ids[(j + 1) % n]);
            let [na, nb] = SIDES.map(|x| u.on_edge(e0, e1, x).and_then(|f| facing(&u.m, f)));
            if let (Some(na), Some(nb)) = (na, nb) {
                let theta = PI - angle_of(dot(&na, &nb));
                let p = scale(&add(&u.m.pos[e0 as usize], &u.m.pos[e1 as usize]), 0.5);
                let said = to_js_string(js_round(deg(theta)));
                if deg(theta) > FLAT_DEG {
                    return Err(SohError::new(format!("{what}: the shells meet almost flat at {}: the angle between them there is {said}°, and a fillet needs {FLAT_DEG}° or less", at(&p))).into());
                }
                if deg(theta) < SHUT_DEG {
                    return Err(SohError::new(format!("{what}: the shells fold almost shut at {}: the angle between them there is {said}°, and a fillet needs {SHUT_DEG}° or more", at(&p))).into());
                }
                widest_theta = js_max(widest_theta, theta);
            }
        }
    }
    if !(widest_theta > 0.0) {
        widest_theta = PI / 2.0;
    }
    let tan_half = tan(js_min(widest_theta, (FLAT_DEG * PI) / 180.0) / 2.0);
    let r_min = (((MIN_SETBACK_FT * tan_half + 1e-6) * 1000.0).ceil() / 1000.0).max(0.001);

    let shell_diag = |x: Side| -> f64 {
        let sh = &u.own[x].mesh;
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for t in &sh.tris {
            for v in t.v {
                let p = &sh.pos[v as usize];
                for k in 0..3 {
                    lo[k] = js_min(lo[k], p[k]);
                    hi[k] = js_max(hi[k], p[k]);
                }
            }
        }
        if lo[0].is_finite() { distance(&lo, &hi) } else { 0.0 }
    };
    let min_diag = js_min(shell_diag(0), shell_diag(1));
    let r_cap = js_max(r_min * 4.0, js_min(min_diag * js_max(1.0, tan_half), min_diag * 4.0));

    // From the largest down. A small radius has the most stations and takes the longest, so none is tried that a larger one makes needless, and none so small
    // that the join would get more of them than MOST_STATIONS.
    let round3 = |r: f64| (r * 1000.0).floor() / 1000.0;
    let long = u.seams.iter().map(|s| (0..s.pos.len()).fold(0.0, |l, i| l + distance(&s.pos[i], &s.pos[(i + 1) % s.pos.len()]))).fold(0.0, js_max);
    let least = js_max(r_min, 2.0 * long / MOST_STATIONS);
    let mut tried: Option<f64> = None;
    let mut probe = round3(r_cap);
    let mut lo = loop {
        if u.spent() {
            break None;
        }
        if can_build(probe) {
            break Some(probe);
        }
        tried = Some(probe);
        if probe <= least {
            break None;
        }
        probe = js_max(round3(probe * 0.75), least);
    }
    .ok_or_else(|| SohError::new(format!("{what}: no fillet radius builds for this join (tried from {} to {}); move the parts so the join has more room", ft_text(tried.unwrap_or(probe)), ft_text(r_cap))))?;
    let mut hi = tried.unwrap_or(lo);
    while hi - lo > js_max(lo * 0.02, 0.002) && !u.spent() {
        let mid = round3((lo + hi) * 0.5);
        if mid <= lo || mid >= hi {
            break;
        }
        if can_build(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(lo)
}

/// The trim of a union by one placement. `builds` says whether another radius builds, or is None while one is being tried.
fn trim_union(u: &Joined, radius: f64, what: &str, builds: Builds<'_>, placement: Placement, squared: &SquaredCorners, thin: &ThinWays) -> Result<Trimmed, Stop> {
    let t = Trim { u, m: &u.m, radius, what, builds, placement, squared, thin, points: RefCell::new(vec![]) };
    let mut fanned: Vec<(String, Vec3)> = vec![];
    t.trim(&mut fanned).map_err(|e| if placement == Placement::Corners { Caught::Fan { said: e.into(), fanned }.into() } else { e })
}

/// One trim at work.
struct Trim<'a> {
    u: &'a Joined,
    m: &'a HullMesh,
    radius: f64,
    what: &'a str,
    builds: Builds<'a>,
    placement: Placement,
    squared: &'a SquaredCorners,
    thin: &'a ThinWays,
    /// Every trim point walked.
    points: RefCell<Vec<LoopPoint>>,
}

/// A trim point on each shell, the direction there, and the normal each direction was laid square to: the shell's at that
/// trim point, or on the edge a fan turns about, the ball's.
#[derive(Clone, Copy)]
struct Walked {
    trim: [usize; 2],
    dir: [Vec3; 2],
    nrm: [Vec3; 2],
    /// The stretch of the seam it is on (from one corner the ball turns about to the next), or None for a station of a
    /// corner's fan.
    run: Option<usize>,
    /// On a stretch: how far along the seam it is (see `between`). In a fan: which of the seam's corners.
    x: f64,
    /// Station.mitred.
    mitred: Option<Mitred>,
}

/// A walk's end: the surface point in the union, where it is and its direction there.
struct Ended {
    s: SurfacePoint,
    p: Vec3,
    dir: Vec3,
}

/// A join with its stations placed: a whole seam's, or a strip's that ends on the seam.
struct Placed {
    stations: Vec<Walked>,
    corners: Vec<JoinCorner>,
    /// The corners of the seam it rounds.
    inside: Vec<u32>,
    tapered: bool,
    /// The points on the seam a strip starts and ends at.
    ends: Option<[usize; 2]>,
}

/// A strip's two ends in the imprint, and whether no corner of the seam lies between them.
struct BandEnds {
    ids: [u32; 2],
    bare: bool,
}

/// bandOf's refusals.
enum NoBand {
    /// A trim line reaches a corner of the seam (trim words the advice).
    OnSeam(String),
    Refused(SohError),
}

/// Seam edge k, from corner k to the next: its ends, its direction, the triangle of each shell on it, their facings, the
/// angle between the shells there and the setback.
#[derive(Clone, Copy)]
struct SeamEdge {
    e0: u32,
    e1: u32,
    t: Vec3,
    tri: [u32; 2],
    n: [Vec3; 2],
    /// Square to the edge in each shell's face, into the face.
    d: [Vec3; 2],
    theta: f64,
    setback: f64,
    /// The ball's radius.
    radius: f64,
}

/// A corner of the seam the ball turns about: shell x is one face there, the seam turns away from it, and shell y has an edge
/// there (along `c`, rising off x's face) between its faces before the corner and after it (outward normals m_in and m_out,
/// `omega` apart).
#[derive(Clone, Copy)]
struct SeamCorner {
    v: usize,
    x: Side,
    y: Side,
    n: Vec3,
    m_in: Vec3,
    m_out: Vec3,
    c: Vec3,
    omega: f64,
}

#[derive(Clone)]
struct Fan {
    stations: Vec<Walked>,
    /// How far past the corner, along the edge before it, the ball first touches y's edge.
    enter: f64,
    /// How far before the corner, along the edge after it, it last does.
    leave: f64,
}

/// A stretch between the corners the ball turns about. A place on one is a length along the seam from the seam's first
/// corner; a stretch runs from where the ball leaves the fan at its start to where it enters the fan at its end, which can be
/// before or past those corners themselves (`past`).
struct Run {
    from: f64,
    to: f64,
    lo: f64,
    hi: f64,
    first: usize,
    last: usize,
}

impl Trim<'_> {
    fn refuse<T>(&self, text: String) -> Result<T, Stop> {
        Err(SohError::new(format!("{}: {text}", self.what)).into())
    }

    fn pos(&self, v: u32) -> &Vec3 {
        &self.m.pos[v as usize]
    }

    fn point_of(&self, s: &SurfacePoint) -> Vec3 {
        let mut q = [0.0; 3];
        let t = &self.m.tris[s.tri as usize].v;
        for j in 0..3 {
            for x in 0..3 {
                q[x] += s.w[j] * self.pos(t[j])[x];
            }
        }
        q
    }

    fn point(&self, i: usize) -> Vec3 {
        self.points.borrow()[i].p
    }

    fn add_point(&self, s: SurfacePoint, p: Vec3, setback: f64) -> usize {
        let mut l = self.points.borrow_mut();
        l.push(LoopPoint { s, p, setback });
        l.len() - 1
    }

    /// Neighbors whose trim points nearly meet on one shell share the point there; nearly meeting on both, the later station
    /// is left out (true). A station moved onto its neighbor's point takes its direction there again: the one it had was laid
    /// at its own point, up to NEAR_FT off (a tenth of a 0.2 ft radius), and no longer lies in one plane with the chord from the
    /// shared point. The new one lies in the plane of that chord and the station's direction at its other end, square to the
    /// normal its neighbor's direction was laid square to at the shared point.
    fn meet(&self, x: &Walked, y: &mut Walked) -> bool {
        let near = SIDES.map(|s| x.trim[s] == y.trim[s] || distance(&self.point(x.trim[s]), &self.point(y.trim[s])) < NEAR_FT);
        if near[0] && near[1] {
            return true;
        }
        for s in SIDES {
            if !near[s] || y.trim[s] == x.trim[s] {
                continue;
            }
            y.trim[s] = x.trim[s];
            let chord = sub(&self.point(y.trim[1 - s]), &self.point(y.trim[s]));
            let along = cross(&cross(&chord, &y.dir[1 - s]), &x.nrm[s]);
            if !(len(&along) > 0.0) {
                continue;
            }
            y.dir[s] = scale(&along, if dot(&along, &chord) < 0.0 { -1.0 } else { 1.0 } / len(&along));
            y.nrm[s] = x.nrm[s];
        }
        false
    }

    /// A walk on shell x from a point of it (a triangle of m and weights), `dist` along `d`: where it ends, or the refusal for
    /// a walk that stops.
    fn walk_on(&self, x: Side, from: &SurfacePoint, d: &Vec3, dist: f64) -> Result<Ended, Stop> {
        let sh = &self.u.own[x];
        let (stopped, place) = match walk_on(&sh.mesh, &sh.around, &SurfacePoint { tri: sh.local[&from.tri], w: from.w }, d, dist)? {
            WalkResult::WalkEnd { at, dir, .. } => {
                let s = SurfacePoint { tri: sh.index[at.tri as usize], w: at.w };
                return Ok(Ended { p: self.point_of(&s), s, dir });
            }
            WalkResult::WalkStop { stopped, where_ } => (stopped, where_),
        };
        if stopped == WalkResultStopped::Degenerate {
            return self.refuse(format!(
                "the fillet can't measure its way across the surface at {}: a triangle there has its three corners almost in one line; move the parts so the join stays off that face, or mend the face",
                at(&place)
            ));
        }
        // A smaller radius is offered only when it has been built: stations move with the radius, so a smaller one can stop at
        // the same edge, or elsewhere. The first of 0.8, 0.6 and 0.4 times this one that builds.
        let over = format!("the fillet would run over the edge at {}", at(&place));
        let tries = multiples(self.radius, &[0.8, 0.6, 0.4]);
        if let Some(found) = first_built(&tries, self.builds) {
            return self.refuse(format!("{over}; a radius of {} builds", ft_text(found)));
        }
        let list = format!("{} and {}", fts(&tries[..2], ", "), ft_text(tries[2]));
        self.refuse(format!(
            "{over}; smaller radii don't build either ({list} tried), as the trim line from this join reaches that edge; move the parts so the join is further from it"
        ))
    }

    /// The whole trim; `fanned` is filled with the corners given fans as each seam's stations are placed.
    fn trim(&self, fanned: &mut Vec<(String, Vec3)>) -> Result<Trimmed, Stop> {
        let mut joins: Vec<Placed> = vec![];
        for (j, seam) in self.u.seams.iter().enumerate() {
            let (stations, corners) = Seam::of(self, &seam.ids).stations(j as u32, fanned)?;
            joins.push(Placed { stations, corners, inside: seam.ids.clone(), tapered: false, ends: None });
        }
        self.cut(joins)
    }

    /// The trim lines of the joins imprinted, and the bands between them taken away.
    fn cut(&self, joins: Vec<Placed>) -> Result<Trimmed, Stop> {
        let (u, m) = (self.u, self.m);
        // This trim and the strip on it, whose checks look at every triangle, and the rows' corners more than once.
        u.spend(m.tris.len() + 8 * self.points.borrow().len());
        if u.spent() {
            return self.refuse(TOO_MUCH.to_owned());
        }
        // ---- both loops of every join imprinted at once; loops through narrow tips' corners where the imprint asks
        // (A point several stations share is in its loop once.) A strip that ends on the seam has one loop: A's line from its
        // start to its end, and B's line back.
        let mut loops: Vec<Vec<usize>> = vec![];
        let mut loop_of: Vec<usize> = vec![];
        for j in &joins {
            loop_of.push(loops.len());
            let line = |x: Side| j.stations.iter().map(move |w| w.trim[x]);
            let mut add = |l: Vec<usize>| {
                let one = l.iter().all(|q| *q == l[0]);
                loops.push((0..l.len()).filter(|i| l[*i] != l[(i + l.len() - 1) % l.len()] || (one && *i == 0)).map(|i| l[i]).collect());
            };
            match j.ends {
                None => SIDES.into_iter().for_each(|x| add(line(x).collect())),
                Some([from, to]) => add(std::iter::once(from).chain(line(0)).chain([to]).chain(line(1).rev()).collect()),
            }
        }
        let inside: HashSet<u32> = joins.iter().flat_map(|j| j.inside.iter().copied()).collect();
        // Where each strip's end is in its loop (its start is the first point), and whether no corner of the seam lies between.
        let ends_in = |loops: &[Vec<usize>]| -> Vec<(usize, usize, bool)> {
            let of = |(j, li): (&Placed, &usize)| Some((*li, loops[*li].iter().position(|x| j.ends.is_some_and(|e| e[1] == *x))?, j.inside.is_empty()));
            joins.iter().zip(&loop_of).filter_map(of).collect()
        };
        let ends: RefCell<Vec<(usize, usize, bool)>> = RefCell::new(vec![]);
        // The union's repair may have moved a point of the seam by under SNAP_FT to clear a sliver, which leaves the triangles
        // at it that far off their face's plane (on a many-sided cylinder that meets the other part at a slant, a triangle that
        // reaches over the cylinder's edge onto the next side). They are taken with the flat face they belong to, to that
        // tolerance; all of them are in the band, which goes.
        let band: RefCell<Result<JsSet<u32>, NoBand>> = RefCell::new(Ok(JsSet::new()));
        let opts = ImprintOptions {
            removed: Some(Box::new(|r| {
                let ends: Vec<BandEnds> = ends.borrow().iter().map(|(li, to, bare)| BandEnds { ids: [r.points[*li][0], r.points[*li][*to]], bare: *bare }).collect();
                let got = band_of(r, &u.seam_ids, &inside, &ends, self.what);
                let removed = got.as_ref().map_or_else(|_| JsSet::new(), JsSet::clone);
                *band.borrow_mut() = got;
                removed
            })),
            nearly_flat: Some(ImprintOptionsNearlyFlat { of: Box::new(|i| m.tris[i as usize].v.iter().any(|k| u.seam_ids.contains(k))), plane: SNAP_FT }),
            thin: Some(ThinWays { work: Some(u.work.clone()), ..self.thin.clone() }),
        };
        let mut round = 0;
        let (imp, band) = loop {
            *ends.borrow_mut() = ends_in(&loops);
            let given: Vec<Vec<SurfacePoint>> = loops.iter().map(|l| l.iter().map(|x| self.points.borrow()[*x].s.clone()).collect()).collect();
            let made = imprint_loops(m, &given, self.what, Some(&opts));
            // A refusal from inside the imprint's call came before any of its own that followed.
            match std::mem::replace(&mut *band.borrow_mut(), Ok(JsSet::new())) {
                Err(NoBand::OnSeam(said)) => {
                    // A larger radius sets the line further back from the seam; it is offered only when it has been built.
                    let tries = multiples(self.radius, &[1.5, 2.0]);
                    return Err(SohError::new(match first_built(&tries, self.builds) {
                        Some(found) => format!("{said}; a radius of {} builds", ft_text(found)),
                        None => format!(
                            "{said}, and larger radii don't clear it ({} tried); that usually means the seam turns sharply there, so move the parts until it runs straighter",
                            fts(&tries, " and ")
                        ),
                    })
                    .into());
                }
                Err(NoBand::Refused(e)) => return Err(e.into()),
                Ok(band) => match made {
                    Ok(imp) => break (imp, band),
                    Err(Stop::Caught(c)) if round < TIP_ROUNDS => match *c {
                        Caught::Tip { tips, .. } => self.follow_tips(&mut loops, &tips)?,
                        c => return Err(c.into()),
                    },
                    Err(e) => return Err(e),
                },
            }
            round += 1;
        };

        // ---- the band taken away
        let Imprinted { mesh, loops: imp_loops, points: imp_points, from } = imp;
        let keep: Vec<u32> = (0..mesh.tris.len() as u32).filter(|i| !band.has(i)).collect();
        let mut new_index: Vec<Option<u32>> = vec![None; mesh.tris.len()];
        for (k, i) in keep.iter().enumerate() {
            new_index[*i as usize] = Some(k as u32);
        }
        // The faces no loop came to are the parts' own, which the solid is made without (fillet.rs); a rim's solid is made with
        // them.
        let mut name = renamed();
        let tris = mesh.tris.into_iter().enumerate().filter(|(i, _)| new_index[*i].is_some()).map(|(_, t)| MeshTri { quad_of: t.quad_of.and_then(|q| new_index[q as usize]), group: if u.of.is_some() { t.group } else { name(t.group) }, ..t }).collect();
        let origin = keep.iter().map(|i| which(u.side_of[from[*i as usize] as usize])).collect();
        let joins = joins
            .into_iter()
            .zip(loop_of)
            .map(|(j, li)| {
                let mut id_of: HashMap<usize, u32> = HashMap::new();
                for k in li..li + if j.ends.is_some() { 1 } else { 2 } {
                    id_of.extend(loops[k].iter().copied().zip(imp_points[k].iter().copied()));
                }
                let stations = j.stations.iter().map(|w| Station { a: id_of[&w.trim[0]], b: id_of[&w.trim[1]], dir_a: w.dir[0], dir_b: w.dir[1], turn: angle_of(-dot(&w.dir[0], &w.dir[1])), mitred: w.mitred }).collect();
                let ends = j.ends.map(|e| e.map(|x| id_of[&x]));
                let (loop_a, loop_b) = match ends {
                    None => (imp_loops[li].clone(), imp_loops[li + 1].clone()),
                    Some([from, to]) => {
                        // Out along A and back along B: B's line the other way round.
                        let l = &imp_loops[li];
                        let turn = l.iter().position(|x| *x == to).unwrap_or(0);
                        (l[..=turn].to_vec(), std::iter::once(from).chain(l[turn..].iter().rev().copied()).collect())
                    }
                };
                Join { stations, loop_a, loop_b, corners: j.corners, tapered: j.tapered, ends }
            })
            .collect();
        Ok(Trimmed { mesh: HullMesh { pos: mesh.pos, tris }, origin, joins, placement: self.placement, of: u.of.clone(), had: u.had })
    }

    /// Follows a tip refusal: each loop is taken through the corner of each narrow tip it cut across (imprint_loops' second way
    /// out), a point added between the two ends of that side, when the corner is within a quarter of the setback at that side
    /// (the lesser of its two ends', and TIP_MOVE_FT at most), is not a corner of a seam, and is a corner of the loop's own
    /// shell. Refuses, in the fillet's words, where it isn't.
    fn follow_tips(&self, loops: &mut [Vec<usize>], tips: &[NarrowTip]) -> Result<(), Stop> {
        struct Extra {
            side: usize,
            p: usize,
            t: f64,
        }
        let mut adds: JsMap<usize, Vec<Extra>> = JsMap::new();
        for tip in tips {
            let li = tip.loop_ as usize;
            let l = &loops[li];
            let side = tip.side as usize;
            let p = *self.pos(tip.corner);
            let (a, b) = (l[side], l[(side + 1) % l.len()]);
            let d = segment_distance(&p, &p, &self.point(a), &self.point(b));
            let setback = js_min(self.points.borrow()[a].setback, self.points.borrow()[b].setback);
            let most = js_min(TIP_MOVE_FT, TIP_MOVE_SHARE * setback);
            // What is wrong, where, and how far from the corner the face is wide enough (as imprint_loops gives it, with its 5%).
            let narrow = format!(
                "a trim line would cut across the narrow tip of a face {} from its corner at {}, leaving a sliver; the face is wide enough to cut {} or more from that corner",
                ft_text(tip.from),
                at(&p),
                ft_text((tip.need * 1.05 * 100.0).ceil() / 100.0)
            );
            // Another radius is offered only when it has been built: a fifth larger, a fifth smaller, then half as large again.
            let wider = || -> String {
                let others = multiples(self.radius, &[1.2, 0.8, 1.5]);
                let shift = "move the parts so the line crosses the face where it is wider";
                match first_built(&others, self.builds) {
                    Some(other) => format!("use a radius of {}, which builds, or {shift}", ft_text(other)),
                    None => format!("{shift} (radii of {} don't build either)", fts(&others, ", ")),
                }
            };
            if self.u.seam_ids.contains(&tip.corner) {
                // The trim line is the setback from the seam, so it crosses the face about that far from a corner on the seam,
                // and a radius larger by the share the crossing is short may clear the tip. It is offered only when it has been
                // built (as is one a quarter larger again); past LARGER_MOST times the radius none is tried.
                let share = (tip.need * 1.05) / tip.from;
                let by: Vec<f64> = [share * 1.03, share * 1.03 * 1.25].into_iter().filter(|x| *x <= LARGER_MOST).collect();
                let tries = multiples(self.radius, &by);
                if let Some(found) = first_built(&tries, self.builds) {
                    return self.refuse(format!("{narrow}; that corner is on the seam, and a radius of {} builds", ft_text(found)));
                }
                let tried = if tries.is_empty() {
                    format!("no radius up to {} times this one would move the line that far", to_js_string(LARGER_MOST))
                } else {
                    format!("a larger radius doesn't clear it ({} tried)", fts(&tries, " and "))
                };
                return self.refuse(format!("{narrow}; that corner is on the seam, and {tried}; move the parts so the join crosses that face where it is wider"));
            }
            // The shell that side of the loop lies on, by an end of it off the seam (a strip's end is on it, with no setback).
            let on = if self.points.borrow()[a].setback > 0.0 { a } else { b };
            let x = self.u.side_of[self.points.borrow()[on].s.tri as usize];
            let ti = self.u.round(tip.corner).iter().copied().find(|i| {
                let v = &self.m.tris[*i as usize].v;
                self.u.side_of[*i as usize] == x && v[0] != v[1] && v[1] != v[2] && v[2] != v[0]
            });
            let Some(ti) = ti else {
                return self.refuse(format!("{narrow}; that corner is on the other part, where the trim line has crossed the seam; {}", wider()));
            };
            if l.iter().any(|x| distance(&self.point(*x), &p) == 0.0) {
                return self.refuse(format!("{narrow}; the line already goes through that corner, so {}", wider()));
            }
            if d.d > most {
                return self.refuse(format!(
                    "{narrow}; that corner is {} from the line, too far to take the line through it (it may move {} there, a quarter of its {} from the seam), so {}",
                    ft_text(d.d),
                    ft_text(most),
                    ft_text(setback),
                    wider()
                ));
            }
            let p = self.add_point(self.u.at_corner(ti, tip.corner), p, setback);
            adds.get_or_set(li, Vec::new).push(Extra { side, p, t: d.t });
        }
        for (li, mut list) in adds.into_entries() {
            // From the last side back, so the earlier sides keep their places; along each side in order.
            list.sort_by(|x, y| y.side.cmp(&x.side).then(y.t.partial_cmp(&x.t).unwrap_or(std::cmp::Ordering::Equal)));
            for x in list {
                loops[li].insert(x.side + 1, x.p);
            }
        }
        Ok(())
    }
}

/// One seam's stations being placed.
struct Seam<'t, 'a> {
    t: &'t Trim<'a>,
    ids: &'t [u32],
    lens: Vec<f64>,
    starts: Vec<f64>,
    total: f64,
    edges: RefCell<HashMap<usize, SeamEdge>>,
}

impl<'t, 'a> Seam<'t, 'a> {
    fn of(t: &'t Trim<'a>, ids: &'t [u32]) -> Self {
        let n = ids.len();
        let mut lens: Vec<f64> = (0..n).map(|k| distance(t.pos(ids[(k + 1) % n]), t.pos(ids[k]))).collect();
        if t.u.open {
            // From its end back to its start: no edge, and longer than what is looked at round either.
            lens[n - 1] = 2.0 * lens[..n - 1].iter().fold(0.0, |s, l| s + l) + 1.0;
        }
        let mut total = 0.0;
        let starts = lens
            .iter()
            .map(|l| {
                let at = total;
                total += l;
                at
            })
            .collect();
        Seam { t, ids, lens, starts, total, edges: RefCell::new(HashMap::new()) }
    }

    fn n(&self) -> usize {
        self.ids.len()
    }

    /// Whether seam edge k is none: the way from the end of an open rim back to its start.
    fn beyond(&self, k: usize) -> bool {
        self.t.u.open && k + 1 == self.n()
    }

    /// The seam edge before corner v.
    fn before(&self, v: usize) -> usize {
        (v + self.n() - 1) % self.n()
    }

    fn edge(&self, k: usize) -> Result<SeamEdge, Stop> {
        if let Some(e) = self.edges.borrow().get(&k) {
            return Ok(*e);
        }
        let (t, u) = (self.t, self.t.u);
        let (e0, e1) = (self.ids[k], self.ids[(k + 1) % self.n()]);
        if self.beyond(k) {
            return t.refuse(format!("the rim ends at {}", at(t.pos(e0))));
        }
        let p0 = t.pos(e0);
        let p = scale(&add(p0, t.pos(e1)), 0.5);
        let along = unit(&sub(t.pos(e1), p0));
        let on = u.uses.get(&key_of(e0, e1)).map_or(0, Vec::len);
        let (Some(ta), Some(tb), 2) = (u.on_edge(e0, e1, 0), u.on_edge(e0, e1, 1), on) else {
            return t.refuse(format!("the seam at {} isn't an edge between one face of each part; this is a fault in the fillet", at(&p)));
        };
        let (Some(na), Some(nb)) = (u.facing(ta), u.facing(tb)) else {
            return t.refuse(format!("the seam at {} runs along a face with no area; this is a fault in the fillet", at(&p)));
        };
        let theta = PI - angle_of(dot(&na, &nb));
        let (tri, n) = ([ta, tb], [na, nb]);
        let d = SIDES.map(|x| {
            // Square to the seam in the face, pointing into it (away from the seam).
            let dx = unit(&cross(&n[x], &along));
            let third = t.m.tris[tri[x] as usize].v.into_iter().find(|v| *v != e0 && *v != e1).unwrap_or(e0);
            if dot(&dx, &sub(t.pos(third), p0)) < 0.0 { scale(&dx, -1.0) } else { dx }
        });
        let reach = if u.by_width { Reach::Width(t.radius) } else { Reach::Radius(t.radius) };
        let (setback, radius) = reach.at(theta);
        let e = SeamEdge { e0, e1, t: along, tri, n, d, theta, setback, radius };
        self.edges.borrow_mut().insert(k, e);
        Ok(e)
    }

    /// Refuses a join too flat, too nearly shut, or too near flat for this radius, at p on seam edge e.
    fn check_angle(&self, e: &SeamEdge, p: &Vec3) -> Result<(), Stop> {
        let (t, theta) = (self.t, e.theta);
        let said = to_js_string(js_round(deg(theta)));
        if deg(theta) > FLAT_DEG {
            return t.refuse(format!("the shells meet almost flat at {}: the angle between them there is {said}°, and a fillet needs {FLAT_DEG}° or less", at(p)));
        }
        if deg(theta) < SHUT_DEG {
            return t.refuse(format!("the shells fold almost shut at {}: the angle between them there is {said}°, and a fillet needs {SHUT_DEG}° or more", at(p)));
        }
        // (To rounding: a right angle measured a hair off must not turn 0.05 ft away.)
        if e.setback < MIN_SETBACK_FT - 1e-9 {
            // The least radius, in whole millimeters rounded up, and the same length in feet for the radius field. It is worked
            // out from the widest angle anywhere along the seams, not this station's: another radius puts its stations
            // elsewhere, and the least radius must clear the setback at all of them.
            let mut widest = theta;
            for sm in &t.u.seams {
                for (j, &v) in sm.ids.iter().enumerate() {
                    let [na, nb] = SIDES.map(|x| t.u.on_edge(v, sm.ids[(j + 1) % sm.ids.len()], x).and_then(|f| facing(t.m, f)));
                    if let (Some(na), Some(nb)) = (na, nb) {
                        widest = js_max(widest, PI - angle_of(dot(&na, &nb)));
                    }
                }
            }
            let least = (MIN_SETBACK_MM * tan(js_min(widest, (FLAT_DEG * PI) / 180.0) / 2.0) - 1e-6).ceil();
            let least_ft = ((least / 1000.0) * FEET_PER_METER * 1000.0).ceil() / 1000.0;
            return t.refuse(format!(
                "the radius is too small where the shells meet at {said}° at {}: the trim line would be {} from the seam there, and it needs {}; use a radius of {} or more",
                at(p),
                ft_text(e.setback),
                ft_text(MIN_SETBACK_FT),
                ft_text(least_ft)
            ));
        }
        Ok(())
    }

    /// The station `along` the seam (a length from its first corner): each shell walked its setback, square to the seam.
    fn square(&self, along: f64) -> Result<Walked, Stop> {
        let t = self.t;
        let mut k = 0;
        while k < self.n() - 1 && self.starts[k] + self.lens[k] < along {
            k += 1;
        }
        let e = self.edge(k)?;
        let s = js_min(1.0, js_max(0.0, (along - self.starts[k]) / self.lens[k]));
        let p = add(t.pos(e.e0), &scale(&sub(t.pos(e.e1), t.pos(e.e0)), s));
        self.check_angle(&e, &p)?;
        let mut out = Walked { trim: [0; 2], dir: [[0.0; 3]; 2], nrm: [[0.0; 3]; 2], run: None, x: 0.0, mitred: None };
        for x in SIDES {
            let w = t.m.tris[e.tri[x] as usize].v.map(|v| if v == e.e0 { 1.0 - s } else if v == e.e1 { s } else { 0.0 });
            let r = t.walk_on(x, &SurfacePoint { tri: e.tri[x], w }, &e.d[x], e.setback)?;
            out.nrm[x] = facing(t.m, r.s.tri).unwrap_or(e.n[x]);
            out.dir[x] = scale(&r.dir, -1.0);
            out.trim[x] = t.add_point(r.s, r.p, e.setback);
        }
        Ok(out)
    }

    /// A station past an end of seam edge k (its first corner, or its last for `end`), `mu` further along the edge's line:
    /// where the ball still rests on the two faces that meet in that edge, past the corner, before it reaches the edge of the
    /// other shell it turns about (see fan). Each trim point is its setback from the edge's line and mu along it, walked from
    /// the corner.
    fn past(&self, k: usize, end: bool, mu: f64) -> Result<Walked, Stop> {
        let t = self.t;
        let e = self.edge(k)?;
        let v = if end { e.e1 } else { e.e0 };
        self.check_angle(&e, t.pos(v))?;
        let mut out = Walked { trim: [0; 2], dir: [[0.0; 3]; 2], nrm: [[0.0; 3]; 2], run: None, x: 0.0, mitred: None };
        for x in SIDES {
            let d = add(&scale(&e.d[x], e.setback), &scale(&e.t, if end { mu } else { -mu }));
            let r = t.walk_on(x, &t.u.at_corner(e.tri[x], v), &d, len(&d))?;
            let n = facing(t.m, r.s.tri).unwrap_or(e.n[x]);
            out.trim[x] = t.add_point(r.s, r.p, e.setback);
            out.dir[x] = unit(&sub(&scale(&e.d[x], -1.0), &scale(&n, -dot(&e.d[x], &n))));
            out.nrm[x] = n;
        }
        Ok(out)
    }

    fn corner_at(&self, v: usize) -> Result<Option<SeamCorner>, Stop> {
        let (e_in, e_out) = (self.edge(self.before(v))?, self.edge(v)?);
        for x in SIDES {
            let y = 1 - x;
            if dot(&e_in.n[x], &e_out.n[x]) < cos_one_face() {
                continue;
            }
            let (m_in, m_out) = (e_in.n[y], e_out.n[y]);
            let cr = cross(&m_in, &m_out);
            let sin = len(&cr);
            if !(sin > sin_edge()) {
                continue;
            }
            // The walks square to the seam part on x at this corner: the trim line would cut across between them.
            if !(dot(&e_out.d[x], &e_in.t) > 1e-6) {
                continue;
            }
            let n = unit(&add(&e_in.n[x], &e_out.n[x]));
            let mut c = scale(&cr, 1.0 / sin);
            if dot(&c, &n) < 0.0 {
                c = scale(&c, -1.0);
            }
            if !(dot(&c, &n) > 1e-3) {
                continue;
            }
            return Ok(Some(SeamCorner { v, x, y, n, m_in, m_out, c, omega: atan2(sin, dot(&m_in, &m_out)) }));
        }
        Ok(None)
    }

    /// A point `t` from seam corner `from` along shell y's edge there (direction c): by the mesh's own edges where one runs
    /// that way, else walked.
    fn up_edge(&self, y: Side, from: u32, c: &Vec3, t: f64) -> Result<(SurfacePoint, Vec3), Stop> {
        struct Best {
            w: u32,
            tri: u32,
            d: Vec3,
            l: f64,
            score: f64,
        }
        let tr = self.t;
        let mut cur = from;
        let mut dir = *c;
        let mut left = t;
        let mut least = cos(PI / 180.0);
        for _ in 0..4096 {
            let mut best: Option<Best> = None;
            for &i in tr.u.round(cur) {
                if tr.u.side_of[i as usize] != y {
                    continue;
                }
                for w in tr.m.tris[i as usize].v {
                    if w == cur {
                        continue;
                    }
                    let e = sub(tr.pos(w), tr.pos(cur));
                    let l = len(&e);
                    if !(l > 0.0) {
                        continue;
                    }
                    let score = dot(&e, &dir) / l;
                    if score >= least && best.as_ref().is_none_or(|b| score > b.score) {
                        best = Some(Best { w, tri: i, d: scale(&e, 1.0 / l), l, score });
                    }
                }
            }
            let Some(best) = best else { break };
            if best.l >= left {
                let f = left / best.l;
                let s = SurfacePoint { tri: best.tri, w: tr.m.tris[best.tri as usize].v.map(|x| if x == cur { 1.0 - f } else if x == best.w { f } else { 0.0 }) };
                let p = tr.point_of(&s);
                return Ok((s, p));
            }
            left -= best.l;
            cur = best.w;
            dir = best.d;
            // Past the first edge the line may bend with the shell (a rounded part's edge is a row of short ones).
            least = cos(PI / 6.0);
        }
        let ti = tr.u.round(from).iter().copied().find(|i| tr.u.side_of[*i as usize] == y);
        let Some(ti) = ti else { return tr.refuse(format!("the seam at {} isn't on both parts; this is a fault in the fillet", at(tr.pos(from)))) };
        let r = tr.walk_on(y, &tr.u.at_corner(ti, from), c, t)?;
        Ok((r.s, r.p))
    }

    /// The normal of the ball's contact on y's edge, `lam` of the way round corner c.
    fn turned(c: &SeamCorner, lam: f64) -> Vec3 {
        unit(&add(&scale(&c.m_in, sin((1.0 - lam) * c.omega)), &scale(&c.m_out, sin(lam * c.omega))))
    }

    /// The stations round corner c. The ball rests on x's face and on y's edge, and turns about the edge: its contact normal on
    /// the edge goes from y's face before the corner to the one after, `omega` in all. With u that normal, the ball touches the
    /// edge t = radius (1 - u.n) / (c.n) from the corner, and x's face under its center, at corner + t c + radius (u - n).
    /// Stations stand at even turns of u, at most FAN_DEG each and at most radius / 2 apart on x, an even number of steps; a
    /// fan too short for two steps of NEAR_FT is one station at its middle, as is a `single` one (a corner whose full fan would
    /// run into its neighbor's: see SquaredCorners). The points on y's edge that are within NEAR_FT of one another are one
    /// point, which those stations share.
    ///
    /// The section's frame is the ball's, not the face's the x walk lands on. Where x bends inside the fan's reach (the next
    /// side of a many-sided barrel, 18 degrees on, or a rounded corner's next step), stations of one fan land on different
    /// faces, and a section built square to its landing face tilts by that bend against its neighbors: the strip folds across
    /// it, by more than x bends. So each section lies in the plane through its two trim points and the ball's center (corner +
    /// t c + radius u), which turns evenly with u from one station to the next (Choi and Ju's frame along the spine). In that
    /// plane it leaves each trim point square to the line from that point to the center, the ball's own radius there. Where the
    /// x walk stays on the face under the ball that is the ball's great circle through both contacts, whatever normals x stores
    /// (a shell lit smooth stores normals up to half an edge's bend off its faces, and a section laid square to those leaves
    /// the radius). Where the walk crossed an edge of x the trim point is off the ball, and the section through it is not of
    /// the radius.
    fn fan(&self, c: &SeamCorner, q0: usize, single: bool) -> Result<Fan, Stop> {
        #[derive(Clone, Copy)]
        struct Ball {
            t: f64,
            f: Vec3,
            o: Vec3,
        }
        let t = self.t;
        let from = self.ids[c.v];
        let v = *t.pos(from);
        let (e_in, e_out) = (self.edge(self.before(c.v))?, self.edge(c.v)?);
        self.check_angle(&e_in, &v)?;
        self.check_angle(&e_out, &v)?;
        let b = dot(&c.c, &c.n);
        let radius = t.radius;
        // Of one width the ball is another size on either side of the corner.
        let ball = |lam: f64| -> Ball {
            let radius = if e_in.radius == e_out.radius { e_in.radius } else { (1.0 - lam) * e_in.radius + lam * e_out.radius };
            let u = Self::turned(c, lam);
            let up = (radius * (1.0 - dot(&u, &c.n))) / b;
            Ball { t: up, f: add(&v, &add(&scale(&c.c, up), &scale(&sub(&u, &c.n), radius))), o: add(&v, &add(&scale(&c.c, up), &scale(&u, radius))) }
        };
        let mut arc = 0.0;
        for q in 0..8 {
            arc += distance(&ball(f64::from(q + 1) / 8.0).f, &ball(f64::from(q) / 8.0).f);
        }
        let (f0, f1) = (sub(&ball(0.0).f, &v), sub(&ball(1.0).f, &v));
        let sweep = angle_of(dot(&f0, &f1) / (len(&f0) * len(&f1)));
        // An even number of steps, so one station stands at the middle of the turn (the blend strip's rows fall back on it
        // where a fan closes up).
        let mut k = 2.0 * (js_max(js_max(1.0, deg(js_max(c.omega, sweep)) / FAN_DEG - 1e-9), arc / (radius / 2.0) - 1e-9) / 2.0).ceil();
        while k > 2.0 && arc / k < NEAR_FT {
            k -= 2.0;
        }
        let balls: Vec<Ball> = if single || arc / 2.0 < NEAR_FT { vec![ball(0.5)] } else { (0..=k as usize).map(|q| ball(q as f64 / k)).collect() };
        let (first, end) = (balls[0], balls[balls.len() - 1]);
        // y's points: one for each stretch of the edge the contacts move along by NEAR_FT or more, the way from the first
        // contact to the last.
        let spread = end.t - first.t;
        let mut on_y: Vec<usize> = vec![];
        let mut last = f64::NAN;
        for x in &balls {
            match on_y.last() {
                Some(&same) if !(spread.abs() >= NEAR_FT && (x.t - last) * js_sign(spread) >= NEAR_FT) => on_y.push(same),
                _ => {
                    last = if spread.abs() >= NEAR_FT { x.t } else { first.t + spread / 2.0 };
                    let (s, p) = self.up_edge(c.y, from, &c.c, last)?;
                    on_y.push(t.add_point(s, p, last));
                }
            }
        }
        let start = t.u.at_corner(e_in.tri[c.x], from);
        let mut stations = vec![];
        for (x, &iy) in balls.iter().zip(&on_y) {
            let d = sub(&x.f, &v);
            let r = t.walk_on(c.x, &start, &d, len(&d))?;
            let nx = unit(&sub(&x.o, &r.p));
            let (px, py) = (r.p, t.point(iy));
            // The section's plane holds both trim points and the ball's center. In it, the section leaves each trim point square
            // to the line from there to the center.
            let to_y = sub(&py, &px);
            let across = cross(&to_y, &sub(&x.o, &px));
            let along = if len(&across) > 0.0 { cross(&across, &nx) } else { [0.0; 3] };
            let dx = if len(&along) > 0.0 {
                scale(&along, if dot(&along, &to_y) < 0.0 { -1.0 } else { 1.0 } / len(&along))
            } else {
                unit(&sub(&to_y, &scale(&nx, dot(&to_y, &nx))))
            };
            let w = unit(&sub(&x.o, &py));
            let dy = unit(&sub(&scale(&to_y, -1.0), &scale(&w, -dot(&to_y, &w))));
            let ix = t.add_point(r.s, r.p, len(&d));
            let mut made = Walked { trim: [ix, iy], dir: [dx, dy], nrm: [nx, w], run: None, x: q0 as f64, mitred: None };
            if c.x == 1 {
                made.trim.reverse();
                made.dir.reverse();
                made.nrm.reverse();
            }
            stations.push(made);
        }
        Ok(Fan { stations, enter: dot(&sub(&first.f, &v), &e_in.t), leave: dot(&sub(&end.f, &v), &e_out.t) })
    }

    /// The path of the ball's center round corner c (see JoinCorner), round the corner at every 2 degrees of its turn or less.
    fn path_of(&self, c: &SeamCorner, fanned: bool) -> Result<JoinCorner, Stop> {
        let v = *self.t.pos(self.ids[c.v]);
        let (k_in, k_out) = (self.before(c.v), c.v);
        let b = dot(&c.c, &c.n);
        let steps = js_max(2.0, (deg(c.omega) / 2.0).ceil());
        let mut centers = vec![[0.0; 3]];
        for q in 0..=steps as usize {
            let u = Self::turned(c, q as f64 / steps);
            centers.push(add(&v, &add(&scale(&c.c, (self.t.radius * (1.0 - dot(&u, &c.n))) / b), &scale(&u, self.t.radius))));
        }
        let last = centers[centers.len() - 1];
        centers[0] = sub(&centers[1], &scale(&self.edge(k_in)?.t, self.lens[k_in] / 2.0));
        centers.push(add(&last, &scale(&self.edge(k_out)?.t, self.lens[k_out] / 2.0)));
        Ok(JoinCorner { at: v, centers, index: c.v as u32, fanned })
    }

    /// Whether a trim point is under SNAP_FT from an edge of its triangle without being on it: the imprint would move it onto
    /// the edge, off its line.
    fn snaps(&self, i: usize) -> bool {
        let s = &self.t.points.borrow()[i].s;
        let [a, b, c] = self.t.m.tris[s.tri as usize].v.map(|k| *self.t.pos(k));
        let area2 = len(&cross(&sub(&b, &a), &sub(&c, &a)));
        [distance(&c, &b), distance(&a, &c), distance(&b, &a)].iter().zip(&s.w).any(|(e, w)| {
            let d = (w * area2) / e;
            d > 1e-9 && d < SNAP_FT
        })
    }

    /// The station at place x0 of stretch q, or a little along it.
    fn between(&self, runs: &[Run], q: usize, cornered: bool, x0: f64, room: f64) -> Result<Walked, Stop> {
        let r = &runs[q];
        let total = self.total;
        let at2 = |x: f64| -> Result<Walked, Stop> {
            let made = if cornered && x < r.from {
                self.past(r.first, false, r.from - x)
            } else if cornered && x > r.to {
                self.past(r.last, true, x - r.to)
            } else {
                self.square(((x % total) + total) % total)
            };
            Ok(Walked { run: Some(q), x, ..made? })
        };
        let first = at2(x0)?;
        let snaps = |w: &Walked| w.trim.iter().any(|i| self.snaps(*i));
        if self.t.placement == Placement::Square || !snaps(&first) {
            return Ok(first);
        }
        // A station whose trim point would be moved is placed a little along the seam instead (2 or 4 times SNAP_FT either way,
        // inside its stretch), where one clears; the trim line there is the same line.
        for step in [2.0, -2.0, 4.0, -4.0] {
            let x = x0 + step * SNAP_FT;
            // (`room`: with corners left square the stations can stand closer than these moves, and none may pass its neighbor.)
            if f64::abs(step) * SNAP_FT >= room || (cornered && !(x > r.lo && x < r.hi)) {
                continue;
            }
            if let Some(other) = at2(x).ok().filter(|o| !snaps(o)) {
                return Ok(other);
            }
        }
        Ok(first)
    }

    /// The seam's stations in order along it, and the corners the ball turns about.
    fn stations(&self, join: u32, fanned: &mut Vec<(String, Vec3)>) -> Result<(Vec<Walked>, Vec<JoinCorner>), Stop> {
        let (t, squared) = (self.t, self.t.squared);
        let (n, total, radius) = (self.n(), self.total, t.radius);
        // The corners the ball turns about. With 'square' placement they are only listed (a seam the old placement could build
        // must still build: one it can't read is listed with none).
        let found: Result<Vec<Option<SeamCorner>>, Stop> = (0..n).map(|v| self.corner_at(v)).collect();
        let found: Vec<SeamCorner> = match found {
            Ok(l) => l.into_iter().flatten().collect(),
            Err(e) if t.placement == Placement::Corners => return Err(e),
            Err(_) => vec![],
        };
        // The corners given fans: all of them, but for those the caller leaves square, those whose own fan can't be walked (when
        // the caller has left any square), and, when asked, those whose fans run into a neighbor's.
        let partial = squared.crowded || !squared.keys.is_empty();
        let mut corners: Vec<SeamCorner> = match t.placement {
            Placement::Corners => found.iter().copied().filter(|c| !squared.keys.has(&corner_key(join, c.v as u32))).collect(),
            Placement::Square => vec![],
        };
        // Corners whose fans ran into a neighbor's take one station at the middle of their turn; where even those run into each
        // other, the corner is left square.
        let mut single: HashSet<usize> = HashSet::new();
        // Where the stretch after corner q starts and ends along the seam, by those corners.
        let ends = |corners: &[SeamCorner], q: usize| -> (usize, f64, f64) {
            let next = (q + 1) % corners.len();
            (next, self.starts[corners[q].v], self.starts[corners[next].v] + if next > q { 0.0 } else { total })
        };
        let fans: Vec<Fan> = loop {
            let mut fans: Vec<Option<Fan>> = vec![];
            for (q, c) in corners.iter().enumerate() {
                match self.fan(c, q, single.contains(&c.v)) {
                    Err(e) if !partial => return Err(e),
                    f => fans.push(f.ok()),
                }
            }
            if fans.iter().any(Option::is_none) {
                let mut made = fans.iter().map(Option::is_some);
                corners.retain(|_| made.next() == Some(true));
                continue;
            }
            let fans: Vec<Fan> = fans.into_iter().flatten().collect();
            // Neighbors whose fans run into each other: both go down to one station; where both are down to one station already,
            // the later of the two is left square (the first found, then the fans are placed again).
            let mut crowded: HashSet<usize> = HashSet::new();
            let mut drop: Option<usize> = None;
            if squared.crowded && corners.len() > 1 {
                for (q, c) in corners.iter().enumerate() {
                    let (next, from, to) = ends(&corners, q);
                    if to + fans[next].enter - (from + fans[q].leave) >= NEAR_FT {
                        continue;
                    }
                    if single.contains(&c.v) && single.contains(&corners[next].v) {
                        drop.get_or_insert(next);
                    } else {
                        crowded.extend([q, next]);
                    }
                }
            }
            if crowded.is_empty() {
                let Some(d) = drop else { break fans };
                corners.remove(d);
            }
            single.extend(crowded.iter().map(|q| corners[*q].v));
        };
        let is_fanned = |c: &SeamCorner| corners.iter().any(|x| x.v == c.v);
        let turns = found.iter().map(|c| self.path_of(c, is_fanned(c))).collect::<Result<Vec<_>, _>>()?;
        fanned.extend(corners.iter().map(|c| (corner_key(join, c.v as u32), *t.pos(self.ids[c.v]))));
        // The stretches between the corners the ball turns about (the whole seam where there are none).
        let cornered = !corners.is_empty();
        let runs: Vec<Run> = if cornered {
            (0..corners.len())
                .map(|q| {
                    let (next, from, to) = ends(&corners, q);
                    Run { from, to, lo: from + fans[q].leave, hi: to + fans[next].enter, first: corners[q].v, last: self.before(corners[next].v) }
                })
                .collect()
        } else {
            vec![Run { from: 0.0, to: total, lo: 0.0, hi: total, first: 0, last: n - 1 }]
        };
        // `between`, for a seam with corners left square: a station that can't be walked where it stands (beside a corner left
        // square, a walk square to the seam can run straight back onto it) is tried a quarter of a `step` either way, and left
        // out where neither can be walked: the trim line then steps past that place. With every corner fanned, or none, a
        // station that can't be walked is the trim's refusal.
        let station_at = |q: usize, x: f64, step: f64| -> Result<Option<Walked>, Stop> {
            if !partial || corners.len() == found.len() {
                return self.between(&runs, q, cornered, x, f64::INFINITY).map(Some);
            }
            Ok([0.0, step / 4.0, -step / 4.0].into_iter().find_map(|dx| self.between(&runs, q, cornered, x + dx, step / 2.0).ok()))
        };
        // Stations at even steps of at most radius / 2 along each stretch (halved until the seam has MIN_STATIONS), with each
        // corner's fan before its stretch. A seam with no such corner: each station half a step from the next.
        let mut out: Vec<Walked> = vec![];
        let mut step = radius / 2.0;
        for round in 0.. {
            out.clear();
            for (q, r) in runs.iter().enumerate() {
                if !cornered {
                    let count = js_max(MIN_STATIONS as f64, (total / step).ceil());
                    for i in 0..count as usize {
                        out.push(self.between(&runs, q, cornered, (total * (i as f64 + 0.5)) / count, f64::INFINITY)?);
                    }
                    continue;
                }
                out.extend(&fans[q].stations);
                let steps = ((r.hi - r.lo) / step - 1e-9).ceil();
                let mut x = 1.0;
                while x < steps {
                    out.extend(station_at(q, r.lo + ((r.hi - r.lo) * x) / steps, (r.hi - r.lo) / steps)?);
                    x += 1.0;
                }
            }
            if out.len() >= MIN_STATIONS || round >= 4 {
                break;
            }
            step /= 2.0;
        }
        if t.placement == Placement::Square {
            return Ok((out, turns));
        }
        // Both trim lines step at most radius / 2 from one station to the next: where one runs longer than the seam (a shell
        // that widens away from it), a station is added halfway along the seam, a few times over.
        // Where along the seam the corners left square are (with fans at the others).
        let left_square: Vec<f64> = found.iter().filter(|c| !is_fanned(c)).map(|c| self.starts[c.v]).collect();
        let apart = |x: &Walked, y: &Walked, s: Side| if x.trim[s] == y.trim[s] { 0.0 } else { distance(&t.point(x.trim[s]), &t.point(y.trim[s])) };
        for _ in 0..SPACING_ROUNDS {
            let mut next: Vec<Walked> = vec![];
            let mut added = false;
            for (i, x) in out.iter().enumerate() {
                next.push(*x);
                let y = &out[(i + 1) % out.len()];
                if x.run.is_none() && y.run.is_none() && x.x == y.x {
                    continue;
                }
                let q = x.run.unwrap_or(x.x as usize);
                let lo = if x.run.is_some() { x.x } else { runs[q].lo };
                let hi = if y.run != Some(q) {
                    runs[q].hi
                } else if y.x >= lo {
                    y.x
                } else {
                    y.x + total
                };
                if !(js_max(apart(x, y, 0), apart(x, y, 1)) > (radius / 2.0) * (1.0 + 1e-9)) || !(hi - lo > radius / 16.0) {
                    continue;
                }
                // Across a corner left square the trim line is meant to step straight over: stations crowded up to it would have
                // their sections cross.
                if left_square.iter().any(|s| [*s, s + total, s - total].iter().any(|s| *s >= lo && *s <= hi)) {
                    continue;
                }
                if let Some(w) = station_at(q, (lo + hi) / 2.0, (hi - lo) / 2.0)? {
                    next.push(w);
                    added = true;
                }
            }
            out = next;
            if !added {
                break;
            }
        }
        let mut thinned: Vec<Walked> = vec![];
        for mut x in out {
            if !thinned.last().is_some_and(|l| t.meet(l, &mut x)) {
                thinned.push(x);
            }
        }
        while thinned.len() > 1 {
            let last = thinned[thinned.len() - 1];
            if !t.meet(&last, &mut thinned[0]) {
                break;
            }
            thinned.pop();
        }
        Ok((thinned, turns))
    }
}

/// The band of an imprint: every triangle reached from a triangle at a corner of a seam that is rounded (`inside`) without
/// crossing an edge of a loop; for a strip with no such corner between its ends, from the seam's edge between them. Each loop
/// edge must then have the band on exactly one side, and no loop may pass through a corner of a seam but where a strip ends.
fn band_of(r: &Imprinted, seam_ids: &HashSet<u32>, inside: &HashSet<u32>, ends: &[BandEnds], what: &str) -> Result<JsSet<u32>, NoBand> {
    let pos = |v: u32| &r.mesh.pos[v as usize];
    let mut loop_edges: JsSet<(u32, u32)> = JsSet::new();
    for l in &r.loops {
        for (i, v) in l.iter().enumerate() {
            if seam_ids.contains(v) && !ends.iter().any(|e| e.ids.contains(v)) {
                return Err(NoBand::OnSeam(format!("{what}: the trim line runs onto the seam at {}", at(pos(*v)))));
            }
            loop_edges.add(key_of(*v, l[(i + 1) % l.len()]));
        }
    }
    let uses = edge_uses(&r.mesh);
    let mut band: JsSet<u32> = JsSet::new();
    let mut todo: Vec<u32> = vec![];
    for (i, t) in r.mesh.tris.iter().enumerate() {
        if t.v.iter().any(|k| inside.contains(k)) {
            band.add(i as u32);
            todo.push(i as u32);
        }
    }
    for e in ends.iter().filter(|e| e.bare) {
        for &j in uses.get(&key_of(e.ids[0], e.ids[1])).into_iter().flatten() {
            if band.add(j) {
                todo.push(j);
            }
        }
    }
    while let Some(i) = todo.pop() {
        let v = &r.mesh.tris[i as usize].v;
        for k in 0..3 {
            let key = key_of(v[k], v[(k + 1) % 3]);
            if loop_edges.has(&key) {
                continue;
            }
            for &j in uses.get(&key).into_iter().flatten() {
                if band.add(j) {
                    todo.push(j);
                }
            }
        }
    }
    for key in loop_edges.iter() {
        let on = uses.get(key).map_or(&[][..], |l| l);
        if on.len() != 2 || on.iter().filter(|j| band.has(j)).count() != 1 {
            let mid = scale(&add(pos(key.0), pos(key.1)), 0.5);
            return Err(NoBand::Refused(SohError::new(format!("{what}: the trim lines don't close off the band round the seam at {}; this is a fault in the fillet", at(&mid)))));
        }
    }
    Ok(band)
}

/// The options of an op that fillets, in its words; `what` begins the refusal.
pub fn read_fillet_options(v: &Value, what: &str) -> Result<FilletOptions, SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    check_options(Some(v), &["radius", "segments", "paint"], "the options", what, &[], None)?;
    let Value::Obj(o) = v else { return refuse("the options must be { radius, segments?, paint? }".into()) };
    let given = |k: &str| o.get(k).filter(|v| **v != Value::Undef);
    let radius = match o.get("radius") {
        Some(Value::Str(s)) if s == "max" => FilletRadius::Max,
        Some(Value::Num(r)) if r.is_finite() && *r > 0.0 => FilletRadius::Fixed(*r),
        r => return refuse(format!("the radius must be a number of feet over 0 or 'max', got {}", quoted(r))),
    };
    let segments = match given("segments") {
        None => None,
        Some(Value::Num(s)) if s.fract() == 0.0 && (1.0..=64.0).contains(s) => Some(*s),
        s => return refuse(format!("segments must be a whole number from 1 to 64, got {}", quoted(s))),
    };
    let paint = match given("paint") {
        None => None,
        Some(p) => match if let Value::Str(s) = p { FilletOptionsPaint::from_name(s) } else { None } {
            None => return refuse(format!("paint must be 'a', 'b' or 'split', got {}", quoted(Some(p)))),
            p => p,
        },
    };
    Ok(FilletOptions { radius, segments, paint })
}

impl FromValue for FilletOptions {
    /// With the argument's place for the edit's name: an op that names its parts calls read_fillet_options.
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        read_fillet_options(v, place)
    }
}
