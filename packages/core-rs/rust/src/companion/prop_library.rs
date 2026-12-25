// SPDX-License-Identifier: MIT
//! A prop library's props (companion/prop-library.ts): parts of the design under a name and a frame, each member with a
//! stable id, so a design that places the prop finds its parts again after the library changed.

use super::given::{any_char, chars, has_other_keys, id as id_of, is_line_break, is_untrimmed, list, number_after, nums, num_list, obj, record, rest, text, text_list, text_value, Out};
use crate::companion::Rec;
use crate::js::json::{string_value, Key};
use crate::js::jsnum::to_js_string;
use crate::model::args::{is_int, quoted};
use crate::model::mat4::{determinant3, multiply, translation};
use super::surface_paint::lower;
use std::collections::{BTreeSet, HashSet};
use crate::companion::{Companion, PropDef, PropLibrary, PropRoom, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::json::Map;
use crate::model::mat4::Mat4;
use crate::planned::Makers;
use crate::vec3::Bounds;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// What build tells Make Prop and Update Prop about the parts asked for: the ids with each door's helpers added, why they can't be a prop (null when they can), a note for each door whose helpers were added, and the box round their ...
#[derive(Clone)]
pub struct PropParts {
    pub ids: Vec<PartId>,
    pub problem: Option<String>,
    pub notes: Vec<String>,
    pub box_: Option<Bounds>,
}

/// Tells which parts a prop of these ids holds; `build/kit.rs prop_parts_of` is the one there is, passed in because it sits in a layer above. The last argument is the parts the user keeps although they belong to something else.
pub type PropPartsOf<'a> = &'a mut dyn FnMut(&Arc<Design>, &Arc<Companion>, &[PartId], Option<&[PartId]>) -> Result<PropParts, SohError>;

#[derive(Clone)]
pub struct ReadLibraryResult {
    pub problem: Option<String>,
    pub library: Option<Arc<PropLibrary>>,
    pub unused: Map,
    pub extra: Map,
    pub warnings: Vec<String>,
}

#[derive(Clone)]
pub struct PropOfPartResult {
    pub key: Text,
    pub prop: PropDef,
    pub member: Text,
}

/// What a prop edit makes: the companion after it, and its notes.
#[derive(Clone)]
pub struct PropEdit {
    pub companion: Arc<Companion>,
    pub notes: Vec<String>,
}

/// Reads a companion file's `library` value: the library with the props it could use, the ones it couldn't by key with a warning each, and the header's unknown keys.
pub fn read_library(raw: &Value) -> ReadLibraryResult {
    let none = |problem: Option<String>| ReadLibraryResult { problem, library: None, unused: Map::new(), extra: Map::new(), warnings: vec![] };
    let (v, id, next, given) = match header(raw) {
        Ok(h) => h,
        Err(why) => return none(Some(why)),
    };
    let mut out = none(None);
    let mut props: Rec<PropDef> = Rec::new();
    // By number, then the keys that are none, in their order.
    let number = |k: &Key| k.as_str().and_then(|k| number_after(k, "prop-"));
    let mut keys: Vec<(&Key, &Value)> = given.iter().collect();
    keys.sort_by(|a, b| number(a.0).unwrap_or(f64::INFINITY).total_cmp(&number(b.0).unwrap_or(f64::INFINITY)));
    for (k, p) in keys {
        let read = match number(k) {
            None => Err("the key must be 'prop-' and a whole number from 1".to_owned()),
            Some(n) if n >= next => Err(format!("its key is at or past the library's next number {}, so a new prop could take it", to_js_string(next))),
            Some(_) => read_prop(p, next).and_then(|def| apart(&props, def)),
        };
        match read {
            Ok(def) => props.insert(k.clone(), def),
            Err(why) => {
                out.warnings.push(format!("Left out the prop \"{k}\": {why}."));
                out.unused.insert_key(k.clone(), p.clone());
            }
        }
    }
    out.extra = rest(v, &["id", "next", "props"]).map_or_else(Map::new, |m| (*m).clone());
    out.library = Some(Arc::new(PropLibrary { id, next, props }));
    out
}

/// The library the companion holds, or null for a design that isn't a prop library.
pub fn library_of(c: &Arc<Companion>) -> Option<Arc<PropLibrary>> {
    c.library.clone()
}

/// The library id in companion text, or null when it holds no library key: main's cheap read after a save.
pub fn library_id_of_text(text: &str) -> Option<Text> {
    let raw = crate::js::json::parse(text.strip_prefix('\u{feff}').unwrap_or(text)).ok()?;
    header(obj(&raw)?.get("library")?).ok().map(|h| h.1)
}

/// The frame of a prop of this companion's library: a saved room's is that of its first room, wherever that has been moved to, which a room
/// with nothing in it couldn't say otherwise.
pub fn frame_of(c: &Companion, p: &PropDef) -> Mat4 {
    let first = p.room.as_ref().and_then(|r| c.rooms.as_ref()?.rooms.get(r.rooms.first()?));
    first.map_or(p.frame, |r| r.frame)
}

/// The prop holding .SoH part `id`, with its stable id, or null.
pub fn prop_of_part(c: &Arc<Companion>, id: PartId) -> Option<PropOfPartResult> {
    let held = |(k, p): (&Text, &PropDef)| p.members.iter().find(|(_, m)| **m == id).map(|(m, _)| PropOfPartResult { key: k.clone(), prop: p.clone(), member: m.clone() });
    c.library.as_ref()?.props.iter().find_map(held)
}

/// The library with each prop whose every member is among `ids` (moved whole by `m`: transformParts, transformDesign, scaleShip) given its frame moved by `m`, so tidying props round the library moves no placed copy.
pub fn follow_prop_frames(lib: &Arc<PropLibrary>, ids: &[PartId], m: &Mat4) -> Arc<PropLibrary> {
    let moved: HashSet<PartId> = ids.iter().copied().collect();
    let mut props: Option<Rec<PropDef>> = None;
    for (k, p) in lib.props.iter().filter(|(_, p)| !p.members.is_empty() && p.members.values().all(|id| moved.contains(id))) {
        props.get_or_insert_with(|| lib.props.clone()).insert(k.clone(), PropDef { frame: multiply(m, &p.frame), ..p.clone() });
    }
    props.map_or_else(|| lib.clone(), |props| Arc::new(PropLibrary { props, ..(**lib).clone() }))
}

fn refused<T>(why: impl Into<String>) -> Result<T, SohError> {
    Err(SohError::new(why))
}

fn library_in(c: &Companion) -> Result<&Arc<PropLibrary>, SohError> {
    c.library.as_ref().ok_or_else(|| SohError::new("this design isn't a prop library"))
}

/// The name trimmed and checked: refused when it is empty, too long, broken over lines, or another prop's (case aside).
pub(crate) fn checked_name(lib: &PropLibrary, name: &Text, except: Option<&Text>) -> Result<Text, SohError> {
    let u = name.to_units();
    let space = |u: &u16| char::from_u32(u32::from(*u)).is_some_and(crate::js::jsnum::is_js_whitespace);
    let Some(from) = u.iter().position(|u| !space(u)) else { return refused("a prop needs a name") };
    let t = Text::from_units(&u[from..=u.iter().rposition(|u| !space(u)).unwrap_or(from)]);
    if any_char(&t, is_line_break) {
        return refused("a prop name can't have a line break");
    }
    if chars(&t) > PROP_NAME_MAX {
        return refused(format!("a prop name is at most {PROP_NAME_MAX} characters; this one has {}", chars(&t)));
    }
    if lib.props.iter().any(|(k, p)| Some(k) != except && lower(&p.name) == lower(&t)) {
        return refused(format!("there is already a prop named \"{t}\""));
    }
    Ok(t)
}

/// The first number a new prop key or stable id may take: the library's `next`, or past every key and member number of the props kept as read when one is higher, so such a prop is never overwritten on save or revived holding parts it never held.
pub(crate) fn first_free(c: &Companion, lib: &PropLibrary) -> f64 {
    let number = |k: &Text, prefix: &str| k.as_str().and_then(|k| number_after(k, prefix)).unwrap_or(0.0);
    let mut n = lib.next;
    for (k, p) in c.unused.iter().filter_map(|u| u.library.as_ref()).flat_map(|m| m.iter()) {
        let members = obj(p).and_then(|p| obj(p.get("members")?));
        let most = members.into_iter().flat_map(Map::iter).map(|(m, _)| number(m, "m")).fold(number(k, "prop-"), f64::max);
        if most >= n {
            n = most + 1.0;
        }
    }
    if n <= 9007199254740991.0 { n } else { lib.next }
}

/// The ids each once, in order, every one held by the design.
fn held_ids(d: &Design, ids: &[PartId]) -> Result<Vec<PartId>, SohError> {
    let l: Vec<PartId> = ids.iter().copied().collect::<BTreeSet<_>>().into_iter().collect();
    if l.is_empty() {
        return refused("a prop needs at least one part");
    }
    match l.iter().find(|id| d.parts.held(**id).is_none()) {
        Some(lost) => refused(format!("there is no part {lost}")),
        None => Ok(l),
    }
}

/// What `prop_parts_of` says of the ids, refused when they can't be a prop or one is another's.
fn parts_for(c: &Arc<Companion>, d: &Arc<Design>, ids: &[PartId], known: Option<&[PartId]>, key: Option<&Text>, prop_parts_of: PropPartsOf<'_>) -> Result<PropParts, SohError> {
    let r = prop_parts_of(d, c, ids, known)?;
    if let Some(why) = r.problem {
        return refused(why);
    }
    for id in &r.ids {
        if let Some(o) = prop_of_part(c, *id).filter(|o| Some(&o.key) != key) {
            return refused(format!("part {id} already belongs to the prop \"{}\"", o.prop.name));
        }
    }
    Ok(PropParts { problem: None, ..r })
}

fn with_library(c: &Companion, lib: PropLibrary) -> Arc<Companion> {
    Arc::new(Companion { library: Some(Arc::new(lib)), ..c.clone() })
}

/// makeProp: a new prop named `name` (trimmed) under key 'prop-`<next>`', of parts `ids` with each door's helpers (`propPartsOf`), each member a new stable id from `next` in part id order, its frame a translation to the bottom center of the members' box.
pub fn make_prop(c: &Arc<Companion>, d: &Arc<Design>, name: &Text, ids: &[PartId], prop_parts_of: PropPartsOf<'_>) -> Result<PropEdit, SohError> {
    let lib = library_in(c)?;
    let name = checked_name(lib, name, None)?;
    let r = parts_for(c, d, &held_ids(d, ids)?, None, None, prop_parts_of)?;
    let mut next = first_free(c, lib);
    let mut take = |prefix: &str| -> Text {
        next += 1.0;
        format!("{prefix}{}", to_js_string(next - 1.0)).into()
    };
    let key = take("prop-");
    let mut ids = r.ids;
    ids.sort_unstable();
    let members = ids.into_iter().map(|id| (take("m"), id)).collect();
    let at = r.box_.map_or([0.0; 3], |b| [(b.min[0] + b.max[0]) / 2.0, (b.min[1] + b.max[1]) / 2.0, b.min[2]]);
    let mut lib = PropLibrary { next, ..(**lib).clone() };
    lib.props.insert(key, PropDef { name, frame: translation(&at), members, room: None, foot: None });
    Ok(PropEdit { companion: with_library(c, lib), notes: r.notes })
}

/// updateProp: prop `key` becomes parts `ids` (with each door's helpers) plus `keep`, the members the caller couldn't select (hidden, locked, outside local view); members kept keep their stable ids, new members take new ones from `next`; its key and frame stay, its name becomes `name`.
pub fn update_prop(c: &Arc<Companion>, d: &Arc<Design>, key: &Text, name: &Text, ids: &[PartId], keep: &[PartId], prop_parts_of: PropPartsOf<'_>) -> Result<PropEdit, SohError> {
    let lib = library_in(c)?;
    let prop = lib.props.get(key).ok_or_else(|| SohError::new(format!("there is no prop {key}")))?;
    let name = checked_name(lib, name, Some(key))?;
    let was: Vec<PartId> = prop.members.values().copied().collect();
    if let Some(id) = keep.iter().find(|id| !was.contains(id)) {
        return refused(format!("part {id} isn't in the prop \"{}\", so it can't be kept in it", prop.name));
    }
    if prop.room.is_some() {
        // What stands in a saved room is taken from the room itself; its name can be changed here.
        let asked: BTreeSet<PartId> = ids.iter().chain(keep).copied().collect();
        if asked != was.iter().copied().collect() {
            return refused(format!("the prop \"{}\" is a saved room, so its parts are what stands in the room. Save the room again to take in what changed. Nothing was changed.", prop.name));
        }
        let mut after = (**lib).clone();
        after.props.insert(key.clone(), PropDef { name, ..prop.clone() });
        return Ok(PropEdit { companion: with_library(c, after), notes: vec![] });
    }
    let mut asked = held_ids(d, ids)?;
    for id in keep {
        if !asked.contains(id) {
            asked.push(*id);
        }
    }
    let r = parts_for(c, d, &asked, Some(&was), Some(key), prop_parts_of)?;
    let now: BTreeSet<PartId> = r.ids.iter().copied().collect();
    let mut next = first_free(c, lib);
    let mut members: Vec<(Text, PartId)> = prop.members.iter().filter(|(_, id)| now.contains(id)).map(|(m, id)| (m.clone(), *id)).collect();
    let joined: Vec<PartId> = now.iter().filter(|id| !was.contains(id)).copied().collect();
    for id in &joined {
        members.push((format!("m{}", to_js_string(next)).into(), *id));
        next += 1.0;
    }
    let mut left: Vec<PartId> = was.iter().filter(|id| !now.contains(id)).copied().collect();
    left.sort_unstable();
    if name == prop.name && joined.is_empty() && left.is_empty() {
        return Ok(PropEdit { companion: c.clone(), notes: vec![] });
    }
    let number = |m: &Text| m.as_str().and_then(|m| number_after(m, "m")).unwrap_or(0.0);
    members.sort_by(|a, b| number(&a.0).total_cmp(&number(&b.0)));
    let mut notes = r.notes;
    for (ids, did) in [(&joined, "joined"), (&left, "left")] {
        if !ids.is_empty() {
            notes.push(format!("{} {} {did} the prop \"{name}\".", if ids.len() == 1 { "Part" } else { "Parts" }, super::links::list_ids(ids)));
        }
    }
    // A rename or a member leaving takes no number, so the counter stays.
    let mut after = PropLibrary { next: if joined.is_empty() { lib.next } else { next }, ..(**lib).clone() };
    after.props.insert(key.clone(), PropDef { name, members: members.into_iter().collect(), ..prop.clone() });
    Ok(PropEdit { companion: with_library(c, after), notes })
}

/// dissolveProp: prop `key` goes, its parts stay; its key and stable ids are never given again.
pub fn dissolve_prop(c: &Arc<Companion>, key: &Text) -> Result<Arc<Companion>, SohError> {
    let mut lib = (**library_in(c)?).clone();
    lib.props.remove(key).ok_or_else(|| SohError::new(format!("there is no prop {key}")))?;
    Ok(with_library(c, lib))
}

/// The longest name of a prop.
pub const PROP_NAME_MAX: usize = 64;
/// The longest id of a library.
const ID_MAX: usize = 200;

/// A library's header: the whole value, its id, its next number and its props as given.
type Header<'a> = (&'a Map, Text, f64, &'a Map);

fn header(raw: &Value) -> Result<Header<'_>, String> {
    let v = obj(raw).ok_or("it isn't an object: { id, next, props }")?;
    let id = text(v.get("id")).filter(is_library_id).ok_or_else(|| format!("its id must be text of 1 to {ID_MAX} characters"))?;
    let next = is_int(v.get("next"), 1.0, 9007199254740991.0).ok_or("its next must be a whole number from 1")?;
    let props = v.get("props").and_then(obj).ok_or("its props must be an object of props by key ('prop-1', ...)")?;
    Ok((v, id, next, props))
}

/// Whether a text can be a library's id.
pub(super) fn is_library_id(t: &Text) -> bool {
    (1..=ID_MAX).contains(&chars(t)) && !any_char(t, |c| c < ' ')
}

pub(crate) fn read_prop(v: &Value, next: f64) -> Result<PropDef, String> {
    let m = obj(v).ok_or("a prop is an object: { name, frame, members }")?;
    if let Some((k, _)) = m.iter().find(|(k, _)| !["name", "frame", "members", "room", "foot"].iter().any(|n| k == n)) {
        return Err(format!("a prop has no field {}; it is {{ name, frame, members, room?, foot? }}", quoted(Some(&string_value(&k.to_units())))));
    }
    let name = text(m.get("name")).filter(|t| !is_untrimmed(t)).ok_or("its name must be text, not empty, with no space at either end")?;
    if any_char(&name, is_line_break) {
        return Err("its name has no line break".to_owned());
    }
    if chars(&name) > PROP_NAME_MAX {
        return Err(format!("its name is at most {PROP_NAME_MAX} characters"));
    }
    let good = |f: &Mat4| f[12..] == [0.0, 0.0, 0.0, 1.0] && determinant3(f) != 0.0 && determinant3(f).is_finite();
    let frame = nums::<16>(m.get("frame")).filter(good).ok_or("its frame must be 16 finite numbers, row by row, with the bottom row 0, 0, 0, 1 and no scale of 0")?;
    let room = read_prop_room(m.get("room"))?;
    let foot = read_foot(m.get("foot"))?;
    let given = m.get("members").and_then(obj).filter(|m| !m.is_empty() || room.is_some()).ok_or("its members must be an object of one or more stable ids ('m1', 'm2', ...) to part ids")?;
    let mut members: Vec<(f64, Text, PartId)> = vec![];
    for (k, id) in given.iter() {
        let n = k.as_str().and_then(|k| number_after(k, "m")).ok_or_else(|| format!("its member {} must be a stable id: 'm' and a whole number from 1", quoted(Some(&string_value(&k.to_units())))))?;
        if n >= next {
            return Err(format!("its member {k} is at or past the library's next number {}, so a new one could take it", to_js_string(next)));
        }
        let id = id_of(Some(id)).ok_or_else(|| format!("its member {k} must name a part id (a whole number from 0 to 65535)"))?;
        if members.iter().any(|m| m.2 == id) {
            return Err(format!("its members name part {id} twice"));
        }
        members.push((n, k.clone(), id));
    }
    members.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(PropDef { name, frame, members: members.into_iter().map(|(_, k, id)| (k, id)).collect(), room, foot })
}

fn read_prop_room(v: Option<&Value>) -> Result<Option<Arc<PropRoom>>, String> {
    let Some(v) = v.filter(|v| **v != Value::Undef) else { return Ok(None) };
    let what = "its room must be { rooms, shared }: the keys of the library's rooms ('room-1', ...), one or more, and the names every copy keeps";
    let m = obj(v).filter(|m| !has_other_keys(m, &["rooms", "shared"])).ok_or(what)?;
    let texts = |k: &str| -> Option<Vec<Text>> { list(m.get(k))?.iter().map(|x| text(Some(x))).collect() };
    let rooms = texts("rooms").filter(|l| !l.is_empty() && l.iter().enumerate().all(|(i, k)| !l[..i].contains(k) && is_room_key(k))).ok_or(what)?;
    Ok(Some(Arc::new(PropRoom { rooms, shared: texts("shared").ok_or(what)? })))
}

pub(super) fn is_room_key(k: &Text) -> bool {
    k.as_str().is_some_and(|k| number_after(k, "room-").is_some())
}

/// A prop's foot; left out when it states none.
pub(super) fn read_foot(v: Option<&Value>) -> Result<Option<Mat4>, String> {
    match v {
        None | Some(Value::Undef) => Ok(None),
        v => crate::companion::rooms::is_rigid(v).map(Some).ok_or_else(|| "its foot must be a turn and a move: 16 numbers, row by row".to_owned()),
    }
}

/// The prop, refused when a part, a stable id or its name is an earlier one's.
fn apart(props: &Rec<PropDef>, def: PropDef) -> Result<PropDef, String> {
    if let Some(k) = def.room.iter().flat_map(|r| &r.rooms).find(|k| props.values().any(|p| p.room.as_ref().is_some_and(|r| r.rooms.contains(k)))) {
        return Err(format!("the room {k} is in an earlier prop"));
    }
    if let Some(id) = def.members.values().find(|id| props.values().any(|p| p.members.values().any(|x| x == *id))) {
        return Err(format!("part {id} is in an earlier prop"));
    }
    if let Some((m, _)) = def.members.iter().find(|(m, _)| props.values().any(|p| p.members.get(m).is_some())) {
        return Err(format!("its member {m} is in an earlier prop"));
    }
    if props.values().any(|p| lower(&p.name) == lower(&def.name)) {
        return Err(format!("an earlier prop is named \"{}\"", def.name));
    }
    Ok(def)
}

/// The library as the file has it, over the keys and the props a read couldn't use.
pub(super) fn write_library(l: &PropLibrary, keys: &crate::companion::Extra, unused: Option<&Map>) -> Value {
    let room = |r: &Arc<PropRoom>| Out::new().put("rooms", text_list(&r.rooms)).put("shared", text_list(&r.shared)).done();
    let prop = |p: &PropDef| {
        let members = record(None, &p.members, |id| Value::Num(f64::from(id.0)));
        Out::new().put("name", text_value(&p.name)).put("frame", num_list(&p.frame)).put("members", Value::Obj(members)).maybe("room", p.room.as_ref().map(room)).maybe("foot", p.foot.as_ref().map(|f| num_list(f))).done()
    };
    Out::over(keys).put("id", text_value(&l.id)).put("next", Value::Num(l.next)).put("props", Value::Obj(record(unused, &l.props, prop))).done()
}
