// SPDX-License-Identifier: MIT
//! What a pull means: the plan's two tables, in one place that the edit, its label and the line at the pointer all ask, so that they never differ.
//!
//! `plan` works a pull out without making anything: what it is, how far it goes, and what has to be done (`Do`) or why it can't be. The page asks that much while a drag goes on, and
//! the edit does it.

use super::grab::{room_grab, room_named, thing, Room, HULL};
use super::section::bowed;
use super::skin::nearest_on;
use super::{named_in, pieces, As, Grab, GrabAsk, Held, Named, PullMeans, PullTo, WalkedCost, Which};
use crate::companion::{Companion, Corner, GravityArea, LinkEnd, Piece, RoomRecord, Run, Space, Text, Walked};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::interior::corridors::DrawnCorridor;
use crate::interior::extent::turned;
use crate::interior::given::{Outline, RoomRef};
use crate::interior::links::LinkPatch;
use crate::interior::moves::{PieceMoved, SideMoved};
use crate::interior::platforms::platform_of;
use crate::interior::contents::side_ends;
use crate::interior::runs::RunEnd;
use crate::interior::shape::pieces_of;
use crate::model::mat4::{apply_point, apply_vector, invert_affine, Mat4};
use crate::vec3::{add, add_scaled, distance, dot, mid, scale, sub, Vec3};
use std::sync::Arc;

/// A wall that stands off the straight way between its ends by more than this is round.
pub(super) const ROUND_FT: f64 = 0.05;

/// A pull as it is worked out: the ship, the thing held and the room it is of.
#[derive(Clone)]
pub(super) struct Pull<'a> {
    pub d: &'a Arc<Design>,
    pub c: &'a Arc<Companion>,
    pub room: Room,
    pub grab: Grab,
    pub to: PullTo,
    /// How far, in the room's frame.
    pub by: Vec3,
}

/// What has to be done for a pull, on the room it is of unless it names another. Places are in the ship.
pub(super) enum Do {
    Nothing,
    /// Another shape for one of a room's spaces. `gravity` is in the frame the room has now.
    Space { room: Option<Text>, which: Which, space: Space, frame: Option<Mat4>, gravity: Option<Vec<GravityArea>> },
    /// The seen space with a level floor that went up or down, or got another edge: a raised floor. The openings that stand on it go with it.
    Floors(Vec<Piece>),
    /// One round room round an axis, walked on its wall.
    Drum(Vec<Piece>),
    /// Walls that move with what is on them.
    Walls { moves: Vec<SideMoved>, along: Vec<PieceMoved> },
    /// Another path for a hallway.
    Run { run: Run, gravity: Option<Vec<GravityArea>> },
    /// One leg of several bent, and the others hallways of their own from now on, each with its move in the ship and the end of it that opens into the bent one.
    Legs { bent: Box<Do>, rest: Vec<(Run, Mat4, RunEnd)> },
    /// A hallway, open at its ends into the rooms that are there.
    Hall(Box<DrawnCorridor>),
    /// A room of its own that this one opens into; `end`: that end of the hallway this one is, whole.
    Beside { size: Vec3, frame: Mat4, at: Mat4, outline: Outline, end: Option<RunEnd> },
    /// An opening from this room into another; `at` has its +z into this one.
    Open { to: Text, at: Mat4, outline: Outline },
    /// An end of the hallway opens into the room it has come to.
    Join(RunEnd),
    Room(Mat4),
    Joint { link: Text, patch: Box<LinkPatch> },
    Stairs { from: Vec3, to: Vec3, width: f64 },
    /// A platform in the room `host`. `frame` leads to the ship, with its origin on the platform's floor and +z up there; `joint` opens onto the platform from then on.
    Platform { host: Text, frame: Mat4, outline: Vec<Corner>, joint: Option<Text>, walked_too: Option<bool> },
    Many(Vec<Do>),
}

pub(super) struct Plan {
    pub what: As,
    pub others: Vec<As>,
    pub feet: f64,
    pub joins: Option<Text>,
    pub walked: Option<WalkedCost>,
    pub does: Result<Do, SohError>,
}

impl Plan {
    pub fn new(what: As, feet: f64, does: Result<Do, SohError>) -> Plan {
        Plan { what, others: vec![], feet, joins: None, walked: None, does }
    }
}

impl<'a> Pull<'a> {
    pub fn new(d: &'a Arc<Design>, c: &'a Arc<Companion>, grab: &Grab, to: &PullTo) -> Result<Pull<'a>, SohError> {
        let gone = || SohError::new("the room that was held isn't in this ship any more. Nothing was changed.");
        let room = room_named(d, c, &grab.room, which_of(grab, c))?.ok_or_else(gone)?;
        let all = to.by.iter().flatten().chain(&to.turn_deg).chain(to.bend_deg.iter().flatten()).chain(&grab.stretch).chain(&grab.at);
        if all.into_iter().any(|x| !x.is_finite()) {
            return Err(SohError::new("pullRoom: how far must be numbers. Nothing was changed."));
        }
        let (room, grab) = own_space(room, grab)?;
        let by = turned(&invert_affine(&room.r.frame)?, &to.by.unwrap_or([0.0; 3]));
        Ok(Pull { d, c, room, grab, to: to.clone(), by })
    }

    /// The same pull on another thing of the room.
    pub fn of(&self, wall: &Text) -> Pull<'a> {
        Pull { grab: Grab { of: wall.clone(), ..self.grab.clone() }, ..self.clone() }
    }

    /// These pieces for the space that is held.
    pub fn space(&self, pieces: Vec<Piece>) -> Do {
        Do::Space { room: None, which: self.room.which, space: Space::Pieces(pieces), frame: None, gravity: None }
    }

    /// The same where the floor before a joint may have another height.
    pub fn floors(&self, pieces: Vec<Piece>) -> Do {
        if self.room.which == Which::Seen { Do::Floors(pieces) } else { self.space(pieces) }
    }
}

/// The space a thing held is of. A platform's two have one floor and one outline (platforms.rs `settle`), so it is always held by the one that is seen.
fn which_of(grab: &Grab, c: &Arc<Companion>) -> Which {
    let platform = || matches!(&grab.room, RoomRef::Key(k) if c.rooms.as_ref().and_then(|e| e.rooms.get(k)).is_some_and(|r| platform_of(r).is_some()));
    grab.space.filter(|_| !platform()).unwrap_or(Which::Seen)
}

/// Where people can be, held by itself in a room that has one space for both: from now on it is one of its own, behind the walls and under the ceiling, where they were. The side that is
/// held is the one there that runs along the one pointed at.
fn own_space(room: Room, grab: &Grab) -> Result<(Room, Grab), SohError> {
    let own = if room.which == Which::Walked { crate::interior::shape::own_walked(&room.r)? } else { None };
    let Some(own) = own else { return Ok((room, grab.clone())) };
    let of = same_side(pieces_of(&room.r.seen), pieces_of(&own), &grab.of);
    let r = Arc::new(RoomRecord { walked: Walked::Space(Box::new(own)), ..(*room.r).clone() });
    Ok((Room { r, ..room }, Grab { of, ..grab.clone() }))
}

/// The name of a side, or of its edge, in pieces that were set in from others.
fn same_side(was: &[Piece], now: &[Piece], of: &Text) -> Text {
    let s = of.to_string();
    let (wall, edge) = s.split_once('/').map_or((&*s, None), |(a, b)| (a, Some(b)));
    let Some((a, b, out)) = super::skin::find_piece(was, &wall.into()).and_then(|(p, i)| side_ends(p, i)) else { return of.clone() };
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let mut best: Option<(f64, String)> = None;
    for (p, i) in now.iter().flat_map(|p| (0..p.outline.len()).map(move |i| (p, i))) {
        let Some((c, d, o)) = side_ends(p, i).filter(|x| x.2[0] * out[0] + x.2[1] * out[1] > 0.999) else { continue };
        let m = [(c[0] + d[0]) / 2.0 - mid[0], (c[1] + d[1]) / 2.0 - mid[1]];
        let back = -(m[0] * o[0] + m[1] * o[1]);
        let far = crate::js::jsmath::hypot2(m[0], m[1]) + if wall.split('.').next() == p.id.as_str() { 0.0 } else { 1.0 };
        if (-0.01..crate::interior::shape::SET_IN_FT + 0.1).contains(&back) && best.as_ref().is_none_or(|x| far < x.0) {
            best = Some((far, format!("{}.{i}", p.id)));
        }
    }
    best.map_or_else(|| of.clone(), |(_, k)| edge.map_or_else(|| k.clone(), |e| format!("{k}/{e}")).into())
}

/// What `pullRoom` would make of it, and why it wouldn't. The page asks it as a drag goes on.
pub fn pull_means(d: &Arc<Design>, c: &Arc<Companion>, grab: &Grab, to: &PullTo) -> Result<PullMeans, SohError> {
    let x = Pull::new(d, c, grab, to)?;
    let why = |e: SohError| e.message.trim_end_matches(" Nothing was changed.").to_owned();
    if x.room.space().is_some_and(|s| by_its_points(s, grab, to)) {
        // An area goes in and out and a line where it is pulled (body_room.rs).
        let by = to.by.unwrap_or([0.0; 3]);
        let line = grab.held == Held::Edge;
        let what = match grab.held {
            _ if to.what == Some(As::Height) => As::Height,
            Held::Floor => As::Move,
            Held::Ceiling => As::Height,
            _ if line => As::Slope,
            _ => As::Wall,
        };
        let feet = if line || what == As::Move {
            crate::vec3::length(&by)
        } else if what == As::Height {
            dot(&by, &grab.up).abs()
        } else {
            dot(&by, &grab.out).abs()
        };
        let could = !line && matches!(to.what, None | Some(As::Wall | As::Bay | As::Height)) || line && to.what.is_none() || to.what == Some(As::Move) && grab.held == Held::Floor;
        let why = (!could).then(|| "a room that is shaped by its points, edges and faces can't be pulled into that.".to_owned());
        // What stands in the room or goes out of it leaves its form alone.
        let other = if dot(&by, &grab.out) < 0.0 { As::Platform } else { As::Hallway };
        let can = could && what == As::Wall && grab.held == Held::Wall && pieces::can(&x, other);
        return Ok(PullMeans { what: if could { what } else { to.what.unwrap_or(what) }, others: if can { vec![other] } else { vec![] }, feet, joins: None, walked: None, why });
    }
    Ok(match pieces::plan(&x) {
        Ok(p) => PullMeans { what: p.what, others: p.others, feet: p.feet, joins: p.joins, walked: p.walked, why: p.does.err().map(why) },
        Err(e) => PullMeans { what: to.what.unwrap_or(by_itself(grab, to, pieces::ledge_clear(c), apart(d, &x.room, grab)?)), others: vec![], feet: 0.0, joins: None, walked: None, why: Some(why(e)) },
    })
}

/// Whether a room shaped by its points takes a pull as a change of its form (body_room.rs).
pub(super) fn by_its_points(seen: &Space, grab: &Grab, to: &PullTo) -> bool {
    let beside = grab.held == Held::Wall && matches!(to.what, Some(As::Platform | As::Hallway));
    matches!(seen, Space::Body(_)) && !matches!(grab.held, Held::Rim | Held::Sill) && !beside
}

/// Whether what is pulled in from a wall stands in the room by itself: people float there, or the wall is round, a hallway's or a model's. A ledge and a raised floor are the room's own.
pub(super) fn apart(d: &Arc<Design>, room: &Room, grab: &Grab) -> Result<bool, SohError> {
    if stands_off(grab) || !matches!(room.space(), Some(Space::Pieces(_))) {
        return Ok(true);
    }
    room.floats(d, &apply_point(&invert_affine(&room.r.frame)?, &add_scaled(&grab.at, &grab.out, -1.0)))
}

/// As much of that as the thing held tells by itself.
fn stands_off(grab: &Grab) -> bool {
    grab.of == *HULL || grab.lines.first().is_some_and(|l| bowed(l, &grab.up) > ROUND_FT)
}

/// Asked of the ship after a pull, the thing that it made or moved, for the next pull: a bay's outer wall, a new hallway's end, the edge where it is now. None where that is gone.
pub fn pull_made(d: &Arc<Design>, c: &Arc<Companion>, grab: &Grab, to: &PullTo) -> Result<Option<Grab>, SohError> {
    // One held by what is seen of it alone is held so again.
    Ok(made_there(d, c, grab, to)?.map(|g| if g.space.is_none() && g.room == grab.room { Grab { space: grab.space, ..g } } else { g }))
}

fn made_there(d: &Arc<Design>, c: &Arc<Companion>, grab: &Grab, to: &PullTo) -> Result<Option<Grab>, SohError> {
    let Some(room) = room_named(d, c, &grab.room, which_of(grab, c))? else { return Ok(None) };
    let by = to.by.unwrap_or([0.0; 3]);
    let far = dot(&by, &grab.out);
    let same = |whole: bool| thing(d, c, &room, &grab.of, None, whole);
    let Some(e) = &c.rooms else { return Ok(None) };
    // The newest room: a new one's number is over all the others'.
    let number = |k: &Text| k.to_string().rsplit('-').next().and_then(|n| n.parse::<u32>().ok()).unwrap_or(0);
    // Its places near where the pull ended.
    let near = |r: &RoomRecord, p: &Vec3| crate::interior::extent::room_bounds(Some(d), r).is_some_and(|b| crate::interior::extent::holds(&crate::interior::extent::grown(&b, 3.0), p));
    // The middle of the stretch, which isn't where the pointer was.
    let foot = grab.lines.first().filter(|l| l.len() >= 2).map_or(grab.at, |l| mid(&l[0], &l[l.len() - 1]));
    let newest_at = |p: &Vec3| e.rooms.iter().filter(|(k, r)| Some(*k) != room.key.as_ref() && near(r, p)).max_by_key(|(k, _)| number(k)).map(|(k, r)| Room { name: RoomRef::Key(k.clone()), key: Some(k.clone()), r: r.clone(), which: Which::Seen });
    // A hallway may begin high up in the wall.
    let newest = || newest_at(&add_scaled(&foot, &grab.out, far.clamp(0.0, 2.0))).into_iter().chain(newest_at(&grab.at)).max_by_key(|r| r.key.as_ref().map_or(0, number));
    // The edge of a new platform nearest to where it was pulled to.
    let edge_of = |p: Option<Room>, want: &Vec3| -> Result<Option<Grab>, SohError> {
        let Some(p) = p.filter(|p| platform_of(&p.r).is_some()) else { return Ok(None) };
        let (s, want) = (p.skin()?, apply_point(&invert_affine(&p.r.frame)?, want));
        let edges = s.lines.iter().filter(|l| l.held == Held::Edge && l.of.to_string().ends_with("/floor"));
        let edge = edges.min_by(|a, b| nearest_on(&a.parts, &want).1.total_cmp(&nearest_on(&b.parts, &want).1));
        edge.map(|l| thing(d, c, &p, &l.of, None, false)).transpose().map(Option::flatten)
    };
    // The wall of a room that looks out the way the pull went, farthest out.
    let outer = |room: &Room, of_new: bool| -> Result<Option<Grab>, SohError> {
        let s = room.skin()?;
        let (to_room, m) = (invert_affine(&room.r.frame)?, &room.r.frame);
        let out = apply_vector(&to_room, &grab.out);
        let want = apply_point(&to_room, &add_scaled(&foot, &grab.out, far));
        let walls = s.faces.iter().filter(|f| f.held == Held::Wall && dot(&f.n, &out) < -0.99);
        let at = |f: &super::skin::Face| scale(&add(&add(&f.tri[0], &f.tri[1]), &f.tri[2]), 1.0 / 3.0);
        let off = |f: &super::skin::Face| dot(&sub(&at(f), &want), &out).abs();
        let _ = m;
        let best = walls.filter(|f| of_new || off(f) < 0.5).min_by(|a, b| (off(a) + distance(&at(a), &want) * 0.01).total_cmp(&(off(b) + distance(&at(b), &want) * 0.01)));
        best.map(|f| thing(d, c, room, &f.of, None, true)).transpose().map(Option::flatten)
    };
    let end_of_newest = || -> Result<Option<Grab>, SohError> {
        let Some(r) = newest() else { return Ok(None) };
        thing(d, c, &r, &"end".into(), None, true)
    };
    match grab.held {
        Held::Wall | Held::Stretch if !grab.whole || !matches!(to.what, None | Some(As::Wall)) => {
            match to.what.unwrap_or(by_itself(grab, to, pieces::ledge_clear(c), apart(d, &room, grab)?)) {
                As::Platform => edge_of(newest_at(&grab.at), &add_scaled(&grab.at, &grab.out, far)),
                As::Ledge | As::Raised => {
                    // The nearest open edge to where the wall was taken to.
                    let to_room = invert_affine(&room.r.frame)?;
                    let want = apply_point(&to_room, &add_scaled(&grab.at, &grab.out, far));
                    let s = room.skin()?;
                    let edges = s.lines.iter().filter(|l| l.held == Held::Edge && l.of.to_string().ends_with("/floor"));
                    let edge = edges.min_by(|a, b| nearest_on(&a.parts, &want).1.total_cmp(&nearest_on(&b.parts, &want).1));
                    edge.map(|l| thing(d, c, &room, &l.of, None, false)).transpose().map(Option::flatten)
                }
                As::Hallway => end_of_newest(),
                what @ (As::Bay | As::Room) => match outer(&room, false)? {
                    // A bay is a part of the room, but a hallway's is a room of its own; one that met another room is a hallway.
                    Some(g) if what == As::Bay => Ok(Some(g)),
                    _ => match newest() {
                        Some(r) if matches!(r.space(), Some(Space::Run(_))) => thing(d, c, &r, &"end".into(), None, true),
                        Some(r) => outer(&r, true),
                        None => Ok(None),
                    },
                },
                _ => same(true),
            }
        }
        Held::Post => newest().map(|r| outer(&r, true)).transpose().map(Option::flatten),
        Held::Middle | Held::End => match room.run() {
            // A ring has no ends any more, and its first leg stands for it.
            Some(run) if run.closed => thing(d, c, &room, &run.legs[0].id, None, true),
            _ => same(true),
        },
        Held::Sill => {
            let want = add_scaled(&foot, &grab.out, far);
            // The opening went to the platform that it made.
            let link = if let Some(Named::Rim { link, .. }) = named_in(&grab.of) { e.links.get(&link) } else { None };
            let on = link.into_iter().flat_map(|l| &l.ends).find_map(|x| if let LinkEnd::Room { room, .. } = x { room_named(d, c, &RoomRef::Key(room.clone()), Which::Seen).ok().flatten().filter(|r| platform_of(&r.r).is_some()) } else { None });
            if let (Some(on), None | Some(As::Platform)) = (on, to.what) {
                return edge_of(Some(on), &want);
            }
            let ask = GrabAsk { at: want, toward: grab.up, near_ft: 0.3, room: None, whole: None, of: None, stretch: None, space: None };
            Ok(room_grab(d, c, &ask)?.filter(|g| g.held == Held::Edge).or(same(false)?))
        }
        _ => same(grab.whole),
    }
}

/// What a stretch of wall that is pulled in becomes: by how high over its foot it was taken.
fn pulled_in(grab: &Grab, clear: f64) -> As {
    let foot = grab.lines.first().filter(|l| l.len() >= 2).map(|l| mid(&l[0], &l[l.len() - 1]));
    if foot.is_some_and(|p| dot(&sub(&grab.at, &p), &grab.up) < clear - 1e-6) { As::Raised } else { As::Ledge }
}

/// What a thing is pulled into when nobody says otherwise, as far as that hangs on what is held and which way it goes.
/// `apart`: what is pulled in there is a platform.
fn by_itself(grab: &Grab, to: &PullTo, clear: f64, apart: bool) -> As {
    let by = to.by.unwrap_or([0.0; 3]);
    let (out, up) = (dot(&by, &grab.out), dot(&by, &grab.up));
    let sideways = out.abs() > up.abs();
    match grab.held {
        Held::Floor => As::Move,
        Held::Ceiling => As::Height,
        Held::End if to.turn_deg.is_some() => As::Twist,
        Held::End => As::Longer,
        Held::Post => As::Room,
        Held::Middle if to.bend_deg.is_some_and(|b| b.iter().any(|x| x.abs() >= 359.5)) => As::Closed,
        Held::Middle => As::Bend,
        Held::Rim => As::Opening,
        Held::Sill if !sideways => As::Opening,
        Held::Sill => if apart { As::Platform } else { As::Balcony },
        Held::Edge if sideways => As::Wall,
        Held::Edge if grab.of.to_string().ends_with("/ceiling") => As::Height,
        Held::Edge | Held::Break => As::Slope,
        Held::Wall | Held::Stretch if grab.whole => As::Wall,
        Held::Wall | Held::Stretch if out < 0.0 && apart => As::Platform,
        Held::Wall if grab.of == *HULL => As::Hallway,
        Held::Wall | Held::Stretch => if out < 0.0 { pulled_in(grab, clear) } else if out > grab.stretch[1] - grab.stretch[0] { As::Hallway } else { As::Bay },
    }
}

/// The undo step's name before the ship is known: by `to.as`, else by what is held and which way it goes.
pub(super) fn label(grab: &Grab, to: &PullTo) -> &'static str {
    name(to.what.unwrap_or(by_itself(grab, to, pieces::LEDGE_CLEAR_FT, stands_off(grab))))
}

/// And by what is made.
pub(super) fn name(what: As) -> &'static str {
    match what {
        As::Bay => "Pull Bay",
        As::Hallway => "Pull Hallway",
        As::Room => "Pull Room",
        As::Ledge => "Pull Ledge",
        As::Raised => "Pull Raised Floor",
        As::Platform => "Pull Platform",
        As::Wall => "Move Wall",
        As::Slope => "Slope Floor",
        As::Stairs => "Pull Stairs",
        As::Tiers => "Make Tiers",
        As::Balcony => "Pull Balcony",
        As::Height => "Change Height",
        As::Opening => "Change Opening",
        As::Move => "Move Room",
        As::Longer => "Change Length",
        As::Bend => "Bend Hallway",
        As::Twist => "Twist Hallway",
        As::Closed => "Close Ring",
    }
}
