// SPDX-License-Identifier: MIT
//! The props a design placed from prop libraries (companion/placed-props.ts): each library's path and its props as last
//! read, and each placed prop's parts with where they came from.

use super::inside::{bytes_with_faces, design_with_faces};
use super::doors::{door_record_problem, read_door_record, write_but_made};
use super::prop_library::{is_room_key, read_foot};
use super::rooms::{read_link, read_room};
use super::given::{any_char, chars, has_other_keys, id as id_of, is_line_break, is_untrimmed, list, number_after, num_list, obj, record, rest, text, text_list, text_value, Out};
use super::links::placement;
use super::prop_library::{is_library_id, PROP_NAME_MAX};
use crate::companion::{CachedProp, CachedRoom, CachedSet, Checked, DoorMade, DoorRecord, PlacedRoom};
use super::drop::with_placed;
use super::surface_paint::lower;
use crate::format::binary::{QImage, Reader, Writer};
use crate::format::container::FileVersion;
use crate::format::design::{load_soh, Design, DesignType};
use crate::format::new_design::new_design;
use crate::format::parts::PartList;
use std::collections::HashSet;
use crate::format::geometry::decode_face_attr;
use crate::format::header::{shown_slot, Stored, PALETTE_SIZE};
use crate::format::parts::PartKind;
use crate::model::args::{is_int, quoted};
use crate::model::state_parts::decode_state_meshes;
use crate::companion::{Companion, LibraryRef, PlacedPart, PlacedProp, PlacedProps, Rec, Text};
use crate::format::errors::SohError;
use crate::format::header::Slot;
use crate::format::parts::{Part, PartId};
use crate::js::json::Map;
use crate::js::map::JsMap;
use crate::model::mat4::{multiply, Mat4};
use crate::planned::Makers;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// What readPlacedProps gives: as readLibrary's (prop-library.ts).
#[derive(Clone)]
pub struct PlacedPropsRead {
    pub problem: Option<String>,
    pub props: Option<Arc<PlacedProps>>,
    pub unused: PlacedPropsReadUnused,
    pub extra: Map,
    pub warnings: Vec<String>,
}

#[derive(Clone)]
pub struct PlacedPropsReadUnused {
    pub libraries: Map,
    pub placed: Map,
}

#[derive(Clone)]
pub struct PlacedOfResult {
    pub key: Text,
    pub placed: PlacedProp,
    pub part: PlacedPart,
}

/// What Make Local takes: a placed prop by key, or one placed part by id (its whole placed prop goes local).
#[derive(Clone)]
pub enum MakeLocalTarget {
    Placed { placed: String },
    Part { part: PartId },
}

#[derive(Clone)]
pub enum MakePropLocalTargets {
    MakeLocalTarget(MakeLocalTarget),
    MakeLocalTargets(Vec<MakeLocalTarget>),
}

#[derive(Clone)]
pub struct MakePropLocalResult {
    pub companion: Arc<Companion>,
    pub notes: Vec<String>,
}

/// Linked copies and linked arrays of a placed part are refused in these words: a placed prop is placed again instead.
pub fn placed_link_refusal(id: PartId) -> String {
    format!("part {id} belongs to a placed prop; place the prop again instead")
}

/// `bytes` as base64 (RFC 4648, padded).
pub fn to_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = u32::from(c[0]) << 16 | u32::from(*c.get(1).unwrap_or(&0)) << 8 | u32::from(*c.get(2).unwrap_or(&0));
        (0..4).for_each(|i| out.push(if i <= c.len() { char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]) } else { '=' }));
    }
    out
}

/// The bytes of padded base64 `s` (which passed BASE64).
pub fn from_base64(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut bits, mut n) = (0u32, 0);
    for x in s.bytes().map_while(|b| ALPHABET.iter().position(|a| *a == b)) {
        bits = bits << 6 | x as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    out
}

/// Part `p` as a cached member: base64 of a one-part design saved under a fixed blank header (newDesign('spacecraft', 'prop')),
/// with its joined faces behind it when it has some (inside.rs).
pub fn cache_part(p: &Arc<Part>) -> Result<String, SohError> {
    static BLANK: std::sync::OnceLock<Arc<Design>> = std::sync::OnceLock::new();
    if BLANK.get().is_none() {
        let name: Vec<u16> = "prop".encode_utf16().collect();
        let _ = BLANK.set(new_design(DesignType::Spacecraft, Some(&name))?);
    }
    let blank = BLANK.get().ok_or_else(|| SohError::new("no blank design"))?;
    Ok(to_base64(&bytes_with_faces(&blank.with_parts(PartList::new([p.clone()].into())), FileVersion::Compressed)?))
}

/// Palette slot `s` as a library ref keeps it: base64 of the slot as the game's header stores it (its library texture id, its image and the image's name), so two slots showing the same thing under the same name read the same.
pub fn cache_slot(s: &Slot) -> Result<String, SohError> {
    let mut w = Writer::new();
    w.u16(s.tex_lib_id);
    w.qimage(s.image.as_ref().map(|i| QImage { marker: i.marker, png: &i.png.bytes }));
    w.qstring(s.name.as_deref());
    Ok(to_base64(&w.buf))
}

/// The palette slot `text` (cacheSlot) holds, or null when it isn't one.
pub fn cached_slot(text: &str) -> Option<Slot> {
    if text.is_empty() || !is_base64(text) {
        return None;
    }
    let bytes = from_base64(text);
    let mut r = Reader::new(&bytes);
    let read = |r: &mut Reader| -> Result<Slot, SohError> { Ok(Slot { tex_lib_id: r.u16()?, image: r.qimage()?.map(|i| Stored::new(i.png)), name: r.qstring()? }) };
    read(&mut r).ok().filter(|_| r.pos == bytes.len())
}

/// Null, or why `path` can't be a library ref: '/' between names, '..' allowed, no drive, no leading '/', ends .SoH (any case).
pub fn library_path_problem(path: &Value) -> Option<String> {
    if text(Some(path)).is_some_and(|t| is_library_path(&t)) { None } else { Some(PATH.to_owned()) }
}

/// Null, or why `v` can't be a library ref (names the field).
pub fn library_ref_problem(v: &Value) -> Option<String> {
    read_ref(v).err()
}

/// Reads a companion file's `props` value: the library refs and placed props it could use, the ones it couldn't by key with a warning each, and the header's unknown keys.
pub fn read_placed_props(raw: &Value) -> PlacedPropsRead {
    let nothing = PlacedPropsReadUnused { libraries: Map::new(), placed: Map::new() };
    let mut out = PlacedPropsRead { problem: None, props: None, unused: nothing, extra: Map::new(), warnings: vec![] };
    let part = |k: &str, why: &str| obj(raw).ok_or_else(|| "it isn't an object: { libraries, placed }".to_owned()).and_then(|m| m.get(k).and_then(obj).ok_or_else(|| why.to_owned()));
    let two = part("libraries", "its libraries must be an object of library refs by key ('lib-1', ...)").and_then(|l| Ok((l, part("placed", "its placed must be an object of placed props by key ('placed-1', ...)")?)));
    let (refs, placed) = match two {
        Ok(two) => two,
        Err(why) => return PlacedPropsRead { problem: Some(why), ..out },
    };
    let mut p = PlacedProps::default();
    for (k, v) in by_number(refs.iter(), "lib-") {
        match numbered(k, "lib-").and_then(|()| read_ref(v)) {
            Ok(r) => p.libraries.insert(k.clone(), r),
            Err(why) => {
                out.warnings.push(format!("Left out the library ref \"{k}\": {why}."));
                out.unused.libraries.insert_key(k.clone(), v.clone());
            }
        }
    }
    let mut held = std::collections::HashSet::new();
    for (k, v) in by_number(placed.iter(), "placed-") {
        let read = numbered(k, "placed-").and_then(|()| read_placed(v, &p.libraries)).and_then(|x| match x.parts.iter().find(|q| held.contains(&q.id)) {
            Some(q) => Err(format!("part {} is in an earlier placed prop", q.id)),
            None => Ok(x),
        });
        match read {
            Ok(x) => {
                held.extend(x.parts.iter().map(|q| q.id));
                p.placed.insert(k.clone(), x);
            }
            Err(why) => {
                out.warnings.push(format!("Left out the placed prop \"{k}\": {why}."));
                out.unused.placed.insert_key(k.clone(), v.clone());
            }
        }
    }
    out.extra = obj(raw).and_then(|m| rest(m, &["libraries", "placed"])).map_or_else(Map::new, |m| (*m).clone());
    out.props = Some(Arc::new(p));
    out
}

/// Null, or why `v` isn't PlacedProps (names the field): its libraries and placed; each ref's path, id and cache, each cached prop's parts, door records (stable ids, sides null) and palette; each placed prop's library, prop, frame, ...
pub fn placed_props_problem(v: &Value) -> Option<String> {
    let r = read_placed_props(v);
    if let Some(why) = r.problem {
        return Some(format!("the placed props: {why}"));
    }
    if let Some((k, _)) = r.extra.iter().next() {
        return Some(format!("the placed props have no field {}; they are {{ libraries, placed }}", quoted_key(k)));
    }
    let once = |w: &String| { let w = w.strip_prefix("Left out ").unwrap_or(w); w.strip_suffix('.').unwrap_or(w).to_owned() };
    r.warnings.first().map(once)
}

/// The design's placed props; empty when the companion has none.
pub fn placed_props_of(c: &Arc<Companion>) -> Arc<PlacedProps> {
    c.props.clone().unwrap_or_default()
}

/// The placed prop holding part `partId`, with its key and its placed part, or null.
pub fn placed_of(c: &Arc<Companion>, part_id: PartId) -> Option<PlacedOfResult> {
    let found = |(k, p): (&Text, &PlacedProp)| p.parts.iter().find(|x| x.id == part_id).map(|x| PlacedOfResult { key: k.clone(), placed: p.clone(), part: x.clone() });
    c.props.as_ref()?.placed.iter().find_map(found)
}

/// The cached prop `prop` of `ref` as parts in its frame, by stable id in member order: each member decoded from its one-part design.
pub fn cached_parts(ref_: &LibraryRef, prop: &Text) -> JsMap<String, Arc<Part>> {
    ref_.cache.get(prop).map_or_else(JsMap::new, |p| cached_parts_of(p))
}

/// The same of a cached prop.
pub fn cached_parts_of(p: &CachedProp) -> JsMap<String, Arc<Part>> {
    by_number(p.parts.iter(), "m").into_iter().filter_map(|(k, t)| Some((k.to_string(), part_of_cache(t)?))).collect()
}

/// The part `cache_part` made a text of.
pub fn part_of_cache(t: &Text) -> Option<Arc<Part>> {
    design_with_faces(&from_base64(t.as_str().filter(|t| is_base64(t))?)).ok()?.parts.get(0).cloned()
}

/// The placed props with the parts `ids` moved whole by `m` (transformParts, transformDesign, scaleShip): each moved part's placement becomes m·(placement), as followLinks does, and a placed prop whose every part moved has its frame ...
pub fn follow_placed(p: &Arc<PlacedProps>, ids: &[PartId], m: &Mat4) -> Arc<PlacedProps> {
    let moved: HashSet<PartId> = ids.iter().copied().collect();
    let mut placed: Option<Rec<PlacedProp>> = None;
    for (k, pp) in p.placed.iter().filter(|(_, pp)| pp.parts.iter().any(|x| moved.contains(&x.id))) {
        let mut pp = pp.clone();
        // A copy of a saved room stands by its rooms (`follow_copies`).
        if pp.room.is_none() && pp.parts.iter().all(|x| moved.contains(&x.id)) {
            pp.frame = multiply(m, &pp.frame);
        }
        pp.parts.iter_mut().filter(|x| moved.contains(&x.id)).for_each(|x| x.matrix = multiply(m, &x.matrix));
        placed.get_or_insert_with(|| p.placed.clone()).insert(k.clone(), pp);
    }
    placed.map_or_else(|| p.clone(), |placed| Arc::new(PlacedProps { placed, ..(**p).clone() }))
}

/// The room a copy of a saved room stands by: the first of the saved room's, in its order, that is still in the ship. By the library's key and
/// by the ship's.
pub fn room_of_copy<'a>(c: &'a Companion, pp: &'a PlacedProp) -> Option<(&'a Text, &'a Text)> {
    let (here, e) = (pp.room.as_ref()?, c.rooms.as_ref()?);
    let of = c.props.as_ref()?.libraries.get(&pp.library)?.cache.get(&pp.prop)?.room.as_ref()?;
    of.rooms.iter().find_map(|(k, _)| here.rooms.get(k).filter(|h| e.rooms.get(h).is_some()).map(|h| (k, h)))
}

/// The companion after `follow_rooms` had its rooms go along with parts `ids` moved by `m`: the frame of a copy of a saved room goes with the
/// room it stands by, and with no other part of the copy. One with no room left goes as another prop does. A stretch leaves a room its size
/// (companion/rooms.rs `follow_rooms`), so it leaves the frame too. `before` is the companion before the rooms went.
pub fn follow_copies(before: &Companion, after: Arc<Companion>, ids: &[PartId], m: &Mat4) -> Arc<Companion> {
    let Some(p) = after.props.as_ref().filter(|p| p.placed.values().any(|x| x.room.is_some())) else { return after };
    if super::rooms::rooms_by(m, &Rec::new(), &Rec::new()).is_none() {
        return after;
    }
    let room = |c: &Companion, k: &Text| c.rooms.as_ref().and_then(|e| e.rooms.get(k).cloned());
    let goes = |pp: &PlacedProp| match room_of_copy(before, pp) {
        Some((_, h)) => room(before, h).zip(room(&after, h)).is_some_and(|(a, b)| !Arc::ptr_eq(&a, &b)),
        None => !pp.parts.is_empty() && pp.parts.iter().all(|x| ids.contains(&x.id)),
    };
    let mut placed = p.placed.clone();
    let mut any = false;
    for (k, pp) in p.placed.iter().filter(|(_, pp)| pp.room.is_some() && goes(pp)) {
        placed.insert(k.clone(), PlacedProp { frame: multiply(m, &pp.frame), ..pp.clone() });
        any = true;
    }
    if !any {
        return after;
    }
    let props = Some(Arc::new(PlacedProps { placed, ..(**p).clone() }));
    Arc::new(Companion { props, ..(*after).clone() })
}

/// Relocate: library ref `key` takes path `path` (relative to the design's folder) for the library whose id is `id`, as main read it there.
pub fn relocate_library(c: &Arc<Companion>, key: &Text, path: &Text, id: &Text) -> Result<Arc<Companion>, SohError> {
    let refused = |why: String| SohError::new(format!("can't relocate the library: {why}"));
    let quote = quoted_key;
    let Some((p, r)) = c.props.as_ref().and_then(|p| Some((p, p.libraries.get(key)?))) else { return Err(refused(format!("there is no library ref {}", quote(key)))) };
    if !is_library_path(path) {
        return Err(refused(PATH.to_owned()));
    }
    if *id != r.id {
        return Err(refused(format!("{path} is a different prop library; its props aren't these")));
    }
    if *path == r.path {
        return Ok(c.clone());
    }
    let mut libraries = p.libraries.clone();
    libraries.insert(key.clone(), LibraryRef { path: path.clone(), ..r.clone() });
    let next = Companion { props: Some(Arc::new(PlacedProps { libraries, ..(**p).clone() })), ..(**c).clone() };
    check_paths_apart(c, &next).map_err(|e| refused(e.message))?;
    Ok(Arc::new(next))
}

/// The paths of the companion's library refs, those kept in unused.props too, each once.
pub fn library_paths_of(c: &Arc<Companion>) -> Vec<Text> {
    let mut out = crate::js::map::JsSet::new();
    paths(c).for_each(|p| {
        out.add(p);
    });
    out.iter().cloned().collect()
}

/// The companion with each library ref whose path `renamed` names (old relative path to new) under its new path, the refs kept in unused.props too; `c` itself when none is.
pub fn rename_library_paths_in(c: &Arc<Companion>, renamed: &Rec<String>) -> Result<Arc<Companion>, SohError> {
    let to = |p: Option<Text>| -> Result<Option<Text>, SohError> {
        let Some(to) = p.and_then(|p| renamed.get(&p)) else { return Ok(None) };
        let to: Text = to.as_str().into();
        if is_library_path(&to) { Ok(Some(to)) } else { Err(SohError::new(format!("the library path {} can't be kept: {PATH}", quoted_key(&to)))) }
    };
    let mut next = (**c).clone();
    let mut changed = false;
    if let Some(p) = &c.props {
        let mut p = (**p).clone();
        for (k, r) in p.libraries.clone().iter() {
            if let Some(path) = to(Some(r.path.clone()))? {
                p.libraries.insert(k.clone(), LibraryRef { path, ..r.clone() });
                changed = true;
            }
        }
        next.props = changed.then(|| Arc::new(p)).or(next.props);
    }
    if let Some((u, kept)) = c.unused.as_ref().and_then(|u| Some((u, u.props.as_ref()?.libraries.as_ref()?))) {
        let mut out = (**kept).clone();
        let mut any = false;
        for (k, r) in kept.iter().filter_map(|(k, r)| Some((k, obj(r)?))) {
            if let Some(path) = to(text(r.get("path")))? {
                out.insert_key(k.clone(), Out(r.clone()).put("path", text_value(&path)).done());
                any = true;
            }
        }
        if any {
            let mut u = (**u).clone();
            u.props = u.props.map(|p| crate::companion::UnusedProps { libraries: Some(Arc::new(out)), ..p });
            next.unused = Some(Arc::new(u));
            changed = true;
        }
    }
    if !changed {
        return Ok(c.clone());
    }
    check_paths_apart(c, &next)?;
    Ok(Arc::new(next))
}

/// Make Local: each target's placed prop goes from the companion, its parts staying as they are, plain (a part's target takes its whole placed prop: a prop is local or linked as a whole); a library ref only they named goes with them ...
pub fn make_prop_local(c: &Arc<Companion>, targets: &MakePropLocalTargets) -> Result<MakePropLocalResult, SohError> {
    let what = |why: String| SohError::new(format!("can't make the prop local: {why}"));
    let targets = match targets {
        MakePropLocalTargets::MakeLocalTarget(t) => std::slice::from_ref(t),
        MakePropLocalTargets::MakeLocalTargets(l) => l,
    };
    if targets.is_empty() {
        return Err(what("name a placed prop or a placed part".to_owned()));
    }
    let p = placed_props_of(c);
    let (mut gone, mut notes): (Vec<(Text, Option<PartId>)>, Vec<String>) = (vec![], vec![]);
    for t in targets {
        gone.push(match t {
            MakeLocalTarget::Placed { placed } => {
                let key: Text = placed.as_str().into();
                p.placed.get(&key).ok_or_else(|| what(format!("there is no placed prop {}", quoted_key(&key))))?;
                (key, None)
            }
            MakeLocalTarget::Part { part } => (placed_of(c, *part).ok_or_else(|| what(format!("part {part} isn't in a placed prop")))?.key, Some(*part)),
        });
    }
    let mut done = HashSet::new();
    for (key, part) in gone {
        let Some(pp) = p.placed.get(&key).filter(|_| done.insert(key.clone())) else { continue };
        let name = p.libraries.get(&pp.library).and_then(|l| l.cache.get(&pp.prop)).map_or(&pp.prop, |c| &c.name);
        let mut ids: Vec<PartId> = pp.parts.iter().map(|x| x.id).collect();
        ids.sort_unstable();
        let (one, listed) = (ids.len() == 1, super::links::list_ids(&ids));
        let word = if one { "part" } else { "parts" };
        notes.push(match part {
            None if ids.is_empty() => format!("The prop \"{name}\" is local now."),
            None => format!("The prop \"{name}\" is local now: {word} {listed} {}.", if one { "is a plain part" } else { "are plain parts" }),
            Some(id) => format!("Part {id} is in the prop \"{name}\", and a prop is local or linked as a whole, so all of it is local now: {word} {listed}."),
        });
        if pp.room.is_some() {
            notes.push("Its rooms stay as rooms of this ship.".to_owned());
        }
    }
    // A library ref nothing names any more goes with them. The rooms of a copy stay in the design's own record.
    let placed = p.placed.iter().filter(|(k, _)| !done.contains(k)).map(|(k, x)| (k.clone(), x.clone())).collect();
    Ok(MakePropLocalResult { companion: with_placed(c, placed)?, notes })
}

/// The placed props as the file has them, over the refs, the placed props and the keys a read couldn't use; None when there is
/// nothing to write. For `write` in text.rs.
pub(crate) fn write_placed_props(p: Option<&PlacedProps>, unused: Option<&crate::companion::UnusedProps>, keys: &crate::companion::Extra) -> Option<Value> {
    if p.is_none() && unused.is_none() && keys.is_none() {
        return None;
    }
    let nothing = PlacedProps::default();
    let p = p.unwrap_or(&nothing);
    let library = |r: &LibraryRef| {
        let cached = |c: &Arc<CachedProp>| {
            let door = |d: &DoorRecord<Text>| {
                let made = Out::new().put("voids", text_list(&d.made.voids)).put("paths", text_list(&d.made.paths)).put("lining", text_list(&d.made.lining)).done();
                let way = |q: &Option<crate::vec3::Vec3>| q.as_ref().map(|q| num_list(q));
                write_but_made(d).put("sides", Value::Null).put("made", made).maybe("normal", way(&d.normal)).maybe("along", way(&d.along)).done()
            };
            let of = |m: Map| Value::Obj(m);
            Out::new().put("name", text_value(&c.name)).put("parts", of(record(None, &c.parts, text_value))).put("doors", of(record(None, &c.doors, door))).put("palette", of(record(None, &c.palette, text_value))).maybe("room", c.room.as_deref().map(cached_room_value)).maybe("foot", c.foot.as_ref().map(|f| num_list(f))).maybe("sets", c.sets.as_ref().map(|s| of(record(None, s, |x| Out::new().put("add", text_list(&x.add)).put("remove", text_list(&x.remove)).done())))).maybe("baked", c.baked.as_ref().map(|b| super::baked_light::write_baked(b))).done()
        };
        Out::new().put("path", text_value(&r.path)).put("id", text_value(&r.id)).put("cache", Value::Obj(record(None, &r.cache, cached))).done()
    };
    let placed = |x: &PlacedProp| {
        let num = |n: u16| Value::Num(f64::from(n));
        let part = |q: &PlacedPart| Out::new().put("id", num(q.id.0)).put("from", text_value(&q.from)).put("matrix", num_list(&q.matrix)).done();
        let mut slots = Map::new();
        x.slots.iter().for_each(|(k, v)| drop(slots.insert(k.to_string(), num(u16::from(*v)))));
        let group = |g: &Option<Text>| g.as_ref().map_or(Value::Null, text_value);
        let names = Out::new().put("library", text_value(&x.library)).put("prop", text_value(&x.prop)).put("roomGroup", group(&x.room_group)).put("backGroup", group(&x.back_group));
        names.put("frame", num_list(&x.frame)).put("parts", Value::List(x.parts.iter().map(part).collect())).put("removed", text_list(&x.removed)).put("slots", Value::Obj(slots)).maybe("room", x.room.as_ref().map(|r| {
            let names = |m: &Rec<Text>| Value::Obj(record(None, m, text_value));
            Out::new().put("rooms", names(&r.rooms)).put("links", names(&r.links)).put("names", names(&r.names)).done()
        })).done()
    };
    let refs = record(unused.and_then(|u| u.libraries.as_deref()), &p.libraries, library);
    let all = record(unused.and_then(|u| u.placed.as_deref()), &p.placed, placed);
    Some(Out::over(keys).put("libraries", Value::Obj(refs)).put("placed", Value::Obj(all)).done())
}

/// A room's and a joint's record as the file has them.
pub(crate) fn room_value(r: &crate::companion::RoomRecord) -> Value {
    super::rooms_write::room(r)
}
pub(crate) fn link_value(l: &crate::companion::RoomLink) -> Value {
    super::rooms_write::link(l)
}

/// A saved room as the file has it.
pub(crate) fn cached_room_value(r: &CachedRoom) -> Value {
    use super::rooms_write::{link, room};
    let rooms = record(None, &r.rooms, |r| room(r));
    let links = record(None, &r.links, |l| link(l));
    Out::new().put("rooms", Value::Obj(rooms)).put("links", Value::Obj(links)).put("shared", text_list(&r.shared)).put("hidden", text_list(&r.hidden)).done()
}

fn texts(v: Option<&Value>) -> Option<Vec<Text>> {
    list(v)?.iter().map(|x| text(Some(x))).collect()
}

fn read_cached_room(v: &Value) -> Result<CachedRoom, String> {
    let m = obj(v).ok_or("its room must be { rooms, links, shared, hidden }")?;
    only(m, &["rooms", "links", "shared", "hidden"], "its room")?;
    let mut r = CachedRoom { shared: texts(m.get("shared")).ok_or("its room's shared must be a list of names")?, hidden: texts(m.get("hidden")).ok_or("its room's hidden must be a list of base64 parts")?, ..CachedRoom::default() };
    for (k, x) in m.get("rooms").and_then(obj).filter(|m| !m.is_empty()).ok_or("its room's rooms must be an object of one or more rooms by key ('room-1', ...)")?.iter() {
        if !is_room_key(k) {
            return Err(format!("its room {} must be under a room's key", quoted_key(k)));
        }
        r.rooms.insert(k.clone(), Arc::new(read_room(x).map_err(|why| format!("its room {k}: {why}"))?));
    }
    for (k, x) in m.get("links").and_then(obj).ok_or("its room's links must be an object of connections by key ('link-1', ...)")?.iter() {
        numbered(k, "link-")?;
        r.links.insert(k.clone(), Arc::new(read_link(x).map_err(|why| format!("its connection {k}: {why}"))?));
    }
    Ok(r)
}

fn read_placed_room(v: &Value) -> Result<PlacedRoom, String> {
    let what = "its room must be { rooms, links, names }, each an object of text by text";
    let m = obj(v).filter(|m| !has_other_keys(m, &["rooms", "links", "names"])).ok_or(what)?;
    let of = |k: &str| -> Option<Rec<Text>> { m.get(k).and_then(obj)?.iter().map(|(k, x)| Some((k.clone(), text(Some(x))?))).collect() };
    let read = || Some(PlacedRoom { rooms: of("rooms")?, links: of("links")?, names: of("names")? });
    read().ok_or_else(|| what.to_owned())
}

/// The foot of the prop a part is in, in the design's own coordinates: a prop of a library, or a placed copy as it was last read. None
/// where it states none.
pub fn foot_of(c: &Arc<Companion>, part: PartId) -> Option<Mat4> {
    if let Some(p) = super::prop_library::prop_of_part(c, part) {
        return p.prop.foot.map(|f| multiply(&super::prop_library::frame_of(c, &p.prop), &f));
    }
    let x = placed_of(c, part)?;
    let foot = c.props.as_ref()?.libraries.get(&x.placed.library)?.cache.get(&x.placed.prop)?.foot?;
    // By the part's own placement: it may have been moved apart from the others.
    Some(multiply(&x.part.matrix, &foot))
}

/// The paths of the library refs, read and kept.
fn paths(c: &Companion) -> impl Iterator<Item = Text> + '_ {
    let kept = c.unused.iter().filter_map(|u| u.props.as_ref()?.libraries.as_ref()).flat_map(|m| m.iter());
    c.props.iter().flat_map(|p| p.libraries.values()).map(|r| r.path.clone()).chain(kept.filter_map(|(_, r)| text(obj(r)?.get("path"))))
}

/// Refused when a ref given a new path would lead to the same file as another, where only the new path made them meet. Paths are compared case aside, as Windows and macOS read file names.
fn check_paths_apart(before: &Companion, after: &Companion) -> Result<(), SohError> {
    let pairs: Vec<(Text, Text)> = paths(before).zip(paths(after)).collect();
    let same = |a: &Text, b: &Text| lower(a) == lower(b);
    for (i, (was, now)) in pairs.iter().enumerate().filter(|(_, (was, now))| was != now) {
        if pairs.iter().enumerate().any(|(j, b)| j != i && same(&b.1, now) && !same(&b.0, was)) {
            return Err(SohError::new(format!("two of this design's prop libraries would both be read from {now}, and each needs a file of its own")));
        }
    }
    Ok(())
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Whole groups of four, with = only to fill the last.
fn is_base64(s: &str) -> bool {
    let body = s.strip_suffix("==").or_else(|| s.strip_suffix('=')).unwrap_or(s);
    s.len().is_multiple_of(4) && body.bytes().all(|b| ALPHABET.contains(&b))
}

const PATH: &str = "a library path is relative to the design's folder, with / between names, .. allowed, and no drive or leading /, ending .SoH, like ../Props.SoH";

fn is_library_path(t: &Text) -> bool {
    let s = t.to_string();
    let file = s.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    !any_char(t, |c| c < ' ' || c == '\\' || c == ':') && s.split('/').all(|n| !n.is_empty() && n != ".") && file.ends_with(".soh") && file.len() > 4
}

/// The entries by the number in their key, then the ones without, in their order.
fn by_number<'a, T>(m: impl Iterator<Item = (&'a Text, &'a T)>, prefix: &str) -> Vec<(&'a Text, &'a T)> {
    let number = |k: &Text| k.as_str().and_then(|k| number_after(k, prefix)).unwrap_or(f64::INFINITY);
    let mut all: Vec<_> = m.collect();
    all.sort_by(|a, b| number(a.0).total_cmp(&number(b.0)));
    all
}

fn numbered(k: &Text, prefix: &str) -> Result<(), String> {
    k.as_str().and_then(|k| number_after(k, prefix)).map(|_| ()).ok_or_else(|| format!("the key must be '{prefix}' and a whole number from 1"))
}

fn is_member(t: &Text) -> bool {
    t.as_str().is_some_and(|s| number_after(s, "m").is_some())
}

fn quoted_key(k: &Text) -> String {
    quoted(Some(&text_value(k)))
}

/// Refuses a field `m` has that isn't in `known`.
fn only(m: &Map, known: &[&str], what: &str) -> Result<(), String> {
    match m.iter().find(|(k, _)| !known.iter().any(|n| k == n)) {
        Some((k, _)) => Err(format!("{what} has no field {}; it is {{ {} }}", quoted_key(k), known.join(", "))),
        None => Ok(()),
    }
}

/// A slot of the palette by its number's text.
fn slot_key(k: &Text) -> Option<u8> {
    k.as_str().and_then(crate::js::json::array_index).filter(|n| (*n as usize) < PALETTE_SIZE).map(|n| n as u8)
}

/// The palette slots a cached part's faces use; the refusal's words when it isn't one part, or its states don't decode.
fn slots_used(m: &Text, cached: &str) -> Result<Vec<u8>, String> {
    let design = Some(cached).filter(|s| is_base64(s)).and_then(|s| load_soh(&from_base64(s)).ok()).filter(|d| d.parts.len() == 1);
    let d = design.ok_or_else(|| format!("its part {m} must be base64 of a one-part design"))?;
    let mut out = std::collections::BTreeSet::new();
    for p in d.parts.iter() {
        if p.kind() == PartKind::State && !decode_state_meshes(p).is_ok_and(|b| b.is_some()) {
            return Err(format!("its part {m} has state meshes that don't decode"));
        }
        for mesh in p.meshes().filter(|m| m.faces() > 0) {
            for b in 0..mesh.attrs.blocks() {
                out.insert(shown_slot(decode_face_attr(mesh.attrs.block(b)).map_err(|e| e.message)?.tex_index));
            }
        }
    }
    Ok(out.into_iter().collect())
}

fn read_cached_door(v: &Value, parts: &Rec<Text>) -> Result<DoorRecord<Text>, String> {
    let m = obj(v).ok_or("a cached door record is an object: { motion, preset, sides, made, normal?, along? }")?;
    if m.get("sides") != Some(&Value::Null) {
        return Err("a cached door record has sides null: a placed door finds its own".to_owned());
    }
    let made = m.get("made").and_then(obj).ok_or("its made must be an object: { voids, paths, lining }")?;
    // Checked as a door's record, with part ids in the stable ids' places.
    let mut stand_in = made.clone();
    let mut names = |k: &str| -> Result<Vec<Text>, String> {
        let l: Option<Vec<Text>> = list(made.get(k)).and_then(|l| l.iter().map(|x| text(Some(x)).filter(|t| parts.get(t).is_some())).collect());
        let l = l.ok_or_else(|| format!("its made.{k} must be a list of the prop's stable ids ('m1', ...)"))?;
        stand_in.insert(k.to_owned(), Value::List((0..l.len()).map(|i| Value::Num(i as f64)).collect()));
        Ok(l)
    };
    let made = DoorMade { voids: names("voids")?, paths: names("paths")?, lining: names("lining")? };
    let mut whole = m.clone();
    whole.insert("made".to_owned(), Value::Obj(stand_in));
    let whole = Value::Obj(whole);
    let r = read_door_record(&whole).ok_or_else(|| door_record_problem(&whole).unwrap_or_default())?;
    Ok(DoorRecord { motion: r.motion, preset: r.preset, sides: None, made, normal: r.normal, along: r.along })
}

pub(crate) fn read_cached(v: &Value) -> Result<CachedProp, String> {
    let m = obj(v).ok_or("a cached prop is an object: { name, parts, doors, palette }")?;
    only(m, &["name", "parts", "doors", "palette", "room", "foot", "sets", "baked"], "a cached prop")?;
    let there = |k: &str| m.get(k).filter(|v| **v != Value::Undef);
    let room = there("room").map(read_cached_room).transpose()?;
    let foot = read_foot(m.get("foot"))?;
    let good = |t: &Text| !is_untrimmed(t) && !any_char(t, is_line_break) && chars(t) <= PROP_NAME_MAX;
    let name = text(m.get("name")).filter(good).ok_or_else(|| format!("its name must be text of 1 to {PROP_NAME_MAX} characters, with no line break and no space at either end"))?;
    let given = m.get("parts").and_then(obj).filter(|p| !p.is_empty() || room.is_some()).ok_or("its parts must be an object of one or more stable ids ('m1', ...) to cached parts")?;
    let (mut parts, mut used) = (Rec::new(), vec![]);
    for (k, x) in given.iter() {
        if !is_member(k) {
            return Err(format!("its part {} must be a stable id: 'm' and a whole number from 1", quoted_key(k)));
        }
        let cached = text(Some(x)).ok_or_else(|| format!("its part {k} must be base64 of a one-part design"))?;
        used.push((k, slots_used(k, cached.as_str().unwrap_or("-"))));
        // Not a part at all is said here; states that don't decode only once the rest is good, as the original does.
        if let Some((_, Err(why))) = used.last().filter(|(_, r)| r.as_ref().is_err_and(|w| w.ends_with("one-part design"))) {
            return Err(why.clone());
        }
        parts.insert(k.clone(), cached);
    }
    // The parts Drydock keeps for its rooms have no stable id; they go by their place.
    let place = |i: usize| Text::from(format!("m{}", i + 1));
    let hidden: Vec<(Text, Text)> = room.iter().flat_map(|r| &r.hidden).enumerate().map(|(i, x)| (place(i), x.clone())).collect();
    for (k, x) in &hidden {
        used.push((k, slots_used(k, x.as_str().unwrap_or("-")).map_err(|why| format!("of its rooms' own parts, {why}"))));
    }
    let mut doors = Rec::new();
    for (k, r) in m.get("doors").and_then(obj).ok_or("its doors must be an object of door records by stable id")?.iter() {
        if parts.get(k).is_none() {
            return Err(format!("its door record {} must be under one of its parts' stable ids", quoted_key(k)));
        }
        doors.insert(k.clone(), read_cached_door(r, &parts).map_err(|why| format!("its door record {k}: {why}"))?);
    }
    let mut palette = Rec::new();
    for (k, x) in m.get("palette").and_then(obj).ok_or("its palette must be an object of slots to base64 contents")?.iter() {
        slot_key(k).ok_or_else(|| format!("its palette slot {} must be a slot number from 0 to {}", quoted_key(k), PALETTE_SIZE - 1))?;
        let slot = text(Some(x)).filter(|t| t.as_str().and_then(cached_slot).is_some()).ok_or_else(|| format!("its palette slot {k} must be base64 of a palette slot"))?;
        palette.insert(k.clone(), slot);
    }
    for (k, slots) in used {
        if let Some(lost) = slots?.into_iter().find(|n| palette.get(&n.to_string().into()).is_none()) {
            return Err(format!("its part {k} uses palette slot {lost}, which its palette doesn't keep"));
        }
    }
    let sets = match there("sets") {
        None => None,
        Some(v) => {
            let what = "its sets must be an object of { add, remove } by a station's stable id, each a list of the prop's stable ids";
            let of = |m: &Map, k: &str| texts(m.get(k)).filter(|l| l.iter().all(|t| parts.get(t).is_some()));
            let one = |(k, v): (&Text, &Value)| parts.get(k).and(obj(v)).and_then(|m| Some((k.clone(), CachedSet { add: of(m, "add")?, remove: of(m, "remove")? })));
            Some(Arc::new(obj(v).and_then(|m| m.iter().map(one).collect::<Option<Rec<_>>>()).ok_or(what)?))
        }
    };
    // As in the ship's own list, what of it can't be read is left out: the glow stays on the parts.
    let baked = super::baked_light::read_baked(m.get("baked").unwrap_or(&Value::Undef), &mut vec![]);
    let room = room.map(Arc::new);
    // It read back, so placed_problem has nothing to find in it.
    Ok(CachedProp { name, parts, doors, palette, room, foot, sets, baked, checked: Checked(None.into(), Default::default()) })
}

fn read_ref(v: &Value) -> Result<LibraryRef, String> {
    let m = obj(v).ok_or("a library ref is an object: { path, id, cache }")?;
    only(m, &["path", "id", "cache"], "a library ref")?;
    let path = text(m.get("path")).filter(is_library_path).ok_or_else(|| format!("its path: {PATH}"))?;
    let id = text(m.get("id")).filter(is_library_id).ok_or("its id must be text of 1 to 200 characters")?;
    let mut cache = Rec::new();
    for (k, p) in m.get("cache").and_then(obj).ok_or("its cache must be an object of props by key ('prop-1', ...)")?.iter() {
        cached_key(k)?;
        cache.insert(k.clone(), Arc::new(read_cached(p).map_err(|why| format!("its cached prop {k}: {why}"))?));
    }
    Ok(LibraryRef { path, id, cache: Arc::new(cache) })
}

pub(crate) fn read_placed(v: &Value, libraries: &Rec<LibraryRef>) -> Result<PlacedProp, String> {
    const FIELDS: [&str; 9] = ["library", "prop", "frame", "roomGroup", "backGroup", "parts", "removed", "slots", "room"];
    let m = obj(v).ok_or_else(|| format!("a placed prop is an object: {{ {} }}", FIELDS.join(", ")))?;
    only(m, &FIELDS, "a placed prop")?;
    let library = text(m.get("library")).filter(|k| libraries.get(k).is_some()).ok_or_else(|| format!("its library {} isn't one of the design's library refs", quoted(m.get("library"))))?;
    let kept = text(m.get("prop")).and_then(|k| Some((libraries.get(&library)?.cache.get(&k)?.clone(), k)));
    let (cached, prop) = kept.ok_or_else(|| format!("its prop {} isn't one {library} keeps", quoted(m.get("prop"))))?;
    let matrix = |v: Option<&Value>, what: &str| placement(v).ok_or_else(|| format!("{what} must be 16 finite numbers, a 4x4 matrix row by row ending 0, 0, 0, 1, not flat"));
    let frame = matrix(m.get("frame"), "its frame")?;
    let group = |k: &str| match m.get(k) {
        Some(Value::Null) => Ok(None),
        g => text(g).filter(|t| !any_char(t, is_line_break)).map(Some).ok_or_else(|| format!("its {k} must be null or a group name")),
    };
    let (room_group, back_group) = (group("roomGroup")?, group("backGroup")?);
    let mut parts: Vec<PlacedPart> = vec![];
    let room = m.get("room").filter(|v| **v != Value::Undef).map(read_placed_room).transpose()?;
    for p in list(m.get("parts")).filter(|l| !l.is_empty() || room.is_some()).ok_or("its parts must be a list of one or more { id, from, matrix }")? {
        let p = obj(p).filter(|p| !has_other_keys(p, &["id", "from", "matrix"])).ok_or("each of its parts is { id, from, matrix }")?;
        let id = id_of(p.get("id")).ok_or("each of its parts names a part id (a whole number from 0 to 65535)")?;
        if parts.iter().any(|q| q.id == id) {
            return Err(format!("its parts name part {id} twice"));
        }
        let from = text(p.get("from")).filter(|t| cached.parts.get(t).is_some()).ok_or_else(|| format!("its part {id} comes from {}, which isn't a member of the prop as last read", quoted(p.get("from"))))?;
        if parts.iter().any(|q| q.from == from) {
            return Err(format!("its parts come from {from} twice"));
        }
        parts.push(PlacedPart { id, from, matrix: matrix(p.get("matrix"), &format!("its part {id}'s matrix"))? });
    }
    let removed: Option<Vec<Text>> = list(m.get("removed")).and_then(|l| l.iter().map(|x| text(Some(x)).filter(is_member)).collect());
    let removed = removed.ok_or("its removed must be a list of stable ids ('m1', ...)")?;
    if removed.iter().enumerate().any(|(i, x)| removed[..i].contains(x)) {
        return Err("its removed names a stable id twice".to_owned());
    }
    if let Some(back) = removed.iter().find(|x| parts.iter().any(|q| q.from == **x)) {
        return Err(format!("its removed names {back}, which one of its parts comes from"));
    }
    let slots = m.get("slots").and_then(obj).ok_or("its slots must be an object of library slots to this design's slots")?;
    let one = |(k, v): (&Text, &Value)| slot_key(k).zip(is_int(Some(v), 0.0, (PALETTE_SIZE - 1) as f64).map(|x| x as u8));
    let slots = slots.iter().map(one).collect::<Option<_>>().ok_or_else(|| format!("its slots map slot numbers to slot numbers, each from 0 to {}", PALETTE_SIZE - 1))?;
    Ok(PlacedProp { library, prop, frame, room_group, back_group, parts, removed, slots, room: room.map(Arc::new) })
}

/// Kept when the file's own entry couldn't be read.
pub const PLACED_PROPS_KEPT: &str = "the props entry in this design's companion file couldn't be read; fix or remove that entry in the file before placing props";

/// `c` with its placed props `p`; without an entry when they hold nothing.
pub fn with_placed_props(c: &Arc<Companion>, p: Arc<PlacedProps>) -> Result<Arc<Companion>, SohError> {
    if !p.libraries.is_empty() || !p.placed.is_empty() {
        if c.unused.as_ref().is_some_and(|u| u.props_value.is_some()) {
            return Err(SohError::new(PLACED_PROPS_KEPT));
        }
        return Ok(Arc::new(Companion { props: Some(p), ..(**c).clone() }));
    }
    Ok(if c.props.is_none() { c.clone() } else { Arc::new(Companion { props: None, ..(**c).clone() }) })
}

/// The same check as placed_props_problem on placed props as a step holds them: what of them wouldn't read back. They are
/// checked as they would be written, by the reader's own rules; a cached prop is decoded once and keeps what was found.
// placed_props_problem takes the caller's Value and has header and field checks this one can't need.
// Both end in read_ref and read_placed, so nothing here has to become one with it.
pub fn placed_problem(p: &PlacedProps) -> Option<String> {
    let written = write_placed_props(Some(p), None, &None)?;
    let part = |k: &str| obj(&written).and_then(|m| m.get(k)).and_then(obj);
    for (k, v) in by_number(part("libraries")?.iter(), "lib-") {
        let r = p.libraries.get(k)?;
        if let Err(why) = numbered(k, "lib-").and_then(|()| held_ref(r, v)) {
            return Some(format!("the library ref \"{k}\": {why}"));
        }
    }
    let mut held = std::collections::HashSet::new();
    for (k, v) in by_number(part("placed")?.iter(), "placed-") {
        let read = numbered(k, "placed-").and_then(|()| read_placed(v, &p.libraries));
        let twice = |x: PlacedProp| x.parts.iter().find(|q| !held.insert(q.id)).map(|q| format!("part {} is in an earlier placed prop", q.id));
        if let Some(why) = read.map_or_else(Some, twice) {
            return Some(format!("the placed prop \"{k}\": {why}"));
        }
    }
    None
}

/// read_ref's rules for library ref `r`, which would be written as `v`.
fn held_ref(r: &LibraryRef, v: &Value) -> Result<(), String> {
    if !is_library_path(&r.path) {
        return Err(format!("its path: {PATH}"));
    }
    if !is_library_id(&r.id) {
        return Err("its id must be text of 1 to 200 characters".to_owned());
    }
    let cache = obj(v).and_then(|m| m.get("cache")).and_then(obj);
    for (k, x) in cache.into_iter().flat_map(|m| m.iter()) {
        cached_key(k)?;
        let found = r.cache.get(k).and_then(|c| c.checked.0.get_or_init(|| read_cached(x).err()).as_ref());
        if let Some(why) = found {
            return Err(format!("its cached prop {k}: {why}"));
        }
    }
    Ok(())
}

fn cached_key(k: &Text) -> Result<(), String> {
    numbered(k, "prop-").map_err(|_| format!("its cached prop {} must be under a prop key: 'prop-' and a whole number from 1", quoted_key(k)))
}
