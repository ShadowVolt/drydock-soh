// SPDX-License-Identifier: MIT
//! A room's plain floor, walls and ceiling: one Room part for them all, each surface known by its key, so
//! one wall painted or pushed out by hand leaves the others Drydock's. In the room's own frame, facing into the room.

use super::extent::{meets, part_bounds, refuse, room_bounds};
use super::cuts::part_whole;
use super::keep::made_of;
use super::kept::{MeshKept, Print, RoomKept};
use super::plan::{arrange, way, PlanMap, PlanOutline};
use super::raise::{flat, Of, Side};
use super::runs::run_surfaces;
use super::shape::{pieces_of, raise_pieces, separate, shells_of, straight_outline, ShellOptions, ROUND_WALL_FT};
use super::winding::Winding;
use super::work::Work;
use crate::build::fresh_look::{flat_attr, plain_attr, with_look};
use crate::build::hull::fold::flat_together;
use crate::build::hull::kernel::{plane_axes, signed_volume};
use crate::build::room_owned::{laid_of, matches_written, put_with_looks, states_of, written_of, Owner, OwnedState};
use crate::build::rooms::LIGHT_TRI_FT;
use crate::build::shapes::{faces_from_polygons, reverse_facing};
use crate::companion::room_look::RoomLook;
use crate::companion::rooms::link_frame;
use crate::companion::{OwnedJob, Piece, RoomRecord, RoomSurfaces, Space, Text, Written};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::HULL;
use crate::format::parts::PartId;
use crate::geometry::normals::{flat_normals, Welder};
use crate::geometry::rasterise::{mesh_tris, tri_collapsed, tri_normal, Tri};
use crate::geometry::voids::open_edges;
use crate::js::map::JsMap;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::mat4::{apply_point, identity, invert_affine, multiply, Mat4};
use crate::model::transform::transform_faces;
use crate::vec3::{add, add_scaled, cross, cross2, dot, length, scale, sub, unit_div_over, Vec2, Vec3};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// How far a hull's own inside is set in when it is copied as a room's walls ("Line it").
pub const LINING_FT: f64 = 0.05;

/// Faces, and which of them are each surface, by its key: "floor p1", "ceiling p1", "wall p1.3" (side 3 of piece p1's outline).
/// Corridors: "floor l2", "wall l2.left", with the leg's id.
#[derive(Clone)]
pub struct Surfaces {
    pub faces: Arc<Mesh>,
    pub of: JsMap<String, Vec<u32>>,
}

/// The feet of wall or floor one texture covers in a room whose record says nothing of it (companion/room_look.rs).
const TEXTURE_FT: f64 = 2.0;
/// How far into the room a surface is tried against the hull, so that one lying on the hull's own face stays.
const INTO_ROOM_FT: f64 = 0.01;

static PLAIN: RoomKept<Surfaces> = RoomKept::new(2048);

/// The plain surfaces the record asks for, before anything is cut from them. With none, the small triangle that carries the
/// light (build/rooms.rs LIGHT_TRI_FT), under no key.
pub fn plain_surfaces(r: &Arc<RoomRecord>) -> Result<Surfaces, SohError> {
    PLAIN.get_or(r, 0, || {
        let made = match &r.seen {
            Space::Run(run) => run_surfaces(run, &r.surfaces)?,
            Space::Body(b) => super::body_room::body_surfaces(r, b, &r.surfaces)?,
            s => piece_surfaces(pieces_of(s), &r.surfaces)?,
        };
        if made.faces.faces() > 0 { Ok(made) } else { Ok(Surfaces { faces: light_triangle(r)?, of: JsMap::new() }) }
    })
}

/// The answers kept for a record hold for `to` too: it differs in its frame alone.
pub fn carry_surfaces(from: &Arc<RoomRecord>, to: &Arc<RoomRecord>) {
    PLAIN.carry(from, to);
}

/// The triangle on the room's largest floor, facing down so that nobody sees it; at the room's origin when nobody walks there.
fn light_triangle(r: &Arc<RoomRecord>) -> Result<Arc<Mesh>, SohError> {
    let shells = shells_of(r)?.shells;
    let mut best = (0.0, [0.0; 3]);
    for t in shells.iter().flat_map(|s| mesh_tris(&s.faces)) {
        let n = cross(&sub(&t[2], &t[0]), &sub(&t[1], &t[0]));
        if -n[2] > best.0 {
            best = (-n[2], std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0));
        }
    }
    let ([x, y, z], k) = (best.1, LIGHT_TRI_FT / 3.0);
    // Counterclockwise seen from below.
    faces_from_polygons(&[vec![[x - k, y - k, z], [x - k, y + 2.0 * k, z], [x + 2.0 * k, y - k, z]]], Some("the room's light"))
}

/// The same for pieces alone.
pub fn piece_surfaces(pieces: &[Piece], on: &RoomSurfaces) -> Result<Surfaces, SohError> {
    let mut by: BTreeMap<Of, Vec<Vec<Vec3>>> = BTreeMap::new();
    if !pieces.is_empty() && (on.floor || on.walls || on.ceiling) {
        let room = raise_pieces(pieces, &ShellOptions { set_in_ft: Some(0.0), ..ShellOptions::default() }, ROUND_WALL_FT, true)?;
        for s in room.raised.bodies.into_iter().flat_map(|b| b.sides) {
            let wanted = match s.of {
                Of::Floor(_) => on.floor,
                Of::Ceiling(_) => on.ceiling,
                Of::Wall(..) => on.walls,
            };
            if wanted {
                // Seen from inside the room, so the other way round.
                by.entry(s.of).or_default().push(s.corners.into_iter().rev().collect());
            }
        }
    }
    let name = |of: Of| match of {
        Of::Floor(p) => format!("floor {}", pieces[p].id),
        Of::Ceiling(p) => format!("ceiling {}", pieces[p].id),
        Of::Wall(p, side) => format!("wall {}.{side}", pieces[p].id),
    };
    surfaces_from(by.into_iter().map(|(of, polys)| (name(of), polys)))
}

/// Surfaces from flat polygons of three or four corners by key, each counterclockwise seen from inside the room, with one size of
/// texture on all of them.
pub(super) fn surfaces_from(all: impl IntoIterator<Item = (String, Vec<Vec<Vec3>>)>) -> Result<Surfaces, SohError> {
    let mut b = MeshBuilder::new(0, 0);
    let mut of = JsMap::new();
    for (key, polys) in all {
        let mut mine = vec![];
        // A round wall's pieces are faces of their own; any other surface is one.
        let flat = flat_together(&polys);
        for p in polys {
            mine.extend(put(&mut b, &laid_out(&faces_from_polygons(&[p], Some("the room's surfaces"))?)));
        }
        if flat {
            b.one_face(mine.iter().copied());
        }
        of.set(key, mine);
    }
    Ok(Surfaces { faces: b.finish(None), of })
}

/// The surfaces of a room whose record says how they look: at its feet a tile, floors and ceilings on slots of their own, or all of it Plain.
pub(super) fn in_look(s: &Surfaces, look: &RoomLook) -> Surfaces {
    if look.plain {
        let flat = flat_attr();
        return Surfaces { faces: laid_by(&s.faces, look.feet, &|_| Some(&flat)), of: s.of.clone() };
    }
    let (floor, ceiling) = (plain_attr(look.floor), plain_attr(look.ceiling));
    let mut attr: Vec<Option<&[u8]>> = vec![None; s.faces.faces() as usize];
    for (key, faces) in s.of.iter() {
        let own = match key.split(' ').next() {
            Some("floor") => &floor,
            Some("ceiling") => &ceiling,
            _ => continue,
        };
        faces.iter().for_each(|f| attr[*f as usize] = Some(own));
    }
    Surfaces { faces: laid_by(&s.faces, look.feet, &|f| attr[f as usize]), of: s.of.clone() }
}

/// Faces with other normals, one for each of their corners.
pub(super) fn lit_as(m: &Arc<Mesh>, light: &[Vec3]) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    for f in 0..m.faces() {
        for c in m.corners(f) {
            b.corner(*m.shape.pos.view().at(c), light[c as usize], m.uv.at(c), m.trailer(c));
        }
        b.face(m.kind(f), m.attr(f), m.face_edges(f), None);
        b.as_in(m, f);
    }
    b.finish(Some(m))
}

fn put(b: &mut MeshBuilder, m: &Mesh) -> Vec<u32> {
    (0..m.faces()).map(|f| b.copy_face(m, f)).collect()
}

/// The ways a texture runs on a surface that looks along `n`, in the room's frame. To the right as one looks at it: across the wall, or along x
/// for a floor and a ceiling.
pub(crate) fn texture_axes(n: &Vec3) -> [Vec3; 2] {
    let right = unit_div_over(&[-n[1], n[0], 0.0], length(&[n[0], n[1], 0.0]), 0.1).unwrap_or(if n[2] > 0.0 { [1.0, 0.0, 0.0] } else { [-1.0, 0.0, 0.0] });
    [right, cross(n, &right)]
}

/// The lay of a room's walls as the room has it: what takes the ship to the room's frame, and the feet a tile.
pub(super) type Grid = (Mat4, f64);

/// None for a corridor from before looks were kept, whose walls show one picture each.
pub(super) fn grid_of(r: &RoomRecord) -> Result<Option<Grid>, SohError> {
    let feet = match crate::companion::room_look::look_in(&r.extra) {
        Some(l) => l.feet,
        None if matches!(r.seen, Space::Run(_)) => return Ok(None),
        None => TEXTURE_FT,
    };
    Ok(Some((invert_affine(&r.frame)?, feet)))
}

/// A mesh with its texture going on from a room's walls, as if it were cut out of them; `to_ship` takes it to the ship.
pub(super) fn on_grid(m: &Arc<Mesh>, to_ship: &Mat4, (to_room, feet): &Grid) -> Result<Arc<Mesh>, SohError> {
    let laid = laid_by(&*transform_faces(m, &multiply(to_room, to_ship))?, *feet, &|_| None);
    Ok(with_look(m, |_, c| laid.uv.at(c), |_| None))
}

/// Faces of a mesh in the ship with their texture laid as `laid_out` lays it, for a room that got another frame.
pub(super) fn laid_again(m: &Arc<Mesh>, faces: &HashSet<u32>, frame: &Mat4, look: Option<&RoomLook>) -> Result<Arc<Mesh>, SohError> {
    let own = laid_by(&*transform_faces(m, &invert_affine(frame)?)?, look.map_or(TEXTURE_FT, |l| l.feet), &|_| None);
    let mut b = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    for f in 0..m.faces() {
        if !faces.contains(&f) {
            b.copy_face(m, f);
            continue;
        }
        for c in m.corners(f) {
            b.corner(*m.shape.pos.view().at(c), *m.nrm.view().at(c), own.uv.at(c), m.trailer(c));
        }
        b.face(m.kind(f), m.attr(f), m.face_edges(f), None);
        b.as_in(m, f);
    }
    Ok(b.finish(Some(m)))
}

/// Faces with their texture laid by the room's own feet, upright on walls: a wall that grows keeps its texture's size, and two pieces of
/// one wall go on in each other.
fn laid_out(m: &Arc<Mesh>) -> Arc<Mesh> {
    laid_by(m, TEXTURE_FT, &|_| None)
}

/// The same at other feet a texture, with other attributes where `attr` gives some.
fn laid_by<'a>(m: &Mesh, feet: f64, attr: &dyn Fn(u32) -> Option<&'a [u8]>) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    let pos = m.shape.pos.view();
    for f in 0..m.faces() {
        let n = pos.tris_of(m.tris(f)).next().map_or([0.0, 0.0, 1.0], |t| tri_normal(&t.map(|p| *p)));
        let [right, up] = texture_axes(&n);
        for c in m.corners(f) {
            let p = pos.at(c);
            b.corner(*p, *m.nrm.view().at(c), [dot(p, &right) / feet, dot(p, &up) / feet], m.trailer(c));
        }
        b.face(m.kind(f), attr(f).unwrap_or(m.attr(f)), m.face_edges(f), None);
        b.as_in(m, f);
    }
    b.finish(None)
}

// ------------------------------------------------------------------ cutting flat surfaces

/// A plane with axes of its own: x to the right and y up as one looks at its front, which `n` points out of.
pub(super) struct Flat {
    pub n: Vec3,
    pub o: Vec3,
    pub x: Vec3,
    pub y: Vec3,
}

impl Flat {
    fn of(n: &Vec3, on: &Vec3) -> Flat {
        let [x, y] = plane_axes(n);
        Flat { n: *n, o: scale(n, dot(n, on)), x, y }
    }

    pub fn flat(&self, p: &Vec3) -> Vec2 {
        let e = sub(p, &self.o);
        [dot(&e, &self.x), dot(&e, &self.y)]
    }

    pub fn tall(&self, p: &[f64]) -> Vec3 {
        add_scaled(&add_scaled(&self.o, &self.x, p[0]), &self.y, p[1])
    }
}

/// Surfaces with some of each taken away. For every flat stretch, `cuts` gives closed outlines in its plane, and `keeps` says of a place, from
/// the outlines over it by number, whether it stays. A stretch nothing is taken from keeps its faces as they are.
pub(super) fn cut_flat(s: &Surfaces, cuts: &dyn Fn(&Flat) -> Vec<Vec<Vec2>>, keeps: &dyn Fn(&Flat, &[u32]) -> bool) -> Result<Surfaces, SohError> {
    let m = &s.faces;
    let pos = m.shape.pos.view();
    let mut b = MeshBuilder::new(0, 0);
    let mut of = JsMap::new();
    for (key, faces) in s.of.iter() {
        let mut planes: Vec<(Flat, Vec<u32>)> = vec![];
        for f in faces {
            let Some(t) = pos.tris_of(m.tris(*f)).next().map(|t| t.map(|p| *p)) else { continue };
            let n = tri_normal(&t);
            match planes.iter_mut().find(|(p, _)| dot(&p.n, &n) > 1.0 - 1e-9 && t.iter().all(|q| dot(&sub(q, &p.o), &p.n).abs() < 1e-4)) {
                Some(p) => p.1.push(*f),
                None => planes.push((Flat::of(&n, &t[0]), vec![*f])),
            }
        }
        let mut mine = vec![];
        for (plane, faces) in planes {
            let mut plan: Vec<PlanOutline> = cuts(&plane).into_iter().zip(1..).map(|(points, id)| PlanOutline { id, points }).collect();
            for f in &faces {
                plan.extend(pos.tris_of(m.tris(*f)).map(|t| PlanOutline { id: 0, points: t.iter().map(|p| plane.flat(p)).collect() }));
            }
            let map = arrange(&plan)?;
            let on = |c: &super::plan::PlanArea| c.over.first() == Some(&0);
            let stays: Vec<bool> = map.cells.iter().map(|c| on(c) && keeps(&plane, &c.over[1..].iter().map(|i| i - 1).collect::<Vec<_>>())).collect();
            if map.cells.iter().zip(&stays).all(|(c, k)| *k || !on(c)) {
                mine.extend(faces.iter().map(|f| b.copy_face(m, *f)));
                continue;
            }
            for p in areas_of(&map, &stays)? {
                let corners: Vec<Vec3> = p.iter().map(|p| plane.tall(p)).collect();
                mine.extend(put(&mut b, &laid_out(&faces_from_polygons(&[corners], Some("the room's surfaces"))?)));
            }
        }
        if !mine.is_empty() {
            of.set(key.clone(), mine);
        }
    }
    Ok(Surfaces { faces: b.finish(None), of })
}

/// The cells of a map that stay, joined and cut into flat pieces of three or four corners, counterclockwise.
fn areas_of(map: &PlanMap, stays: &[bool]) -> Result<Vec<Vec<Vec2>>, SohError> {
    let mut edges: HashSet<(u32, u32)> = HashSet::new();
    let mut order = vec![];
    for l in map.cells.iter().zip(stays).filter(|x| *x.1).flat_map(|x| &x.0.loops) {
        for (i, a) in l.iter().enumerate() {
            let e = (*a, l[(i + 1) % l.len()]);
            edges.insert(e);
            order.push(e);
        }
    }
    order.retain(|e| !edges.contains(&(e.1, e.0)));
    let ends = bare(order, &map.points);
    if ends.is_empty() {
        return Ok(vec![]);
    }
    let mut sides: Vec<Side> = vec![];
    flat(&mut sides, &map.points, &ends, Of::Floor(0), &|_| 0.0, false)?;
    Ok(sides.iter().map(|s| s.corners.iter().map(|p| [p[0], p[1]]).collect()).collect())
}

/// A border's edges without the corners on a straight run.
fn bare(mut edges: Vec<(u32, u32)>, points: &[Vec2]) -> Vec<(u32, u32)> {
    let mut i = 0;
    while i < edges.len() {
        let (a, v) = edges[i];
        let on: Vec<usize> = (0..edges.len()).filter(|j| edges[*j].0 == v).collect();
        let once = edges.iter().filter(|e| e.1 == v).count() == 1;
        if let ([j], true) = (&on[..], once) {
            let c = edges[*j].1;
            let (p, q, r) = (&points[a as usize], &points[v as usize], &points[c as usize]);
            if let Some(d) = way(p, r).filter(|_| c != a && !edges.contains(&(c, a))) {
                let e = [q[0] - p[0], q[1] - p[1]];
                if cross2(&d, &e).abs() <= 0.0015 && d[0] * e[0] + d[1] * e[1] > 0.0 && (r[0] - q[0]) * d[0] + (r[1] - q[1]) * d[1] > 0.0 {
                    edges[i].1 = c;
                    edges.remove(*j);
                    i = if *j < i { i - 1 } else { i };
                    continue;
                }
            }
        }
        i += 1;
    }
    edges
}

/// Closed faces where a plane cuts them: closed outlines in the plane, each with the set of joined faces it is from.
#[derive(Clone, Default)]
struct Solid {
    ids: Vec<([u32; 3], usize)>,
    at: Vec<Vec3>,
    /// 1 for a set that faces outward, -1 for a hollow in one.
    turn: Vec<i32>,
}

impl Solid {
    fn new(faces: &Arc<Mesh>) -> Solid {
        let mut w = Welder::new();
        let sets = separate(faces);
        let ids: Vec<([u32; 3], usize)> = mesh_tris(faces).map(|t| t.map(|p| w.id(&p))).zip(sets).collect();
        let at: Vec<Vec3> = (0..w.count() as u32).map(|i| w.at(i)).collect();
        let mut volume = vec![0.0; ids.iter().map(|x| x.1 + 1).max().unwrap_or(0)];
        for (t, set) in &ids {
            let [a, b, c] = t.map(|i| at[i as usize]);
            volume[*set] -= dot(&a, &cross(&b, &c));
        }
        Solid { ids, at, turn: volume.into_iter().map(|v| if v < 0.0 { -1 } else { 1 }).collect() }
    }

    /// Takes another in, its places by a matrix.
    fn add(&mut self, o: &Solid, m: &Mat4) {
        let (at, set) = (self.at.len() as u32, self.turn.len());
        self.ids.extend(o.ids.iter().map(|(t, s)| (t.map(|i| i + at), s + set)));
        self.at.extend(o.at.iter().map(|p| apply_point(m, p)));
        self.turn.extend(&o.turn);
    }

    fn corners(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        self.ids.iter().map(|(t, _)| t.map(|i| self.at[i as usize]))
    }

    fn section(&self, f: &Flat) -> Vec<(usize, Vec<Vec2>)> {
        let over: Vec<f64> = self.at.iter().map(|p| dot(&sub(p, &f.o), &f.n)).collect();
        let above = |i: u32| over[i as usize] >= 0.0;
        // Each triangle the plane cuts joins two of its edges, and every edge has two triangles.
        let mut joins: BTreeMap<(u32, u32), Vec<(u32, u32)>> = BTreeMap::new();
        let mut set_of = HashMap::new();
        for (t, set) in &self.ids {
            let cut: Vec<(u32, u32)> = (0..3).map(|k| (t[k], t[(k + 1) % 3])).filter(|(a, b)| above(*a) != above(*b)).map(|(a, b)| (a.min(b), a.max(b))).collect();
            if let [a, b] = cut[..] {
                joins.entry(a).or_default().push(b);
                joins.entry(b).or_default().push(a);
                set_of.insert(a, *set);
            }
        }
        let place = |(a, b): (u32, u32)| {
            let t = over[a as usize] / (over[a as usize] - over[b as usize]);
            f.flat(&crate::vec3::lerp(&self.at[a as usize], &self.at[b as usize], t))
        };
        let mut out = vec![];
        while let Some(first) = joins.iter().find(|x| !x.1.is_empty()).map(|x| *x.0) {
            let (mut at, mut ring) = (first, vec![]);
            while let Some(next) = joins.get_mut(&at).and_then(Vec::pop) {
                ring.push(place(at));
                if let Some(l) = joins.get_mut(&next) {
                    if let Some(i) = l.iter().position(|x| *x == at) {
                        l.remove(i);
                    }
                }
                at = next;
            }
            if ring.len() >= 3 {
                out.push((set_of.get(&first).copied().unwrap_or(0), ring));
            }
        }
        out
    }
}

/// Cut to the hull: what lies outside it goes. Keys stay with their faces.
pub fn cut_to_hull(s: &Surfaces, HullRound(solid): &HullRound) -> Result<Surfaces, SohError> {
    let moved = |f: &Flat| Flat { n: f.n, o: add_scaled(&f.o, &f.n, INTO_ROOM_FT), x: f.x, y: f.y };
    let kept: std::cell::RefCell<Vec<usize>> = std::cell::RefCell::new(vec![]);
    cut_flat(
        s,
        &|f| {
            let (sets, rings): (Vec<usize>, Vec<Vec<Vec2>>) = solid.section(&moved(f)).into_iter().unzip();
            *kept.borrow_mut() = sets;
            rings
        },
        &|_, over| {
            let sets = kept.borrow();
            let mut odd: BTreeMap<usize, bool> = BTreeMap::new();
            over.iter().for_each(|i| *odd.entry(sets[*i as usize]).or_default() ^= true);
            odd.iter().filter(|x| *x.1).map(|x| solid.turn[*x.0]).sum::<i32>() > 0
        },
    )
}

/// A closed Hull part's shape, in the ship.
struct HullShape {
    solid: Solid,
    round: Winding,
}

/// None for faces that don't close, kept too.
type ShapeKept = Option<Arc<HullShape>>;
/// By a part's faces, and the holes in them that were closed for it.
static SHAPES: MeshKept<ShapeKept> = MeshKept::new(256);

impl HullShape {
    fn of(m: &Arc<Mesh>) -> ShapeKept {
        let closed = m.faces() > 0 && open_edges(m).is_empty() && signed_volume(m) > 0.0;
        // The game stores triangles clockwise.
        closed.then(|| Arc::new(HullShape { solid: Solid::new(m), round: Winding::new(mesh_tris(m).map(|[a, b, c]| [c, b, a]).collect()) }))
    }

    fn holds(&self, p: &Vec3) -> bool {
        self.round.at(p) > 0.5
    }
}

/// The closed Hull parts whose box holds or meets a box. One that is open only where Drydock cut a door, window or entrance through it
/// counts as closed there: a hull of one skin is a sheet, so it has an open rim round every such hole.
fn closed_hulls(w: &Work, near: &crate::vec3::Bounds) -> Result<Vec<(PartId, Arc<HullShape>)>, SohError> {
    let mut out = vec![];
    for p in w.design().parts.iter().filter(|p| p.ty == HULL && part_bounds(p).is_some_and(|b| meets(&b, near))) {
        for m in p.meshes() {
            let mut shape = SHAPES.get_or(m, 0, || Ok(HullShape::of(m)))?;
            if shape.is_none() {
                if let Some(holes) = holes_print(w, p.id) {
                    shape = SHAPES.get_or(m, holes, || Ok(part_whole(w, p.id)?.as_ref().and_then(HullShape::of)))?;
                }
            }
            out.extend(shape.map(|s| (p.id, s)));
        }
    }
    Ok(out)
}

/// Which holes Drydock keeps in a part, and where they and their links are, as one number. None when it keeps none.
fn holes_print(w: &Work, part: PartId) -> Option<u64> {
    let (e, mut h, mut any) = (w.rooms(), Print::new(), false);
    for l in e.links.values() {
        for c in made_of(l).cuts.iter().filter(|c| c.part == part) {
            any = true;
            c.at.iter().chain(link_frame(&e, l).iter().flatten()).chain(c.rim.iter().flat_map(|r| &r.at)).for_each(|x| h.put(*x));
        }
    }
    let hash_room_cut = |h: &mut Print, c: &super::room_hull::RoomHullCut| {
        h.put(c.whole.len() as f64);
        h.put(c.made.len() as f64);
        for s in &c.made {
            s.mid.iter().chain(&s.nrm).chain([&s.area]).for_each(|x| h.put(*x));
        }
    };
    for rec in super::canopy::canopy_records(&e) {
        for c in rec.cuts.iter().filter(|c| c.part == part) {
            any = true;
            h.put(f64::from(rec.window.0));
            hash_room_cut(&mut h, c);
        }
    }
    for r in e.rooms.values() {
        for c in super::room_hull::room_hull_cuts(r).iter().filter(|c| c.part == part) {
            any = true;
            hash_room_cut(&mut h, c);
        }
    }
    any.then_some(h.0)
}

/// The closed hull round a room, in its frame.
pub struct HullRound(Solid);

impl HullRound {
    /// Some closed shapes, in one frame.
    pub(super) fn of<'a>(shapes: impl IntoIterator<Item = &'a Arc<Mesh>>) -> HullRound {
        let mut all = Solid::default();
        shapes.into_iter().for_each(|m| all.add(&Solid::new(m), &identity()));
        HullRound(all)
    }
}

/// The Hull parts round a room: None where the room meets no hull, and for a room that stands on the outside of it.
pub fn hull_round(w: &Work, r: &RoomRecord) -> Result<Option<HullRound>, SohError> {
    let Some(b) = room_bounds(Some(w.design()), r) else { return Ok(None) };
    let hulls = closed_hulls(w, &b)?;
    let crosses = |h: &HullShape| h.solid.corners().any(|t| crate::vec3::box_of(&t).is_some_and(|x| meets(&x, &b)));
    if !hulls.iter().any(|(_, h)| crosses(h)) {
        return Ok(None);
    }
    let middles: Vec<Vec3> = match &r.seen {
        Space::Run(run) => std::iter::once(&run.start).chain(run.legs.iter().map(|l| &l.to)).map(|p| [p[0], p[1], p[2] + run.height / 2.0]).collect(),
        Space::Body(b) => crate::vec3::box_of(&super::body_room::body_corners(&crate::model::mat4::identity(), b)).map(|x| crate::vec3::lerp(&x.min, &x.max, 0.5)).into_iter().collect(),
        s => pieces_of(s)
            .iter()
            .map(|p| {
                let l = straight_outline(&p.outline, 0.5).0;
                let at = [0, 1].map(|k| l.iter().map(|q| q[k]).sum::<f64>() / l.len() as f64);
                [at[0], at[1], (super::shape::floor_at(&p.floor, &at) + super::shape::ceiling_at(p, &at)) / 2.0]
            })
            .collect(),
    };
    let held = middles.iter().map(|p| apply_point(&r.frame, p)).filter(|p| hulls.iter().any(|(_, h)| h.holds(p))).count();
    if held * 2 <= middles.len() {
        return Ok(None);
    }
    let to_room = invert_affine(&r.frame)?;
    let mut all = Solid::default();
    hulls.iter().for_each(|(_, h)| all.add(&h.solid, &to_room));
    Ok(Some(HullRound(all)))
}

// ------------------------------------------------------------------ paint

/// A reshaped surface that keeps the user's paint. With the same corners, the old triangles stay and only their points move, as
/// `moved` says, so painted borders keep their widths. Where that would fold one over, or the corners differ, each new face
/// takes paint and texture from the old face under its middle. Normals are worked out again either way.
pub fn carry_surface(old: &Arc<Mesh>, wanted: &Arc<Mesh>, moved: &dyn Fn(&Vec3) -> Option<Vec3>) -> Result<Arc<Mesh>, SohError> {
    if let Some(m) = with_points_moved(old, moved) {
        if matches_written(&m, &identity(), &written_of(wanted, &identity())) {
            return Ok(flat_normals(&m));
        }
    }
    let laid: Vec<_> = (0..old.faces()).flat_map(|f| laid_of(old, f)).collect();
    let mut b = MeshBuilder::new(0, 0);
    (0..wanted.faces()).for_each(|f| put_with_looks(&mut b, wanted, f, &laid, old));
    Ok(flat_normals(&b.finish(None)))
}

/// The old triangles on their moved points, the texture staying where it was on the wall. None when one has no place to go or folds over.
fn with_points_moved(old: &Arc<Mesh>, moved: &dyn Fn(&Vec3) -> Option<Vec3>) -> Option<Arc<Mesh>> {
    let mut b = MeshBuilder::new(old.corners_len() / 3, old.faces() as usize);
    let pos = old.shape.pos.view();
    for f in 0..old.faces() {
        let mut laid = laid_of(old, f);
        for t in old.tris(f) {
            let was = pos.tri(t).map(|p| *p);
            let l = laid.next()?;
            let at = [moved(&was[0])?, moved(&was[1])?, moved(&was[2])?];
            if tri_collapsed(&at) || dot(&tri_normal(&at), &tri_normal(&was)) < 0.5 {
                return None;
            }
            let n = tri_normal(&at);
            for (p, c) in at.iter().zip(t * 3..) {
                let e = sub(p, &l.tri[0]);
                b.corner(*p, n, [l.uv0[0] + dot(&e, &l.gu), l.uv0[1] + dot(&e, &l.gv)], old.trailer(c));
            }
        }
        b.face(old.kind(f), old.attr(f), &[], None);
        b.as_in(old, f);
    }
    Some(b.finish(None))
}

/// How the points of a flat surface go when its outline changes from `old` to `new` with as many corners: a corner to its corner, a point on a
/// side to that side, and any other stays where it is on the wall. None when the corners don't pair off.
pub(super) fn corners_moved(old: &Written, new: &Written) -> Option<impl Fn(&Vec3) -> Option<Vec3>> {
    let loops = |w: &Written| -> Option<Vec<Vec<Vec3>>> {
        let [area] = &w[..] else { return None };
        Some(area.iter().map(|l| l.as_chunks::<3>().0.iter().map(|q| q.map(|x| x / 1000.0)).collect()).collect())
    };
    let (from, to) = (loops(old)?, loops(new)?);
    if from.len() != to.len() || from.iter().zip(&to).any(|(a, b)| a.len() != b.len()) {
        return None;
    }
    // Each loop turned to where its corners move least.
    let mut pairs: Vec<Vec<(Vec3, Vec3)>> = vec![];
    for (a, b) in from.iter().zip(&to) {
        let n = a.len();
        let far = |s: usize| (0..n).map(|i| length(&sub(&a[i], &b[(i + s) % n]))).sum::<f64>();
        let s = (0..n).min_by(|x, y| far(*x).total_cmp(&far(*y)))?;
        pairs.push((0..n).map(|i| (a[i], b[(i + s) % n])).collect());
    }
    let normal = crate::vec3::newell(to.first()?);
    let n = unit_div_over(&normal, length(&normal), 1e-9)?;
    let on = *to.first()?.first()?;
    const NEAR: f64 = 0.01;
    Some(move |p: &Vec3| {
        if let Some((_, q)) = pairs.iter().flatten().find(|(a, _)| length(&sub(a, p)) <= NEAR) {
            return Some(*q);
        }
        let kept = add_scaled(p, &n, dot(&sub(&on, p), &n));
        let nearest = |p: &Vec3, a: &Vec3, b: &Vec3| {
            let d = sub(b, a);
            let t = (dot(&sub(p, a), &d) / dot(&d, &d).max(1e-12)).clamp(0.0, 1.0);
            add_scaled(a, &d, t)
        };
        for l in &pairs {
            for (i, (a, c)) in l.iter().enumerate() {
                let (b, d) = &l[(i + 1) % l.len()];
                if length(&sub(&nearest(p, a, b), p)) <= NEAR {
                    return Some(nearest(&kept, c, d));
                }
            }
        }
        Some(kept)
    })
}

/// How often the copy of a hull goes half as far from it where it would turn over, before it stays on the hull.
const NEARER_ROUNDS: usize = 6;

/// The hull's inner faces round a point in the ship, copied to face into the room and set in by LINING_FT; and the links whose holes in those
/// hull parts the copy covers, to be cut through it as well.
pub fn hull_lining(w: &Work, at: &Vec3) -> Result<(Arc<Mesh>, Vec<Text>), SohError> {
    let parts: Vec<PartId> = closed_hulls(w, &crate::vec3::Bounds { min: *at, max: *at })?.into_iter().filter(|(_, h)| h.holds(at)).map(|h| h.0).collect();
    let hulls: Vec<Arc<Mesh>> = parts.iter().filter_map(|id| part_whole(w, *id).transpose()).collect::<Result<_, _>>()?;
    if hulls.is_empty() {
        return refuse("there is no closed Hull part round this place, so it has no inside to line");
    }
    let links = w.rooms();
    let mut b = MeshBuilder::new(0, 0);
    for m in &hulls {
        let mut w = Welder::new();
        let mut round: Vec<Vec<Vec3>> = vec![];
        for t in mesh_tris(m).filter(|t| !tri_collapsed(t)) {
            for p in &t {
                let i = w.id(p) as usize;
                round.resize(round.len().max(i + 1), vec![]);
                round[i].push(tri_normal(&t));
            }
        }
        // Each corner goes to where all its faces, moved in, still meet; found by going to one after another.
        let mut steps: Vec<Vec3> = round
            .iter()
            .map(|ns| {
                let mut s = [0.0; 3];
                for _ in 0..50 {
                    for n in ns {
                        s = add_scaled(&s, n, -LINING_FT - dot(n, &s));
                    }
                }
                // Where they don't meet inside, it stays on the hull.
                if ns.iter().any(|n| dot(n, &s) > 0.0) { [0.0; 3] } else { s }
            })
            .collect();
        // In a crease with less room than that a face would turn over and come out of the hull: there the copy goes nearer to it.
        let tris: Vec<(Tri, [usize; 3])> = mesh_tris(m).filter(|t| !tri_collapsed(t)).filter_map(|t| Some((t, [w.find(&t[0])? as usize, w.find(&t[1])? as usize, w.find(&t[2])? as usize]))).collect();
        for round in 0..NEARER_ROUNDS {
            let turned: Vec<usize> = tris
                .iter()
                .filter(|(t, at)| {
                    let to: Tri = std::array::from_fn(|k| add(&t[k], &steps[at[k]]));
                    tri_collapsed(&to) || dot(&tri_normal(&to), &tri_normal(t)) < 0.5
                })
                .flat_map(|x| x.1)
                .collect();
            if turned.is_empty() {
                break;
            }
            let by = if round + 1 == NEARER_ROUNDS { 0.0 } else { 0.5 };
            turned.into_iter().collect::<std::collections::BTreeSet<usize>>().into_iter().for_each(|i| steps[i] = scale(&steps[i], by));
        }
        let pos = m.shape.pos.view();
        let mut moved = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
        for f in 0..m.faces() {
            for c in m.corners(f) {
                let p = pos.at(c);
                let step = w.find(p).and_then(|i| steps.get(i as usize)).copied().unwrap_or([0.0; 3]);
                moved.corner(add(p, &step), [0.0, 0.0, 1.0], m.uv.at(c), &[]);
            }
            moved.face(m.kind(f), &[0], &[], None);
            moved.as_in(m, f);
        }
        put(&mut b, &reverse_facing(&moved.finish(None)));
    }
    let covered = links.links.iter().filter(|(_, l)| made_of(l).cuts.iter().any(|c| parts.contains(&c.part))).map(|x| x.0.clone()).collect();
    Ok((b.finish(None), covered))
}

/// What the user would lose by turning surfaces off, in words: the painted ones, by name. One changed by hand is theirs, and stays.
pub fn paint_lost(d: &Arc<Design>, r: &RoomRecord, after: &RoomSurfaces) -> Result<Vec<String>, SohError> {
    let parts: Vec<_> = r.parts.iter().filter(|p| p.job == OwnedJob::Surfaces && p.surfaces.is_some()).cloned().collect();
    let mut out = vec![];
    for s in states_of(d, &Owner { frame: r.frame, parts, others: None })? {
        let gone = match s.key.split(' ').next() {
            // A platform's slab goes by its floor.
            Some("floor" | "side" | "under") => r.surfaces.floor && !after.floor,
            Some("ceiling") => r.surfaces.ceiling && !after.ceiling,
            Some("wall") => r.surfaces.walls && !after.walls,
            _ => false,
        };
        match s.state {
            OwnedState::Follows if gone && s.painted => out.push(format!("the paint on {}", s.key)),
            _ => {}
        }
    }
    Ok(out)
}
