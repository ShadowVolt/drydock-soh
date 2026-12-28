// SPDX-License-Identifier: MIT
//! Rooms by hand: what of a room is under the pointer (grab.rs), what a pull of it will be (means.rs), and the one edit that makes it, `pullRoom` (pieces.rs for rooms of pieces,
//! openings and whole rooms, ways.rs for hallways). A room whose space is a body has its own answers in body_room.rs.
//!
//! - **A pull is one edit** and runs today's inside itself, by their functions: `make::reshape`, `moves::move_shapes`, `corridors::draw` and `give_run`, `steps::add_steps`. Only a joint that
//!   moves goes through its op (`also`).
//! - **It is worked out before it is made.** `pieces::plan` and `ways::plan` give a `Plan` from the record alone: what it is, and what to do or why not. `pull_means` stops there; the
//!   edit goes on with `make`.
//! - **What is held names the thing and not a place on it** (`Grab::of`), so a pull means the same when a step has come between. `of` is one of
//!   'p1.2' (side 2 of piece p1), 'p1.floor', 'p1.ceiling', 'p1.2/floor' and 'p1.2/ceiling' (edges), 'l3' (a leg), 'start' and 'end' (of a run), 'l3.left' and 'l3.right' (a leg's
//!   walls), 'l3.floor', 'link-4.top', '.bottom', '.left', '.right' (a rim's sides, seen from inside the room held), 'a7' and 'n12' (an area and a line of a body), 'hull' (a wall of a
//!   model, by the place alone). `Named` reads it.
//! - **Everything works in the room's frame** and by the down there, so a tilted room and one upside down are pulled as an upright one is.
//! - **A platform is a room of its own** (platforms.rs) that is held by its floor and that floor's edges. It is what a wall or a sill pulled inward becomes where the room can't have a
//!   ledge or a balcony of its own, or shouldn't: where people float, and at a round wall, a hallway's or a model's.
//! - **A pull that comes to nonsense** is refused with its reason, in a sentence, and `pull_means` says the same words in `why`.

pub(super) mod along;
pub mod grab;
mod legs;
pub mod means;
mod pieces;
mod section;
pub(super) mod skin;
mod ways;

use self::grab::{room_grab, room_named, thing};
use self::means::{Do, Pull};
use super::cuts::link_closes;
use super::corridors::{draw, give_run, join_end, run_notes};
use super::extent::{is_filled, refuse, room_bounds};
use super::given::{Outline, RoomRef};
use super::links::{add_joint, shut, JointKind, LinkSpec, SetRoomLink, Side};
use super::make::{look_now, make_room, remake, reshape, Remake, NewShapeOpts, RoomOpts, RoomShape, SpaceShape, StarterShape};
use super::moves::{and_inside, move_rooms, move_shapes};
use super::platforms::{platform_of, with_platform, Platform, PlatformOpts};
use super::shape::{own_walked, pieces_of, Starter};
use super::steps::{add_steps, Foot, StepsKind, StepsSpec};
use super::work::Work;
use crate::companion::{Ceiling, GravityArea, InteriorLight, LinkEnd, Piece, RoomRecord, RoomSurfaces, Slope, Space, Text, Walked};
use crate::format::errors::SohError;
use crate::model::edit::{run, Cx, Edit, Made, Op, State};
use crate::model::mat4::{apply_point, invert_affine, Mat4};
use crate::planned::Makers;
use crate::vec3::{distance, dot, scale, Vec2, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("pullRoom", |a, _| Ok(Arc::new(PullRoom { grab: a.typed(0, "pullRoom: grab")?, to: a.typed(1, "pullRoom: to")? })));
}

named! {
    /// What of a room is held.
    pub enum Held {
        Wall = "wall", Floor = "floor", Ceiling = "ceiling",
        /// The end wall of a hallway.
        End = "end",
        /// Where a wall meets a floor or a ceiling, and the open edge of a ledge.
        Edge = "edge",
        /// The line where a slope begins or ends.
        Break = "break",
        /// The upright edge beside a hallway's end.
        Post = "post",
        /// A side of an opening's rim; its foot, more than 3 ft over the floor of the room it opens into or where people float there, is the sill.
        Rim = "rim", Sill = "sill",
        /// The middle of a hallway's leg.
        Middle = "middle",
        /// An end of a stretch picked on a wall.
        Stretch = "stretch",
    }
}

named! {
    /// What a pull makes.
    pub enum As {
        Bay = "bay", Hallway = "hallway", Room = "room", Ledge = "ledge",
        /// A part of the floor that lies higher, solid beneath.
        Raised = "raised",
        /// A floor that stands in the room by itself, with a gravity of its own (platforms.rs).
        Platform = "platform",
        Wall = "wall", Slope = "slope", Stairs = "stairs", Tiers = "tiers", Balcony = "balcony", Height = "height",
        Opening = "opening", Move = "move", Longer = "longer", Bend = "bend", Twist = "twist", Closed = "closed",
    }
}

named! {
    /// Which of a room's two spaces is meant.
    pub enum Which { Seen = "seen", Walked = "walked" }
}

by_name!(Held, As, Which);

bag! {
    /// Where the pointer is.
    pub struct GrabAsk {
        needs {
            at: Vec3 = "at",
            /// From there to the viewer.
            toward: Vec3 = "toward",
            /// How near to an edge still takes the edge.
            near_ft: f64 = "nearFt",
        }
        may {
            /// Of several there, this one.
            room: RoomRef = "room",
            /// The wall is picked, so all of it is meant.
            whole: bool = "whole",
            /// This one thing of `room`, wherever the pointer is.
            of: Text = "of",
            stretch: Vec2 = "stretch",
            /// The space that is seen when left out.
            space: Which = "space",
        }
    }
}

bag! {
    /// A thing of a room that can be pulled, as `room_grab` found it. The page hands it back as it got it.
    pub struct Grab {
        needs {
            held: Held = "held",
            /// By its key, or for one that Drydock doesn't keep yet by the lowest number of its parts.
            room: RoomRef = "room",
            of: Text = "of",
            at: Vec3 = "at",
            /// Out of the room, and the up there.
            out: Vec3 = "out",
            up: Vec3 = "up",
            /// From where to where along the thing it goes, in feet from its middle.
            stretch: Vec2 = "stretch",
            /// What turns white, in the ship.
            lines: Vec<Vec<Vec3>> = "lines",
            /// Drydock doesn't keep the room yet. The page puts adoptRoom in front of the pull.
            found: bool = "found",
            /// All of the wall is meant, not a stretch of it.
            whole: bool = "whole",
        }
        may {
            /// Which of the room's two spaces it is of: the seen one when left out.
            space: Which = "space",
        }
    }
}

bag! {
    /// How far a thing is pulled.
    #[derive(Default)]
    pub struct PullTo {
        may {
            /// In the ship.
            by: Vec3 = "by",
            turn_deg: f64 = "turnDeg",
            /// To the side, and up.
            bend_deg: Vec2 = "bendDeg",
            /// What it is to be, where a pull can mean several.
            what: As = "as",
            /// On both sides of the ship, as twins.
            twin: bool = "twin",
            /// A hallway's ends stay closed where they meet a room.
            walled: bool = "walled",
            /// Where a platform comes of it: the walked parts of its room that the user made are made again by Drydock, cut round the platform. The user's yes, as in `makeRoom`.
            walked_too: bool = "walkedToo",
        }
    }
}

/// What a room costs the game in a bend or a twist.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct WalkedCost {
    /// The walked parts it will have.
    pub parts: u32,
    /// Whether crew still go there.
    pub crew: bool,
}

/// What a pull will be, before it is let go.
#[derive(Clone, PartialEq, Debug)]
pub struct PullMeans {
    pub what: As,
    /// What one click could make of it instead.
    pub others: Vec<As>,
    /// The length that stands at the pointer and can be typed; for a twist and a bend the degrees.
    pub feet: f64,
    /// The key of the room it will join.
    pub joins: Option<Text>,
    /// Where a bend or a twist decides it.
    pub walked: Option<WalkedCost>,
    /// Why nothing comes of it, as the pull itself would refuse it.
    pub why: Option<String>,
}

/// What `Grab::of` names.
#[derive(Clone, PartialEq, Debug)]
pub enum Named {
    /// A side of a piece, a wall of a leg.
    Wall(Text),
    Floor(Text),
    Ceiling(Text),
    /// Where that wall meets the floor (`true`) or the ceiling.
    Edge { wall: Text, floor: bool },
    Leg(Text),
    Start,
    End,
    Rim { link: Text, side: RimSide },
    Area(u32),
    Line(u32),
}

named! {
    /// A side of an opening's rim, seen from inside the room that is held.
    pub enum RimSide { Top = "top", Bottom = "bottom", Left = "left", Right = "right" }
}

/// Reads `Grab::of`; None for one that no version wrote.
pub fn named_in(of: &Text) -> Option<Named> {
    let s = of.as_str()?;
    let number = |s: &str| s.parse::<u32>().ok().filter(|n| *n > 0);
    if let Some((wall, end)) = s.split_once('/') {
        return ["floor", "ceiling"].contains(&end).then(|| Named::Edge { wall: wall.into(), floor: end == "floor" });
    }
    match s {
        "start" => return Some(Named::Start),
        "end" => return Some(Named::End),
        grab::HULL => return Some(Named::Wall(of.clone())),
        _ => {}
    }
    let Some((of, what)) = s.rsplit_once('.') else {
        return match s.split_at_checked(1)? {
            ("a", n) if number(n).is_some() => number(n).map(Named::Area),
            ("n", n) if number(n).is_some() => number(n).map(Named::Line),
            _ => Some(Named::Leg(s.into())),
        };
    };
    Some(match what {
        "floor" => Named::Floor(of.into()),
        "ceiling" => Named::Ceiling(of.into()),
        _ if of.starts_with("link-") => Named::Rim { link: of.into(), side: RimSide::from_name(what)? },
        _ => Named::Wall(s.into()),
    })
}

/// Pulls a thing of a room and makes what that means.
#[derive(Clone)]
pub struct PullRoom {
    pub grab: Grab,
    pub to: PullTo,
}

impl Op for PullRoom {
    fn label(&self) -> String {
        means::label(&self.grab, &self.to).to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let room = w.key(&self.grab.room)?;
        // Whether people float there and what stands behind a wall are known only now.
        let what = match self.to.what {
            Some(what) => what,
            None => means::pull_means(before.design(), before.companion(), &self.grab, &self.to)?.what,
        };
        pull(&mut w, &room, &self.grab, &self.to)?;
        Ok(w.finish(before).named(means::name(what).to_owned()))
    }
}

/// The pull, for a room that Drydock keeps, and with `twin` the same on the ship's other side.
pub(super) fn pull(w: &mut Work, room: &Text, grab: &Grab, to: &PullTo) -> Result<(), SohError> {
    let keys = |w: &Work| w.rooms().rooms.iter().map(|(k, _)| k.clone()).collect::<Vec<Text>>();
    if grab.held == Held::Middle {
        if let Some(twin) = super::twins::twin_of(&w.rooms(), room)? {
            return bend_both(w, room, &twin, grab, to);
        }
    }
    let at_start = keys(w);
    let other = if to.twin == Some(true) { other_side(w, room, grab, to)? } else { Other::Itself };
    one_side(w, room, grab, to)?;
    let here = keys(w);
    let new: Vec<Text> = here.iter().filter(|k| !at_start.contains(k)).cloned().collect();
    let across = match other {
        Other::Itself => return Ok(()),
        Other::Nothing { whole } => {
            if whole || !new.is_empty() {
                w.note(ONE_SIDE);
            }
            return Ok(());
        }
        Other::There(x) => x,
    };
    // Twins follow each other in their own shape at the end of the step (twins.rs). What is made beside one isn't theirs, so it is pulled there as well.
    if across.key != *room && new.is_empty() {
        return Ok(());
    }
    // One room's floor, a ceiling and a wall across the middle went with the first pull already.
    let Some(there) = untouched(w, &across)? else { return Ok(()) };
    one_side(w, &across.key, &there, &across.to)?;
    let beyond: Vec<Text> = keys(w).into_iter().filter(|k| !here.contains(k)).collect();
    pair_new(w, &new, &beyond)
}

const ONE_SIDE: &str = "The other side of the ship has no such place, so this was made on one side alone.";

/// Makes twins of the rooms that came on both sides, where they are each other's mirror image: one that met a neighbor and stopped there isn't.
fn pair_new(w: &mut Work, new: &[Text], beyond: &[Text]) -> Result<(), SohError> {
    let mut left = beyond.to_vec();
    for a in new {
        let r = w.room(a)?;
        let mut at = None;
        for (i, b) in left.iter().enumerate() {
            if super::twins::is_across(&r, &*w.room(b)?) {
                at = Some(i);
                break;
            }
        }
        if let Some(i) = at {
            super::twins::pair(w, a, &left.remove(i));
        }
    }
    Ok(())
}

/// Bends a hallway and its twin, each by its own leg. A bend gives the room another frame and may make rooms of its other legs, which one that only follows can't be told apart from a
/// room that was turned. Where the other can't be bent so, the two part.
fn bend_both(w: &mut Work, room: &Text, twin: &Text, grab: &Grab, to: &PullTo) -> Result<(), SohError> {
    let keys = |w: &Work| w.rooms().rooms.iter().map(|(k, _)| k.clone()).collect::<Vec<Text>>();
    let over = super::twins::over_middle;
    let there = {
        let (d, c) = (w.design(), w.companion());
        let legs = |k: &Text| -> Result<Vec<Grab>, SohError> {
            let Some(r) = room_named(d, c, &RoomRef::Key(k.clone()), Which::Seen)? else { return Ok(vec![]) };
            let ids: Vec<Text> = r.run().map_or(vec![], |run| run.legs.iter().map(|l| l.id.clone()).collect());
            Ok(ids.iter().map(|id| thing(d, c, &r, id, None, true)).collect::<Result<Vec<_>, _>>()?.into_iter().flatten().collect())
        };
        let mine = legs(room)?.into_iter().find(|g| g.of == grab.of);
        // By its name, and where two were paired whose legs have others, by its place.
        mine.and_then(|mine| {
            let far = |g: &Grab| distance(&over(&mine.at), &g.at) + if g.of == mine.of { 0.0 } else { 0.01 };
            legs(twin).ok()?.into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).map(|g| (g, mine.out))
        })
    };
    let at_start = keys(w);
    one_side(w, room, grab, to)?;
    let here = keys(w);
    let Some((there, left)) = there else { return Ok(()) };
    // To the left of the one's way is to the right of the other's, unless that runs the other way.
    let side = if dot(&over(&left), &there.out) < 0.0 { -1.0 } else { 1.0 };
    let to = PullTo { by: to.by.map(|v| over(&v)), turn_deg: None, bend_deg: to.bend_deg.map(|b| [b[0] * side, b[1]]), what: to.what, twin: None, walled: to.walled, walked_too: to.walked_too };
    let mut tried = w.clone();
    match one_side(&mut tried, twin, &Grab { space: grab.space, ..there }, &to) {
        Ok(()) => *w = tried,
        Err(why) => return super::twins::part_twins(w, room, &super::twins::clause(&why)),
    }
    let new: Vec<Text> = here.iter().filter(|k| !at_start.contains(k)).cloned().collect();
    let beyond: Vec<Text> = keys(w).into_iter().filter(|k| !here.contains(k)).collect();
    pair_new(w, &new, &beyond)
}

/// What a pull has on the ship's other side.
enum Other {
    /// The thing itself: it lies across the middle.
    Itself,
    /// Nothing of the kind. `whole`: although the room is on both sides.
    Nothing { whole: bool },
    There(Box<Across>),
}

/// The same thing on the ship's other side: the room it is of, how to find it there, what it was before the pull, and the pull as it is seen in a mirror.
struct Across {
    key: Text,
    ask: GrabAsk,
    was: Grab,
    to: PullTo,
}

fn other_side(w: &Work, room: &Text, grab: &Grab, to: &PullTo) -> Result<Other, SohError> {
    let e = w.rooms();
    let key = match super::twins::twin_of(&e, room)? {
        Some(k) => k,
        None => {
            let r = w.room(room)?;
            // A model lies where its parts do.
            let [lo, hi] = match section::model_of(&r.seen).and_then(|_| room_bounds(Some(w.design()), &r)) {
                Some(b) => [b.min[0], b.max[0]],
                None => super::twins::reach(&r),
            };
            if lo > -0.01 || hi < 0.01 {
                return Ok(Other::Nothing { whole: false });
            }
            if grab.at[0].abs() < 0.1 {
                return Ok(Other::Itself);
            }
            room.clone()
        }
    };
    let over = super::twins::over_middle;
    let ask = GrabAsk {
        at: over(&grab.at),
        toward: scale(&over(&grab.out), -1.0),
        near_ft: if matches!(grab.held, Held::Wall | Held::Stretch | Held::Floor | Held::Ceiling | Held::End) { 0.0 } else { 0.05 },
        room: Some(RoomRef::Key(key.clone())),
        whole: Some(grab.whole),
        of: None,
        // Along a wall the positive way is the other one in the mirror.
        stretch: Some([-grab.stretch[1], -grab.stretch[0]]),
        space: grab.space,
    };
    // A hallway's side is its left on both sides of the ship.
    let to = PullTo { by: to.by.map(|v| over(&v)), turn_deg: to.turn_deg.map(|x| -x), bend_deg: to.bend_deg.map(|b| [-b[0], b[1]]), what: to.what, twin: None, walled: to.walled, walked_too: to.walked_too };
    let held = if grab.held == Held::Stretch { Held::Wall } else { grab.held };
    let Some(was) = room_grab(w.design(), w.companion(), &ask)?.filter(|g| g.held == held) else { return Ok(Other::Nothing { whole: key == *room }) };
    // A model's wall counts its stretch from the place it was taken at, any other from its middle.
    let far = if grab.of == *grab::HULL { distance(&was.at, &grab.at) } else { 0.0 };
    let apart = held == Held::Wall && !grab.whole && was.stretch[1].min(grab.stretch[1]) - was.stretch[0].max(grab.stretch[0]) - far < 0.01;
    if key == *room && was.of == grab.of && !apart {
        return Ok(Other::Itself);
    }
    Ok(Other::There(Box::new(Across { key, ask, was, to })))
}

/// The thing on the other side as it is after the first pull; None when that took it along.
fn untouched(w: &Work, x: &Across) -> Result<Option<Grab>, SohError> {
    let (d, c) = (w.design(), w.companion());
    let Some(mut g) = room_grab(d, c, &x.ask)?.filter(|g| g.held == x.was.held) else { return Ok(None) };
    if let (Held::Wall, false, true, Some([a, .., b])) = (g.held, g.whole, g.of != *grab::HULL, x.was.lines.first().map(|l| &l[..])) {
        // The wall may be another by now, with another middle: the stretch is told by its places.
        let Some(r) = room_named(d, c, &g.room, g.space.unwrap_or(Which::Seen))? else { return Ok(None) };
        let to_room = invert_affine(&r.r.frame)?;
        let Some(s) = r.strip(&g.of, false)? else { return Ok(None) };
        let [a, b] = [a, b].map(|p| s.nearest(&apply_point(&to_room, p)));
        let Some(again) = thing(d, c, &r, &g.of, Some([a, b]), false)? else { return Ok(None) };
        g = Grab { at: x.was.at, space: g.space, ..again };
    }
    let ends = |g: &Grab| g.lines.iter().flat_map(|l| [l.first().copied(), l.last().copied()]).flatten().collect::<Vec<Vec3>>();
    let (a, b) = (ends(&x.was), ends(&g));
    Ok((a.len() == b.len() && a.iter().zip(&b).all(|(p, q)| distance(p, q) < 0.02)).then_some(g))
}

fn one_side(w: &mut Work, room: &Text, grab: &Grab, to: &PullTo) -> Result<(), SohError> {
    let was = w.room(room)?;
    if means::by_its_points(&was.seen, grab, to) {
        return super::body_room::pull_body(w, room, grab, to);
    }
    let does = {
        let (d, c) = (w.design().clone(), w.companion().clone());
        pieces::plan(&Pull::new(&d, &c, &Grab { room: RoomRef::Key(room.clone()), ..grab.clone() }, to)?)?.does?
    };
    let does = if to.walled == Some(true) { closed(does) } else { does };
    let stood = along::standing(w, room, grab, to, &does)?;
    let alone = grab.space == Some(Which::Seen) && shapes(&does);
    if alone {
        stays_walked(w, room)?;
    }
    if let Some(p) = platform_of(&was).filter(|p| p.whole && shapes(&does)) {
        // One that goes from wall to wall has the outline of its room, and no edge of its own to pull.
        let r = w.room(room)?;
        w.set_room(room, RoomRecord { extra: with_platform(r.extra.clone(), Some(&Platform { whole: false, ..p })), ..(*r).clone() });
    }
    w.outside_later = stood.is_some();
    make(w, room, does, if alone { &STAYS } else { &ALONG })?;
    w.outside_later = false;
    if let Some(stood) = stood {
        along::carry(w, room, stood)?;
    }
    let now = w.room(room)?;
    crate::interior::players::note_low(w, &was, &now);
    Ok(())
}

/// A space of its own that Drydock didn't make goes along with what is pulled, as with every drag in the tab: the hand is on the room, and the room's shape is what it changes.
const ALONG: NewShapeOpts = NewShapeOpts { walked_too: Some(true) };
/// What one sees was picked by itself: where people can be stays.
const STAYS: NewShapeOpts = NewShapeOpts { walked_too: None };

/// The same without the opening of a hallway's end that comes to a room.
fn closed(does: Do) -> Do {
    match does {
        Do::Join(_) => Do::Nothing,
        Do::Many(all) => Do::Many(all.into_iter().map(closed).collect()),
        x => x,
    }
}

/// Whether a pull gives the room another shape of what one sees.
fn shapes(does: &Do) -> bool {
    match does {
        Do::Space { room: None, which: Which::Seen, .. } | Do::Floors(_) | Do::Walls { .. } | Do::Run { .. } => true,
        Do::Many(all) => all.iter().any(shapes),
        Do::Legs { .. } => true,
        _ => false,
    }
}

/// Gives a room whose people go by what is seen a space of its own for them, as it is now, so that a new shape leaves it.
fn stays_walked(w: &mut Work, room: &Text) -> Result<(), SohError> {
    let r = w.room(room)?;
    if let Some(own) = own_walked(&r)? {
        w.set_room(room, RoomRecord { walked: Walked::Space(Box::new(own)), ..(*r).clone() });
    }
    Ok(())
}

fn make(w: &mut Work, room: &Text, does: Do, along: &NewShapeOpts) -> Result<(), SohError> {
    match does {
        Do::Nothing => Ok(()),
        Do::Many(all) => all.into_iter().try_for_each(|x| make(w, room, x, along)),
        Do::Space { room: other, which, space, frame, gravity } => {
            let key = other.as_ref().unwrap_or(room);
            turn_down(w, key, gravity)?;
            let r = w.room(key)?;
            let shape = match which {
                Which::Seen => SpaceShape { seen: space, walked: None, frame },
                Which::Walked => SpaceShape { seen: r.seen.clone(), walked: Some(Walked::Space(Box::new(space))), frame },
            };
            reshape(w, key, &RoomShape::Space(shape), along)
        }
        Do::Floors(l) => {
            let was = w.room(room)?;
            along::joints(w, room, pieces_of(&was.seen), &l, true)?;
            reshape(w, room, &RoomShape::Space(SpaceShape { seen: Space::Pieces(l.clone()), walked: None, frame: None }), along)?;
            w.by_hand.clear();
            along::joints(w, room, pieces_of(&was.seen), &l, false)
        }
        Do::Drum(l) => {
            let own = Walked::Space(Box::new(Space::Pieces(l.clone())));
            reshape(w, room, &RoomShape::Space(SpaceShape { seen: Space::Pieces(l), walked: Some(own), frame: None }), along)
        }
        Do::Walls { moves, along: with } => move_shapes(w, &moves, &with, along),
        Do::Run { run, gravity } => {
            turn_down(w, room, gravity)?;
            // Its ends that open whole into their rooms are worked out anew with it (open_ends.rs).
            give_run(w, room, &run, along)?;
            run_notes(w, room)
        }
        Do::Legs { bent, rest } => {
            let keys = legs::part_off(w, room, &rest.iter().map(|x| &x.0).collect::<Vec<_>>())?;
            for (k, (_, by, _)) in keys.iter().zip(&rest) {
                let moves: Vec<(Text, Mat4)> = and_inside(&w.rooms(), vec![k.clone()]).into_iter().map(|k| (k, *by)).collect();
                move_rooms(w, &moves)?;
            }
            make(w, room, *bent, along)?;
            keys.iter().zip(&rest).try_for_each(|(k, (.., end))| join_end(w, k, *end).map(|_| ()))
        }
        Do::Hall(spec) => {
            let key = draw(w, &spec)?;
            // The end of it that is drawn at a hull's wall may find too little of that before it.
            let joined = w.rooms().links.iter().find(|(_, l)| l.ends.iter().any(|x| matches!(x, LinkEnd::Room { room, .. } if *room == key))).map(|x| x.0.clone());
            let r = w.room(room)?;
            if spec.walled == Some(true) || !is_filled(&r) {
                return Ok(());
            }
            let Some(link) = joined else {
                return refuse(format!("the hallway wouldn't open into {}: the hull leans or bends too far there over the hallway's height. Pull it out where the hull is steeper, or where it is higher", r.name));
            };
            // A hole that can't be closed as it was cut is closed across its rim for the room's space, which may end elsewhere then: near the end of a hull as far off as nobody gets to it.
            if !link_closes(w, &w.link(&link)?)? {
                remake(w, &Remake { rooms: vec![room.clone()], links: vec![link.clone()], quiet: vec![room.clone()], ..Remake::default() })?;
            }
            if shut(w, &link)? {
                return refuse(format!("the hallway wouldn't open into {}: in the hull right behind it people have no room to walk. Pull it out higher up the wall, or where the hull is wider", r.name));
            }
            Ok(())
        }
        Do::Beside { size, frame, at, outline, end } => {
            let r = w.room(room)?;
            let plain = look_now(w.design(), &r.extra, &r.parts).is_some_and(|l| l.plain);
            let shown = r.surfaces.floor || r.surfaces.walls || r.surfaces.ceiling || !r.parts.iter().any(|p| p.users);
            let surfaces = if shown { r.surfaces } else { RoomSurfaces { floor: true, walls: true, ceiling: true } };
            let opts = RoomOpts { name: Some("Room".into()), surfaces: Some(surfaces), light: Some(r.light.first().map_or(InteriorLight::Bright, |l| l.light)), flat_color: Some(plain), ..RoomOpts::default() };
            let key = make_room(w, &RoomShape::Starter(StarterShape { kind: Starter::Box, size, frame: Some(frame) }), &opts)?;
            match end {
                Some(end) => join_end(w, room, end).map(|_| ()),
                None => open(w, room, &key, at, outline),
            }
        }
        Do::Open { to, at, outline } => open(w, room, &to, at, outline),
        Do::Join(end) => join_end(w, room, end).map(|_| ()),
        Do::Room(m) => {
            let keys = and_inside(&w.rooms(), vec![room.clone()]);
            let moves: Vec<(Text, Mat4)> = keys.into_iter().map(|k| (k, m)).collect();
            move_rooms(w, &moves)
        }
        Do::Joint { link, patch } => also(w, SetRoomLink { link, patch: *patch }),
        Do::Platform { host, frame, outline, joint, walked_too } => {
            let r = w.room(&host)?;
            let level = |z| Slope { z, x: 0.0, y: 0.0 };
            // Its top goes up to that of its room, which platforms.rs `settle` knows.
            let floor = Piece { id: "p1".into(), outline, floor: level(0.0), ceiling: Ceiling::Slope(level(pieces::LEDGE_CLEAR_FT)) };
            let shape = SpaceShape { seen: Space::Pieces(vec![floor]), walked: None, frame: Some(frame) };
            let opts = RoomOpts {
                name: Some("Platform".into()),
                surfaces: Some(RoomSurfaces { floor: true, walls: false, ceiling: false }),
                light: Some(r.light.first().map_or(InteriorLight::Bright, |l| l.light)),
                flat_color: Some(look_now(w.design(), &r.extra, &r.parts).is_some_and(|l| l.plain)),
                platform: Some(PlatformOpts { room: RoomRef::Key(host), gravity_height: None, whole: None, joint, walked_too }),
                ..RoomOpts::default()
            };
            make_room(w, &RoomShape::Space(shape), &opts).map(|_| ())
        }
        Do::Stairs { from, to, width } => {
            let foot = |at: Vec3| Foot { room: RoomRef::Key(room.clone()), at };
            add_steps(w, &StepsSpec { kind: StepsKind::Stairs, from: foot(from), to: foot(to), width: Some(width), riser: None }).map(|_| ())
        }
    }
}

fn turn_down(w: &mut Work, room: &Text, gravity: Option<Vec<GravityArea>>) -> Result<(), SohError> {
    if let Some(gravity) = gravity {
        let r = w.room(room)?;
        if r.gravity != gravity {
            w.set_room(room, RoomRecord { gravity, ..(*r).clone() });
        }
    }
    Ok(())
}

/// An opening from one room into another, its +z into the first.
fn open(w: &mut Work, from: &Text, to: &Text, at: Mat4, outline: Outline) -> Result<(), SohError> {
    let spec = LinkSpec { kind: JointKind::Opening, from: RoomRef::Key(from.clone()), to: Side::Room(RoomRef::Key(to.clone())), at, outline, door: None, crew: None, outer: None, hold: None };
    add_joint(w, &spec).map(|_| ())
}

/// Runs an edit on the work so far, as a part of it: one whose function isn't to be had without its state.
fn also(w: &mut Work, op: impl Op + 'static) -> Result<(), SohError> {
    let done = run(&Edit::internal(Arc::new(op)), &w.state(), &mut Cx::default())?;
    w.after_tool(Made::new(done.state.design().clone(), done.told).moving(done.motions))?;
    let after = done.state.companion().clone();
    w.change_companion(|c| *c = (*after).clone());
    Ok(())
}
