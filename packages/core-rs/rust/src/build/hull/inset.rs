// SPDX-License-Identifier: MIT
//! Faces inset by an even border (build/hull/inset.ts): each point of the region's edge gets a new point at its mitre,
//! taken onto the region's own triangles, and a ring face joins each edge to its new copy. Where a face's own triangles
//! can't take the width it is cut again inside its new outline (recut.rs), so what fits is set by the outline and not by
//! how a face is cut into triangles. A refusal names another width only after building it.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::arrange::ekey;
use crate::build::hull::bevel::cut::orient2;
use crate::build::hull::faces::{faces_of, FaceKind};
use crate::build::hull::fold::{plane_of_loops, FACE_FLAT_FT};
use crate::build::hull::frames::point_text;
use crate::build::hull::hints::builds_hint;
use crate::build::hull::kernel::{bary_corner, faces_from_corners, mesh_faces, new_group, plane_axes, snap_text, triangles_meet, Corner, HullMesh, MeshTri, NO_GROUP, Poly, Tri, TriGrid, SNAP_FT};
use crate::build::hull::push_pull::{ascending, center, faces_to_tris, grown_box, metres, normal_of, region_loops, same_corner_data, short_edge, tri_of, with_border, Border, FT_TO_M, MAX_CREASE_STRETCH};
use crate::build::hull::quads::BadEdges;
use crate::build::hull::recut::{cut_again, hidden_lines, loops_of, split_sides, Cut, NewOutline, OldFace};
use crate::build::hull::refusal::Stop;
use crate::build::hull::regions::{held_corner, holder_of, PLANE_FT};
use crate::build::hull::slice::{json_text, thin3};
use crate::build::hull::thin::first_noted;
use crate::build::hull::welded_view::welded_view;
use crate::build::shapes::MIN_EDGE_FT;
use crate::checks::diagnostics_shape::SLIVER_ALTITUDE_FT;
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangles};
use crate::format::errors::SohError;
use crate::geometry::rasterise::{tri_collapsed, tri_normal};
use crate::js::jsmath::hypot2;
use crate::js::jsnum::{js_max, js_min, parse_js_number, to_fixed, to_js_string};
use crate::js::json::Map;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::FromValue;
use crate::model::names::check_options;
use crate::planned::Makers;
use crate::vec3::{add, cross, distance, dot, length, same_bytes, scale, sub, unit_recip, Vec2, Vec3};
use crate::wire::Value;
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How faces are inset.
#[derive(Clone)]
pub struct InsetOptions {
    /// Feet; how far the border reaches in from the edge, measured on the surface's tangent plane.
    pub width: f64,
    /// 'region' (the default): one border round the region's edge; 'each': every face inset on its own.
    pub mode: Option<InsetOptionsMode>,
}

named! {
    /// How faces are inset.
    pub enum InsetOptionsMode {
        Region = "region",
        Each = "each",
    }
}

/// What an inset made: the faces, and how many ring faces were added (the last ones).
#[derive(Clone)]
pub struct InsetResult {
    pub faces: Arc<Mesh>,
    pub ring_faces: f64,
}

#[derive(Clone)]
pub struct InsetOptionsResult {
    pub width: f64,
    pub each: bool,
}

/// The widths tried, in millimetres, for a refusal that says a wider inset builds.
const WIDER_MM: [f64; 5] = [5.0, 10.0, 20.0, 50.0, 100.0];
/// How many widths, a millimetre apart, are built down from the widest the halving found before a refusal names one.
const WIDEST_TRIES: usize = 4;
/// A ring sliver or short ring edge is the border being too narrow when the border is under this many times SLIVER_ALTITUDE_FT across; past it, an edge of the offset outline shrinking to nothing (too wide).
const NARROW_MARGIN: f64 = 1.25;

/// Twice the area times the outward normal of a triangle stored in the game's winding (clockwise seen from outside).
fn area_normal(t: &Tri) -> Vec3 {
    cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]))
}

/// How far `p` is from the line through a and b (from a, if they are one point).
fn from_line(p: &Vec3, [a, b]: [&Vec3; 2]) -> f64 {
    let d = sub(b, a);
    let l = length(&d);
    if l > 0.0 { length(&cross(&sub(p, a), &d)) / l } else { distance(p, a) }
}

/// The weights of `p` (taken square onto the triangle's plane) over the triangle's corners; None for a triangle with no area.
fn weights_of(p: &Vec3, t: &Tri) -> Option<[f64; 3]> {
    let n = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
    let nn = dot(&n, &n);
    if !(nn > 0.0) {
        return None;
    }
    let wa = dot(&cross(&sub(&t[2], &t[1]), &sub(p, &t[1])), &n) / nn;
    let wb = dot(&cross(&sub(&t[0], &t[2]), &sub(p, &t[2])), &n) / nn;
    Some([wa, wb, 1.0 - wa - wb])
}

/// A millimetre count as a length for a message: mm, cm or m.
pub(crate) fn mm_text(mm: f64) -> String {
    let short = |x: f64, places: u32| to_js_string(parse_js_number(&to_fixed(x, places)));
    if mm >= 1000.0 {
        format!("{} m", short(mm / 1000.0, 3))
    } else if mm >= 10.0 {
        format!("{} cm", short(mm / 10.0, 1))
    } else {
        format!("{} mm", to_js_string(mm))
    }
}

pub(crate) fn mm_to_ft(mm: f64) -> f64 {
    mm / 1000.0 / FT_TO_M
}

/// The inset's width as a suggestion: `mm` the whole millimetres the words name.
pub(crate) fn width_is(mm: f64) -> Value {
    let mut o = Map::new();
    o.insert("op".into(), Value::Str("inset".into()));
    o.insert("path".into(), Value::List(vec![Value::Str("opts".into()), Value::Str("width".into())]));
    o.insert("value".into(), Value::Num(mm_to_ft(mm)));
    Value::Obj(o)
}

/// A length as messages write it with "a" or "an" before it ("an 8.5 cm", "an 11 cm", "a 1.8 m"): by how its number is said.
pub(crate) fn with_a(text: &str) -> String {
    let whole = &text[..text.bytes().take_while(u8::is_ascii_digit).count()];
    let lead = if whole.is_empty() { "" } else { &whole[..(whole.len() - 1) % 3 + 1] };
    format!("{} {text}", if whole.starts_with('8') || lead == "11" || lead == "18" { "an" } else { "a" })
}

fn checked_width(width: f64, given: Option<&Value>, what: &str) -> Result<f64, SohError> {
    if width.is_finite() && width > 0.0 {
        return Ok(width);
    }
    Err(SohError::new(format!("{what}: width must be a number of feet above 0, got {}", json_text(given))))
}

/// The options as a caller gives them, checked; `what` begins the refusal.
fn read_options(opts: &Value, what: &str) -> Result<InsetOptions, SohError> {
    if matches!(opts, Value::Null | Value::Undef) {
        return Err(SohError::new(format!("{what}: give the options, at least {{ width }}")));
    }
    check_options(Some(opts), &["width", "mode"], "the options", what, &[], None)?;
    let empty = Map::new();
    let o = if let Value::Obj(o) = opts { o } else { &empty };
    let width = o.get("width");
    let width = checked_width(if let Some(Value::Num(x)) = width { *x } else { f64::NAN }, width, what)?;
    let mode = match o.get("mode") {
        None | Some(Value::Null | Value::Undef) => None,
        Some(Value::Str(s)) if InsetOptionsMode::from_name(s).is_some() => InsetOptionsMode::from_name(s),
        v => return Err(SohError::new(format!("{what}: mode must be 'region' or 'each', got {}", json_text(v)))),
    };
    Ok(InsetOptions { width, mode })
}

/// The checked options: the width (a number of feet above 0) and whether each face goes on its own.
pub fn inset_options(opts: &Value, what: &str) -> Result<InsetOptionsResult, SohError> {
    let o = read_options(opts, what)?;
    Ok(InsetOptionsResult { width: o.width, each: o.mode == Some(InsetOptionsMode::Each) })
}

/// `place` begins the refusal: "can't inset the faces of part 5".
impl FromValue for InsetOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        read_options(v, place)
    }
}

/// One boundary point of a unit: its welded id, where it is, the unit's mean normal there and its mitre for a width of 1.
struct BoundaryPoint {
    v: u32,
    p: Vec3,
    n: Vec3,
    mitre: Vec3,
}

/// A boundary edge a -> b and the region triangle it belongs to, with a's and b's places in it.
struct BoundaryEdge {
    a: u32,
    b: u32,
    owner: u32,
    ka: usize,
    kb: usize,
}

/// What is inset as one: the whole region, or one face of it in 'each' mode.
struct InsetUnit {
    tris: Vec<u32>,
    /// Its faces as the user has them, each by its triangles here, and whether it is flat.
    faces: Vec<(Vec<u32>, bool)>,
    points: Vec<Vec<BoundaryPoint>>,
    edges: Vec<Vec<BoundaryEdge>>,
    /// Each point's triangles in the unit.
    round: HashMap<u32, Vec<u32>>,
    /// The unit's plane, worked out when first asked for: None for a unit that isn't flat.
    flat: OnceCell<Option<Flat>>,
}

struct Plan<'a> {
    m: &'a HullMesh,
    units: Vec<InsetUnit>,
    /// Triangles of faces the region's edge parts, with the new number each has.
    parted: Vec<(u32, u32)>,
}

/// A flat unit's plane: its outward normal, a point on it, and its axes ((e1, e2, n) right-handed).
struct Flat {
    n: Vec3,
    o: Vec3,
    e1: Vec3,
    e2: Vec3,
    /// Whether all of it may be cut as one face: one attribute block, and one UV, normal and trailer at each point.
    one: bool,
}

impl Flat {
    fn to2(&self, q: &Vec3) -> Vec2 {
        let d = sub(q, &self.o);
        [dot(&d, &self.e1) + 0.0, dot(&d, &self.e2) + 0.0]
    }

    fn to3(&self, q: &Vec2) -> Vec3 {
        add(&self.o, &add(&scale(&self.e1, q[0]), &scale(&self.e2, q[1])))
    }
}

/// What went wrong first in a build, too wide or too narrow, and where, with the unit it went wrong in when that is known.
struct Bad {
    wide: bool,
    at: Vec3,
    unit: Option<usize>,
    /// Whether a thin triangle stopped it, which may be no fault by the face it lies in.
    thin: bool,
}

/// A build: refused outright, or the faces, or what went wrong.
type Built = Result<Result<InsetResult, Bad>, SohError>;

/// A plan, or a corner too sharp for an even border: where, and how far past the width its border would reach.
type Planned<'a> = Result<Plan<'a>, (Vec3, f64)>;

impl InsetUnit {
    /// The unit's plane when it is flat: its triangles face one way, and every corner lies within PLANE_FT of the widest one's plane or, as a flat face may, within FACE_FLAT_FT of the plane fitted to its edge.
    fn flat(&self, m: &HullMesh) -> Option<&Flat> {
        self.flat.get_or_init(|| self.find_plane(m)).as_ref()
    }

    fn find_plane(&self, m: &HullMesh) -> Option<Flat> {
        let at = |ti: &u32| tri_of(&m.pos, m.tris[*ti as usize].v);
        let mut seed: Option<Tri> = None;
        let mut most = 0.0;
        for ti in &self.tris {
            let t = at(ti);
            let a = length(&area_normal(&t));
            if a > most {
                most = a;
                seed = Some(t);
            }
        }
        let seed = seed?;
        let (mut n, mut o) = (unit_recip(&area_normal(&seed)), seed[0]);
        let off = |n: &Vec3, o: &Vec3| self.tris.iter().flat_map(at).map(|p| dot(&sub(&p, o), n).abs()).fold(0.0, js_max);
        if !(off(&n, &o) <= PLANE_FT) {
            let rings: Vec<Vec<Vec3>> = self.points.iter().map(|l| l.iter().map(|bp| bp.p).collect()).collect();
            let plane = plane_of_loops(rings.iter().map(|l| &l[..]))?;
            (n, o) = (plane.n, scale(&plane.n, plane.at));
            if !(off(&n, &o) <= FACE_FLAT_FT) {
                return None;
            }
        }
        if self.tris.iter().map(at).any(|t| !tri_collapsed(&t) && !(dot(&area_normal(&t), &n) > 0.0)) {
            return None;
        }
        let attr = &m.tris[self.tris[0] as usize].attr;
        let mut data: HashMap<u32, &Corner> = HashMap::new();
        let one = self.tris.iter().map(|ti| &m.tris[*ti as usize]).all(|t| same_bytes(&t.attr, attr) && t.v.iter().zip(&t.c).all(|(v, c)| same_corner_data(data.entry(*v).or_insert(c), c)));
        let [e1, e2] = plane_axes(&n);
        Some(Flat { n, o, e1, e2, one })
    }

    /// The unit's triangles in its plane, counterclockwise.
    fn in_plane(&self, m: &HullMesh, f: &Flat) -> Vec<[Vec2; 3]> {
        self.tris.iter().map(|ti| m.tris[*ti as usize].v).map(|v| [v[0], v[2], v[1]].map(|x| f.to2(&m.pos[x as usize]))).collect()
    }

    /// The corner of the unit's own triangles at a point of its plane.
    fn held(&self, m: &HullMesh, f: &Flat, old: &[[Vec2; 3]], q: &Vec2) -> Corner {
        let c = held_corner(m, self.tris[holder_of(old, q)], &f.to3(q), &f.n);
        Corner { pos: c.pos.map(|x| x + 0.0), ..c }
    }
}

/// Where each boundary point of a unit went: its new copy (two may share one), in the order made.
type NewOf = JsMap<u32, u32>;

/// The offset outline of a flat unit, worked out in its plane, with each copy's corner data. Each corner of the outline (a point where it turns) moves to its mitre. A point on a straight side between two corners moves square to the side onto the offset side, and where that would put it past the end of the offset side or within half the width of it, it shares the corner's new point: a slice leaves such points all along a cap's sides, and each moved on its own would run the offset outline back on itself. The new points are appended to `pos`. Err gives where the width is too much for the outline: a whole side of it shrinks to nothing or turns round.
fn flat_inner(m: &HullMesh, u: &InsetUnit, f: &Flat, width: f64, pos: &mut Vec<Vec3>) -> Result<(NewOf, HashMap<u32, Corner>), Vec3> {
    let old = u.in_plane(m, f);
    // Nearer the end of an offset side than this, the ring face between a point and the corner would be a sliver.
    let near = js_max(2.0 * SNAP_FT, width / 2.0);
    let mut new_of = NewOf::new();
    let mut corner: HashMap<u32, Corner> = HashMap::new();
    let mut place = |new_of: &mut NewOf, corner: &mut HashMap<u32, Corner>, v: u32, q: &Vec2| {
        let c = u.held(m, f, &old, q);
        new_of.set(v, pos.len() as u32);
        pos.push(c.pos);
        corner.insert(v, c);
    };
    for ring in &u.points {
        let n = ring.len();
        let p: Vec<Vec2> = ring.iter().map(|bp| f.to2(&bp.p)).collect();
        let off = |a: &Vec2, b: &Vec2, q: &Vec2| {
            let l = hypot2(b[0] - a[0], b[1] - a[1]);
            if l > 0.0 { orient2(a, b, q).abs() / l } else { hypot2(q[0] - a[0], q[1] - a[1]) }
        };
        // The outline's corners: the points off the line through their two neighbors.
        let mut turns: Vec<bool> = (0..n).map(|i| off(&p[(i + n - 1) % n], &p[(i + 1) % n], &p[i]) > PLANE_FT).collect();
        if turns.iter().filter(|t| **t).count() < 3 {
            turns = vec![true; n];
        }
        let turning = |turns: &[bool]| (0..n).filter(|i| turns[*i]).collect::<Vec<usize>>();
        let sides = |cs: &[usize]| (0..cs.len()).map(|k| (cs[k], cs[(k + 1) % cs.len()])).collect::<Vec<_>>();
        // The points of a side between its two corners.
        let between = |c0: usize, c1: usize| (1..n).map(move |k| (c0 + k) % n).take_while(move |i| *i != c1);
        // A point of a side that isn't on the straight line between the side's two corners is a corner too.
        for (c0, c1) in sides(&turning(&turns)) {
            for i in between(c0, c1) {
                if off(&p[c0], &p[c1], &p[i]) > 10.0 * PLANE_FT {
                    turns[i] = true;
                }
            }
        }
        let corners = turning(&turns);
        let inner: HashMap<usize, Vec2> = corners.iter().map(|i| (*i, f.to2(&add(&ring[*i].p, &scale(&ring[*i].mitre, width))))).collect();
        for i in &corners {
            place(&mut new_of, &mut corner, ring[*i].v, &inner[i]);
        }
        for (c0, c1) in sides(&corners) {
            let (a, b) = (inner[&c0], inner[&c1]);
            let side = [p[c1][0] - p[c0][0], p[c1][1] - p[c0][1]];
            let d = [b[0] - a[0], b[1] - a[1]];
            let l = hypot2(d[0], d[1]);
            // The offset side runs the way its side does, and has length: else the side has shrunk to nothing.
            if !(l >= MIN_EDGE_FT) || !(d[0] * side[0] + d[1] * side[1] > 0.0) {
                return Err(f.to3(&a));
            }
            for i in between(c0, c1) {
                let along = ((p[i][0] - a[0]) * d[0] + (p[i][1] - a[1]) * d[1]) / l;
                let end = if along < near { Some(c0) } else { (l - along < near).then_some(c1) };
                match end.map(|e| ring[e].v) {
                    Some(w) => {
                        if let (Some(id), Some(c)) = (new_of.get(&w).copied(), corner.get(&w).cloned()) {
                            new_of.set(ring[i].v, id);
                            corner.insert(ring[i].v, c);
                        }
                    }
                    None => place(&mut new_of, &mut corner, ring[i].v, &[a[0] + (d[0] * along) / l, a[1] + (d[1] * along) / l]),
                }
            }
        }
    }
    Ok((new_of, corner))
}

/// The outline of some triangles of the mesh once the points `new_of` names went to their copies, points that share one taken once: by places, in stored winding. None where a loop has fewer than three points left.
fn inner_loops(m: &HullMesh, tris: &[u32], new_of: &NewOf) -> Option<Vec<Vec<u32>>> {
    let loops = loops_of(m, tris).filter(|l| !l.is_empty())?;
    let once = |l: Vec<u32>| {
        let mut l: Vec<u32> = l.into_iter().map(|v| new_of.get(&v).copied().unwrap_or(v)).collect();
        l.dedup();
        while l.len() > 1 && l.first() == l.last() {
            l.pop();
        }
        (l.len() > 2).then_some(l)
    };
    loops.into_iter().map(once).collect()
}

/// One face cut again inside its new outline, what it carries read by place, so its picture stays. None where the outline isn't sound, or bends more than the face did, or the cut has a triangle the game would drop.
fn cut_face(m: &HullMesh, tris: &[u32], new_of: &NewOf, pos: &[Vec3], what: &str) -> Option<Cut> {
    let loops = inner_loops(m, tris, new_of)?;
    let off = |ls: &[Vec<u32>]| {
        let at: Vec<Vec<Vec3>> = ls.iter().map(|l| l.iter().map(|v| pos[*v as usize]).collect()).collect();
        plane_of_loops(at.iter().map(|l| &l[..])).map(|p| p.off)
    };
    if !(off(&loops)? <= js_max(FACE_FLAT_FT, off(&loops_of(m, tris)?)?)) {
        return None;
    }
    let cut = cut_again(&OldFace { m, tris }, &NewOutline { loops: &loops, lines: &hidden_lines(m, tris), pos }, what).ok()?;
    let bad = cut.tris.iter().any(|t| short_edge(&cut_places(&cut, t.v, pos)).is_some());
    (!bad).then_some(cut)
}

/// Where the corners of a cut's triangle are; `pos` as it was given.
fn cut_places(c: &Cut, v: [u32; 3], pos: &[Vec3]) -> Tri {
    v.map(|g| (g as usize).checked_sub(pos.len()).map_or_else(|| pos[g as usize], |k| c.border[k].1))
}

/// A flat unit cut again inside its offset outline: each of its faces by itself, those the border doesn't reach left out; or, where one of them can't be, all of it as one face, if it may be one. Each cut comes with the triangles it stands for. Err gives where the width is too much for the outline.
fn cut_unit(m: &HullMesh, u: &InsetUnit, f: &Flat, new_of: &NewOf, pos: &[Vec3], what: &str) -> Result<Vec<(Vec<u32>, Cut)>, Vec3> {
    let reached = |tris: &[u32]| tris.iter().any(|ti| m.tris[*ti as usize].v.iter().any(|v| new_of.has(v)));
    let cut = |tris: &[u32]| cut_face(m, tris, new_of, pos, what).map(|c| (tris.to_vec(), c));
    let each: Option<Vec<_>> = u.faces.iter().map(|x| &x.0[..]).filter(|l| reached(l)).map(cut).collect();
    if let Some(cuts) = each {
        return Ok(cuts);
    }
    if f.one && u.faces.len() > 1 {
        if let Some(c) = cut(&u.tris) {
            return Ok(vec![c]);
        }
    }
    Err(too_wide_at(u, f, new_of, pos))
}

/// Where an offset outline that isn't sound goes wrong: the middle of the first side of it that another side crosses, else its first point.
fn too_wide_at(u: &InsetUnit, f: &Flat, new_of: &NewOf, pos: &[Vec3]) -> Vec3 {
    let at = |v: u32| pos[new_of.get(&v).copied().unwrap_or(v) as usize];
    let sides: Vec<[Vec2; 2]> = u.edges.iter().flatten().map(|e| [e.a, e.b].map(|v| f.to2(&at(v)))).collect();
    let apart = |[a, b]: &[Vec2; 2], [c, d]: &[Vec2; 2]| orient2(a, b, c) * orient2(a, b, d) < 0.0;
    let crossed = sides.iter().enumerate().find(|(i, s)| sides[i + 1..].iter().any(|t| apart(s, t) && apart(t, s)));
    crossed.map_or_else(|| at(u.points[0][0].v), |(_, [a, b])| f.to3(&[(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]))
}

/// The loops of a unit made of one or two triangles with no edge on a T-junction or open rim: as region_loops gives them.
fn small_loops(m: &HullMesh, tris: &[u32]) -> Vec<Vec<u32>> {
    let mut edges: Vec<(u32, u32)> = tris.iter().map(|ti| m.tris[*ti as usize].v).flat_map(|v| (0..3).map(move |k| (v[(k + 1) % 3], v[k]))).filter(|(a, b)| a != b).collect();
    let all = edges.clone();
    edges.retain(|(a, b)| all.iter().filter(|e| ekey(e.0, e.1) == ekey(*a, *b)).count() == 1);
    let mut used: Vec<u32> = vec![];
    let mut loops = vec![];
    for (a, _) in &edges {
        let mut ring = vec![];
        let mut v = *a;
        while !used.contains(&v) {
            used.push(v);
            ring.push(v);
            // The last edge from a point, as a map of them has it.
            let Some(e) = edges.iter().rev().find(|e| e.0 == v) else { break };
            v = e.1;
        }
        if !ring.is_empty() {
            loops.push(ring);
        }
    }
    loops
}

/// The work an inset does whatever its width: the region checked and split into units, each unit's loops, and each boundary point's mean normal and mitre. A corner too sharp for an even border is given back (inset_as words it).
fn plan_inset<'a>(faces: &'a Arc<Mesh>, region: &JsSet<u32>, each: bool, what: &str, name: &str, others: f64) -> Result<Planned<'a>, SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    if let Some(i) = region.iter().find(|i| **i >= faces.faces()) {
        return refuse(format!("face {i} isn't one of the part's faces (0 to {})", f64::from(faces.faces()) - 1.0));
    }
    if region.is_empty() {
        return refuse("the region has no faces; select at least one".into());
    }
    let view = welded_view(faces);
    let m = &view.m;
    let seen = faces_of(view);
    let region_tris = faces_to_tris(m, region);
    // The rest of the part is left as it is, but for points that hidden lines put on the region's edge (split_sides).
    BadEdges::of(m, &view.uses).check(region_tris.iter().copied(), name, what)?;
    if !each && region_tris.len() == m.tris.len() {
        return refuse("the region takes in every face of the part, so it has no edge for a border to grow from; leave some faces out, or inset each face on its own (mode 'each')".into());
    }
    let sorted = ascending(&region_tris);
    // The region's faces as the user has them, each by its triangles in the region, in the order they are met.
    let mut own: JsMap<u32, Vec<u32>> = JsMap::new();
    sorted.iter().for_each(|ti| own.get_or_set(seen.of_tri[*ti as usize], Vec::new).push(*ti));
    // A face with stored faces outside the region too is two faces from now on.
    let mut parted = vec![];
    for (f, mine) in own.iter() {
        let all = &seen.all[*f as usize].tris;
        if mine.len() < all.len() {
            let rest: Vec<u32> = all.iter().copied().filter(|ti| !region_tris.has(ti)).collect();
            for part in [mine, &rest] {
                let group = if part.len() > 1 { new_group() } else { NO_GROUP };
                parted.extend(part.iter().map(|ti| (*ti, group)));
            }
        }
    }
    let groups: Vec<Vec<u32>> = if each { own.iter().map(|x| x.1.clone()).collect() } else { vec![sorted] };
    let uses = &view.uses;
    let mut units = vec![];
    let mut boundary = 0;
    for g in groups {
        // A face with an edge used once in the whole part (a T-junction there, or the part's open rim) goes through
        // region_loops, which refuses the T-junction, and so does one whose outline meets itself; any other is chained
        // here, as region_loops would.
        let closed = each && !g.iter().any(|ti| {
            let v = m.tris[*ti as usize].v;
            (0..3).any(|k| uses.get(&ekey(v[k], v[(k + 1) % 3])).is_some_and(|l| l.len() == 1))
        });
        let known = Some(&seen.all[seen.of_tri[g[0] as usize] as usize]).filter(|f| closed && f.tris.len() == g.len() && !f.loops.is_empty());
        let known = known.filter(|f| {
            let mut met = HashSet::new();
            f.loops.iter().flatten().all(|v| met.insert(*v))
        });
        let loops = match known {
            _ if closed && g.len() < 3 => small_loops(m, &g),
            // Stored winding is clockwise.
            Some(f) => f.loops.iter().map(|l| l.iter().rev().copied().collect()).collect(),
            None => region_loops(m, &g.iter().copied().collect(), what)?,
        };
        let mut round: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut owner: HashMap<(u32, u32), (u32, usize, usize)> = HashMap::new();
        for ti in &g {
            let v = m.tris[*ti as usize].v;
            for k in 0..3 {
                let l = round.entry(v[k]).or_default();
                if l.last() != Some(ti) {
                    l.push(*ti);
                }
                owner.insert((v[(k + 1) % 3], v[k]), (*ti, (k + 1) % 3, k));
            }
        }
        let mut points = vec![];
        let mut edges = vec![];
        for ring in loops {
            let n = ring.len();
            boundary += n;
            let mut pts = vec![];
            for i in 0..n {
                let v = ring[i];
                let p = m.pos[v as usize];
                let near = round[&v].iter().map(|ti| tri_of(&m.pos, m.tris[*ti as usize].v)).filter(|t| !tri_collapsed(t));
                let sum = near.fold([0.0; 3], |s, t| add(&s, &area_normal(&t)));
                if !(length(&sum) > 0.0) {
                    return refuse(format!("the faces round the corner at {} have no area, so they have no facing to inset across; remove them first", point_text(&p)));
                }
                let nrm = unit_recip(&sum);
                // Into the unit from the edge that runs along d, in the plane square to the mean normal.
                let into = |d: Vec3| {
                    let f = sub(&d, &scale(&nrm, dot(&d, &nrm)));
                    (length(&f) > 0.0).then(|| cross(&nrm, &unit_recip(&f)))
                };
                let in1 = into(sub(&p, &m.pos[ring[(i + n - 1) % n] as usize]));
                let in2 = into(sub(&m.pos[ring[(i + 1) % n] as usize], &p));
                let mitre = in1.zip(in2).and_then(|(a, b)| {
                    let c = dot(&a, &b);
                    (1.0 + c > 1e-12).then(|| scale(&add(&a, &b), 1.0 / (1.0 + c)))
                });
                let stretch = mitre.map_or(f64::INFINITY, |x| length(&x));
                match mitre {
                    Some(mitre) if stretch <= MAX_CREASE_STRETCH * (1.0 + 1e-9) => pts.push(BoundaryPoint { v, p, n: nrm, mitre }),
                    _ => return Ok(Err((p, stretch))),
                }
            }
            points.push(pts);
            edges.push((0..n).filter_map(|i| {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                owner.get(&(a, b)).map(|(owner, ka, kb)| BoundaryEdge { a, b, owner: *owner, ka: *ka, kb: *kb })
            }).collect());
        }
        let is_flat = |f: u32| seen.all[f as usize].kind == FaceKind::Flat;
        let faces = if each { vec![(g.clone(), is_flat(seen.of_tri[g[0] as usize]))] } else { own.iter().map(|(f, l)| (l.clone(), is_flat(*f))).collect() };
        units.push(InsetUnit { tris: g, faces, points, edges, round, flat: OnceCell::new() });
    }
    // Every boundary edge adds a ring quad: two stored triangles, flat or bent.
    check_total(others + m.tris.len() as f64 + 2.0 * boundary as f64, what)?;
    Ok(Ok(Plan { m, units, parted }))
}

fn check_total(total: f64, what: &str) -> Result<(), SohError> {
    if total > max_shape_triangles() {
        return Err(over_budget(what, &format!("the inset would leave the design with {}", triangles(total)), None, None));
    }
    Ok(())
}

/// Where a line from `t` along `n` first meets one of `tris` (the nearest along it): the point, the triangle and the weights there.
fn land_on(m: &HullMesh, tris: &[u32], t: &Vec3, n: &Vec3) -> Option<(Vec3, u32, [f64; 3])> {
    let mut best: Option<(f64, Vec3, u32, [f64; 3])> = None;
    for ti in tris {
        let tri = tri_of(&m.pos, m.tris[*ti as usize].v);
        let nt = cross(&sub(&tri[1], &tri[0]), &sub(&tri[2], &tri[0]));
        let den = dot(n, &nt);
        if !(den.abs() > 1e-12 * length(&nt)) {
            continue;
        }
        let s = dot(&sub(&tri[0], t), &nt) / den;
        let x = add(t, &scale(n, s));
        let Some(w) = weights_of(&x, &tri).filter(|w| w.iter().all(|k| *k >= -1e-9)) else { continue };
        if best.is_none_or(|b| s.abs() < b.0.abs()) {
            best = Some((s, x, *ti, w));
        }
    }
    best.map(|(_, x, ti, w)| (x.map(|c| c + 0.0), ti, w))
}

/// The inset of plan `p` at `width`. A flat region whose own triangles can't take the width is cut again inside its offset outline: a unit that is too wide the first way is built again that way where it is flat, and once a second unit needs it, every flat unit is. Where no way builds with no thin triangle, and one stopped it, both are tried again with thin triangles let through that are no fault (hull/thin.rs); if that fails too, the first refusal stands.
fn build(p: &Plan, faces: &Arc<Mesh>, width: f64, what: &str) -> Built {
    let mut stopped = false;
    let first = match build_ways(p, faces, width, what, false, &mut stopped)? {
        Err(bad) if stopped => bad,
        done => return Ok(done),
    };
    Ok(build_ways(p, faces, width, what, true, &mut stopped)?.map_err(|_| first))
}

/// build's ways in turn. `by_face`: a thin triangle is judged by the flat face it lies in, once all is made. Tells in `stopped` whether a thin one stopped any of them.
fn build_ways(p: &Plan, faces: &Arc<Mesh>, width: f64, what: &str, by_face: bool, stopped: &mut bool) -> Built {
    let mut flat: HashSet<usize> = HashSet::new();
    loop {
        let bad = match build_with(p, faces, width, what, &flat, by_face)? {
            Ok(r) => return Ok(Ok(r)),
            Err(bad) => bad,
        };
        *stopped |= bad.thin;
        let Some(ui) = bad.unit.filter(|ui| bad.wide && !flat.contains(ui) && p.units[*ui].flat(p.m).is_some()) else { return Ok(Err(bad)) };
        if flat.is_empty() {
            flat.insert(ui);
        } else {
            flat.extend((0..p.units.len()).filter(|ui| p.units[*ui].flat(p.m).is_some()));
        }
    }
}

/// build_ways, with the units in `flat` cut again inside their offset outlines and the others keeping their own triangles, but for a flat face of a bent unit whose own can't take the width.
fn build_with(p: &Plan, faces: &Arc<Mesh>, width: f64, what: &str, flat: &HashSet<usize>, by_face: bool) -> Built {
    let m = p.m;
    let bad = |wide: bool, at: Vec3, unit: usize| Ok(Err(Bad { wide, at, unit: Some(unit), thin: false }));
    // The triangles left thin, each with what it would be refused for.
    let mut thin: Vec<(Tri, Bad)> = vec![];
    let too_thin = |t: Tri, at: Vec3, wide: bool, unit: usize| (t, Bad { wide, at, unit: Some(unit), thin: true });
    let mut pos = m.pos.clone();
    let mut tris = m.tris.clone();
    p.parted.iter().for_each(|(ti, group)| tris[*ti as usize].group = *group);
    // The triangles that moved, each with its unit and where a refusal says it is.
    let mut changed: Vec<(u32, usize, Vec3)> = vec![];
    // Points that hidden lines put on the new outlines' sides.
    let mut border: Border = vec![];
    let mut removed = vec![false; tris.len()];
    let mut fresh: Vec<MeshTri> = vec![];
    // Each ring face with its corners' ids, the way it is to face, and its unit.
    let mut ring_polys: Vec<(Poly, Vec<u32>, Vec3, usize)> = vec![];
    let mut checked: Vec<([u32; 3], Tri)> = vec![];
    for (ui, u) in p.units.iter().enumerate() {
        let mut new_of = NewOf::new();
        // For a unit keeping its own triangles: each boundary point's corner where it lands, and the triangle round it
        // that the move runs into.
        let mut data_of: HashMap<u32, (Corner, u32)> = HashMap::new();
        let mut inner: Option<HashMap<u32, Corner>> = None;
        // For a unit cut again: which cut each triangle's face went into, and what the cuts carry at a side and at a point.
        let mut cut_of: HashMap<u32, usize> = HashMap::new();
        let mut at_side: HashMap<(u32, u32), [Corner; 2]> = HashMap::new();
        let mut at_point: HashMap<(usize, u32), Corner> = HashMap::new();
        if let Some(f) = u.flat(m).filter(|_| flat.contains(&ui)) {
            match flat_inner(m, u, f, width, &mut pos) {
                Err(at) => return bad(true, at, ui),
                Ok((ids, corners)) => {
                    new_of = ids;
                    inner = Some(corners);
                }
            }
        } else {
            for bp in u.points.iter().flatten() {
                let t = add(&bp.p, &scale(&bp.mitre, width));
                let Some((at, hit, w)) = land_on(m, &u.tris, &t, &bp.n) else { return bad(true, t, ui) };
                new_of.set(bp.v, pos.len() as u32);
                pos.push(at);
                let ht = &m.tris[hit as usize];
                // The triangle landed on, if it has the boundary point; else the one whose middle lies nearest the
                // move's way. Triangles there whose corner data at the point match its take the landed-on corner; the
                // others (across a seam or a crease in the lighting) carry their own on.
                let mut wedge = hit;
                if !ht.v.contains(&bp.v) {
                    let way = unit_recip(&sub(&t, &bp.p));
                    let mut most = f64::NEG_INFINITY;
                    for ti in &u.round[&bp.v] {
                        let c = center(&tri_of(&m.pos, m.tris[*ti as usize].v));
                        let d = dot(&unit_recip(&sub(&c, &bp.p)), &way);
                        if d > most {
                            most = d;
                            wedge = *ti;
                        }
                    }
                }
                data_of.insert(bp.v, (Corner { pos: at, ..bary_corner(&ht.c, &w) }, wedge));
            }
        }
        // The corner triangle `ti` of the unit has at boundary point v's new copy (its corner k).
        let corner_at = |ti: u32, k: usize| -> Corner {
            let t = &m.tris[ti as usize];
            let v = t.v[k];
            if let Some(inner) = &inner {
                return inner[&v].clone();
            }
            let (corner, wedge) = &data_of[&v];
            let w = &m.tris[*wedge as usize];
            if *wedge == ti || w.v.iter().position(|x| *x == v).is_some_and(|j| same_corner_data(&t.c[k], &w.c[j])) {
                return corner.clone();
            }
            weights_of(&corner.pos, &tri_of(&m.pos, t.v)).map_or_else(|| corner.clone(), |w| Corner { pos: corner.pos, ..bary_corner(&t.c, &w) })
        };
        // The points the unit's triangles use once inset: for the check that no new point lies on another.
        let mut ids: HashSet<u32> = HashSet::new();
        // Puts a cut in place of the triangles it stands for.
        let mut put = |old: &[u32], cut: Cut, given: usize, pos: &mut Vec<Vec3>, fresh: &mut Vec<MeshTri>| -> std::ops::Range<usize> {
            old.iter().for_each(|ti| removed[*ti as usize] = true);
            let (first, begin) = (pos.len() as u32, fresh.len());
            let id = |g: u32| if (g as usize) < given { g } else { first + g - given as u32 };
            for (k, (side, at)) in cut.border.into_iter().enumerate() {
                pos.push(at);
                border.push((side.map(id), first + k as u32));
            }
            // quad_of by the places in `fresh`, until all are known.
            fresh.extend(cut.tris.into_iter().map(|t| MeshTri { v: t.v.map(id), quad_of: t.quad_of.map(|q| begin as u32 + q), ..t }));
            begin..fresh.len()
        };
        // Where a refusal says triangle ti of a face goes wrong: its middle, but for a face of many, whose cut nobody sees,
        // at a point of the region's edge.
        let place = |ti: u32, face: &[u32]| {
            let v = m.tris[ti as usize].v;
            let on = v.iter().find(|v| new_of.has(v)).filter(|_| face.len() > 2);
            on.map_or_else(|| center(&tri_of(&m.pos, v)), |v| m.pos[*v as usize])
        };
        if let (Some(_), Some(f)) = (&inner, u.flat(m)) {
            let given = pos.len();
            let cuts = match cut_unit(m, u, f, &new_of, &pos, what) {
                Ok(cuts) => cuts,
                Err(at) => return bad(true, at, ui),
            };
            for (n, (old, cut)) in cuts.into_iter().enumerate() {
                cut_of.extend(old.iter().map(|ti| (*ti, n)));
                let made = put(&old, cut, given, &mut pos, &mut fresh);
                for t in &fresh[made] {
                    let now = tri_of(&pos, t.v);
                    if thin3(&now) {
                        let on = t.v.iter().find(|v| new_of.values().any(|x| x == *v)).copied().unwrap_or(t.v[0]);
                        thin.push(too_thin(now, pos[on as usize], true, ui));
                    }
                    for k in 0..3 {
                        at_side.insert((t.v[k], t.v[(k + 1) % 3]), [t.c[k].clone(), t.c[(k + 1) % 3].clone()]);
                        at_point.entry((n, t.v[k])).or_insert_with(|| t.c[k].clone());
                    }
                    checked.push((t.v, now));
                    ids.extend(t.v);
                }
            }
            if !by_face && !thin.is_empty() {
                return Ok(Err(thin.swap_remove(0).1));
            }
            for t in u.tris.iter().filter(|ti| !cut_of.contains_key(ti)).map(|ti| m.tris[*ti as usize].v) {
                checked.push((t, tri_of(&m.pos, t)));
                ids.extend(t);
            }
        } else {
            let bent = u.flat(m).is_none();
            // The triangles that stay, each with its face, in the order the mesh has them.
            let mut stay: Vec<(u32, &[u32])> = vec![];
            let moved = |ti: &u32| m.tris[*ti as usize].v.iter().any(|x| new_of.has(x));
            for (face, is_flat) in &u.faces {
                for &ti in face {
                    let t = &m.tris[ti as usize];
                    let new = &mut tris[ti as usize];
                    for k in 0..3 {
                        if let Some(id) = new_of.get(&t.v[k]) {
                            new.v[k] = *id;
                            new.c[k] = corner_at(ti, k);
                        }
                    }
                }
                let fails = |ti: &u32| {
                    let (src, now) = (tri_of(&m.pos, m.tris[*ti as usize].v), tri_of(&pos, tris[*ti as usize].v));
                    short_edge(&now).is_some() || normal_of(&src).is_some_and(|n| !normal_of(&now).is_some_and(|x| dot(&x, &n) > 0.0) || (thin3(&now) && !thin3(&src)))
                };
                // A flat unit is cut again whole, its points on straight sides placed anew (build_ways).
                if bent && *is_flat && face.len() > 1 && face.iter().any(|ti| moved(ti) && fails(ti)) {
                    let given = pos.len();
                    let better = cut_face(m, face, &new_of, &pos, what).filter(|c| by_face || !c.tris.iter().any(|t| thin3(&cut_places(c, t.v, &pos))));
                    if let Some(cut) = better {
                        let made = put(face, cut, given, &mut pos, &mut fresh);
                        for t in &fresh[made] {
                            let now = tri_of(&pos, t.v);
                            if thin3(&now) {
                                thin.push(too_thin(now, center(&now), true, ui));
                            }
                            checked.push((t.v, now));
                            ids.extend(t.v);
                        }
                        continue;
                    }
                }
                stay.extend(face.iter().map(|ti| (*ti, &face[..])));
            }
            stay.sort_unstable_by_key(|x| x.0);
            for (ti, face) in stay {
                let v = tris[ti as usize].v;
                ids.extend(v);
                if moved(&ti) {
                    changed.push((ti, ui, place(ti, face)));
                } else {
                    checked.push((v, tri_of(&m.pos, v)));
                }
            }
        }
        for e in u.edges.iter().flatten() {
            let o = &m.tris[e.owner as usize];
            let (Some(&a2), Some(&b2)) = (new_of.get(&e.a), new_of.get(&e.b)) else { continue };
            let outer = |k: usize, id: u32| Corner { pos: m.pos[id as usize], ..o.c[k].clone() };
            // What the cut beside it carries, stored winding running from b to a.
            let [at_b, at_a] = match (at_side.get(&(b2, a2)), cut_of.get(&e.owner)) {
                (Some(two), _) => two.clone(),
                (None, Some(n)) => [(b2, e.kb), (a2, e.ka)].map(|(id, k)| at_point.get(&(*n, id)).cloned().unwrap_or_else(|| corner_at(e.owner, k))),
                _ => [corner_at(e.owner, e.kb), corner_at(e.owner, e.ka)],
            };
            let mut corners = vec![outer(e.ka, e.a), outer(e.kb, e.b), at_b];
            let mut on = vec![e.a, e.b, b2];
            // Where the edge's two ends share one new point (flat_inner), the ring face there is a triangle.
            if a2 != b2 {
                corners.push(at_a);
                on.push(a2);
            }
            ring_polys.push((Poly { corners, attr: o.attr.clone() }, on, tri_normal(&tri_of(&m.pos, o.v)), ui));
        }
        // No new point on another point of the unit.
        for id in new_of.values() {
            let at = pos[*id as usize];
            if ids.iter().any(|x| x != id && !(distance(&pos[*x as usize], &at) >= MIN_EDGE_FT)) {
                return bad(true, at, ui);
            }
        }
    }

    // The region's triangles: none turned over, folded, collapsed or newly a sliver.
    for (ti, ui, at) in changed {
        let src = tri_of(&m.pos, m.tris[ti as usize].v);
        let v = tris[ti as usize].v;
        let now = tri_of(&pos, v);
        if let Some(k) = short_edge(&now) {
            return bad(true, now[k], ui);
        }
        if let Some(n) = normal_of(&src) {
            if !normal_of(&now).is_some_and(|x| dot(&x, &n) > 0.0) {
                return bad(true, at, ui);
            }
            if thin3(&now) && !thin3(&src) {
                thin.push(too_thin(now, at, true, ui));
                if !by_face {
                    return Ok(Err(thin.swap_remove(0).1));
                }
            }
        }
        checked.push((v, now));
    }

    // The ring: each quad facing the way the face it borders does, with no edge too short and no sliver.
    let mut ring_faces = MeshBuilder::new(2 * ring_polys.len(), ring_polys.len());
    for (poly, ids, facing, ui) in ring_polys {
        let ps: Vec<Vec3> = poly.corners.iter().map(|c| c.pos).collect();
        let n = ps.len();
        // A ring sliver or a short ring edge is the border being too narrow only when the border is near the sliver
        // altitude across: its inner corners that near the outer edge's line. Else it is an edge of the offset outline
        // shrinking to nothing, which is too wide.
        let across = js_min(from_line(&ps[n - 1], [&ps[0], &ps[1]]), from_line(&ps[2], [&ps[0], &ps[1]]));
        let wide = !(across < NARROW_MARGIN * SLIVER_ALTITUDE_FT);
        if !(distance(&ps[n - 1], &ps[0]) >= MIN_EDGE_FT && distance(&ps[2], &ps[1]) >= MIN_EDGE_FT) {
            return bad(wide, center(&ps), ui);
        }
        let folded = (0..if n == 4 { 4 } else { 1 }).any(|k| {
            let q = [ps[k], ps[(k + 1) % n], ps[(k + 2) % n]];
            // Counterclockwise seen from outside, so this cross product faces out.
            tri_collapsed(&q) || !(dot(&cross(&sub(&q[1], &q[0]), &sub(&q[2], &q[0])), &facing) > 0.0)
        });
        if folded || (n == 4 && !(distance(&ps[2], &ps[3]) >= MIN_EDGE_FT)) {
            return bad(true, center(&ps), ui);
        }
        let (corners, ids) = with_border(poly.corners, ids, &border, &pos);
        let (poly, middle) = (Poly { corners, attr: poly.attr }, center(&ps));
        let ps: Vec<Vec3> = poly.corners.iter().map(|c| c.pos).collect();
        let Ok(made) = faces_from_corners(std::slice::from_ref(&poly), what) else { return bad(true, middle, ui) };
        for t in made.shape.pos.view().tris() {
            let tri = t.map(|p| *p);
            if thin3(&tri) {
                thin.push(too_thin(tri, center(&tri), wide, ui));
                if !by_face {
                    return Ok(Err(thin.swap_remove(0).1));
                }
            }
            checked.push((tri.map(|q| ids[ps.iter().position(|x| *x == q).unwrap_or(0)]), tri));
        }
        ring_faces.copy_faces(&made, 0..made.faces());
    }

    // Nothing new meets anything else new except where they share a corner: two borders crossing, or a border crossing
    // the region's inner points.
    // A triangle with a point a hidden line put on a side touches the one that still has the whole side.
    let on_side = |x: &[u32; 3], y: &[u32; 3]| border.iter().any(|(side, g)| x.contains(g) && side.iter().all(|v| y.contains(v)));
    let grid = TriGrid::new(&checked.iter().map(|x| x.1).collect::<Vec<Tri>>());
    for (i, (ids, tri)) in checked.iter().enumerate() {
        let [lo, hi] = grown_box(tri);
        for j in grid.near(&lo, &hi) {
            let (other, y) = &checked[j as usize];
            if j as usize > i && !ids.iter().any(|v| other.contains(v)) && triangles_meet(tri, y) && !on_side(ids, other) && !on_side(other, ids) {
                return Ok(Err(Bad { wide: true, at: center(tri), unit: None, thin: false }));
            }
        }
    }

    if removed.contains(&true) {
        // Without the triangles a new cut replaced (each quad_of following its triangle to its new index),
        // then the fresh ones.
        let mut index: Vec<Option<u32>> = vec![None; tris.len()];
        for (n, i) in (0..tris.len()).filter(|i| !removed[*i]).enumerate() {
            index[i] = Some(n as u32);
        }
        let mut gone = removed.iter();
        tris.retain(|_| gone.next() == Some(&false));
        for t in &mut tris {
            t.quad_of = t.quad_of.and_then(|q| index[q as usize]);
        }
        let kept = tris.len() as u32;
        tris.extend(fresh.into_iter().map(|t| MeshTri { quad_of: t.quad_of.map(|q| kept + q), ..t }));
    }
    let mut made = HullMesh { pos, tris };
    if !border.is_empty() {
        split_sides(&mut made, &border);
    }
    let out = mesh_faces(&made, Some(faces), Some(what))?;
    let ring = ring_faces.finish(None);
    let mut all = MeshBuilder::new((out.corners_len() + ring.corners_len()) / 3, (out.faces() + ring.faces()) as usize);
    all.copy_faces(&out, 0..out.faces());
    all.copy_faces(&ring, 0..ring.faces());
    let all = all.finish(Some(faces));
    if let Some(bad) = first_noted(&all, thin) {
        return Ok(Err(bad));
    }
    Ok(Ok(InsetResult { faces: all, ring_faces: f64::from(ring.faces()) }))
}

/// The first of `tries` (in mm) that plan `p` builds. A build refused outright ends the search with its refusal.
fn first_built(p: &Plan, faces: &Arc<Mesh>, tries: &[f64], what: &str) -> Result<Option<f64>, SohError> {
    let mut refused = None;
    let found = builds_hint(
        tries,
        &mut |mm| match build(p, faces, mm_to_ft(*mm), what) {
            Ok(r) => r.is_ok(),
            Err(e) => {
                refused = Some(e);
                true
            }
        },
        &mut tries.len(),
    );
    refused.map_or(Ok(found), Err)
}

/// The widest width under `width` (refused as too wide) that plan `p` builds, in whole millimetres: halved down to a millimetre, then the top WIDEST_TRIES millimetres built down from there; None when none of those builds.
fn widest(p: &Plan, faces: &Arc<Mesh>, width: f64, what: &str) -> Result<Option<f64>, SohError> {
    let (mut good, mut bad) = (0.0, width);
    while bad - good > mm_to_ft(1.0) {
        let mid = (good + bad) / 2.0;
        if build(p, faces, mid, what)?.is_err_and(|b| b.wide) {
            bad = mid;
        } else {
            good = mid;
        }
    }
    let mm = (good * FT_TO_M * 1000.0 + 1e-9).floor();
    let tries: Vec<f64> = (0..WIDEST_TRIES).map(|k| mm - k as f64).filter(|x| *x >= 1.0).collect();
    first_built(p, faces, &tries, what)
}

/// For an 'each' inset refused at a sharp corner: the same faces inset as one region, checked by building. "at W" when the width asked for builds that way, "up to about X" when a narrower one does; None when the region can't be planned or nothing builds.
fn as_region(faces: &Arc<Mesh>, region: &JsSet<u32>, width: f64, what: &str, name: &str, others: f64) -> Result<Option<String>, SohError> {
    let Ok(Ok(p)) = plan_inset(faces, region, false, what, name, others) else { return Ok(None) };
    match build(&p, faces, width, what)? {
        Ok(_) => Ok(Some(format!("at {}", metres(width, None)))),
        Err(b) if !b.wide => Ok(None),
        Err(_) => Ok(widest(&p, faces, width, what)?.map(|mm| format!("up to about {}", mm_text(mm)))),
    }
}

/// `faces` (one part's welded mesh) with the region `region` (face indices) inset, as inset_faces does, with `what` beginning each refusal and `name` naming the faces in it ("part 5", "the mesh"). `others` is how many triangles the rest of the design holds (0 when left out), so the result is counted against the design's total before anything is built.
pub fn inset_as(faces: &Arc<Mesh>, region: &JsSet<u32>, opts: &InsetOptions, what: &str, name: &str, others: Option<f64>) -> Result<InsetResult, Stop> {
    let width = checked_width(opts.width, Some(&Value::Num(opts.width)), what)?;
    let each = opts.mode == Some(InsetOptionsMode::Each);
    let others = others.unwrap_or(0.0);
    let p = match plan_inset(faces, region, each, what, name, others)? {
        Ok(p) => p,
        Err((sharp, stretch)) => {
            let times = if stretch.is_finite() { to_js_string((stretch * 10.0 - 1e-9).ceil() / 10.0) } else { "endlessly many".to_owned() };
            let base = format!(
                "{what}: {} corner at {} is too sharp to inset evenly: its border would reach {times} times the width there, past the {MAX_CREASE_STRETCH} allowed, at any width",
                if each { "a face's" } else { "the region's" },
                point_text(&sharp)
            );
            // The stretch doesn't depend on the width, so no width is named; face by face, the same faces as one region
            // may build.
            let hint = if each { as_region(faces, region, width, what, name, others)? } else { None };
            return Err(SohError::new(match hint {
                Some(h) => format!("{base}; inset these faces as one region instead (mode 'region'), which builds {h}"),
                None => base,
            })
            .into());
        }
    };
    let bad = match build(&p, faces, width, what)? {
        Ok(first) => {
            // A flat region cut again may hold a few more triangles than the count made before building.
            check_total(others + (first.faces.corners_len() / 3) as f64, what)?;
            return Ok(first);
        }
        Err(bad) => bad,
    };
    let (this, place) = (with_a(&metres(width, None)), point_text(&bad.at));
    let said = if bad.wide {
        let base = format!("{what}: {this} inset is wider than the region allows at {place}");
        match widest(&p, faces, width, what)? {
            Some(mm) => SohError::with_suggest(format!("{base}; the widest that fits is about {}", mm_text(mm)), width_is(mm)),
            None => SohError::new(format!("{base}; inset fewer faces")),
        }
    } else {
        let base = format!("{what}: {this} inset is too narrow: its border has triangles under {} across at {place}", snap_text());
        let wider: Vec<f64> = WIDER_MM.into_iter().filter(|mm| mm_to_ft(*mm) > width).collect();
        match first_built(&p, faces, &wider, what)? {
            Some(mm) => SohError::with_suggest(format!("{base}; {} inset builds", with_a(&mm_text(mm))), width_is(mm)),
            None => SohError::new(format!("{base}; check the faces there for very short edges")),
        }
    };
    Err(said.into())
}

/// `faces` (one part's welded mesh) with the faces in `region` (indices into `faces`) inset by `opts.width` feet. (`what` is "can't inset" when left out.)
/// - 'region' (the default): one border round the region's edge, on each of its loops. Each boundary point gets a new point where its two boundary edges' lines, moved `width` into the region in the plane square to the region's mean normal there, meet: a mitre, refused past MAX_CREASE_STRETCH times the width. That point is taken along the mean normal onto the region's own triangles, so the shape doesn't change, and takes the corner data there. A ring quad joins each boundary edge to its new copy; its outer corners are the bordering region face's own, its inner ones the new points', and it takes that face's attributes.
/// - 'each': every face of the region (as the user has them: a flat face of many corners, a quad, or a triangle alone) inset on its own. Any faces may be given, the whole part included.
///
/// Faces outside the region come back as they were; the ring faces come last.
pub fn inset_faces(faces: &Arc<Mesh>, region: &JsSet<u32>, opts: &InsetOptions, what: Option<&str>) -> Result<InsetResult, Stop> {
    inset_as(faces, region, opts, what.unwrap_or("can't inset"), "the mesh", None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::kernel::{check_closed_solid, signed_volume};
    use crate::build::hull::push_pull::tests::{box_split_at, finned_box, kept_up_to, split_box, AT_FIN, LEFT};

    const FRONT: usize = 2;

    fn inset(m: &Arc<Mesh>, faces: &[u32], width: f64, mode: InsetOptionsMode) -> InsetResult {
        inset_faces(m, &faces.iter().copied().collect(), &InsetOptions { width, mode: Some(mode) }, None).ok().unwrap()
    }

    /// The front of the box has a fifth corner in the middle of its upper side: five ring faces, and one face inside them.
    #[test]
    fn each_takes_a_face_of_many_corners_as_one() {
        let m = split_box();
        let front = faces_of(welded_view(&m)).all[FRONT].stored.clone();
        assert_eq!(front.len(), 3);
        for mode in [InsetOptionsMode::Each, InsetOptionsMode::Region] {
            let r = inset(&m, &front, 0.5, mode);
            check_closed_solid("test", &r.faces, "the box").unwrap();
            assert!((signed_volume(&r.faces) - 32.0).abs() < 1e-6);
            assert_eq!(r.ring_faces, 5.0);
            let seen = faces_of(welded_view(&r.faces));
            // The six others, the face inside, and the ring.
            assert_eq!(seen.all.len(), 6 + 1 + 5);
            assert!(seen.all.iter().any(|f| f.loops[0].len() == 5 && f.tris.len() == 3));
        }
    }

    /// The fifth corner 0.3 from the end of its side goes past the end of the inner side at 0.4: it shares the corner there, and
    /// the face inside is cut again with four.
    #[test]
    fn a_face_its_own_triangles_cannot_take_in_is_cut_again() {
        let m = box_split_at(0.3);
        let front = faces_of(welded_view(&m)).all[FRONT].stored.clone();
        let r = inset(&m, &front, 0.4, InsetOptionsMode::Each);
        check_closed_solid("test", &r.faces, "the box").unwrap();
        assert!((signed_volume(&r.faces) - 32.0).abs() < 1e-6);
        assert_eq!(r.ring_faces, 5.0);
        assert_eq!(faces_of(welded_view(&r.faces)).all.len(), 6 + 1 + 5);
    }

    /// The top's two faces side by side, inset as one: each stays a face inside the ring, its picture in place.
    #[test]
    fn two_faces_in_one_plane_stay_two_inside_the_ring() {
        let m = split_box();
        let r = inset(&m, &[LEFT, LEFT + 1], 1.5, InsetOptionsMode::Region);
        check_closed_solid("test", &r.faces, "the box").unwrap();
        assert_eq!(r.ring_faces, 6.0);
        assert_eq!(faces_of(welded_view(&r.faces)).all.len(), 7 + 6);
        let f = &r.faces;
        assert!((0..f.corners_len() as u32).filter(|c| f.shape.pos.view().at(*c)[2] == 2.0).all(|c| (f.uv.at(c)[0] - f.shape.pos.view().at(c)[0]).abs() < 1e-6));
    }

    #[test]
    fn a_fin_is_in_the_way_only_beside_the_faces_inset() {
        let m = finned_box(3);
        let r = inset(&m, &[13], 0.5, InsetOptionsMode::Region);
        assert_eq!((r.ring_faces, r.faces.faces()), (4.0, m.faces() + 4));
        assert!(kept_up_to(8.0, &m, &r.faces));
        let beside = inset_faces(&m, &[4].into_iter().collect(), &InsetOptions { width: 0.5, mode: None }, None);
        assert!(beside.err().is_some_and(|e| SohError::from(e).message.contains(AT_FIN)));
    }
}
