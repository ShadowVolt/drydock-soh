// SPDX-License-Identifier: MIT
//! Bevel (see bevel.rs): the options, the plan of edges, joints and faces every part of the bevel shares, the
//! refusals it throws inside, and small helpers.
//! Nothing here is ported from the game. Units are feet.

// `!(a > b)` is as the original has it: true for a NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::needless_range_loop)]

use crate::build::hull::fold::FACE_FLAT_FT;
use crate::build::hull::kernel::{EdgeUses, HullMesh, NO_GROUP};
use crate::build::hull::push_pull::same_corner_data;
use crate::build::hull::quads::quad_pairs;
use crate::build::hull::refusal::{Caught, Stop, Thin};
use crate::format::errors::SohError;
use crate::js::map::JsMap;
use crate::model::args::{FromValue, quoted};
use crate::model::names::{by_fields, check_options};
use crate::planned::Makers;
use crate::vec3::{Vec2, Vec3, add, cross, dot, length as len, scale, sub};
use crate::wire::Value;
use std::cell::{Cell, OnceCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How a bevel is made. See bevel_mesh.
#[derive(Clone)]
pub struct BevelOptions {
    /// Feet: how far each adjoining face is cut back from the edge, measured in that face.
    pub width: f64,
    /// Segments across a round strip (default: enough that each turns at most 20 degrees); a chamfer is one.
    pub segments: Option<f64>,
    /// 'round' (the default) or 'chamfer' (one flat band).
    pub profile: Option<BevelOptionsProfile>,
}

named! {
    pub enum BevelOptionsProfile {
        Round = "round",
        Chamfer = "chamfer",
    }
}

/// The most segments a round strip may have..
pub const MAX_BEVEL_SEGMENTS: f64 = 32.0;

/// An edge whose faces bend less than this has nothing to bevel..
pub const MIN_BEND_DEG: f64 = 1.0;

/// Radians per degree..
pub const DEG: f64 = std::f64::consts::PI / 180.0;

/// A place as a key: its numbers' bits, with -0 as 0.
pub type PosKey = [u64; 3];

pub fn pos_key(p: &Vec3) -> PosKey {
    p.map(|x| (x + 0.0).to_bits())
}

/// Two places as a key, whichever comes first.
pub fn pair_key(a: &Vec3, b: &Vec3) -> (PosKey, PosKey) {
    let (a, b) = (pos_key(a), pos_key(b));
    if a < b { (a, b) } else { (b, a) }
}

/// Which corner of a stored triangle or a loop `v` is.
pub fn place_of(l: &[u32], v: u32) -> Option<usize> {
    l.iter().position(|x| *x == v)
}

/// A refusal the width caused (a cut line passing a face's far end or another cut line): `edge` names the place, or `p` where
/// given (the middle of a plain edge at a corner that is too short).
pub fn too_wide(edge: usize, p: Option<Vec3>) -> Stop {
    Caught::TooWide { edge: edge as u32, p, hole: None, plan: None }.into()
}

/// too_wide where the cut of `edge` would run into another loop of the same face's outline at `p`: a hole's, or the outer one.
pub fn into_loop(edge: usize, p: Vec3, hole: bool) -> Stop {
    Caught::TooWide { edge: edge as u32, p: Some(p), hole: Some(hole), plan: None }.into()
}

/// A piece under the sliver line at `p`: a strip too thin across, or a face left too thin to cut into triangles.
pub fn thin_at(p: Vec3) -> Stop {
    Caught::Thin(Thin { p, plan: None, fold: false, folds: vec![], turned: None, cut: false }).into()
}

/// thin_at where a flat face cut again has a thin triangle.
pub fn thin_cut(p: Vec3) -> Stop {
    Caught::Thin(Thin { p, plan: None, fold: false, folds: vec![], turned: None, cut: true }).into()
}

/// The Thin a refusal is, or the refusal itself.
pub fn as_thin(e: Stop) -> Result<Thin, Stop> {
    match e {
        Stop::Caught(c) => match *c {
            Caught::Thin(t) => Ok(t),
            c => Err(c.into()),
        },
        e => Err(e),
    }
}

named! {
    /// How a fan corner is closed (build_once): one of the three patch shapes, or both strips ending on one point.
    pub enum FanKind {
        Arcs = "arcs",
        Straight = "straight",
        Foot = "foot",
        Merge = "merge",
    }
}

/// What build's tries share: whether a fan corner could be merged, and the patch shapes found to fold at each.
#[derive(Clone, Default)]
pub struct FanState {
    pub mergeable: bool,
    /// The last try's narrowest strip where two of them share a point at a slanted corner, if narrower than asked for (join).
    pub least: Option<(f64, Vec3)>,
    pub banned: HashSet<(u32, FanKind)>,
}

/// How the flat faces beside the edges are cut back.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FlatCut {
    /// A face of several triangles by its outline, as one face; loose triangles in patches, none left thin.
    Faces,
    /// Every patch in a flat face by its outline. Thin triangles are judged at the end, by the flat face they lie in.
    Outlines,
    /// All in patches, thin triangles let through where there is no cut without, and judged at the end.
    ThinPatches,
}

impl FlatCut {
    /// Whether thin triangles are let through until the end.
    pub fn thin_too(self) -> bool {
        self != FlatCut::Faces
    }
}

/// A flat face of several triangles that the mesh names as one (`MeshTri::group`).
#[derive(Clone)]
pub struct FlatFace {
    pub tris: Vec<u32>,
    /// Its outward unit normal, by all of its area: a needle's own says nothing.
    pub n: Vec3,
    /// A point of its plane.
    pub p: Vec3,
}

/// The flat faces of several triangles, by group.
pub fn flat_faces_of(m: &HullMesh) -> HashMap<u32, FlatFace> {
    let mut by: HashMap<u32, Vec<u32>> = HashMap::new();
    for (i, t) in m.tris.iter().enumerate().filter(|x| x.1.group != NO_GROUP) {
        by.entry(t.group).or_default().push(i as u32);
    }
    let flat = |tris: Vec<u32>| -> Option<FlatFace> {
        if tris.len() < 2 {
            return None;
        }
        let at = |i: &u32| m.tris[*i as usize].v.map(|v| m.pos[v as usize]);
        let from = at(&tris[0])[0];
        // Stored clockwise seen from outside.
        let n = tris.iter().map(at).fold([0.0; 3], |s, [a, b, c]| add(&s, &cross(&sub(&c, &a), &sub(&b, &a))));
        let l = len(&n);
        if !(l > 0.0) {
            return None;
        }
        let n = scale(&n, 1.0 / l);
        let (lo, hi) = tris.iter().flat_map(at).map(|p| dot(&sub(&p, &from), &n)).fold((0.0_f64, 0.0_f64), |(lo, hi), h| (lo.min(h), hi.max(h)));
        ((hi - lo) / 2.0 <= FACE_FLAT_FT).then(|| FlatFace { tris, n, p: add(&from, &scale(&n, (lo + hi) / 2.0)) })
    };
    by.into_iter().filter_map(|(g, tris)| Some((g, flat(tris)?))).collect()
}

/// The options read and checked: width, segments (None for the default), and whether the profile is round.
#[derive(Clone)]
pub struct BevelOptionsResult {
    pub width: f64,
    pub segments: Option<f64>,
    pub round: bool,
    /// Whether corners of more edges and ends on an open rim are taken (FarEnds::more).
    pub more: bool,
}

/// The options as an op's caller gave them.
pub fn read_bevel_options(opts: &Value, what: &str) -> Result<BevelOptions, SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    if matches!(opts, Value::Null | Value::Undef) {
        return refuse("give the options, at least { width }".into());
    }
    check_options(Some(opts), &["width", "segments", "profile"], "the options", what, &[], None)?;
    let opts = &*by_fields(opts);
    let Value::Obj(o) = opts else { return refuse("the options must be an object".into()) };
    let width = match o.get("width") {
        Some(Value::Num(w)) if w.is_finite() && *w > 0.0 => *w,
        w => return refuse(format!("width must be a number of feet above 0, got {}", quoted(w))),
    };
    let profile = match o.get("profile") {
        None | Some(Value::Null | Value::Undef) => None,
        Some(p) => match if let Value::Str(s) = p { BevelOptionsProfile::from_name(s) } else { None } {
            None => return refuse(format!("profile must be 'round' or 'chamfer', got {}", quoted(Some(p)))),
            p => p,
        },
    };
    let segments = match o.get("segments") {
        None | Some(Value::Undef) => None,
        Some(Value::Num(s)) => Some(*s),
        s => return refuse(format!("segments must be a whole number from 1 to {MAX_BEVEL_SEGMENTS}, got {}", quoted(s))),
    };
    let o = BevelOptions { width, segments, profile };
    checked(&o, what)?;
    Ok(o)
}

/// The options checked, for the bevel itself.
pub fn checked(o: &BevelOptions, what: &str) -> Result<BevelOptionsResult, SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    if !(o.width.is_finite() && o.width > 0.0) {
        return refuse(format!("width must be a number of feet above 0, got {}", quoted(Some(&Value::Num(o.width)))));
    }
    let round = o.profile != Some(BevelOptionsProfile::Chamfer);
    if let Some(s) = o.segments {
        let said = quoted(Some(&Value::Num(s)));
        if !(s.fract() == 0.0 && (1.0..=MAX_BEVEL_SEGMENTS).contains(&s)) {
            return refuse(format!("segments must be a whole number from 1 to {MAX_BEVEL_SEGMENTS}, got {said}"));
        }
        if !round && s != 1.0 {
            return refuse(format!("a chamfer is one flat band, so segments must be 1 or left out, got {said}"));
        }
    }
    Ok(BevelOptionsResult { width: o.width, segments: o.segments, round, more: false })
}

pub fn bevel_options(opts: &Value, what: &str) -> Result<BevelOptionsResult, SohError> {
    checked(&read_bevel_options(opts, what)?, what)
}

/// A flat face: its triangles (indices into the mesh), outward unit normal, and outline (welded ids, the outer loop
/// counter-clockwise seen from outside and each hole's the other way, so the face is on the left of all; none until it is known
/// to be made again). No corner is on two loops.
#[derive(Clone)]
pub struct Region {
    pub tris: Vec<u32>,
    pub n: Vec3,
    pub loop_: Vec<u32>,
    pub holes: Vec<Vec<u32>>,
    /// In-plane axes (e1, e2, n right-handed, so the outline runs counter-clockwise in them).
    pub e1: Vec3,
    pub e2: Vec3,
    /// Its triangles' corners by position, made when first asked for (keys_of).
    pub keys: OnceCell<HashMap<PosKey, u32>>,
    /// Whether it takes in nearly-flat triangles beside its flat face (soften); n, e1 and e2 are the flat face's.
    pub soft: bool,
}

impl Region {
    /// The outer loop, then the holes'.
    pub fn loops(&self) -> impl Iterator<Item = &Vec<u32>> {
        std::iter::once(&self.loop_).chain(&self.holes)
    }

    /// The loop corner v is on; the outer one for a corner on none.
    pub fn loop_with(&self, v: u32) -> &[u32] {
        self.holes.iter().find(|l| l.contains(&v)).unwrap_or(&self.loop_)
    }

    /// The outline's edges, loop by loop, each from one corner to the next.
    pub fn sides(&self) -> Vec<(u32, u32)> {
        self.loops().flat_map(|l| (0..l.len()).map(|k| (l[k], l[(k + 1) % l.len()]))).collect()
    }
}

/// For loops of these many corners, numbered one after the other: each corner's next in its loop.
pub fn next_in_loops(counts: impl IntoIterator<Item = usize>) -> Vec<usize> {
    let mut out = vec![];
    for n in counts {
        let first = out.len();
        out.extend((0..n).map(|k| first + (k + 1) % n));
    }
    out
}

/// A bevelled edge, with what doesn't depend on the width.
#[derive(Clone)]
pub struct Edge {
    pub a: u32,
    pub b: u32,
    /// The corners from a to b, both included: more than two where several edges in line make one span.
    pub path: Vec<u32>,
    /// Unit, a to b.
    pub u: Vec3,
    /// The first triangle edge_uses gives (the strip takes its attributes) and the regions on its side (r1) and the other (r2).
    pub t1: u32,
    pub r1: usize,
    pub r2: usize,
    /// Unit directions square to the edge, in each face, pointing into it.
    pub i1: Vec3,
    pub i2: Vec3,
    /// How far the faces bend across the edge, radians.
    pub bend: f64,
}

impl Edge {
    /// Its unit direction leaving its end v.
    pub fn away(&self, v: u32) -> Vec3 {
        if self.a == v { self.u } else { scale(&self.u, -1.0) }
    }

    /// Its direction into region r.
    pub fn into(&self, r: usize) -> Vec3 {
        if self.r1 == r { self.i1 } else { self.i2 }
    }

    /// The next corner along it from its end v.
    pub fn next(&self, v: u32) -> u32 {
        if self.a == v { self.path[1] } else { self.path[self.path.len() - 2] }
    }

    pub fn beside(&self, r: usize) -> bool {
        self.r1 == r || self.r2 == r
    }
}

/// How far the faces bend across the edge, radians.
/// bend: number;
/// }
///
///
#[derive(Clone)]
pub struct Joint {
    pub v: u32,
    pub edges: Vec<usize>,
    /// The plane the strips end in: through the vertex, with this unit normal.
    pub plane: Vec3,
    /// A chain whose turn is gentle enough for its strips' normals to be averaged across it (round only).
    pub smooth: bool,
    pub notch: Option<JointNotch>,
    /// A lone end at a corner of four faces or more: how it is closed. `plane` is then the cap's outward normal.
    pub cap: Option<JointCap>,
    /// A corner of four beveled edges or more, or of three with plain ones between: what lies between each and the next, going round.
    pub ring: Option<Vec<Sector>>,
}

/// What lies between two beveled edges next to each other round a corner: one face beside both, or faces with plain edges between.
#[derive(Clone)]
pub struct Sector {
    /// The beveled edges it begins and ends at, as indices into edges.
    pub from: usize,
    pub to: usize,
    /// The faces, from the first edge's to the second's.
    pub fan: Vec<usize>,
    /// The plain edges between them: each one's next corner, and the unit direction to it.
    pub next: Vec<u32>,
    pub dir: Vec<Vec3>,
    /// How far along the first plain edge the first face's cut line meets it, and along the last the last face's, per foot of width.
    pub ke: f64,
    pub kf: f64,
}

/// A lone end at a corner of four faces or more (ENDS.md): the strip ends on the plane of the two plain edges beside the
/// bevelled one, closed by a flat face, the cap. In each pair the first is at the edge's r1, the second at its r2.
#[derive(Clone)]
pub struct JointCap {
    /// The faces across the two plain edges: each keeps the corner and gets the strip's point on its side.
    pub faces: [usize; 2],
    /// The two plain edges' next corners, and the unit directions to them.
    pub next: [u32; 2],
    pub dir: [Vec3; 2],
    /// How far along each the cut line beside it meets it, per foot of width.
    pub per: [f64; 2],
    /// All faces from the first to the second: the cap may run into none of them.
    pub past: Vec<usize>,
    /// Whether the crease goes on past the corner between the same two faces, so that the cap stands square across it and both keep
    /// the corner. `faces`, `next` and `dir` are then the two faces themselves, the corner and the ways into them.
    pub on: bool,
}

/// Whether a bevel may end at a corner of four faces or more, and whether one that may not has met such an end (checks.rs, make).
pub struct FarEnds {
    /// Whether corners of more edges (Joint::ring) and ends on an open rim are taken: only where every other way was refused.
    pub more: bool,
    pub allow: bool,
    pub met: Cell<bool>,
}

/// end: number;
/// A chain whose turn is gentle enough for its strips' normals to be averaged across it (round only).
/// smooth: boolean;
///
/// A chain corner where the strips may not share a mitred end (a notch, or with plain faces between, a fan): the
/// face between the two edges (top), the faces round
/// the rest of the corner in order from edges[0]'s other face to edges[1]'s (fan: two at a corner of three faces,
/// more where plain faces lie between), the plain edges between them (each one's next corner and the unit direction
/// to it, fan.length - 1 of them), and how far along the first plain edge edges[0]'s face's cut line meets it, and
/// along the last edges[1]'s, per foot of width. `reach`: how far along each plain edge a strip's end may lie, short
/// of its first corner the faces' cut can't pass (on the first and last, corners on a straight run of it that no
/// other face uses and no strip ends at are passed, as a border point slides past them; on the others, its next).
/// A fan's other plain edges get their points in build.
#[derive(Clone)]
pub struct JointNotch {
    pub top: usize,
    pub fan: Vec<usize>,
    pub next: Vec<u32>,
    pub dir: Vec<Vec3>,
    pub ke: f64,
    pub kf: f64,
    pub reach: Vec<f64>,
}

#[derive(Clone)]
pub struct Plan {
    pub m: Arc<HullMesh>,
    pub edges: Vec<Edge>,
    pub regions: Vec<Region>,
    /// Each triangle's region; one that no one asked for has none.
    pub region_of: Vec<Option<usize>>,
    /// In a soft region, which of its flat parts each triangle is in (soften); 0 elsewhere.
    pub facet_of: Vec<u32>,
    /// Whether any face was grown over the triangles beside it (soften).
    pub softened: bool,
    /// The joints, by vertex.
    pub joints: JsMap<u32, Joint>,
    /// Corners inside a span (straight_spans): the strip runs on past them, and the cut takes them away.
    pub through: Vec<u32>,
    /// The regions made again, ascending.
    pub touched: Vec<usize>,
    /// The flat faces of several triangles, by group; none for a plan that goes by triangles alone.
    pub faces: HashMap<u32, FlatFace>,
    /// Which triangles are two halves of a four-sided face (quad_pairs), found on first need (`half`); none for a plan that goes by
    /// triangles alone.
    pub pairs: OnceCell<JsMap<u32, u32>>,
    /// The bevelled edges by their two corners, as indices into edges.
    pub bevelled: JsMap<(u32, u32), usize>,
    pub uses: Arc<EdgeUses>,
    /// The triangles round each corner.
    pub around: Arc<HashMap<u32, Vec<u32>>>,
}

impl Plan {
    pub fn pos(&self, v: u32) -> &Vec3 {
        &self.m.pos[v as usize]
    }

    /// Whether region r keeps corner v though a bevelled edge ends there: the faces past a cap do, and all where the crease goes on.
    pub fn keeps(&self, v: u32, r: usize) -> bool {
        self.joints.get(&v).is_some_and(|j| j.cap.as_ref().is_some_and(|c| c.on || !self.edges[j.edges[0]].beside(r)))
    }

    /// The triangles on an edge.
    pub fn on(&self, key: (u32, u32)) -> &[u32] {
        self.uses.get(&key).map_or(&[], |l| l)
    }

    /// The triangles round a corner.
    pub fn round(&self, v: u32) -> &[u32] {
        self.around.get(&v).map_or(&[], |l| l)
    }

    pub fn region(&self, t: u32) -> Option<usize> {
        self.region_of[t as usize]
    }

    /// The other half of the four-sided face a triangle is of, where the two are cut as one: in one region and flat part, and
    /// their corners tell the same where they meet.
    pub fn half(&self, t: u32) -> Option<u32> {
        let j = *self.pairs.get_or_init(|| quad_pairs(&self.m)).get(&t)?;
        let (a, b) = (&self.m.tris[t as usize], &self.m.tris[j as usize]);
        let alike = a.v.iter().zip(&a.c).all(|(v, c)| b.v.iter().zip(&b.c).all(|(w, d)| v != w || same_corner_data(c, d)));
        (alike && self.region(j) == self.region(t) && self.facet_of[j as usize] == self.facet_of[t as usize]).then_some(j)
    }
}

/// Vector n turned as unit vector a turns to reach unit vector b (the shortest way round).
pub fn turned(n: &Vec3, a: &Vec3, b: &Vec3) -> Vec3 {
    let axis = cross(a, b);
    let s = len(&axis);
    if !(s > 1e-12) {
        return *n;
    }
    let k = scale(&axis, 1.0 / s);
    let c = dot(a, b);
    add(&add(&scale(n, c), &scale(&cross(&k, n), s)), &scale(&k, dot(&k, n) * (1.0 - c)))
}

/// A place in a region's plane.
pub fn flat_of(reg: &Region, p: &Vec3) -> Vec2 {
    [dot(p, &reg.e1), dot(p, &reg.e2)]
}

impl FromValue for BevelOptions {
    /// With the argument's place for the edit's name: an op that names its part calls read_bevel_options.
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        read_bevel_options(v, place)
    }
}
