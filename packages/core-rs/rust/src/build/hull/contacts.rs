// SPDX-License-Identifier: MIT
//! Where two closed solids meet, the first part of the solid cut (build/hull/contacts.ts). `a` is called the target and
//! `b` the cutter in refusals. Triangle pairs come from a TriGrid, each box grown by SNAP_FT, and are counted against
//! MAX_CUT_PAIRS before any is tested. Then, in this order:
//! 0. a corner between FUZZ and SNAP_FT from the other solid is moved onto it, and the pairs are taken again;
//! 1. every corner is now within FUZZ of the other solid (a contact point) or at least SNAP_FT from it, or is refused;
//! 2. edges within FUZZ of each other meet at one point; near-parallel faces in the band are noted as possible walls;
//! 3. each edge and triangle across the solids is asked once whether it crosses; no crossing may be by a corner;
//! 4. each pair of triangles gets the segment between the points on both, and coplanar pairs each other's edges;
//! 5. a noted wall is refused unless a seam between the flat faces holding the two triangles closes it everywhere.

use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{check_closed_solid, closest_on_tri, edge_crossing, edge_uses, plane_axes, segment_distance, to_mesh, EdgeUses, HullMesh, Tri, TriGrid, SNAP_FT};
use crate::format::errors::SohError;
use crate::format::units::FEET_PER_METER;
use crate::geometry::rasterise::{tri_collapsed, tri_normal, FUZZ};
use crate::given::Which;
use crate::js::jsmath;
use crate::js::jsnum::{js_max, js_min, to_fixed, to_locale_en_us};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{area_twice, cross, distance, dot, length, lerp, lerp_weighted, mid, sub, unit_div, Vec2, Vec3};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The most triangle pairs (one from each solid, boxes within SNAP_FT) a cut tests; past it the cut is refused untested.
pub const MAX_CUT_PAIRS: usize = 2_000_000;
/// Two faces in the band whose normals are within this many degrees of parallel make a thin wall.
const PARALLEL_DEG: f64 = 10.0;
/// A wall's flat face takes in triangles joined edge to edge whose normals are within this many degrees of its own.
const JOIN_DEG: f64 = 20.0;
/// The least angle, in degrees, a wall's gap is taken to close at toward a seam.
const MIN_CLOSE_DEG: f64 = 1.0;
/// How many times a triangle of a wall's thin part is cut in four while its corners are within reach of different seams.
const WALL_DEPTH: u32 = 6;
/// How many times the solids take turns moving their corners in the band before what is left is refused.
const SNAP_ROUNDS: u32 = 32;
const MOVE: &str = "move the cutter about 6 mm";

struct Limits {
    cos_parallel: f64,
    cos_join: f64,
    tan_min_close: f64,
}

fn limits() -> &'static Limits {
    static L: OnceLock<Limits> = OnceLock::new();
    let rad = |deg: f64| (deg * std::f64::consts::PI) / 180.0;
    L.get_or_init(|| Limits { cos_parallel: jsmath::cos(rad(PARALLEL_DEG)), cos_join: jsmath::cos(rad(JOIN_DEG)), tan_min_close: jsmath::tan(rad(MIN_CLOSE_DEG)) })
}

named! {
    /// How the two solids sit round a line where they only meet along an edge (of each, or of one lying in the other's face): each solid fills a wedge round the line, and `interleaved` wedges each hold one face of the other (a crossing along the line), `aInB` has a's wedge inside b's, `bInA` b's inside a's, and `apart` neither holds the other's.
    pub enum WedgeRelation {
        Apart = "apart",
        Interleaved = "interleaved",
        AInB = "aInB",
        BInA = "bInA",
    }
}

/// Where two solids meet. `points` are the contact points, each worked out once from its key. `segs` are the pieces of the seam on each triangle, each end an index into `points`, the lower first; one along a line where the solids meet edge to edge or edge to face carries `wedge`.
#[derive(Clone)]
pub struct Contacts {
    /// The meshes, as moved.
    pub a: HullMesh,
    pub b: HullMesh,
    pub points: Vec<ContactsPoint>,
    pub segs: Vec<ContactsSeg>,
    /// The overlapping coplanar triangle pairs, `same` when they face the same way.
    pub coplanar: Vec<ContactsCoplanar>,
    /// How many corners of each solid were moved onto the other, before any crossing was found (see contacts).
    pub snapped: ContactsSnapped,
}

#[derive(Clone)]
pub struct ContactsPoint {
    pub key: PointKey,
    pub pos: Vec3,
}

/// What made a contact point: a corner of one solid (its welded id), an edge of one solid crossing a triangle of the other (the edge as welded ids, lower first; `tri` an index in the other solid's `tris`), or an edge of each meeting (each as welded ids, lower first).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PointKey {
    Corner { of: Which, id: u32 },
    EdgeTri { of: Which, edge: [u32; 2], tri: u32 },
    EdgeEdge { a: [u32; 2], b: [u32; 2] },
}

#[derive(Clone)]
pub struct ContactsSeg {
    pub tri: ContactsSegTri,
    pub p: u32,
    pub q: u32,
    pub wedge: Option<WedgeRelation>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct ContactsSegTri {
    pub of: Which,
    pub i: u32,
}

#[derive(Clone)]
pub struct ContactsCoplanar {
    pub a: u32,
    pub b: u32,
    pub same: bool,
}

#[derive(Clone)]
pub struct ContactsSnapped {
    pub a: f64,
    pub b: f64,
}

/// The other of the two solids.
pub(crate) const fn other(s: Which) -> Which {
    match s {
        Which::A => Which::B,
        Which::B => Which::A,
    }
}

const fn name(s: Which) -> &'static str {
    match s {
        Which::A => "the target",
        Which::B => "the cutter",
    }
}

/// A distance in feet as a person reads it, in metric.
pub(crate) fn metric(ft: f64) -> String {
    let m = ft / FEET_PER_METER;
    if m < 0.01 {
        return format!("{} mm", to_fixed(m * 1000.0, 1));
    }
    if m < 1.0 {
        return format!("{} cm", to_fixed(m * 100.0, 1));
    }
    format!("{} m", to_fixed(m, 2))
}

/// The distance from p to segment a-b.
fn to_seg(p: &Vec3, a: &Vec3, b: &Vec3) -> f64 {
    segment_distance(p, p, a, b).d
}

/// An edge as welded ids, lower first.
type Edge = [u32; 2];
/// A triangle's edges, but none between two corners welded together.
pub(crate) fn edges_of(v: [u32; 3]) -> impl Iterator<Item = Edge> + Clone {
    (0..3).filter_map(move |k| {
        let (x, y) = (v[k], v[(k + 1) % 3]);
        (x != y).then_some(if x < y { [x, y] } else { [y, x] })
    })
}

/// A solid as the cut reads it: its mesh, each triangle's corners (as stored), plane and whether it has area.
struct Solid {
    m: HullMesh,
    shape: SolidShape,
    uses: EdgeUses,
}

/// A mesh's triangles as positions, with their planes, whether each has area, and the grid over them.
struct SolidShape {
    tri: Vec<Tri>,
    n: Vec<Vec3>,
    ok: Vec<bool>,
    grid: TriGrid,
}

impl Solid {
    fn of(faces: &Arc<Mesh>) -> Solid {
        let m = to_mesh(faces);
        Solid { shape: SolidShape::of(&m), uses: edge_uses(&m), m }
    }

    fn v(&self, i: u32) -> [u32; 3] {
        self.m.tris[i as usize].v
    }

    fn pos(&self, id: u32) -> &Vec3 {
        &self.m.pos[id as usize]
    }

    fn tri(&self, i: u32) -> &Tri {
        &self.shape.tri[i as usize]
    }

    fn n(&self, i: u32) -> &Vec3 {
        &self.shape.n[i as usize]
    }

    fn ok(&self, i: u32) -> bool {
        self.shape.ok[i as usize]
    }

    /// The triangles at an edge.
    fn at_edge(&self, e: Edge) -> &[u32] {
        self.uses.get(&(e[0], e[1])).map_or(&[], |l| l)
    }

    /// How far x is over triangle t's plane.
    fn height(&self, t: u32, x: &Vec3) -> f64 {
        dot(self.n(t), &sub(x, &self.tri(t)[0]))
    }
}

impl SolidShape {
    fn of(m: &HullMesh) -> SolidShape {
        let tri: Vec<Tri> = m.tris.iter().map(|t| t.v.map(|v| m.pos[v as usize])).collect();
        let ok: Vec<bool> = tri.iter().zip(&m.tris).map(|(t, s)| s.v[0] != s.v[1] && s.v[1] != s.v[2] && s.v[2] != s.v[0] && length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) > 0.0).collect();
        // The game's front normal: outward on a solid wound as the game winds.
        let n = tri.iter().zip(&ok).map(|(t, ok)| if *ok { tri_normal(t) } else { [0.0; 3] }).collect();
        let grid = TriGrid::new(&tri);
        SolidShape { tri, n, ok, grid }
    }
}

struct Nearest {
    d_surf: f64,
    q: Vec3,
    d_corner: f64,
    /// Set wherever `d_corner` is finite.
    corner: u32,
    tris: HashSet<u32>,
}

/// The nearest corner and the nearest point of solid Y's surface to p, among Y's triangles within SNAP_FT of p.
fn nearest_on(sy: &Solid, p: &Vec3) -> Nearest {
    let [lo, hi] = box_grown(&[*p], SNAP_FT);
    let mut r = Nearest { d_surf: f64::INFINITY, q: *p, d_corner: f64::INFINITY, corner: 0, tris: HashSet::new() };
    for j in sy.shape.grid.near(&lo, &hi) {
        if !sy.ok(j) {
            continue;
        }
        let c = closest_on_tri(p, sy.tri(j));
        let d = distance(&c, p);
        if d < r.d_surf {
            r.d_surf = d;
            r.q = c;
        }
        if d <= FUZZ {
            r.tris.insert(j);
        }
        for w in sy.v(j) {
            let dc = distance(sy.pos(w), p);
            if dc < r.d_corner || (dc == r.d_corner && w < r.corner) {
                r.d_corner = dc;
                r.corner = w;
            }
        }
    }
    r
}

/// Where a near-miss within SNAP_FT stopped `contacts`: how far to translate the cutter (`b`) so the offending feature lands cleanly on the corner or surface.
/// For a thin wall (`wall`), or a touch along a line (`dist` 0 too), the translation takes the cutter off it instead, until it is WALL_FT thick.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NearMiss {
    pub snap: Vec3,
    pub dist: f64,
    pub wall: bool,
}

/// How thick a wall is left where the cutter is moved off one that is too thin: a little over SNAP_FT.
pub(crate) const WALL_FT: f64 = 1.05 * SNAP_FT;

/// Whether the trouble at `p` (`d` its distance) is taken before the one at `q`: the nearer first, and of two as near one by its place, the
/// same for a cutter and its mirror image across the ship, whatever order their corners are stored in.
pub(crate) fn taken_first((d, p): (f64, &Vec3), (e, q): (f64, &Vec3)) -> bool {
    let by = [e - d, p[1] - q[1], p[2] - q[2], p[0].abs() - q[0].abs()];
    by.into_iter().find(|x| x.abs() > 1e-7).is_some_and(|x| x > 0.0)
}

/// The near misses found in one look, of which the first by `taken_first` is told.
#[derive(Default)]
struct Misses(Option<(SohError, NearMiss, Vec3)>);

impl Misses {
    fn offer(&mut self, at: &Vec3, snap: Vec3, dist: f64, err: impl FnOnce() -> SohError) {
        if self.0.as_ref().is_none_or(|(_, m, p)| taken_first((dist, at), (m.dist, p))) {
            self.0 = Some((err(), NearMiss { snap, dist, wall: false }, *at));
        }
    }

    fn told(self) -> Result<(), ContactError> {
        self.0.map_or(Ok(()), |(err, miss, _)| Err(ContactError::NearMiss { err, miss }))
    }
}

/// A refusal from `contacts_or_near_miss`: either a vertex/corner proximity near-miss within SNAP_FT that a tiny cutter shift may resolve, or any other refusal.
pub(crate) enum ContactError {
    NearMiss { err: SohError, miss: NearMiss },
    Other(SohError),
}

impl ContactError {
    pub(crate) fn into_error(self) -> SohError {
        match self {
            ContactError::NearMiss { err, .. } | ContactError::Other(err) => err,
        }
    }
}

impl From<SohError> for ContactError {
    fn from(err: SohError) -> Self {
        ContactError::Other(err)
    }
}

struct Snap {
    q: Vec3,
    d: f64,
    on_corner: Option<u32>,
}

/// Moves every corner of either solid lying between FUZZ and SNAP_FT from the other onto it: onto the other's corner when one is within SNAP_FT, else onto the nearest point of its surface. The target's corners go first, then the cutter's, measured against the target as moved. A moved corner moves the triangles using it, which can take a corner of the other solid off it again; so the solids take turns, each looking again only at its corners near the other's moved triangles, until nothing moves or SNAP_ROUNDS turns are used. Refuses a move that would turn a triangle of the moved solid over or lay it flat. Gives how many corners of each solid moved.
fn snap_band(s: &mut [Solid; 2], what: &str) -> Result<ContactsSnapped, ContactError> {
    let mut moved: [HashSet<u32>; 2] = Default::default();
    // The corners of each solid to look at in its next turn; None for all of them.
    let mut dirty: [Option<BTreeSet<u32>>; 2] = [None, None];
    for _ in 0..SNAP_ROUNDS {
        let mut any = false;
        for x in [Which::A, Which::B] {
            let y = other(x);
            let (sx, sy) = (&s[x as usize], &s[y as usize]);
            let look: Vec<u32> = match dirty[x as usize].replace(BTreeSet::new()) {
                Some(l) => l.into_iter().collect(),
                None => (0..sx.m.pos.len() as u32).collect(),
            };
            let mut to: JsMap<u32, Snap> = JsMap::new();
            for v in look {
                let r = nearest_on(sy, sx.pos(v));
                if r.d_corner > FUZZ && r.d_corner < SNAP_FT {
                    to.set(v, Snap { q: *sy.pos(r.corner), d: r.d_corner, on_corner: Some(r.corner) });
                } else if r.d_surf > FUZZ && r.d_surf < SNAP_FT {
                    to.set(v, Snap { q: r.q, d: r.d_surf, on_corner: None });
                }
            }
            if to.is_empty() {
                continue;
            }
            any = true;
            let mut misses = Misses::default();
            for t in &sx.m.tris {
                let Some(k) = t.v.into_iter().find(|v| to.has(v)) else { continue };
                let old: Tri = t.v.map(|v| *sx.pos(v));
                let was = cross(&sub(&old[1], &old[0]), &sub(&old[2], &old[0]));
                // `partial_cmp` keeps JavaScript's !(x > 0) for a NaN, here and below.
                if length(&was).partial_cmp(&0.0) != Some(Ordering::Greater) || tri_collapsed(&old) {
                    continue;
                }
                let tri: Tri = t.v.map(|v| to.get(&v).map_or(*sx.pos(v), |s| s.q));
                let flat = tri_collapsed(&tri);
                if flat || dot(&cross(&sub(&tri[1], &tri[0]), &sub(&tri[2], &tri[0])), &was).partial_cmp(&0.0) != Some(Ordering::Greater) {
                    let Some(snap) = to.get(&k) else { continue };
                    let onto = match snap.on_corner {
                        Some(c) => format!("a corner of {} at {}", name(y), point_text(sy.pos(c))),
                        None => format!("{}'s surface", name(y)),
                    };
                    let place = if snap.on_corner.is_some() { "that corner" } else { "the surface" };
                    let does = if flat { format!("lay a face of {} flat", name(x)) } else { format!("turn a face of {} over", name(x)) };
                    let shift = if x == Which::A { sub(sx.pos(k), &snap.q) } else { sub(&snap.q, sx.pos(k)) };
                    misses.offer(sx.pos(k), shift, snap.d, || {
                        SohError::new(format!(
                            "{what}: a corner of {} at {} is {} from {onto}, and moving it onto {place} would {does}; {MOVE}",
                            name(x),
                            point_text(sx.pos(k)),
                            metric(snap.d)
                        ))
                    });
                }
            }
            misses.told()?;
            let sx = &mut s[x as usize];
            for (v, snap) in to.iter() {
                sx.m.pos[*v as usize] = snap.q;
                moved[x as usize].insert(*v);
            }
            sx.shape = SolidShape::of(&sx.m);
            // The other solid's corners near a moved triangle look again in its next turn (all of them, before its first).
            let Some(again) = &mut dirty[y as usize] else { continue };
            let (sx, sy) = (&s[x as usize], &s[y as usize]);
            for (i, t) in sx.m.tris.iter().enumerate() {
                if !t.v.iter().any(|v| to.has(v)) {
                    continue;
                }
                let [lo, hi] = box_grown(sx.tri(i as u32), SNAP_FT);
                for j in sy.shape.grid.near(&lo, &hi) {
                    again.extend(sy.v(j));
                }
            }
        }
        if !any {
            break;
        }
    }
    Ok(ContactsSnapped { a: moved[0].len() as f64, b: moved[1].len() as f64 })
}

/// The box of some points grown by `r`: its low and high corner.
fn box_grown(ps: &[Vec3], r: f64) -> [Vec3; 2] {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in ps {
        for k in 0..3 {
            lo[k] = js_min(lo[k], p[k] - r);
            hi[k] = js_max(hi[k], p[k] + r);
        }
    }
    [lo, hi]
}

/// The candidate pairs, counted before any is tested.
fn near_pairs(s: &[Solid; 2], what: &str) -> Result<Vec<(u32, u32)>, SohError> {
    let mut out = vec![];
    for (i, t) in s[0].shape.tri.iter().enumerate() {
        let [lo, hi] = box_grown(t, SNAP_FT);
        let near = s[1].shape.grid.near(&lo, &hi);
        if out.len() + near.len() > MAX_CUT_PAIRS {
            return Err(SohError::new(format!(
                "{what}: the two shapes have more than {} pairs of triangles close enough to test; use fewer triangles on the target or the cutter where they meet",
                to_locale_en_us(MAX_CUT_PAIRS as f64, 0, 0)
            )));
        }
        out.extend(near.into_iter().map(|j| (i as u32, j)));
    }
    Ok(out)
}

/// The contact points, each worked out once from its key.
#[derive(Default)]
struct Points {
    list: Vec<ContactsPoint>,
    by_key: HashMap<PointKey, u32>,
}

impl Points {
    fn of(&mut self, key: PointKey, pos: impl FnOnce() -> Vec3) -> u32 {
        *self.by_key.entry(key).or_insert_with(|| {
            self.list.push(ContactsPoint { key, pos: pos() });
            self.list.len() as u32 - 1
        })
    }

    fn pos(&self, i: u32) -> &Vec3 {
        &self.list[i as usize].pos
    }
}

/// What an edge of one solid meets, as steps 2 and 3 find it.
struct Meetings<'a> {
    s: &'a [Solid; 2],
    points: Points,
    /// Edge-edge points, by the edge of a and the edge of b.
    ee: HashMap<(Edge, Edge), u32>,
    /// For each edge of each solid, the other's edges it meets at an edge-edge point.
    meets: [HashMap<Edge, HashSet<Edge>>; 2],
    /// Crossing points by the edge's side, the edge and the other's triangle.
    crossings: HashMap<(Which, Edge, u32), Option<u32>>,
}

impl Meetings<'_> {
    fn crossing(&mut self, x: Which, e: Edge, u: u32) -> Option<u32> {
        if let Some(got) = self.crossings.get(&(x, e, u)) {
            return *got;
        }
        let (sx, sy) = (&self.s[x as usize], &self.s[other(x) as usize]);
        let met = self.meets[x as usize].get(&e).is_some_and(|met| edges_of(sy.v(u)).any(|f| met.contains(&f)));
        let mut idx = None;
        if !met {
            let (e0, e1) = (sx.pos(e[0]), sx.pos(e[1]));
            if let Some(r) = edge_crossing(e0, e1, sy.tri(u)) {
                idx = Some(self.points.of(PointKey::EdgeTri { of: x, edge: e, tri: u }, || lerp_weighted(e0, e1, r.t)));
            }
        }
        self.crossings.insert((x, e, u), idx);
        idx
    }
}

/// Segments, each triangle's once.
#[derive(Default)]
struct Segs {
    list: Vec<ContactsSeg>,
    seen: HashMap<(ContactsSegTri, u32, u32), usize>,
}

impl Segs {
    fn add(&mut self, of: Which, i: u32, p: u32, q: u32, wedge: Option<WedgeRelation>) {
        let (x, y) = if p < q { (p, q) } else { (q, p) };
        let tri = ContactsSegTri { of, i };
        if let Some(got) = self.seen.get(&(tri, x, y)) {
            let had = &mut self.list[*got].wedge;
            *had = had.or(wedge);
            return;
        }
        self.seen.insert((tri, x, y), self.list.len());
        self.list.push(ContactsSeg { tri, p: x, q: y, wedge });
    }
}

/// Where two closed solids, `a` (the target) and `b` (the cutter), meet: their contact points, each keyed by what made it, the segments each triangle gets, and the coplanar triangle pairs. Corners of either solid within SNAP_FT of the other are first moved onto it (`snapped`). Refuses, with `what` first, when either isn't a closed solid wound outward, past MAX_CUT_PAIRS, when moving a corner would turn a face over, for a near touch in the band (a new point by a corner, or near-parallel faces making a thin wall), and where the shapes only touch along a line or four faces would meet.
pub fn contacts(a: &Arc<Mesh>, b: &Arc<Mesh>, what: &str) -> Result<Contacts, SohError> {
    contacts_or_near_miss(a, b, what).map_err(ContactError::into_error)
}

/// Like `contacts`, but distinguishes corner-proximity near-misses within SNAP_FT so callers such as `boolean_faces` can retry with a tiny deterministic micro-snap/nudge.
pub(crate) fn contacts_or_near_miss(a: &Arc<Mesh>, b: &Arc<Mesh>, what: &str) -> Result<Contacts, ContactError> {
    check_closed_solid(what, a, name(Which::A))?;
    check_closed_solid(what, b, name(Which::B))?;
    let mut s = [Solid::of(a), Solid::of(b)];

    let mut pairs = near_pairs(&s, what)?;
    // ---- 0. corners in the band moved onto the other solid; the pairs are taken again if any moved
    let snapped = snap_band(&mut s, what)?;
    if snapped.a != 0.0 || snapped.b != 0.0 {
        pairs = near_pairs(&s, what)?;
    }
    let s = s;
    let [sa, sb] = &s;
    let both_ok = |i: u32, j: u32| sa.ok(i) && sb.ok(j);
    let mut meet = Meetings { s: &s, points: Points::default(), ee: HashMap::new(), meets: Default::default(), crossings: HashMap::new() };

    // ---- 1. the band on corners
    // For each solid, its corners lying on the other: the point and the other's triangles within FUZZ.
    let mut on: [HashMap<u32, (u32, HashSet<u32>)>; 2] = Default::default();
    let mut misses = Misses::default();
    for x in [Which::A, Which::B] {
        let y = other(x);
        let (sx, sy) = (&s[x as usize], &s[y as usize]);
        for (v, p) in sx.m.pos.iter().enumerate() {
            // After the moves in step 0 a corner is in the band only if the solids kept moving each other's corners.
            let r = nearest_on(sy, p);
            if r.d_corner > FUZZ && r.d_corner < SNAP_FT {
                let shift = if x == Which::A { sub(p, sy.pos(r.corner)) } else { sub(sy.pos(r.corner), p) };
                misses.offer(p, shift, r.d_corner, || {
                    SohError::new(format!(
                        "{what}: a corner of {} at {} is {} from a corner of {} at {}, too close to cut cleanly; {MOVE}",
                        name(x),
                        point_text(p),
                        metric(r.d_corner),
                        name(y),
                        point_text(sy.pos(r.corner))
                    ))
                });
                continue;
            }
            if r.d_surf > FUZZ && r.d_surf < SNAP_FT {
                let shift = if x == Which::A { sub(p, &r.q) } else { sub(&r.q, p) };
                misses.offer(p, shift, r.d_surf, || SohError::new(format!("{what}: a corner of {} at {} is {} from {}'s surface, too close to cut cleanly; {MOVE}", name(x), point_text(p), metric(r.d_surf), name(y))));
                continue;
            }
            if r.d_surf > FUZZ {
                continue;
            }
            // A corner of b on a corner of a is a's corner's point; a's corners come first.
            let (of, id) = if r.d_corner <= FUZZ && x == Which::B { (Which::A, r.corner) } else { (x, v as u32) };
            let point = meet.points.of(PointKey::Corner { of, id }, || *s[of as usize].pos(id));
            on[x as usize].insert(v as u32, (point, r.tris));
        }
    }
    misses.told()?;

    // ---- 2. edge pairs across the solids
    let mut seen_ee: HashSet<(Edge, Edge)> = HashSet::new();
    for &(i, j) in &pairs {
        if !both_ok(i, j) {
            continue;
        }
        for ea in edges_of(sa.v(i)) {
            for eb in edges_of(sb.v(j)) {
                if !seen_ee.insert((ea, eb)) {
                    continue;
                }
                let (a0, a1, b0, b1) = (sa.pos(ea[0]), sa.pos(ea[1]), sb.pos(eb[0]), sb.pos(eb[1]));
                let r = segment_distance(a0, a1, b0, b1);
                // Edges in the band (FUZZ to SNAP_FT), skew or near-parallel, go on: a sliver they leave is the boolean's to repair.
                if r.d <= FUZZ {
                    if to_seg(a0, b0, b1) <= FUZZ || to_seg(a1, b0, b1) <= FUZZ || to_seg(b0, a0, a1) <= FUZZ || to_seg(b1, a0, a1) <= FUZZ {
                        continue;
                    }
                    let idx = meet.points.of(PointKey::EdgeEdge { a: ea, b: eb }, || mid(&lerp(a0, a1, r.s), &lerp(b0, b1, r.t)));
                    meet.ee.insert((ea, eb), idx);
                    meet.meets[0].entry(ea).or_default().insert(eb);
                    meet.meets[1].entry(eb).or_default().insert(ea);
                }
            }
        }
    }
    drop(seen_ee);

    // ---- 2b. near-parallel faces in the band: a thin wall or a graze, judged once the seam is known (after step 4)
    let mut walls: Vec<Wall> = vec![];
    for &(i, j) in &pairs {
        if both_ok(i, j) {
            walls.extend(thin_wall(sa, i, sb, j));
        }
    }

    // ---- 3. crossings, each (edge, triangle) pair decided once
    for &(i, j) in &pairs {
        for e in edges_of(sa.v(i)) {
            meet.crossing(Which::A, e, j);
        }
        for f in edges_of(sb.v(j)) {
            meet.crossing(Which::B, f, i);
        }
    }

    // Any new point within SNAP_FT of a corner of either solid is refused; corners sit in cells SNAP_FT wide.
    let cell = |p: &Vec3| p.map(|x| (x / SNAP_FT).floor() as i64);
    let mut cells: HashMap<[i64; 3], Vec<(Which, &Vec3)>> = HashMap::new();
    for x in [Which::A, Which::B] {
        for p in &s[x as usize].m.pos {
            cells.entry(cell(p)).or_default().push((x, p));
        }
    }
    let mut misses = Misses::default();
    for pt in &meet.points.list {
        if matches!(pt.key, PointKey::Corner { .. }) {
            continue;
        }
        let mut best: Option<(Which, &Vec3)> = None;
        let mut bd = f64::INFINITY;
        let c = cell(&pt.pos);
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    for c in cells.get(&[c[0] + x, c[1] + y, c[2] + z]).into_iter().flatten() {
                        let d = distance(c.1, &pt.pos);
                        if d < bd {
                            bd = d;
                            best = Some(*c);
                        }
                    }
                }
            }
        }
        if let Some((side, p)) = best.filter(|_| bd < SNAP_FT) {
            let shift = if side == Which::A { sub(p, &pt.pos) } else { sub(&pt.pos, p) };
            misses.offer(&pt.pos, shift, bd, || SohError::new(format!("{what}: the cut would put a point at {}, {} from a corner of {} at {}; {MOVE}", point_text(&pt.pos), metric(bd), name(side), point_text(p))));
        }
    }
    misses.told()?;

    // ---- 4. segments and coplanar pairs
    let mut segs = Segs::default();
    let mut coplanar = vec![];
    // The triangle pairs (a, b) that got a seam segment, not coplanar, with the segment's ends.
    let mut met: Vec<[u32; 4]> = vec![];
    let lies = |x: &Solid, i: u32, y: &Solid, j: u32| y.tri(j).iter().all(|p| x.height(i, p).abs() <= FUZZ);
    // Whether corner v of X lies on triangle j of the other solid, and its point.
    let corner_on = |x: Which, v: u32, j: u32| on[x as usize].get(&v).filter(|c| c.1.contains(&j)).map(|c| c.0);
    for &(i, j) in &pairs {
        if !both_ok(i, j) {
            continue;
        }
        if lies(sa, i, sb, j) || lies(sb, j, sa, i) {
            if !overlaps(sa.tri(i), sa.n(i), sb.tri(j)) {
                continue;
            }
            coplanar.push(ContactsCoplanar { a: i, b: j, same: dot(sa.n(i), sb.n(j)) > 0.0 });
            // Each triangle gets the other's edges, clipped to it.
            for (x, t, u) in [(Which::A, i, j), (Which::B, j, i)] {
                let y = other(x);
                let (sx, sy) = (&s[x as usize], &s[y as usize]);
                for f in edges_of(sy.v(u)) {
                    let (f0, f1) = (sy.pos(f[0]), sy.pos(f[1]));
                    let mut got: Vec<u32> = f.iter().filter_map(|w| corner_on(y, *w, t)).collect();
                    got.extend(sx.v(t).into_iter().filter_map(|v| corner_on(x, v, u).filter(|_| to_seg(sx.pos(v), f0, f1) <= FUZZ)));
                    got.extend(edges_of(sx.v(t)).filter_map(|e| meet.ee.get(&if x == Which::A { (e, f) } else { (f, e) })));
                    let d = sub(f1, f0);
                    let far = |x: u32| dot(&sub(meet.points.pos(x), f0), &d);
                    got.sort_by(|x, y| far(*x).partial_cmp(&far(*y)).unwrap_or(Ordering::Equal).then(x.cmp(y)));
                    got.dedup();
                    for w in got.windows(2) {
                        segs.add(x, t, w[0], w[1], None);
                    }
                }
            }
            continue;
        }
        let mut ends: Vec<u32> = vec![];
        for e in edges_of(sa.v(i)) {
            ends.extend(meet.crossing(Which::A, e, j));
            ends.extend(edges_of(sb.v(j)).filter_map(|f| meet.ee.get(&(e, f))));
        }
        for f in edges_of(sb.v(j)) {
            ends.extend(meet.crossing(Which::B, f, i));
        }
        ends.extend(sa.v(i).into_iter().filter_map(|v| corner_on(Which::A, v, j)));
        ends.extend(sb.v(j).into_iter().filter_map(|w| corner_on(Which::B, w, i)));
        ends.sort();
        ends.dedup();
        if ends.len() < 2 {
            continue;
        }
        if ends.len() > 2 {
            return Err(ContactError::Other(SohError::new(format!("{what}: the surfaces meet at too shallow an angle near {} to cut cleanly; move or turn the cutter about 6 mm", point_text(meet.points.pos(ends[0]))))));
        }
        let (p, q) = (ends[0], ends[1]);
        let wedge = check_line(&s, i, j, meet.points.pos(p), meet.points.pos(q), what)?;
        segs.add(Which::A, i, p, q, wedge);
        segs.add(Which::B, j, p, q, wedge);
        met.push([i, j, p, q]);
    }

    // ---- 5. thin walls
    if !walls.is_empty() {
        let mut judge = WallJudge { s: &s, points: &meet.points, crossed: HashMap::new(), flats: HashMap::new(), planes: HashMap::new() };
        for [i, j, p, q] in met {
            judge.crossed.entry(i).or_default().push((j, p, q));
        }
        // Of the walls left, the one with the least gap where it is out of reach; of equal gaps, the one furthest out.
        let mut wall: Option<(Place, f64, &Wall)> = None;
        for w in &walls {
            if let Some((c, past)) = judge.open(w) {
                if wall.is_none_or(|(had, had_past, _)| c.g < had.g - FUZZ || (c.g <= had.g + FUZZ && past > had_past)) {
                    wall = Some((c, past, w));
                }
            }
        }
        if let Some((c, _, w)) = wall {
            let err = SohError::new(format!(
                "{what}: a face of the cutter runs within {PARALLEL_DEG}° of parallel to a face of the target, {} from it at {}, which would leave a thin wall or a graze between the two skins; {MOVE}",
                metric(c.g),
                point_text(&c.p)
            ));
            // Off the target's face, to the side of it the cutter's face is on.
            let way = if sa.height(w.i, &w.least.p) < 0.0 { -1.0 } else { 1.0 };
            let off = sa.n(w.i).map(|x| x * way * (WALL_FT - w.least.g));
            return Err(ContactError::NearMiss { err, miss: NearMiss { snap: off, dist: w.least.g, wall: true } });
        }
    }

    let points = meet.points.list;
    let [a, b] = s;
    Ok(Contacts { a: a.m, b: b.m, points, segs: segs.list, coplanar, snapped })
}

/// A place midway between a wall's two planes, with the distance between them there.
#[derive(Clone, Copy)]
struct Place {
    p: Vec3,
    g: f64,
}

/// The place halfway between two.
fn half(a: &Place, b: &Place) -> Place {
    Place { p: mid(&a.p, &b.p), g: (a.g + b.g) / 2.0 }
}

/// A thin wall between near-parallel triangles i of a and j of b: the place where their planes are nearest, and the corners of their overlap seen along the mean normal.
struct Wall {
    i: u32,
    j: u32,
    least: Place,
    over: Vec<Place>,
}

/// A seam segment between two flat faces, with the tangent of the angle a wall's gap closes at toward it.
struct WallSeam {
    p: Vec3,
    q: Vec3,
    tan: f64,
}

/// The tangent of the angle between two unit normals' planes.
fn tan_of(n: &Vec3, m: &Vec3) -> f64 {
    let c = js_min(1.0, dot(n, m).abs());
    (1.0 - c * c).sqrt() / c
}

/// Judges near-parallel pairs in the band. One is a wall unless the seam closes it: every place in its thin part (the overlap where the planes are under SNAP_FT apart) must lie within 2 g / tan(angle) of a seam segment between the two flat faces holding its triangles, g the gap there. The angle is the one a wall face's gap closes at toward that segment: the larger of the angle between the cutter's wall face and the target facet carrying the segment and the angle between the target's wall face and the cutter facet carrying it, never under MIN_CLOSE_DEG. The whole thin part is checked, not its corners alone, since each corner may be near a different stretch of a seam that turns.
struct WallJudge<'a> {
    s: &'a [Solid; 2],
    points: &'a Points,
    /// For each triangle of a, the triangles of b it got a seam segment with, and the segment.
    crossed: HashMap<u32, Vec<(u32, u32, u32)>>,
    flats: HashMap<(Which, u32), Rc<JsSet<u32>>>,
    planes: HashMap<(Which, u32), Rc<JsSet<u32>>>,
}

impl WallJudge<'_> {
    /// Triangle `seed` of X and those joined to it edge to edge for which `takes` holds.
    fn grown(&self, x: Which, seed: u32, takes: impl Fn(&Solid, u32) -> bool) -> Rc<JsSet<u32>> {
        let s = &self.s[x as usize];
        let mut got: JsSet<u32> = JsSet::new();
        got.add(seed);
        let mut todo = vec![seed];
        while let Some(t) = todo.pop() {
            for e in edges_of(s.v(t)) {
                for &u in s.at_edge(e) {
                    if !got.has(&u) && s.ok(u) && takes(s, u) {
                        got.add(u);
                        todo.push(u);
                    }
                }
            }
        }
        Rc::new(got)
    }

    /// The flat face holding triangle `seed` of X: it and the triangles joined to it edge to edge facing within JOIN_DEG of it.
    fn flat(&mut self, x: Which, seed: u32) -> Rc<JsSet<u32>> {
        if let Some(got) = self.flats.get(&(x, seed)) {
            return got.clone();
        }
        let got = self.grown(x, seed, |s, u| dot(s.n(u), s.n(seed)) >= limits().cos_join);
        self.flats.insert((x, seed), got.clone());
        got
    }

    /// The wall triangle `seed` of X and the triangles joined to it edge to edge lying in its own plane (every corner within FUZZ of it): the flat the wall's gap is linear over, without the 20 degree widening of `flat`.
    fn plane(&mut self, x: Which, seed: u32) -> Rc<JsSet<u32>> {
        if let Some(got) = self.planes.get(&(x, seed)) {
            return got.clone();
        }
        let got = self.grown(x, seed, |s, u| dot(s.n(u), s.n(seed)) > 0.0 && s.tri(u).iter().all(|p| s.height(seed, p).abs() <= FUZZ));
        self.planes.insert((x, seed), got.clone());
        got
    }

    /// A place in wall w's thin part that no seam closes, with how far it is past the nearest reach; None when the seam closes all of it.
    fn open(&mut self, w: &Wall) -> Option<(Place, f64)> {
        let [sa, sb] = self.s;
        let points = self.points;
        // The seam segments between the two flat faces, each with the tangent of the angle the wall's gap closes at.
        let mut seams: Vec<WallSeam> = vec![];
        let fb = self.flat(Which::B, w.j);
        let own = tan_of(sa.n(w.i), sb.n(w.j));
        for &i in self.flat(Which::A, w.i).iter() {
            for (j, p, q) in self.crossed.get(&i).cloned().unwrap_or_default() {
                if !fb.has(&j) {
                    continue;
                }
                let (p, q) = (*points.pos(p), *points.pos(q));
                // A segment on the line where the wall's own two planes meet closes the wall at the wall's own angle,
                // however small, when both facets carrying it lie in the wall triangles' own planes, joined to them
                // edge to edge. A seam reached across a groove or dip in between is not.
                let on_both = own > 0.0
                    && self.plane(Which::A, w.i).has(&i)
                    && self.plane(Which::B, w.j).has(&j)
                    && [&p, &q].iter().all(|x| sa.height(w.i, x).abs() <= FUZZ && sb.height(w.j, x).abs() <= FUZZ);
                let tan = if on_both { own } else { js_max(js_max(tan_of(sb.n(w.j), sa.n(i)), tan_of(sa.n(w.i), sb.n(j))), limits().tan_min_close) };
                seams.push(WallSeam { p, q, tan });
            }
        }
        let past = |c: &Place| seams.iter().fold(f64::INFINITY, |m, s| js_min(m, to_seg(&c.p, &s.p, &s.q) - (2.0 * c.g) / s.tan));
        // The thinnest place, the corners, the middle and the sides' midpoints; of those out of reach, the furthest out.
        let thin = thin_part(&w.over);
        let mut center = Place { p: [0.0; 3], g: 0.0 };
        for c in &thin {
            for k in 0..3 {
                center.p[k] += c.p[k] / thin.len() as f64;
            }
            center.g += c.g / thin.len() as f64;
        }
        let mids: Vec<Place> = thin.iter().enumerate().map(|(k, c)| half(c, &thin[(k + 1) % thin.len()])).collect();
        let mut worst: Option<(Place, f64)> = None;
        for c in [w.least, center].iter().chain(&thin).chain(&mids) {
            if !reach(&seams, c).is_empty() {
                continue;
            }
            let d = past(c);
            if worst.is_none_or(|w| d > w.1) {
                worst = Some((*c, d));
            }
        }
        if worst.is_some() {
            return worst;
        }
        let rm = reach(&seams, &center);
        let rs: Vec<Vec<usize>> = thin.iter().map(|c| reach(&seams, c)).collect();
        let rh: Vec<Vec<usize>> = mids.iter().map(|c| reach(&seams, c)).collect();
        for k in 0..thin.len() {
            let n = (k + 1) % thin.len();
            let found = piece(&seams, [&center, &thin[k], &mids[k]], [&rm, &rs[k], &rh[k]], 0).or_else(|| piece(&seams, [&center, &mids[k], &thin[n]], [&rm, &rh[k], &rs[n]], 0));
            if let Some(c) = found {
                return Some((c, past(&c)));
            }
        }
        None
    }
}

/// The seam segments within reach of a place.
fn reach(seams: &[WallSeam], c: &Place) -> Vec<usize> {
    (0..seams.len()).filter(|k| to_seg(&c.p, &seams[*k].p, &seams[*k].q) <= (2.0 * c.g) / seams[*k].tan).collect()
}

/// A place in the triangle a-b-c out of every segment's reach, the corners' segments given; None for none found.
fn piece(seams: &[WallSeam], [a, b, c]: [&Place; 3], [ra, rb, rc]: [&Vec<usize>; 3], depth: u32) -> Option<Place> {
    for (p, r) in [(a, ra), (b, rb), (c, rc)] {
        if r.is_empty() {
            return Some(*p);
        }
    }
    if ra.iter().any(|k| rb.contains(k) && rc.contains(k)) || depth >= WALL_DEPTH {
        return None;
    }
    let (ab, bc, ca) = (half(a, b), half(b, c), half(c, a));
    let (rab, rbc, rca) = (reach(seams, &ab), reach(seams, &bc), reach(seams, &ca));
    piece(seams, [&ab, &bc, &ca], [&rab, &rbc, &rca], depth + 1)
        .or_else(|| piece(seams, [a, &ab, &ca], [ra, &rab, &rca], depth + 1))
        .or_else(|| piece(seams, [&ab, b, &bc], [&rab, rb, &rbc], depth + 1))
        .or_else(|| piece(seams, [&ca, &bc, c], [&rca, &rbc, rc], depth + 1))
}

/// The thin part of a wall's overlap: the polygon `over` (corners with the gap at each, linear between them) clipped to where the gap is under SNAP_FT.
fn thin_part(over: &[Place]) -> Vec<Place> {
    let mut out = vec![];
    for (k, a) in over.iter().enumerate() {
        let b = &over[(k + 1) % over.len()];
        if a.g < SNAP_FT {
            out.push(*a);
        }
        if (a.g < SNAP_FT) != (b.g < SNAP_FT) {
            out.push(Place { p: lerp(&a.p, &b.p, (SNAP_FT - a.g) / (b.g - a.g)), g: SNAP_FT });
        }
    }
    out
}

/// Polygon `poly` clipped to triangle T, both in the plane (Sutherland-Hodgman).
fn clip_to(t: &[Vec2; 3], mut poly: Vec<Vec2>) -> Vec<Vec2> {
    let sign = if area_twice(t) > 0.0 { 1.0 } else { -1.0 };
    for k in 0..3 {
        let (a, b) = (&t[k], &t[(k + 1) % 3]);
        let side = |p: &Vec2| sign * ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]));
        let mut out = Vec::with_capacity(poly.len() + 1);
        for (m, p) in poly.iter().enumerate() {
            let q = &poly[(m + 1) % poly.len()];
            let (sp, sq) = (side(p), side(q));
            if sp >= 0.0 {
                out.push(*p);
            }
            if (sp > 0.0 && sq < 0.0) || (sp < 0.0 && sq > 0.0) {
                let f = sp / (sp - sq);
                out.push([p[0] + (q[0] - p[0]) * f, p[1] + (q[1] - p[1]) * f]);
            }
        }
        poly = out;
    }
    poly
}

/// Whether a clipped polygon has area: more than FUZZ times its longest side.
fn has_area(poly: &[Vec2]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let longest = poly.iter().enumerate().fold(0.0, |m, (k, a)| {
        let b = &poly[(k + 1) % poly.len()];
        js_max(m, jsmath::hypot2(b[0] - a[0], b[1] - a[1]))
    });
    area_twice(poly).abs() / 2.0 > FUZZ * longest
}

/// Whether coplanar triangles t (unit normal n) and u overlap with some area: u clipped to t in t's plane leaves a polygon wider than FUZZ.
fn overlaps(t: &Tri, n: &Vec3, u: &Tri) -> bool {
    let [e1, e2] = plane_axes(n);
    let flat = |p: &Vec3| [dot(p, &e1), dot(p, &e2)];
    has_area(&clip_to(&t.each_ref().map(flat), u.iter().map(flat).collect()))
}

/// Whether triangles i of a and j of b make a thin wall or a graze: their normals within PARALLEL_DEG of parallel, either way round, and, where they overlap seen along the mean normal, their planes between FUZZ and SNAP_FT apart (a gap or an overlap depth) without meeting. Planes that meet inside the overlap are a crossing, and planes within FUZZ all over it are coplanar: neither is a wall.
fn thin_wall(sa: &Solid, i: u32, sb: &Solid, j: u32) -> Option<Wall> {
    let (t, n, u, m) = (sa.tri(i), sa.n(i), sb.tri(j), sb.n(j));
    let c = dot(n, m);
    if c.abs() < limits().cos_parallel {
        return None;
    }
    let k = unit_div(&if c > 0.0 { [n[0] + m[0], n[1] + m[1], n[2] + m[2]] } else { [n[0] - m[0], n[1] - m[1], n[2] - m[2]] });
    let [e1, e2] = plane_axes(&k);
    let flat = |p: &Vec3| [dot(p, &e1), dot(p, &e2)];
    let poly = clip_to(&t.each_ref().map(flat), u.iter().map(flat).collect());
    if !has_area(&poly) {
        return None;
    }
    let (tn, um, nk, mk) = (dot(n, &t[0]), dot(m, &u[0]), dot(n, &k), dot(m, &k));
    let mut best: Option<Place> = None;
    let (mut pos, mut neg) = (false, false);
    let mut over = Vec::with_capacity(poly.len());
    for [x, y] in poly {
        let base = [e1[0] * x + e2[0] * y, e1[1] * x + e2[1] * y, e1[2] * x + e2[2] * y];
        // Heights of the two planes over `base` along k.
        let ht = (tn - dot(n, &base)) / nk;
        let hu = (um - dot(m, &base)) / mk;
        let d = hu - ht;
        if d.abs() <= FUZZ {
            return None;
        }
        if d > 0.0 {
            pos = true;
        } else {
            neg = true;
        }
        let h = (ht + hu) / 2.0;
        let place = Place { p: [base[0] + k[0] * h, base[1] + k[1] * h, base[2] + k[2] * h], g: d.abs() };
        over.push(place);
        if best.is_none_or(|b| place.g < b.g) {
            best = Some(place);
        }
    }
    if pos && neg {
        return None;
    }
    best.filter(|b| b.g < SNAP_FT).map(|least| Wall { i, j, least, over })
}

/// A triangle on an edge, and its corner off the edge.
struct Flank {
    t: u32,
    far: Vec3,
}

/// How a seam segment p-q of triangles i (of a) and j (of b) sits when it lies along an edge where the shapes don't simply cross: along an edge of each solid, or along an edge of one lying in the other's triangle. The wedges the two solids fill round the line are compared and the relation returned; wedges apart (a line touch, as a cylinder resting on a flat or two boxes edge to edge) are refused. Gives None for a segment that is an ordinary crossing, and where a flank lies in the other's face (the coplanar pairs handle that). Wedges that each hold both of the other's faces are refused as four faces meeting.
fn check_line(s: &[Solid; 2], i: u32, j: u32, p: &Vec3, q: &Vec3, what: &str) -> Result<Option<WedgeRelation>, ContactError> {
    let along = |x: Which, t: u32| {
        let sx = &s[x as usize];
        edges_of(sx.v(t)).find(|e| to_seg(p, sx.pos(e[0]), sx.pos(e[1])) <= FUZZ && to_seg(q, sx.pos(e[0]), sx.pos(e[1])) <= FUZZ)
    };
    // The triangles on edge e of X with area, and each one's corner off the edge.
    let flanks = |x: Which, e: Edge| -> Option<[Flank; 2]> {
        let sx = &s[x as usize];
        let mut ts = sx.at_edge(e).iter().filter(|t| sx.ok(**t)).map(|&t| {
            let v = sx.v(t);
            let far = v.into_iter().find(|v| !e.contains(v)).unwrap_or(v[0]);
            Flank { t, far: *sx.pos(far) }
        });
        let two = [ts.next()?, ts.next()?];
        ts.next().is_none().then_some(two)
    };
    // Clear of the target is where a cutter goes that cuts it elsewhere; one that only lies on it then cuts nothing, and stays refused.
    let touch = || ContactError::NearMiss {
        err: SohError::new(format!("{what}: the shapes only touch along a line at {}; move the cutter into the target or clear of it", point_text(&mid(p, q)))),
        miss: NearMiss { snap: s[0].n(i).map(|x| x * WALL_FT), dist: 0.0, wall: true },
    };
    let four_faces = || -> ContactError { SohError::new(format!("{what}: four faces would meet along the line at {}, which can't be closed; {MOVE}", point_text(&mid(p, q)))).into() };
    let (ea, eb) = (along(Which::A, i), along(Which::B, j));
    if let (Some(ea), Some(eb)) = (ea, eb) {
        let (Some(fa), Some(fb)) = (flanks(Which::A, ea), flanks(Which::B, eb)) else { return Ok(None) };
        let [sa, sb] = s;
        let o = sa.pos(ea[0]);
        let d = unit_div(&sub(sa.pos(ea[1]), o));
        let dir = |f: &Flank| {
            let r = sub(&f.far, o);
            let s = dot(&r, &d);
            unit_div(&[r[0] - d[0] * s, r[1] - d[1] * s, r[2] - d[2] * s])
        };
        let (wa, wb) = (fa.each_ref().map(dir), fb.each_ref().map(dir));
        // Coincident half-planes overlap as coplanar triangles: theirs to handle.
        for x in 0..2 {
            for y in 0..2 {
                if sa.height(fa[x].t, &fb[y].far).abs() <= FUZZ && dot(&wa[x], &wb[y]) > 0.0 {
                    return Ok(None);
                }
            }
        }
        let inside = |sx: &Solid, fl: &[Flank; 2], w: &[Vec3; 2], v: &Vec3| {
            let (n1, n2) = (sx.n(fl[0].t), sx.n(fl[1].t));
            if dot(n2, &w[0]) < 0.0 { dot(v, n1) < 0.0 && dot(v, n2) < 0.0 } else { dot(v, n1) < 0.0 || dot(v, n2) < 0.0 }
        };
        let b_in_a = wb.iter().filter(|v| inside(sa, &fa, &wa, v)).count();
        let a_in_b = wa.iter().filter(|v| inside(sb, &fb, &wb, v)).count();
        return match (b_in_a, a_in_b) {
            (0, 0) => Err(touch()),
            (2, 2) => Err(four_faces()),
            (2, _) => Ok(Some(WedgeRelation::BInA)),
            (_, 2) => Ok(Some(WedgeRelation::AInB)),
            _ => Ok(Some(WedgeRelation::Interleaved)),
        };
    }
    for (x, e, u) in [(Which::A, ea, j), (Which::B, eb, i)] {
        let Some(e) = e else { continue };
        let Some(fl) = flanks(x, e) else { continue };
        let (sx, sy) = (&s[x as usize], &s[other(x) as usize]);
        let h = fl.each_ref().map(|f| sy.height(u, &f.far));
        if h.iter().any(|x| x.abs() <= FUZZ) || (h[0] > 0.0) != (h[1] > 0.0) {
            return Ok(None);
        }
        // Both flanks on one side of the other's face, which is flat round the line: a half-plane wedge. X's edge is
        // convex when its second flank lies behind its first face.
        let convex = dot(sx.n(fl[0].t), &sub(&fl[1].far, sx.pos(e[0]))) < 0.0;
        let above = h[0] > 0.0;
        if convex && above {
            return Err(touch());
        }
        if !convex && !above {
            return Err(four_faces());
        }
        // Convex and below: X's wedge inside Y's half; reflex and above: Y's half inside X's wedge.
        return Ok(Some(if convex == (x == Which::A) { WedgeRelation::AInB } else { WedgeRelation::BInA }));
    }
    Ok(None)
}
