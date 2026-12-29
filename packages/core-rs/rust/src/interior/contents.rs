// SPDX-License-Identifier: MIT
//! What belongs to a room, and so moves with it. One owner a part, never two:
//! engines and building models give each thing one container and let walls bound rooms without being in them.
//!
//! In this order, the first that holds: the room's own parts; parts it says are its own (`belongs.add`); its stations' sets, whole
//! (build/station_sets.rs decides what a set is, never a second rule here); parts in its groups that no other room uses; a door in
//! its walls with its helpers; parts whose reference point is in its seen or walked space; what is attached to one of these
//! (`uses`). `belongs.remove` takes out any but its own. A part two rooms would have goes to the smaller, unless the other names it.

use super::display_tags::split_room_and_mod_tags;
use super::extent::{grown, holds, middle_of, part_bounds, piece_corners, rough_outline, slope_at, space_corners, walked_space};
use super::platforms::{host_of, light_follows};
use super::runs::run_shells;
use super::shape::{pieces_hold, pieces_of};
use crate::build::rooms::{group_units, is_tied, list_mesh};
use crate::build::station_sets::station_sets;
use crate::checks::geometry_checks::{operator_loc, screen_center};
use crate::companion::drop::link_part_ids;
use crate::companion::{Companion, DoorSide, IdMap, LinkEnd, OwnedJob, Piece, RoomLink, RoomLinkKind, RoomRecord, RoomsEntry, Space, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, ENVIRONMENT_VOID, HULL, HULL_VOID, LANDING_GEAR, OLD_PLAN, PATH_LADDER, PATH_WALK, ROOM, ROOM_VOID, SITE, BUILD_ZONE, SKETCH};
use crate::format::parts::{part_family, Family, Part, PartId};
use crate::geometry::voids::{is_inside_stored_faces, tie_of};
use crate::geometry::walls::{inside_shell, shell_of};
use crate::js::jsmath::hypot2;
use crate::mesh::Mesh;
use crate::model::bodies::path_ends;
use crate::model::index::Box3;
use crate::model::mat4::{apply_point, identity, invert_affine, Mat4};
use crate::rev::Rev;
use crate::vec3::{add_scaled, box_of, mid, Bounds, Vec2, Vec3};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError, Weak};

named! {
    /// Which rule gave a part to a room, for the panel.
    pub enum Why {
        Own = "own",
        Added = "added",
        Set = "set",
        Group = "group",
        Wall = "wall",
        Inside = "inside",
        Attached = "attached",
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Belonging {
    pub part: PartId,
    pub why: Why,
}

/// Which part is in which room, and by which rule.
pub type Owners = IdMap<(Text, Why)>;

/// What belongs to a room, by part id.
pub fn room_contents(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Vec<Belonging>, SohError> {
    Ok(owners(d, c)?.iter().filter(|(_, (k, _))| k == key).map(|(part, (_, why))| Belonging { part: *part, why: *why }).collect())
}

/// How far a reference point may be past a room's border and still be in it, when it is in no room: less than any wall's thickness.
const NEAR_FT: f64 = 0.25;
/// How far above a reference point a room is looked for as well, since many of them lie on its floor (crew_spots.rs has the same half foot).
const RISE_FT: f64 = 0.5;
/// How far a door's middle may be from the space it opens into.
const WALL_FT: f64 = 1.0;

/// The room of every part that is in one, worked out once for the whole ship: what `room_contents` reads. Kept for the last few ships,
/// since a drag asks it of the same one at every move.
pub fn owners(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Arc<Owners>, SohError> {
    type Kept = Vec<(Rev, Weak<Companion>, Arc<Owners>)>;
    static KEPT: Mutex<Kept> = Mutex::new(vec![]);
    let lock = || KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(x) = lock().iter().find(|x| x.0 == d.rev && std::ptr::eq(x.1.as_ptr(), Arc::as_ptr(c))) {
        return Ok(x.2.clone());
    }
    let found = Arc::new(work_out(d, c)?);
    let mut kept = lock();
    kept.retain(|x| x.1.strong_count() > 0);
    if kept.len() >= 4 {
        kept.remove(0);
    }
    kept.push((d.rev, Arc::downgrade(c), found.clone()));
    Ok(found)
}

/// The rooms by size, the smallest first: where two would have a part, the one that comes first does.
struct Claims<'a> {
    rooms: Vec<(&'a Text, &'a RoomRecord)>,
    of: Owners,
}

impl<'a> Claims<'a> {
    /// The room `at` in the list takes a part, unless one has it already or the user took it out of that room.
    fn take(&mut self, at: usize, part: PartId, why: Why) {
        let (key, r) = self.rooms[at];
        if why == Why::Own || !r.belongs.remove.contains(&part) {
            self.of.entry(part).or_insert_with(|| (key.clone(), why));
        }
    }

    fn place(&self, key: &Text) -> Option<usize> {
        self.rooms.iter().position(|(k, _)| *k == key)
    }

    fn room_of(&self, part: PartId) -> Option<usize> {
        self.of.get(&part).and_then(|(k, _)| self.place(k))
    }
}

fn work_out(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Owners, SohError> {
    let Some(e) = c.rooms.as_ref().filter(|e| !e.rooms.is_empty()) else { return Ok(Owners::new()) };
    let mut spaces = e.rooms.iter().map(|(k, r)| Ok((k, &**r, RoomSpace::new(d, r)?))).collect::<Result<Vec<_>, SohError>>()?;
    spaces.sort_by(|a, b| a.2.size.total_cmp(&b.2.size));
    let mut all = Claims { rooms: spaces.iter().map(|x| (x.0, x.1)).collect(), of: Owners::new() };
    let count = all.rooms.len();

    // 1. A room's own parts, and the models it is made of. The hull whose inside it is stays the ship's.
    for at in 0..count {
        for id in own_parts(all.rooms[at].1) {
            all.take(at, id, Why::Own);
        }
    }
    // The parts of links are the links' (follow.rs), but for a joint's, which goes with the room it is hung in.
    let of_links: HashSet<PartId> = e.links.values().flat_map(|l| link_part_ids(l)).filter(|id| !all.of.contains_key(id)).collect();
    // 2. What the user says is a room's.
    for at in 0..count {
        for id in &all.rooms[at].1.belongs.add {
            all.take(at, *id, Why::Added);
        }
    }

    // What the later rules would say of each part, by themselves.
    let groups = own_groups(d, e, &all);
    let mut by_group: BTreeMap<PartId, usize> = BTreeMap::new();
    for p in d.parts.iter().filter(|p| !of_links.contains(&p.id) && can_belong(p)) {
        let prefix = room_group_prefix_units(p);
        if let Some(at) = groups.get(prefix.as_ref()) {
            by_group.insert(p.id, *at);
        }
    }
    let inside = inside_rooms(d, e, &spaces, &of_links);
    // A platform in its room's light has its group too, so what stands on it is told by the place.
    for (id, at) in &mut by_group {
        if let Some(on) = inside.get(id).filter(|on| lit_by(e, &all, **on) == *at) {
            *at = *on;
        }
    }

    // 3. Station sets, whole, where their station is.
    for set in station_sets(d, Some(c))?.sets {
        let s = set.station;
        let Some(at) = all.room_of(s).or_else(|| by_group.get(&s).copied()).or_else(|| inside.get(&s).copied()) else { continue };
        for id in set.members.iter().filter(|id| !of_links.contains(id)) {
            all.take(at, *id, Why::Set);
        }
    }
    // 4. Parts in a group no other room uses.
    for (id, at) in &by_group {
        all.take(*at, *id, Why::Group);
    }
    // 5. Doors in its walls, with what is made for them and tied to them.
    for l in e.links.values() {
        if let (true, Some(LinkEnd::Room { room, .. })) = (is_joint(l), l.ends.first()) {
            if let Some(at) = all.place(room) {
                link_part_ids(l).for_each(|id| all.take(at, id, Why::Wall));
            }
        }
    }
    for p in d.parts.iter().filter(|p| p.ty == DOOR && !of_links.contains(&p.id)) {
        if let Some(at) = all.room_of(p.id).or_else(|| room_of_door(c, p, &spaces, &all)) {
            all.take(at, p.id, Why::Wall);
        }
    }
    let helpers: Vec<(PartId, PartId)> = {
        let made = c.doors.iter().flat_map(|(door, r)| [&r.made.voids, &r.made.paths, &r.made.lining].into_iter().flatten().map(|id| (*id, *door)));
        let tied = d.parts.iter().filter(|p| p.ty != DOOR && is_tied(p)).map(|p| (p.id, tie_of(p).0));
        made.chain(tied).filter(|(id, door)| !of_links.contains(id) && d.parts.held(*door).is_some_and(|p| p.ty == DOOR)).collect()
    };
    for (id, door) in &helpers {
        if let Some(at) = all.room_of(*door) {
            all.take(at, *id, Why::Wall);
        }
    }
    // 6. What stands in it. A helper of a door stays with the door, wherever that is.
    let of_doors: HashSet<PartId> = helpers.iter().map(|x| x.0).collect();
    for (id, at) in inside.iter().filter(|(id, _)| !of_doors.contains(id)) {
        all.take(*at, *id, Why::Inside);
    }
    // 7. What is attached to one of these, and to that in turn.
    let uses: Vec<_> = e.rooms.values().flat_map(|r| &r.uses).collect();
    loop {
        let before = all.of.len();
        for u in &uses {
            if let Some(at) = all.room_of(u.to) {
                all.take(at, u.part, Why::Attached);
            }
        }
        if all.of.len() == before {
            break;
        }
    }
    all.of.retain(|id, _| d.parts.held(*id).is_some());
    Ok(all.of)
}

/// A link that hangs in one room's wall: it goes with its first room.
pub fn is_joint(l: &RoomLink) -> bool {
    matches!(l.kind, RoomLinkKind::Door | RoomLinkKind::Opening | RoomLinkKind::Window | RoomLinkKind::Entrance)
}

/// The parts a room owns, and those its spaces are made of but for the hull's.
pub fn own_parts(r: &RoomRecord) -> Vec<PartId> {
    let of = |s: &Space| match s {
        Space::Parts(ids) | Space::Fit { of: ids, .. } => ids.clone(),
        _ => vec![],
    };
    let mut ids: Vec<PartId> = r.parts.iter().filter_map(|p| p.part).chain(of(&r.seen)).collect();
    if let Walked::Space(s) = &r.walked {
        ids.extend(of(s));
    }
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// Parts that are the ship's, whatever room they lie in or whatever group they have.
pub(super) fn can_belong(p: &Part) -> bool {
    !matches!(p.ty, HULL | HULL_VOID | ENVIRONMENT_VOID | LANDING_GEAR | SITE | BUILD_ZONE | OLD_PLAN | SKETCH)
}

/// The room whose group a room has: its own, or for a platform in its room's light that room's.
fn lit_by(e: &RoomsEntry, all: &Claims, at: usize) -> usize {
    let (key, r) = all.rooms[at];
    Some(r).filter(|r| light_follows(r)).and_then(|_| all.place(&host_of(e, key)?)).unwrap_or(at)
}

/// A part's room group name as UTF-16 units with any trailing `#osd`/`#osm` mod tags stripped.
fn room_group_prefix_units(p: &Part) -> std::borrow::Cow<'_, [u16]> {
    let raw = group_units(p);
    if !raw.contains(&u16::from(b'#')) {
        return std::borrow::Cow::Borrowed(raw);
    }
    let s = String::from_utf16_lossy(raw);
    std::borrow::Cow::Owned(split_room_and_mod_tags(&s).0.encode_utf16().collect())
}

/// The groups one room alone has, with the platforms in its light: those of its own parts and its light, which no other room, kept track of or only found, uses.
fn own_groups(d: &Design, e: &RoomsEntry, all: &Claims) -> HashMap<Vec<u16>, usize> {
    let mut used: HashMap<Vec<u16>, Option<usize>> = HashMap::new();
    let mut say = |g: Vec<u16>, at: Option<usize>| {
        if !g.is_empty() {
            let now = used.entry(g).or_insert(at);
            if *now != at {
                *now = None;
            }
        }
    };
    for (at, (_, r)) in all.rooms.iter().enumerate() {
        r.light.iter().for_each(|l| say(l.group.to_units(), Some(lit_by(e, all, at))));
    }
    let of_links: HashSet<PartId> = e.links.values().flat_map(|l| link_part_ids(l)).collect();
    for p in d.parts.iter().filter(|p| matches!(p.ty, ROOM | ROOM_VOID) && !is_tied(p) && !of_links.contains(&p.id)) {
        say(room_group_prefix_units(p).into_owned(), all.room_of(p.id).map(|at| lit_by(e, all, at)));
    }
    used.into_iter().filter_map(|(g, at)| Some((g, at?))).collect()
}

/// The room whose wall an unlinked door is in: the first side its record names that is a room's, else the smallest room its middle is by.
fn room_of_door(c: &Companion, p: &Arc<Part>, spaces: &[(&Text, &RoomRecord, RoomSpace)], all: &Claims) -> Option<usize> {
    if let Some(sides) = c.doors.get(&p.id).and_then(|r| r.sides) {
        for s in sides {
            if let DoorSide::Part(id) = s {
                if let Some(at) = all.room_of(id) {
                    return Some(at);
                }
            }
        }
    }
    let at = middle_of(&part_bounds(p)?);
    spaces.iter().position(|(_, _, s)| s.near(&at, WALL_FT))
}

/// The room each part stands in, by its reference point: the smallest that holds it, else the smallest whose border it is on. On a platform it is the platform's before the room's round it, and of
/// platforms over one another the one's whose floor is nearest under it.
fn inside_rooms(d: &Arc<Design>, e: &RoomsEntry, spaces: &[(&Text, &RoomRecord, RoomSpace)], but: &HashSet<PartId>) -> BTreeMap<PartId, usize> {
    // The room round each platform, and how far a place is over its floor.
    let round: Vec<Option<usize>> = spaces.iter().map(|x| host_of(e, x.0).and_then(|h| spaces.iter().position(|y| *y.0 == h))).collect();
    let over = |at: usize, pts: &[Vec3]| {
        let (_, r, s) = &spaces[at];
        let floor = pieces_of(&r.seen).first().map_or(0.0, |p| p.floor.z);
        pts.iter().map(|p| apply_point(&s.to_room, p)[2] - floor).fold(f64::INFINITY, f64::min)
    };
    let goes_first = |at: usize, was: usize, pts: &[Vec3]| round[at].is_some_and(|h| h == was || round[was] == Some(h) && over(at, pts) < over(was, pts));
    let mut strict: BTreeMap<PartId, usize> = BTreeMap::new();
    let mut near: BTreeMap<PartId, usize> = BTreeMap::new();
    let tree = d.parts.index().parts(&d.parts);
    let places: HashMap<PartId, Vec<Vec3>> = d.parts.iter().filter(|p| matches!(p.ty, PATH_WALK | PATH_LADDER)).filter_map(|p| Some((p.id, path_ends(p)?.to_vec()))).collect();
    let mut found = vec![];
    for (at, (_, _, s)) in spaces.iter().enumerate() {
        let Some(b) = &s.bounds else { continue };
        let mut test = |id: PartId, pts: &[Vec3]| {
            if pts.is_empty() || strict.get(&id).is_some_and(|was| !goes_first(at, *was, pts)) {
                return;
            }
            if pts.iter().all(|p| s.has(p)) {
                strict.insert(id, at);
            } else if !strict.contains_key(&id) && !near.contains_key(&id) && pts.iter().all(|p| s.near(p, NEAR_FT)) {
                near.insert(id, at);
            }
        };
        found.clear();
        tree.meeting(&Box3::around(&grown(b, NEAR_FT)), &mut found);
        for p in found.iter().filter_map(|i| d.parts.get(*i as usize)) {
            // A door is its wall's, and a part larger than the room only happens to have its middle there.
            if !can_belong(p) || p.ty == DOOR || but.contains(&p.id) || !fits_in(p, s) {
                continue;
            }
            if let Ok(Some(q)) = reference_point(d, p) {
                test(p.id, &[q]);
            }
        }
        // A path is a room's when both its ends are.
        for (id, ends) in places.iter().filter(|(id, _)| !but.contains(id)) {
            test(*id, ends);
        }
    }
    near.into_iter().chain(strict).collect()
}

/// Whether a part is no larger than the room, a foot allowed, along the room's own axes.
fn fits_in(p: &Part, s: &RoomSpace) -> bool {
    let corners = p.meshes().flat_map(|m| m.shape.pos.view().iter().map(|q| apply_point(&s.to_room, q)).collect::<Vec<_>>());
    let all: Vec<Vec3> = corners.collect();
    let (Some(a), Some(b)) = (box_of(&all), &s.own) else { return true };
    (0..3).all(|k| a.max[k] - a.min[k] <= b.max[k] - b.min[k] + 1.0)
}

/// The one point that says where a part is: a station's operator place, a screen's or a quad's middle, a seat's foot, otherwise the middle
/// of its box. None for a part with no place.
pub fn reference_point(d: &Arc<Design>, p: &Arc<Part>) -> Result<Option<Vec3>, SohError> {
    let _ = d;
    if let Some([a, b]) = path_ends(p) {
        return Ok(Some(mid(a, b)));
    }
    let at = match part_family(p.ty) {
        Some(Family::Station) => operator_loc(p)?.or_else(|| screen_center(p)),
        Some(Family::Screen | Family::Icon | Family::Console | Family::Post) => screen_center(p),
        _ => None,
    };
    Ok(at.or_else(|| part_bounds(p).map(|b| middle_of(&b))).filter(|q| q.iter().all(|x| x.is_finite())))
}

// ------------------------------------------------------------------ a room as a place

/// A room's seen and walked space, asked point by point.
pub struct RoomSpace {
    pub to_room: Mat4,
    /// The box round it in the ship, and in its own frame.
    pub bounds: Option<Bounds>,
    pub own: Option<Bounds>,
    /// The volume of its own box: what tells the smaller of two.
    pub size: f64,
    pieces: Vec<Piece>,
    /// A corridor's shell as it is drawn, in its own frame.
    drawn: Vec<Arc<Mesh>>,
    /// Walked parts, in the ship, as they are now.
    walked: Vec<Arc<Mesh>>,
    /// Room parts that close a space, for a room that is a model.
    models: Vec<Arc<Part>>,
}

impl RoomSpace {
    pub fn new(d: &Arc<Design>, r: &RoomRecord) -> Result<RoomSpace, SohError> {
        let to_room = invert_affine(&r.frame)?;
        let held = |id: &PartId| d.parts.held(*id).cloned();
        let of_job = |job: OwnedJob| r.parts.iter().filter(move |p| p.job == job).filter_map(|p| p.part).collect::<Vec<_>>();
        let mut voids = of_job(OwnedJob::Walked);
        if let Some(Space::Parts(ids)) = walked_space(r) {
            voids.extend(ids);
        }
        let voids: Vec<Arc<Part>> = voids.iter().filter_map(held).filter(|p| p.ty == ROOM_VOID).collect();
        let walked: Vec<Arc<Mesh>> = voids.iter().filter_map(|p| list_mesh(p).cloned()).collect();
        let mut pieces = pieces_of(&r.seen).to_vec();
        if let Walked::Space(s) = &r.walked {
            pieces.extend_from_slice(pieces_of(s));
        }
        let models = if let Space::Parts(ids) = &r.seen { ids.iter().filter_map(held).filter(|p| p.ty == ROOM).collect() } else { vec![] };
        let of_walked = |m: &Mat4| walked.iter().flat_map(|w| w.shape.pos.view().iter().map(|p| apply_point(m, p)).collect::<Vec<_>>()).collect::<Vec<Vec3>>();
        let ship: Vec<Vec3> = space_corners(Some(d), &r.frame, &r.seen).into_iter().chain(of_walked(&identity())).collect();
        let own = if matches!(r.seen, Space::Parts(_)) { ship.iter().map(|p| apply_point(&to_room, p)).collect() } else { space_corners(Some(d), &identity(), &r.seen).into_iter().chain(of_walked(&to_room)).collect::<Vec<_>>() };
        let own = box_of(&own);
        let size = own.map_or(0.0, |b| (0..3).map(|k| b.max[k] - b.min[k]).product());
        let drawn = match &r.seen {
            Space::Run(run) => run_shells(run, 0.0)?.shells.into_iter().map(|s| s.faces).collect(),
            Space::Body(b) => vec![super::body_room::air_in(b)?],
            _ => vec![],
        };
        Ok(RoomSpace { drawn, to_room, bounds: box_of(&ship), own, size, pieces, walked, models })
    }

    /// Whether a place in the ship is in the room, or half a foot under a place that is.
    pub fn has(&self, p: &Vec3) -> bool {
        let up: Vec3 = [self.to_room[8], self.to_room[9], self.to_room[10]];
        self.bounds.as_ref().is_some_and(|b| holds(&grown(b, RISE_FT), p)) && (self.holds(p) || self.holds(&add_scaled(p, &up, RISE_FT)))
    }

    /// Whether a place is in it, or within `ft` of it along the room's axes.
    pub fn near(&self, p: &Vec3, ft: f64) -> bool {
        if !self.bounds.as_ref().is_some_and(|b| holds(&grown(b, ft + RISE_FT), p)) {
            return false;
        }
        self.has(p) || (0..3).any(|k| [ft, -ft].iter().any(|s| self.has(&add_scaled(p, &[self.to_room[4 * k], self.to_room[4 * k + 1], self.to_room[4 * k + 2]], *s))))
    }

    /// Whether a place in the ship is in the space itself.
    pub fn holds(&self, p: &Vec3) -> bool {
        let own = apply_point(&self.to_room, p);
        (!self.pieces.is_empty() && pieces_hold(&self.pieces, &own)) || self.drawn.iter().any(|m| is_inside_stored_faces(m, &own)) || self.in_walked(p) || self.models.iter().any(|m| shell_of(m).is_some_and(|s| inside_shell(&s, p, None)))
    }

    /// Whether a place is in its walked parts, by the game's own test.
    pub fn in_walked(&self, p: &Vec3) -> bool {
        self.walked.iter().any(|m| is_inside_stored_faces(m, p))
    }
}

// ------------------------------------------------------------------ what stands by a side

/// A side of a room by its key: "floor", "ceiling", or a piece and the number of its side, from 0, such as "p1.2".
#[derive(Clone, PartialEq, Debug)]
pub enum SideOf {
    Floor,
    Ceiling,
    Wall { piece: Text, side: usize },
}

/// Reads a side's key. The words before a surface's own ("wall p1.2") are taken too.
pub fn read_side(key: &Text) -> Option<SideOf> {
    let s = key.as_str()?;
    match s.strip_prefix("wall ").unwrap_or(s) {
        "floor" => Some(SideOf::Floor),
        "ceiling" => Some(SideOf::Ceiling),
        s => {
            let (piece, side) = s.rsplit_once('.')?;
            Some(SideOf::Wall { piece: piece.into(), side: side.parse().ok()? })
        }
    }
}

/// A side of a piece's outline: its ends, and its middle's unit direction outward.
pub fn side_ends(p: &Piece, side: usize) -> Option<(Vec2, Vec2, Vec2)> {
    let n = p.outline.len();
    let (a, b) = (p.outline.get(side)?.at, p.outline.get((side + 1) % n)?.at);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = hypot2(dx, dy);
    let turn = crate::vec3::area_twice(&rough_outline(&p.outline));
    (l > 0.0 && turn != 0.0).then(|| (a, b, if turn > 0.0 { [dy / l, -dx / l] } else { [-dy / l, dx / l] }))
}

/// Parts that stand within `within_ft` of a side of a room, or on it: what a dragged wall takes along. A part that also reaches the
/// far side, such as a carpet, stays.
pub fn on_side(d: &Arc<Design>, c: &Arc<Companion>, key: &Text, side: &Text, within_ft: f64) -> Result<Vec<PartId>, SohError> {
    let none = || SohError::new(format!("there is no side {side} in room {key}. Nothing was changed."));
    let r = c.rooms.as_ref().and_then(|e| e.rooms.get(key)).ok_or_else(|| SohError::new(format!("there is no room {key} in this ship. Nothing was changed.")))?;
    let pieces = pieces_of(&r.seen);
    let wanted = read_side(side).ok_or_else(none)?;
    let to_room = invert_affine(&r.frame)?;
    let wall = match &wanted {
        SideOf::Wall { piece, side } => Some(pieces.iter().find(|p| p.id == *piece).and_then(|p| Some((p, side_ends(p, *side)?))).ok_or_else(none)?),
        _ => None,
    };
    let own: HashSet<PartId> = own_parts(r).into_iter().collect();
    let mut out = vec![];
    for b in room_contents(d, c, key)?.into_iter().filter(|b| !own.contains(&b.part)) {
        let Some(p) = d.parts.held(b.part) else { continue };
        let mut pts: Vec<Vec3> = p.meshes().flat_map(|m| m.shape.pos.view().iter().map(|q| apply_point(&to_room, q)).collect::<Vec<_>>()).collect();
        pts.extend(path_ends(p).into_iter().flatten().map(|q| apply_point(&to_room, q)));
        if pts.is_empty() {
            continue;
        }
        // How far inside the side the part begins and ends, and how deep the room is there.
        let span = |f: &dyn Fn(&Vec3) -> f64| pts.iter().map(f).fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], x| [lo.min(x), hi.max(x)]);
        let ([lo, hi], depth) = match &wall {
            Some((piece, (a, b, out))) => {
                let along = [b[0] - a[0], b[1] - a[1]];
                let l = hypot2(along[0], along[1]);
                let [from, to] = span(&|q| ((q[0] - a[0]) * along[0] + (q[1] - a[1]) * along[1]) / l);
                if to < -within_ft || from > l + within_ft {
                    continue;
                }
                let inward = |q: &Vec2| (a[0] - q[0]) * out[0] + (a[1] - q[1]) * out[1];
                (span(&|q| inward(&[q[0], q[1]])), rough_outline(&piece.outline).iter().map(inward).fold(0.0, f64::max))
            }
            None => {
                let middle = [(pts[0][0]), (pts[0][1])];
                let Some(p) = pieces.iter().find(|p| in_outline(p, &middle)).or(pieces.first()) else { continue };
                let height = piece_corners(p).iter().map(|q| q[2]).fold(f64::NEG_INFINITY, f64::max);
                let floor = |q: &Vec3| slope_at(&p.floor, &[q[0], q[1]]);
                let depth = height - floor(&pts[0]);
                (if wanted == SideOf::Floor { span(&|q| q[2] - floor(q)) } else { span(&|q| height - q[2]) }, depth)
            }
        };
        let far = hi > depth - within_ft && hi - lo > depth / 2.0;
        if lo <= within_ft && !far {
            out.push(b.part);
        }
    }
    // What is attached to one that goes, goes; and so does a set with its station.
    let sets = station_sets(d, Some(c))?.sets;
    let mut going: HashSet<PartId> = out.iter().copied().collect();
    loop {
        let before = going.len();
        for u in r.uses.iter().filter(|u| going.contains(&u.to)).map(|u| u.part).collect::<Vec<_>>() {
            going.insert(u);
        }
        for s in &sets {
            if going.contains(&s.station) {
                going.extend(s.members.iter().filter(|id| !own.contains(id)));
            }
        }
        if going.len() == before {
            break;
        }
    }
    let mut out: Vec<PartId> = going.into_iter().collect();
    out.sort_unstable();
    Ok(out)
}

/// Whether a place in plan is in a piece's outline.
pub fn in_outline(p: &Piece, at: &Vec2) -> bool {
    let l = rough_outline(&p.outline);
    (0..l.len()).fold(false, |inside, i| {
        let (a, b) = (l[i], l[(i + 1) % l.len()]);
        inside != ((a[1] > at[1]) != (b[1] > at[1]) && at[0] < (b[0] - a[0]) * (at[1] - a[1]) / (b[1] - a[1]) + a[0])
    })
}

/// Parts in a room's space that aren't its own and stay when it moves: another room's, or taken out of it by the user, or the ship's. By
/// id, without those of links and other rooms' hidden parts.
pub fn left_in(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Vec<PartId>, SohError> {
    let Some(r) = c.rooms.as_ref().and_then(|e| e.rooms.get(key)) else { return Ok(vec![]) };
    let (owners, space) = (owners(d, c)?, RoomSpace::new(d, r)?);
    let Some(b) = &space.bounds else { return Ok(vec![]) };
    let mut found = vec![];
    d.parts.index().parts(&d.parts).meeting(&Box3::around(b), &mut found);
    let owned: HashSet<PartId> = c.rooms.iter().flat_map(|e| e.rooms.values().flat_map(|r| own_parts(r)).chain(e.links.values().flat_map(|l| link_part_ids(l).collect::<Vec<_>>()))).collect();
    let stays = |p: &&Arc<Part>| can_belong(p) && !matches!(p.ty, ROOM_VOID | DOOR) && !owned.contains(&p.id) && owners.get(&p.id).is_none_or(|(k, _)| k != key);
    let mut out: Vec<PartId> = found.iter().filter_map(|i| d.parts.get(*i as usize)).filter(stays).filter(|p| reference_point(d, p).is_ok_and(|q| q.is_some_and(|q| space.holds(&q)))).map(|p| p.id).collect();
    out.sort_unstable();
    out.dedup();
    Ok(out)
}
