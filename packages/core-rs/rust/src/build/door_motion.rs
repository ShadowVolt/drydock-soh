// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! How a door moves (build/door-motion.ts): its eleven state meshes from one motion (a slide, a swing or a split), whether a
//! motion fits the leaves, and the motion a new door gets.

use crate::build::clearances::clearances_ft::{PATH_HEIGHT_FT, VOID_FLOOR_INSET_FT};
use crate::build::hull::join::loose_pieces;
use crate::companion::Edge;
use crate::geometry::leaf_frame::extent;
use crate::geometry::rays::intersect_ray_faces;
use crate::js::jsnum::{js_max, js_min, js_round, to_fixed, to_js_string};
use crate::js::map::JsMap;
use crate::mesh::MeshBuilder;
use crate::model::mat4::{multiply, rotation, translation};
use crate::model::state_parts::{DOOR_CLOSED, DOOR_OPEN};
use crate::model::transform::transform_faces;
use crate::vec3::{add, cross, distance, dot, length, scale, sub, Vec3};
use CompanionDoorMotion::{Slide, Split, Swing};
use crate::companion::DoorMotion as CompanionDoorMotion;
use crate::format::errors::SohError;
use crate::format::parts::StateId;
use crate::geometry::leaf_frame::LeafFrame;
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone)]
pub struct MotionStatesResult {
    pub state: StateId,
    pub faces: Arc<Mesh>,
}

#[derive(Clone)]
pub struct DefaultMotionResult {
    pub motion: CompanionDoorMotion,
    pub no_pocket: bool,
}

/// Null, or why `m` isn't a motion for these leaves, naming the field: an unknown kind, a slide's direction or a
/// distanceFt not over 0, a swing's hinge, an angleDeg outside 1-180 or opensTo, a split's distanceFt, a split with a
/// piece across the frame's middle (named by its leaf and place) or with every piece on one side, or no leaf faces.
pub fn motion_problem(m: &Value, leaves: &[Arc<Mesh>], f: &LeafFrame) -> Result<Option<String>, SohError> {
    if !leaves.iter().any(|l| l.faces() > 0) && matches!(m, Value::Obj(_)) {
        return Ok(Some("a door needs at least one leaf with faces".to_owned()));
    }
    match read_motion(m) {
        Err(why) => Ok(Some(why)),
        Ok(m) => typed_problem(&m, leaves, f),
    }
}

/// The 11 motion meshes, state k being the motion at k/10 (DOOR_STATES.Closed 0 ... Open 10), each leaf moved rigidly.
/// State 0 is the leaves' own face objects, concatenated in order; every other state has the same faces in the same
/// order. A slide moves along `t` (left −t, right +t) or `up` (up, down). A split sorts every loose piece of every leaf
/// by the side of the frame's middle it lies on, and each side moves out as one rigid leaf, by `distanceFt` or else that
/// side's full width (from the middle to its outermost edge), so a handle stays on its leaf. A swing turns about the
/// hinge line (left and right: along `up` at the leaf's least or most `t`; top and bottom: along `t` at its most or least
/// `up`), on the leaf's face toward `opensTo` (leafFaces: a handle standing off that face doesn't move the hinge). Throws
/// SohError with motionProblem's reason when `m` isn't a motion for these leaves.
pub fn motion_states(leaves: &[Arc<Mesh>], f: &LeafFrame, m: &CompanionDoorMotion) -> Result<Vec<MotionStatesResult>, SohError> {
    if let Some(problem) = typed_problem(m, leaves, f)? {
        return Err(SohError::new(format!("can't move the door: {problem}")));
    }
    let all = joined(leaves);
    let mut out = vec![MotionStatesResult { state: DOOR_CLOSED, faces: all.clone() }];
    let steps = 1..=DOOR_OPEN.0;
    let share = |k: u8| f64::from(k) / f64::from(DOOR_OPEN.0);
    // Per face, the way it moves at full open.
    let full: Vec<Vec3> = match *m {
        Swing { hinge, angle_deg, opens_to_front } => {
            let (at, axis) = hinge_of(&all, f, hinge, opens_to_front);
            for k in steps {
                let turn = rotation(&axis, (angle_deg * f64::from(k)) / f64::from(DOOR_OPEN.0))?;
                let turn = multiply(&translation(&at), &multiply(&turn, &translation(&scale(&at, -1.0))));
                out.push(MotionStatesResult { state: StateId(k), faces: transform_faces(&all, &turn)? });
            }
            return Ok(out);
        }
        Slide { direction, distance_ft } => {
            let dir = match direction {
                Edge::Right => f.t,
                Edge::Left => scale(&f.t, -1.0),
                Edge::Top => f.up,
                Edge::Bottom => scale(&f.up, -1.0),
            };
            vec![scale(&dir, distance_ft); all.faces() as usize]
        }
        Split { distance_ft } => {
            let s = split_sides(leaves, f)?;
            let mut full = vec![[0.0; 3]; all.faces() as usize];
            let to_left = scale(&f.t, -distance_ft.unwrap_or(s.left_span));
            let to_right = scale(&f.t, distance_ft.unwrap_or(s.right_span));
            s.left.iter().for_each(|i| full[*i as usize] = to_left);
            s.right.iter().for_each(|i| full[*i as usize] = to_right);
            full
        }
    };
    for k in steps {
        let by: Vec<Vec3> = full.iter().map(|d| scale(d, share(k))).collect();
        out.push(MotionStatesResult { state: StateId(k), faces: moved_faces(&all, &by)? });
    }
    Ok(out)
}

/// The default motion and whether it is a swing for want of a pocket.
pub fn default_motion(leaves: &[Arc<Mesh>], f: &LeafFrame, solids: &Arc<Mesh>) -> Result<DefaultMotionResult, SohError> {
    let left = pocket_run(f, solids, -1.0);
    let right = pocket_run(f, solids, 1.0);
    let best = if left > right { Edge::Left } else { Edge::Right };
    let slide = Slide { direction: best, distance_ft: f.width };
    if f.level {
        return Ok(DefaultMotionResult { motion: slide, no_pocket: false });
    }
    let s = split_sides(leaves, f)?;
    if s.across.is_none() && !s.left.is_empty() && !s.right.is_empty() {
        if left >= s.left_span && right >= s.right_span {
            return Ok(DefaultMotionResult { motion: Split { distance_ft: None }, no_pocket: false });
        }
    } else if js_max(left, right) >= f.width {
        return Ok(DefaultMotionResult { motion: slide, no_pocket: false });
    }
    let at = add(&f.center, &scale(&f.up, VOID_FLOOR_INSET_FT + PATH_HEIGHT_FT - f.height / 2.0));
    // Each ray starts 0.01 ft off the mid-plane, so walls lying in it (walls that touch) don't end it at once.
    let run = |k: f64| clear_run(solids, &add(&at, &scale(&f.n, RAY_INSET_FT * k)), &scale(&f.n, k), FLOOR_REACH_FT) + RAY_INSET_FT;
    let opens_to_front = run(-1.0) <= run(1.0);
    // Hinged on the left as seen from the side it opens into: seen from the back, the frame's right is the viewer's left.
    let hinge = if opens_to_front { Edge::Left } else { Edge::Right };
    Ok(DefaultMotionResult { motion: Swing { hinge, angle_deg: 90.0, opens_to_front }, no_pocket: true })
}

type DoorMotion = CompanionDoorMotion;

/// The pocket rays start this far inside the leaf's edge, so a wall flush with the edge counts (a run of 0).
const RAY_INSET_FT: f64 = 0.01;
/// The pocket ray looks this many leaf widths along the wall, no further.
const POCKET_REACH: f64 = 3.0;
/// A face nearer the mid-plane than this lies in it, not beside it: 0.001 ft.
const CAVITY_MIN_FT: f64 = 1e-3;
/// The floor rays in front and behind look this far, no further.
const FLOOR_REACH_FT: f64 = 20.0;
/// A leaf on one side of the middle may reach past it by this much and still be on that side: 1e-4 ft, over ten float32
/// steps at 100 ft (7.6e-6 ft each), so a stored leaf far from the origin is not read as across by rounding.
const SIDE_TOL_FT: f64 = 1e-4;
/// Leaf faces this near along `n` are one plane (leaf_faces).
const PLANE_BUCKET_FT: f64 = 1e-4;

// ------------------------------------------------------------------ checking a motion

/// All the leaves' faces as one mesh, in order.
pub(crate) fn joined(leaves: &[Arc<Mesh>]) -> Arc<Mesh> {
    if let [one] = leaves {
        return one.clone();
    }
    let mut b = MeshBuilder::new(leaves.iter().map(|l| l.corners_len() / 3).sum(), leaves.iter().map(|l| l.faces() as usize).sum());
    for l in leaves {
        b.copy_faces(l, 0..l.faces());
    }
    b.finish(leaves.first())
}

/// A value as a refusal shows it.
fn shown(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Undef) => "undefined".to_owned(),
        Some(Value::Str(s)) => format!("'{s}'"),
        Some(Value::Num(x)) => to_js_string(*x),
        Some(v) => crate::js::json::stringify(v, None),
    }
}

/// A door's motion as a caller gives it, or why it isn't one.
pub(crate) fn read_motion(m: &Value) -> Result<DoorMotion, String> {
    let Value::Obj(o) = m else { return Err("a door's motion must be an object with a kind ('slide', 'swing' or 'split')".to_owned()) };
    let text = |k: &str| if let Some(Value::Str(s)) = o.get(k) { s.as_str() } else { "" };
    let number = |k: &str| match o.get(k) {
        Some(Value::Num(x)) if x.is_finite() => Some(*x),
        _ => None,
    };
    match text("kind") {
        "slide" => {
            let direction = match text("direction") {
                "left" => Edge::Left,
                "right" => Edge::Right,
                "up" => Edge::Top,
                "down" => Edge::Bottom,
                _ => return Err(format!("a slide's direction must be 'left', 'right', 'up' or 'down', got {}", shown(o.get("direction")))),
            };
            let far = number("distanceFt").filter(|x| *x > 0.0);
            far.map(|distance_ft| Slide { direction, distance_ft }).ok_or_else(|| format!("a slide's distanceFt must be a number over 0, got {}", shown(o.get("distanceFt"))))
        }
        "swing" => {
            let hinge = match text("hinge") {
                "left" => Edge::Left,
                "right" => Edge::Right,
                "top" => Edge::Top,
                "bottom" => Edge::Bottom,
                _ => return Err(format!("a swing's hinge must be 'left', 'right', 'top' or 'bottom', got {}", shown(o.get("hinge")))),
            };
            let Some(angle_deg) = number("angleDeg").filter(|x| (1.0..=180.0).contains(x)) else {
                return Err(format!("a swing's angleDeg must be from 1 to 180, got {}", shown(o.get("angleDeg"))));
            };
            match text("opensTo") {
                side @ ("front" | "back") => Ok(Swing { hinge, angle_deg, opens_to_front: side == "front" }),
                _ => Err(format!("a swing's opensTo must be 'front' or 'back', got {}", shown(o.get("opensTo")))),
            }
        }
        "split" => match o.get("distanceFt") {
            None | Some(Value::Undef) => Ok(Split { distance_ft: None }),
            d => number("distanceFt")
                .filter(|x| *x > 0.0)
                .map(|x| Split { distance_ft: Some(x) })
                .ok_or_else(|| format!("a split's distanceFt, when given, must be a number over 0, got {}", shown(d))),
        },
        _ => Err(format!("a door's motion kind must be 'slide', 'swing' or 'split', got {}", shown(o.get("kind")))),
    }
}

/// None, or why `m` isn't a motion for these leaves.
pub(crate) fn typed_problem(m: &DoorMotion, leaves: &[Arc<Mesh>], f: &LeafFrame) -> Result<Option<String>, SohError> {
    if !leaves.iter().any(|l| l.faces() > 0) {
        return Ok(Some("a door needs at least one leaf with faces".to_owned()));
    }
    let bad = |x: f64| !x.is_finite() || x <= 0.0;
    Ok(match *m {
        Slide { distance_ft: x, .. } if bad(x) => Some(format!("a slide's distanceFt must be a number over 0, got {}", to_js_string(x))),
        Swing { angle_deg: x, .. } if !(1.0..=180.0).contains(&x) => Some(format!("a swing's angleDeg must be from 1 to 180, got {}", to_js_string(x))),
        Split { distance_ft: Some(x) } if bad(x) => Some(format!("a split's distanceFt, when given, must be a number over 0, got {}", to_js_string(x))),
        Split { .. } => split_problem(leaves, f)?,
        _ => None,
    })
}

/// A split's two sides. Every loose piece of every leaf is on the left (wholly left of the frame's middle along `t`) or
/// on the right (wholly right of it); each side then moves as one rigid leaf, so a handle or trim piece stays on its
/// leaf. `leftSpan` and `rightSpan` run from the middle to that side's outermost edge. `across` is the first piece
/// running across the middle, when one does.
#[derive(Default)]
struct SplitSides {
    left: Vec<u32>,
    right: Vec<u32>,
    left_span: f64,
    right_span: f64,
    /// The leaf of a piece across the middle, and the middle of the box round that piece.
    across: Option<(usize, Vec3)>,
}

fn split_sides(leaves: &[Arc<Mesh>], f: &LeafFrame) -> Result<SplitSides, SohError> {
    let mid = dot(&f.center, &f.t);
    let mut out = SplitSides::default();
    let mut start = 0;
    for (leaf, l) in leaves.iter().enumerate() {
        for piece in loose_pieces(l)? {
            let pts: Vec<Vec3> = piece.iter().flat_map(|i| l.shape.pos.view().iter_of(l.corners(*i))).copied().collect();
            let faces = piece.iter().map(|i| start + i);
            let [lo, hi] = extent(&pts, &f.t);
            if hi <= mid + SIDE_TOL_FT {
                out.left.extend(faces);
                out.left_span = js_max(out.left_span, mid - lo);
            } else if lo >= mid - SIDE_TOL_FT {
                out.right.extend(faces);
                out.right_span = js_max(out.right_span, hi - mid);
            } else if out.across.is_none() {
                out.across = crate::vec3::box_of(&pts).map(|b| (leaf, std::array::from_fn(|i| (b.min[i] + b.max[i]) / 2.0)));
            }
        }
        start += l.faces();
    }
    Ok(out)
}

/// Why the leaves can't split, or None: a piece across the middle (named), or every piece on one side.
fn split_problem(leaves: &[Arc<Mesh>], f: &LeafFrame) -> Result<Option<String>, SohError> {
    let s = split_sides(leaves, f)?;
    if let Some((leaf, c)) = s.across {
        let two = |x: f64| if x.abs() < 0.005 { "0.00".to_owned() } else { to_fixed(x, 2) };
        return Ok(Some(format!(
            "a split needs every piece on one side of the door's middle; a piece of leaf {} around ({}, {}, {}) runs across it (make each half its own piece or part)",
            leaf + 1,
            two(c[0]),
            two(c[1]),
            two(c[2])
        )));
    }
    let side = if s.left.is_empty() { "right" } else { "left" };
    let one = s.left.is_empty() || s.right.is_empty();
    Ok(one.then(|| format!("a split needs leaves on both sides of the door's middle; every leaf here is on its {side}")))
}

// ------------------------------------------------------------------ the state meshes

/// Each face moved by its own `by`: positions (and a polygon's edges) move, every other byte is kept as stored, normals and
/// UVs included, so nothing drifts.
fn moved_faces(m: &Arc<Mesh>, by: &[Vec3]) -> Result<Arc<Mesh>, SohError> {
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    let mut b = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    for (f, d) in (0..m.faces()).zip(by) {
        for c in m.corners(f) {
            b.corner(add(pos.at(c), d), *nrm.at(c), m.uv.at(c), m.trailer(c));
        }
        let edges = if m.face_edges(f).is_empty() {
            vec![]
        } else {
            let mut one = MeshBuilder::new(0, 1);
            one.copy_face(m, f);
            transform_faces(&one.finish(None), &translation(d))?.face_edges(0).to_vec()
        };
        b.face(m.kind(f), m.attr(f), &edges, None);
        b.as_in(m, f);
    }
    Ok(b.finish(Some(m)))
}

/// Where the leaf's front and back faces lie along `n`: of the planes its triangles facing ±n lie in, the two with the
/// most area (the leaf's own faces, not a handle's or a trim's), the higher one the front. The frame's extent when the
/// leaf has no such triangles.
fn leaf_faces(faces: &Mesh, f: &LeafFrame) -> (f64, f64) {
    let same_facing = crate::geometry::leaf_frame::same_facing_cos();
    let mut planes: JsMap<i64, (f64, f64)> = JsMap::new();
    for [a, b, c] in faces.shape.pos.view().tris() {
        let n = cross(&sub(b, a), &sub(c, a));
        let a2 = length(&n);
        if a2.is_nan() || a2 <= 0.0 || dot(&n, &f.n).abs() / a2 < same_facing {
            continue;
        }
        let at = dot(a, &f.n);
        planes.get_or_set(js_round(at / PLANE_BUCKET_FT) as i64, || (at, 0.0)).1 += a2;
    }
    let mut top: Vec<(f64, f64)> = planes.values().copied().collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1));
    let c = dot(&f.center, &f.n);
    match top[..] {
        [] => (c + f.thick / 2.0, c - f.thick / 2.0),
        [a] => (a.0, a.0),
        [a, b, ..] => (js_max(a.0, b.0), js_min(a.0, b.0)),
    }
}

/// The hinge line's point and the turn's axis for a swing: the free edge moves toward the side it opens to.
fn hinge_of(faces: &Mesh, f: &LeafFrame, hinge: Edge, opens_to_front: bool) -> (Vec3, Vec3) {
    let (front, back) = leaf_faces(faces, f);
    // From the hinge toward the free edge, in the leaf's plane, and the hinge's place along it.
    let (to_free, half) = match hinge {
        Edge::Left => (f.t, f.width / 2.0),
        Edge::Right => (scale(&f.t, -1.0), f.width / 2.0),
        Edge::Top => (scale(&f.up, -1.0), f.height / 2.0),
        Edge::Bottom => (f.up, f.height / 2.0),
    };
    let on = if opens_to_front { front } else { back } - dot(&f.center, &f.n);
    let at = add(&add(&f.center, &scale(&to_free, -half)), &scale(&f.n, on));
    // A turn about to_free × d moves to_free toward d.
    (at, cross(&to_free, &scale(&f.n, if opens_to_front { 1.0 } else { -1.0 })))
}

// ------------------------------------------------------------------ the default motion

/// How far a ray from `from` along `dir` runs before it meets a face of `solids`, capped at `cap`.
fn clear_run(solids: &Arc<Mesh>, from: &Vec3, dir: &Vec3, cap: f64) -> f64 {
    intersect_ray_faces(solids, from, dir).map_or(cap, |hit| js_min(cap, distance(&hit, from)))
}

/// The clear run in the wall's cavity from the leaf's edge on `side` (-1 left, +1 right), along t on its mid-plane.
fn pocket_run(f: &LeafFrame, solids: &Arc<Mesh>, side: f64) -> f64 {
    let dir = scale(&f.t, side);
    let from = add(&f.center, &scale(&dir, f.width / 2.0 - RAY_INSET_FT));
    let run = js_max(0.0, clear_run(solids, &from, &dir, POCKET_REACH * f.width + RAY_INSET_FT) - RAY_INSET_FT);
    if run == 0.0 {
        return 0.0;
    }
    // A run is a cavity only when a face stands on each side of the mid-plane along it, within a leaf width: walls that lie in
    // the mid-plane (walls that touch) leave a ray running beside them, which meets nothing but is no pocket.
    let mid = add(&from, &scale(&dir, js_min(run, f.width) / 2.0));
    let bounded = [1.0, -1.0].iter().all(|k| {
        let d = intersect_ray_faces(solids, &mid, &scale(&f.n, *k)).map_or(f64::INFINITY, |hit| distance(&hit, &mid));
        d > CAVITY_MIN_FT && d <= f.width
    });
    if bounded { run } else { 0.0 }
}
