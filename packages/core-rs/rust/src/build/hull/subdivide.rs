// SPDX-License-Identifier: MIT
//! Subdivision of a finished mesh: Catmull-Clark with sharp creases ('smooth', the default), or the same split with no
//! point moved ('flat'). The faces are the quads quad_pairs recovers and the triangles left alone; each level turns a
//! quad into four quads and a triangle into three, every new quad running from an old corner through its two edge
//! points to the face point. Nothing here is ported from the game. Units are feet.
//!
//! The game's Divide splits a quad into a grid of quads by bilinear interpolation of its corners (AuScFaceQuad::Divide,
//! OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2755-2789) and a triangle into rows of triangles
//! (AuScFaceTri::Divide, :2097-2130), each face on its own, so the surface stays flat but a divided face's new edge
//! points don't meet an undivided neighbor's corners (T-junctions). Here a triangle gives three quads instead, and every
//! new edge point is made once and shared by the faces on both sides, so no T-junction is left.
//!
//! Smooth subdivision moves every point toward an average of its neighbors, so a closed shape shrinks toward its cage
//! (a box with no sharp edge rounds toward a ball inside it). Sharp edges hold it: a corner where two sharp edges meet
//! slides along them, a corner where three or more meet stays put, and a sharp edge that ends in a smooth area (a dart)
//! fades out there, its end moving like any smooth corner, as in OpenSubdiv. An open sheet's edges are sharp, and a
//! corner with only one face (an open sheet's corner, a lone triangle's corners) stays put, as OpenSubdiv's default
//! boundary mode has it.

// `!(a > b)` is as the original has it: true for a NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::vec3::mid_of_halves as midpoint;
use crate::build::cdt::Work;
use crate::build::hull::frames::point_text as at;
use crate::build::hull::hints::{builds_hint, suggestion};
use crate::build::hull::kernel::{Corner, HullMesh, MeshTri, NEW_FACE, NO_GROUP, Poly, bary_corner, closest_on_tri, faces_from_corners, lerp_corner, mesh_faces, to_mesh};
use crate::build::hull::quads::{quad_of, quad_pairs, two_faces_per_edge};
use crate::build::hull::regions::{RebuildOptions, Rebuilt, RegionOptions, flat_regions, rebuild_region};
use crate::build::hull::select::{EdgeRef, check_edge_ref, edge_resolver};
use crate::build::hull::surface_walk::key_of;
use crate::build::shapes::is_good_quad;
use crate::build::hull::thin::FlatFaces;
use crate::checks::diagnostics_shape::is_sliver;
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangles as triangles_text};
use crate::format::errors::SohError;
use crate::geometry::normals::{SMOOTH_CREASE_DEG, SmoothNormalsOpts, smooth_normals};
use crate::geometry::rasterise::{FUZZ, tri_collapsed, tri_normal};
use crate::js::jsmath::{cos, pow};
use crate::js::jsnum::{js_max, js_min, to_js_string, to_locale_en_us};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::args::{FromValue, quoted};
use crate::model::names::{by_fields, check_options};
use crate::planned::Makers;
use crate::vec3::{Vec3, cross, dot, length as len, sub};
use crate::wire::Value;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The most levels one subdivision may make..
pub const MAX_SUBDIVIDE_LEVELS: f64 = 4.0;
/// The most cutting mending a subdivision's slivers may do, in points cut (each triangulation of an area costs as many
/// as it has points), over all the areas of one subdivision. A bound on time..
const MEND_WORK: f64 = 100_000.0;

/// How to subdivide. See subdivide_mesh.
#[derive(Clone, Default)]
pub struct SubdivideOptions {
    pub levels: Option<f64>,
    pub mode: Option<SubdivideOptionsMode>,
    pub crease_deg: Option<f64>,
    pub creases: Option<Vec<EdgeRef>>,
    /// Optional per-crease sharpness weight in 0.0..=1.0, parallel to `creases` (default 1.0 = infinitely sharp).
    pub crease_weights: Option<Vec<f64>>,
    pub max_triangles: Option<f64>,
}

named! {
    pub enum SubdivideOptionsMode {
        Smooth = "smooth",
        Flat = "flat",
    }
}

/// A count of levels in words: "one level", "two levels".
pub fn levels_text(n: f64) -> String {
    let words = ["no", "one", "two", "three", "four"];
    let word = if n >= 0.0 && n.fract() == 0.0 { words.get(n as usize) } else { None };
    format!("{} level{}", word.map_or_else(|| to_js_string(n), |w| (*w).to_string()), if n == 1.0 { "" } else { "s" })
}

fn count(n: f64) -> String {
    to_locale_en_us(n, 0, 3)
}

fn mean(ps: impl ExactSizeIterator<Item = Vec3>) -> Vec3 {
    let n = ps.len() as f64;
    let mut s = [0.0; 3];
    for p in ps {
        s[0] += p[0];
        s[1] += p[1];
        s[2] += p[2];
    }
    [s[0] / n, s[1] / n, s[2] / n]
}

/// SubdivideOptions checked (subdivide_options).
#[derive(Clone)]
pub struct Checked {
    pub levels: f64,
    pub flat: bool,
    pub crease_deg: f64,
    pub creases: Vec<EdgeRef>,
    /// Per-crease sharpness weight in 0.0..=1.0, parallel to `creases` (1.0 = infinitely sharp).
    pub crease_weights: Vec<f64>,
    /// The most stored triangles allowed, never past max_shape_triangles.
    pub limit: f64,
    /// Whether maxTriangles was given and is under max_shape_triangles (the refusal then names it).
    pub asked: bool,
}

/// Reads one crease item: an EdgeRef ({ a, b } or { near }) with an optional `weight` in 0..=1 (default 1.0).
fn read_crease(e: &Value, what: &str) -> Result<(EdgeRef, f64, bool), SohError> {
    if let Value::Obj(m) = e {
        if let Some(w) = m.get("weight") {
            let (weight, had) = match w {
                Value::Null | Value::Undef => (1.0, false),
                Value::Num(n) if n.is_finite() && (0.0..=1.0).contains(n) => (*n, true),
                v => return Err(SohError::new(format!("{what}: crease weight must be a number from 0 to 1, got {}", quoted(Some(v))))),
            };
            let mut stripped = crate::js::json::Map::new();
            for (k, v) in m.iter() {
                if k != "weight" {
                    stripped.insert(k.to_string(), v.clone());
                }
            }
            return Ok((check_edge_ref(&Value::Obj(stripped), what)?, weight, had));
        }
    }
    Ok((check_edge_ref(e, what)?, 1.0, false))
}

/// The options as an op's caller gave them: unknown names, levels 1 to 4, mode, creaseDeg 0 to 180, creases each an edge,
/// maxTriangles from 1.
pub fn read_subdivide_options(opts: &Value, what: &str) -> Result<SubdivideOptions, SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    check_options(Some(opts), &["levels", "mode", "creaseDeg", "creases", "maxTriangles"], "the options", what, &[], None)?;
    let opts = &*by_fields(opts);
    let Value::Obj(o) = opts else { return Ok(SubdivideOptions::default()) };
    let given = |name: &str| o.get(name).filter(|v| !matches!(v, Value::Null | Value::Undef));
    let levels = match given("levels") {
        None => None,
        Some(Value::Num(n)) if good_levels(*n) => Some(*n),
        v => return refuse(format!("levels must be a whole number from 1 to {MAX_SUBDIVIDE_LEVELS}, got {}", quoted(v))),
    };
    let mode = match given("mode") {
        None => None,
        Some(v) => match if let Value::Str(s) = v { SubdivideOptionsMode::from_name(s) } else { None } {
            None => return refuse(format!("mode must be 'smooth' or 'flat', got {}", quoted(Some(v)))),
            m => m,
        },
    };
    let crease_deg = match given("creaseDeg") {
        None => None,
        Some(Value::Num(n)) if (0.0..=180.0).contains(n) => Some(*n),
        v => return refuse(format!("creaseDeg must be a number of degrees from 0 to 180, got {}", quoted(v))),
    };
    let (creases, crease_weights) = match given("creases") {
        None => (None, None),
        Some(Value::List(l)) => {
            let mut edges = Vec::with_capacity(l.len());
            let mut weights = Vec::with_capacity(l.len());
            let mut any_weighted = false;
            for e in l {
                let (edge, w, had) = read_crease(e, what)?;
                edges.push(edge);
                weights.push(w);
                any_weighted |= had;
            }
            (Some(edges), any_weighted.then_some(weights))
        }
        v => return refuse(format!("creases must be a list of edges, each {{ a, b }} or {{ near }}, got {}", quoted(v))),
    };
    let max_triangles = match o.get("maxTriangles") {
        None | Some(Value::Undef) => None,
        Some(Value::Num(n)) if n.fract() == 0.0 && *n >= 1.0 => Some(*n),
        v => return refuse(format!("maxTriangles must be a whole number from 1, got {}", quoted(v))),
    };
    Ok(SubdivideOptions { levels, mode, crease_deg, creases, crease_weights, max_triangles })
}

fn good_levels(n: f64) -> bool {
    n.fract() == 0.0 && (1.0..=MAX_SUBDIVIDE_LEVELS).contains(&n)
}

/// The options checked, for the subdivision itself.
pub fn checked(o: &SubdivideOptions, what: &str) -> Result<Checked, SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    let said = |n: f64| quoted(Some(&Value::Num(n)));
    let levels = o.levels.unwrap_or(1.0);
    if !good_levels(levels) {
        return refuse(format!("levels must be a whole number from 1 to {MAX_SUBDIVIDE_LEVELS}, got {}", said(levels)));
    }
    let crease_deg = o.crease_deg.unwrap_or(SMOOTH_CREASE_DEG);
    if !(0.0..=180.0).contains(&crease_deg) {
        return refuse(format!("creaseDeg must be a number of degrees from 0 to 180, got {}", said(crease_deg)));
    }
    if let Some(max) = o.max_triangles {
        if !(max.fract() == 0.0 && max >= 1.0) {
            return refuse(format!("maxTriangles must be a whole number from 1, got {}", said(max)));
        }
    }
    let most = max_shape_triangles();
    let asked = o.max_triangles.filter(|max| *max < most);
    let creases = o.creases.clone().unwrap_or_default();
    let crease_weights = match &o.crease_weights {
        Some(ws) => {
            if ws.len() != creases.len() {
                return refuse(format!("creaseWeights length ({}) must match creases length ({})", ws.len(), creases.len()));
            }
            for &w in ws {
                if !(w.is_finite() && (0.0..=1.0).contains(&w)) {
                    return refuse(format!("crease weight must be a number from 0 to 1, got {}", said(w)));
                }
            }
            ws.clone()
        }
        None => vec![1.0; creases.len()],
    };
    Ok(Checked { levels, flat: o.mode == Some(SubdivideOptionsMode::Flat), crease_deg, creases, crease_weights, limit: asked.unwrap_or(most), asked: asked.is_some() })
}

/// `opts` checked: unknown names, levels 1 to 4, mode, creaseDeg 0 to 180, creases each an edge, maxTriangles from 1.
pub fn subdivide_options(opts: &Value, what: &str) -> Result<Checked, SohError> {
    checked(&read_subdivide_options(opts, what)?, what)
}

impl FromValue for SubdivideOptions {
    /// With the argument's place for the edit's name: an op that names its parts calls read_subdivide_options.
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        read_subdivide_options(v, place)
    }
}

/// One face being subdivided: its welded corner ids (3 or 4) clockwise seen from outside (as the game stores faces), each
/// corner's UV, normal and trailer (`pos` not read), the input triangle whose attribute block it has, whether the input
/// face it comes from held a sliver (`own`), and, for a quad, whether flat mode must keep
/// its corner 0 to corner 2 diagonal (its corners off one plane, a flat dart, two halves with their own corners at that
/// diagonal's ends, or a corner child of such a quad). `c` holds the corners of its half (0, 1, 2) and its corner 3;
/// `alt`, in flat mode only, holds the other half's (0, 2, 3) corners 0 and 2 where they differ from the first half's
/// (a bent quad lit flat, a UV seam along the diagonal), so each half keeps its own. A triangle's fourth corner is its
/// first again, and isn't read.
struct SFace {
    n: usize,
    v: [u32; 4],
    c: [Corner; 4],
    of: u32,
    fold: bool,
    alt: Option<Box<[Corner; 2]>>,
    own: bool,
}

/// Whether two corner records at one point differ: UV or trailer bytes at all, normals by more than 1e-12 on an axis
/// (two coplanar halves lit flat can get normals a last bit apart, which keeps them one face).
fn differs(x: &Corner, y: &Corner) -> bool {
    x.uv[0] != y.uv[0] || x.uv[1] != y.uv[1] || (0..3).any(|k| (x.normal[k] - y.normal[k]).abs() > 1e-12) || x.extra != y.extra
}

/// The stored triangles of a quad face and a triangle face after `levels` levels: every face is a quad after the first.
fn triangles_after(quads: f64, tris: f64, levels: f64) -> f64 {
    2.0 * pow(4.0, levels - 1.0) * (4.0 * quads + 3.0 * tris)
}

#[derive(Clone)]
pub struct SubdivideCountsResult {
    pub quads: f64,
    pub tris: u32,
}

/// The quad faces and lone triangles subdivide_mesh finds in `m` (quad_pairs' quads, the rest triangles). (`pairs` is quad_pairs(m) when left out.)
pub fn subdivide_counts(m: &HullMesh, pairs: Option<&JsMap<u32, u32>>) -> SubdivideCountsResult {
    let n = pairs.map_or_else(|| quad_pairs(m).len(), JsMap::len);
    SubdivideCountsResult { quads: n as f64 / 2.0, tris: (m.tris.len() - n) as u32 }
}

/// One of several parts subdivided together, for check_subdivide_budget: its name ("part 4"), counts and triangles now.
#[derive(Clone)]
pub struct BudgetPart {
    pub name: String,
    pub quads: f64,
    pub tris: u32,
    pub now: f64,
}

/// Builds a level count and gives the triangles it makes, of every part or of one: None where it is refused or leaves a
/// sliver.
pub type Builds<'a> = &'a mut dyn FnMut(f64, Option<usize>) -> Result<Option<f64>, SohError>;

/// What level counts make: built, where there is a builder and the count is under the cap (infinity where that doesn't
/// build), each once.
struct After<'a> {
    made: Option<Builds<'a>>,
    built: HashMap<(Option<usize>, u32), f64>,
}

impl After<'_> {
    fn of(&mut self, part: Option<usize>, quads: f64, tris: f64, n: f64) -> Result<f64, SohError> {
        let counted = triangles_after(quads, tris, n);
        let Some(made) = self.made.as_mut().filter(|_| !(counted > max_shape_triangles())) else { return Ok(counted) };
        if let Some(x) = self.built.get(&(part, n as u32)) {
            return Ok(*x);
        }
        let x = made(n, part)?.unwrap_or(f64::INFINITY);
        self.built.insert((part, n as u32), x);
        Ok(x)
    }
}

/// The most levels, from `from` down, that `f` gives no more than `limit` for; 0 for none.
fn most(limit: f64, from: f64, f: &mut dyn FnMut(f64) -> Result<f64, SohError>) -> Result<f64, SohError> {
    let mut k = from;
    while k >= 1.0 && f(k)? > limit {
        k -= 1.0;
    }
    Ok(k)
}

/// Refuses `o.levels` levels of `quads` quads and `tris` triangles (one mesh's, or several meshes' together) where they
/// would make more than `o.limit` triangles, or leave a design already holding `others` triangles elsewhere with more than
/// MAX_SHAPE_TRIANGLES. The refusal names the changes that work, each true for the whole design when made alone: the
/// most levels under both limits ("one level makes 13,000"); when maxTriangles was given under the cap, raising it to
/// what the levels need, if the design can hold that (with fewer levels where only they fit). When neither works, it
/// names everything one change needs: how many triangles to remove elsewhere for one level (the fewest to remove), with
/// the maxTriangles it needs when that is under it; or that `name` is too big. With several `parts`,
/// it also names a part that fits on its own, the others left as they are (and how many levels, when fewer). Creases
/// don't change the count, so they aren't offered.
///
/// The count is two triangles a new face, before any sliver is mended (subdivide_faces), which can change it a little
/// either way. `made`, where given, builds a level count and gives the triangles it makes when built (null where it is
/// refused, or leaves a sliver), of every part or, with `part`, of parts[part] alone: wherever the count is under
/// MAX_SHAPE_TRIANGLES (so building is a bounded cost), what is built is what is judged and named, the levels asked for
/// and every hint, a part named alone too; a level count that doesn't build is passed here, for the build to refuse with
/// its own reason, and never named.
/// `built_now` is what the levels asked for made, for a call after building (the count fitted, what was built may not).
/// (`parts` is [] when left out.)
pub fn check_subdivide_budget(o: &Checked, quads: f64, tris: u32, others: f64, what: &str, name: &str, parts: Option<&[BudgetPart]>, made: Option<Builds<'_>>, built_now: Option<f64>) -> Result<(), SohError> {
    let cap = max_shape_triangles();
    let tris = f64::from(tris);
    let room = cap - others;
    if built_now.is_none() && triangles_after(quads, tris, o.levels) <= js_min(o.limit, room) {
        return Ok(());
    }
    let mut all = After { made, built: built_now.map(|n| ((None, o.levels as u32), n)).into_iter().collect() };
    let after = |all: &mut After<'_>, n: f64| all.of(None, quads, tris, n);
    let now = after(&mut all, o.levels)?;
    if now == f64::INFINITY || now <= js_min(o.limit, room) {
        return Ok(());
    }
    let suggest_of = |name: &str, value: f64| suggestion("subdivideParts", &["opts", name], Value::Num(value));
    let mut hints: Vec<String> = vec![];
    // The first way named that changes one field, as data: fewer levels, else maxTriangles raised.
    let mut suggest = None;
    let k = most(js_min(o.limit, room), o.levels - 1.0, &mut |n| after(&mut all, n))?;
    if k >= 1.0 {
        hints.push(format!("{} make{} {}", levels_text(k), if k == 1.0 { "s" } else { "" }, count(after(&mut all, k)?)));
        suggest = Some(suggest_of("levels", k));
    }
    if o.asked {
        let j = most(room, o.levels, &mut |n| after(&mut all, n))?;
        if j > k {
            let need = after(&mut all, j)?;
            if j == o.levels {
                hints.push(format!("raise maxTriangles to {}", count(need)));
                suggest.get_or_insert_with(|| suggest_of("maxTriangles", need));
            } else {
                hints.push(format!("use {} and raise maxTriangles to {}", levels_text(j), count(need)));
            }
        }
    }
    let mut hint = hints.join(", or ");
    if hint.is_empty() {
        let parts = parts.unwrap_or(&[]);
        let many = parts.len() > 1;
        // A part that fits alone: the other parts named stay as they are, so they count with the rest of the design.
        let mut alone_hint = String::new();
        if many {
            let held = parts.iter().fold(0.0, |n, p| n + p.now);
            let mut best = 0.0;
            for (i, p) in parts.iter().enumerate() {
                // What part i alone makes at n levels: built, as for the whole call, where the count is under the cap.
                let fit = most(js_min(o.limit, room - (held - p.now)), o.levels, &mut |n| all.of(Some(i), p.quads, f64::from(p.tris), n))?;
                if fit > best {
                    best = fit;
                    let by = if fit < o.levels { format!(" by {}", levels_text(fit)) } else { String::new() };
                    alone_hint = format!(", or subdivide {} alone{by}", p.name);
                }
            }
        }
        // Not even one level fits the room left, so the rest of the design must give some up (always more than none here).
        // The cheapest way is one level, the fewest triangles to remove, so that is the one named. None where one level
        // doesn't build.
        let one = after(&mut all, 1.0)?;
        hint = if others > 0.0 && one <= cap {
            let remove = others - (cap - one);
            let raise = if o.asked && one > o.limit { format!(" and raise maxTriangles to {}", count(one)) } else { String::new() };
            let fewer = if 1.0 < o.levels { format!("use {}, ", levels_text(1.0)) } else { String::new() };
            format!(
                "the rest of the design holds {}, leaving room for {}; {fewer}remove at least {} elsewhere{raise} first{alone_hint}",
                triangles_text(others),
                count(js_max(0.0, room)),
                triangles_text(remove)
            )
        } else {
            let (are, them) = if many { ("are", "them") } else { ("is", "it") };
            format!("{name} {are} too big to subdivide in one go; split {them} into smaller parts or remove detail first{alone_hint}")
        };
    }
    let levels = levels_text(o.levels);
    if o.asked && now > o.limit {
        let e = SohError::new(format!("{what}: {levels} would make {}, past the {} asked for; {hint}", triangles_text(now), count(o.limit)));
        return Err(SohError { suggest, ..e });
    }
    let whole = if others > 0.0 { format!("{levels} would leave the design with {}", triangles_text(others + now)) } else { format!("{levels} would make {}", triangles_text(now)) };
    Err(over_budget(what, &whole, Some(&format!("; {hint}")), suggest.as_ref()))
}

/// Refuses a corner where two closed fans of faces meet (two solids touching only at that point): each edge there has
/// two faces, but the smooth rule would average both solids' neighbors together. Open fans meeting at a corner are
/// left alone; that corner stays put.
fn check_fans(pos: &[Vec3], faces: &[SFace], what: &str, name: &str) -> Result<(), SohError> {
    // Per corner, each face's two neighbors there (the corners before and after it).
    let mut round: Vec<Vec<[u32; 2]>> = vec![vec![]; pos.len()];
    for f in faces {
        for k in 0..f.n {
            round[f.v[k] as usize].push([f.v[(k + f.n - 1) % f.n], f.v[(k + 1) % f.n]]);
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
    for (v, inc) in round.iter().enumerate() {
        if inc.len() < 6 {
            continue; // a closed fan needs three faces at least
        }
        // Group the faces round v by the edges they share there.
        let mut parent: Vec<usize> = (0..inc.len()).collect();
        let mut by_end: JsMap<u32, Vec<usize>> = JsMap::new();
        for (i, x) in inc.iter().enumerate() {
            for u in x {
                by_end.get_or_set(*u, Vec::new).push(i);
            }
        }
        for l in by_end.values() {
            for i in l {
                let (a, b) = (find(&mut parent, *i), find(&mut parent, l[0]));
                parent[a] = b;
            }
        }
        let mut open: HashSet<usize> = HashSet::new();
        for l in by_end.values().filter(|l| l.len() != 2) {
            open.extend(l.iter().map(|i| find(&mut parent, *i)));
        }
        let fans: HashSet<usize> = (0..inc.len()).map(|i| find(&mut parent, i)).collect();
        if fans.difference(&open).count() >= 2 {
            return Err(SohError::new(format!("{what}: {name} has two closed surfaces touching only at one corner, at {}; move them apart or join them along an edge first", at(&pos[v]))));
        }
    }
    Ok(())
}

/// Whether a quad must keep its corner 0 to 2 diagonal for flat mode to stay on its surface: its corner 3 is off the
/// plane of corners 0, 1 and 2 by more than FUZZ (it bends there), or it is flat but not convex (a dart, its reflex
/// corner at an end of that diagonal, where the mean of its corners lies outside it).
fn folds(pos: &[Vec3], v: &[u32; 4]) -> bool {
    let p = v.map(|i| pos[i as usize]);
    let tri = [p[0], p[1], p[2]];
    if tri_collapsed(&tri) || dot(&tri_normal(&tri), &sub(&p[3], &tri[0])).abs() > FUZZ {
        return true;
    }
    let n = cross(&sub(&p[2], &p[0]), &sub(&p[3], &p[1]));
    (0..4).any(|k| !(dot(&cross(&sub(&p[(k + 1) % 4], &p[k]), &sub(&p[(k + 2) % 4], &p[(k + 1) % 4])), &n) > 0.0))
}

/// What subdivide_mesh gives.
pub struct SubdivideMeshResult {
    pub polys: Vec<Poly>,
    /// The triangles they are stored as at worst (two per quad).
    pub triangles: f64,
    /// The edges kept sharp after the last level, by their ends (none in flat mode, where no edge is kept sharp).
    pub sharp: Vec<[Vec3; 2]>,
    /// Per poly, in flat mode, the corners 0 and 2 of its (0, 2, 3) half where that half has its own.
    pub halves: Vec<Option<[Corner; 2]>>,
    /// Per poly, whether the input face it comes from held a sliver.
    pub own: Vec<bool>,
}

/// `m` subdivided `opts.levels` times (1 to 4, default 1), as flat polygons (corners counter-clockwise seen from outside,
/// each new quad's corner 0 its old corner and corner 2 its face point), and the triangles they are stored as at worst
/// (two per quad), and the edges kept sharp after the last level, by their ends (for lighting them sharp; none in flat
/// mode), and per poly, in flat mode, the corners 0 and 2 of its (0, 2, 3) half where that half has its own (see below;
/// undefined elsewhere), and per poly whether the input face it comes from held a sliver (`own`: a recovered quad when
/// either of its triangles is one). `what` begins each refusal; `name` names the mesh in them ("part 5"); `pairs` is quad_pairs of `m`, worked out
/// when not given.
///
/// The faces are the quads quad_pairs recovers and the triangles left alone. In 'smooth' mode (the default) the points
/// move by Catmull-Clark's rules: a face point is the mean of its face's corners; an edge point the mean of its ends and
/// its two face points; an old corner (Q + 2R + (n - 3)P) / n over its n edges (Q the mean of its faces' points, R of its
/// edges' middles). Edges are sharp where their two triangles bend more than `creaseDeg` (default SMOOTH_CREASE_DEG),
/// where named in `creases`, and where open; their halves stay sharp at every later level. `creaseDeg` applies to the
/// faces' edges only: the diagonal inside a recovered quad (two triangles bent by less than SMOOTH_CREASE_DEG) is not an
/// edge, so a lower creaseDeg doesn't keep that bend sharp. A sharp edge's point is its middle; a corner on two sharp
/// edges moves along them, (6P + A + B) / 8 with A and B their far ends; a corner on three or more stays put; a corner on
/// one (a dart, where a crease fades out) moves by the smooth rule, as OpenSubdiv does. A corner with only one face (an
/// open sheet's corner, a lone triangle's corners) stays put, as OpenSubdiv's default boundary mode has it. So a box with
/// every edge sharp keeps its shape exactly, and a box with none rounds toward a ball: smooth subdivision shrinks a
/// closed shape toward its cage. In 'flat' mode no point moves: edge points are middles, face points means of corners, and a quad
/// bent along its corner 0 to 2 diagonal (its fourth corner off the plane of the other three by more than FUZZ), or flat
/// but not convex (its mean would lie outside it), gets that diagonal's middle, so every new point lies on the old
/// surface and the new quads keep the bend on their own 0 to 2 diagonals.
///
/// Corner UVs, normals and trailers are mixed linearly within each face (lerp_corner, bary_corner), so a UV seam stays a
/// seam; positions come from the rules above, and each new face takes its parent's attribute block. In flat mode, a
/// recovered quad whose two triangles have their own corners at the ends of its diagonal (lit flat across a bend, or a UV
/// seam along the diagonal) keeps that diagonal, and each new corner is mixed within the triangle it lies in, from that
/// triangle's corners.
///
/// The stored triangles after the last level (2 x 4^n per quad, 2 x 3 x 4^(n-1) per triangle) are counted before any
/// point is made, and refused past `maxTriangles` (default MAX_SHAPE_TRIANGLES, and never past it), or where they would
/// leave a design holding `others` triangles elsewhere with more than MAX_SHAPE_TRIANGLES (check_subdivide_budget). Also
/// refused: an edge on three or more faces (two_faces_per_edge), a triangle with two corners in one place, in smooth mode a
/// corner where two closed surfaces touch and nothing else joins them (flat mode moves no point, so it doesn't matter
/// there), and a crease that names the diagonal of a four-sided face. An over-budget refusal names the most levels that
/// fit and, where maxTriangles was given, what to raise it to.
/// (`name` is 'the mesh' when left out, `others` is 0 when left out, `pairs` is quad_pairs(m) when left out.)
pub fn subdivide_mesh(m: &HullMesh, opts: &SubdivideOptions, what: &str, name: Option<&str>, others: Option<f64>, pairs: Option<&JsMap<u32, u32>>, made: Option<Builds<'_>>) -> Result<SubdivideMeshResult, SohError> {
    let name = name.unwrap_or("the mesh");
    let found;
    let pairs = match pairs {
        Some(p) => p,
        None => {
            found = quad_pairs(m);
            &found
        }
    };
    let o = checked(opts, what)?;
    let uses = two_faces_per_edge(m, name, what)?;
    for t in &m.tris {
        if t.v[0] == t.v[1] || t.v[1] == t.v[2] || t.v[2] == t.v[0] {
            let v = if t.v[0] == t.v[1] || t.v[0] == t.v[2] { t.v[0] } else { t.v[1] };
            return Err(SohError::new(format!("{what}: {name} has a triangle with two corners in one place at {}; remove that face or move its corners apart first", at(&m.pos[v as usize]))));
        }
    }

    // Level 0: the recovered quads and lone triangles, in triangle order.
    let mut faces: Vec<SFace> = vec![];
    let mut quads = 0;
    let sliver_at = |i: u32| {
        let tri = placed_tri(m, i);
        !tri_collapsed(&tri) && thin(&tri)
    };
    for (i, t) in m.tris.iter().enumerate() {
        let i = i as u32;
        let Some(&j) = pairs.get(&i) else {
            let [a, b, c] = &t.c;
            faces.push(SFace { n: 3, v: [t.v[0], t.v[1], t.v[2], t.v[0]], c: [a.clone(), b.clone(), c.clone(), a.clone()], of: i, fold: false, alt: None, own: sliver_at(i) });
            continue;
        };
        if j < i {
            continue;
        }
        let Some(q) = quad_of(m, i, j) else { return Err(SohError::arg("two triangles paired that make no quad")) };
        quads += 1;
        // Whether it bends along its diagonal is read from its corners, not from how it is stored: a stored quad is flat
        // in a file, but a mesh mid-edit may have moved one of its corners.
        let mut face = SFace { n: 4, v: q.v, c: q.c, of: i, fold: folds(&m.pos, &q.v), alt: None, own: sliver_at(i) || sliver_at(j) };
        if o.flat {
            // q's corners 0, 1 and 2 are triangle i's; triangle j's own corners at the diagonal's ends may differ (lit flat
            // across a bend, a UV seam along it). Then each half keeps its own, and the diagonal is kept.
            let u = &m.tris[j as usize];
            let own = |v: u32| u.v.iter().position(|x| *x == v).map(|k| u.c[k].clone());
            if let (Some(a), Some(b)) = (own(q.v[0]), own(q.v[2])) {
                if differs(&a, &face.c[0]) || differs(&b, &face.c[2]) {
                    face.alt = Some(Box::new([a, b]));
                    face.fold = true;
                }
            }
        }
        faces.push(face);
    }
    check_subdivide_budget(&o, f64::from(quads), faces.len() as u32 - quads, others.unwrap_or(0.0), what, name, None, made, None)?;
    // Two solids touching at a corner only matter where points move.
    if !o.flat {
        check_fans(&m.pos, &faces, what, name)?;
    }

    // The face edges (not the diagonals inside recovered quads), and which are sharp.
    let mut face_edges: JsSet<(u32, u32)> = JsSet::new();
    for f in &faces {
        for k in 0..f.n {
            face_edges.add(key_of(f.v[k], f.v[(k + 1) % f.n]));
        }
    }
    let mut sharp: JsMap<(u32, u32), f64> = JsMap::new();
    if !o.flat {
        let cos_crease = cos((o.crease_deg * std::f64::consts::PI) / 180.0);
        let normal_of = |i: u32| Some(placed_tri(m, i)).filter(|t| !tri_collapsed(t)).map(|t| tri_normal(&t));
        for key in face_edges.iter() {
            let bends = match uses.get(key).map(|l| &l[..]) {
                Some([a, b, ..]) => match (normal_of(*a), normal_of(*b)) {
                    // Bent more than creaseDeg; at exactly creaseDeg the edge stays smooth. A triangle with no area has no say.
                    (Some(a), Some(b)) => o.crease_deg < 180.0 && dot(&a, &b) < cos_crease,
                    _ => false,
                },
                _ => true,
            };
            if bends {
                sharp.set(*key, f64::INFINITY);
            }
        }
    }
    // Named creases are checked in flat mode too, where they change nothing.
    // Weight w in 0..=1 maps to DeRose-Kass-Truong sharpness:
    //   w == 0 -> smooth (overrides creaseDeg on interior edges),
    //   0 < w < 1 -> w * levels (fades smoothly across `levels` iterations),
    //   w >= 1 -> infinitely sharp across all levels.
    let resolver = edge_resolver(m, Some(pairs));
    for (r, &w) in o.creases.iter().zip(&o.crease_weights) {
        let [a, b] = resolver.edge(r, what)?;
        let key = key_of(a, b);
        if !face_edges.has(&key) {
            return Err(SohError::new(format!("{what}: the crease from {} to {} runs corner to corner across a four-sided face; name one of its sides", at(&m.pos[a as usize]), at(&m.pos[b as usize]))));
        }
        if !o.flat {
            if w <= 0.0 {
                sharp.delete(&key);
            } else if w >= 1.0 {
                sharp.set(key, f64::INFINITY);
            } else {
                sharp.set(key, w * o.levels);
            }
        }
    }

    let mut pos = m.pos.clone();
    for _ in 0..o.levels as usize {
        (pos, faces, sharp) = subdivide_once(&pos, &faces, &sharp, o.flat);
    }

    // Out counter-clockwise seen from outside, corner 0 kept first (so corner 2, the face point, stays opposite it).
    let placed = |c: &Corner, v: u32| Corner { pos: pos[v as usize], ..c.clone() };
    let polys: Vec<Poly> = faces.iter().map(|f| Poly { corners: [0, 3, 2, 1].map(|k| placed(&f.c[k], f.v[k])).into(), attr: m.tris[f.of as usize].attr.clone() }).collect();
    // Each poly's other half's corners 0 and 2 (its out corners 0 and 2), where they differ; flat mode only.
    let halves = faces.iter().map(|f| f.alt.as_ref().map(|a| [placed(&a[0], f.v[0]), placed(&a[1], f.v[2])])).collect();
    let sharp = sharp.iter().filter(|(_, s)| **s > 0.0).map(|((a, b), _)| [pos[*a as usize], pos[*b as usize]]).collect();
    Ok(SubdivideMeshResult { triangles: 2.0 * polys.len() as f64, polys, sharp, halves, own: faces.iter().map(|f| f.own).collect() })
}

/// Triangle i of `m` as its three corner positions.
fn placed_tri(m: &HullMesh, i: u32) -> [Vec3; 3] {
    m.tris[i as usize].v.map(|v| m.pos[v as usize])
}

/// `faces` subdivided as subdivide_mesh does with `opts`, as faces the game can store: each new quad is a quad face where
/// is_good_quad takes it (flat within FUZZ/10 and strictly convex), else two triangle faces. In smooth mode those are split
/// along the diagonal whose two triangles bend less (so a smooth surface of bent quads becomes triangles, which the
/// budget already counts: a quad face is two stored triangles too); in flat mode always along the quad's corner 0 to 2
/// diagonal, the one lying on the original surface, so no point of the result leaves it. In smooth mode the corner
/// normals are then smooth_normals' at the crease used for subdividing (`opts.creaseDeg`, SMOOTH_CREASE_DEG by default),
/// with every edge the subdivision kept sharp (by its bend, named in `opts.creases`, or open) also lit sharp, so a named
/// crease shallower than creaseDeg is sharp in the light as well as in shape. In flat mode the lighting is kept: each new
/// corner's normal is mixed from the corner normals of the input triangle it lies in (a quad whose halves have their
/// own corners at its diagonal's ends gives two triangles, each with its own), so a part lit flat stays lit flat and one
/// lit smooth stays smooth. UVs, trailers and attribute blocks are subdivide_mesh's. `name` names the faces in refusals ("part 5");
/// `others` is the triangles the rest of the design holds, counted with the result against MAX_SHAPE_TRIANGLES.
///
/// Slivers. Splitting a thin triangle into three quads leaves children a third or a quarter as high as it (the face point
/// is a third of its height off its long side), so a triangle under about 0.04 ft high that is long for its height leaves
/// slivers, as face_faults counts them, where it had none. Each flat area holding such a sliver is triangulated again
/// (mend_slivers); one that is left (on a curved area, or a flat one that no triangulation clears) is refused, naming
/// where it is, with fewer levels or flat mode named where one of them was built and builds without a sliver. Mending
/// can change the triangle count a little either way, so where the count before building is over a limit, the levels
/// are built and what they make when built is judged and named (check_subdivide_budget's `made`).
/// (`name` is 'the mesh' when left out, `others` is 0 when left out.)
pub fn subdivide_faces(faces: &Arc<Mesh>, opts: Option<&SubdivideOptions>, what: &str, name: Option<&str>, others: Option<f64>) -> Result<Arc<Mesh>, SohError> {
    subdivide_mesh_faces(&to_mesh(faces), opts, what, name, others, None, None)
}

/// subdivide_faces on a mesh already welded (to_mesh), with its quad_pairs when the caller has them: for the edit, which
/// reads each part's mesh once for the count, the creases and the subdivision. `fits_with`, where given, is asked of each
/// value a sliver refusal would name (the options tried, and the triangles they make of this mesh): the edit's count
/// of everything it subdivides at those options, with the rest of the design, so a level is named only where the whole
/// edit builds at it.
/// (`name` is 'the mesh' when left out, `others` is 0 when left out, `pairs` is quad_pairs(m) when left out.)
pub fn subdivide_mesh_faces(m: &HullMesh, opts: Option<&SubdivideOptions>, what: &str, name: Option<&str>, others: Option<f64>, pairs: Option<&JsMap<u32, u32>>, mut fits_with: Option<&mut dyn FnMut(&SubdivideOptions, f64) -> Result<bool, SohError>>) -> Result<Arc<Mesh>, SohError> {
    let (name, others) = (name.unwrap_or("the mesh"), others.unwrap_or(0.0));
    let none = SubdivideOptions::default();
    let opts = opts.unwrap_or(&none);
    let found;
    let pairs = match pairs {
        Some(p) => p,
        None => {
            found = quad_pairs(m);
            &found
        }
    };
    let o = checked(opts, what)?;
    let mut made = |n: f64, _: Option<usize>| subdivided_total(m, Some(&SubdivideOptions { levels: Some(n), ..opts.clone() }), what, name, Some(pairs));
    let r = subdivided(m, opts, what, name, others, pairs, Some(&mut made))?;
    let room = max_shape_triangles() - others;
    if let Some(p) = &r.left.first {
        // Whether `t` builds with no sliver left and within both limits (a refusal on the way counts as not building).
        let mut builds = |t: &SubdivideOptions| -> Result<bool, SohError> {
            let x = subdivided(m, t, what, name, others, pairs, None)?;
            if !(x.left.count == 0 && x.total <= js_min(checked(t, what)?.limit, room)) {
                return Ok(false);
            }
            match &mut fits_with {
                Some(fits) => fits(t, x.total),
                None => Ok(true),
            }
        };
        let fewer = o.levels > 1.0;
        let mut tries: Vec<SubdivideOptions> = (1..o.levels as u32).rev().map(|n| SubdivideOptions { levels: Some(n.into()), ..opts.clone() }).collect();
        if !o.flat {
            tries.push(SubdivideOptions { mode: Some(SubdivideOptionsMode::Flat), ..opts.clone() });
        }
        let mut fault = None;
        let mut most_tries = MAX_SUBDIVIDE_LEVELS as usize;
        let ok = builds_hint(
            &tries,
            &mut |t| match builds(t) {
                Ok(ok) => ok,
                Err(e) => {
                    if e.kind != "SohError" {
                        fault.get_or_insert(e);
                    }
                    false
                }
            },
            &mut most_tries,
        );
        if let Some(e) = fault {
            return Err(e);
        }
        let n = r.left.count;
        let these = if n == 1 { "a sliver, a triangle too thin to keep,".to_string() } else { format!("{} slivers, triangles too thin to keep, the first", count(n as f64)) };
        let place = format!("{these} at {} in {name}", at(&p.at));
        let why = match p.why {
            Why::Curved => "the faces there are curved, so they can't be triangulated again flat".to_string(),
            Why::Large => format!("mending the slivers in {name} takes too long: the work allowed ran out before the flat area there was triangulated again"),
            Why::Thin => "triangulating the flat area there again doesn't clear it".to_string(),
        };
        // Where nothing tried builds, only what was tried is said.
        let (hint, suggest) = match &ok {
            Some(t) if t.mode == Some(SubdivideOptionsMode::Flat) && !o.flat => ("; flat mode builds".to_string(), None),
            Some(t) => {
                let n = t.levels.unwrap_or(1.0);
                // Flat mode is no number, so only a level count is carried as data.
                (
                    format!("; {} build{}", levels_text(n), if n == 1.0 { "s" } else { "" }),
                    Some(suggestion("subdivideParts", &["opts", "levels"], Value::Num(n))),
                )
            }
            None => (
                match (fewer, !o.flat) {
                    (true, true) => ", and neither fewer levels nor flat mode builds",
                    (true, false) => ", and fewer levels don't build either",
                    (false, true) => ", and flat mode doesn't build either",
                    (false, false) => "",
                }
                .to_string(),
                None,
            ),
        };
        return Err(SohError { suggest, ..SohError::new(format!("{what}: {} would leave {place}: {why}{hint}", levels_text(o.levels))) });
    }
    // The count fitted before building; what mending made may not.
    if r.total > js_min(o.limit, room) {
        let c = subdivide_counts(m, Some(pairs));
        check_subdivide_budget(&o, c.quads, c.tris, others, what, name, None, Some(&mut made), Some(r.total))?;
    }
    Ok(r.faces)
}

struct Subdivided {
    faces: Arc<Mesh>,
    left: Slivers,
    total: f64,
}

/// subdivide_mesh_faces' work with no refusal for what it leaves: the faces, slivers mended where they can be; the new
/// slivers left (how many, and the first one's place and why); and the stored triangles.
fn subdivided(m: &HullMesh, opts: &SubdivideOptions, what: &str, name: &str, others: f64, pairs: &JsMap<u32, u32>, made: Option<Builds<'_>>) -> Result<Subdivided, SohError> {
    let o = checked(opts, what)?;
    let r = subdivide_mesh(m, opts, what, Some(name), Some(others), Some(pairs), made)?;
    let mut split: Vec<Poly> = Vec::with_capacity(r.polys.len());
    // Per entry of split, whether the input face it comes from held a sliver.
    let mut split_own: Vec<bool> = Vec::with_capacity(r.polys.len());
    for ((p, h), own) in r.polys.into_iter().zip(r.halves).zip(r.own) {
        let ps: Vec<Vec3> = p.corners.iter().map(|c| c.pos).collect();
        let two = |p: Poly, [a, b, c]: [Corner; 3], [d, e, f]: [Corner; 3]| [Poly { corners: vec![a, b, c], attr: p.attr.clone() }, Poly { corners: vec![d, e, f], attr: p.attr }];
        if let Some([h0, h1]) = h {
            // Two halves with their own corners at the 0 to 2 diagonal's ends (flat mode): two triangles, each with its own.
            let [c0, c1, c2, c3] = [0, 1, 2, 3].map(|k| p.corners[k].clone());
            split.extend(two(p, [h0, c1, h1], [c0, c2, c3]));
            split_own.extend([own; 2]);
            continue;
        }
        let n = cross(&sub(&ps[2], &ps[0]), &sub(&ps[3], &ps[1]));
        let nl = len(&n);
        // Where neither diagonal gives two triangles facing its way, faces_from_corners refuses it, naming the place.
        let k = if nl > 0.0 && is_good_quad(&ps, &[n[0] / nl, n[1] / nl, n[2] / nl]) {
            None
        } else if o.flat {
            Some(0)
        } else {
            less_bent(&ps, &n)
        };
        let Some(k) = k else {
            split.push(p);
            split_own.push(own);
            continue;
        };
        let [a, b, d, e] = [k, k + 1, k + 2, (k + 3) % 4].map(|k| p.corners[k].clone());
        split.extend(two(p, [a.clone(), b, d.clone()], [a, d, e]));
        split_own.extend([own; 2]);
    }
    // The count was checked whole by subdivide_mesh. An entry gives one face, or two triangles at most.
    let made1 = faces_from_corners(&split, what)?;
    let mut own_faces: Vec<bool> = Vec::with_capacity(made1.faces() as usize);
    for (p, own) in split.iter().zip(split_own) {
        let one = p.corners.len() == 3 || made1.kind(own_faces.len() as u32) == 2;
        own_faces.extend(std::iter::repeat_n(own, if one { 1 } else { 2 }));
    }
    let (out, left) = mend_slivers(made1, &own_faces, what)?;
    let total = (out.corners_len() / 3) as f64;
    let faces = if o.flat { out } else { smooth_normals(&out, &SmoothNormalsOpts { crease_deg: Some(o.crease_deg), sharp_edges: Some(r.sharp), ..Default::default() })? };
    Ok(Subdivided { faces, left, total })
}

/// The triangles `opts` makes of `m` with nothing else in the design and no maxTriangles, slivers mended; null where it is
/// refused or leaves a sliver. For checking the figures a budget refusal names (check_subdivide_budget's `made`): it names
/// no hint of its own, so it may run inside another's try.
/// (`pairs` is quad_pairs(m) when left out.)
pub fn subdivided_total(m: &HullMesh, opts: Option<&SubdivideOptions>, what: &str, name: &str, pairs: Option<&JsMap<u32, u32>>) -> Result<Option<f64>, SohError> {
    let rest = SubdivideOptions { max_triangles: None, ..opts.cloned().unwrap_or_default() };
    let found;
    let pairs = match pairs {
        Some(p) => p,
        None => {
            found = quad_pairs(m);
            &found
        }
    };
    match subdivided(m, &rest, what, name, 0.0, pairs, None) {
        Ok(r) => Ok((r.left.count == 0).then_some(r.total)),
        Err(e) if e.kind == "SohError" => Ok(None),
        Err(e) => Err(e),
    }
}

/// Why a sliver is left: on a curved area (no other triangle in its plane beside it), on a flat area that triangulating
/// again didn't clear, or on one whose mending ran past MEND_WORK.
#[derive(Clone, Copy)]
enum Why {
    Curved,
    Thin,
    Large,
}

/// A sliver subdivision left: its middle, and why.
struct Left {
    at: Vec3,
    why: Why,
}

/// The new slivers left: how many, and the first (the one a refusal names).
struct Slivers {
    count: usize,
    first: Option<Left>,
}

const NO_SLIVERS: Slivers = Slivers { count: 0, first: None };

/// A triangle's longest side.
fn longest_of([a, b, c]: &[Vec3; 3]) -> f64 {
    js_max(js_max(len(&sub(b, a)), len(&sub(c, b))), len(&sub(a, c)))
}

/// Its height on that side.
fn height_of(t: &[Vec3; 3], longest: f64) -> f64 {
    len(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / longest
}

/// Whether a triangle is a sliver as face_faults counts it (thinner than the sliver line, and thin for its length).
fn thin(t: &[Vec3; 3]) -> bool {
    let longest = longest_of(t);
    longest > 0.0 && is_sliver(height_of(t, longest), longest)
}

fn middle_of([a, b, c]: &[Vec3; 3]) -> Vec3 {
    [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0]
}

/// Triangles in cells of a grid, for asking whether a point lies within a distance of one of them. Cells are the mean
/// longest edge across; a triangle whose box spans more than 4,096 cells is checked for every point instead.
struct TriGrid {
    tris: Vec<[Vec3; 3]>,
    boxes: Vec<[Vec3; 2]>,
    size: f64,
    cells: HashMap<[i64; 3], Vec<u32>>,
    wide: Vec<u32>,
}

impl TriGrid {
    fn new(tris: Vec<[Vec3; 3]>) -> TriGrid {
        let sum = tris.iter().fold(0.0, |s, t| s + longest_of(t));
        let size = Some(sum / tris.len() as f64).filter(|s| *s > 0.0).unwrap_or(1.0);
        let boxes: Vec<[Vec3; 2]> = tris.iter().map(|t| [[0, 1, 2].map(|k| js_min(js_min(t[0][k], t[1][k]), t[2][k])), [0, 1, 2].map(|k| js_max(js_max(t[0][k], t[1][k]), t[2][k]))]).collect();
        let mut g = TriGrid { tris, boxes, size, cells: HashMap::new(), wide: vec![] };
        for i in 0..g.boxes.len() {
            let [lo, hi] = g.boxes[i].map(|p| p.map(|x| (x / size).floor()));
            if (hi[0] - lo[0] + 1.0) * (hi[1] - lo[1] + 1.0) * (hi[2] - lo[2] + 1.0) > 4096.0 {
                g.wide.push(i as u32);
                continue;
            }
            for key in cells_of(&lo, &hi) {
                g.cells.entry(key).or_default().push(i as u32);
            }
        }
        g
    }

    fn near(&self, i: u32, p: &Vec3, tol: f64) -> bool {
        let [lo, hi] = &self.boxes[i as usize];
        if (0..3).any(|k| p[k] < lo[k] - tol || p[k] > hi[k] + tol) {
            return false;
        }
        len(&sub(&closest_on_tri(p, &self.tris[i as usize]), p)) <= tol
    }

    /// Whether p lies within `tol` of one of the triangles.
    fn holds(&self, p: &Vec3, tol: f64) -> bool {
        if self.tris.is_empty() {
            return false;
        }
        let (lo, hi) = (p.map(|x| ((x - tol) / self.size).floor()), p.map(|x| ((x + tol) / self.size).floor()));
        self.wide.iter().any(|i| self.near(*i, p, tol)) || cells_of(&lo, &hi).any(|key| self.cells.get(&key).is_some_and(|l| l.iter().any(|i| self.near(*i, p, tol))))
    }
}

fn cells_of(lo: &Vec3, hi: &Vec3) -> impl Iterator<Item = [i64; 3]> + use<> {
    let (lo, hi) = (lo.map(|x| x as i64), hi.map(|x| x as i64));
    (lo[0]..=hi[0]).flat_map(move |x| (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| [x, y, z])))
}

/// Each area's triangles, by the area's number.
fn groups(region: &[u32]) -> HashMap<u32, Vec<u32>> {
    let mut g: HashMap<u32, Vec<u32>> = HashMap::new();
    for (i, r) in region.iter().enumerate() {
        g.entry(*r).or_default().push(i as u32);
    }
    g
}

/// Faces `out` of a subdivision, with the new slivers in them mended where they can be. A sliver is new unless it comes
/// from an input face that held a sliver itself: one of `own` (faces split from such a face), or, for a triangle a
/// rebuild made, one whose middle lies inside such a face's triangle (within a sixth of its own width: its middle is a
/// third of that from each of its sides, so it can't be nearer another triangle than that). Each flat area holding a new
/// sliver is triangulated again by rebuild_region, trying in turn: the area as flat_regions finds it (one linear field of
/// corner data) from its outline alone, which keeps the field; then the plane area round it whose triangles agree along
/// their shared edges (flat_regions with `field` false, as smooth subdivision leaves a flat area: its points move and its
/// UVs stay mixed as they were) from its outline alone, its inside taking data mixed from the outline and the triangles
/// that held each added point; then that plane area keeping every point with its own data, so only the triangles change.
/// The try leaving the plane area the fewest new slivers is taken, when that is fewer than it had. The cutting all the
/// tries do together is bounded by MEND_WORK; an area tried when it ran out, or not tried for it, gives its slivers left
/// the reason 'large'. Triangles away from the areas rebuilt are kept as they were (mesh_faces gives the same face
/// objects back). Gives the faces, and the new slivers left that are at fault by the flat face they lie in (hull/thin.rs).
/// `own` is by the faces of `out`.
fn mend_slivers(out: Arc<Mesh>, own: &[bool], what: &str) -> Result<(Arc<Mesh>, Slivers), SohError> {
    let m = to_mesh(&out);
    let own_tri: Vec<bool> = m.tris.iter().map(|t| own[t.face as usize]).collect();
    let is_new = |i: u32| {
        let t = placed_tri(&m, i);
        !own_tri[i as usize] && !tri_collapsed(&t) && thin(&t)
    };
    let bad: Vec<u32> = (0..m.tris.len() as u32).filter(|i| is_new(*i)).collect();
    if bad.is_empty() {
        return Ok((out, NO_SLIVERS));
    }
    let in_own = TriGrid::new((0..m.tris.len() as u32).filter(|i| own_tri[*i as usize]).map(|i| placed_tri(&m, i)).collect());
    // Whether a triangle, not from `out` as it was, is a new sliver.
    let is_new_at = |t: &[Vec3; 3]| !tri_collapsed(t) && thin(t) && !in_own.holds(&middle_of(t), js_max(1e-12, height_of(t, longest_of(t)) / 6.0));

    let exact = flat_regions(&m, &RegionOptions::default());
    let loose = flat_regions(&m, &RegionOptions { field: Some(false), ..Default::default() });
    let (exact_of, loose_of) = (groups(&exact), groups(&loose));
    let mut taken = vec![false; m.tris.len()];
    let mut rebuilt: Vec<Rebuilt> = vec![];
    let work: Work = Rc::new(Cell::new(MEND_WORK));
    // Plane areas whose tries ran out of work, or weren't made for it.
    let mut short: Vec<&[u32]> = vec![];
    // New slivers among a rebuild's triangles (its added points numbered from m.pos.length).
    let new_in = |r: &Rebuilt| {
        let pos_of = |id: u32| m.pos.get(id as usize).copied().unwrap_or_else(|| r.added[id as usize - m.pos.len()]);
        r.tris.iter().filter(|t| is_new_at(&t.v.map(pos_of))).count()
    };
    // Plane areas and field areas already tried.
    let mut tried: HashSet<(u32, u32)> = HashSet::new();
    for &i in &bad {
        let i = i as usize;
        if taken[i] || !tried.insert((loose[i], exact[i])) {
            continue;
        }
        // The plane area round the sliver; the field's area lies inside it. Each try is scored by the new slivers the plane
        // area would have after it, and the best is taken when it has fewer than now (the field's area first on a tie).
        let lo: &[u32] = &loose_of[&loose[i]];
        if lo.iter().any(|j| taken[*j as usize]) || lo.len() < 2 {
            continue;
        }
        if work.get() <= 0.0 {
            short.push(lo);
            continue;
        }
        let ex: &[u32] = &exact_of[&exact[i]];
        let now = lo.iter().filter(|j| is_new(**j)).count();
        let mut best: Option<(&[u32], Rebuilt, usize)> = None;
        let mut consider = |old: &'_ [u32], whole: bool, keep: Option<JsSet<u32>>| -> Result<bool, SohError> {
            if let Some(r) = rebuild_region(&m, old, what, &mending(&work, keep))? {
                let in_old: HashSet<u32> = old.iter().copied().collect();
                let left = new_in(&r) + lo.iter().filter(|j| !in_old.contains(j) && is_new(**j)).count();
                if left < now && best.as_ref().is_none_or(|b| left < b.2) {
                    best = Some((if whole { lo } else { ex }, r, left));
                }
            }
            Ok(best.as_ref().is_none_or(|b| b.2 > 0))
        };
        // Whether there is more to win.
        let mut open = true;
        if ex.len() >= 2 {
            open = consider(ex, false, None)?;
        }
        if lo.len() > ex.len() && work.get() > 0.0 && open {
            open = consider(lo, true, None)?;
        }
        if work.get() > 0.0 && open {
            let mut keep = JsSet::new();
            for v in lo.iter().flat_map(|j| m.tris[*j as usize].v) {
                keep.add(v);
            }
            open = consider(lo, true, Some(keep))?;
        }
        if work.get() <= 0.0 && open {
            short.push(lo);
        }
        if let Some((old, r, _)) = best {
            rebuilt.push(r);
            for j in old {
                taken[*j as usize] = true;
            }
        }
    }
    // Asked once, for the sliver a refusal names.
    let is_short = |p: &Vec3, tol: f64| short.iter().any(|a| a.iter().any(|j| len(&sub(&closest_on_tri(p, &placed_tri(&m, *j)), p)) <= tol));
    if rebuilt.is_empty() {
        let left = left_of(&m, &at_fault(&m, bad), &loose, &loose_of, &is_short);
        return Ok((out, left));
    }

    // The mesh with each area's triangles in place of the old: kept triangles first in their order, then the new ones,
    // each rebuild's added points after the ones before.
    let mut index: Vec<Option<u32>> = vec![None; m.tris.len()];
    let mut tris: Vec<MeshTri> = Vec::with_capacity(m.tris.len());
    // The face of `out` each face of the result is, or None for one made again: a face with a triangle taken away has its
    // others left as faces of their own, and each new triangle is one.
    let mut whole = vec![true; out.faces() as usize];
    for (_, t) in m.tris.iter().enumerate().filter(|(i, _)| taken[*i]) {
        whole[t.face as usize] = false;
    }
    let mut from: Vec<Option<u32>> = vec![];
    let mut last = None;
    for (i, t) in m.tris.iter().enumerate().filter(|(i, _)| !taken[*i]) {
        index[i] = Some(tris.len() as u32);
        tris.push(t.clone());
        if !whole[t.face as usize] {
            from.push(None);
        } else if last != Some(t.face) {
            from.push(Some(t.face));
            last = Some(t.face);
        }
    }
    for t in &mut tris {
        t.quad_of = t.quad_of.and_then(|q| index[q as usize]);
    }
    let mut pos = m.pos.clone();
    let old = m.pos.len() as u32;
    for r in rebuilt {
        let shift = pos.len() as u32 - old;
        pos.extend(r.added);
        for t in r.tris {
            tris.push(MeshTri { v: t.v.map(|v| if v < old { v } else { v + shift }), face: NEW_FACE, group: NO_GROUP, quad_of: None, ..t });
            from.push(None);
        }
    }
    let faces = mesh_faces(&HullMesh { pos, tris }, Some(&out), Some(what))?;
    let after = to_mesh(&faces);
    // A face given back as it was keeps what it came from; a face made again is judged by where it lies.
    let left: Vec<u32> = (0..after.tris.len() as u32)
        .filter(|i| {
            let t = placed_tri(&after, *i);
            match from[after.tris[*i as usize].face as usize] {
                Some(f) => !own[f as usize] && !tri_collapsed(&t) && thin(&t),
                None => is_new_at(&t),
            }
        })
        .collect();
    let left = at_fault(&after, left);
    if left.is_empty() {
        return Ok((faces, NO_SLIVERS));
    }
    let loose = flat_regions(&after, &RegionOptions { field: Some(false), ..Default::default() });
    let left = left_of(&after, &left, &loose, &groups(&loose), &is_short);
    Ok((faces, left))
}

/// Of slivers `tris` of `m`, those at fault.
fn at_fault(m: &HullMesh, mut tris: Vec<u32>) -> Vec<u32> {
    if !tris.is_empty() {
        let flat = FlatFaces::new(m);
        tris.retain(|i| flat.fault(*i).is_some());
    }
    tris
}

/// rebuild_region's options for a try of mend_slivers, all of which share `work`.
fn mending(work: &Work, keep: Option<JsSet<u32>>) -> RebuildOptions {
    RebuildOptions { keep, work: Some(work.clone()), ..Default::default() }
}

/// Triangles `tris` of `m` as slivers left: how many, and the first's middle and why, by its plane area (flat_regions with
/// `field` false): 'curved' alone in its plane, 'large' where its middle lies in an area mending ran out of work on
/// (`short`), else 'thin'.
fn left_of(m: &HullMesh, tris: &[u32], region: &[u32], of: &HashMap<u32, Vec<u32>>, short: &dyn Fn(&Vec3, f64) -> bool) -> Slivers {
    let Some(i) = tris.first() else { return NO_SLIVERS };
    let at = middle_of(&placed_tri(m, *i));
    let why = if of[&region[*i as usize]].len() < 2 {
        Why::Curved
    } else if short(&at, 1e-9) {
        Why::Large
    } else {
        Why::Thin
    };
    Slivers { count: tris.len(), first: Some(Left { at, why }) }
}

/// Which diagonal of a bent quad `ps` (counter-clockwise about `n`) to split it along: 0 for corner 0 to 2, 1 for corner 1
/// to 3, the one whose two triangles bend less (0 on a tie), leaving out a split whose triangles have no area or face
/// against `n`; None when neither split is sound.
fn less_bent(ps: &[Vec3], n: &Vec3) -> Option<usize> {
    let mut best = None;
    let mut best_dot = f64::NEG_INFINITY;
    for k in [0, 1] {
        let t1 = [ps[k], ps[k + 1], ps[k + 2]];
        let t2 = [ps[k], ps[k + 2], ps[(k + 3) % 4]];
        if tri_collapsed(&t1) || tri_collapsed(&t2) {
            continue;
        }
        // tri_normal is the game's, for corners clockwise from outside: these are counter-clockwise, so it points against n.
        let (n1, n2) = (tri_normal(&t1), tri_normal(&t2));
        if !(dot(&n1, n) < 0.0 && dot(&n2, n) < 0.0) {
            continue;
        }
        let c = dot(&n1, &n2);
        if c > best_dot {
            best_dot = c;
            best = Some(k);
        }
    }
    best
}

/// One level: new positions (old corners first, by their ids; then edge points; then face points), faces and edge sharpness.
fn subdivide_once(pos: &[Vec3], faces: &[SFace], sharp: &JsMap<(u32, u32), f64>, flat: bool) -> (Vec<Vec3>, Vec<SFace>, JsMap<(u32, u32), f64>) {
    struct Edge {
        a: u32,
        b: u32,
        /// The first two faces on it, and how many there are.
        faces: [u32; 2],
        n: usize,
        /// DeRose-Kass-Truong sharpness: 0 = smooth, (0, 1) = fractional blend, >= 1 = sharp (INFINITY stays sharp across all levels).
        sharpness: f64,
    }
    // Edges in order of first use, each with its ends and the faces on it.
    let mut edge_at: HashMap<(u32, u32), u32> = HashMap::new();
    let mut edges: Vec<Edge> = vec![];
    let mut v_edges: Vec<Vec<u32>> = vec![vec![]; pos.len()];
    let mut v_faces: Vec<Vec<u32>> = vec![vec![]; pos.len()];
    // Each face's edges, the one from corner k on.
    let mut face_edges: Vec<[u32; 4]> = Vec::with_capacity(faces.len());
    for (fi, f) in faces.iter().enumerate() {
        let mut own = [0; 4];
        for k in 0..f.n {
            let (a, b) = (f.v[k], f.v[(k + 1) % f.n]);
            v_faces[a as usize].push(fi as u32);
            let key = key_of(a, b);
            let e = *edge_at.entry(key).or_insert_with(|| {
                let e = edges.len() as u32;
                edges.push(Edge { a: key.0, b: key.1, faces: [0; 2], n: 0, sharpness: 0.0 });
                v_edges[a as usize].push(e);
                v_edges[b as usize].push(e);
                e
            });
            let edge = &mut edges[e as usize];
            if edge.n < 2 {
                edge.faces[edge.n] = fi as u32;
            }
            edge.n += 1;
            own[k] = e;
        }
        face_edges.push(own);
    }
    for e in &mut edges {
        e.sharpness = if e.n < 2 {
            f64::INFINITY
        } else {
            sharp.get(&(e.a, e.b)).copied().unwrap_or(0.0)
        };
    }
    let at = |v: u32| &pos[v as usize];

    // Face points.
    let face_pos: Vec<Vec3> = faces.iter().map(|f| if flat && f.fold { midpoint(at(f.v[0]), at(f.v[2])) } else { mean(f.v[..f.n].iter().map(|v| *at(*v))) }).collect();

    // Edge points: smooth (0), sharp (>= 1), or linear blend for fractional sharpness in (0, 1).
    let edge_pos: Vec<Vec3> = edges
        .iter()
        .map(|e| {
            let (a, b) = (at(e.a), at(e.b));
            if flat || e.sharpness >= 1.0 {
                return midpoint(a, b);
            }
            let [f0, f1] = e.faces.map(|f| &face_pos[f as usize]);
            let smooth_p = [0, 1, 2].map(|k| (a[k] + b[k] + f0[k] + f1[k]) / 4.0);
            if e.sharpness <= 0.0 {
                return smooth_p;
            }
            let sharp_p = midpoint(a, b);
            [0, 1, 2].map(|k| smooth_p[k] + e.sharpness * (sharp_p[k] - smooth_p[k]))
        })
        .collect();

    // Old corners placed again.
    let mut out: Vec<Vec3> = Vec::with_capacity(pos.len() + edges.len() + faces.len());
    for (v, p) in pos.iter().enumerate() {
        let (es, fs) = (&v_edges[v], &v_faces[v]);
        // A corner with only one face (an open sheet's corner) stays put, as OpenSubdiv's default boundary mode has it.
        if flat || es.is_empty() || fs.len() == 1 {
            out.push(*p);
            continue;
        }
        let smooth_pos = || {
            if fs.len() != es.len() {
                return *p;
            }
            let n = es.len() as f64;
            let q = mean(fs.iter().map(|f| face_pos[*f as usize]));
            let r = mean(es.iter().map(|e| midpoint(at(edges[*e as usize].a), at(edges[*e as usize].b))));
            [0, 1, 2].map(|k| (q[k] + 2.0 * r[k] + (n - 3.0) * p[k]) / n)
        };
        let incident: Vec<(u32, f64)> = es
            .iter()
            .map(|e| &edges[*e as usize])
            .filter(|e| e.sharpness > 0.0)
            .map(|e| (if e.a == v as u32 { e.b } else { e.a }, e.sharpness))
            .collect();
        match incident.as_slice() {
            [(a, sa), (b, sb)] => {
                let (pa, pb) = (at(*a), at(*b));
                let crease_p = [0, 1, 2].map(|k| (6.0 * p[k] + pa[k] + pb[k]) / 8.0);
                let alpha = ((sa.min(1.0) + sb.min(1.0)) * 0.5).clamp(0.0, 1.0);
                if alpha >= 1.0 {
                    out.push(crease_p);
                } else {
                    let sm = smooth_pos();
                    out.push([0, 1, 2].map(|k| sm[k] + alpha * (crease_p[k] - sm[k])));
                }
            }
            inc if inc.len() > 2 => {
                // On three or more sharp edges, stays put; where 2 are hard (>= 1) and others fractional, blend from
                // the crease rule toward the fixed corner; otherwise blend from smooth toward the fixed corner.
                let hard: Vec<u32> = inc.iter().filter(|(_, s)| *s >= 1.0).map(|(u, _)| *u).collect();
                if hard.len() >= 3 || (fs.len() != es.len() && hard.len() != 2) {
                    out.push(*p);
                } else if let [a, b] = hard[..] {
                    let (pa, pb) = (at(a), at(b));
                    let crease_p = [0, 1, 2].map(|k| (6.0 * p[k] + pa[k] + pb[k]) / 8.0);
                    let frac: Vec<f64> = inc.iter().filter(|(_, s)| *s < 1.0).map(|(_, s)| *s).collect();
                    let alpha = (frac.iter().sum::<f64>() / frac.len() as f64).clamp(0.0, 1.0);
                    out.push([0, 1, 2].map(|k| crease_p[k] + alpha * (p[k] - crease_p[k])));
                } else {
                    let alpha = (inc.iter().map(|(_, s)| s.min(1.0)).sum::<f64>() / inc.len() as f64).clamp(0.0, 1.0);
                    let sm = smooth_pos();
                    out.push([0, 1, 2].map(|k| sm[k] + alpha * (p[k] - sm[k])));
                }
            }
            // On 0 creased edges, or 1 creased edge (a dart, where a crease fades out), move by the smooth rule
            // (DeRose et al. 1998, OpenSubdiv); where open fans meet at one corner, stay put.
            _ => out.push(smooth_pos()),
        }
    }
    out.extend(edge_pos);
    out.extend(face_pos);

    let ev = |e: u32| pos.len() as u32 + e;
    let fv = |f: usize| (pos.len() + edges.len() + f) as u32;
    let mut next: Vec<SFace> = Vec::with_capacity(faces.len() * 4);
    for (fi, f) in faces.iter().enumerate() {
        let (n, c) = (f.n, &f.c);
        let center = if flat && f.fold {
            lerp_corner(&c[0], &c[2], 0.5)
        } else if n == 3 {
            bary_corner(&[c[0].clone(), c[1].clone(), c[2].clone()], &[1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0])
        } else {
            lerp_corner(&lerp_corner(&c[0], &c[1], 0.5), &lerp_corner(&c[3], &c[2], 0.5), 0.5)
        };
        // The other half's corners (0, 2, 3), where it has its own at 0 and 2: its edges 2-3 and 3-0 and its share of the
        // face point (the diagonal's middle) are mixed from them.
        let b = |k: usize| match &f.alt {
            Some(alt) if k == 0 => &alt[0],
            Some(alt) if k == 2 => &alt[1],
            _ => &c[k],
        };
        let center_b = f.alt.as_ref().map(|alt| lerp_corner(&alt[0], &alt[1], 0.5));
        let mut edge_corner: Vec<Corner> = Vec::with_capacity(4);
        for k in 0..n {
            edge_corner.push(if k >= 2 { lerp_corner(b(k), b((k + 1) % n), 0.5) } else { lerp_corner(&c[k], &c[(k + 1) % n], 0.5) });
        }
        for k in 0..n {
            let prev = (k + n - 1) % n;
            // Children 0 and 1 have their (0, 1, 2) half in the first half, 2 and 3 in the other; 0 and 2 straddle the diagonal.
            let in_b = f.alt.is_some() && k >= 2;
            let middle = center_b.as_ref().filter(|_| in_b).unwrap_or(&center);
            next.push(SFace {
                n: 4,
                v: [f.v[k], ev(face_edges[fi][k]), fv(fi), ev(face_edges[fi][prev])],
                c: [if in_b { b(k) } else { &c[k] }.clone(), edge_corner[k].clone(), middle.clone(), edge_corner[prev].clone()],
                of: f.of,
                // The children at the ends of a bent quad's diagonal hold the bend on their own corner 0 to 2 diagonal.
                fold: f.fold && n == 4 && (k == 0 || k == 2),
                alt: match (&f.alt, &center_b, k) {
                    (Some(alt), Some(center_b), 0) => Some(Box::new([alt[0].clone(), center_b.clone()])),
                    (Some(_), _, 2) => Some(Box::new([c[2].clone(), center.clone()])),
                    _ => None,
                },
                own: f.own,
            });
        }
    }

    let mut next_sharp: JsMap<(u32, u32), f64> = JsMap::new();
    for (i, e) in edges.iter().enumerate() {
        let next_s = if e.sharpness.is_infinite() {
            f64::INFINITY
        } else {
            (e.sharpness - 1.0).max(0.0)
        };
        if next_s > 0.0 {
            next_sharp.set(key_of(e.a, ev(i as u32)), next_s);
            next_sharp.set(key_of(ev(i as u32), e.b), next_s);
        }
    }
    (out, next, next_sharp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::shapes::box_;

    fn cube_edges() -> Vec<EdgeRef> {
        let corners = [
            [-1.0, -1.0, -1.0],
            [1.0, -1.0, -1.0],
            [1.0, 1.0, -1.0],
            [-1.0, 1.0, -1.0],
            [-1.0, -1.0, 1.0],
            [1.0, -1.0, 1.0],
            [1.0, 1.0, 1.0],
            [-1.0, 1.0, 1.0],
        ];
        let pairs = [
            (0, 1), (1, 2), (2, 3), (3, 0),
            (4, 5), (5, 6), (6, 7), (7, 4),
            (0, 4), (1, 5), (2, 6), (3, 7),
        ];
        pairs.into_iter().map(|(a, b)| EdgeRef::AB { a: corners[a], b: corners[b] }).collect()
    }

    fn max_radius(r: &SubdivideMeshResult) -> f64 {
        r.polys
            .iter()
            .flat_map(|p| p.corners.iter())
            .map(|c| len(&c.pos))
            .fold(0.0, f64::max)
    }

    #[test]
    fn crease_weight_zero_matches_smooth_and_one_matches_sharp() {
        let m = to_mesh(&box_(&[-1.0, -1.0, -1.0], &[1.0, 1.0, 1.0]).unwrap());
        let edges = cube_edges();
        for levels in [1.0, 2.0] {
            let smooth = subdivide_mesh(&m, &SubdivideOptions { levels: Some(levels), crease_deg: Some(180.0), ..Default::default() }, "test", None, None, None, None).unwrap();
            let zero = subdivide_mesh(
                &m,
                &SubdivideOptions {
                    levels: Some(levels),
                    crease_deg: Some(180.0),
                    creases: Some(edges.clone()),
                    crease_weights: Some(vec![0.0; edges.len()]),
                    ..Default::default()
                },
                "test",
                None,
                None,
                None,
                None,
            )
            .unwrap();
            assert_eq!(smooth.polys.len(), zero.polys.len());
            assert!(smooth.sharp.is_empty() && zero.sharp.is_empty());
            for (a, b) in smooth.polys.iter().zip(&zero.polys) {
                for (ca, cb) in a.corners.iter().zip(&b.corners) {
                    assert_eq!(ca.pos, cb.pos);
                }
            }

            let sharp_default = subdivide_mesh(
                &m,
                &SubdivideOptions { levels: Some(levels), crease_deg: Some(180.0), creases: Some(edges.clone()), ..Default::default() },
                "test",
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let one = subdivide_mesh(
                &m,
                &SubdivideOptions {
                    levels: Some(levels),
                    crease_deg: Some(180.0),
                    creases: Some(edges.clone()),
                    crease_weights: Some(vec![1.0; edges.len()]),
                    ..Default::default()
                },
                "test",
                None,
                None,
                None,
                None,
            )
            .unwrap();
            assert_eq!(sharp_default.sharp.len(), one.sharp.len());
            for (a, b) in sharp_default.polys.iter().zip(&one.polys) {
                for (ca, cb) in a.corners.iter().zip(&b.corners) {
                    assert_eq!(ca.pos, cb.pos);
                }
            }
        }
    }

    #[test]
    fn semi_sharp_crease_weight_blends_monotonically_between_smooth_and_sharp() {
        let m = to_mesh(&box_(&[-1.0, -1.0, -1.0], &[1.0, 1.0, 1.0]).unwrap());
        let edges = cube_edges();
        for levels in [1.0, 2.0] {
            let radii: Vec<f64> = [0.0, 0.25, 0.5, 0.75, 1.0]
                .into_iter()
                .map(|w| {
                    let r = subdivide_mesh(
                        &m,
                        &SubdivideOptions {
                            levels: Some(levels),
                            crease_deg: Some(180.0),
                            creases: Some(edges.clone()),
                            crease_weights: Some(vec![w; edges.len()]),
                            ..Default::default()
                        },
                        "test",
                        None,
                        None,
                        None,
                        None,
                    )
                    .unwrap();
                    if w > 0.0 && w < 1.0 {
                        assert!(r.sharp.is_empty(), "semi-sharp bevel should shade smoothly (levels={levels}, w={w})");
                    }
                    max_radius(&r)
                })
                .collect();
            for win in radii.windows(2) {
                assert!(win[0] < win[1] - 1e-4, "expected strictly monotonic radius for levels={levels}: {radii:?}");
            }
        }
    }
}
