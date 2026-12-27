// SPDX-License-Identifier: MIT
//! Lifts as links: a car, its walked space, and at each stop a door and its doorway. For players unless the user lets
//! crew ride: then each stop also has a path tied to its door's Open state that ends in the car's middle, which is all the game
//! looks for (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:13615-13665). The part is build/lifts.rs's.

use super::extent::refuse;
use super::given::{Outline, RoomRef};
use super::keep::{made_of, LinkMade, StopMade};
use super::leaf::{held_at, make_leaf, LeafSpec};
use super::links::{change_made, check_outline, end_on, parts_from, remake_with_rooms, up_at, walked_parts};
use super::openings::{cut_sheet, facets, middle2, size_of, upright, wall_under, Opening, ROUND_OPENING_FT};
use super::passage::{passage, place_of, walked_reach, Beyond, Passage, PassageSpec, Place, HATCH};
use crate::build::path_frames::col;
use super::shape::{pieces_of, straight_outline, walked_shells, ShellOptions, LEAST_SET_IN_FT};
use super::surfaces::{grid_of, in_look, piece_surfaces, Grid};
use super::work::Work;
use crate::build::clearances::clearances_ft::{SWITCH_HEIGHT_FT, VOID_CEILING_INSET_FT};
use crate::build::door_builder::MakeDoorOptions;
use crate::build::fresh_look::{all_plain, laid_flat, Up, TILE_FT};
use crate::build::lifts::{add_lift, LiftSpec, LiftStopPlace, LiftStopSpec, MAX_LIFT_STOPS};
use crate::build::room_owned::WantedPart;
use crate::build::shapes::reverse_facing;
use crate::checks::diagnostics_door_motion::door_play_sizes;
use crate::companion::room_look::{look_in, RoomLook};
use crate::companion::rooms::{link_frame, with_new_link};
use crate::companion::{Companion, Corner, DoorMotion, Edge, LinkEnd, OwnedJob, Piece, RoomLink, RoomLinkKind, RoomSurfaces, Text};
use crate::format::build::box_faces;
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, LIFT};
use crate::format::parts::{PartBody, PartId, StateMesh};
use crate::format::units::FEET_PER_METER;
use crate::js::jsstr::cmp_utf16;
use crate::mesh::Mesh;
use crate::model::change::ChangeEvent;
use crate::model::commands::set_part_settings;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_point, identity, invert_affine, multiply, Mat4};
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::{decode_lift, encode_lift, LiftBody, LiftStop, DOOR_LIFT};
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{dot, Vec3};
use std::sync::Arc;

/// A car's inside when none is asked for: 2 m by 2 m, 3 m high.
pub const CAR_FT: Vec3 = [2.0 * FEET_PER_METER, 2.0 * FEET_PER_METER, 3.0 * FEET_PER_METER];

/// How far the crew's path end in the car stays from every doorway.
pub const CLEAR_OF_DOORWAY_FT: f64 = 1.0;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("addLiftLink", |a, _| Ok(Arc::new(AddLiftLink { spec: a.typed(0, "addLiftLink: spec")? })));
    makers.own("setLiftLink", |a, _| Ok(Arc::new(SetLiftLink { link: a.typed(0, "setLiftLink: link")?, patch: a.typed(1, "setLiftLink: patch")? })));
}

bag! {
    /// A stop: a room and the car's floor middle there, in the ship, +z up in the car and +x out of its door. Any way round.
    pub struct StopSpec {
        needs { room: RoomRef = "room", at: Mat4 = "at" }
        may {
            /// Left out: its room's name, with a number for a second stop there. Such a name follows the room's.
            name: Text = "name",
            /// The door's outline.
            outline: Outline = "outline",
        }
    }
}

bag! {
    /// A piece of a room's floor that is the car, so that it rises with everything on it.
    pub struct FloorCar {
        needs { room: RoomRef = "room", piece: Text = "piece" }
    }
}

bag! {
    /// At most 31 stops (build/lifts.rs MAX_LIFT_STOPS): the file can't hold more, so more are refused.
    pub struct LiftLinkSpec {
        needs { stops: Vec<StopSpec> = "stops" }
        may {
            /// The car's inside, [width, depth, height]. Left out with `car`.
            size: Vec3 = "size",
            car: FloorCar = "car",
            crew: bool = "crew",
            name: Text = "name",
        }
    }
}

bag! {
    #[derive(Default)]
    pub struct LiftLinkPatch {
        may { stops: Vec<StopSpec> = "stops", size: Vec3 = "size", crew: bool = "crew" }
    }
}

#[derive(Clone)]
pub struct AddLiftLink {
    pub spec: LiftLinkSpec,
}

#[derive(Clone)]
pub struct SetLiftLink {
    pub link: Text,
    pub patch: LiftLinkPatch,
}

/// The game takes crew into a car by a path tied to the stop's door that ends in the car (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:13600-13654). Drydock lays it through the doorway, and a floor that rises has none.
const NO_CREW: &str = "crew can't ride a floor that rises, since it has no doorway for them to come in by. Add a lift with a car of its own for them";

// ------------------------------------------------------------------ the car

/// The outside of a car's door, seen from the stop: the car's front wall, +z out into the room and +y up. In the stop's frame.
pub(super) fn door_plane(made: &LinkMade) -> Mat4 {
    let depth = made.size.unwrap_or(CAR_FT)[1];
    [0.0, 0.0, 1.0, depth / 2.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]
}

/// The pieces of a room's floor that are lift cars, which its own walked space and floor leave out: a car carries its own.
pub fn car_pieces(c: &Companion, room: &Text) -> Vec<Text> {
    let links = c.rooms.iter().flat_map(|e| e.links.values()).filter(|l| l.kind == RoomLinkKind::Lift && l.gap.is_none());
    links.filter_map(|l| made_of(l).car).filter(|(r, _)| r == room).map(|(_, p)| p).collect()
}

/// The room's piece that is the car.
fn car_piece(w: &Work, made: &LinkMade) -> Result<Option<Piece>, SohError> {
    let Some((room, piece)) = &made.car else { return Ok(None) };
    let r = w.room(room)?;
    match pieces_of(&r.seen).iter().find(|p| p.id == *piece) {
        Some(p) => Ok(Some(p.clone())),
        None => refuse(format!("{} has no piece {piece} to be the car", r.name)),
    }
}

/// The car and its walked space in the stops' own frame, the floor's middle at its origin. Its texture has tiles of the usual size, a floor that
/// rises those of its room; it is plain when the room of the first stop is.
fn car_of(w: &Work, l: &RoomLink, made: &LinkMade) -> Result<(Arc<Mesh>, Arc<Mesh>), SohError> {
    if let Some(p) = car_piece(w, made)? {
        // As it lies at the first stop in its own room.
        let at = l.ends.iter().find_map(|x| if let LinkEnd::Room { room, at, .. } = x { made.car.as_ref().is_some_and(|c| c.0 == *room).then_some(*at) } else { None });
        let to_car = invert_affine(&at.unwrap_or_else(identity))?;
        let floor = piece_surfaces(std::slice::from_ref(&p), &RoomSurfaces { floor: true, walls: false, ceiling: false })?;
        // On the walls' slot: on the floors' own, it would keep that one from being lent.
        let look = made.car.as_ref().map(|c| w.room(&c.0)).transpose()?.and_then(|r| look_in(&r.extra)).map(|l| RoomLook { floor: 0, ..l });
        let floor = look.map_or(floor.clone(), |l| in_look(&floor, &l)).faces;
        let shells = walked_shells(std::slice::from_ref(&p), &ShellOptions { set_in_ft: Some(0.0), ..ShellOptions::default() })?.shells;
        let Some(shell) = shells.first() else { return refuse("the piece that is the car has no space over it") };
        return Ok((transform_faces(&floor, &to_car)?, transform_faces(&shell.faces, &to_car)?));
    }
    let [wide, deep, high] = made.size.unwrap_or(CAR_FT);
    let mut car = reverse_facing(&box_faces(&[-deep / 2.0, -wide / 2.0, 0.0], &[deep / 2.0, wide / 2.0, high]));
    let plane = door_plane(made);
    let mut cut: Vec<&Vec<Corner>> = vec![];
    for s in made.stops.iter().filter(|s| !s.outline.is_empty()) {
        if cut.contains(&&s.outline) {
            continue;
        }
        cut.push(&s.outline);
        let outline = Opening { at: plane, outline: s.outline.clone() }.straight();
        let front: Vec<_> = facets(&car, &invert_affine(&plane)?, &outline, &[-0.01, 0.01]).into_iter().filter(|f| f.up < 0.0).collect();
        if let Some(c) = cut_sheet(&car, &plane, &outline, &front)? {
            car = c.faces;
        }
    }
    // Set in from three walls, and up to the fourth, where the doorway begins.
    let inset = LEAST_SET_IN_FT.min(wide / 4.0).min(deep / 4.0);
    let void = box_faces(&[-deep / 2.0 + inset, -wide / 2.0 + inset, 0.0], &[deep / 2.0, wide / 2.0 - inset, high - VOID_CEILING_INSET_FT]);
    car = laid_flat(&car, Up::Z, TILE_FT);
    let first = l.ends.first().and_then(|x| if let LinkEnd::Room { room, .. } = x { w.rooms().rooms.get(room).cloned() } else { None });
    if first.is_some_and(|r| look_in(&r.extra).is_some_and(|l| l.plain)) {
        car = all_plain(&car);
    }
    Ok((car, void))
}

/// Where each stop is in the ship; None for one whose room is gone.
fn stop_places(w: &Work, l: &RoomLink) -> Vec<Option<Mat4>> {
    let e = w.rooms();
    let one = |x: &LinkEnd| match x {
        LinkEnd::Outside { at } => Some(*at),
        LinkEnd::Room { room, at, .. } => e.rooms.get(room).map(|r| multiply(&r.frame, at)),
    };
    l.ends.iter().map(one).collect()
}

fn column_major(m: &Mat4) -> [f64; 16] {
    std::array::from_fn(|i| m[(i % 4) * 4 + i / 4])
}

// ------------------------------------------------------------------ names

/// Names for stops, each in a room, typed or not. A name some other lift's stop or door has gets a number.
fn names_for(w: &Work, link: Option<&Text>, stops: &[(Text, Option<Text>)]) -> Result<Vec<Text>, SohError> {
    let mine = link.map(|k| w.link(k)).transpose()?;
    let own: Vec<PartId> = mine.iter().flat_map(|l| l.part.into_iter().chain(made_of(l).held.iter().map(|h| h.part)).collect::<Vec<_>>()).collect();
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    let mut taken: Vec<String> = vec![];
    for p in w.design().parts.iter().filter(|p| !own.contains(&p.id)) {
        if p.ty == LIFT {
            taken.extend(decode_lift(p)?.stops.iter().map(|s| String::from_utf16_lossy(&s.name)));
        } else if p.ty == DOOR {
            // The game takes the first door with the name, even one of another lift (OpenShoresMain@063e763
            // src/lib/data/designs/auscparts.cpp:13602-13615).
            if let Some(SettingValue::Text(t)) = setting_of(p, "door_stop") {
                taken.push(t.to_string());
            }
        }
    }
    taken.retain(|t| !t.is_empty());
    // Typed names first: those the user chose keep theirs, and Drydock's give way.
    let mut out: Vec<Option<String>> = vec![None; stops.len()];
    let mut order: Vec<usize> = (0..stops.len()).collect();
    order.sort_by_key(|i| stops[*i].1.is_none());
    for i in order {
        let (room, typed) = &stops[i];
        let used = |n: &str| taken.iter().any(|t| same(t, n)) || out.iter().flatten().any(|t| same(t, n));
        let room_name = w.room(room).map_or_else(|_| room.to_string(), |r| r.name.to_string());
        let mut name = match typed {
            Some(t) => t.to_string().trim().to_owned(),
            None => room_name,
        };
        if name.is_empty() {
            name = "Stop".to_owned();
        }
        if used(&name) {
            let base = name.clone();
            // The least number that is free: a count of the lifts would give a stop another name as soon as there is one more.
            let mut n = 2;
            loop {
                name = if taken.iter().any(|t| same(t, &base)) { format!("{base} Lift {n}") } else { format!("{base} {n}") };
                if !used(&name) {
                    break;
                }
                n += 1;
            }
        }
        out[i] = Some(name);
    }
    Ok(out.into_iter().flatten().map(Text::from).collect())
}

/// A lift's stops by name, unique in the ship: a name another lift has gets a number.
pub fn stop_names(w: &Work, link: Option<&Text>, stops: &[StopSpec]) -> Result<Vec<Text>, SohError> {
    let of = stops.iter().map(|s| Ok((w.key(&s.room)?, s.name.clone()))).collect::<Result<Vec<_>, SohError>>()?;
    names_for(w, link, &of)
}

// ------------------------------------------------------------------ the stops' doors

/// A stop's door as an opening of the room it is in: its place, what is on its two sides, and where the room's wall is.
struct StopDoor {
    place: Place,
    sides: [Beyond; 2],
    walls: [f64; 2],
    group: String,
    attr: Option<Vec<u8>>,
    grid: Option<Grid>,
}

fn stop_door(w: &Work, l: &RoomLink, made: &LinkMade, i: usize) -> Result<Option<StopDoor>, SohError> {
    let (Some(LinkEnd::Room { room, .. }), Some(s), Some(Some(at))) = (l.ends.get(i), made.stops.get(i), stop_places(w, l).get(i).copied()) else { return Ok(None) };
    if s.outline.is_empty() {
        return Ok(None);
    }
    let r = w.room(room)?;
    let d = w.design();
    let o = Opening { at: multiply(&at, &door_plane(made)), outline: s.outline.clone() };
    let here = o.moved(&invert_affine(&r.frame)?);
    let wall = wall_under(w, &r, &here)?.ok();
    let far = wall.as_ref().map_or(0.0, |x| x.rim.iter().map(|p| p[2]).sum::<f64>() / x.rim.len() as f64);
    Ok(Some(StopDoor {
        place: Place { reach: [walked_reach(w, &r)?; 2], ..place_of(&o, &col(&at, 2))? },
        sides: [Beyond::Walked(walked_parts(d, &r)), Beyond::Car(col(&at, 3))],
        walls: [0.0, far.max(0.0)],
        group: super::links::group_of_room(d, &r),
        grid: if r.surfaces.walls && wall.as_ref().is_some_and(|x| x.key.is_some()) { grid_of(&r)? } else { None },
        attr: wall.filter(|_| r.surfaces.walls).map(|x| x.attr),
    }))
}

/// Makes the doors of stops that have none, named after them. A stop of a floor that rises gets a small call panel instead: the game
/// wants a door by each stop's name, and calls the lift at its switches.
fn make_doors(w: &mut Work, key: &Text, again: &[Text]) -> Result<(), SohError> {
    let l = w.link(key)?;
    let made = made_of(&l);
    let places = stop_places(w, &l);
    for (i, s) in made.stops.iter().enumerate() {
        let old = made.held.iter().find(|h| h.stop.as_ref() == Some(&s.id));
        if old.is_some() && !again.contains(&s.id) {
            continue;
        }
        let Some(Some(at)) = places.get(i).copied() else { continue };
        let stop = Some(s.name.to_string());
        let id = if let Some(j) = stop_door(w, &l, &made, i)? {
            let floor = Some(dot(&crate::vec3::sub(&col(&at, 3), &col(&j.place.frame, 3)), &col(&j.place.frame, 1)));
            let opts = MakeDoorOptions::default();
            let spec = LeafSpec { place: &j.place, walls: j.walls, at_far: false, floor, voids: [vec![], vec![]], opts: &opts, hull: false, access: DOOR_LIFT, stop, bits: 0, group: j.group, attr: j.attr, grid: j.grid };
            make_leaf(w, old.map(|h| h.part), &spec)?
        } else {
            let place = panel_place(w, &l, &made, &at, i)?;
            let opts = MakeDoorOptions { motion: Some(Ok(DoorMotion::Slide { direction: Edge::Top, distance_ft: 0.05 })), ..MakeDoorOptions::default() };
            let group = match l.ends.get(i) {
                Some(LinkEnd::Room { room, .. }) => super::links::group_of_room(w.design(), &*w.room(room)?),
                _ => String::new(),
            };
            let spec = LeafSpec { place: &place, walls: [0.0, 0.0], at_far: false, floor: None, voids: [vec![], vec![]], opts: &opts, hull: false, access: DOOR_LIFT, stop, bits: 0, group, attr: None, grid: None };
            make_leaf(w, old.map(|h| h.part), &spec)?
        };
        let held = held_at(w, id, &at, Some(s.id.clone()), true);
        change_made(w, key, |m| {
            m.held.retain(|h| h.stop.as_ref() != Some(&s.id));
            m.held.extend(held);
        })?;
    }
    Ok(())
}

/// A call panel's place: at hand height by the edge of the floor that rises, facing over it.
fn panel_place(w: &Work, l: &RoomLink, made: &LinkMade, at: &Mat4, i: usize) -> Result<Place, SohError> {
    const HALF: [f64; 2] = [0.2, 0.3];
    let mut far = 3.0;
    if let (Some(p), Some(LinkEnd::Room { at: here, .. })) = (car_piece(w, made)?, l.ends.get(i)) {
        // From the car's middle along its +x to the edge of the piece.
        let line = straight_outline(&p.outline, ROUND_OPENING_FT).0;
        let (o, x) = (col(here, 3), col(here, 0));
        let mut best = f64::INFINITY;
        for k in 0..line.len() {
            let (a, b) = (line[k], line[(k + 1) % line.len()]);
            let e = [b[0] - a[0], b[1] - a[1]];
            let det = x[1] * e[0] - x[0] * e[1];
            if det.abs() < 1e-9 {
                continue;
            }
            let q = [a[0] - o[0], a[1] - o[1]];
            let (t, u) = ((q[1] * e[0] - q[0] * e[1]) / det, (x[0] * q[1] - x[1] * q[0]) / det);
            if t > 0.0 && (0.0..=1.0).contains(&u) {
                best = best.min(t);
            }
        }
        if best.is_finite() {
            far = best;
        }
    }
    // +z back over the floor, +y up.
    let turn: Mat4 = [0.0, 0.0, -1.0, far - 0.4, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, SWITCH_HEIGHT_FT, 0.0, 0.0, 0.0, 1.0];
    let [x, y] = HALF;
    Ok(Place { frame: multiply(at, &turn), outline: vec![[-x, -y], [x, -y], [x, y], [-x, y]], level: false, open: false, out: None, reach: [0.0; 2] })
}

// ------------------------------------------------------------------ following

/// The doorways, switches' places and, with crew on, the tied paths of a lift. Each doorway stops at the car's wall.
pub fn wanted_of_lift(w: &Work, key: &Text) -> Result<Vec<WantedPart>, SohError> {
    Ok(stop_passages(w, key)?.into_iter().flat_map(|x| x.1.wanted).collect())
}

/// The way through each stop's door, and where that is in the ship.
fn stop_passages(w: &Work, key: &Text) -> Result<Vec<(Vec3, Passage)>, SohError> {
    let l = w.link(key)?;
    let made = made_of(&l);
    let Some(owner) = link_frame(&w.rooms(), &l) else { return Ok(vec![]) };
    let to_owner = invert_affine(&owner)?;
    let mut out = vec![];
    for (i, s) in made.stops.iter().enumerate() {
        let Some(j) = stop_door(w, &l, &made, i)? else { continue };
        let door = made.held.iter().find(|h| h.stop.as_ref() == Some(&s.id)).map(|h| h.part);
        let prefix = format!("{}.", s.id);
        let spec = PassageSpec { place: &j.place, sides: j.sides, door, prefix: &prefix, path: l.crew, path_into_ft: None, to_owner };
        let [x, y] = middle2(&j.place.outline);
        out.push((apply_point(&j.place.frame, &[x, y, 0.0]), passage(w.design(), &spec)?));
    }
    Ok(out)
}

/// Has a lift's car and stops follow its record: after its rooms moved, or one was renamed. With one stop left it is a gap.
pub fn follow_stops(w: &mut Work, link: &Text) -> Result<(), SohError> {
    let l = w.link(link)?;
    let made = made_of(&l);
    let Some(p) = l.part.and_then(|id| w.design().parts.held(id)).cloned() else { return Ok(()) };
    // Names Drydock gave go with their rooms'.
    let of: Vec<(Text, Option<Text>)> = l
        .ends
        .iter()
        .zip(&made.stops)
        .map(|(x, s)| (if let LinkEnd::Room { room, .. } = x { room.clone() } else { Text::from("") }, s.typed.then(|| s.name.clone())))
        .collect();
    let names = names_for(w, Some(link), &of)?;
    let stops: Vec<StopMade> = made.stops.iter().zip(&names).map(|(s, n)| StopMade { name: n.clone(), ..s.clone() }).collect();
    let places = stop_places(w, &l);
    let (LIFT, PartBody::State(body)) = (p.ty, &p.body) else { return Ok(()) };
    let b = decode_lift(&p)?;
    // How the car's faces lie against a stop's own frame: not at all, unless the whole ship was moved with them.
    let units = |n: &Text| n.to_units();
    let mut off: Option<Mat4> = None;
    for (s, at) in made.stops.iter().zip(&places) {
        let (Some(at), Some(was)) = (at, b.stops.iter().find(|x| x.name[..] == units(&s.name)[..])) else { continue };
        let m = multiply(&invert_affine(at)?, &column_major(&was.matrix));
        let near = |a: &Mat4, b: &Mat4| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
        if near(&m, &identity()) {
            off = None;
            break;
        }
        off = off.or(Some(m));
    }
    // One stop alone that differs has moved; all of them alike means the faces have.
    let alike = off.is_some_and(|m| {
        made.stops.iter().zip(&places).all(|(s, at)| {
            let (Some(at), Some(was)) = (at, b.stops.iter().find(|x| x.name[..] == units(&s.name)[..])) else { return true };
            let Ok(inv) = invert_affine(at) else { return false };
            multiply(&inv, &column_major(&was.matrix)).iter().zip(&m).all(|(x, y)| (x - y).abs() < 1e-6)
        })
    });
    let mut meshes: Vec<StateMesh> = body.meshes.to_vec();
    if let Some(m) = off.filter(|_| alike) {
        for x in &mut meshes {
            x.mesh = transform_faces(&x.mesh, &m)?;
        }
    }
    let mut next: Vec<LiftStop> = stops.iter().zip(&places).filter_map(|(s, at)| Some(LiftStop { name: units(&s.name).into(), matrix: column_major(&(*at)?) })).collect();
    next.sort_by(|a, b| cmp_utf16(&String::from_utf16_lossy(&a.name), &String::from_utf16_lossy(&b.name)));
    // The stop it stands at, by the name that has now.
    let current = made.stops.iter().position(|s| units(&s.name)[..] == b.current_stop[..]).map(|i| units(&stops[i].name));
    let current = current.filter(|c| next.iter().any(|s| s.name[..] == c[..])).map_or_else(|| next.first().map_or_else(|| Arc::from([]), |s| s.name.clone()), Into::into);
    let same_stops = next.len() == b.stops.len() && next.iter().zip(&b.stops).all(|(x, y)| x.name == y.name && x.matrix.iter().zip(&y.matrix).all(|(a, b)| (a - b).abs() < 1e-12));
    if !same_stops || (off.is_some() && alike) || current != b.current_stop {
        let up = if alike && off.is_some() { [0.0, 0.0, 1.0] } else { b.up };
        let lift = encode_lift(&p, body.current, meshes.into(), &LiftBody { current_stop: current, stops: next, up, ..b.clone() })?;
        put_part(w, lift)?;
    }
    for (s, was) in stops.iter().zip(&made.stops).filter(|(s, was)| s.name != was.name) {
        if let Some(h) = made.held.iter().find(|h| h.stop.as_ref() == Some(&was.id)) {
            let set = crate::build::rooms::settings([("door_stop", SettingValue::Text(s.name.clone()))]);
            let (d, told) = set_part_settings(w.design(), h.part, &set)?;
            w.after(d, &told)?;
        }
    }
    change_made(w, link, |m| m.stops = stops)
}

/// Puts a part in the place of the one with its number.
pub(super) fn put_part(w: &mut Work, p: crate::format::parts::Part) -> Result<(), SohError> {
    let id = p.id;
    let d = w.design().clone();
    let Some(place) = d.parts.place_of(id) else { return Ok(()) };
    w.after(d.with_parts(d.parts.with_replaced(&[(place, Arc::new(p))])), &ChangeEvent::parts(vec![], vec![], vec![id]))
}

// ------------------------------------------------------------------ the edits

fn check_stops(stops: &[StopSpec], size: &Vec3) -> Result<(), SohError> {
    if stops.is_empty() {
        return refuse("a lift needs its stops: select a room and a place in it for each");
    }
    if stops.len() > MAX_LIFT_STOPS {
        return refuse(format!("{} stops, and a lift can store at most {MAX_LIFT_STOPS}: the file has no room to count more. Make two lifts", stops.len()));
    }
    if !size.iter().all(|x| x.is_finite() && *x >= 1.0) {
        return refuse("a lift car is at least 1 ft (0.3 m) wide, deep and high inside");
    }
    for (i, s) in stops.iter().enumerate() {
        if let Some(o) = &s.outline {
            check_outline(o)?;
        }
        let name = |s: &StopSpec| s.name.as_ref().map(|n| n.to_string().trim().to_lowercase()).filter(|n| !n.is_empty());
        if name(s).is_some_and(|n| stops[..i].iter().any(|t| name(t).as_ref() == Some(&n))) {
            return refuse(format!("the stop name {} is given twice; each stop needs a name of its own", s.name.as_ref().map(ToString::to_string).unwrap_or_default()));
        }
    }
    Ok(())
}

/// A stop's door outline: the one asked for, else the play-tested door's, no bigger than the car's front.
fn door_outline(s: &StopSpec, size: &Vec3) -> Vec<Corner> {
    let door = &door_play_sizes().interior;
    let own = || upright(door.width_ft.min(size[0] - 0.2), door.height_ft.min(size[2] - 0.2));
    s.outline.as_ref().map_or_else(own, |o| o.0.clone())
}

/// What the answer says of a lift.
fn lift_notes(w: &mut Work, key: &Text, given: &[Option<Text>]) -> Result<(), SohError> {
    let l = w.link(key)?;
    let made = made_of(&l);
    if l.gap.is_some() {
        w.note("A lift needs two stops or more to go anywhere. It is kept as a gap until it has them.");
        return Ok(());
    }
    if l.crew {
        let without: Vec<String> = made.stops.iter().filter(|s| !l.parts.iter().any(|p| p.job == OwnedJob::Path && p.part.is_some() && p.key == *format!("{}.path", s.id).as_str())).map(|s| format!("\"{}\"", s.name)).collect();
        if without.is_empty() {
            w.note("Crew ride this lift: each stop has a path into the car.");
        } else {
            w.note(format!("Crew can't board this lift at {}: no path from the room there reaches the car.", without.join(", ")));
        }
        if w.rooms().links.iter().any(|(k, x)| k != key && x.kind == RoomLinkKind::Lift && x.crew) {
            // OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:14427-14433
            w.note("All lifts of a ship share one wait of 10 seconds between moves, so a second lift for crew moves them no faster.");
        }
    } else {
        w.note("This lift is for players. Crew walk where they can; have crew ride it only where they can't.");
    }
    let lines: Vec<String> = made.stops.iter().map(|s| format!("\"{}\"", s.name)).collect();
    w.note(format!("Its stops: {}.", lines.join(", ")));
    for (g, s) in given.iter().zip(&made.stops) {
        if let Some(g) = g.as_ref().filter(|g| s.name != *g.to_string().trim()) {
            w.note(format!("Another lift has a stop named \"{g}\", so this one is \"{}\": the game takes the first door with a stop's name, whichever lift it is at.", s.name));
        }
    }
    let places: Vec<Mat4> = stop_places(w, &l).into_iter().flatten().collect();
    if let Some(first) = places.first() {
        if places.iter().any(|p| dot(&col(p, 2), &col(first, 2)) < 0.0) {
            w.note("Its stops stand on floors with opposite downs. The car turns with each stop, and so do the people in it.");
        }
    }
    let size = made.size.unwrap_or(CAR_FT);
    if made.car.is_some() {
        w.note("The floor moves in one step with everyone and everything standing on it; no travel is drawn. A parked vehicle's spot doesn't move with it, so a vehicle carried off its spot is no longer parked there. This is from reading the game, not yet tried.");
        return Ok(());
    }
    if l.crew && size[1] / 2.0 < CLEAR_OF_DOORWAY_FT {
        w.note("The car is so shallow that crew stand in its doorway, which holds the lift. Make it at least 2 ft (0.61 m) deep.");
    }
    if made.stops.iter().any(|s| { let o = size_of(&s.outline); o[0] > size[0] || o[1] > size[2] }) {
        w.note("A stop's door is larger than the front of the car, so its edges show past it.");
    }
    for i in 0..made.stops.len() {
        let Some(LinkEnd::Room { room, .. }) = l.ends.get(i) else { continue };
        let Some(at) = places.get(i) else { continue };
        let r = w.room(room)?;
        let o = Opening { at: multiply(at, &door_plane(&made)), outline: made.stops[i].outline.clone() };
        if wall_under(&w, &r, &o.moved(&invert_affine(&r.frame)?))?.is_err() {
            w.note(format!("The door at \"{}\" has no wall of {} before it: the car's front should stand at the wall, its +x into the room.", made.stops[i].name, r.name));
        }
        let up = up_at(w.design(), &r, &col(at, 3))?;
        if dot(&up, &col(at, 2)) < HATCH {
            w.note(format!("The car at \"{}\" doesn't stand upright in {}: people coming out of it fall to that room's floor.", made.stops[i].name, r.name));
        }
    }
    for (at, p) in stop_passages(w, key)? {
        w.notes(p.amiss.iter().map(|x| x.words(&at)));
    }
    Ok(())
}

impl Op for AddLiftLink {
    fn label(&self) -> String {
        "Add lift".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let s = &self.spec;
        let size = s.size.unwrap_or(CAR_FT);
        check_stops(&s.stops, &size)?;
        if s.car.is_some() && s.crew == Some(true) {
            return refuse(NO_CREW);
        }
        let mut w = Work::begin(before)?;
        let car = s.car.as_ref().map(|c| Ok::<_, SohError>((w.key(&c.room)?, c.piece.clone()))).transpose()?;
        let mut ends = vec![];
        for x in &s.stops {
            ends.push(end_on(&w.rooms(), &w.key(&x.room)?, &x.at)?);
        }
        let names = stop_names(&w, None, &s.stops)?;
        let made = LinkMade {
            stops: s.stops.iter().zip(&names).enumerate().map(|(i, (x, n))| StopMade { id: Text::from(format!("s{}", i + 1)), name: n.clone(), typed: x.name.is_some(), outline: if car.is_some() { vec![] } else { door_outline(x, &size) }, more: None }).collect(),
            size: car.is_none().then_some(size),
            car,
            ..LinkMade::default()
        };
        car_piece(&w, &made)?;
        let (e, key) = with_new_link(&w.rooms(), RoomLinkKind::Lift, ends, &mut |l| {
            l.crew = s.crew.unwrap_or(false);
            *l = super::keep::with_made(l.clone(), &made);
        });
        w.set_rooms(e);
        let gap = super::links::joint_gap(&w, &key)?;
        w.set_link(&key, RoomLink { gap, ..(*w.link(&key)?).clone() });
        let l = w.link(&key)?;
        let (car, room_void) = car_of(&w, &l, &made)?;
        let stops = names.iter().zip(stop_places(&w, &l)).filter_map(|(n, at)| Some(LiftStopSpec { name: n.to_string(), place: LiftStopPlace::Matrix(column_major(&at?)) })).collect();
        let group = super::make::free_group(&w, &s.name.clone().unwrap_or_else(|| Text::from("Lift")));
        let was: Vec<PartId> = w.design().parts.iter().map(|p| p.id).collect();
        let (d, told) = add_lift(w.design(), &LiftSpec { car, room_void, stops }, Some(&group))?;
        let id = told.ids.as_ref().and_then(|i| i.added.first().copied()).or_else(|| d.parts.iter().map(|p| p.id).find(|x| !was.contains(x)));
        w.after(d, &told)?;
        w.set_link(&key, RoomLink { part: id, ..(*w.link(&key)?).clone() });
        // The rooms' walls open first, then the doors stand in them, then what is tied to the doors.
        remake_with_rooms(&mut w, &key)?;
        make_doors(&mut w, &key, &[])?;
        remake_with_rooms(&mut w, &key)?;
        lift_notes(&mut w, &key, &s.stops.iter().map(|x| x.name.clone()).collect::<Vec<_>>())?;
        Ok(w.finish(before))
    }
}

impl Op for SetLiftLink {
    fn label(&self) -> String {
        "Change lift".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (key, p) = (&self.link, &self.patch);
        let mut w = Work::begin(before)?;
        let l = w.link(key)?;
        if l.kind != RoomLinkKind::Lift {
            return refuse(format!("{key} is not a lift"));
        }
        let made = made_of(&l);
        if !made.stops_known() {
            return refuse(format!("{key} has a stop this Drydock can't read; it may be from a newer one"));
        }
        if made.car.is_some() && p.crew == Some(true) {
            return refuse(NO_CREW);
        }
        let size = p.size.or(made.size).unwrap_or(CAR_FT);
        let mut again: Vec<Text> = vec![];
        let mut given = vec![None; made.stops.len()];
        if let Some(stops) = &p.stops {
            check_stops(stops, &size)?;
            // A stop is the old one of its name, else the old one in its room.
            let keys = stops.iter().map(|s| w.key(&s.room)).collect::<Result<Vec<_>, _>>()?;
            let room_of = |i: usize| if let LinkEnd::Room { room, .. } = &l.ends[i] { Some(room.clone()) } else { None };
            let mut from: Vec<Option<usize>> = stops.iter().map(|s| made.stops.iter().position(|m| s.name.as_ref() == Some(&m.name))).collect();
            for (i, k) in keys.iter().enumerate().filter(|(i, _)| from[*i].is_none()).map(|(i, k)| (i, k.clone())).collect::<Vec<_>>() {
                from[i] = (0..made.stops.len()).find(|j| !from.contains(&Some(*j)) && room_of(*j).as_ref() == Some(&k));
            }
            let number = |t: &Text| t.to_string().trim_start_matches('s').parse::<u32>().unwrap_or(0);
            let mut next_id = made.stops.iter().map(|s| number(&s.id)).max().unwrap_or(0);
            let mut ends = vec![];
            for (x, k) in stops.iter().zip(&keys) {
                ends.push(end_on(&w.rooms(), k, &x.at)?);
            }
            let names = stop_names(&w, Some(key), stops)?;
            let mut next = vec![];
            for ((s, n), old) in stops.iter().zip(&names).zip(&from) {
                let old = old.map(|j| &made.stops[j]);
                let id = old.map_or_else(
                    || {
                        next_id += 1;
                        Text::from(format!("s{next_id}"))
                    },
                    |o| o.id.clone(),
                );
                let outline = match (&s.outline, old) {
                    _ if made.car.is_some() => vec![],
                    (None, Some(o)) => o.outline.clone(),
                    _ => door_outline(s, &size),
                };
                if old.is_some_and(|o| o.outline != outline) {
                    again.push(id.clone());
                }
                // A name given that is the old one of Drydock's own stays Drydock's.
                let typed = s.name.is_some() && old.is_none_or(|o| o.typed || s.name.as_ref() != Some(&o.name));
                next.push(StopMade { id, name: n.clone(), typed, outline, more: old.and_then(|o| o.more.clone()) });
            }
            given = stops.iter().map(|s| s.name.clone()).collect();
            let gone: Vec<PartId> = made.held.iter().filter(|h| h.stop.as_ref().is_some_and(|s| !next.iter().any(|n| n.id == *s))).map(|h| h.part).collect();
            // The doors go to the new names here; follow_stops compares with the names the part has.
            for (s, old) in next.iter().zip(&from) {
                let Some(o) = old.map(|j| &made.stops[j]).filter(|o| o.name != s.name) else { continue };
                if let Some(h) = made.held.iter().find(|h| h.stop.as_ref() == Some(&o.id)) {
                    let (d, told) = set_part_settings(w.design(), h.part, &crate::build::rooms::settings([("door_stop", SettingValue::Text(s.name.clone()))]))?;
                    w.after(d, &told)?;
                }
            }
            let was = w.link(key)?;
            let mut now = RoomLink { ends, ..(*was).clone() };
            now.parts = parts_from(&w.rooms(), &was, &now)?;
            w.set_link(key, now);
            change_made(&mut w, key, |m| {
                m.stops = next;
                m.held.retain(|h| !gone.contains(&h.part));
            })?;
            for id in gone.into_iter().filter(|id| before.design().parts.held(*id).is_some()) {
                w.delete(id)?;
            }
        }
        if p.size.is_some() && made.car.is_some() {
            return refuse("this lift's car is a piece of a room's floor; reshape that piece to change its size");
        }
        if p.size.is_some_and(|s| Some(s) != made.size) {
            check_stops(&[], &size).or_else(|e| if size.iter().all(|x| x.is_finite() && *x >= 1.0) { Ok(()) } else { Err(e) })?;
            change_made(&mut w, key, |m| m.size = Some(size))?;
            // The car's front moves, so every door is made again where it is now.
            again = made_of(&*w.link(key)?).stops.iter().map(|s| s.id.clone()).collect();
        }
        if let Some(crew) = p.crew {
            w.set_link(key, RoomLink { crew, ..(*w.link(key)?).clone() });
        }
        if p.size.is_some() || p.stops.is_some() {
            new_car(&mut w, key)?;
        }
        remake_with_rooms(&mut w, key)?;
        make_doors(&mut w, key, &again)?;
        remake_with_rooms(&mut w, key)?;
        lift_notes(&mut w, key, &given)?;
        Ok(w.finish(before))
    }
}

/// The car's faces and stops made again from the record: another size, or doors of another shape.
fn new_car(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let l = w.link(key)?;
    let made = made_of(&l);
    let Some(p) = l.part.and_then(|id| w.design().parts.held(id)).cloned() else { return Ok(()) };
    let PartBody::State(body) = &p.body else { return Ok(()) };
    let (car, void) = car_of(w, &l, &made)?;
    let b = decode_lift(&p)?;
    let spec = LiftSpec { car, room_void: void, stops: vec![] };
    // The builder's own part, for faces stored as a lift's are.
    let (d, told) = add_lift(w.design(), &spec, None)?;
    let fresh = told.ids.as_ref().and_then(|i| i.added.first()).and_then(|id| d.parts.held(*id)).cloned();
    let Some(PartBody::State(new)) = fresh.as_ref().map(|p| &p.body) else { return Ok(()) };
    let mut stops: Vec<LiftStop> = made.stops.iter().zip(stop_places(w, &l)).filter_map(|(s, at)| Some(LiftStop { name: s.name.to_units().into(), matrix: column_major(&at?) })).collect();
    stops.sort_by(|a, b| cmp_utf16(&String::from_utf16_lossy(&a.name), &String::from_utf16_lossy(&b.name)));
    let current_stop = if stops.iter().any(|s| s.name == b.current_stop) { b.current_stop.clone() } else { stops.first().map_or_else(|| Arc::from([]), |s| s.name.clone()) };
    let lift = encode_lift(&p, body.current, new.meshes.clone(), &LiftBody { current_stop, stops, up: [0.0, 0.0, 1.0], ..b.clone() })?;
    put_part(w, lift)
}
