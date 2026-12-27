// SPDX-License-Identifier: MIT
//! A region of faces pushed or pulled (build/hull/push-pull.ts): the region moves, a wall grows from each edge round it, and
//! where the move lies in the plane of the face beside an edge that face slides or stretches instead. Its own triangles
//! stretch with it while they can; where one comes out folded or thin the face is cut again from its new outline
//! (recut.rs), so what a move can do is set by the outlines and not by how a face happens to be cut.
//!
//! A refusal that advises another distance names one only after running the whole move at it (`settle`).

#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub(crate) use crate::build::hull::kernel::center;
use crate::build::hull::arrange::{ekey, EdgeKey};
use crate::build::hull::bevel::cut::orient2;
use crate::build::hull::frames::point_text;
use crate::build::hull::faces::{faces_of, Face, FaceKind, Faces};
use crate::build::hull::fold::{plane_of_loops, FACE_FLAT_FT};
use crate::build::hull::kernel::{edge_uses, faces_from_corners, lerp_corner, mesh_faces, new_group, snap_text, triangles_meet, Corner, EdgeUses, HullMesh, MeshTri, Poly, Tri, TriGrid, NO_GROUP};
use crate::build::hull::quads::BadEdges;
use crate::build::hull::recut::{cut_again, hidden_lines, loops_of, split_sides, Cut, NewOutline, OldFace};
use crate::build::hull::slice::{json_text, thin3};
use crate::build::hull::thin::{noted_faults, LEAST_FT};
use crate::build::hull::welded_view::welded_view;
use crate::build::shapes::MIN_EDGE_FT;
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangles};
use crate::format::errors::SohError;
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::geometry::rasterise::{fuzzy_eq, tri_collapsed, tri_normal, FUZZ};
use crate::js::jsmath;
use crate::js::jsnum::{fround, js_max, js_min, js_round, js_sign, parse_js_number, to_fixed, to_js_string};
use crate::js::json::Map;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::FromValue;
use crate::model::names::check_options;
use crate::planned::Makers;
use crate::vec3::{add, add_scaled, box_of, cross, distance, dot, length, newell, same_bytes, scale, sub, unit_recip, Moved, Vec2, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How far a corner on a crease may move, as a multiple of the distance, before the offset is refused.
pub const MAX_CREASE_STRETCH: f64 = 4.0;

/// Metres per foot, for lengths shown in messages.
pub const FT_TO_M: f64 = 0.3048;

/// How a region moves.
#[derive(Clone)]
pub struct PushPullOptions {
    /// Feet; positive outward (along the normals, or along `direction`).
    pub distance: f64,
    /// 'normals' (the default): each face square to itself; or one world direction [x, y, z].
    pub direction: Option<PushPullOptionsDirection>,
    /// 'flat' (the default): each wall lit as one flat face; 'smooth': lit smooth round the loop.
    pub walls: Option<PushPullOptionsWalls>,
    /// Walls grow also where a side beside runs straight on behind the move, so that a new segment comes of it: the side stays as long as it was. One that lies ahead of the move slides
    /// all the same, as a wall there would stand inside the part.
    pub segment: bool,
}

/// Each face square to itself, or one world direction.
#[derive(Clone)]
pub enum PushPullOptionsDirection {
    Normals,
    Point(Vec3),
}

named! {
    /// How a region moves.
    pub enum PushPullOptionsWalls {
        Flat = "flat",
        Smooth = "smooth",
    }
}

/// What a push-pull made: the faces, how many walls were added, and the faces beside the region that slid or stretched with the move instead of growing walls (indices into the faces given, ascending): those that took a moved corner ...
#[derive(Clone)]
pub struct PushPullResult {
    pub faces: Arc<Mesh>,
    pub walls: f64,
    pub stretched: Vec<u32>,
    /// Where each of the region's points went: the copy that moved, from the point it was made from (the point itself stays, for the walls).
    pub moved: Vec<Moved>,
    /// The walls' indices in `faces` (they come last): the faces made, for continuing their neighbors' texture.
    pub made: Vec<u32>,
}

#[derive(Clone)]
pub struct PushPullOptionsResult {
    pub distance: f64,
    pub direction: Option<Vec3>,
    pub smooth: bool,
    pub segment: bool,
}

/// How far a corner inside a flat patch may sit off the flat map of UV and normal round it and still count as carrying nothing: 1e-5 of a texture tile or of a unit normal.
const SPARE_TOLERANCE: f64 = 1e-5;

/// A length for a message: metres for people, as m, cm or mm (the data stays in feet), with `extra` more figures. (`extra` is 0 when left out.)
pub fn metres(ft: f64, extra: Option<f64>) -> String {
    let m = ft.abs() * FT_TO_M;
    let round = |x: f64, places: u32| to_js_string(parse_js_number(&to_fixed(x, places + extra.unwrap_or(0.0) as u32)));
    if m >= 1.0 {
        return format!("{} m", round(m, 2));
    }
    if m >= 0.01 {
        return format!("{} cm", round(m * 100.0, u32::from(!(m >= 0.1))));
    }
    format!("{} mm", round(m * 1000.0, 1))
}

/// A length for a message, as metres gives it but rounded down: for a limit not to reach. Also the shown length in feet.
pub(crate) fn metres_below(ft: f64) -> (String, f64) {
    let m = ft.abs() * FT_TO_M;
    let down = |x: f64, unit: f64| (if x >= 10.0 { x.floor() } else { (x * 10.0).floor() / 10.0 }) * unit;
    let short = |x: f64| to_js_string(parse_js_number(&to_fixed(x, 1)));
    let (shown, text) = if m >= 1.0 {
        let shown = (m * 100.0).floor() / 100.0;
        (shown, format!("{} m", to_js_string(shown)))
    } else if m >= 0.01 {
        let shown = down(m * 100.0, 0.01);
        (shown, format!("{} cm", short(shown * 100.0)))
    } else {
        let shown = down(m * 1000.0, 0.001);
        (shown, format!("{} mm", short(shown * 1000.0)))
    };
    (text, shown / FT_TO_M)
}

/// "pulling 30 cm out" or "pushing 30 cm in", for a refusal; "moving 30 cm along (x, y, z)" given a world direction. Given the limit's text, the distance gets more figures until it no longer reads the same as the limit.
fn moving(distance: f64, limit: Option<&str>, direction: Option<&Vec3>) -> String {
    let mut shown = metres(distance, None);
    let mut extra = 1.0;
    while limit == Some(shown.as_str()) && extra <= 6.0 {
        shown = metres(distance, Some(extra));
        extra += 1.0;
    }
    // Along a world direction the sign says nothing about in or out; give the way the faces would go.
    match direction {
        Some(d) => format!("moving {shown} along {}", point_text(&scale(d, if distance < 0.0 { -1.0 } else { 1.0 }).map(|c| c + 0.0))),
        None if distance < 0.0 => format!("pushing {shown} in"),
        None => format!("pulling {shown} out"),
    }
}

pub(crate) fn tri_of(pos: &[Vec3], v: [u32; 3]) -> Tri {
    v.map(|v| pos[v as usize])
}

/// A triangle's normal, None for a collapsed one.
pub(crate) fn normal_of(t: &Tri) -> Option<Vec3> {
    (!tri_collapsed(t)).then(|| tri_normal(t))
}

/// The first corner of a triangle whose edge to the next is too short for the game to keep.
pub(crate) fn short_edge(t: &Tri) -> Option<usize> {
    (0..3).find(|k| !(distance(&t[(k + 1) % 3], &t[*k]) >= MIN_EDGE_FT))
}

/// Whether two corners carry the same UV, normal and trailer (their positions aside).
pub fn same_corner_data(x: &Corner, y: &Corner) -> bool {
    x.uv == y.uv && x.normal == y.normal && same_bytes(&x.extra, &y.extra)
}

/// Whether corner `q`, with `round` the triangles round it (at least three), carries nothing a flat face needs, so a patch can be made again without it: the triangles agree on its UV, normal and trailer, and across them the UV and the normal each follow one flat (affine) map of position, the corner's own included, with one trailer throughout. A loft cap's centroid is such a corner: its data are its ring's, mixed. `at2` gives a corner's place in the patch's plane.
pub fn carries_nothing(round: &[&MeshTri], q: u32, at2: &dyn Fn(u32) -> Vec2) -> bool {
    if round.len() < 3 {
        return false;
    }
    let Some(cq) = round[0].v.iter().position(|v| *v == q).map(|k| &round[0].c[k]) else { return false };
    // The map is read off the largest triangle round the corner and checked at every corner of the others.
    let twice = |t: &MeshTri| {
        let [a, b, c] = t.v.map(at2);
        orient2(&a, &b, &c)
    };
    let base = round.iter().copied().fold(round[0], |best, t| if twice(t).abs() > twice(best).abs() { t } else { best });
    let [a, b, c] = base.v.map(at2);
    let det = twice(base);
    if !(det.abs() > 0.0) {
        return false;
    }
    let values = |x: &Corner| [x.uv[0], x.uv[1], x.normal[0], x.normal[1], x.normal[2]];
    let [va, vb, vc] = base.c.each_ref().map(values);
    round.iter().all(|t| {
        (0..3).all(|k| {
            let x = &t.c[k];
            if (t.v[k] == q && !same_corner_data(x, cq)) || !same_bytes(&x.extra, &cq.extra) {
                return false;
            }
            let p = at2(t.v[k]);
            let wb = ((p[0] - a[0]) * (c[1] - a[1]) - (p[1] - a[1]) * (c[0] - a[0])) / det;
            let wc = ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])) / det;
            values(x).iter().enumerate().all(|(j, got)| {
                let want = va[j] + wb * (vb[j] - va[j]) + wc * (vc[j] - va[j]);
                (got - want).abs() <= SPARE_TOLERANCE * js_max(1.0, want.abs())
            })
        })
    })
}

/// Every entry of `m.tris` whose source face is in `faces`, in ascending order.
pub fn faces_to_tris(m: &HullMesh, faces: &JsSet<u32>) -> JsSet<u32> {
    m.tris.iter().enumerate().filter(|(_, t)| faces.has(&t.face)).map(|(i, _)| i as u32).collect()
}

pub(crate) fn ascending(s: &JsSet<u32>) -> Vec<u32> {
    let mut out: Vec<u32> = s.iter().copied().collect();
    out.sort();
    out
}

/// Whether `p` lies on segment a-b, within FUZZ of it and not within FUZZ of either end.
fn strictly_on(p: &Vec3, [a, b]: [&Vec3; 2]) -> bool {
    if fuzzy_eq(p, a) || fuzzy_eq(p, b) {
        return false;
    }
    let ab = sub(b, a);
    let l2 = dot(&ab, &ab);
    if !(l2 > 0.0) {
        return false;
    }
    let t = dot(&sub(p, a), &ab) / l2;
    t > 0.0 && t < 1.0 && length(&sub(p, &add(a, &scale(&ab, t)))) <= FUZZ
}

/// The boundary loops of a region of `m` (`region_tris`, indices into `m.tris`): its welded edges used by exactly one region triangle, chained into loops of welded ids, each running with the region on its left seen from outside (so a patch's outer loop runs counterclockwise seen from outside, and a hole's loop the other way). Loops come in the order their first edge is met (region triangles in index order, each one's edges in its counterclockwise order), each starting at that edge's first corner. An edge of the part's open rim is part of the boundary like any other. Refused, with `what` first: an empty region; a region with no boundary; a T-junction on the boundary; and an edge that meets itself at a corner.
pub fn region_loops(m: &HullMesh, region_tris: &JsSet<u32>, what: &str) -> Result<Vec<Vec<u32>>, SohError> {
    region_loops_in(m, &edge_uses(m), region_tris, what)
}

/// `region_loops` for a mesh whose edges are known: for more than one region of it.
pub(crate) fn region_loops_in(m: &HullMesh, uses: &EdgeUses, region_tris: &JsSet<u32>, what: &str) -> Result<Vec<Vec<u32>>, SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    if region_tris.is_empty() {
        return refuse("the region has no faces; select at least one".into());
    }
    // Each region triangle's edges, directed counterclockwise seen from outside: stored clockwise, so v[k+1] to v[k].
    let mut boundary: Vec<(u32, u32)> = vec![];
    let mut count: HashMap<EdgeKey, u32> = HashMap::new();
    for ti in ascending(region_tris) {
        let v = m.tris[ti as usize].v;
        for k in 0..3 {
            let (from, to) = (v[(k + 1) % 3], v[k]);
            if from != to {
                boundary.push((from, to));
                *count.entry(ekey(from, to)).or_default() += 1;
            }
        }
    }
    boundary.retain(|(a, b)| count[&ekey(*a, *b)] == 1);
    if boundary.is_empty() {
        return refuse("the region covers a closed surface whole, so it has no edge for walls or borders to grow from; leave some faces out".into());
    }
    check_t_junctions(m, uses, &boundary, what)?;
    let at = |v: u32| point_text(&m.pos[v as usize]);
    let mut next: HashMap<u32, u32> = HashMap::new();
    for (a, b) in &boundary {
        if next.insert(*a, *b).is_some() {
            return refuse(format!("the region's edge meets itself at {}; add or leave out a face there so its edge doesn't touch itself", at(*a)));
        }
    }
    let mut used: HashSet<u32> = HashSet::new();
    let mut loops = vec![];
    for &(a, _) in &boundary {
        let mut ring = vec![];
        let mut v = a;
        while used.insert(v) {
            ring.push(v);
            let Some(n) = next.get(&v) else { return refuse(format!("the region's edge doesn't close at {}; check the faces there all face out", at(v))) };
            v = *n;
        }
        if !ring.is_empty() {
            loops.push(ring);
        }
    }
    Ok(loops)
}

/// Refuses a T-junction on a region's boundary: an edge of the boundary that no other triangle has (after the weld) with a corner of another such edge lying on it, or with one of its own corners lying on another such edge.
fn check_t_junctions(m: &HullMesh, uses: &EdgeUses, boundary: &[(u32, u32)], what: &str) -> Result<(), SohError> {
    let is_lone = |e: &EdgeKey| uses.get(e).is_some_and(|u| u.len() == 1);
    let mine: Vec<(u32, u32)> = boundary.iter().copied().filter(|(a, b)| is_lone(&ekey(*a, *b))).collect();
    if mine.is_empty() {
        return Ok(());
    }
    let lone: Vec<EdgeKey> = uses.keys().copied().filter(is_lone).collect();
    let at = |v: u32| &m.pos[v as usize];
    let grid = TriGrid::new(&lone.iter().map(|(a, b)| [*at(*a), *at(*b), *at(*b)]).collect::<Vec<Tri>>());
    for (a, b) in mine {
        let [lo, hi] = grown_box(&[*at(a), *at(b)]);
        for j in grid.near(&lo, &hi) {
            let (c, d) = lone[j as usize];
            if (c, d) == ekey(a, b) {
                continue;
            }
            let on = |xs: [u32; 2], e: [u32; 2]| xs.into_iter().find(|x| !e.contains(x) && strictly_on(at(*x), e.map(at)));
            if let Some(x) = on([c, d], [a, b]).or_else(|| on([a, b], [c, d])) {
                return Err(SohError::new(format!("{what}: the region's edge has a T-junction at {}; a loop cut there first", point_text(at(x)))));
            }
        }
    }
    Ok(())
}

/// The low and high corner of the box round some points, FUZZ wider each way.
pub(crate) fn grown_box(ps: &[Vec3]) -> [Vec3; 2] {
    box_of(ps).map_or([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |b| [b.min.map(|x| x - FUZZ), b.max.map(|x| x + FUZZ)])
}

/// The eigenvalues and unit eigenvectors of a symmetric 3 × 3 matrix, by cyclic Jacobi rotations.
#[allow(clippy::needless_range_loop)]
fn sym_eigen(mut a: [[f64; 3]; 3]) -> ([f64; 3], [Vec3; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..50 {
        let off = a[0][1] * a[0][1] + a[0][2] * a[0][2] + a[1][2] * a[1][2];
        if !(off > 1e-30) {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            let apq = a[p][q];
            if apq == 0.0 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * apq);
            let t = js_sign(if theta == 0.0 || theta.is_nan() { 1.0 } else { theta }) / (theta.abs() + (theta * theta + 1.0).sqrt());
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for k in 0..3 {
                let (x, y) = (a[k][p], a[k][q]);
                a[k][p] = c * x - s * y;
                a[k][q] = s * x + c * y;
            }
            for k in 0..3 {
                let (x, y) = (a[p][k], a[q][k]);
                a[p][k] = c * x - s * y;
                a[q][k] = s * x + c * y;
            }
            for k in 0..3 {
                let (x, y) = (v[k][p], v[k][q]);
                v[k][p] = c * x - s * y;
                v[k][q] = s * x + c * y;
            }
        }
    }
    ([a[0][0], a[1][1], a[2][2]], [0, 1, 2].map(|j| [v[0][j], v[1][j], v[2][j]]))
}

/// The move d of a corner whose faces have the unit normals `ns` (distinct), so that each face moves `distance` square to itself (n · d = distance for each): one face, along its normal; two, along the mean of the normals; three or more, the least-squares fit over every face, taken over the directions the normals span. That fit is exact where the faces' offset planes meet in one point.
pub(crate) fn corner_move(ns: &[Vec3], distance: f64) -> Vec3 {
    if let [n] = ns {
        return scale(n, distance);
    }
    if let [n, m] = ns {
        return scale(&add(n, m), distance / (1.0 + dot(n, m)));
    }
    let mut a = [[0.0; 3]; 3];
    let mut b = [0.0; 3];
    for n in ns {
        for i in 0..3 {
            b[i] += n[i] * distance;
            for j in 0..3 {
                a[i][j] += n[i] * n[j];
            }
        }
    }
    let (values, vectors) = sym_eigen(a);
    let top = js_max(js_max(values[0], values[1]), values[2]);
    let mut d = [0.0; 3];
    for (lam, e) in values.iter().zip(&vectors) {
        // A direction the normals hardly span carries no constraint; leaving it out keeps the fit from blowing up there.
        if *lam > 1e-9 * top {
            let k = (e[0] * b[0] + e[1] * b[1] + e[2] * b[2]) / lam;
            for i in 0..3 {
                d[i] += e[i] * k;
            }
        }
    }
    d
}

/// Each welded point of a region's move for the 'normals' direction: the region triangles round it (`region_tris`, indices into `m.tris`) give their normals (distinct ones once), and the corner moves so that each of those faces moves `distance` square to itself; a best fit where four or more faces meet and their offset planes don't share a point. In the order the region's triangles first use the points. Refused, with `what` first, where a corner would move more than MAX_CREASE_STRETCH times the distance, and where a corner has no face with area round it.
pub fn offset_directions(m: &HullMesh, region_tris: &JsSet<u32>, distance: f64, what: &str) -> Result<JsMap<u32, Vec3>, SohError> {
    let mut normals: JsMap<u32, Vec<Vec3>> = JsMap::new();
    for ti in ascending(region_tris) {
        let v = m.tris[ti as usize].v;
        let n = normal_of(&tri_of(&m.pos, v));
        for v in v {
            let l = normals.get_or_set(v, Vec::new);
            if let Some(n) = n.filter(|n| !l.iter().any(|x| dot(x, n) > 1.0 - 1e-12)) {
                l.push(n);
            }
        }
    }
    let mut out = JsMap::new();
    for (v, ns) in normals.iter() {
        let place = || point_text(&m.pos[*v as usize]);
        if ns.is_empty() {
            return Err(SohError::new(format!("{what}: the faces round the corner at {} have no area, so they have no facing to move along; remove them first", place())));
        }
        let d = corner_move(ns, distance);
        let stretch = length(&d) / distance.abs();
        if !(stretch <= MAX_CREASE_STRETCH * (1.0 + 1e-9)) {
            let times = if stretch.is_finite() { to_js_string(js_round(stretch)) } else { "endlessly many".to_owned() };
            return Err(SohError::new(format!(
                "{what}: the faces round the corner at {} meet at too sharp a crease to move together: it would go {times} times as far as they do, past the {MAX_CREASE_STRETCH} allowed; leave out the faces on one side of the crease, or move them along one direction",
                place()
            )));
        }
        out.set(*v, d);
    }
    Ok(out)
}

/// The options as a caller gives them, each of its kind; `what` begins the refusal.
fn read_options(opts: &Value, what: &str) -> Result<PushPullOptions, SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    if matches!(opts, Value::Null | Value::Undef) {
        return refuse("give the options, at least { distance }".into());
    }
    check_options(Some(opts), &["distance", "direction", "walls", "segment"], "the options", what, &[], None)?;
    let empty = Map::new();
    let o = if let Value::Obj(o) = opts { o } else { &empty };
    let given = |k: &str| o.get(k).filter(|v| !matches!(v, Value::Null | Value::Undef));
    let distance = match o.get("distance") {
        Some(Value::Num(x)) if x.is_finite() && *x != 0.0 => *x,
        x => return refuse(format!("distance must be a number of feet other than 0 (positive outward), got {}", json_text(x))),
    };
    let numbers = |v: &Value| match v {
        Value::List(l) => match l.as_slice() {
            [Value::Num(x), Value::Num(y), Value::Num(z)] => Some([*x, *y, *z]),
            _ => None,
        },
        _ => None,
    };
    let direction = match given("direction") {
        None => None,
        Some(Value::Str(s)) if s == "normals" => Some(PushPullOptionsDirection::Normals),
        Some(v) => match numbers(v).filter(|d| d.iter().all(|x| x.is_finite()) && d.iter().any(|x| *x != 0.0)) {
            Some(d) => Some(PushPullOptionsDirection::Point(d)),
            None => return refuse(format!("direction must be 'normals' or [x, y, z], a direction that isn't zero, got {}", json_text(Some(v)))),
        },
    };
    let walls = match given("walls") {
        None => None,
        Some(Value::Str(s)) if PushPullOptionsWalls::from_name(s).is_some() => PushPullOptionsWalls::from_name(s),
        v => return refuse(format!("walls must be 'flat' or 'smooth', got {}", json_text(v))),
    };
    let segment = match given("segment") {
        None => false,
        Some(Value::Bool(b)) => *b,
        v => return refuse(format!("segment must be true or false, got {}", json_text(v))),
    };
    Ok(PushPullOptions { distance, direction, walls, segment })
}

/// The options with the direction as a unit vector; refused as read_options refuses them, for a caller in the core.
pub(crate) fn settled(o: &PushPullOptions, what: &str) -> Result<PushPullOptionsResult, SohError> {
    if !(o.distance.is_finite() && o.distance != 0.0) {
        return Err(SohError::new(format!("{what}: distance must be a number of feet other than 0 (positive outward), got {}", json_text(Some(&Value::Num(o.distance))))));
    }
    let direction = match &o.direction {
        Some(PushPullOptionsDirection::Point(d)) => {
            if !d.iter().all(|x| x.is_finite()) || d.iter().all(|x| *x == 0.0) {
                let given = Value::List(d.iter().map(|x| Value::Num(*x)).collect());
                return Err(SohError::new(format!("{what}: direction must be 'normals' or [x, y, z], a direction that isn't zero, got {}", json_text(Some(&given)))));
            }
            Some(unit_recip(&d.map(|x| x + 0.0)))
        }
        _ => None,
    };
    Ok(PushPullOptionsResult { distance: o.distance, direction, smooth: o.walls == Some(PushPullOptionsWalls::Smooth), segment: o.segment })
}

/// The checked options: distance (non-zero), the move (None for 'normals', else a unit vector) and walls.
pub fn push_pull_options(opts: &Value, what: &str) -> Result<PushPullOptionsResult, SohError> {
    settled(&read_options(opts, what)?, what)
}

/// `place` begins the refusal: "can't push or pull the faces of part 5".
impl FromValue for PushPullOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        read_options(v, place)
    }
}

// ------------------------------------------------------------------ refusals that depend on the distance

/// The kind of distance change a refusal's last words suggest, before settle checks it.
#[derive(Clone, Copy, PartialEq)]
enum Hint {
    Smaller,
    Further,
    Stuck,
}

/// One try's refusal: plain, or with last words that depend on what other distances do.
enum Refused {
    Plain(SohError),
    Hinted(Box<Hinted>),
}

struct Hinted {
    /// The message up to its last words.
    base: String,
    hint: Hint,
    /// What follows "a shorter or longer move would be refused too".
    stuck: String,
    /// Where a limit is to be named: the place of the face that would flatten.
    flattens: Option<String>,
}

impl From<SohError> for Refused {
    fn from(e: SohError) -> Refused {
        Refused::Plain(e)
    }
}

const GENERIC_STUCK: &str = ": move the faces another way";
/// Shorter moves tried before a refusal says a smaller distance helps or none does, as fractions of the distance.
const SHORTER: [f64; 4] = [0.75, 0.5, 0.25, 0.1];
/// Longer moves tried before a refusal says moving further helps or no move does.
const LONGER: [f64; 4] = [1.5, 2.0, 4.0, 8.0];
/// The shortest move settle counts for "try a smaller distance" or "move the faces further", 1 cm in feet. A shorter one may pass only because what goes wrong is still inside the weld's tolerance.
const MIN_SAMPLE_FT: f64 = 0.01 / FT_TO_M;
/// Longer moves tried as well where the distance asked for is under MIN_SAMPLE_FT: 1 cm to 10 cm.
const LONGER_CM: [f64; 4] = [1.0, 2.0, 5.0, 10.0];
/// The moves under MIN_SAMPLE_FT settle tries before it says every shorter move is refused too, in mm.
const TINY_MM: [f64; 7] = [8.0, 6.0, 4.0, 3.0, 2.0, 1.0, 0.5];

/// The full text of refusal `e` of a move of `o.distance`, its last words checked against other distances (`runs` tells whether the move passes at one): a named limit, the longest move that passes, found by running it and named only if a move that far passes; "try a smaller distance" or "move the faces further" only if such a move of MIN_SAMPLE_FT or more passes; and when none does, that a shorter or longer move would be refused too. That is said of every length only when the TINY_MM moves are refused as well; where one of them passes, the longest move that passes is searched for from it up to the shortest move refused, and named if it is 1 cm or more.
fn settle(e: &Hinted, o: &PushPullOptionsResult, what: &str, runs: &dyn Fn(f64) -> bool) -> String {
    let d = o.distance;
    let sign = js_sign(d);
    let verb = if o.direction.is_some() {
        "move"
    } else if d < 0.0 {
        "push"
    } else {
        "pull"
    };
    let passes = |k: &f64| (d * k).abs() >= MIN_SAMPLE_FT && runs(d * k);
    if let Some(place) = &e.flattens {
        // The longest move that passes, searched down from the requested one (sampled in sixteenths, then halved down
        // to), named rounded down and only once a move that far passes.
        if let Some(kg) = (1..=15).rev().map(f64::from).find(|k| runs((d * k) / 16.0)) {
            let (mut good, mut worse) = (kg / 16.0, (kg + 1.0) / 16.0);
            for _ in 0..14 {
                let mid = (good + worse) / 2.0;
                if runs(d * mid) {
                    good = mid;
                } else {
                    worse = mid;
                }
            }
            let (text, ft) = metres_below(good * d.abs());
            if ft > 0.0 && runs(sign * ft) {
                return format!("{what}: {} would flatten the face beside it at {place}; {verb} less than {text}", moving(d, Some(&text), o.direction.as_ref()));
            }
        }
    }
    let base = &e.base;
    let smaller = || format!("{base}; try a smaller distance");
    let further = || format!("{base}; move the faces further");
    let short = d.abs() < MIN_SAMPLE_FT;
    let longer_ft = LONGER_CM.map(|cm| cm / 100.0 / FT_TO_M);
    let longer = || LONGER.iter().any(passes) || (short && longer_ft.iter().any(|ft| runs(sign * ft)));
    let stuck = || {
        let Some(tiny) = TINY_MM.iter().map(|mm| mm / 1000.0 / FT_TO_M).find(|ft| runs(sign * ft)) else {
            return format!("{base}; a shorter or longer move would be refused too{}", e.stuck);
        };
        // Every move tried from 1 cm up was refused (the requested one, and those of SHORTER and LONGER); the shortest
        // of them bounds the search.
        let tried = [1.0].iter().chain(&SHORTER).chain(&LONGER).map(|k| d.abs() * k).filter(|ft| *ft >= MIN_SAMPLE_FT);
        let mut worse = tried.chain(longer_ft.into_iter().filter(|_| short)).fold(f64::INFINITY, js_min);
        let mut good = tiny;
        for _ in 0..12 {
            if !(worse > good) {
                break;
            }
            let mid = (good + worse) / 2.0;
            if runs(sign * mid) {
                good = mid;
            } else {
                worse = mid;
            }
        }
        let (text, ft) = metres_below(good);
        if !(ft >= MIN_SAMPLE_FT && runs(sign * ft)) {
            return format!("{base}; a move of 1 cm or more would be refused too{}", e.stuck);
        }
        // Not where the limit would read the same as the distance asked for.
        if text == metres(d, None) { smaller() } else { format!("{base}; {verb} less than {text}") }
    };
    if e.hint == Hint::Further {
        if longer() {
            further()
        } else if SHORTER.iter().any(passes) {
            smaller()
        } else {
            stuck()
        }
    } else if SHORTER.iter().any(passes) {
        smaller()
    } else if longer() {
        further()
    } else {
        stuck()
    }
}

/// `faces` (one part's welded mesh) with the region `region` (face indices) pushed or pulled, as push_pull_faces does, with `what` beginning each refusal and `name` naming the faces in it ("part 5", "the mesh"). `others` is how many triangles the rest of the design holds (0 when left out), so the result is counted against the design's total before anything is built.
pub fn push_pull_as(faces: &Arc<Mesh>, region: &JsSet<u32>, opts: &PushPullOptions, what: &str, name: &str, others: Option<f64>) -> Result<PushPullResult, SohError> {
    let o = settled(opts, what)?;
    let start = Start::of(faces, region, what, name, others.unwrap_or(0.0))?;
    let once = |distance: f64| start.push(&PushPullOptionsResult { distance, ..o.clone() });
    once(o.distance).map_err(|e| match e {
        Refused::Plain(e) => e,
        Refused::Hinted(h) => SohError::new(settle(&h, &o, what, &|d| once(d).is_ok())),
    })
}

/// `faces` (one part's welded mesh) with the faces in `region` (indices into `faces`) moved, and side walls joining the region's edge to its moved copy. (`what` is "can't push or pull the faces" when left out.)
///
/// The region moves along `opts.direction` when it is a world direction, or, by default, each corner along its faces' normals so that each face moves the distance square to itself. Each edge of the region's boundary gets a wall quad to its moved copy, one ring per loop. Where the move lies in the plane of the face beside a boundary edge no wall grows: the edge slides with the region and the face beside it stretches or shrinks, as SketchUp's push-pull does. An edge on the part's open rim gets no wall either. Walls are lit flat, or smooth round the loop (across bends under SMOOTH_CREASE_DEG); their UVs run u along the loop and v across; they take the region's first face's attributes and each corner's trailer from the region corner beside it. The moved region keeps its UVs, normals and attributes; faces outside it come back as they were, and the walls follow them.
pub fn push_pull_faces(faces: &Arc<Mesh>, region: &JsSet<u32>, opts: &PushPullOptions, what: Option<&str>) -> Result<PushPullResult, SohError> {
    push_pull_as(faces, region, opts, what.unwrap_or("can't push or pull the faces"), "the mesh", None)
}

// ------------------------------------------------------------------ one move

/// What a move starts from, the same at every distance: made once, though settle runs the move many times.
struct Start<'a> {
    faces: &'a Arc<Mesh>,
    what: &'a str,
    name: &'a str,
    others: f64,
    m: &'a HullMesh,
    /// The part's faces, over the triangles of `m`.
    seen: &'a Faces,
    /// The region's triangles, ascending, and whether each triangle is one of them.
    region: Vec<u32>,
    region_set: JsSet<u32>,
    in_region: Vec<bool>,
    loops: Vec<Vec<u32>>,
    /// The triangle outside the region on each of its edges, directed counterclockwise from outside. At a bad edge it is one of
    /// several: nothing asks there, as none is near what a move changes.
    rest_owner: HashMap<(u32, u32), usize>,
    bad: BadEdges<'a>,
}

/// A gap where a fan round a boundary corner v changes from moved to not, along its edge v-w: triangle a moves, b doesn't (None at an open edge).
struct Gap {
    v: u32,
    w: u32,
    a: usize,
    b: Option<usize>,
}

impl Start<'_> {
    fn of<'a>(faces: &'a Arc<Mesh>, region: &JsSet<u32>, what: &'a str, name: &'a str, others: f64) -> Result<Start<'a>, SohError> {
        if let Some(i) = region.iter().find(|i| **i >= faces.faces()) {
            return Err(SohError::new(format!("{what}: face {i} isn't one of the part's faces (0 to {})", f64::from(faces.faces()) - 1.0)));
        }
        if region.is_empty() {
            return Err(SohError::new(format!("{what}: the region has no faces; select at least one")));
        }
        let view = welded_view(faces);
        let m = &view.m;
        let region_set = faces_to_tris(m, region);
        let bad = BadEdges::of(m, &view.uses);
        bad.check(region_set.iter().copied(), name, what)?;
        if region_set.len() == m.tris.len() {
            return Err(SohError::new(format!("{what}: the region takes in every face of the part, so there is no edge for walls to grow from; leave some faces out")));
        }
        let loops = region_loops(m, &region_set, what)?;
        let mut in_region = vec![false; m.tris.len()];
        for i in region_set.iter() {
            in_region[*i as usize] = true;
        }
        let mut rest_owner = HashMap::new();
        for (i, t) in m.tris.iter().enumerate().filter(|(i, _)| !in_region[*i]) {
            for k in 0..3 {
                rest_owner.insert((t.v[(k + 1) % 3], t.v[k]), i);
            }
        }
        Ok(Start { faces, what, name, others, bad, region: ascending(&region_set), region_set, in_region, loops, rest_owner, seen: faces_of(view), m })
    }

    fn refuse(&self, text: String) -> SohError {
        SohError::new(format!("{}: {text}", self.what))
    }

    /// The boundary's edges, loop by loop.
    fn boundary(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.loops.iter().flat_map(|l| (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])))
    }

    /// The face triangle ti is of.
    fn face_of(&self, ti: usize) -> &Face {
        &self.seen.all[self.seen.of_tri[ti] as usize]
    }

    /// Triangle ti's corners beside v: the one before it and the one after it, counterclockwise round v.
    fn beside(&self, ti: usize, v: u32) -> (u32, u32) {
        let t = self.m.tris[ti].v;
        let k = t.iter().position(|x| *x == v).unwrap_or(0);
        (t[(k + 2) % 3], t[(k + 1) % 3])
    }

    /// Whether triangle ti, beside the region at edge a-b, runs back from it, against the way `by`.
    fn is_behind(&self, ti: usize, a: u32, b: u32, by: &Vec3) -> bool {
        let Some(w) = self.m.tris[ti].v.into_iter().find(|v| *v != a && *v != b) else { return false };
        let [a, b, w] = [a, b, w].map(|v| self.m.pos[v as usize]);
        let (along, into) = (unit_recip(&sub(&b, &a)), sub(&w, &a));
        dot(&add_scaled(&into, &along, -dot(&into, &along)), by) < 0.0
    }

    /// Whether the region goes out at its open edge a-b, the way it faces there.
    fn goes_out(&self, a: u32, b: u32, by: &Vec3) -> bool {
        let own = self.region.iter().map(|ti| self.m.tris[*ti as usize].v).find(|v| v.contains(&a) && v.contains(&b));
        own.and_then(|v| normal_of(&tri_of(&self.m.pos, v))).is_some_and(|n| dot(&n, by) > 0.0)
    }

    /// One try at the distance in `o`.
    fn push(&self, o: &PushPullOptionsResult) -> Result<PushPullResult, Refused> {
        let (m, what) = (self.m, self.what);
        let d = o.distance;
        // How a refusal names this move.
        let this = || format!("{what}: {}", moving(d, None, o.direction.as_ref()));
        let hinted = |base: String, hint: Hint, stuck: &str| Refused::Hinted(Box::new(Hinted { base, hint, stuck: stuck.to_owned(), flattens: None }));

        // Each region corner's move, and a new welded id for its moved copy (the old one stays with the rest of the part).
        let moves = match o.direction {
            Some(_) => None,
            None => Some(offset_directions(m, &self.region_set, d, what)?),
        };
        let move_of = |v: u32| match (&o.direction, &moves) {
            (Some(u), _) => scale(u, d),
            (_, Some(l)) => l.get(&v).copied().unwrap_or([0.0; 3]),
            _ => [0.0; 3],
        };
        let mut pos = m.pos.clone();
        let mut moved: Vec<Option<u32>> = vec![None; m.pos.len()];
        // The corner each moved copy was made from, in the order made: the copies' ids follow the mesh's own.
        let mut source: Vec<u32> = vec![];
        for ti in &self.region {
            for v in m.tris[*ti as usize].v {
                if moved[v as usize].is_none() {
                    moved[v as usize] = Some(pos.len() as u32);
                    source.push(v);
                    pos.push(add(&m.pos[v as usize], &move_of(v)));
                }
            }
        }
        // Every corner of the region has a copy; another is itself.
        let copy = |v: u32| moved[v as usize].unwrap_or(v);
        let orig = |id: u32| (id as usize).checked_sub(m.pos.len()).and_then(|k| source.get(k).copied());

        // A move along a boundary edge would give that edge's wall no width.
        for (a, b) in self.boundary() {
            let (pa, pb) = (&m.pos[a as usize], &m.pos[b as usize]);
            let e = unit_recip(&sub(pb, pa));
            let off = |mv: Vec3| length(&sub(&mv, &scale(&e, dot(&mv, &e))));
            if off(move_of(a)) <= FUZZ && off(move_of(b)) <= FUZZ {
                return Err(self.refuse(format!("the move runs along the region's edge at {}, so the wall there would have no width; move at an angle to that edge", point_text(&center(&[*pa, *pb])))).into());
            }
        }

        // Where the move lies in the plane of the face beside a boundary edge, a wall there would lie flat on that face.
        // No wall grows there: the edge slides with the region and the face beside it stretches or shrinks. An edge on
        // the part's open rim has no wall either: it moves with the region, and the open loop follows it. With `segment`
        // both are so only where the move goes to that face or into the part: behind it a wall carries on.
        let mut slides: HashSet<(u32, u32)> = HashSet::new();
        for (a, b) in self.boundary() {
            let by = add(&move_of(a), &move_of(b));
            let flat = match self.rest_owner.get(&(b, a)) {
                None => !(o.segment && self.goes_out(a, b, &by)),
                Some(ti) if o.segment && self.is_behind(*ti, a, b, &by) => false,
                Some(ti) => {
                    let along = |n: &Vec3| dot(n, &move_of(a)).abs() <= FUZZ && dot(n, &move_of(b)).abs() <= FUZZ;
                    // A needle says little of its plane: the face it is of says it better.
                    let face = self.face_of(*ti);
                    normal_of(&tri_of(&m.pos, m.tris[*ti].v)).is_some_and(|n| along(&n)) || (face.tris.len() > 2 && face.kind == FaceKind::Flat && along(&face.plane.n))
                }
            };
            if flat {
                slides.insert((a, b));
            }
        }
        let mut new_v: JsMap<usize, [u32; 3]> = JsMap::new();
        let mut gaps: Vec<Gap> = vec![];
        for ring in &self.loops {
            self.slide_corners(ring, &slides, &move_of, &copy, &mut new_v, &mut gaps)?;
        }
        // The faces that slide are changed too. One beside them that is cut at a moved corner only gets a point on its side.
        self.bad.check(new_v.keys().map(|ti| *ti as u32), self.name, what)?;
        let wall_count = self.boundary().filter(|e| !slides.contains(e)).count();

        // Budget, from the counts, before any face is built: the region keeps its triangles, each wall is at most two,
        // and each gap closed adds one.
        let total = self.others + m.tris.len() as f64 + 2.0 * wall_count as f64 + gaps.len() as f64;
        if total > max_shape_triangles() {
            let whose = if self.others != 0.0 { "the design" } else { "the faces" };
            return Err(over_budget(what, &format!("the push-pull could leave {whose} with {}", triangles(total)), None, None).into());
        }

        let mut tris = m.tris.clone();
        for ti in &self.region {
            let t = &mut tris[*ti as usize];
            t.v = t.v.map(copy);
        }
        for (ti, v) in new_v.iter() {
            tris[*ti].v = *v;
        }
        let mut work = Work {
            start: self,
            given: pos.len(),
            pos,
            moved: &moved,
            changed: new_v.keys().map(|ti| (*ti, *ti)).collect(),
            new_v: &new_v,
            tris,
            family: HashMap::new(),
            kept: HashSet::new(),
            cut: HashSet::new(),
            torn: BTreeMap::new(),
            gone: HashSet::new(),
            regrown: HashSet::new(),
            split_off: HashSet::new(),
            border: vec![],
        };
        for g in &gaps {
            work.close(g, copy(g.v))?;
        }
        // The faces beside the region that took a moved corner or were cut at one, for the edit's note.
        let stretched: Vec<u32> = work.changed.values().map(|ti| self.faces.group_of(m.tris[*ti].face)).collect::<BTreeSet<u32>>().into_iter().collect();
        work.mend()?;
        let Work { pos, tris, changed, gone, regrown, split_off, border, .. } = work;

        // Where a refusal says a face goes wrong at its triangle ti: in the middle of the triangle, but for a face of many,
        // whose cut nobody sees, at a corner of its outline.
        let place_in = |ti: usize, middle: &Tri| -> String {
            let src = changed.get(&ti).copied().unwrap_or(ti);
            let face = m.tris.get(src).filter(|_| !split_off.contains(&ti)).map(|_| self.face_of(src)).filter(|f| f.tris.len() > 2);
            let on = |v: &u32| face.is_some_and(|f| f.loops.iter().any(|l| l.contains(v)));
            let was = |id: u32| orig(id).or((id as usize).lt(&m.pos.len()).then_some(id));
            let ids = tris[ti].v;
            let at = ids.into_iter().filter_map(orig).chain(ids.into_iter().filter_map(was)).find(on);
            point_text(&at.map_or_else(|| center(middle), |v| m.pos[v as usize]))
        };

        // The moved region: no edge under MIN_EDGE_FT, no triangle turned against its source, none newly a sliver at fault.
        // The slivers are judged once every face is made, by the flat face each lies in (hull/thin.rs).
        let mut thin: Vec<(Tri, Refused)> = vec![];
        for ti in self.region.iter().map(|ti| *ti as usize).filter(|ti| !gone.contains(ti)) {
            let src = tri_of(&m.pos, m.tris[ti].v);
            let now = tri_of(&pos, tris[ti].v);
            if let Some(k) = short_edge(&now) {
                return Err(hinted(format!("{} brings two corners within 0.03 mm of each other at {}", this(), point_text(&now[k])), Hint::Smaller, GENERIC_STUCK));
            }
            let Some(n) = normal_of(&src) else { continue };
            if !normal_of(&now).is_some_and(|x| dot(&x, &n) > 0.0) {
                return Err(hinted(format!("{} folds the surface at {}", this(), place_in(ti, &src)), Hint::Smaller, GENERIC_STUCK));
            }
            if thin3(&now) && (regrown.contains(&ti) || !thin3(&src)) {
                thin.push((now, hinted(format!("{} leaves a face under {} wide at {}", this(), snap_text(), place_in(ti, &src)), Hint::Smaller, GENERIC_STUCK)));
            }
        }

        // The walls, one ring per loop: wall i joins loop edge a -> b (the region on its left) to its moved copy, as the
        // polygon a, b, b', a' (counterclockwise seen from outside, whichever way the region moves).
        let mut owner: HashMap<(u32, u32), [&Corner; 2]> = HashMap::new();
        for ti in &self.region {
            let t = &m.tris[*ti as usize];
            for k in 0..3 {
                owner.insert((t.v[(k + 1) % 3], t.v[k]), [&t.c[(k + 1) % 3], &t.c[k]]);
            }
        }
        let attr = &m.tris[self.region[0] as usize].attr;
        let cos_crease = jsmath::cos((SMOOTH_CREASE_DEG * std::f64::consts::PI) / 180.0);
        let mut walls: Vec<(Poly, Vec<u32>)> = vec![];
        for ring in &self.loops {
            let n = ring.len();
            let mut u_at = vec![0.0];
            for i in 0..n {
                u_at.push(u_at[i] + distance(&m.pos[ring[(i + 1) % n] as usize], &m.pos[ring[i] as usize]));
            }
            let perimeter = u_at[n];
            let mut ns: Vec<Option<Vec3>> = vec![];
            for i in 0..n {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                if slides.contains(&(a, b)) {
                    ns.push(None);
                    continue;
                }
                let ps = [a, b, copy(b), copy(a)].map(|v| pos[v as usize]);
                if let Some(k) = (0..4).find(|k| !(distance(&ps[(k + 1) % 4], &ps[*k]) >= MIN_EDGE_FT)) {
                    return Err(hinted(format!("{} brings two corners within 0.03 mm of each other at {}", this(), point_text(&ps[k])), Hint::Further, GENERIC_STUCK));
                }
                // A wall faces away from the region: along (b - a) × the edge's mean move. Each of the four triangles its
                // corners make must face that way, or the wall is twisted or turned over.
                let away = cross(&sub(&ps[1], &ps[0]), &scale(&add(&move_of(a), &move_of(b)), 0.5));
                for k in 0..4 {
                    let t = [ps[k], ps[(k + 1) % 4], ps[(k + 2) % 4]];
                    if tri_collapsed(&t) || !(dot(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])), &away) > 0.0) {
                        return Err(hinted(format!("{} folds the surface at {}", this(), point_text(&center(&ps))), Hint::Smaller, GENERIC_STUCK));
                    }
                }
                ns.push(Some(unit_recip(&newell(&ps))));
            }
            for i in 0..n {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                let (Some(n_this), Some([ca, cb])) = (ns[i], owner.get(&(a, b))) else { continue };
                let smooth_with = |other: Option<Vec3>| other.filter(|x| o.smooth && dot(x, &n_this) > cos_crease).map_or(n_this, |x| unit_recip(&add(&x, &n_this)));
                let na = smooth_with(ns[(i + n - 1) % n]);
                let nb = smooth_with(ns[(i + 1) % n]);
                let ua = fround(u_at[i] / perimeter);
                let ub = if i + 1 == n { 1.0 } else { fround(u_at[i + 1] / perimeter) };
                let ids = [a, b, copy(b), copy(a)];
                let corner = |k: usize, uv: Vec2, normal: Vec3, from: &Corner| Corner { pos: pos[ids[k] as usize], uv, normal, extra: from.extra.clone() };
                let corners = vec![corner(0, [ua, 0.0], na, ca), corner(1, [ub, 0.0], nb, cb), corner(2, [ub, 1.0], nb, cb), corner(3, [ua, 1.0], na, ca)];
                let (corners, ids) = with_border(corners, ids.to_vec(), &border, &pos);
                walls.push((Poly { corners, attr: attr.clone() }, ids));
            }
        }
        let mut wall_faces = MeshBuilder::new(2 * walls.len(), 2 * walls.len());
        let mut wall_tris: Vec<(Tri, [u32; 3])> = vec![];
        for (p, ids) in walls {
            let made = faces_from_corners(std::slice::from_ref(&p), what)?;
            for t in made.shape.pos.view().tris() {
                let tri = t.map(|p| *p);
                if thin3(&tri) {
                    thin.push((tri, hinted(format!("{} leaves a wall under {} wide at {}", this(), snap_text(), point_text(&center(&tri))), Hint::Further, GENERIC_STUCK)));
                }
                wall_tris.push((tri, tri.map(|q| p.corners.iter().zip(&ids).find(|(c, _)| c.pos == q).map_or(ids[0], |c| *c.1))));
            }
            wall_faces.copy_faces(&made, 0..made.faces());
        }

        let wall_faces = wall_faces.finish(None);

        // The faces beside the region that stretch or shrink with it: none may flatten, turn over or become a sliver at fault.
        // Each of their corners moves in step with the distance, so the limit is found along it, over all of them at once
        // (sampled down from the requested distance, then halved); settle names it, found again by running the whole move.
        let mut beside: Vec<usize> = changed.keys().copied().filter(|ti| !gone.contains(ti)).collect();
        beside.sort();
        struct Source {
            ti: usize,
            src: Tri,
            n: Option<Vec3>,
            /// Whether it was a sliver before. A slot a patch was made again into holds a new triangle, not its source stretched, so the source having been a sliver doesn't excuse it.
            thin: bool,
        }
        let sources: Vec<Source> = beside.iter().map(|&ti| {
            // A piece split off at a point on its side is judged by itself.
            let src = if split_off.contains(&ti) { tri_of(&pos, tris[ti].v) } else { tri_of(&m.pos, m.tris[changed[&ti]].v) };
            Source { ti, n: normal_of(&src), thin: !regrown.contains(&ti) && thin3(&src), src }
        }).collect();
        // The thin triangles, judged by the flat faces of the whole result; all at fault where it can't be made.
        let left: Vec<usize> = sources.iter().filter(|w| w.n.is_some() && !w.thin && thin3(&tri_of(&pos, tris[w.ti].v))).map(|w| w.ti).collect();
        let mut sound: HashSet<usize> = HashSet::new();
        if !thin.is_empty() || !left.is_empty() {
            let noted: Vec<Tri> = thin.iter().map(|x| x.0).chain(left.iter().map(|ti| tri_of(&pos, tris[*ti].v))).collect();
            let faults = self.assemble(pos.clone(), tris.clone(), &gone, &wall_faces).map_or_else(|_| vec![true; noted.len()], |made| noted_faults(&made.0, &noted));
            sound.extend(left.iter().zip(&faults[thin.len()..]).filter(|x| !x.1).map(|x| *x.0));
            if let Some((x, _)) = thin.into_iter().zip(faults).find(|x| x.1) {
                return Err(x.1);
            }
        }
        // Where a refusal says a face beside the region goes wrong: the middle of the triangle now in that slot while it
        // still faces the way its source did; the middle of its source once it has turned over or has no area, as it may
        // then lie outside the part.
        let place_of = |w: &Source| {
            let now = tri_of(&pos, tris[w.ti].v);
            let holds = w.n.is_some_and(|n| normal_of(&now).is_some_and(|x| dot(&x, &n) > 0.0));
            place_in(w.ti, if holds { &now } else { &w.src })
        };
        let placed_at = |id: u32, s: f64| orig(id).map_or_else(|| pos[id as usize], |v| add(&m.pos[v as usize], &scale(&move_of(v), s)));
        // The first face beside the region that is wrong with the move scaled by s. One thin only by the way its face is cut
        // may be thin at any, and one cut again would be cut otherwise at another distance: settle runs those.
        let bad_at = |s: f64| {
            sources.iter().filter(|w| s == 1.0 || !(regrown.contains(&w.ti) || split_off.contains(&w.ti))).find(|w| {
                let Some(n) = &w.n else { return false };
                let p: Tri = tris[w.ti].v.map(|id| placed_at(id, s));
                short_edge(&p).is_some() || !normal_of(&p).is_some_and(|x| dot(&x, n) > 0.0) || (thin3(&p) && !w.thin && !sound.contains(&w.ti))
            })
        };
        // Set when no shorter or longer move passes: the face that goes wrong. Refused after the meet check.
        let mut stuck: Option<&Source> = None;
        if let Some(wrong) = bad_at(1.0) {
            // Searched down from the requested distance to the longest shorter move that passes: a gap closed beside a
            // moved corner is under 3 mm wide at the very start of any move, so the bad moves need not begin at one point.
            if let Some(kg) = (1..=63).rev().map(f64::from).find(|k| bad_at(k / 64.0).is_none()) {
                let (mut good, mut worse) = (kg / 64.0, (kg + 1.0) / 64.0);
                for _ in 0..50 {
                    let mid = (good + worse) / 2.0;
                    if bad_at(mid).is_some() {
                        worse = mid;
                    } else {
                        good = mid;
                    }
                }
                let (_, ft) = metres_below(good * d.abs());
                if ft > 0.0 && bad_at(ft / d.abs()).is_none() {
                    // A shorter move passes here; settle finds how far, running the whole move, as the faces beside may
                    // be triangulated afresh differently at other distances.
                    let place = place_of(wrong);
                    return Err(Refused::Hinted(Box::new(Hinted { base: format!("{} would flatten the face beside it at {place}", this()), hint: Hint::Smaller, stuck: GENERIC_STUCK.to_owned(), flattens: Some(place) })));
                }
            }
            if [1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 16.0].into_iter().any(|s| bad_at(s).is_none()) {
                return Err(hinted(format!("{} leaves the face beside it under {} wide at {}", this(), snap_text(), place_of(wrong)), Hint::Further, GENERIC_STUCK));
            }
            // No distance found that helps; refused after the meet check, which names a meeting if there is one.
            stuck = Some(wrong);
        }
        // The end of a refusal where no shorter or longer move would do: a hint at the move's direction. Where the move
        // runs nearly along a region edge at a corner of the face that goes wrong, it says so.
        let stuck_hint = |w: &Source| {
            let ids: Vec<u32> = tris[w.ti].v.into_iter().filter_map(orig).collect();
            let near_edge = self.boundary().any(|(a, b)| {
                let e = unit_recip(&sub(&m.pos[b as usize], &m.pos[a as usize]));
                (ids.contains(&a) || ids.contains(&b))
                    && [a, b].into_iter().any(|v| {
                        let mv = move_of(v);
                        length(&sub(&mv, &scale(&e, dot(&mv, &e)))) < 0.1 * length(&mv)
                    })
            });
            if near_edge { ", as the move runs nearly along the region's edge there: move at a steeper angle to that edge" } else { ": move the faces another way, or loop cut the face beside them first" }
        };

        // Nothing moved may meet the rest of the part, or another moved face, except where they share a corner.
        let mut all: Vec<Tri> = vec![];
        let mut ids: Vec<[u32; 3]> = vec![];
        for (i, t) in m.tris.iter().enumerate() {
            if !self.in_region[i] && !changed.contains_key(&i) && !gone.contains(&i) {
                all.push(tri_of(&m.pos, t.v));
                ids.push(t.v);
            }
        }
        let first_new = all.len();
        for ti in self.region.iter().map(|ti| *ti as usize).filter(|ti| !gone.contains(ti)).chain(beside.iter().copied()) {
            all.push(tri_of(&pos, tris[ti].v));
            ids.push(tris[ti].v);
        }
        for (t, v) in wall_tris {
            all.push(t);
            ids.push(v);
        }
        let grid = TriGrid::new(&all);
        for i in first_new..all.len() {
            let [lo, hi] = grown_box(&all[i]);
            for j in grid.near(&lo, &hi) {
                let j = j as usize;
                let rest = j < first_new;
                if j == i || (!rest && j < i) || ids[i].iter().any(|v| ids[j].contains(v)) || !triangles_meet(&all[i], &all[j]) {
                    continue;
                }
                let (hint, tail) = stuck.map_or((Hint::Smaller, GENERIC_STUCK), |w| (Hint::Stuck, stuck_hint(w)));
                let said = if rest {
                    format!("{} runs into the part's other side at {}", this(), point_text(&center(&all[j])))
                } else {
                    format!("{} makes the moved faces run into each other at {}", this(), point_text(&center(&all[i])))
                };
                return Err(hinted(said, hint, tail));
            }
        }
        if let Some(w) = stuck {
            return Err(hinted(format!("{} would leave the face beside it at {} folded or under {} wide", this(), place_of(w), snap_text()), Hint::Stuck, stuck_hint(w)));
        }

        let moved = source.iter().enumerate().map(|(k, v)| Moved { from: m.pos[*v as usize], to: pos[m.pos.len() + k] }).collect();
        let (faces, own) = self.assemble(pos, tris, &gone, &wall_faces)?;
        Ok(PushPullResult { made: (own..faces.faces()).collect(), faces, walls: wall_count as f64, stretched, moved })
    }

    /// The faces of one move: `tris` without the emptied slots `gone`, then the walls; and how many come before the walls.
    fn assemble(&self, pos: Vec<Vec3>, tris: Vec<MeshTri>, gone: &HashSet<usize>, wall_faces: &Arc<Mesh>) -> Result<(Arc<Mesh>, u32), SohError> {
        // Each quad_of follows its triangle to its new index.
        let tris = if gone.is_empty() {
            tris
        } else {
            let mut index: Vec<Option<u32>> = vec![None; tris.len()];
            for (n, i) in (0..tris.len()).filter(|i| !gone.contains(i)).enumerate() {
                index[i] = Some(n as u32);
            }
            let kept = tris.into_iter().enumerate().filter(|(i, _)| !gone.contains(i));
            kept.map(|(_, t)| MeshTri { quad_of: t.quad_of.and_then(|q| index[q as usize]), ..t }).collect()
        };
        let out = mesh_faces(&HullMesh { pos, tris }, Some(self.faces), Some(self.what))?;
        let mut faces = MeshBuilder::new((out.corners_len() + wall_faces.corners_len()) / 3, (out.faces() + wall_faces.faces()) as usize);
        faces.copy_faces(&out, 0..out.faces());
        faces.copy_faces(wall_faces, 0..wall_faces.faces());
        Ok((faces.finish(Some(self.faces)), out.faces()))
    }

    /// Round each corner of a boundary loop on a sliding edge, the rest of the part's triangles in order (a fan): those of the sliding face take the moved corner (`new_v`). Where a fan changes from moved to not, along its edge v-w, the gap (v, v', w) is to be closed.
    fn slide_corners(&self, ring: &[u32], slides: &HashSet<(u32, u32)>, move_of: &dyn Fn(u32) -> Vec3, copy: &dyn Fn(u32) -> u32, new_v: &mut JsMap<usize, [u32; 3]>, gaps: &mut Vec<Gap>) -> Result<(), SohError> {
        let m = self.m;
        let n = ring.len();
        for i in 0..n {
            let (v, prev, next) = (ring[i], ring[(i + n - 1) % n], ring[(i + 1) % n]);
            let slide_in = slides.contains(&(prev, v));
            let slide_out = slides.contains(&(v, next));
            if !slide_in && !slide_out {
                continue;
            }
            let t_in = self.rest_owner.get(&(v, prev)).copied();
            let t_out = self.rest_owner.get(&(next, v)).copied();
            // Counterclockwise round v from the incoming edge's neighbor; and, unless that reached the outgoing edge's,
            // back from that one, each until an open edge.
            let mut fwd: Vec<usize> = vec![];
            let mut reached = false;
            let mut cur = t_in;
            while let Some(ti) = cur.filter(|ti| !fwd.contains(ti)) {
                fwd.push(ti);
                let q = self.beside(ti, v).1;
                if q == next {
                    reached = true;
                    break;
                }
                cur = self.rest_owner.get(&(v, q)).copied();
            }
            let mut back: Vec<usize> = vec![];
            if reached {
                back.extend(fwd.iter().rev());
            } else {
                let mut cur = t_out;
                while let Some(ti) = cur.filter(|ti| !back.contains(ti)) {
                    back.push(ti);
                    let p = self.beside(ti, v).0;
                    if p == prev {
                        break;
                    }
                    cur = self.rest_owner.get(&(p, v)).copied();
                }
            }
            let mut here: Vec<usize> = vec![];
            let pv = &m.pos[v as usize];
            let mv = move_of(v);
            let ml = length(&mv);
            // Whether w lies on the line through v along the move (either side of v).
            let along_move = |w: u32| {
                let rel = sub(&m.pos[w as usize], pv);
                length(&sub(&rel, &scale(&mv, dot(&rel, &mv) / (ml * ml)))) <= FUZZ
            };
            // The sliding face's triangles round v take the moved corner, and so do those of other faces lying in its
            // plane (a cap made as a fan of one-triangle faces stretches as one), up to an unmoved face, a walled edge,
            // or an edge along the move (there the faces on either side stay apart cleanly, the edge cut at the moved
            // corner).
            let mut take = |chain: &[usize], start: usize, other: Option<usize>, other_slides: bool| {
                let first = &m.tris[start];
                let n0 = normal_of(&tri_of(&m.pos, first.v));
                let mut last: Option<usize> = None;
                // One triangle of a face of many at both edges: it goes with the one, and the gap at the other is closed.
                let many = self.face_of(start).kind == FaceKind::Flat && self.face_of(start).tris.len() > 2;
                let one_face = |ti: usize| m.tris[ti].face == first.face || (self.seen.of_tri[ti] == self.seen.of_tri[start] && self.face_of(ti).kind == FaceKind::Flat);
                for &ti in chain {
                    if Some(ti) == other && !other_slides && !(ti == start && many) {
                        break;
                    }
                    let t = &m.tris[ti];
                    if let Some(last) = last.filter(|_| !one_face(ti)) {
                        let level = n0.is_some_and(|n0| t.v.iter().all(|u| dot(&sub(&m.pos[*u as usize], pv), &n0).abs() <= FUZZ));
                        let w = m.tris[last].v.into_iter().find(|u| *u != v && t.v.contains(u));
                        if !level || w.is_none_or(along_move) {
                            break;
                        }
                    }
                    if !here.contains(&ti) {
                        here.push(ti);
                    }
                    last = Some(ti);
                    if Some(ti) == other && !other_slides {
                        break;
                    }
                }
                if here.contains(&start) {
                    return Ok(());
                }
                Err(self.refuse(format!("the face beside the region at {} borders it on two sides, one moving along that face and one not; loop cut that face first", point_text(pv))))
            };
            if let Some(t) = t_in.filter(|_| slide_in) {
                take(&fwd, t, t_out, slide_out)?;
            }
            if let Some(t) = t_out.filter(|_| slide_out) {
                take(&back, t, t_in, slide_in)?;
            }
            if let Some(a) = t_in.filter(|t| t_out == Some(*t) && slide_in != slide_out && here.contains(t)) {
                gaps.push(Gap { v, w: if slide_in { next } else { prev }, a, b: None });
            }
            for &ti in &here {
                let t = m.tris[ti].v;
                let nv = new_v.get_or_set(ti, || t);
                for k in 0..3 {
                    if t[k] == v {
                        nv[k] = copy(v);
                        break;
                    }
                }
            }
            for chain in [&fwd, &back] {
                if reached && std::ptr::eq(chain, &back) {
                    continue;
                }
                for w in chain.windows(2) {
                    let (x, y) = (here.contains(&w[0]), here.contains(&w[1]));
                    if x == y {
                        continue;
                    }
                    let (a, b) = if x { (w[0], w[1]) } else { (w[1], w[0]) };
                    if let Some(w) = m.tris[a].v.into_iter().find(|u| *u != v && m.tris[b].v.contains(u)) {
                        gaps.push(Gap { v, w, a, b: Some(b) });
                    }
                }
            }
            if !reached {
                // A moved triangle ending at an open edge keeps the old corner too, for the wall beside it; not where the
                // open side reaches the region's own rim edge, which has no wall.
                if let Some(&a) = fwd.last().filter(|a| here.contains(a) && (t_out.is_some() || !slide_out)) {
                    gaps.push(Gap { v, w: self.beside(a, v).1, a, b: None });
                }
                if let Some(&a) = back.last().filter(|a| here.contains(a) && (t_in.is_some() || !slide_in)) {
                    gaps.push(Gap { v, w: self.beside(a, v).0, a, b: None });
                }
            }
        }
        Ok(())
    }
}

/// Points on the sides of cuts (`split_sides`): a side's two ends, and the point.
pub(crate) type Border = Vec<([u32; 2], u32)>;

/// A wall's or a ring face's corners with the points on its sides among them. It then begins at a corner off the first side
/// that has one, so that a fan from there has area.
pub(crate) fn with_border(corners: Vec<Corner>, ids: Vec<u32>, border: &Border, pos: &[Vec3]) -> (Vec<Corner>, Vec<u32>) {
    let n = ids.len();
    let on = |k: usize| -> Vec<u32> {
        let (a, b) = (ids[k], ids[(k + 1) % n]);
        let far = |g: &u32| distance(&pos[*g as usize], &pos[a as usize]);
        let mut l: Vec<u32> = border.iter().filter(|(s, _)| *s == [a, b] || *s == [b, a]).map(|x| x.1).collect();
        l.sort_by(|x, y| far(x).total_cmp(&far(y)));
        l
    };
    let Some(first) = (0..n).find(|k| !on(*k).is_empty()) else { return (corners, ids) };
    let (mut out, mut names) = (vec![], vec![]);
    for k in (2..n + 2).map(|k| (first + k) % n) {
        let (a, b) = (&corners[k], &corners[(k + 1) % n]);
        out.push(a.clone());
        names.push(ids[k]);
        for g in on(k) {
            let p = pos[g as usize];
            out.push(Corner { pos: p, ..lerp_corner(a, b, distance(&p, &a.pos) / distance(&b.pos, &a.pos)) });
            names.push(g);
        }
    }
    (out, names)
}

/// How a triangle came out of the move.
#[derive(Clone, Copy, PartialEq)]
enum State {
    Sound,
    /// A sliver its source wasn't.
    Thin,
    /// Turned over, or without area or a side.
    Broken,
}

/// A triangle's height over its longest side.
fn height(t: &Tri) -> f64 {
    let longest = (0..3).map(|k| distance(&t[(k + 1) % 3], &t[k])).fold(0.0, js_max);
    if longest > 0.0 { length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / longest } else { 0.0 }
}

/// The mesh of one move as its faces are cut again.
struct Work<'a> {
    start: &'a Start<'a>,
    /// The part's points, then the region's moved copies, `given` in all; then the points cuts put on sides.
    pos: Vec<Vec3>,
    given: usize,
    moved: &'a [Option<u32>],
    /// The corners of the triangles beside the region that took a moved copy.
    new_v: &'a JsMap<usize, [u32; 3]>,
    tris: Vec<MeshTri>,
    /// Each changed or added triangle of the rest of the part, with the source triangle it comes from.
    changed: HashMap<usize, usize>,
    /// The pieces each source triangle was cut into.
    family: HashMap<usize, Vec<usize>>,
    /// Where a moved triangle keeps its old corner beside the moved one, and where an unmoved one is cut at the moved
    /// corner: the source triangle, the corner, and the other end of the edge it happens on.
    kept: HashSet<(usize, u32, u32)>,
    cut: HashSet<(usize, u32, u32)>,
    /// The faces whose own triangles can't follow their outline, by their places, each with what it is refused for if it
    /// can't be cut again either.
    torn: BTreeMap<u32, SohError>,
    /// Slots of `tris` emptied by a face cut again into fewer triangles; left out of the result.
    gone: HashSet<usize>,
    /// Slots holding a triangle of a new cut: no longer the triangle their source was.
    regrown: HashSet<usize>,
    /// Slots of pieces split off at a point on a side.
    split_off: HashSet<usize>,
    border: Border,
}

impl Work<'_> {
    fn unpair(&mut self, i: usize) {
        if let Some(q) = self.tris[i].quad_of {
            self.tris[q as usize].quad_of = None;
        }
    }

    /// The piece of source triangle `orig` holding both corners x and y.
    fn piece(&self, orig: usize, x: u32, y: u32) -> Option<usize> {
        let holds = |j: &usize| self.tris[*j].v.contains(&x) && self.tris[*j].v.contains(&y);
        match self.family.get(&orig) {
            Some(f) => f.iter().copied().find(holds),
            None => Some(orig).filter(holds),
        }
    }

    /// Puts two triangles in place of piece i of source triangle `orig`.
    fn halve(&mut self, orig: usize, i: usize, [one, two]: [MeshTri; 2]) {
        self.unpair(i);
        let n = self.tris.len();
        self.family.entry(orig).or_insert_with(|| vec![orig]).push(n);
        self.changed.insert(i, orig);
        self.changed.insert(n, orig);
        self.tris[i] = one;
        self.tris.push(two);
    }

    /// Closes a gap beside the moved copy v2 of its corner: the unmoved face's edge is cut at v2 when v2 lies on it, or else the moved face keeps the old corner too. A gap inside one flat face that its triangles can't close leaves the face to be cut again.
    fn close(&mut self, g: &Gap, v2: u32) -> Result<(), SohError> {
        let start = self.start;
        let of = &start.seen.of_tri;
        let refused = match self.try_close(g, v2) {
            Err(e) => e,
            done => return done,
        };
        if start.face_of(g.a).kind == FaceKind::Flat && g.b.is_some_and(|b| of[b] == of[g.a]) {
            self.torn.entry(of[g.a]).or_insert(refused);
            return Ok(());
        }
        Err(refused)
    }

    fn try_close(&mut self, g: &Gap, v2: u32) -> Result<(), SohError> {
        let m = self.start.m;
        let new_v = self.new_v;
        let final_w = |ti: usize| {
            let old = m.tris[ti].v;
            let k = old.iter().position(|x| *x == g.w).unwrap_or(0);
            new_v.get(&ti).unwrap_or(&old)[k]
        };
        let (pv, p2) = (self.pos[g.v as usize], self.pos[v2 as usize]);
        let wa = final_w(g.a);
        if g.b.is_some_and(|b| final_w(b) != wa) {
            return Err(self.start.refuse(format!("the faces beside the region at {} would have to stretch two ways at once; loop cut there first", point_text(&pv))));
        }
        let u = sub(&p2, &pv);
        let l = length(&u);
        let rel = sub(&self.pos[wa as usize], &pv);
        let s = dot(&rel, &u) / l;
        let cant = |p: &Vec3| self.start.refuse(format!("the faces beside the region at {} can't stretch with it; loop cut there first", point_text(p)));
        if length(&sub(&rel, &scale(&u, s / l))) <= FUZZ && s > -FUZZ {
            // The moved corner lies on the edge v-w, short of w: that edge of the unmoved face is cut there. (At w or past
            // it, the moved face flattens or turns over, refused later.)
            let Some(b) = g.b.filter(|_| s > l + FUZZ) else { return Ok(()) };
            self.cut.insert((b, g.v, g.w));
            let i = self.piece(b, g.v, wa).ok_or_else(|| cant(&p2))?;
            let t = &self.tris[i];
            let place = |x: u32| t.v.iter().position(|v| *v == x).unwrap_or(0);
            let (kx, ky) = (place(g.v), place(wa));
            let cz = lerp_corner(&t.c[kx], &t.c[ky], l / s);
            let mut one = MeshTri { quad_of: None, ..t.clone() };
            let mut two = one.clone();
            one.v[ky] = v2;
            one.c[ky] = cz.clone();
            two.v[kx] = v2;
            two.c[kx] = cz;
            self.halve(b, i, [one, two]);
            return Ok(());
        }
        // Otherwise the moved face takes its old corner back beside the moved one: (Q, v', v, P), split into two triangles
        // along whichever diagonal leaves both facing the way the face did.
        self.kept.insert((g.a, g.v, g.w));
        let i = self.piece(g.a, v2, wa).ok_or_else(|| cant(&pv))?;
        let t = &self.tris[i];
        let k = t.v.iter().position(|v| *v == v2).unwrap_or(0);
        let (kp, kq) = ((k + 2) % 3, (k + 1) % 3);
        // The first place of an id, as a triangle with a corner twice has it.
        let own = |k: usize| (t.v[k], &t.c[t.v.iter().position(|v| *v == t.v[k]).unwrap_or(k)]);
        let (p, q, c2) = (own(kp), own(kq), (v2, &t.c[k]));
        let ring = if wa == t.v[kp] { [q, c2, (g.v, &t.c[k]), p] } else { [c2, p, q, (g.v, &t.c[k])] };
        let n0 = tri_normal(&tri_of(&m.pos, m.tris[g.a].v));
        // Counterclockwise (x, y, z) stored clockwise as (x, z, y).
        let tri = |x: usize, y: usize, z: usize| MeshTri { v: [x, z, y].map(|k| ring[k].0), c: [x, z, y].map(|k| ring[k].1.clone()), attr: t.attr.clone(), face: t.face, group: t.group, quad_of: None };
        // The first diagonal unless only the other leaves both halves facing right, or only it leaves neither a sliver.
        let facing = |pr: &[MeshTri; 2]| pr.iter().all(|x| normal_of(&tri_of(&self.pos, x.v)).is_some_and(|n| dot(&n, &n0) > 0.0));
        let clean = |pr: &[MeshTri; 2]| facing(pr) && !pr.iter().any(|x| thin3(&tri_of(&self.pos, x.v)));
        let mut pair = [tri(0, 1, 2), tri(0, 2, 3)];
        let other = [tri(1, 2, 3), tri(1, 3, 0)];
        if (!facing(&pair) && facing(&other)) || (!clean(&pair) && clean(&other)) {
            pair = other;
        }
        self.halve(g.a, i, pair);
        Ok(())
    }

    /// How the triangle in slot ti stands to its source: a sliver that was one before is sound.
    fn state(&self, ti: usize) -> State {
        let m = self.start.m;
        let src = tri_of(&m.pos, m.tris[self.changed.get(&ti).copied().unwrap_or(ti)].v);
        let Some(n) = normal_of(&src) else { return State::Sound };
        let p = tri_of(&self.pos, self.tris[ti].v);
        if short_edge(&p).is_some() || !normal_of(&p).is_some_and(|x| dot(&x, &n) > 0.0) || (height(&p) < LEAST_FT && height(&src) >= LEAST_FT) {
            State::Broken
        } else if thin3(&p) && !thin3(&src) {
            State::Thin
        } else {
            State::Sound
        }
    }

    /// The source triangles of a face on one side of the region's edge, and the slots their triangles stand in.
    fn part_of(&self, face: u32, in_region: bool) -> (Vec<u32>, Vec<usize>) {
        let tris: Vec<u32> = self.start.seen.all[face as usize].tris.iter().copied().filter(|i| self.start.in_region[*i as usize] == in_region).collect();
        let mut slots: Vec<usize> = tris.iter().flat_map(|i| self.family.get(&(*i as usize)).cloned().unwrap_or_else(|| vec![*i as usize])).collect();
        slots.sort_unstable();
        (tris, slots)
    }

    /// The faces whose triangles came out folded or thin, cut again from their new outlines. A face whose outline is sound is
    /// cut by itself. One that is not (a loose triangle of a fan, turned over) is cut as one with the faces beside it that lie
    /// in its plane and carry the same: first those the move changed, then all of them. What can't be cut so stays as it came
    /// out, for the refusal to name. Each face that changed is one face again.
    fn mend(&mut self) -> Result<(), SohError> {
        let start = self.start;
        let of = &start.seen.of_tri;
        let touched: BTreeSet<u32> = self.changed.values().map(|ti| of[*ti]).collect();
        let moving: BTreeSet<u32> = start.region.iter().map(|ti| of[*ti as usize]).collect();
        // The new cuts, each with the slots it goes into.
        let mut cuts: BTreeMap<(bool, u32), (Vec<usize>, Cut)> = BTreeMap::new();
        let mut broken: Vec<u32> = vec![];
        for (in_region, face) in touched.iter().map(|f| (false, *f)).chain(moving.iter().map(|f| (true, *f))) {
            let (tris, slots) = self.part_of(face, in_region);
            let worst = slots.iter().map(|ti| self.state(*ti)).fold(State::Sound, |w, s| if w == State::Broken || s == State::Sound { w } else { s });
            let is_broken = worst == State::Broken || (!in_region && self.torn.contains_key(&face));
            if !is_broken && worst == State::Sound {
                continue;
            }
            let flat = start.seen.all[face as usize].kind == FaceKind::Flat;
            let again = self.again(&tris, in_region).filter(|c| flat && (!in_region || c.tris.len() <= slots.len()));
            // One that is thin only by its cut may stay so: a new cut has to be better.
            match again.filter(|c| is_broken || !c.tris.iter().any(|t| thin3(&self.places(c, t.v)))) {
                Some(cut) => drop(cuts.insert((in_region, face), (slots, cut))),
                None if is_broken && !in_region => broken.push(face),
                None => {}
            }
        }
        let mut taken: HashSet<u32> = HashSet::new();
        for face in broken {
            if taken.contains(&face) {
                continue;
            }
            let near = self.patch(face, &|f| touched.contains(&f) && !taken.contains(&f));
            let all = self.patch(face, &|f| !taken.contains(&f));
            let last = if all.len() > near.len() { Some(all) } else { None };
            let mut made = None;
            for faces in [Some(near), last].into_iter().flatten().filter(|l| l.len() > 1) {
                let (tris, mut slots): (Vec<Vec<u32>>, Vec<Vec<usize>>) = faces.iter().map(|f| self.part_of(*f, false)).unzip();
                let mut tris = tris.concat();
                tris.sort_unstable();
                if let Some(cut) = self.again(&tris, false) {
                    let mut slots = std::mem::take(&mut slots).concat();
                    slots.sort_unstable();
                    made = Some((faces, slots, cut));
                    break;
                }
            }
            if let Some((faces, slots, cut)) = made {
                faces.iter().for_each(|f| {
                    cuts.remove(&(false, *f));
                });
                taken.extend(faces);
                cuts.insert((false, face), (slots, cut));
            } else if let Some(e) = self.torn.remove(&face) {
                return Err(e);
            }
        }
        // A face that changed is a new one, of the triangles it has now; one the region's edge parts is two.
        for (in_region, face) in touched.iter().map(|f| (false, *f)).chain(moving.iter().map(|f| (true, *f))).chain(moving.iter().filter(|f| !touched.contains(f)).map(|f| (false, *f))) {
            let whole = start.seen.all[face as usize].tris.len();
            let (tris, slots) = self.part_of(face, in_region);
            if tris.is_empty() || (tris.len() == whole && !(touched.contains(&face) && !in_region)) {
                continue;
            }
            // Four corners may bend; a bent face of more is loose triangles.
            let one = slots.len() == 2 || (slots.len() > 2 && start.seen.all[face as usize].kind == FaceKind::Flat);
            let group = if one { new_group() } else { NO_GROUP };
            slots.iter().for_each(|ti| self.tris[*ti].group = group);
        }
        for ((in_region, _), (slots, cut)) in cuts {
            self.place(slots, cut, in_region);
        }
        self.share_border();
        Ok(())
    }

    /// Where the corners of a cut's triangle are.
    fn places(&self, c: &Cut, v: [u32; 3]) -> Tri {
        v.map(|g| (g as usize).checked_sub(self.given).map_or_else(|| self.pos[g as usize], |k| c.border[k].1))
    }

    /// The faces of the rest of the part that lie in one plane with `first`, joined to it by edges, with the same attributes
    /// and the same corner data wherever two of them share a corner, of those `may` lets in. None with a bad edge near it.
    fn patch(&self, first: u32, may: &dyn Fn(u32) -> bool) -> Vec<u32> {
        let (start, m) = (self.start, self.start.m);
        let all = &start.seen.all;
        let plane = &all[first as usize].plane;
        let attr = &m.tris[all[first as usize].tris[0] as usize].attr;
        let corners = |f: u32| all[f as usize].tris.iter().filter(|i| !start.in_region[**i as usize]).flat_map(|i| m.tris[*i as usize].v.iter().zip(&m.tris[*i as usize].c));
        let mut data: HashMap<u32, &Corner> = corners(first).map(|(v, c)| (*v, c)).collect();
        let mut out = vec![first];
        if !plane.off.is_finite() {
            return out;
        }
        let mut k = 0;
        while k < out.len() {
            for i in all[out[k] as usize].tris.iter().filter(|i| !start.in_region[**i as usize]) {
                for side in 0..3 {
                    let Some((j, _)) = start.seen.across.at(*i, side).filter(|(j, _)| !start.in_region[*j as usize]) else { continue };
                    let f = start.seen.of_tri[j as usize];
                    let face = &all[f as usize];
                    let level = |i: &u32| {
                        let t = m.tris[*i as usize].v;
                        same_bytes(&m.tris[*i as usize].attr, attr) && t.iter().chain(self.new_v.get(&(*i as usize)).unwrap_or(&t)).all(|v| plane.above(&self.pos[*v as usize]).abs() <= FUZZ)
                    };
                    if !out.contains(&f)
                        && may(f)
                        && !start.bad.near(j)
                        && face.plane.off.is_finite()
                        && dot(&face.plane.n, &plane.n) > 1.0 - 1e-12
                        && face.tris.iter().all(level)
                        && corners(f).all(|(v, c)| data.get(v).is_none_or(|d| same_corner_data(d, c)))
                    {
                        data.extend(corners(f).map(|(v, c)| (*v, c)));
                        out.push(f);
                    }
                }
            }
            k += 1;
        }
        out
    }

    /// The outline of source triangles `tris` after the move, by places in `pos`. None where it has no loops of three points
    /// or more.
    fn outline(&self, tris: &[u32], in_region: bool) -> Option<Vec<Vec<u32>>> {
        let m = self.start.m;
        let loops = loops_of(m, tris).filter(|l| !l.is_empty())?;
        let mut at: HashMap<(u32, u32), usize> = HashMap::new();
        for i in tris {
            let v = m.tris[*i as usize].v;
            (0..3).for_each(|k| {
                at.insert((v[k], v[(k + 1) % 3]), *i as usize);
            });
        }
        let has_moved = |ti: usize, v: u32| self.new_v.get(&ti).is_some_and(|now| m.tris[ti].v.iter().zip(now).any(|(old, new)| *old == v && *new != v));
        let mut out = vec![];
        for l in loops {
            let n = l.len();
            let mut round: Vec<u32> = vec![];
            for i in 0..n {
                let (p, v, q) = (l[(i + n - 1) % n], l[i], l[(i + 1) % n]);
                let Some(copy) = self.moved[v as usize] else {
                    round.push(v);
                    continue;
                };
                if in_region {
                    round.push(copy);
                    continue;
                }
                // The face's triangles at the side that comes to v and at the side that leaves it.
                let (f, g) = (*at.get(&(p, v))?, *at.get(&(v, q))?);
                let (a, b) = (has_moved(f, v), has_moved(g, v));
                let own = |moved: bool| if moved { copy } else { v };
                let mut put = |x: u32| if round.last() != Some(&x) { round.push(x) };
                if (if a { &self.kept } else { &self.cut }).contains(&(f, v, p)) {
                    put(own(!a));
                }
                put(own(a));
                put(own(b));
                if (if b { &self.kept } else { &self.cut }).contains(&(g, v, q)) {
                    put(own(!b));
                }
            }
            if round.len() > 1 && round.first() == round.last() {
                round.pop();
            }
            if round.len() < 3 {
                return None;
            }
            out.push(round);
        }
        Some(out)
    }

    /// Source triangles `tris` cut again as one face from their outline after the move, a corner that went with the region
    /// keeping what it carried; None where the outline isn't sound, or the cut would have a triangle too thin for the game.
    fn again(&self, tris: &[u32], in_region: bool) -> Option<Cut> {
        let m = self.start.m;
        let mut loops = self.outline(tris, in_region)?;
        let places: Vec<Vec<Vec3>> = loops.iter().map(|l| l.iter().map(|g| self.pos[*g as usize]).collect()).collect();
        let was = |i: &u32| tri_of(&m.pos, m.tris[*i as usize].v);
        // As flat as it was: the region's corners go each its own way.
        let bend = |ls: &[Vec<Vec3>]| plane_of_loops(ls.iter().map(|l| &l[..])).map(|p| p.off);
        let before: Vec<Vec<Vec3>> = loops_of(m, tris)?.iter().map(|l| l.iter().map(|g| m.pos[*g as usize]).collect()).collect();
        if !(bend(&places)? <= js_max(FACE_FLAT_FT, bend(&before)?)) {
            return None;
        }
        // A corner that is only where it went has its old number there, so that it keeps what it carried.
        let on: HashSet<u32> = loops.iter().flatten().copied().collect();
        let mut pos = self.pos.clone();
        let mut back: HashMap<u32, u32> = HashMap::new();
        let mut both: Vec<(u32, u32)> = vec![];
        for v in tris.iter().flat_map(|i| m.tris[*i as usize].v) {
            let Some(copy) = self.moved[v as usize].filter(|c| in_region || on.contains(c)) else { continue };
            if !in_region && on.contains(&v) {
                both.push((copy, v));
            } else {
                back.insert(v, copy);
                pos[v as usize] = self.pos[copy as usize];
            }
        }
        let named: HashMap<u32, u32> = back.iter().map(|(v, copy)| (*copy, *v)).collect();
        loops.iter_mut().flatten().for_each(|g| *g = named.get(g).copied().unwrap_or(*g));
        let lines = hidden_lines(m, tris);
        let mut cut = cut_again(&OldFace { m, tris }, &NewOutline { loops: &loops, lines: &lines, pos: &pos }, self.start.what).ok()?;
        let now = |g: u32| back.get(&g).copied().unwrap_or(g);
        for t in &mut cut.tris {
            t.v = t.v.map(now);
            // Where the face has a corner both where it was and where it went, both carry the same, as the stretched one does.
            for k in 0..3 {
                let Some((_, v)) = both.iter().find(|b| b.0 == t.v[k]) else { continue };
                let mut old = tris.iter().filter_map(|i| m.tris[*i as usize].v.iter().position(|x| x == v).map(|k| &m.tris[*i as usize].c[k]));
                let Some(first) = old.next().filter(|c| old.all(|d| same_corner_data(c, d))) else { continue };
                t.c[k] = Corner { pos: t.c[k].pos, ..first.clone() };
            }
        }
        cut.border.iter_mut().for_each(|b| b.0 = b.0.map(now));
        // A needle that was one before is no worse now.
        let least = tris.iter().map(|i| height(&was(i))).fold(LEAST_FT, js_min);
        let bad = cut.tris.iter().map(|t| self.places(&cut, t.v)).any(|t| short_edge(&t).is_some() || height(&t) < least);
        (!bad).then_some(cut)
    }

    /// Puts a cut into the slots of the triangles it stands for: the last ones unfilled are emptied, and triangles over go at
    /// the end.
    fn place(&mut self, slots: Vec<usize>, cut: Cut, in_region: bool) {
        let first = self.pos.len() as u32;
        let id = |g: u32| if (g as usize) < self.given { g } else { first + g - self.given as u32 };
        let source = self.changed.get(&slots[0]).copied().unwrap_or(slots[0]);
        let end = self.tris.len();
        let slot = |k: usize| slots.get(k).copied().unwrap_or(end + k - slots.len());
        let count = cut.tris.len();
        for (k, t) in cut.tris.into_iter().enumerate() {
            let t = MeshTri { v: t.v.map(id), quad_of: t.quad_of.map(|q| slot(q as usize) as u32), ..t };
            let ti = slot(k);
            if ti < end { self.tris[ti] = t } else { self.tris.push(t) }
            self.regrown.insert(ti);
            if !in_region {
                self.changed.entry(ti).or_insert(if ti < self.start.m.tris.len() { ti } else { source });
            }
        }
        self.gone.extend(slots.iter().skip(count));
        for (k, (side, p)) in cut.border.into_iter().enumerate() {
            self.pos.push(p);
            self.border.push((side.map(id), first + k as u32));
        }
    }

    /// Gives the points cuts put on their sides to the faces on the other side. The walls get theirs as they are made.
    fn share_border(&mut self) {
        if self.border.is_empty() {
            return;
        }
        // An emptied slot has no side.
        for ti in &self.gone {
            self.tris[*ti].v = [0; 3];
            self.tris[*ti].quad_of = None;
        }
        let before: Vec<[u32; 3]> = self.tris.iter().map(|t| t.v).collect();
        let mut m = HullMesh { pos: std::mem::take(&mut self.pos), tris: std::mem::take(&mut self.tris) };
        split_sides(&mut m, &self.border);
        (self.pos, self.tris) = (m.pos, m.tris);
        for (ti, t) in self.tris.iter().enumerate() {
            if ti >= before.len() {
                self.split_off.insert(ti);
                self.changed.insert(ti, ti);
            } else if t.v != before[ti] && !self.start.in_region.get(ti).copied().unwrap_or(false) {
                self.changed.entry(ti).or_insert(ti);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::build::hull::kernel::{check_closed_solid, signed_volume};
    use crate::geometry::rasterise::mesh_tris;

    /// A box 4 by 4 by 2 whose top is two faces that meet at `x`, so its front and back have five corners. Every corner's
    /// UV is its x and z. The top's left half is stored face `LEFT`; the front is a fan from its lower left corner.
    pub(crate) fn box_split_at(x: f64) -> Arc<Mesh> {
        let poly = |ps: &[Vec3]| Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: [p[0], p[2]], normal: [0.0, 0.0, 1.0], extra: vec![0] }).collect(), attr: vec![0] };
        let polys = [
            poly(&[[0.0, 0.0, 2.0], [x, 0.0, 2.0], [x, 4.0, 2.0], [0.0, 4.0, 2.0]]),
            poly(&[[x, 0.0, 2.0], [4.0, 0.0, 2.0], [4.0, 4.0, 2.0], [x, 4.0, 2.0]]),
            poly(&[[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 0.0, 2.0], [x, 0.0, 2.0], [0.0, 0.0, 2.0]]),
            poly(&[[4.0, 4.0, 0.0], [0.0, 4.0, 0.0], [0.0, 4.0, 2.0], [x, 4.0, 2.0], [4.0, 4.0, 2.0]]),
            poly(&[[0.0, 4.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 2.0], [0.0, 4.0, 2.0]]),
            poly(&[[4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [4.0, 4.0, 2.0], [4.0, 0.0, 2.0]]),
            poly(&[[0.0, 4.0, 0.0], [4.0, 4.0, 0.0], [4.0, 0.0, 0.0], [0.0, 0.0, 0.0]]),
        ];
        faces_from_corners(&polys, "test").unwrap()
    }

    pub(crate) fn split_box() -> Arc<Mesh> {
        box_split_at(2.0)
    }

    pub(crate) const LEFT: u32 = 0;

    /// A box 4 by 4 and `n` times 4 long, each length with four sides of its own: top, front, back and bottom, by stored face
    /// 4 k to 4 k + 3; then the two ends, the one far along x last. A fin stands on the edge between the first top and front.
    pub(crate) fn finned_box(n: u32) -> Arc<Mesh> {
        let poly = |ps: [Vec3; 4]| Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: [p[0], p[2]], normal: [0.0, 0.0, 1.0], extra: vec![0] }).collect(), attr: vec![0] };
        let mut polys = vec![];
        for a in (0..n).map(|k| 4.0 * f64::from(k)) {
            let b = a + 4.0;
            polys.push(poly([[a, 0.0, 4.0], [b, 0.0, 4.0], [b, 4.0, 4.0], [a, 4.0, 4.0]]));
            polys.push(poly([[a, 0.0, 0.0], [b, 0.0, 0.0], [b, 0.0, 4.0], [a, 0.0, 4.0]]));
            polys.push(poly([[b, 4.0, 0.0], [a, 4.0, 0.0], [a, 4.0, 4.0], [b, 4.0, 4.0]]));
            polys.push(poly([[a, 4.0, 0.0], [b, 4.0, 0.0], [b, 0.0, 0.0], [a, 0.0, 0.0]]));
        }
        let e = 4.0 * f64::from(n);
        polys.push(poly([[0.0, 4.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 4.0], [0.0, 4.0, 4.0]]));
        polys.push(poly([[e, 0.0, 0.0], [e, 4.0, 0.0], [e, 4.0, 4.0], [e, 0.0, 4.0]]));
        polys.push(poly([[0.0, 0.0, 4.0], [4.0, 0.0, 4.0], [4.0, -2.0, 6.0], [0.0, -2.0, 6.0]]));
        faces_from_corners(&polys, "test").unwrap()
    }

    /// What a refusal for the fin's edge says.
    pub(crate) const AT_FIN: &str = "three faces on one edge at (2.0, 0.0, 4.0)";

    /// Whether every face of `was` that ends at `x` or before it, the fin among them, is in `now` with all its corners carry.
    pub(crate) fn kept_up_to(x: f64, was: &Arc<Mesh>, now: &Arc<Mesh>) -> bool {
        let face = |m: &Arc<Mesh>, f: u32| (m.kind(f), m.corners(f).map(|c| (*m.shape.pos.view().at(c), m.uv.at(c), *m.nrm.view().at(c))).collect::<Vec<_>>());
        let has: Vec<_> = (0..now.faces()).map(|f| face(now, f)).collect();
        (0..was.faces()).map(|f| face(was, f)).filter(|f| f.1.iter().all(|c| c.0[0] <= x)).all(|f| has.contains(&f))
    }

    fn pushed(m: &Arc<Mesh>, distance: f64) -> Result<PushPullResult, SohError> {
        push_pull_faces(m, &[LEFT].into_iter().collect(), &PushPullOptions { distance, direction: None, walls: None, segment: false }, None)
    }

    /// Below the line from the front's lower left corner to its upper right one, across which its own triangles turn over.
    #[test]
    fn a_side_pushed_past_its_own_cut_is_one_face_with_a_notch() {
        let r = pushed(&split_box(), -1.5).unwrap();
        check_closed_solid("test", &r.faces, "the box").unwrap();
        assert!((signed_volume(&r.faces) - 20.0).abs() < 1e-6);
        assert_eq!(r.walls, 1.0);
        let seen = faces_of(welded_view(&r.faces));
        // The seven it had and the wall.
        assert_eq!(seen.all.len(), 8);
        let sides: Vec<&Face> = seen.all.iter().filter(|f| f.loops[0].len() == 6).collect();
        assert_eq!(sides.len(), 2);
        assert!(sides.iter().all(|f| f.loops.len() == 1 && f.tris.len() == 4));
    }

    #[test]
    fn loose_triangles_in_one_plane_are_cut_as_one_where_one_turns_over() {
        let mut c = crate::mesh::Columns::of(&split_box());
        c.groups = None;
        let r = pushed(&c.finish(None), -1.5).unwrap();
        check_closed_solid("test", &r.faces, "the box").unwrap();
        assert!((signed_volume(&r.faces) - 20.0).abs() < 1e-6);
        assert_eq!(mesh_tris(&r.faces).count(), 2 * 6 + 2 * 4);
    }

    #[test]
    fn a_push_through_the_far_side_is_refused_and_a_pull_keeps_every_face() {
        assert!(pushed(&split_box(), -2.5).is_err());
        let r = pushed(&split_box(), 1.0).unwrap();
        assert!((signed_volume(&r.faces) - 40.0).abs() < 1e-6);
        assert_eq!(faces_of(welded_view(&r.faces)).all.len(), 8);
    }

    /// Pulled out, the far end stretches the four sides of the last length; those of the length before lie beside them.
    #[test]
    fn a_fin_far_away_stays_and_one_beside_what_moves_is_refused_by_place() {
        let push = |m: &Arc<Mesh>, face: u32| push_pull_faces(m, &[face].into_iter().collect(), &PushPullOptions { distance: 1.0, direction: None, walls: None, segment: false }, None);
        let m = finned_box(3);
        let r = push(&m, 13).unwrap();
        assert_eq!((r.faces.faces(), r.walls, r.stretched.len()), (m.faces(), 0.0, 4));
        assert!(kept_up_to(8.0, &m, &r.faces));
        assert_eq!(edge_uses(&welded_view(&r.faces).m).iter().filter(|x| x.1.len() == 3).count(), 1);
        // The top beside the fin's.
        assert!(push(&m, 4).err().unwrap().message.contains(AT_FIN));
        // With two lengths the sides that stretch are the ones beside the fin's faces.
        assert!(push(&finned_box(2), 9).err().unwrap().message.contains(AT_FIN));
    }

    /// With `segment` the far end keeps the four sides it had and gets four new ones, each a face of its own; without, as above, they stretch.
    #[test]
    fn a_segment_grows_where_the_sides_run_straight_on() {
        let push = |m: &Arc<Mesh>, face: u32, distance: f64| push_pull_faces(m, &[face].into_iter().collect(), &PushPullOptions { distance, direction: None, walls: None, segment: true }, None).unwrap();
        // The end at x = 4, whose front and back have five corners.
        let m = split_box();
        let end = (0..m.faces()).find(|f| m.shape.pos.view().iter_of(m.corners(*f)).all(|p| p[0] == 4.0)).unwrap();
        let long = push(&m, end, 3.0);
        check_closed_solid("test", &long.faces, "the box").unwrap();
        assert!((signed_volume(&long.faces) - 56.0).abs() < 1e-6);
        assert_eq!((long.walls, long.stretched.len()), (4.0, 0));
        let seen = |m: &Arc<Mesh>| faces_of(welded_view(m)).all.len();
        assert_eq!(seen(&long.faces), seen(&m) + 4);
        // Pushed in, a wall would stand inside: the sides get shorter.
        let short = push(&m, end, -1.0);
        assert_eq!((short.walls, seen(&short.faces)), (0.0, seen(&m)));
        assert!((signed_volume(&short.faces) - 24.0).abs() < 1e-6);
    }

    /// The left half of a top that stands higher than the right one: beside it, three sides end at it and the step runs on ahead or behind.
    #[test]
    fn a_step_slides_ahead_of_a_segment_and_gets_one_behind_it() {
        let segment = |m: &Arc<Mesh>, face: u32, distance: f64| push_pull_faces(m, &[face].into_iter().collect(), &PushPullOptions { distance, direction: None, walls: None, segment: true }, None).unwrap();
        let low = pushed(&split_box(), -1.0).unwrap().faces;
        // The low half pulled up: the step is ahead and gets shorter, the three others get a wall.
        let up = segment(&low, LEFT, 0.5);
        check_closed_solid("test", &up.faces, "the step").unwrap();
        assert_eq!(up.walls, 3.0);
        assert!((signed_volume(&up.faces) - 28.0).abs() < 1e-6);
        // The high half pulled up: all four sides are behind.
        let high = segment(&low, 1, 0.5);
        check_closed_solid("test", &high.faces, "the step").unwrap();
        assert_eq!(high.walls, 4.0);
        assert!((signed_volume(&high.faces) - 28.0).abs() < 1e-6);
    }

    /// One of two plates side by side: at its three open edges the segment has walls too, as on a body with lines.
    #[test]
    fn a_plate_gets_its_segment_at_open_edges() {
        let plate = |a: f64| Poly { corners: [[a, 0.0, 0.0], [a + 4.0, 0.0, 0.0], [a + 4.0, 4.0, 0.0], [a, 4.0, 0.0]].iter().map(|p| Corner { pos: *p, uv: [p[0], p[1]], normal: [0.0, 0.0, 1.0], extra: vec![0] }).collect(), attr: vec![0] };
        let two = faces_from_corners(&[plate(0.0), plate(4.0)], "test").unwrap();
        let pull = |segment: bool| push_pull_faces(&two, &[LEFT].into_iter().collect(), &PushPullOptions { distance: 1.0, direction: None, walls: None, segment }, None).unwrap().walls;
        assert_eq!((pull(false), pull(true)), (1.0, 4.0));
    }
}
