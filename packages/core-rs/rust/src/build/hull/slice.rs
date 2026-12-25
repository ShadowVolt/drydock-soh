// SPDX-License-Identifier: MIT
//! A mesh sliced by a plane: corners within SNAP_FT of the plane are moved onto it, every face the plane crosses is cut, and
//! a trim then drops one side and caps what the cut left open. Each crossing is worked out once from its edge's welded ends,
//! lower id first, so both faces on the edge get the same point. A face the plane misses and that uses no moved corner comes
//! back as it was, and only the others are judged for slivers: at the end, over the whole result, by the flat face each lies
//! in (hull/thin.rs).
//!
//! A flat face of several triangles is cut by its outline: the plane's line across it parts the outline, and each part is cut
//! into triangles again (hull/recut.rs) and is one face. A cap is one face with its holes, no point added inside. **A piece at
//! a time,** each a triangle or a convex quad, go: a face that is one such piece; one that isn't flat, or that a corner moved
//! onto the plane bends; and one a limited split ends inside of, whose new edges would be hidden in one face. What is refused
//! by outlines is tried again that way, with points added in the caps, so whatever that builds is still built.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub(crate) use crate::model::args::quoted as json_text;
use crate::build::hull::contacts::metric;
use crate::build::hull::faces::{faces_of, Face, FaceKind, Faces, NONE};
use crate::build::hull::fold::{flat_together, FACE_FLAT_FT};
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{bary_corner, faces_from_corners, inside2, lerp_corner, mesh_faces, new_group, planar_uv, plane_axes, snap_text, Corner, HullMesh, MeshTri, NEW_FACE, NO_GROUP, Poly, Tri, SNAP_FT};
use crate::build::hull::recut::{cut_again, hidden_lines, split_sides, NewOutline, OldFace};
use crate::build::hull::refusal::{Caught, Stop};
use crate::build::hull::regions::{rebuild_flat, sliver2, FlatFillOptions};
use crate::build::hull::thin::{first_fault, same_places};
use crate::build::hull::welded_view::{welded_view, WeldedView};
use crate::checks::diagnostics_shape::is_sliver;
use crate::format::errors::SohError;
use crate::geometry::rasterise::{fuzzy_eq, tri_collapsed, FUZZ};
use crate::js::jsmath;
use crate::js::jsnum::{js_max, js_min, js_sign};
use crate::js::json::Map;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::FromValue;
use crate::model::commands::{check_face_patch, patched_attr, AttrPatch};
use crate::model::names::{by_fields, check_names, check_options};
use crate::planned::Makers;
use crate::vec3::{add, area_twice, cross, distance, dot, length, lerp_weighted, newell, same_bytes, scale, sub, unit_recip, Vec2, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A plane: a point on it and its normal, which need not be unit length.
#[derive(Clone)]
pub struct Plane {
    pub point: Vec3,
    pub normal: Vec3,
}

/// How sliceFaces slices.
#[derive(Clone, Default)]
pub struct SliceOptions {
    /// 'trim' (the default) keeps the side the normal points away from and caps the cut; 'split' only adds the cut's edges.
    pub mode: Option<SliceOptionsMode>,
    /// Split only: the cut is kept to a rectangle on the plane centered on its point, `halfU` either way along `u` (taken square to the normal) and `halfV` either way along normal x u.
    pub within: Option<SliceOptionsWithin>,
    /// Attributes set on the cap over those it takes (of the first face it replaces, else of the first face cut).
    pub cap_attributes: Option<AttrPatch>,
}

named! {
    /// How sliceFaces slices.
    pub enum SliceOptionsMode {
        Trim = "trim",
        Split = "split",
    }
}

#[derive(Clone)]
pub struct SliceOptionsWithin {
    pub u: Vec3,
    pub half_u: f64,
    pub half_v: f64,
}

/// A point on a mesh's surface: a triangle of the mesh (its index in `tris`) and the point's weights of its corners.
#[derive(Clone)]
pub struct SurfacePoint {
    pub tri: u32,
    pub w: Vec3,
}

/// What sliceFaces made: the faces (caps last), corners snapped onto the plane, faces cut (each once, however many stored faces it is of), and stored faces the caps are of.
#[derive(Clone)]
pub struct Sliced {
    pub faces: Arc<Mesh>,
    pub snapped: f64,
    pub cut_faces: f64,
    pub cap_faces: f64,
}

/// A flat piece of the mesh: one stored triangle, or a convex quad's two halves.
#[derive(Clone)]
pub struct Unit {
    pub ring: Vec<u32>,
    pub corners: Vec<Corner>,
    pub tris: Vec<u32>,
    pub attr: Vec<u8>,
    pub face: u32,
    /// A triangle with two corners welded together: never cut.
    pub fixed: bool,
}

#[derive(Clone)]
pub struct UnitsOfResult {
    pub units: Vec<Unit>,
    pub tri_unit: Vec<u32>,
}

/// Whether a triangle is a sliver as faceFaults counts one: is_sliver on twice its area over its longest edge.
pub(crate) fn thin3(t: &Tri) -> bool {
    let longest = longest_edge(t);
    is_sliver(length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / longest, longest)
}

fn longest_edge(t: &Tri) -> f64 {
    js_max(js_max(distance(&t[1], &t[0]), distance(&t[2], &t[1])), distance(&t[0], &t[2]))
}

/// A triangle's lowest height over its longest edge's line: 0 for none, the larger the fatter.
fn fatness(t: &Tri) -> f64 {
    let longest = longest_edge(t);
    if longest > 0.0 { length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / longest } else { 0.0 }
}

/// The distance from p to segment a-b in the plane.
pub(crate) fn seg_dist2(p: &Vec2, a: &Vec2, b: &Vec2) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { js_max(0.0, js_min(1.0, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2)) } else { 0.0 };
    jsmath::hypot2(p[0] - a[0] - t * dx, p[1] - a[1] - t * dy)
}

/// For each face of `out` (mesh_faces of `m` over `original`), whether it is a face of `original` given back as it was. This walks the triangles as mesh_faces does; the TypeScript core asks whether it is the same object.
pub(crate) fn given_back(m: &HullMesh, original: &Mesh, out: &Mesh) -> Vec<bool> {
    let faces = original.faces();
    let mut of_face: Vec<Vec<u32>> = vec![vec![]; faces as usize];
    for (i, t) in m.tris.iter().enumerate() {
        if t.face < faces {
            of_face[t.face as usize].push(i as u32);
        }
    }
    let (pos, nrm) = (original.shape.pos.view(), original.nrm.view());
    let unchanged = |f: u32| {
        let (ids, tris) = (&of_face[f as usize], original.tris(f));
        // A polygon whose triangles are of several faces now is made anew.
        ids.len() == tris.len()
            && ids.iter().all(|i| m.tris[*i as usize].group == m.tris[ids[0] as usize].group)
            && ids.iter().zip(tris).all(|(i, s)| {
                let t = &m.tris[*i as usize];
                same_bytes(&t.attr, original.attr(f))
                    && (0..3).all(|k| {
                        let (c, at) = (&t.c[k], s * 3 + k as u32);
                        fuzzy_eq(&m.pos[t.v[k] as usize], pos.at(at)) && c.uv == original.uv.at(at) && c.normal == *nrm.at(at) && same_bytes(&c.extra, original.trailer(at))
                    })
            })
    };
    let mut done = vec![false; m.tris.len()];
    let mut back = Vec::with_capacity(out.faces() as usize);
    for (i, t) in m.tris.iter().enumerate() {
        if done[i] {
            continue;
        }
        let same = t.face < faces && unchanged(t.face);
        if same {
            for k in &of_face[t.face as usize] {
                done[*k as usize] = true;
            }
        } else if out.kind(back.len() as u32) == 2 {
            if let Some(q) = t.quad_of {
                done[q as usize] = true;
            }
        }
        back.push(same);
    }
    back
}

// ------------------------------------------------------------------ arguments

fn read_vec(v: Option<&Value>, place: &str, what: &str) -> Result<Vec3, SohError> {
    if let Some(Value::List(l)) = v {
        if let [Value::Num(x), Value::Num(y), Value::Num(z)] = l.as_slice() {
            if x.is_finite() && y.is_finite() && z.is_finite() {
                return Ok([x + 0.0, y + 0.0, z + 0.0]);
            }
        }
    }
    Err(SohError::new(format!("{what}: {place} must be [x, y, z], three numbers, got {}", json_text(v))))
}

/// A value that is there: neither undefined nor null.
fn present(v: Option<&Value>) -> Option<&Value> {
    v.filter(|v| !matches!(v, Value::Null | Value::Undef))
}

/// A plane as a caller gives it, checked; `what` begins the refusal.
fn read_plane(v: &Value, what: &str) -> Result<Plane, SohError> {
    let v = &*by_fields(v);
    let Value::Obj(o) = v else { return Err(SohError::new(format!("{what}: the plane must be {{ point, normal }}"))) };
    check_names(o, &["point", "normal"], "the plane", what, &[], None)?;
    let p = Plane { point: read_vec(o.get("point"), "the plane's point", what)?, normal: read_vec(o.get("normal"), "the plane's normal", what)? };
    p.checked(what)?;
    Ok(p)
}

impl Plane {
    /// The plane with a unit normal, -0 made 0.
    fn checked(&self, what: &str) -> Result<Plane, SohError> {
        let n = self.normal.map(|x| x + 0.0);
        let l = length(&n);
        if !(l > 1e-12) {
            return Err(SohError::new(format!("{what}: the plane's normal is (0, 0, 0); give it a direction, the side a trim removes")));
        }
        Ok(Plane { point: self.point.map(|x| x + 0.0), normal: scale(&n, 1.0 / l) })
    }

    /// How far p is off the plane, on the side its normal points to more than 0.
    fn off(&self, p: &Vec3) -> f64 {
        dot(&sub(p, &self.point), &self.normal)
    }
}

/// Slice options as a caller gives them. With `plane` (checked), the rectangle's u is held against its normal where the TypeScript core does.
fn read_options(opts: &Value, plane: Option<&Plane>, what: &str) -> Result<SliceOptions, SohError> {
    let no = |text: String| SohError::new(format!("{what}: {text}"));
    check_options(Some(opts), &["mode", "within", "capAttributes"], "the options", what, &[], None)?;
    let (opts, empty) = (&*by_fields(opts), Map::new());
    let o = if let Value::Obj(o) = opts { o } else { &empty };
    let mode = match present(o.get("mode")) {
        None => None,
        Some(Value::Str(m)) if SliceOptionsMode::from_name(m).is_some() => SliceOptionsMode::from_name(m),
        m => return Err(no(format!("the mode must be 'trim' or 'split', got {}", json_text(m)))),
    };
    let mut within = None;
    if let Some(w) = present(o.get("within")) {
        if mode != Some(SliceOptionsMode::Split) {
            return Err(no("within bounds a split only; give mode 'split', or leave within out to trim".into()));
        }
        let w = &*by_fields(w);
        let Value::Obj(w) = w else { return Err(no("within must be { u, halfU, halfV }".into())) };
        check_names(w, &["u", "halfU", "halfV"], "within", what, &[], None)?;
        let u = read_vec(w.get("u"), "within's u", what)?;
        if let Some(p) = plane {
            u_in_plane(&u, &p.normal, what)?;
        }
        let half = |name: &str| match w.get(name) {
            Some(Value::Num(x)) if x.is_finite() && *x > 0.0 => Ok(*x),
            x => Err(no(format!("within's {name} must be a number above 0, got {}", json_text(x)))),
        };
        within = Some(SliceOptionsWithin { u, half_u: half("halfU")?, half_v: half("halfV")? });
    }
    let cap_attributes = match present(o.get("capAttributes")).map(by_fields).as_deref() {
        None => None,
        Some(Value::Obj(c)) => Some(check_face_patch(c, &format!("{what}: capAttributes"))?),
        Some(_) => return Err(no("capAttributes must be an object, as { texIndex: 2 }".into())),
    };
    Ok(SliceOptions { mode, within, cap_attributes })
}

/// A rectangle's direction taken square to the plane's unit normal, as a unit vector.
fn u_in_plane(u: &Vec3, n: &Vec3, what: &str) -> Result<Vec3, SohError> {
    let inside = sub(u, &scale(n, dot(u, n)));
    if !(length(&inside) > 1e-9 * js_max(1.0, length(u))) {
        return Err(SohError::new(format!("{what}: within's u runs along the plane's normal; give a direction in the plane")));
    }
    Ok(unit_recip(&inside))
}

/// Refuses a plane or slice options sliceFaces would refuse, before any faces are read; `what` begins the refusal.
pub fn check_slice_args(plane: &Value, opts: &Value, what: &str) -> Result<(), SohError> {
    let p = read_plane(plane, what)?.checked(what)?;
    read_options(opts, Some(&p), what).map(drop)
}

/// `place` begins the refusal: "can't slice part 5".
impl FromValue for Plane {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        read_plane(v, place)
    }
}

/// `place` begins the refusal, as for a plane. check_slice_args also holds the rectangle against the plane.
impl FromValue for SliceOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        read_options(v, None, place)
    }
}

// ------------------------------------------------------------------ the mesh in flat pieces

/// The mesh as flat pieces: each stored triangle, a convex quad's two halves as one, corners counterclockwise from outside; and each triangle's piece.
pub fn units_of(m: &HullMesh) -> UnitsOfResult {
    let mut units: Vec<Unit> = Vec::with_capacity(m.tris.len());
    let mut tri_unit = vec![u32::MAX; m.tris.len()];
    for (i, t) in m.tris.iter().enumerate() {
        if tri_unit[i] != u32::MAX {
            continue;
        }
        let n = units.len() as u32;
        tri_unit[i] = n;
        let half = t.quad_of.filter(|j| *j as usize > i).and_then(|j| m.tris.get(j as usize).map(|o| (j, o))).filter(|(_, o)| o.quad_of == Some(i as u32) && same_bytes(&t.attr, &o.attr));
        if let Some((j, (ring, corners))) = half.and_then(|(j, o)| quad_ring(m, t, o).map(|r| (j, r))) {
            tri_unit[j as usize] = n;
            units.push(Unit { ring: ring.to_vec(), corners: corners.to_vec(), tris: vec![i as u32, j], attr: t.attr.clone(), face: t.face, fixed: false });
            continue;
        }
        let v = [t.v[0], t.v[2], t.v[1]];
        let fixed = v[0] == v[1] || v[1] == v[2] || v[2] == v[0];
        units.push(Unit { ring: v.to_vec(), corners: vec![t.c[0].clone(), t.c[2].clone(), t.c[1].clone()], tris: vec![i as u32], attr: t.attr.clone(), face: t.face, fixed });
    }
    UnitsOfResult { units, tri_unit }
}

/// A quad's two halves as one ring counterclockwise from outside; None when they don't make a strictly convex quad.
fn quad_ring(m: &HullMesh, a: &MeshTri, b: &MeshTri) -> Option<([u32; 4], [Corner; 4])> {
    // The one corner a half has off the shared edge.
    let lone = |t: &MeshTri, o: &MeshTri| {
        let mut ks = (0..3).filter(|k| !o.v.contains(&t.v[*k]));
        ks.next().filter(|_| ks.next().is_none())
    };
    let turn = |k: usize| [(k + 2) % 3, k, (k + 1) % 3];
    let (ta, tb) = (turn(lone(a, b)?), turn(lone(b, a)?));
    // Stored clockwise: A = (x, p, y), B = (y, q, x); counterclockwise from outside, x, q, y, p.
    if a.v[ta[0]] != b.v[tb[2]] || a.v[ta[2]] != b.v[tb[0]] || a.v[ta[0]] == a.v[ta[2]] {
        return None;
    }
    let ring = [a.v[ta[0]], b.v[tb[1]], a.v[ta[2]], a.v[ta[1]]];
    if (0..4).any(|k| ring[k + 1..].contains(&ring[k])) {
        return None;
    }
    let ps = ring.map(|k| m.pos[k as usize]);
    let nn = newell(&ps);
    let convex = (0..4).all(|k| dot(&cross(&sub(&ps[(k + 1) % 4], &ps[k]), &sub(&ps[(k + 2) % 4], &ps[(k + 1) % 4])), &nn) > 0.0);
    convex.then(|| (ring, [a.c[ta[0]].clone(), b.c[tb[1]].clone(), a.c[ta[2]].clone(), a.c[ta[1]].clone()]))
}

// ------------------------------------------------------------------ the cut line

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum NodeKey {
    /// A corner on the plane.
    Vertex(u32),
    /// Where an edge crosses it, the lower corner first.
    Edge(u32, u32),
}

/// A point of a cut; `t` is how far along its edge, from the lower corner.
#[derive(Clone, Copy)]
struct Node {
    key: NodeKey,
    pos: Vec3,
    t: f64,
}

/// One end of the part of a piece's cut line that is kept: a node, or a point inside the piece.
#[derive(Clone, Copy)]
enum End {
    Node(Node),
    Point(Vec3),
}

impl End {
    fn pos(&self) -> &Vec3 {
        match self {
            End::Node(n) => &n.pos,
            End::Point(p) => p,
        }
    }
}

type SubLine = [End; 2];

/// Where the edge between points a and b, on two sides of the plane, crosses it: worked out from its ends lower id first, so
/// every face on the edge gets the same point.
fn crossing(a: u32, b: u32, pos: &[Vec3], dist: &[f64]) -> Node {
    let (lo, hi) = (a.min(b), a.max(b));
    let (dl, dh) = (dist[lo as usize], dist[hi as usize]);
    let t = dl / (dl - dh);
    Node { key: NodeKey::Edge(lo, hi), pos: lerp_weighted(&pos[lo as usize], &pos[hi as usize], t), t }
}

/// The two nodes a piece with corners on both sides is cut between, in ring order; None for a piece not cut.
fn seg_of(u: &Unit, sign: &[i8], pos: &[Vec3], dist: &[f64], what: &str) -> Result<Option<[Node; 2]>, SohError> {
    let s = |k: u32| sign[k as usize];
    if u.fixed || !(u.ring.iter().any(|k| s(*k) > 0) && u.ring.iter().any(|k| s(*k) < 0)) {
        return Ok(None);
    }
    let mut got: Vec<Node> = vec![];
    for (k, &a) in u.ring.iter().enumerate() {
        let b = u.ring[(k + 1) % u.ring.len()];
        if s(a) == 0 {
            got.push(Node { key: NodeKey::Vertex(a), pos: pos[a as usize], t: 0.0 });
        }
        if s(a) * s(b) < 0 {
            got.push(crossing(a, b, pos, dist));
        }
    }
    let [a, b] = got[..] else {
        return Err(SohError::new(format!("{what}: a face at {} crosses the plane more than once; split it into triangles first", point_text(&got[0].pos))));
    };
    Ok(Some([a, b]))
}

/// A rectangle on the plane: its two unit directions and half its length along each.
struct Limit {
    u: Vec3,
    v: Vec3,
    hu: f64,
    hv: f64,
}

/// The part of a cut line inside the rectangle; a node alone when what is left of it is under SNAP_FT.
fn clip_within(ends: &[Node; 2], l: &Limit, o: &Vec3) -> Option<SubLine> {
    let uv = |p: &Vec3| (dot(&sub(p, o), &l.u), dot(&sub(p, o), &l.v));
    let [na, nb] = ends;
    let ((ua, va), (ub, vb)) = (uv(&na.pos), uv(&nb.pos));
    let in_a = ua.abs() <= l.hu && va.abs() <= l.hv;
    let in_b = ub.abs() <= l.hu && vb.abs() <= l.hv;
    let (mut t0, mut t1) = (0.0, 1.0);
    for (p0, d, h) in [(ua, ub - ua, l.hu), (va, vb - va, l.hv)] {
        if d == 0.0 {
            if p0 < -h || p0 > h {
                return None;
            }
            continue;
        }
        let (x, y) = ((-h - p0) / d, (h - p0) / d);
        t0 = js_max(t0, js_min(x, y));
        t1 = js_min(t1, js_max(x, y));
    }
    if !in_a && !in_b && !(t0 < t1) {
        return None;
    }
    let a = if in_a { End::Node(*na) } else { End::Point(lerp_weighted(&na.pos, &nb.pos, t0)) };
    let b = if in_b { End::Node(*nb) } else { End::Point(lerp_weighted(&na.pos, &nb.pos, t1)) };
    if distance(b.pos(), a.pos()) >= SNAP_FT {
        return Some([a, b]);
    }
    [a, b].into_iter().find(|e| matches!(e, End::Node(_))).map(|e| [e, e])
}

// ------------------------------------------------------------------ faces by their outlines

/// What is cut in one go.
#[derive(Clone, Copy)]
enum Piece<'a> {
    Unit(&'a Unit),
    /// A flat face of several, by its place in `Faces::all`.
    Face(u32, &'a Face),
}

impl Piece<'_> {
    /// Its corners as welded points: a face's are those on its outline.
    fn points(&self) -> impl Iterator<Item = u32> + '_ {
        let (ring, loops) = match self {
            Piece::Unit(u) => (&u.ring[..], &[][..]),
            Piece::Face(_, f) => (&[][..], &f.loops[..]),
        };
        ring.iter().chain(loops.iter().flatten()).copied()
    }

    /// The parts of the plane's line inside it, each between two nodes. None for a face whose outline doesn't tell.
    fn lines(&self, sign: &[i8], pos: &[Vec3], dist: &[f64], plane: &Plane, what: &str) -> Result<Option<Vec<[Node; 2]>>, SohError> {
        match self {
            Piece::Unit(u) => Ok(Some(seg_of(u, sign, pos, dist, what)?.into_iter().collect())),
            Piece::Face(_, f) => Ok(chords_of(f, sign, pos, dist, plane)),
        }
    }
}

/// The two directions a face is cut by: along the plane's line across it, and square to that on the side the plane's normal
/// points to. Seen so, the face's stored loops run counterclockwise. None for a face along the plane.
struct Across {
    from: Vec3,
    along: Vec3,
    up: Vec3,
}

impl Across {
    fn of(f: &Face, plane: &Plane, pos: &[Vec3]) -> Option<Across> {
        let along = cross(&plane.normal, &f.plane.n);
        if !(length(&along) > 0.0) {
            return None;
        }
        let along = unit_recip(&along);
        Some(Across { from: pos[*f.loops.first()?.first()? as usize], along, up: cross(&f.plane.n, &along) })
    }

    fn along(&self, p: &Vec3) -> f64 {
        dot(&sub(p, &self.from), &self.along)
    }

    fn flat(&self, p: &Vec3) -> Vec2 {
        [self.along(p), dot(&sub(p, &self.from), &self.up)]
    }
}

/// The outline's loops but for its slits, which have two points and the face on both sides.
fn rings(f: &Face) -> impl Iterator<Item = &Vec<u32>> {
    f.loops.iter().filter(|l| l.len() > 2)
}

/// A loop's sides, each by its two points in the loop's direction.
fn sides_of(l: &[u32]) -> impl Iterator<Item = (u32, u32)> + '_ {
    (0..l.len()).map(|k| (l[k], l[(k + 1) % l.len()]))
}

/// The parts of the plane's line inside a face, in order, each between two nodes on its outline. The line is followed from one
/// end to the other, counting for either side of it how often the outline goes round what lies just beside it: inside is where
/// that is once on both. None where the counts don't come out, as for an outline that crosses itself there.
fn chords_of(f: &Face, sign: &[i8], pos: &[Vec3], dist: &[f64], plane: &Plane) -> Option<Vec<[Node; 2]>> {
    let s = |k: u32| sign[k as usize];
    if !(f.loops.iter().flatten().any(|k| s(*k) > 0) && f.loops.iter().flatten().any(|k| s(*k) < 0)) {
        return Some(vec![]);
    }
    let way = Across::of(f, plane, pos)?;
    // At each node, by how much the counts above and below change.
    let mut at: BTreeMap<NodeKey, (Node, i32, i32)> = BTreeMap::new();
    let mut add_at = |n: Node, up: i32, down: i32| {
        let e = at.entry(n.key).or_insert((n, 0, 0));
        (e.1, e.2) = (e.1 + up, e.2 + down);
    };
    let vertex = |k: u32| Node { key: NodeKey::Vertex(k), pos: pos[k as usize], t: 0.0 };
    // The outline's sides that lie on the plane.
    let mut on: HashSet<(NodeKey, NodeKey)> = HashSet::new();
    for (a, b) in rings(f).flat_map(|l| sides_of(l)) {
        // A side that goes down has the face on the side the line goes on to.
        match (s(a), s(b)) {
            (0, 0) => {
                add_at(vertex(a), 0, 0);
                add_at(vertex(b), 0, 0);
                on.extend([(NodeKey::Vertex(a), NodeKey::Vertex(b)), (NodeKey::Vertex(b), NodeKey::Vertex(a))]);
            }
            (0, y) => add_at(vertex(a), -i32::from(y > 0), i32::from(y < 0)),
            (x, 0) => add_at(vertex(b), i32::from(x > 0), -i32::from(x < 0)),
            (x, y) if x != y => add_at(crossing(a, b, pos, dist), i32::from(x), i32::from(x)),
            _ => {}
        }
    }
    let mut nodes: Vec<(f64, Node, i32, i32)> = at.into_values().map(|(n, up, down)| (way.along(&n.pos), n, up, down)).collect();
    nodes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut up, mut down) = (0, 0);
    let mut out = vec![];
    for (k, (_, n, u, d)) in nodes.iter().enumerate() {
        (up, down) = (up + u, down + d);
        let next = nodes.get(k + 1).map(|x| x.1);
        match (up, down, next) {
            (0, 0, _) => {}
            (1, 1, Some(o)) => out.push([*n, o]),
            (0 | 1, 0 | 1, Some(o)) if on.contains(&(n.key, o.key)) => {}
            _ => return None,
        }
    }
    Some(out)
}

/// A direction from point a to point b in a face, as a number that grows counterclockwise from 0 to 4: 0 along the plane's
/// line, 1 to 2 above it, 2 back, 3 to 4 below. Which side of the line it goes to is told by the points' signs, not by their
/// places, so rounding turns no two round.
fn turn_of(a: &Vec2, b: &Vec2, sa: i8, sb: i8) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let up = match (sa, sb) {
        (0, 0) => 0,
        (x, y) if x != y => y - x,
        _ => sign_of(dy),
    };
    let cos = dx / (dx.abs() + dy.abs());
    match up {
        0 => if dx > 0.0 { 0.0 } else { 2.0 },
        x if x > 0 => 1.5 - 0.499 * cos,
        _ => 3.5 + 0.499 * cos,
    }
}

/// What a face falls into when it is cut along `chords`: for each part its outer loop, then its holes. `sides` are its
/// outline's, in stored winding, every node in them. None where a chord doesn't part it, having one part on both sides.
fn parts_of(sides: &[(u32, u32)], chords: &[(u32, u32)], flat: &dyn Fn(u32) -> Vec2, sign: &[i8]) -> Option<Vec<Vec<Vec<u32>>>> {
    let sides: Vec<(u32, u32)> = sides.iter().copied().chain(chords.iter().flat_map(|(a, b)| [(*a, *b), (*b, *a)])).collect();
    let turn = |a: u32, b: u32| turn_of(&flat(a), &flat(b), sign[a as usize], sign[b as usize]);
    let mut leaving: HashMap<u32, Vec<usize>> = HashMap::new();
    sides.iter().enumerate().for_each(|(i, s)| leaving.entry(s.0).or_default().push(i));
    let mut walked = vec![false; sides.len()];
    let mut parts: Vec<(f64, Vec<Vec<u32>>)> = vec![];
    let mut alone: Vec<Vec<u32>> = vec![];
    for i in 0..sides.len() {
        if walked[i] {
            continue;
        }
        // Round one part, always by the first side clockwise from the one it came along, which has the part between them.
        let (mut path, mut loops): (Vec<u32>, Vec<Vec<u32>>) = (vec![], vec![]);
        let mut at = i;
        while !walked[at] {
            walked[at] = true;
            let (a, b) = sides[at];
            // Back at a point of the walk: what lies between is a loop of its own.
            if let Some(k) = path.iter().position(|p| *p == a) {
                loops.push(path.split_off(k));
            }
            path.push(a);
            let back = turn(b, a);
            let cw = |j: &usize| {
                let d = back - turn(b, sides[*j].1);
                if d <= 0.0 { d + 4.0 } else { d }
            };
            at = *leaving.get(&b)?.iter().filter(|j| !walked[**j] || **j == i).min_by(|x, y| cw(x).total_cmp(&cw(y)))?;
        }
        if at != i {
            return None;
        }
        loops.push(path);
        if loops.iter().any(|l| l.len() < 3) {
            return None;
        }
        let area = |l: &Vec<u32>| area_twice(&l.iter().map(|g| flat(*g)).collect::<Vec<_>>());
        let (outer, holes): (Vec<_>, Vec<_>) = loops.into_iter().partition(|l| area(l) > 0.0);
        match <[Vec<u32>; 1]>::try_from(outer) {
            Ok([o]) => parts.push((area(&o), std::iter::once(o).chain(holes).collect())),
            Err(l) if l.is_empty() => alone.extend(holes),
            Err(_) => return None,
        }
    }
    // A hole no chord meets is in the smallest part round it.
    for h in alone {
        let p = flat(h[0]);
        let round = |l: &Vec<u32>| inside2(&p, &l.iter().map(|g| flat(*g)).collect::<Vec<_>>());
        parts.iter_mut().filter(|x| round(&x.1[0])).min_by(|a, b| a.0.total_cmp(&b.0))?.1.push(h);
    }
    Some(parts.into_iter().map(|x| x.1).collect())
}

// ------------------------------------------------------------------ cutting

/// A cut mesh, with each triangle's side (-1 kept by a trim, 1 removed, 0 lying in the plane).
struct Cut {
    mesh: HullMesh,
    snapped: usize,
    side: Vec<i8>,
    /// The faces cut, by number.
    cut_faces: BTreeSet<u32>,
    /// The first face lying in the plane.
    lying: Option<u32>,
    /// The first face with a corner on the side a trim removes.
    beyond: Option<u32>,
    /// Whether the plane crosses any piece, before any limit.
    crossed: bool,
    /// Which side of the plane each point is on.
    sign: Vec<i8>,
    /// The distance of the nearest corner from the plane, and where it is.
    nearest: Option<(f64, Vec3)>,
    thin: Vec<ThinPiece>,
}

/// A thin triangle that cutting a flat piece left, and the refusal if it turns out to be at fault.
struct ThinPiece {
    at: Tri,
    said: SohError,
}

/// A corner of a piece: its mesh point, and its position, UV, normal and trailer.
#[derive(Clone)]
struct Entry {
    id: u32,
    c: Corner,
}

fn sign_of(d: f64) -> i8 {
    js_sign(d) as i8
}

/// The cut mesh as it is built.
struct Cutting<'a> {
    plane: &'a Plane,
    what: &'a str,
    mesh: HullMesh,
    sign: Vec<i8>,
    /// The mesh points of the edge nodes so far.
    ids: HashMap<(u32, u32), u32>,
    /// Points put on the sides of faces cut again, for the faces beside them.
    border: Vec<([u32; 2], u32)>,
    thin: Vec<ThinPiece>,
}

impl Cutting<'_> {
    fn new_point(&mut self, p: Vec3) -> u32 {
        self.mesh.pos.push(p);
        self.sign.push(0);
        self.mesh.pos.len() as u32 - 1
    }

    fn id_of(&mut self, x: &Node) -> u32 {
        match x.key {
            NodeKey::Vertex(v) => v,
            NodeKey::Edge(lo, hi) => {
                if let Some(id) = self.ids.get(&(lo, hi)) {
                    return *id;
                }
                let id = self.new_point(x.pos);
                self.ids.insert((lo, hi), id);
                id
            }
        }
    }

    fn side_of(&self, vs: impl Iterator<Item = u32> + Clone) -> i8 {
        side_among(&self.sign, vs)
    }

    /// Adds a triangle from corners counterclockwise from outside, stored clockwise.
    fn put(&mut self, u: &Unit, e: [&Entry; 3], quad_of: Option<u32>, group: u32) {
        let e = [e[0], e[2], e[1]];
        self.mesh.tris.push(MeshTri { v: e.map(|e| e.id), c: e.map(|e| e.c.clone()), attr: u.attr.clone(), face: NEW_FACE, group, quad_of });
    }

    /// A loop with the nodes on its sides in place.
    fn with_nodes(&mut self, l: &[u32], inserted: &HashMap<(u32, u32), Node>) -> Vec<u32> {
        let mut out = Vec::with_capacity(l.len() + 2);
        for (a, b) in sides_of(l) {
            out.push(a);
            if let Some(n) = inserted.get(&(a.min(b), a.max(b))) {
                out.push(self.id_of(n));
            }
        }
        out
    }

    /// A flat face cut along `chords`, or with nodes on its sides only, each part cut again as one face; of a trim's (`trim`)
    /// only those it keeps. `lines` are the edges inside it to keep. False where that can't be done.
    fn by_outline(&mut self, m: &HullMesh, f: &Face, chords: &[[Node; 2]], lines: &[[u32; 2]], inserted: &HashMap<(u32, u32), Node>, trim: bool) -> bool {
        let loops: Vec<Vec<u32>> = rings(f).map(|l| self.with_nodes(l, inserted)).collect();
        let mut split = Vec::with_capacity(lines.len());
        for [a, b] in lines {
            match inserted.get(&(*a.min(b), *a.max(b))) {
                Some(n) => {
                    let id = self.id_of(n);
                    split.extend([[*a, id], [id, *b]]);
                }
                None => split.push([*a, *b]),
            }
        }
        let parts = if chords.is_empty() {
            vec![loops]
        } else {
            let chords: Vec<(u32, u32)> = chords.iter().map(|[a, b]| (self.id_of(a), self.id_of(b))).collect();
            let sides: Vec<(u32, u32)> = loops.iter().flat_map(|l| sides_of(l)).collect();
            let Some(way) = Across::of(f, self.plane, &self.mesh.pos) else { return false };
            let Some(parts) = parts_of(&sides, &chords, &|g| way.flat(&self.mesh.pos[g as usize]), &self.sign) else { return false };
            parts
        };
        for loops in parts {
            if trim && self.side_of(loops.iter().flatten().copied()) >= 0 {
                continue;
            }
            let given = self.mesh.pos.len();
            let Ok(cut) = cut_again(&OldFace { m, tris: &f.tris }, &NewOutline { loops: &loops, lines: &split, pos: &self.mesh.pos }, self.what) else { return false };
            self.border.extend(cut.put_in(&mut self.mesh, given));
            for p in &self.mesh.pos[given..] {
                let d = self.plane.off(p);
                self.sign.push(if d.abs() <= FUZZ { 0 } else { sign_of(d) });
            }
        }
        true
    }

    /// A piece cut part of the way across, or with nodes on its edges only: cut in its plane by the triangulation. With nodes only it is still one face.
    fn in_plane(&mut self, u: &Unit, ring: Vec<Entry>, s: Option<&SubLine>, cs: &[Corner]) -> Result<(), SohError> {
        let what = self.what;
        let ring_p: Vec<Vec3> = cs.iter().map(|c| c.pos).collect();
        let nu = unit_recip(&newell(&ring_p));
        let uncut = match s {
            Some([End::Node(a), End::Node(b)]) => a.key == b.key,
            s => s.is_none(),
        };
        let group = if uncut && flat_together(std::slice::from_ref(&ring_p)) { new_group() } else { NO_GROUP };
        let [e1, e2] = plane_axes(&nu);
        let to2 = |p: &Vec3| -> Vec2 { [dot(p, &e1), dot(p, &e2)] };
        let outline: Vec<Vec2> = ring.iter().map(|e| to2(&e.c.pos)).collect();
        let around = |q: &Vec2| (0..outline.len()).map(|i| seg_dist2(q, &outline[i], &outline[(i + 1) % outline.len()])).collect::<Vec<f64>>();
        let mut segs: Vec<[u32; 2]> = (0..ring.len()).map(|i| [i as u32, ((i + 1) % ring.len()) as u32]).collect();
        let mut pts = ring;
        if let Some(s) = s {
            let mut ends = [0; 2];
            for (e, end) in s.iter().zip(&mut ends) {
                *end = match e {
                    End::Node(n) => {
                        let id = self.id_of(n);
                        // The node is a corner of the ring, which holds every node on the piece's edges.
                        pts.iter().position(|x| x.id == id).unwrap_or(0) as u32
                    }
                    End::Point(p) => {
                        if let Some(d) = around(&to2(p)).into_iter().find(|d| *d < SNAP_FT) {
                            return Err(SohError::new(format!(
                                "{what}: the cut would end {} from an edge of a face, at {}; make the cut's limit a little longer or shorter so it ends {} or more from the edge",
                                metric(d),
                                point_text(p),
                                snap_text()
                            )));
                        }
                        pts.push(Entry { id: self.new_point(*p), c: Corner { pos: *p, ..corner_at(cs, &ring_p, p) } });
                        pts.len() as u32 - 1
                    }
                };
            }
            if ends[0] != ends[1] {
                segs.push(ends);
            }
        }
        let flat: Vec<Vec2> = pts.iter().map(|e| to2(&e.c.pos)).collect();
        let cut_line = s.map(|s| [to2(s[0].pos()), to2(s[1].pos())]);
        // The shared flat rebuild, with the slice's own bound on where a point may go: SNAP_FT from the piece's ring,
        // the cut line and the points added.
        let mut o = FlatFillOptions {
            keeps: Box::new(|q| inside2(q, &outline)),
            clear: SNAP_FT,
            most: 8.0,
            grade: false,
            add: None,
            mine: None,
            thin: None,
            free: Some(Box::new(|q, added| {
                inside2(q, &outline)
                    && around(q).iter().all(|d| *d >= SNAP_FT)
                    && cut_line.is_none_or(|[a, b]| seg_dist2(q, &a, &b) >= SNAP_FT)
                    && added.iter().all(|x| jsmath::hypot2(x[0] - q[0], x[1] - q[1]) >= SNAP_FT)
            })),
            with_fixed: None,
            work: None,
        };
        let r = rebuild_flat(&flat, &segs, what, &mut o)?;
        drop(o);
        // Points added, back on the piece's plane.
        for q in &r.points[pts.len()..] {
            let p = add(&add(&scale(&e1, q[0]), &scale(&e2, q[1])), &scale(&nu, dot(&ring_p[0], &nu)));
            pts.push(Entry { id: self.new_point(p), c: Corner { pos: p, ..corner_at(cs, &ring_p, &p) } });
        }
        for t in &r.tris {
            let [a, b, c] = t.map(|k| r.points[k as usize]);
            if !inside2(&[(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0], &outline) {
                continue;
            }
            let e = t.map(|k| &pts[k as usize]);
            if sliver2(&a, &b, &c) {
                let said = SohError::new(format!("{what}: cutting the face at {} would leave a sliver; move the plane or the cut's limit {} or more from that face's corners", point_text(&e[0].c.pos), snap_text()));
                self.thin.push(ThinPiece { at: e.map(|e| e.c.pos), said });
            }
            self.put(u, e, None, group);
        }
        Ok(())
    }
}

/// Which side of the plane something with these points is on.
fn side_among(sign: &[i8], vs: impl Iterator<Item = u32> + Clone) -> i8 {
    if vs.clone().any(|k| sign[k as usize] > 0) {
        1
    } else if vs.into_iter().any(|k| sign[k as usize] < 0) {
        -1
    } else {
        0
    }
}

/// How a cut is made.
#[derive(Clone, Copy)]
struct Cuts<'a> {
    plane: &'a Plane,
    limit: Option<&'a Limit>,
    /// Whether what lies on the side the normal points to is dropped after.
    trim: bool,
    /// Whether flat faces of several pieces are cut by their outlines.
    outlines: bool,
    what: &'a str,
}

/// Cuts a mesh along the plane, as limited: the split step that both modes start from.
fn cut_mesh(view: &WeldedView, how: &Cuts<'_>) -> Result<Cut, SohError> {
    let (faces, units) = (faces_of(view), units_of(&view.m));
    let by_outline = |f: &Face| {
        let unit = |i: &u32| units.tri_unit[*i as usize];
        how.outlines && f.kind == FaceKind::Flat && rings(f).next().is_some() && f.tris.iter().any(|i| unit(i) != unit(&f.tris[0]))
    };
    let mut whole: Vec<bool> = faces.all.iter().map(by_outline).collect();
    loop {
        // A face that can't be cut by its outline goes a piece at a time, and as that may move other corners, all is done again.
        match cut_pieces(view, faces, &units, &whole, how)? {
            Ok(cut) => return Ok(cut),
            Err(not) => not.into_iter().for_each(|f| whole[f as usize] = false),
        }
    }
}

/// cut_mesh with the faces cut by outline given (`whole`); those of them that can't be, where there are such.
fn cut_pieces(view: &WeldedView, faces: &Faces, units: &UnitsOfResult, whole: &[bool], how: &Cuts<'_>) -> Result<Result<Cut, BTreeSet<u32>>, SohError> {
    let (m, Cuts { plane, limit, what, .. }) = (&view.m, *how);
    let mut pos = m.pos.clone();
    let mut dist: Vec<f64> = pos.iter().map(|p| plane.off(p)).collect();
    let band = |d: f64| d.abs() > FUZZ && d.abs() < SNAP_FT;
    let mut seen = vec![false; faces.all.len()];
    let pieces: Vec<Piece<'_>> = units.units.iter().filter_map(|u| {
        let f = faces.of_tri[u.tris[0] as usize];
        if f == NONE || !whole[f as usize] {
            return Some(Piece::Unit(u));
        }
        (!std::mem::replace(&mut seen[f as usize], true)).then(|| Piece::Face(f, &faces.all[f as usize]))
    }).collect();
    let mut not: BTreeSet<u32> = BTreeSet::new();
    // The plane's lines in every piece, and what is kept of each.
    let lines_of = |sign: &[i8], pos: &[Vec3], dist: &[f64], not: &mut BTreeSet<u32>| -> Result<(bool, Vec<Vec<SubLine>>), SohError> {
        let mut crossed = false;
        let mut out = Vec::with_capacity(pieces.len());
        for p in &pieces {
            let lines = p.lines(sign, pos, dist, plane, what)?;
            if let (None, Piece::Face(f, _)) = (&lines, p) {
                not.insert(*f);
            }
            let lines = lines.unwrap_or_default();
            crossed |= !lines.is_empty();
            let kept: Vec<SubLine> = match limit {
                None => lines.into_iter().map(|s| s.map(End::Node)).collect(),
                Some(l) => lines.iter().filter_map(|s| clip_within(s, l, &plane.point)).collect(),
            };
            // One that ends inside a face would leave its edges hidden there.
            if let (Piece::Face(f, _), true) = (p, kept.iter().flatten().any(|e| matches!(e, End::Point(_)))) {
                not.insert(*f);
            }
            out.push(kept);
        }
        Ok((crossed, out))
    };

    // Which corners snap: every one in the band, or for a limited cut those of the pieces the cut reaches, found with
    // every corner in the band taken as on the plane already. A point inside a face cut by its outline is none.
    let mut moved = vec![false; pos.len()];
    if limit.is_none() {
        pieces.iter().flat_map(Piece::points).for_each(|k| moved[k as usize] = band(dist[k as usize]));
    } else {
        let s0: Vec<i8> = dist.iter().map(|d| if d.abs() < SNAP_FT { 0 } else { sign_of(*d) }).collect();
        let (_, subs) = lines_of(&s0, &pos, &dist, &mut not)?;
        for (p, _) in pieces.iter().zip(&subs).filter(|(_, s)| !s.is_empty()) {
            p.points().for_each(|k| moved[k as usize] |= band(dist[k as usize]));
        }
    }
    let snapped = moved.iter().filter(|x| **x).count();
    for i in (0..pos.len()).filter(|i| moved[*i]) {
        pos[i] = sub(&pos[i], &scale(&plane.normal, dist[i]));
        dist[i] = 0.0;
    }
    // A face whose whole outline is on the plane now takes the points inside it along.
    let level: Vec<bool> = faces.all.iter().zip(whole).map(|(f, whole)| *whole && f.loops.iter().flatten().any(|g| moved[*g as usize]) && f.loops.iter().flatten().all(|g| dist[*g as usize].abs() <= FUZZ)).collect();
    for i in (0..pos.len()).filter(|i| faces.inside[*i] != NONE && level[faces.inside[*i] as usize]) {
        if band(dist[i]) {
            pos[i] = sub(&pos[i], &scale(&plane.normal, dist[i]));
            (dist[i], moved[i]) = (0.0, true);
        }
    }
    // A move that takes a face's corner off its plane bends it: then its pieces go one at a time.
    for p in &pieces {
        if let Piece::Face(f, face) = p {
            let most = js_max(FACE_FLAT_FT, face.plane.off);
            if p.points().any(|k| moved[k as usize] && !(face.plane.above(&pos[k as usize]).abs() <= most)) {
                not.insert(*f);
            }
        }
    }
    if !not.is_empty() {
        return Ok(Err(not));
    }
    // A triangle turned over or laid flat is refused, but for those of a face that goes by its outline, which is cut again then.
    if snapped > 0 {
        for t in &m.tris {
            let Some(k) = t.v.into_iter().find(|v| moved[*v as usize]) else { continue };
            let f = faces.of_stored[t.face as usize];
            if (f == NONE || !whole[f as usize]) && turned_in(m, &pos, t) {
                let p = &m.pos[k as usize];
                return Err(SohError::new(format!(
                    "{what}: the corner at {} is {} from the plane, and moving it onto the plane would turn a face over; move the plane {} or more from that corner, or onto it",
                    point_text(p),
                    metric(plane.off(p).abs()),
                    snap_text()
                )));
            }
        }
    }
    let sign: Vec<i8> = dist.iter().zip(&moved).map(|(d, m)| if *m || d.abs() <= FUZZ { 0 } else { sign_of(*d) }).collect();
    let (crossed, subs) = lines_of(&sign, &pos, &dist, &mut not)?;
    if !not.is_empty() {
        return Ok(Err(not));
    }

    // The edge nodes the kept cut lines end at, each made a point of the mesh once.
    let mut inserted: HashMap<(u32, u32), Node> = HashMap::new();
    let mut insert = |n: &Node| {
        if let NodeKey::Edge(lo, hi) = n.key {
            inserted.insert((lo, hi), *n);
        }
    };
    // The edges inside each face that is cut (its slits and hidden lines), and its chords, parted where they meet those.
    let mut inner: Vec<Vec<[u32; 2]>> = vec![vec![]; pieces.len()];
    let mut chords: Vec<Vec<[Node; 2]>> = vec![vec![]; pieces.len()];
    let inner_of = |f: &Face| {
        let mut out: Vec<[u32; 2]> = f.loops.iter().filter(|l| l.len() == 2).map(|l| [l[0].min(l[1]), l[0].max(l[1])]).collect();
        out.extend(hidden_lines(m, &f.tris));
        out
    };
    for (i, (p, s)) in pieces.iter().zip(&subs).enumerate() {
        for e in s.iter().flatten() {
            if let End::Node(n) = e {
                insert(n);
            }
        }
        let Piece::Face(_, f) = p else { continue };
        let whole: Vec<[Node; 2]> = s.iter().filter_map(|s| match s {
            [End::Node(a), End::Node(b)] if a.key != b.key => Some([*a, *b]),
            _ => None,
        }).collect();
        let Some(way) = Across::of(f, plane, &pos).filter(|_| !whole.is_empty()) else { continue };
        inner[i] = inner_of(f);
        let mut on: BTreeMap<NodeKey, Node> = BTreeMap::new();
        for &[a, b] in &inner[i] {
            for k in [a, b].into_iter().filter(|k| sign[*k as usize] == 0) {
                on.insert(NodeKey::Vertex(k), Node { key: NodeKey::Vertex(k), pos: pos[k as usize], t: 0.0 });
            }
            if sign[a as usize] * sign[b as usize] < 0 {
                let n = crossing(a, b, &pos, &dist);
                on.insert(n.key, n);
            }
        }
        for [a, b] in whole {
            let (from, to) = (way.along(&a.pos), way.along(&b.pos));
            let mut mine: Vec<(f64, Node)> = on.values().filter(|n| n.key != a.key && n.key != b.key).map(|n| (way.along(&n.pos), *n)).filter(|(x, _)| from < *x && *x < to).collect();
            mine.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut last = a;
            for n in mine.into_iter().map(|x| x.1).chain([b]) {
                insert(&n);
                chords[i].push([last, n]);
                last = n;
            }
        }
    }
    let mut cut = Cutting { plane, what, mesh: HullMesh { pos, tris: Vec::with_capacity(m.tris.len()) }, sign, ids: HashMap::new(), border: vec![], thin: vec![] };
    let mut cut_faces = BTreeSet::new();
    let (mut lying, mut beyond): (Option<u32>, Option<u32>) = (None, None);
    let first = |to: &mut Option<u32>, f: u32| *to = Some(to.map_or(f, |x| x.min(f)));
    // Where each triangle passed through as it was went, by its index in `m`, and which of the new ones those are.
    let mut kept: Vec<Option<u32>> = vec![None; m.tris.len()];
    let mut copied: Vec<usize> = vec![];
    for (i, (p, s)) in pieces.iter().zip(&subs).enumerate() {
        let number = |stored: u32| faces.of(stored).map_or(stored, |f| f.number);
        let (its, stored) = match p {
            Piece::Unit(u) => (&u.tris, u.face),
            Piece::Face(_, f) => (&f.tris, f.number),
        };
        match side_among(&cut.sign, p.points().collect::<Vec<_>>().into_iter()) {
            0 => first(&mut lying, stored),
            1 => first(&mut beyond, stored),
            _ => {}
        }
        let has = |a: u32, b: u32| inserted.contains_key(&(a.min(b), a.max(b)));
        let touched = !s.is_empty() || match p {
            Piece::Unit(u) => sides_of(&u.ring).any(|(a, b)| has(a, b)),
            Piece::Face(_, f) => f.loops.iter().flat_map(|l| sides_of(l)).any(|(a, b)| has(a, b)),
        };
        let bent = !touched && snapped > 0 && matches!(p, Piece::Face(..)) && its.iter().any(|t| m.tris[*t as usize].v.iter().any(|v| moved[*v as usize]) && turned_in(m, &cut.mesh.pos, &m.tris[*t as usize]));
        if !touched && !bent {
            for &ti in its {
                kept[ti as usize] = Some(cut.mesh.tris.len() as u32);
                copied.push(cut.mesh.tris.len());
                cut.mesh.tris.push(m.tris[ti as usize].clone());
            }
            continue;
        }
        if touched {
            cut_faces.insert(number(stored));
        }
        let u = match p {
            Piece::Unit(u) => *u,
            Piece::Face(at, f) => {
                if inner[i].is_empty() {
                    inner[i] = inner_of(f);
                }
                if !cut.by_outline(m, f, &chords[i], &inner[i], &inserted, how.trim) {
                    not.insert(*at);
                }
                continue;
            }
        };
        let n = u.ring.len();
        let cs: Vec<Corner> = u.corners.iter().zip(&u.ring).map(|(c, k)| Corner { pos: cut.mesh.pos[*k as usize], ..c.clone() }).collect();
        // The ring with its edge nodes in place.
        let mut ring: Vec<Entry> = Vec::with_capacity(n + 2);
        for k in 0..n {
            ring.push(Entry { id: u.ring[k], c: cs[k].clone() });
            let (a, b) = (u.ring[k], u.ring[(k + 1) % n]);
            if let Some(x) = inserted.get(&(a.min(b), a.max(b))) {
                let (one, two) = (&cs[k], &cs[(k + 1) % n]);
                // Mixed from the edge's lower corner, as its place is.
                let c = if a < b { lerp_corner(one, two, x.t) } else { lerp_corner(two, one, x.t) };
                ring.push(Entry { id: cut.id_of(x), c: Corner { pos: x.pos, ..c } });
            }
        }
        if let Some([End::Node(a), End::Node(b)]) = s.first() {
            if a.key != b.key {
                // A cut right across the piece: two pieces, one each side.
                let [ia, ib] = [a, b].map(|x| {
                    let id = cut.id_of(x);
                    ring.iter().position(|e| e.id == id).unwrap_or(0)
                });
                for (i, j) in [(ia, ib), (ib, ia)] {
                    let long = (j + ring.len() - i) % ring.len() + 1;
                    let pc: Vec<&Entry> = (0..long).map(|k| &ring[(i + k) % ring.len()]).collect();
                    let fan = piece_tris(&pc);
                    // Each is one face: four corners may bend, more have to lie flat.
                    let one = fan.len() == 2 || (fan.len() > 2 && flat_together(&[pc.iter().map(|e| e.c.pos).collect()]));
                    let group = if one { new_group() } else { NO_GROUP };
                    let base = cut.mesh.tris.len() as u32;
                    for (i, t) in fan.iter().enumerate() {
                        cut.put(u, t.map(|k| pc[k]), (fan.len() == 2).then(|| base + 1 - i as u32), group);
                    }
                }
                continue;
            }
        }
        cut.in_plane(u, ring, s.first(), &cs)?;
    }
    if !not.is_empty() {
        return Ok(Err(not));
    }
    for i in copied {
        let q = &mut cut.mesh.tris[i].quad_of;
        *q = q.and_then(|q| kept[q as usize]);
    }
    if !cut.border.is_empty() {
        split_sides(&mut cut.mesh, &cut.border);
    }
    let mut nearest: Option<(f64, Vec3)> = None;
    for p in &m.pos {
        let d = plane.off(p).abs();
        if nearest.is_none_or(|n| d < n.0) {
            nearest = Some((d, *p));
        }
    }
    let side = cut.mesh.tris.iter().map(|t| cut.side_of(t.v.into_iter())).collect();
    Ok(Ok(Cut { mesh: cut.mesh, snapped, side, cut_faces, lying, beyond, crossed, sign: cut.sign, nearest, thin: cut.thin }))
}

/// Whether moving `m`'s points to `pos` turned triangle `t` over or laid it flat. One that had no area before can't be.
fn turned_in(m: &HullMesh, pos: &[Vec3], t: &MeshTri) -> bool {
    let old: Tri = t.v.map(|v| m.pos[v as usize]);
    let was = cross(&sub(&old[1], &old[0]), &sub(&old[2], &old[0]));
    if !(length(&was) > 0.0) || tri_collapsed(&old) {
        return false;
    }
    let tri: Tri = t.v.map(|v| pos[v as usize]);
    tri_collapsed(&tri) || !(dot(&cross(&sub(&tri[1], &tri[0]), &sub(&tri[2], &tri[0])), &was) > 0.0)
}

/// The corner at `p` inside a flat piece, mixed from the ring's fan triangle holding it (kernel.ts baryCorner).
pub fn corner_at(cs: &[Corner], ring_p: &[Vec3], p: &Vec3) -> Corner {
    let mut best: Option<(f64, usize, Vec3)> = None;
    for k in 1..ring_p.len() - 1 {
        let (a, b, c) = (&ring_p[0], &ring_p[k], &ring_p[k + 1]);
        let nrm = cross(&sub(b, a), &sub(c, a));
        let n2 = dot(&nrm, &nrm);
        if !(n2 > 0.0) {
            continue;
        }
        let wa = dot(&cross(&sub(c, b), &sub(p, b)), &nrm) / n2;
        let wb = dot(&cross(&sub(a, c), &sub(p, c)), &nrm) / n2;
        let w = [wa, wb, 1.0 - wa - wb];
        let worst = js_min(js_min(w[0], w[1]), w[2]);
        if best.is_none_or(|b| worst > b.0) {
            best = Some((worst, k, w));
        }
    }
    // A piece the plane crosses has area, so one of its fan's triangles has.
    let (_, k, w) = best.unwrap_or((0.0, 1, [1.0, 0.0, 0.0]));
    let w = w.map(|x| js_max(0.0, x));
    let sum = w[0] + w[1] + w[2];
    bary_corner(&[cs[0].clone(), cs[k].clone(), cs[k + 1].clone()], &w.map(|x| x / sum))
}

/// Triangles for a convex piece of 3 to 5 corners, counterclockwise: the split whose thinnest triangle is fattest.
fn piece_tris(pc: &[&Entry]) -> Vec<[usize; 3]> {
    let n = pc.len();
    let options: Vec<Vec<[usize; 3]>> = match n {
        3 => vec![vec![[0, 1, 2]]],
        4 => vec![vec![[0, 1, 2], [0, 2, 3]], vec![[1, 2, 3], [1, 3, 0]]],
        _ => (0..n).map(|k| (0..n.saturating_sub(2)).map(|i| [k, (k + i + 1) % n, (k + i + 2) % n]).collect()).collect(),
    };
    let mut best = 0;
    let mut score = -1.0;
    for (i, opt) in options.iter().enumerate() {
        let s = opt.iter().fold(f64::INFINITY, |m, t| js_min(m, fatness(&t.map(|k| pc[k].c.pos))));
        if s > score {
            score = s;
            best = i;
        }
    }
    options.into_iter().nth(best).unwrap_or_default()
}

// ------------------------------------------------------------------ the api

/// Refuses a result when a face the slice made or rebuilt has a sliver at fault (hull/thin.rs). Faces passed through unchanged (`old`) are never judged, so a design that already has slivers elsewhere can still be sliced. One that cutting a piece or a cap left (`thin`) is refused in its own words; any other by naming the original corner nearest the first such sliver and how far it lies from the plane.
fn no_slivers(r: Sliced, old: &[bool], thin: &[ThinPiece], before: &Arc<Mesh>, plane: &Plane, what: &str) -> Result<Sliced, Stop> {
    let Some(bad) = first_fault(&r.faces, &|_, f| !old.get(f as usize).copied().unwrap_or(false)) else { return Ok(r) };
    let bad = r.faces.shape.pos.view().tri(bad).map(|p| *p);
    if let Some(x) = thin.iter().find(|x| same_places(&bad, &x.at)) {
        return Err(x.said.clone().into());
    }
    Err(sliver_near(&bad, before, plane, what))
}

/// The refusal of a cut that would leave sliver `bad`: the corner of `before` nearest it, and how far that is from the plane. A point inside a face is no corner.
pub(crate) fn sliver_near(bad: &Tri, before: &Arc<Mesh>, plane: &Plane, what: &str) -> Stop {
    let spot = scale(&add(&add(&bad[0], &bad[1]), &bad[2]), 1.0 / 3.0);
    let mut corner = spot;
    let mut best = f64::INFINITY;
    let view = welded_view(before);
    for (p, _) in view.m.pos.iter().zip(&faces_of(view).inside).filter(|x| *x.1 == NONE) {
        let d = distance(p, &spot);
        if d < best {
            best = d;
            corner = *p;
        }
    }
    let away_ft = plane.off(&corner).abs();
    let said = SohError::new(format!(
        "{what}: this plane would leave a sliver, a triangle too thin to keep, near the corner at {}, which is {} from the plane; move the plane further from that corner, or onto it",
        point_text(&corner),
        metric(away_ft)
    ));
    Caught::Sliver { said, corner, away_ft }.into()
}

/// Slices `faces` with `plane`, as slice_faces does, refusals beginning `what` and naming the faces `name` ("part 5").
pub fn slice_as(faces: &Arc<Mesh>, plane: &Plane, opts: Option<&SliceOptions>, what: &str, name: &str) -> Result<Sliced, Stop> {
    let plane = plane.checked(what)?;
    let refuse = |text: &str| -> Result<Sliced, Stop> { Err(SohError::new(format!("{what}: {text}")).into()) };
    let none = SliceOptions::default();
    let o = opts.unwrap_or(&none);
    let split = o.mode == Some(SliceOptionsMode::Split);
    let limit = match &o.within {
        None => None,
        Some(_) if !split => return refuse("within bounds a split only; give mode 'split', or leave within out to trim"),
        Some(w) => {
            let u = u_in_plane(&w.u, &plane.normal, what)?;
            Some(Limit { v: cross(&plane.normal, &u), u, hu: w.half_u, hv: w.half_v })
        }
    };
    // By outlines first; then with points added in the caps; then a piece at a time, as the last way to build it. The first
    // refusal is the one that stands.
    let ways = if split { &[(true, true), (false, true)][..] } else { &[(true, true), (true, false), (false, false)][..] };
    let mut said = None;
    for &(outlines, whole_caps) in ways {
        let how = Cuts { plane: &plane, limit: limit.as_ref(), trim: !split, outlines, what };
        match slice_by(faces, &how, whole_caps, o, name) {
            Ok(r) => return Ok(r),
            Err(Refusal { stop, final_word }) => {
                said.get_or_insert(stop);
                if final_word {
                    break;
                }
            }
        }
    }
    Err(said.unwrap_or_else(|| SohError::new(format!("{what}: the plane misses {name}")).into()))
}

/// Why one way to slice was refused, and whether every other way would be too.
struct Refusal {
    stop: Stop,
    final_word: bool,
}

impl<T: Into<Stop>> From<T> for Refusal {
    fn from(e: T) -> Refusal {
        Refusal { stop: e.into(), final_word: false }
    }
}

/// slice_as one way. `whole_caps`: each cap one face cut without a point added inside.
fn slice_by(faces: &Arc<Mesh>, how: &Cuts<'_>, whole_caps: bool, o: &SliceOptions, name: &str) -> Result<Sliced, Refusal> {
    let (Cuts { plane, limit, what, .. }, split) = (*how, !how.trim);
    let refuse = |text: String| -> Result<Sliced, Refusal> { Err(Refusal { stop: SohError::new(format!("{what}: {text}")).into(), final_word: true }) };
    let mut c = cut_mesh(welded_view(faces), how)?;
    // `name` may be many ("the faces") or one ("part 5").
    let many = name.ends_with('s');
    let its = if many { "their" } else { "its" };
    let misses = |nearest: Option<(f64, Vec3)>| {
        let Some((d, p)) = nearest else { return refuse(format!("the plane misses {name}; move the plane so it crosses {name}")) };
        // A plane that only touches, or passes under SNAP_FT inside a corner: the corners that near are moved onto it,
        // and then nothing is left on one side. That is not a miss, and is said as what it is.
        if d < SNAP_FT {
            let how = if d <= FUZZ { "is on the plane".to_owned() } else { format!("is {} from the plane, and corners within {} of it are moved onto it", metric(d), snap_text()) };
            return refuse(format!("the plane only touches {name}: {its} nearest corner, at {}, {how}, so there is nothing to cut; move the plane further into {name}", point_text(&p)));
        }
        refuse(format!("the plane misses {name}; {its} nearest corner is {} from the plane, at {}; move the plane so it crosses {name}", metric(d), point_text(&p)))
    };
    let (snapped, cut_faces) = (c.snapped as f64, c.cut_faces.len() as f64);
    if split {
        if c.cut_faces.is_empty() && c.snapped == 0 {
            if c.crossed && limit.is_some() {
                return refuse(format!("the plane crosses {name}, but not inside the within rectangle; make the rectangle larger, or move the plane's point to where it meets the surface"));
            }
            if c.side.iter().any(|s| *s > 0) && c.side.iter().any(|s| *s < 0) {
                return refuse(format!("the plane runs only along edges {name} {} already, so there is nothing to split", if many { "have" } else { "has" }));
            }
            return misses(c.nearest);
        }
        let out = mesh_faces(&c.mesh, Some(faces), Some(what))?;
        let old = given_back(&c.mesh, faces, &out);
        return Ok(no_slivers(Sliced { faces: out, snapped, cut_faces, cap_faces: 0.0 }, &old, &c.thin, faces, plane, what)?);
    }

    let keep: Vec<bool> = c.side.iter().map(|s| *s < 0).collect();
    // The parts of a face beyond the plane aren't made, so the triangles don't tell.
    if c.lying.is_none() && c.beyond.is_none() {
        return misses(c.nearest);
    }
    if !keep.contains(&true) {
        let (all, them) = if many { ("them are", "them") } else { ("it is", "it") };
        return refuse(format!("the plane would leave nothing of {name}: all of {all} on the side the normal points to, which a trim removes; turn the normal round to keep {them}"));
    }
    let loops = cut_loops(&c, &keep, what, name)?;

    // The cap's attributes: the first face it replaces (lying in the plane), else the first face cut.
    let src = c.lying.or_else(|| c.cut_faces.first().copied()).or(c.beyond);
    let base = src.map_or(&[0][..], |f| faces.attr(f));
    let attr = match &o.cap_attributes {
        Some(p) => patched_attr(base, p)?,
        None => base.to_vec(),
    };
    let caps = if whole_caps { whole_caps_of(&loops, &c.mesh.pos, plane, &attr, what)? } else { cap_faces(&loops, &c.mesh.pos, plane, &attr, &mut c.thin, what)? };

    let mut index: Vec<Option<u32>> = vec![None; keep.len()];
    for (n, i) in (0..keep.len()).filter(|i| keep[*i]).enumerate() {
        index[i] = Some(n as u32);
    }
    let mut at = keep.iter();
    c.mesh.tris.retain(|_| at.next() == Some(&true));
    for t in &mut c.mesh.tris {
        t.quad_of = t.quad_of.and_then(|q| index[q as usize]);
    }
    let out = mesh_faces(&c.mesh, Some(faces), Some(what))?;
    let old = given_back(&c.mesh, faces, &out);
    let mut all = MeshBuilder::new((out.corners_len() + caps.corners_len()) / 3, (out.faces() + caps.faces()) as usize);
    all.copy_faces(&out, 0..out.faces());
    all.copy_faces(&caps, 0..caps.faces());
    Ok(no_slivers(Sliced { faces: all.finish(Some(faces)), snapped, cut_faces, cap_faces: f64::from(caps.faces()) }, &old, &c.thin, faces, plane, what)?)
}

/// The cut's loops: edges on the plane that only one kept triangle uses, walked as the kept triangles store them (clockwise seen from outside), which is counterclockwise for the cap seen from outside.
fn cut_loops(c: &Cut, keep: &[bool], what: &str, name: &str) -> Result<Vec<Vec<u32>>, SohError> {
    let on = |id: u32| c.sign[id as usize] == 0;
    let edges = || c.mesh.tris.iter().zip(keep).filter(|k| *k.1).flat_map(|(t, _)| (0..3).map(|k| (t.v[k], t.v[(k + 1) % 3]))).filter(|(a, b)| a != b && on(*a) && on(*b));
    let directed: HashSet<(u32, u32)> = edges().collect();
    let mut next: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (a, b) in edges().filter(|(a, b)| !directed.contains(&(*b, *a))) {
        let l = next.entry(a).or_default();
        if !l.contains(&b) {
            l.push(b);
        }
    }
    let at = |id: u32| point_text(&c.mesh.pos[id as usize]);
    let mut loops = vec![];
    for s in next.keys().copied().collect::<Vec<u32>>() {
        while next.get(&s).is_some_and(|l| !l.is_empty()) {
            let mut ring = vec![s];
            let mut seen = HashSet::from([s]);
            let mut cur = s;
            loop {
                let l = next.get_mut(&cur).filter(|l| !l.is_empty());
                let Some(l) = l else { return Err(SohError::new(format!("{what}: {name} is open where the plane cuts it, at {}; close it there first, or split instead of trimming", at(cur)))) };
                let b = l[l.len() - 1];
                let touching = if l.len() > 1 { Some(cur) } else { (b != s && seen.contains(&b)).then_some(b) };
                if let Some(p) = touching {
                    return Err(SohError::new(format!("{what}: the cut's loops touch at {}; move the plane a little so they don't", at(p))));
                }
                l.pop();
                if b == s {
                    break;
                }
                ring.push(b);
                seen.insert(b);
                cur = b;
            }
            loops.push(ring);
        }
    }
    if loops.is_empty() {
        return Err(SohError::new(format!("{what}: {name} is open where the plane cuts it; close it there first, or split instead of trimming")));
    }
    Ok(loops)
}

/// The cut's loops as caps: each outer one (counterclockwise about the plane's normal), by its place in `loops`, with those of the loops right inside it, its holes; and all loops in the plane.
fn nested(loops: &[Vec<u32>], pos: &[Vec3], plane: &Plane, what: &str) -> Result<(Vec<(usize, Vec<usize>)>, Vec<Vec<Vec2>>), SohError> {
    let [e1, e2] = plane_axes(&plane.normal);
    let to2 = |p: &Vec3| -> Vec2 { [dot(p, &e1), dot(p, &e2)] };
    let flat: Vec<Vec<Vec2>> = loops.iter().map(|l| l.iter().map(|k| to2(&pos[*k as usize])).collect()).collect();
    let areas: Vec<f64> = flat.iter().map(|l| area_twice(l) / 2.0).collect();
    let mut outers: Vec<(usize, Vec<usize>)> = (0..loops.len()).filter(|i| areas[*i] > 0.0).map(|i| (i, vec![])).collect();
    for (i, l) in loops.iter().enumerate() {
        if areas[i] > 0.0 {
            continue;
        }
        // The smallest loop round it, the first of two as large.
        let mut by: Option<usize> = None;
        for (k, (j, _)) in outers.iter().enumerate() {
            if inside2(&flat[i][0], &flat[*j]) && by.is_none_or(|b| areas[*j] < areas[outers[b].0]) {
                by = Some(k);
            }
        }
        let Some(by) = by else {
            return Err(SohError::new(format!("{what}: a loop of the cut, at {}, runs the wrong way round for a cap; the part may be inside out", point_text(&pos[l[0] as usize]))));
        };
        outers[by].1.push(i);
    }
    Ok((outers, flat))
}

/// The caps over the cut's loops, each one face with its holes, flat on the plane, facing along its normal, cut between its corners alone; UVs by planar_uv over the outer loop.
fn whole_caps_of(loops: &[Vec<u32>], pos: &[Vec3], plane: &Plane, attr: &[u8], what: &str) -> Result<Arc<Mesh>, SohError> {
    let n = plane.normal;
    let into = scale(&n, -1.0);
    let [e1, e2] = plane_axes(&into);
    let mut made = HullMesh { pos: pos.to_vec(), tris: vec![] };
    for (i, holes) in nested(loops, pos, plane, what)?.0 {
        let outer: Vec<Vec3> = loops[i].iter().map(|k| pos[*k as usize]).collect();
        let more: Vec<u32> = holes.iter().flat_map(|h| &loops[*h]).copied().collect();
        let uv = planar_uv(&outer, Some(&more.iter().map(|k| pos[*k as usize]).collect::<Vec<_>>()));
        let uv: HashMap<u32, Vec2> = loops[i].iter().chain(&more).copied().zip(uv).collect();
        // cut_again reads what corners carry from a face there was. A cap had none: a triangle of points of its own stands for
        // it, facing the cap's way, and the corners get theirs below.
        let from = outer[0];
        let own = made.pos.len() as u32;
        let mut old = HullMesh { pos: made.pos.clone(), tris: vec![] };
        old.pos.extend([from, add(&from, &e1), add(&from, &e2)]);
        let blank = Corner { pos: from, uv: [0.0; 2], normal: n, extra: vec![0] };
        old.tris.push(MeshTri { v: [own, own + 1, own + 2], c: std::array::from_fn(|_| blank.clone()), attr: attr.to_vec(), face: NEW_FACE, group: NO_GROUP, quad_of: None });
        // The loops run counterclockwise for the cap seen from outside; stored ones run the other way.
        let stored: Vec<Vec<u32>> = std::iter::once(&i).chain(&holes).map(|r| loops[*r].iter().rev().copied().collect()).collect();
        let mut cut = cut_again(&OldFace { m: &old, tris: &[0] }, &NewOutline { loops: &stored, lines: &[], pos: &made.pos }, what)?;
        for t in &mut cut.tris {
            for (c, g) in t.c.iter_mut().zip(t.v) {
                *c = Corner { uv: uv[&g], ..blank.clone() };
            }
        }
        let given = made.pos.len();
        cut.put_in(&mut made, given);
    }
    mesh_faces(&made, None, Some(what))
}

/// The caps over the cut's loops with points added, for where whole_caps_of leaves a sliver at fault: each outer loop with the loops inside it as holes, flat on the plane, facing along its normal, UVs by planar_uv over the outer loop. A loop on its own goes through faces_from_corners; one with holes, or one whose faces would be slivers, is triangulated with points added inside where triangles would be thin; those left thin go in `thin`.
fn cap_faces(loops: &[Vec<u32>], pos: &[Vec3], plane: &Plane, attr: &[u8], thin: &mut Vec<ThinPiece>, what: &str) -> Result<Arc<Mesh>, SohError> {
    let n = plane.normal;
    let [e1, e2] = plane_axes(&n);
    let to2 = |p: &Vec3| -> Vec2 { [dot(p, &e1), dot(p, &e2)] };
    let (outers, flat) = nested(loops, pos, plane, what)?;
    let corners = |ps: &[Vec3], uv: &[Vec2]| -> Vec<Corner> { ps.iter().zip(uv).map(|(p, uv)| Corner { pos: *p, uv: *uv, normal: n, extra: vec![0] }).collect() };
    let mut out = MeshBuilder::new(0, 0);
    for (i, holes) in &outers {
        let first = out.faces();
        let ring = |i: usize| loops[i].iter().map(|k| pos[*k as usize]);
        let outer: Vec<Vec3> = ring(*i).collect();
        if holes.is_empty() {
            let uv: Vec<Vec2> = planar_uv(&outer, None);
            if let Ok(fs) = faces_from_corners(&[Poly { corners: corners(&outer, &uv), attr: attr.to_vec() }], what) {
                if !fs.shape.pos.view().tris().any(|t| thin3(&t.map(|p| *p))) {
                    out.copy_faces(&fs, 0..fs.faces());
                    continue;
                }
            }
        }
        // Triangulated over the outer loop and its holes, with points added inside where it would leave slivers.
        let mut all = outer.clone();
        let mut segs: Vec<[u32; 2]> = vec![];
        for r in std::iter::once(i).chain(holes) {
            let (at, long) = (segs.len(), loops[*r].len());
            segs.extend((0..long).map(|k| [(at + k) as u32, (at + (k + 1) % long) as u32]));
            if r != i {
                all.extend(ring(*r));
            }
        }
        let pts: Vec<Vec2> = all.iter().map(to2).collect();
        let in_region = |q: &Vec2| inside2(q, &flat[*i]) && !holes.iter().any(|h| inside2(q, &flat[*h]));
        let mut o = FlatFillOptions { keeps: Box::new(in_region), clear: SNAP_FT, most: 4.0 * pts.len() as f64 + 16.0, grade: false, add: None, mine: None, thin: None, free: None, with_fixed: None, work: None };
        let r = rebuild_flat(&pts, &segs, what, &mut o)?;
        let h = dot(&plane.point, &n);
        all.extend(r.points[pts.len()..].iter().map(|q| add(&add(&scale(&e1, q[0]), &scale(&e2, q[1])), &scale(&n, h))));
        let uv: Vec<Vec2> = planar_uv(&outer, Some(&all[outer.len()..]));
        let cs = corners(&all, &uv);
        for t in &r.tris {
            let [a, b, c] = t.map(|k| r.points[k as usize]);
            if !in_region(&[(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0]) {
                continue;
            }
            if sliver2(&a, &b, &c) {
                let said = SohError::new(format!("{what}: the cap would have a sliver at {}; move the plane a little", point_text(&all[t[0] as usize])));
                thin.push(ThinPiece { at: t.map(|k| all[k as usize]), said });
            }
            let fs = faces_from_corners(&[Poly { corners: t.iter().map(|k| cs[*k as usize].clone()).collect(), attr: attr.to_vec() }], what)?;
            out.copy_faces(&fs, 0..fs.faces());
        }
        out.one_face(first..out.faces());
    }
    Ok(out.finish(None))
}

/// Slices `faces` with a plane. `trim` (the default) keeps the side the normal points away from: faces on the other side and faces lying in the plane are dropped, and each loop the cut leaves is capped with a flat face on the plane (loops inside loops are holes), which takes `cap_attributes` over the attributes of the first face it replaces, else of the first face cut. Refused where the faces are open where the plane cuts them, and for a trim that would remove nothing or everything. `split` adds the cut's edges and removes nothing, and takes open faces; `within` keeps its cut to a rectangle on the plane. Corners within 3 mm of the plane are moved onto it (`snapped`) and the faces using them rebuilt. Faces the plane misses and that use no moved corner come back as they were; the caps are last.
pub fn slice_faces(faces: &Arc<Mesh>, plane: &Plane, opts: &SliceOptions) -> Result<Sliced, Stop> {
    slice_as(faces, plane, Some(opts), "can't slice the faces", "the faces")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::faces::tests::{frame, joined};

    fn at(x: Vec3, normal: Vec3) -> Plane {
        Plane { point: x, normal }
    }

    fn split() -> SliceOptions {
        SliceOptions { mode: Some(SliceOptionsMode::Split), ..Default::default() }
    }

    #[test]
    fn a_plate_with_a_window_falls_in_two_faces() {
        let m = joined(&frame(|_| 1), &[0, 1, 2, 3, 4, 5, 6, 7]);
        let r = slice_faces(&m, &at([1.5, 0.0, 0.0], [1.0, 0.0, 0.0]), &split()).ok().unwrap();
        let faces = faces_of(welded_view(&r.faces));
        // Each half is a C of twelve corners.
        assert_eq!(faces.all.iter().map(|f| (f.tris.len(), f.loops.iter().map(Vec::len).collect::<Vec<_>>())).collect::<Vec<_>>(), [(10, vec![12]), (10, vec![12])]);
        assert_eq!((r.cut_faces, r.snapped), (1.0, 0.0));
        // Beside the window it is still round one of the two.
        let r = slice_faces(&m, &at([0.5, 0.0, 0.0], [1.0, 0.0, 0.0]), &split()).ok().unwrap();
        let mut loops: Vec<usize> = faces_of(welded_view(&r.faces)).all.iter().map(|f| f.loops.len()).collect();
        loops.sort_unstable();
        assert_eq!(loops, [1, 2]);
    }

    #[test]
    fn a_split_that_ends_inside_a_face_leaves_its_edges_to_see() {
        let m = joined(&frame(|_| 1), &[0, 1, 2, 3, 4, 5, 6, 7]);
        let within = SliceOptionsWithin { u: [0.0, 1.0, 0.0], half_u: 0.75, half_v: 1.0 };
        let r = slice_faces(&m, &at([0.5, 0.0, 0.0], [1.0, 0.0, 0.0]), &SliceOptions { within: Some(within), ..split() }).ok().unwrap();
        let v = welded_view(&r.faces);
        assert!(v.m.pos.contains(&[0.5, 0.75, 0.0]) && faces_of(v).all.len() > 1);
    }

    #[test]
    fn a_tube_is_capped_with_one_face_that_has_a_hole() {
        // A square tube two feet long: outside 4 by 4, inside 2 by 2.
        let ring = |r: f64, z: f64| [[-r, -r, z], [r, -r, z], [r, r, z], [-r, r, z]];
        let poly = |ps: [Vec3; 4]| {
            let normal = unit_recip(&newell(&ps));
            Poly { corners: ps.map(|pos| Corner { pos, uv: [0.0; 2], normal, extra: vec![0] }).to_vec(), attr: vec![0] }
        };
        let (a, b, c, d) = (ring(2.0, 0.0), ring(2.0, 2.0), ring(1.0, 0.0), ring(1.0, 2.0));
        let polys: Vec<Poly> = (0..4).map(|k| (k, (k + 1) % 4)).flat_map(|(k, l)| {
            [[a[k], a[l], b[l], b[k]], [c[l], c[k], d[k], d[l]], [b[k], b[l], d[l], d[k]], [a[l], a[k], c[k], c[l]]].map(poly)
        }).collect();
        let tube = faces_from_corners(&polys, "test").unwrap();
        let r = slice_faces(&tube, &at([0.0, 0.0, 1.0], [0.0, 0.0, 1.0]), &SliceOptions::default()).ok().unwrap();
        let v = welded_view(&r.faces);
        let cap = faces_of(v).all.last().unwrap();
        assert_eq!((cap.tris.len(), cap.loops.iter().map(Vec::len).collect::<Vec<_>>(), r.cap_faces), (8, vec![4, 4], 8.0));
        assert!((crate::build::hull::kernel::signed_volume(&r.faces) - 12.0).abs() < 1e-9);
    }
}
