// SPDX-License-Identifier: MIT
//! The interior's questions (interior/) as the api answers them: plain data out, a design and a companion by handle or whole in.
//! packages/core-rs/src/api/interior.ts has the names, src/api/types/interior.ts the shapes: a field changed here is changed
//! there. The TypeScript core never had them, so no binding stands between (api/bind) and the harness sees none. What is asked
//! at every move of the pointer is in ops/interior.rs as well, in columns.

use super::bind::common::state_of;
use super::bind::u4c6;
use super::composed::explained;
use super::plain::{self, must_be};
use super::plain_companion::{companion, Js};
use super::plain_in::{at, design_of, field, mesh, Res};
use super::plain_out::{plain, plain_names, Plain};
use crate::build::firing_point;
use crate::checks::causes;
use crate::companion::{Companion, FitOptions, GearIs, Gap, Piece, RoomBox, RoomSurfaces, Run, Space, Text};
use crate::format::design::Design;
use crate::format::parts::PartId;
use crate::format::view::{num, object, or_null, text};
use crate::interior::{aboard, arrange, bays, checks, contents, corridors, dim_fixes, edges, entrances, extent, fit, floors, follow, load, make, openings, part_places, paths, place, platforms, read, room_cost, room_light, routes, save_room, saved_rooms, solids, surfaces, twins, uses, void_rules, work};
use crate::interior::given::{Outline, RoomRef};
use crate::js::json::Map;
use crate::model::args::{read_field, FromValue};
use crate::model::mat4::Mat4;
use crate::vec3::Vec3;
use crate::wire::{SohError, Value};
use std::sync::Arc;

// ------------------------------------------------------------------ in

fn two(a: &[Value]) -> Res<(Arc<Design>, Arc<Companion>)> {
    Ok((design_of(at(a, 0))?, companion(a, 1)?))
}
/// A room's key, from its key or one of its parts.
pub(super) fn room_of(c: &Companion, v: &Value, place: &str) -> Res<Text> {
    work::room_key(c, &RoomRef::from_value(v, place)?)
}
/// Design, companion and the key of the room that is argument 2 of `f`.
fn of_room(a: &[Value], f: &str) -> Res<(Arc<Design>, Arc<Companion>, Text)> {
    let (d, c) = two(a)?;
    let key = room_of(&c, at(a, 2), &format!("{f}: room"))?;
    Ok((d, c, key))
}
fn named_text(a: &[Value], i: usize, place: &str) -> Res<Text> {
    Text::from_value(at(a, i), place)
}
fn part_id(a: &[Value], i: usize, place: &str) -> Res<PartId> {
    PartId::from_value(at(a, i), place)
}
fn given(v: &Value) -> bool {
    !matches!(v, Value::Undef | Value::Null)
}
/// An object of these fields alone.
fn object_of<'a>(v: &'a Value, keys: &[&str], place: &str) -> Res<&'a Map> {
    let m = plain::object(v, place)?;
    match m.iter().find(|(k, _)| !keys.iter().any(|n| k == n)) {
        Some((k, _)) => Err(SohError::new(format!("{place} has no field '{k}'; it takes {}", keys.join(", ")))),
        None => Ok(m),
    }
}

pub(super) fn moves_of(c: &Companion, v: &Value) -> Res<Vec<(Text, Mat4)>> {
    let f = "planFollow: moves";
    let Value::List(l) = v else { return Err(must_be(f, "a list of { room, matrix }")) };
    l.iter()
        .enumerate()
        .map(|(i, v)| {
            let place = format!("{f}[{i}]");
            let m = object_of(v, &["room", "matrix"], &place)?;
            Ok((room_of(c, field(m, "room"), &format!("{place}.room"))?, Mat4::from_value(field(m, "matrix"), &format!("{place}.matrix"))?))
        })
        .collect()
}

/// `{ frame?, options? }` of a fit; the options left out are the defaults'.
fn fit_ask(v: &Value, f: &str) -> Res<(Mat4, FitOptions)> {
    let mut o = fit::FIT_DEFAULTS;
    if !given(v) {
        return Ok((crate::model::mat4::identity(), o));
    }
    let place = format!("{f}: opts");
    let m = object_of(v, &["frame", "options"], &place)?;
    let frame = read_field(m, "frame", &place)?.unwrap_or_else(crate::model::mat4::identity);
    if given(field(m, "options")) {
        let place = format!("{place}.options");
        let m = object_of(field(m, "options"), &["headroomFt", "maxSlopeDeg", "insetFt", "floorFt", "sideFt", "maxFaces"], &place)?;
        for (k, at) in [("headroomFt", &mut o.headroom_ft), ("maxSlopeDeg", &mut o.max_slope_deg), ("insetFt", &mut o.inset_ft), ("floorFt", &mut o.floor_ft), ("sideFt", &mut o.side_ft), ("maxFaces", &mut o.max_faces)] {
            if let Some(x) = read_field::<f64>(m, k, &place)? {
                // Nothing in from the walls is a choice; nothing of the others would never end.
                if x < 0.0 || (x == 0.0 && k != "insetFt" && k != "maxSlopeDeg") {
                    return Err(must_be(&format!("{place}.{k}"), "more than 0"));
                }
                *at = x;
            }
        }
        if o.max_slope_deg >= 90.0 {
            return Err(must_be(&format!("{place}.maxSlopeDeg"), "less than 90"));
        }
    }
    Ok((frame, o))
}
type FitOf = (Arc<Design>, Vec<PartId>, Mat4, FitOptions);
fn fit_args(a: &[Value], f: &str) -> Res<FitOf> {
    let parts = plain::ids(at(a, 1), &format!("{f}: parts"))?;
    if parts.is_empty() {
        return Err(must_be(&format!("{f}: parts"), "at least one part"));
    }
    let (frame, o) = fit_ask(at(a, 2), f)?;
    Ok((design_of(at(a, 0))?, parts, frame, o))
}

// ------------------------------------------------------------------ out

macro_rules! by_js {
    ($($t:ty),* $(,)?) => { $(impl Plain for $t {
        fn out(&self) -> Value { self.js() }
        fn read(v: &Value) -> Res<Self> { <$t as Js>::of(v) }
    })* };
}
by_js!(Run, Piece, RoomBox, Space);
plain_names!(
    read::RoomKind, edges::Holds, void_rules::VoidFault, contents::Why, place::SnapKind, follow::Offer, bays::GameWhy, fit::FitTrouble, uses::UseKind, dim_fixes::FixKind, solids::Solidity,
    routes::GameTakes, arrange::Base, saved_rooms::Own
);
plain! {
    read::RoomRow { key, parts, name, kind, floor_ft, maybe_corridor, platform, within }
    extent::FilledAs { way, farthest_ft }
    platforms::PlatformHeight { ft, shown }
    firing_point::FiringPoint { at, at_station, part, lost }
    read::Leak { at, width_ft }
    read::Proposal { pieces, walked, frame, leaks }
    edges::RoomEdge { key, holds, a, b, by }
    void_rules::VoidTrouble { kind, faces, text }
    contents::Belonging { part, why }
    floors::RoomFloor { z, rooms, names }
    place::SnapPoint { at, kind }
    place::RoomPlaced { outside_hull, lowest_ft, overlaps, edges }
    openings::WallAt { part, surface, can_cut, why_not }
    entrances::EntranceDrop { ground_ft, blocked }
    bays::GameRule { joins, rests, moors, why, pivot_ft }
    bays::WholeHullRule { clear, tightest_ft, at, hits, along_ft }
    load::GameLoad { walked_parts, walked_faces, path_segments, parts, bytes, parts_share, bytes_share }
    uses::RoomDoes { kind, parts, name, troubles }
    dim_fixes::FixCost { parts, faces, bytes }
    dim_fixes::DimFix { kind, key, parts, outline, cost, note, made }
    room_light::FacesOf { part, faces }
    aboard::Overboard { at, state }
    paths::PathScore { unreached, mean_joints, short_legs, right_angles, total_ft, stopped }
    arrange::Contact { matrix, up, base, gap_ft }
    routes::LiftDependents { lift, players, berths, stations, spots }
    room_cost::HiddenCost { parts, faces }
    room_cost::ImageCost { slot, bytes, shared_with }
    room_cost::RoomCost { room, triangles, bytes, share, parts, hidden, images, drawn_times }
    saved_rooms::CopiedRoom { from, room, name, own }
}

fn gap(link: &Text, g: &Gap, offers: &[follow::Offer]) -> Value {
    object([("link", link.out()), ("why", g.why.js()), ("at", g.at.out()), ("offers", Value::List(offers.iter().map(Plain::out).collect()))])
}
/// What a caller is told of a plan: the ends and parts it carries are how it is done, and show in the trial.
pub(super) fn plan(p: &follow::FollowPlan) -> Value {
    object([
        ("stretches", Value::List(p.stretches.iter().map(|s| object([("room", s.room.out()), ("run", s.run.js())])).collect())),
        ("gaps", Value::List(p.gaps.iter().map(|g| gap(&g.link, &g.gap, &g.offers)).collect())),
        ("closes", p.closes.out()),
        ("steps", p.steps.out()),
        ("lifts", p.lifts.out()),
    ])
}
fn fit_out(r: &fit::FitResult) -> Value {
    object([
        ("shells", Value::List(r.shells.iter().map(|s| object([("key", text(s.key.clone())), ("faces", s.faces.out())])).collect())),
        ("pieces", r.pieces.out()),
        ("floorErrorFt", num(r.floor_error_ft)),
        ("floorErrorAt", r.floor_error_at.out()),
        ("keptShare", num(r.kept_share)),
        ("mended", num(r.mended)),
        ("poor", r.poor.out()),
        // Past what a number of JavaScript's holds.
        ("madeFrom", text(r.made_from.to_string())),
    ])
}
fn fit_in(v: &Value) -> Res<fit::FitResult> {
    let place = "keepFit: fit";
    let bad = || must_be(place, "a fit, as fitWalked gives it");
    let m = plain::object(v, place)?;
    let Value::List(shells) = field(m, "shells") else { return Err(bad()) };
    let shell = |v: &Value| {
        let m = plain::object(v, place)?;
        Ok(crate::interior::shape::Shell { key: Plain::read(field(m, "key"))?, faces: mesh(field(m, "faces"))? })
    };
    Ok(fit::FitResult {
        shells: shells.iter().map(shell).collect::<Res<_>>()?,
        pieces: Plain::read(field(m, "pieces"))?,
        floor_error_ft: Plain::read(field(m, "floorErrorFt"))?,
        floor_error_at: Plain::read(field(m, "floorErrorAt"))?,
        kept_share: Plain::read(field(m, "keptShare"))?,
        mended: Plain::read(field(m, "mended"))?,
        poor: Plain::read(field(m, "poor"))?,
        made_from: String::read(field(m, "madeFrom"))?.parse().map_err(|_| bad())?,
    })
}

// ------------------------------------------------------------------ rooms

pub fn room_list(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(read::room_list(&d, &c)?.out())
}
pub fn propose_room(a: Vec<Value>) -> Res<Value> {
    let c = if matches!(a.get(2), None | Some(Value::Undef | Value::Null)) { Arc::default() } else { companion(&a, 2)? };
    Ok(read::propose_room(&design_of(at(&a, 0))?, &c, &Vec3::from_value(at(&a, 1), "proposeRoom: at")?)?.out())
}
pub fn not_recovered(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(read::not_recovered(&d, &c)?.out())
}
pub fn room_edges(a: Vec<Value>) -> Res<Value> {
    let (d, c, key) = of_room(&a, "roomEdges")?;
    Ok(edges::room_edges(&d, &c, &key)?.out())
}
/// How the space of a room from a hull part was worked out, or null for any other room.
pub fn room_space(a: Vec<Value>) -> Res<Value> {
    let (d, c, key) = of_room(&a, "roomSpace")?;
    Ok(or_null(extent::filled_as(&d, &c, &key)?, |x| x.out()))
}
pub fn platform_height(a: Vec<Value>) -> Res<Value> {
    let (d, c, key) = of_room(&a, "platformHeight")?;
    Ok(platforms::platform_height(&d, &c, &key)?.out())
}
pub fn whole_floor(a: Vec<Value>) -> Res<Value> {
    let (d, c, key) = of_room(&a, "wholeFloor")?;
    Ok(or_null(platforms::whole_floor(&d, &c, &key, &Vec3::from_value(at(&a, 3), "wholeFloor: at")?)?, |l| l.out()))
}
/// Where a fire control station or console fires from.
pub fn firing_point_of(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(firing_point::firing_point(&d, &c, part_id(&a, 2, "firingPoint: station")?)?.out())
}
pub fn void_troubles(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    plain::faces(at(&a, 3), "voidTroubles: faces")?;
    Ok(void_rules::void_troubles(&d, &c, part_id(&a, 2, "voidTroubles: part")?, &mesh(at(&a, 3))?)?.out())
}
/// Where every part is, a row each: its number, its room's name or null, and its side, length and height on the ship.
pub fn part_places(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    let rows = part_places::part_places(&d, &c)?;
    let row = |p: &part_places::Placed| Value::List(vec![num(p.part.0), or_null(p.room.clone(), |r| r.out()), num(p.side), num(p.long), num(p.high)]);
    Ok(Value::List(rows.iter().map(row).collect()))
}
pub fn room_contents(a: Vec<Value>) -> Res<Value> {
    let (d, c, key) = of_room(&a, "roomContents")?;
    Ok(contents::room_contents(&d, &c, &key)?.out())
}
pub fn paint_lost(a: Vec<Value>) -> Res<Value> {
    let (d, c, key) = of_room(&a, "paintLost")?;
    let after = RoomSurfaces::from_value(at(&a, 3), "paintLost: surfaces")?;
    let Some(r) = c.rooms.as_ref().and_then(|e| e.rooms.get(&key).cloned()) else { return Ok(Value::List(vec![])) };
    let mut lost = surfaces::paint_lost(&d, &r, &after)?;
    if matches!(at(&a, 4), Value::Bool(false)) && make::is_lining_painted(&d, &r) {
        lost.push(make::INNER_PAINT.to_owned());
    }
    Ok(lost.out())
}
pub fn room_placed(a: Vec<Value>) -> Res<Value> {
    let (d, c, key) = of_room(&a, "roomPlaced")?;
    Ok(place::room_placed(&d, &c, &key)?.out())
}
pub(super) fn snaps(d: &Arc<Design>, c: &Arc<Companion>, near: &Value) -> Res<Vec<place::SnapPoint>> {
    let near = RoomBox::from_value(near, "snapPoints: near")?;
    place::snap_points(d, c, &near)
}
pub fn snap_points(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(snaps(&d, &c, at(&a, 2))?.out())
}
pub fn contact_on(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    let on = arrange::Surface::from_value(at(&a, 3), "contactOn: on")?;
    let opts = if given(at(&a, 4)) { arrange::PlaceOnOpts::from_value(at(&a, 4), "contactOn: opts")? } else { arrange::PlaceOnOpts::default() };
    Ok(or_null(arrange::contact_on(&d, &c, &plain::ids(at(&a, 2), "contactOn: ids")?, &on, &opts)?, |x| x.out()))
}
pub fn plan_follow(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(plan(&follow::plan_follow(&d, &c, &moves_of(&c, at(&a, 2))?)?))
}
pub fn game_load(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    if !given(at(&a, 2)) {
        return Ok(load::game_load(&d, &c, &load::LoadOf::Ship)?.out());
    }
    let place = "gameLoad: of";
    let m = object_of(at(&a, 2), &["room"], place)?;
    let room = field(m, "room");
    if !given(room) {
        return Err(must_be(place, "{ room }, or left out for the whole ship"));
    }
    Ok(load::game_load(&d, &c, &load::LoadOf::Room(room_of(&c, room, &format!("{place}.room"))?))?.out())
}
pub fn fit_walked(a: Vec<Value>) -> Res<Value> {
    let (d, parts, frame, o) = fit_args(&a, "fitWalked")?;
    Ok(fit_out(&*fit::fit_of(&d, &parts, &frame, &o, &mut |_, _| true)?))
}
pub fn fit_coarse(a: Vec<Value>) -> Res<Value> {
    let (d, parts, frame, o) = fit_args(&a, "fitCoarse")?;
    Ok(fit_out(&fit::fit_coarse(&d, &parts, &frame, &o)?))
}
pub fn keep_fit(a: Vec<Value>) -> Res<Value> {
    let (d, parts, frame, o) = fit_args(&a, "keepFit")?;
    fit::keep_fit(&d, &parts, &frame, &o, Arc::new(fit_in(at(&a, 3))?))?;
    Ok(Value::Undef)
}

// ------------------------------------------------------------------ saved rooms, and what a room costs

/// Of a library's design and companion.
pub fn saved_rooms_in(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    let row = |r: &save_room::SavedRoomRow| {
        let rooms = r.rooms.iter().map(|(k, n)| object([("key", k.out()), ("name", n.out())])).collect();
        object([("prop", r.prop.out()), ("name", r.name.out()), ("rooms", Value::List(rooms)), ("shared", r.shared.out()), ("unsaved", r.unsaved.out())])
    };
    Ok(Value::List(save_room::saved_rooms(&d, &c)?.iter().map(row).collect()))
}
pub fn room_copies(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    let row = |r: &saved_rooms::RoomCopy| object([("placed", r.placed.out()), ("prop", r.prop.out()), ("name", r.name.out()), ("path", r.path.out()), ("rooms", r.rooms.out()), ("names", r.names.js())]);
    Ok(Value::List(saved_rooms::room_copies(&d, &c)?.iter().map(row).collect()))
}
pub fn room_cost_of(a: Vec<Value>) -> Res<Value> {
    let (d, c, key) = of_room(&a, "roomCost")?;
    Ok(room_cost::room_cost(&d, &c, &key)?.out())
}
pub fn room_costs(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(room_cost::room_costs(&d, &c)?.out())
}

// ------------------------------------------------------------------ floors and twins

pub fn room_floors(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(floors::room_floors(&d, &c)?.out())
}

/// The up people have at a place of a room, or with null as the game finds it there.
pub fn up_at(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    let room = if given(at(&a, 2)) { Some(RoomRef::from_value(at(&a, 2), "upAt: room")?) } else { None };
    Ok(arrange::up_there(&d, &c, room.as_ref(), &Plain::read(at(&a, 3))?)?.out())
}

/// Of a companion alone: a room's sides, each with its triangles as nine numbers in a row.
pub fn room_sides(a: Vec<Value>) -> Res<Value> {
    let c = companion(&a, 0)?;
    let key = room_of(&c, at(&a, 1), "roomSides: room")?;
    let Some(r) = c.rooms.as_ref().and_then(|e| e.rooms.get(&key)) else { return Ok(Value::List(vec![])) };
    let row = |s: &arrange::SideTris| object([("side", s.side.out()), ("tris", Value::List(s.tris.iter().flatten().flatten().map(|x| num(*x)).collect()))]);
    Ok(Value::List(arrange::room_sides(r)?.iter().map(row).collect()))
}

/// Of a companion alone: a room's twin, or null.
pub fn twin_of(a: Vec<Value>) -> Res<Value> {
    let c = companion(&a, 0)?;
    let key = room_of(&c, at(&a, 1), "twinOf: room")?;
    Ok(c.rooms.as_ref().map(|e| twins::twin_of(e, &key)).transpose()?.flatten().out())
}

// ------------------------------------------------------------------ joints and entrances

pub fn find_way(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(corridors::find_way(&d, &c, &named_text(&a, 2, "findWay: link")?)?.out())
}
pub fn walls_at(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    let o = openings::Opening { at: Mat4::from_value(at(&a, 2), "wallsAt: at")?, outline: Outline::from_value(at(&a, 3), "wallsAt: outline")?.0 };
    Ok(openings::walls_at(&d, &c, &o)?.out())
}
pub fn entrance_drop(a: Vec<Value>) -> Res<Value> {
    Ok(entrances::entrance_drop(&design_of(at(&a, 0))?, &Mat4::from_value(at(&a, 1), "entranceDrop: at")?)?.out())
}
fn craft_of(v: &Value) -> Res<bays::Craft> {
    let place = "bayFit: craft";
    let m = plain::object(v, place)?;
    if given(field(m, "design")) {
        let ship = field(m, "design");
        if !matches!(ship, Value::Handle(_)) {
            plain::check_design(ship, &format!("{place}.design"))?;
        }
        let gear = GearIs::of(field(m, "gear")).map_err(|_| must_be(&format!("{place}.gear"), "'retracted', 'extended' or 'stored'"))?;
        return Ok(bays::Craft::Ship { design: design_of(ship)?, gear });
    }
    if given(field(m, "box")) {
        let place = format!("{place}.box");
        let size = Vec3::from_value(field(m, "box"), &place)?;
        return if size.iter().all(|x| *x > 0.0) { Ok(bays::Craft::Box(size)) } else { Err(must_be(&place, "[width, length, height], each more than 0 feet")) };
    }
    let kind = if let Value::Str(s) = field(m, "vehicle") { bays::VehicleKind::from_name(s) } else { None };
    kind.map(bays::Craft::Vehicle).ok_or_else(|| must_be(place, "{ design, gear }, { box: [width, length, height] } or { vehicle: 'ground', 'water', 'space' or 'rocket' }"))
}
pub fn bay_fit(a: Vec<Value>) -> Res<Value> {
    let (d, c, key) = of_room(&a, "bayFit")?;
    let craft = craft_of(at(&a, 3))?;
    let mut o = bays::BayTry { rest: None, way: None };
    if given(at(&a, 4)) {
        let place = "bayFit: opts";
        let m = object_of(at(&a, 4), &["rest", "way"], place)?;
        o = bays::BayTry { rest: read_field(m, "rest", place)?, way: read_field(m, "way", place)? };
        if o.way.as_ref().is_some_and(|w| w.len() < 2) {
            return Err(must_be(&format!("{place}.way"), "two points or more"));
        }
    }
    let r = bays::bay_fit(&d, &c, &key, &craft, &o)?;
    let launchers = r.launch_clear.iter().map(|(part, clear)| object([("part", part.out()), ("clear", clear.out())])).collect();
    Ok(object([("game", r.game.out()), ("hull", r.hull.out()), ("size", r.size.out()), ("rest", r.rest.out()), ("way", r.way.out()), ("door", r.door.out()), ("launchers", Value::List(launchers)), ("tried", num(f64::from(r.tried)))]))
}

// ------------------------------------------------------------------ people

pub fn room_uses(a: Vec<Value>) -> Res<Value> {
    let (d, c, key) = of_room(&a, "roomUses")?;
    Ok(uses::room_uses(&d, &c, &key)?.out())
}
pub fn solidity_of(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(solids::solidity_of(&d, &c, part_id(&a, 2, "solidityOf: part")?)?.out())
}
pub fn overboard(a: Vec<Value>) -> Res<Value> {
    let (d, c, key) = of_room(&a, "overboard")?;
    Ok(aboard::overboard(&d, &c, &key)?.out())
}
pub fn crew_segments(a: Vec<Value>) -> Res<Value> {
    let (d, c, key) = of_room(&a, "crewSegments")?;
    Ok(num(load::crew_segments(&d, &c, &key)?))
}
pub fn path_score(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(paths::path_score(&d, &c, Some(&state_of(at(&a, 2))?))?.out())
}
pub fn route_in_ship(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    let r = routes::route_in_ship(&d, &c, &Plain::read(at(&a, 2))?, &Plain::read(at(&a, 3))?, Some(&state_of(at(&a, 4))?))?;
    let lifts = r.lifts.iter().map(|(lift, name)| object([("lift", lift.out()), ("name", name.out())])).collect();
    Ok(object([
        ("walk", explained(r.walk.out())?),
        ("withLifts", r.with_lifts.as_ref().map_or(Ok(Value::Null), |x| explained(x.out()))?),
        ("lifts", Value::List(lifts)),
        ("gameTakes", r.game_takes.out()),
        ("playersOnly", r.players_only.out()),
        ("stoppedAt", r.stopped_at.out()),
        ("runsInto", r.runs_into.out()),
        ("notes", r.notes.out()),
    ]))
}
/// Every crew, officer and troop berth with the station its occupant takes, or null, and how they get to it.
pub fn crew_reach(a: Vec<Value>) -> Res<Value> {
    let r = crate::checks::crew_reach::crew_reach(&design_of(at(&a, 0))?)?;
    let row = |b: &crate::checks::crew_reach::BerthReach| {
        let how = b.how.map_or(Value::Null, |h| Value::Str(h.name().to_owned()));
        object([("berth", b.berth.out()), ("kind", Value::Str(b.kind.name().to_owned())), ("station", b.station.out()), ("how", how)])
    };
    Ok(Value::List(r.berths.iter().map(row).collect()))
}
pub fn lift_dependents(a: Vec<Value>) -> Res<Value> {
    let (d, _) = two(&a)?;
    Ok(routes::lift_dependents(&d)?.out())
}

// ------------------------------------------------------------------ light

pub fn dim_fixes(a: Vec<Value>) -> Res<Value> {
    let (d, c, key) = of_room(&a, "dimFixes")?;
    Ok(dim_fixes::dim_fixes(&d, &c, &key)?.out())
}
pub fn dim_room_notes(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    let place = "dimRoomNotes: rooms";
    let Value::List(l) = at(&a, 2) else { return Err(must_be(place, "a list of rooms")) };
    let rooms = l.iter().enumerate().map(|(i, v)| RoomRef::from_value(v, &format!("{place}[{i}]"))).collect::<Res<Vec<_>>>()?;
    Ok(dim_fixes::dim_room_notes(&d, &c, &rooms)?.out())
}
pub fn light_faces(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(room_light::light_faces(&d, &c, &room_light::BakeOn::from_value(at(&a, 2), "lightFaces: on")?)?.out())
}
pub fn bake_slice(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    let on = room_light::BakeOn::from_value(at(&a, 2), "bakeSlice: on")?;
    let o = if given(at(&a, 3)) { room_light::BakeOptions::from_value(at(&a, 3), "bakeSlice: opts")? } else { room_light::BakeOptions::default() };
    let (done, of) = room_light::bake_slice(&d, &c, &on, &o)?;
    Ok(object([("done", num(done)), ("of", num(of))]))
}

// ------------------------------------------------------------------ checks and constants

pub fn interior_problems(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(Value::List(checks::interior_problems(&d, &c)?.iter().map(u4c6::problem).collect()))
}
pub fn unanswered(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(Value::List(checks::unanswered(&d, &c, u4c6::problems(at(&a, 2))?)?.iter().map(u4c6::problem).collect()))
}
/// The companion's text for a design's final copy (companion/inside.rs).
pub fn final_notes(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(text(crate::companion::inside::final_text(&d, &c, &Vec3::from_value(at(&a, 2), "finalNotes: offset")?)?))
}
/// What the checks found, a line a cause (checks/causes.rs).
pub fn problem_causes(a: Vec<Value>) -> Res<Value> {
    let (d, c) = two(&a)?;
    Ok(causes::causes_of(&d, &c, &u4c6::problems(at(&a, 2))?)?.out())
}
pub fn fit_defaults() -> Value {
    fit::FIT_DEFAULTS.js()
}
pub fn checks() -> Value {
    object(checks::INTERIOR_CHECKS.iter().map(|x| (x.id, object([("severity", text(x.severity.name())), ("what", text(x.what)), ("fix", or_null(x.fix, text))]))))
}
