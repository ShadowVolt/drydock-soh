// SPDX-License-Identifier: MIT
//! Bridge (build/hull/bridge.ts): a tube between two ends, each a region of faces (removed) or an opening. The two loops
//! are paired point for point by least squares; ends of different point counts are resampled by arc length, corner to corner
//! where both have the same number of clear corners, and the smaller loop is zipped to the ring next to it. Each pair of
//! points is joined by a rail, straight or a cubic that leaves each end along its way out.
//!
//! Every length, twist or strength a refusal names was built first (`Ask`).

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::arrange::{ekey, EdgeKey};
use crate::build::hull::fillet::zip_loop;
use crate::build::hull::frames::point_text;
use crate::build::hull::hints::builds_hint;
use crate::build::hull::kernel::{check_closed_solid, closest_on_tri, edge_crossing, faces_from_corners, to_mesh, triangles_meet, Corner, EdgeUses, HullMesh, Poly, Tri, TriGrid, SNAP_FT};
use crate::build::hull::push_pull::{center, faces_to_tris, grown_box, metres, region_loops, tri_of, FT_TO_M};
use crate::build::hull::quads::two_faces_per_edge;
use crate::build::hull::select::{resolve_edge, EdgeRef};
use crate::build::hull::slice::json_text;
use crate::build::shapes::MIN_EDGE_FT;
use crate::build::hull::thin::first_noted;
use crate::checks::diagnostics_shape::is_sliver;
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangles};
use crate::format::errors::SohError;
use crate::geometry::normals::{smooth_normals, SmoothNormalsOpts, SMOOTH_CREASE_DEG};
use crate::geometry::rasterise::{fuzzy_eq, tri_collapsed, FUZZ};
use crate::js::jsmath;
use crate::js::jsnum::{fround, js_max, js_min, parse_js_number, to_fixed, to_js_string};
use crate::js::json::Map;
use crate::js::map::JsSet;
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::args::FromValue;
use crate::model::commands::{patched_attr, AttrPatch};
use crate::model::names::{by_fields, check_options};
use crate::planned::Makers;
use crate::vec3::{add, cross, dot, length, newell, scale, sub, unit_recip, Vec3};
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// One end of a bridge, face-level: a region of faces (indices into its faces), removed; or the opening through an edge.
#[derive(Clone)]
pub enum BridgeEndFaces {
    Region { region: Vec<u32> },
    Opening { opening: EdgeRef },
}

/// How a bridge is built.
#[derive(Clone, Default)]
pub struct BridgeOptions {
    /// How many rows of faces along the tube (default 1; for 'smooth', enough that each step turns at most SMOOTH_STEP_DEG).
    pub segments: Option<f64>,
    /// 'straight' (the default): each rail a straight line; 'smooth': a cubic leaving each end along its way out (bridgeRail).
    pub curve: Option<BridgeOptionsCurve>,
    /// For 'smooth' rails: how far each end's handle reaches, × the ends' centers' distance / 3 (default 1).
    pub strength: Option<f64>,
    /// How many points round the loop the pairing is turned from the best match (default 0; negative turns the other way).
    pub twist: Option<f64>,
    /// Attributes set on the tube's faces, over those it takes from end A.
    pub face_attributes: Option<AttrPatch>,
}

named! {
    /// How a bridge's rails run.
    pub enum BridgeOptionsCurve {
        Straight = "straight",
        Smooth = "smooth",
    }
}

/// What a bridge made: the faces, and how many tube faces were added (the last ones).
#[derive(Clone)]
pub struct Bridged {
    pub faces: Arc<Mesh>,
    pub tube_faces: f64,
    /// Where the ends' point counts differ: the smaller end's center, its points, and the points of the ring it was zipped to.
    pub zipped: Option<BridgedZipped>,
}

#[derive(Clone)]
pub struct BridgedZipped {
    pub at: Vec3,
    pub points: u32,
    pub ring: f64,
}

/// The checked options: the segment count (null for smooth's own), smooth or not, the strength, the twist and the attribute patch (null when none).
#[derive(Clone)]
pub struct CheckedOptions {
    pub segments: Option<f64>,
    pub smooth: bool,
    pub strength: f64,
    pub twist: f64,
    pub patch: Option<AttrPatch>,
}

/// Two rotations of loop B whose sums of squared distances to loop A differ by less than this, relative to the larger, are a tie, which goes to the lower rotation: so a symmetric loop picks the same start whatever rounding gives..
const LEAST_SQUARES_TIE: f64 = 1e-12;
/// How much further out the other mesh is tried moved, in millimetres, along the way end A faces, before a refusal of a tube too thin names one that builds. 5 mm clears the 3 mm sliver line for ends in line; the longer ones cover ends far to one side, whose walls are thinner than the gap..
const FURTHER_MM: [f64; 8] = [5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0];
/// How many points either way from the twist asked for are tried, nearest first and the negative way first, before a refusal of a tube that folds over names a twist that builds..
const TWIST_TRIES: u32 = 2;
/// The most a step of a smooth rail may turn when `segments` isn't given, in degrees: the fillet's and the bevel's step..
const SMOOTH_STEP_DEG: f64 = 20.0;
/// The most segments a smooth bridge takes by itself (more can be asked for)..
const MAX_SMOOTH_SEGMENTS: usize = 64;
/// How many pieces a smooth rail's step is cut into to add up how far it turns..
const SMOOTH_TURN_SAMPLES: u32 = 8;
/// The shares, then the multiples, of the strength asked for that are tried, in turn, before a refusal of a smooth tube that folds or runs into something names a strength that builds. Longer handles leave an end square before the tube turns, which cures some tubes that run into themselves or the rest..
const STRENGTH_TRIES: [f64; 6] = [0.75, 0.5, 0.25, 1.5, 2.0, 3.0];
/// The segment counts tried, in turn, before a refusal of a 1-segment zip names a count that builds..
const SEGMENT_TRIES: [f64; 2] = [2.0, 3.0];
/// The most points the larger of two ends of different counts may have: the zip between the smaller end and its ring holds a table of both counts multiplied, and a bridge end past this is not a loop anyone would bridge..
const MAX_ZIP_POINTS: usize = 512;
/// The fewest clear corners both loops must have, in equal number, for the loops to be paired corner to corner: three..
const MIN_PAIRED_CORNERS: usize = 3;

fn no(what: &str, text: String) -> SohError {
    SohError::new(format!("{what}: {text}"))
}

fn clean(p: &Vec3) -> Vec3 {
    p.map(|x| x + 0.0)
}

/// The clear corners of a closed loop: the indices of its points where it turns more than SMOOTH_CREASE_DEG, ascending.
fn hard_corners(ps: &[Vec3]) -> Vec<usize> {
    let n = ps.len();
    let min_dot = jsmath::cos((SMOOTH_CREASE_DEG * PI) / 180.0);
    (0..n)
        .filter(|&i| {
            let a = sub(&ps[i], &ps[(i + n - 1) % n]);
            let b = sub(&ps[(i + 1) % n], &ps[i]);
            let l = length(&a) * length(&b);
            l > 0.0 && dot(&a, &b) / l < min_dot
        })
        .collect()
}

/// The options as a caller gives them; `place` begins the refusal: "can't bridge part 5".
impl FromValue for BridgeOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        check_options(Some(v), &["segments", "curve", "strength", "twist", "faceAttributes"], "the options", place, &[], None)?;
        let (v, empty) = (&*by_fields(v), Map::new());
        let o = if let Value::Obj(o) = v { o } else { &empty };
        let given = |k: &str| o.get(k).filter(|v| !matches!(v, Value::Null | Value::Undef));
        let number = |k: &str, ok: &dyn Fn(f64) -> bool, asked: &str| match given(k) {
            None => Ok(None),
            Some(Value::Num(x)) if ok(*x) => Ok(Some(*x)),
            v => Err(no(place, format!("{k} must be {asked}, got {}", json_text(v)))),
        };
        let curve = match given("curve") {
            None => None,
            Some(Value::Str(s)) if BridgeOptionsCurve::from_name(s).is_some() => BridgeOptionsCurve::from_name(s),
            v => return Err(no(place, format!("curve must be 'straight' or 'smooth', got {}", json_text(v)))),
        };
        Ok(BridgeOptions {
            curve,
            segments: number("segments", &is_count, "a whole number from 1 up")?,
            strength: number("strength", &is_strength, "a number above 0")?,
            twist: number("twist", &is_whole, "a whole number of points")?,
            face_attributes: given("faceAttributes").map(|v| AttrPatch::from_value(v, &format!("{place}: faceAttributes"))).transpose()?,
        })
    }
}

fn is_whole(x: f64) -> bool {
    x.is_finite() && x.trunc() == x
}

fn is_count(x: f64) -> bool {
    is_whole(x) && x >= 1.0
}

fn is_strength(x: f64) -> bool {
    x.is_finite() && x > 0.0
}

/// The options with what goes for one left out, checked for a caller in the core.
pub fn checked_options(o: &BridgeOptions, what: &str) -> Result<CheckedOptions, SohError> {
    let check = |x: Option<f64>, k: &str, ok: fn(f64) -> bool, asked: &str| match x {
        Some(x) if !ok(x) => Err(no(what, format!("{k} must be {asked}, got {}", json_text(Some(&Value::Num(x)))))),
        x => Ok(x),
    };
    let smooth = o.curve == Some(BridgeOptionsCurve::Smooth);
    let segments = check(o.segments, "segments", is_count, "a whole number from 1 up")?;
    Ok(CheckedOptions {
        segments: if smooth { segments } else { segments.or(Some(1.0)) },
        smooth,
        strength: check(o.strength, "strength", is_strength, "a number above 0")?.unwrap_or(1.0),
        twist: check(o.twist, "twist", is_whole, "a whole number of points")?.unwrap_or(0.0) + 0.0,
        patch: o.face_attributes.clone(),
    })
}

/// Checks a BridgeOptions bag for `what` (an unknown name, a curve other than 'straight' or 'smooth', segments not a whole number from 1, strength not above 0, twist not a whole number, a bad attribute patch), and returns it checked.
pub fn bridge_options(opts: &Value, what: &str) -> Result<CheckedOptions, SohError> {
    checked_options(&BridgeOptions::from_value(opts, what)?, what)
}

// ------------------------------------------------------------------ rails

/// A smooth rail: a cubic Bezier's four control points.
type Cubic = [Vec3; 4];

/// The control points of a smooth bridge's rail from `a` (on end A) to `b` (on end B): a cubic Bezier leaving `a` along `dir_a` (end A's way out) and arriving at `b` from along `dir_b` (end B's way out), each handle `strength` × `d` / 3 long, `d` being the distance between the two ends' centers (so every rail of a bridge gets the same handles).
pub(crate) fn rail_controls(a: &Vec3, b: &Vec3, dir_a: &Vec3, dir_b: &Vec3, d: f64, strength: f64) -> Cubic {
    let h = (strength * d) / 3.0;
    [*a, add(a, &scale(dir_a, h)), add(b, &scale(dir_b, h)), *b]
}

/// The point at `t` (0 to 1) of the cubic `c`, -0 cleared; exactly c[0] at 0 and c[3] at 1.
fn cubic_at(c: &Cubic, t: f64) -> Vec3 {
    if t == 0.0 {
        return clean(&c[0]);
    }
    if t == 1.0 {
        return clean(&c[3]);
    }
    let s = 1.0 - t;
    let w = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
    [0, 1, 2].map(|k| w[0] * c[0][k] + w[1] * c[1][k] + w[2] * c[2][k] + w[3] * c[3][k] + 0.0)
}

/// A smooth bridge's rail (rail_controls), its point at `t`: 0 at `a`, 1 at `b`.
pub fn bridge_rail(a: &Vec3, b: &Vec3, dir_a: &Vec3, dir_b: &Vec3, d: f64, strength: f64) -> impl Fn(f64) -> Vec3 {
    let c = rail_controls(a, b, dir_a, dir_b, d, strength);
    move |t| cubic_at(&c, t)
}

/// The cubic's derivative at `t`.
fn cubic_tangent(c: &Cubic, t: f64) -> Vec3 {
    let s = 1.0 - t;
    add(&add(&scale(&sub(&c[1], &c[0]), 3.0 * s * s), &scale(&sub(&c[2], &c[1]), 6.0 * s * t)), &scale(&sub(&c[3], &c[2]), 3.0 * t * t))
}

/// How far a cubic's tangent turns between t0 and t1, in degrees, summed over SMOOTH_TURN_SAMPLES pieces; infinite where it vanishes.
fn turn_deg(c: &Cubic, t0: f64, t1: f64) -> f64 {
    let mut sum = 0.0;
    let mut prev = cubic_tangent(c, t0);
    for j in 1..=SMOOTH_TURN_SAMPLES {
        let next = cubic_tangent(c, t0 + ((t1 - t0) * f64::from(j)) / f64::from(SMOOTH_TURN_SAMPLES));
        let l = length(&prev) * length(&next);
        if !(l > 0.0) {
            return f64::INFINITY;
        }
        sum += (jsmath::acos(js_max(-1.0, js_min(1.0, dot(&prev, &next) / l))) * 180.0) / PI;
        prev = next;
    }
    sum
}

/// The fewest segments (up to MAX_SMOOTH_SEGMENTS) in which no step of any rail turns more than SMOOTH_STEP_DEG.
fn smooth_segments(rails: &[Cubic]) -> usize {
    let gentle = |s: usize| rails.iter().all(|c| (0..s).all(|k| turn_deg(c, k as f64 / s as f64, (k + 1) as f64 / s as f64) <= SMOOTH_STEP_DEG));
    (1..MAX_SMOOTH_SEGMENTS).find(|s| gentle(*s)).unwrap_or(MAX_SMOOTH_SEGMENTS)
}

// ------------------------------------------------------------------ the ends

/// One end resolved: its loop (welded ids), the way it leaves its part, its loop's center, the tube's attributes from it, and the faces it removes.
struct End {
    ring: Vec<u32>,
    dir: Vec3,
    center: Vec3,
    attr: Vec<u8>,
    removed: Vec<u32>,
    /// For an opening: its edges.
    rim: Vec<EdgeKey>,
}

/// The mesh the ends are on: every face, welded, with its edge uses.
struct Whole {
    all: Arc<Mesh>,
    m: HullMesh,
    uses: EdgeUses,
}

impl Whole {
    fn points(&self, ids: &[u32]) -> Vec<Vec3> {
        ids.iter().map(|v| self.m.pos[*v as usize]).collect()
    }

    fn at(&self, id: u32) -> String {
        point_text(&self.m.pos[id as usize])
    }
}

/// The end `end` names on `side` (its faces), whose faces start at `offset` in the whole. Refused, with `what` first: a face index out of range, a region with no faces or other than one boundary loop, an edge with faces on both sides, an opening that meets itself or doesn't close, and an end with no facing.
fn end_of(end: &BridgeEndFaces, side: &Arc<Mesh>, offset: u32, w: &Whole, same_mesh: bool, what: &str) -> Result<End, SohError> {
    let refuse = |text: String| Err(no(what, text));
    match end {
        BridgeEndFaces::Region { region } => region_end(region, side, offset, w, what),
        BridgeEndFaces::Opening { opening } => {
            // An opening: the edge named, on `side` alone, then found in the welded whole by its corners.
            let (u, v) = if same_mesh {
                let [p, q] = resolve_edge(&w.m, opening, what, None)?;
                (p, q)
            } else {
                let own = to_mesh(side);
                let ids = resolve_edge(&own, opening, what, None)?.map(|x| w.m.pos.iter().position(|y| fuzzy_eq(y, &own.pos[x as usize])));
                let [Some(p), Some(q)] = ids else { return Err(SohError::arg("a corner of the part isn't in the whole")) };
                (p as u32, q as u32)
            };
            let mid = point_text(&scale(&add(&w.m.pos[u as usize], &w.m.pos[v as usize]), 0.5));
            let user = match w.uses.get(&ekey(u, v)).map(Vec::as_slice) {
                Some([t]) => *t,
                _ => return refuse(format!("the edge at {mid} isn't on an opening: it has faces on both sides; name an edge with a face on one side only")),
            };
            // Each open edge the way a face filling the opening would run it: against its one triangle's counter-clockwise way.
            let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
            for t in &w.m.tris {
                for k in 0..3 {
                    let (from, to) = (t.v[(k + 1) % 3], t.v[k]);
                    if from != to && w.uses.get(&ekey(from, to)).is_some_and(|u| u.len() == 1) {
                        next.entry(to).or_default().push(from);
                    }
                }
            }
            let start = if next.get(&u).is_some_and(|l| l.contains(&v)) { u } else { v };
            let meets_itself = |x: u32| refuse(format!("the opening at {mid} meets itself at {}; a bridge end needs an opening whose edge goes round once", w.at(x)));
            let mut ring: Vec<u32> = vec![];
            let mut seen: HashSet<u32> = HashSet::new();
            let mut x = start;
            loop {
                let Some(outs) = next.get(&x) else { return refuse(format!("the opening at {mid} doesn't close at {}; check the faces there all face out", w.at(x))) };
                if outs.len() > 1 {
                    return meets_itself(x);
                }
                seen.insert(x);
                ring.push(x);
                x = outs[0];
                if x == start {
                    break;
                }
                if seen.contains(&x) {
                    return meets_itself(x);
                }
            }
            let ps = w.points(&ring);
            let c = center(&ps);
            // Run as a face filling it would run, the loop's Newell normal faces away from the part.
            let n = newell(&ps);
            if !(length(&n) > 0.0) {
                return refuse(format!("the opening at {} faces no way (its edge encloses no area); select another opening", point_text(&c)));
            }
            let rim = (0..ring.len()).map(|i| ekey(ring[i], ring[(i + 1) % ring.len()])).collect();
            let attr = w.all.attr(w.m.tris[user as usize].face).to_vec();
            Ok(End { ring, dir: unit_recip(&n), center: c, attr, removed: vec![], rim })
        }
    }
}

fn region_end(region: &[u32], side: &Arc<Mesh>, offset: u32, w: &Whole, what: &str) -> Result<End, SohError> {
    let refuse = |text: String| Err(no(what, text));
    let faces = side.faces();
    if let Some(i) = region.iter().find(|i| **i >= faces) {
        return refuse(format!("face {i} isn't one of the part's faces (0 to {})", f64::from(faces) - 1.0));
    }
    if region.is_empty() {
        return refuse("an end's region has no faces; select at least one".into());
    }
    let mut removed: Vec<u32> = region.iter().map(|i| i + offset).collect();
    removed.sort();
    removed.dedup();
    let region_tris = faces_to_tris(&w.m, &removed.iter().copied().collect::<JsSet<u32>>());
    let mut loops = region_loops(&w.m, &region_tris, what)?;
    if loops.len() != 1 {
        let place = center(&w.points(&loops.concat()));
        return refuse(format!("the region at {} has {} boundary loops; a bridge end needs one, so select faces whose edge goes round once", point_text(&place), loops.len()));
    }
    let ring = loops.remove(0);
    let c = center(&w.points(&ring));
    let mut sum = [0.0; 3];
    for ti in region_tris.iter() {
        let t = tri_of(&w.m.pos, w.m.tris[*ti as usize].v);
        if !tri_collapsed(&t) {
            // Twice the area times the outward normal of a triangle stored clockwise seen from outside.
            sum = add(&sum, &cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0])));
        }
    }
    if !(length(&sum) > 0.0) {
        return refuse(format!("the region at {} faces no way (its faces cancel or have no area); select faces that face one way", point_text(&c)));
    }
    let attr = w.all.attr(removed[0]).to_vec();
    Ok(End { ring, dir: unit_recip(&sum), center: c, attr, removed, rim: vec![] })
}

/// Where triangles x and y meet, for a message: where an edge of one crosses the other, else a corner of one on the other, else x's middle.
fn meet_point(x: &Tri, y: &Tri) -> Vec3 {
    for (s, t) in [(x, y), (y, x)] {
        for k in 0..3 {
            if let Some(c) = edge_crossing(&s[k], &s[(k + 1) % 3], t) {
                return add(&add(&scale(&t[0], c.w[0]), &scale(&t[1], c.w[1])), &scale(&t[2], c.w[2]));
            }
        }
    }
    for (s, t) in [(x, y), (y, x)] {
        if let Some(p) = s.iter().find(|p| length(&sub(&closest_on_tri(p, t), p)) <= FUZZ) {
            return *p;
        }
    }
    center(x)
}

/// Whether a tube quad (corners counter-clockwise seen from outside) folds over: an edge under MIN_EDGE_FT, no area, or neither diagonal splitting it into two triangles that face its way (the test faces_from_corners splits a quad by).
pub(crate) fn folds(ps: &[Vec3; 4]) -> bool {
    if (0..4).any(|i| !(length(&sub(&ps[(i + 1) % 4], &ps[i])) >= MIN_EDGE_FT)) {
        return true;
    }
    let nn = newell(ps);
    if !(length(&nn) > 0.0) {
        return true;
    }
    let along = |i: usize, j: usize, k: usize| {
        let c = cross(&sub(&ps[j], &ps[i]), &sub(&ps[k], &ps[i]));
        let longest = js_max(js_max(length(&sub(&ps[j], &ps[i])), length(&sub(&ps[k], &ps[j]))), length(&sub(&ps[i], &ps[k])));
        length(&c) / longest > FUZZ && dot(&c, &nn) > 0.0
    };
    !((along(0, 1, 2) && along(0, 2, 3)) || (along(1, 2, 3) && along(1, 3, 0)))
}

/// `faces` moved by `d`, positions only.
fn moved_faces(faces: &Arc<Mesh>, d: &Vec3) -> Arc<Mesh> {
    let mut c = Columns::of(faces);
    c.pos = faces.shape.pos.map(|p| clean(&add(p, d)));
    c.finish(Some(faces))
}

/// An end moved by `d`: an opening's edge moves with its mesh; a region's face indices stay.
fn moved_end(end: &BridgeEndFaces, d: &Vec3) -> BridgeEndFaces {
    let BridgeEndFaces::Opening { opening } = end else { return end.clone() };
    BridgeEndFaces::Opening {
        opening: match opening {
            EdgeRef::Near { near } => EdgeRef::Near { near: add(near, d) },
            EdgeRef::AB { a, b } => EdgeRef::AB { a: add(a, d), b: add(b, d) },
        },
    }
}

// ------------------------------------------------------------------ what was asked, and the hints

/// What a bridge is built from.
#[derive(Clone, Copy)]
struct Given<'a> {
    a: &'a Arc<Mesh>,
    end_a: &'a BridgeEndFaces,
    b: Option<&'a Arc<Mesh>>,
    end_b: &'a BridgeEndFaces,
    what: &'a str,
    names: &'a [String; 2],
    others: f64,
}

/// A hint's words and the one value they name, as data.
struct Said {
    text: String,
    suggest: Value,
}

fn said(text: String, path: &str, value: f64) -> Said {
    let mut o = Map::new();
    o.insert("op".into(), Value::Str("bridge".into()));
    o.insert("path".into(), Value::List(vec![Value::Str("opts".into()), Value::Str(path.into())]));
    o.insert("value".into(), Value::Num(value));
    Said { text, suggest: Value::Obj(o) }
}

/// A bridge being built. `hints` is false for a try of another twist or move, whose refusals name no other value.
struct Ask<'a> {
    g: Given<'a>,
    o: &'a CheckedOptions,
    hints: bool,
}

impl Ask<'_> {
    fn no(&self, text: String) -> SohError {
        no(self.g.what, text)
    }

    /// The refusal `text` with what a hint advises, or `else_` when there is none.
    fn advise(&self, text: &str, hint: Option<Said>, else_: &str) -> SohError {
        match hint {
            Some(h) => SohError::with_suggest(format!("{}: {text}; {}", self.g.what, h.text), h.suggest),
            None => self.no(format!("{text}; {else_}")),
        }
    }

    /// The first of `tries` that builds, `with` it set in the options.
    fn first(&self, tries: &[f64], with: &dyn Fn(&mut CheckedOptions, f64)) -> Option<f64> {
        let mut build = |x: &f64| {
            let mut o = self.o.clone();
            with(&mut o, *x);
            bridge(&Ask { g: self.g, o: &o, hints: false }).is_ok()
        };
        if self.hints { builds_hint(tries, &mut build, &mut { tries.len() }) } else { None }
    }

    /// A strength tried, for a smooth tube that folds or runs into something; None when none builds or straight.
    fn strength_hint(&self) -> Option<Said> {
        if !self.o.smooth {
            return None;
        }
        let st = self.first(&STRENGTH_TRIES.map(|k| k * self.o.strength), &|o, x| o.strength = x)?;
        let shown = parse_js_number(&to_fixed(st, 3));
        Some(said(format!("strength {} builds", to_js_string(shown)), "strength", shown))
    }

    /// The count (2 or 3) of segments that builds where one segment zips two loops far apart; None unless the end counts differ and there is one segment.
    fn segments_hint(&self, zips: bool, s: usize) -> Option<Said> {
        if !zips || s != 1 {
            return None;
        }
        let n = self.first(&SEGMENT_TRIES, &|o, x| o.segments = Some(x))?;
        Some(said(format!("{n} segments builds"), "segments", n))
    }

    /// Refuses a tube too thin: `h` feet across at `p`, `close` when its ends are too close rather than side by side. A smooth tube names a smaller strength that builds first (long handles bunch the rings up), else a move.
    fn too_thin(&self, ea: &End, h: f64, p: &Vec3, close: bool) -> SohError {
        let thick = if h * FT_TO_M * 1000.0 < 0.05 { "under 0.1 mm".to_owned() } else { metres(h, None) };
        let why = format!("the ends are {}, so the tube would be {thick} thick at {}", if close { "too close together" } else { "nearly side by side" }, point_text(p));
        if let Some(st) = self.strength_hint() {
            return self.advise(&why, Some(st), "");
        }
        let g = &self.g;
        let further = g.b.filter(|_| self.hints).and_then(|b| {
            let mut build = |mm: &f64| {
                let d = scale(&ea.dir, mm / 1000.0 / FT_TO_M);
                let (b, end_b) = (moved_faces(b, &d), moved_end(g.end_b, &d));
                bridge(&Ask { g: Given { b: Some(&b), end_b: &end_b, ..*g }, o: self.o, hints: false }).is_ok()
            };
            builds_hint(&FURTHER_MM, &mut build, &mut { FURTHER_MM.len() })
        });
        let go = further.map(|mm| format!("move {} {} further out along the way the end at {} faces, which builds", g.names[1], metres(mm / 1000.0 / FT_TO_M, None), point_text(&ea.center)));
        if close {
            return self.no(format!("{why}; {}", go.as_deref().unwrap_or("move the ends further apart")));
        }
        self.no(format!("{why}; turn the ends to face each other, or {}", go.as_deref().unwrap_or("move them further apart")))
    }

    /// Refuses a tube that folds over `place`: the twist within TWIST_TRIES that builds, else segments, else a strength, else what to change.
    fn folded(&self, place: &str, n: usize, zips: bool, s: usize) -> SohError {
        let mut twists: Vec<f64> = vec![];
        for d in 1..=TWIST_TRIES {
            for d in [-f64::from(d), f64::from(d)] {
                let t = self.o.twist + d;
                if turned(t - self.o.twist, n) != 0 && !twists.contains(&t) {
                    twists.push(t);
                }
            }
        }
        let advice = self.first(&twists, &|o, x| o.twist = x).map(|t| said(format!("twist {} builds", to_js_string(t)), "twist", t)).or_else(|| self.segments_hint(zips, s)).or_else(|| self.strength_hint());
        self.advise(&format!("the bridge folds over {place}: the ends meet at too sharp an angle for their points to pair up there"), advice, "turn the ends to face each other more squarely")
    }
}

/// A whole number of points round a loop of `n`, from 0 up.
fn turned(x: f64, n: usize) -> usize {
    let n = n as f64;
    (((x % n) + n) % n) as usize
}

fn better(cost: f64, best: f64) -> bool {
    cost < best - LEAST_SQUARES_TIE * js_max(cost, if best == f64::INFINITY { 0.0 } else { best })
}

/// The rotation, of `n`, that costs least; a tie goes to the lowest.
pub(crate) fn best_turn(n: usize, cost: &dyn Fn(usize) -> f64) -> usize {
    let mut best = (0, f64::INFINITY);
    for r in 0..n {
        let c = cost(r);
        if better(c, best.1) {
            best = (r, c);
        }
    }
    best.0
}

/// The sum of the squared distances of pairs of points.
fn squares<'p>(pairs: impl Iterator<Item = (&'p Vec3, &'p Vec3)>) -> f64 {
    pairs.fold(0.0, |s, (p, q)| {
        let d = sub(p, q);
        s + dot(&d, &d)
    })
}

/// Each point's distance along `ps` (closed) from its first, and the whole length last.
pub(crate) fn lengths_of(ps: &[Vec3]) -> Vec<f64> {
    let mut c = vec![0.0];
    for i in 1..=ps.len() {
        c.push(c[i - 1] + length(&sub(&ps[i % ps.len()], &ps[i - 1])));
    }
    c
}

/// Which end is zipped to its ring: the one with fewer points.
#[derive(Clone, Copy, PartialEq)]
enum Small {
    A,
    B,
}

/// Where the rails run: from a[i] to b[i], with the welded ids of their ends. A resampled end's points only start the rails and are never corners, since the smaller loop itself is zipped to the next ring; its ids are ones no point has.
struct Rails {
    a: Vec<Vec3>,
    b: Vec<Vec3>,
    ids_a: Vec<u32>,
    ids_b: Vec<u32>,
    /// The fraction round the loop each rail starts at: the larger loop's own arc-length fractions.
    fracs: Vec<f64>,
    /// Where the smaller loop is resampled corner to corner: the fraction round the smaller loop each rail starts at.
    small_fracs: Option<Vec<f64>>,
}

/// The two loops' clear corners, B's turned to the rotation that brings them nearest A's, when both have the same number (MIN_PAIRED_CORNERS or more).
struct Paired {
    a: Vec<usize>,
    b: Vec<usize>,
}

fn pair_corners(pa: &[Vec3], pr: &[Vec3]) -> Option<Paired> {
    let (ca, cb) = (hard_corners(pa), hard_corners(pr));
    let f = ca.len();
    if f < MIN_PAIRED_CORNERS || cb.len() != f {
        return None;
    }
    let best = best_turn(f, &|k| squares((0..f).map(|i| (&pa[ca[i]], &pr[cb[(i + k) % f]]))));
    let b = (0..f).map(|i| cb[(i + best) % f]).collect();
    Some(Paired { a: ca, b })
}

/// The smaller loop at each of `fs` (rising, from 0) of its length; `cs` are its points' distances along it.
fn resample(sp: &[Vec3], cs: &[f64], fs: &[f64]) -> Vec<Vec3> {
    let n = sp.len();
    let mut i = 0;
    fs.iter()
        .map(|f| {
            let target = f * cs[n];
            while i + 1 < n && cs[i + 1] <= target {
                i += 1;
            }
            let (p, q) = (&sp[i], &sp[(i + 1) % n]);
            let t = (target - cs[i]) / (cs[i + 1] - cs[i]);
            if t == 0.0 { *p } else { clean(&add(p, &scale(&sub(q, p), t))) }
        })
        .collect()
}

/// Whole loops joined point for point: B's start is where the sum of squared distances to loop A is least, then turned by `twist`.
fn even_rails(ids_a: &[u32], rev: &[u32], pa: &[Vec3], pr: &[Vec3], twist: f64) -> Rails {
    let n = pa.len();
    let best = best_turn(n, &|r| squares((0..n).map(|i| (&pa[i], &pr[(i + r) % n]))));
    let start = turned(best as f64 + twist, n);
    let c = lengths_of(pa);
    Rails {
        a: pa.to_vec(),
        b: (0..n).map(|i| pr[(i + start) % n]).collect(),
        ids_a: ids_a.to_vec(),
        ids_b: (0..n).map(|i| rev[(i + start) % n]).collect(),
        fracs: (0..n).map(|i| c[i] / c[n]).collect(),
        small_fracs: None,
    }
}

/// `x || y` for a length: y for 0.
fn or(x: f64, y: f64) -> f64 {
    if x == 0.0 || x.is_nan() { y } else { x }
}

/// With different counts, the larger loop (`l_ids` at `lp`, `lc` its paired corners) keeps every point and the smaller (`sp`, `sc`) is resampled at the same fractions of its own length, from its first point; the larger loop's start is matched by least squares against that resampling, then turned by `twist`. Where that leaves a corner of the larger loop off every corner of the smaller, corner to corner instead: each side between two paired corners resampled by its own arc length.
#[allow(clippy::too_many_arguments)]
fn uneven_rails(small: Small, l_ids: &[u32], lp: &[Vec3], lc: &[usize], sp: &[Vec3], sc: &[usize], twist: f64) -> Rails {
    let (n, nsp) = (lp.len(), sp.len());
    let (cl, cs) = (lengths_of(lp), lengths_of(sp));
    // The larger loop's fractions from point r.
    let fractions_from = |r: usize| -> Vec<f64> {
        (0..n)
            .map(|j| {
                let d = cl[(r + j) % n] - cl[r];
                (if d < 0.0 { d + cl[n] } else { d }) / cl[n]
            })
            .collect()
    };
    let best = best_turn(n, &|r| {
        let q = resample(sp, &cs, &fractions_from(r));
        squares((0..n).map(|j| (&lp[(r + j) % n], &q[j])))
    });
    let mut start = turned(best as f64 + twist, n);
    let mut fracs = fractions_from(start);
    let mut s_res = resample(sp, &cs, &fracs);
    let mut small_fracs = None;
    // Judged on the untwisted match, so a twist turns either pairing alike.
    let plain = if lc.is_empty() { vec![] } else { resample(sp, &cs, &fractions_from(best)) };
    let corners_meet = lc.iter().all(|j| sc.iter().any(|c| length(&sub(&plain[(j + n - best) % n], &sp[*c])) <= SNAP_FT));
    if !corners_meet {
        // The smaller loop's corners in rising order of arc, each with the larger loop's corner paired to it.
        let mut order: Vec<(f64, f64)> = sc.iter().zip(lc).map(|(c, j)| (cs[*c], cl[*j])).collect();
        order.sort_by(|p, q| p.0.total_cmp(&q.0));
        let (len_l, len_s) = (cl[n], cs[nsp]);
        let round = |d: f64, l: f64| ((d % l) + l) % l;
        // Where on the smaller loop (a length from its first point) the larger loop's place `x` (a length from its first point) goes.
        let across = |x: f64| {
            for (i, p) in order.iter().enumerate() {
                let q = &order[(i + 1) % order.len()];
                let side = or(round(q.1 - p.1, len_l), len_l);
                let into = round(x - p.1, len_l);
                if into < side {
                    let y = p.0 + (into / side) * or(round(q.0 - p.0, len_s), len_s);
                    return if y >= len_s { y - len_s } else { y };
                }
            }
            0.0
        };
        let ys: Vec<f64> = (0..n).map(|j| across(cl[turned(j as f64 - twist, n)])).collect();
        // The rails start with the one that meets the smaller loop first after its first point, so they rise round it.
        let first = (1..n).fold(0, |f, j| if ys[j] < ys[f] { j } else { f });
        let fs: Vec<f64> = (0..n).map(|i| ys[(first + i) % n] / len_s).collect();
        if fs.windows(2).all(|w| w[1] >= w[0]) {
            start = first;
            fracs = fractions_from(start);
            s_res = resample(sp, &cs, &fs);
            small_fracs = Some(fs);
        }
    }
    let ids: Vec<u32> = (0..n).map(|i| l_ids[(i + start) % n]).collect();
    let pos: Vec<Vec3> = (0..n).map(|i| lp[(i + start) % n]).collect();
    let none: Vec<u32> = (0..n as u32).map(|i| u32::MAX - i).collect();
    match small {
        Small::A => Rails { a: s_res, ids_a: none, b: pos, ids_b: ids, fracs, small_fracs },
        Small::B => Rails { a: pos, ids_a: ids, b: s_res, ids_b: none, fracs, small_fracs },
    }
}

/// `a` (one part's faces) with a tube built from end `end_a` to end `end_b`. `b` is the other part's faces for end_b, whose faces then join a's (after them), or None when both ends are in `a`. Each end gives one loop:
/// - a region: the boundary of those faces (indices into the end's own faces), which must go round once; the faces are removed, and the end leaves along the region's mean normal (its triangles' normals weighted by area);
/// - an opening: the open loop through the named edge, every edge of it open; it leaves along the loop's Newell normal, taken the way a face filling the opening would run, which faces away from the part.
///
/// The ends must face each other: each end's way out has to point towards the other's loop center. Loop B is taken in reverse so the tube faces out, and its start is the rotation with the least sum of squared distances to loop A's points (ties to the lowest), then moved `twist` points. Ends of different point counts, and loops of one count whose sides between paired corners hold different numbers of points, are joined as uneven_rails says. Each rail is cut into `segments`: straight (1 when left out), or with `curve: 'smooth'` a cubic leaving each end along its way out (segments by SMOOTH_STEP_DEG when left out, at most MAX_SMOOTH_SEGMENTS). The tube's faces are quads where flat, else two triangles each; the zip's are triangles. The tube is lit by smooth_normals over the tube alone, so the parts' corners keep their normals and the junction stays a hard edge. UVs: u the fraction of the larger loop's perimeter from its start (a zipped loop's own points take their fraction of its own), v the distance along the rail over loop A's perimeter. The tube takes end_a's first face's attributes (a region) or those of the face beside the named edge (an opening), with `face_attributes` over them.
///
/// Faces not removed come back as they were, in order; the tube's faces come last; `zipped` says which end was zipped where the counts differ. (`what` is "can't bridge" when left out, `names` ['the mesh', 'the other mesh'], `others`, the rest of the design's triangles, 0.)
#[allow(clippy::too_many_arguments)]
pub fn bridge_faces(a: &Arc<Mesh>, end_a: &BridgeEndFaces, b: Option<&Arc<Mesh>>, end_b: &BridgeEndFaces, opts: &BridgeOptions, what: Option<&str>, names: Option<&[String; 2]>, others: Option<f64>) -> Result<Bridged, SohError> {
    let what = what.unwrap_or("can't bridge");
    let own = ["the mesh".to_owned(), "the other mesh".to_owned()];
    let g = Given { a, end_a, b, end_b, what, names: names.unwrap_or(&own), others: others.unwrap_or(0.0) };
    bridge(&Ask { g, o: &checked_options(opts, what)?, hints: true })
}

/// A triangle of the tube: its points' ids, where it is, and the rail it starts at.
struct TubeTri {
    ids: [u32; 3],
    tri: Tri,
    rail: usize,
}

/// The tube's rings: ring 0 holds the rails' starts, the last their ends; the rest along the rails, with new ids after the mesh's.
struct Rings {
    n: usize,
    /// How many segments the rails are cut into.
    s: usize,
    pos: Vec<Vec<Vec3>>,
    ids: Vec<Vec<u32>>,
    fracs: Vec<f64>,
    /// Along each smooth rail, the distance of each ring: the sum of its steps.
    along: Option<Vec<Vec<f64>>>,
    rail_len: Vec<f64>,
    perimeter: f64,
}

impl Rings {
    fn u(&self, i: usize) -> f64 {
        if i == self.n { 1.0 } else { fround(self.fracs[i]) }
    }

    fn v(&self, k: usize, i: usize) -> f64 {
        let far = self.along.as_ref().map_or_else(|| (k as f64 / self.s as f64) * self.rail_len[i], |a| a[i][k]);
        fround(far / self.perimeter)
    }

    fn corner(&self, k: usize, i: usize) -> Corner {
        let c = i % self.n;
        Corner { pos: self.pos[k][c], uv: [self.u(i), self.v(k, c)], normal: [0.0, 0.0, 1.0], extra: vec![0] }
    }
}

type PointKey = [u64; 3];

/// A point by its numbers, to find that very point; -0 is 0.
fn key(p: &Vec3) -> PointKey {
    p.map(|x| (x + 0.0).to_bits())
}

/// The smaller end zipped to the ring next to it (zip_loop, every point of both used), as triangles. `s_ids` are its loop's ids the way the tube runs. None when it folds over.
fn zip_end(small: Small, end: &End, s_ids: &[u32], w: &Whole, r: &Rings, small_fracs: Option<&[f64]>, attr: &[u8], what: &str) -> Result<Option<(Arc<Mesh>, Vec<TubeTri>)>, SohError> {
    let (n, s, ns) = (r.n, r.s, s_ids.len());
    let s_pos = w.points(s_ids);
    let kr = if small == Small::A { 1 } else { s - 1 };
    let rp = &r.pos[kr];
    let tangent = |ps: &[Vec3], i: usize| sub(&ps[(i + 1) % ps.len()], &ps[(i + ps.len() - 1) % ps.len()]);
    let outward = |t: &Vec3, r: &Vec3| {
        let c = cross(t, r);
        let l = length(&c);
        if l > 0.0 { scale(&c, 1.0 / l) } else { [0.0; 3] }
    };
    // Each corner's normal faces out of the tube, as a tube quad's does (loop way across rail way), so the zip faces out.
    let end_way = if small == Small::A { end.dir } else { scale(&end.dir, -1.0) };
    let rail_way = |i: usize| if kr < s { sub(&r.pos[kr + 1][i], &rp[i]) } else { sub(&rp[i], &r.pos[kr - 1][i]) };
    let cs = lengths_of(&s_pos);
    // The far end's v: that of the rail whose start is nearest the point round the loop.
    let at = small_fracs.unwrap_or(&r.fracs);
    let v_end = |f: f64| {
        let j = (1..n).fold(0, |j, i| if (at[i] - f).abs() < (at[j] - f).abs() { i } else { j });
        r.v(s, if (1.0 - f).abs() < (at[j] - f).abs() { 0 } else { j })
    };
    let row: Vec<Corner> = (0..ns)
        .map(|i| {
            let f = cs[i] / cs[ns];
            Corner { pos: s_pos[i], uv: [fround(f), if small == Small::A { 0.0 } else { v_end(f) }], normal: outward(&tangent(&s_pos, i), &end_way), extra: vec![0] }
        })
        .collect();
    let ring: Vec<Corner> = (0..n).map(|i| Corner { pos: rp[i], uv: [r.u(i), r.v(kr, i)], normal: outward(&tangent(rp, i), &rail_way(i)), extra: vec![0] }).collect();
    let Ok(mut polys) = zip_loop(&row, &ring, attr, what, None) else { return Ok(None) };
    // The closing triangles meet the start points again: there they take u = 1, as the tube's closing column does.
    for p in polys.iter_mut().filter(|p| p.corners.iter().any(|c| c.uv[0] > 0.5)) {
        for c in p.corners.iter_mut().filter(|c| c.uv[0] == 0.0) {
            c.uv[0] = 1.0;
        }
    }
    let mut id_at: HashMap<PointKey, u32> = s_pos.iter().zip(s_ids).map(|(p, id)| (key(p), *id)).collect();
    let mut rail_at: HashMap<PointKey, usize> = HashMap::new();
    for (i, p) in rp.iter().enumerate() {
        id_at.insert(key(p), r.ids[kr][i]);
        rail_at.insert(key(p), i);
    }
    let made = faces_from_corners(&polys, what)?;
    let tris = made.shape.pos.view().tris().map(|t| {
        let tri = t.map(|p| *p);
        let rail = tri.iter().find_map(|p| rail_at.get(&key(p))).copied().unwrap_or(0);
        TubeTri { ids: tri.map(|p| id_at.get(&key(&p)).copied().unwrap_or(u32::MAX)), tri, rail }
    });
    let tris = tris.collect();
    Ok(Some((made, tris)))
}

/// bridge_faces for what was asked.
fn bridge(ask: &Ask<'_>) -> Result<Bridged, SohError> {
    let (g, o, what) = (&ask.g, ask.o, ask.g.what);
    let all = match g.b {
        None => g.a.clone(),
        Some(b) => {
            let mut all = MeshBuilder::new((g.a.corners_len() + b.corners_len()) / 3, (g.a.faces() + b.faces()) as usize);
            all.copy_faces(g.a, 0..g.a.faces());
            all.copy_faces(b, 0..b.faces());
            all.finish(None)
        }
    };
    let m = to_mesh(&all);
    let uses = two_faces_per_edge(&m, &if g.b.is_some() { format!("{} with {}", g.names[0], g.names[1]) } else { g.names[0].clone() }, what)?;
    let w = Whole { all, m, uses };
    let ea = end_of(g.end_a, g.a, 0, &w, true, what)?;
    let eb = end_of(g.end_b, g.b.unwrap_or(g.a), g.b.map_or(0, |_| g.a.faces()), &w, g.b.is_none(), what)?;

    if let Some(v) = eb.ring.iter().find(|v| ea.ring.contains(v)) {
        return Err(ask.no(format!("the two ends share a point at {}; select ends with no corner in common", w.at(*v))));
    }
    let (na, nb) = (ea.ring.len(), eb.ring.len());
    let n = na.max(nb);
    // Loop B reversed, so both loops run the same way round the tube.
    let rev: Vec<u32> = eb.ring.iter().rev().copied().collect();
    let (pa, pr) = (w.points(&ea.ring), w.points(&rev));
    let paired = pair_corners(&pa, &pr);
    // With the same count on both loops, whether some side between two paired corners has more points on one loop than
    // on the other: then no pairing point for point brings every corner to its corner, and loop B is resampled as a
    // smaller loop is.
    let uneven_sides = na == nb
        && paired.as_ref().is_some_and(|p| {
            let side = |c: &[usize], i: usize| (c[(i + 1) % c.len()] + n - c[i]) % n;
            (0..p.a.len()).any(|i| side(&p.a, i) != side(&p.b, i))
        });
    let small = if na < nb { Some(Small::A) } else if nb < na || uneven_sides { Some(Small::B) } else { None };
    if small.is_some() && n > MAX_ZIP_POINTS {
        let big = if small == Some(Small::A) { &eb } else { &ea };
        return Err(ask.no(format!("the end at {} has {n} points; ends of different point counts can have at most {MAX_ZIP_POINTS}, so select a smaller end", point_text(&big.center))));
    }
    if !(dot(&ea.dir, &sub(&eb.center, &ea.center)) > 0.0) || !(dot(&eb.dir, &sub(&ea.center, &eb.center)) > 0.0) {
        return Err(ask.no(format!(
            "the ends face away from each other (the end at {} and the end at {}); select ends that face each other, or move them so each faces the other",
            point_text(&ea.center),
            point_text(&eb.center)
        )));
    }

    let (ca, cb): (&[usize], &[usize]) = paired.as_ref().map_or((&[], &[]), |p| (&p.a, &p.b));
    let rails = match small {
        None => even_rails(&ea.ring, &rev, &pa, &pr, o.twist),
        Some(Small::A) => uneven_rails(Small::A, &rev, &pr, cb, &pa, ca, o.twist),
        Some(Small::B) => uneven_rails(Small::B, &ea.ring, &pa, ca, &pr, cb, o.twist),
    };

    // Smooth rails: each a cubic leaving its end along that end's way out, handles from the ends' centers' distance.
    let span = length(&sub(&eb.center, &ea.center));
    let cubics: Option<Vec<Cubic>> = o.smooth.then(|| rails.a.iter().zip(&rails.b).map(|(p, q)| rail_controls(p, q, &ea.dir, &eb.dir, span, o.strength)).collect());
    let segments = o.segments.unwrap_or_else(|| smooth_segments(cubics.as_deref().unwrap_or(&[])) as f64);
    // The rows of quads: every row, but the first where end A is zipped and the last where end B is.
    let zips = small.is_some();
    let ns = if small == Some(Small::A) { na } else { nb };

    // The triangle budget, from the loops: every quad of the tube is two stored triangles, flat or bent, and a zip
    // between loops of p and q points is p + q triangles.
    let removed: HashSet<u32> = ea.removed.iter().chain(&eb.removed).copied().collect();
    let kept: usize = (0..w.all.faces()).filter(|f| !removed.contains(f)).map(|f| w.all.tris(f).len()).sum();
    let rows = if zips { segments - 1.0 } else { segments };
    let total = g.others + kept as f64 + 2.0 * n as f64 * rows + if zips { (ns + n) as f64 } else { 0.0 };
    if total > max_shape_triangles() {
        return Err(over_budget(what, &format!("the bridge would leave the design with {}", triangles(total)), None, None));
    }
    let s = segments as usize;

    let points = w.m.pos.len();
    let mut pos: Vec<Vec<Vec3>> = Vec::with_capacity(s + 1);
    let mut ids: Vec<Vec<u32>> = Vec::with_capacity(s + 1);
    for k in 0..=s {
        if k == 0 || k == s {
            let (p, i) = if k == 0 { (&rails.a, &rails.ids_a) } else { (&rails.b, &rails.ids_b) };
            pos.push(p.clone());
            ids.push(i.clone());
            continue;
        }
        let t = k as f64 / s as f64;
        pos.push(match &cubics {
            Some(c) => c.iter().map(|c| cubic_at(c, t)).collect(),
            None => rails.a.iter().zip(&rails.b).map(|(p, q)| clean(&add(&scale(p, 1.0 - t), &scale(q, t)))).collect(),
        });
        ids.push((0..n).map(|i| (points + (k - 1) * n + i) as u32).collect());
    }
    let along = o.smooth.then(|| {
        (0..n)
            .map(|i| {
                let mut far = vec![0.0];
                for k in 1..=s {
                    far.push(far[k - 1] + length(&sub(&pos[k][i], &pos[k - 1][i])));
                }
                far
            })
            .collect::<Vec<Vec<f64>>>()
    });
    let rail_len: Vec<f64> = rails.a.iter().zip(&rails.b).map(|(p, q)| length(&sub(q, p))).collect();
    let perimeter = (0..na).fold(0.0, |sum, i| sum + length(&sub(&pa[(i + 1) % na], &pa[i])));
    let r = Rings { n, s, pos, ids, fracs: rails.fracs, along, rail_len, perimeter };
    // A rail cut shorter than the game keeps an edge: the ends all but touch.
    let mut shortest = (0, f64::INFINITY);
    for i in 0..n {
        let h = r.along.as_ref().map_or_else(|| r.rail_len[i] / s as f64, |a| a[i].windows(2).fold(f64::INFINITY, |m, x| js_min(m, x[1] - x[0])));
        if h < shortest.1 {
            shortest = (i, h);
        }
    }
    if !(shortest.1 >= MIN_EDGE_FT) {
        return Err(ask.too_thin(&ea, shortest.1, &scale(&add(&rails.a[shortest.0], &rails.b[shortest.0]), 0.5), true));
    }
    let attr = o.patch.as_ref().map_or_else(|| Ok(ea.attr.clone()), |p| patched_attr(&ea.attr, p))?;

    let zip = |side: Small| -> Result<Option<(Arc<Mesh>, Vec<TubeTri>)>, SohError> {
        if small != Some(side) {
            return Ok(None);
        }
        let (end, s_ids) = if side == Small::A { (&ea, &ea.ring) } else { (&eb, &rev) };
        match zip_end(side, end, s_ids, &w, &r, rails.small_fracs.as_deref(), &attr, what)? {
            None => Err(ask.folded(&format!("where the end at {} is zipped to its ring", point_text(&end.center)), n, zips, s)),
            made => Ok(made),
        }
    };
    let mut raw: Vec<Arc<Mesh>> = vec![];
    let mut tube: Vec<TubeTri> = vec![];
    let mut put = |made: Option<(Arc<Mesh>, Vec<TubeTri>)>| {
        if let Some((faces, tris)) = made {
            raw.push(faces);
            tube.extend(tris);
        }
    };
    put(zip(Small::A)?);
    let mut polys: Vec<Poly> = vec![];
    let mut fold = None;
    'rows: for k in usize::from(small == Some(Small::A))..s - usize::from(small == Some(Small::B)) {
        for i in 0..n {
            let corners = [r.corner(k, i), r.corner(k, i + 1), r.corner(k + 1, i + 1), r.corner(k + 1, i)];
            let ps = corners.each_ref().map(|c| c.pos);
            // The rails cross (or pinch) in this quad: the ends meet at too sharp an angle for these pairs.
            if folds(&ps) {
                fold = Some(center(&ps));
                break 'rows;
            }
            polys.push(Poly { corners: corners.to_vec(), attr: attr.clone() });
        }
    }
    if !polys.is_empty() {
        let made = faces_from_corners(&polys, what)?;
        // Every quad is two triangles, flat or bent.
        let first = usize::from(small == Some(Small::A));
        let tris = made.shape.pos.view().tris().enumerate().map(|(t, tri)| {
            let (k, i) = (first + t / 2 / n, t / 2 % n);
            let of = [(k, i), (k, (i + 1) % n), (k + 1, (i + 1) % n), (k + 1, i)];
            let id = |p: &Vec3| of.iter().find(|(k, i)| r.pos[*k][*i] == *p).map_or(u32::MAX, |(k, i)| r.ids[*k][*i]);
            TubeTri { ids: tri.map(id), tri: tri.map(|p| *p), rail: i }
        });
        let tris = tris.collect();
        put(Some((made, tris)));
    }
    if let Some(p) = fold {
        return Err(ask.folded(&format!("at {}", point_text(&p)), n, zips, s));
    }
    put(zip(Small::B)?);

    // No tube triangle thinner than the sliver line (is_sliver, as face_faults counts one) where that is a fault by the flat
    // face it lies in, of the tube and what it joins (hull/thin.rs): the thinnest is named. Its
    // ends are too close when its rails run more along end A's way out than across it, else nearly side by side.
    let mut thin: Vec<(f64, &TubeTri)> = vec![];
    for x in &tube {
        let [p, q, r] = &x.tri;
        let longest = js_max(js_max(length(&sub(q, p)), length(&sub(r, q))), length(&sub(p, r)));
        let h = length(&cross(&sub(q, p), &sub(r, p))) / longest;
        if is_sliver(h, longest) {
            thin.push((h, x));
        }
    }
    thin.sort_by(|a, b| a.0.total_cmp(&b.0));
    let too_thin = |(h, x): (f64, &TubeTri)| {
        let (i, j) = (x.rail, (x.rail + 1) % n);
        let rail = add(&sub(&rails.b[i], &rails.a[i]), &sub(&rails.b[j], &rails.a[j]));
        ask.too_thin(&ea, h, &center(&x.tri), dot(&rail, &ea.dir).abs() >= length(&cross(&rail, &ea.dir)))
    };

    // The tube must not meet the rest of the mesh, or itself, except where triangles share a point.
    let rest: Vec<usize> = (0..w.m.tris.len()).filter(|t| !removed.contains(&w.m.tris[*t].face)).collect();
    let rest_tris: Vec<Tri> = rest.iter().map(|t| tri_of(&w.m.pos, w.m.tris[*t].v)).collect();
    let rest_grid = TriGrid::new(&rest_tris);
    for x in &tube {
        let [lo, hi] = grown_box(&x.tri);
        for j in rest_grid.near(&lo, &hi) {
            let (y, t) = (&rest_tris[j as usize], &w.m.tris[rest[j as usize]]);
            if x.ids.iter().any(|v| t.v.contains(v)) || !triangles_meet(&x.tri, y) {
                continue;
            }
            let name = &g.names[usize::from(g.b.is_some() && t.face >= g.a.faces())];
            let text = format!("{what}: the bridge runs into {name} at {}; move the ends or what is between them so the tube has a clear way", point_text(&meet_point(&x.tri, y)));
            return Err(match ask.strength_hint() {
                Some(st) => SohError::with_suggest(format!("{text}, or {}", st.text), st.suggest),
                None => SohError::new(text),
            });
        }
    }
    let tube_grid = TriGrid::new(&tube.iter().map(|x| x.tri).collect::<Vec<_>>());
    for (i, x) in tube.iter().enumerate() {
        let [lo, hi] = grown_box(&x.tri);
        for y in tube_grid.near(&lo, &hi).into_iter().filter(|j| *j as usize > i).map(|j| &tube[j as usize]) {
            if x.ids.iter().any(|v| y.ids.contains(v)) || !triangles_meet(&x.tri, &y.tri) {
                continue;
            }
            let hint = ask.segments_hint(zips, s).or_else(|| ask.strength_hint());
            return Err(ask.advise(&format!("the bridge runs into itself at {}", point_text(&meet_point(&x.tri, &y.tri))), hint, "use ends that face each other more squarely"));
        }
    }

    let join = |parts: &[&Arc<Mesh>]| {
        let mut b = MeshBuilder::new(parts.iter().map(|m| m.corners_len() / 3).sum(), parts.iter().map(|m| m.faces() as usize).sum());
        parts.iter().for_each(|m| {
            b.copy_faces(m, 0..m.faces());
        });
        b
    };
    let raw = join(&raw.iter().collect::<Vec<_>>()).finish(None);
    let lit = smooth_normals(&raw, &SmoothNormalsOpts { crease_deg: Some(SMOOTH_CREASE_DEG), ..Default::default() })?;
    let mut c = Columns::of(&lit);
    c.nrm = lit.nrm.map(clean);
    let lit = c.finish(Some(&lit));
    let mut out = MeshBuilder::new(kept + lit.corners_len() / 3, (w.all.faces() + lit.faces()) as usize);
    for f in (0..w.all.faces()).filter(|f| !removed.contains(f)) {
        out.copy_face(&w.all, f);
    }
    out.copy_faces(&lit, 0..lit.faces());
    let faces = out.finish(None);
    if let Some(x) = first_noted(&faces, thin.into_iter().map(|x| (x.1.tri, x)).collect()) {
        return Err(too_thin(x));
    }
    // Closed apart from the ends going in (no open edge but an opening's own): closed coming out.
    let rims: HashSet<EdgeKey> = ea.rim.iter().chain(&eb.rim).copied().collect();
    if !w.uses.iter().any(|(e, users)| users.len() == 1 && !rims.contains(e)) {
        let name = format!("{} with the bridge", g.names[0]);
        check_closed_solid(what, &faces, &if g.b.is_some() { format!("{name} and {}", g.names[1]) } else { name })?;
    }
    let zipped = small.map(|x| BridgedZipped { at: if x == Small::A { ea.center } else { eb.center }, points: ns as u32, ring: n as f64 });
    Ok(Bridged { faces, tube_faces: f64::from(lit.faces()), zipped })
}
