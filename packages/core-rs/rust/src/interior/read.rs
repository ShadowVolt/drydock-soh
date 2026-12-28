// SPDX-License-Identifier: MIT
//! Ships made elsewhere: rooms read from their walked spaces, which are what the game itself
//! counts as rooms, never guessed from walls. Reading writes nothing. A room is Drydock's only once it is adopted, and even then
//! every part it had is the user's.

use super::theirs::{leaf_of, place_of_leaf, walked_beside};
use super::contents::{own_parts, RoomSpace};
use super::floors::{floor_of_parts, floor_of_record, floor_point};
use super::extent::{grown, holds, joined, meets, middle_of, part_bounds, refuse, rough_outline};
use super::given::RoomRef;
use super::links::wanted_of_link;
use super::make::{free_name, named, wanted_of_room};
use super::moves::{inner_point, piece_by};
use super::runs::run_of_shell;
use super::shape::Shell;
use super::slabs::{found_voids, measure_frame, walked_now};
use super::work::{room_key, Work};
use crate::build::path_frames::{col, frame_of};
use crate::build::room_owned::written_of;
use crate::build::rooms::{f2, group_text, is_tied, list_mesh, num_setting};
use crate::checks::diagnostics_collision::PAST_WALL_TOLERANCE_FT;
use crate::checks::geometry_checks::room_void_gravity_up;
use crate::companion::part_names::part_name;
use crate::companion::{Belongs, Ceiling, Companion, Corner, GravityArea, GravityDown, InteriorLight, LightArea, LinkEnd, OwnedJob, OwnedPart, Piece, RoomLink, RoomLinkKind, RoomRecord, RoomSurfaces, Slope, Space, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, HULL, MESH, ROOM, ROOM_VOID, WINDOW};
use crate::format::parts::{Part, PartBody, PartId};
use crate::geometry::voids::tie_of;
use crate::geometry::walls::{skin_of_faces, skin_segment_hits, Skin};
use crate::js::jsmath::hypot2;
use crate::mesh::Mesh;
use crate::model::bodies::path_ends;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::index::Box3;
use crate::model::mat4::{invert_affine, multiply, Mat4};
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::DOOR_CLOSED;
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{add_scaled, area_twice, box_of, dot, length, newell, sub, unit_div_hypot, Bounds, Vec2, Vec3};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("adoptRoom", |a, _| Ok(Arc::new(AdoptRoom { parts: a.ids(0)?, opts: a.typed_or_default(1, "adoptRoom: opts")? })));
}

/// The text a found room goes by where a recorded one goes by its key: its lowest part's id.
pub fn found_key(part: PartId) -> Text {
    format!("{FOUND}{part}").into()
}

/// The part of a found room's text; None for a recorded room's key.
pub fn found_part(key: &Text) -> Option<PartId> {
    key.as_str()?.strip_prefix(FOUND)?.parse().ok().map(PartId)
}

/// What rooms that are read, not recorded, have before their part's id.
pub const FOUND: &str = "read:";

named! {
    pub enum RoomKind { Room = "room", Corridor = "corridor", LookOnly = "look-only" }
}

/// A row of the room list.
#[derive(Clone)]
pub struct RoomRow {
    /// None for one that was found and isn't kept track of yet.
    pub key: Option<Text>,
    /// Its walked parts, or for a look-only room its Room parts and Meshes.
    pub parts: Vec<PartId>,
    pub name: Text,
    pub kind: RoomKind,
    /// The height of its lowest walked floor in the ship; None for a room that leans, has no down, or that nobody walks in.
    pub floor_ft: Option<f64>,
    /// Two doors and over three times as long as wide: it may be a corridor. Never marked by itself.
    pub maybe_corridor: bool,
    /// It is a platform (platforms.rs), and the room it stands in; None where no room names it any more.
    pub platform: bool,
    pub within: Option<Text>,
}

// ------------------------------------------------------------------ the list

/// Every room, recorded or found, each walked part once.
pub fn room_list(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<RoomRow>, SohError> {
    let doors = doors_by_void(d);
    let mut out = vec![];
    for (k, r) in c.rooms.iter().flat_map(|e| e.rooms.iter()) {
        let walked = walked_now(d, r);
        let look_only = r.walked == Walked::Nowhere;
        let parts = if look_only { own_parts(r).into_iter().filter(|id| d.parts.held(*id).is_some_and(|p| matches!(p.ty, ROOM | MESH))).collect() } else { walked.clone() };
        let joints = c.rooms.iter().flat_map(|e| e.links.values()).filter(|l| l.kind == RoomLinkKind::Door && l.ends.iter().any(|x| matches!(x, LinkEnd::Room { room, .. } if room == k))).count();
        out.push(RoomRow {
            key: Some(k.clone()),
            parts,
            name: r.name.clone(),
            kind: if r.corridor { RoomKind::Corridor } else if look_only { RoomKind::LookOnly } else { RoomKind::Room },
            floor_ft: if look_only { None } else { floor_of_record(d, r, &walked)? },
            maybe_corridor: !r.corridor && !look_only && joints.max(doors_of(d, &walked, &doors)) == 2 && is_long(d, &walked)?,
            platform: super::platforms::platform_of(r).is_some(),
            within: c.rooms.as_ref().and_then(|e| super::platforms::host_of(e, k)),
        });
    }
    for f in found_rooms(d, c) {
        let floor_ft = if f.look_only { None } else { floor_of_parts(d, &f.parts)? };
        let maybe_corridor = !f.look_only && doors_of(d, &f.parts, &doors) == 2 && is_long(d, &f.parts)?;
        out.push(RoomRow { key: None, name: f.name, kind: if f.look_only { RoomKind::LookOnly } else { RoomKind::Room }, floor_ft, maybe_corridor, parts: f.parts, platform: false, within: None });
    }
    Ok(out)
}

/// A room nobody keeps track of: its walked parts, or a look-only one's Room parts and Meshes, by id.
#[derive(Clone)]
pub struct FoundRoom {
    pub parts: Vec<PartId>,
    pub name: Text,
    pub look_only: bool,
}

/// The rooms the record doesn't have. Each untied room void is one; those that share a group and touch are one together. A group with Room
/// parts and no walked part is a room for looks, with its Meshes. One of Meshes alone is furniture or trim (74 of the 81 on ten sample ships)
/// and no room, unless the user has Drydock keep it as one.
pub fn found_rooms(d: &Arc<Design>, c: &Arc<Companion>) -> Vec<FoundRoom> {
    let mut rooms: Vec<(String, Vec<PartId>, Vec<Bounds>)> = vec![];
    for id in found_voids(d, c) {
        let Some(p) = d.parts.held(id) else { continue };
        let (g, Some(b)) = (group_text(p), part_bounds(p)) else { continue };
        let near = |x: &(String, Vec<PartId>, Vec<Bounds>)| !g.is_empty() && x.0 == g && x.2.iter().any(|q| meets(&grown(q, TOUCH_FT), &b));
        let (with, mut rest): (Vec<_>, Vec<_>) = std::mem::take(&mut rooms).into_iter().partition(near);
        let mut one = (g.clone(), vec![id], vec![b]);
        for x in with {
            one.1.extend(x.1);
            one.2.extend(x.2);
        }
        rest.push(one);
        rooms = rest;
    }
    // By group, the name the user gave its first named Room part. Looked up once a call: a ship can have hundreds of rooms and 60,000 parts.
    let mut shown: HashMap<String, Text> = HashMap::new();
    for p in d.parts.iter().filter(|p| p.ty == ROOM) {
        if let Some(name) = part_name(c, p.id) {
            shown.entry(group_text(p)).or_insert(name);
        }
    }
    let named = |ids: &[PartId], g: &str| -> Text {
        // That name comes first, as the outliner shows it.
        shown.get(g).filter(|_| !g.is_empty()).cloned().or_else(|| (!g.is_empty()).then(|| g.into())).unwrap_or_else(|| format!("Room {}", ids[0]).into())
    };
    let mut out: Vec<FoundRoom> = rooms
        .into_iter()
        .map(|(g, mut parts, _)| {
            parts.sort_unstable();
            FoundRoom { name: named(&parts, &g), parts, look_only: false }
        })
        .collect();
    let owned: HashSet<PartId> = c.rooms.iter().flat_map(|e| e.rooms.values().flat_map(|r| own_parts(r)).chain(e.links.values().flat_map(|l| crate::companion::drop::link_part_ids(l).collect::<Vec<_>>()))).collect();
    let mut looks: BTreeMap<String, Vec<PartId>> = BTreeMap::new();
    let walked: HashSet<String> = d.parts.iter().filter(|p| p.ty == ROOM_VOID || owned.contains(&p.id)).map(|p| group_text(p)).collect();
    for p in d.parts.iter().filter(|p| matches!(p.ty, ROOM | MESH) && !owned.contains(&p.id)) {
        let g = group_text(p);
        if !g.is_empty() && !walked.contains(&g) {
            looks.entry(g).or_default().push(p.id);
        }
    }
    looks.retain(|_, l| l.iter().any(|id| d.parts.held(*id).is_some_and(|p| p.ty == ROOM)));
    out.extend(looks.into_iter().map(|(g, mut parts)| {
        parts.sort_unstable();
        FoundRoom { name: named(&parts, &g), parts, look_only: true }
    }));
    out.sort_by_key(|f| f.parts[0]);
    out
}

/// Walked parts of one group this near each other are one room.
const TOUCH_FT: f64 = 0.05;

/// Every door with the box of the voids tied to it and of itself.
pub(super) fn doors_by_void(d: &Design) -> Vec<(PartId, Bounds)> {
    let mut of: BTreeMap<PartId, Vec<Bounds>> = BTreeMap::new();
    for p in d.parts.iter().filter(|p| p.ty == ROOM_VOID && is_tied(p)) {
        let door = tie_of(p).0;
        if d.parts.held(door).is_some_and(|x| x.ty == DOOR) {
            of.entry(door).or_default().extend(part_bounds(p));
        }
    }
    of.into_iter().filter_map(|(k, l)| Some((k, joined(l)?))).collect()
}

fn doors_of(d: &Design, walked: &[PartId], doors: &[(PartId, Bounds)]) -> usize {
    let own: Vec<Bounds> = walked.iter().filter_map(|id| part_bounds(d.parts.held(*id)?)).collect();
    doors.iter().filter(|(_, b)| own.iter().any(|o| meets(&grown(o, TOUCH_FT), b))).count()
}

/// Whether a walked space is over three times as long as it is wide, along its longest side.
fn is_long(d: &Arc<Design>, walked: &[PartId]) -> Result<bool, SohError> {
    let [id] = walked else { return Ok(false) };
    let Some((_, pieces)) = pieces_of_void(d, *id)? else { return Ok(false) };
    let l = rough_outline(&pieces[0].outline);
    let Some(way) = longest_side(&l) else { return Ok(false) };
    let spread = |v: Vec2| {
        let [lo, hi] = l.iter().map(|p| p[0] * v[0] + p[1] * v[1]).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], x| [a.min(x), b.max(x)]);
        hi - lo
    };
    Ok(spread(way) > 3.0 * spread([-way[1], way[0]]))
}

fn longest_side(l: &[Vec2]) -> Option<Vec2> {
    let sides = (0..l.len()).map(|i| [l[(i + 1) % l.len()][0] - l[i][0], l[(i + 1) % l.len()][1] - l[i][1]]);
    let s = sides.max_by(|a, b| hypot2(a[0], a[1]).total_cmp(&hypot2(b[0], b[1])))?;
    let n = hypot2(s[0], s[1]);
    (n > 0.0).then(|| [s[0] / n, s[1] / n])
}

// ------------------------------------------------------------------ a walked part as pieces

/// The pieces a found walked space stands for, in a frame with its floor at 0: its own outline when it is a prism, else None. Upright
/// sides, one flat floor and one flat ceiling, of any slope. The frame's x runs along its longest side.
pub fn pieces_of_void(d: &Arc<Design>, id: PartId) -> Result<Option<(Mat4, Vec<Piece>)>, SohError> {
    let Some(p) = d.parts.held(id).filter(|p| p.ty == ROOM_VOID) else { return refuse(format!("part {id} isn't a room's walkable space")) };
    let Some(m) = list_mesh(p).filter(|m| m.faces() > 0) else { return Ok(None) };
    let up = unit_div_hypot(&room_void_gravity_up(d, id)?);
    let Some(at) = floor_point(p, &up) else { return Ok(None) };
    let mut frame = measure_frame(&up);
    (frame[3], frame[7], frame[11]) = (at[0], at[1], at[2]);
    let Some(ends) = ends_of(m, &frame)? else { return Ok(None) };
    // Turned to its longest side, so a room set at an angle has an outline with round numbers.
    if let Some([x, y]) = longest_side(&ends.0.iter().map(|q| [q[0], q[1]]).collect::<Vec<_>>()) {
        let turned = frame_of(&at, &std::array::from_fn(|i| col(&frame, 0)[i] * x + col(&frame, 1)[i] * y), &std::array::from_fn(|i| col(&frame, 1)[i] * x - col(&frame, 0)[i] * y), &up);
        frame = turned;
    }
    let Some((floor, top)) = ends_of(m, &frame)? else { return Ok(None) };
    let slope = |l: &[Vec3]| -> Option<Slope> {
        let n = newell(l);
        let (x, y) = (-n[0] / n[2], -n[1] / n[2]);
        let tidy = |v: f64| if v.abs() < 1e-6 { 0.0 } else { v };
        let z = l.iter().map(|q| q[2] - x * q[0] - y * q[1]).sum::<f64>() / l.len() as f64;
        (x.is_finite() && y.is_finite()).then(|| Slope { z: tidy(z), x: tidy(x), y: tidy(y) })
    };
    let (Some(low), Some(high)) = (slope(&floor), slope(&top)) else { return Ok(None) };
    let mut outline: Vec<Corner> = floor.iter().map(|q| Corner { at: [q[0], q[1]], bulge: None }).collect();
    if area_twice(&outline.iter().map(|c| c.at).collect::<Vec<_>>()) < 0.0 {
        outline.reverse();
    }
    Ok(Some((frame, vec![Piece { id: "p1".into(), outline, floor: low, ceiling: Ceiling::Slope(high) }])))
}

/// The pieces of several walked parts together, in the first one's frame; None when one of them is no prism, or they have different ups.
pub(super) fn pieces_of_set(d: &Arc<Design>, set: &[PartId]) -> Result<Option<(Mat4, Vec<Piece>)>, SohError> {
    let (mut frame, mut pieces): (Option<Mat4>, Vec<Piece>) = (None, vec![]);
    for id in set {
        let Some((f, l)) = pieces_of_void(d, *id)? else { return Ok(None) };
        let to = *frame.get_or_insert(f);
        if dot(&col(&to, 2), &col(&f, 2)) < 1.0 - 1e-6 {
            return Ok(None);
        }
        let m = multiply(&invert_affine(&to)?, &f);
        for p in &l {
            pieces.push(Piece { id: format!("p{}", pieces.len() + 1).into(), ..piece_by(p, &m) });
        }
    }
    Ok(frame.map(|f| (f, pieces)))
}

/// A found room's walked parts in the order its record takes them: the largest first, whose frame, group and settings are the room's.
pub(super) fn largest_first(d: &Design, set: &mut [PartId]) {
    let size = |id: &PartId| d.parts.held(*id).and_then(|p| part_bounds(p)).map_or(0.0, |b| (0..3).map(|k| b.max[k] - b.min[k]).product::<f64>());
    set.sort_by(|a, b| size(b).total_cmp(&size(a)).then(a.cmp(b)));
}

/// The floor's and the ceiling's outlines of a prism in a frame, or None when the mesh isn't one.
fn ends_of(m: &Arc<crate::mesh::Mesh>, frame: &Mat4) -> Result<Option<(Vec<Vec3>, Vec<Vec3>)>, SohError> {
    let mut flat: Vec<Vec<Vec3>> = vec![];
    for area in written_of(m, &invert_affine(frame)?) {
        let loops: Vec<Vec<Vec3>> = area.iter().map(|l| l.as_chunks::<3>().0.iter().map(|q| q.map(|x| x / 1000.0)).collect()).collect();
        let n = newell(&loops[0]);
        if n[2].abs() <= 1e-3 * crate::vec3::length(&n) {
            continue;
        }
        if loops.len() != 1 || flat.len() == 2 {
            return Ok(None);
        }
        flat.push(loops.into_iter().next().unwrap_or_default());
    }
    let [a, b] = &flat[..] else { return Ok(None) };
    // The same corners in plan, one over the other.
    let over = |a: &[Vec3], b: &[Vec3]| a.iter().all(|p| b.iter().any(|q| hypot2(p[0] - q[0], p[1] - q[1]) <= 0.01));
    if a.len() != b.len() || !over(a, b) || !over(b, a) {
        return Ok(None);
    }
    let mean = |l: &[Vec3]| l.iter().map(|p| p[2]).sum::<f64>() / l.len() as f64;
    Ok(Some(if mean(a) < mean(b) { (a.clone(), b.clone()) } else { (b.clone(), a.clone()) }))
}

// ------------------------------------------------------------------ keeping track of a found room

bag! {
    #[derive(Default)]
    pub struct AdoptOpts {
        may {
            name: Text = "name",
            /// A room for each of the parts, in place of one for them all.
            split: bool = "split",
            corridor: bool = "corridor",
        }
    }
}

/// Has Drydock keep track of a found room, with the user's yes. Its parts stay as they are.
#[derive(Clone)]
pub struct AdoptRoom {
    pub parts: Vec<PartId>,
    pub opts: AdoptOpts,
}

impl Op for AdoptRoom {
    fn label(&self) -> String {
        if self.opts.split == Some(true) { "Track rooms" } else { "Track room" }.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let d = w.design().clone();
        let mut ids = self.parts.clone();
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return refuse("adoptRoom: name the room's walkable parts, or a look-only room's Room parts and Meshes");
        }
        let known: HashSet<PartId> = w.rooms().rooms.values().flat_map(|r| own_parts(r)).collect();
        for id in &ids {
            let Some(p) = d.parts.held(*id) else { return refuse(format!("there is no part {id} in this design")) };
            if known.contains(id) {
                return refuse(format!("part {id} is a room's that Drydock keeps track of already"));
            }
            if !matches!(p.ty, ROOM_VOID | ROOM | MESH) {
                return refuse(format!("part {id} is neither a walkable space nor a Room part or a Mesh"));
            }
            if p.ty == ROOM_VOID && is_tied(p) {
                return refuse(format!("part {id} is a doorway, not a room"));
            }
        }
        let voids: Vec<PartId> = ids.iter().copied().filter(|id| d.parts.held(*id).is_some_and(|p| p.ty == ROOM_VOID)).collect();
        // Naming only a room's Room part means its walked parts too, when there are some.
        let sets: Vec<Vec<PartId>> = if self.opts.split == Some(true) { ids.iter().map(|id| vec![*id]).collect() } else { vec![if voids.is_empty() { ids.clone() } else { voids }] };
        for set in sets {
            adopt(&mut w, &set, &self.opts, &ids)?;
        }
        Ok(w.finish(before))
    }
}

const NOTHING_PLAIN: RoomSurfaces = RoomSurfaces { floor: false, walls: false, ceiling: false };

fn theirs(part: Option<PartId>, job: OwnedJob, key: Text) -> OwnedPart {
    OwnedPart { part, job, key, users: part.is_some(), written: None, settings: Text::from(""), surfaces: None }
}

/// Puts one found room in the record. Its walked parts, its Room parts and its doors are recorded as the user's, under the keys Drydock
/// would give its own, so nothing is made beside them; what the room lacks is recorded as left out. Rooms may share a name: each gets the Room
/// parts that stand round its own walked ones. `asked`: every part the user named.
pub(super) fn adopt(w: &mut Work, set: &[PartId], opts: &AdoptOpts, asked: &[PartId]) -> Result<Text, SohError> {
    let d = w.design().clone();
    let of = |id: PartId| d.parts.held(id);
    let look_only = !set.iter().any(|id| of(*id).is_some_and(|p| p.ty == ROOM_VOID));
    let mut set = set.to_vec();
    largest_first(&d, &mut set);
    let Some(first) = of(set[0]).cloned() else { return refuse(format!("there is no part {} in this design", set[0])) };
    let group = group_text(&first);
    let found = found_rooms(&d, w.companion()).into_iter().find(|f| f.parts.contains(&first.id)).map(|f| f.name).or_else(|| (!group.is_empty()).then(|| group.as_str().into()));
    let blank = |t: &Text| t.to_string().chars().all(crate::js::jsnum::is_js_whitespace);
    let name = match &opts.name {
        Some(n) => named(w, n)?,
        None => free_name(w, &found.filter(|t| !blank(t)).unwrap_or_else(|| format!("Room {}", first.id).into())),
    };
    let e = w.rooms();
    let known: HashSet<PartId> = e.rooms.values().flat_map(|r| own_parts(r)).chain(e.links.values().flat_map(|l| crate::companion::drop::link_part_ids(l).collect::<Vec<_>>())).collect();
    let of_name = |ty: u8| d.parts.iter().filter(|p| p.ty == ty && !group.is_empty() && group_text(p) == group && !set.contains(&p.id)).collect::<Vec<_>>();
    let split = opts.split == Some(true);
    let beside: Vec<PartId> = if look_only { vec![] } else { of_name(ROOM_VOID).into_iter().filter(|p| !is_tied(p)).map(|p| p.id).collect() };
    let mut shells: Vec<PartId> = vec![];
    for p in of_name(ROOM).into_iter().filter(|p| !known.contains(&p.id) && !(split && asked.contains(&p.id))) {
        let round = walls_of(&d, p, &set, &beside);
        if round.mine || asked.contains(&p.id) {
            shells.push(p.id);
        }
        if round.mine && round.others {
            w.note(format!("Part {} has the walls of another room with the name {group} in it too. It goes with {name}, and stays behind when only the other room moves.", p.id));
        }
    }

    // Its space: the outlines of its walked parts when every one is a prism on one up, else the parts themselves.
    let (frame, pieces) = if look_only { None } else { pieces_of_set(&d, &set)? }.map_or((None, vec![]), |(f, l)| (Some(f), l));
    let up = if look_only { [0.0, 0.0, 1.0] } else { unit_div_hypot(&room_void_gravity_up(&d, first.id)?) };
    let frame: Mat4 = frame.unwrap_or_else(|| {
        let mut m = measure_frame(&up);
        let b = joined(set.iter().filter_map(|id| part_bounds(of(*id)?)));
        let at = if look_only { b.map(|b| { let c = middle_of(&b); [c[0], c[1], b.min[2]] }) } else { floor_point(&first, &up) }.unwrap_or([0.0; 3]);
        (m[3], m[7], m[11]) = (at[0], at[1], at[2]);
        m
    });
    let mut run = None;
    if opts.corridor == Some(true) {
        if let ([id], false) = (&set[..], look_only) {
            if let Some(m) = of(*id).and_then(|p| list_mesh(p)) {
                run = run_of_shell(&Shell { key: "run".to_owned(), faces: transform_faces(m, &invert_affine(&frame)?)? });
            }
        }
        if run.is_none() {
            w.note(format!("{name} is marked as a hallway, but its walkable space isn't of one width, so it can't stretch: its connections become gaps when a room beside it moves."));
        }
    }
    let as_parts = |ids: &[PartId]| Space::Parts(ids.to_vec());
    let (seen, walked) = match (run, pieces.is_empty()) {
        (Some(run), _) => (Space::Run(run), Walked::Seen),
        (None, false) => (Space::Pieces(pieces), Walked::Seen),
        (None, true) if look_only => (as_parts(&set), Walked::Nowhere),
        (None, true) => (as_parts(if shells.is_empty() { &set } else { &shells }), Walked::Space(Box::new(as_parts(&set)))),
    };
    // The game goes by the name for its light, whichever room has the part.
    let by_name = of_name(ROOM);
    let lit = shells.iter().chain(&set).filter_map(|id| of(*id)).chain(by_name).find(|p| p.ty == ROOM);
    let light = match lit.and_then(|p| num_setting(p, "light")) {
        Some(0.0) => InteriorLight::Dark,
        Some(2.0) => InteriorLight::Dim,
        _ => InteriorLight::Bright,
    };
    let sunlit = lit.is_some_and(|p| matches!(setting_of(p, "sunlit"), Some(SettingValue::Bool(true))));
    let space_box = joined(set.iter().filter_map(|id| part_bounds(of(*id)?)));
    let crew = !look_only && d.parts.iter().filter_map(|p| path_ends(p)).any(|ends| ends.iter().any(|e| space_box.as_ref().is_some_and(|b| super::extent::holds(b, e))));
    let by_parts = matches!(seen, Space::Parts(_));
    let mut r = RoomRecord {
        name: name.clone(),
        frame,
        seen,
        walked,
        surfaces: NOTHING_PLAIN,
        light: vec![LightArea { group: group.as_str().into(), light, sunlit, pieces: None, fix: None }],
        gravity: vec![GravityArea { on: look_only || num_setting(&first, "gravity") != Some(2.0), down: GravityDown::Flat { dir: [0.0, 0.0, -1.0] }, weightless: false, pieces: None, turn_deg: None }],
        crew,
        access: num_setting(&first, "access").unwrap_or(0.0) as u8,
        sight: false,
        corridor: opts.corridor == Some(true),
        inside: vec![],
        belongs: Belongs::default(),
        open_edges: vec![],
        note: None,
        uses: vec![],
        parts: vec![],
        crawl: false,
        extra: None,
    };
    let (e, key) = crate::companion::rooms::with_new_room(&w.rooms(), r.clone());
    w.set_rooms(e);
    // Drydock's own keys for what it would make. A walked space that is a model as it is has nothing made for it.
    let mut parts: Vec<OwnedPart> = vec![];
    let mut walked = if look_only { vec![] } else { set.clone() };
    let mut lights = shells.clone();
    for x in wanted_of_room(w, &key)?.iter().filter(|x| x.job != OwnedJob::Walked || !by_parts || look_only) {
        let from = if x.job == OwnedJob::Walked { &mut walked } else { &mut lights };
        let one = if from.is_empty() { None } else { Some(from.remove(0)) };
        parts.push(theirs(one, x.job, x.key.as_str().into()));
    }
    let named = |id: PartId, job: OwnedJob| theirs(Some(id), job, format!("yours {id}").into());
    parts.extend(walked.into_iter().map(|id| named(id, OwnedJob::Walked)));
    parts.extend(lights.into_iter().map(|id| named(id, OwnedJob::Light)));
    r.parts = parts;
    w.set_room(&key, r.clone());
    // Edges nothing holds are left as they are: the ship was made so, and the check says which.
    if !look_only {
        let open = super::edges::room_edges(w.design(), w.companion(), &key)?.into_iter().filter(|e| e.holds == super::edges::Holds::No).map(|e| Text::from(e.key)).collect();
        w.set_room(&key, RoomRecord { open_edges: open, ..r });
    }
    adopt_joints(w, &key)?;
    if opts.name.is_some() && (group.is_empty() || super::rename::TAKEN_GROUPS.contains(&group.as_str())) {
        super::rename::name_own(w, &key, &group.as_str().into())?;
    }
    Ok(key)
}

/// Whose walls a Room part is: a room's whose walked parts are `mine`, and others' of the same name too.
struct WallsOf {
    mine: bool,
    others: bool,
}

/// By place: a part that reaches round at least half of a walked one is its walls. One wall alone reaches round none, and is of the nearest.
fn walls_of(d: &Design, p: &Part, mine: &[PartId], others: &[PartId]) -> WallsOf {
    let Some(b) = part_bounds(p).filter(|_| !others.is_empty()) else { return WallsOf { mine: true, others: false } };
    let boxes = |ids: &[PartId]| -> Vec<Bounds> { ids.iter().filter_map(|id| part_bounds(d.parts.held(*id)?)).collect() };
    let round = |v: &Bounds| (0..3).map(|k| ((b.max[k].min(v.max[k]) - b.min[k].max(v.min[k])) / (v.max[k] - v.min[k]).max(1e-6)).clamp(0.0, 1.0)).product::<f64>() >= 0.5;
    // How far apart, and between boxes as near, how far from middle to middle.
    let off = |v: &Bounds| {
        let gap: Vec3 = std::array::from_fn(|k| (b.min[k] - v.max[k]).max(v.min[k] - b.max[k]).max(0.0));
        (length(&gap), length(&sub(&middle_of(&b), &middle_of(v))))
    };
    let nearest = |l: &[Bounds]| l.iter().map(off).min_by(|x, y| x.0.total_cmp(&y.0).then(x.1.total_cmp(&y.1))).unwrap_or((f64::INFINITY, f64::INFINITY));
    let (own, other) = (boxes(mine), boxes(others));
    let (a, c) = (own.iter().any(round), other.iter().any(round));
    if a || c {
        return WallsOf { mine: a, others: c };
    }
    let (x, y) = (nearest(&own), nearest(&other));
    let near = if (x.0 - y.0).abs() > 0.01 { x.0 < y.0 } else { x.1 <= y.1 };
    WallsOf { mine: near, others: false }
}

/// Records the doors between a room just taken over and others Drydock keeps track of, their doorways and paths as the user's.
fn adopt_joints(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let (d, e) = (w.design().clone(), w.rooms());
    let taken: HashSet<PartId> = e.links.values().filter_map(|l| l.part).collect();
    let spaces = e.rooms.iter().map(|(k, r)| Ok((k.clone(), r.clone(), RoomSpace::new(&d, r)?))).collect::<Result<Vec<_>, SohError>>()?;
    let mut ties: BTreeMap<PartId, Vec<Arc<Part>>> = BTreeMap::new();
    for p in d.parts.iter().filter(|p| p.ty != DOOR && is_tied(p)) {
        ties.entry(tie_of(p).0).or_default().push(p.clone());
    }
    for (door, tied) in ties {
        let Some(p) = d.parts.held(door).filter(|p| p.ty == DOOR && !taken.contains(&p.id)) else { continue };
        let Some(leaf) = leaf_of(p) else { continue };
        let side = |k: f64| -> Option<&(Text, Arc<RoomRecord>, RoomSpace)> {
            let mut l: Vec<_> = spaces.iter().filter(|x| walked_beside(&leaf, k, &x.2)).collect();
            l.sort_by(|a, b| a.2.size.total_cmp(&b.2.size));
            l.first().copied()
        };
        let (Some(front), Some(back)) = (side(1.0), side(-1.0)) else { continue };
        if front.0 == back.0 || front.0 != *key && back.0 != *key {
            continue;
        }
        let place = place_of_leaf(&leaf);
        let (hw, h) = (leaf.width / 2.0, leaf.height);
        let end = |x: &(Text, Arc<RoomRecord>, RoomSpace)| -> Result<LinkEnd, SohError> { Ok(LinkEnd::Room { room: x.0.clone(), at: multiply(&invert_affine(&x.1.frame)?, &place), on: None }) };
        let outline = [[-hw, 0.0], [hw, 0.0], [hw, h], [-hw, h]].map(|at| Corner { at, bulge: None }).to_vec();
        let crew = tied.iter().any(|q| path_ends(q).is_some());
        let (next, link) = crate::companion::rooms::with_new_link(&w.rooms(), RoomLinkKind::Door, vec![end(front)?, end(back)?], &mut |l| {
            l.outline.clone_from(&outline);
            l.part = Some(door);
            l.crew = crew;
            // Known for this link's while its keys are asked for: what the door has isn't left out of them (links.rs passage_of).
            l.parts = tied.iter().map(|q| theirs(Some(q.id), OwnedJob::Doorway, "yours".into())).collect();
        });
        let was = w.rooms();
        w.set_rooms(next);
        // A doorway Drydock can't read as one of its own is left out of the record; the door still goes with its wall.
        let Ok(wanted) = wanted_of_link(w, &link) else {
            w.set_rooms(was);
            continue;
        };
        let mut left = tied.clone();
        let mut parts = vec![];
        for x in &wanted {
            let one = left.iter().position(|q| q.ty == x.ty).map(|i| left.remove(i).id);
            parts.push(theirs(one, x.job, x.key.as_str().into()));
        }
        parts.extend(left.iter().map(|q| theirs(Some(q.id), if path_ends(q).is_some() { OwnedJob::Path } else { OwnedJob::Doorway }, format!("yours {}", q.id).into())));
        let l = w.link(&link)?;
        w.set_link(&link, RoomLink { parts, ..(*l).clone() });
    }
    Ok(())
}

// ------------------------------------------------------------------ a room for a space without one

/// An opening a proposal leaks through.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Leak {
    pub at: Vec3,
    pub width_ft: f64,
}

#[derive(Clone, Default)]
pub struct Proposal {
    /// In the ship's axes, their plan origin the point asked about and their floor at 0: `frame` puts them there.
    pub pieces: Vec<Piece>,
    /// Where people can be in place of the pieces, for a space that is all of the inside of one hull part (`Space::Filled`).
    pub walked: Option<Space>,
    pub frame: Option<Mat4>,
    pub leaks: Vec<Leak>,
}

/// How far from the point a proposal looks at first, and the size of its cells then. A space that goes on past it is looked at twice as
/// far, and so on to the ends of the ship, in cells of a 240th of the width.
const LOOK_FT: f64 = 60.0;
const LOOK_CELL_FT: f64 = 0.5;
/// Cells across at most.
const LOOK_CELLS: f64 = 240.0;
/// How far past its end a step still meets a wall: well over any rounding of feet made from meters, well under any gap.
const PAST_FT: f64 = 0.001;
/// The widest opening that is taken for one: past this the space is open on that side.
const WIDEST_LEAK_FT: f64 = 12.0;

/// The faces of a part that can bound a room.
fn wall_faces(p: &Part) -> Option<&Arc<Mesh>> {
    match &p.body {
        _ if !matches!(p.ty, HULL | MESH | ROOM | WINDOW | DOOR) => None,
        PartBody::State(s) => s.meshes.iter().find(|m| m.state == DOOR_CLOSED).map(|m| &m.mesh),
        _ => p.meshes().next(),
    }
}

/// A part that can bound a room.
struct Wall {
    id: PartId,
    around: Bounds,
    skin: Skin,
    hull: bool,
}

/// The parts that can bound a room near a place.
struct Walls(Vec<Wall>);

impl Walls {
    fn within(d: &Design, near: &Bounds) -> Walls {
        let mut found = vec![];
        d.parts.index().parts(&d.parts).meeting(&Box3::around(near), &mut found);
        let wall = |p: &Arc<Part>| {
            let m = wall_faces(p)?;
            Some(Wall { id: p.id, around: box_of(m.shape.pos.view().iter())?, skin: skin_of_faces(m)?, hull: p.ty == HULL })
        };
        Walls(found.iter().filter_map(|i| wall(d.parts.get(*i as usize)?)).collect())
    }

    /// How much of a straight way is in the ship: up to the first face of a hull on it (where it meets none, to the last wall), and through every
    /// hull its start lies in and those that go on from there. 0 where it meets nothing.
    fn in_ship(&self, a: &Vec3, b: &Vec3) -> (f64, f64) {
        let Some(q) = box_of([a, b]) else { return (0.0, 0.0) };
        // Two faces met this close together are one, met on their shared edge.
        let same = PAST_FT / length(&sub(b, a));
        let (mut hull, mut last) = (None::<f64>, 0.0f64);
        let mut spans: Vec<(f64, f64)> = vec![];
        for w in self.0.iter().filter(|w| meets(&w.around, &grown(&q, 0.01))) {
            let mut met: Vec<f64> = vec![];
            skin_segment_hits(&w.skin, a, b, true, |t, _| met.push(t));
            last = met.iter().copied().fold(last, f64::max);
            if !w.hull || met.is_empty() {
                continue;
            }
            met.sort_by(f64::total_cmp);
            met.dedup_by(|t, before| *t - *before < same);
            hull = Some(hull.map_or(met[0], |x| x.min(met[0])));
            // An odd number of faces on the way out: it starts in this hull.
            if met.len() % 2 == 1 {
                met.insert(0, 0.0);
            }
            spans.extend(met.chunks_exact(2).map(|x| (x[0], x[1])));
        }
        spans.sort_by(|x, y| x.0.total_cmp(&y.0));
        let through = spans.iter().fold(0.0f64, |end, x| if x.0 <= end + same { end.max(x.1) } else { end });
        let first = hull.unwrap_or(last);
        (first, first.max(through))
    }

    /// The nearest face between two places, the far one included: its share of the way and its normal, whichever way it shows.
    /// `skin_segment_hits` leaves both ends of a way out, so a wall lying on a cell's place would stop neither the step onto it nor
    /// the one off it. The way is asked for PAST_FT longer: a wall on a cell's place, or off it by a rounding, stops the step that
    /// comes there, from either side, and nobody is ever on it to step off.
    fn hit(&self, a: &Vec3, b: &Vec3) -> Option<(f64, Vec3)> {
        self.hit_of(a, b, &|_| true)
    }

    /// The same of some of them.
    fn hit_of(&self, a: &Vec3, b: &Vec3, of: &dyn Fn(&Wall) -> bool) -> Option<(f64, Vec3)> {
        let more = 1.0 + PAST_FT / length(&sub(b, a));
        let b = add_scaled(a, &sub(b, a), more);
        let q = box_of([a, &b])?;
        let mut best: Option<(f64, Vec3)> = None;
        for w in self.0.iter().filter(|w| meets(&w.around, &grown(&q, 0.01)) && of(w)) {
            skin_segment_hits(&w.skin, a, &b, true, |t, n| if best.is_none_or(|x| t < x.0) { best = Some((t, n)) });
        }
        best.map(|(t, n)| (t * more, n))
    }
}

/// The most of a proposed room that may lie past the hull. The corners of one with upright walls and flat ends do in any round hull. One whose ends slope goes on out, the farther the wider it
/// is: where it leads out farther than SLOPING_OUT_FT, only a tenth of it may.
const OUT_SHARE: f64 = 1.0 / 3.0;
const SLOPING_OUT_SHARE: f64 = 0.1;
const SLOPING_OUT_FT: f64 = 15.0;
/// The least height of a room people stand in. A lower one is proposed only where the hull leaves none so high.
const STANDING_FT: f64 = 7.0;
/// The most places the hull over and under a proposed room is asked for.
const MOST_COLUMNS: usize = 160;

/// A place of the region: how high the nearest faces of a hull are under and over it, and from where to where the ship goes, through every hull there. Heights are over the floor under the point
/// asked about.
struct Column {
    at: Vec2,
    low: f64,
    high: f64,
    bottom: f64,
    top: f64,
}

/// How much of a piece between two planes is in the ship and how much is out of it, in feet of height over all these places, and how far it leads out at most.
fn in_and_out(columns: &[Column], floor: &Slope, ceiling: &Slope) -> (f64, f64, f64) {
    columns.iter().fold((0.0, 0.0, 0.0), |(inside, out, far), c| {
        let (a, b) = (super::shape::floor_at(floor, &c.at), super::shape::floor_at(ceiling, &c.at));
        let all = (b - a).max(0.0);
        let within = (b.min(c.top) - a.max(c.bottom)).clamp(0.0, all);
        (inside + within, out + all - within, f64::max(far, f64::max(b - c.top, c.bottom - a)))
    })
}

/// The floor and the ceiling of a proposed room: the faces under and over the point, drawn on over all of it, where that stays in the ship. In a round hull they soon leave it, so there one of them or
/// both are level, as high as at the point. Where nobody could stand in that, or it is out of the ship as well, they may also be as low and as high as the hull is in the middle of all the
/// region's places. Of those people can stand in, the one that has the most in the ship and the least out of it. `over`: the point's own height. None where the ship ends too near for all of them.
fn floor_and_ceiling(columns: &[Column], floor: Slope, ceiling: Slope, over: f64) -> Option<(Slope, Slope)> {
    /// A slope of less is a rounding in the hull's points.
    const LEVEL: f64 = 0.01;
    // Whether people can stand in it, and how much more of it is in the ship than out. None where too much is out.
    let fits = |f: &Slope, c: &Slope| {
        let (inside, out, far) = in_and_out(columns, f, c);
        let slopes = [f.x, f.y, c.x, c.y].iter().any(|x| x.abs() > LEVEL);
        let most = if slopes && far > SLOPING_OUT_FT { SLOPING_OUT_SHARE } else { OUT_SHARE };
        (inside > 0.0 && out <= (inside + out) * most).then_some((c.z - f.z >= STANDING_FT, inside - out))
    };
    if fits(&floor, &ceiling).is_some() {
        return Some((floor, ceiling));
    }
    let best = |floors: &[Slope], ceilings: &[Slope]| {
        let mut best: Option<((bool, f64), Slope, Slope)> = None;
        for (f, c) in floors.iter().flat_map(|f| ceilings.iter().map(move |c| (f, c))) {
            let crossed = columns.iter().any(|q| super::shape::floor_at(c, &q.at) <= super::shape::floor_at(f, &q.at));
            if let Some(how) = fits(f, c).filter(|x| !crossed && best.as_ref().is_none_or(|b| *x > b.0)) {
                best = Some((how, *f, *c));
            }
        }
        best
    };
    let level = |z: f64| Slope { z, x: 0.0, y: 0.0 };
    let middle = |of: fn(&Column) -> f64| {
        let mut l: Vec<f64> = columns.iter().map(of).collect();
        l.sort_by(f64::total_cmp);
        l.get(l.len() / 2).copied()
    };
    let (mut floors, mut ceilings) = (vec![floor, level(floor.z)], vec![ceiling, level(ceiling.z)]);
    let mut found = best(&floors, &ceilings);
    if !found.as_ref().is_some_and(|b| b.0 .0) {
        floors.extend(middle(|c| c.low).filter(|z| *z < over).map(level));
        ceilings.extend(middle(|c| c.high).filter(|z| *z > over).map(level));
        found = best(&floors, &ceilings);
    }
    found.map(|b| (b.1, b.2))
}

/// A room for a space with no walked part: filled outward from a point to the solid and Mesh faces round it. Never over a whole ship. The
/// fill goes level, at a body's middle, a cell at a time; where it gets out, the narrowest way it got out by is taken for an opening
/// (the fill of a wider and wider body, until one stays in) and named.
pub fn propose_room(d: &Arc<Design>, c: &Arc<Companion>, at: &Vec3) -> Result<Proposal, SohError> {
    let asked = || format!("({}, {}, {}) ft", f2(at[0]), f2(at[1]), f2(at[2]));
    let outside = || refuse(format!("{} is outside the ship, so there is no room to fill. Give a place inside the hull", asked()));
    let Some(ship) = joined(d.parts.iter().filter_map(|p| box_of(wall_faces(p)?.shape.pos.view().iter()))) else { return outside() };
    if !holds(&ship, at) {
        return outside();
    }
    // Straight up and down, and to eight sides, as far as the ship goes.
    let far = length(&sub(&ship.max, &ship.min)) + 1.0;
    let ray = |way: Vec3| {
        let to = add_scaled(at, &way, far);
        box_of([at, &to]).and_then(|b| Walls::within(d, &grown(&b, 0.1)).hit(at, &to)).map(|(t, n)| (t * far, n))
    };
    let (floor, top) = match (ray([0.0, 0.0, -1.0]), ray([0.0, 0.0, 1.0])) {
        (Some(floor), Some(top)) => (floor, top),
        (None, None) => return outside(),
        (floor, _) => {
            // Under a hull or on its top there is open space to most sides too.
            let h = std::f64::consts::FRAC_1_SQRT_2;
            let round = [[1.0, 0.0], [h, h], [0.0, 1.0], [-h, h], [-1.0, 0.0], [-h, -h], [0.0, -1.0], [h, -h]];
            if round.iter().filter(|w| ray([w[0], w[1], 0.0]).is_some()).count() <= round.len() / 2 {
                return outside();
            }
            return refuse(format!("there is {} {}, so there is no room to fill. Close the hull there, or draw the room", if floor.is_none() { "no floor under" } else { "nothing over" }, asked()));
        }
    };
    let (fz, tz) = (at[2] - floor.0, at[2] + top.0);
    let plane = |z: f64, n: &Vec3| if n[2].abs() > 0.05 * crate::vec3::length(n) { Slope { z: z - fz, x: -n[0] / n[2] + 0.0, y: -n[1] / n[2] + 0.0 } } else { Slope { z: z - fz, x: 0.0, y: 0.0 } };
    let z = fz + 3.0f64.min((tz - fz) / 2.0);
    // Past the ship on every side: who gets there is out of it.
    let most = (0..2).map(|k| (at[k] - ship.min[k]).max(ship.max[k] - at[k])).fold(0.0, f64::max) * (1.0 + 4.0 / LOOK_CELLS) + 2.0 * LOOK_CELL_FT;
    let mut look = LOOK_FT;
    let (region, leaks, cell, walls) = loop {
        let cell = LOOK_CELL_FT.max(2.0 * look / LOOK_CELLS);
        let walls = Walls::within(d, &Bounds { min: [at[0] - look, at[1] - look, z - 1.0], max: [at[0] + look, at[1] + look, z + 1.0] });
        if let Some((region, leaks)) = filled_from(&|a, b| walls.hit(a, b).is_some(), &|c| [at[0] + f64::from(c[0]) * cell, at[1] + f64::from(c[1]) * cell, z], cell, (look / cell) as i32) {
            break (region, leaks, cell, walls);
        }
        if look >= most {
            return refuse(format!("the space round {} isn't closed: it is open for more than 12 ft (3.66 m) on some side, so there is no room to fill. Close the hull there, or draw the room", asked()));
        }
        look = (2.0 * look).min(most);
    };
    let place = |c: [i32; 2]| -> Vec3 { [at[0] + f64::from(c[0]) * cell, at[1] + f64::from(c[1]) * cell, z] };
    let outline = walls_round(&region, &place, cell, &|a, b| walls.hit(a, b), at);
    let reach = f64::from(region.iter().flatten().map(|c| c.abs()).max().unwrap_or(0)) * cell + 1.0;
    let hulls = Walls::within(d, &Bounds { min: [at[0] - reach, at[1] - reach, ship.min[2] - 1.0], max: [at[0] + reach, at[1] + reach, ship.max[2] + 1.0] });
    let mut cells: Vec<[i32; 2]> = region.iter().copied().collect();
    cells.sort_unstable();
    // Out of the ship right away where nothing is over or under a place.
    let column = |c: &[i32; 2]| {
        let from = place(*c);
        let goes = |up: f64| hulls.in_ship(&from, &[from[0], from[1], from[2] + up * far]);
        let ((down, bottom), (up, top)) = (goes(-1.0), goes(1.0));
        Column { at: [from[0] - at[0], from[1] - at[1]], low: z - down * far - fz, high: z + up * far - fz, bottom: z - bottom * far - fz, top: z + top * far - fz }
    };
    let columns: Vec<Column> = super::checks_places::spread(&cells, MOST_COLUMNS).map(column).collect();
    let planes = floor_and_ceiling(&columns, plane(fz, &floor.1), plane(tz, &top.1), at[2] - fz);
    // Two planes hold a space between upright walls. One whose floor or ceiling goes another way is followed.
    let look_at = Look { d, c, at, floor_z: fz, z, cell, cells: (look / cell) as i32 };
    let lower = match (held_by_walls(&look_at, &region, &hulls, planes.as_ref())?, planes.is_some()) {
        (Held::Follows(pieces, walked), _) => return Ok(Proposal { pieces, walked, frame: Some(crate::model::mat4::translation(&[at[0], at[1], fz])), leaks }),
        (Held::Nothing, true) => return refuse(format!("no walkable space inside the hull was found round {}: the floor or the ceiling there runs another way than the hull does farther on. Give another place, make a room of all of the hull part's inside, or draw the room", asked())),
        (Held::Planes(by), _) => by,
        (Held::Nothing, false) => 0.0,
    };
    let outline = outline?;
    let Some((floor, ceiling)) = planes else {
        return refuse(format!("the hull round {} leaves no space with a floor and a ceiling there: a third of it or more would be outside. Make a room of all of the hull part's inside, or draw the room", asked()));
    };
    let ceiling = Slope { z: ceiling.z - lower, ..ceiling };
    // The frame stands on the floor.
    let up = floor.z;
    let on_floor = |s: Slope| Slope { z: s.z - up, ..s };
    let piece = Piece { id: "p1".into(), outline: outline.into_iter().map(|at| Corner { at, bulge: None }).collect(), floor: on_floor(floor), ceiling: Ceiling::Slope(on_floor(ceiling)) };
    Ok(Proposal { pieces: vec![piece], walked: None, frame: Some(crate::model::mat4::translation(&[at[0], at[1], fz + up])), leaks })
}

/// The place a proposal is asked for, and how the space round it is looked at: from cells at one height, so many each way.
struct Look<'a> {
    d: &'a Arc<Design>,
    c: &'a Arc<Companion>,
    at: &'a Vec3,
    /// The height of the floor under the place, which the pieces' heights are over.
    floor_z: f64,
    z: f64,
    cell: f64,
    cells: i32,
}

/// Farther than this through a model that covers a room a plane is no ceiling or floor of it, where so much of the room is like that.
const THROUGH_FT: f64 = 1.0;
/// A ceiling that has to come down by no more than this stays one plane.
const LOWERED_FT: f64 = 1.5;
/// A corner cut off a room at its sides, this much of it or less, is none of what the planes have to keep clear of: people walk up to the side as in a room without, and are held there.
const CUT_FT: f64 = 1.0;
/// Pieces go before planes whose ceiling has to come down farther when they have this much of the planes' floor.
const ABOUT_ALL: f64 = 0.9;
const THROUGH_SHARE: f64 = 0.1;
/// The most places at which two planes are held against the space.
const MOST_HELD: usize = 2000;
/// A part is a floor or a ceiling of a space when it covers so much of it. Anything smaller stands in it.
const COVERS: f64 = 0.25;
/// A space is all of a part's inside when no more than this share of that is somebody else's.
const ALL_OF_IT: f64 = 0.95;

/// How a space is held.
enum Held {
    /// By the two planes, the ceiling so many feet lower than it was given. They lie in the hull.
    Planes(f64),
    /// By pieces that go along with its floor and its ceiling, or as all of the inside of one hull part.
    Follows(Vec<Piece>, Option<Space>),
    /// By nothing that lies in the hull.
    Nothing,
}

/// The space round a place, by what people can stand on in it: the two planes given, where they stay in the hull, as near as the check of walked spaces asks for it (`PAST_WALL_TOLERANCE_FT`), or do with the ceiling a little lower, and don't go through a model that is the
/// room's floor or ceiling. They have all of the floor there is.
/// Else pieces that go along with both (enclosed.rs), which have most of it, and all of the inside of one hull part where none come of it: with gravity that is a strip along its middle (stand.rs).
fn held_by_walls(l: &Look<'_>, region: &HashSet<[i32; 2]>, hulls: &Walls, planes: Option<&(Slope, Slope)>) -> Result<Held, SohError> {
    let plan = |c: [i32; 2]| -> Vec2 { [f64::from(c[0]) * l.cell, f64::from(c[1]) * l.cell] };
    let place = |c: [i32; 2]| -> Vec3 { let [x, y] = plan(c); [l.at[0] + x, l.at[1] + y, l.z] };
    let mut cells: Vec<[i32; 2]> = region.iter().copied().collect();
    cells.sort_unstable();
    let Some(b) = box_of(&cells.iter().map(|c| place(*c)).collect::<Vec<_>>()) else { return Ok(Held::Nothing) };
    let far = hulls.0.iter().flat_map(|w| [(w.around.max[2] - l.z).abs(), (w.around.min[2] - l.z).abs()]).fold(0.0, f64::max) + 1.0;
    let share = |w: &Wall, k: usize| (w.around.max[k].min(b.max[k]) - w.around.min[k].max(b.min[k])) / (b.max[k] - b.min[k]).max(l.cell);
    let covers = |w: &Wall| share(w, 0) > 0.0 && share(w, 1) > 0.0 && share(w, 0) * share(w, 1) >= COVERS;
    // The nearest faces of some parts under and over a cell, over the floor under the place.
    let heights = |c: [i32; 2], of: &dyn Fn(&Wall) -> bool| -> Option<Vec2> {
        let p = place(c);
        let to = |up: f64| hulls.hit_of(&p, &[p[0], p[1], p[2] + up * far], of).map(|(t, _)| l.z + up * t * far - l.floor_z);
        Some([to(-1.0)?, to(1.0)?])
    };
    let some: Vec<[i32; 2]> = super::checks_places::spread(&cells, MOST_HELD).copied().collect();
    // How much lower the ceiling has to be for the planes to lie in the hull, where that leaves people room.
    let mut lower: Option<f64> = None;
    if let Some((floor, ceiling)) = planes {
        let at = |c: &[i32; 2]| { let q = plan(*c); [super::shape::floor_at(floor, &q), super::shape::floor_at(ceiling, &q)] };
        // Through another hull part the ship goes on. Over a hole there is nothing that the plane could go through.
        let leaves = |c: &[i32; 2]| {
            let p = place(*c);
            let goes = |up: f64| match hulls.in_ship(&p, &[p[0], p[1], p[2] + up * far]).1 {
                t if t > 0.0 => l.z + up * far * t - l.floor_z,
                _ => up * f64::INFINITY,
            };
            let [low, high] = at(c);
            [goes(-1.0) - low, high - goes(1.0)]
        };
        let through = |c: &&[i32; 2]| heights(**c, &|w| !w.hull && covers(w)).is_some_and(|h| { let [low, high] = at(c); low < h[0] - THROUGH_FT || high > h[1] + THROUGH_FT });
        // Near a side of the region.
        let near = (CUT_FT / l.cell).ceil() as i32;
        let by_side = |c: &[i32; 2]| (-near..=near).any(|i| (-near..=near).any(|j| !region.contains(&[c[0] + i, c[1] + j])));
        let [under, over] = some.iter().map(|c| (c, leaves(c))).filter(|(c, x)| x[0].max(x[1]) > CUT_FT || !by_side(c)).map(|x| x.1).fold([f64::NEG_INFINITY; 2], |a, b| [a[0].max(b[0]), a[1].max(b[1])]);
        let by = if over > PAST_WALL_TOLERANCE_FT { over } else { 0.0 };
        let head = some.iter().map(|c| { let [low, high] = at(c); high - low }).fold(f64::INFINITY, f64::min) - by;
        lower = (under <= PAST_WALL_TOLERANCE_FT && (by == 0.0 || head >= super::fit::FIT_DEFAULTS.headroom_ft)).then_some(by);
        if lower.is_some_and(|by| by <= LOWERED_FT) && some.iter().filter(through).count() as f64 <= THROUGH_SHARE * some.len() as f64 {
            return Ok(Held::Planes(by));
        }
    }
    let otherwise = lower.map_or(Held::Nothing, Held::Planes);
    // Loose plates each cover little, and together all of it.
    let open = |of: &dyn Fn(&Wall) -> bool| some.iter().filter(|c| heights(**c, of).is_none()).count() as f64 > OUT_SHARE * some.len() as f64;
    let any = |_: &Wall| true;
    let of: &dyn Fn(&Wall) -> bool = if open(&covers) { &any } else { &covers };
    // Over a hole in what covers the room lies what closes it, as a window in the roof: that is the ceiling there.
    let closed = |c: [i32; 2]| -> Option<Vec2> {
        let p = place(c);
        let to = |up: f64| {
            let end = [p[0], p[1], p[2] + up * far];
            hulls.hit_of(&p, &end, of).or_else(|| hulls.hit_of(&p, &end, &any)).map(|(t, _)| l.z + up * t * far - l.floor_z)
        };
        Some([to(-1.0)?, to(1.0)?])
    };
    if some.iter().filter(|c| closed(**c).is_none()).count() as f64 > OUT_SHARE * some.len() as f64 {
        return Ok(otherwise);
    }

    let pieces = super::enclosed::pieces_in(&with_holes(region), [0, 0], &plan, &closed)?;
    let floor_of = |p: &Piece| crate::vec3::area_twice(&p.outline.iter().map(|c| c.at).collect::<Vec<_>>()).abs() / 2.0;
    let drawn: f64 = pieces.iter().map(floor_of).sum();
    let all = region.len() as f64 * l.cell * l.cell;
    let here = pieces.iter().any(|p| crate::build::hull::kernel::inside2(&[0.0, 0.0], &p.outline.iter().map(|c| c.at).collect::<Vec<_>>()));
    if let Held::Planes(_) = otherwise {
        return Ok(if here && drawn >= ABOUT_ALL * all { Held::Follows(pieces, None) } else { otherwise });
    }

    let round: Vec<&Wall> = hulls.0.iter().filter(|w| w.hull && holds(&w.around, l.at) && crate::geometry::walls::skin_winding(&w.skin, l.at, false).abs() > 0.5).collect();
    if let ([one], true) = (&round[..], pieces.is_empty()) {
        let own = |w: &Wall| w.id == one.id;
        if let Some((all, _)) = filled_from(&|a, b| hulls.hit_of(a, b, &own).is_some(), &place, l.cell, l.cells) {
            let mut all: Vec<[i32; 2]> = all.into_iter().collect();
            all.sort_unstable();
            let places: Vec<[i32; 2]> = super::checks_places::spread(&all, MOST_HELD).copied().collect();
            // What stands in it takes its own place from the region, and a bulkhead all that lies behind it.
            let things: Vec<Bounds> = hulls.0.iter().filter(|w| w.id != one.id && !covers(w)).map(|w| grown(&w.around, l.cell)).collect();
            let stands = |p: &Vec3| things.iter().any(|b| (0..2).all(|k| b.min[k] <= p[k] && p[k] <= b.max[k]));
            let same = |c: &&[i32; 2]| {
                let there = region.contains(*c) || stands(&place(**c));
                there && matches!((heights(**c, of), heights(**c, &own)), (Some(a), Some(b)) if (0..2).all(|k| (a[k] - b[k]).abs() < 0.5))
            };
            if places.iter().filter(same).count() as f64 >= ALL_OF_IT * places.len() as f64 {
                if let Some(space) = all_inside(l, one.id)? {
                    return Ok(Held::Follows(pieces, Some(space)));
                }
            }
        }
    }
    Ok(if pieces.is_empty() { otherwise } else { Held::Follows(pieces, None) })
}

/// The region with the small things that stand free in it, which people walk round: a space isn't laid in strips for a column. A core that a room goes all round stays out.
fn with_holes(region: &HashSet<[i32; 2]>) -> BTreeSet<[i32; 2]> {
    const SMALL: f64 = 0.05;
    let ends = |k: usize| (region.iter().map(|c| c[k]).min().unwrap_or(0) - 1, region.iter().map(|c| c[k]).max().unwrap_or(0) + 1);
    let ((x0, x1), (y0, y1)) = (ends(0), ends(1));
    let mut all: BTreeSet<[i32; 2]> = region.iter().copied().collect();
    let mut seen: HashSet<[i32; 2]> = HashSet::new();
    // The first is what lies round the region.
    for from in (x0..=x1).flat_map(|x| (y0..=y1).map(move |y| [x, y])) {
        if region.contains(&from) || !seen.insert(from) {
            continue;
        }
        let mut hole = vec![from];
        let mut i = 0;
        while i < hole.len() {
            let c = hole[i];
            for o in [[c[0] + 1, c[1]], [c[0], c[1] + 1], [c[0] - 1, c[1]], [c[0], c[1] - 1]] {
                if (x0..=x1).contains(&o[0]) && (y0..=y1).contains(&o[1]) && !region.contains(&o) && seen.insert(o) {
                    hole.push(o);
                }
            }
            i += 1;
        }
        if from != [x0, y0] && hole.len() as f64 <= SMALL * region.len() as f64 {
            all.extend(hole);
        }
    }
    all
}

/// All of the inside of a hull part as the space of a room with the ship's down, where the part gives one (filled.rs).
fn all_inside(l: &Look<'_>, part: PartId) -> Result<Option<Space>, SohError> {
    let w = Work::reading(&State::new(l.d.clone(), l.c.clone()))?;
    let Some(m) = super::cuts::whole_for_rooms(&w, part)? else { return Ok(None) };
    let inset_ft = super::filled::inset_for(&w, part, Some(l.at))?;
    let m = transform_faces(&m, &crate::model::mat4::translation(&[-l.at[0], -l.at[1], -l.floor_z]))?;
    let at = [0.0, 0.0, l.at[2] - l.floor_z];
    let there = super::filled::gives_space(&m, inset_ft, [0.0, 0.0, -1.0], &at, &w)?;
    Ok(there.then(|| Space::Filled { of: vec![part], inset_ft }))
}

/// The cells a level line can reach from the middle one, with the openings it was kept from going out by. None when it goes on past `n`
/// cells by more than an opening.
fn filled_from(stopped: &dyn Fn(&Vec3, &Vec3) -> bool, place: &dyn Fn([i32; 2]) -> Vec3, cell: f64, n: i32) -> Option<(HashSet<[i32; 2]>, Vec<Leak>)> {
    const WAYS: [[i32; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];
    let mut open: HashMap<[i32; 2], [bool; 4]> = HashMap::new();
    let mut next = VecDeque::from([[0, 0]]);
    let mut out_of_reach = false;
    while let Some(c) = next.pop_front() {
        if open.contains_key(&c) {
            continue;
        }
        let ways = WAYS.map(|w| !stopped(&place(c), &place([c[0] + w[0], c[1] + w[1]])));
        open.insert(c, ways);
        for (w, _) in WAYS.iter().zip(ways).filter(|x| x.1) {
            let to = [c[0] + w[0], c[1] + w[1]];
            if to[0].abs() > n || to[1].abs() > n {
                out_of_reach = true;
            } else {
                next.push_back(to);
            }
        }
    }
    if !out_of_reach {
        return Some((open.keys().copied().collect(), vec![]));
    }
    let clear = clearance(&open);
    let region = (1..).take_while(|wide| f64::from(2 * wide) * cell <= WIDEST_LEAK_FT).find_map(|wide| held_by(&open, &clear, wide, n))?;
    let leaks = ways_out(&open, &region, place, cell);
    Some((region, leaks))
}

/// How many cells each one is from the nearest stopped way, square steps.
fn clearance(open: &HashMap<[i32; 2], [bool; 4]>) -> HashMap<[i32; 2], i32> {
    let mut out: HashMap<[i32; 2], i32> = HashMap::new();
    let mut next: VecDeque<([i32; 2], i32)> = open.iter().filter(|(_, w)| w.iter().any(|x| !x)).map(|(c, _)| (*c, 0)).collect();
    while let Some((c, k)) = next.pop_front() {
        if out.contains_key(&c) {
            continue;
        }
        out.insert(c, k);
        for dx in -1..=1 {
            for dy in -1..=1 {
                let to = [c[0] + dx, c[1] + dy];
                if open.contains_key(&to) && !out.contains_key(&to) {
                    next.push_back((to, k + 1));
                }
            }
        }
    }
    out
}

/// The cells a body `wide` cells to each side can fill from the start without getting out, and what is within its reach; None when it
/// gets out too, or can't stand anywhere near the start.
fn held_by(open: &HashMap<[i32; 2], [bool; 4]>, clear: &HashMap<[i32; 2], i32>, wide: i32, n: i32) -> Option<HashSet<[i32; 2]>> {
    let fits = |c: &[i32; 2]| clear.get(c).is_none_or(|k| *k >= wide);
    // The start may be by a wall: the nearest cell it fits in.
    let start = walk(open, [0, 0], &|_| true, wide * 4).into_iter().filter(|c| fits(c)).min_by_key(|c| (c[0] * c[0] + c[1] * c[1], *c))?;
    let core = walk(open, start, &fits, i32::MAX);
    if core.iter().any(|c| c[0].abs() >= n || c[1].abs() >= n) {
        return None;
    }
    let mut all: HashSet<[i32; 2]> = core.clone();
    let mut edge = core;
    for _ in 0..wide {
        let mut more = HashSet::new();
        for c in &edge {
            for dx in -1..=1 {
                for dy in -1..=1 {
                    let to = [c[0] + dx, c[1] + dy];
                    if open.contains_key(&to) && all.insert(to) {
                        more.insert(to);
                    }
                }
            }
        }
        edge = more;
    }
    // Corners a square body can't reach into: whatever is shut in between the region and the walls.
    Some(all)
}

fn walk(open: &HashMap<[i32; 2], [bool; 4]>, from: [i32; 2], may: &dyn Fn(&[i32; 2]) -> bool, most: i32) -> HashSet<[i32; 2]> {
    let mut seen = HashSet::new();
    let mut next = VecDeque::from([(from, 0)]);
    while let Some((c, k)) = next.pop_front() {
        if !may(&c) || k > most || !seen.insert(c) {
            continue;
        }
        let Some(ways) = open.get(&c) else { continue };
        for (w, _) in [[1, 0], [0, 1], [-1, 0], [0, -1]].iter().zip(ways).filter(|x| *x.1) {
            next.push_back(([c[0] + w[0], c[1] + w[1]], k + 1));
        }
    }
    seen
}

/// Where the fill goes on past the region: each stretch of its border that is open, with its middle and its width.
fn ways_out(open: &HashMap<[i32; 2], [bool; 4]>, region: &HashSet<[i32; 2]>, place: &dyn Fn([i32; 2]) -> Vec3, cell: f64) -> Vec<Leak> {
    let mut over: BTreeSet<([i32; 2], usize)> = BTreeSet::new();
    for c in region {
        for (k, w) in [[1, 0], [0, 1], [-1, 0], [0, -1]].iter().enumerate() {
            if open.get(c).is_some_and(|x| x[k]) && !region.contains(&[c[0] + w[0], c[1] + w[1]]) {
                over.insert((*c, k));
            }
        }
    }
    let mut out = vec![];
    while let Some(first) = over.pop_first() {
        let mut all = vec![first];
        let mut i = 0;
        while i < all.len() {
            let c = all[i].0;
            let near: Vec<_> = over.iter().filter(|x| (x.0[0] - c[0]).abs() <= 1 && (x.0[1] - c[1]).abs() <= 1).copied().collect();
            for x in near {
                over.remove(&x);
                all.push(x);
            }
            i += 1;
        }
        let pts: Vec<Vec3> = all.iter().map(|x| place(x.0)).collect();
        if let Some(b) = box_of(&pts) {
            out.push(Leak { at: middle_of(&b), width_ft: hypot2(b.max[0] - b.min[0], b.max[1] - b.min[1]) + cell });
        }
    }
    out
}

/// The region's outline on the walls themselves: its border is walked, each step's wall is asked for, and the corners are where one
/// wall's line meets the next one's. An opening is bridged by the walls on both sides of it.
fn walls_round(region: &HashSet<[i32; 2]>, place: &dyn Fn([i32; 2]) -> Vec3, cell: f64, hit: &dyn Fn(&Vec3, &Vec3) -> Option<(f64, Vec3)>, from: &Vec3) -> Result<Vec<Vec2>, SohError> {
    const WAYS: [[i32; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];
    // The border, counterclockwise: from the lowest cell's lower side on, the region always to the left.
    let Some(start) = region.iter().copied().min_by_key(|c| (c[1], c[0])) else { return refuse("there is no space round that place") };
    let (mut c, mut out) = (start, 3usize);
    let mut lines: Vec<(Vec2, Vec2)> = vec![];
    for _ in 0..region.len() * 4 + 4 {
        let (a, w) = (place(c), WAYS[out]);
        let b = [a[0] + f64::from(w[0]) * cell * 1.5, a[1] + f64::from(w[1]) * cell * 1.5, a[2]];
        if let Some((t, n)) = hit(&a, &b) {
            let l = hypot2(n[0], n[1]);
            if l > 0.1 * crate::vec3::length(&n) {
                let (n, p) = ([n[0] / l, n[1] / l], [a[0] + (b[0] - a[0]) * t - from[0], a[1] + (b[1] - a[1]) * t - from[1]]);
                let s = if n[0] * f64::from(w[0]) + n[1] * f64::from(w[1]) < 0.0 { -1.0 } else { 1.0 };
                let line = ([n[0] * s, n[1] * s], p);
                let same = |x: &(Vec2, Vec2)| x.0[0] * line.0[0] + x.0[1] * line.0[1] > 0.9999 && ((x.1[0] - p[0]) * line.0[0] + (x.1[1] - p[1]) * line.0[1]).abs() < 0.01;
                if !lines.last().is_some_and(same) {
                    lines.push(line);
                }
            }
        }
        // The next side of the border: round an outer corner, along, or into an inner one.
        let along = WAYS[(out + 1) % 4];
        let ahead = [c[0] + along[0], c[1] + along[1]];
        let beyond = [ahead[0] + w[0], ahead[1] + w[1]];
        if !region.contains(&ahead) {
            out = (out + 1) % 4;
        } else if region.contains(&beyond) {
            c = beyond;
            out = (out + 3) % 4;
        } else {
            c = ahead;
        }
        if c == start && out == 3 {
            break;
        }
    }
    while lines.len() > 1 && lines.first().zip(lines.last()).is_some_and(|(a, b)| a.0[0] * b.0[0] + a.0[1] * b.0[1] > 0.9999 && ((a.1[0] - b.1[0]) * a.0[0] + (a.1[1] - b.1[1]) * a.0[1]).abs() < 0.01) {
        lines.pop();
    }
    let k = lines.len();
    let mut l: Vec<Vec2> = vec![];
    for i in 0..k {
        let ((n, p), (m, q)) = (lines[i], lines[(i + 1) % k]);
        let det = n[0] * m[1] - n[1] * m[0];
        if det.abs() > 0.02 {
            let (e, f) = (n[0] * p[0] + n[1] * p[1], m[0] * q[0] + m[1] * q[1]);
            l.push([(e * m[1] - f * n[1]) / det, (n[0] * f - m[0] * e) / det]);
        } else {
            // Two walls side by side, one set back: a step between them.
            l.extend([p, q]);
        }
    }
    l.dedup_by(|a, b| hypot2(a[0] - b[0], a[1] - b[1]) < 0.005);
    if l.len() < 3 || area_twice(&l).abs() < 1.0 || !inner_point(&l).iter().all(|x| x.is_finite()) {
        return refuse("the walls round that place make no outline; draw the room instead");
    }
    if area_twice(&l) < 0.0 {
        l.reverse();
    }
    Ok(l)
}

// ------------------------------------------------------------------ the rest

/// What a lost companion took with it, in words. Empty when it wasn't lost: the ship has its record of rooms, or no rooms at all. A ship made
/// elsewhere never had one, which can't be told from the file: the caller asks only where one was expected. Drafts for the owner's text pass.
pub fn not_recovered(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<String>, SohError> {
    if c.rooms.as_ref().is_some_and(|e| !e.rooms.is_empty()) || found_rooms(d, c).is_empty() {
        return Ok(vec![]);
    }
    let all = [
        "the notes and pictures on rooms",
        "which rooms are hallways, so none stretches until it is marked again",
        "the outlines and curves rooms were drawn with: they are read from their walkable spaces",
        "which hidden parts Drydock keeps up to date: all of them count as yours",
        "edges left open on purpose, and which seats and screens are attached to what",
        "marked entrances that weren't built",
    ];
    Ok(all.map(str::to_owned).to_vec())
}

/// The room a caller means where one that isn't kept track of will do: its walked parts.
pub fn walked_parts(d: &Arc<Design>, c: &Arc<Companion>, room: &RoomRef) -> Result<Vec<PartId>, SohError> {
    let id = match room {
        RoomRef::Key(k) => match found_part(k) {
            Some(id) => id,
            None => return Ok(walked_now(d, &*recorded(c, k)?)),
        },
        RoomRef::Part(id) => *id,
    };
    if let Ok(k) = room_key(c, &RoomRef::Part(id)) {
        return Ok(walked_now(d, &*recorded(c, &k)?));
    }
    let Some(p) = d.parts.held(id) else { return refuse(format!("there is no part {id} in this design")) };
    let g = group_text(p);
    let all = found_rooms(d, c);
    let of = all.iter().find(|f| f.parts.contains(&id)).or_else(|| all.iter().find(|f| !f.look_only && !g.is_empty() && f.parts.iter().any(|x| d.parts.held(*x).is_some_and(|q| group_text(q) == g))));
    match of {
        Some(f) if !f.look_only => Ok(f.parts.clone()),
        Some(f) => refuse(format!("nobody can walk in {}: it has no walkable space", f.name)),
        None => refuse(format!("part {id} is in no room. Add it to one, or keep track of it as a room of its own")),
    }
}

fn recorded(c: &Companion, k: &Text) -> Result<Arc<RoomRecord>, SohError> {
    let r = c.rooms.as_ref().and_then(|e| e.rooms.get(k).cloned());
    r.ok_or_else(|| SohError::new(format!("there is no room {k} in this ship. Nothing was changed.")))
}
