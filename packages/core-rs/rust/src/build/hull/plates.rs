// SPDX-License-Identifier: MIT
//! Surface plates, part 2 (build/hull/plates.ts): a plate as a closed shell of its own on its host's skin. plate_patch.rs
//! gives where the plate sits (the skin under its outline and under its inset top, and the two rings with one list of
//! params); here they become rings of points and the shell between them:
//! - the base: the outline's skin sunk by `sink` along the skin's normals, facing in;
//! - walls from ring to ring, one face (a quad, or a triangle where a ring's step has no length) per param step: the base
//!   ring up to the outline ring on the skin, then to the top ring for a plate, or to the upright ring (lifted by lift -
//!   chamfer) and on to the top ring for a block;
//! - the top: the inset skin lifted by `lift` along its normals.
//!
//! The top and the base are each triangulated as a whole (with points added where triangles would be slivers), not host
//! triangle by host triangle: their pieces would leave slivers along fine rounded outlines. Normals are smoothed in two
//! groups, the buried part and the visible part, so the skin ring is always a hard crease.
//!
//! The slit check: the host must hold the base. Its rays are Drydock's own, through one grid of the host's triangles made
//! once for all an edit's plates (host_probe): a hit counts only inside its triangle, and only past the ray's start. The
//! game's ray takes a plane within FUZZ of its start for a hit without asking whether it is inside the triangle, which is
//! right for its own picking and wrong for a measurement.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::regions::segment_dist as seg_gap;
use crate::build::cdt::{refine, Fatten};
use crate::build::hull::boolean::THIN_FLOOR_FT;
use crate::build::hull::frames::point_text;
use crate::build::hull::hints::builds_hint;
use crate::build::hull::kernel::{bary_corner, faces_from_corners, inside2, signed_volume, snap_text, to_mesh, winding_number, Corner, HullMesh, Poly, Tri, TriGrid, SNAP_FT};
use crate::build::hull::plate_patch::{check_host_closed, plate_patch, plate_sizes, Patch, PatchRing, PatchSkin, PlateKind, PlateSizes, PlateSpec};
use crate::build::hull::profiles::{metres, ProfileSpec, ProfileSpecRoundedRect};
use crate::build::hull::push_pull::tri_of;
use crate::build::hull::refusal::{Caught, Stop};
use crate::build::shapes::cross2;
use crate::build::hull::thin::{faults_by_face, first_noted, FlatFaces};
use crate::checks::diagnostics_shape::is_sliver;
use crate::format::errors::SohError;
use crate::geometry::normals::{fallback_min_dot, smooth_normals, SmoothNormalsOpts};
use crate::geometry::rasterise::{tri_collapsed, tri_normal};
use crate::given::{plural, OneOrFour};
use crate::js::jsmath::hypot2;
use crate::js::jsnum::{js_max, js_min, parse_js_number, to_fixed, to_js_string};
use crate::js::map::JsMap;
use crate::mesh::{Mesh, MeshBuilder};
use crate::planned::Makers;
use crate::vec3::{cross, dot, length, sub, unit_div_or_x, Vec2, Vec3};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The most plates one addPlates may add..
pub const MAX_PLATES: f64 = 500.0;
/// The most points the top or the base may gain past twice its ring's, to clear slivers..
const STEINER_EXTRA: f64 = 16.0;
/// How far inside the skin the thickness ray starts, so it doesn't meet the skin it starts on..
const RAY_START_FT: f64 = 1e-4;
/// The most other outlines built for one refusal of an outline's own spacing..
const MAX_OUTLINE_TRIES: usize = 6;

type PointKey = [u64; 3];

/// A point by its numbers, to find that very point; -0 is 0.
fn key(p: &Vec3) -> PointKey {
    p.map(|x| (x + 0.0).to_bits())
}

fn along(p: &Vec3, n: &Vec3, d: f64) -> Vec3 {
    [p[0] + d * n[0] + 0.0, p[1] + d * n[1] + 0.0, p[2] + d * n[2] + 0.0]
}

fn middle(t: &Tri) -> Vec3 {
    [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0)
}

/// A triangle's longest edge, and its height over it.
fn longest_and_height(t: &Tri) -> (f64, f64) {
    let longest = js_max(js_max(length(&sub(&t[1], &t[0])), length(&sub(&t[2], &t[1]))), length(&sub(&t[0], &t[2])));
    (longest, length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / longest)
}

/// A plate's sizes and patch, worked out before any face is built (addPlates counts its triangles from them).
pub struct PlatePlan {
    pub plate: PlateSpec,
    pub sizes: PlateSizes,
    pub patch: Patch,
    /// The most triangles the plate's shell can have.
    pub triangles: f64,
}

/// A plate's shell, and what its notes need.
#[derive(Clone)]
pub struct PlateShell {
    pub faces: Arc<Mesh>,
    /// Ring points moved onto a host corner or edge (Patch.moved).
    pub moved: f64,
    /// Thin triangles kept (each at least THIN_FLOOR_FT across, with area, its normals within 89 degrees).
    pub thin_kept: f64,
    /// Host triangles the slit check looked at for this plate: a count of its work, for the tests.
    pub work: f64,
}

/// A host's triangles filed once for the slit checks of all the plates put on it: the grid its rays go through, and a count of the host triangles looked at so far (`work`).
#[derive(Clone)]
pub struct HostProbe {
    /// The host's faces, as given.
    pub faces: Arc<Mesh>,
    pub tris: Vec<Tri>,
    pub grid: TriGrid,
    pub work: Cell<f64>,
    /// Whether the host was checked to be a closed solid when the probe was made.
    pub closed: bool,
}

/// The probe of a host: its `faces` and `mesh` (their to_mesh). With `what`, the host is also checked to be a closed solid here, once, and the plates planned with this probe don't ask again.
pub fn host_probe(faces: &Arc<Mesh>, mesh: &HullMesh, what: Option<&str>) -> Result<HostProbe, SohError> {
    if let Some(what) = what {
        check_host_closed(mesh, what)?;
    }
    let tris: Vec<Tri> = mesh.tris.iter().map(|t| tri_of(&mesh.pos, t.v)).collect();
    Ok(HostProbe { faces: faces.clone(), grid: TriGrid::new(&tris), tris, work: Cell::new(0.0), closed: what.is_some() })
}

/// Other outlines to try for a plate whose own points `a` and `b` are too close (`top`: those of its inset top), each with the words that name it: for a rounded rectangle, fewer segments (one fewer first), then a radius 1.5, 2 and 3 times as large where the sides have room; for a list of points, the list without the later of the two points, then without the earlier. At most as many as are tried.
fn outline_tries(plate: &PlateSpec, a: u32, b: u32, top: bool) -> Vec<(PlateSpec, String)> {
    let with = |outline: ProfileSpec| PlateSpec { outline, ..plate.clone() };
    let mut out = vec![];
    match &plate.outline {
        ProfileSpec::Vec2s(l) if l.len() > 3 && !top => {
            for k in [b, a] {
                let rest = l.iter().enumerate().filter(|(i, _)| *i != k as usize).map(|x| *x.1).collect();
                out.push((with(ProfileSpec::Vec2s(rest)), format!("the outline without point {k} builds")));
            }
        }
        ProfileSpec::RoundedRect { rounded_rect: rr } => {
            let changed = |rr: ProfileSpecRoundedRect| with(ProfileSpec::RoundedRect { rounded_rect: rr });
            let mut s = rr.segments.unwrap_or(4.0) - 1.0;
            while s >= 1.0 && out.len() < MAX_OUTLINE_TRIES {
                out.push((changed(ProfileSpecRoundedRect { segments: Some(s), ..rr.clone() }), format!("segments: {} builds", to_js_string(s))));
                s -= 1.0;
            }
            if let OneOrFour::One(radius) = rr.radius {
                for f in [1.5, 2.0, 3.0] {
                    let r = parse_js_number(&to_fixed(radius * f, 4));
                    if r <= js_min(rr.width, rr.height) / 2.0 {
                        out.push((changed(ProfileSpecRoundedRect { radius: OneOrFour::One(r), ..rr.clone() }), format!("a radius of {} ({} ft) builds", metres(r), to_js_string(r))));
                    }
                }
            }
        }
        _ => {}
    }
    out
}

/// The nearest place the segment from `from` along unit `dir` for `reach` feet meets a host triangle, as a distance from `from`, or None when it meets none. A hit counts only inside its triangle (edges and corners included, so a ray down a shared edge is not lost between two triangles) and only further than `past` from the start. With `exits`, only triangles the segment leaves the solid through count (it meets them from behind).
fn first_hit(probe: &HostProbe, from: &Vec3, dir: &Vec3, reach: f64, past: f64, exits: bool) -> Option<f64> {
    const PAD: f64 = 1e-6;
    let end = along(from, dir, reach);
    let lo = [0, 1, 2].map(|k| js_min(from[k], end[k]) - PAD);
    let hi = [0, 1, 2].map(|k| js_max(from[k], end[k]) + PAD);
    let mut best: Option<f64> = None;
    for i in probe.grid.near(&lo, &hi) {
        probe.work.set(probe.work.get() + 1.0);
        let [a, b, c] = &probe.tris[i as usize];
        let (e1, e2) = (sub(b, a), sub(c, a));
        let h = cross(dir, &e2);
        let det = dot(&e1, &h);
        // Stored clockwise seen from the front: a segment leaving the solid meets the triangle from behind, det above 0.
        if !(if exits { det } else { det.abs() } > 1e-14) {
            continue;
        }
        let s = sub(from, a);
        let u = dot(&s, &h) / det;
        if u < -1e-9 || u > 1.0 + 1e-9 {
            continue;
        }
        let q = cross(&s, &e1);
        let v = dot(dir, &q) / det;
        if v < -1e-9 || u + v > 1.0 + 1e-9 {
            continue;
        }
        let t = dot(&e2, &q) / det;
        if t > past && t <= reach && best.is_none_or(|b| t < b) {
            best = Some(t);
        }
    }
    best
}

/// The distinct points of a ring in order: a step of no length gives one point.
fn ring_points(ps: &[PatchRing]) -> Vec<usize> {
    let mut out: Vec<usize> = vec![];
    for (k, p) in ps.iter().enumerate() {
        if out.last().is_none_or(|l| ps[*l].pos != p.pos) {
            out.push(k);
        }
    }
    while out.len() > 1 && ps[out[0]].pos == ps[out[out.len() - 1]].pos {
        out.pop();
    }
    out
}

/// The host corners inside a skin: its pieces' corners that aren't ring points, in the order first met.
fn inner_points(pieces: &[PatchSkin], ring: &[PatchRing]) -> Vec<Vec3> {
    let mut seen: HashSet<PointKey> = ring.iter().map(|r| key(&r.pos)).collect();
    pieces.iter().flat_map(|p| &p.corners).filter(|c| seen.insert(key(&c.pos))).map(|c| c.pos).collect()
}

/// The most points refine may add to a surface whose ring has `n` points.
fn most_added(n: usize) -> f64 {
    2.0 * n as f64 + STEINER_EXTRA
}

/// Plans `plate` on `host` (its mesh, to_mesh): its sizes and patch (plate_patch, which refuses an outline that doesn't fit the host) and the most triangles its shell can have: two per param step for each band of wall, and for the top and the base each, n + 2i - 2 triangles over a ring of n points and i points inside, two more for each point refine may add. `probe` is the host's (host_probe): one made with a `what` has checked the host is a closed solid, so it isn't asked again; and with a probe, an outline refused for its own points' spacing names another outline only after building the whole plate with it (fewer segments, a larger radius, or the list without one point).
pub fn plan_plate(mesh: &HullMesh, plate: &PlateSpec, what: &str, probe: Option<&HostProbe>) -> Result<PlatePlan, SohError> {
    let stop = match plan_with(mesh, plate, what, probe) {
        Ok(p) => return Ok(p),
        Err(stop) => stop,
    };
    let (Stop::Caught(c), Some(probe)) = (&stop, probe) else { return Err(stop.into()) };
    let Caught::CloseOutline { head, advice, a, b, top, .. } = &**c else { return Err(stop.into()) };
    let builds = |t: &(PlateSpec, String)| plan_with(mesh, &t.0, what, Some(probe)).is_ok_and(|plan| shell_of(&probe.faces, mesh, &plan, what, Some(probe)).is_ok());
    let ok = builds_hint(&outline_tries(plate, *a, *b, *top), &mut |t| builds(t), &mut { MAX_OUTLINE_TRIES });
    Err(SohError::new(format!("{head}; {}", ok.as_ref().map_or(advice, |t| &t.1))))
}

/// plan_plate, with no other outline tried.
fn plan_with(mesh: &HullMesh, plate: &PlateSpec, what: &str, probe: Option<&HostProbe>) -> Result<PlatePlan, Stop> {
    let sizes = plate_sizes(plate, what)?;
    let patch = plate_patch(mesh, plate, what, Some(probe.is_some_and(|p| p.closed)))?;
    let bands = if sizes.kind == PlateKind::Plate { 2.0 } else { 3.0 };
    let surface = |ring: &[PatchRing], pieces: &[PatchSkin]| {
        let n = ring_points(ring).len();
        n as f64 + 2.0 * inner_points(pieces, ring).len() as f64 - 2.0 + 2.0 * most_added(n)
    };
    let triangles = bands * 2.0 * patch.params.len() as f64 + surface(&patch.outline, &patch.skin) + surface(&patch.inset, &patch.inset_skin);
    Ok(PlatePlan { plate: plate.clone(), sizes, patch, triangles })
}

/// The slit check: refuses a plate whose base the host can't hold, naming the place.
/// - The host must be at least sink + SNAP_FT thick under every point of the outline ring: a segment that long from just inside the skin, inward along the ring's normal, must leave the host through no triangle. The thickness named is where it does, so 0 is never named for a ray that only missed.
/// - Every base point must lie inside the host: the first has a winding number above 1/2, and no host triangle lies between any of them and the skin point it was sunk from, so each is on the same side of the skin as the first.
fn slit_check(host: &Arc<Mesh>, probe: &HostProbe, ring: &[&PatchRing], base: &Surface, sink: f64, what: &str) -> Result<(), SohError> {
    let need = sink + SNAP_FT;
    let back = |n: &Vec3| n.map(|x| -x);
    for r in ring {
        let n = unit_div_or_x(&r.normal);
        let hit = first_hit(probe, &along(&r.pos, &n, -RAY_START_FT), &back(&n), need - RAY_START_FT, 0.0, true);
        if let Some(hit) = hit.filter(|hit| !(hit + RAY_START_FT >= need)) {
            return Err(SohError::new(format!("{what}: the host is only {} thick at {}; use a smaller sink", metres(hit + RAY_START_FT), point_text(&r.pos))));
        }
    }
    let out = |p: &Vec3| Err(SohError::new(format!("{what}: the plate's base would come out of the host at {}; use a smaller sink", point_text(p))));
    if let Some(c) = base.points.first() {
        probe.work.set(probe.work.get() + probe.tris.len() as f64);
        if !(winding_number(host, &c.pos) > 0.5) {
            return out(&c.pos);
        }
    }
    for c in &base.points {
        // From just inside the skin point the base point was sunk from, down to the base point.
        if first_hit(probe, &along(&c.pos, &c.normal, sink - RAY_START_FT), &back(&c.normal), sink - RAY_START_FT, 0.0, false).is_some() {
            return out(&c.pos);
        }
    }
    Ok(())
}

/// A plate's top or base: the triangles' corners, counter-clockwise seen from outside the top (so the base's must be turned), and every moved point, its normal the direction it moved along.
struct Surface {
    tris: Vec<[Rc<Corner>; 3]>,
    points: Vec<Rc<Corner>>,
}

/// The first corner a skin has at each place.
fn skin_corners(pieces: &[PatchSkin]) -> HashMap<PointKey, &Corner> {
    let mut m = HashMap::new();
    for c in pieces.iter().flat_map(|p| &p.corners) {
        m.entry(key(&c.pos)).or_insert(c);
    }
    m
}

/// The top or the base of a plate as triangles: the skin `pieces` moved `d` feet along their normals (up for the top, down for the base), cut as a whole by constrained Delaunay in the frame's (u, v) over the ring's points and the host corners inside it, with points added (each on the host, moved the same way) where a triangle would be a sliver. Each point moves along one direction, the same in every triangle using it: a ring point along its ring normal, a host corner inside along the mean of its corners' normals there.
fn surface(mesh: &HullMesh, plate: &PlateSpec, pieces: &[PatchSkin], ring: &[PatchRing], d: f64, what: &str, top: bool) -> Result<Surface, SohError> {
    let name = if top { "top" } else { "base" };
    let to2 = |p: &Vec3| {
        let q = sub(p, &plate.frame.origin);
        [dot(&q, &plate.frame.u) + 0.0, dot(&q, &plate.frame.v) + 0.0]
    };
    let order = ring_points(ring);
    // Each point's corner on the skin (UV and trailer from the host there), and the way it moves.
    let corner_of = skin_corners(pieces);
    let mut sums: JsMap<PointKey, Vec3> = JsMap::new();
    for c in pieces.iter().flat_map(|p| &p.corners) {
        let first = !sums.has(&key(&c.pos));
        let s = sums.get_or_set(key(&c.pos), || c.normal);
        if !first {
            *s = [s[0] + c.normal[0], s[1] + c.normal[1], s[2] + c.normal[2]];
        }
    }
    let mut dir_of: HashMap<PointKey, Vec3> = sums.iter().map(|(k, s)| (*k, unit_div_or_x(s))).collect();
    dir_of.extend(order.iter().map(|k| (key(&ring[*k].pos), unit_div_or_x(&ring[*k].normal))));
    let inner = inner_points(pieces, ring);
    let given: Vec<Vec3> = order.iter().map(|k| ring[*k].pos).chain(inner.iter().copied()).collect();
    let flat: Vec<Vec2> = given.iter().map(to2).collect();
    let n = order.len();
    let ring2 = &flat[..n];
    let segs: Vec<[u32; 2]> = (0..n).map(|i| [i as u32, ((i + 1) % n) as u32]).collect();

    // Where a 2D point falls on the skin: the piece holding it, then its host triangle's corners mixed there.
    let piece2: Vec<Vec<Vec2>> = pieces.iter().map(|p| p.corners.iter().map(|c| to2(&c.pos)).collect()).collect();
    let on_skin = |q: &Vec2| {
        let k = piece2.iter().position(|poly| inside2(q, poly)).unwrap_or_else(|| {
            // On a piece's outline: the piece with the nearest corner.
            let mut best = (f64::INFINITY, 0);
            for (i, poly) in piece2.iter().enumerate() {
                for x in poly {
                    let g = hypot2(x[0] - q[0], x[1] - q[1]);
                    if g < best.0 {
                        best = (g, i);
                    }
                }
            }
            best.1
        });
        let m = &mesh.tris[pieces[k].tri as usize];
        let c = [0, 2, 1].map(|k| Corner { pos: mesh.pos[m.v[k] as usize], ..m.c[k].clone() });
        let t = c.each_ref().map(|x| to2(&x.pos));
        let a2 = (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0]);
        bary_corner(&c, &[cross2(&t[1], &t[2], q) / a2, cross2(&t[2], &t[0], q) / a2, cross2(&t[0], &t[1], q) / a2])
    };

    // Each point's corner, moved: the given points' from the skin's own corners, an added one's from the skin there.
    let key2 = |q: &Vec2| q.map(f64::to_bits);
    let put = |pos: &Vec3, dir: Vec3, c: &Corner| Rc::new(Corner { pos: along(pos, &dir, d), uv: c.uv, normal: dir, extra: c.extra.clone() });
    let moved: RefCell<HashMap<[u64; 2], Rc<Corner>>> = RefCell::new(given.iter().zip(&flat).map(|(p, q)| (key2(q), put(p, dir_of[&key(p)], corner_of[&key(p)]))).collect());
    let moved_at = |q: &Vec2| -> Rc<Corner> {
        if let Some(c) = moved.borrow().get(&key2(q)) {
            return c.clone();
        }
        let s = on_skin(q);
        let c = put(&s.pos, unit_div_or_x(&s.normal), &s);
        moved.borrow_mut().insert(key2(q), c.clone());
        c
    };
    let apart = |q: &Vec2, x: &Vec2| hypot2(x[0] - q[0], x[1] - q[1]) >= SNAP_FT;
    let r = refine(
        &flat,
        &segs,
        what,
        &mut Fatten {
            thin: Box::new(|a, b, c| {
                let (longest, h) = longest_and_height(&[moved_at(a).pos, moved_at(b).pos, moved_at(c).pos]);
                is_sliver(h, longest)
            }),
            keeps: Box::new(|q| inside2(q, ring2)),
            free: Box::new(|q, added| inside2(q, ring2) && segs.iter().all(|[i, j]| seg_gap(q, &ring2[*i as usize], &ring2[*j as usize]) >= SNAP_FT) && flat.iter().all(|x| apart(q, x)) && added.iter().all(|x| apart(q, x))),
            most: most_added(n),
            work: None,
        },
    )?;
    let pts = &r.points;
    let mut kept = r.tris;
    kept.retain(|t| {
        let [a, b, c] = t.map(|i| pts[i as usize]);
        inside2(&[(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0], ring2)
    });
    let extra = pts.len() - flat.len();
    if kept.len() + 2 != n + 2 * (inner.len() + extra) {
        return Err(SohError::new(format!("{what}: couldn't triangulate the plate's {name} near {}; move the outline a little", point_text(&given[0]))));
    }
    let mut tris = Vec::with_capacity(kept.len());
    for t in kept {
        let [a, mut b, mut c] = t.map(|i| pts[i as usize]);
        if cross2(&a, &b, &c) < 0.0 {
            std::mem::swap(&mut b, &mut c);
        }
        let c = [moved_at(&a), moved_at(&b), moved_at(&c)];
        // Moved along their normals, its corners must still run the same way round seen from outside.
        let at = c.each_ref().map(|c| c.pos);
        let turn = cross(&sub(&at[1], &at[0]), &sub(&at[2], &at[0]));
        let mean = [0, 1, 2].map(|k| c[0].normal[k] + c[1].normal[k] + c[2].normal[k]);
        if !(dot(&turn, &mean) > 0.0) {
            let (tall, less) = if top { ("high", "lift") } else { ("deep", "sink") };
            return Err(SohError::new(format!("{what}: the plate's {name} folds over itself at {}, where the host curves tighter than the plate is {tall}; use a smaller {less}", point_text(&middle(&at)))));
        }
        tris.push(c);
    }
    Ok(Surface { tris, points: pts.iter().map(moved_at).collect() })
}

/// Refuses a shell with a fault face_faults finds, a thin triangle's corners judged by the flat face it lies in (hull/thin.rs; slivers aside, which shell_of weighs itself), naming the fault and where. face_faults lists its points per triangle (collapsed or thin, then lit from behind), then T-junctions, then one per open edge.
pub fn shell_fault(faces: &Arc<Mesh>, what: &str) -> Result<(), SohError> {
    let f = faults_by_face(faces);
    let (fault, p) = if f.open != 0.0 {
        ("an open edge", f.points.get(f.points.len() - f.open as usize).copied())
    } else if f.t_junctions != 0.0 {
        ("a T-junction (a corner on another face's edge)", f.points.get((f.degenerate + f.slivers + f.lit_behind) as usize).copied())
    } else if f.degenerate != 0.0 {
        ("a triangle with no area", tris_of(faces).find(tri_collapsed).map(|t| middle(&t)))
    } else if f.lit_behind != 0.0 {
        let nrm = faces.nrm.view();
        let m = to_mesh(faces);
        let flat = FlatFaces::new(&m);
        let lit = tris_of(faces).enumerate().filter(|(_, t)| !tri_collapsed(t)).find_map(|(i, t)| (0..3).find(|k| flat.lit_behind(i as u32, nrm.at((i * 3 + k) as u32))).map(|k| t[k]));
        ("a face lit from behind", lit)
    } else {
        return Ok(());
    };
    Err(SohError::new(format!("{what}: the plate's shell would have {fault} at {}; move the outline a few centimeters", point_text(&p.unwrap_or_else(|| f.points[0])))))
}

fn tris_of(m: &Mesh) -> impl Iterator<Item = Tri> + '_ {
    m.shape.pos.view().tris().map(|t| t.map(|p| *p))
}

/// The shell of a planned plate (plan_plate) on `host` (its faces, and `mesh`, their to_mesh): one closed solid, wound outward, its faces taking the attributes of the host face under the plate's first piece. Refuses, naming the place, a base the host can't hold (the slit check), a top or base that folds over, and a shell with a fault face_faults finds, but for thin triangles that may be kept (at least THIN_FLOOR_FT across, with area, normals within 89 degrees), which are counted. `probe` is the host's (host_probe), shared by all the plates of an edit; without one it is made here.
pub fn shell_of(host: &Arc<Mesh>, mesh: &HullMesh, plan: &PlatePlan, what: &str, probe: Option<&HostProbe>) -> Result<PlateShell, SohError> {
    let made;
    let probe = match probe {
        Some(p) => p,
        None => {
            made = host_probe(host, mesh, None)?;
            &made
        }
    };
    let work_before = probe.work.get();
    let PlatePlan { plate, sizes, patch, .. } = plan;
    let p = patch.params.len();
    let attr = &mesh.tris[patch.skin[0].tri as usize].attr;

    let top = surface(mesh, plate, &patch.inset_skin, &patch.inset, sizes.lift, what, true)?;
    let base = surface(mesh, plate, &patch.skin, &patch.outline, -sizes.sink, what, false)?;
    slit_check(host, probe, &ring_points(&patch.outline).into_iter().map(|k| &patch.outline[k]).collect::<Vec<_>>(), &base, sizes.sink, what)?;

    // Each ring's points (one per param) with the skin's UV and trailer there.
    let (sk, ik) = (skin_corners(&patch.skin), skin_corners(&patch.inset_skin));
    let ring_at = |r: &[PatchRing], from: &HashMap<PointKey, &Corner>, d: f64| -> Vec<Corner> {
        r.iter()
            .map(|x| {
                let c = from[&key(&x.pos)];
                let n = unit_div_or_x(&x.normal);
                Corner { pos: if d == 0.0 { x.pos } else { along(&x.pos, &n, d) }, uv: c.uv, normal: n, extra: c.extra.clone() }
            })
            .collect()
    };
    let mut rings = vec![ring_at(&patch.outline, &sk, -sizes.sink), ring_at(&patch.outline, &sk, 0.0)];
    if sizes.kind == PlateKind::Block {
        rings.push(ring_at(&patch.outline, &sk, sizes.lift - sizes.chamfer));
    }
    let top_ring = ring_at(&patch.inset, &ik, sizes.lift);
    // A block with no chamfer: its upright ring is its top's.
    if !top_ring.iter().zip(&rings[rings.len() - 1]).all(|(a, b)| a.pos == b.pos) {
        rings.push(top_ring);
    }

    // Two groups, smoothed apart so the skin ring is always a hard crease: the buried part (the band from the base ring
    // up to the skin, and the base) and the visible part (the walls above the skin, and the top). A steep chamfer meets
    // the upright buried band at under SMOOTH_CREASE_DEG, and smoothed together they would bend the chamfer's shading.
    let mut groups: [Vec<Poly>; 2] = [vec![], vec![]];
    for (band, w) in rings.windows(2).enumerate() {
        let (a, b) = (&w[0], &w[1]);
        for k in 0..p {
            let k1 = (k + 1) % p;
            // Counter-clockwise seen from outside: along the ring at the bottom, back along it at the top.
            let corners = match (a[k].pos == a[k1].pos, b[k].pos == b[k1].pos) {
                (true, true) => continue,
                (true, false) => vec![a[k].clone(), b[k1].clone(), b[k].clone()],
                (false, true) => vec![a[k].clone(), a[k1].clone(), b[k].clone()],
                (false, false) => vec![a[k].clone(), a[k1].clone(), b[k1].clone(), b[k].clone()],
            };
            groups[usize::from(band > 0)].push(Poly { corners, attr: attr.clone() });
        }
    }
    let turned = |t: &[Rc<Corner>; 3], order: [usize; 3]| Poly { corners: order.map(|k| Corner::clone(&t[k])).to_vec(), attr: attr.clone() };
    groups[1].extend(top.tris.iter().map(|t| turned(t, [0, 1, 2])));
    groups[0].extend(base.tris.iter().map(|t| turned(t, [0, 2, 1])));
    let smoothed = |polys: &[Poly]| smooth_normals(&faces_from_corners(polys, what)?, &SmoothNormalsOpts::default());
    let (buried, visible) = (smoothed(&groups[0])?, smoothed(&groups[1])?);
    let mut b = MeshBuilder::new((buried.corners_len() + visible.corners_len()) / 3, (buried.faces() + visible.faces()) as usize);
    b.copy_faces(&buried, 0..buried.faces());
    b.copy_faces(&visible, 0..visible.faces());
    let faces = b.finish(None);

    shell_fault(&faces, what)?;
    let mut thin_kept = 0.0;
    // Those too thin to keep as they are: refused where they are at fault by the flat face they lie in.
    let mut thinner: Vec<(Tri, SohError)> = vec![];
    let (nrm, least) = (faces.nrm.view(), fallback_min_dot());
    for (i, t) in tris_of(&faces).enumerate() {
        let (longest, h) = longest_and_height(&t);
        if !is_sliver(h, longest) {
            continue;
        }
        let ok = !tri_collapsed(&t) && h >= THIN_FLOOR_FT && nrm.tri(i as u32).iter().all(|n| dot(n, &tri_normal(&t)) >= least);
        if ok {
            thin_kept += 1.0;
        } else {
            thinner.push((t, SohError::new(format!("{what}: the plate would have a sliver at {}; move the outline a few centimeters", point_text(&middle(&t))))));
        }
    }
    if let Some(e) = first_noted(&faces, thinner) {
        return Err(e);
    }
    if !(signed_volume(&faces) > 0.0) {
        return Err(SohError::new(format!("{what}: the plate's shell holds no volume; check its lift and sink")));
    }
    Ok(PlateShell { faces, moved: patch.moved, thin_kept, work: probe.work.get() - work_before })
}

/// A raised plate on `host` (a closed solid), as one closed shell of its own: the base sunk `sink` into the host, walls up through the skin to the top (a 45 degree chamfer when left out, or upright walls and a top chamfer for a block), the top following the skin `lift` above it. See PlateSpec for the sizes. Its faces take the attributes of the host face under the plate. Refused, naming the place: an outline that doesn't fit the host (plate_patch's refusals), a host too thin to hold the base ("the host is only 2.1 cm thick at (…); use a smaller sink"), a base that would come out of the host, a top or base that folds over where the host curves tightly, a shell with a sliver that can't be kept, and an outline whose own points are under SNAP_FT apart (naming fewer segments, a larger radius or a point to leave out, whichever was built first; never "move the outline", which can't change it).
pub fn plate_faces(host: &Arc<Mesh>, plate: &PlateSpec, what: &str) -> Result<Arc<Mesh>, SohError> {
    let mesh = to_mesh(host);
    let probe = host_probe(host, &mesh, Some(what))?;
    Ok(shell_of(host, &mesh, &plan_plate(&mesh, plate, what, Some(&probe))?, what, Some(&probe))?.faces)
}

/// The notes for plates added: ring points moved onto the host, and thin faces kept.
pub fn plate_notes(moved: f64, thin_kept: f64) -> Vec<String> {
    let mut notes = vec![];
    if moved != 0.0 {
        notes.push(format!("moved {} onto a host corner or edge (each within {} of it)", plural(moved, "plate edge point", "plate edge points"), snap_text()));
    }
    if thin_kept != 0.0 {
        notes.push(format!("kept {} on the plates (each at least {} mm across)", plural(thin_kept, "thin face", "thin faces"), to_fixed(THIN_FLOOR_FT * 304.8, 1)));
    }
    notes
}
