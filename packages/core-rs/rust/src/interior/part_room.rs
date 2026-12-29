// SPDX-License-Identifier: MIT
//! Reassigning eligible parts to a room (or clearing to exterior): updates `.SoH` `header.group`
//! via `canopy::resolve_room_group`, syncs `belongs.add` / `belongs.remove`, and cleanly detaches
//! any managed room ownership link (such as an inner-wall lining `Mesh`).

use super::canopy::resolve_room_group;
use super::contents::{own_parts, room_contents};
use super::display_tags::{join_room_and_mod_tags, split_room_and_mod_tags};
use super::extent::{is_filled, middle_of, part_bounds, refuse, walked_bounds, walked_space};
use super::filled::filled;
use super::given::RoomRef;
use super::rename::{regroup, TAKEN_GROUPS};
use super::work::Work;
use crate::build::rooms::group_text;
use crate::companion::{RoomRecord, Space, Text};
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, ROOM, ROOM_VOID};
use crate::format::parts::{PartHeader, PartId};
use crate::model::body_common::describe_part;
use crate::model::change::ChangeEvent;
use crate::model::commands::replace_parts;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_point, invert_affine};
use crate::planned::Makers;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("setPartRoom", |a, _| {
        Ok(Arc::new(SetPartRoom {
            ids: a.ids(0)?,
            room: a.typed_or_none(1, "setPartRoom: room")?,
        }))
    });
    makers.own("syncRoomGroups", |a, _| {
        Ok(Arc::new(SyncRoomGroups {
            room: a.typed(0, "syncRoomGroups: room")?,
        }))
    });
}

/// Moves eligible parts into `room` (updating `header.group` and `belongs`) or clears them to exterior (`None`).
#[derive(Clone)]
pub struct SetPartRoom {
    pub ids: Vec<PartId>,
    pub room: Option<RoomRef>,
}

impl Op for SetPartRoom {
    fn label(&self) -> String {
        match &self.room {
            Some(_) => "Move to room".to_owned(),
            None => "Remove from room".to_owned(),
        }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        set_part_room(before, &self.ids, self.room.as_ref())
    }
}

/// `SetPartRoom` on a state. Refuses invalid IDs, `Hull`, `RoomVoid`, and `Light` (`Room`) markers.
pub fn set_part_room<'a>(before: &State, ids: &[PartId], room: Option<&RoomRef>) -> Result<Made<'a>, SohError> {
    if ids.is_empty() {
        return Ok(Made::unchanged(before));
    }
    let mut w = Work::begin(before)?;
    // Validate every part exists and is eligible before mutating anything.
    for id in ids {
        let Some(p) = w.design().parts.held(*id) else {
            return refuse(format!("part {id} doesn't exist. Nothing was changed."));
        };
        if matches!(p.ty, HULL | ROOM_VOID | ROOM) {
            return refuse(format!("{} can't be assigned to a room. Nothing was changed.", describe_part(p)));
        }
    }
    let target_group = match room {
        Some(rref) => resolve_room_group(&w, rref)?,
        None => String::new(),
    };
    let target_key: Option<Text> = room.and_then(|rref| w.key(rref).ok());
    // Update header.group on all selected parts in one design change, preserving trailing `#osd`/`#osm` tags.
    let mut updated = Vec::with_capacity(ids.len());
    let mut changed_ids = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(orig) = w.design().parts.held(*id) else { continue };
        let orig_group = group_text(orig);
        let (_, mod_tags) = split_room_and_mod_tags(&orig_group);
        let combined = join_room_and_mod_tags(&target_group, mod_tags);
        let group_u16: Option<Arc<[u16]>> = if combined.is_empty() {
            None
        } else {
            Some(combined.encode_utf16().collect::<Vec<u16>>().into())
        };
        let next = orig.with_header(PartHeader { group: group_u16, ..orig.header.clone() });
        updated.push(Arc::new(next));
        changed_ids.push(*id);
    }
    let next_design = replace_parts(w.design(), &updated);
    w.after(next_design, &ChangeEvent::parts(vec![], vec![], changed_ids))?;

    // Sync ownership & belongs across tracked rooms.
    let all_keys: Vec<Text> = w.rooms().rooms.iter().map(|(k, _)| k.clone()).collect();
    for key in all_keys {
        let r = w.room(&key)?;
        let is_target = target_key.as_ref() == Some(&key);
        let mut parts = r.parts.clone();
        let mut seen = r.seen.clone();
        let mut belongs = r.belongs.clone();
        let mut touched = false;

        for id in ids {
            let owned_idx = parts.iter().any(|p| p.part == Some(*id));
            let in_seen = matches!(&seen, Space::Parts(list) if list.contains(id));
            let was_here = owned_idx || in_seen || belongs.add.contains(id);

            if !is_target {
                if owned_idx {
                    parts.retain(|p| p.part != Some(*id));
                    touched = true;
                }
                if in_seen {
                    if let Space::Parts(list) = &seen {
                        let remaining: Vec<PartId> = list.iter().copied().filter(|x| x != id).collect();
                        if remaining.is_empty() && is_filled(&r) {
                            let of = match walked_space(&r) {
                                Some(Space::Filled { of, .. }) => of.clone(),
                                _ => vec![],
                            };
                            let fallback = walked_bounds(Some(w.design()), &r)
                                .map(|b| middle_of(&b))
                                .or_else(|| of.first().and_then(|h| w.design().parts.held(*h)).and_then(|p| part_bounds(p)).map(|b| middle_of(&b)))
                                .unwrap_or([r.frame[3], r.frame[7], r.frame[11]]);
                            let at = match filled(&w, &r)? {
                                Ok(f) => f.at,
                                Err(_) => apply_point(&invert_affine(&r.frame)?, &fallback),
                            };
                            seen = Space::Hull { ids: of, at };
                        } else {
                            seen = Space::Parts(remaining);
                        }
                        touched = true;
                    }
                }
                if was_here {
                    belongs.add.retain(|x| x != id);
                    if !belongs.remove.contains(id) {
                        belongs.remove.push(*id);
                    }
                    touched = true;
                }
            } else {
                // Target room: ensure it is in belongs.add and not in belongs.remove.
                let was_removed = belongs.remove.contains(id);
                belongs.remove.retain(|x| x != id);
                if !belongs.add.contains(id) {
                    belongs.add.push(*id);
                    touched = true;
                } else if was_removed {
                    touched = true;
                }
            }
        }

        if touched {
            w.set_room(&key, RoomRecord { parts, seen, belongs, ..(*r).clone() });
        }
    }

    Ok(w.finish(before))
}

fn has_mod_tag(group: &str) -> bool {
    let low = group.to_ascii_lowercase();
    low.contains("#osd") || low.contains("#osm")
}

/// Aligns every part in `room` to a single `.SoH` `header.group` (preserving `#osd`/`#osm` mod tags),
/// reclaiming the room's display name as its game group when nothing outside the room uses it.
#[derive(Clone)]
pub struct SyncRoomGroups {
    pub room: RoomRef,
}

impl Op for SyncRoomGroups {
    fn label(&self) -> String {
        "Match room game groups".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        sync_room_groups(before, &self.room)
    }
}

/// `SyncRoomGroups` on a state.
pub fn sync_room_groups<'a>(before: &State, room: &RoomRef) -> Result<Made<'a>, SohError> {
    let mut w = Work::begin(before)?;
    let key = w.key(room)?;
    let r = w.room(&key)?;
    let mut member_set: HashSet<PartId> = own_parts(&r).into_iter().collect();
    for b in room_contents(w.design(), w.companion(), &key)? {
        member_set.insert(b.part);
    }
    member_set.retain(|id| w.design().parts.held(*id).is_some_and(|p| p.ty != HULL));

    let cur_group = resolve_room_group(&w, room)?;
    let want_name = r.name.to_string();
    let other_room_uses_name = w
        .rooms()
        .rooms
        .iter()
        .any(|(k, o)| *k != key && o.light.iter().any(|l| l.group.to_string() == want_name));
    let outside_part_uses_name = w
        .design()
        .parts
        .iter()
        .any(|p| !member_set.contains(&p.id) && split_room_and_mod_tags(&group_text(p)).0 == want_name);
    let can_reclaim = !want_name.is_empty()
        && cur_group != want_name
        && !TAKEN_GROUPS.contains(&want_name.as_str())
        && !other_room_uses_name
        && !outside_part_uses_name;

    let target_group = if can_reclaim {
        if !cur_group.is_empty() {
            regroup(&mut w, &key, &r.name, &[(Text::from(cur_group), r.name.clone())])?;
        }
        want_name
    } else {
        cur_group
    };

    if !target_group.is_empty() {
        let mut sorted_ids: Vec<PartId> = member_set.into_iter().collect();
        sorted_ids.sort_unstable();
        let mut updated = Vec::new();
        let mut changed_ids = Vec::new();
        for id in sorted_ids {
            let Some(orig) = w.design().parts.held(id) else { continue };
            if orig.ty == HULL {
                continue;
            }
            let g = group_text(orig);
            let (prefix, mod_tags) = split_room_and_mod_tags(&g);
            // Leave bare tag-only parts (`#osd1-status`) and parts with non-trailing mod tags untouched.
            if has_mod_tag(prefix) || (prefix.is_empty() && !mod_tags.is_empty()) || prefix == target_group {
                continue;
            }
            let combined = join_room_and_mod_tags(&target_group, mod_tags);
            let group_u16: Arc<[u16]> = combined.encode_utf16().collect::<Vec<u16>>().into();
            updated.push(Arc::new(orig.with_header(PartHeader { group: Some(group_u16), ..orig.header.clone() })));
            changed_ids.push(id);
        }
        if !updated.is_empty() {
            let next_design = replace_parts(w.design(), &updated);
            w.after(next_design, &ChangeEvent::parts(vec![], vec![], changed_ids))?;
        }
    }

    Ok(w.finish(before))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interior::proof::kit::{also, room, rooms, ship};
    use crate::format::part_types::{HULL, MESH};

    #[test]
    fn set_part_room_preserves_trailing_mod_tags() {
        let s = ship([-30.0, -20.0, -15.0], [50.0, 20.0, 15.0], &[]);
        let hull = s.design().parts.iter().find(|p| p.ty == HULL).unwrap().id;
        let s = also(&s, &format!(r#"{{"op":"makeRoom","args":[{{"inside":{hull}}},{{"name":"Bridge"}}]}}"#));
        let s = also(&s, r#"{"op":"makeRoom","args":[{"starter":"box","size":[12,12,10],"frame":[1,0,0,24,0,1,0,0,0,0,1,0,0,0,0,1]},{"name":"Main Bridge"}]}"#);
        let orig_group = "Bridge #osm1-anim-spin-z-s60 #osm1-light-ffaa22-r40-bon";
        let s = also(&s, &format!(r#"{{"op":"addPartOfType","args":["Mesh",{{"faces":{{"shapes":[{{"shape":"box","args":[[1,1,1],[2,2,2]]}}]}}}},{{}},{{"group":"{orig_group}"}}]}}"#));
        let id = s.design().parts.iter().filter(|p| p.ty == MESH && group_text(p) == orig_group).map(|p| p.id).next().unwrap();
        let k2 = rooms(&s).rooms.iter().find(|(_, r)| r.name == "Main Bridge").unwrap().0.to_string();
        let main_group = room(&s, "Main Bridge").light[0].group.to_string();

        let s_moved = also(&s, &format!(r#"{{"op":"setPartRoom","args":[[{id}],"{k2}"]}}"#));
        assert_eq!(
            group_text(s_moved.design().parts.held(id).unwrap()),
            format!("{main_group} #osm1-anim-spin-z-s60 #osm1-light-ffaa22-r40-bon")
        );

        let s_cleared = also(&s_moved, &format!(r#"{{"op":"setPartRoom","args":[[{id}],null]}}"#));
        assert_eq!(
            group_text(s_cleared.design().parts.held(id).unwrap()),
            "#osm1-anim-spin-z-s60 #osm1-light-ffaa22-r40-bon"
        );
    }
}
