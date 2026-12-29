// SPDX-License-Identifier: MIT
//! Platforms: floors with a gravity of their own that stand in a room, whichever way that room's own down is, or in one where people float.
//!
//! A platform is an ordinary room with a mark in its record, and all that a room's hands do works on it by its key. The room it stands in names it in `inside`, and that alone links the
//! two. What one sees of it goes from its floor up to the top of its room, so that what stands on it is found by it; its walked space is as high as its gravity (`Reach`).
//!
//! `settle` works a platform out from the room as it is, first of all that is made again: the height of both spaces, and the outline of a Whole Floor. The slab, its cut out of the room
//! and its space next to the room's are made from that (make.rs, inside.rs).
//!
//! **The two spaces** (`Deck`). A platform's own is its outline from its floor to where its gravity ends, as far as the room goes, less the places of the platforms over it. Its place in the
//! room is `PATCH_OVERLAP_FT` smaller at the sides and the top, so that people step from one to the other, and reaches a slab's thickness under the floor, so that nobody comes through it from
//! below. A side near the room's wall goes on to it in both, and the slab with it: else a sliver of the room would be left behind the platform. A hull's bottom that rises gently from the side is no
//! wall (`goes_on`): the room goes on over it. Where every side ends at a wall and the outline holds all of the room at the floor's height, the place is a layer right through the room
//! (`right_through`). A hull keeps people off by the room's distance, and on a platform that lies lower than that one stands on the slab all the same (`down_to_floor`). A side somebody holds is no
//! other here: what holds people there is its barrier (edges.rs). Of two platforms side by side at one height one goes on into the other where they touch, with nothing of the room between them. Where the wall leans
//! outward the platform's space goes straight up from its foot (`straight_up`), and its place in the room still goes on to the wall. One on which nobody can stand anywhere in the room is out of it
//! (`Deck::out`): it has no space, no place in the room and no slab, whatever its record says, until it is in the room again.
//!
//! **Its light** is its room's, and so is the group of its parts, as long as nobody gave it one of its own (`follow_light`). To the game a room is what has one group: its light and air, what people see
//! its place called, whether a berth is in reach, and how many rooms a ship has (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:14099-14121, 14453-14466, 1633-1641;
//! src/lib/data/designs/auscreport.cpp:1131-1135, 1659-1660). Its slab is a Mesh then, since the game draws all Meshes of a group once more with each Room part of it (dasc.cpp:3543-3561). With a light of
//! its own it has a group of its own, as a light area has, and its slab is a Room part.
//!
//! **In the record** its keys stand beside a room's own fields (`extra`), where a version that doesn't know them keeps them: `platform: { gravity: 'jump-out' | 'full' | <feet>, whole?: true }`,
//! `heldEdges: ['p1.2']`, the edges somebody asked to be held where a platform would leave them open, and `lightFollows: true` while nobody gave it a light of its own. `openEdges` is the
//! record's own. The group in its light area is the one its parts have, its room's or its own.

use super::contents::{room_contents, Why};
use super::copies::{leave, sets_in};
use super::costs::PATCH_OVERLAP_FT;
use super::cuts::whole_kept;
use super::edges::has_hull;
use super::extent::{is_filled, meets, refuse, space_corners, walked_bounds, walked_space};
use super::given::RoomRef;
use super::gravity::MIDDLE_FROM_FT;
use super::inside::{gives_way, made_as, rooms_within, shells_now, whole_space, Place, TRIES};
use super::kept::{MeshKept, Print, PrintKept};
use super::looks::in_group;
use super::make::{down_is_straight, free_group, Remake};
use super::moves::listed;
use super::open_ends::share_mouths;
use super::openings::{cut_openings, openings_of, Opening};
use super::players::{middle_ft, JUMP_OUT_FT};
use super::room_hull::{at_hull, RoomHull};
use super::runs::run_shells;
use super::shape::{ceiling_at, long, pieces_of, shells_of, straight_outline, walked_shells, Shell, ShellOptions, MIDDLE_FT, ROUND_WALL_FT};
use super::slabs::{lowered_tops, SHARED_FT};
use super::solid::{inside as in_loops, loops_of, Build, Flat, Solid};
use super::split::bodies;
use super::surfaces::{cut_to_hull, hull_round, plain_surfaces, surfaces_from, HullRound, Surfaces};
use super::theirs::{users_walked, users_walked_in};
use super::twins::clause;
use super::winding::Winding;
use super::work::Work;
use crate::build::hull::boolean::{boolean_faces_unless_thin, BooleanMode, BooleanOptions};
use crate::build::path_frames::col;
use crate::build::room_owned::WantedPart;
use crate::build::rooms::{group_units, num_setting};
use crate::companion::room_look::with_key;
use crate::companion::{Ceiling, Companion, Corner, DesignState, DoorsAre, Extra, GearIs, GravityDown, LightArea, OwnedJob, Piece, RoomRecord, RoomSurfaces, RoomsEntry, Slope, Space, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::BARRIER;
use crate::format::parts::PartId;
use crate::geometry::movement::path_blocked;
use crate::geometry::rasterise::mesh_tris;
use crate::geometry::state::flight_state;
use crate::geometry::voids::{void_containing, VoidKind};
use crate::js::jsmath::hypot2;
use crate::js::json::{string_value, Map};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::model::args::FromValue;
use crate::model::edit::State;
use crate::model::mat4::{apply_point, apply_vector, invert_affine, multiply, translation, Mat4};
use crate::model::state_parts::G_ARTIFICIAL;
use crate::model::transform::transform_faces;
use crate::vec3::{area_twice, box_of, dot, Vec2, Vec3};
use crate::wire::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

const PLATFORM: &str = "platform";
const HELD_EDGES: &str = "heldEdges";
/// The key of a platform's record that says it has the light of its room, whatever that is.
pub(super) const LIGHT_FOLLOWS: &str = "lightFollows";

/// Whether a room is a platform with the light and the group of the room it stands in.
pub(super) fn light_follows(r: &RoomRecord) -> bool {
    r.extra.as_ref().is_some_and(|x| x.get(LIGHT_FOLLOWS).is_some())
}

/// How high over a platform its gravity goes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Reach {
    /// As high that a jump of the ship's largest player leaves it.
    JumpOut,
    /// Up to the top of its room.
    Full,
    Feet(f64),
}

fn reach_in(v: &Value) -> Option<Reach> {
    match v {
        Value::Str(s) if s == "jump-out" => Some(Reach::JumpOut),
        Value::Str(s) if s == "full" => Some(Reach::Full),
        Value::Num(x) if x.is_finite() && *x > 0.0 => Some(Reach::Feet(*x)),
        _ => None,
    }
}

fn reach_value(r: Reach) -> Value {
    match r {
        Reach::JumpOut => Value::Str("jump-out".to_owned()),
        Reach::Full => Value::Str("full".to_owned()),
        Reach::Feet(x) => Value::Num(x),
    }
}

impl FromValue for Reach {
    fn from_value(v: &Value, place: &str) -> Result<Reach, SohError> {
        reach_in(v).ok_or_else(|| crate::api::plain::must_be(place, "'jump-out', 'full' or a height over 0, in feet"))
    }
}

/// What makes a room a platform.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Platform {
    pub reach: Reach,
    /// It goes from wall to wall of its room and follows them.
    pub whole: bool,
}

bag! {
    /// `makeRoom` with `platform`: the room is one that stands in `room`.
    pub struct PlatformOpts {
        needs { room: RoomRef = "in" }
        may {
            /// Left out: Jump Out.
            gravity_height: Reach = "gravityHeight",
            /// From wall to wall, at the height of the shape's frame; what the shape's outline is doesn't matter then.
            whole: bool = "whole",
            /// A joint of the room that opens onto the platform from now on.
            joint: Text = "joint",
            /// The walked parts of the room that the user made are made again by Drydock, cut round the platform: the user's yes.
            walked_too: bool = "walkedToo",
        }
    }
}

// ------------------------------------------------------------------ the record

/// None for a room that isn't one, and for a mark that can't be read, which stays as it is.
pub fn platform_of(r: &RoomRecord) -> Option<Platform> {
    platform_in(&r.extra)
}

fn platform_in(extra: &Extra) -> Option<Platform> {
    let Some(Value::Obj(m)) = extra.as_ref()?.get(PLATFORM) else { return None };
    Some(Platform { reach: reach_in(m.get("gravity")?)?, whole: m.get("whole") == Some(&Value::Bool(true)) })
}

/// What a record holds beside its fields with this mark, or without one. What a later version put into the mark stays in it.
pub fn with_platform(extra: Extra, p: Option<&Platform>) -> Extra {
    let value = p.map(|p| {
        let mut m = Map::new();
        if let Some(Value::Obj(old)) = extra.as_ref().and_then(|x| x.get(PLATFORM)) {
            old.iter().filter(|(k, _)| k.as_str() != Some("whole")).for_each(|(k, v)| drop(m.insert_key(k.clone(), v.clone())));
        }
        m.insert("gravity".to_owned(), reach_value(p.reach));
        if p.whole {
            m.insert("whole".to_owned(), Value::Bool(true));
        }
        Value::Obj(m)
    });
    with_key(extra, PLATFORM, value)
}

/// The edges that are held although nobody would fall there.
pub fn held_edges(r: &RoomRecord) -> Vec<Text> {
    held_in(&r.extra)
}

fn held_in(extra: &Extra) -> Vec<Text> {
    match extra.as_ref().and_then(|x| x.get(HELD_EDGES)) {
        Some(Value::List(l)) => l.iter().filter_map(|v| Text::from_value(v, HELD_EDGES).ok()).collect(),
        _ => vec![],
    }
}

/// What a record holds beside its fields with these edges held; without the key when there are none.
pub fn with_held_edges(extra: Extra, edges: &[Text]) -> Extra {
    let value = (!edges.is_empty()).then(|| Value::List(edges.iter().map(|k| string_value(&k.to_units())).collect()));
    with_key(extra, HELD_EDGES, value)
}

/// After the room was scaled by `s`, or mirrored, which gives its sides other names: a height in feet goes along, and the held edges stay the ones they were.
pub(crate) fn extra_changed(extra: Extra, s: f64, name: &dyn Fn(&Text) -> Text) -> Extra {
    let held = held_in(&extra);
    let extra = if held.is_empty() { extra } else { with_held_edges(extra, &held.iter().map(name).collect::<Vec<_>>()) };
    match platform_in(&extra) {
        Some(Platform { reach: Reach::Feet(x), whole }) if s != 1.0 => with_platform(extra, Some(&Platform { reach: Reach::Feet(x * s), whole })),
        _ => extra,
    }
}

/// A record without what its room gives a platform (`settle`): how high its two spaces go, and the outline of a Whole Floor. So two platforms are told to be alike in rooms of unlike height.
/// Of any other room it is the record itself.
pub(super) fn apart_from_room(r: &RoomRecord) -> Cow<'_, RoomRecord> {
    let (Some(p), Some(piece)) = (platform_of(r), piece_of(r)) else { return Cow::Borrowed(r) };
    let mut piece = Piece { ceiling: Ceiling::Slope(Slope { z: piece.floor.z + 1.0, x: 0.0, y: 0.0 }), ..piece.clone() };
    if p.whole {
        // Its middle is all that is its own.
        piece.outline = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|at| Corner { at, bulge: None }).to_vec();
    }
    Cow::Owned(RoomRecord { seen: Space::Pieces(vec![piece]), walked: Walked::Seen, ..r.clone() })
}

/// The room a platform stands in: the one that names it.
pub fn host_of(e: &RoomsEntry, key: &Text) -> Option<Text> {
    platform_of(e.rooms.get(key)?)?;
    e.rooms.iter().find(|(_, r)| r.inside.contains(key)).map(|(k, _)| k.clone())
}

/// The platforms that stand in a room, in its record's order.
pub fn platforms_in(e: &RoomsEntry, host: &Text) -> Vec<Text> {
    let Some(r) = e.rooms.get(host) else { return vec![] };
    r.inside.iter().filter(|k| e.rooms.get(k).is_some_and(|r| platform_of(r).is_some())).cloned().collect()
}

/// How high its gravity goes, in feet; None up to the top of its room.
pub fn height_ft(c: &Companion, p: &Platform) -> Option<f64> {
    match p.reach {
        Reach::JumpOut => Some(middle_ft(c) + JUMP_OUT_FT),
        Reach::Full => None,
        Reach::Feet(x) => Some(x),
    }
}

// ------------------------------------------------------------------ the space and the slab

/// How thick a platform is.
pub(super) const SLAB_FT: f64 = 1.0;
/// A side this near to its room's wall goes on to it.
const NEAR_WALL_FT: f64 = 1.0;
/// The most a side goes on, where the wall falls back higher up.
const MOST_ON_FT: f64 = 12.0;
/// How far past the wall a side that goes on to it ends.
const PAST_WALL_FT: f64 = 0.6;
/// How far a platform's space goes on into that of another one beside it, at its height: past the place both leave in the room, so that no film of the room stands between them.
const BESIDE_FT: f64 = 0.055;
/// How near a corner of an outline may be to the line past it, to be left out of a Whole Floor's.
const OUTLINE_FT: f64 = 0.02;
/// How much smaller than a platform's space its place in the room is at the sides and the top: what is tried where a cut would leave two faces a hair apart.
pub(super) const LESS_FT: [f64; TRIES] = [PATCH_OVERLAP_FT, 0.045, 0.055, 0.04];
/// Two heights or places of the record that are this near are one.
const SAME_FT: f64 = 1e-4;
/// What a mesh is of, for a refusal.
const SPACE: &str = "the walkable space of the platform";
/// So high over a platform it is asked whether its room holds a place on it, as `is_out` has it: right over it, or what it may be sunk into the room's own floor.
const ON_IT_FT: [f64; 2] = [0.1, 0.9 * NEAR_WALL_FT];
/// Two ups are one within this cosine, some 2.5 degrees.
const ONE_UP: f64 = 0.999;

/// Whether somebody floats at this place of the ship: it is in a walked space without gravity.
pub fn floats_at(d: &Arc<Design>, at: &Vec3) -> Result<bool, SohError> {
    let on = void_containing(d, at, flight_state(), Some(&[VoidKind::Room]), None)?;
    Ok(on.is_some_and(|v| num_setting(&v, "gravity").is_some_and(|g| g != f64::from(G_ARTIFICIAL))))
}

/// The one level piece a platform is drawn as.
fn piece_of(r: &RoomRecord) -> Option<&Piece> {
    match pieces_of(&r.seen) {
        [one] if one.floor.x == 0.0 && one.floor.y == 0.0 => Some(one),
        _ => None,
    }
}

/// Refuses a shape that no platform can have.
pub(super) fn check_outline(seen: &Space) -> Result<(), SohError> {
    match seen {
        Space::Pieces(l) if matches!(&l[..], [p] if p.floor.x == 0.0 && p.floor.y == 0.0) => Ok(()),
        _ => refuse("a platform is one level outline: a box, or drawn by its corners. To tilt it, turn it"),
    }
}

/// Refuses a walkable space of its own for a platform, or none: people walk on all of it, and `fitted` would write that again at once.
pub(super) fn check_no_walk(walked: Option<&Walked>, seen: &Space) -> Result<(), SohError> {
    let corners = |s: &Space| -> Vec<Vec2> { pieces_of(s).iter().flat_map(|p| p.outline.iter().map(|c| c.at)).collect() };
    let alike = |s: &Space| {
        let (a, b) = (corners(s), corners(seen));
        a.len() == b.len() && a.iter().zip(&b).all(|(p, q)| (0..2).all(|k| (p[k] - q[k]).abs() < SAME_FT))
    };
    match walked {
        None | Some(Walked::Seen) => Ok(()),
        Some(Walked::Space(s)) if alike(s) => Ok(()),
        _ => refuse("people walk on all of a platform, as high up as its gravity goes, so it has no other walkable space. Change its outline or its Gravity Height, or delete it"),
    }
}

/// Refuses a room that no platform can stand in.
pub(super) fn check_host(h: &RoomRecord) -> Result<(), SohError> {
    match walked_space(h) {
        None => refuse(format!("nobody can walk in {}, so a platform there is of no use to anybody", h.name)),
        Some(Space::Parts(_) | Space::Hull { .. }) => refuse(format!("the walkable space of {} is a model of your own, so no platform can be cut out of it. Draw where people can be there first", h.name)),
        _ => Ok(()),
    }
}

/// A platform with its room round it, in a frame of its own: its floor at z 0, up out of it.
struct Deck {
    /// To the ship.
    frame: Mat4,
    /// Counterclockwise from above, curves cut into straight stretches, and the side of the outline each stretch is of.
    ring: Vec<Vec2>,
    of: Vec<u32>,
    /// How far each stretch goes on to its room's wall, for the space and for the slab; 0 where it ends in the room.
    on: Arc<Vec<[f64; 2]>>,
    /// For each side along which an earlier platform's side lies at its height: how far out of it that one is, next to nothing. None for any other side.
    beside: Vec<Option<f64>>,
    /// Where its gravity ends, and the top of its room. Past that top the room's own ends it.
    top: f64,
    lid: f64,
    /// How far down its place in the room goes.
    under: f64,
    /// Where people can be in the room, whole; nothing where that isn't known without the parts there are, out of which the platforms are cut already.
    round: Vec<Solid>,
    /// How far a hull keeps people in the room off, which it doesn't do on a platform; 0 in a room that has a floor of its own.
    off: f64,
    /// Nobody can stand on it anywhere in its room.
    out: bool,
    /// All of this as one number, wherever the two stand; 0 where the room round it isn't known.
    print: u64,
}

impl Deck {
    /// Whether it goes right through its room: each side ends at a wall, and its outline holds all of the room at the height of its floor. Of a room that it stands beside, or lies under, it holds
    /// nothing there, or a part.
    fn right_through(&self) -> Result<bool, SohError> {
        if self.round.is_empty() || self.on.iter().any(|x| x[0] < PAST_WALL_FT) {
            return Ok(false);
        }
        let wide = widened(&self.ring, &vec![NEAR_WALL_FT + OUTLINE_FT; self.ring.len()]);
        let mut some = false;
        for s in &self.round {
            for p in s.section(&[0.0, 0.0, 1.0], 0.1)?.iter().flatten() {
                if !in_ring(&wide, &[p[0], p[1]]) {
                    return Ok(false);
                }
                some = true;
            }
        }
        Ok(some)
    }

    fn holds(&self, p: &Vec3) -> bool {
        self.round.iter().any(|s| s.holds(p))
    }

    /// Whether somebody could stand at a place of the floor if that were so much higher.
    fn stood_on(&self, p: &Vec2, higher: f64) -> bool {
        ON_IT_FT.iter().any(|up| self.holds(&[p[0], p[1], higher + up]))
    }

    /// Places well inside the outline: its middle and toward each corner, those that lie in it.
    fn places(&self) -> Vec<Vec2> {
        places_in(&self.ring)
    }

    /// Its `print`, with the room it stands in and that one's frame.
    fn printed(&self, round: &Round, room: &Mat4) -> Result<u64, SohError> {
        let mut print = Print::new();
        [round.print >> 32, round.print & 0xffff_ffff].iter().for_each(|x| print.put(*x as f64));
        multiply(&invert_affine(room)?, &self.frame).as_chunks::<4>().0.iter().for_each(|r| { print.near(&[r[0], r[1], r[2]]); print.near(&[r[3], self.top, self.lid]) });
        print.put(self.off);
        self.ring.iter().zip(self.on.iter().map(|x| x[0]).chain(std::iter::repeat(0.0))).for_each(|(p, on)| print.near(&[p[0], p[1], on]));
        Ok(print.0)
    }

    /// Its outline as far as its space goes.
    fn wide(&self) -> Vec<Vec2> {
        self.wider(0.0)
    }

    /// The same, farther beyond the walls it goes on to.
    fn wider(&self, ft: f64) -> Vec<Vec2> {
        self.out_by(&self.on.iter().map(|x| if x[0] > 0.0 { x[0] + ft } else { 0.0 }).collect::<Vec<_>>())
    }

    /// Its outline with the sides moved outward. The space and its place in the room get their steps at the same corners, or one would go on where the other ends.
    fn out_by(&self, by: &[f64]) -> Vec<Vec2> {
        stepped(&self.ring, by, &steps(&self.ring, &self.on.iter().map(|x| x[0]).collect::<Vec<_>>()))
    }

    /// The platform's own space, in its frame, before the places of others are cut out of it.
    fn space(&self) -> Result<Vec<Arc<Mesh>>, SohError> {
        if self.out {
            return Ok(vec![]);
        }
        if self.round.is_empty() {
            return Ok(vec![column(&self.ring, 0.0, self.top.min(self.lid))?.mesh(SPACE)?]);
        }
        /// How much farther beyond the walls its sides go when it can't be cut out of the room as it is: nobody gets there.
        const WIDER_FT: [f64; 3] = [0.07, 0.13, 0.31];
        let (places, through) = (self.places(), self.right_through()?);
        let mut out = vec![];
        for s in &self.round {
            // The record's height may be a hair under the room's own, and a cut there would leave a film.
            let mut s = s.clip(&[0.0, 0.0, 1.0], self.top.min(self.lid + 2.0 * SAME_FT))?.clip(&[0.0, 0.0, -1.0], 0.0)?;
            if !(through && bodies(&s).len() == 1) {
                let fitted = |ft: f64| within(s.clone(), &self.wider(ft));
                s = fitted(0.0).or_else(|why| WIDER_FT.iter().find_map(|ft| fitted(*ft).ok()).ok_or(why))?;
            }
            // What the room has beyond a wall at the platform's height is no part of it.
            let all = bodies(&s);
            let on_it = |b: &Solid| places.iter().any(|p| b.holds(&[p[0], p[1], 0.05]));
            let some = all.iter().any(on_it);
            for b in all.iter().filter(|b| !some || on_it(b)) {
                for s in down_to_floor(b, self.off)? {
                    out.push(s.mesh(SPACE)?);
                }
            }
        }
        Ok(out)
    }

    /// The place it takes in its room, in its frame, a little other at each try. One that goes right through its room takes a layer of it instead.
    fn place(&self, i: usize) -> Result<Solid, SohError> {
        let less = LESS_FT[i];
        // Beside an earlier platform it begins in the very plane in which that one's place ends. A hair of overlap would leave a step as thin as that where one of the two is longer, and no cut can make it.
        let by: Vec<f64> = self.on.iter().zip(&self.beside).map(|(on, beside)| beside.map_or(if on[0] > 0.0 { on[0] + 0.01 * i as f64 } else { -less }, |ft| ft + less)).collect();
        let top = if self.top > self.lid { self.top } else { self.top - less };
        column(&self.out_by(&by), -self.under - 0.01 * i as f64, top)
    }
}

/// The place a platform takes in the frame `to` leads to from the ship, and its own column there, to tell whether it shares any of a space. `under`: another platform of the room, out of whose space
/// it is cut. One it stands over has nothing over it either: that is the room's (`rooms_again`).
pub(super) fn place_of(w: &Work, key: &Text, to: &Mat4, under: Option<&Mat4>) -> Result<Option<(Arc<Mesh>, Place)>, SohError> {
    let Some(mut d) = deck(w, key)?.filter(|d| !d.out) else { return Ok(None) };
    if under.is_some_and(|f| dot(&col(f, 2), &col(&d.frame, 2)) > ONE_UP) {
        d.top = d.lid + 1.0;
    }
    let m = multiply(to, &d.frame);
    let column = transform_faces(&d.place(0)?.mesh("the place of the platform")?, &m)?;
    // A layer has none of the many sides that a Whole Floor's outline has, and needs no solids' cut. Not where the room has another part at that height, which isn't the platform's.
    let one = || -> Result<bool, SohError> { Ok(d.round.iter().map(|s| Ok(bodies(&s.clip(&[0.0, 0.0, 1.0], d.top)?.clip(&[0.0, 0.0, -1.0], d.under)?).len())).sum::<Result<usize, SohError>>()? <= 1) };
    if d.right_through()? && one()? {
        let up = apply_vector(&m, &[0.0, 0.0, 1.0]);
        let o = dot(&up, &col(&m, 3));
        let to = if d.top > d.lid { d.lid + 1.0 } else { d.top - PATCH_OVERLAP_FT };
        return Ok(Some((column, Place::Layer { up, from: o - d.under, to: o + to })));
    }
    let hole = move |i: usize| transform_faces(&d.place(i).ok()?.mesh("the place of the platform").ok()?, &m).ok();
    Ok(Some((column, Place::Solid(Box::new(hole)))))
}

/// The platform's own space, in the room's frame; None for a room that isn't one, or that stands in no room any more.
pub(super) fn space_of(w: &Work, key: &Text) -> Result<Option<Vec<Arc<Mesh>>>, SohError> {
    let Some(d) = deck(w, key)? else { return Ok(None) };
    static SPACES: PrintKept<Arc<Vec<Arc<Mesh>>>> = PrintKept::new(256);
    let r = w.room(key)?;
    let to = multiply(&invert_affine(&r.frame)?, &d.frame);
    let space = if d.print == 0 { d.space().map(Arc::new) } else { SPACES.get_or(d.print, || Ok(Arc::new(d.space()?))) };
    // What is wrong with some solid on the way there tells nobody anything they could mend.
    let Ok(space) = space else {
        let host = host_of(&w.rooms(), key).and_then(|h| w.room(&h).ok()).map_or_else(|| "its room".to_owned(), |h| h.name.to_string());
        let at = col(&d.frame, 3);
        return refuse(format!("the outline of {} at ({:.1}, {:.1}, {:.1}) ft can't be fitted to the walls of {host}. Move it a little, or make it a little larger or smaller", r.name, at[0], at[1], at[2]));
    };
    Ok(Some(space.iter().map(|m| transform_faces(m, &to)).collect::<Result<_, _>>()?))
}

// ------------------------------------------------------------------ outlines

fn turn(a: &Vec2, b: &Vec2, c: &Vec2) -> f64 {
    (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
}

/// Out of an outline that runs counterclockwise, square to a side of it.
fn outward(a: &Vec2, b: &Vec2) -> Option<Vec2> {
    let l = hypot2(b[0] - a[0], b[1] - a[1]);
    (l > 1e-6).then(|| [(b[1] - a[1]) / l, (a[0] - b[0]) / l])
}

/// `Deck::places` of an outline.
fn places_in(ring: &[Vec2]) -> Vec<Vec2> {
    let n = ring.len() as f64;
    let mid = [0, 1].map(|k| ring.iter().map(|p| p[k]).sum::<f64>() / n);
    let some = ring.iter().step_by(ring.len().div_ceil(12)).map(|p| [0, 1].map(|k| mid[k] + (p[k] - mid[k]) * 0.75));
    std::iter::once(mid).chain(some).filter(|p| in_ring(ring, p)).collect()
}

fn in_ring(ring: &[Vec2], p: &Vec2) -> bool {
    let n = ring.len() as u32;
    in_loops(p, ring, &(0..n).map(|i| [i, (i + 1) % n]).collect::<Vec<_>>())
}

/// An outline with each side moved outward by its own amount, in where that is under 0. It crosses itself nowhere.
fn widened(ring: &[Vec2], by: &[f64]) -> Vec<Vec2> {
    stepped(ring, by, &steps(ring, by))
}

/// The same with a step at these corners.
fn stepped(ring: &[Vec2], by: &[f64], step: &[bool]) -> Vec<Vec2> {
    uncrossed(moved_out(ring, by, step))
}

/// The corners at which an outline gets a step when its sides are moved outward: none, unless it would cross itself without. Where two sides that hardly bend go by unlike amounts, the corner between them
/// slides along the wall by several times the difference, past the far end of a short side.
fn steps(ring: &[Vec2], by: &[f64]) -> Vec<bool> {
    /// More of a side than this isn't taken by a corner.
    const MOST_OF_SIDE: f64 = 0.4;
    let n = ring.len();
    let none = vec![false; n];
    if crossing(&moved_out(ring, by, &none)).is_none() {
        return none;
    }
    let takes_much = |i: usize| -> bool {
        let (o, p, q) = (&ring[(i + n - 1) % n], &ring[i], &ring[(i + 1) % n]);
        let (Some(u), Some(v)) = (outward(o, p), outward(p, q)) else { return false };
        let (a, b, det) = (by[(i + n - 1) % n], by[i], u[0] * v[1] - u[1] * v[0]);
        if u[0] * v[0] + u[1] * v[1] <= 0.0 || (a - b).abs() < 1e-3 || det.abs() < 1e-6 {
            return false;
        }
        let x = [(a * v[1] - b * u[1]) / det, (b * u[0] - a * v[0]) / det];
        let back = (x[0] * u[1] - x[1] * u[0]) / hypot2(p[0] - o[0], p[1] - o[1]);
        let on = (x[1] * v[0] - x[0] * v[1]) / hypot2(q[0] - p[0], q[1] - p[1]);
        back.max(on) > MOST_OF_SIDE
    };
    (0..n).map(takes_much).collect()
}

/// The first two sides of an outline that cross, and where.
fn crossing(ring: &[Vec2]) -> Option<(usize, usize, Vec2)> {
    let n = ring.len();
    let side = |a: &Vec2, b: &Vec2, p: &Vec2| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    (0..n).flat_map(|i| (i + 2..n).map(move |j| (i, j))).filter(|(i, j)| (j + 1) % n != *i).find_map(|(i, j)| {
        let (a, b, c, d) = (&ring[i], &ring[i + 1], &ring[j], &ring[(j + 1) % n]);
        let (p, q) = (side(a, b, c), side(a, b, d));
        (p * q < 0.0 && side(c, d, a) * side(c, d, b) < 0.0).then(|| (i, j, [0, 1].map(|k| c[k] + (d[k] - c[k]) * p / (p - q))))
    })
}

/// An outline without its loops: cut off where it crosses itself, the larger piece kept.
fn uncrossed(mut ring: Vec<Vec2>) -> Vec<Vec2> {
    for _ in 0..ring.len() {
        let Some((i, j, at)) = crossing(&ring) else { break };
        let one: Vec<Vec2> = std::iter::once(at).chain(ring[i + 1..=j].iter().copied()).collect();
        let other: Vec<Vec2> = std::iter::once(at).chain(ring[j + 1..].iter().chain(&ring[..=i]).copied()).collect();
        ring = if area_twice(&one) > area_twice(&other) { one } else { other };
    }
    ring
}

fn moved_out(ring: &[Vec2], by: &[f64], step: &[bool]) -> Vec<Vec2> {
    let n = ring.len();
    let mut out = vec![];
    for i in 0..n {
        let (j, p) = ((i + n - 1) % n, &ring[i]);
        let (Some(u), Some(v)) = (outward(&ring[j], p), outward(p, &ring[(i + 1) % n])) else { continue };
        let (a, b) = (by[j], by[i]);
        let det = u[0] * v[1] - u[1] * v[0];
        if step[i] || det.abs() < 0.05 && u[0] * v[0] + u[1] * v[1] > 0.0 {
            // Nearly one line: a step in it where the two go by unlike amounts.
            out.push([p[0] + u[0] * a, p[1] + u[1] * a]);
            if (a - b).abs() > 1e-3 {
                out.push([p[0] + v[0] * b, p[1] + v[1] * b]);
            }
            continue;
        }
        let det = if det.abs() < 1e-6 { 1e-6 } else { det };
        let x = [(a * v[1] - b * u[1]) / det, (b * u[0] - a * v[0]) / det];
        // A sharp corner would go out by any length.
        let (far, most) = (hypot2(x[0], x[1]), 4.0 * a.abs().max(b.abs()));
        let k = if far > most { most / far } else { 1.0 };
        out.push([p[0] + x[0] * k, p[1] + x[1] * k]);
    }
    out
}

/// What is over an outline, between two heights.
fn column(ring: &[Vec2], from: f64, to: f64) -> Result<Solid, SohError> {
    let at = |z: f64| -> Vec<Vec3> { ring.iter().map(|p| [p[0], p[1], z]).collect() };
    let (low, high) = (at(from), at(to));
    let mut b = Build::default();
    b.add_outline(&high)?;
    b.add_outline(&low.iter().rev().copied().collect::<Vec<_>>())?;
    for i in 0..ring.len() {
        let j = (i + 1) % ring.len();
        b.add(&[low[i], low[j], high[j], high[i]]);
    }
    Ok(b.done())
}

/// Whether an outline that runs counterclockwise turns inward nowhere.
fn is_convex(ring: &[Vec2]) -> bool {
    let n = ring.len();
    (0..n).all(|i| turn(&ring[i], &ring[(i + 1) % n], &ring[(i + 2) % n]) >= -1e-9)
}

/// What of a solid lies over an outline, or under it.
fn within(s: Solid, ring: &[Vec2]) -> Result<Solid, SohError> {
    let n = ring.len();
    if is_convex(ring) {
        return over_convex(s, ring);
    }
    // An outline that turns inward somewhere is no matter of flat cuts.
    let Some(b) = box_of(s.corners()) else { return Ok(s) };
    let m = s.mesh(SPACE)?;
    let mut why = None;
    for by in [0.0, 0.01, -0.01, 0.02] {
        let c = column(&widened(ring, &vec![by; n]), b.min[2] - 1.0 - by, b.max[2] + 1.0 + by)?.mesh(SPACE)?;
        match boolean_faces_unless_thin(&m, &c, BooleanMode::Intersect, &BooleanOptions { new_faces: None, what: Some("can't fit the platform into its room".to_owned()) }) {
            Ok(r) => return Ok(Solid::of_mesh(&r.faces)),
            Err(e) => why = why.or(Some(e)),
        }
    }
    // A solid beside the outline is refused too, and there nothing of it is over it.
    for part in level_parts(ring)? {
        if !is_convex(&part) || !bodies(&over_convex(s.clone(), &part)?).is_empty() {
            return why.map_or_else(|| Ok(Solid::default()), Err);
        }
    }
    Ok(Solid::default())
}

fn over_convex(mut s: Solid, ring: &[Vec2]) -> Result<Solid, SohError> {
    for (i, a) in ring.iter().enumerate() {
        if let Some(n) = outward(a, &ring[(i + 1) % ring.len()]) {
            s = s.clip(&[n[0], n[1], 0.0], n[0] * a[0] + n[1] * a[1])?;
        }
    }
    Ok(s)
}

/// A body of a platform's space from the platform's own floor up. Over a hull's bottom the room begins as far over the hull as people are kept off it (`off`), so over a platform that lies lower than
/// that it began in the air, or stopped people in the middle of the slab. What is under it is moved down no farther than that, and so stays within the hull.
fn down_to_floor(b: &Solid, off: f64) -> Result<Vec<Solid>, SohError> {
    /// What faces down more than this is a floor, up to 45 degrees; the rest are walls.
    const FLOOR: f64 = 0.7;
    /// What is left of the space's height at least, to be moved down.
    const LEAST_FT: f64 = 0.3;
    let floors = b.faces.iter().filter(|f| f.n[2] < -FLOOR).flat_map(|f| f.ring.iter().map(|i| b.at[*i as usize][2]));
    let from = floors.fold(0.0, f64::max).min(off).min(b.corners().map(|p| p[2]).fold(0.0, f64::max) - LEAST_FT);
    if from < SAME_FT {
        return straight_up(b);
    }
    let by = |s: &Solid, z: f64| s.moved(&translation(&[0.0, 0.0, z]));
    Ok(straight_up(&by(&b.clip(&[0.0, 0.0, -1.0], -from)?, -from))?.iter().map(|s| with_foot(&by(s, from), from)).collect())
}

/// A solid whose flat underside at this height is brought down to 0, with upright sides.
fn with_foot(s: &Solid, from: f64) -> Solid {
    let at = |i: u32| s.at[i as usize];
    let down = |i: u32| [at(i)[0], at(i)[1], 0.0];
    let sides = |f: &Flat| (0..f.ring.len()).map(|i| (f.ring[i], f.ring[(i + 1) % f.ring.len()])).collect::<Vec<_>>();
    let (low, rest): (Vec<&Flat>, Vec<&Flat>) = s.faces.iter().partition(|f| f.n[2] < -0.9999 && f.ring.iter().all(|i| (at(*i)[2] - from).abs() < 1e-6));
    if low.is_empty() {
        return s.clone();
    }
    let all: HashSet<(u32, u32)> = low.iter().flat_map(|f| sides(f)).collect();
    let mut b = Build::default();
    rest.iter().for_each(|f| b.add(&f.ring.iter().map(|i| at(*i)).collect::<Vec<_>>()));
    for f in low {
        b.add(&f.ring.iter().map(|i| down(*i)).collect::<Vec<_>>());
        for (i, j) in sides(f).into_iter().filter(|e| !all.contains(&(e.1, e.0))) {
            b.add(&[down(j), down(i), at(i), at(j)]);
        }
    }
    b.done()
}

/// A body of a platform's space without what leans out over the rim of its floor. The game takes whatever face of a space is under somebody for their floor, however steep, so whoever walked up to
/// such a wall stepped up its foot, and out of a gravity that ends as low as a jump. The space goes straight up from the foot, and only from where nobody gets to on out to the wall, as that of a
/// room with gravity does (filled.rs `held_upright`), but here for every slope: there a floor may climb, here it is level.
fn straight_up(b: &Solid) -> Result<Vec<Solid>, SohError> {
    /// A side leaning less than this is upright.
    const LEAN: f64 = 0.005;
    /// A floor narrower than this is no place to stand, whatever is done.
    const LEAST_FT: f64 = 1.0;
    let on = |i: u32| b.at[i as usize][2].abs() < 1e-6;
    let sides = |f: &Flat| (0..f.ring.len()).map(|i| (f.ring[i], f.ring[(i + 1) % f.ring.len()])).collect::<Vec<_>>();
    let (floor, walls): (Vec<&Flat>, Vec<&Flat>) = b.faces.iter().partition(|f| f.n[2] < -0.9999 && f.ring.iter().all(|i| on(*i)));
    let leaning: HashSet<(u32, u32)> = walls.iter().filter(|f| f.n[2] < -LEAN).flat_map(|f| sides(f)).filter(|e| on(e.0) && on(e.1)).collect();
    if leaning.is_empty() {
        return Ok(vec![b.clone()]);
    }
    let all: HashSet<(u32, u32)> = floor.iter().flat_map(|f| sides(f)).collect();
    let mut rim: Vec<(u32, u32)> = all.iter().filter(|e| !all.contains(&(e.1, e.0))).copied().collect();
    rim.sort_unstable();
    let mut low: Vec<Solid> = vec![];
    // Each outline of the floor, counterclockwise from above. What is in a hole of it is no part of the space anyway.
    for mut l in loops_of(&b.at, &rim, &[0.0, 0.0, -1.0]) {
        l.reverse();
        let ring: Vec<Vec2> = l.iter().map(|i| [b.at[*i as usize][0], b.at[*i as usize][1]]).collect();
        if area_twice(&ring) <= 0.0 {
            continue;
        }
        let n = ring.len();
        let leans = |i: usize| leaning.contains(&(l[i], l[(i + 1) % n]));
        let mut s = b.clone();
        if is_convex(&ring) {
            for i in (0..n).filter(|i| leans(*i)) {
                if let Some(u) = outward(&ring[i], &ring[(i + 1) % n]) {
                    s = s.clip(&[u[0], u[1], 0.0], u[0] * ring[i][0] + u[1] * ring[i][1])?;
                }
            }
        } else {
            // Upright walls are gone past, or the cut would run along them. A shape that can't be cut keeps what it has: the platform is worth more than its rim.
            let by: Vec<f64> = (0..n).map(|i| if leans(i) { 0.0 } else { PAST_WALL_FT }).collect();
            s = within(s, &widened(&ring, &by)).unwrap_or_else(|_| b.clone());
        }
        low.extend(bodies(&s));
    }
    let wide = |s: &Solid| box_of(s.corners()).is_some_and(|x| (0..2).all(|k| x.max[k] - x.min[k] >= LEAST_FT));
    if !low.iter().any(wide) {
        return Ok(vec![b.clone()]);
    }
    let top = b.corners().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
    if top < MIDDLE_FROM_FT + MIDDLE_FT {
        return Ok(low);
    }
    // Two spaces of one gravity: it makes no difference which the game picks where they overlap.
    let mut out = low.iter().map(|s| s.clip(&[0.0, 0.0, 1.0], MIDDLE_FROM_FT)).collect::<Result<Vec<_>, _>>()?;
    out.extend(bodies(&b.clip(&[0.0, 0.0, -1.0], PATCH_OVERLAP_FT - MIDDLE_FROM_FT)?));
    Ok(out)
}

// ------------------------------------------------------------------ the room round it

/// Where people can be in a room, whole, in its frame. None where only the parts there are know it, since the platforms are cut out of those already.
fn room_whole(w: &Work, host: &Text) -> Result<Option<Vec<Arc<Mesh>>>, SohError> {
    let h = w.room(host)?;
    Ok(match walked_space(&h) {
        Some(Space::Body(_)) => Some(shells_of(&h)?.shells.into_iter().map(|s| s.faces).collect()),
        Some(Space::Fit { .. }) if !down_is_straight(&h) => None,
        Some(Space::Parts(_) | Space::Hull { .. }) | None => None,
        // Its hull part can't be filled any more, and it has the parts it had.
        Some(Space::Filled { .. }) if !super::inside::has_custom_walked(w, host, &h)? && super::filled::filled(w, &h)?.is_err() => None,
        Some(_) => Some(shells_now(w, host)?),
    })
}

/// A room all round its platforms.
struct Round {
    /// Where people can be in it, whole, in its frame (`room_whole`).
    within: Vec<Solid>,
    /// Its walls (`walls_of`), in the ship.
    walls: Vec<Arc<Mesh>>,
    /// All of it as one number, in its own frame.
    print: u64,
    /// The faces it was worked out from, so that no others get their address while this is kept.
    _of: Vec<Arc<Mesh>>,
}

/// The same for all the platforms of a room, which ask it many times each. A room from a hull part is kept: its hull may have many thousand faces, and to look at each of them again takes longer than
/// all the rest.
fn round_of(w: &Work, host: &Text) -> Result<Arc<Round>, SohError> {
    static ROUNDS: PrintKept<Arc<Round>> = PrintKept::new(16);
    let h = w.room(host)?;
    let mut of = vec![];
    let make = |of: Vec<Arc<Mesh>>| -> Result<Arc<Round>, SohError> {
        let within: Vec<Solid> = room_whole(w, host)?.iter().flatten().map(|m| Solid::of_mesh(m)).collect();
        let walls = walls_of(w, host)?;
        let to_room = invert_affine(&h.frame)?;
        let mut print = Print::new();
        within.iter().for_each(|s| { print.put(-1.0); s.corners().for_each(|p| print.near(p)) });
        walls.iter().for_each(|m| { print.put(-2.0); m.shape.pos.view().iter().for_each(|p| print.near(&apply_point(&to_room, p))) });
        Ok(Arc::new(Round { within, walls, print: print.0, _of: of }))
    };
    let Some(Space::Filled { of: ids, inset_ft }) = walked_space(&h) else { return make(of) };
    let mut under = Print::new();
    under.put(*inset_ft);
    under.put(super::players::size(w.companion()));
    h.frame.iter().for_each(|x| under.put(*x));
    under.put(f64::from(u8::from(super::filled::down_of(&h).is_some())));
    under.near(&super::filled::down_of(&h).unwrap_or_default());
    if let Space::Hull { at, .. } = &h.seen {
        under.near(at);
    }
    for id in ids {
        if let Some(m) = whole_kept(w, *id)? {
            under.put(Arc::as_ptr(&m) as usize as f64);
            of.push(m);
        }
    }
    ROUNDS.get_or(under.0, || make(of))
}

/// What one sees round a room: the closed shapes that its walls are, in the ship.
fn walls_of(w: &Work, host: &Text) -> Result<Vec<Arc<Mesh>>, SohError> {
    let h = w.room(host)?;
    let of_parts = |ids: &[PartId]| -> Result<Vec<Arc<Mesh>>, SohError> { ids.iter().filter_map(|id| whole_kept(w, *id).transpose()).collect() };
    let drawn = match (walked_space(&h), &h.seen) {
        (Some(Space::Filled { of, .. }), _) => return of_parts(of),
        (_, Space::Hull { ids, .. }) => return of_parts(ids),
        (_, Space::Pieces(l)) => walked_shells(l, &ShellOptions { set_in_ft: Some(0.0), under_ft: Some(0.0), ..ShellOptions::default() })?.shells.into_iter().map(|s| s.faces).collect(),
        (_, Space::Run(run)) => run_shells(run, 0.0)?.shells.into_iter().map(|s| s.faces).collect(),
        (_, Space::Body(b)) => vec![super::body_room::air_in(b)?],
        // A model: as far as people get.
        _ => room_whole(w, host)?.unwrap_or_default(),
    };
    drawn.iter().map(|m| transform_faces(m, &h.frame)).collect()
}

/// The same to ask whether a place is within them.
fn windings(walls: &[Arc<Mesh>]) -> Result<Vec<Arc<Winding>>, SohError> {
    static WALLS: MeshKept<Arc<Winding>> = MeshKept::new(256);
    walls.iter().map(|m| WALLS.get_or(m, 0, || Ok(Arc::new(Winding::new(mesh_tris(m).collect()))))).collect()
}

/// Whether a platform's gravity is one of its own: people float round it, or weigh another way.
fn own_gravity(h: &RoomRecord, r: &RoomRecord) -> bool {
    let down = |r: &RoomRecord| -> Option<Vec3> {
        let dir = match &r.gravity[..] {
            [] => [0.0, 0.0, -1.0],
            [g] if g.on => match &g.down {
                GravityDown::Flat { dir } => *dir,
                GravityDown::Floor => [0.0, 0.0, -1.0],
                _ => return None,
            },
            _ => return None,
        };
        Some(apply_vector(&r.frame, &dir))
    };
    match (down(h), down(r)) {
        (Some(a), Some(b)) => dot(&a, &b) < ONE_UP,
        _ => true,
    }
}

/// Everything about a platform that its record and its room say. None for a room that isn't one, stands in no room any more, or has a shape no platform has: it is made as any room then.
fn deck(w: &Work, key: &Text) -> Result<Option<Deck>, SohError> {
    let e = w.rooms();
    let Some(h) = Host::of(&e, key) else { return Ok(None) };
    let Some(mut d) = lone_deck(w, &h, &*w.room(key)?)? else { return Ok(None) };
    let round = round_of(w, &h.key)?;
    let seen_from = |d: &Deck| -> Result<Vec<Solid>, SohError> { let to = multiply(&invert_affine(&d.frame)?, &h.room.frame); Ok(round.within.iter().map(|s| s.moved(&to)).collect()) };
    d.round = seen_from(&d)?;
    d.off = kept_off(&h.room, &*w.room(key)?);
    d.out = is_out(&d)?;
    if d.out {
        return Ok(Some(d));
    }
    // The outlines of those beside it at its height that were there before it.
    let mut beside: Vec<Vec<Vec2>> = vec![];
    // Two that face each other meet halfway, the smaller one ending there and the larger one round it.
    for k in platforms_in(&e, &h.key).iter().filter(|k| *k != key) {
        let Some(mut o) = lone_deck(w, &h, &*w.room(&k)?)? else { continue };
        let meets = facing(&d, &o) && over_one_another(&d, &o)? && !smaller(&o, k, &d, key);
        let level = ups(&d, &o) > ONE_UP && between(&d, &o).abs() < OUTLINE_FT && made_as(k) < made_as(key);
        if !(meets || level) {
            continue;
        }
        o.round = seen_from(&o)?;
        if is_out(&o)? {
            continue;
        }
        if meets {
            let far = between(&d, &o);
            if d.top.min(d.lid) + o.top.min(o.lid) > far {
                d.top = d.top.min((far + PATCH_OVERLAP_FT) / 2.0);
            }
        }
        if level {
            beside.push(outline_in(&d, &o, &o.ring)?);
        }
    }
    d.on = goes_on(&round, &h.room.frame, &d)?;
    // Of two sides that lie along each other the later one's goes on, or the two would share more than they may. All of it does, past the end of a shorter one too, by less than anybody sees.
    if !beside.is_empty() {
        let mut on = (*d.on).clone();
        for (i, on) in on.iter_mut().enumerate().filter(|x| x.1[0] == 0.0) {
            if let Some(ft) = beside.iter().find_map(|ring| runs_along(&d.ring, i, ring)) {
                d.beside[i] = Some(ft);
                on[0] = (ft + BESIDE_FT).max(0.0);
            }
        }
        d.on = Arc::new(on);
    }
    // Too little room under it for anybody: its place goes on to what is there. Not where nobody knows what is there.
    if !d.round.is_empty() && !d.places().iter().any(|p| d.holds(&[p[0], p[1], -SLAB_FT - NEAR_WALL_FT])) {
        d.under = SLAB_FT + 2.0 * NEAR_WALL_FT;
    }
    d.print = if d.round.is_empty() { 0 } else { d.printed(&round, &h.room.frame)? };
    Ok(Some(d))
}

/// How far a hull keeps people in a room off, for a platform `r` in it: all round in one from a hull part, and in one shaped by its points where they float (body_room.rs `body_shells`). Nothing
/// where the room has the same down: people walk on from the platform there, and a floor lower than the room's would be a pit.
fn kept_off(h: &RoomRecord, r: &RoomRecord) -> f64 {
    if !own_gravity(h, r) {
        return 0.0;
    }
    match walked_space(h) {
        Some(Space::Filled { inset_ft, .. }) => *inset_ft,
        Some(Space::Body(_)) if !h.gravity.is_empty() && h.gravity.iter().all(|g| !g.on) => super::fit::FIT_DEFAULTS.inset_ft,
        _ => 0.0,
    }
}

/// Whether nobody can stand on a platform anywhere in its room: none of its floor is in it, nor what is a foot over it, as over one that is sunk into the room's own floor. One of which some is in the
/// room is a platform there, and one whose room isn't known may be.
fn is_out(d: &Deck) -> Result<bool, SohError> {
    if d.round.is_empty() || d.places().iter().any(|p| d.holds(&[p[0], p[1], 0.1])) {
        return Ok(false);
    }
    for s in &d.round {
        let near = s.clip(&[0.0, 0.0, 1.0], NEAR_WALL_FT)?.clip(&[0.0, 0.0, -1.0], 0.0)?;
        if near.is_empty() {
            continue;
        }
        for f in level_parts(&d.ring)? {
            if !bodies(&within(near.clone(), &f)?).is_empty() {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// An outline in parts that turn inward nowhere.
fn level_parts(ring: &[Vec2]) -> Result<Vec<Vec<Vec2>>, SohError> {
    if is_convex(ring) {
        return Ok(vec![ring.to_vec()]);
    }
    let s = column(ring, 0.0, 1.0)?;
    Ok(s.faces.iter().filter(|f| f.n[2] > 0.5).map(|f| f.ring.iter().map(|i| [s.at[*i as usize][0], s.at[*i as usize][1]]).collect()).collect())
}

/// The room a platform stands in.
struct Host {
    key: Text,
    room: Arc<RoomRecord>,
}

impl Host {
    /// None for a room that is no platform, and for one that stands on another platform: that one's room is the room of both.
    fn of(e: &RoomsEntry, key: &Text) -> Option<Host> {
        let key = host_of(e, key)?;
        let room = e.rooms.get(&key).filter(|h| platform_of(h).is_none())?.clone();
        Some(Host { key, room })
    }

    /// The corners of where people can be in the room, in its frame, which say how high they get there. `held`: where its tops are held down to for a room over it (slabs.rs).
    fn corners(&self, w: &Work, held: Option<f64>) -> Result<Vec<Vec3>, SohError> {
        let of = |l: &[Arc<Mesh>]| -> Vec<Vec3> { l.iter().flat_map(|m| m.shape.pos.view().iter().copied()).collect() };
        let round = round_of(w, &self.key)?;
        let mut all: Vec<Vec3> = round.within.iter().flat_map(|s| s.corners()).copied().collect();
        if held.is_some() && !all.is_empty() {
            if let Ok(s) = whole_space(w, &self.key, &self.room, held)? {
                all = of(&s.shells.into_iter().map(|s| s.faces).collect::<Vec<_>>());
            }
        }
        if all.is_empty() && matches!(walked_space(&self.room), Some(Space::Filled { .. })) {
            // One whose hull part can't be filled any more goes as high as the parts it still has.
            all = of(&shells_now(w, &self.key)?);
        }
        if all.is_empty() {
            // The ship's corners of what one sees of it, its parts' among them.
            let to_room = invert_affine(&self.room.frame)?;
            all = space_corners(Some(w.design()), &self.room.frame, &self.room.seen).iter().map(|p| apply_point(&to_room, p)).collect();
        }
        Ok(all)
    }

    /// How far over the floor of a frame people can be in the room at most, by its `corners`.
    fn lid(&self, corners: &[Vec3], frame: &Mat4) -> Result<f64, SohError> {
        let to = multiply(&invert_affine(frame)?, &self.room.frame);
        let top = corners.iter().map(|p| apply_point(&to, p)[2]).fold(f64::NEG_INFINITY, f64::max);
        Ok(if top.is_finite() { top.max(0.5) } else { MIDDLE_FT * 2.0 })
    }
}

/// The same without the room round it and what the platforms there have to do with it. Its room goes up as far as the record has it, which `settle` keeps up to date.
fn lone_deck(w: &Work, h: &Host, r: &RoomRecord) -> Result<Option<Deck>, SohError> {
    let (Some(p), Some(piece), Some((frame, ring, of))) = (platform_of(r), piece_of(r), floor_of(r)) else { return Ok(None) };
    let lid = (ceiling_at(piece, &ring[0]) - piece.floor.z).max(0.5);
    let asked = if own_gravity(&h.room, r) { height_ft(w.companion(), &p) } else { None };
    // What would be left over it is too low for anybody.
    let top = asked.filter(|x| *x < lid - NEAR_WALL_FT).unwrap_or(lid + 1.0);
    let (on, beside) = (Arc::new(vec![[0.0; 2]; ring.len()]), vec![None; ring.len()]);
    Ok(Some(Deck { frame, ring, of, on, beside, top, lid, under: SLAB_FT, round: vec![], off: 0.0, out: false, print: 0 }))
}

/// The floor of a platform as its record has it: its place in the ship, its outline counterclockwise from above with the curves cut straight, and which side of it each stretch is of.
fn floor_of(r: &RoomRecord) -> Option<(Mat4, Vec<Vec2>, Vec<u32>)> {
    let piece = piece_of(r)?;
    let frame = multiply(&r.frame, &translation(&[0.0, 0.0, piece.floor.z]));
    let (mut ring, mut of) = straight_outline(&piece.outline, ROUND_WALL_FT);
    if area_twice(&ring) < 0.0 {
        ring.reverse();
        // The side from a corner to the next is now the one before it.
        of.reverse();
        of.rotate_left(1);
    }
    (ring.len() >= 3).then_some((frame, ring, of))
}

/// How far each side of a platform goes on to the wall it is near.
fn goes_on(round: &Round, room: &Mat4, d: &Deck) -> Result<Arc<Vec<[f64; 2]>>, SohError> {
    static ON: PrintKept<Arc<Vec<[f64; 2]>>> = PrintKept::new(512);
    if d.round.is_empty() {
        return Ok(Arc::new(vec![[0.0; 2]; d.ring.len()]));
    }
    ON.get_or(d.printed(round, room)?, || {
        let seen = windings(&round.walls)?;
        let sees = |p: &Vec3| seen.iter().any(|s| s.at(&apply_point(&d.frame, p)).abs() > 0.5);
        let mut out = vec![];
        for (i, a) in d.ring.iter().enumerate() {
            let b = &d.ring[(i + 1) % d.ring.len()];
            let Some(n) = outward(a, b) else {
                out.push([0.0; 2]);
                continue;
            };
            let at = |t: f64, z: f64, far: f64| [a[0] + (b[0] - a[0]) * t + n[0] * far, a[1] + (b[1] - a[1]) * t + n[1] * far, z];
            let count = (hypot2(b[0] - a[0], b[1] - a[1]) / 3.0).ceil().clamp(2.0, 8.0);
            let along: Vec<f64> = (0..count as usize).map(|k| (k as f64 + 0.5) / count).collect();
            // At a wall the room ends, and as high as somebody's middle no farther out than a wall at 45 degrees would let it. Past a floor that rises from here it goes on.
            // Rises are counted from where the room begins over the side: over a slab laid lower than a hull keeps people off, that is higher than the slab.
            let foot = |t: f64| (0..=(15.0 * d.off) as usize).map(|k| 0.1 * k as f64).find(|z| d.holds(&at(t, 0.1 + z, -0.05))).unwrap_or(0.0);
            let near = along.iter().all(|t| { let foot = foot(*t); [0.0_f64, 1.0, 2.0, 3.0].iter().all(|up| !d.holds(&at(*t, foot + 0.1 + up, NEAR_WALL_FT + up))) });
            let past = along.iter().all(|t| !d.holds(&at(*t, 0.1, -0.05)));
            let by_wall = along.iter().all(|t| !sees(&at(*t, -0.1, NEAR_WALL_FT)));
            // The farthest place over or under the side that still lies in the room.
            let reach = |holds: &dyn Fn(&Vec3) -> bool, heights: &[f64]| {
                let mut most = 0.0_f64;
                for (t, z) in along.iter().flat_map(|t| heights.iter().map(move |z| (*t, *z))) {
                    let (mut far, mut was) = (0.0, false);
                    while far <= MOST_ON_FT {
                        let now = holds(&at(t, z, far));
                        if now {
                            most = most.max(far);
                        } else if was || far > 2.0 * NEAR_WALL_FT {
                            break;
                        }
                        was = now;
                        far += 0.5;
                    }
                }
                most + PAST_WALL_FT
            };
            let high = d.top.min(d.lid);
            let heights: Vec<f64> = (0..8).map(|k| 0.1 + (high - 0.2).max(0.0) * f64::from(k) / 7.0).collect();
            let space = if near { reach(&|p| d.holds(p), &heights) } else { 0.0 };
            let slab = if by_wall || near && !past { reach(&sees, &[-0.02, -SLAB_FT / 2.0, -SLAB_FT + 0.02]) } else { 0.0 };
            out.push([space, slab]);
        }
        Ok(Arc::new(out))
    })
}

// ------------------------------------------------------------------ one platform and another

/// How far the floor of `b` is over the floor of `a`, by the up of `a`.
fn between(a: &Deck, b: &Deck) -> f64 {
    let up = col(&a.frame, 2);
    dot(&up, &col(&b.frame, 3)) - dot(&up, &col(&a.frame, 3))
}

/// An outline in the frame of `b`, seen in the plan of `a`.
fn outline_in(a: &Deck, b: &Deck, ring: &[Vec2]) -> Result<Vec<Vec2>, SohError> {
    let to = multiply(&invert_affine(&a.frame)?, &b.frame);
    Ok(ring.iter().map(|p| apply_point(&to, &[p[0], p[1], 0.0])).map(|p| [p[0], p[1]]).collect())
}

/// How far out of a side another outline goes on right behind some of it; None where it doesn't.
fn runs_along(ring: &[Vec2], side: usize, other: &[Vec2]) -> Option<f64> {
    const NEAR_FT: f64 = 2.0 * PATCH_OVERLAP_FT;
    let (a, b) = (&ring[side], &ring[(side + 1) % ring.len()]);
    let n = outward(a, b)?;
    let long = hypot2(b[0] - a[0], b[1] - a[1]);
    // How far along the side, and how far out of it.
    let at = |p: &Vec2| ((p[0] - a[0]) * -n[1] + (p[1] - a[1]) * n[0], (p[0] - a[0]) * n[0] + (p[1] - a[1]) * n[1]);
    (0..other.len()).find_map(|i| {
        let ((from, x), (to, y)) = (at(&other[i]), at(&other[(i + 1) % other.len()]));
        // Both outlines run counterclockwise, so of two that lie beside each other the sides run opposite ways.
        (x.abs() < NEAR_FT && y.abs() < NEAR_FT && from.min(long) - to.max(0.0) > NEAR_FT).then_some((x + y) / 2.0)
    })
}

fn ups(a: &Deck, b: &Deck) -> f64 {
    dot(&col(&a.frame, 2), &col(&b.frame, 2))
}

/// Whether two platforms look at each other, as a floor and one that hangs head down over it.
fn facing(a: &Deck, b: &Deck) -> bool {
    ups(a, b) < -ONE_UP && between(a, b) > 0.0
}

/// Whether some of one lies straight over or under the other.
fn over_one_another(a: &Deck, b: &Deck) -> Result<bool, SohError> {
    let other = outline_in(a, b, &b.ring)?;
    let span = |l: &[Vec2], k: usize| l.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[k]), hi.max(p[k])));
    let apart = (0..2).any(|k| {
        let (p, q) = (span(&a.ring, k), span(&other, k));
        p.1 <= q.0 || q.1 <= p.0
    });
    if apart {
        return Ok(false);
    }
    // Two outlines share a place when a corner, a place inside or a side of one is in the other.
    let half = |l: &[Vec2]| -> Vec<Vec2> { (0..l.len()).flat_map(|i| [0.0, 0.25, 0.5, 0.75].map(|t| { let j = (i + 1) % l.len(); [l[i][0] + (l[j][0] - l[i][0]) * t, l[i][1] + (l[j][1] - l[i][1]) * t] })).collect() };
    let middle = |l: &[Vec2]| [0, 1].map(|k| l.iter().map(|p| p[k]).sum::<f64>() / l.len() as f64);
    let within = |ring: &[Vec2], l: &[Vec2]| half(l).iter().chain([&middle(l)]).any(|p| in_ring(ring, p));
    Ok(within(&a.ring, &other) || within(&other, &a.ring))
}

/// Of two platforms the one with less floor; of two alike the later one.
fn smaller(a: &Deck, a_key: &Text, b: &Deck, b_key: &Text) -> bool {
    let (x, y) = (area_twice(&a.ring).abs(), area_twice(&b.ring).abs());
    if (x - y).abs() > 1e-6 { x < y } else { made_as(a_key) > made_as(b_key) }
}

/// The platforms of the same room whose places are cut out of this one's space: those that stand over it, a smaller one that hangs head down over it, and of two at a slant the one that was
/// there first.
pub(super) fn cut_by(w: &Work, key: &Text) -> Result<Vec<Text>, SohError> {
    let e = w.rooms();
    let Some(h) = Host::of(&e, key) else { return Ok(vec![]) };
    let Some(own) = lone_deck(w, &h, &*w.room(key)?)? else { return Ok(vec![]) };
    let mut out = vec![];
    for k in platforms_in(&e, &h.key).into_iter().filter(|k| k != key) {
        let Some(o) = lone_deck(w, &h, &*w.room(&k)?)? else { continue };
        let up = ups(&own, &o);
        let cuts = if up > ONE_UP {
            between(&own, &o) > SAME_FT
        } else if up < -ONE_UP {
            between(&own, &o) > 0.0 && smaller(&o, &k, &own, key)
        } else {
            made_as(&k) < made_as(key)
        };
        if cuts {
            out.push(k);
        }
    }
    Ok(out)
}

/// A place that is the room's again although it lies over a platform.
pub(super) struct Again {
    /// In the room's frame.
    pub shells: Vec<Shell>,
    /// The platforms that aren't cut out of it.
    pub but: Vec<Text>,
}

/// What is over the gravity of a platform that stands over another one whose own gravity goes on past it: it ends at the upper one, so whoever leaves that one upward is in the room. The lower one's
/// place in the room is all that is over its outline, so these are no part of what is left of the room round it.
pub(super) fn rooms_again(w: &Work, host: &Text) -> Result<Vec<Again>, SohError> {
    let e = w.rooms();
    let all = platforms_in(&e, host);
    let Some(h) = all.get(1).and_then(|k| Host::of(&e, k)) else { return Ok(vec![]) };
    let decks = all.iter().filter_map(|k| Some(lone_deck(w, &h, e.rooms.get(k)?).transpose()?.map(|d| (k, d)))).collect::<Result<Vec<_>, SohError>>()?;
    let mut out = vec![];
    for (k, d) in &decks {
        let mut below: Vec<&(&Text, Deck)> = vec![];
        for o in decks.iter().filter(|o| o.0 != *k && ups(&o.1, d) > ONE_UP) {
            let far = between(&o.1, d);
            if far > SAME_FT && o.1.top > far + d.top + SAME_FT && over_one_another(&o.1, d)? {
                below.push(o);
            }
        }
        let Some(most) = below.iter().max_by(|a, b| a.1.top.total_cmp(&b.1.top)) else { continue };
        let (Some(d), Some(o)) = (deck(w, k)?, deck(w, most.0)?) else { continue };
        if d.out || o.out {
            continue;
        }
        let ring = outline_in(&d, &o, &o.wide())?;
        let to_room = multiply(&invert_affine(&h.room.frame)?, &d.frame);
        let mut shells = vec![];
        for s in &d.round {
            let s = s.clip(&[0.0, 0.0, 1.0], o.top - between(&o, &d))?.clip(&[0.0, 0.0, -1.0], PATCH_OVERLAP_FT - d.top)?;
            for b in bodies(&within(within(s, &d.wide())?, &ring)?) {
                let n = shells.len();
                let key = if n == 0 { format!("over {k}") } else { format!("over {k} more {}", n + 1) };
                shells.push(Shell { key, faces: transform_faces(&b.mesh(SPACE)?, &to_room)? });
            }
        }
        if !shells.is_empty() {
            out.push(Again { shells, but: below.iter().map(|o| o.0.clone()).chain([(*k).clone()]).collect() });
        }
    }
    Ok(out)
}

/// How much of one place the slabs of two platforms take, in cubic feet. Nothing where they only touch, however their sides lie, nor where they go into each other by a hair.
fn shared_ft3(a: &RoomRecord, b: &RoomRecord) -> Result<f64, SohError> {
    let (Some((a, ring, _)), Some((b, other, _))) = (floor_of(a), floor_of(b)) else { return Ok(0.0) };
    let less = widened(&ring, &vec![-SHARED_FT; ring.len()]);
    let ring = if area_twice(&less) > 0.0 { less } else { ring };
    let s = column(&ring, SHARED_FT - SLAB_FT, -SHARED_FT)?.moved(&multiply(&invert_affine(&b)?, &a));
    let s = s.clip(&[0.0, 0.0, 1.0], 0.0)?.clip(&[0.0, 0.0, -1.0], SLAB_FT)?;
    if s.is_empty() {
        return Ok(0.0);
    }
    level_parts(&other)?.iter().map(|part| Ok(within(s.clone(), part)?.volume())).sum()
}

/// Refuses an edit that puts a platform where another one is, or farther into it than it was: the only change of a room that is ever refused for its place. Two that came to share one otherwise, as
/// when their hull was made smaller, can be changed in every way that doesn't make it worse, and so be brought apart.
pub(super) fn check_place(w: &Work, key: &Text) -> Result<(), SohError> {
    /// More than this is a place, and more by this is worse, in cubic feet.
    const LEAST_FT3: f64 = 0.01;
    let (e, was) = (w.rooms(), w.rooms_before());
    let Some(h) = Host::of(&e, key) else { return Ok(()) };
    let r = w.room(key)?;
    for k in platforms_in(&e, &h.key).iter().filter(|k| *k != key) {
        let Some(o) = e.rooms.get(k) else { continue };
        let now = shared_ft3(&r, o)?;
        if now < LEAST_FT3 {
            continue;
        }
        let before = match was.and_then(|e| Some((e.rooms.get(key)?, e.rooms.get(k)?))) {
            Some((r, o)) => shared_ft3(r, o)?,
            None => 0.0,
        };
        if now > before + LEAST_FT3 {
            return refuse(format!("{} would share a place with {}, and two platforms can't be in one place. Put it higher, lower or beside {}", r.name, o.name, o.name));
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ the room it is in

/// Where platforms went that an edit moved, copied or placed.
#[derive(Default)]
pub(crate) struct Went {
    /// Those that another room has now.
    pub platforms: Vec<Text>,
    /// The rooms that had them.
    pub left: Vec<Text>,
}

impl Went {
    /// Has all of these made again, and nothing said of the rooms that were left.
    pub fn join(&self, what: &mut Remake) {
        for k in self.platforms.iter().filter(|k| !what.rooms.contains(k)).cloned().collect::<Vec<_>>() {
            what.rooms.push(k);
        }
        for k in &self.left {
            if !what.rooms.contains(k) {
                what.rooms.push(k.clone());
                what.quiet.push(k.clone());
            }
        }
    }
}

/// Gives each of these platforms that its own room holds nowhere, or that has none, to the room that does. One that no room holds stays as it is.
pub(crate) fn to_their_rooms(w: &mut Work, keys: &[Text]) -> Result<Went, SohError> {
    let mut out = Went::default();
    for key in keys {
        let e = w.rooms();
        let own = host_of(&e, key);
        let Some(to) = another_room(w, key, own.as_ref())? else { continue };
        let (name, h) = (w.room(key)?.name.clone(), w.room(&to)?);
        let users = !users_walked(w, &to)?.is_empty();
        let why = match check_host(&h) {
            Err(why) => Some(clause(&why)),
            Ok(()) => users.then(|| format!("where people walk in {} is a part of your own. Let Drydock keep that part first, by Reset Manual Edit, and then move {name} a little", h.name)),
        };
        if let Some(why) = why {
            w.note(format!("{name} is in {} now, but it can't be cut out of it: {why}.", h.name));
            continue;
        }
        if let Some(own) = own {
            // What opens onto it there is in the walls of the room it leaves.
            share_mouths(w, &own, &platforms_in(&e, &own))?;
            let was = w.room(&own)?;
            w.set_room(&own, RoomRecord { inside: was.inside.iter().filter(|k| *k != key).cloned().collect(), ..(*was).clone() });
            // The linked copies of the room it leaves keep theirs.
            if sets_in(&e).iter().flat_map(|s| &s.rooms).any(|l| l.contains(key) && l.contains(&own) && !l.contains(&to)) {
                leave(w, key, "stands in another room now")?;
            }
            out.left.push(own);
        }
        let h = w.room(&to)?;
        w.set_room(&to, RoomRecord { inside: h.inside.iter().chain([key]).cloned().collect(), ..(*h).clone() });
        out.platforms.push(key.clone());
    }
    Ok(out)
}

/// The room that a platform stands in and that isn't its own (`own`): the one with the most of it, and of several the smallest, which is cut out of the others. None where its own has some of it,
/// but for a room within that one that has as much.
pub(super) fn another_room(w: &Work, key: &Text, own: Option<&Text>) -> Result<Option<Text>, SohError> {
    let (e, r) = (w.rooms(), w.room(key)?);
    let Some(p) = platform_of(&r) else { return Ok(None) };
    let mine = match own {
        Some(h) => match room_holds(w, h, &r)? {
            Some(n) => n,
            None => return Ok(None),
        },
        None => 0,
    };
    let Some(b) = walked_bounds(Some(w.design()), &r) else { return Ok(None) };
    let within = own.map_or_else(Vec::new, |h| rooms_within(&e, h));
    let mut best: Option<(usize, f64, Text)> = None;
    for (k, o) in e.rooms.iter().filter(|(k, o)| *k != key && Some(*k) != own && platform_of(o).is_none()) {
        // A Whole Floor goes by its middle alone, where a small room may stand on it.
        let instead = || !p.whole && (within.contains(k) || own.is_some_and(|h| gives_way(&e, h) && (!is_filled(o) || made_as(k) < made_as(h))));
        let Some(x) = walked_bounds(Some(w.design()), o).filter(|x| meets(x, &b)) else { continue };
        if mine > 0 && !instead() {
            continue;
        }
        let Some(n) = room_holds(w, k, &r)?.filter(|n| *n > 0 && *n >= mine) else { continue };
        let size: f64 = (0..3).map(|i| x.max[i] - x.min[i]).product();
        if best.as_ref().is_none_or(|was| n > was.0 || n == was.0 && (size < was.1) != p.whole) {
            best = Some((n, size, k.clone()));
        }
    }
    Ok(best.map(|b| b.2))
}

/// How many of a platform's places lie where people can be in a room, whether it is that room's or not. None where nobody knows.
fn room_holds(w: &Work, room: &Text, r: &RoomRecord) -> Result<Option<usize>, SohError> {
    let Some((frame, ring, _)) = floor_of(r) else { return Ok(None) };
    let Some(d) = floor_in(w, room, &frame, ring)? else { return Ok(None) };
    // A Whole Floor takes the outline of the room that its middle is in.
    let places = if platform_of(r).is_some_and(|p| p.whole) { vec![[0.0; 2]] } else { d.places() };
    Ok(Some(places.iter().filter(|p| d.stood_on(p, 0.0)).count()))
}

/// A floor as it would lie in a room: its outline, and where people can be round it. None where nobody knows that.
fn floor_in(w: &Work, room: &Text, frame: &Mat4, mut ring: Vec<Vec2>) -> Result<Option<Deck>, SohError> {
    if area_twice(&ring) < 0.0 {
        ring.reverse();
    }
    let to = multiply(&invert_affine(frame)?, &w.room(room)?.frame);
    let round: Vec<Solid> = round_of(w, room)?.within.iter().map(|s| s.moved(&to)).collect();
    if round.is_empty() {
        return Ok(None);
    }
    let n = ring.len();
    Ok(Some(Deck { frame: *frame, ring, of: vec![0; n], on: Arc::new(vec![[0.0; 2]; n]), beside: vec![None; n], top: 0.0, lid: 0.0, under: SLAB_FT, round, off: 0.0, out: false, print: 0 }))
}

/// Says which room these platforms came to stand in.
pub(super) fn say_rooms(w: &mut Work, platforms: &[Text]) {
    let e = w.rooms();
    let mut by: Vec<(Text, Vec<String>)> = vec![];
    for k in platforms {
        let (Some(h), Some(r)) = (host_of(&e, k), e.rooms.get(k)) else { continue };
        match by.iter_mut().find(|x| x.0 == h) {
            Some(x) => x.1.push(r.name.to_string()),
            None => by.push((h, vec![r.name.to_string()])),
        }
    }
    for (h, names) in by {
        let room = e.rooms.get(&h).map_or_else(String::new, |r| r.name.to_string());
        w.note(format!("{} {} in {room} now.", listed(&names), if names.len() == 1 { "stands" } else { "stand" }));
    }
}

/// Names those of some rooms that are platforms nobody can stand on, after a copy or a placing.
pub(crate) fn say_nowhere(w: &mut Work, keys: &[Text]) -> Result<(), SohError> {
    let mut names = vec![];
    for k in keys {
        let r = w.room(k)?;
        if platform_of(&r).is_some() && (host_of(&w.rooms(), k).is_none() || is_out_of_room(w, k)?) {
            names.push(r.name.to_string());
        }
    }
    let (are, them) = if names.len() == 1 { ("it isn't", "it") } else { ("they aren't", "them") };
    if !names.is_empty() {
        w.note(format!("Nobody can stand on {} there: {are} where people can be in any room. Move {them} into a room.", listed(&names)));
    }
    Ok(())
}

// ------------------------------------------------------------------ whether anybody can stand on it

/// Why nobody can stand on a floor in a room, by what would help.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Unfit {
    /// It would do so many feet higher; lower where that is under 0.
    Height(f64),
    /// It would do with each side so much farther out.
    Reach(f64),
    /// It is in the room, and far from where people can be.
    Far,
    Outside,
}

/// None where somebody can stand on it, or where nobody knows.
fn unfit(w: &Work, room: &Text, frame: &Mat4, ring: &[Vec2]) -> Result<Option<Unfit>, SohError> {
    const STEPS: u32 = 80;
    const STEP_FT: f64 = 0.1;
    let Some(d) = floor_in(w, room, frame, ring.to_vec())? else { return Ok(None) };
    if !is_out(&d)? {
        return Ok(None);
    }
    let (walls, places) = (windings(&round_of(w, room)?.walls)?, d.places());
    if !places.iter().any(|p| walls.iter().any(|s| s.at(&apply_point(frame, &[p[0], p[1], ON_IT_FT[0]])).abs() > 0.5)) {
        return Ok(Some(Unfit::Outside));
    }
    for ft in (1..=STEPS).map(|k| f64::from(k) * STEP_FT) {
        if let Some(ft) = [ft, -ft].into_iter().find(|ft| places.iter().any(|p| d.stood_on(p, *ft))) {
            return Ok(Some(Unfit::Height(ft)));
        }
        if places_in(&widened(&d.ring, &vec![ft; d.ring.len()])).iter().any(|p| d.stood_on(p, 0.0)) {
            return Ok(Some(Unfit::Reach(ft)));
        }
    }
    Ok(Some(Unfit::Far))
}

/// The reason in words, and what helps. `would`: the floor isn't made yet.
fn in_words(r: &RoomRecord, frame: &Mat4, why: Unfit, would: bool) -> (String, String) {
    let off = if let Some(Space::Filled { inset_ft, .. }) = walked_space(r) { format!("they stay {} from the hull", long(*inset_ft)) } else { String::new() };
    let since = |else_: &str| if off.is_empty() { else_.to_owned() } else { format!(", since {off}") };
    let (lies, ends) = if would { ("it would lie", "it would end") } else { ("it lies", "it ends") };
    match why {
        Unfit::Height(ft) => {
            // As somebody sees it who looks at the ship, whichever way its own down is.
            let up = if frame[10] < -0.5 { -ft } else { ft };
            let (is, has) = if up > 0.0 { ("lower", "higher") } else { ("higher", "lower") };
            let own = if frame[10].abs() < 0.5 { ", by its own up" } else { "" };
            (format!("{lies} {is} than people in {} get{}", r.name, since("")), format!("It has to lie at least {} {has}{own}", long(ft.abs())))
        }
        Unfit::Reach(ft) => (format!("{ends} before people in {} get to it{}", r.name, since(", since they stay clear of the walls")), format!("It has to reach at least {} farther into the room", long(ft))),
        Unfit::Far => (format!("people in {} don't get near it", r.name), "It has to lie farther into the room".to_owned()),
        Unfit::Outside => (format!("{lies} outside {}", r.name), "Put it in the room".to_owned()),
    }
}

/// Refuses a floor in a room that nobody could stand on. `frame`: its own, in the ship; `name`: what it is called in the answer.
pub(super) fn check_stood_on(w: &Work, room: &Text, name: &str, frame: &Mat4, ring: &[Vec2]) -> Result<(), SohError> {
    let Some(why) = unfit(w, room, frame, ring)? else { return Ok(()) };
    let (because, does) = in_words(&*w.room(room)?, frame, why, true);
    refuse(format!("nobody could stand on {name} there: {because}. {does}"))
}

/// The same for a new platform of this shape, from wall to wall or not.
pub(super) fn check_new(w: &Work, host: &Text, name: &str, seen: &Space, frame: &Mat4, whole: bool) -> Result<(), SohError> {
    let [piece] = pieces_of(seen) else { return Ok(()) };
    let frame = multiply(frame, &translation(&[0.0, 0.0, piece.floor.z]));
    if !whole {
        return check_stood_on(w, host, name, &frame, &straight_outline(&piece.outline, ROUND_WALL_FT).0);
    }
    if let Some(ring) = ring_round(w, host, &frame)? {
        return check_stood_on(w, host, name, &frame, &ring);
    }
    // At the very height of the hull's floor there is no outline, and a little higher there is one that somebody can stand on.
    let middle = [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]];
    if let Some(Unfit::Height(_)) = unfit(w, host, &frame, &middle)? {
        return check_stood_on(w, host, name, &frame, &middle);
    }
    refuse(format!("{} has no floor from wall to wall at ({:.1}, {:.1}, {:.1}) ft. Give a place inside the room", w.room(host)?.name, frame[3], frame[7], frame[11]))
}

/// Says of a platform that is there why nobody can stand on it.
pub(super) fn say_out(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let r = w.room(key)?;
    let mut said = format!("{} is outside its room, so nobody can stand on it. Move it into the room.", r.name);
    if let (Some(h), Some((frame, ring, _))) = (host_of(&w.rooms(), key), floor_of(&r)) {
        if let Some(why) = unfit(w, &h, &frame, &ring)?.filter(|why| *why != Unfit::Outside) {
            let (because, does) = in_words(&*w.room(&h)?, &frame, why, false);
            said = format!("Nobody can stand on {} where it is now: {because}. {does}.", r.name);
        }
    }
    w.note(said);
    Ok(())
}

/// How near to a wall people in a room get at the height of a floor: `wall` is a place of the wall in the floor's plan, `half` how far the stretch goes on to both sides of it, and +x leads into the
/// room. None where they get nowhere within `far`, and 0 where nobody knows.
pub(super) fn nearest_to_wall(w: &Work, room: &Text, frame: &Mat4, wall: &Vec2, half: f64, far: f64) -> Result<Option<f64>, SohError> {
    const STEP_FT: f64 = 0.05;
    let Some(d) = floor_in(w, room, frame, vec![])? else { return Ok(Some(0.0)) };
    let near = |ft: &f64| [0.0, -half, half].iter().any(|y| d.stood_on(&[wall[0] + ft, wall[1] + y], 0.0));
    Ok((0..=(far / STEP_FT) as u32).map(|k| f64::from(k) * STEP_FT).find(near))
}

/// Whether a place of the ship is in one of a room's own walked parts.
pub(super) fn walked_at(d: &Arc<Design>, r: &RoomRecord, at: &Vec3) -> Result<bool, SohError> {
    let on = void_containing(d, at, flight_state(), Some(&[VoidKind::Room]), None)?;
    Ok(on.is_some_and(|v| r.parts.iter().any(|p| p.job == OwnedJob::Walked && p.part == Some(v.id))))
}

// ------------------------------------------------------------------ up to date with the room

/// Brings the platforms among `rooms`, and those that stand in one of them, up to date with their rooms, before any part is made: the heights of their two spaces, and a Whole Floor's
/// outline. A room and its platforms are cut out of one another, so where one of them is in `rooms` all of them are after this.
pub(super) fn settle(w: &mut Work, rooms: &mut Vec<Text>) -> Result<(), SohError> {
    let e = w.rooms();
    let mut hosts: Vec<Text> = vec![];
    for k in rooms.iter() {
        for h in host_of(&e, k).into_iter().chain((!platforms_in(&e, k).is_empty()).then(|| k.clone())) {
            if !hosts.contains(&h) {
                hosts.push(h);
            }
        }
    }
    for h in hosts {
        let all = platforms_in(&e, &h);
        if let Some(first) = all.first() {
            if let Some(host) = Host::of(&e, first) {
                let held = lowered_tops(w, &h)?.into_iter().find(|x| x.0 == h).map(|x| x.1);
                let corners = host.corners(w, held)?;
                for k in &all {
                    if let Some(r) = fitted(w, &host, k, &corners)? {
                        w.set_room(k, r);
                    }
                    follow_light(w, &host, k)?;
                }
                share_mouths(w, &h, &all)?;
            }
        }
        for k in std::iter::once(h).chain(all) {
            if !rooms.contains(&k) {
                rooms.push(k);
            }
        }
    }
    Ok(())
}

/// Gives a platform the light its room has, and its group, until somebody gives it one of its own. Then it has a group of its own too, or the room's light would be the one it shows, and what stands on
/// it goes along into that. The sun is for make.rs `follow_sun`.
fn follow_light(w: &mut Work, h: &Host, key: &Text) -> Result<(), SohError> {
    let r = w.room(key)?;
    let (Some(of), Some(l)) = (h.room.light.first(), r.light.first()) else { return Ok(()) };
    let first = if light_follows(&r) {
        LightArea { light: of.light, group: of.group.clone(), ..l.clone() }
    } else if h.room.light.iter().any(|x| x.group == l.group) {
        LightArea { group: free_group(w, &r.name).into(), ..l.clone() }
    } else {
        return Ok(());
    };
    if first == *l {
        return Ok(());
    }
    if !light_follows(&r) {
        for id in room_contents(w.design(), w.companion(), key)?.into_iter().filter(|b| b.why != Why::Own).map(|b| b.part).collect::<Vec<_>>() {
            if w.design().parts.held(id).is_some_and(|p| *group_units(p) == *l.group.to_units()) {
                in_group(w, id, &first.group)?;
            }
        }
    }
    let r = w.room(key)?;
    w.set_room(key, RoomRecord { light: std::iter::once(first).chain(r.light.iter().skip(1).cloned()).collect(), ..(*r).clone() });
    Ok(())
}

/// A platform's record as its room asks for it now; None where it says that already.
fn fitted(w: &Work, h: &Host, key: &Text, corners: &[Vec3]) -> Result<Option<RoomRecord>, SohError> {
    let r = w.room(key)?;
    let (Some(p), Some(piece)) = (platform_of(&r), piece_of(&r)) else { return Ok(None) };
    let mut piece = piece.clone();
    if p.whole {
        // One whose place is in the room no more keeps the outline it had.
        let frame = multiply(&r.frame, &translation(&[0.0, 0.0, piece.floor.z]));
        if let Some(ring) = ring_round(w, &h.key, &frame)? {
            let same = ring.len() == piece.outline.len() && ring.iter().zip(&piece.outline).all(|(a, b)| b.bulge.is_none() && (0..2).all(|k| (a[k] - b.at[k]).abs() < SAME_FT));
            if !same {
                piece.outline = ring.into_iter().map(|at| Corner { at, bulge: None }).collect();
            }
        }
    }
    let z = piece.floor.z;
    let lid = h.lid(corners, &multiply(&r.frame, &translation(&[0.0, 0.0, z])))?;
    let level = |x: f64| Ceiling::Slope(Slope { z: z + x, x: 0.0, y: 0.0 });
    let seen = Space::Pieces(vec![Piece { ceiling: level(lid), ..piece.clone() }]);
    let Some(d) = lone_deck(w, h, &RoomRecord { seen: seen.clone(), ..(*r).clone() })? else { return Ok(None) };
    let tops = |s: &Space| -> Vec<f64> { pieces_of(s).iter().map(|p| if let Ceiling::Slope(s) = &p.ceiling { s.z } else { f64::NAN }).collect() };
    let walked = Space::Pieces(vec![Piece { ceiling: level(d.top.min(d.lid)), ..piece }]);
    let same = |was: Option<&Space>, new: &Space| -> bool {
        let outline = |s: &Space| -> Vec<Vec<Corner>> { pieces_of(s).iter().map(|p| p.outline.clone()).collect() };
        was.is_some_and(|was| outline(was) == outline(new) && tops(was).iter().zip(tops(new)).all(|(a, b)| (a - b).abs() < SAME_FT))
    };
    let own = if let Walked::Space(s) = &r.walked { Some(&**s) } else { None };
    if same(Some(&r.seen), &seen) && same(own, &walked) {
        return Ok(None);
    }
    Ok(Some(RoomRecord { seen, walked: Walked::Space(Box::new(walked)), ..(*r).clone() }))
}

/// The outline of a room at the height of a frame's floor, round the frame's origin and counterclockwise in it. None where the origin isn't in the room.
fn ring_round(w: &Work, host: &Text, frame: &Mat4) -> Result<Option<Vec<Vec2>>, SohError> {
    static SOLIDS: MeshKept<Arc<Solid>> = MeshKept::new(256);
    let (to, up) = (invert_affine(frame)?, col(frame, 2));
    let mut best: Option<(f64, Vec<Vec2>)> = None;
    for m in &round_of(w, host)?.walls {
        let s = SOLIDS.get_or(m, 0, || Ok(Arc::new(Solid::of_mesh(m))))?;
        for l in s.section(&up, dot(&up, &col(frame, 3)))? {
            let ring: Vec<Vec2> = l.iter().map(|p| apply_point(&to, p)).map(|p| [p[0], p[1]]).collect();
            let size = area_twice(&ring);
            if in_ring(&ring, &[0.0, 0.0]) && best.as_ref().is_none_or(|b| size.abs() < b.0.abs()) {
                best = Some((size, ring));
            }
        }
    }
    // The nearest outline round it runs the other way where the place is in a hole.
    Ok(best.filter(|b| b.0 > 0.0).map(|b| thinned(b.1)).filter(|l| l.len() >= 3))
}

/// An outline without the corners that hardly bend it.
fn thinned(mut ring: Vec<Vec2>) -> Vec<Vec2> {
    let mut i = 0;
    while ring.len() > 3 && i < ring.len() {
        let n = ring.len();
        let (a, p, b) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
        let off = outward(&a, &b).map_or(0.0, |n| ((p[0] - a[0]) * n[0] + (p[1] - a[1]) * n[1]).abs());
        if off < OUTLINE_FT && (b[0] - a[0]) * (p[0] - a[0]) + (b[1] - a[1]) * (p[1] - a[1]) > 0.0 {
            ring.remove(i);
            // The one after it is measured against the one before, so what is left out never adds up along a curve.
            i += 1;
        } else {
            i += 1;
        }
    }
    ring
}

/// The places over a platform, in the ship, that lie past the walls of its room, where more than a third of it does. One that goes on into a wall or through it ends there, and nothing is wrong
/// with it. None for a Whole Floor, which follows its room, and where nobody knows the room's walls.
pub(super) fn out_of_room(w: &Work, key: &Text) -> Result<Vec<Vec3>, SohError> {
    /// How high over the floor it is asked, and how many places along the longer side of the outline.
    const ASKED_AT_FT: f64 = 1.0;
    const ALONG: f64 = 12.0;
    let r = w.room(key)?;
    let (Some(p), Some(h), Some(piece)) = (platform_of(&r), host_of(&w.rooms(), key), piece_of(&r)) else { return Ok(vec![]) };
    let round = round_of(w, &h)?;
    let walls = windings(&round.walls)?;
    let ring = straight_outline(&piece.outline, ROUND_WALL_FT).0;
    let span = |k: usize| ring.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q[k]), hi.max(q[k])));
    let ((x0, x1), (y0, y1)) = (span(0), span(1));
    let step = (x1 - x0).max(y1 - y0) / ALONG;
    if p.whole || walls.is_empty() || !(step.is_finite() && step > 0.0) {
        return Ok(vec![]);
    }
    let count = |a: f64, b: f64| ((b - a) / step).ceil().max(1.0);
    let (nx, ny) = (count(x0, x1), count(y0, y1));
    let on = (0..nx as u32).flat_map(|i| (0..ny as u32).map(move |j| (f64::from(i), f64::from(j)))).map(|(i, j)| [x0 + (x1 - x0) * (i + 0.5) / nx, y0 + (y1 - y0) * (j + 0.5) / ny]);
    let all: Vec<Vec3> = on.filter(|q| in_ring(&ring, q)).map(|q| apply_point(&r.frame, &[q[0], q[1], piece.floor.z + ASKED_AT_FT])).collect();
    let out: Vec<Vec3> = all.iter().filter(|q| !walls.iter().any(|s| s.at(q).abs() > 0.5)).copied().collect();
    Ok(if out.len() * 3 > all.len() { out } else { vec![] })
}

/// The outline of a floor from wall to wall at the height of `at`, a closed ring in the ship; None where the room has none there. Of a platform it is its room's.
pub fn whole_floor(d: &Arc<Design>, c: &Arc<Companion>, room: &Text, at: &Vec3) -> Result<Option<Vec<Vec3>>, SohError> {
    let w = Work::reading(&State::new(d.clone(), c.clone()))?;
    let host = host_of(&w.rooms(), room).unwrap_or_else(|| room.clone());
    let mut frame = w.room(&host)?.frame;
    (0..3).for_each(|k| frame[4 * k + 3] = at[k]);
    Ok(ring_round(&w, &host, &frame)?.map(|l| l.iter().map(|p| apply_point(&frame, &[p[0], p[1], 0.0])).collect()))
}

/// A platform's gravity as its card has it.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct PlatformHeight {
    /// How high it goes now, up to the top of its room at Full Height.
    pub ft: f64,
    /// Whether it can be chosen: not where the room round it has the same down, since people there walk on.
    pub shown: bool,
}

/// The gravity height of a platform; nothing to be shown for any other room.
pub fn platform_height(d: &Arc<Design>, c: &Arc<Companion>, room: &Text) -> Result<PlatformHeight, SohError> {
    let w = Work::reading(&State::new(d.clone(), c.clone()))?;
    let e = w.rooms();
    let Some(h) = Host::of(&e, room) else { return Ok(PlatformHeight::default()) };
    let Some(k) = lone_deck(&w, &h, &*w.room(room)?)? else { return Ok(PlatformHeight::default()) };
    Ok(PlatformHeight { ft: k.top.min(k.lid), shown: own_gravity(&h.room, &*w.room(room)?) })
}

/// What there is to say where platforms were moved, changed or deleted in a room in which people walk by parts of the user's: those are never cut without their yes (make.rs `check_their_walk`), so
/// they have the platforms where they were. `d` and `c`: the ship after the edit.
pub(super) fn not_cut_anew(before: &State, d: &Arc<Design>, c: &Arc<Companion>) -> Vec<String> {
    let (Some(was), Some(now)) = (&before.companion().rooms, &c.rooms) else { return vec![] };
    let mut out = vec![];
    if Arc::ptr_eq(was, now) {
        return out;
    }
    // A platform as its room has it: the way from its frame to the room's, with its outline and its height.
    let place = |e: &RoomsEntry, h: &RoomRecord, k: &Text| -> Option<(Mat4, Space, Vec<Text>)> { e.rooms.get(k).and_then(|r| Some((multiply(&invert_affine(&h.frame).ok()?, &r.frame), walked_space(r)?.clone(), held_edges(r)))) };
    let same = |a: &(Mat4, Space, Vec<Text>), b: &(Mat4, Space, Vec<Text>)| a.0.iter().zip(&b.0).all(|(x, y)| (x - y).abs() < SAME_FT) && a.1 == b.1 && a.2 == b.2;
    for (key, h) in now.rooms.iter() {
        let Some(h0) = was.rooms.get(key) else { continue };
        let (old, new) = (platforms_in(was, key), platforms_in(now, key));
        let named = |e: &RoomsEntry, l: Vec<&Text>| -> Vec<String> { l.into_iter().map(|k| e.rooms.get(k).map_or_else(|| k.to_string(), |r| r.name.to_string())).collect() };
        let stays = |k: &Text| new.contains(k) && matches!((place(was, h0, k), place(now, h, k)), (Some(a), Some(b)) if same(&a, &b));
        let left = named(was, old.iter().filter(|k| !stays(k)).collect());
        let came = named(now, new.iter().filter(|k| !stays(k)).collect());
        if left.is_empty() && came.is_empty() || users_walked_in(d, c, key).unwrap_or_default().is_empty() {
            continue;
        }
        let mut what = vec![];
        if !left.is_empty() {
            what.push(format!("nobody can be where {} {}", super::moves::listed(&left), if left.len() == 1 { "was" } else { "were" }));
        }
        if !came.is_empty() {
            let (isnt, it_is) = if came.len() == 1 { ("isn't", "it is") } else { ("aren't", "they are") };
            what.push(format!("{} {isnt} cut out of it where {it_is} now", super::moves::listed(&came)));
        }
        out.push(format!("Where people walk in {} is a part of your own, so it stayed as it was: {}. Undo, or draw the walkable space of {} anew and use Reset Manual Edit on it.", h.name, what.join(", and "), h.name));
    }
    out
}

// ------------------------------------------------------------------ the slab

/// What one sees of a platform, in the room's frame: `floor p1`, `side p1.2` and `under p1`, cut to its room's walls. Of a room that isn't one, its plain surfaces.
pub(super) fn slab(w: &Work, key: &Text, r: &Arc<RoomRecord>) -> Result<Surfaces, SohError> {
    let (Some(d), Some(piece), Some(host)) = (deck(w, key)?, piece_of(r), host_of(&w.rooms(), key)) else { return plain_surfaces(r) };
    if !r.surfaces.floor || d.out {
        return plain_surfaces(&Arc::new(RoomRecord { surfaces: RoomSurfaces { floor: false, walls: false, ceiling: false }, ..(**r).clone() }));
    }
    let ring = widened(&d.ring, &d.on.iter().map(|x| x[1]).collect::<Vec<_>>());
    let z = piece.floor.z;
    let (mut floor, mut under, mut sides) = (vec![], vec![], BTreeMap::<u32, Vec<Vec<Vec3>>>::new());
    let s = column(&ring, z - SLAB_FT, z)?.tidy()?;
    for f in &s.faces {
        let l: Vec<Vec3> = f.ring.iter().map(|i| s.at[*i as usize]).collect();
        if f.n[2].abs() > 0.5 {
            if f.n[2] > 0.0 { &mut floor } else { &mut under }.push(l);
            continue;
        }
        // The stretch it is of: the nearest that looks the same way. One that goes on to the wall is out of sight there.
        let mid = [0, 1].map(|k| l.iter().map(|p| p[k]).sum::<f64>() / l.len() as f64);
        let off = |i: usize| -> f64 {
            let (a, b) = (&d.ring[i], &d.ring[(i + 1) % d.ring.len()]);
            match outward(a, b) {
                Some(n) if n[0] * f.n[0] + n[1] * f.n[1] > 0.99 => hypot2((a[0] + b[0]) / 2.0 - mid[0], (a[1] + b[1]) / 2.0 - mid[1]),
                _ => f64::INFINITY,
            }
        };
        let Some(i) = (0..d.ring.len()).min_by(|x, y| off(*x).total_cmp(&off(*y))).filter(|i| d.on[*i][1] == 0.0) else { continue };
        sides.entry(d.of[i]).or_default().push(l);
    }
    let id = &piece.id;
    let named = std::iter::once((format!("floor {id}"), floor)).chain(sides.into_iter().map(|(k, l)| (format!("side {id}.{k}"), l))).chain([(format!("under {id}"), under)]);
    let mut out = surfaces_from(named)?;
    let to = invert_affine(&r.frame)?;
    let walls = round_of(w, &host)?.walls.iter().map(|m| transform_faces(m, &to)).collect::<Result<Vec<_>, _>>()?;
    if !walls.is_empty() {
        out = cut_to_hull(&out, &HullRound::of(&walls))?;
    }
    if at_hull(&*w.room(&host)?) == RoomHull::Trim {
        if let Some(hull) = hull_round(w, r)? {
            out = cut_to_hull(&out, &hull)?;
        }
    }
    Ok(out)
}

/// Whether a room is a platform on which nobody can stand anywhere in its room: nothing is made of it.
pub(super) fn is_out_of_room(w: &Work, key: &Text) -> Result<bool, SohError> {
    Ok(deck(w, key)?.is_some_and(|d| d.out))
}

/// The holes in a platform's underside: those in its floor, a slab lower and seen from below.
pub(super) fn openings_under(all: &[Opening]) -> Vec<Opening> {
    all.iter().filter(|o| in_floor(o)).map(|o| o.moved(&translation(&[0.0, 0.0, -SLAB_FT])).turned()).collect()
}

/// Whether an opening goes through the platform's floor and not through one of its unseen walls.
fn in_floor(o: &Opening) -> bool {
    o.at[10].abs() > 0.7
}

/// The unseen barrier in the middle of a platform, where nothing else stops people who come up through it from below: in a hull part the hull itself does. And where its slab is a Mesh, through which
/// the game lets every shot, since it stops them (AuScMesh::Sight, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:9765-9776, and AuScBarrier::Sight, 25635-25644).
pub(super) fn under(w: &Work, key: &Text, r: &Arc<RoomRecord>) -> Result<Option<WantedPart>, SohError> {
    let (Some(d), Some(piece)) = (deck(w, key)?.filter(|d| !d.out), piece_of(r)) else { return Ok(None) };
    // The ship without the one that is there, or it would hold itself.
    let own: Vec<PartId> = r.parts.iter().filter(|p| p.job == OwnedJob::Edge && p.key == *UNDER && !p.users).filter_map(|p| p.part).collect();
    let ship = w.design();
    let bare = if own.is_empty() { ship.clone() } else { ship.with_parts(ship.parts.after(ship.parts.iter().filter(|p| !own.contains(&p.id)).cloned().collect::<Vec<_>>().into())) };
    let mut free = !has_hull(&bare) || light_follows(r) && r.surfaces.floor;
    for p in d.places() {
        if free {
            break;
        }
        let at = |z: f64| apply_point(&d.frame, &[p[0], p[1], z]);
        for gear in [GearIs::Retracted, GearIs::Extended] {
            let shut = DesignState { doors: DoorsAre::Closed, gear, can_unlock_doors: true, apart: None };
            free = free || !path_blocked(&bare, &at(-SLAB_FT - 0.3), &at(0.3), &shut)?;
        }
    }
    if !free {
        return Ok(None);
    }
    let z = piece.floor.z - SLAB_FT / 2.0;
    let s = column(&d.ring, z, z + 1.0)?.tidy()?;
    let low: Vec<Vec<Vec3>> = s.faces.iter().filter(|f| f.n[2] < -0.5).map(|f| f.ring.iter().map(|i| s.at[*i as usize]).collect()).collect();
    let mut sheet = surfaces_from([(UNDER.to_owned(), low)])?;
    // Not across the stairs and ladders that come up through it.
    let holes: Vec<Opening> = openings_of(w.companion(), key)?.into_iter().map(|o| o.1).filter(|o| in_floor(o)).map(|o| o.moved(&translation(&[0.0, 0.0, -SLAB_FT / 2.0])).turned()).collect();
    if !holes.is_empty() {
        sheet = cut_openings(&sheet, &holes)?;
    }
    if sheet.faces.faces() == 0 {
        return Ok(None);
    }
    let group = r.light.first().map_or_else(|| r.name.to_string(), |l| l.group.to_string());
    Ok(Some(WantedPart { job: OwnedJob::Edge, key: UNDER.to_owned(), ty: BARRIER, faces: Some(sheet.faces), ends: None, facing: None, group, settings: JsMap::new(), surfaces: None }))
}

/// The key of that barrier, among a platform's edges.
const UNDER: &str = "under";

#[cfg(test)]
mod tests {
    use super::*;

    /// A room's space may be of several bodies, and an outline that turns inward need not meet each of them.
    #[test]
    fn what_lies_beside_an_outline_is_nothing_and_no_fault() {
        let turned = [[0.0, 0.0], [10.0, 0.0], [10.0, 4.0], [4.0, 4.0], [4.0, 10.0], [0.0, 10.0]];
        let block = |x: f64, y: f64| column(&[[x, y], [x + 3.0, y], [x + 3.0, y + 3.0], [x, y + 3.0]], 0.0, 5.0).unwrap();
        for (x, y) in [(20.0, 1.0), (6.0, 6.0), (-9.0, -9.0)] {
            assert!(within(block(x, y), &turned).unwrap().is_empty(), "{x}, {y}");
        }
        for (x, y, ft3) in [(1.0, 1.0, 45.0), (9.0, 1.0, 15.0), (3.0, 3.0, 25.0)] {
            assert!((within(block(x, y), &turned).unwrap().volume().abs() - ft3).abs() < 0.2, "{x}, {y}");
        }
    }

    /// A platform with its back at a wall that bends, whose stretches lie unlike distances off: no outline of it crosses itself, and none is smaller than the platform.
    #[test]
    fn no_outline_crosses_itself() {
        let mut seed = 5_u64;
        let mut any = || {
            seed = seed * 16807 % 2_147_483_647;
            seed as f64 / 2_147_483_647.0
        };
        // Round about the room, and bulging into it.
        for bulge in [1.0, -1.0] {
            let mut crossed = 0;
            for _ in 0..2000 {
                let (count, bend) = (1 + (any() * 6.0) as usize, any() * 0.25 * bulge);
                let mut way = std::f64::consts::PI * 1.5 - bend * (count - 1) as f64 / 2.0 + (any() - 0.5) * 0.6;
                let (mut ring, mut by) = (vec![[0.0, 0.0]], vec![]);
                let mut far = 0.6 + (any() * 12.0).floor() * 0.5;
                for i in 0..count {
                    let long = 0.4 + any() * 4.0;
                    ring.push([ring[i][0] + crate::js::jsmath::cos(way) * long, ring[i][1] + crate::js::jsmath::sin(way) * long]);
                    way += bend;
                    by.push(far);
                    far = (far + ((any() * 3.0).floor() - 1.0) * 0.5).max(0.6);
                }
                let front = ring.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max) + 1.0 + any() * 20.0;
                ring.extend([[front, ring[count][1]], [front, 0.0]]);
                by.extend([0.0; 3]);
                if crossing(&ring).is_some() {
                    continue;
                }
                crossed += u32::from(crossing(&moved_out(&ring, &by, &vec![false; ring.len()])).is_some());
                let out = widened(&ring, &by);
                assert!(crossing(&out).is_none() && area_twice(&out) >= area_twice(&ring) - 1e-6, "{ring:?} by {by:?}: {out:?}");
            }
            assert!(crossed > 200, "only {crossed} would have crossed");
        }
    }
}
