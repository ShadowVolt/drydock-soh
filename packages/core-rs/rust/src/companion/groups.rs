// SPDX-License-Identifier: MIT
//! The user's groups: parts picked together and named, for a click to take as one. They are Drydock's own and live in the companion
//! alone (`groups`); the game's group field, a room's name to it, is never touched. The TypeScript core never had them.
//!
//! - A part is in one group at most, and a group may stand inside another (`within`). A group with nothing in it goes.
//! - What a part brings along by itself (build/belongs.rs) isn't written here: a hull's panel lines are found each time.
//!
//! Prior art: Figma's and Illustrator's groups (Ctrl+G; a group of groups keeps both; a double click goes one level in).

use super::given::{id_list, ids, list, number_after, obj, rest, text, text_list, text_value, Out};
use super::part_names::{part_name_problem, trimmed_part_name};
use super::rec::{Rec, Text};
use super::rooms::by_key_number;
use super::types::{Companion, CompanionKey, Extra};
use crate::companion::links::list_ids;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::interior::given::RoomRef;
use crate::interior::work::room_key;
use crate::js::json::Map;
use crate::js::jsnum::to_js_string;
use crate::model::args::{read_field, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::wire::Value;
use std::collections::BTreeSet;
use std::sync::Arc;

/// A group of parts the user made and named.
#[derive(Clone, PartialEq, Debug)]
pub struct PartGroup {
    pub name: Text,
    /// Its own parts, ascending; those of the groups inside it are theirs.
    pub parts: Vec<PartId>,
    /// The keys of its own rooms, each in one group at most. Their parts aren't listed for them, so a room stays in when it is made again.
    pub rooms: Vec<Text>,
    /// The key of the group it stands in.
    pub within: Option<Text>,
    /// Its unknown keys, and as "within" the key of a group of the file that couldn't be used.
    pub extra: Extra,
}

pub type Groups = Rec<PartGroup>;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("groupParts", |a, _| Ok(Arc::new(GroupParts { ids: a.ids(0)?, name: a.typed(1, "groupParts: name")? })));
    makers.own("groupRooms", |a, _| Ok(Arc::new(GroupRooms { rooms: a.typed(0, "groupRooms: rooms")?, name: a.typed(1, "groupRooms: name")? })));
    makers.own("setGroup", |a, _| Ok(Arc::new(SetGroup { group: a.typed(0, "setGroup: group")?, patch: a.typed(1, "setGroup: patch")? })));
    makers.own("ungroup", |a, _| Ok(Arc::new(Ungroup { group: a.typed(0, "ungroup: group")? })));
}

// ------------------------------------------------------------------ reading them

/// The groups of a companion; none for one that has none.
pub fn groups_of(c: &Companion) -> Option<&Arc<Groups>> {
    c.groups.as_ref()
}

/// The key of the group part `id` is in itself.
fn own_group(g: &Groups, id: PartId) -> Option<&Text> {
    g.iter().find(|(_, x)| x.parts.contains(&id)).map(|(k, _)| k)
}

/// Every part of group `key`, those of the groups inside it too.
pub fn parts_within(g: &Groups, key: &Text) -> BTreeSet<PartId> {
    let mut out = BTreeSet::new();
    let mut todo = vec![key];
    // No group stands in itself (`mended`), so this ends.
    while let Some(k) = todo.pop() {
        out.extend(g.get(k).iter().flat_map(|x| x.parts.iter().copied()));
        todo.extend(g.iter().filter(|(_, x)| x.within.as_ref() == Some(k)).map(|(k, _)| k));
    }
    out
}

/// Every room of group `key`, those of the groups inside it too.
pub fn rooms_within(g: &Groups, key: &Text) -> Vec<Text> {
    let mut out = vec![];
    let mut todo = vec![key];
    while let Some(k) = todo.pop() {
        out.extend(g.get(k).iter().flat_map(|x| x.rooms.iter().cloned()));
        todo.extend(g.iter().filter(|(_, x)| x.within.as_ref() == Some(k)).map(|(k, _)| k));
    }
    out
}

/// The key of the group room `room` is in itself.
fn room_group<'a>(g: &'a Groups, room: &Text) -> Option<&'a Text> {
    g.iter().find(|(_, x)| x.rooms.contains(room)).map(|(k, _)| k)
}

/// The groups as they may stand: one inside a group that isn't there, or inside itself, stands by itself, and one with nothing in it goes.
fn mended(mut g: Groups) -> Option<Arc<Groups>> {
    let keys: Vec<Text> = g.iter().map(|(k, _)| k.clone()).collect();
    for k in &keys {
        let up = |k: &Text| g.get(k).and_then(|x| x.within.clone());
        let Some(first) = up(k) else { continue };
        let mut above = std::iter::successors(Some(first.clone()), |k| up(k)).take(keys.len());
        if g.get(&first).is_none() || above.any(|x| x == *k) {
            if let Some(x) = g.get(k).cloned() {
                g.insert(k.clone(), PartGroup { within: None, ..x });
            }
        }
    }
    loop {
        let empty: Vec<Text> = g.iter().filter(|(k, x)| x.parts.is_empty() && x.rooms.is_empty() && !g.values().any(|o| o.within.as_ref() == Some(*k))).map(|(k, _)| k.clone()).collect();
        if empty.is_empty() {
            break;
        }
        empty.iter().for_each(|k| drop(g.remove(k)));
    }
    (!g.is_empty()).then(|| Arc::new(g))
}

/// The companion with these groups.
fn with(c: &Arc<Companion>, g: Groups) -> Arc<Companion> {
    let next = mended(g);
    if next.as_deref() == c.groups.as_deref() { c.clone() } else { Arc::new(Companion { groups: next, ..(**c).clone() }) }
}

/// A key that no group has, nor one of `c`'s file that couldn't be used, which goes back into the file under its own.
fn new_key(g: &Groups, c: &Companion) -> Text {
    let kept = c.unused.as_ref().and_then(|u| u.groups.as_ref());
    let keys = g.iter().map(|(k, _)| k).chain(kept.iter().flat_map(|m| m.iter()).map(|(k, _)| k));
    let most = keys.filter_map(|k| number_after(k.as_str()?, "group-")).fold(0.0, f64::max);
    format!("group-{}", to_js_string(most + 1.0)).into()
}

// ------------------------------------------------------------------ the file

/// The groups of a file: those that can be used, the others by key as they were, and a warning for each of these.
pub(super) fn read_groups(v: &Value) -> (Option<Arc<Groups>>, Map, Vec<String>) {
    let (mut good, mut unused, mut warnings) = (Groups::new(), Map::new(), vec![]);
    let mut taken: BTreeSet<PartId> = BTreeSet::new();
    let mut rooms: Vec<Text> = vec![];
    let mut all: Vec<(&Text, &Value)> = obj(v).into_iter().flat_map(Map::iter).collect();
    all.sort_by(|a, b| by_key_number(a.0, b.0));
    for (k, v) in all {
        match read_group(k, v, &taken, &rooms) {
            Ok(x) => {
                rooms.extend(x.rooms.iter().cloned());
                taken.extend(x.parts.iter().copied());
                good.insert(k.clone(), x);
            }
            Err(why) => {
                warnings.push(format!("Left out the group \"{k}\": {why}."));
                unused.insert_key(k.clone(), v.clone());
            }
        }
    }
    // The group one stands in may be there and not be usable: it goes back into the file, and so does the place in it.
    for (k, x) in good.clone().iter() {
        if let Some(up) = x.within.as_ref().filter(|up| good.get(up).is_none() && unused.get_key(up).is_some()) {
            let mut extra = x.extra.as_deref().cloned().unwrap_or_default();
            extra.insert("within".to_owned(), text_value(up));
            good.insert(k.clone(), PartGroup { within: None, extra: Some(Arc::new(extra)), ..x.clone() });
        }
    }
    (mended(good), unused, warnings)
}

fn read_group(k: &Text, v: &Value, taken: &BTreeSet<PartId>, in_one: &[Text]) -> Result<PartGroup, String> {
    if !k.as_str().is_some_and(|s| number_after(s, "group-").is_some()) {
        return Err("the key must be 'group-' and a whole number from 1".to_owned());
    }
    let shape = || "a group is { name, parts, rooms?, within? }: a name, a list of part ids, a list of rooms' keys and the key of the group it stands in".to_owned();
    let m = obj(v).ok_or_else(shape)?;
    if let Some(why) = part_name_problem(m.get("name").unwrap_or(&Value::Undef)) {
        return Err(why.replacen("part name", "group's name", 1));
    }
    let name = text(m.get("name")).ok_or_else(shape)?;
    let parts: BTreeSet<PartId> = ids(m.get("parts")).ok_or_else(shape)?.into_iter().collect();
    if let Some(id) = parts.iter().find(|id| taken.contains(id)) {
        return Err(format!("part {id} is in an earlier group"));
    }
    let rooms: Vec<Text> = match m.get("rooms") {
        None => vec![],
        v => list(v).ok_or_else(shape)?.iter().map(|k| text(Some(k))).collect::<Option<_>>().ok_or_else(shape)?,
    };
    if let Some(room) = rooms.iter().enumerate().find(|(i, k)| in_one.contains(k) || rooms[..*i].contains(k)).map(|x| x.1) {
        return Err(format!("{room} is in a group already"));
    }
    let within = match m.get("within") {
        None => None,
        v => Some(text(v).ok_or_else(shape)?),
    };
    Ok(PartGroup { name, parts: parts.into_iter().collect(), rooms, within, extra: rest(m, &["name", "parts", "rooms", "within"]) })
}

pub(super) fn write_group(g: &PartGroup) -> Value {
    Out::over(&g.extra).put("name", text_value(&g.name)).put("parts", id_list(&g.parts)).maybe("rooms", (!g.rooms.is_empty()).then(|| text_list(&g.rooms))).maybe("within", g.within.as_ref().map(text_value)).done()
}

// ------------------------------------------------------------------ what other edits do to them

/// The companion with these parts out of its groups.
pub fn drop_group_parts(c: &Arc<Companion>, gone: &super::drop::Ids) -> Arc<Companion> {
    let Some(g) = groups_of(c).filter(|g| g.values().any(|x| x.parts.iter().any(|id| gone.contains(id)))) else { return c.clone() };
    with(c, without(g, &|id| gone.contains(&id)))
}

fn without(g: &Groups, out: &dyn Fn(PartId) -> bool) -> Groups {
    g.iter().map(|(k, x)| (k.clone(), PartGroup { parts: x.parts.iter().copied().filter(|id| !out(*id)).collect(), ..x.clone() })).collect()
}

fn without_rooms(g: &Groups, out: &[Text]) -> Groups {
    g.iter().map(|(k, x)| (k.clone(), PartGroup { rooms: x.rooms.iter().filter(|r| !out.contains(r)).cloned().collect(), ..x.clone() })).collect()
}

fn put_rooms_in(g: &mut Groups, key: &Text, more: &[Text]) {
    if let Some(x) = g.get(key).cloned() {
        let mut rooms = x.rooms.clone();
        for r in more {
            if !rooms.contains(r) {
                rooms.push(r.clone());
            }
        }
        g.insert(key.clone(), PartGroup { rooms, ..x });
    }
}

fn put_in(g: &mut Groups, key: &Text, more: &[PartId]) {
    if let Some(x) = g.get(key).cloned() {
        let parts: BTreeSet<PartId> = x.parts.iter().chain(more).copied().collect();
        g.insert(key.clone(), PartGroup { parts: parts.into_iter().collect(), ..x });
    }
}

/// The group an edit's new parts join: the one that all of `from`, the parts they were made of, are in. `before` is the companion before the edit.
pub fn joined_by_new(c: &Arc<Companion>, before: &Companion, from: &[PartId], added: &[PartId]) -> Arc<Companion> {
    let Some(was) = groups_of(before).filter(|_| !added.is_empty()) else { return c.clone() };
    let mut of = from.iter().map(|id| own_group(was, *id));
    let Some(Some(key)) = of.next() else { return c.clone() };
    if of.any(|k| k != Some(key)) {
        return c.clone();
    }
    // Its last part may have made way for the new one, and the group gone with it.
    let mut g = groups_of(c).map_or_else(Groups::new, |g| (**g).clone());
    if g.get(key).is_none() {
        let Some(x) = was.get(key) else { return c.clone() };
        g.insert(key.clone(), PartGroup { parts: vec![], ..x.clone() });
    }
    put_in(&mut g, key, added);
    with(c, g)
}

/// The groups of the copies: a group all of whose parts were copied in one step is copied too, under a name of its own, with the
/// groups inside it. A copy of some of a group's parts is in none. `copies`: each part and its copy. One with rooms in it is
/// `copy_room_groups`' to copy.
pub fn copy_groups(c: &Arc<Companion>, copies: &[(PartId, PartId)]) -> Arc<Companion> {
    let Some(g) = groups_of(c).filter(|_| !copies.is_empty()) else { return c.clone() };
    let whole = |k: &Text| rooms_within(g, k).is_empty() && parts_within(g, k).into_iter().all(|id| copies.iter().any(|x| x.0 == id));
    copied(c, g, &whole, copies, &[])
}

/// The same for the groups that hold rooms, when rooms were copied (interior/copies.rs): all of a group's rooms and parts have to be among them.
pub fn copy_room_groups(c: &Arc<Companion>, rooms: &[(Text, Text)], parts: &[(PartId, PartId)]) -> Arc<Companion> {
    let Some(g) = groups_of(c).filter(|_| !rooms.is_empty()) else { return c.clone() };
    let whole = |k: &Text| {
        let own = rooms_within(g, k);
        !own.is_empty() && own.iter().all(|r| rooms.iter().any(|x| x.0 == *r)) && parts_within(g, k).into_iter().all(|id| parts.iter().any(|x| x.0 == id))
    };
    copied(c, g, &whole, parts, rooms)
}

fn copied(c: &Arc<Companion>, g: &Groups, whole: &dyn Fn(&Text) -> bool, parts: &[(PartId, PartId)], rooms: &[(Text, Text)]) -> Arc<Companion> {
    let mut next = g.clone();
    let mut keys: Vec<(Text, Text)> = vec![];
    for (k, _) in g.iter().filter(|(k, _)| whole(k)) {
        let new = new_key(&next, c);
        next.insert(new.clone(), PartGroup { name: "-".into(), parts: vec![], rooms: vec![], within: None, extra: None });
        keys.push((k.clone(), new));
    }
    for (k, new) in &keys {
        let Some(x) = g.get(k) else { continue };
        let inside = x.within.as_ref().and_then(|up| keys.iter().find(|(k, _)| k == up)).map(|(_, new)| new.clone());
        let name = if inside.is_some() { x.name.clone() } else { free_name(&next, &x.name) };
        let own: BTreeSet<PartId> = x.parts.iter().filter_map(|id| parts.iter().find(|p| p.0 == *id)).map(|p| p.1).collect();
        let theirs = x.rooms.iter().filter_map(|r| rooms.iter().find(|p| p.0 == *r)).map(|p| p.1.clone()).collect();
        // A copy of a group inside another that isn't copied stands beside it.
        let within = inside.or_else(|| x.within.clone());
        next.insert(new.clone(), PartGroup { name, parts: own.into_iter().collect(), rooms: theirs, within, extra: x.extra.clone() });
    }
    with(c, next)
}

/// The name for a copy: "Left nacelle 2" of "Left nacelle", and "Pod 3" of "Pod 2".
fn free_name(g: &Groups, name: &Text) -> Text {
    let s = name.to_string();
    let (stem, from) = match s.rsplit_once(' ').and_then(|(stem, n)| Some((stem.to_owned(), n.parse::<u32>().ok()?))) {
        Some((stem, n)) => (stem, n.saturating_add(1)),
        None => (s, 2),
    };
    // A name has 64 characters at most, and the number needs some of them.
    let stem: String = stem.chars().take(56).collect();
    let stem = stem.trim_end();
    let taken = |t: &Text| g.values().any(|x| x.name == *t);
    (from..).map(|n| Text::from(format!("{stem} {n}"))).find(|t| !taken(t)).unwrap_or_else(|| name.clone())
}

// ------------------------------------------------------------------ the edits

const NOTHING: &str = "Nothing was changed.";

fn told() -> ChangeEvent {
    ChangeEvent::companion(vec![CompanionKey::Groups])
}

fn name_of(name: &Text, what: &str) -> Result<Text, SohError> {
    let said = |e: SohError| SohError::new(format!("{what}: {}. {NOTHING}", e.message.replacen("part name", "group's name", 1)));
    trimmed_part_name(Some(name)).map_err(said)?.ok_or_else(|| SohError::new(format!("{what}: a group needs a name. {NOTHING}")))
}

fn all_there(d: &Design, ids: &[PartId], what: &str) -> Result<(), SohError> {
    let gone: Vec<PartId> = ids.iter().copied().filter(|id| d.parts.held(*id).is_none()).collect();
    if gone.is_empty() { Ok(()) } else { Err(SohError::new(format!("{what}: there is no part {}. {NOTHING}", list_ids(&gone)))) }
}

fn group<'a>(c: &'a Companion, key: &Text, what: &str) -> Result<(&'a Arc<Groups>, &'a PartGroup), SohError> {
    let found = groups_of(c).and_then(|g| Some((g, g.get(key)?)));
    found.ok_or_else(|| SohError::new(format!("{what}: there is no group {key}. {NOTHING}")))
}

/// groupParts(ids, name): these parts as one group. A group all of whose parts are among them goes in whole and stays a group; any other part
/// leaves the group it was in. Where all of them stand in one group, the new one stands in it too.
pub struct GroupParts {
    pub ids: Vec<PartId>,
    pub name: Text,
}

impl Op for GroupParts {
    fn label(&self) -> String {
        "Group".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let what = "can't group";
        let name = name_of(&self.name, what)?;
        if self.ids.is_empty() {
            return Err(SohError::new(format!("{what}: no part was given. {NOTHING}")));
        }
        all_there(before.design(), &self.ids, what)?;
        let picked: BTreeSet<PartId> = self.ids.iter().copied().collect();
        let g = groups_of(before.companion()).map_or_else(Groups::new, |g| (**g).clone());
        let whole = |k: &Text| rooms_within(&g, k).is_empty() && parts_within(&g, k).is_subset(&picked);
        // The outermost of the groups that go in whole.
        let tops: Vec<Text> = g.iter().filter(|(k, x)| whole(k) && !x.within.as_ref().is_some_and(&whole)).map(|(k, _)| k.clone()).collect();
        let held: BTreeSet<PartId> = tops.iter().flat_map(|k| parts_within(&g, k)).collect();
        let loose: Vec<PartId> = picked.difference(&held).copied().collect();
        if let ([one], []) = (&tops[..], &loose[..]) {
            let had = g.get(one).map_or_else(|| "".into(), |x| x.name.clone());
            return Err(SohError::new(format!("{what}: these parts are the group {had} already. {NOTHING}")));
        }
        let homes: Vec<Option<Text>> = tops.iter().map(|k| g.get(k).and_then(|x| x.within.clone())).chain(loose.iter().map(|id| own_group(&g, *id).cloned())).collect();
        let within = homes.first().filter(|h| homes.iter().all(|x| x == *h)).cloned().flatten();
        let mut next = without(&g, &|id| loose.contains(&id));
        let key = new_key(&next, before.companion());
        for k in &tops {
            if let Some(x) = next.get(k).cloned() {
                next.insert(k.clone(), PartGroup { within: Some(key.clone()), ..x });
            }
        }
        next.insert(key, PartGroup { name, parts: loose, rooms: vec![], within, extra: None });
        Ok(Made::new(before.design().clone(), told()).recording(move |c, _| Ok(with(&c, next))))
    }
}

/// groupRooms(rooms, name): these rooms as one group, which keeps them by their keys. A group all of whose rooms are among them goes in whole, as with groupParts.
pub struct GroupRooms {
    pub rooms: Vec<RoomRef>,
    pub name: Text,
}

impl Op for GroupRooms {
    fn label(&self) -> String {
        "Group Rooms".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let what = "can't group";
        let name = name_of(&self.name, what)?;
        let picked = keys_of(before.companion(), &self.rooms)?;
        if picked.is_empty() {
            return Err(SohError::new(format!("{what}: no room was given. {NOTHING}")));
        }
        let g = groups_of(before.companion()).map_or_else(Groups::new, |g| (**g).clone());
        // One with parts of its own beside its rooms isn't named whole by naming rooms.
        let whole = |k: &Text| parts_within(&g, k).is_empty() && rooms_within(&g, k).iter().all(|r| picked.contains(r));
        let tops: Vec<Text> = g.iter().filter(|(k, x)| whole(k) && !x.within.as_ref().is_some_and(&whole)).map(|(k, _)| k.clone()).collect();
        let held: Vec<Text> = tops.iter().flat_map(|k| rooms_within(&g, k)).collect();
        let loose: Vec<Text> = picked.into_iter().filter(|r| !held.contains(r)).collect();
        if let ([one], []) = (&tops[..], &loose[..]) {
            let had = g.get(one).map_or_else(|| "".into(), |x| x.name.clone());
            return Err(SohError::new(format!("{what}: these rooms are the group {had} already. {NOTHING}")));
        }
        let homes: Vec<Option<Text>> = tops.iter().map(|k| g.get(k).and_then(|x| x.within.clone())).chain(loose.iter().map(|r| room_group(&g, r).cloned())).collect();
        let within = homes.first().filter(|h| homes.iter().all(|x| x == *h)).cloned().flatten();
        let mut next = without_rooms(&g, &loose);
        let key = new_key(&next, before.companion());
        for k in &tops {
            if let Some(x) = next.get(k).cloned() {
                next.insert(k.clone(), PartGroup { within: Some(key.clone()), ..x });
            }
        }
        next.insert(key, PartGroup { name, parts: vec![], rooms: loose, within, extra: None });
        Ok(Made::new(before.design().clone(), told()).recording(move |c, _| Ok(with(&c, next))))
    }
}

/// The keys of the rooms a caller names, each once.
fn keys_of(c: &Companion, rooms: &[RoomRef]) -> Result<Vec<Text>, SohError> {
    let mut out: Vec<Text> = vec![];
    for r in rooms {
        let k = room_key(c, r)?;
        if !out.contains(&k) {
            out.push(k);
        }
    }
    Ok(out)
}

/// The groups after rooms went, or got other keys (a split, a merge): `now` says what a room is there as, no room for one that is gone. A room
/// that stands in a group itself stays in that one, whatever was joined to it.
pub fn rooms_now(c: &Arc<Companion>, now: &dyn Fn(&Text) -> Vec<Text>) -> Arc<Companion> {
    let Some(g) = groups_of(c).filter(|g| g.values().any(|x| !x.rooms.is_empty())) else { return c.clone() };
    let mut next: Groups = g.iter().map(|(k, x)| (k.clone(), PartGroup { rooms: x.rooms.iter().filter(|r| now(r).contains(r)).cloned().collect(), ..x.clone() })).collect();
    for (k, x) in g.iter() {
        for r in x.rooms.iter().flat_map(now) {
            if room_group(&next, &r).is_none() {
                put_rooms_in(&mut next, k, &[r]);
            }
        }
    }
    with(c, next)
}

/// What setGroup changes: what is left out stays.
#[derive(Default)]
pub struct GroupPatch {
    pub name: Option<Text>,
    pub add: Vec<PartId>,
    pub remove: Vec<PartId>,
    pub add_rooms: Vec<RoomRef>,
    pub remove_rooms: Vec<RoomRef>,
}

impl FromValue for GroupPatch {
    fn from_value(v: &Value, place: &str) -> Result<GroupPatch, SohError> {
        let shape = || crate::api::plain::must_be(place, "{ name?, add?, remove?, addRooms?, removeRooms? }: a name, lists of part ids and lists of rooms");
        let m = obj(v).filter(|m| !m.is_empty() && !super::given::has_other_keys(m, &["name", "add", "remove", "addRooms", "removeRooms"])).ok_or_else(shape)?;
        let list = |k: &str| match m.get(k) {
            None | Some(Value::Undef | Value::Null) => Ok(vec![]),
            Some(v) => crate::api::plain::ids(v, &format!("{place}.{k}")),
        };
        let rooms = |k: &str| Ok::<_, SohError>(read_field::<Vec<RoomRef>>(m, k, place)?.unwrap_or_default());
        Ok(GroupPatch { name: read_field(m, "name", place)?, add: list("add")?, remove: list("remove")?, add_rooms: rooms("addRooms")?, remove_rooms: rooms("removeRooms")? })
    }
}

/// setGroup(group, patch): another name for a group, parts and rooms put in it (out of the group they were in) and taken out of it.
pub struct SetGroup {
    pub group: Text,
    pub patch: GroupPatch,
}

impl Op for SetGroup {
    fn label(&self) -> String {
        if self.patch.name.is_some() { "Rename Group" } else { "Change Group" }.to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let what = "can't change the group";
        let (g, x) = group(before.companion(), &self.group, what)?;
        let GroupPatch { name, add, remove, add_rooms, remove_rooms } = &self.patch;
        let (add_rooms, remove_rooms) = (keys_of(before.companion(), add_rooms)?, keys_of(before.companion(), remove_rooms)?);
        let name = name.as_ref().map_or_else(|| Ok(x.name.clone()), |n| name_of(n, what))?;
        all_there(before.design(), add, what)?;
        let inside = parts_within(g, &self.group);
        if let Some(id) = remove.iter().find(|id| !inside.contains(id)) {
            return Err(SohError::new(format!("{what}: part {id} isn't in {}. {NOTHING}", x.name)));
        }
        // One that is in a group inside this one is in this one, and stays where it is.
        let add: Vec<PartId> = add.iter().copied().filter(|id| !inside.contains(id)).collect();
        let mut next = without(g, &|id| add.contains(&id) || remove.contains(&id));
        put_in(&mut next, &self.group, &add);
        let inside = rooms_within(g, &self.group);
        if let Some(r) = remove_rooms.iter().find(|r| !inside.contains(r)) {
            let called = before.companion().rooms.as_ref().and_then(|e| e.rooms.get(r)).map_or_else(|| r.clone(), |x| x.name.clone());
            return Err(SohError::new(format!("{what}: {called} isn't in {}. {NOTHING}", x.name)));
        }
        let add_rooms: Vec<Text> = add_rooms.into_iter().filter(|r| !inside.contains(r)).collect();
        next = without_rooms(&next, &[&add_rooms[..], &remove_rooms].concat());
        put_rooms_in(&mut next, &self.group, &add_rooms);
        if let Some(x) = next.get(&self.group).cloned() {
            next.insert(self.group.clone(), PartGroup { name, ..x });
        }
        Ok(Made::new(before.design().clone(), told()).recording(move |c, _| Ok(with(&c, next))))
    }
}

/// ungroup(group): the group is no more. Its parts, and the groups inside it, stand where it stood.
pub struct Ungroup {
    pub group: Text,
}

impl Op for Ungroup {
    fn label(&self) -> String {
        "Ungroup".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (g, x) = group(before.companion(), &self.group, "can't ungroup")?;
        let mut next: Groups = g
            .iter()
            .filter(|(k, _)| **k != self.group)
            .map(|(k, o)| (k.clone(), if o.within.as_ref() == Some(&self.group) { PartGroup { within: x.within.clone(), ..o.clone() } } else { o.clone() }))
            .collect();
        if let Some(up) = &x.within {
            put_in(&mut next, up, &x.parts);
            put_rooms_in(&mut next, up, &x.rooms);
        }
        Ok(Made::new(before.design().clone(), told()).recording(move |c, _| Ok(with(&c, next))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::part_types::MESH;
    use crate::model::edit::{Budget, Edit};
    use crate::model::op_table::Side;
    use crate::model::testing::{design, made, said};

    fn after(s: &State, op: &str, args: &str) -> Result<State, SohError> {
        let v = crate::js::json::parse(&format!(r#"{{"op":"{op}","args":{args}}}"#)).unwrap();
        crate::model::edit::run(&Edit::read(v, Side::Design, &mut Budget::default())?, s, &mut Cx::default()).map(|d| d.state)
    }
    fn ship() -> State {
        State::new(design((1..=6).map(|id| made(id, MESH, &[])).collect()), Arc::default())
    }
    /// "name: parts <the group it is in", by key.
    fn all(s: &State) -> Vec<String> {
        let up = |x: &PartGroup| x.within.as_ref().map_or_else(String::new, |k| format!(" <{k}"));
        s.companion().groups.iter().flat_map(|g| g.iter()).map(|(_, x)| format!("{}: {}{}", x.name, list_ids(&x.parts), up(x))).collect()
    }

    #[test]
    fn a_group_of_groups_keeps_them_and_ungrouping_gives_them_back() {
        let s = after(&ship(), "groupParts", r#"[[1,2]," Left "]"#).unwrap();
        let s = after(&s, "groupParts", r#"[[3,4],"Right"]"#).unwrap();
        let both = after(&s, "groupParts", r#"[[1,2,3,4,5],"Nacelles"]"#).unwrap();
        assert_eq!(all(&both), ["Left: 1 and 2 <group-3", "Right: 3 and 4 <group-3", "Nacelles: 5"]);
        assert!(said(after(&both, "groupParts", r#"[[1,2,3,4,5],"Again"]"#).map(|_| ())).contains("the group Nacelles already"));
        assert_eq!(all(&after(&both, "ungroup", r#"["group-3"]"#).unwrap()), ["Left: 1 and 2", "Right: 3 and 4"]);
        // Some of a group's parts leave it, unless the new group stands inside it.
        assert_eq!(all(&after(&s, "groupParts", r#"[[2,3],"Mid"]"#).unwrap()), ["Left: 1", "Right: 4", "Mid: 2 and 3"]);
        let three = after(&ship(), "groupParts", r#"[[1,2,3],"All"]"#).unwrap();
        assert_eq!(all(&after(&three, "groupParts", r#"[[1,2],"Two"]"#).unwrap()), ["All: 3", "Two: 1 and 2 <group-1"]);
    }

    #[test]
    fn a_group_follows_the_edits_of_its_parts() {
        let s = after(&ship(), "groupParts", r#"[[1,2],"Pod"]"#).unwrap();
        let less = drop_group_parts(s.companion(), &[PartId(1), PartId(2)].into_iter().collect());
        assert!(less.groups.is_none());
        // Its only part made way for another.
        let one = drop_group_parts(s.companion(), &[PartId(1)].into_iter().collect());
        let gone = drop_group_parts(&one, &[PartId(2)].into_iter().collect());
        let now = joined_by_new(&gone, &one, &[PartId(2)], &[PartId(6)]);
        assert_eq!(now.groups.as_ref().unwrap().values().map(|x| x.parts.clone()).collect::<Vec<_>>(), [vec![PartId(6)]]);
        let copied = copy_groups(s.companion(), &[(PartId(1), PartId(7)), (PartId(2), PartId(8))]);
        assert_eq!(copied.groups.as_ref().unwrap().values().map(|x| x.name.to_string()).collect::<Vec<_>>(), ["Pod", "Pod 2"]);
        assert!(Arc::ptr_eq(&copy_groups(s.companion(), &[(PartId(1), PartId(7))]), s.companion()));
    }

    #[test]
    fn a_file_keeps_what_it_cannot_use_and_no_group_stands_in_itself() {
        let v = crate::js::json::parse(
            r#"{"group-1":{"name":"A","parts":[1],"within":"group-2"},"group-2":{"name":"B","parts":[2],"within":"group-1"},"group-3":{"name":"C","parts":[2]},"x":{},"group-4":{"name":"D","parts":[],"within":"group-9"}}"#,
        );
        let (g, unused, warnings) = read_groups(&v.unwrap());
        let g = g.unwrap();
        assert_eq!(g.iter().map(|(k, x)| (k.to_string(), x.within.is_some())).collect::<Vec<_>>(), [("group-1".to_owned(), false), ("group-2".to_owned(), true)]);
        assert_eq!((unused.len(), warnings.len()), (2, 2));
    }

    #[test]
    fn a_group_inside_one_that_cannot_be_used_keeps_its_place() {
        let file = r#"{"drydock":1,"groups":{"group-1":{"name":"Of a newer kind","parts":{}},"group-2":{"name":"Pod","parts":[1],"within":"group-1"}}}"#;
        let read = |t: &str| crate::companion::text::read(t, &Default::default()).companion;
        let c = read(file);
        assert_eq!(all(&State::new(ship().design().clone(), c.clone())), ["Pod: 1"]);
        let once = crate::companion::text::write(&c, None);
        assert!(once.contains(r#""within": "group-1""#), "{once}");
        assert_eq!(crate::companion::text::write(&read(&once), None), once);
        // Put in another group since, it stands in that one.
        let s = after(&State::new(ship().design().clone(), c), "groupParts", r#"[[1,2],"Both"]"#).unwrap();
        assert!(!crate::companion::text::write(s.companion(), None).contains(r#""within": "group-1""#));
    }

    #[test]
    fn a_new_group_never_takes_the_key_of_one_that_is_kept() {
        let c = crate::companion::text::read(r#"{"drydock":1,"groups":{"group-1":{"name":"Of a newer kind","parts":{}}}}"#, &Default::default()).companion;
        let s = after(&State::new(ship().design().clone(), c), "groupParts", r#"[[1,2],"Pod"]"#).unwrap();
        assert_eq!(s.companion().groups.as_ref().unwrap().iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>(), ["group-2"]);
        let text = crate::companion::text::write(s.companion(), None);
        assert!(text.contains("Of a newer kind") && text.contains("Pod"), "{text}");
    }
}
