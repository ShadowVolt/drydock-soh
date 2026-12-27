// SPDX-License-Identifier: MIT
//! What of a room is at a place. Asked for each frame that the pointer moves, in ships of hundreds of rooms: it goes by the records alone (`piece_surfaces`, `run_surfaces`, kept by
//! record), never by drawn faces, and looks at the boxes of the rooms first.
//!
//! - Near a corner an edge wins over a wall, and a rim over an edge. Neither is offered for a thing smaller than twice `near_ft`.
//! - Of two rooms at one wall the one on the side the viewer looks from is meant, unless the ask names one.
//! - A stretch of a wall is 8 ft about the pointer, or all of a wall that isn't much longer, and never goes past a corner or an opening.
//! - A model's walls and those of a room from a hull part have no names. One is held by the place it was taken at, 8 ft about it, and its stretch counts from there.
//! - A platform is held by its floor and the edges of that. Its walls and its top are nowhere to be seen.

use super::pieces::{HALLWAY_HIGH_FT, SLAB_FT};
use super::section::{mesh_box, model_of, near, plainer, Walls};
use super::skin::{box_run, chain_strip, end_strip, find_piece, leg_of_wall, leg_strip, met_from_inside, nearest_on, piece_strip, skin, space_of, wall_chain, Line, Skin, Strip, UP};
use super::{named_in, Grab, GrabAsk, Held, Named, RimSide, Which};
use crate::build::hull::kernel::closest_on_tri;
use crate::build::path_frames::col;
use crate::build::rooms::list_mesh;
use crate::companion::{Belongs, Companion, GravityArea, GravityDown, InteriorLight, LightArea, LinkEnd, RoomLinkKind, RoomRecord, RoomSurfaces, RoomsEntry, Run, Space, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::HULL as HULL_PART;
use crate::format::parts::PartId;
use crate::geometry::rasterise::tri_normal;
use crate::geometry::walls::{point_tri_distance, skin_of_faces};
use crate::interior::extent::{grown, holds, part_bounds, room_bounds};
use crate::interior::given::RoomRef;
use crate::interior::kept::RoomKept;
use crate::interior::openings::{box2, openings_of, Opening};
use crate::interior::platforms::{floats_at, platform_of};
use crate::interior::read::{found_rooms, largest_first, pieces_of_set};
use crate::interior::runs::{leg_place, RunEnd};
use crate::interior::shape::{heights_at, pieces_hold, pieces_of};
use crate::interior::work::room_key;
use crate::mesh::Mesh;
use crate::model::mat4::{apply_point, apply_vector, invert_affine, multiply, Mat4};
use crate::vec3::{add, add_scaled, box_of, cross, dot, scale, Bounds, Vec2, Vec3};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

/// A first stretch of a wall, and up to how long a wall is taken whole, for a human (interior/players.rs).
pub(super) const STRETCH_FT: f64 = 8.0;
const TAKEN_WHOLE_FT: f64 = 12.0;
/// How far a place may be off a room's surface and still be on it. A room of a ship made elsewhere is known by where people walk in it, which stands off its walls.
const ON_FT: f64 = 0.3;
const FOUND_ON_FT: f64 = 3.0;
/// What `Grab::of` calls a wall that has no name of its own: one of a model, or of the hull.
pub(in crate::interior) const HULL: &str = "hull";
/// A model's face is a wall when it is steeper than 45 degrees: the most that its way out goes up or down.
const STEEP: f64 = std::f64::consts::FRAC_1_SQRT_2;
/// An opening's foot is a sill from this far over the lower room's floor.
pub(super) const SILL_FT: f64 = 3.0;

/// A room as a hand has it: one that is kept, or one that was found and has a record made up for it.
#[derive(Clone)]
pub(super) struct Room {
    pub name: RoomRef,
    /// None for a found one.
    pub key: Option<Text>,
    pub r: Arc<RoomRecord>,
    pub which: Which,
}

impl Room {
    pub fn space(&self) -> Option<&Space> {
        space_of(&self.r, self.which)
    }

    pub fn skin(&self) -> Result<Arc<Skin>, SohError> {
        skin(&self.r, self.which)
    }

    /// Its path; for a room of one box the one it has once it is bent.
    pub fn run(&self) -> Option<Run> {
        match self.space()? {
            Space::Run(run) => Some(run.clone()),
            s => box_run(pieces_of(s)),
        }
    }

    pub fn strip(&self, wall: &Text, whole: bool) -> Result<Option<Strip>, SohError> {
        Ok(match self.space() {
            Some(Space::Run(run)) => leg_of_wall(run, wall).map(|(l, left)| leg_strip(run, l, left)).transpose()?,
            Some(s) if whole => chain_strip(&*self.skin()?, pieces_of(s), wall),
            Some(s) => find_piece(pieces_of(s), wall).and_then(|(p, i)| piece_strip(p, i)),
            None => None,
        })
    }

    /// Whether people float at a place of it, in its frame.
    pub fn floats(&self, d: &Arc<Design>, at: &Vec3) -> Result<bool, SohError> {
        if self.key.is_none() {
            return floats_at(d, &apply_point(&self.r.frame, at));
        }
        let here = |g: &&GravityArea| g.pieces.as_ref().is_some_and(|l| pieces_of(&self.r.seen).iter().any(|p| l.contains(&p.id) && pieces_hold(std::slice::from_ref(p), at)));
        // The first area is everywhere that the others aren't.
        Ok(self.r.gravity.iter().skip(1).find(here).or(self.r.gravity.first()).is_some_and(|g| !g.on))
    }

    /// What was found in the room's frame, as the page has it.
    #[allow(clippy::too_many_arguments)]
    fn grab(&self, held: Held, of: Text, at: &Vec3, out: &Vec3, up: &Vec3, stretch: Vec2, lines: Vec<Vec<Vec3>>, whole: bool) -> Grab {
        let m = &self.r.frame;
        let way = |v: &Vec3| apply_vector(m, v).map(|x| x + 0.0);
        let lines = lines.into_iter().map(|l| l.iter().map(|p| apply_point(m, p)).collect()).collect();
        Grab { held, room: self.name.clone(), of, at: apply_point(m, at), out: way(out), up: way(up), stretch, lines, found: self.key.is_none(), whole, space: (self.which == Which::Walked).then_some(Which::Walked) }
    }
}

// ------------------------------------------------------------------ rooms nobody keeps yet

struct Found {
    first: PartId,
    parts: Vec<PartId>,
    look_only: bool,
    bounds: Option<Bounds>,
    record: OnceLock<Option<Arc<RoomRecord>>>,
}

type FoundIn = (Weak<Design>, Weak<Companion>, Arc<Vec<Found>>);
static FOUND: Mutex<Option<FoundIn>> = Mutex::new(None);

fn found_in(d: &Arc<Design>, c: &Arc<Companion>) -> Arc<Vec<Found>> {
    let mut held = FOUND.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((x, y, l)) = &*held {
        if std::ptr::eq(x.as_ptr(), Arc::as_ptr(d)) && std::ptr::eq(y.as_ptr(), Arc::as_ptr(c)) {
            return l.clone();
        }
    }
    let one = |f: crate::interior::read::FoundRoom| {
        let boxes: Vec<Vec3> = f.parts.iter().filter_map(|id| part_bounds(d.parts.held(*id)?)).flat_map(|b| [b.min, b.max]).collect();
        Found { first: f.parts[0], bounds: box_of(&boxes), look_only: f.look_only, parts: f.parts, record: OnceLock::new() }
    };
    let all = Arc::new(found_rooms(d, c).into_iter().map(one).collect::<Vec<_>>());
    *held = Some((Arc::downgrade(d), Arc::downgrade(c), all.clone()));
    all
}

impl Found {
    /// The record it gets when somebody has Drydock keep it, as far as its shape goes (read.rs `adopt`). None for one whose shape can't be read, which is held as a whole.
    fn record(&self, d: &Arc<Design>) -> Result<Option<Arc<RoomRecord>>, SohError> {
        if let Some(r) = self.record.get() {
            return Ok(r.clone());
        }
        let mut set = self.parts.clone();
        largest_first(d, &mut set);
        let drawn = if self.look_only { None } else { pieces_of_set(d, &set)? };
        let made = drawn.map(|(frame, pieces)| {
            let none = RoomSurfaces { floor: false, walls: false, ceiling: false };
            Arc::new(RoomRecord {
                name: "".into(), frame, seen: Space::Pieces(pieces), walked: Walked::Seen, surfaces: none,
                light: vec![LightArea { group: "".into(), light: InteriorLight::Bright, sunlit: false, pieces: None, fix: None }],
                gravity: vec![GravityArea { on: true, down: GravityDown::Flat { dir: [0.0, 0.0, -1.0] }, weightless: false, pieces: None, turn_deg: None }],
                crew: false, access: 0, sight: false, corridor: false, inside: vec![], belongs: Belongs::default(), open_edges: vec![], note: None, uses: vec![], parts: vec![], crawl: false, extra: None,
            })
        });
        Ok(self.record.get_or_init(|| made).clone())
    }
}

/// The room a name stands for, found ones among them.
pub(super) fn room_named(d: &Arc<Design>, c: &Arc<Companion>, name: &RoomRef, which: Which) -> Result<Option<Room>, SohError> {
    if let Ok(key) = room_key(c, name) {
        let r = c.rooms.as_ref().and_then(|e| e.rooms.get(&key)).cloned();
        return Ok(r.map(|r| Room { name: RoomRef::Key(key.clone()), key: Some(key), r, which }));
    }
    let RoomRef::Part(id) = name else { return Ok(None) };
    let all = found_in(d, c);
    let Some(f) = all.iter().find(|f| f.parts.contains(id)) else { return Ok(None) };
    Ok(f.record(d)?.map(|r| Room { name: RoomRef::Part(f.first), key: None, r, which }))
}

// ------------------------------------------------------------------ the question

/// A room at the place asked for: what of it is there, whether the viewer sees that side, and how far off it is.
struct There {
    grab: Grab,
    faces: bool,
    far: f64,
    size: f64,
}

static BOUNDS: RoomKept<Option<Bounds>> = RoomKept::new(4096);

pub fn room_grab(d: &Arc<Design>, c: &Arc<Companion>, ask: &GrabAsk) -> Result<Option<Grab>, SohError> {
    let which = ask.space.unwrap_or(Which::Seen);
    if let (Some(name), Some(of)) = (&ask.room, &ask.of) {
        let Some(room) = room_named(d, c, name, which)? else { return Ok(None) };
        if *of == *HULL {
            return Ok(model_there(d, c, &room, ask, true)?.map(|x| x.grab));
        }
        return thing(d, c, &room, of, ask.stretch, ask.whole == Some(true));
    }
    let named = ask.room.as_ref().and_then(|r| room_key(c, r).ok());
    let mut best: Option<There> = None;
    let mut take = |x: Option<There>| {
        let Some(x) = x else { return };
        // Seen from its inside, then the nearer, then the smaller, which stands in the other.
        let rank = |t: &There| (!t.faces, (t.far * 10.0).round());
        let wins = best.as_ref().is_none_or(|b| rank(&x).0.cmp(&rank(b).0).then(rank(&x).1.total_cmp(&rank(b).1)).then(x.size.total_cmp(&b.size)).is_lt());
        if wins {
            best = Some(x);
        }
    };
    for (k, r) in c.rooms.iter().flat_map(|e| e.rooms.iter()) {
        if ask.room.is_some() && named.as_ref() != Some(k) {
            continue;
        }
        let b = BOUNDS.get_or(r, which as u64, || Ok(space_of(r, which).and_then(|s| if which == Which::Seen { room_bounds(Some(d), r) } else { box_of(&crate::interior::extent::space_corners(Some(d), &r.frame, s)) })))?;
        // A model's box is of its parts, which change without the record.
        let model = space_of(r, which).is_some_and(|s| model_of(s).is_some());
        let most = if platform_of(r).is_some() { SLAB_FT + ON_FT } else { ON_FT };
        if model || b.is_some_and(|b| holds(&grown(&b, ask.near_ft.max(most)), &ask.at)) {
            let room = Room { name: RoomRef::Key(k.clone()), key: Some(k.clone()), r: r.clone(), which };
            take(if model { model_there(d, c, &room, ask, false)? } else { there(d, c, &room, ask)? });
        }
    }
    if named.is_none() {
        let all = found_in(d, c);
        let mine = |f: &&Found| !matches!(&ask.room, Some(RoomRef::Part(id)) if !f.parts.contains(id)) && !matches!(ask.room, Some(RoomRef::Key(_)));
        for f in all.iter().filter(mine).filter(|f| f.bounds.is_some_and(|b| holds(&grown(&b, FOUND_ON_FT), &ask.at))) {
            if let Some(r) = f.record(d)? {
                take(there(d, c, &Room { name: RoomRef::Part(f.first), key: None, r, which }, ask)?);
            }
        }
    }
    Ok(best.map(|x| x.grab))
}

/// A room of a model, or of the hull's inside: a side of an opening, a steep face as a wall, and any other as the floor, by which the room is held as a whole. `named`: the wall nearest
/// the place, however far that is.
fn model_there(d: &Arc<Design>, c: &Arc<Companion>, room: &Room, ask: &GrabAsk, named: bool) -> Result<Option<There>, SohError> {
    let Some(ids) = room.space().and_then(model_of) else { return Ok(None) };
    let here = |m: &Arc<Mesh>| named || mesh_box(m).is_some_and(|b| holds(&grown(&b, ask.near_ft.max(ON_FT)), &ask.at));
    let parts: Vec<_> = ids.iter().filter_map(|id| d.parts.held(*id)).filter_map(|p| Some((list_mesh(p).filter(|m| here(m))?, p.ty == HULL_PART))).collect();
    if parts.is_empty() {
        return Ok(None);
    }
    if !named {
        if let Some(rim) = rim_there(d, c, room, ask)? {
            return Ok(Some(rim));
        }
    }
    let up = col(&room.r.frame, 2);
    let mut best: Option<(f64, [Vec3; 3], bool)> = None;
    // By its name alone it may be anywhere, though mostly the place is on it.
    for by in [ON_FT, f64::INFINITY] {
        if best.is_some() || by > ON_FT && !named {
            break;
        }
        for (m, hull) in &parts {
            let Some(s) = skin_of_faces(m) else { continue };
            near(&s, &ask.at, by, |t| {
                let far = point_tri_distance(&ask.at, &t[0], &t[1], &t[2]);
                if far <= by && best.is_none_or(|b| far < b.0) && (!named || dot(&tri_normal(&t), &up).abs() < STEEP) {
                    best = Some((far, t, *hull));
                }
            });
        }
    }
    let Some((far, t, hull)) = best else { return Ok(None) };
    let (n, at) = (tri_normal(&t), if named { closest_on_tri(&ask.at, &t) } else { ask.at });
    let faces = dot(&n, &ask.toward).abs() > 0.0;
    // Only what one sees has walls that something can go through.
    if dot(&n, &up).abs() < STEEP && model_of(&room.r.seen).is_some() {
        // A hull part's faces look out of it. Which way those of a model look nobody knows, but it is seen from its inside.
        let out = if hull || dot(&n, &ask.toward) < 0.0 { n } else { scale(&n, -1.0) };
        if let Some(grab) = model_wall(d, c, room, &at, &out, ask.stretch)? {
            return Ok(Some(There { grab, faces, far, size: f64::INFINITY }));
        }
    }
    let grab = Grab { held: Held::Floor, room: room.name.clone(), of: "p1.floor".into(), at, out: scale(&up, -1.0), up, stretch: [0.0; 2], lines: vec![], found: false, whole: true, space: None };
    Ok(Some(There { grab, faces, far, size: f64::INFINITY }))
}

/// A stretch of a wall that has no name, about a place in the ship: along the wall at that height, and as high over it as a hallway goes.
fn model_wall(d: &Arc<Design>, c: &Arc<Companion>, room: &Room, at: &Vec3, out: &Vec3, stretch: Option<Vec2>) -> Result<Option<Grab>, SohError> {
    let back = invert_affine(&room.r.frame)?;
    let (at, out) = (apply_point(&back, at), apply_vector(&back, out));
    let half = STRETCH_FT * crate::interior::players::size(c) / 2.0;
    let [from, to] = stretch.map_or([-half, half], |[a, b]| [a.min(b), a.max(b)]);
    let walls = Walls::of(d, c, &room.r, false)?;
    let reach = from.abs().max(to.abs()) + half;
    let line = |p: &Vec3, out: &Vec3, reach: f64| walls.line(p, &UP, out, reach, false).filter(|l| l.len() > 1).map(|l| Strip::over(l, &UP, 1.0));
    let Some(s) = line(&at, &out, reach) else { return Ok(None) };
    let here = s.nearest(&at);
    let [lo, hi] = [from, to].map(|t| (here + t).clamp(-s.half(), s.half()));
    // A corner or an opening pushes the stretch aside, as in a drawn wall.
    let [lo, hi] = if stretch.is_some() { [lo, hi] } else { [lo.min(hi - 2.0 * half).max(-s.half()), hi.max(lo + 2.0 * half).min(s.half())] };
    let (foot, mid) = (plainer(&s.lines([lo, hi])[0], 0.01), s.on((lo + hi) / 2.0));
    let most = HALLWAY_HIGH_FT * crate::interior::players::largest(c);
    let high = walls.free(&add_scaled(&at, &mid.out, -1.0), &UP, most).unwrap_or(most);
    // The wall may lean, so its line up there is looked for as well.
    let top = line(&add_scaled(&mid.foot, &UP, (high - 0.1).max(0.1)), &mid.out, reach + high).map(|t| {
        let [a, b] = [&foot[0], &foot[foot.len() - 1]].map(|p| t.nearest(p));
        plainer(&t.lines([a.min(b), a.max(b)])[0], 0.01)
    });
    let head = top.filter(|l| l.len() > 1 && crate::vec3::distance(&l[0], &l[l.len() - 1]) > 0.1).unwrap_or_else(|| foot.iter().map(|p| add_scaled(p, &UP, high)).collect());
    let grab = room.grab(Held::Wall, HULL.into(), &at, &mid.out, &UP, [lo - here, hi - here], vec![foot, head], false);
    // It is the room's wall, whichever of the two spaces was pointed at.
    Ok(Some(Grab { space: None, ..grab }))
}

/// The side of an opening at a place, in a room whose walls have no edges of their own by name.
fn rim_there(d: &Arc<Design>, c: &Arc<Companion>, room: &Room, ask: &GrabAsk) -> Result<Option<There>, SohError> {
    let at = apply_point(&invert_affine(&room.r.frame)?, &ask.at);
    let rims = rims(d, c, room)?;
    let long = |l: &Line| l.parts.iter().map(|[a, b]| crate::vec3::distance(a, b)).sum::<f64>();
    let near = rims.iter().filter(|l| long(l) >= 2.0 * ask.near_ft).map(|l| (l, nearest_on(&l.parts, &at))).filter(|x| x.1.1 <= ask.near_ft);
    Ok(near.min_by(|a, b| a.1.1.total_cmp(&b.1.1)).map(|(l, (q, far))| There { grab: line_grab(room, l, &q), faces: true, far, size: f64::INFINITY }))
}

fn there(d: &Arc<Design>, c: &Arc<Companion>, room: &Room, ask: &GrabAsk) -> Result<Option<There>, SohError> {
    if matches!(room.space(), Some(Space::Body(_))) {
        let Some(key) = &room.key else { return Ok(None) };
        if let Some(rim) = rim_there(d, c, room, ask)? {
            return Ok(Some(rim));
        }
        let toward = |g: &Grab| dot(&g.out, &ask.toward) < 0.0;
        let far = |g: &Grab| crate::vec3::distance(&g.at, &ask.at);
        return Ok(crate::interior::body_room::grab_body(d, key, &room.r, ask)?.map(|grab| There { faces: toward(&grab), far: far(&grab), grab, size: f64::INFINITY }));
    }
    let to_room = invert_affine(&room.r.frame)?;
    let (mut at, toward) = (apply_point(&to_room, &ask.at), apply_vector(&to_room, &ask.toward));
    let platform = platform_of(&room.r).is_some();
    if platform && (-SLAB_FT - ON_FT..0.0).contains(&at[2]) {
        // On its side or its underside: they go with the floor over them.
        at[2] = 0.0;
    }
    let s = room.skin()?;
    let most = ask.near_ft.max(if room.key.is_some() { ON_FT } else { FOUND_ON_FT });
    let rims = rims(d, c, room)?;
    let own = s.lines.iter().filter(|l| !platform || l.of.to_string().ends_with("/floor"));
    let near: Vec<(&Line, Vec3, f64)> = rims.iter().chain(own).map(|l| (l, nearest_on(&l.parts, &at))).filter(|x| x.1.1 <= ask.near_ft).map(|(l, (q, far))| (l, q, far)).collect();
    let mut face: Option<(bool, f64, &super::skin::Face)> = None;
    for f in s.faces.iter().filter(|f| !platform || f.held == Held::Floor) {
        let off = dot(&f.n, &crate::vec3::sub(&at, &f.tri[0])).abs();
        if off > most {
            continue;
        }
        let far = point_tri_distance(&at, &f.tri[0], &f.tri[1], &f.tri[2]);
        let faces = dot(&f.n, &toward) > 0.0;
        if far <= most && face.is_none_or(|(g, b, _)| if (far - b).abs() < 0.01 { faces && !g } else { far < b }) {
            face = Some((faces, far, f));
        }
    }
    let size = s.bounds.map_or(0.0, |b| (0..3).map(|k| b.max[k] - b.min[k]).product());
    // A thing too small to have a middle that isn't near its edges is held by itself: neither its edges nor those of a stub of a line are offered.
    let long = |l: &Line| l.parts.iter().map(|[a, b]| crate::vec3::distance(a, b)).sum::<f64>();
    let tall = |l: &Line| -> f64 {
        let wall: Text = l.of.to_string().split('/').next().unwrap_or_default().into();
        let of: Vec<&[Vec3; 3]> = s.faces.iter().filter(|f| f.of == wall).map(|f| &f.tri).collect();
        let z = of.iter().flat_map(|t| t.iter()).map(|p| dot(p, &l.up));
        let [lo, hi] = z.fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], x| [a.min(x), b.max(x)]);
        // A line with no wall of its name is a ledge's or a slope's.
        if lo > hi { f64::INFINITY } else { hi - lo }
    };
    let rim = |l: &Line| matches!(l.held, Held::Rim | Held::Sill);
    let offered = |l: &Line| long(l) >= 2.0 * ask.near_ft && (rim(l) || l.held == Held::Post || tall(l) >= 2.0 * ask.near_ft);
    let edge = near.iter().filter(|x| offered(x.0)).min_by(|a, b| rim(b.0).cmp(&rim(a.0)).then(a.2.total_cmp(&b.2)));
    if let Some((l, q, far)) = edge {
        let grab = line_grab(room, l, q);
        return Ok(Some(There { grab, faces: face.is_none_or(|f| f.0), far: face.map_or(*far, |f| f.1), size }));
    }
    let Some((faces, far, f)) = face else { return Ok(None) };
    let grab = match f.held {
        Held::Wall => wall_grab(c, room, &f.of, Some(&at), ask.stretch, ask.whole == Some(true))?,
        Held::End => end_grab(room, if f.of == *"start" { RunEnd::Start } else { RunEnd::End }, Some(&at))?,
        held => Some(flat_grab(room, held, f.of.clone(), &s, &at)),
    };
    Ok(grab.map(|grab| There { grab, faces, far, size }))
}

/// One thing of a room by its name, wherever the pointer is; None where the room has it no more.
pub(super) fn thing(d: &Arc<Design>, c: &Arc<Companion>, room: &Room, of: &Text, stretch: Option<Vec2>, whole: bool) -> Result<Option<Grab>, SohError> {
    let named = named_in(of);
    if let Some(Named::Rim { .. }) = &named {
        return Ok(rims(d, c, room)?.iter().find(|l| l.of == *of).map(|l| line_grab(room, l, &middle_of(l))));
    }
    if matches!(room.space(), Some(Space::Body(_))) {
        let Some(key) = &room.key else { return Ok(None) };
        let up = col(&room.r.frame, 2);
        let ask = GrabAsk { at: col(&room.r.frame, 3), toward: up, near_ft: 0.0, room: Some(room.name.clone()), whole: Some(whole), of: Some(of.clone()), stretch, space: Some(room.which) };
        return crate::interior::body_room::grab_body(d, key, &room.r, &ask);
    }
    let s = room.skin()?;
    Ok(match named {
        Some(Named::Wall(_)) => wall_grab(c, room, of, None, stretch, whole)?,
        Some(Named::Floor(_) | Named::Ceiling(_)) => {
            let held = if matches!(named, Some(Named::Floor(_))) { Held::Floor } else { Held::Ceiling };
            let mine: Vec<&[Vec3; 3]> = s.faces.iter().filter(|f| f.of == *of).map(|f| &f.tri).collect();
            // In the largest of its flats, so that it lies on the floor whatever the outline is.
            let size = |t: &&[Vec3; 3]| crate::vec3::length(&cross(&crate::vec3::sub(&t[1], &t[0]), &crate::vec3::sub(&t[2], &t[0])));
            mine.into_iter().max_by(|a, b| size(a).total_cmp(&size(b))).map(|t| flat_grab(room, held, of.clone(), &s, &scale(&add(&add(&t[0], &t[1]), &t[2]), 1.0 / 3.0)))
        }
        Some(Named::Edge { .. }) => s.lines.iter().find(|l| l.of == *of).map(|l| line_grab(room, l, &middle_of(l))),
        Some(Named::Start) => end_grab(room, RunEnd::Start, None)?,
        Some(Named::End) => end_grab(room, RunEnd::End, None)?,
        Some(Named::Leg(leg)) => middle_grab(room, &leg)?,
        _ => None,
    })
}

/// The middle of a line's longest stretch.
fn middle_of(l: &Line) -> Vec3 {
    let far = |x: &&[Vec3; 2]| crate::vec3::distance(&x[0], &x[1]);
    l.parts.iter().max_by(|a, b| far(a).total_cmp(&far(b))).map_or([0.0; 3], |[a, b]| crate::vec3::mid(a, b))
}

fn line_grab(room: &Room, l: &Line, at: &Vec3) -> Grab {
    let along = cross(&l.up, &l.out);
    let s = l.parts.iter().flatten().map(|p| dot(p, &along));
    let [lo, hi] = s.fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], x| [a.min(x), b.max(x)]);
    let half = (hi - lo).max(0.0) / 2.0;
    room.grab(l.held, l.of.clone(), at, &l.out, &l.up, [-half, half], l.parts.iter().map(|x| x.to_vec()).collect(), false)
}

fn flat_grab(room: &Room, held: Held, of: Text, s: &Skin, at: &Vec3) -> Grab {
    let up = match room.space() {
        Some(Space::Run(run)) => near_run(run, at).unwrap_or(UP),
        _ => UP,
    };
    let end = if held == Held::Floor { "/floor" } else { "/ceiling" };
    let mut lines: Vec<Vec<Vec3>> = s.lines.iter().filter(|l| l.held != Held::Break && l.of.to_string().ends_with(end)).flat_map(|l| l.parts.iter().map(|x| x.to_vec())).collect();
    if let (Some(Space::Run(run)), Held::Floor) = (room.space(), held) {
        lines = run.legs.iter().flat_map(|l| [true, false].map(|left| leg_strip(run, l, left))).filter_map(|x| x.ok()).map(|x| x.foot).collect();
    }
    room.grab(held, of, at, &if held == Held::Floor { scale(&up, -1.0) } else { up }, &up, [0.0; 2], lines, true)
}

/// The up of a hallway's section nearest a place.
fn near_run(run: &Run, at: &Vec3) -> Option<Vec3> {
    let all = crate::interior::runs::run_stations(run).ok()?;
    let far = |m: &Mat4| crate::vec3::distance(&add_scaled(&col(m, 3), &col(m, 2), run.height / 2.0), at);
    all.iter().min_by(|a, b| far(&a.frame).total_cmp(&far(&b.frame))).map(|p| col(&p.frame, 2))
}

fn end_grab(room: &Room, end: RunEnd, at: Option<&Vec3>) -> Result<Option<Grab>, SohError> {
    let Some(Space::Run(run)) = room.space() else { return Ok(None) };
    if run.closed {
        return Ok(None);
    }
    let s = end_strip(run, end)?;
    let on = s.on(0.0);
    let at = at.copied().unwrap_or_else(|| crate::vec3::mid(&on.foot, &on.head));
    let all = [-s.half(), s.half()];
    Ok(Some(room.grab(Held::End, if end == RunEnd::Start { "start" } else { "end" }.into(), &at, &on.out, &on.up, all, s.lines(all), true)))
}

fn middle_grab(room: &Room, leg: &Text) -> Result<Option<Grab>, SohError> {
    let Some(run) = room.run() else { return Ok(None) };
    if !run.legs.iter().any(|l| l.id == *leg) {
        return Ok(None);
    }
    let f = leg_place(&run, leg, 0.5)?.frame;
    let line = (0..=16).map(|k| leg_place(&run, leg, f64::from(k) / 16.0).map(|p| col(&p.frame, 3))).collect::<Result<Vec<_>, _>>()?;
    let half = line.windows(2).map(|w| crate::vec3::distance(&w[0], &w[1])).sum::<f64>() / 2.0;
    Ok(Some(room.grab(Held::Middle, leg.clone(), &col(&f, 3), &col(&f, 1), &col(&f, 2), [-half, half], vec![line], true)))
}

fn wall_grab(c: &Arc<Companion>, room: &Room, of: &Text, at: Option<&Vec3>, stretch: Option<Vec2>, whole: bool) -> Result<Option<Grab>, SohError> {
    let Some(s) = room.strip(of, whole)? else { return Ok(None) };
    let half = s.half();
    let here = at.map_or(0.0, |p| s.nearest(p));
    let [from, to] = if whole {
        [-half, half]
    } else if let Some([a, b]) = stretch {
        [a.min(b).clamp(-half, half), a.max(b).clamp(-half, half)]
    } else {
        let [lo, hi] = free_round(c, room, of, &s, here)?;
        let size = crate::interior::players::size(c);
        if hi - lo <= TAKEN_WHOLE_FT * size {
            [lo, hi]
        } else {
            let half = STRETCH_FT * size / 2.0;
            let mid = here.clamp(lo + half, hi - half);
            [mid - half, mid + half]
        }
    };
    let on = s.on(if at.is_some() { here } else { (from + to) / 2.0 });
    let at = at.map_or_else(|| crate::vec3::mid(&on.foot, &on.head), |p| add_scaled(&on.foot, &on.up, dot(&crate::vec3::sub(p, &on.foot), &on.up)));
    let mid = s.on((from + to) / 2.0);
    Ok(Some(room.grab(Held::Wall, of.clone(), &at, &mid.out, &mid.up, [from, to], s.lines([from, to]), whole)))
}

/// The part of a wall about a place where nothing goes through it yet: no opening, and no bay or ledge of its own room.
fn free_round(c: &Arc<Companion>, room: &Room, of: &Text, s: &Strip, here: f64) -> Result<Vec2, SohError> {
    let half = s.half();
    let mut taken: Vec<Vec2> = vec![];
    for (_, _, o) in holes(c, room)? {
        let line = o.straight().iter().map(|p| apply_point(&o.at, &[p[0], p[1], 0.0])).collect::<Vec<_>>();
        let on: Vec<f64> = line.iter().map(|p| s.nearest(p)).collect();
        let off = |p: &Vec3, t: f64| { let q = s.on(t); dot(&crate::vec3::sub(p, &q.foot), &q.out).abs() };
        if line.iter().zip(&on).all(|(p, t)| off(p, *t) < 1.0) {
            taken.push([on.iter().copied().fold(f64::INFINITY, f64::min), on.iter().copied().fold(f64::NEG_INFINITY, f64::max)]);
        }
    }
    if let Some(Space::Pieces(_) | Space::Fit { .. }) = room.space() {
        // Where the wall has no foot, something opens off it.
        let foot: Text = format!("{of}/floor").into();
        let mut there: Vec<Vec2> = room.skin()?.lines.iter().filter(|l| l.of == foot).flat_map(|l| &l.parts).map(|[a, b]| [s.nearest(a), s.nearest(b)]).map(|[a, b]| [a.min(b), a.max(b)]).collect();
        there.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut at = -half;
        for [a, b] in there {
            if a > at + 0.05 {
                taken.push([at, a]);
            }
            at = at.max(b);
        }
        if at > -half && half > at + 0.05 {
            taken.push([at, half]);
        }
    }
    // Over a door the wall beside it is meant, on the nearer side.
    let mut here = here;
    if let Some([a, b]) = taken.iter().find(|[a, b]| here > *a && here < *b) {
        here = if (here - a <= b - here && *a > -half + 0.05) || *b > half - 0.05 { *a } else { *b };
    }
    let lo = taken.iter().map(|x| x[1]).filter(|x| *x <= here + 1e-9).fold(-half, f64::max);
    let hi = taken.iter().map(|x| x[0]).filter(|x| *x >= here - 1e-9).fold(half, f64::min);
    Ok([lo, hi.max(lo)])
}

// ------------------------------------------------------------------ openings

/// The doors, openings and windows in a room's walls, each in the room's frame, its +z into it.
fn holes(c: &Arc<Companion>, room: &Room) -> Result<Vec<(Text, RoomLinkKind, Opening)>, SohError> {
    let (Some(key), Some(e)) = (&room.key, &c.rooms) else { return Ok(vec![]) };
    if e.links.is_empty() {
        return Ok(vec![]);
    }
    let kinds = [RoomLinkKind::Door, RoomLinkKind::Opening, RoomLinkKind::Window, RoomLinkKind::Entrance];
    let all = openings_of(c, key)?.into_iter().filter_map(|(k, o)| Some((e.links.get(&k)?.kind, k, o)));
    Ok(all.filter(|x| kinds.contains(&x.0)).map(|(kind, k, o)| (k, kind, o)).collect())
}

/// The four sides of an opening as somebody in the room sees it, by name.
fn rims(d: &Arc<Design>, c: &Arc<Companion>, room: &Room) -> Result<Vec<Line>, SohError> {
    let mut out = vec![];
    for (k, _, o) in holes(c, room)? {
        let [lo, hi] = box2(&o.straight());
        let p = |x: f64, y: f64| apply_point(&o.at, &[x, y, 0.0]);
        let (up, away) = (col(&o.at, 1), scale(&col(&o.at, 2), -1.0));
        // Looking out, +x is to the right.
        let sides = [(RimSide::Top, [p(lo[0], hi[1]), p(hi[0], hi[1])]), (RimSide::Bottom, [p(lo[0], lo[1]), p(hi[0], lo[1])]), (RimSide::Left, [p(lo[0], lo[1]), p(lo[0], hi[1])]), (RimSide::Right, [p(hi[0], lo[1]), p(hi[0], hi[1])])];
        for (side, part) in sides {
            let mut line = Line { held: Held::Rim, of: format!("{k}.{}", side.name()).into(), parts: vec![part], out: away, up };
            if side == RimSide::Bottom {
                if let Some(toward) = lower_side(d, c, room, &k, &crate::vec3::mid(&part[0], &part[1]), &up, &away)? {
                    (line.held, line.out) = (Held::Sill, toward);
                }
            }
            out.push(line);
        }
    }
    Ok(out)
}

/// The way from an opening's foot to the room whose floor lies more than SILL_FT under it, or else to one that people float in, in this room's frame; None where there is neither.
fn lower_side(d: &Arc<Design>, c: &Arc<Companion>, room: &Room, link: &Text, foot: &Vec3, up: &Vec3, away: &Vec3) -> Result<Option<Vec3>, SohError> {
    if up[2] < 0.9 {
        return Ok(None);
    }
    let Some(e) = &c.rooms else { return Ok(None) };
    let far = e.links.get(link).and_then(|l| l.ends.iter().find_map(|x| if let LinkEnd::Room { room: k, .. } = x { Some(k).filter(|k| Some(*k) != room.key.as_ref()) } else { None }));
    let far = far.and_then(|k| Some(Room { name: RoomRef::Key(k.clone()), key: Some(k.clone()), r: room_in(e, k)?, which: Which::Seen }));
    let mut sides = vec![];
    for (r, way) in [(Some(room.clone()), scale(away, -1.0)), (far, *away)] {
        let Some(r) = r else { continue };
        let m: Mat4 = multiply(&invert_affine(&r.r.frame)?, &room.r.frame);
        sides.push((apply_point(&m, &add_scaled(foot, &way, 1.0)), scale(&apply_vector(&m, up), -1.0), r, way));
    }
    for (at, down, r, way) in &sides {
        if deep_under(d, c, r, at, down)? > SILL_FT {
            return Ok(Some(*way));
        }
    }
    for (at, _, r, way) in &sides {
        if r.floats(d, at)? {
            return Ok(Some(*way));
        }
    }
    Ok(None)
}

/// How far the floor of a room lies under a place in its frame.
fn deep_under(d: &Arc<Design>, c: &Arc<Companion>, room: &Room, at: &Vec3, down: &Vec3) -> Result<f64, SohError> {
    // A little over the place, which may be on the floor itself.
    let over = add_scaled(at, down, -0.1);
    Ok(match &room.r.seen {
        Space::Pieces(_) => floor_under(&room.r, at).unwrap_or(0.0),
        Space::Run(_) => met_from_inside(&*skin(&room.r, Which::Seen)?, &over, down, 100.0).map_or(0.0, |x| x - 0.1),
        _ => Walls::of(d, c, &room.r, false)?.free(&over, down, 2.0 * SILL_FT).map_or(2.0 * SILL_FT, |x| x - 0.1),
    })
}

pub(super) fn room_in(e: &RoomsEntry, k: &Text) -> Option<Arc<RoomRecord>> {
    e.rooms.get(k).cloned()
}

/// How far a drawn room's floor lies under a place in its frame.
pub(super) fn floor_under(r: &RoomRecord, at: &Vec3) -> Option<f64> {
    let all = heights_at(pieces_of(&r.seen), &[at[0], at[1]]);
    all.iter().map(|h| at[2] - h[0]).filter(|x| *x > -0.5).reduce(f64::min)
}

/// The walls that are one with a wall that is held whole.
pub(super) fn whole_wall(room: &Room, of: &Text) -> Result<Vec<Text>, SohError> {
    Ok(match room.space() {
        Some(s) if !pieces_of(s).is_empty() => wall_chain(&*room.skin()?, pieces_of(s), of),
        _ => vec![of.clone()],
    })
}

/// A way in the ship as a room has it.
pub(super) fn in_room(r: &RoomRecord, v: &Vec3) -> Result<Vec3, SohError> {
    Ok(apply_vector(&invert_affine(&r.frame)?, v))
}
