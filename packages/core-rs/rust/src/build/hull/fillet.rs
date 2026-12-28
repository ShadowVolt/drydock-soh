// SPDX-License-Identifier: MIT
//! The fillet's third part (plan, "The fillet (Tasks 21-24)"): the blend strip. fillet_trim (fillet_trim.rs) leaves the
//! union of two shells open along two trim loops per join, with stations along each. Here each station gets a round
//! section from its trim point on A to its trim point on B (arc_section, arc.rs), the sections' points are joined station
//! to station in rows, and the strip's first and last rows are zipped to the trim loops, every loop point used, so the
//! result is closed again. Nothing here is ported from the game. Units are feet.
//!
//! The section. Each trim point was walked over its shell, so the two lines leaving the trim points along their
//! directions needn't meet (on a curved shell the walked point is near the ball's contact, not on it). The section is
//! drawn in the plane through both trim points and the midpoint of those lines' closest points (Choi and Ju's skew
//! case, as Chuang, Lin and Hwang place their section, Fig. 13b), with both directions laid into that plane; so it is a
//! plane curve, and where the lines do meet it is the circle of the radius exactly.
//!
//! Where the join has no room for the radius and no smaller one builds, the strip is made in stretches that narrow down to a
//! point on the seam (fillet_trim/narrow.rs, `narrowed` here). Such a strip's rows run from its one end to the other instead
//! of round; each end is a station whose section is that one point.

// `!(a > b)` is as the original has it: true for a NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::build::hull::fillet_trim::ft_text;
use crate::build::hull::fillet_trim::narrow::{Narrowing, Told, Why, roomy_radii};
use crate::build::hull::kernel::center;
use crate::build::hull::arc::{arc_section, arc_tangents, section_by_handles};
use crate::build::hull::boolean::{BooleanMode, BooleanOptions, boolean_faces};
use crate::build::hull::fillet_trim::{NARROW_WORK, FilletOptions, FilletOptionsPaint, FilletRadius, JoinCorner, Joined, Mitred, Placement, SHUT_DEG, SquaredCorners, Station, TIP_MOVE_FT, Trimmed, corner_key, search_max_radius, trim_union_by};
use crate::build::hull::frames::{AheadOfPlanePlane, ahead_of_plane, point_text as at};
use crate::build::hull::hints::builds_hint;
use crate::build::hull::kernel::{Corner, HullMesh, Poly, SNAP_FT, Tri, TriGrid, closest_on_tri, edge_uses, face_faults, faces_from_corners, mesh_faces, to_mesh, triangles_meet};
use crate::build::hull::refusal::{Caught, Stop};
use crate::build::hull::surface_walk::key_of;
use crate::build::hull::thin::{FlatFaces, ThinWays};
use crate::checks::diagnostics_shape::is_sliver;
use crate::format::errors::SohError;
use crate::geometry::normals::{SMOOTH_CREASE_DEG, SmoothNormalsOpts, Welder, flat_normals, smooth_normals};
use crate::geometry::rasterise::FUZZ;
use crate::geometry::relight::{Relit, SAME_DEG, relit_corners};
use crate::given::Which;
use crate::js::jsmath::{acos, cos, sin, tan};
use crate::js::jsnum::{js_max, js_min, js_sign, parse_js_number, to_fixed, to_js_string};
use crate::js::map::JsSet;
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::planned::Makers;
use crate::vec3::{Vec3, add, cross, distance, dot, length as len, newell, same_point, scale, sub, unit_div_or_x as game_unit, unit_recip as unit};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::PI;
use std::ops::Range;
use std::sync::Arc;

#[cfg(test)]
mod narrow_cases;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// What filletFaces built: the solid, how many joins it filleted, the chosen radius, how each was placed, and a note for the user or null.
#[derive(Clone)]
pub struct Filleted {
    pub faces: Arc<Mesh>,
    pub seams: f64,
    /// The radius used in feet (the given radius, or the max safe radius chosen for FilletRadius::Max).
    pub radius: f64,
    /// One for each join, in filletTrim's order.
    pub joins: Vec<JoinBuilt>,
    /// When the strip cuts any corner square, or when radius 'max' chose a radius: details for the user.
    pub note: Option<String>,
}

/// How one join's strip was built.
#[derive(Clone)]
pub struct JoinBuilt {
    pub placement: Placement,
    pub square_corners: Vec<JoinBuiltSquareCorner>,
}

#[derive(Clone)]
pub struct JoinBuiltSquareCorner {
    pub at: Vec3,
    pub percent_off: f64,
}

#[derive(Clone)]
pub struct FilletFloorResult {
    pub union: f64,
    pub strip: f64,
}

/// The most a section's step turns when `segments` isn't given: 20 degrees..
const STEP_DEG: f64 = 20.0;
/// The fewest segments a section gets when `segments` isn't given: two, so the strip has a row of its own between the
/// loops.
///.
const MIN_SEGMENTS: f64 = 2.0;
/// How much further off the round fillet than the flats of its own steps (Blended.flats) the strip must be at a corner
/// the ball turns about for that corner to count as cut square: 1 % of the radius. At the default step the flats are
/// 1.2 % of it, so a corner counts from 2.2 %; a square cut across an 8-sided part's corner is about 9 %. A corner the
/// union's repair left (a bend of a degree or so where a seam point was moved) is not cut more than the flats are.
///.
const CUT_PCT: f64 = 1.0;
/// How long the way from a trim point of a rim to where the section's two directions meet counts at most, as a multiple of the way
/// back from the rim. (Longer, a strip that goes round a hull's round edge would stand out over it.)
const BULGE: f64 = 1.25;
/// The least two neighboring points of a row may be apart in a fan (sections sharing a trim point): a quarter over the
/// sliver line, 0.0125 ft, about 4 mm. A triangle on a shorter side would be a sliver wherever its other sides are ten
/// times as long.
///.
const FAN_STEP_FT: f64 = 1.25 * SNAP_FT;
/// The most corners left square one at a time (each the fanned corner nearest a refusal's place) before the whole join
/// is built square: each is a trim and a strip built again on the same union.
///.
const MAX_SQUARE_ROUNDS: usize = 8;
/// How far from a refusal's place a fanned corner may be, in radii, and still be the corner to leave square. A place
/// read from a refusal's text is to a tenth of a foot, so the reach is never under 0.15 ft.
///.
const SQUARE_REACH_RADII: f64 = 3.0;
/// The deepest a corner left square beside fanned ones may be cut, as a percentage of the radius off the round fillet:
/// 30. A square cut across a right-angle corner is 10 to 25 %; deeper than this the stations beside the corner stand
/// too far apart, and the join is built with every station square instead.
///.
const PARTIAL_CUT_PCT: f64 = 30.0;

/// How many times a fillet is tried again with less room where it was refused, before that refusal stands: each is a trim
/// and a strip built again on the same union.
const NARROW_ROUNDS: usize = 32;
/// The same for a rim of one solid, which can be as long as a ship: its work ends it sooner (NARROW_WORK).
const RIM_ROUNDS: usize = 64;
/// The least share of the joins' length a narrowed fillet rounds: with less of it the refusal says more.
const LEAST_ROUNDED: f64 = 0.5;

/// How many steps a section takes where the most any turns is `turn` radians.
pub(crate) fn steps_of(segments: Option<f64>, turn: f64) -> f64 {
    segments.unwrap_or_else(|| js_max(MIN_SEGMENTS, ((turn * 180.0) / PI / STEP_DEG - 1e-9).ceil()))
}

/// The angle whose cosine is x, held to -1 to 1.
fn angle_of(x: f64) -> f64 {
    acos(js_max(-1.0, js_min(1.0, x)))
}

/// The last place a refusal's text names, "(x, y, z)" in feet as `at` writes one, or None when it names none.
pub(crate) fn place_in(text: &str) -> Option<Vec3> {
    let number = |s: &str| -> Option<f64> {
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let bare = s.strip_prefix('-').unwrap_or(s);
        let ok = bare.split_once('.').map_or(digits(bare), |(a, b)| digits(a) && digits(b));
        ok.then(|| parse_js_number(s))
    };
    text.rmatch_indices('(').find_map(|(i, _)| {
        let rest = &text[i + 1..];
        let mut l = rest[..rest.find(')')?].split(", ").map(number);
        let p = [l.next()??, l.next()??, l.next()??];
        l.next().is_none().then_some(p)
    })
}

/// Why a refusal may name another radius.
#[derive(Clone, Copy, PartialEq)]
enum RadiusKind {
    Bend,
    Collides,
    Joint,
}

/// A refusal of the strip: one whose advice names another radius when one builds (fillet_faces words it), or any other.
enum NoStrip {
    Radius(RadiusKind, Vec3),
    Stop(Stop),
}

impl NoStrip {
    /// The place it names.
    fn place(self) -> Option<Vec3> {
        match self {
            NoStrip::Radius(_, p) => Some(p),
            NoStrip::Stop(e) => place_in(&SohError::from(e).message),
        }
    }
}

impl From<SohError> for NoStrip {
    fn from(e: SohError) -> Self {
        NoStrip::Stop(e.into())
    }
}

impl From<Stop> for NoStrip {
    fn from(e: Stop) -> Self {
        NoStrip::Stop(e)
    }
}

/// Joins `row` to `loop` with triangles (a contour tiling: Christiansen and Sederberg's shorter diagonals, chosen over
/// the whole of each span as Fuchs, Kedem and Uselton choose them). Both are closed and run the same way round. `pairs`
/// are matched points, [index in row, index in loop], in order round both, the first [0, 0] (which is all of them when
/// none are given): each pair's two points are always joined, and the tiling between one pair and the next is worked out
/// by itself, so it can't drift from one pair to another where points bunch. Neighboring pairs may share a point on one
/// side. Every point of both is used, each edge of both is an edge of exactly one triangle, so the result shares every
/// point of each and leaves no T-junction. A triangle with two corners at one place is left out (where the two share a
/// point). The triangles all face one way: the way their corners' normals point, taken over the whole zip. Each gets a
/// copy of `attr`.
///
/// Between two pairs the tiling is the one with no triangle facing the wrong way, then the fewest slivers (as face_faults
/// counts them), then the least total length of diagonals. Where points bunch on one side a sliver can't be helped, and
/// is left for the caller's fault scan.
///
/// Where the loop juts out away from the row (a trim line taken through a face's corner, Task 22's follow_tips), a row
/// point can see the jutting point almost in line with its neighbor, or past it, and every tiling has a sliver or a
/// triangle facing the wrong way there. Such a point is closed off first by one triangle with its two neighbors (on the
/// far side of their line from the row, in the band the loop bounds), and the tiling runs along that line instead. Only
/// a point of a bad triangle, and only where its own triangle is sound and faces the right way.
///
/// Refuses (`what` first): a row or loop of fewer than 3 points; pairs out of order; and two rows that can't be joined
/// without a triangle folding over, naming the place.
pub fn zip_loop(row: &[Corner], loop_: &[Corner], attr: &[u8], what: &str, pairs: Option<&[[u32; 2]]>) -> Result<Vec<Poly>, SohError> {
    if row.len() < 3 || loop_.len() < 3 {
        return Err(SohError::new(format!("{what}: a closed row needs at least 3 points, got {}", row.len().min(loop_.len()))));
    }
    let given: Vec<[usize; 2]> = pairs.unwrap_or(&[[0, 0]]).iter().map(|p| p.map(|x| x as usize)).collect();
    let ordered = given.windows(2).all(|p| p[1][0] >= p[0][0] && p[1][1] >= p[0][1]);
    if given.first() != Some(&[0, 0]) || !ordered || given.iter().any(|p| p[0] >= row.len() || p[1] >= loop_.len()) {
        return Err(SohError::new(format!("{what}: the matched points must be [row index, loop index] pairs in order round both, starting with [0, 0]")));
    }
    let cs: Vec<Corner> = row.iter().chain(loop_).cloned().collect();
    let (r, l) = (row.len(), loop_.len());
    let pairs: Vec<[usize; 2]> = given.into_iter().chain([[r, l]]).collect();
    let z = zip(&cs, &(0..r).chain([0]).collect::<Vec<_>>(), &(r..r + l).chain([r]).collect::<Vec<_>>(), &pairs, None);
    if let Some(folded) = z.folded {
        let mid = center(&folded.map(|c| cs[c].pos));
        return Err(SohError::new(format!("{what}: the two rows can't be joined at {} without a triangle folding over; move the points apart there, or match the rows at more points", at(&mid))));
    }
    Ok(faced(&z.tris, z.want).into_iter().map(|t| Poly { corners: t.iter().map(|c| cs[*c].clone()).collect(), attr: attr.to_vec() }).collect())
}

/// A triangle of the strip, by its corners' numbers in a list of corners.
pub(crate) type Three = [usize; 3];

/// The way a triangle faces against its corners' normals: 1, -1, or 0 for none.
fn side_of(cs: &[Corner], t: &Three) -> f64 {
    let [a, b, c] = t.map(|i| &cs[i]);
    js_sign(dot(&newell(&[a.pos, b.pos, c.pos]), &add(&add(&a.normal, &b.normal), &c.normal)))
}

/// Whether a triangle is a sliver as face_faults counts one.
fn thin(cs: &[Corner], t: &Three) -> bool {
    let [a, b, c] = t.map(|i| cs[i].pos);
    let longest = js_max(js_max(distance(&b, &a), distance(&c, &b)), distance(&a, &c));
    is_sliver(len(&cross(&sub(&b, &a), &sub(&c, &a))) / longest, longest)
}

/// The tiling of two runs whose first points match and whose last points match (a closed one has its first point again
/// at its end): its triangles, each as row point, loop point, then the next point of whichever it advanced along. None
/// with two corners at one place. Of all the ways to advance along the two together, the one with (given `want`) the
/// fewest triangles not facing `want`, then the fewest slivers, then the least total length of diagonals; the loop
/// first where two ways are as good.
pub(crate) fn tile(cs: &[Corner], row: &[usize], loop_: &[usize], want: f64) -> Vec<Three> {
    let (r, l) = (row.len(), loop_.len());
    let same = |p: usize, q: usize| distance(&cs[p].pos, &cs[q].pos) <= FUZZ;
    let nothing = |t: &Three| same(t[0], t[1]) || same(t[1], t[2]) || same(t[0], t[2]);
    // A step's triangle and what it costs: [facing wrong, a sliver, its diagonal's length].
    let cost = |t: &Three, diagonal: f64| -> [f64; 3] {
        if nothing(t) {
            return [0.0; 3];
        }
        [f64::from(u8::from(want != 0.0 && side_of(cs, t) != want)), f64::from(u8::from(thin(cs, t))), diagonal]
    };
    // best[x * l + y]: the least cost from (x, y) to the end, and whether its first step is along the loop.
    let mut best = vec![[0.0; 3]; r * l];
    let mut down = vec![false; r * l];
    for x in (0..r).rev() {
        for y in (0..l).rev() {
            if x == r - 1 && y == l - 1 {
                continue;
            }
            let mut pick: Option<[f64; 3]> = None;
            let mut by_loop = false;
            for d in [true, false] {
                if if d { y + 1 >= l } else { x + 1 >= r } {
                    continue;
                }
                let (c, o) = if d {
                    (cost(&[row[x], loop_[y], loop_[y + 1]], distance(&cs[row[x]].pos, &cs[loop_[y + 1]].pos)), x * l + y + 1)
                } else {
                    (cost(&[row[x], loop_[y], row[x + 1]], distance(&cs[row[x + 1]].pos, &cs[loop_[y]].pos)), (x + 1) * l + y)
                };
                let b = best[o];
                let sum = [c[0] + b[0], c[1] + b[1], c[2] + b[2]];
                if pick.is_none_or(|p| sum[0] < p[0] || (sum[0] == p[0] && (sum[1] < p[1] || (sum[1] == p[1] && sum[2] < p[2])))) {
                    pick = Some(sum);
                    by_loop = d;
                }
            }
            best[x * l + y] = pick.unwrap_or_default();
            down[x * l + y] = by_loop;
        }
    }
    let mut out = vec![];
    let (mut x, mut y) = (0, 0);
    while x + 1 < r || y + 1 < l {
        let d = down[x * l + y];
        let t = [row[x], loop_[y], if d { loop_[y + 1] } else { row[x + 1] }];
        if !nothing(&t) {
            out.push(t);
        }
        if d {
            y += 1;
        } else {
            x += 1;
        }
    }
    out
}

/// tile, with jutting loop points closed off where a triangle is a sliver or doesn't face `want` (see zip_loop), as long
/// as that leaves fewer triangles facing the wrong way, or as many and fewer slivers. The run's ends stay.
fn tile_span(cs: &[Corner], row: &[usize], loop_: &[usize], want: f64) -> Vec<Three> {
    let bad = |t: &Three| thin(cs, t) || side_of(cs, t) != want;
    // How bad a tiling is: triangles facing wrong, then slivers.
    let score = |ears: &[Three], tris: &[Three]| -> (usize, usize) {
        let all = || ears.iter().chain(tris);
        (all().filter(|t| side_of(cs, t) != want).count(), all().filter(|t| thin(cs, t)).count())
    };
    let mut run = loop_.to_vec();
    let mut ears: Vec<Three> = vec![];
    let mut tris = tile(cs, row, &run, want);
    loop {
        let now = score(&ears, &tris);
        // A point of a bad triangle, with its triangle with its neighbors as (point, next, previous): the tiling's triangle on
        // their line runs previous to next, so this one faces the same way when the point is on the far side of that line from
        // the row.
        let mut tried: HashSet<usize> = HashSet::new();
        let mut better: Option<(usize, Vec<Three>)> = None;
        'tries: for t in tris.iter().filter(|t| bad(t)) {
            for c in t {
                let Some(i) = run.iter().position(|x| x == c).filter(|i| *i > 0 && i + 1 < run.len()) else { continue };
                if !tried.insert(i) {
                    continue;
                }
                let ear = [run[i], run[i + 1], run[i - 1]];
                if bad(&ear) {
                    continue;
                }
                let mut run2 = run.clone();
                run2.remove(i);
                let tris2 = tile(cs, row, &run2, want);
                ears.push(ear);
                if score(&ears, &tris2) < now {
                    better = Some((i, tris2));
                    break 'tries;
                }
                ears.pop();
            }
        }
        let Some((i, next)) = better else {
            ears.extend(tris);
            return ears;
        };
        run.remove(i);
        tris = next;
    }
}

/// A zipped strip: its triangles, the way they should face, and the first that doesn't face that way, if any.
struct Zipped {
    tris: Vec<Three>,
    want: f64,
    folded: Option<Three>,
}

/// The zipper on two runs (zip_loop's, each with its first point again at its end, or two open runs whose ends match) and
/// their matched pairs, the first [0, 0] and the last both ends. The triangles face `want`, or the way most of the plain
/// tiling's do.
fn zip(cs: &[Corner], row: &[usize], loop_: &[usize], pairs: &[[usize; 2]], want: Option<f64>) -> Zipped {
    let spans: Vec<(&[usize], &[usize])> = pairs.windows(2).map(|p| (&row[p[0][0]..=p[1][0]], &loop_[p[0][1]..=p[1][1]])).collect();
    let want = want.unwrap_or_else(|| {
        let s = spans.iter().flat_map(|(x, y)| tile(cs, x, y, 0.0)).fold(0.0, |s, t| s + side_of(cs, &t));
        if s >= 0.0 { 1.0 } else { -1.0 }
    });
    let tris: Vec<Three> = spans.iter().flat_map(|(x, y)| tile_span(cs, x, y, want)).collect();
    let folded = tris.iter().copied().find(|t| side_of(cs, t) != want);
    Zipped { tris, want, folded }
}

/// Triangles all facing `want` against their corners' normals.
fn faced(tris: &[Three], want: f64) -> Vec<Vec<usize>> {
    tris.iter().map(|t| if want >= 0.0 { t.to_vec() } else { vec![t[0], t[2], t[1]] }).collect()
}

/// What `blend` built: the solid, each join's strip as triangles, and each join's flats: how far a step of its sections
/// stands off the arc at its middle, as a share of the step's radius.
struct Blended {
    faces: Arc<Mesh>,
    /// Which face is the strips' first: they come last.
    from: u32,
    strips: Vec<Vec<Tri>>,
    flats: Vec<f64>,
}

/// 0.8, 0.6 and 0.4 times a radius, each rounded up to a thousandth of a foot.
fn smaller(radius: f64) -> [f64; 3] {
    [0.8, 0.6, 0.4].map(|x| (radius * x * 1000.0).ceil() / 1000.0)
}

fn listed(tries: &[f64; 3]) -> String {
    format!("{}, {} and {}", ft_text(tries[0]), ft_text(tries[1]), ft_text(tries[2]))
}

/// Whether a radius passes the full trim + blend pipeline on `u` (matching `build_on_joined(...).is_ok()`).
fn can_build_joined(u: &Joined, radius: f64, o: &FilletOptions, what: &str) -> bool {
    let o_r = FilletOptions { radius: FilletRadius::Fixed(radius), ..o.clone() };
    let try_with = |thin: &ThinWays| -> bool {
        trim_union_by(u, radius, what, None, Placement::Corners, &SquaredCorners::none(), thin).ok().is_some_and(|t| blend(&t, &o_r, what, thin).is_ok())
            || trim_union_by(u, radius, what, None, Placement::Square, &SquaredCorners::none(), thin).ok().is_some_and(|t| blend(&t, &o_r, what, thin).is_ok())
    };
    let thin = ThinWays::default();
    if try_with(&thin) {
        return true;
    }
    thin.stopped.get() && try_with(&ThinWays { on: true, ..thin })
}

/// The fillet at one radius on an already-computed union `u`: on the trim with fans at the seam's corners where that builds, else on the one with every
/// station square to the seam. `try_radii` false for a try of another radius: its refusals name none (builds_hint).
/// Where that is refused, and a thin triangle that is no fault by the flat face it lies in stopped one of the ways, all are
/// tried again with those let through; if that fails too, the first refusal stands.
fn build_on_joined(u: &Joined, radius: f64, o: &FilletOptions, what: &str, try_radii: bool) -> Result<(Blended, Trimmed), NoStrip> {
    let thin = ThinWays::default();
    build_by_joined(u, radius, o, what, try_radii, &thin).or_else(|e| {
        if !thin.stopped.get() {
            return Err(e);
        }
        build_by_joined(u, radius, o, what, false, &ThinWays { on: true, ..thin }).map_err(|_| e)
    })
}

fn build_by_joined(u: &Joined, radius: f64, o: &FilletOptions, what: &str, try_radii: bool, thin: &ThinWays) -> Result<(Blended, Trimmed), NoStrip> {
    // With fans at every corner first; where that is refused (by the trim or by the strip), with every station square to the
    // seam, or that placement's refusal.
    if let Ok(t) = trim_union_by(u, radius, what, None, Placement::Corners, &SquaredCorners::none(), thin) {
        if let Ok(made) = blend(&t, o, what, thin) {
            return Ok((made, t));
        }
    }
    // Pass a full trim+blend verifier so any fallback radius suggested by trim is guaranteed to build when retried.
    let full_builds = |r: f64| can_build_joined(u, r, o, what);
    let sq = trim_union_by(u, radius, what, try_radii.then_some(&full_builds as &dyn Fn(f64) -> bool), Placement::Square, &SquaredCorners::none(), thin)?;
    let square = blend(&sq, o, what, thin)?;
    // The join builds square. Now fewer corners are cut where that builds too. A corner left square beside fanned ones can be
    // cut deeper than the square placement cuts it (the stations either side stand further apart): past PARTIAL_CUT_PCT the
    // square placement's strip is the one kept.
    Ok(match partly_fanned(u, radius, o, what, thin) {
        Some((made, t, worst)) if !(worst > PARTIAL_CUT_PCT) => (made, t),
        _ => (square, sq),
    })
}

/// The fillet with fans at as many corners as builds: first every corner whose fan runs into a neighbor's takes one station,
/// then, a round at a time, the fanned corner nearest the place the refusal names is left square and the rest keep their
/// fans, so one bad corner doesn't cost the others their round fillet. With how deep the worst of those left square is cut
/// (percent_off).
fn partly_fanned(u: &Joined, radius: f64, o: &FilletOptions, what: &str, thin: &ThinWays) -> Option<(Blended, Trimmed, f64)> {
    let mut keys: JsSet<String> = JsSet::new();
    for _ in 0..=MAX_SQUARE_ROUNDS {
        let (fanned, refused): (Vec<(String, Vec3)>, NoStrip) = match trim_union_by(u, radius, what, None, Placement::Corners, &SquaredCorners { keys: keys.clone(), crowded: true }, thin) {
            Ok(t) => match blend(&t, o, what, thin) {
                Ok(made) => {
                    let mut worst = 0.0;
                    for (j, strip) in t.joins.iter().zip(&made.strips) {
                        for c in j.corners.iter().filter(|c| !c.fanned) {
                            worst = js_max(worst, percent_off(c, strip, radius));
                        }
                    }
                    return Some((made, t, worst));
                }
                Err(e) => {
                    let fanned = t.joins.iter().enumerate().flat_map(|(ji, j)| j.corners.iter().filter(|c| c.fanned).map(move |c| (corner_key(ji as u32, c.index), c.at))).collect();
                    (fanned, e)
                }
            },
            Err(Stop::Caught(c)) => match *c {
                Caught::Fan { said, fanned } => (fanned, said.into()),
                c => (vec![], Stop::from(c).into()),
            },
            Err(e) => (vec![], e.into()),
        };
        let place = refused.place();
        let mut near: Option<(String, f64)> = None;
        for (key, p) in fanned {
            let d = place.map_or(f64::INFINITY, |w| distance(&p, &w));
            if d <= js_max(SQUARE_REACH_RADII * radius, 0.15) && near.as_ref().is_none_or(|n| d < n.1) {
                near = Some((key, d));
            }
        }
        keys.add(near?.0);
    }
    None
}

/// What the radius still rounds of a join that refuses it and every smaller one: all of it, where only the fans at some
/// corners stood in the way; else what `narrowed` can.
fn round_what_fits(u: &Joined, radius: f64, o: &FilletOptions, what: &str) -> Option<(Blended, Trimmed, Option<Told>)> {
    for on in [false, true] {
        // A strip that steps over a long stretch where no station could be walked is a flat piece there, not a round one.
        let whole = |x: &(Blended, Trimmed, f64)| !(x.2 > PARTIAL_CUT_PCT) && !steps_over(&x.1, radius);
        if let Some((made, t, _)) = partly_fanned(u, radius, o, what, &ThinWays { on, ..ThinWays::default() }).filter(whole) {
            return Some((made, t, None));
        }
    }
    narrowed(u, radius, o, what, &|_| None).map(|(made, t, told)| (made, t, Some(told)))
}

/// Whether two neighboring stations of a trim are more than the radius apart on both shells.
fn steps_over(t: &Trimmed, radius: f64) -> bool {
    let apart = |a: u32, b: u32| distance(&t.mesh.pos[a as usize], &t.mesh.pos[b as usize]);
    t.joins.iter().any(|j| {
        let n = j.stations.len();
        (0..n).any(|i| {
            let (s, e) = (&j.stations[i], &j.stations[(i + 1) % n]);
            js_min(apart(s.a, e.a), apart(s.b, e.b)) > radius
        })
    })
}

/// The fillet narrowed where the join has no room for the radius (fillet_trim/narrow.rs): tried again with less room
/// wherever it is refused, up to NARROW_ROUNDS times; `fold` gives the place of a fault in what was built, which is a refusal too.
/// None where that rounds less than LEAST_ROUNDED of the joins.
fn narrowed(u: &Joined, radius: f64, o: &FilletOptions, what: &str, fold: &dyn Fn(&Arc<Mesh>) -> Option<Vec3>) -> Option<(Blended, Trimmed, Told)> {
    let thin = ThinWays { on: true, ..ThinWays::default() };
    let mut n = Narrowing::new(u, radius, o.segments, what);
    for _ in 0..if u.is_rim() { RIM_ROUNDS } else { NARROW_ROUNDS } {
        if u.spent() {
            break;
        }
        let place = match n.trim(&thin) {
            Ok(t) => match blend(&t, o, what, &thin) {
                Ok(made) => match fold(&made.faces) {
                    Some(p) => p,
                    None => return (n.told.rounded >= LEAST_ROUNDED * n.told.length).then(|| (made, t, n.told.clone())),
                },
                Err(e) => e.place()?,
            },
            Err(e) => NoStrip::from(e).place()?,
        };
        if !n.narrow_at(&place) {
            return None;
        }
    }
    None
}

/// A rim of one solid (Joined::of_rim) rounded in `segments` steps over whatever surface lies beside it, each side cut back
/// `width`: narrower where it has no room, down to nothing where it has none. None where less than half of the rim can be
/// rounded. A `flat` strip is lit as it lies. The strip's faces come last. `fold`: as `narrowed` has it.
pub(crate) fn round_rim(u: &Joined, width: f64, segments: f64, flat: bool, what: &str, fold: &dyn Fn(&Arc<Mesh>) -> Option<Vec3>) -> Option<(Arc<Mesh>, Told)> {
    let o = FilletOptions { radius: FilletRadius::Fixed(width), segments: Some(segments), paint: None };
    let (made, _, told) = narrowed(u, width, &o, what, fold)?;
    let faces = if flat {
        let strip = part_of(&made.faces, made.from..made.faces.faces());
        joined_faces(&part_of(&made.faces, 0..made.from), &[flat_normals(&strip)])
    } else {
        made.faces
    };
    Some((faces, told))
}

/// Whether a refusal tells of a radius that would do: one that was built ("a radius of 0.361 ft builds"), or the
/// least that is wide enough.
fn names_a_radius(said: &str) -> bool {
    [" ft builds", " ft, which builds", "use a radius of "].iter().any(|x| said.contains(x))
}

/// The fillet of `opts.radius` between closed shells `a` and `b`, as one closed solid: fillet_trim's trimmed union (open
/// along each join's two trim loops) and a blend strip across each join, and how many joins (seams) were filleted.
///
/// At each station a section runs from the trim point on A to the one on B, leaving each along its direction
/// (arc_section: the circular arc of that chord and turn), in the plane the file comment gives. Where the trim points are
/// the ball's contacts (shells flat out to the setback) that arc is the radius exactly; where a shell bends within the
/// setback it is the arc through the trim points, off the radius by as much as they are off the contacts. Each section
/// has `opts.segments` steps, or by default enough that none turns more than STEP_DEG (MIN_SEGMENTS at least), the same
/// at every station of a join. The sections' inner points are rows along the seam, joined station to station as quads
/// (two triangles where bent); the first and last rows are zipped to the trim loops (zip_loop's zipper, matched at every
/// station), which hold the stations' points and every crossing the imprint added.
///
/// Round a corner of the seam, neighboring stations share a trim point on one shell (fillet_trim), and their sections
/// fan out from it. Near that point the rows' points crowd together, so each row keeps only the stations whose points
/// on it are FAN_STEP_FT or more apart (the fan's first and last always), fewer row by row towards the shared point, and
/// the rows there are zipped to each other as they are to the loops.
///
/// Inner corners take the section's own normal, in its plane and square to the arc (the rolling ball's, whose surface
/// touches the ball along that arc). Border corners keep the shells' normals at the loop points, so the light runs on
/// across the trim line, where those are within SMOOTH_CREASE_DEG of the strip's own; elsewhere (a trim line along a
/// convex edge of a shell) they take the strip's, and crease. A fan's apex takes, in each triangle at it, the strip's
/// normal for that triangle's own stations. A strip corner the stale check calls stale (where the strip folds) takes
/// the check's own average, and so do the shell's corners that share its normal, where the shell is lit smooth
/// (fit_normals).
/// UV: across the strip from 0 at A to 1 at B, along it from 0 at the first station round to 1.
/// Paint (`opts.paint`): each station takes the attribute block and trailer of the shell triangle next to its trim point,
/// on the trim line's edge from that point towards the next station; the strip from a station to the next takes that
/// station's, so a shell of several paints carries them into the strip. 'a' (the default) takes A's, 'b' takes B's, and
/// 'split' takes A's on the half of each section next to A and B's on the rest (an odd middle step goes with A).
///
/// Refuses (`what` first): anything fillet_trim refuses; a section that doesn't lie in its plane (a fault); a trim line
/// that stalls or turns back between two stations, or a section behind the plane of the one before inside the corner
/// that one rounds (see the bend in blend), "the fillet's radius is too large for the bend in the join"; a strip
/// triangle that meets a triangle of the rest of the solid (or of another join's strip) it shares no corner with, "the
/// fillet runs into the part"; a strip that can't be joined to a trim line without a sliver, a collapsed triangle or a
/// triangle folded over (a trim line that passes too near a corner of a face), "the fillet can't be joined cleanly";
/// and an open edge or T-junction in the result (a fault). The first three name another radius (0.8, 0.6 or 0.4 times
/// this one) only when it has been built, and say what was tried and what to move when none does.
///
/// Square corners. The strip is built on fillet_trim's trim with fans at the corners the ball turns about. Where the
/// imprint refuses that trim, or the strip on it is refused, the strip is built on the trim with every station square
/// to the seam, which cuts straight across every such corner; where that is refused too, so is the fillet. Where it
/// builds, fewer corners are cut if that builds as well: first every corner whose fan runs into a neighbor's takes one
/// station at the middle of its turn (the row of small turns at a rounded part's corner is rounded as one turn;
/// fillet_trim's SquaredCorners), then, a round at a time and at most MAX_SQUARE_ROUNDS times, the fanned corner
/// nearest the place the refusal names is left square and the rest keep their fans. A strip that leaves a corner cut
/// deeper than PARTIAL_CUT_PCT is not kept: the square placement's is. A fillet with cut corners is built, not refused: what is returned says which
/// placement each join's strip stands on (`joins`), which corners are cut and by how much, measured on the strip built,
/// and `note` tells the user, naming a radius (0.8, 0.6 or 0.4 times this one) only when its strip has been built with
/// round corners, else saying what to move. Those radii are tried only when a corner was cut, never inside another try.
///
/// Narrowed. Where the fillet is refused and the refusal names no radius that builds, what the radius rounds of the join is
/// built all the same (round_what_fits): the strip narrows where there is no room for it, down to nothing where the join
/// meets a hard edge at a slant or turns sharply, and `note` says where. Only where less than half of the join can be rounded
/// does the refusal stand.
pub fn fillet_faces(a: &Arc<Mesh>, b: &Arc<Mesh>, opts: &FilletOptions, what: &str) -> Result<Filleted, Stop> {
    let joined = Joined::union(a, b, opts, what)?;
    let is_max = matches!(opts.radius, FilletRadius::Max);
    let at_radius = |r: f64| FilletOptions { radius: FilletRadius::Fixed(r), ..opts.clone() };
    let largest = match opts.radius {
        FilletRadius::Fixed(r) => Ok(r),
        FilletRadius::Max => search_max_radius(&joined, what, |r| can_build_joined(&joined, r, opts, what)).inspect(|_| joined.give_work(None)),
    };
    let built = largest.and_then(|r| match build_on_joined(&joined, r, &at_radius(r), what, !is_max) {
        Ok((made, trim)) => Ok((r, made, trim, None)),
        Err(e) => Err(refusal(e, &joined, r, &at_radius(r), what)),
    });
    let too_long = joined.spent();
    joined.give_work(Some(NARROW_WORK));
    let (radius, made, trim, told) = match built {
        Ok(built) => built,
        Err(e) => {
            // Refused, and no other radius is known to build: what this one rounds of the join, narrowed where it must be.
            let said = if too_long {
                SohError::new(match opts.radius {
                    FilletRadius::Fixed(r) => format!("{what}: this join is too long and too fine to round at {}, it takes too long to work out; use a larger radius", ft_text(r)),
                    FilletRadius::Max => format!("{what}: this join is too long and too fine to look for its largest radius, it takes too long to work out; give a radius in feet"),
                })
            } else {
                SohError::from(e)
            };
            let radii = match opts.radius {
                _ if names_a_radius(&said.message) => vec![],
                FilletRadius::Fixed(r) => vec![r],
                FilletRadius::Max => roomy_radii(&joined, opts.segments, what),
            };
            let fits = radii.into_iter().find_map(|r| round_what_fits(&joined, r, &at_radius(r), what).map(|(made, trim, told)| (r, made, trim, told)));
            fits.ok_or(said)?
        }
    };
    let resolved = at_radius(radius);
    let joins: Vec<JoinBuilt> = trim
        .joins
        .iter()
        .enumerate()
        .map(|(i, j)| JoinBuilt {
            placement: trim.placement,
            square_corners: j
                .corners
                .iter()
                .filter(|c| !c.fanned)
                .map(|c| JoinBuiltSquareCorner { at: c.at, percent_off: percent_off(c, &made.strips[i], radius) })
                .filter(|c| c.percent_off > 100.0 * made.flats[i] + CUT_PCT)
                .collect(),
        })
        .collect();
    let chosen = is_max.then(|| match &told {
        None => format!("Chose {}, the max safe radius: the largest that builds all round the join.", ft_text(radius)),
        Some(_) => format!("Chose {}: about the largest with room for all of it along half of the join. A larger one can be asked for, and narrows more.", ft_text(radius)),
    });
    let notes: Vec<String> = [chosen, told.as_ref().and_then(|t| narrow_note(t, radius)), square_note(&joins, &joined, &resolved, what)].into_iter().flatten().collect();
    let seams = told.map_or(trim.joins.len(), |t| t.seams);
    Ok(Filleted { faces: made.faces, seams: seams as f64, radius, joins, note: (!notes.is_empty()).then(|| notes.join(" ")) })
}

/// A refusal of the fillet at `radius` as the user gets it: with another radius that builds, where there is one.
fn refusal(e: NoStrip, u: &Joined, radius: f64, o: &FilletOptions, what: &str) -> Stop {
    let (kind, place) = match e {
        NoStrip::Stop(e) => return e,
        NoStrip::Radius(kind, place) => (kind, at(&place)),
    };
    let tries = smaller(radius);
    let found = builds_hint(&tries, &mut |r| can_build_joined(u, *r, o, what), &mut tries.len());
    let list = listed(&tries);
    let named = found.map(ft_text);
    SohError::new(match kind {
        RadiusKind::Bend => {
            let head = format!("{what}: the fillet's radius is too large for the bend in the join at {place}");
            match named {
                Some(named) => format!("{head}; a radius of {named} builds"),
                None => format!("{head}; smaller radii don't build either ({list} tried); move the parts so the join bends less there"),
            }
        }
        RadiusKind::Joint => {
            let head = format!("{what}: the fillet can't be joined cleanly to the surface at {place}, where its trim line passes too near a corner of a face and the triangles between would be slivers or fold over");
            match named {
                Some(named) => format!("{head}; a radius of {named} builds"),
                None => format!("{head}; radii of {list} don't build either; move one of the parts a few centimeters so the join crosses the faces elsewhere"),
            }
        }
        RadiusKind::Collides => {
            let head = format!("{what}: the fillet runs into the part at {place}");
            match named {
                Some(named) => format!("{head}; try a smaller radius: {named} builds"),
                None => format!("{head}, and smaller radii don't clear it either ({list} tried); move the parts so the join is further from it"),
            }
        }
    })
    .into()
}

/// The note for a fillet that narrows (narrow.rs), or None where it has the whole radius all the way.
fn narrow_note(told: &Told, radius: f64) -> Option<String> {
    let ft = |x: f64| format!("{} ft", to_fixed(x, if x < 1.0 { 2 } else { 1 }));
    let mut said: Vec<String> = vec![];
    for (why, words) in [
        (Why::Edge, "where the join runs into an edge"),
        (Why::Bend, "where the join turns too sharply"),
        (Why::Angle, "where the parts meet almost flat or almost shut"),
        (Why::Joint, "where it wouldn't join the surface cleanly"),
    ] {
        let places: Vec<String> = told.gaps.iter().filter(|g| g.2 == why).map(|(p, to, _)| to.map_or(at(p), |q| format!("{} to {}", at(p), at(&q)))).collect();
        if !places.is_empty() {
            said.push(format!("{}, {words}", in_a_row(&places)));
        }
    }
    let mut out: Vec<String> = vec![];
    if !said.is_empty() {
        out.push(format!("The strip narrows to nothing at {}.", said.join("; at ")));
    }
    if let Some((r, p)) = told.least {
        out.push(format!("It narrows to a radius of {} at {}.", ft(r), at(&p)));
    }
    if out.is_empty() {
        return None;
    }
    out.push(format!("{}% of the join has the full {}.", to_fixed((100.0 * told.full / told.length).floor(), 0), ft(radius)));
    Some(out.join(" "))
}

/// The first four of some places, "A, B and C", and how many more there are.
fn in_a_row(places: &[String]) -> String {
    const SHOWN: usize = 4;
    if places.len() > SHOWN {
        return format!("{} and {} more", places[..SHOWN].join(", "), places.len() - SHOWN);
    }
    match places.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => places.concat(),
    }
}

/// What a fillet of `a` and `b` at `opts` will hold at least, found before any strip is built, for a budget check: the
/// triangles of the two shells joined (their union) that the trim can't reach, and the strip's triangles counted from
/// the seams' length. The trim takes the union's triangles off between each seam and its trim lines, and cuts the ones
/// its lines cross, so neither is counted: a triangle is left out when it comes within `reach` of the seam, where reach
/// is twice the widest setback on the seam (radius / tan(theta / 2), theta the angle between the shells at a seam edge,
/// SHUT_DEG at least, as fillet_trim refuses below it), two radii more for the points a fan puts round a corner of the
/// seam, and the most a trim line may be moved to a face's corner (TIP_MOVE_FT). The seam is tested at points at most
/// radius / 2 apart, and reach grows by half that. A join's stations are at most radius / 2 apart along its seam (8 at
/// least), and a station's section has `opts.segments` steps (at least 2 when not given), each two triangles; half of
/// that is taken, since where stations fan round a corner a row keeps fewer of them. Both trim lines and the zips add
/// more, and the triangles the trim cuts leave pieces, so the real count is over this. The parts that don't meet give no
/// strip (fillet_faces refuses that, naming it).
pub fn fillet_floor(a: &Arc<Mesh>, b: &Arc<Mesh>, opts: &FilletOptions, what: &str) -> Result<FilletFloorResult, SohError> {
    let u = boolean_faces(a, b, BooleanMode::Union, &BooleanOptions { what: Some(what.to_owned()), ..BooleanOptions::default() })?;
    let (pos, nrm) = (u.faces.shape.pos.view(), u.faces.nrm.view());
    let tris: Vec<Tri> = pos.tris().map(|t| t.map(|p| *p)).collect();
    let Some(radius) = opts.radius.fixed().filter(|r| *r > 0.0) else {
        return Ok(FilletFloorResult { union: tris.len() as f64, strip: 0.0 });
    };
    // Each union triangle's facing (turned the way its corners' normals point) by its edges, and which shell it is of.
    type Key = [u64; 3];
    let pkey = |p: &Vec3| -> Key { p.map(|x| (x + 0.0).to_bits()) };
    let ekey = |p: &Vec3, q: &Vec3| -> (Key, Key) {
        let (p, q) = (pkey(p), pkey(q));
        if p < q { (p, q) } else { (q, p) }
    };
    let mut on_edge: HashMap<(Key, Key), Vec<(Vec3, Which)>> = HashMap::new();
    for f in 0..u.faces.faces() {
        for ti in u.faces.tris(f) {
            let t = &tris[ti as usize];
            let raw = newell(t);
            if !(len(&raw) > 0.0) {
                continue;
            }
            let [na, nb, nc] = nrm.tri(ti);
            let n = unit(&if dot(&raw, &add(&add(na, nb), nc)) >= 0.0 { raw } else { scale(&raw, -1.0) });
            for k in 0..3 {
                on_edge.entry(ekey(&t[k], &t[(k + 1) % 3])).or_default().push((n, u.origin[f as usize]));
            }
        }
    }
    let shut = (SHUT_DEG * PI) / 180.0;
    let mut setback = 0.0;
    let step = radius / 2.0;
    let mut samples: Vec<Vec3> = vec![];
    let steps = opts.segments.unwrap_or(MIN_SEGMENTS);
    let mut stations = 0.0;
    for s in &u.seams {
        let mut length = 0.0;
        for (i, p) in s.pos.iter().enumerate() {
            let q = &s.pos[(i + 1) % s.pos.len()];
            let l = distance(q, p);
            length += l;
            let on = on_edge.get(&ekey(p, q));
            let of = |w: Which| on.into_iter().flatten().find(|x| x.1 == w).map(|x| x.0);
            let theta = match (of(Which::A), of(Which::B)) {
                (Some(na), Some(nb)) => PI - angle_of(dot(&na, &nb)),
                _ => shut,
            };
            setback = js_max(setback, radius / tan(js_max(theta, shut) / 2.0));
            let parts = js_max(1.0, (l / step).ceil());
            for k in 0..parts as usize {
                samples.push(add(p, &scale(&sub(q, p), k as f64 / parts)));
            }
        }
        stations += js_max(8.0, (length / (radius / 2.0)).ceil());
    }
    let reach = 2.0 * setback + 2.0 * radius + TIP_MOVE_FT + step / 2.0;
    let grid = TriGrid::new(&tris);
    let mut near: HashSet<u32> = HashSet::new();
    for p in &samples {
        for i in grid.near(&p.map(|x| x - reach), &p.map(|x| x + reach)) {
            if !near.contains(&i) && distance(&closest_on_tri(p, &tris[i as usize]), p) <= reach {
                near.insert(i);
            }
        }
    }
    Ok(FilletFloorResult { union: (tris.len() - near.len()) as f64, strip: (steps * stations).floor() })
}

/// The furthest the strip `tris` is from the round fillet at corner `c`, as a percentage of `radius`: over the strip's
/// corners, edge middles and middles, how far each is from the radius off the ball's center path round the corner. Only
/// points nearest a part of the path short of its ends, and within twice the radius of it, are counted (the rest are
/// the strip beside other corners).
fn percent_off(c: &JoinCorner, tris: &[Tri], radius: f64) -> f64 {
    let path = &c.centers;
    let mut worst = 0.0;
    for t in tris {
        let half = |k: usize| scale(&add(&t[k], &t[(k + 1) % 3]), 0.5);
        for p in [t[0], t[1], t[2], half(0), half(1), half(2), center(t)] {
            let mut best = f64::INFINITY;
            let mut end = false;
            for (i, s) in path.windows(2).enumerate() {
                let e = sub(&s[1], &s[0]);
                let l2 = dot(&e, &e);
                let x = if l2 > 0.0 { js_max(0.0, js_min(1.0, dot(&sub(&p, &s[0]), &e) / l2)) } else { 0.0 };
                let d = distance(&p, &add(&s[0], &scale(&e, x)));
                if d < best {
                    best = d;
                    end = (i == 0 && x == 0.0) || (i + 2 == path.len() && x == 1.0);
                }
            }
            if !end && best < 2.0 * radius {
                worst = js_max(worst, (best - radius).abs() / radius);
            }
        }
    }
    parse_js_number(&to_fixed(100.0 * worst, 2))
}

/// The note for corners cut square (see Filleted.note), or None for none. It names the first of 0.8, 0.6 and 0.4 times the
/// radius whose strip builds with round corners (on a trim with fans, which tries no other radius itself): tried only when a
/// corner was cut square, so a fillet that is refused never pays for it.
fn square_note(joins: &[JoinBuilt], u: &Joined, opts: &FilletOptions, what: &str) -> Option<String> {
    let cut: Vec<&JoinBuiltSquareCorner> = joins.iter().flat_map(|j| &j.square_corners).collect();
    if cut.is_empty() {
        return None;
    }
    let place = in_a_row(&cut.iter().map(|c| at(&c.at)).collect::<Vec<_>>());
    let most = cut.iter().map(|c| c.percent_off).fold(f64::NEG_INFINITY, js_max);
    let count = if cut.len() == 1 { "one corner".to_owned() } else { format!("{} corners", cut.len()) };
    let head = format!("The fillet cuts {count} square, at {place}: round ones wouldn't join cleanly to the faces there. The cut is up to {}% of the radius off a round fillet.", to_fixed(most, 1));
    let tries = smaller(opts.radius.fixed().unwrap_or(0.0));
    let thin = ThinWays::default();
    let found = builds_hint(
        &tries,
        &mut |r| {
            let o = FilletOptions { radius: FilletRadius::Fixed(*r), ..opts.clone() };
            trim_union_by(u, *r, what, None, Placement::Corners, &SquaredCorners::none(), &thin).is_ok_and(|t| blend(&t, &o, what, &thin).is_ok())
        },
        &mut tries.len(),
    );
    Some(match found {
        Some(r) => format!("{head} A radius of {} builds them round.", ft_text(r)),
        None => format!("{head} Radii of {} don't build them round either.", listed(&tries)),
    })
}

/// Some faces of a mesh as a mesh of their own.
fn part_of(m: &Arc<Mesh>, faces: Range<u32>) -> Arc<Mesh> {
    let start = &m.shape.topo.start;
    let mut b = MeshBuilder::new((start[faces.end as usize] - start[faces.start as usize]) as usize, faces.len());
    b.copy_faces(m, faces);
    b.finish(Some(m))
}

/// The shell's faces, then each strip's in turn.
fn joined_faces(shell: &Arc<Mesh>, strips: &[Arc<Mesh>]) -> Arc<Mesh> {
    let all = || std::iter::once(shell).chain(strips);
    let mut b = MeshBuilder::new(all().map(|m| m.corners_len() / 3).sum(), all().map(|m| m.faces() as usize).sum());
    for m in all() {
        b.copy_faces(m, 0..m.faces());
    }
    b.finish(Some(shell))
}

/// The shell's and the strips' faces with the strips' stale corners relit: the stale check's own reading
/// (geometry/relight.rs relit_corners) of the shell and the strips together, at the strips' points, so what it calls stale and
/// what it gives a corner are the check's by construction, and a corner it passes keeps its normal. Where the strip folds (a station standing
/// out of line with its neighbors, as round a rounded corner of the seam), a section's own normal can lie far off the
/// triangles round it and light a band across the fillet; it is given the check's fan average there.
///
/// A stale corner is relit with the corners that share its stored normal at its point (within SAME_DEG, as relight
/// groups them): at a trim line, a border corner that stores the shell's normal shares it with the shell's corners
/// there, and the shell's corners take the same joint average, so the light still runs on across the trim line. Where
/// one of those shell corners is on a face lit flat (which relight keeps flat), the shell keeps its normal and the
/// strip's corners there take the strip's own fan average (smooth_normals over the strips alone, split at
/// SMOOTH_CREASE_DEG): the trim line creases there, as at a border corner that keeps the strip's own normal
/// (border_normal in blend). A corner lit from behind is never relit, whatever normal it shares: the check leaves
/// those to the normal-against-facing note. A strip corner still stale after that is given what the check reads then:
/// one whose first average counted the face of a corner lit from behind, which kept its normal and so no longer shares
/// it.
pub fn fit_normals(shell: &Arc<Mesh>, strips: &[Arc<Mesh>]) -> Result<(Arc<Mesh>, Vec<Arc<Mesh>>), SohError> {
    let joined = joined_faces(shell, strips);
    let out = fitted(&joined, shell.faces())?;
    if Arc::ptr_eq(&out, &joined) {
        return Ok((shell.clone(), strips.to_vec()));
    }
    let mut from = shell.faces();
    let back = strips
        .iter()
        .map(|s| {
            from += s.faces();
            part_of(&out, from - s.faces()..from)
        })
        .collect();
    Ok((part_of(&out, 0..shell.faces()), back))
}

/// fit_normals on the shell's faces and the strips' together, the shell's the first `ns`.
fn fitted(joined: &Arc<Mesh>, ns: u32) -> Result<Arc<Mesh>, SohError> {
    // Only the corners at the strips' points are read (the strips' own and the shell's along the trim lines): the rest of the
    // shell is as the parts were given, and reading it would cost as much as the part is large.
    let strip_ids: Vec<u32> = (ns..joined.faces()).collect();
    let n = joined.corners_len() as u32;
    let own_from = if ns < joined.faces() { joined.corners(ns).start } else { n };
    let any_stale = |r: &Relit| (own_from..n).any(|c| r.stale[c as usize]);
    let first = relit_corners(joined, Some(&strip_ids))?;
    if !any_stale(&first) {
        return Ok(joined.clone());
    }
    // Every corner by its point.
    let (pos, nrm) = (joined.shape.pos.view(), joined.nrm.view());
    let mut w = Welder::new();
    let point: Vec<u32> = pos.iter().map(|p| w.id(p)).collect();
    let mut at_point: Vec<Vec<u32>> = vec![vec![]; w.count()];
    for (c, id) in point.iter().enumerate() {
        at_point[*id as usize].push(c as u32);
    }
    let mut face_of = vec![0u32; n as usize];
    for f in 0..joined.faces() {
        face_of[joined.corners(f).start as usize..joined.corners(f).end as usize].fill(f);
    }
    let same = cos((SAME_DEG * PI) / 180.0);
    let mut set: BTreeMap<u32, Vec3> = BTreeMap::new();
    let mut own: Vec<u32> = vec![];
    for c in own_from..n {
        if !first.stale[c as usize] || set.contains_key(&c) {
            continue;
        }
        let nc = game_unit(nrm.at(c));
        let group: Vec<u32> = at_point[point[c as usize] as usize].iter().copied().filter(|g| !first.behind[*g as usize] && dot(&game_unit(nrm.at(*g)), &nc) >= same).collect();
        if group.iter().any(|g| *g < own_from && first.flat[face_of[*g as usize] as usize]) {
            own.extend(group.iter().filter(|g| **g >= own_from));
            own.push(c);
        } else {
            set.extend(group.iter().map(|g| (*g, *first.lit.nrm.view().at(*g))));
        }
    }
    if !own.is_empty() {
        let fan = smooth_normals(&part_of(joined, ns..joined.faces()), &SmoothNormalsOpts { crease_deg: Some(SMOOTH_CREASE_DEG), ..SmoothNormalsOpts::default() })?;
        for c in own {
            set.insert(c, *fan.nrm.view().at(c - own_from));
        }
    }
    let lit = |m: &Arc<Mesh>, set: BTreeMap<u32, Vec3>| -> Arc<Mesh> {
        let mut cols = Columns::of(m);
        cols.nrm = m.nrm.set(set);
        cols.finish(Some(m))
    };
    let out = lit(joined, set);
    // What the check reads now that those corners have changed: a strip corner still stale takes it.
    let second = relit_corners(&out, Some(&strip_ids))?;
    if !any_stale(&second) {
        return Ok(out);
    }
    let again = (own_from..n).filter(|c| second.stale[*c as usize]).map(|c| (c, *second.lit.nrm.view().at(c))).collect();
    Ok(lit(&out, again))
}

/// One station's section: its points (from A to B), the strip's normal at each, and its plane (normal along the seam).
struct Section {
    ps: Vec<Vec3>,
    ns: Vec<Vec3>,
    plane: Vec3,
}

/// The normals of a strip whose stations differ in radius: square to its section and to the way its rows run there, from the
/// station before to the one after, in place of the section's own, which stands square to the seam. A station of a fan
/// (`shared`: two that have a trim point in common) keeps its own, and an end takes those of the section next to it.
fn taper_normals(secs: &mut [Section], beside: &dyn Fn(usize) -> (usize, usize), shared: &dyn Fn(usize, usize) -> bool, is_end: &dyn Fn(usize) -> bool) {
    let slanted = |i: usize| -> Vec<Vec3> {
        let ((h, k), sec) = (beside(i), &secs[i]);
        if is_end(i) || shared(h, i) || shared(i, k) {
            return sec.ns.clone();
        }
        let turn = |(r, own): (usize, &Vec3)| {
            let n = cross(&cross(&sec.plane, own), &sub(&secs[k].ps[r], &secs[h].ps[r]));
            if len(&n) > 0.0 { scale(&unit(&n), if dot(&n, own) < 0.0 { -1.0 } else { 1.0 }) } else { *own }
        };
        sec.ns.iter().enumerate().map(turn).collect()
    };
    let made: Vec<Vec<Vec3>> = (0..secs.len()).map(slanted).collect();
    let last = made.len().saturating_sub(1);
    for (i, sec) in secs.iter_mut().enumerate() {
        let from = if !is_end(i) { i } else if i == 0 { last.min(1) } else { last.saturating_sub(1) };
        sec.ns = made[from].clone();
    }
}

/// A section's points from A to B and its directions there: the round one of that chord and turn (arc_section), or, at a corner
/// of a rim given by width, the round one square to the rim as the plane that halves the turn cuts it (Station.mitred). A strip
/// is a prism from one corner to the next, so there each point is the same mix of the two ways from the edge as square to it.
/// Where the surface bends away within the width, those two ways meet far off or not at all: from BULGE times the way back from the
/// rim on they count as no longer than that, so the section changes evenly along a rim that comes to run beside a round edge.
fn section_of(p: &[Vec3; 2], pl: &Laid, mitred: Option<Mitred>, segments: f64, what: &str) -> Result<(Vec<Vec3>, Vec<Vec3>), SohError> {
    let [pa, pb] = p;
    let ways = [sub(pa, &pl.m), sub(pb, &pl.m)];
    let Some(Mitred { theta, back }) = mitred else {
        let (a, b) = (&pl.d[0], &pl.d[1]);
        return Ok((arc_section(pa, a, pb, b, segments, Some(what))?, arc_tangents(pa, a, pb, b, segments, Some(what))?));
    };
    let long = [0, 1].map(|k| if dot(&ways[k], &pl.d[k]) < 0.0 { len(&ways[k]) } else { f64::INFINITY });
    if (0..2).any(|k| !(long[k] <= BULGE * back[k])) {
        // The handles of the arc that turns as far as the rim's faces do, for two ways of length 1.
        let half = (PI - theta) / 2.0;
        let handle = (4.0 / 3.0) * tan(half / 2.0) / tan(half);
        let h = [0, 1].map(|k| scale(&pl.d[k], handle * js_min(long[k], BULGE * back[k])));
        return section_by_handles(p, &h, segments, what);
    }
    let (c, s) = (cos(theta), sin(theta));
    let (a, b) = ([1.0, 0.0, 0.0], [c, s, 0.0]);
    let (da, db) = ([-1.0, 0.0, 0.0], [-c, -s, 0.0]);
    let mix = |q: &Vec3| {
        let y = q[1] / s;
        add(&scale(&ways[0], q[0] - y * c), &scale(&ways[1], y))
    };
    let mut ps: Vec<Vec3> = arc_section(&a, &da, &b, &db, segments, Some(what))?.iter().map(|q| add(&pl.m, &mix(q))).collect();
    let last = ps.len() - 1;
    (ps[0], ps[last]) = (*pa, *pb);
    Ok((ps, arc_tangents(&a, &da, &b, &db, segments, Some(what))?.iter().map(|q| unit(&mix(q))).collect()))
}

/// A station's plane, the point its directions meet at in it, and those directions laid into it.
#[derive(Clone, Copy)]
struct Laid {
    n: Vec3,
    m: Vec3,
    d: [Vec3; 2],
}

/// The apex of a fan: a corner of a loop that several stations share, with its side, and the shell's one normal there where
/// the shell is lit smooth.
struct Apex {
    side: usize,
    ids: Vec<usize>,
    smooth: Option<Vec3>,
}

/// A row or a loop as a closed run of corners (their numbers), and where the stations are: the stations a row keeps, or each
/// station's place in a loop.
struct RowRun {
    cs: Vec<usize>,
    ids: Vec<usize>,
}

/// A polygon of the strip: its corners' numbers and its paint.
struct Piece {
    corners: Vec<usize>,
    attr: Vec<u8>,
}

/// One join's strip being made.
struct Strip<'a> {
    m: &'a HullMesh,
    what: &'a str,
    n: usize,
    /// Whether it runs from its first station to its last, both of them points on the seam, and not round.
    open: bool,
    /// How many steps a section takes.
    steps: usize,
    secs: Vec<Section>,
    paint: FilletOptionsPaint,
    /// Each station's paint on each shell: an attribute block and a trailer.
    sources: [Vec<(&'a [u8], &'a [u8])>; 2],
    loop_normal: &'a HashMap<u32, Vec3>,
    smooth_at: &'a HashMap<u32, Option<Vec3>>,
    kept: Vec<Vec<bool>>,
    cs: Vec<Corner>,
    /// The stations each corner of the strip stands at or between.
    stations_of: Vec<Vec<usize>>,
    apexes: HashMap<usize, Apex>,
}

impl Strip<'_> {
    /// How many steps there are along it, from station to station.
    fn spans(&self) -> usize {
        if self.open { self.n - 1 } else { self.n }
    }

    fn corner(&mut self, p: &Vec3, normal: &Vec3, u: f64, v: f64, side: usize, station: usize, stations: Vec<usize>) -> usize {
        let extra = self.sources[side][station % self.n].1.to_vec();
        self.cs.push(Corner { pos: *p, uv: [f64::from(v as f32), f64::from(u as f32)], normal: *normal, extra });
        self.stations_of.push(stations);
        self.cs.len() - 1
    }

    /// The side whose paint a section's step k (0 next to A, steps - 1 next to B) takes.
    fn side_of_step(&self, k: usize) -> usize {
        match self.paint {
            FilletOptionsPaint::A => 0,
            FilletOptionsPaint::B => 1,
            FilletOptionsPaint::Split => usize::from(2 * k >= self.steps),
        }
    }

    /// The side whose trailer row k's corners take (0 is A's loop, `steps` is B's): the step's below it, the middle row with A.
    fn side_of_row(&self, k: usize) -> usize {
        match self.paint {
            FilletOptionsPaint::A => 0,
            FilletOptionsPaint::B => 1,
            FilletOptionsPaint::Split => usize::from(2 * k > self.steps),
        }
    }

    /// The strip's own normal at station i's trim point on a side.
    fn own_at(&self, side: usize, i: usize) -> Vec3 {
        self.secs[i % self.n].ns[if side == 0 { 0 } else { self.steps }]
    }

    /// The border's normals. The strip's own normal at a border point is its section's there (at a point of the loop between two
    /// stations, the two stations' turned between by length along the loop). A border corner takes the shell's normal where that
    /// is within SMOOTH_CREASE_DEG of the strip's own, so the light runs on across the trim line, and the strip's own where it
    /// isn't: where the trim line runs along a convex edge of the shell, the strip meets the face beyond it at a crease, and
    /// smoothing across that would light the strip as the face. A point that several stations share (the apex of a fan, on the
    /// edge the ball turns about) has no one normal of the strip's own: each triangle at it has the strip's own normal for its
    /// own stations (by_station below). Where the shell is lit smooth across that edge (its own corners at the point all store
    /// one normal: smooth_at), each triangle takes that normal by the same rule, so the light runs on from the shell over every
    /// triangle of the fan; otherwise each triangle would light by itself there, and the fan would show as creases running out
    /// from the apex of a shell that has none. Where the shell's corners there store different normals (a square post's upright
    /// edge, lit hard), each triangle keeps its own.
    fn border_normal(shell: &Vec3, own: &Vec3) -> Vec3 {
        if dot(&unit(shell), &unit(own)) >= cos((SMOOTH_CREASE_DEG * PI) / 180.0) { *shell } else { *own }
    }

    /// Row k's closed run (station 0 again at its end, with u = 1) of the stations it keeps, k from 1 to steps - 1. An open
    /// strip's ends at its last station.
    fn row_run(&mut self, k: usize) -> RowRun {
        let (n, spans) = (self.n, self.spans());
        let ids: Vec<usize> = (0..n).filter(|i| self.kept[k][*i]).chain((!self.open).then_some(n)).collect();
        let side = self.side_of_row(k);
        let mut cs = vec![];
        for &i in &ids {
            let (p, nrm) = (self.secs[i % n].ps[k], self.secs[i % n].ns[k]);
            cs.push(self.corner(&p, &nrm, i as f64 / spans as f64, k as f64 / self.steps as f64, side, i, vec![i % n]));
        }
        RowRun { cs, ids }
    }

    /// A loop from station 0's point round to it again, u running between the stations' by length along the loop. `ids` has
    /// each station's point. An open strip's line runs from its first station to its last.
    fn loop_run(&mut self, loop_: &[u32], ids: &[u32], side: usize) -> Result<RowRun, SohError> {
        let (n, spans, m) = (self.n, self.spans(), self.m);
        let lost = || SohError::new(format!("{}: the trim line at {} doesn't hold the stations in order; this is a fault in the fillet", self.what, at(&m.pos[ids[0] as usize])));
        let start = loop_.iter().position(|x| *x == ids[0]).ok_or_else(lost)?;
        let run: Vec<u32> = if self.open { loop_[start..].to_vec() } else { loop_[start..].iter().chain(&loop_[..start]).chain([&loop_[start]]).copied().collect() };
        // Each station's place, at or after the one before's (neighbors may share a point).
        let mut places: Vec<usize> = vec![0];
        for id in &ids[1..] {
            let from = places[places.len() - 1];
            places.push(from + run[from..].iter().position(|x| x == id).ok_or_else(lost)?);
        }
        if !self.open {
            places.push(run.len() - 1);
        }
        let (v, row) = if side == 0 { (0.0, 0) } else { (1.0, self.steps) };
        let paint = self.side_of_row(row);
        let long = |q: usize| distance(&m.pos[run[q + 1] as usize], &m.pos[run[q] as usize]);
        let mut out: Vec<usize> = vec![];
        for i in 0..spans {
            let (from, to) = (places[i], places[i + 1]);
            let total = (from..to).fold(0.0, |s, q| s + long(q));
            let mut so = 0.0;
            for q in from..to {
                let u = (i as f64 + so / total) / spans as f64;
                if q == from {
                    out.push(self.at_station(&run, &places, side, paint, q, u, v));
                } else {
                    let f = so / total;
                    let mixed = add(&scale(&self.own_at(side, i), 1.0 - f), &scale(&self.own_at(side, i + 1), f));
                    let own = if len(&mixed) > 0.0 { unit(&mixed) } else { self.own_at(side, i) };
                    let nrm = Self::border_normal(&self.loop_normal[&run[q]], &own);
                    out.push(self.corner(&m.pos[run[q] as usize], &nrm, u, v, paint, i, vec![i, (i + 1) % n]));
                }
                so += long(q);
            }
        }
        out.push(self.at_station(&run, &places, side, paint, if self.open { run.len() - 1 } else { 0 }, 1.0, v));
        Ok(RowRun { cs: out, ids: places })
    }

    /// The corner at a station's point of a loop: the stations standing there (places[x] is q), one or a fan's.
    #[allow(clippy::too_many_arguments)]
    fn at_station(&mut self, run: &[u32], places: &[usize], side: usize, paint: usize, q: usize, u: f64, v: f64) -> usize {
        let here: Vec<usize> = (0..self.n).filter(|x| places[*x] == q).collect();
        let shell = self.loop_normal[&run[q]];
        // Where an open strip ends, both shells meet in the point: neither's normal is the one there.
        let nrm = if self.open && here.len() == 1 && (here[0] == 0 || here[0] + 1 == self.n) {
            self.own_at(side, here[0])
        } else if here.len() == 1 { Self::border_normal(&shell, &self.own_at(side, here[0])) } else { shell };
        let pos = self.m.pos[run[q] as usize];
        let c = self.corner(&pos, &nrm, u, v, paint, here.first().copied().unwrap_or(0), here.clone());
        if here.len() > 1 {
            self.apexes.insert(c, Apex { side, ids: here, smooth: self.smooth_at.get(&run[q]).copied().flatten() });
        }
        c
    }

    /// The stations from the first of `xs` round to the last, the short way round the closed run of n: the run less its
    /// longest gap between two of them.
    fn ends(&self, xs: &[usize]) -> Option<(usize, usize)> {
        let mut o = xs.to_vec();
        o.sort_unstable();
        o.dedup();
        let mut gap_at = o.len().checked_sub(1)?;
        let mut gap = o[0] + self.n - o[gap_at];
        for q in 0..o.len() - 1 {
            if o[q + 1] - o[q] > gap {
                (gap, gap_at) = (o[q + 1] - o[q], q);
            }
        }
        Some((o[(gap_at + 1) % o.len()], o[gap_at]))
    }

    /// The station a strip polygon runs from: the first, the short way round, of those its corners stand at or between, leaving
    /// out a fan's apex where it has other corners (the apex stands at every station of the fan).
    fn station_of(&self, cs: &[usize]) -> usize {
        let own: Vec<usize> = cs.iter().filter(|c| !self.apexes.contains_key(c)).flat_map(|c| self.stations_of[*c].iter().copied()).collect();
        let all = || cs.iter().flat_map(|c| self.stations_of[*c].iter().copied()).collect::<Vec<_>>();
        self.ends(&if own.is_empty() { all() } else { own }).map_or(0, |e| e.0)
    }

    /// Polygons of step k, each painted from its own station.
    fn paint_step(&self, polys: Vec<Vec<usize>>, k: usize) -> Vec<Piece> {
        let side = self.side_of_step(k);
        polys.into_iter().map(|corners| Piece { attr: self.sources[side][self.station_of(&corners)].0.to_vec(), corners }).collect()
    }

    /// Of `ids`, the one nearest round the run to any of `xs` (all of `ids` when `xs` is empty).
    fn nearest(&self, ids: &[usize], xs: &[usize]) -> Vec<usize> {
        let apart = |x: usize| xs.iter().map(|y| x.abs_diff(*y).min(self.n - x.abs_diff(*y))).min();
        if xs.is_empty() {
            return ids.to_vec();
        }
        vec![ids[1..].iter().fold(ids[0], |best, x| if apart(*x) < apart(best) { *x } else { best })]
    }

    /// A border zip's triangles with each fan apex given the strip's own normal for the triangle's own stations: those of the
    /// apex's from the first station the triangle's other corners stand at or between round to the last, or, when that holds
    /// none of them (a triangle beside the fan), the apex's station nearest them: the fan's end on its side. Or the shell's
    /// normal, where the shell is lit smooth at the apex and that is within SMOOTH_CREASE_DEG of the triangle's own (see
    /// border_normal).
    fn by_station(&mut self, mut polys: Vec<Piece>) -> Vec<Piece> {
        for poly in &mut polys {
            let was = poly.corners.clone();
            for (at, c) in was.iter().enumerate() {
                let Some(apex) = self.apexes.get(c) else { continue };
                let near: Vec<usize> = was.iter().filter(|o| *o != c).flat_map(|o| self.stations_of[*o].iter().copied()).collect();
                let within = |x: &usize| match self.ends(&near) {
                    None => false,
                    Some((lo, hi)) if lo <= hi => *x >= lo && *x <= hi,
                    Some((lo, hi)) => *x >= lo || *x <= hi,
                };
                let mut ids: Vec<usize> = apex.ids.iter().copied().filter(within).collect();
                if ids.is_empty() {
                    ids = self.nearest(&apex.ids, &near);
                }
                let sum = ids.iter().fold([0.0; 3], |acc, x| add(&acc, &self.own_at(apex.side, *x)));
                let own = if len(&sum) > 0.0 { unit(&sum) } else { self.cs[*c].normal };
                let normal = apex.smooth.map_or(own, |s| Self::border_normal(&s, &own));
                self.cs.push(Corner { normal, ..self.cs[*c].clone() });
                self.stations_of.push(vec![]);
                poly.corners[at] = self.cs.len() - 1;
            }
        }
        polys
    }

    /// The zipper between two runs matched at `pairs`, step k of the sections; a triangle folded over is a joint that can't be
    /// made.
    fn zipped(&self, k: usize, r: &[usize], l: &[usize], pairs: &[[usize; 2]], want: Option<f64>) -> Result<Vec<Piece>, NoStrip> {
        let z = zip(&self.cs, r, l, pairs, want);
        if let Some(t) = z.folded {
            return Err(NoStrip::Radius(RadiusKind::Joint, center(&t.map(|c| self.cs[c].pos))));
        }
        Ok(self.paint_step(faced(&z.tris, z.want), k))
    }

    /// The strip's polygons between its two loops.
    fn polys(&mut self, a: &RowRun, b: &RowRun) -> Result<Vec<Poly>, NoStrip> {
        let steps = self.steps;
        let mut polys: Vec<Piece> = vec![];
        // Each border zipped to its loop, matched at every station its row keeps: a station's row point and trim point are
        // always joined, so the tiling can't drift from one station to another where the loop's points bunch.
        if steps == 1 {
            let pairs: Vec<[usize; 2]> = a.ids.iter().zip(&b.ids).map(|(x, y)| [*x, *y]).collect();
            let z = self.zipped(0, &a.cs, &b.cs, &pairs, None)?;
            polys.extend(self.by_station(z));
        } else {
            let (r1, rs) = (self.row_run(1), self.row_run(steps - 1));
            for (k, r, l) in [(0, r1, a), (steps - 1, rs, b)] {
                let pairs: Vec<[usize; 2]> = r.ids.iter().enumerate().map(|(x, i)| [x, l.ids[*i]]).collect();
                let z = self.zipped(k, &r.cs, &l.cs, &pairs, None)?;
                polys.extend(self.by_station(z));
            }
            // Between two rows: a quad from each station both keep to the next, or a zip where one row keeps more.
            let mut quads: Vec<Piece> = vec![];
            let mut fans: Vec<(usize, Vec<usize>, Vec<usize>)> = vec![];
            for k in 1..steps - 1 {
                let (r0, r1) = (self.row_run(k), self.row_run(k + 1));
                let both: Vec<[usize; 2]> = r0.ids.iter().enumerate().filter_map(|(x, i)| Some([x, r1.ids.iter().position(|j| j == i)?])).collect();
                for p in both.windows(2) {
                    let ([x0, y0], [x1, y1]) = (p[0], p[1]);
                    if x1 == x0 + 1 && y1 == y0 + 1 {
                        let mut quad = vec![r0.cs[x0], r0.cs[x1], r1.cs[y1], r1.cs[y0]];
                        if self.open {
                            // At an end of the strip its two corners are one point.
                            let same = |a: usize, b: usize| distance(&self.cs[a].pos, &self.cs[b].pos) <= FUZZ;
                            if same(quad[1], quad[2]) {
                                quad.remove(2);
                            } else if same(quad[3], quad[0]) {
                                quad.pop();
                            }
                        }
                        quads.extend(self.paint_step(vec![quad], k));
                    } else {
                        fans.push((k, r0.cs[x0..=x1].to_vec(), r1.cs[y0..=y1].to_vec()));
                    }
                }
            }
            // One facing for every quad, from the corners' normals (each zip to a loop faces its own); a zip between two rows
            // faces as the quads do (its triangles run row, next row, row: the other way round from a quad's corners).
            let mut s = 0.0;
            for q in &quads {
                let ps: Vec<Vec3> = q.corners.iter().map(|c| self.cs[*c].pos).collect();
                s += dot(&newell(&ps), &q.corners.iter().fold([0.0; 3], |x, c| add(&x, &self.cs[*c].normal)));
            }
            for (_, r0, r1) in &fans {
                s -= tile(&self.cs, r0, r1, 0.0).iter().fold(0.0, |x, t| x + side_of(&self.cs, t));
            }
            let forward = s >= 0.0;
            for mut q in quads {
                if !forward {
                    q.corners.reverse();
                }
                polys.push(q);
            }
            for (k, r0, r1) in &fans {
                polys.extend(self.zipped(*k, r0, r1, &[[0, 0], [r0.len() - 1, r1.len() - 1]], Some(if forward { -1.0 } else { 1.0 }))?);
            }
        }
        Ok(polys.into_iter().map(|p| Poly { corners: p.corners.iter().map(|c| self.cs[*c].clone()).collect(), attr: p.attr }).collect())
    }
}

/// fillet_faces on a trim: the strips, the checks, and the faces.
fn blend(t: &Trimmed, opts: &FilletOptions, what: &str, ways: &ThinWays) -> Result<Blended, NoStrip> {
    let m = &t.mesh;
    let uses = edge_uses(m);
    // Each loop corner's shell normal: the mean of the corner normals the shell triangles along its two loop edges give it.
    let mut loop_normal: HashMap<u32, Vec3> = HashMap::new();
    for (j, loop_) in t.joins.iter().flat_map(|j| [(j, &j.loop_a), (j, &j.loop_b)]) {
        for (v, w) in j.steps(loop_) {
            let Some([on]) = uses.get(&key_of(v, w)).map(|l| &l[..]) else {
                return Err(SohError::new(format!("{what}: the trim line at {} isn't an open edge of the trimmed part; this is a fault in the fillet", at(&m.pos[v as usize]))).into());
            };
            let tri = &m.tris[*on as usize];
            for id in [v, w] {
                let sum = loop_normal.entry(id).or_insert([0.0; 3]);
                *sum = add(sum, &tri.c[slot(&tri.v, id)].normal);
            }
        }
    }
    loop_normal.values_mut().for_each(|s| *s = game_unit(s));
    // The normal the shell's own corners store at each loop point where they all store one (within SAME_DEG): the shell is lit
    // smooth there, across any edge of it through the point. For the apexes of fans (by_station).
    let mut smooth_at: HashMap<u32, Option<Vec3>> = HashMap::new();
    let same_cos = cos((SAME_DEG * PI) / 180.0);
    for tri in &m.tris {
        for (id, c) in tri.v.iter().zip(&tri.c) {
            if !loop_normal.contains_key(id) {
                continue;
            }
            let lit = Some(c.normal).filter(|n| len(n) > 0.0);
            match smooth_at.get_mut(id) {
                None => drop(smooth_at.insert(*id, lit)),
                Some(had) => *had = had.filter(|h| lit.is_some_and(|n| dot(&unit(h), &unit(&n)) >= same_cos)),
            }
        }
    }

    let mut strips: Vec<Vec<Poly>> = vec![];
    let mut flats: Vec<f64> = vec![];
    for j in &t.joins {
        let n = j.stations.len();
        let open = j.ends.is_some();
        // The stations, from one that shares no trim point with either neighbor: a station of no fan, which every row keeps (the
        // rows are closed runs from the first station). Failing that, one that shares none with the one before.
        let apart = |i: usize, k: usize| j.stations[i].a != j.stations[k % n].a && j.stations[i].b != j.stations[k % n].b;
        let alone = (0..n).find(|i| apart(*i, i + n - 1) && apart(*i, i + 1));
        // An open strip's run from its start.
        let first = if open { 0 } else { alone.or_else(|| (0..n).find(|i| apart(*i, i + n - 1))).unwrap_or(0) };
        let st: Vec<&Station> = j.stations[first..].iter().chain(&j.stations[..first]).collect();
        let mut ids = [st.iter().map(|s| s.a).collect::<Vec<u32>>(), st.iter().map(|s| s.b).collect::<Vec<u32>>()];
        // Each station's trim points.
        let mut p: Vec<[Vec3; 2]> = st.iter().map(|s| [m.pos[s.a as usize], m.pos[s.b as usize]]).collect();
        // ---- each station's plane and its directions laid into it
        let mut planes: Vec<Laid> = st
            .iter()
            .zip(&p)
            .map(|(s, [pa, pb])| {
                let w0 = sub(pa, pb);
                let bb = dot(&s.dir_a, &s.dir_b);
                let den = 1.0 - bb * bb;
                let d = dot(&s.dir_a, &w0);
                let e = dot(&s.dir_b, &w0);
                let sa = (bb * e - d) / den;
                let sb = (e - bb * d) / den;
                let mid = scale(&add(&add(pa, &scale(&s.dir_a, sa)), &add(pb, &scale(&s.dir_b, sb))), 0.5);
                let mut np = cross(&sub(pb, pa), &sub(&mid, pa));
                if !(len(&np) > 0.0) {
                    np = cross(&sub(pb, pa), &add(&s.dir_a, &s.dir_b));
                }
                let np = unit(&np);
                let lay = |x: &Vec3| unit(&sub(x, &scale(&np, dot(x, &np))));
                Laid { n: np, m: mid, d: [lay(&s.dir_a), lay(&s.dir_b)] }
            })
            .collect();
        // Each end of an open strip is a station too, whose section is that point, in the plane of the one next to it.
        if let (Some(ends), Some(from), Some(to)) = (j.ends, planes.first().copied(), planes.last().copied()) {
            let [pf, pt] = ends.map(|e| m.pos[e as usize]);
            for l in &mut ids {
                l.insert(0, ends[0]);
                l.push(ends[1]);
            }
            p.insert(0, [pf; 2]);
            p.push([pt; 2]);
            planes.insert(0, Laid { m: pf, ..from });
            planes.push(Laid { m: pt, ..to });
        }
        let n = p.len();
        let is_end = |i: usize| open && (i == 0 || i + 1 == n);
        // Whether stations i and k have one trim point on that shell.
        let shared = |side: usize, i: usize, k: usize| ids[side][i] == ids[side][k];
        // The station before and the one after; an open strip's end stands for the one it lacks.
        let beside = |i: usize| if open { (i.saturating_sub(1), (i + 1).min(n - 1)) } else { ((i + n - 1) % n, (i + 1) % n) };
        // Along the seam: from the station before to the one after, through the middles of their chords.
        let mid: Vec<Vec3> = p.iter().map(|[a, b]| scale(&add(a, b), 0.5)).collect();
        let along = |i: usize| sub(&mid[beside(i).1], &mid[beside(i).0]);
        let turn = planes.iter().map(|p| angle_of(-dot(&p.d[0], &p.d[1]))).fold(f64::NEG_INFINITY, js_max);
        let segments = steps_of(opts.segments, turn);
        let steps = segments as usize;
        flats.push(1.0 - cos(turn / (2.0 * segments)));
        let mut secs: Vec<Section> = vec![];
        let mut tangents: Vec<Vec<Vec3>> = vec![];
        for (i, pl) in planes.iter().enumerate() {
            let pa = &p[i][0];
            // (An open strip's first station is its end.)
            let mitred = if open { i.checked_sub(1).and_then(|i| st.get(i)) } else { st.get(i) }.and_then(|s| s.mitred);
            let (ps, along_it) = if is_end(i) { (vec![*pa; steps + 1], vec![]) } else { section_of(&p[i], pl, mitred, segments, what)? };
            tangents.push(along_it);
            if let Some(q) = ps.iter().find(|q| !(dot(&sub(q, pa), &pl.n).abs() <= FUZZ)) {
                return Err(SohError::new(format!("{what}: the section at {} doesn't lie in its plane; this is a fault in the fillet", at(q))).into());
            }
            secs.push(Section { ps, ns: vec![], plane: if dot(&pl.n, &along(i)) >= 0.0 { pl.n } else { scale(&pl.n, -1.0) } });
        }
        // ---- which stations each row keeps: all, but in a fan (stations in a row sharing a trim point) only as many as leave its
        // points on the row FAN_STEP_FT or more apart: the fan's first and last and some between at even steps, or, where the
        // first and last are themselves nearer than that, the middle one alone (the first, in a fan that starts at station 0,
        // which every row keeps). The middle one alone, too, on a row where the fan has turned inside out. That happens where the
        // shells meet at less than a right angle: each section then bulges past the shared point before it comes back to it,
        // every section of the fan crosses the others at one point on the way, and past that point the ball's surface is not the
        // fan but the crease where the fillets of the two sides run into each other, which the middle section follows to within
        // the fan's half turn.
        let mut kept: Vec<Vec<bool>> = vec![vec![true; n]; steps + 1];
        for side in [0, 1] {
            let mut i = 0;
            while i < n {
                let mut e = i;
                while e + 1 < n && shared(side, e, e + 1) {
                    e += 1;
                }
                if e > i {
                    for k in 1..steps {
                        let keep = fan_keeps(&mut secs, &p, side, k, i, e);
                        for x in i..=e {
                            if !keep.contains(&x) {
                                kept[k][x] = false;
                            }
                        }
                    }
                }
                i = e + 1;
            }
        }
        // ---- the bend. Each trim line advances along the seam from one station to the next (Chuang, Lin and Hwang's per-side
        // test), by more than the sliver line (SNAP_FT) along the chord between the two sections' middles: a line that stalls or
        // turns back is the inside of a bend about as tight as its setback, where the strip would pinch to a sliver or fold, and
        // is named where it does. (Not a line whose two stations share its point: there the ball turns about that point, round a
        // corner of the seam.) And no point of a section lies on or behind the plane of the one before (ahead_of_plane) inside the
        // corner that one rounds, the triangle of its two trim points and the point where their directions meet (and the same the
        // other way). Only inside it: where the seam goes round the outside of a corner sharper than a right angle, the sections
        // fan out round it, and the next one passes behind the plane of the last on the far side of the corner, crossing nothing.
        // A trim point the two sections share is on both planes. "The one before" is taken row by row: the station before among
        // those the row keeps.
        let in_corner = |q: &Vec3, i: usize| -> bool {
            let [a, b] = &p[i];
            let n2 = &secs[i].plane;
            let x = sub(&sub(q, &scale(n2, dot(&sub(q, a), n2))), a);
            let (u, v) = (sub(&planes[i].m, a), sub(b, a));
            let (uu, uv, vv, xu, xv) = (dot(&u, &u), dot(&u, &v), dot(&v, &v), dot(&x, &u), dot(&x, &v));
            let den = uu * vv - uv * uv;
            if !(den > 0.0) {
                return false;
            }
            let a = (vv * xu - uv * xv) / den;
            let b = (uu * xv - uv * xu) / den;
            let eps = 1e-9;
            a >= -eps && b >= -eps && a + b <= 1.0 + eps
        };
        for i in 0..if open { n - 1 } else { n } {
            let k = (i + 1) % n;
            let chord = sub(&mid[k], &mid[i]);
            for side in [0, 1] {
                if !shared(side, i, k) && !(dot(&sub(&p[k][side], &p[i][side]), &chord) > SNAP_FT * len(&chord)) {
                    return Err(NoStrip::Radius(RadiusKind::Bend, center(&[p[i][side], p[k][side]])));
                }
            }
        }
        for (x, kept) in kept.iter().enumerate() {
            let row: Vec<usize> = (0..n).filter(|i| kept[*i]).collect();
            for (q, &i) in row.iter().enumerate() {
                let k = row[(q + 1) % row.len()];
                if (x == 0 && shared(0, i, k)) || (x == steps && shared(1, i, k)) || k == i || (open && q + 1 == row.len()) {
                    continue;
                }
                let (qi, qk) = (secs[i].ps[x], secs[k].ps[x]);
                if ahead_of_plane(&[qk], &AheadOfPlanePlane { point: p[i][0], normal: secs[i].plane }).is_some() && in_corner(&qk, i) {
                    return Err(NoStrip::Radius(RadiusKind::Bend, qk));
                }
                if ahead_of_plane(&[qi], &AheadOfPlanePlane { point: p[k][0], normal: scale(&secs[k].plane, -1.0) }).is_some() && in_corner(&qi, k) {
                    return Err(NoStrip::Radius(RadiusKind::Bend, qi));
                }
            }
        }
        // ---- the strip's normals: in the section's plane and square to the arc (its tangent crossed with the plane's normal),
        // facing as the shell at A does
        for (i, sec) in secs.iter_mut().enumerate().filter(|(i, _)| !is_end(*i)) {
            let raw: Vec<Vec3> = tangents[i].iter().map(|tg| cross(tg, &sec.plane)).collect();
            let sign = if dot(&raw[0], &loop_normal[&ids[0][i]]) >= 0.0 { 1.0 } else { -1.0 };
            sec.ns = raw.iter().map(|x| scale(&unit(x), sign)).collect();
        }
        if j.tapered {
            taper_normals(&mut secs, &beside, &|i, k| [0, 1].iter().any(|s| shared(*s, i, k)), &is_end);
        }

        // ---- paint: each station's on each shell, from the triangle on the trim line's edge leaving its trim point towards the
        // next station (the loops hold the stations in order; loop_run checks it)
        let sources = [(&j.loop_a, &ids[0]), (&j.loop_b, &ids[1])].map(|(loop_, ids)| {
            ids.iter()
                .map(|id| {
                    // (From the end of an open strip, the edge before it.)
                    let next = loop_.iter().position(|x| x == id).map_or(0, |i| if open && i + 1 == loop_.len() { i.saturating_sub(1) } else { (i + 1) % loop_.len() });
                    let tri = &m.tris[uses.get(&key_of(*id, loop_[next])).map_or(0, |l| l[0] as usize)];
                    (&tri.attr[..], &tri.c[slot(&tri.v, *id)].extra[..])
                })
                .collect()
        });
        let mut strip = Strip {
            m,
            what,
            n,
            open,
            steps,
            secs,
            paint: opts.paint.unwrap_or(FilletOptionsPaint::A),
            sources,
            loop_normal: &loop_normal,
            smooth_at: &smooth_at,
            kept,
            cs: vec![],
            stations_of: vec![],
            apexes: HashMap::new(),
        };
        let a = strip.loop_run(&j.loop_a, &ids[0], 0)?;
        let b = strip.loop_run(&j.loop_b, &ids[1], 1)?;
        strips.push(strip.polys(&a, &b)?);
    }

    // ---- the faces, and the strip running into the rest
    let shell = mesh_faces(m, t.of.as_ref(), Some(what))?;
    let strips: Vec<Arc<Mesh>> = strips.iter().map(|polys| faces_from_corners(polys, what)).collect::<Result<_, _>>()?;
    let ns = shell.faces();
    let faces = fitted(&joined_faces(&shell, &strips), ns)?;
    let tris: Vec<Tri> = faces.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect();
    // Which join each triangle is of; None for the shell's.
    let mut join_of: Vec<Option<usize>> = vec![None; shell.corners_len() / 3];
    let mut strip_tris: Vec<Vec<Tri>> = vec![];
    for (ji, s) in strips.iter().enumerate() {
        let from = join_of.len();
        join_of.resize(from + s.corners_len() / 3, Some(ji));
        strip_tris.push(tris[from..join_of.len()].to_vec());
    }
    let grid = TriGrid::new(&tris);
    let shares = |p: &Tri, q: &Tri| p.iter().any(|x| q.iter().any(|y| same_point(x, y)));
    for (i, x) in tris.iter().enumerate() {
        if join_of[i].is_none() {
            continue;
        }
        let lo = [0, 1, 2].map(|k: usize| js_min(js_min(x[0][k], x[1][k]), x[2][k]) - FUZZ);
        let hi = [0, 1, 2].map(|k: usize| js_max(js_max(x[0][k], x[1][k]), x[2][k]) + FUZZ);
        for o in grid.near(&lo, &hi) {
            let (o, y) = (o as usize, &tris[o as usize]);
            if o == i || join_of[o] == join_of[i] || shares(x, y) {
                continue;
            }
            if triangles_meet(x, y) {
                return Err(NoStrip::Radius(RadiusKind::Collides, center(x)));
            }
        }
    }
    // The result must be closed with no T-junction, or have no more of them than the solid whose rim it is (else a fault), and the strip itself free of slivers, collapsed triangles and
    // corners lit from behind (the shells' own triangles are the parts' as given, faults and all): what the zipper couldn't avoid
    // where a trim line passes too near a corner of a face, refused with another radius to try.
    let whole = face_faults(&faces);
    let own = face_faults(&part_of(&faces, ns..faces.faces()));
    if whole.open > t.had[0] || whole.t_junctions > t.had[1] {
        // face_faults lists the T-junctions' points and then the open edges' last.
        let faulty = &whole.points[whole.points.len() - whole.open as usize - whole.t_junctions as usize..];
        // (Of a solid that had some before, the first at the strip.)
        let bad = faulty.iter().find(|p| t.had == [0.0; 2] || strip_tris.iter().flatten().flatten().any(|q| same_point(p, q))).unwrap_or(&faulty[0]);
        return Err(SohError::new(format!(
            "{what}: the blend strip leaves a fault at {} (open edges {}, T-junctions {}); this is a fault in the fillet",
            at(bad),
            to_js_string(whole.open),
            to_js_string(whole.t_junctions)
        ))
        .into());
    }
    if own.degenerate != 0.0 || ((own.slivers != 0.0 || own.lit_behind != 0.0) && !(strip_sound(&faces, ns) && ways.lets())) {
        return Err(NoStrip::Radius(RadiusKind::Joint, own.points[0]));
    }
    Ok(Blended { faces, from: ns, strips: strip_tris, flats })
}

/// Whether no triangle of the strip (the faces from `ns` on) is a sliver at fault or lit from behind, by the flat faces of the
/// whole solid (hull/thin.rs).
fn strip_sound(faces: &Arc<Mesh>, ns: u32) -> bool {
    let m = to_mesh(faces);
    let flat = FlatFaces::new(&m);
    (0..m.tris.len() as u32).filter(|i| m.tris[*i as usize].face >= ns).all(|i| flat.fault(i).is_none() && !m.tris[i as usize].c.iter().any(|c| flat.lit_behind(i, &c.normal)))
}

/// Which corner of a stored triangle `v` is (every caller has it from that triangle).
fn slot(t: &[u32; 3], v: u32) -> usize {
    t.iter().position(|x| *x == v).unwrap_or(0)
}

/// The stations i to e, a fan on `side`, that row k keeps. Where the fan has turned inside out there, the middle section's
/// point is moved onto the crease.
fn fan_keeps(secs: &mut [Section], p: &[[Vec3; 2]], side: usize, k: usize, i: usize, e: usize) -> Vec<usize> {
    let size = e - i + 1;
    let far = 1 - side;
    let mut keep = vec![if i == 0 { i } else { i + size / 2 }];
    let forward = dot(&sub(&secs[e].ps[k], &secs[i].ps[k]), &sub(&p[e][far], &p[i][far])) > 0.0;
    if !forward {
        // Inside out: the row's point is put on that crease, where the lines through the fan's first and last points, square to
        // their sections (the way the fillets beside the fan run), meet the middle section's plane; halfway between the two where
        // they differ.
        let mid = keep[0];
        let n = secs[mid].plane;
        let onto = |x: usize| -> Option<Vec3> {
            let (at, plane) = (&secs[x].ps[k], &secs[x].plane);
            let den = dot(plane, &n);
            (den.abs() > 0.5).then(|| add(at, &scale(plane, dot(&sub(&p[mid][0], at), &n) / den)))
        };
        if let (Some(p0), Some(p1)) = (onto(i), onto(e)) {
            if mid != i && mid != e {
                secs[mid].ps[k] = scale(&add(&p0, &p1), 0.5);
            }
        }
    }
    let gap = |x: usize, y: usize| distance(&secs[x].ps[k], &secs[y].ps[k]);
    if gap(i, e) >= FAN_STEP_FT && forward {
        let mut so = vec![0.0];
        for q in 1..size {
            so.push(so[q - 1] + gap(i + q - 1, i + q));
        }
        let long = so[size - 1];
        let mut c = js_min(size as f64 - 1.0, (long / FAN_STEP_FT).floor());
        while c >= 1.0 {
            // c steps: the stations nearest each even share of the row's length through the fan.
            keep = (0..=c as usize)
                .map(|q| {
                    let off = |at: usize| (so[at] - (long * q as f64) / c).abs();
                    i + (0..size).fold(0, |best, at| if off(at) < off(best) { at } else { best })
                })
                .collect();
            if keep.windows(2).all(|x| x[1] > x[0] && gap(x[0], x[1]) >= FAN_STEP_FT) {
                break;
            }
            c -= 1.0;
        }
    }
    keep
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;

    /// The radius a refusal says builds, e.g. "a radius of 0.36 ft builds" or "0.36 ft, which builds".
    fn hinted_radius_ft(msg: &str) -> Option<f64> {
        let at = [" ft builds", " ft, which builds"].iter().find_map(|m| msg.find(m))?;
        msg[..at].rsplit(' ').next()?.parse().ok()
    }

    #[test]
    fn fillet_fallback_radius_hint_actually_builds() {
        // Post sticks 0.5 ft above the base plate; radius 0.6 ft runs over the top edge and must suggest a verified radius that builds full trim+blend.
        let base = box_faces(&[0.0, 0.0, 0.0], &[10.0, 10.0, 2.0]);
        let post = box_faces(&[4.0, 4.0, 1.0], &[6.0, 6.0, 2.5]);
        let err = match fillet_faces(&base, &post, &FilletOptions { radius: FilletRadius::Fixed(0.6), segments: None, paint: None }, "fillet") {
            Ok(_) => panic!("expected radius 0.6 ft to be refused on 0.5 ft tall post"),
            Err(e) => SohError::from(e),
        };
        let suggested = hinted_radius_ft(&err.message).unwrap_or_else(|| panic!("expected a suggested radius in error: {}", err.message));
        let retried = fillet_faces(&base, &post, &FilletOptions { radius: FilletRadius::Fixed(suggested), segments: None, paint: None }, "fillet")
            .unwrap_or_else(|e| panic!("suggested radius {suggested} ft failed on retry: {}", SohError::from(e).message));
        assert!(retried.seams >= 1.0);
        assert_eq!(face_faults(&retried.faces).open, 0.0);
    }

    #[test]
    fn fillet_radius_max_succeeds_on_tight_junction() {
        // Tight junction: 1 ft x 1 ft post sticking only 0.3 ft above the plate.
        let base = box_faces(&[0.0, 0.0, 0.0], &[6.0, 6.0, 1.0]);
        let post = box_faces(&[2.5, 2.5, 0.5], &[3.5, 3.5, 1.3]);
        let built = fillet_faces(&base, &post, &FilletOptions { radius: FilletRadius::Max, segments: None, paint: None }, "fillet")
            .unwrap_or_else(|e| panic!("{}", SohError::from(e).message));
        assert!(built.seams >= 1.0);
        assert!(built.radius >= 0.05 && built.radius < 0.35, "unexpected max radius: {}", built.radius);
        assert!(built.note.as_deref().is_some(), "missing max radius note: {:?}", built.note);
        assert_eq!(face_faults(&built.faces).open, 0.0);
    }
}
