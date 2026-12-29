// SPDX-License-Identifier: MIT
//! The game's name of a room follows the name the user gives it. In the game a room is nothing but the group name its parts share: that name
//! joins its walls, windows and doors to its light and its air (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:3336-3348,
//! 3425-3429, 3546-3564), and is the name people see (:86-96). Nothing in a design names a room otherwise, so where every part with the
//! old name takes the new one in one step, all of it holds: doors, status displays and station sets by part number, the rest by being equal.

use super::display_tags::{join_room_and_mod_tags, split_room_and_mod_tags};
use super::platforms::light_follows;
use super::read::found_rooms;
use super::shape::listed;
use super::work::Work;
use crate::build::paths::GENERATED_PATH_GROUP;
use crate::build::rooms::group_text;
use crate::companion::part_names::set_part_name;
use crate::companion::{OwnedPart, RoomLink, RoomRecord, Text};
use crate::format::errors::SohError;
use crate::format::parts::{Part, PartHeader, PartId};
use crate::js::json::{parse, string_value, stringify};
use crate::model::change::ChangeEvent;
use crate::model::commands::replace_parts;
use crate::model::edit::{Made, State};
use crate::wire::Value;
use std::sync::Arc;

/// Names that mean something of their own: the game's (GroupNameHull and those of fences, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:38-40; a room named Hull is left out of its list of rooms, :7274), and those Drydock gives parts of no room.
pub const TAKEN_GROUPS: [&str; 6] = ["Hull", "Post", "Section", "Barriers", "Crew paths", GENERATED_PATH_GROUP];

/// Gives the parts of room `key` the name its record has now, `was` being the record's before: every part of the ship with the old name,
/// the user's too, and what the records remember of them, so none reads as changed by hand. A name another room's record shares stays, and
/// the answer says so: those rooms are one to the game, and renaming one of them would part them. So does one that a room has which was only
/// found. Where the room had no name in the game, its own parts get one.
pub fn rename_parts(w: &mut Work, key: &Text, was: &Text) -> Result<(), SohError> {
    let r = w.room(key)?;
    // A platform in its room's light has that one's name in the game.
    let Some(old) = r.light.first().filter(|_| !light_follows(&r)).map(|l| l.group.clone()) else { return Ok(()) };
    let (rooms, old_text) = (w.rooms(), old.to_string());
    let found = found_rooms(w.design(), w.companion());
    let mut nameless: Vec<Text> = vec![];
    let mut named: Vec<(Text, Text)> = vec![];
    for l in &r.light {
        let g = l.group.to_string();
        // A further area's is the room's with a number; any other is a name of its own.
        let Some(rest) = g.strip_prefix(&old_text).filter(|x| x.is_empty() || x.starts_with(' ')) else { continue };
        if g.is_empty() || TAKEN_GROUPS.contains(&&*g) {
            if !nameless.contains(&l.group) {
                nameless.push(l.group.clone());
            }
            continue;
        }
        if named.iter().any(|n| n.0 == l.group) {
            continue;
        }
        // One that is only found has its light and its walls by the name too.
        let l_str = l.group.to_string();
        let has_it = |id: &PartId| w.design().parts.held(*id).is_some_and(|p| split_room_and_mod_tags(&group_text(p)).0 == l_str);
        let kept = rooms.rooms.iter().filter(|(k, o)| *k != key && !light_follows(o) && o.light.iter().any(|x| x.group == l.group)).map(|(_, o)| o.name.to_string());
        let others: Vec<String> = kept.chain(found.iter().filter(|f| f.parts.iter().any(has_it)).map(|f| f.name.to_string())).collect();
        if !others.is_empty() {
            w.note(format!("The parts of {} keep the name {g}, which {} {} too: the game takes them for one room, with one light.", r.name, listed(&others), if others.len() == 1 { "has" } else { "have" }));
            continue;
        }
        let new = Text::from(format!("{}{rest}", r.name));
        if new != l.group {
            named.push((l.group.clone(), Text::from(super::make::free_group(w, &new))));
        }
    }
    regroup(w, key, was, &named)?;
    for g in nameless {
        name_own(w, key, &g)?;
    }
    Ok(())
}

/// Gives the room's own parts that have no name, or one that isn't a room's (`group`), the room's: other parts without a name are others'.
pub(super) fn name_own(w: &mut Work, key: &Text, group: &Text) -> Result<(), SohError> {
    let new = Text::from(super::make::free_group(w, &w.room(key)?.name));
    let own = super::contents::own_parts(&*w.room(key)?);
    let group_str = group.to_string();
    let new_str = new.to_string();
    let next: Vec<Arc<Part>> = own
        .iter()
        .filter_map(|id| w.design().parts.held(*id))
        .filter_map(|p| {
            let g = group_text(p);
            let (prefix, mod_tags) = split_room_and_mod_tags(&g);
            if prefix != group_str {
                return None;
            }
            let combined = join_room_and_mod_tags(&new_str, mod_tags);
            Some(Arc::new(p.with_header(PartHeader { group: Some(combined.encode_utf16().collect::<Vec<u16>>().into()), ..p.header.clone() })))
        })
        .collect();
    if !next.is_empty() {
        let changed = next.iter().map(|p| p.id).collect();
        let design = replace_parts(w.design(), &next);
        w.after(design, &ChangeEvent::parts(vec![], vec![], changed))?;
    }
    let mut r = (*w.room(key)?).clone();
    r.light.iter_mut().filter(|l| l.group == *group).for_each(|l| l.group = new.clone());
    for p in r.parts.iter_mut().filter(|p| p.part.is_some_and(|id| next.iter().any(|q| q.id == id))) {
        // What Drydock wrote of it says the name too; of a part of the user's it wrote nothing.
        if let Ok(Value::Obj(mut m)) = parse(&p.settings.to_string()) {
            m.insert("group".to_owned(), string_value(&new.to_units()));
            p.settings = Text::from(stringify(&Value::Obj(m), None));
        }
    }
    w.set_room(key, r);
    Ok(())
}

/// A nameless part `id` of a room Drydock keeps track of takes that room's name, with the room's other nameless parts; None where no room has it.
pub(crate) fn name_kept<'a>(before: &State, id: PartId) -> Result<Option<Made<'a>>, SohError> {
    let has_it = |r: &RoomRecord| super::contents::own_parts(r).contains(&id);
    let Some(key) = before.companion().rooms.iter().flat_map(|e| e.rooms.iter()).find(|(_, r)| has_it(r)).map(|(k, _)| k.clone()) else { return Ok(None) };
    let mut w = Work::begin(before)?;
    name_own(&mut w, &key, &Text::from(""))?;
    Ok(Some(w.finish(before)))
}

/// Gives every part of the ship in a group of `named` the group beside it, and what the records remember of them; a part called `was` in the
/// app's lists takes the name of room `key`.
pub(super) fn regroup(w: &mut Work, key: &Text, was: &Text, named: &[(Text, Text)]) -> Result<(), SohError> {
    if named.is_empty() {
        return Ok(());
    }
    let r = w.room(key)?;
    let to_str = |g: &str| named.iter().find(|(from, _)| from.to_string() == g).map(|n| n.1.to_string());
    let mut next = vec![];
    for p in w.design().parts.iter() {
        if p.header.group.is_some() {
            let g = group_text(p);
            let (prefix, mod_tags) = split_room_and_mod_tags(&g);
            if let Some(new_prefix) = to_str(prefix) {
                let combined = join_room_and_mod_tags(&new_prefix, mod_tags);
                next.push(Arc::new(p.with_header(PartHeader { group: Some(combined.encode_utf16().collect::<Vec<u16>>().into()), ..p.header.clone() })));
            }
        }
    }
    let changed: Vec<PartId> = next.iter().map(|p| p.id).collect();
    if !next.is_empty() {
        let design = replace_parts(w.design(), &next);
        w.after(design, &ChangeEvent::parts(vec![], vec![], changed.clone()))?;
    }
    // A part named after the room in the app's lists.
    for id in changed {
        if w.companion().names.get(&id).is_some_and(|n| n == was) {
            let c = set_part_name(w.companion(), w.design(), id, Some(&r.name))?;
            w.change_companion(|x| *x = (*c).clone());
        }
    }
    let kept = |all: &[OwnedPart]| -> Option<Vec<OwnedPart>> {
        let mut any = false;
        let all = all.iter().map(|p| written_as(&p.settings, named).map_or_else(|| p.clone(), |settings| { any = true; OwnedPart { settings, ..p.clone() } })).collect();
        any.then_some(all)
    };
    w.change_rooms(|e| {
        let now = |g: &Text| to_str(&g.to_string()).map_or_else(|| g.clone(), Text::from);
        let light = |r: &RoomRecord| -> Vec<crate::companion::LightArea> {
            let mut all = r.light.clone();
            for l in all.iter_mut() {
                l.group = now(&l.group);
                l.fix.iter_mut().flat_map(|f| f.regrouped.iter_mut()).filter_map(|r| r.group.as_mut()).for_each(|g| *g = now(g));
            }
            all
        };
        for (k, o) in e.rooms.clone().iter() {
            let parts = kept(&o.parts);
            if k == key || parts.is_some() || light_follows(o) && o.light.iter().any(|l| to_str(&l.group.to_string()).is_some()) {
                e.rooms.insert(k.clone(), Arc::new(RoomRecord { light: light(o), parts: parts.unwrap_or_else(|| o.parts.clone()), ..(**o).clone() }));
            }
        }
        for (k, l) in e.links.clone().iter() {
            if let Some(parts) = kept(&l.parts) {
                e.links.insert(k.clone(), Arc::new(RoomLink { parts, ..(**l).clone() }));
            }
        }
    });
    Ok(())
}

/// The settings a part was written with (build/room_owned.rs settings_text) with its group's new name; None for one of another group.
pub(super) fn written_as(settings: &Text, named: &[(Text, Text)]) -> Option<Text> {
    let Ok(Value::Obj(mut m)) = parse(&settings.to_string()) else { return None };
    let new = named.iter().find(|(from, _)| m.get("group") == Some(&string_value(&from.to_units()))).map(|n| string_value(&n.1.to_units()))?;
    m.insert("group".to_owned(), new);
    Some(Text::from(stringify(&Value::Obj(m), None)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::part_types::{HULL, MESH};
    use crate::interior::proof::kit::{also, ship};

    #[test]
    fn rename_regroup_preserves_trailing_osd_and_osm_x_tags() {
        let s = ship([-30.0, -20.0, -15.0], [30.0, 20.0, 15.0], &[]);
        let hull = s.design().parts.iter().find(|p| p.ty == HULL).unwrap().id;
        let s = also(&s, &format!(r#"{{"op":"makeRoom","args":[{{"inside":{hull}}},{{"name":"Bridge"}}]}}"#));
        let orig_group = "Bridge #osd1-tactical #osm1-x-myfx-steam";
        let s = also(&s, &format!(r#"{{"op":"addPartOfType","args":["Mesh",{{"faces":{{"shapes":[{{"shape":"box","args":[[0,0,0],[2,2,2]]}}]}}}},{{}},{{"group":"{orig_group}"}}]}}"#));
        let id = s.design().parts.iter().filter(|p| p.ty == MESH && group_text(p) == orig_group).map(|p| p.id).next().unwrap();

        let renamed = also(&s, r#"{"op":"setRoom","args":["$Bridge",{"name":"Main Bridge"}]}"#);
        assert_eq!(
            group_text(renamed.design().parts.held(id).unwrap()),
            "Main Bridge #osd1-tactical #osm1-x-myfx-steam"
        );
    }
}
