// SPDX-License-Identifier: MIT
//! What Drydock remembers of a link beside its record's fields: where its walls were cut, which parts of its own ride with it (a door
//! at each stop), a lift's stops by name, how an entrance's way down is made. It is one key of the link, `made`, which a
//! version that doesn't know it keeps and writes back as it was. The same goes for what is in it: a key this version doesn't know, or a value it
//! can't read, is written back beside the rest (`More`, `LinkMade::unread`).
//!
//! Why it is needed: a hole can be healed only where it was cut and only as it was cut, and a room may have moved off since;
//! a door part is no owned part, so where it was last put is the only way to tell whether it has gone along already.

use super::entrances::DownBy;
use crate::companion::rooms::{is_rigid, read_corners};
use crate::companion::{Corner, RoomLink, Text};
use crate::format::parts::PartId;
use crate::js::json::Map;
use crate::model::args::is_int;
use crate::model::mat4::{apply_point, Mat4};
use crate::vec3::{Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

const KEY: &str = "made";

/// Keys that weren't understood, as they came.
pub type More = Option<Arc<Map>>;

/// A part that rides with a place of the link: where that place was in the ship when the part was last put there, and two of
/// the part's points then.
#[derive(Clone, PartialEq, Debug)]
pub struct Held {
    pub part: PartId,
    pub at: Mat4,
    pub marks: [Vec3; 2],
    /// The stop it stands at, by its id; None for the link's own door.
    pub stop: Option<Text>,
    /// Drydock shaped it from the outline, so it may shape it again. Else it is the user's door.
    pub shaped: bool,
    pub more: More,
}

/// A hull or modeled wall Drydock cut, the place of the hole in the ship then, and its rim as cut.
#[derive(Clone, PartialEq, Debug)]
pub struct CutMade {
    pub part: PartId,
    pub at: Mat4,
    pub rim: Vec<Corner>,
    /// How far along the hole's axis the wall was cut.
    pub range: Vec2,
    /// The cut went through a solid and lined the hole.
    pub lined: bool,
    /// The faces it went through as they were, in the hole's own frame: closing it gives those very faces back, so a door that is
    /// moved about doesn't leave its wall in ever more pieces (cuts.rs). Empty when only the rim can close it.
    pub whole: Vec<Whole>,
    pub more: More,
}

/// A face as it was before a hole was cut through it.
#[derive(Clone, PartialEq, Debug)]
pub struct Whole {
    /// Its place among the part's faces.
    pub nth: u32,
    /// Three a triangle.
    pub corners: Vec<Vec3>,
    /// A polygon's edges.
    pub edges: Vec<[Vec3; 2]>,
    /// How much of its area the cut left, in square feet: with other than that there now, it has been changed since.
    pub left: f64,
    /// How it looked: what its pieces can't always tell, and nothing can when none is left.
    pub looks: Option<Looks>,
    /// Triangle sides (`3 * local_tri + side`) that were interior to this face's explicit n-gon group before the cut.
    /// `None` for legacy records written before this field existed.
    pub joined: Option<Vec<u32>>,
}

/// A face's attributes, and each corner's normal (in the hole's frame), texture place and trailer.
#[derive(Clone, PartialEq, Debug)]
pub struct Looks {
    pub attr: Vec<u8>,
    pub corners: Vec<(Vec3, Vec2, Vec<u8>)>,
}

/// A lift's stop, in the order of the link's ends.
#[derive(Clone, PartialEq, Debug)]
pub struct StopMade {
    /// Kept while the stop is: what its parts' keys start with.
    pub id: Text,
    pub name: Text,
    /// The user typed the name; else it follows its room's.
    pub typed: bool,
    /// Empty at a stop of a floor that rises.
    pub outline: Vec<Corner>,
    pub more: More,
}

/// The faces of a way down among those of its door's Open state: the last ones, how many, and the longest way from the first of their corners to
/// another, which tells them from faces the user put there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Treads {
    pub faces: u32,
    pub long: f64,
}

/// An entrance's way down.
#[derive(Clone, PartialEq, Debug)]
pub struct DownMade {
    pub by: DownBy,
    pub width: Option<f64>,
    pub with_gear: bool,
    /// For full ships; true when vehicles may open it too.
    pub hangar: Option<bool>,
    pub treads: Option<Treads>,
    pub more: More,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct LinkMade {
    pub held: Vec<Held>,
    pub cuts: Vec<CutMade>,
    pub stops: Vec<StopMade>,
    /// A lift car's inside.
    pub size: Option<Vec3>,
    /// The room and the piece of its floor that is the car.
    pub car: Option<(Text, Text)>,
    /// Stairs, slopes and ladders.
    pub width: Option<f64>,
    pub riser: Option<f64>,
    pub down: Option<DownMade>,
    pub more: More,
    /// What of the lists `held`, `cuts` and `stops` can't be read, by the list's name.
    pub unread: Vec<(&'static str, Value)>,
}

impl LinkMade {
    /// A stop is known by its place in the list, so with one that can't be read none can be told from another.
    pub fn stops_known(&self) -> bool {
        !self.unread.iter().any(|x| x.0 == "stops")
    }
}

fn nums<const N: usize>(v: Option<&Value>) -> Option<[f64; N]> {
    let Some(Value::List(l)) = v else { return None };
    let l: Vec<f64> = l.iter().map(|x| if let Value::Num(x) = x { Some(*x).filter(|x| x.is_finite()) } else { None }).collect::<Option<_>>()?;
    l.try_into().ok()
}

fn list<T>(m: &Map, k: &'static str, unread: &mut Vec<(&'static str, Value)>, one: impl Fn(&Map) -> Option<T>) -> Vec<T> {
    let Some(Value::List(l)) = m.get(k) else { return vec![] };
    let mut out = vec![];
    for v in l {
        match if let Value::Obj(m) = v { one(m) } else { None } {
            Some(x) => out.push(x),
            None => unread.push((k, v.clone())),
        }
    }
    out
}

/// What of an object was not understood: every key but those said to be read.
fn more(m: &Map, read: &[(&str, bool)]) -> More {
    let mut out = Map::new();
    for (k, v) in m.iter().filter(|(k, _)| !read.iter().any(|(r, yes)| *yes && **k == **r)) {
        out.insert_key(k.clone(), v.clone());
    }
    (!out.is_empty()).then(|| Arc::new(out))
}

fn text(v: Option<&Value>) -> Option<Text> {
    match v {
        Some(Value::Str(s)) => Some(Text::from(s.as_str())),
        Some(Value::Wtf16(u)) => Some(Text::from_units(u)),
        _ => None,
    }
}

fn number(v: Option<&Value>) -> Option<f64> {
    if let Some(Value::Num(x)) = v { Some(*x).filter(|x| x.is_finite()) } else { None }
}

fn part(v: Option<&Value>) -> Option<PartId> {
    is_int(v, 1.0, 65535.0).map(|x| PartId(x as u16))
}

fn is_true(v: Option<&Value>) -> bool {
    v == Some(&Value::Bool(true))
}

fn numbers(v: Option<&Value>) -> Option<Vec<f64>> {
    let Some(Value::List(l)) = v else { return None };
    l.iter().map(|x| number(Some(x))).collect()
}

fn bytes(v: Option<&Value>) -> Option<Vec<u8>> {
    let l = numbers(v)?;
    l.iter().all(|x| *x >= 0.0 && *x <= 255.0 && x.fract() == 0.0).then(|| l.iter().map(|x| *x as u8).collect())
}

pub(super) fn read_whole(m: &Map) -> Option<Whole> {
    let corners = numbers(m.get("corners")).filter(|l| !l.is_empty() && l.len() % 9 == 0)?.as_chunks::<3>().0.to_vec();
    let edges = match m.get("edges") {
        None => vec![],
        v => numbers(v).filter(|l| l.len() % 6 == 0)?.as_chunks::<6>().0.iter().map(|e| [[e[0], e[1], e[2]], [e[3], e[4], e[5]]]).collect(),
    };
    let looks = match m.get("attr") {
        None => None,
        attr => {
            let on = numbers(m.get("on")).filter(|l| l.len() == 5 * corners.len())?;
            let trails: Vec<Vec<u8>> = match m.get("trails") {
                None => vec![vec![0]; corners.len()],
                Some(Value::List(l)) if l.len() == corners.len() => l.iter().map(|t| bytes(Some(t))).collect::<Option<_>>()?,
                _ => return None,
            };
            Some(Looks { attr: bytes(attr)?, corners: on.as_chunks::<5>().0.iter().zip(trails).map(|(c, t)| ([c[0], c[1], c[2]], [c[3], c[4]], t)).collect() })
        }
    };
    let nth = is_int(m.get("nth"), 0.0, f64::from(u32::MAX))? as u32;
    let joined = m.get("joined").and_then(|v| {
        let l = numbers(Some(v))?;
        let max = corners.len() as f64;
        l.iter().all(|x| *x >= 0.0 && *x < max && x.fract() == 0.0).then(|| l.iter().map(|x| *x as u32).collect())
    });
    Some(Whole { nth, corners, edges, left: number(m.get("left"))?, looks, joined })
}

pub(super) fn whole_value(f: &Whole) -> Value {
    let list = |b: &[u8]| num_list(&b.iter().map(|x| f64::from(*x)).collect::<Vec<_>>());
    let on = |l: &Looks| num_list(&l.corners.iter().flat_map(|(n, uv, _)| [n[0], n[1], n[2], uv[0], uv[1]]).collect::<Vec<_>>());
    let plain = |l: &Looks| l.corners.iter().all(|c| c.2 == [0]);
    object([
        ("nth", Some(Value::Num(f64::from(f.nth)))),
        ("corners", Some(num_list(&f.corners.concat()))),
        ("edges", (!f.edges.is_empty()).then(|| num_list(&f.edges.concat().concat()))),
        ("left", Some(Value::Num(f.left))),
        ("attr", f.looks.as_ref().map(|l| list(&l.attr))),
        ("on", f.looks.as_ref().map(on)),
        ("trails", f.looks.as_ref().filter(|l| !plain(l)).map(|l| Value::List(l.corners.iter().map(|c| list(&c.2)).collect()))),
        ("joined", f.joined.as_ref().map(|l| num_list(&l.iter().map(|x| f64::from(*x)).collect::<Vec<_>>()))),
    ])
}

/// What is remembered of a link. What can't be read counts as not there, at worst a hole isn't healed, and is written back as it came.
pub fn made_of(l: &RoomLink) -> LinkMade {
    let Some(Value::Obj(m)) = l.extra.as_ref().and_then(|e| e.get(KEY)) else { return LinkMade::default() };
    let corners = |v: Option<&Value>, least: usize| read_corners(v, "its outline", least).ok();
    let is_flag = |m: &Map, k: &str| matches!(m.get(k), Some(Value::Bool(_)));
    let held = |m: &Map| {
        let stop = text(m.get("stop"));
        let more = more(m, &[("part", true), ("at", true), ("a", true), ("b", true), ("stop", stop.is_some()), ("shaped", is_flag(m, "shaped"))]);
        Some(Held { part: part(m.get("part"))?, at: is_rigid(m.get("at"))?, marks: [nums(m.get("a"))?, nums(m.get("b"))?], stop, shaped: is_true(m.get("shaped")), more })
    };
    let whole = |v: Option<&Value>| {
        let Some(Value::List(l)) = v else { return None };
        l.iter().map(|v| if let Value::Obj(m) = v { read_whole(m) } else { None }).collect::<Option<Vec<Whole>>>()
    };
    let cut = |m: &Map| {
        let whole = whole(m.get("whole"));
        let more = more(m, &[("part", true), ("at", true), ("rim", true), ("range", true), ("lined", is_flag(m, "lined")), ("whole", whole.is_some())]);
        Some(CutMade { part: part(m.get("part"))?, at: is_rigid(m.get("at"))?, rim: corners(m.get("rim"), 3)?, range: nums(m.get("range"))?, lined: is_true(m.get("lined")), whole: whole.unwrap_or_default(), more })
    };
    let stop = |m: &Map| {
        let more = more(m, &[("id", true), ("name", true), ("typed", is_flag(m, "typed")), ("outline", true)]);
        Some(StopMade { id: text(m.get("id"))?, name: text(m.get("name"))?, typed: is_true(m.get("typed")), outline: corners(m.get("outline"), 0)?, more })
    };
    let obj = |k: &str| if let Some(Value::Obj(m)) = m.get(k) { Some(m) } else { None };
    let down = |m: &Map| {
        let Some(Value::Str(by)) = m.get("by") else { return None };
        let hangar = if let Some(Value::Bool(b)) = m.get("hangar") { Some(*b) } else { None };
        let width = number(m.get("width"));
        let treads = if let Some(Value::Obj(t)) = m.get("treads") { is_int(t.get("faces"), 1.0, f64::from(u32::MAX)).zip(number(t.get("long"))).map(|(n, long)| Treads { faces: n as u32, long }) } else { None };
        let more = more(m, &[("by", true), ("width", width.is_some()), ("withGear", is_flag(m, "withGear")), ("hangar", hangar.is_some()), ("treads", treads.is_some())]);
        Some(DownMade { by: DownBy::from_name(by)?, width, with_gear: is_true(m.get("withGear")), hangar, treads, more })
    };
    let mut unread = vec![];
    let (held, cuts, stops) = (list(m, "held", &mut unread, held), list(m, "cuts", &mut unread, cut), list(m, "stops", &mut unread, stop));
    let (size, width, riser) = (nums(m.get("size")), number(m.get("width")), number(m.get("riser")));
    let car = obj("car").and_then(|c| text(c.get("room")).zip(text(c.get("piece"))));
    let down = obj("down").and_then(down);
    let is_list = |k: &str| matches!(m.get(k), Some(Value::List(_)));
    let more = more(m, &[("held", is_list("held")), ("cuts", is_list("cuts")), ("stops", is_list("stops")), ("size", size.is_some()), ("car", car.is_some()), ("width", width.is_some()), ("riser", riser.is_some()), ("down", down.is_some())]);
    LinkMade { held, cuts, stops, size, car, width, riser, down, more, unread }
}

fn num_list(l: &[f64]) -> Value {
    Value::List(l.iter().map(|x| Value::Num(*x)).collect())
}

fn text_value(t: &Text) -> Value {
    crate::js::json::string_value(&t.to_units())
}

fn corners_value(l: &[Corner]) -> Value {
    let one = |c: &Corner| object([("at", Some(num_list(&c.at))), ("bulge", c.bulge.map(Value::Num))]);
    Value::List(l.iter().map(one).collect())
}

/// An object of the fields that are there.
fn object<const N: usize>(fields: [(&str, Option<Value>); N]) -> Value {
    object_and(fields, &None)
}

/// The same, with what wasn't understood after them. A field that has a value now goes before one of its name there.
fn object_and<const N: usize>(fields: [(&str, Option<Value>); N], more: &More) -> Value {
    let mut m = Map::new();
    for (k, v) in fields {
        if let Some(v) = v {
            m.insert(k.to_owned(), v);
        }
    }
    for (k, v) in more.iter().flat_map(|x| x.iter()) {
        if m.get_key(k).is_none() {
            m.insert_key(k.clone(), v.clone());
        }
    }
    Value::Obj(m)
}

fn id_value(id: PartId) -> Value {
    Value::Num(f64::from(id.0))
}

/// The link with this remembered in place of what it had.
pub fn with_made(l: RoomLink, made: &LinkMade) -> RoomLink {
    let some = |l: Vec<Value>| (!l.is_empty()).then_some(Value::List(l));
    let all = |k: &str, l: Vec<Value>| some(l.into_iter().chain(made.unread.iter().filter(|x| x.0 == k).map(|x| x.1.clone())).collect());
    let yes = |b: bool| b.then_some(Value::Bool(true));
    let held = |h: &Held| {
        object_and([
            ("part", Some(id_value(h.part))),
            ("at", Some(num_list(&h.at))),
            ("a", Some(num_list(&h.marks[0]))),
            ("b", Some(num_list(&h.marks[1]))),
            ("stop", h.stop.as_ref().map(text_value)),
            ("shaped", yes(h.shaped)),
        ], &h.more)
    };
    let cut = |c: &CutMade| {
        object_and([
            ("part", Some(id_value(c.part))),
            ("at", Some(num_list(&c.at))),
            ("rim", Some(corners_value(&c.rim))),
            ("range", Some(num_list(&c.range))),
            ("lined", yes(c.lined)),
            ("whole", some(c.whole.iter().map(whole_value).collect())),
        ], &c.more)
    };
    let stop = |s: &StopMade| object_and([("id", Some(text_value(&s.id))), ("name", Some(text_value(&s.name))), ("typed", yes(s.typed)), ("outline", Some(corners_value(&s.outline)))], &s.more);
    let treads = |t: &Treads| object([("faces", Some(Value::Num(f64::from(t.faces)))), ("long", Some(Value::Num(t.long)))]);
    let down = |d: &DownMade| object_and([("by", Some(Value::Str(d.by.name().to_owned()))), ("width", d.width.map(Value::Num)), ("withGear", yes(d.with_gear)), ("hangar", d.hangar.map(Value::Bool)), ("treads", d.treads.as_ref().map(treads))], &d.more);
    let v = object_and([
        ("held", all("held", made.held.iter().map(held).collect())),
        ("cuts", all("cuts", made.cuts.iter().map(cut).collect())),
        ("stops", all("stops", made.stops.iter().map(stop).collect())),
        ("size", made.size.map(|s| num_list(&s))),
        ("car", made.car.as_ref().map(|(room, piece)| object([("room", Some(text_value(room))), ("piece", Some(text_value(piece)))]))),
        ("width", made.width.map(Value::Num)),
        ("riser", made.riser.map(Value::Num)),
        ("down", made.down.as_ref().map(down)),
    ], &made.more);
    // The other keys stay in their order.
    let mut extra = Map::new();
    for (k, x) in l.extra.iter().flat_map(|e| e.iter()).filter(|(k, _)| **k != *KEY) {
        extra.insert_key(k.clone(), x.clone());
    }
    if *made != LinkMade::default() {
        extra.insert(KEY.to_owned(), v);
    }
    RoomLink { extra: (!extra.is_empty()).then(|| Arc::new(extra)), ..l }
}

/// The link after everything of it was scaled by `s`, and maybe mirrored, by `m`: what is remembered in feet goes along, or the next
/// change of the link would make its old size again. `corners` changes an outline as the link's own, `frame` a place in the ship.
pub(crate) fn made_after(l: RoomLink, s: f64, m: &Mat4, corners: &dyn Fn(&[Corner]) -> Vec<Corner>, frame: &dyn Fn(&Mat4) -> Mat4) -> RoomLink {
    let l = super::joint_floors::scaled(super::follow::stepped_by(super::outer::outer_by(l, corners), corners), s);
    let old = made_of(&l);
    if old == LinkMade::default() {
        return l;
    }
    let long = |x: Option<f64>| x.map(|x| x * s);
    // A mirrored wall is healed by its shape alone.
    let mirrored = crate::model::mat4::determinant3(m) < 0.0;
    let big = |p: &Vec3| p.map(|x| x * s);
    let scaled = |f: &Whole| Whole { corners: f.corners.iter().map(big).collect(), edges: f.edges.iter().map(|e| [big(&e[0]), big(&e[1])]).collect(), left: f.left * s * s, ..f.clone() };
    let made = LinkMade {
        held: old.held.iter().map(|h| Held { at: frame(&h.at), marks: h.marks.map(|p| apply_point(m, &p)), ..h.clone() }).collect(),
        cuts: old.cuts.iter().map(|c| CutMade { at: frame(&c.at), rim: corners(&c.rim), range: c.range.map(|x| x * s), whole: if mirrored { vec![] } else { c.whole.iter().map(scaled).collect() }, ..c.clone() }).collect(),
        stops: old.stops.iter().map(|x| StopMade { outline: corners(&x.outline), ..x.clone() }).collect(),
        size: old.size.map(|x| x.map(|x| x * s)),
        car: old.car.clone(),
        width: long(old.width),
        riser: long(old.riser),
        down: old.down.as_ref().map(|d| DownMade { width: long(d.width), treads: d.treads.map(|t| Treads { long: t.long * s, ..t }), ..d.clone() }),
        more: old.more.clone(),
        unread: old.unread.clone(),
    };
    with_made(l, &made)
}
