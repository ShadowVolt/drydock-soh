// SPDX-License-Identifier: MIT
//! The proof rooms (the plan's "Proof rooms") and the one test they all go through. Invented, tests only, never an example or a
//! template. A room is a list of edits as a caller sends them, so a proof goes the way the app and Claude do.
//!
//! `sound` compares what was made with what the record says and with the game's own ported rules; a lane adds a room to its file here
//! instead of a test of its own wherever `sound` would see the fault.

// In the order of the alphabet, one a line: so two lanes that add a file seldom meet.
mod areas;
mod arranging;
mod attached;
mod body_room;
mod carried;
mod copies;
mod corridors;
mod crew;
mod curves;
mod custom_walked;
mod enclosed;
mod far_doors;
mod filled;
mod filled_follow;
mod floors;
mod following;
mod fresh_looks;
mod found_ships;
mod furnished_checks;
mod hall_shapes;
mod game_look;
mod hands;
mod hull_ways;
mod joint_cases;
mod joints;
mod kept_rooms;
pub(crate) mod kit;
mod led_through;
mod looks;
mod mirrored_hulls;
mod nested;
mod open_bays;
mod open_joints;
mod outer;
mod part_room;
mod people;
mod placing;
mod platform_hands;
mod platform_rooms;
mod platform_steps;
mod platforms;
mod players;
mod proposals;
mod room_edges;
mod room_edits;
mod room_light;
mod room_shapes;
mod rooms;
mod saved;
mod saved_rooms;
mod shared_walls;
mod stays_joined;
mod tagged;
pub(in crate::interior) mod terrain;
mod trimmed;
mod turned_halls;
mod twins;
mod ways;
mod ways_out;
mod wild;
mod window_walls;
mod working_places;

use super::extent::{extent_box, walked_space};
use super::gravity::down_at;
use super::inside::gives_way;
use super::platforms::{host_of, platform_of, SLAB_FT};
use super::runs::{run_length, run_place, run_stations};
use super::shape::{heights_at, outline_holds, pieces_hold, pieces_of, shell_fault, straight_outline, walked_record, MIDDLE_FT, ROUND_WALL_FT, SET_IN_FT};
use super::work::Work;
use crate::build::clearances::clearances_ft::VOID_CEILING_INSET_FT;
use crate::build::room_owned::{owned_states, OwnedState};
use crate::checks::diagnostics_pathing::explain_route;
use crate::checks::geometry_checks::room_void_gravity_up;
use crate::companion::index::write_companion;
use crate::companion::{Ceiling, LinkEnd, OwnedJob, Piece, RoomLink, RoomRecord, Slope, Space, Text, Walked};
use crate::format::design::{encode_design, Design, DesignType};
use crate::format::errors::SohError;
use crate::format::geometry::FaceListMode;
use crate::format::new_design::new_design;
use crate::format::part_types::ROOM_VOID;
use crate::format::parts::{part_type_name, Part, PartId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::movement::height_above_floor;
use crate::geometry::rasterise::{mesh_tris, tri_normal};
use crate::geometry::state::flight_state;
use crate::geometry::voids::is_inside_void;
use crate::js::json::parse;
use crate::js::jsmath::{cos, sin};
use crate::model::bodies::path_ends;
use crate::model::document::DesignDocument;
use crate::model::change::Who;
use crate::model::edit::{read_list, Budget, Command, Cx, State};
use crate::model::mat4::{apply_point, apply_vector, invert_affine};
use crate::vec3::{add_scaled, dot, unit_div_or_same, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// A proof room: its key in the plan's table, and the edits that make it in an empty ship, its own hull first.
pub struct Proof {
    pub key: &'static str,
    pub edits: fn() -> Vec<Value>,
}

/// Edits as a caller sends them, from their JSON.
pub fn edits_of(json: &str) -> Vec<Value> {
    match parse(json) {
        Ok(Value::List(l)) => l.to_vec(),
        _ => panic!("a proof's edits are a JSON list: {json}"),
    }
}

/// An empty ship.
pub fn empty_ship() -> Result<State, SohError> {
    Ok(State::new(new_design(DesignType::Spacecraft, None)?, crate::companion::empty_companion()))
}

/// The state after some edits, each its own step.
pub fn after(start: &State, edits: Vec<Value>) -> Result<State, SohError> {
    let mut s = start.clone();
    for e in read_list(edits, &mut Budget::default())? {
        s = Command::one(e).run(&s, &mut Cx::default())?.state;
    }
    Ok(s)
}

/// The state after a proof's edits, each its own step.
pub fn build(p: &Proof) -> Result<State, SohError> {
    after(&empty_ship()?, (p.edits)())
}

/// The design's file and the companion's text: what has to be the same when nothing changed.
pub fn bytes(s: &State) -> Result<(Vec<u8>, String), SohError> {
    Ok((encode_design(s.design(), FaceListMode::V2)?, write_companion(s.companion(), None)))
}

/// What the record says of a body's middle at a place.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Says {
    In,
    Out,
    /// Too near a wall, a top or another floor to hold anybody to it.
    Near,
}

/// A body's middle over its floor, off the round number: the game takes any face whose plane passes within 0.00001 ft of a point for one the
/// point stands on, wherever the face itself is (AuScTri::IntersectRayP, OpenShoresMain@063e763 src/lib/math/auscface.cpp:535-563), so over a
/// floor exactly 3 ft under another floor of the room a middle at 3 ft reads as 0 ft high.
const ASKED_AT_FT: f64 = MIDDLE_FT - 0.037;

/// How near a wall or a floor nothing is asked.
const NEAR_FT: f64 = 0.15;

/// How far in people are kept, by plain walls and a plain ceiling.
fn kept_in(r: &RoomRecord) -> [f64; 2] {
    let seen = r.walked == Walked::Seen;
    [if seen && r.surfaces.walls { SET_IN_FT } else { 0.0 }, if seen && r.surfaces.ceiling { VOID_CEILING_INSET_FT } else { 0.0 }]
}

/// Places to ask about in a room, in its frame: a body's middle over each floor on a grid of 1 ft, and round the room at the same
/// heights. Each with what the record says, read from outlines, slopes and the run's line alone, and the floor's up there.
fn places(r: &RoomRecord) -> Result<Vec<(Vec3, Says, Vec3)>, SohError> {
    let mut out = vec![];
    let Some(space) = walked_space(r) else { return Ok(out) };
    let [most, under] = kept_in(r);
    if let Space::Run(run) = space {
        let long = run_length(run);
        // Where the way turns at once, a place off the middle on the inner side, or over a floor that is rolled, may be over the next leg's floor.
        let way = |s: f64| run_place(run, s).map(|p| [p.frame[0], p.frame[4], p.frame[8]]);
        let turns_at = |s: f64| -> Result<bool, SohError> {
            for k in 0..=8 {
                let q = s - 2.0 + 0.5 * f64::from(k);
                if dot(&way(q - 0.25)?, &way(q + 0.25)?) < 0.98 {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        for i in 0..long as usize {
            let place = run_place(run, i as f64 + 0.5)?;
            let f = place.frame;
            let up = [f[2], f[6], f[10]];
            let half = run.width / 2.0;
            let section = super::runs::section_at(run, i as f64 + 0.5)?;
            let ends = !run.closed && (i as f64 + 0.5 < most + NEAR_FT || i as f64 + 0.5 > long - most - NEAR_FT);
            let corner = turns_at(i as f64 + 0.5)?;
            // Across a leg that leans everything is nearer, its set-in too.
            let side = (half - most - NEAR_FT) * place.width / run.width;
            let side = side - flats_inside(run, place.leg, side)?;
            for across in [0.0, side, -side] {
                // In a section of its own it is asked at what is well in it: people are kept off a wall by the set-in, and a leaning one is nearer above.
                if let Some(section) = &section {
                    let there = |a: f64, b: f64| crate::build::hull::kernel::inside2(&[across + a, ASKED_AT_FT + b], section);
                    if !(0..12).map(|k| f64::from(k) * std::f64::consts::PI / 6.0).all(|t| there(2.5 * cos(t), 2.5 * sin(t))) {
                        continue;
                    }
                }
                if across.abs() < half && ASKED_AT_FT < run.height - under - NEAR_FT {
                    out.push((apply_point(&f, &[0.0, across, ASKED_AT_FT]), if ends || (corner && (across != 0.0 || up[2] < 0.99)) { Says::Near } else { Says::In }, up));
                }
            }
        }
        return Ok(out);
    }
    let pieces = pieces_of(space);
    let Some((lo, hi)) = extent_box(pieces) else { return Ok(out) };
    let up = [0.0, 0.0, 1.0];
    let mut heights: Vec<f64> = vec![];
    for x in 0..=(hi[0] - lo[0]) as usize + 4 {
        for y in 0..=(hi[1] - lo[1]) as usize + 4 {
            // Off the round numbers, where outlines' own corners are.
            let at = [lo[0] - 1.63 + x as f64, lo[1] - 1.71 + y as f64];
            let here = heights_at(pieces, &at);
            for h in &here {
                let z = h[0] + ASKED_AT_FT.min((h[1] - h[0]) / 2.0);
                let floor_up = pieces.iter().find(|p| outline_holds(&p.outline, &at) && (super::shape::floor_at(&p.floor, &at) - h[0]).abs() < 1e-9);
                let floor_up = floor_up.map_or(up, |p| unit_div_or_same(&[-p.floor.x, -p.floor.y, 1.0]));
                out.push(([at[0], at[1], z], says(r, pieces, &[at[0], at[1], z], most, under), floor_up));
                if !heights.iter().any(|q| (q - z).abs() < 0.5) {
                    heights.push(z);
                }
            }
            for z in &heights {
                let p = [at[0], at[1], *z];
                if !pieces_hold(pieces, &p) {
                    out.push((p, says(r, pieces, &p, most, under), up));
                }
            }
        }
    }
    // Too narrow for the whole set-in: people are kept less far off the walls, and always walk down the middle.
    if !out.iter().any(|x| x.1 == Says::In) {
        for p in pieces {
            let l = straight_outline(&p.outline, 0.5).0;
            let at = [0, 1].map(|k| l.iter().map(|q| q[k]).sum::<f64>() / l.len() as f64);
            if let Some(h) = heights_at(pieces, &at).iter().find(|_| outline_holds(&p.outline, &at)) {
                out.push(([at[0], at[1], h[0] + ASKED_AT_FT.min((h[1] - h[0]) / 2.0)], Says::In, unit_div_or_same(&[-p.floor.x, -p.floor.y, 1.0])));
            }
        }
    }
    Ok(out)
}

/// How far the flats of a curved leg lie inside its curve, `aside` feet out from its middle line: by its own radius and the number of flats
/// it is cut into. 0 for a straight leg; the plan allows 20 cm at most.
fn flats_inside(run: &crate::companion::Run, leg: usize, aside: f64) -> Result<f64, SohError> {
    let Some(bulge) = run.legs[leg].bulge else { return Ok(0.0) };
    let from = if leg == 0 { run.start } else { run.legs[leg - 1].to };
    let to = run.legs[leg].to;
    let turn = 4.0 * bulge.abs().atan();
    let radius = (to[0] - from[0]).hypot(to[1] - from[1]) / (2.0 * sin(turn / 2.0));
    // A closed run's last cut is its first, and isn't told twice.
    let cuts = run_stations(run)?.iter().filter(|p| p.leg == leg && p.t > 0.0).count() + usize::from(run.closed && leg + 1 == run.legs.len());
    Ok((radius + aside) * (1.0 - cos(turn / cuts as f64 / 2.0)))
}

fn says(r: &RoomRecord, pieces: &[Piece], p: &Vec3, most: f64, under: f64) -> Says {
    let round = |by: f64| (0..24).map(move |k| f64::from(k) * std::f64::consts::PI / 12.0).map(move |t| [p[0] + by * cos(t), p[1] + by * sin(t), p[2]]);
    if !pieces_hold(pieces, p) {
        let close = round(NEAR_FT).any(|q| pieces_hold(pieces, &q)) || [-NEAR_FT, NEAR_FT].iter().any(|z| pieces_hold(pieces, &[p[0], p[1], p[2] + z]));
        // A crawlspace's walked space stands higher than its seen one.
        return if close || r.crawl { Says::Near } else { Says::Out };
    }
    // A round wall's flats stand that far inside it.
    let flats = if pieces.iter().any(|q| q.outline.iter().any(|c| c.bulge.is_some_and(|b| b != 0.0))) { ROUND_WALL_FT } else { 0.0 };
    let most = most + flats;
    // Set in with square corners, so a corner takes up to the set-in's diagonal.
    let clear = [most * 1.5 + NEAR_FT, most * 0.75 + NEAR_FT, NEAR_FT].iter().all(|by| round(*by).all(|q| pieces_hold(pieces, &q)));
    if clear && pieces_hold(pieces, &[p[0], p[1], p[2] + under + NEAR_FT]) && pieces_hold(pieces, &[p[0], p[1], p[2] - NEAR_FT]) { Says::In } else { Says::Near }
}

/// Every fault of a ship, in words; empty when it is sound:
/// 1. each walked part is one closed, flat shell with its normals outward, and each surface faces into its room (`shell_fault`);
/// 2. on a grid of 1 ft, a body's middle is in the room by the game's `is_inside_void` exactly where the record says
///    (`pieces_hold`, `down_at`), in no two rooms, and `height_above_floor` gives the record's floor;
/// 3. no edge lets people out that the record doesn't leave open (`path_blocked`);
/// 4. every part Drydock keeps reads as following, and making all again changes no byte;
/// 5. every needed spot is reached (`explain_route`), and `interior_problems` is empty.
pub fn sound(s: &State) -> Result<Vec<String>, SohError> {
    let (d, c) = (s.design(), s.companion());
    let Some(e) = c.rooms.clone() else { return Ok(vec!["the ship has no rooms".to_owned()]) };
    let mut out = vec![];
    let voids: Vec<&Arc<Part>> = d.parts.iter().filter(|p| p.ty == ROOM_VOID).collect();
    let walked = |r: &RoomRecord| -> Vec<PartId> { r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| p.part).collect() };
    // The voids of each link, a ladder's shaft or a stairwell, and those of the rooms it joins.
    let shafts: Vec<[Vec<Arc<Part>>; 2]> = {
        let these = |ids: Vec<PartId>| voids.iter().filter(|v| ids.contains(&v.id)).map(|v| (*v).clone()).collect();
        let joined = |l: &RoomLink| l.ends.iter().filter_map(|x| if let LinkEnd::Room { room, .. } = x { e.rooms.get(room) } else { None }).flat_map(|r| walked(r)).collect();
        e.links.values().map(|l| [these(l.parts.iter().filter_map(|p| p.part).collect()), these(joined(l))]).collect()
    };
    let owner_of = |id: PartId| e.rooms.iter().find(|(_, r)| walked(r).contains(&id)).map(|(k, _)| k.clone());
    let flying = flight_state();
    for (key, r) in e.rooms.iter() {
        let mine = walked(r);
        if mine.is_empty() && r.walked != Walked::Nowhere {
            out.push(format!("{key} has no walked part"));
        }
        // 1.
        let has_hollows = !r.inside.is_empty() || gives_way(&e, key);
        for id in &mine {
            for m in d.parts.held(*id).iter().flat_map(|p| p.meshes()) {
                // A hollow is a shell of its own in the part, and right.
                if let Some(why) = shell_fault(m).filter(|w| !has_hollows || !w.contains("shells in one part")) {
                    out.push(format!("{key}, walked part {id}: {why}"));
                }
            }
        }
        // 2.
        let to_room = invert_affine(&r.frame)?;
        let mut wrong: Vec<(String, usize, Vec3)> = vec![];
        let mut fault = |what: String, at: &Vec3| match wrong.iter_mut().find(|w| w.0 == what) {
            Some(w) => w.1 += 1,
            None => wrong.push((what, 1, *at)),
        };
        let (mut asked, mut floors, mut worst) = (0, 0, None);
        let as_walked = walked_record(c, key, r)?;
        // On a platform people stay as far from the walls of its room as they do beside it.
        let host = host_of(&e, key).and_then(|h| e.rooms.get(&h).cloned());
        let kept_off = |at: &Vec3| -> Result<bool, SohError> {
            let Some((h, space)) = host.as_ref().and_then(|h| Some((h, pieces_of(walked_space(h)?)))).filter(|x| !x.1.is_empty()) else { return Ok(false) };
            let [most, under] = kept_in(h);
            Ok(says(h, space, &apply_point(&invert_affine(&h.frame)?, at), most, under) != Says::In)
        };
        for (p, says, floor_up) in places(&as_walked)? {
            let at = apply_point(&r.frame, &p);
            let mut holding = vec![];
            for v in &voids {
                if is_inside_void(d, v, &at, flying)? {
                    holding.push(v.id);
                }
            }
            let owners: Vec<(PartId, Text)> = holding.iter().filter_map(|id| Some((*id, owner_of(*id)?))).collect();
            let in_mine = owners.iter().any(|o| o.1 == *key);
            let inner = owners.iter().find(|o| o.1 != *key);
            match says {
                Says::Near => continue,
                Says::Out if in_mine => fault("in the room, where the record has none of it".to_owned(), &p),
                Says::In if !in_mine && !inner.is_some_and(|o| r.inside.contains(&o.1)) => {
                    // A hair round an inner room is left out on purpose, and a middle over a weightless one is another area's.
                    // A trimmed room's record reaches past the hull its people stop at.
                    if r.inside.is_empty() && !crate::interior::room_hull::walked_at_hull(r) && !r.gravity.iter().any(|g| g.weightless || g.pieces.is_some()) && !kept_off(&at)? {
                        fault("not in the room, where the record has it".to_owned(), &p);
                    }
                }
                _ => {}
            }
            if says == Says::In && in_mine {
                asked += 1;
                if let Some(o) = inner {
                    fault(format!("in {} as well", o.1), &p);
                }
                let Some(void) = owners.iter().find(|o| o.1 == *key).map(|o| o.0) else { continue };
                let area = r.gravity.first().filter(|g| r.gravity.len() == 1 && g.on && g.pieces.is_none());
                let up = room_void_gravity_up(d, void)?;
                if let Some(down) = area.and_then(|g| down_at(&g.down, &floor_up, &p)) {
                    // Patches meet midway between their downs, so none is farther off than half a turn, and a hair for its seam.
                    let turn = area.map_or(15.0, |g| crate::companion::rooms::turn_deg_of(g)) / 2.0 + 1.0;
                    let real = apply_vector(&r.frame, &down);
                    if -dot(&unit_div_or_same(&up), &unit_div_or_same(&real)) < cos(turn.to_radians()) {
                        fault("under a down more than half a turn off the record's".to_owned(), &p);
                    }
                    // One down over a level floor: the height has to be the record's to the hair.
                    if dot(&down, &floor_up) < -1.0 + 1e-9 && matches!(walked_space(r), Some(Space::Pieces(_))) {
                        let over = heights_at(walked_space(&as_walked).map_or(&[], pieces_of), &[p[0], p[1]]).iter().filter(|h| h[0] <= p[2]).map(|h| p[2] - h[0]).fold(f64::INFINITY, f64::min);
                        // Stairs and slopes hold people too, over the floor that goes on under them.
                        let flight = over_a_flight(&e, &at, &up);
                        let over = flight.map_or(over, |f| over.min(f));
                        let game = height_above_floor(d, &at, flying, Some(&up))?;
                        floors += 1;
                        // Out of reach a room trimmed to the hull goes out over sides that lean outward, and there the hull is what lies under.
                        let on_hull = over > super::gravity::MIDDLE_FROM_FT && game < over && crate::interior::room_hull::walked_at_hull(r);
                        if !on_hull && (game - over).abs() > 0.02 && !down_a_shaft(d, &shafts, &at, &up, over, game, flight)? {
                            worst = worst.or(Some(format!("{key}: a middle {over:.3} ft over the record's floor is {game:.3} ft over the game's, under the up ({:.5}, {:.5}, {:.5}); the record's is ({:.5}, {:.5}, {:.5})", up[0], up[1], up[2], -real[0], -real[1], -real[2])));
                            fault("over a floor at another height than the record's".to_owned(), &p);
                        }
                    }
                }
            }
        }
        if asked == 0 && !mine.is_empty() && matches!(walked_space(r), Some(Space::Pieces(_) | Space::Run(_))) {
            out.push(format!("{key}: no place in it was far enough from its walls to ask about ({floors} floors)"));
        }
        out.extend(wrong.into_iter().map(|(what, n, at)| format!("{key}: {n} places are {what}, the first at ({:.2}, {:.2}, {:.2}) in its frame", at[0], at[1], at[2])));
        out.extend(worst);
        // Each surface shows its front to the room: a step off its face is in the seen space, and one behind it isn't. A platform's slab shows its sides and its underside to the
        // room it stands in: a step off them is out of the slab, and one behind them in it.
        let pieces = pieces_of(&r.seen);
        let slab: Vec<Piece> = if platform_of(r).is_some() { pieces.iter().map(|p| Piece { floor: Slope { z: p.floor.z - SLAB_FT, ..p.floor }, ceiling: Ceiling::Slope(p.floor), ..p.clone() }).collect() } else { vec![] };
        let shows = |mid: &Vec3, n: &Vec3| {
            let [front, back] = [0.02, -0.02].map(|ft| add_scaled(mid, n, ft));
            pieces_hold(pieces, &front) || !pieces_hold(&slab, &front) && pieces_hold(&slab, &back)
        };
        for p in r.parts.iter().filter(|p| p.job == OwnedJob::Surfaces && !pieces.is_empty()).filter_map(|p| d.parts.held(p.part?)) {
            let mut behind = 0;
            for t in p.meshes().flat_map(|m| mesh_tris(m)) {
                let t = t.map(|q| apply_point(&to_room, &q));
                let mid: Vec3 = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
                let n = tri_normal(&t);
                // A curve's flats stand up to 20 cm inside it.
                behind += usize::from(!shows(&mid, &n));
            }
            if behind > 0 {
                out.push(format!("{key}, Room part {}: {behind} triangles don't face into the room", p.id));
            }
        }
        // 4.
        for x in owned_states(d, c, &key.to_string())? {
            if x.state != OwnedState::Follows {
                out.push(format!("{key}: {:?} {} reads as {}", x.job, x.key, x.state.name()));
            }
        }
        // 5.
        if r.parts.iter().any(|p| p.job == OwnedJob::Path) {
            let spots = super::paths::needed_spots(d, c, key)?;
            for to in spots.iter().skip(1) {
                if !explain_route(d, &spots[0], to, None)?.ok {
                    out.push(format!("{key}: no route from ({:.1?}) to ({to:.1?})", spots[0]));
                }
            }
        }
    }
    for (key, _) in e.links.iter() {
        for x in owned_states(d, c, &key.to_string())? {
            if x.state != OwnedState::Follows {
                out.push(format!("{key}: {:?} {} reads as {}", x.job, x.key, x.state.name()));
            }
        }
    }
    // No walked part Drydock made, and none that no record names, stands where one of the user's in a record does: such a part is never made over.
    let theirs: Vec<PartId> = e.rooms.values().flat_map(|r| r.parts.iter().filter(|p| p.job == OwnedJob::Walked && p.users).filter_map(|p| p.part).collect::<Vec<_>>()).collect();
    for v in voids.iter().filter(|v| !theirs.is_empty() && !crate::build::rooms::is_tied(v)) {
        let Some(walk) = super::slabs::Walk::of_void(d, v.id)? else { continue };
        for id in theirs.iter().filter(|id| v.id != **id && (!theirs.contains(&v.id) || v.id < **id)) {
            if super::theirs::share(d, *id, &walk)? {
                out.push(format!("walked parts {} and {id}, the user's, share a place", v.id));
            }
        }
    }
    // 3.
    for (key, r) in e.rooms.iter() {
        let open: Vec<String> = super::edges::room_edges(d, c, key)?.into_iter().filter(|x| x.holds == super::edges::Holds::No).map(|x| x.key).collect();
        if !open.is_empty() {
            out.push(format!("nothing holds people at {} of {}", open.join(", "), r.name));
        }
    }
    out.extend(super::checks_shape::shape_problems(d, c)?.into_iter().map(|p| format!("{}: {} {}", p.id, p.title, p.detail)));
    let mut w = Work::begin(s)?;
    let all = super::make::Remake { rooms: e.rooms.iter().map(|(k, _)| k.clone()).collect(), links: e.links.iter().map(|(k, _)| k.clone()).collect(), ..Default::default() };
    super::make::remake(&mut w, &all)?;
    let (before, now) = (bytes(s)?, bytes(&w.state())?);
    if before.0 != now.0 {
        out.push("making every room again changes the design".to_owned());
    }
    if before.1 != now.1 {
        out.push("making every room again changes the record".to_owned());
    }
    Ok(out)
}

/// How far a place is over the nearest stairs or slope under it, by the record's two feet and width alone.
fn over_a_flight(e: &crate::companion::RoomsEntry, at: &Vec3, up: &Vec3) -> Option<f64> {
    use crate::build::path_frames::col;
    use crate::companion::RoomLinkKind;
    use crate::vec3::{cross, sub};
    let foot = |x: &LinkEnd| match x {
        LinkEnd::Room { room, at, .. } => e.rooms.get(room).map(|r| crate::model::mat4::multiply(&r.frame, at)),
        LinkEnd::Outside { at } => Some(*at),
    };
    let over = |l: &Arc<RoomLink>| -> Option<f64> {
        let (a, b) = (foot(&l.ends[0])?, foot(&l.ends[1])?);
        let z = col(&a, 2);
        if dot(&z, up) < 1.0 - 1e-9 {
            return None;
        }
        let to = sub(&col(&b, 3), &col(&a, 3));
        let rise = dot(&to, &z);
        let flat = add_scaled(&to, &z, -rise);
        let run = crate::vec3::length(&flat);
        let x = unit_div_or_same(&flat);
        let q = sub(at, &col(&a, 3));
        let (along, aside) = (dot(&q, &x), dot(&q, &cross(&z, &x)).abs());
        let half = super::keep::made_of(l).width.unwrap_or(super::steps::WIDTH_FT) / 2.0;
        let h = dot(&q, &z) - rise * along / run;
        (along > 0.0 && along < run && aside < half && h > 0.0).then_some(h)
    };
    e.links.values().filter(|l| matches!(l.kind, RoomLinkKind::Stairs | RoomLinkKind::Slope) && l.gap.is_none()).filter_map(over).reduce(f64::min)
}

/// Whether a place `over` the record's floor is over a link's hole in it, and `game` over the floor at the link's other end: one of the link's
/// own voids holds a place just under the record's floor, and just over the game's floor there is that void or a room the link joins, with
/// none of them just under it. On stairs (`flight` over them) the lower room may go on under.
fn down_a_shaft(d: &Arc<Design>, shafts: &[[Vec<Arc<Part>>; 2]], at: &Vec3, up: &Vec3, over: f64, game: f64, flight: Option<f64>) -> Result<bool, SohError> {
    const HAIR_FT: f64 = 0.013;
    for [own, joined] in shafts {
        let holds = |l: &[Arc<Part>], ft: f64| -> Result<bool, SohError> {
            for v in l {
                if is_inside_void(d, v, &add_scaled(at, up, -ft), flight_state())? {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        let (floor, under) = (game - HAIR_FT, game + HAIR_FT);
        if game > over && holds(own, over + HAIR_FT)? && (holds(own, floor)? || holds(joined, floor)?) && !holds(own, under)? && (flight.is_some_and(|f| (f - game).abs() < 0.02) || !holds(joined, under)?) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Moves each room 2 m along each axis and back: every coordinate within 1e-9 ft of where it was, no
/// gap left, nothing read as edited; then undoes to the start and redoes to the end, each state's bytes as they were.
pub fn there_and_back(s: &State) -> Result<Vec<String>, SohError> {
    let (d, c) = (s.design(), s.companion());
    let Some(e) = c.rooms.clone() else { return Ok(vec!["the ship has no rooms".to_owned()]) };
    let mut doc = DesignDocument::new(d.clone(), Some(c.clone()))?;
    let mut states = vec![bytes(doc.state())?];
    let mut out = vec![];
    let ft = 2.0 * FEET_PER_METER;
    let mut tries: Vec<(String, [String; 2])> = vec![];
    for (k, r) in e.rooms.iter().filter(|(_, r)| !matches!(r.seen, Space::Hull { .. })) {
        for axis in 0..3 {
            let go = [ft, -ft].map(|by| {
                let to: [f64; 3] = std::array::from_fn(|i| if i == axis { by } else { 0.0 });
                format!(r#"[{{"op":"moveRooms","args":[["{k}"],[1,0,0,{},0,1,0,{},0,0,1,{},0,0,0,1]]}}]"#, to[0], to[1], to[2])
            });
            tries.push((format!("{} ({k}) 2 m along {}", r.name, ["x", "y", "z"][axis]), go));
        }
    }
    let gaps = |c: &crate::companion::Companion| -> Vec<Text> { c.rooms.iter().flat_map(|e| e.links.iter()).filter(|(_, l)| l.gap.is_some()).map(|(k, _)| k.clone()).collect() };
    let edited = |s: &State| -> Result<Vec<String>, SohError> {
        let e = s.companion().rooms.clone().unwrap_or_default();
        let mut all = vec![];
        for k in e.rooms.iter().map(|x| x.0).chain(e.links.iter().map(|x| x.0)) {
            all.extend(owned_states(s.design(), s.companion(), &k.to_string())?.into_iter().filter(|x| x.state != OwnedState::Follows).map(|x| format!("{k} {:?} {}", x.job, x.key)));
        }
        Ok(all)
    };
    let (gaps_were, edited_were) = (gaps(c), edited(s)?);
    'tries: for (what, go) in tries {
        let at = doc.state().clone();
        for g in &go {
            for e in read_list(edits_of(g), &mut Budget::default())? {
                if let Err(why) = doc.apply(&Command::one(e), Who(0), &mut Cx::default()) {
                    out.push(format!("{what}: refused: {}", why.message));
                    continue 'tries;
                }
            }
            states.push(bytes(doc.state())?);
        }
        let now = doc.state();
        if let Some(why) = moved_off(&at, now) {
            out.push(format!("{what} and back: {why}"));
        }
        for (k, r) in at.companion().rooms.iter().flat_map(|e| e.rooms.iter()) {
            let after = now.companion().rooms.as_ref().and_then(|e| e.rooms.get(k).cloned());
            let same = |x: &RoomRecord| x.frame.iter().zip(&r.frame).all(|(a, b)| (a - b).abs() <= 1e-9) && x.inside == r.inside;
            if !after.as_deref().is_some_and(same) {
                out.push(format!("{what} and back: the record of {k} isn't what it was"));
            }
        }
        let left: Vec<Text> = gaps(now.companion()).into_iter().filter(|k| !gaps_were.contains(k)).collect();
        if !left.is_empty() {
            out.push(format!("{what} and back: still apart: {left:?}"));
        }
        let changed: Vec<String> = edited(now)?.into_iter().filter(|x| !edited_were.contains(x)).collect();
        if !changed.is_empty() {
            out.push(format!("{what} and back: read as changed by hand: {}", changed.join(", ")));
        }
    }
    // Every step undone, then done again.
    let mut i = states.len() - 1;
    while doc.undo().is_some() {
        i -= 1;
        if bytes(doc.state())? != states[i] {
            out.push(format!("undone to step {i}, the ship isn't what it was there"));
            break;
        }
    }
    while doc.redo().is_some() {
        i += 1;
        if bytes(doc.state())? != states[i] {
            out.push(format!("done again to step {i}, the ship isn't what it was there"));
            break;
        }
    }
    Ok(out)
}

/// Whether two parts cover the same places, facing the same way, however they are cut into triangles: as much area, and the middle and
/// each corner of every triangle of one on the other.
fn same_shape(p: &Part, q: &Part) -> bool {
    let tris = |p: &Part| -> Vec<[Vec3; 3]> { p.meshes().flat_map(|m| mesh_tris(m).collect::<Vec<_>>()).collect() };
    let area = |t: &[Vec3; 3]| crate::vec3::length(&crate::vec3::cross(&crate::vec3::sub(&t[1], &t[0]), &crate::vec3::sub(&t[2], &t[0]))) / 2.0;
    let (a, b) = (tris(p), tris(q));
    let on = |at: &Vec3, n: &Vec3, l: &[[Vec3; 3]]| l.iter().any(|t| dot(n, &tri_normal(t)) > 1.0 - 1e-6 && crate::vec3::distance(&crate::build::hull::kernel::closest_on_tri(at, t), at) < 1e-6);
    let all_on = |x: &[[Vec3; 3]], y: &[[Vec3; 3]]| {
        x.iter().filter(|t| area(t) > 1e-6).all(|t| {
            let mid = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
            on(&mid, &tri_normal(t), y) && t.iter().all(|at| on(at, &tri_normal(t), y))
        })
    };
    let whole = |l: &[[Vec3; 3]]| l.iter().map(area).sum::<f64>();
    (whole(&a) - whole(&b)).abs() < 1e-6 * whole(&a).max(1.0) && all_on(&a, &b) && all_on(&b, &a)
}

/// The first part that isn't where it was, each point within 1e-9 ft. A part Drydock keeps is told by its owner, job and key: one that went
/// with a gap and came back is the same part whatever number it has now. Every other part is told by its number.
fn moved_off(a: &State, b: &State) -> Option<String> {
    let named = |s: &State| -> std::collections::BTreeMap<String, Arc<Part>> {
        let mut names: std::collections::HashMap<PartId, String> = std::collections::HashMap::new();
        if let Some(e) = &s.companion().rooms {
            let owned = e.rooms.iter().map(|(k, r)| (k, &r.parts)).chain(e.links.iter().map(|(k, l)| (k, &l.parts)));
            for (k, l) in owned {
                l.iter().filter(|p| !p.users).for_each(|p| drop(p.part.map(|id| names.insert(id, format!("{k} {:?} {}", p.job, p.key)))));
            }
        }
        s.design().parts.iter().map(|p| (names.remove(&p.id).unwrap_or_else(|| format!("part {}", p.id)), p.clone())).collect()
    };
    let (was, now) = (named(a), named(b));
    let only = |x: &std::collections::BTreeMap<String, Arc<Part>>, y: &std::collections::BTreeMap<String, Arc<Part>>| -> Vec<String> { x.iter().filter(|(k, _)| !y.contains_key(*k)).map(|(k, p)| format!("{k} ({})", part_type_name(p.ty))).collect() };
    let (gone, new) = (only(&was, &now), only(&now, &was));
    if !gone.is_empty() || !new.is_empty() || a.design().parts.len() != b.design().parts.len() {
        return Some(format!("{} parts were {}: {gone:?} are gone and {new:?} are new", b.design().parts.len(), a.design().parts.len()));
    }
    for (name, p) in &was {
        let Some(q) = now.get(name) else { continue };
        let points = |p: &Part| -> Vec<Vec3> { p.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).chain(path_ends(p).into_iter().flatten().copied()).collect() };
        let (x, y) = (points(p), points(q));
        if x.len() != y.len() {
            // A hole closed and cut again may cut the wall round it into other triangles, but never into more: a part that gains some at
            // every move is a fault. The shape has to be the same.
            if y.len() < x.len() && same_shape(p, q) {
                continue;
            }
            return Some(format!("{name} ({}) has {} corners, not {}", part_type_name(p.ty), y.len(), x.len()));
        }
        let off = x.iter().zip(&y).flat_map(|(u, v)| (0..3).map(move |k| (u[k] - v[k]).abs())).fold(0.0, f64::max);
        if off > 1e-9 {
            return Some(format!("{name} ({}) is {off:e} ft off", part_type_name(p.ty)));
        }
    }
    None
}
