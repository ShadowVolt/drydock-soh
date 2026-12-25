// SPDX-License-Identifier: MIT
//! Notes on a furnished room: `pieces-cross`, two of its bodies more than 2 cm into each other; `wall-gap`, open edges of two walls that nearly meet; and
//! `face-turned`, an open sheet that shows its back to the room.
//!
//! - **Bodies** are the room's Mesh parts that somebody put there: not its own walls, not what a joint is lined with, no panel lines, and nothing of a station,
//!   which the game draws by itself. Two of one prop, or of one group, are meant to go into each other.
//! - **Contact is normal:** furniture on floors, a panel on a wall, a shelf in a corner. So a crossing counts by its depth: how far the two faces that cross reach
//!   past each other, on the side where that is least.
//! - **No rays from eye points.** Whether a sheet shows its back is told where it is: its front looks at a wall or out of the room, and its back into it.
//!
//! Asked after every step, so the answers are kept by the faces of the two parts (build/belongs.rs `LYING` does it so).

use super::checks_shape::interior_problem;
use super::contents::{owners, own_parts, RoomSpace};
use super::kept::{MeshKept, Print};
use super::shape::{long, separate};
use crate::build::hull::kernel::{triangles_meet, Tri, TriGrid};
use crate::build::rooms::list_mesh;
use crate::checks::problem::Problem;
use crate::companion::drop::link_part_ids;
use crate::companion::groups::{groups_of, parts_within};
use crate::companion::{Companion, OverlayMode, OwnedJob, RoomRecord, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{MESH, ROOM};
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::geometry::obstruction::is_omitted;
use crate::geometry::rasterise::{mesh_tris, tri_collapsed, tri_normal};
use crate::geometry::rays::find_nearest_face;
use crate::geometry::voids::open_edges;
use crate::mesh::Mesh;
use crate::vec3::{add_scaled, box_of, cross, distance, dot, length, mid, sub, Bounds, Vec3};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Less than this into each other is contact.
const INTO_FT: f64 = 0.02 * FEET_PER_METER;
/// A gap is wider than what rounding and the eye let pass, and no wider than what somebody meant to close.
const GAP_FT: [f64; 2] = [0.004 * FEET_PER_METER, 0.05 * FEET_PER_METER];
/// Shorter edges make no gap worth a word.
const EDGE_FT: f64 = 1.0;
/// A wall is at least this high, and has no more faces than this: a finely modeled prop is none.
const WALL_FT: f64 = FEET_PER_METER;
const WALL_FACES: u32 = 5000;
/// A sheet whose front is this near to a wall looks at it, and what stands this near to a gap closes it. A sheet whose front is out of the room this far on
/// looks out of it: a wall somebody modeled may stand as far in from the room's edge.
const ON_WALL_FT: f64 = 0.5;
const OUT_FT: f64 = 1.5;
/// How many of a sheet's faces are asked, the largest first.
const ASKED: usize = 40;

/// Something in a room, by its faces.
struct Body {
    id: PartId,
    mesh: Arc<Mesh>,
    bounds: Bounds,
}

fn body(d: &Design, id: PartId, types: &[u8]) -> Option<Body> {
    let p = d.parts.held(id).filter(|p| types.contains(&p.ty) && !is_omitted(p))?;
    let mesh = list_mesh(p).filter(|m| m.faces() > 0)?.clone();
    let bounds = box_of(mesh.shape.pos.view().iter())?;
    Some(Body { id, mesh, bounds })
}

/// Whether two boxes come within `by` of each other; with less than 0, whether they share as much.
fn near(a: &Bounds, b: &Bounds, by: f64) -> bool {
    (0..3).all(|k| a.min[k] - by <= b.max[k] && b.min[k] - by <= a.max[k])
}

/// The three, in the list's order.
pub fn furnished_problems(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<Problem>, SohError> {
    let Some(e) = c.rooms.as_ref().filter(|e| !e.rooms.is_empty()) else { return Ok(vec![]) };
    let all = owners(d, c)?;
    let mut kept: HashSet<PartId> = e.links.values().flat_map(|l| link_part_ids(l)).collect();
    kept.extend(e.rooms.values().flat_map(|r| own_parts(r)));
    let lines = c.surface.as_ref().and_then(|s| s.overlays.as_ref());
    let follows = |id: &PartId| lines.and_then(|l| l.get(id)) == Some(&OverlayMode::Follow);
    let mut by_room: HashMap<&Text, Vec<Body>> = HashMap::new();
    for (id, (room, _)) in all.iter().filter(|(id, _)| !kept.contains(id) && !follows(id)) {
        if let Some(b) = body(d, *id, &[MESH]) {
            by_room.entry(room).or_default().push(b);
        }
    }
    let (mut cross, mut gaps, mut turned) = (vec![], vec![], vec![]);
    if by_room.is_empty() {
        return Ok(cross);
    }
    let made_as_one = as_one(c);
    let name = |id: PartId| c.names.get(&id).map_or_else(|| format!("part {id}"), ToString::to_string);
    for (key, r) in e.rooms.iter() {
        let Some(bodies) = by_room.get(key) else { continue };
        for (i, a) in bodies.iter().enumerate() {
            for b in &bodies[i + 1..] {
                let together = made_as_one.get(&a.id).zip(made_as_one.get(&b.id)).is_some_and(|(x, y)| x.iter().any(|k| y.contains(k)));
                let hung = r.uses.iter().any(|u| (u.part, u.to) == (a.id, b.id) || (u.part, u.to) == (b.id, a.id));
                if together || hung || !near(&a.bounds, &b.bounds, -INTO_FT) {
                    continue;
                }
                if let Some((deep, at)) = crossing(a, b)? {
                    cross.push(interior_problem(
                        "pieces-cross",
                        format!("{} and {} in {} run {} into each other.", capital(&name(a.id)), name(b.id), r.name, long(deep)),
                        "It looks wrong where one comes out of the other, and faces that lie on each other flicker.".to_owned(),
                        "Move one of them, or leave it if it is meant.",
                        vec![a.id, b.id],
                        vec![at],
                    ));
                }
            }
        }
        gaps.extend(gaps_in(d, r, bodies, &name)?);
        turned.extend(turned_in(d, r, bodies, &name)?);
    }
    cross.extend(gaps);
    cross.extend(turned);
    Ok(cross)
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |x| x.to_uppercase().chain(c).collect())
}

/// What was made or put in as one thing, by part: placed copies of a prop, props of the ship's own library, and groups.
fn as_one(c: &Companion) -> HashMap<PartId, Vec<String>> {
    let mut out: HashMap<PartId, Vec<String>> = HashMap::new();
    let mut say = |id: PartId, key: String| out.entry(id).or_default().push(key);
    // The furniture of a placed copy of a saved room is no one thing.
    for (k, p) in c.props.iter().flat_map(|p| p.placed.iter()).filter(|(_, p)| p.room.is_none()) {
        p.parts.iter().for_each(|x| say(x.id, format!("placed {k}")));
    }
    for (k, p) in c.library.iter().flat_map(|l| l.props.iter()) {
        p.members.iter().for_each(|(_, id)| say(*id, format!("prop {k}")));
    }
    if let Some(g) = groups_of(c) {
        for (k, _) in g.iter() {
            parts_within(g, k).into_iter().for_each(|id| say(id, format!("group {k}")));
        }
    }
    out
}

// ------------------------------------------------------------------ pieces-cross

/// A mesh's triangles by where they are, each with its face.
struct Grid {
    tris: Vec<Tri>,
    face: Vec<u32>,
    grid: TriGrid,
}

static GRIDS: MeshKept<Arc<Grid>> = MeshKept::new(2000);

fn grid_of(m: &Arc<Mesh>) -> Result<Arc<Grid>, SohError> {
    GRIDS.get_or(m, 0, || {
        let pos = m.shape.pos.view();
        let (mut tris, mut face) = (vec![], vec![]);
        for f in 0..m.faces() {
            for t in m.tris(f) {
                let t = pos.tri(t).map(|p| *p);
                if !tri_collapsed(&t) {
                    tris.push(t);
                    face.push(f);
                }
            }
        }
        let grid = TriGrid::new(&tris);
        Ok(Arc::new(Grid { tris, face, grid }))
    })
}

type Crossing = Option<(f64, Vec3)>;
static CROSSING: MeshKept<Crossing> = MeshKept::new(20_000);

/// How deep two bodies go into each other where they do so most, and where that is; None for less than `INTO_FT`.
fn crossing(a: &Body, b: &Body) -> Result<Crossing, SohError> {
    CROSSING.get_or(&a.mesh, b.mesh.rev.0, || {
        // The larger one is looked up.
        let (few, many) = if a.mesh.corners_len() <= b.mesh.corners_len() { (a, b) } else { (b, a) };
        let (x, y) = (grid_of(&few.mesh)?, grid_of(&many.mesh)?);
        // How far a whole face reaches on both sides of a triangle's plane, the lesser of the two.
        let reach = |m: &Mesh, f: u32, t: &Tri| {
            let n = tri_normal(t);
            let pos = m.shape.pos.view();
            let [lo, hi] = m.corners(f).map(|c| dot(&sub(pos.at(c), &t[0]), &n)).fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], z| [lo.min(z), hi.max(z)]);
            hi.min(-lo)
        };
        let mut best: Crossing = None;
        for (i, t) in x.tris.iter().enumerate() {
            let Some(b) = box_of(t.iter()).filter(|b| near(b, &many.bounds, 0.0)) else { continue };
            for j in y.grid.near(&b.min, &b.max) {
                let u = &y.tris[j as usize];
                let deep = reach(&few.mesh, x.face[i], u);
                if deep <= best.map_or(INTO_FT, |b| b.0) {
                    continue;
                }
                let deep = deep.min(reach(&many.mesh, y.face[j as usize], t));
                if deep > best.map_or(INTO_FT, |b| b.0) && triangles_meet(t, u) {
                    let other = box_of(u.iter()).unwrap_or(b);
                    best = Some((deep, std::array::from_fn(|k| (b.min[k].max(other.min[k]) + b.max[k].min(other.max[k])) / 2.0)));
                }
            }
        }
        Ok(best)
    })
}

// ------------------------------------------------------------------ wall-gap

/// An open edge of a sheet, with the way from it into the face it ends.
#[derive(Clone, Copy)]
struct Rim {
    a: Vec3,
    b: Vec3,
    into: Vec3,
}

static RIMS: MeshKept<Arc<Vec<Rim>>> = MeshKept::new(2000);

fn rims_of(m: &Arc<Mesh>) -> Result<Arc<Vec<Rim>>, SohError> {
    RIMS.get_or(m, 0, || {
        let g = grid_of(m)?;
        let one = |a: Vec3, b: Vec3| {
            let at = mid(&a, &b);
            let way = sub(&b, &a);
            // The triangle it is a side of: the one with both its ends, or in a side that is cut finer the one its middle lies in.
            let on = |t: &&Tri| {
                let n = tri_normal(t);
                dot(&sub(&at, &t[0]), &n).abs() < 1e-3 && (0..3).any(|k| {
                    let (p, q) = (t[k], t[(k + 1) % 3]);
                    let d = sub(&q, &p);
                    let l = length(&d).max(1e-9);
                    let s = dot(&sub(&at, &p), &d) / (l * l);
                    (0.0..=1.0).contains(&s) && distance(&add_scaled(&p, &d, s), &at) < 1e-3 && length(&cross(&d, &way)) < 0.02 * l * length(&way)
                })
            };
            let lo = at.map(|x| x - 1e-3);
            let hi = at.map(|x| x + 1e-3);
            let t = g.grid.near(&lo, &hi).into_iter().map(|i| &g.tris[i as usize]).find(on)?;
            let center: Vec3 = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
            let l2 = dot(&way, &way).max(1e-12);
            let to = sub(&center, &at);
            let into = add_scaled(&to, &way, -dot(&to, &way) / l2);
            let l = length(&into);
            (l > 1e-9).then(|| Rim { a, b, into: into.map(|x| x / l) })
        };
        Ok(Arc::new(open_edges(m).into_iter().filter(|s| distance(&s.a, &s.b) >= EDGE_FT).filter_map(|s| one(s.a, s.b)).collect()))
    })
}

/// The middle of a gap, and the way one looks through it.
type Gap = (Vec3, Vec3);
static GAPS: MeshKept<Arc<Vec<Gap>>> = MeshKept::new(20_000);

/// Where open edges of two walls run beside each other without meeting.
fn gaps_between(a: &Body, b: &Body) -> Result<Arc<Vec<Gap>>, SohError> {
    GAPS.get_or(&a.mesh, b.mesh.rev.0, || {
        let (x, y) = (rims_of(&a.mesh)?, rims_of(&b.mesh)?);
        let mut out = vec![];
        for e in x.iter() {
            let long = distance(&e.a, &e.b);
            let u = sub(&e.b, &e.a).map(|v| v / long);
            for f in y.iter() {
                let v = sub(&f.b, &f.a);
                // Within about five degrees of the same way.
                if dot(&u, &v).abs() < 0.996 * length(&v) {
                    continue;
                }
                let (s, t) = (dot(&sub(&f.a, &e.a), &u), dot(&sub(&f.b, &e.a), &u));
                let (from, to) = (s.min(t).max(0.0), s.max(t).min(long));
                if to - from < EDGE_FT {
                    continue;
                }
                // From one to the other, at both ends of what they have beside each other.
                let across = [from, to].map(|k| {
                    let p = add_scaled(&e.a, &u, k);
                    let q = add_scaled(&f.a, &v, (k - s) / (t - s));
                    (p, sub(&q, &p))
                });
                let apart = across.iter().all(|(_, g)| {
                    let l = length(g);
                    // Each ends where the other begins: a panel hung before a wall has its edges beside that wall's too.
                    (GAP_FT[0]..=GAP_FT[1]).contains(&l) && dot(g, &e.into) < -0.5 * l && dot(g, &f.into) > 0.5 * l
                });
                if apart {
                    let ends = across.map(|(p, g)| add_scaled(&p, &g, 0.5));
                    out.push((mid(&ends[0], &ends[1]), cross(&u, &e.into)));
                }
            }
        }
        Ok(Arc::new(out))
    })
}

fn gaps_in(d: &Design, r: &RoomRecord, bodies: &[Body], name: &dyn Fn(PartId) -> String) -> Result<Vec<Problem>, SohError> {
    let up: Vec3 = [r.frame[2], r.frame[6], r.frame[10]];
    let high = |b: &Body| {
        let [lo, hi] = b.mesh.shape.pos.view().iter().map(|p| dot(p, &up)).fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], z| [lo.min(z), hi.max(z)]);
        hi - lo >= WALL_FT
    };
    let is_wall = |b: &&Body| b.mesh.faces() <= WALL_FACES && high(b);
    let walls: Vec<&Body> = bodies.iter().filter(is_wall).collect();
    if walls.is_empty() {
        return Ok(vec![]);
    }
    // The room's own walls, and the parts of a room that is a model, end beside those that were put in too.
    let own: Vec<Body> = own_parts(r).into_iter().filter_map(|id| body(d, id, &[ROOM, MESH])).collect();
    let mut out = vec![];
    for (i, a) in walls.iter().enumerate() {
        for b in walls[i + 1..].iter().copied().chain(&own) {
            if !near(&a.bounds, &b.bounds, GAP_FT[1]) {
                continue;
            }
            // What stands right before a gap or behind it closes it: a rib over a seam, or the room's own wall.
            let closed = |(p, way): &Gap| {
                let at = Bounds { min: *p, max: *p };
                let hides = |x: &Body| [1.0, -1.0].iter().any(|k| find_nearest_face(&x.mesh, p, &way.map(|w| w * k)).is_some_and(|hit| distance(&hit.loc, p) < ON_WALL_FT));
                bodies.iter().chain(&own).any(|x| x.id != a.id && x.id != b.id && near(&x.bounds, &at, ON_WALL_FT) && hides(x))
            };
            let at: Vec<Vec3> = gaps_between(a, b)?.iter().filter(|g| !closed(g)).map(|g| g.0).collect();
            if at.is_empty() {
                continue;
            }
            let theirs = !walls.iter().any(|w| w.id == b.id);
            out.push(interior_problem(
                "wall-gap",
                format!("There is a gap between {} and {} in {}.", name(a.id), if theirs { "the wall beside it".to_owned() } else { name(b.id) }, r.name),
                "Their edges nearly meet, and one looks through between them into the space behind the wall, or out of the ship.".to_owned(),
                "Move their edges together.",
                vec![a.id, b.id],
                at,
            ));
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ face-turned

static TURNED: MeshKept<Option<Vec3>> = MeshKept::new(20_000);

fn turned_in(d: &Arc<Design>, r: &Arc<RoomRecord>, bodies: &[Body], name: &dyn Fn(PartId) -> String) -> Result<Vec<Problem>, SohError> {
    let walls: Vec<&Arc<Mesh>> = r.parts.iter().filter(|p| p.job == OwnedJob::Surfaces).filter_map(|p| list_mesh(d.parts.held(p.part?)?)).collect();
    // By the record, which says where the room is, and its walls as they are.
    let mut asked = Print::new();
    asked.put(Arc::as_ptr(r) as usize as f64);
    r.frame.iter().for_each(|x| asked.put(*x));
    walls.iter().for_each(|m| asked.put(m.rev.0 as f64));
    let space: OnceCell<RoomSpace> = OnceCell::new();
    let mut out = vec![];
    for b in bodies {
        let at = TURNED.get_or(&b.mesh, asked.0, || {
            if space.get().is_none() {
                let _ = space.set(RoomSpace::new(d, r)?);
            }
            Ok(space.get().and_then(|s| turned_sheet(&b.mesh, s, &walls)))
        })?;
        if let Some(at) = at {
            out.push(interior_problem(
                "face-turned",
                format!("{} shows its back to {}.", capital(&name(b.id)), r.name),
                "It has no thickness, and the game doesn't draw a face from behind, so it can't be seen from there.".to_owned(),
                "Turn it round, or flip its faces, so that its front faces the room.",
                vec![b.id],
                vec![at],
            ));
        }
    }
    Ok(out)
}

/// The middle of the largest face of a sheet that has its front at a wall or outside the room and its back to the room, by most of its area; None when the part has none.
fn turned_sheet(m: &Arc<Mesh>, space: &RoomSpace, walls: &[&Arc<Mesh>]) -> Option<Vec3> {
    let key = |p: &Vec3| p.map(|x| (x * 1000.0).round() as i64);
    let ends: HashSet<[i64; 3]> = open_edges(m).iter().flat_map(|s| [key(&s.a), key(&s.b)]).collect();
    if ends.is_empty() {
        return None;
    }
    // What hangs together, and which of it is open.
    let mut sheets: HashMap<usize, (bool, Vec<Tri>)> = HashMap::new();
    for (set, t) in separate(m).into_iter().zip(mesh_tris(m)) {
        let s = sheets.entry(set).or_default();
        s.0 |= t.iter().any(|p| ends.contains(&key(p)));
        if !tri_collapsed(&t) {
            s.1.push(t);
        }
    }
    let area = |t: &Tri| length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / 2.0;
    let wall_near = |p: &Vec3, way: &Vec3| walls.iter().any(|w| find_nearest_face(w, p, way).is_some_and(|hit| distance(&hit.loc, p) < ON_WALL_FT));
    let mut worst: Option<(f64, Vec3)> = None;
    for (_, mut sheet) in sheets.into_values().filter(|s| s.0) {
        sheet.sort_by(|a, b| area(b).total_cmp(&area(a)));
        sheet.truncate(ASKED);
        let (mut all, mut back, mut first) = (0.0, 0.0, None);
        for t in &sheet {
            let (n, size) = (tri_normal(t), area(t));
            let at: Vec3 = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
            let behind = n.map(|x| -x);
            // From a little off the sheet, which may lie in the very plane of its wall.
            let open = |way: &Vec3| space.holds(&add_scaled(&at, way, OUT_FT)) && !wall_near(&add_scaled(&at, way, 0.02), way);
            all += size;
            if open(&behind) && !open(&n) {
                back += size;
                first = first.or(Some(at));
            }
        }
        if let Some(at) = first.filter(|_| back > all / 2.0 && worst.is_none_or(|w| back > w.0)) {
            worst = Some((back, at));
        }
    }
    worst.map(|w| w.1)
}
