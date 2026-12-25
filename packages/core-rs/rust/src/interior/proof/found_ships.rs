// SPDX-License-Identifier: MIT
//! Ships made without Drydock, all their found rooms kept track of, then one room changed: nothing of any other room is touched, nothing is
//! made beside the user's doors, and only the changed room's own joints can come apart. Read from the owner's folder of samples, never
//! a pattern; run by name with `-- --ignored`.

use super::{bytes, edits_of};
use crate::build::rooms::group_text;
use crate::companion::{Companion, LinkEnd, RoomRecord, Text};
use crate::format::container::{unpack_file, FileVersion};
use crate::format::design::{decode_design, save_soh};
use crate::format::parts::{Part, PartId};
use crate::interior::contents::{own_parts, room_contents};
use crate::interior::read::room_list;
use crate::model::body_common::describe_part;
use crate::model::edit::State;
use crate::vec3::distance;
use std::collections::HashSet;
use std::sync::Arc;

pub(super) fn ship(name: &str) -> State {
    let folder = std::env::var("DRYDOCK_SAMPLES").expect("DRYDOCK_SAMPLES names the folder of sample ships; without it nothing was compared");
    let file = std::path::Path::new(&folder).join(name);
    let data = std::fs::read(&file).unwrap_or_else(|e| panic!("no {}, so nothing was compared: {e}", file.display()));
    State::new(decode_design(&unpack_file(&data).unwrap().0).unwrap(), Arc::new(Companion::default()))
}

/// Every found room kept track of, one after another: no part changes.
fn kept_whole(s: State) -> State {
    let mut now = s.clone();
    for row in room_list(s.design(), s.companion()).unwrap() {
        let ids: Vec<String> = row.parts.iter().map(ToString::to_string).collect();
        now = super::after(&now, edits_of(&format!(r#"[{{"op":"adoptRoom","args":[[{}]]}}]"#, ids.join(",")))).unwrap_or_else(|e| panic!("{}: {}", row.name, e.message));
    }
    assert!(bytes(&s).unwrap().0 == bytes(&now).unwrap().0, "keeping track of the rooms changes no part");
    now
}

fn rooms(s: &State) -> Vec<(Text, Arc<RoomRecord>)> {
    s.companion().rooms.iter().flat_map(|e| e.rooms.iter()).map(|(k, r)| (k.clone(), r.clone())).collect()
}

/// The links on a room, and the parts that are its own or theirs.
fn round(s: &State, key: &Text) -> (HashSet<String>, HashSet<PartId>) {
    let e = s.companion().rooms.clone().unwrap();
    let on: Vec<_> = e.links.iter().filter(|(_, l)| l.ends.iter().any(|x| matches!(x, LinkEnd::Room { room, .. } if room == key))).collect();
    let mut ids: HashSet<PartId> = room_contents(s.design(), s.companion(), key).unwrap().iter().map(|b| b.part).collect();
    ids.extend(e.rooms.get(key).unwrap().parts.iter().filter_map(|p| p.part));
    ids.extend(on.iter().flat_map(|(_, l)| l.parts.iter().filter_map(|p| p.part).chain(l.part)));
    (on.iter().map(|(k, _)| k.to_string()).collect(), ids)
}

fn gaps(s: &State) -> Vec<String> {
    s.companion().rooms.iter().flat_map(|e| e.links.iter()).filter(|(_, l)| l.gap.is_some()).map(|(k, _)| k.to_string()).collect()
}

/// What differs between two states: parts added, gone and changed.
fn differ(a: &State, b: &State) -> [Vec<Arc<Part>>; 3] {
    let not_in = |x: &State, y: &State| x.design().parts.iter().filter(|p| y.design().parts.held(p.id).is_none()).cloned().collect();
    let changed = a.design().parts.iter().filter(|p| b.design().parts.held(p.id).is_some_and(|q| q.rev != p.rev)).cloned().collect();
    [not_in(b, a), not_in(a, b), changed]
}

fn names(l: &[Arc<Part>]) -> String {
    l.iter().map(|p| describe_part(p)).collect::<Vec<_>>().join(", ")
}

/// How far a part's corners are from another's, at most.
fn off(a: &Part, b: &Part) -> f64 {
    let at = |p: &Part| p.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect::<Vec<_>>();
    let (a, b) = (at(a), at(b));
    if a.len() != b.len() { f64::INFINITY } else { a.iter().zip(&b).map(|(p, q)| distance(p, q)).fold(0.0, f64::max) }
}

fn one_room_at_a_time(file: &str, most: usize) {
    let s = kept_whole(ship(file));
    assert_eq!(gaps(&s), Vec::<String>::new());
    let mut faults: Vec<String> = vec![];
    let mut tried = 0;
    // The parts the records name: every room's own, every joint's and its door.
    let e = s.companion().rooms.clone().unwrap();
    let kept: HashSet<PartId> = e.rooms.values().flat_map(|r| own_parts(r)).chain(e.links.values().flat_map(|l| l.parts.iter().filter_map(|p| p.part).chain(l.part).collect::<Vec<_>>())).collect();
    let go = |s: &State, e: &str| super::after(s, edits_of(&format!("[{e}]")));
    for (key, r) in rooms(&s).into_iter().take(most) {
        let (links, mut mine) = round(&s, &key);
        // What lies on a part that moves, as a panel line on its hull, goes with it by any move, the Model tools' too.
        let mut ids: Vec<PartId> = mine.iter().copied().filter(|id| s.design().parts.held(*id).is_some()).collect();
        ids.sort_unstable();
        let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
        let along = go(&s, &format!(r#"{{"op":"transformParts","args":[[{}],[1,0,0,0,0,1,0,2,0,0,1,0,0,0,0,1]]}}"#, ids.join(","))).unwrap();
        mine.extend(differ(&s, &along)[2].iter().map(|p| p.id));
        let move_by = |x: f64, y: f64| format!(r#"{{"op":"moveRooms","args":[["{key}"],[1,0,0,{x},0,1,0,{y},0,0,1,0,0,0,0,1]]}}"#);
        let raise = |ft: f64| format!(r#"{{"op":"resizeRoom","args":["{key}","ceiling",{ft}]}}"#);
        let name = |n: &str| format!(r#"{{"op":"setRoom","args":["{key}",{{"name":"{n}"}}]}}"#);
        for (what, there, back) in [("moved", move_by(0.0, 2.0), move_by(0.0, -2.0)), ("moved aside", move_by(1.5, 0.0), move_by(-1.5, 0.0)), ("raised", raise(1.0), raise(-1.0)), ("renamed", name("Some room"), name(&r.name.to_string()))] {
            let what = format!("{} {what}", r.name);
            let now = match go(&s, &there) {
                Ok(now) => now,
                // A room that is a model has no ceiling to raise.
                Err(e) => {
                    eprintln!("{what}: {}", e.message);
                    continue;
                }
            };
            tried += 1;
            let mut say = |t: String| faults.push(format!("{what}: {t}"));
            let [added, gone, changed] = differ(&s, &now);
            if !added.is_empty() || !gone.is_empty() {
                say(format!("added {}; gone {}", names(&added), names(&gone)));
            }
            let group = r.light.first().map(|l| l.group.to_string()).unwrap_or_default();
            let others: Vec<Arc<Part>> = changed.iter().filter(|p| !(mine.contains(&p.id) || there.contains("\"name\"") && group_text(p) == group)).cloned().collect();
            if !others.is_empty() {
                let how = |p: &Arc<Part>| {
                    let q = now.design().parts.held(p.id).unwrap();
                    let faces = |p: &Part| p.meshes().map(|m| m.faces()).sum::<u32>();
                    format!("{} \"{}\" ({} to {} faces, {:.2} ft)", describe_part(p), group_text(p), faces(p), faces(q), off(p, q))
                };
                say(format!("changed {}", others.iter().map(how).collect::<Vec<_>>().join(", ")));
            }
            let apart: Vec<String> = gaps(&now).into_iter().filter(|k| !links.contains(k) || there.contains("\"name\"")).collect();
            if !apart.is_empty() {
                say(format!("came apart {apart:?}"));
            }
            let again = go(&now, &back).unwrap_or_else(|e| panic!("{what} and back: {}", e.message));
            let [added, gone, changed] = differ(&s, &again);
            // What isn't any room's own goes with the room it stands in, on the way back too: a room put into another takes things of it along.
            let far: Vec<Arc<Part>> = changed.into_iter().filter(|p| kept.contains(&p.id)).filter(|p| off(p, again.design().parts.held(p.id).unwrap()) > 2e-3 || group_text(p) != group_text(again.design().parts.held(p.id).unwrap())).collect();
            if !(added.is_empty() && gone.is_empty() && far.is_empty() && gaps(&again).is_empty()) {
                say(format!("put back: added {}; gone {}; elsewhere {}; gaps {:?}", names(&added), names(&gone), names(&far), gaps(&again)));
            }
        }
    }
    eprintln!("{file}: {tried} changes tried");
    assert!(tried >= 20, "only {tried} changes were tried");
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// The ship written and read again, its record too.
fn saved(s: &State) -> State {
    let file = save_soh(s.design(), FileVersion::Compressed).unwrap();
    let companion = bytes(s).unwrap().1;
    State::new(decode_design(&unpack_file(&file).unwrap().0).unwrap(), crate::companion::index::read_companion(&companion, &Default::default()).companion)
}

#[test]
#[ignore = "needs DRYDOCK_SAMPLES"]
fn a_change_to_one_of_normandys_rooms_leaves_the_others_alone() {
    one_room_at_a_time("Normandy.SoH", 8);
}

/// Every found room of the samples kept track of, as a room and then as a corridor where its walked space is one: none has outgrown its own
/// walked part, nor has one that was turned and moved since.
#[test]
#[ignore = "needs DRYDOCK_SAMPLES"]
fn no_room_of_an_untouched_ship_has_outgrown_its_walked_part() {
    let mut said = vec![];
    for file in ["Normandy", "AEC Starseeker", "Pelican", "AEC Draco", "Regalia", "Lancer", "Aether Starfinder (Basic)", "Aether Starfinder (Bulked)"] {
        for corridor in [false, true] {
            let s = ship(&format!("{file}.SoH"));
            let mut now = s.clone();
            for row in room_list(s.design(), s.companion()).unwrap() {
                let ids: Vec<String> = row.parts.iter().map(ToString::to_string).collect();
                match super::after(&now, edits_of(&format!(r#"[{{"op":"adoptRoom","args":[[{}],{{"corridor":{corridor}}}]}}]"#, ids.join(",")))) {
                    Ok(next) => now = next,
                    Err(e) => println!("{file}: {} stays found: {}", row.name, e.message),
                }
            }
            let all = rooms(&now);
            let began = std::time::Instant::now();
            let grown = |s: &State| all.iter().filter(|(k, _)| !crate::interior::theirs::outgrown_walked(s.design(), s.companion().rooms.as_ref().unwrap().rooms.get(k).unwrap()).unwrap().is_empty()).map(|x| x.1.name.to_string()).collect::<Vec<_>>();
            let out = grown(&now);
            println!("{file}, corridors {corridor}: {} rooms, {} outgrown {out:?}, asked in {:?}", all.len(), out.len(), began.elapsed());
            said.extend(out.into_iter().map(|n| format!("{file}: {n}")));
            for (k, r) in all.iter().take(6) {
                let turn = r#"[0.7986355100472928,-0.6018150231520483,0,3.1,0.6018150231520483,0.7986355100472928,0,-2.7,0,0,1,0.4,0,0,0,1]"#;
                if let Ok(turned) = super::after(&now, edits_of(&format!(r#"[{{"op":"moveRooms","args":[["{k}"],{turn}]}}]"#))) {
                    let r2 = turned.companion().rooms.as_ref().unwrap().rooms.get(k).unwrap().clone();
                    if !crate::interior::theirs::outgrown_walked(turned.design(), &r2).unwrap().is_empty() {
                        said.push(format!("{file}: {} once turned", r.name));
                    }
                }
            }
        }
    }
    assert!(said.is_empty(), "{said:#?}");
}
