// SPDX-License-Identifier: MIT
//! The rooms record (companion/rooms.ts): what each room and link is meant to be, kept in the companion beside
//! the design. The .SoH always holds ordinary, complete parts; this says what they are for, so Drydock can rebuild its own
//! work and leave the user's alone. Feet throughout; a room's shapes are in its own frame, whose +z is up out of its floor.
//!
//! Reading never refuses. A record of the wrong shape is kept aside as read and the others still work; an entry of a newer
//! version, or whose header can't be read, is kept whole as read. Keys this version doesn't know are kept on the entry and on
//! each record; a nested object (a piece, a leg, a mark) with one makes its record one of the wrong shape.

use super::given::{flag, id, ids, list, num, number_after, nums, obj, one_of, rest, text};
use super::rooms_write::write_rooms;
use crate::interior::keep::made_after;
use crate::build::path_frames::{path_crosses_itself, path_steps};
use crate::companion::drop::{link_part_ids, room_part_ids};
use crate::companion::room_look::look_scaled;
use crate::companion::*;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::json::{parse, stringify, Map};
use crate::js::jsmath::{cbrt, hypot2};
use crate::js::jsnum::{js_max, js_round, parse_js_number, to_js_string, to_precision};
use crate::js::jsstr::{cmp_utf16_units, to_lower_case};
use crate::js::map::JsSet;
use crate::model::args::{is_int, quoted};
use crate::model::commands::is_identity;
use crate::model::mat4::{determinant3, identity, invert_affine, multiply, Mat4};
use crate::planned::Makers;
use crate::vec3::{cross, dot, length_hypot, unit_div_hypot, Vec3};
use crate::wire::Value;
use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How far apart two outlines' corners may be and still be the same, in feet (the plan's defaults).
pub const SAME_OUTLINE_FT: f64 = 0.005;
/// The turn per patch a room takes when its gravity area sets none, in degrees.
pub const DEFAULT_TURN_DEG: f64 = 15.0;

/// The turn per patch a gravity area takes: its own, else DEFAULT_TURN_DEG.
pub fn turn_deg_of(area: &GravityArea) -> f64 {
    area.turn_deg.unwrap_or(DEFAULT_TURN_DEG)
}

#[derive(Clone)]
pub struct ReadRoomsResult {
    pub entry: Arc<RoomsEntry>,
    pub unused: Option<Arc<RoomsUnused>>,
    pub value: Option<Value>,
    pub warnings: Vec<String>,
}

// ------------------------------------------------------------------ the names a file uses

type Names<T> = [(&'static str, T)];
pub(crate) type Read<T> = Result<T, String>;

pub(super) const LIGHTS: &Names<InteriorLight> = &[("Bright", InteriorLight::Bright), ("Dim", InteriorLight::Dim), ("Dark", InteriorLight::Dark)];
pub(super) const FIX_KINDS: &Names<LightFixKind> = &[("window", LightFixKind::Window), ("seat", LightFixKind::Seat)];
pub(super) const TO: &Names<bool> = &[("in", true), ("out", false)];
pub(super) const WHOSE: &Names<bool> = &[("drydock", false), ("user", true)];
pub(super) const SURFACE: &Names<bool> = &[("plain", true), ("none", false)];
pub(super) const MODES: &Names<bool> = &[("on", true), ("none", false)];
pub(super) const MIDDLES: &Names<bool> = &[("nobody", false), ("weightless", true)];
pub(super) const JOBS: &Names<OwnedJob> = {
    use OwnedJob::*;
    &[("walked", Walked), ("surfaces", Surfaces), ("light", Light), ("edge", Edge), ("sight", Sight), ("solid", Solid), ("doorway", Doorway), ("path", Path), ("lining", Lining), ("steps", Steps), ("use", Use), ("aboard", Aboard)]
};
pub(super) const LINK_KINDS: &Names<RoomLinkKind> = {
    use RoomLinkKind::*;
    &[("door", Door), ("opening", Opening), ("window", Window), ("lift", Lift), ("ladder", Ladder), ("stairs", Stairs), ("slope", Slope), ("entrance", Entrance)]
};
pub(super) const GAPS: &Names<GapReason> = {
    use GapReason::*;
    &[
        ("far-end-gone", FarEndGone), ("not-a-corridor", NotACorridor), ("edited", Edited), ("no-wall", NoWall), ("height", Height), ("too-short", TooShort), ("turns-back", TurnsBack),
        ("too-narrow", TooNarrow), ("through-room", ThroughRoom), ("through-hull", ThroughHull),
    ]
};
const DOWNS: &str = "'flat', 'point', 'line', 'floor', 'curve'";
const FIT_KEYS: [&str; 6] = ["headroomFt", "maxSlopeDeg", "insetFt", "floorFt", "sideFt", "maxFaces"];
const ROOM_KEYS: [&str; 18] = ["name", "frame", "seen", "walked", "surfaces", "light", "gravity", "crew", "access", "sight", "corridor", "inside", "belongs", "openEdges", "note", "uses", "parts", "crawl"];
const LINK_KEYS: [&str; 8] = ["kind", "ends", "outline", "part", "planned", "gap", "crew", "parts"];

/// A hidden part's job by its name in the file.
pub(crate) fn owned_job(v: &Value) -> Option<OwnedJob> {
    one_of(Some(v), JOBS)
}

fn names_of<T>(n: &Names<T>) -> String {
    n.iter().map(|(n, _)| format!("'{n}'")).collect::<Vec<_>>().join(", ")
}

// ------------------------------------------------------------------ reading values

/// An object with no key outside `keys`.
fn only(m: &Map, keys: &[&str], what: &str) -> Read<()> {
    match m.iter().find(|(k, _)| !keys.iter().any(|n| k == n)) {
        Some((k, _)) => Err(format!("{what} has a key this version doesn't know, '{k}', so it is kept as read")),
        None => Ok(()),
    }
}

/// A value as a refusal shows it.
fn shown(v: Option<&Value>) -> String {
    match (v, text(v)) {
        (_, Some(t)) => format!("'{t}'"),
        (None | Some(Value::Undef), _) => "nothing".to_owned(),
        _ => quoted(v),
    }
}

/// A proper turn and a move: 16 finite numbers, unit square axes, determinant +1, last row 0 0 0 1, but for rounding.
pub fn is_rigid(v: Option<&Value>) -> Option<Mat4> {
    const TOL: f64 = 1e-6;
    let m = nums::<16>(v)?;
    let ends = m[12].abs() <= TOL && m[13].abs() <= TOL && m[14].abs() <= TOL && (m[15] - 1.0).abs() <= TOL;
    let square = (0..3).all(|a| (a..3).all(|b| (m[a] * m[b] + m[4 + a] * m[4 + b] + m[8 + a] * m[8 + b] - if a == b { 1.0 } else { 0.0 }).abs() <= TOL));
    (ends && square && determinant3(&m) > 0.0).then_some(m)
}

/// A turn and a move whose turn is square again, for one that came by rounded numbers or by many steps: the nearest by its z axis, then its
/// x, as `follow_rooms` has it. The same numbers when they are square as far as a double tells.
pub(crate) fn squared(m: &Mat4) -> Mat4 {
    let c = |i: usize| -> Vec3 { [m[i], m[4 + i], m[8 + i]] };
    let square = (0..3).all(|a| (a..3).all(|b| (dot(&c(a), &c(b)) - if a == b { 1.0 } else { 0.0 }).abs() <= 1e-12));
    if square && m[12..] == [0.0, 0.0, 0.0, 1.0] {
        return *m;
    }
    let z = unit_div_hypot(&c(2));
    let off = dot(&c(0), &z);
    let x = unit_div_hypot(&std::array::from_fn(|i| m[4 * i] - z[i] * off));
    let y = cross(&z, &x);
    [x[0], y[0], z[0], m[3], x[1], y[1], z[1], m[7], x[2], y[2], z[2], m[11], 0.0, 0.0, 0.0, 1.0].map(|x| x + 0.0)
}

fn dir(v: Option<&Value>) -> Option<Vec3> {
    nums::<3>(v).filter(|v| length_hypot(v) > 1e-9)
}

/// A field that may be left out; `why` when it is there and isn't one.
fn maybe<T>(m: &Map, k: &str, read: impl Fn(Option<&Value>) -> Option<T>, why: impl FnOnce() -> String) -> Read<Option<T>> {
    match m.get(k) {
        None | Some(Value::Undef) => Ok(None),
        v => read(v).map(Some).ok_or_else(why),
    }
}

/// A field that may be null.
fn or_null<T>(m: &Map, k: &str, read: impl Fn(Option<&Value>) -> Option<T>, why: impl FnOnce() -> String) -> Read<Option<T>> {
    match m.get(k) {
        Some(Value::Null) => Ok(None),
        v => read(v).map(Some).ok_or_else(why),
    }
}

fn list_of<T>(v: Option<&Value>, what: &str, least: usize, mut item: impl FnMut(&Value, usize) -> Read<T>) -> Read<Vec<T>> {
    let l = list(v).ok_or_else(|| format!("{what} must be a list"))?;
    if l.len() < least {
        return Err(format!("{what} needs at least {least}"));
    }
    l.iter().enumerate().map(|(i, x)| item(x, i + 1)).collect()
}

fn part_ids(v: Option<&Value>, what: &str) -> Read<Vec<PartId>> {
    ids(v).ok_or_else(|| format!("{what} must be a list of part ids"))
}

fn texts(v: Option<&Value>, what: &str) -> Read<Vec<Text>> {
    list(v).and_then(|l| l.iter().map(|x| text(Some(x))).collect()).ok_or_else(|| format!("{what} must be a list of text"))
}

fn turn_deg(v: Option<&Value>) -> Option<f64> {
    num(v).filter(|x| *x > 0.0 && *x <= 180.0)
}

/// The first of a list that came before.
fn twice<T: PartialEq>(l: &[T]) -> Option<&T> {
    l.iter().enumerate().find(|(i, x)| l[..*i].contains(x)).map(|(_, x)| x)
}

pub(crate) fn read_corners(v: Option<&Value>, what: &str, least: usize) -> Read<Vec<Corner>> {
    list_of(v, what, least, |v, i| {
        let what = format!("{what} corner {i}");
        let m = obj(v).ok_or_else(|| format!("{what} must be {{ at, bulge? }}"))?;
        only(m, &["at", "bulge"], &what)?;
        let at = nums::<2>(m.get("at")).ok_or_else(|| format!("{what}'s at must be [x, y] in feet"))?;
        Ok(Corner { at, bulge: maybe(m, "bulge", num, || format!("{what}'s bulge must be a number"))? })
    })
}

fn read_ceiling(v: Option<&Value>, what: &str, dome: bool) -> Read<Ceiling> {
    let m = v.and_then(obj).ok_or_else(|| format!("{what} must be {{ z, x, y }}{}", if dome { " or { z, rise }" } else { "" }))?;
    if dome && m.get("rise").is_some() {
        only(m, &["z", "rise"], what)?;
        let (z, rise) = num(m.get("z")).zip(num(m.get("rise"))).ok_or_else(|| format!("{what}'s z and rise must be numbers"))?;
        return Ok(Ceiling::Dome { z, rise });
    }
    only(m, &["z", "x", "y"], what)?;
    let read = || Some(Slope { z: num(m.get("z"))?, x: num(m.get("x"))?, y: num(m.get("y"))? });
    read().map(Ceiling::Slope).ok_or_else(|| format!("{what}'s z, x and y must be numbers"))
}

fn read_piece(v: &Value, what: &str) -> Read<Piece> {
    let m = obj(v).ok_or_else(|| format!("{what} must be {{ id, outline, floor, ceiling }}"))?;
    // "on" said which deck a gallery stood on, when there were decks.
    only(m, &["id", "outline", "floor", "ceiling", "on"], what)?;
    let id = text(m.get("id")).filter(|t| t.as_str().is_some_and(|s| number_after(s, "p").is_some())).ok_or_else(|| format!("{what}'s id must be 'p' and a whole number from 1, like p1"))?;
    let outline = read_corners(m.get("outline"), &format!("{what}'s outline"), 3)?;
    let floor = match read_ceiling(m.get("floor"), &format!("{what}'s floor"), false)? {
        Ceiling::Slope(s) => s,
        Ceiling::Dome { z, .. } => Slope { z, x: 0.0, y: 0.0 },
    };
    let ceiling = read_ceiling(m.get("ceiling"), &format!("{what}'s ceiling"), true)?;
    Ok(Piece { id, outline, floor, ceiling })
}

fn read_pieces(v: Option<&Value>, what: &str, least: usize) -> Read<Vec<Piece>> {
    let l = list_of(v, what, least, |x, i| read_piece(x, &format!("{what} piece {i}")))?;
    match twice(&l.iter().map(|p| &p.id).collect::<Vec<_>>()) {
        Some(id) => Err(format!("{what} has the piece id {id} twice")),
        None => Ok(l),
    }
}

pub(crate) fn read_down(v: Option<&Value>, what: &str) -> Read<GravityDown> {
    let m = v.and_then(obj).ok_or_else(|| format!("{what} must be an object with a kind ({DOWNS})"))?;
    let to = || one_of(m.get("to"), TO).ok_or_else(|| format!("{what}'s to must be {}", names_of(TO)));
    let kind = match m.get("kind") {
        Some(Value::Str(k)) => k.as_str(),
        _ => "",
    };
    Ok(match kind {
        "flat" => {
            only(m, &["kind", "dir"], what)?;
            GravityDown::Flat { dir: dir(m.get("dir")).ok_or_else(|| format!("{what}'s dir must be a direction [x, y, z], not zero"))? }
        }
        "point" => {
            only(m, &["kind", "at", "to"], what)?;
            GravityDown::Point { at: nums(m.get("at")).ok_or_else(|| format!("{what}'s at must be a point [x, y, z]"))?, inward: to()? }
        }
        "line" => {
            only(m, &["kind", "at", "along", "to"], what)?;
            let (at, along) = nums(m.get("at")).zip(dir(m.get("along"))).ok_or_else(|| format!("{what} needs a point at and a direction along, not zero"))?;
            GravityDown::Line { at, along, inward: to()? }
        }
        "floor" => {
            only(m, &["kind"], what)?;
            GravityDown::Floor
        }
        "curve" => {
            only(m, &["kind", "frame", "path", "closed", "to"], what)?;
            let frame = is_rigid(m.get("frame")).ok_or_else(|| format!("{what}'s frame must be a proper turn and a move (16 numbers)"))?;
            let path = read_corners(m.get("path"), &format!("{what}'s path"), 2)?;
            let closed = flag(m.get("closed")).ok_or_else(|| format!("{what}'s closed must be true or false"))?;
            GravityDown::Curve { frame, path, closed, inward: to()? }
        }
        _ => return Err(format!("{what}'s kind must be {DOWNS}, got {}", shown(m.get("kind")))),
    })
}

fn read_leg(v: &Value, what: &str) -> Read<Leg> {
    let m = obj(v).ok_or_else(|| format!("{what} must be {{ id, to, bulge?, jog?, roll? }}"))?;
    only(m, &["id", "to", "bulge", "jog", "facing", "roll"], what)?;
    Ok(Leg {
        id: text(m.get("id")).filter(|t| *t != "").ok_or_else(|| format!("{what}'s id must be text"))?,
        to: nums(m.get("to")).ok_or_else(|| format!("{what}'s to must be a point [x, y, z]"))?,
        bulge: maybe(m, "bulge", num, || format!("{what}'s bulge must be a number"))?,
        jog: maybe(m, "jog", |v| flag(v).filter(|x| *x), || format!("{what}'s jog must be true or left out"))?.is_some(),
        facing: maybe(m, "facing", |v| nums::<2>(v).filter(|d| (hypot2(d[0], d[1]) - 1.0).abs() < 1e-6), || format!("{what}'s facing must be a direction [x, y] of length 1"))?,
        roll: maybe(m, "roll", num, || format!("{what}'s roll must be a number of radians"))?,
    })
}

/// The most corners and sections a corridor's shape has.
const MOST_RUN_CORNERS: usize = 64;
const MOST_RUN_SECTIONS: usize = 64;

fn read_run_shape(v: Option<&Value>, what: &str) -> Read<RunShape> {
    let m = v.and_then(obj).ok_or_else(|| format!("{what} must be {{ corners, half, smooth, sections }}"))?;
    only(m, &["corners", "half", "smooth", "sections"], what)?;
    let half = flag(m.get("half")).ok_or_else(|| format!("{what}'s half must be true or false"))?;
    let smooth = flag(m.get("smooth")).ok_or_else(|| format!("{what}'s smooth must be true or false"))?;
    let (least, corners) = (if half { 2 } else { 3 }, list_of(m.get("corners"), &format!("{what}'s corners"), 1, |x, i| text(Some(x)).filter(|t| *t != "").ok_or_else(|| format!("{what}'s corner {i} must be text")))?);
    if corners.len() < least || corners.len() > MOST_RUN_CORNERS {
        return Err(format!("{what} has {least} to {MOST_RUN_CORNERS} corners, not {}", corners.len()));
    }
    if let Some(id) = twice(&corners.iter().collect::<Vec<_>>()) {
        return Err(format!("{what} has the corner id {id} twice"));
    }
    let sections = list_of(m.get("sections"), &format!("{what}'s sections"), 1, |x, i| {
        let what = format!("{what}'s section {i}");
        let m = obj(x).ok_or_else(|| format!("{what} must be {{ id, at, places, radii }}"))?;
        only(m, &["id", "at", "places", "radii"], &what)?;
        let places = list_of(m.get("places"), &format!("{what}'s places"), 1, |x, k| nums::<2>(Some(x)).ok_or_else(|| format!("{what}'s place {k} must be [across, up]")))?;
        let radii = list_of(m.get("radii"), &format!("{what}'s radii"), 1, |x, k| num(Some(x)).filter(|r| *r >= 0.0).ok_or_else(|| format!("{what}'s radius {k} must be 0 or more")))?;
        if places.len() != corners.len() || radii.len() != corners.len() {
            return Err(format!("{what} has {} places and {} radii, and there are {} corners", places.len(), radii.len(), corners.len()));
        }
        Ok(RunSection {
            id: text(m.get("id")).filter(|t| *t != "").ok_or_else(|| format!("{what}'s id must be text"))?,
            at: num(m.get("at")).filter(|x| (0.0..=1.0).contains(x)).ok_or_else(|| format!("{what}'s at must be 0 to 1"))?,
            places,
            radii,
        })
    })?;
    if sections.len() > MOST_RUN_SECTIONS || sections.windows(2).any(|s| s[1].at < s[0].at) {
        return Err(format!("{what} has {MOST_RUN_SECTIONS} sections at most, in order along the hallway"));
    }
    if let Some(id) = twice(&sections.iter().map(|s| &s.id).collect::<Vec<_>>()) {
        return Err(format!("{what} has the section id {id} twice"));
    }
    Ok(RunShape { corners, half, smooth, sections })
}

pub(crate) fn read_run(v: Option<&Value>, what: &str) -> Read<Run> {
    let m = v.and_then(obj).ok_or_else(|| format!("{what} must be {{ start, legs, closed, width, height, down? }}"))?;
    only(m, &["start", "legs", "closed", "width", "height", "down", "shape"], what)?;
    let start = nums(m.get("start")).ok_or_else(|| format!("{what}'s start must be a point [x, y, z]"))?;
    let legs = list_of(m.get("legs"), &format!("{what}'s legs"), 1, |x, i| read_leg(x, &format!("{what} leg {i}")))?;
    if let Some(id) = twice(&legs.iter().map(|l| &l.id).collect::<Vec<_>>()) {
        return Err(format!("{what} has the leg id {id} twice"));
    }
    let closed = flag(m.get("closed")).ok_or_else(|| format!("{what}'s closed must be true or false"))?;
    let over_0 = |k: &str| num(m.get(k)).filter(|x| *x > 0.0);
    let (width, height) = over_0("width").zip(over_0("height")).ok_or_else(|| format!("{what}'s width and height must be numbers over 0"))?;
    let down = match m.get("down") {
        None | Some(Value::Undef) => None,
        v => Some(read_down(v, &format!("{what}'s down"))?),
    };
    let shape = match m.get("shape") {
        None | Some(Value::Undef) => None,
        v => Some(Arc::new(read_run_shape(v, &format!("{what}'s shape"))?)),
    };
    Ok(Run { start, legs, closed, width, height, down, shape })
}

pub(crate) fn read_space(v: Option<&Value>, what: &str) -> Read<Space> {
    const KINDS: &str = "'pieces', 'run', 'parts', 'hull', 'fit', 'filled' or 'body'";
    let m = v.and_then(obj).ok_or_else(|| format!("{what} must be an object with a kind ({KINDS})"))?;
    let kind = match m.get("kind") {
        Some(Value::Str(k)) => k.as_str(),
        _ => "",
    };
    Ok(match kind {
        "pieces" => {
            only(m, &["kind", "pieces"], what)?;
            Space::Pieces(read_pieces(m.get("pieces"), what, 1)?)
        }
        "run" => {
            only(m, &["kind", "run"], what)?;
            Space::Run(read_run(m.get("run"), &format!("{what}'s run"))?)
        }
        "parts" => {
            only(m, &["kind", "ids"], what)?;
            Space::Parts(part_ids(m.get("ids"), &format!("{what}'s ids"))?)
        }
        "hull" => {
            only(m, &["kind", "ids", "at"], what)?;
            let ids = part_ids(m.get("ids"), &format!("{what}'s ids"))?;
            Space::Hull { ids, at: nums(m.get("at")).ok_or_else(|| format!("{what}'s at must be a point [x, y, z]"))? }
        }
        "fit" => {
            only(m, &["kind", "of", "options", "pieces"], what)?;
            let of = part_ids(m.get("of"), &format!("{what}'s of"))?;
            let o = m.get("options").and_then(obj).ok_or_else(|| format!("{what}'s options must be {{ {} }}", FIT_KEYS.join(", ")))?;
            only(o, &FIT_KEYS, &format!("{what}'s options"))?;
            let mut x = [0.0; 6];
            for (x, k) in x.iter_mut().zip(FIT_KEYS) {
                *x = num(o.get(k)).ok_or_else(|| format!("{what}'s options must each be a number"))?;
            }
            let options = FitOptions { headroom_ft: x[0], max_slope_deg: x[1], inset_ft: x[2], floor_ft: x[3], side_ft: x[4], max_faces: x[5] };
            Space::Fit { of, options, pieces: read_pieces(m.get("pieces"), what, 0)? }
        }
        "filled" => {
            only(m, &["kind", "of", "insetFt"], what)?;
            let of = part_ids(m.get("of"), &format!("{what}'s of"))?;
            Space::Filled { of, inset_ft: num(m.get("insetFt")).filter(|x| *x >= 0.0).ok_or_else(|| format!("{what}'s insetFt must be a number, 0 or more"))? }
        }
        "body" => {
            only(m, &["kind", "body"], what)?;
            let b = m.get("body").and_then(obj).ok_or_else(|| format!("{what}'s body must be {{ frame, points, lines, areas, plainLines, next }}"))?;
            Space::Body(Arc::new(super::body::read_body(b).map_err(|why| format!("{what}'s body: {why}"))?))
        }
        _ => return Err(format!("{what}'s kind must be {KINDS}, got {}", shown(m.get("kind")))),
    })
}

/// The pieces an area names, None for every piece.
fn read_named_pieces(m: &Map, what: &str) -> Read<Option<Vec<Text>>> {
    if m.get("pieces") == Some(&Value::Null) { Ok(None) } else { texts(m.get("pieces"), &format!("{what}'s pieces")).map(Some) }
}

pub(crate) fn read_light(v: &Value, what: &str) -> Read<LightArea> {
    let m = obj(v).ok_or_else(|| format!("{what} must be {{ group, light, sunlit, pieces }}"))?;
    only(m, &["group", "light", "sunlit", "pieces", "fix"], what)?;
    Ok(LightArea {
        group: text(m.get("group")).ok_or_else(|| format!("{what}'s group must be text"))?,
        light: one_of(m.get("light"), LIGHTS).ok_or_else(|| format!("{what}'s light must be {}", names_of(LIGHTS)))?,
        sunlit: flag(m.get("sunlit")).ok_or_else(|| format!("{what}'s sunlit must be true or false"))?,
        pieces: read_named_pieces(m, what)?,
        fix: match m.get("fix") {
            None | Some(Value::Undef) => None,
            Some(v) => Some(read_light_fix(v, &format!("{what}'s fix"))?),
        },
    })
}

fn read_light_fix(v: &Value, what: &str) -> Read<LightFix> {
    let m = obj(v).ok_or_else(|| format!("{what} must be {{ kind, of, boxes, regrouped, glass? }}"))?;
    only(m, &["kind", "of", "boxes", "regrouped", "glass"], what)?;
    let boxes = list_of(m.get("boxes"), &format!("{what}'s boxes"), 1, |x, i| {
        let b = obj(x).ok_or_else(|| format!("{what} box {i} must be {{ at, size }}"))?;
        only(b, &["at", "size"], &format!("{what} box {i}"))?;
        let at = is_rigid(b.get("at")).ok_or_else(|| format!("{what} box {i}'s at must be a proper turn and a move"))?;
        let size = nums::<3>(b.get("size")).filter(|s| s.iter().all(|x| *x > 0.0)).ok_or_else(|| format!("{what} box {i}'s size must be three numbers over 0"))?;
        Ok(FixBox { at, size })
    })?;
    let regrouped = list_of(m.get("regrouped"), &format!("{what}'s regrouped"), 0, |x, i| {
        let r = obj(x).ok_or_else(|| format!("{what} regrouped {i} must be {{ part, group }}"))?;
        only(r, &["part", "group"], &format!("{what} regrouped {i}"))?;
        let group = if r.get("group") == Some(&Value::Null) { None } else { Some(text(r.get("group")).ok_or_else(|| format!("{what} regrouped {i}'s group must be text or null"))?) };
        Ok(Regrouped { part: id(r.get("part")).ok_or_else(|| format!("{what} regrouped {i}'s part must be a part id"))?, group })
    })?;
    let glass = match m.get("glass") {
        None | Some(Value::Undef) => None,
        Some(g) => {
            let g = obj(g).ok_or_else(|| format!("{what}'s glass must be {{ part, faces }}"))?;
            only(g, &["part", "faces"], &format!("{what}'s glass"))?;
            let faces = list(g.get("faces")).and_then(|l| l.iter().map(|x| is_int(Some(x), 0.0, 4294967295.0).map(|x| x as u32)).collect::<Option<Vec<u32>>>());
            let faces = faces.filter(|f| f.windows(2).all(|w| w[0] < w[1])).ok_or_else(|| format!("{what}'s glass faces must be face numbers, each larger than the one before"))?;
            Some(FixGlass { part: id(g.get("part")).ok_or_else(|| format!("{what}'s glass part must be a part id"))?, faces })
        }
    };
    Ok(LightFix {
        kind: one_of(m.get("kind"), FIX_KINDS).ok_or_else(|| format!("{what}'s kind must be {}", names_of(FIX_KINDS)))?,
        of: part_ids(m.get("of"), &format!("{what}'s of"))?,
        boxes,
        regrouped,
        glass,
    })
}

pub(crate) fn read_gravity(v: &Value, what: &str) -> Read<GravityArea> {
    let m = obj(v).ok_or_else(|| format!("{what} must be {{ mode, down, middle, pieces, turnDeg? }}"))?;
    only(m, &["mode", "down", "middle", "pieces", "turnDeg"], what)?;
    Ok(GravityArea {
        on: one_of(m.get("mode"), MODES).ok_or_else(|| format!("{what}'s mode must be 'on' or 'none'"))?,
        down: read_down(m.get("down"), &format!("{what}'s down"))?,
        weightless: one_of(m.get("middle"), MIDDLES).ok_or_else(|| format!("{what}'s middle must be 'nobody' or 'weightless'"))?,
        pieces: read_named_pieces(m, what)?,
        turn_deg: maybe(m, "turnDeg", turn_deg, || format!("{what}'s turnDeg must be a number over 0 and up to 180"))?,
    })
}

fn read_written(v: Option<&Value>, what: &str) -> Read<Arc<Written>> {
    let whole = |x: &Value| is_int(Some(x), -9007199254740991.0, 9007199254740991.0);
    let areas = list_of(v, what, 0, |area, i| {
        list_of(Some(area), &format!("{what} area {i}"), 1, |l, j| {
            let read = list(Some(l)).filter(|l| l.len() >= 6 && l.len() % 3 == 0).and_then(|l| l.iter().map(whole).collect::<Option<Vec<f64>>>());
            read.ok_or_else(|| format!("{what} area {i} loop {j} must be x, y, z whole numbers (thousandths of a foot), two corners or more"))
        })
    })?;
    Ok(Arc::new(areas))
}

fn read_mark(v: &Value, what: &str) -> Read<SurfaceMark> {
    let m = obj(v).ok_or_else(|| format!("{what} must be {{ key, whose, written, looks }}"))?;
    only(m, &["key", "whose", "written", "looks"], what)?;
    Ok(SurfaceMark {
        key: text(m.get("key")).filter(|t| *t != "").ok_or_else(|| format!("{what}'s key must be text"))?,
        users: one_of(m.get("whose"), WHOSE).ok_or_else(|| format!("{what}'s whose must be {}", names_of(WHOSE)))?,
        written: read_written(m.get("written"), &format!("{what}'s written"))?,
        looks: text(m.get("looks")).ok_or_else(|| format!("{what}'s looks must be text"))?,
    })
}

fn read_owned(v: &Value, what: &str) -> Read<OwnedPart> {
    let m = obj(v).ok_or_else(|| format!("{what} must be {{ part, job, key, whose, written, settings, surfaces? }}"))?;
    only(m, &["part", "job", "key", "whose", "written", "settings", "surfaces"], what)?;
    let p = OwnedPart {
        part: or_null(m, "part", id, || format!("{what}'s part must be a part id, or null for one the user deleted"))?,
        job: one_of(m.get("job"), JOBS).ok_or_else(|| format!("{what}'s job must be one of {}", names_of(JOBS)))?,
        key: text(m.get("key")).filter(|t| *t != "").ok_or_else(|| format!("{what}'s key must be text"))?,
        users: one_of(m.get("whose"), WHOSE).ok_or_else(|| format!("{what}'s whose must be {}", names_of(WHOSE)))?,
        written: if m.get("written") == Some(&Value::Null) { None } else { Some(read_written(m.get("written"), &format!("{what}'s written"))?) },
        settings: text(m.get("settings")).ok_or_else(|| format!("{what}'s settings must be text"))?,
        surfaces: match m.get("surfaces") {
            None | Some(Value::Undef) => None,
            v => Some(Arc::new(list_of(v, &format!("{what}'s surfaces"), 0, |x, i| read_mark(x, &format!("{what} surface {i}")))?)),
        },
    };
    match twice(&p.surfaces.iter().flat_map(|l| l.iter()).map(|m| &m.key).collect::<Vec<_>>()) {
        Some(k) => Err(format!("{what} marks the surface {k} twice")),
        None => Ok(p),
    }
}

fn read_owned_list(v: Option<&Value>, what: &str) -> Read<Vec<OwnedPart>> {
    let l = list_of(v, what, 0, |x, i| read_owned(x, &format!("{what} {i}")))?;
    let mut seen = HashSet::new();
    for p in &l {
        let job = JOBS.iter().find(|(_, j)| *j == p.job).map_or("", |(n, _)| n);
        if !seen.insert((job, &p.key)) {
            return Err(format!("{what} has the job and key {job} {} twice", p.key));
        }
    }
    Ok(l)
}

pub(super) fn read_room(v: &Value) -> Read<RoomRecord> {
    let m = obj(v).ok_or("a room is an object: { name, frame, seen, walked, surfaces, light, gravity, crew, access, sight, corridor, inside, belongs, openEdges, uses, parts, crawl }")?;
    let name = text(m.get("name")).filter(|t| !t.to_string().chars().all(crate::js::jsnum::is_js_whitespace)).ok_or("its name must be text, not empty")?;
    let frame = is_rigid(m.get("frame")).ok_or("its frame must be a proper turn and a move (16 numbers, row by row)")?;
    let seen = read_space(m.get("seen"), "its seen space")?;
    let walked = match m.get("walked") {
        Some(Value::Null) => Walked::Nowhere,
        Some(Value::Str(s)) if s == "seen" => Walked::Seen,
        v => Walked::Space(Box::new(read_space(v, "its walkable space")?)),
    };
    let s = m.get("surfaces").and_then(obj).ok_or("its surfaces must be { floor, walls, ceiling }")?;
    only(s, &["floor", "walls", "ceiling"], "its surfaces")?;
    let plain = |k: &str| one_of(s.get(k), SURFACE).ok_or_else(|| format!("its floor, walls and ceiling must each be {}", names_of(SURFACE)));
    let surfaces = RoomSurfaces { floor: plain("floor")?, walls: plain("walls")?, ceiling: plain("ceiling")? };
    let light = list_of(m.get("light"), "its light", 0, |x, i| read_light(x, &format!("its light area {i}")))?;
    let gravity = list_of(m.get("gravity"), "its gravity", 0, |x, i| read_gravity(x, &format!("its gravity area {i}")))?;
    let is = |k: &str| flag(m.get(k)).ok_or("its crew, sight and corridor must each be true or false");
    let (crew, sight, corridor) = (is("crew")?, is("sight")?, is("corridor")?);
    let access = is_int(m.get("access"), 0.0, 255.0).ok_or("its access must be a whole number from 0 to 255")? as u8;
    let inside = texts(m.get("inside"), "its inside")?;
    let b = m.get("belongs").and_then(obj).ok_or("its belongs must be { add, remove }")?;
    only(b, &["add", "remove"], "its belongs")?;
    let belongs = Belongs { add: part_ids(b.get("add"), "its belongs add")?, remove: part_ids(b.get("remove"), "its belongs remove")? };
    let open_edges = texts(m.get("openEdges"), "its openEdges")?;
    let note = match m.get("note") {
        None | Some(Value::Undef) => None,
        Some(n) => {
            let n = obj(n).ok_or("its note must be { text, pictures }")?;
            only(n, &["text", "pictures"], "its note")?;
            Some(RoomNote { text: text(n.get("text")).ok_or("its note's text must be text")?, pictures: texts(n.get("pictures"), "its note's pictures")? })
        }
    };
    let uses = list_of(m.get("uses"), "its uses", 0, |u, i| {
        let what = format!("its use {i}");
        let u = obj(u).ok_or_else(|| format!("{what} must be {{ part, to, at }}"))?;
        only(u, &["part", "to", "at"], &what)?;
        let (part, to) = id(u.get("part")).zip(id(u.get("to"))).ok_or_else(|| format!("{what}'s part and to must be part ids"))?;
        Ok(RoomUse { part, to, at: is_rigid(u.get("at")).ok_or_else(|| format!("{what}'s at must be a proper turn and a move"))? })
    })?;
    let parts = read_owned_list(m.get("parts"), "its owned part")?;
    let crawl = maybe(m, "crawl", flag, || "its crawl must be true or false".to_owned())?.unwrap_or(false);
    Ok(RoomRecord { name, frame, seen, walked, surfaces, light, gravity, crew, access, sight, corridor, inside, belongs, open_edges, note, uses, parts, crawl, extra: rest(m, &ROOM_KEYS) })
}

/// Why `v` isn't a room record, or null when it is one. A record of the wrong shape is kept aside when read; one with a problem of meaning (a down toward a curve whose path crosses itself) is kept and used, and this names the problem.
pub fn room_problem(v: &Value) -> Option<String> {
    let r = match read_room(v) {
        Ok(r) => r,
        Err(why) => return Some(why),
    };
    let run = |s: &Space| if let Space::Run(r) = s { r.down.clone() } else { None };
    let walked = if let Walked::Space(s) = &r.walked { run(s) } else { None };
    let crosses = |d: GravityDown| matches!(&d, GravityDown::Curve { path, closed, .. } if path_crosses_itself(&path_steps(path, *closed, None), *closed));
    let any = r.gravity.iter().map(|g| g.down.clone()).chain(run(&r.seen)).chain(walked).any(crosses);
    any.then(|| "its down toward a curve follows a path that crosses itself, so the nearest point of the path jumps where it crosses; draw the path so it doesn't".to_owned())
}

pub(crate) fn read_link_end(v: &Value, what: &str) -> Read<LinkEnd> {
    let m = obj(v).ok_or_else(|| format!("{what} must be {{ room, at, on? }} or {{ outside: true, at }}"))?;
    let at = || is_rigid(m.get("at")).ok_or_else(|| format!("{what}'s at must be a proper turn and a move"));
    if let Some(o) = m.get("outside") {
        only(m, &["outside", "at"], what)?;
        return if *o == Value::Bool(true) { Ok(LinkEnd::Outside { at: at()? }) } else { Err(format!("{what}'s outside must be true")) };
    }
    only(m, &["room", "at", "on"], what)?;
    let room = text(m.get("room")).ok_or_else(|| format!("{what}'s room must be a room key"))?;
    let at = at()?;
    let on = match m.get("on") {
        None | Some(Value::Undef) => None,
        Some(on) => {
            let on = obj(on).ok_or_else(|| format!("{what}'s on must be {{ piece?, edge?, leg?, t? }}"))?;
            only(on, &["piece", "edge", "leg", "t"], &format!("{what}'s on"))?;
            let named = |k: &str| maybe(on, k, text, || format!("{what}'s on piece and leg must be text"));
            Some(LinkOn {
                piece: named("piece")?,
                leg: named("leg")?,
                edge: maybe(on, "edge", |v| is_int(v, 0.0, f64::MAX), || format!("{what}'s on edge must be a whole number from 0"))?,
                t: maybe(on, "t", num, || format!("{what}'s on t must be a number"))?,
            })
        }
    };
    Ok(LinkEnd::Room { room, at, on })
}

pub(super) fn read_link(v: &Value) -> Read<RoomLink> {
    let m = obj(v).ok_or("a link is an object: { kind, ends, outline, part, planned, gap, crew, parts }")?;
    let kind = one_of(m.get("kind"), LINK_KINDS).ok_or_else(|| format!("its kind must be one of {}", names_of(LINK_KINDS)))?;
    let ends = list_of(m.get("ends"), "its ends", 1, |e, i| read_link_end(e, &format!("its end {i}")))?;
    let outline = read_corners(m.get("outline"), "its outline", 0)?;
    let part = or_null(m, "part", id, || "its part must be a part id, or null".to_owned())?;
    let (planned, crew) = flag(m.get("planned")).zip(flag(m.get("crew"))).ok_or("its planned and crew must each be true or false")?;
    let gap = match m.get("gap") {
        Some(Value::Null) => None,
        g => {
            let g = g.and_then(obj).ok_or("its gap must be { why, at }, or null")?;
            only(g, &["why", "at"], "its gap")?;
            let why = one_of(g.get("why"), GAPS).ok_or_else(|| format!("its gap's why must be one of {}", names_of(GAPS)))?;
            Some(Gap { why, at: nums(g.get("at")).ok_or("its gap's at must be a point [x, y, z]")? })
        }
    };
    let parts = read_owned_list(m.get("parts"), "its owned part")?;
    Ok(RoomLink { kind, ends, outline, part, planned, gap, crew, parts, extra: rest(m, &LINK_KEYS) })
}

/// Why `v` isn't a room link (its unknown top-level keys aside), or null when it is one.
pub fn room_link_problem(v: &Value) -> Option<String> {
    read_link(v).err()
}

pub(crate) fn read_box(v: Option<&Value>) -> Read<Option<RoomBox>> {
    if v == Some(&Value::Null) {
        return Ok(None);
    }
    let m = v.and_then(obj).ok_or("its box must be { min, max }, or null")?;
    only(m, &["min", "max"], "its box")?;
    let b = nums::<3>(m.get("min")).zip(nums::<3>(m.get("max"))).filter(|(a, b)| (0..3).all(|i| a[i] <= b[i]));
    b.map(|(min, max)| Some(RoomBox { min, max })).ok_or_else(|| "its box needs min and max points, min at or below max on each axis".to_owned())
}

// ------------------------------------------------------------------ reading the entry

/// The number at the end of a key, NaN when it has none.
fn key_number(k: &Text) -> f64 {
    let s = k.to_string();
    parse_js_number(s.rsplit('-').next().unwrap_or(""))
}

/// Keys by their number, then by their text; those without a number last.
pub(super) fn by_key_number(a: &Text, b: &Text) -> Ordering {
    let n = |k: &Text| Some(key_number(k)).filter(|n| !n.is_nan()).unwrap_or(f64::INFINITY);
    n(a).total_cmp(&n(b)).then_with(|| cmp_utf16_units(&a.to_units(), &b.to_units()))
}

/// The records of one kind, by key number: the ones that can be used, the others in `aside` with a warning each.
fn read_records<T>(raw: &Map, kind: &str, warnings: &mut Vec<String>, read: impl Fn(&Value) -> Read<T>) -> (Vec<(Text, T)>, Extra) {
    let mut all: Vec<(&Text, &Value)> = raw.get(&format!("{kind}s")).and_then(obj).into_iter().flat_map(Map::iter).collect();
    all.sort_by(|a, b| by_key_number(a.0, b.0));
    let (mut good, mut aside) = (vec![], Map::new());
    for (k, v) in all {
        let named = k.as_str().is_some_and(|s| number_after(s, &format!("{kind}-")).is_some());
        match if named { read(v) } else { Err(format!("the key must be '{kind}-' and a whole number from 1")) } {
            Ok(x) => good.push((k.clone(), x)),
            Err(why) => {
                aside.insert_key(k.clone(), v.clone());
                warnings.push(format!("Kept the {kind} \"{k}\" as it was without using it: {why}."));
            }
        }
    }
    (good, super::given::some_map(aside))
}

/// Reads the companion's top-level `rooms` value.
pub fn read_rooms(raw: &Value) -> ReadRoomsResult {
    read_entry(raw).unwrap_or_else(|why| ReadRoomsResult {
        entry: Arc::new(RoomsEntry { next: 1.0, ..RoomsEntry::default() }),
        unused: None,
        value: Some(raw.clone()),
        warnings: vec![format!("Kept the rooms as they were without using them: {why}. Drydock reads the rooms from the design's walkable spaces instead.")],
    })
}

fn read_entry(raw: &Value) -> Read<ReadRoomsResult> {
    const KINDS: [&str; 2] = ["rooms", "links"];
    let m = obj(raw).ok_or("the rooms entry isn't an object")?;
    match is_int(m.get("v"), f64::MIN, f64::MAX) {
        Some(v) if v > 1.0 => return Err(format!("the rooms entry is version {}, newer than this Drydock reads", to_js_string(v))),
        Some(1.0) => {}
        _ => return Err("the rooms entry has no version 1".to_owned()),
    }
    if let Some(k) = KINDS.iter().find(|k| m.get(k).is_some_and(|v| obj(v).is_none())) {
        return Err(format!("its {k} isn't an object"));
    }
    let mut next = is_int(m.get("next"), 1.0, f64::MAX).ok_or("its next must be a whole number from 1")?;
    let mut w = vec![];
    let mut unused = RoomsUnused::default();
    let mut e = RoomsEntry::default();
    let mut names = HashSet::new();
    // A room's own warnings come beside those of the rooms kept aside, in key order.
    let all = m.get("rooms").and_then(obj);
    let mut keys: Vec<(&Text, &Value)> = all.into_iter().flat_map(Map::iter).collect();
    keys.sort_by(|a, b| by_key_number(a.0, b.0));
    let mut aside = Map::new();
    for (k, v) in keys {
        let named = k.as_str().is_some_and(|s| number_after(s, "room-").is_some());
        let mut r = match if named { read_room(v) } else { Err("the key must be 'room-' and a whole number from 1".to_owned()) } {
            Ok(r) => r,
            Err(why) => {
                aside.insert_key(k.clone(), v.clone());
                w.push(format!("Kept the room \"{k}\" as it was without using it: {why}."));
                continue;
            }
        };
        if names.contains(&to_lower_case(&r.name.to_string())) {
            let n = (2..).find(|n| !names.contains(&to_lower_case(&format!("{} {n}", r.name)))).unwrap_or(2);
            w.push(format!("Two rooms were named \"{}\"; the second ({k}) is now \"{} {n}\".", r.name, r.name));
            r.name = Text::from_units(&[r.name.to_units(), format!(" {n}").encode_utf16().collect()].concat());
        }
        names.insert(to_lower_case(&r.name.to_string()));
        e.rooms.insert(k.clone(), Arc::new(r));
    }
    unused.rooms = super::given::some_map(aside);
    let (links, aside) = read_records(m, "link", &mut w, read_link);
    (e.links, unused.links) = (links.into_iter().map(|(k, l)| (k, Arc::new(l))).collect(), aside);
    let numbered = |k: &Text| {
        let (word, _) = k.as_str()?.split_once('-')?;
        number_after(k.as_str()?, &format!("{word}-")).filter(|_| !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase()))
    };
    let top = KINDS.iter().filter_map(|k| m.get(k).and_then(obj)).flat_map(Map::iter).filter_map(|(k, _)| numbered(k)).fold(0.0, js_max);
    if top >= next {
        w.push(format!("The rooms entry's next key number was {}, but it already holds {}, so new keys start from {}.", to_js_string(next), to_js_string(top), to_js_string(top + 1.0)));
        next = top + 1.0;
    }
    e.next = next;
    let eye = |o: &Map, k: &str| match o.get(k) {
        Some(Value::Num(x)) if (0.5..=7.5).contains(x) => Some(*x),
        _ => None,
    };
    // Sizes no player has are left out, as if nothing was said.
    e.players = m.get("players").and_then(obj).and_then(|o| Some(Players { eye_ft: eye(o, "eyeFt")?, largest_eye_ft: eye(o, "largestEyeFt") }));
    e.extra = rest(m, &["v", "rooms", "links", "next", "players"]);
    let any = unused.rooms.is_some() || unused.links.is_some();
    Ok(ReadRoomsResult { entry: Arc::new(e), unused: any.then(|| Arc::new(unused)), value: None, warnings: w })
}

/// Why a saved file would not give back the records `now` has and `was` has not: each of those written as the file has it and read by the
/// reader of the file, which would keep it aside without using it. None when all of them can be read. For an edit, before it ends.
pub(crate) fn unreadable(now: &Arc<RoomsEntry>, was: Option<&Arc<RoomsEntry>>) -> Option<String> {
    if was.is_some_and(|w| Arc::ptr_eq(w, now)) {
        return None;
    }
    let old_room = |k: &Text| was.and_then(|w| w.rooms.get(k));
    let old_link = |k: &Text| was.and_then(|w| w.links.get(k));
    for (k, r) in now.rooms.iter().filter(|(k, r)| !old_room(k).is_some_and(|o| Arc::ptr_eq(o, r))) {
        if let Err(why) = read_room(&super::rooms_write::room(r)) {
            return Some(format!("the room {} ({k}): {why}", r.name));
        }
    }
    for (k, l) in now.links.iter().filter(|(k, l)| !old_link(k).is_some_and(|o| Arc::ptr_eq(o, l))) {
        if let Err(why) = read_link(&super::rooms_write::link(l)) {
            return Some(format!("the connection {k}: {why}"));
        }
    }
    None
}

/// The `rooms` value a companion writes: the entry, with the records kept aside written back under their keys.
pub fn write_rooms_with(e: &Arc<RoomsEntry>, unused: Option<&Arc<RoomsUnused>>) -> Map {
    write_rooms(e, unused.map(|u| &**u))
}

// ------------------------------------------------------------------ new keys

fn new_key(e: &RoomsEntry, prefix: &str) -> (Text, RoomsEntry) {
    (format!("{prefix}-{}", to_js_string(e.next)).into(), RoomsEntry { next: e.next + 1.0, ..e.clone() })
}

/// `e` with `room` added under the next key (room-`<next>`).
pub fn with_new_room(e: &Arc<RoomsEntry>, room: RoomRecord) -> (Arc<RoomsEntry>, Text) {
    let (key, mut next) = new_key(e, "room");
    next.rooms.insert(key.clone(), Arc::new(room));
    (Arc::new(next), key)
}

/// `e` with a link of `kind` between `ends` added under the next key: no outline or part, not planned, no gap, no owned parts. A lift Drydock makes is for players (crew false); any other link starts with crew true. The caller changes what it has.
pub fn with_new_link(e: &Arc<RoomsEntry>, kind: RoomLinkKind, ends: Vec<LinkEnd>, change: &mut dyn FnMut(&mut RoomLink)) -> (Arc<RoomsEntry>, Text) {
    let mut link = RoomLink { kind, ends, outline: vec![], part: None, planned: false, gap: None, crew: kind != RoomLinkKind::Lift, parts: vec![], extra: None };
    change(&mut link);
    let (key, mut next) = new_key(e, "link");
    next.links.insert(key.clone(), Arc::new(link));
    (Arc::new(next), key)
}

/// The frame a link's shapes (its outline and owned parts) are kept in: its first end's place, in the ship.
pub fn link_frame(e: &Arc<RoomsEntry>, l: &Arc<RoomLink>) -> Option<Mat4> {
    match l.ends.first()? {
        LinkEnd::Outside { at } => Some(*at),
        LinkEnd::Room { room, at, .. } => Some(multiply(&e.rooms.get(room)?.frame, at)),
    }
}

// ------------------------------------------------------------------ rooms taken elsewhere

/// Rooms and the links between them with everything of them moved by `m`, which may scale them evenly or mirror them: a saved room placed
/// in a ship. As `follow_rooms` changes a room all of whose parts move. None when `m` stretches them.
pub(crate) fn rooms_by(m: &Mat4, rooms: &Rec<Arc<RoomRecord>>, links: &Rec<Arc<RoomLink>>) -> Option<(Rec<Arc<RoomRecord>>, Rec<Arc<RoomLink>>)> {
    let whole = frame_after(m, &identity(), 0);
    if !whole.similar {
        return None;
    }
    // What a move leaves of a scale of 1 is rounding.
    let near = |s: f64| if (s - 1.0).abs() < 1e-12 { 1.0 } else { s };
    let after = |f: &Mat4| {
        let mut a = frame_after(m, f, 0);
        a.k.s = near(a.k.s);
        a
    };
    let k = Change { s: near(whole.k.s), ..whole.k };
    let room = |r: &RoomRecord| {
        let f = after(&r.frame);
        Arc::new(RoomRecord { frame: squared(&f.frame), ..f.k.room(r) })
    };
    let end = |x: &LinkEnd| match x {
        LinkEnd::Outside { at } => LinkEnd::Outside { at: squared(&after(at).frame) },
        LinkEnd::Room { room, at, on } => LinkEnd::Room { room: room.clone(), at: k.frame(at), on: on.clone() },
    };
    let link = |l: &RoomLink| {
        let gap = l.gap.map(|g| Gap { at: point_by(m, &g.at), ..g });
        let next = RoomLink { ends: l.ends.iter().map(end).collect(), outline: k.corners(&l.outline), parts: k.owned(&l.parts), gap, extra: look_scaled(&l.extra, k.s), ..l.clone() };
        Arc::new(made_after(next, k.s, m, &|c| k.corners(c), &|at| squared(&after(at).frame)))
    };
    Some((rooms.iter().map(|(key, r)| (key.clone(), room(r))).collect(), links.iter().map(|(key, l)| (key.clone(), link(l))).collect()))
}

// ------------------------------------------------------------------ turned over in itself

/// The mirror across the middle of a frame, square to its x, or its y for `flip` 1. What a mirror does to a frame is this first, and then a turn and a move.
pub(crate) fn own_mirror(at: &Mat4, flip: usize) -> Mat4 {
    let n: Vec3 = [at[flip], at[4 + flip], at[8 + flip]];
    let far = dot(&n, &[at[3], at[7], at[11]]);
    std::array::from_fn(|i| match (i / 4, i % 4) {
        (3, c) => if c == 3 { 1.0 } else { 0.0 },
        (r, 3) => 2.0 * far * n[r] + 0.0,
        (r, c) => (if r == c { 1.0 } else { 0.0 }) - 2.0 * n[r] * n[c] + 0.0,
    })
}

/// A room's record after its parts went through its frame's own mirror, square to its x: the frame is the same.
pub(crate) fn room_turned_over(r: &RoomRecord) -> RoomRecord {
    Change { mirror: true, ..NO_CHANGE }.room(r)
}

/// The same for a link whose place in the ship is `at`. Its ends are the same.
pub(crate) fn link_turned_over(l: &RoomLink, at: &Mat4, flip: usize) -> RoomLink {
    let (k, m) = (Change { mirror: true, flip, ..NO_CHANGE }, own_mirror(at, flip));
    let next = RoomLink { outline: k.corners(&l.outline), parts: k.owned(&l.parts), ..l.clone() };
    made_after(next, 1.0, &m, &|c| k.corners(c), &|at| frame_after(&m, at, flip).frame)
}

// ------------------------------------------------------------------ following a whole move

/// `m`'s turn applied to a direction.
fn lin(m: &Mat4, v: &Vec3) -> Vec3 {
    std::array::from_fn(|i| m[4 * i] * v[0] + m[4 * i + 1] * v[1] + m[4 * i + 2] * v[2])
}

fn point_by(m: &Mat4, p: &Vec3) -> Vec3 {
    let l = lin(m, p);
    [l[0] + m[3] + 0.0, l[1] + m[7] + 0.0, l[2] + m[11] + 0.0]
}

/// How a frame goes when the ship around it is moved.
struct FrameAfter {
    /// A proper turn again.
    frame: Mat4,
    /// What it leaves to the shapes kept in it.
    k: Change,
    /// False when the move stretches unevenly: the frame then takes the nearest turn, and its shapes are left as they were
    /// (its parts no longer match, so they become the user's).
    similar: bool,
}

/// A change of the shapes kept in a frame: scale s, and the `flip` axis (0 x, 1 y) flipped for a mirror.
#[derive(Clone, Copy)]
struct Change {
    s: f64,
    mirror: bool,
    flip: usize,
}

const NO_CHANGE: Change = Change { s: 1.0, mirror: false, flip: 0 };

fn frame_after(m: &Mat4, f: &Mat4, flip: usize) -> FrameAfter {
    let g = multiply(m, f);
    let det = determinant3(&g);
    let s = cbrt(det.abs());
    let q: [Vec3; 3] = std::array::from_fn(|c| [g[c] / s, g[4 + c] / s, g[8 + c] / s]);
    let square = |a: usize, b: usize| (dot(&q[a], &q[b]) - if a == b { 1.0 } else { 0.0 }).abs() <= 1e-9;
    let similar = s > 0.0 && s.is_finite() && (0..3).all(|a| (a..3).all(|b| square(a, b)));
    let mirror = similar && det < 0.0;
    let mut axes = q;
    if !similar {
        // The nearest turn by Gram-Schmidt from the z axis (the up), which matters most.
        let z = unit_div_hypot(&q[2]);
        let xd = dot(&q[0], &z);
        let x = unit_div_hypot(&std::array::from_fn(|i| q[0][i] - z[i] * xd));
        axes = [x, cross(&z, &x), z];
    }
    if mirror {
        axes[flip] = axes[flip].map(|x| -x);
    }
    let [x, y, z] = axes;
    let frame = [x[0], y[0], z[0], g[3], x[1], y[1], z[1], g[7], x[2], y[2], z[2], g[11], 0.0, 0.0, 0.0, 1.0].map(|x| x + 0.0);
    FrameAfter { frame, k: Change { s: if similar { s } else { 1.0 }, mirror, flip }, similar }
}

/// Whether `m` mirrors what it moves, with no stretching: what `follow_rooms` takes for a mirror.
pub(crate) fn mirrors(m: &Mat4) -> bool {
    frame_after(m, &identity(), 0).k.mirror
}

/// The name in a mirrored corridor of the side that is called `key` before: left and right are by the way people go (interior/runs.rs
/// `run_surfaces`), and a mirror changes them round. None for one that keeps its name: a piece's sides are numbered, and keep their numbers.
pub(crate) fn side_in_mirror(key: &str) -> Option<String> {
    let (of, side) = key.rsplit_once('.')?;
    match side {
        "left" => Some(format!("{of}.right")),
        "right" => Some(format!("{of}.left")),
        _ => None,
    }
}

fn turned_back(k: &Change, x: f64) -> f64 {
    if k.mirror { -x + 0.0 } else { x }
}

impl Change {
    fn is_none(&self) -> bool {
        self.s == 1.0 && !self.mirror
    }

    fn sign(&self, axis: usize) -> f64 {
        if self.mirror && axis == self.flip { -1.0 } else { 1.0 }
    }

    fn pt(&self, p: &Vec3) -> Vec3 {
        [p[0] * self.s * self.sign(0) + 0.0, p[1] * self.s * self.sign(1) + 0.0, p[2] * self.s + 0.0]
    }

    fn dir(&self, p: &Vec3) -> Vec3 {
        unit_div_hypot(&Change { s: 1.0, ..*self }.pt(p))
    }

    fn corner(&self, c: &Corner) -> Corner {
        let [x, y, _] = self.pt(&[c.at[0], c.at[1], 0.0]);
        Corner { at: [x, y], bulge: c.bulge.map(|b| turned_back(self, b)) }
    }

    fn corners(&self, l: &[Corner]) -> Vec<Corner> {
        l.iter().map(|c| self.corner(c)).collect()
    }

    /// A frame kept in a changed frame: its turn conjugated by the flip, its place changed as a point.
    fn frame(&self, a: &Mat4) -> Mat4 {
        if self.is_none() {
            return *a;
        }
        let mut out = *a;
        for r in 0..3 {
            for c in 0..3 {
                out[r * 4 + c] = a[r * 4 + c] * self.sign(r) * self.sign(c) + 0.0;
            }
        }
        [out[3], out[7], out[11]] = self.pt(&[a[3], a[7], a[11]]);
        out
    }

    fn slope(&self, s: &Slope) -> Slope {
        let flip = |axis: usize, x: f64| if self.mirror && self.flip == axis { -x + 0.0 } else { x };
        Slope { z: s.z * self.s + 0.0, x: flip(0, s.x), y: flip(1, s.y) }
    }

    fn piece(&self, p: &Piece) -> Piece {
        let ceiling = match &p.ceiling {
            Ceiling::Dome { z, rise } => Ceiling::Dome { z: z * self.s + 0.0, rise: rise * self.s + 0.0 },
            Ceiling::Slope(s) => Ceiling::Slope(self.slope(s)),
        };
        Piece { id: p.id.clone(), outline: self.corners(&p.outline), floor: self.slope(&p.floor), ceiling }
    }

    fn down(&self, d: &GravityDown) -> GravityDown {
        match d {
            GravityDown::Flat { dir } => GravityDown::Flat { dir: self.dir(dir) },
            GravityDown::Point { at, inward } => GravityDown::Point { at: self.pt(at), inward: *inward },
            GravityDown::Line { at, along, inward } => GravityDown::Line { at: self.pt(at), along: self.dir(along), inward: *inward },
            GravityDown::Floor => GravityDown::Floor,
            // The path's own frame turned by the flip; its corners scaled, and flipped across its x for a mirror.
            GravityDown::Curve { frame, path, closed, inward } => GravityDown::Curve { frame: self.frame(frame), path: Change { flip: 0, ..*self }.corners(path), closed: *closed, inward: *inward },
        }
    }

    fn space(&self, s: &Space) -> Space {
        let pieces = |l: &[Piece]| l.iter().map(|p| self.piece(p)).collect();
        match s {
            Space::Pieces(l) => Space::Pieces(pieces(l)),
            Space::Run(r) => Space::Run(Run {
                start: self.pt(&r.start),
                legs: r.legs.iter().map(|l| Leg { id: l.id.clone(), to: self.pt(&l.to), bulge: l.bulge.map(|b| turned_back(self, b)), jog: l.jog, facing: l.facing.map(|d| { let [x, y, _] = self.dir(&[d[0], d[1], 0.0]); [x, y] }), roll: l.roll.map(|x| turned_back(self, x)) }).collect(),
                closed: r.closed,
                width: r.width * self.s + 0.0,
                height: r.height * self.s + 0.0,
                down: r.down.as_ref().map(|d| self.down(d)),
                shape: r.shape.as_ref().map(|s| if self.mirror { Arc::new(s.mirrored()) } else { s.clone() }),
            }),
            // How far people stay from a hull goes by the game's own step, not by the ship's size.
            Space::Parts(_) | Space::Filled { .. } => s.clone(),
            Space::Hull { ids, at } => Space::Hull { ids: ids.clone(), at: self.pt(at) },
            Space::Fit { of, options, pieces: l } => Space::Fit { of: of.clone(), options: *options, pieces: pieces(l) },
            // Its points stay as they are and its frame takes the change, a mirror too (`net::placed` turns the areas about then).
            Space::Body(b) => {
                let at = |p: Vec3| self.pt(&p);
                let [x, y, z] = [at([1.0, 0.0, 0.0]), at([0.0, 1.0, 0.0]), at([0.0, 0.0, 1.0])];
                let m = [x[0], y[0], z[0], 0.0, x[1], y[1], z[1], 0.0, x[2], y[2], z[2], 0.0, 0.0, 0.0, 0.0, 1.0];
                Space::Body(Arc::new(super::body::BodyDrawing { frame: multiply(&m, &b.frame), ..(**b).clone() }))
            }
        }
    }

    /// Written outlines after a change of their frame: corners scaled and flipped, loops turned back for a mirror so they
    /// keep their facing.
    fn written(&self, w: &Arc<Written>) -> Arc<Written> {
        if self.is_none() {
            return w.clone();
        }
        let one = |l: &Vec<f64>| {
            let mut pts: Vec<Vec3> = l.as_chunks::<3>().0.iter().map(|p| self.pt(p).map(|x| js_round(x) + 0.0)).collect();
            if self.mirror && pts.len() >= 3 {
                pts.reverse();
            }
            pts.concat()
        };
        Arc::new(canonical_written(&w.iter().map(|a| a.iter().map(one).collect()).collect::<Vec<Vec<Vec<f64>>>>()))
    }

    /// A direction setting (gravity_up) in a settings text, changed with its frame; the text as it was when there is none.
    fn settings(&self, t: &Text) -> Text {
        let changed = || {
            let s = t.as_str().filter(|s| self.mirror && s.contains("\"gravity_up\""))?;
            let mut o = obj(&parse(s).ok()?)?.clone();
            let mut settings = obj(o.get("settings")?)?.clone();
            let up = nums::<3>(settings.get("gravity_up"))?;
            settings.insert("gravity_up".to_owned(), super::given::num_list(&self.dir(&up)));
            o.insert("settings".to_owned(), Value::Obj(settings));
            Some(stringify(&Value::Obj(o), None).into())
        };
        changed().unwrap_or_else(|| t.clone())
    }

    /// What a side, an edge or a path of the room is called after a mirror, so that a name goes on meaning what it did: a corridor's by its
    /// left and right; an edge and a path that are named by where they are in the room (interior/edges.rs, paths.rs), by that place.
    fn name(&self, key: &Text) -> Text {
        let Some(s) = key.as_str().filter(|_| self.mirror) else { return key.clone() };
        let place = |s: &str| -> Option<Vec3> {
            let l = s.split(',').map(|x| x.parse().ok()).collect::<Option<Vec<f64>>>()?;
            Some(self.pt(&l.try_into().ok()?))
        };
        let edge = || Some(crate::interior::edges::name_at(&place(s.strip_prefix("at ")?)?));
        let path = || {
            let (a, b) = s.split_once(" to ")?;
            Some(crate::interior::paths::name_of_leg(&[place(a)?, place(b)?]))
        };
        side_in_mirror(s).or_else(edge).or_else(path).map_or_else(|| key.clone(), Text::from)
    }

    fn owned(&self, l: &[OwnedPart]) -> Vec<OwnedPart> {
        if self.is_none() {
            return l.to_vec();
        }
        let mark = |m: &SurfaceMark| SurfaceMark { key: self.name(&m.key), written: self.written(&m.written), looks: looks_scaled(&m.looks, self.s), ..m.clone() };
        let one = |p: &OwnedPart| OwnedPart { key: self.name(&p.key), written: p.written.as_ref().map(|w| self.written(w)), settings: self.settings(&p.settings), surfaces: p.surfaces.as_ref().map(|l| Arc::new(l.iter().map(mark).collect())), ..p.clone() };
        l.iter().map(one).collect()
    }

    /// A box is the same seen in a mirror, so its frame's own flip leaves it whole.
    fn fix(&self, f: &LightFix) -> LightFix {
        LightFix { boxes: f.boxes.iter().map(|b| FixBox { at: self.frame(&b.at), size: b.size.map(|x| x * self.s) }).collect(), ..f.clone() }
    }

    /// A room's record after its frame was changed: every shape kept in the frame changed the same way.
    fn room(&self, r: &RoomRecord) -> RoomRecord {
        if self.is_none() {
            return r.clone();
        }
        RoomRecord {
            seen: self.space(&r.seen),
            walked: if let Walked::Space(s) = &r.walked { Walked::Space(Box::new(self.space(s))) } else { r.walked.clone() },
            gravity: r.gravity.iter().map(|g| GravityArea { down: self.down(&g.down), ..g.clone() }).collect(),
            uses: r.uses.iter().map(|u| RoomUse { at: self.frame(&u.at), ..u.clone() }).collect(),
            light: r.light.iter().map(|l| LightArea { fix: l.fix.as_ref().map(|f| self.fix(f)), ..l.clone() }).collect(),
            parts: self.owned(&r.parts),
            open_edges: r.open_edges.iter().map(|k| self.name(k)).collect(),
            extra: crate::interior::platforms::extra_changed(look_scaled(&r.extra, self.s), self.s, &|k| self.name(k)),
            ..r.clone()
        }
    }
}

/// Where a loop starts: its lowest corner (least z, then y, then x). A path's two ends (a loop of two corners) stay in their order.
pub fn canonical_loop(l: &[f64]) -> Vec<f64> {
    let mut out = l.to_vec();
    if l.len() >= 9 {
        let below = |a: usize, b: usize| [2, 1, 0].iter().map(|k| (l[a * 3 + k], l[b * 3 + k])).find(|(x, y)| x != y).is_some_and(|(x, y)| x < y);
        let best = (1..l.len() / 3).fold(0, |best, i| if below(i, best) { i } else { best });
        out.rotate_left(best * 3);
    }
    out
}

/// The order written outlines are kept in: loops by their first corners (z, then y, then x) and their length, then areas the same way.
pub fn canonical_written(w: &[Vec<Vec<f64>>]) -> Vec<Vec<Vec<f64>>> {
    let cmp = |a: &Vec<f64>, b: &Vec<f64>| {
        let by = [2, 1, 0].iter().map(|k| a[*k].partial_cmp(&b[*k]).unwrap_or(Ordering::Equal)).find(|o| o.is_ne());
        by.unwrap_or_else(|| a.len().cmp(&b.len()))
    };
    let mut areas: Vec<Vec<Vec<f64>>> = w
        .iter()
        .map(|a| {
            let mut a: Vec<Vec<f64>> = a.iter().map(|l| canonical_loop(l)).collect();
            a.sort_by(cmp);
            a
        })
        .collect();
    areas.sort_by(|a, b| cmp(&a[0], &b[0]));
    areas
}

/// Looks after a scale by `s`: the texture scale after '@' (build/room-owned.ts looksOf) is per foot, so it divides by s.
pub fn looks_scaled(looks: &Text, s: f64) -> Text {
    let scaled = || {
        let (head, tail) = looks.as_str().filter(|_| s != 1.0)?.rsplit_once('@')?;
        let r = Some(parse_js_number(tail)).filter(|r| r.is_finite())?;
        Some(format!("{head}@{}", to_precision(r / s, 9)).into())
    };
    scaled().unwrap_or_else(|| looks.clone())
}

/// The parts that make a room go along when they all move: its owned parts that are held, and the models its spaces are.
pub(crate) fn room_members(r: &RoomRecord) -> Vec<PartId> {
    let bare = RoomRecord { belongs: Belongs::default(), uses: vec![], ..r.clone() };
    room_part_ids(&bare).collect()
}

/// The companion with the rooms record following parts `ids` moved whole by `m` (transformParts, transformDesign, a scale of the ship, a turret's set moved with its screen). A room all of whose parts moved has its frame moved along; a scale changes its shapes and a mirror mirrors them across the room's own x, keeping the frame a proper turn, so its parts still match. A room only some of whose parts moved keeps its frame.
pub fn follow_rooms(c: &Arc<Companion>, ids: &[PartId], m: &Mat4) -> Result<Arc<Companion>, SohError> {
    let Some(e) = c.rooms.as_ref().filter(|_| !is_identity(m)) else { return Ok(c.clone()) };
    let moved: HashSet<PartId> = ids.iter().copied().collect();
    let goes = |l: &[PartId]| !l.is_empty() && l.iter().all(|id| moved.contains(id));
    let moved_rooms: JsSet<Text> = e.rooms.iter().filter(|(_, r)| goes(&room_members(r))).map(|(k, _)| k.clone()).collect();
    let rides = |x: &LinkEnd| matches!(x, LinkEnd::Room { room, .. } if moved_rooms.has(room));
    let parts_go = |l: &RoomLink| goes(&link_part_ids(l).collect::<Vec<_>>());
    let moved_links: Vec<&Text> = e.links.iter().filter(|(_, l)| parts_go(l) || l.ends.iter().any(rides)).map(|(k, _)| k).collect();
    if moved_rooms.is_empty() && moved_links.is_empty() {
        return Ok(c.clone());
    }

    let whole = frame_after(m, &identity(), 0);
    let mut next = (**e).clone();
    for k in moved_rooms.iter() {
        let Some(r) = e.rooms.get(k) else { continue };
        let f = frame_after(m, &r.frame, 0);
        next.rooms.insert(k.clone(), Arc::new(RoomRecord { frame: f.frame, ..f.k.room(r) }));
    }
    for k in moved_links {
        let Some(l) = e.links.get(k) else { continue };
        let (has_parts, go) = (link_part_ids(l).next().is_some(), parts_go(l));
        // How the place of an end in its room's frame changes with the room.
        let riding = |room: &Text, at: &Mat4| e.rooms.get(room).filter(|_| moved_rooms.has(room)).map(|r| frame_after(m, &r.frame, 0).k.frame(at));
        let shapes = match l.ends.first() {
            _ if has_parts => if go { whole.k } else { NO_CHANGE },
            // A planned link with no parts yet: its shapes go with its first end.
            Some(LinkEnd::Room { room, .. }) if moved_rooms.has(room) => e.rooms.get(room).map_or(NO_CHANGE, |r| frame_after(m, &r.frame, 0).k),
            _ => NO_CHANGE,
        };
        let end = |x: &LinkEnd| -> Result<LinkEnd, SohError> {
            // A link with parts goes where they go, whichever end moved: each end keeps its place in the ship, moved when
            // the parts moved, and a room end is kept in its room's new frame. So the frame its shapes are kept in moves
            // exactly as its parts did, and they still match.
            Ok(match x {
                LinkEnd::Outside { at } if has_parts && go => LinkEnd::Outside { at: frame_after(m, at, 0).frame },
                LinkEnd::Outside { .. } => x.clone(),
                LinkEnd::Room { room, at, on } => {
                    let held = e.rooms.get(room).filter(|_| has_parts && moved_rooms.has(room) != go);
                    let at = match held {
                        None => riding(room, at).unwrap_or(*at),
                        Some(r) => {
                            let place = multiply(&r.frame, at);
                            let there = if go { frame_after(m, &place, 0).frame } else { place };
                            let frame = next.rooms.get(room).map_or(r.frame, |r| r.frame);
                            multiply(&invert_affine(&frame)?, &there).map(|x| x + 0.0)
                        }
                    };
                    LinkEnd::Room { room: room.clone(), at, on: on.clone() }
                }
            })
        };
        let ends = l.ends.iter().map(end).collect::<Result<_, _>>()?;
        let outline = if shapes.is_none() { l.outline.clone() } else { shapes.corners(&l.outline) };
        let link = RoomLink { ends, outline, parts: if has_parts { shapes.owned(&l.parts) } else { l.parts.clone() }, ..(**l).clone() };
        let link = if shapes.is_none() { link } else { made_after(link, shapes.s, m, &|c| shapes.corners(c), &|at| frame_after(m, at, 0).frame) };
        next.links.insert(k.clone(), Arc::new(link));
    }
    Ok(Arc::new(Companion { rooms: Some(Arc::new(next)), ..(**c).clone() }))
}
