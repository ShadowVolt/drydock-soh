// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The design's Old Plan, as AuScParts::OldPlan finds it, and what the game takes from it. Drydock never builds an Old
//! Plan part; it reads one in a design that has it and follows the game's rules for it.
//!
//! Drydock models the plan unexpanded, as the scene server holds it. The game client (the scene client, which runs the
//! in-game designer) registers the plan expander at start-up (OldShip::RegisterPlanExpander, OpenShoresMain@5972fc2
//! src/app/clients/scene/main.cpp:43), and AuScParts::operator<< expands a plan on every read except a load from the
//! design cache (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:825-826; OpenShoresMain@5972fc2
//! src/lib/client/core/auapp.cpp:2574-2579). Where the plan's design parses and converts, ExpandPlan adds generated
//! hull, room and door parts and marks the plan expanded (OpenShoresMain@5972fc2
//! src/lib/data/designs/auscparts.cpp:27932-27964; OpenShoresMain@5972fc2 src/lib/oldship/convert/oldshipsimple.cpp:180-224).
//! Those parts are never saved (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:750-760), so the file doesn't
//! hold them, and Drydock doesn't build them. Its unexpanded view stands in for the client's:
//! - the room light and sunlit lists were written from the converted design's own RoomLight and RoomIsSunlit
//!   (OpenShoresMain@5972fc2 src/lib/oldship/convert/oldshipsimple.cpp:41-52), so reading them gives what the client's
//!   generated room meshes give;
//! - skipping the no-hull error gives what the client's generated hulls give.
//!
//! Known limits:
//! - the client's expansion of the plan (its generated hull, rooms and doors, and the rendered old ship) is not built;
//! - the plan's own memory (AuScOldPlan::MemoryUsage, OpenShoresMain@5972fc2
//!   src/lib/data/designs/auscparts.cpp:28341-28352: the class, the ship bytes, the door entries, the parsed design and
//!   the walk model) isn't counted; checks/memory.rs counts only its icon quad.
//!
//! Not modeled: the plan's walk model (AuOldPlanModel, OpenShoresMain@5972fc2 src/lib/data/designs/auoldplanmodel.cpp),
//! which answers the game's room lookups by location while the plan's design parses (AuScParts::RoomVoidContainingLoc,
//! OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5995-6022), the ladder rules for planned designs (:7238,
//! :7290, :7344) and the game table vote (:5757-5767). Drydock's room, route and table checks on such a design stay
//! its own.

use crate::format::binary::Reader;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::old_plan::{flat_hull_volume, moved_old_plan_record, parse_old_ship, read_old_plan_record, OldPlanRecord, OldRoom};
use crate::format::part_types::OLD_PLAN;
use crate::format::parts::{Part, PartBody};
use crate::model::body_common::describe_part;
use crate::model::change::NoteWarning;
use crate::model::index::is_omitted;
use crate::model::mat4::Mat4;
use crate::planned::Makers;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// An Old Plan part as the game holds it after reading. It borrows from the design.
pub struct OldPlan<'a> {
    pub part: &'a Arc<Part>,
    pub record: OldPlanRecord<'a>,
    /// The rooms of the old design it carries; None when the game can't parse it, so it has no design and no model.
    pub rooms: Option<&'a [OldRoom]>,
    /// AuScOldPlan::HullVolume: for a compact plan whose design parses, FlatHullVolume of that design, which
    /// GuardHullVolume puts in place of the stored figure on every read (OpenShoresMain@5972fc2
    /// src/lib/data/designs/auscparts.cpp:28200-28205); otherwise the stored figure.
    pub hull_volume: u32,
}

/// What a part list keeps of its Old Plan (format/parts.rs ListMemo): the part's place and what its old design comes to.
pub struct FoundPlan {
    place: u32,
    rooms: Option<Box<[OldRoom]>>,
    hull_volume: u32,
}

#[derive(Clone)]
pub struct PlanRoomLightResult {
    pub light: f64,
    pub sunlit: bool,
}

/// The plan record of an Old Plan part (its suffix after the quad); None when it can't be read.
pub fn old_plan_record(p: &Arc<Part>) -> Result<Option<OldPlanRecord<'_>>, SohError> {
    match &p.body {
        PartBody::Quad { suffix, .. } if p.ty == OLD_PLAN => guarded(|| read_old_plan_record(&mut Reader::new(suffix)).map(Some), None),
        _ => Ok(None),
    }
}

/// Refuses to turn, scale or mirror an Old Plan part: the game places the old ship in it by a shift alone (AuScOldPlan::m_Offset; the
/// expander's one Translate, OpenShoresMain@063e763 src/lib/oldship/convert/oldshipsimple.cpp:190-194).
pub fn plans_only_shift<'a>(parts: impl IntoIterator<Item = &'a Arc<Part>>, m: &Mat4) -> Result<(), SohError> {
    let shift = (0..3).all(|i| (0..3).all(|j| (m[4 * i + j] - if i == j { 1.0 } else { 0.0 }).abs() <= 1e-9));
    match parts.into_iter().find(|p| !shift && p.ty == OLD_PLAN) {
        Some(p) => Err(SohError::new(format!(
            "nothing was changed: {} holds a whole ship from the old designer, and the game can't turn, resize or mirror that ship. It can only be moved",
            describe_part(p)
        ))),
        None => Ok(()),
    }
}

/// An Old Plan part, its icon moved already, with its old ship moved by `m` too, as the whole ship moves. Any other part as it is.
pub fn plan_carried(p: Part, m: &Mat4) -> Result<Part, SohError> {
    let PartBody::Quad { mesh, suffix } = &p.body else { return Ok(p) };
    if p.ty != OLD_PLAN {
        return Ok(p);
    }
    let moved = moved_old_plan_record(suffix, &[m[3], m[7], m[11]]).map_err(|e| SohError::new(format!("{} can't be moved: {}", describe_part(&p), e.message)))?;
    Ok(p.with_body(PartBody::Quad { mesh: mesh.clone(), suffix: moved.into() }))
}

/// Says that the old ship of an Old Plan part stays, when the part was moved without the rest of the ship. The game never reads the icon's
/// place (MakeSimple puts it at the origin, OpenShoresMain@063e763 src/lib/oldship/convert/oldshipsimple.cpp:68), and the ship's doors
/// and stations stand where the old rooms are, so nothing else may change.
pub fn plan_stays(p: &Part) -> NoteWarning {
    NoteWarning {
        note: format!("{} is only the icon of the old ship it holds: that ship stays where it is. To move it, move every part of the ship together.", describe_part(p)),
        short: "The old ship stays where it is: only its icon moved.".to_owned(),
        parts: None,
    }
}

fn find_plan(d: &Arc<Design>) -> Result<Option<FoundPlan>, SohError> {
    for (i, p) in d.parts.iter().enumerate().filter(|(_, p)| p.ty == OLD_PLAN && !is_omitted(p)) {
        if d.parts.place_of(p.id) != Some(i as u32) {
            continue;
        }
        let Some(record) = old_plan_record(p)?.filter(|r| !r.looks_only) else { continue };
        let rooms = parse_old_ship(record.ship);
        let hull_volume = match &rooms {
            Some(r) if record.compact => flat_hull_volume(r),
            _ => record.hull_volume,
        };
        return Ok(Some(FoundPlan { place: i as u32, rooms: rooms.map(Vec::into_boxed_slice), hull_volume }));
    }
    Ok(None)
}

/// AuScParts::OldPlan (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:27966-27974): the first held Old Plan part
/// that isn't omitted and isn't for looks only, or None. The game walks its QHash, whose order Qt seeds per process; Drydock
/// takes the first in the file. A looks-only plan (LooksPlan) has no design without the plan expander
/// (AuScOldPlan::ParsePlan, :28209-28214), so it changes nothing here.
pub fn old_plan_of(d: &Arc<Design>) -> Result<Option<OldPlan<'_>>, SohError> {
    let memo = &d.parts.memo().old_plan;
    let found = match memo.get() {
        Some(f) => f,
        None => {
            let f = find_plan(d)?;
            memo.get_or_init(|| f)
        }
    };
    let Some(f) = found else { return Ok(None) };
    let Some(part) = d.parts.get(f.place as usize) else { return Ok(None) };
    Ok(old_plan_record(part)?.map(|record| OldPlan { part, record, rooms: f.rooms.as_deref(), hull_volume: f.hull_volume }))
}

/// A compact plan, taken as unexpanded, as the scene server holds it (see the file's head): the one whose figures stand in
/// for the hulls and rooms, and in Drydock for the client's generated ones. AuScParts::HullVolume (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.cpp:5254-5256), RoomLight and RoomIsSunlit (:6049-6075) and the report's no-hull check
/// (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1410-1411) ask for it.
pub fn compact_old_plan(d: &Arc<Design>) -> Result<Option<OldPlan<'_>>, SohError> {
    Ok(old_plan_of(d)?.filter(|p| p.record.compact))
}

/// INTLIGHT_Bright (OpenShoresMain@5972fc2 src/lib/util/audef.h:428-434), the light AuScOldPlan::RoomLight gives a room it
/// doesn't list.
const INTLIGHT_BRIGHT: f64 = 1.0;

/// A room's light and whether it is sunlit under a compact plan: AuScParts::RoomLight and RoomIsSunlit
/// (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:6049-6075) look the name up in the plan's room names
/// (RoomIndexOfName, :28276-28279; an empty name is no room) and read its byte (AuScOldPlan::RoomLight and RoomIsSunlit,
/// :28281-28289): Bright and not sunlit for a name the plan doesn't list. None without a compact plan, when the Room parts
/// decide.
pub fn plan_room_light(d: &Arc<Design>, name: &str) -> Result<Option<PlanRoomLightResult>, SohError> {
    let Some(plan) = compact_old_plan(d)? else { return Ok(None) };
    let r = &plan.record;
    let is_it = |n: &Option<crate::format::binary::QStr>| n.as_deref().unwrap_or(&[]).iter().copied().eq(name.encode_utf16());
    let at = if name.is_empty() { None } else { r.room_names.iter().position(is_it) };
    let byte = |list: Option<&[u8]>| at.and_then(|i| list?.get(i).copied());
    Ok(Some(PlanRoomLightResult { light: byte(r.room_light).map_or(INTLIGHT_BRIGHT, f64::from), sunlit: byte(r.room_sunlit).is_some_and(|b| b != 0) }))
}

/// Whether the game's room lookups go through the plan's walk model: a plan whose design parses always has one
/// (AuScOldPlan::ParsePlan builds it, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:28215-28226;
/// AuOldPlanModel::Build never fails, OpenShoresMain@5972fc2 src/lib/data/designs/auoldplanmodel.cpp:10-57). Then
/// RoomVoidContainingLoc finds only plan rooms (ids from 0xF000) or none, and RoomVoidGravityUp gives (0, 0, 1) for either
/// (:6024-6035, 5995-6009).
pub fn plan_answers_room_lookups(d: &Arc<Design>) -> Result<bool, SohError> {
    Ok(old_plan_of(d)?.is_some_and(|p| p.rooms.is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::binary::Writer;
    use crate::model::edit::{run, Budget, Cx, Edit, State};
    use crate::model::op_table::Side;
    use crate::model::testing::{design, fields, listed, made, said, wrote};
    use crate::vec3::Vec3;

    const OFFSET: Vec3 = [10.0, -4.0, 25.5];
    const BOXES: [Vec3; 4] = [[-30.0, -20.0, -5.0], [30.0, 20.0, 5.0], [-31.0, -21.0, -6.0], [31.0, 21.0, 6.0]];

    /// A record of this version as AuScOldPlan::operator>> writes it, with lists before and after the figures.
    fn record(ver: u8, compact: bool) -> Vec<u8> {
        wrote(|w: &mut Writer| {
            w.u8(ver);
            w.u32(3);
            w.raw(&[1, 2, 3]);
            w.point(&OFFSET);
            w.u32(1);
            w.i32(9);
            w.u16(4);
            w.u32(1);
            w.qstring(Some(&[65, 66]));
            w.u32(1);
            w.u8(7);
            if ver >= 2 {
                w.u8(compact.into());
                w.u32(5000);
                BOXES.iter().for_each(|p| w.point(p));
                w.u32(1);
                w.u8(1);
                w.u32(u32::MAX);
            }
            if ver >= 3 {
                w.u8(0);
            }
        })
    }
    fn ship(ver: u8, compact: bool) -> State {
        let icon = made(7, OLD_PLAN, &record(ver, compact));
        let hull = Arc::new(Part { id: crate::format::parts::PartId(8), ..listed(crate::format::part_types::MESH, 0x11, &[]) });
        State::alone(design(vec![icon, hull]))
    }
    fn after(s: &State, op: &str) -> Result<(State, Vec<NoteWarning>), SohError> {
        let v = crate::js::json::parse(op).unwrap();
        run(&Edit::read(v, Side::Design, &mut Budget::default())?, s, &mut Cx::default()).map(|d| (d.state, d.told.warnings))
    }
    fn plan(s: &State) -> &[u8] {
        fields(s.design().parts.held(crate::format::parts::PartId(7)).unwrap())
    }

    #[test]
    fn a_whole_ship_moved_takes_its_old_ship_along() {
        for (ver, compact) in [(1, false), (2, true), (3, true), (3, false)] {
            let s = ship(ver, compact);
            for op in [r#"{"op":"transformParts","args":[[8,7],[1,0,0,2,0,1,0,0,0,0,1,-3,0,0,0,1]]}"#, r#"{"op":"transformDesign","args":[[1,0,0,2,0,1,0,0,0,0,1,-3,0,0,0,1]]}"#] {
                let (now, warned) = after(&s, op).unwrap();
                assert!(warned.is_empty());
                let r = read_old_plan_record(&mut Reader::new(plan(&now))).unwrap();
                assert_eq!(r.offset, [8.0, -4.0, 28.5], "a place in the ship plus the offset is the old design's: {op}");
                let by = if compact { [2.0, 0.0, -3.0] } else { [0.0; 3] };
                let want = if ver >= 2 { BOXES.map(|p| std::array::from_fn(|k| p[k] + by[k])) } else { [[0.0; 3]; 4] };
                assert_eq!([r.hull_min, r.hull_max, r.model_min, r.model_max], want, "version {ver}");
                // And back again, to the byte: nothing else of the record changes.
                let back = after(&now, r#"{"op":"transformDesign","args":[[1,0,0,-2,0,1,0,0,0,0,1,3,0,0,0,1]]}"#).unwrap().0;
                assert!(plan(&back) == plan(&s));
            }
        }
    }

    #[test]
    fn the_icon_moved_alone_leaves_its_old_ship_and_says_so() {
        let s = ship(3, true);
        let (now, warned) = after(&s, r#"{"op":"transformParts","args":[[7],[1,0,0,2,0,1,0,0,0,0,1,0,0,0,0,1]]}"#).unwrap();
        assert!(plan(&now) == plan(&s) && !now.same(&s));
        assert_eq!(warned.iter().map(|w| &w.short[..]).collect::<Vec<_>>(), ["The old ship stays where it is: only its icon moved."]);
    }

    #[test]
    fn an_old_plan_is_never_turned_scaled_or_mirrored() {
        let s = ship(3, true);
        for m in ["0,-1,0,0,1,0,0,0,0,0,1,0,0,0,0,1", "2,0,0,0,0,2,0,0,0,0,2,0,0,0,0,1", "-1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1"] {
            for op in [format!(r#"{{"op":"transformParts","args":[[7],[{m}]]}}"#), format!(r#"{{"op":"transformParts","args":[[8,7],[{m}]]}}"#), format!(r#"{{"op":"transformDesign","args":[[{m}]]}}"#), format!(r#"{{"op":"duplicatePart","args":[7,[{m}]]}}"#)] {
                let why = said(after(&s, &op).map(|_| ()));
                assert!(why.contains("part 7 (OldPlan, type 94) holds a whole ship from the old designer"), "{op}: {why}");
            }
            assert!(after(&s, &format!(r#"{{"op":"transformParts","args":[[8],[{m}]]}}"#)).is_ok());
        }
        let why = said(after(&s, r#"{"op":"scaleShip","args":[2]}"#).map(|_| ()));
        assert!(why.contains("holds a whole ship"), "{why}");
    }
}
