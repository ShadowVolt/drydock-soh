// SPDX-License-Identifier: MIT
//! What a room does for the game: stations, seats, berths, pads, bays. Which parts a station needs together is
//! build/station_sets.rs's; which module and role, the Systems workspace's. Nothing here is suggested from a room's name.

use super::bays::launchers_for_door;
use super::contents::{owners, room_contents};
use super::extent::refuse;
use super::given::RoomRef;
use super::work::Work;
use super::working_place::{complete, stand_by_down, Furniture};
use crate::build::clearances::clearances_ft::OPERATOR_STAND_DISTANCE_FT;
use crate::build::crew_spots::{crew_spots, gravity_up_at, CrewSpotKind};
use crate::build::new_part::{add_part_of_type, NewPartOptions, OperatorOptions, PartGeometry};
use crate::build::rooms::group_text;
use crate::build::path_frames::col;
use crate::checks::geometry_checks::operator_loc;
use crate::checks::report::{is_ftl_drive, live};
use crate::checks::crew_reach::{close_enough_to_sit, StationFrame, SPAWN_RISE_FT};
use crate::companion::{Companion, LinkEnd, RoomLinkKind, RoomUse, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::*;
use crate::format::parts::{part_type_name, Part, PartBody, PartId};
use crate::geometry::state::flight_state;
use crate::geometry::voids::{void_containing, VoidKind};
use crate::given::TypeOrName;
use crate::js::json::Map;
use crate::js::map::JsMap;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::commands::{set_operator_place, set_part_settings};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_direction, apply_point, determinant3, identity, invert_affine, multiply, Mat4};
use crate::model::pads::read_pads;
use crate::model::settings::{setting_of, SettingValue, CHOICES};
use crate::planned::Makers;
use crate::wire::Value;
use crate::vec3::{add, add_scaled, box_of, cross, distance, dot, sub, unit_across, unit_div_or_x, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("addUse", |a, _| Ok(Arc::new(AddUse { room: a.typed(0, "addUse: room")?, spec: a.typed(1, "addUse: spec")? })));
    makers.own("attachUse", |a, _| Ok(Arc::new(AttachUse { part: a.id(0)?, to: a.typed_or_none(1, "attachUse: to")? })));
    makers.own("berthHere", |a, _| Ok(Arc::new(BerthHere { station: a.id(0)? })));
}

named! {
    pub enum UseKind {
        Station = "station",
        Screen = "screen",
        Seat = "seat",
        Berth = "berth",
        Post = "post",
        Pads = "pads",
        Parking = "parking",
        Launcher = "launcher",
        Storage = "storage",
        Runway = "runway",
        Hangar = "hangar",
    }
}
by_name!(UseKind);

#[derive(Clone)]
pub struct RoomDoes {
    pub kind: UseKind,
    pub parts: Vec<PartId>,
    pub name: String,
    /// What is wrong with it, in words.
    pub troubles: Vec<String>,
}

/// What a room does, in UseKind's order. Pod bays and the Spacecraft Parking Spot do nothing on a ship and are never listed.
pub fn room_uses(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Vec<RoomDoes>, SohError> {
    let mut out = vec![];
    for b in room_contents(d, c, key)? {
        let Some(p) = d.parts.held(b.part) else { continue };
        let Some(kind) = kind_of(p) else { continue };
        let name = c.names.get(&p.id).map(ToString::to_string).or_else(|| Some(group_text(p)).filter(|g| !g.is_empty())).unwrap_or_else(|| format!("{} {}", spaced(part_type_name(p.ty)), p.id));
        let mut troubles = vec![];
        if kind == UseKind::Seat {
            troubles.push(no_module_said(p.ty));
        }
        for s in crew_spots(d, Some(p.id))? {
            if void_containing(d, &[s.at[0], s.at[1], s.at[2] + 0.5], flight_state(), Some(&[VoidKind::Room]), None)?.is_none() {
                troubles.push("Its place is in no room, so nobody can get to it.".to_owned());
                break;
            }
        }
        out.push(RoomDoes { kind, parts: vec![p.id], name: name.clone(), troubles });
        if !read_pads(p).is_empty() {
            out.push(RoomDoes { kind: UseKind::Pads, parts: vec![p.id], name, troubles: vec![] });
        }
    }
    let Some(r) = c.rooms.as_ref().and_then(|e| e.rooms.get(key)) else { return Ok(out) };
    // What it holds is the low half of the byte; the high half says who may enter (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:11873, 11911-11944).
    let holds = usize::from(r.access & 0x0f);
    if holds > 0 {
        let name = CHOICES.iter().find(|x| x.0 == "hold").and_then(|x| x.1.get(holds)).map_or_else(|| format!("Hold access {holds}"), |s| (*s).to_owned());
        out.push(RoomDoes { kind: UseKind::Storage, parts: super::paths::walked_ids(r), name, troubles: vec![] });
    }
    // A way in from outside with the door a pilot opens from the cockpit makes it a hangar.
    for l in c.rooms.iter().flat_map(|e| e.links.values()).filter(|l| l.kind == RoomLinkKind::Entrance) {
        let here = l.ends.iter().any(|e| matches!(e, LinkEnd::Room { room, .. } if room == key));
        let remote = |id: &PartId| d.parts.held(*id).is_some_and(|p| setting_of(p, "door_remote_ship") == Some(&SettingValue::Bool(true)));
        if let Some(door) = l.part.filter(|id| here && remote(id)) {
            out.push(RoomDoes { kind: UseKind::Hangar, parts: vec![door], name: r.name.to_string(), troubles: vec![] });
        }
    }
    let shared: Vec<PartId> = out.iter().filter(|u| u.kind == UseKind::Launcher).flat_map(|u| u.parts.clone()).collect();
    if !shared.is_empty() {
        for p in d.parts.iter().filter(|p| p.ty == DOOR) {
            let behind = launchers_for_door(d, p.id)?;
            if behind.len() > 1 {
                for u in out.iter_mut().filter(|u| u.kind == UseKind::Launcher && behind.contains(&u.parts[0])) {
                    u.troubles.push(format!("Door {} is in the line of another launcher too, and the game opens it for only one.", p.id));
                }
            }
        }
    }
    let place = |k: UseKind| UseKind::ALL.iter().position(|x| *x == k);
    out.sort_by_key(|u| (place(u.kind), u.parts.first().copied()));
    Ok(out)
}

/// "GroundVehicleParkingSpot" as words.
pub(super) fn spaced(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_uppercase() && !out.is_empty() {
            out.push(' ');
        }
        out.push(if out.is_empty() { ch } else { ch.to_ascii_lowercase() });
    }
    out
}

/// What a part does for a room. A station with no module is a seat to the game.
/// Said of a station whose module the user has yet to pick.
const NO_MODULE: &str = "It has no module yet, so it runs none of the ship's equipment.";

/// Said of a station or console of type `ty` with no module. An engineer's tunes the engines all the same: the game asks only that
/// there is one (AuScReport::HasEngineerStation) and that somebody is at it (DaSentient::DoShipEngineTune), and its modules are FTL
/// drives, which a Spaceship has none of.
fn no_module_said(ty: u8) -> String {
    match ty {
        STATION_ENGINEER | CONSOLE_ENGINEER => "The engineer keeps the engines in tune from here. A module is an FTL drive; without one the ship can't go faster than light.".to_owned(),
        _ => format!("{NO_MODULE} The Systems workspace gives it one."),
    }
}

/// What the stations do that have no module to pick (part_module_system, checks/report.rs); None for any other type.
fn needs_no_module(ty: u8) -> Option<&'static str> {
    match ty {
        STATION_HELM | CONSOLE_HELM => Some("The pilot flies the ship from here. It needs no module."),
        STATION_NAVIGATOR | CONSOLE_NAVIGATOR => Some("The navigator sets the ship's course from here. It needs no module."),
        STATION_COMMAND | CONSOLE_COMMAND => Some("The captain or an officer commands the ship from here, and sees the displays of the other crewed stations. It needs no module."),
        // DaSentient::DoShipPowerRelayTune (OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:16950-17012, 24101-24106).
        STATION_POWER_RELAY | CONSOLE_POWER_RELAY => Some("Whoever works here connects ship systems that were cut off again, and turns shunts and overclocking off. It needs no module."),
        _ => None,
    }
}

fn kind_of(p: &Arc<Part>) -> Option<UseKind> {
    Some(match p.ty {
        ty if needs_no_module(ty).is_some() => UseKind::Station,
        STATION_COMMAND..=CONSOLE_TRANSPORTER => if matches!(setting_of(p, "module"), Some(SettingValue::Num(x)) if *x != 0.0) { UseKind::Station } else { UseKind::Seat },
        STATION_DESIGNER | TURRET => UseKind::Station,
        STATUS_ALERT..=PANEL_WEAPON | PANEL_CAPACITOR | STATUS_WORLD_MAP => UseKind::Screen,
        BERTH_CAPT..=BERTH_TROOP => UseKind::Berth,
        TROOP_POST | CITIZEN_POST | LIVESTOCK_POST => UseKind::Post,
        GROUND_VEHICLE_PARKING_SPOT | SPACE_VEHICLE_PARKING_SPOT | WATER_VEHICLE_PARKING_SPOT | ROCKET_PARKING_SPOT | VEHICLE_SPOT => UseKind::Parking,
        SPACE_VEHICLE_LAUNCHER => UseKind::Launcher,
        SPACE_VEHICLE_LANDING_SYSTEM => UseKind::Runway,
        _ => return None,
    })
}

bag! {
    /// Where someone sits or stands.
    pub struct UsePlace {
        needs { at: Vec3 = "at", facing: Vec3 = "facing", posture: String = "posture" }
    }
}

bag! {
    pub struct UseSpec {
        needs { kind: UseKind = "kind" }
        may {
            /// The part type, where the kind has several.
            ty: crate::given::TypeOrName = "type",
            at: Mat4 = "at",
            attach_to: PartId = "attachTo",
            place: UsePlace = "place",
            /// For a station: a desk under its screen, which it is attached to; a seat under the one who works there; and what it works, by its catalog number
            /// (working_place.rs).
            desk: Furniture = "desk",
            seat: Furniture = "seat",
            module: f64 = "module",
        }
    }
}

/// Adds what a room does: the few parts it needs, by the functions the other edits use.
#[derive(Clone)]
pub struct AddUse {
    pub room: RoomRef,
    pub spec: UseSpec,
}

/// Has a station, screen, seat or berth take its place from a part it stands on and move with it; None leaves it where it is.
#[derive(Clone)]
pub struct AttachUse {
    pub part: PartId,
    pub to: Option<PartId>,
}

/// Puts a berth on a station's operator place, within the 4 ft the game sits its crew member down at once
/// (checks/crew_reach.rs `close_enough_to_sit`). A choice the user makes for one station; nothing asks or suggests it.
#[derive(Clone)]
pub struct BerthHere {
    pub station: PartId,
}

impl Op for AddUse {
    fn label(&self) -> String {
        "Add to room".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let key = w.key(&self.room)?;
        let spec = &self.spec;
        match spec.kind {
            UseKind::Storage => return refuse("storage is the room's own access: set the room's access"),
            UseKind::Hangar => return refuse("a hangar needs a door ships come through: add an entrance with a hangar door"),
            UseKind::Pads => return refuse("pads belong to a transporter station: add the station, then give it its pads (set_station_pads)"),
            _ => {}
        }
        let ty = match (&spec.ty, spec.kind) {
            (Some(TypeOrName::Type(n)), _) => *n as u8,
            (Some(TypeOrName::Name(s)), _) => match PART_TYPES.iter().find(|x| x.0 == s) {
                Some(x) => x.1,
                None => return refuse(format!("there is no part type '{s}'")),
            },
            (None, UseKind::Launcher) => SPACE_VEHICLE_LAUNCHER,
            (None, UseKind::Runway) => SPACE_VEHICLE_LANDING_SYSTEM,
            (None, k) => return refuse(format!("say which: a {} is one of {}", k.name(), names_of(k))),
        };
        if !fits(ty, spec.kind) {
            return refuse(format!("a {} isn't a {}; it is one of {}", part_type_name(ty), spec.kind.name(), names_of(spec.kind)));
        }
        let place = spec.place.as_ref();
        let (at, facing, up) = match (&spec.at, place) {
            // +z the way it faces, +y its top.
            (Some(m), _) => (apply_point(m, &[0.0; 3]), apply_direction(m, &[0.0, 0.0, 1.0])?, Some(apply_direction(m, &[0.0, 1.0, 0.0])?)),
            (None, Some(p)) => {
                // Before the one who uses it, looking back at them; a berth, post or spot is the place itself.
                let ahead = unit_div_or_x(&p.facing);
                if matches!(spec.kind, UseKind::Station | UseKind::Seat | UseKind::Screen) {
                    (add_scaled(&p.at, &ahead, OPERATOR_STAND_DISTANCE_FT), ahead.map(|x| -x), None)
                } else {
                    (p.at, p.facing, None)
                }
            }
            (None, None) => return refuse("say where it goes: at, or the place of the one who uses it"),
        };
        let station = matches!(ty, STATION_COMMAND..=STATION_TRANSPORTER | STATION_DESIGNER);
        let mut settings = JsMap::new();
        let mut opts = NewPartOptions { group: Some(w.room(&key)?.name.to_string()), ..NewPartOptions::default() };
        if let Some(p) = place.filter(|_| station) {
            let names = CHOICES.iter().find(|x| x.0 == "posture").map_or(&[][..], |x| x.1);
            let Some(n) = names.iter().position(|n| *n == p.posture) else { return refuse(format!("the posture is one of {}, not '{}'", names.join(", "), p.posture)) };
            settings.set("posture".to_owned(), SettingValue::Num(n as f64));
            opts.operator = Some(OperatorOptions { at: Some(p.at), facing: Some(add_scaled(&p.at, &unit_div_or_x(&p.facing), crate::format::units::FEET_PER_METER)), ..OperatorOptions::default() });
        }
        // Tied to no room it would show no air at all, in the game too.
        if ty == STATUS_LIFE_SUPPORT {
            let own = super::paths::walked_ids(&*w.room(&key)?);
            if let Some(id) = own.into_iter().find(|id| w.design().parts.held(*id).is_some_and(|p| p.ty == ROOM_VOID)) {
                settings.set("assoc_part".to_owned(), SettingValue::Num(f64::from(id.0)));
            }
        }
        let geom = PartGeometry::AtFacing { at, facing, size: None, up };
        let (design, told) = add_part_of_type(w.design(), &TypeOrName::Type(f64::from(ty)), &geom, Some(&settings), &opts)?;
        let id = told.ids.as_ref().and_then(|i| i.added.first().copied());
        w.after(design, &told)?;
        let Some(id) = id else { return refuse("the part wasn't added") };
        // Said to be the room's, so it goes along wherever its middle is.
        let mut r = (*w.room(&key)?).clone();
        if !r.belongs.add.contains(&id) {
            r.belongs.add.push(id);
        }
        w.set_room(&key, r);
        if station && place.is_none() {
            stand_by_down(&mut w, &key, id, &facing)?;
        }
        if let Some(to) = spec.attach_to {
            attach(&mut w, &key, id, to)?;
        }
        complete(&mut w, &key, id, spec)?;
        if let Some(station) = only_station_for(w.design(), ty)? {
            let mut tie = JsMap::new();
            tie.set("assoc_part".to_owned(), SettingValue::Num(f64::from(station.0)));
            let (design, told) = set_part_settings(w.design(), id, &tie)?;
            w.after(design, &told)?;
        }
        if matches!(spec.kind, UseKind::Station) && w.design().parts.held(id).and_then(kind_of) == Some(UseKind::Seat) {
            w.note(no_module_said(ty));
        }
        if let Some(does) = needs_no_module(ty).filter(|_| matches!(spec.kind, UseKind::Station | UseKind::Seat)) {
            w.note(does);
        }
        match spec.kind {
            UseKind::Launcher => {
                w.note("Only the two fighters, the transport and the rocket can be launched.");
                for p in w.design().clone().parts.iter().filter(|p| p.ty == DOOR) {
                    if launchers_for_door(w.design(), p.id)?.len() > 1 {
                        w.note(format!("Door {} is in the line of another launcher too. Give this one a door of its own: the game opens a door for only one.", p.id));
                    }
                }
            }
            UseKind::Runway => w.note("A vehicle within 10 m of the runway's first 500 m is brought aboard at once, to a free spot of its kind. No door is needed."),
            _ => {}
        }
        Ok(w.finish(before))
    }
}

/// The one station a new service panel of type `ty` can serve, so it is tied as it is put in: for an FTL drive, of the engineer
/// stations and consoles those with a drive, where any has one; for a weapon, a fire control station or console. None where there
/// is none or more than one, and for a part that is no such panel. The page offers the same ones (belongs.ts).
fn only_station_for(d: &Design, ty: u8) -> Result<Option<PartId>, SohError> {
    let kinds = match ty {
        PANEL_FTL_DRIVE => [STATION_ENGINEER, CONSOLE_ENGINEER],
        PANEL_WEAPON => [STATION_FIRE_CONTROL, CONSOLE_FIRE_CONTROL],
        _ => return Ok(None),
    };
    let mut all = vec![];
    let mut driving = vec![];
    for p in live(d).filter(|p| kinds.contains(&p.ty)) {
        all.push(p.id);
        if is_ftl_drive(p)? {
            driving.push(p.id);
        }
    }
    let fitting = if driving.is_empty() { all } else { driving };
    Ok(match fitting[..] {
        [one] => Some(one),
        _ => None,
    })
}

/// Whether a part type is right for a kind; a seat is a station that has yet to get its module.
fn fits(ty: u8, kind: UseKind) -> bool {
    match kind {
        UseKind::Station | UseKind::Seat => matches!(ty, STATION_COMMAND..=CONSOLE_TRANSPORTER | STATION_DESIGNER),
        UseKind::Screen => matches!(ty, STATUS_ALERT..=PANEL_WEAPON | PANEL_CAPACITOR | STATUS_WORLD_MAP),
        UseKind::Berth => matches!(ty, BERTH_CAPT..=BERTH_TROOP),
        UseKind::Post => matches!(ty, TROOP_POST | CITIZEN_POST | LIVESTOCK_POST),
        // A Vehicle Spot needs a vehicle chosen: that is a setting, after.
        UseKind::Parking => matches!(ty, GROUND_VEHICLE_PARKING_SPOT | SPACE_VEHICLE_PARKING_SPOT | WATER_VEHICLE_PARKING_SPOT | ROCKET_PARKING_SPOT | VEHICLE_SPOT),
        UseKind::Launcher => ty == SPACE_VEHICLE_LAUNCHER,
        UseKind::Runway => ty == SPACE_VEHICLE_LANDING_SYSTEM,
        UseKind::Pads | UseKind::Storage | UseKind::Hangar => false,
    }
}

fn names_of(kind: UseKind) -> String {
    PART_TYPES.iter().filter(|x| fits(x.1, kind)).map(|x| x.0).collect::<Vec<_>>().join(", ")
}

impl Op for AttachUse {
    fn label(&self) -> String {
        "Attach".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let Some(p) = w.design().parts.held(self.part) else { return refuse(format!("there is no part {} in this ship", self.part)) };
        if !matches!(kind_of(p), Some(UseKind::Station | UseKind::Seat | UseKind::Screen | UseKind::Berth)) {
            return refuse(format!("part {} is no station, screen, seat or berth", self.part));
        }
        let Some((key, _)) = owners(w.design(), w.companion())?.get(&self.part).cloned() else { return refuse(format!("part {} is in no room Drydock keeps track of", self.part)) };
        match self.to {
            Some(to) => attach(&mut w, &key, self.part, to)?,
            None => w.change_rooms(|e| {
                for (k, r) in e.rooms.clone().iter().filter(|(_, r)| r.uses.iter().any(|u| u.part == self.part)) {
                    let mut r = (**r).clone();
                    r.uses.retain(|u| u.part != self.part);
                    e.rooms.insert(k.clone(), Arc::new(r));
                }
            }),
        }
        Ok(w.finish(before))
    }
}

pub(super) fn attach(w: &mut Work, key: &Text, part: PartId, to: PartId) -> Result<(), SohError> {
    if part == to {
        return refuse("a part can't be attached to itself");
    }
    // One attached to this one, however many steps on, would go round for ever.
    let rooms = w.rooms();
    let host = |id: PartId| rooms.rooms.values().flat_map(|r| &r.uses).find(|u| u.part == id).map(|u| u.to);
    let mut at = Some(to);
    while let Some(id) = at {
        if id == part {
            return refuse(format!("part {to} takes its own place from part {part}"));
        }
        at = host(id);
    }
    let place = |id: PartId| -> Result<Mat4, SohError> {
        match w.design().parts.held(id).and_then(shape_of).and_then(|m| frame_by(m, corner_of(m)?)) {
            Some(f) => Ok(f),
            None => refuse(format!("part {id} has no shape to take a place from")),
        }
    };
    let link = RoomUse { part, to, at: multiply(&invert_affine(&place(to)?)?, &place(part)?) };
    w.change_rooms(|e| {
        for (k, r) in e.rooms.clone().iter().filter(|(k, r)| *k == key || r.uses.iter().any(|u| u.part == part)) {
            let mut r = (**r).clone();
            r.uses.retain(|u| u.part != part);
            if k == key {
                r.uses.push(link.clone());
            }
            e.rooms.insert(k.clone(), Arc::new(r));
        }
    });
    Ok(())
}

impl Op for BerthHere {
    fn label(&self) -> String {
        "Add Berth".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let Some(p) = w.design().parts.held(self.station).cloned() else { return refuse(format!("there is no part {} in this ship", self.station)) };
        let ty = match p.ty {
            STATION_COMMAND | CONSOLE_COMMAND => BERTH_OFFICER,
            STATION_ENGINEER..=STATION_TRANSPORTER | CONSOLE_ENGINEER..=CONSOLE_TRANSPORTER => BERTH_CREW,
            TURRET => BERTH_TROOP,
            _ => return refuse(format!("part {} is no station crew take", p.id)),
        };
        let spots = crew_spots(w.design(), Some(p.id))?;
        let Some(spot) = spots.iter().find(|s| s.kind != CrewSpotKind::Patient) else { return refuse(format!("part {} has no place for an operator", p.id)) };
        // Flat on the floor of the operator's place, its head the way they look.
        let up = unit_div_or_x(&gravity_up_at(w.design(), &spot.at)?);
        let geom = PartGeometry::AtFacing { at: spot.at, facing: up, size: None, up: Some(spot.facing) };
        let opts = NewPartOptions { group: Some(group_text(&p)).filter(|g| !g.is_empty()), ..NewPartOptions::default() };
        let (design, told) = add_part_of_type(w.design(), &TypeOrName::Type(f64::from(ty)), &geom, None, &opts)?;
        let id = told.ids.as_ref().and_then(|i| i.added.first().copied());
        w.after(design, &told)?;
        let frame = StationFrame { origin: spot.at, up };
        let near = id.and_then(|id| crate::checks::geometry_checks::screen_center(w.design().parts.held(id)?)).is_some_and(|c| close_enough_to_sit(&frame, &add_scaled(&c, &up, SPAWN_RISE_FT)));
        if !near {
            return refuse("the berth came out too far from the station for its crew member to sit down at once");
        }
        if let (Some(id), Some((key, _))) = (id, owners(w.design(), w.companion())?.get(&p.id).cloned()) {
            let mut r = (*w.room(&key)?).clone();
            r.belongs.add.push(id);
            w.set_room(&key, r);
            attach(&mut w, &key, id, p.id)?;
        }
        Ok(w.finish(before))
    }
}

// ------------------------------------------------------------------ a place taken from another part

fn shape_of(p: &Arc<Part>) -> Option<&Arc<Mesh>> {
    match &p.body {
        PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => Some(mesh),
        PartBody::State(s) => s.meshes.iter().find(|m| m.mesh.faces() > 0).map(|m| &m.mesh),
        _ => None,
    }
    .filter(|m| m.faces() > 0)
}

/// The triangle and the side of it that tell which way a shape is turned: the largest triangle, its longest side, the first of equals.
/// Both stay the same ones as the shape moves and turns.
fn corner_of(m: &Mesh) -> Option<(u32, usize)> {
    let mut best: Option<(f64, u32)> = None;
    let pos = m.shape.pos.view();
    for (i, t) in pos.tris().enumerate() {
        let n = cross(&sub(t[1], t[0]), &sub(t[2], t[0]));
        let area = dot(&n, &n);
        if area > 1e-12 && best.is_none_or(|b| area > b.0 * (1.0 + 1e-6)) {
            best = Some((area, i as u32));
        }
    }
    let t = best?.1;
    let [a, b, c] = pos.tri(t);
    let long = [distance(a, b), distance(b, c), distance(c, a)];
    Some((t, (0..3).fold(0, |k, i| if long[i] > long[k] * (1.0 + 1e-6) { i } else { k })))
}

/// A frame at the middle of a shape's corners, turned as one of its triangles is.
fn frame_by(m: &Mesh, (t, side): (u32, usize)) -> Option<Mat4> {
    let pos = m.shape.pos.view();
    if t as usize * 3 + 2 >= m.corners_len() {
        return None;
    }
    let tri = pos.tri(t);
    let z = unit_div_or_x(&cross(&sub(tri[1], tri[0]), &sub(tri[2], tri[0])));
    let along = sub(tri[(side + 1) % 3], tri[side]);
    let x = if dot(&along, &along) > 1e-12 { unit_div_or_x(&along) } else { unit_across(&z) };
    let y = cross(&z, &x);
    let n = m.corners_len() as f64;
    let o = pos.iter().fold([0.0; 3], |o: Vec3, p| std::array::from_fn(|k| o[k] + p[k] / n));
    Some([x[0], y[0], z[0], o[0], x[1], y[1], z[1], o[1], x[2], y[2], z[2], o[2], 0.0, 0.0, 0.0, 1.0])
}

/// How a shape is turned against what it was, corner by corner: the turn in the nearest map that takes one to the other (its polar
/// decomposition), so one only stretched isn't turned at all, though its sides lean another way. By a triangle of it where there is
/// no such map, as for one turned inside out.
fn turn_between(was: &Mesh, now: &Mesh, from: &Mat4, to: &Mat4) -> Result<Mat4, SohError> {
    let middle = |m: &Mesh| m.shape.pos.view().iter().fold([0.0; 3], |o: Vec3, p| std::array::from_fn(|k| o[k] + p[k] / m.corners_len() as f64));
    let (a, b) = (middle(was), middle(now));
    let (mut c, mut h) = (identity(), identity());
    for k in 0..3 {
        (c[k * 5], h[k * 5]) = (0.0, 0.0);
    }
    let mut put = |p: &Vec3, q: &Vec3, by: f64| {
        for i in 0..3 {
            for j in 0..3 {
                c[i * 4 + j] += by * p[i] * p[j];
                h[i * 4 + j] += by * q[i] * p[j];
            }
        }
    };
    let mut size = 0.0;
    for (p, q) in was.shape.pos.view().iter().zip(now.shape.pos.view().iter()) {
        let (p, q) = (sub(p, &a), sub(q, &b));
        size += dot(&p, &p);
        put(&p, &q, 1.0);
    }
    // A flat shape says nothing of the way it faces but by its face.
    let flat = |c: &Mat4| determinant3(c) < 1e-9 * (size / 3.0) * (size / 3.0) * (size / 3.0);
    if was.shape.pos.view().tris().all(|t| dot(&sub(t[0], &a), &col(from, 2)).abs() < 1e-6 * size.sqrt()) {
        put(&col(from, 2), &col(to, 2), size);
    }
    let by_side = multiply(to, &invert_affine(from)?);
    let by_side = [by_side[0], by_side[1], by_side[2], 0.0, by_side[4], by_side[5], by_side[6], 0.0, by_side[8], by_side[9], by_side[10], 0.0, 0.0, 0.0, 0.0, 1.0];
    if flat(&c) {
        return Ok(by_side);
    }
    let mut r = multiply(&h, &invert_affine(&c)?);
    if !determinant3(&r).is_finite() || determinant3(&r) <= 1e-9 {
        return Ok(by_side);
    }
    // Halfway to its own inverse turned over, until it is a turn.
    for _ in 0..60 {
        let v = invert_affine(&r)?;
        let mut most: f64 = 0.0;
        let mut next = r;
        for i in 0..3 {
            for j in 0..3 {
                next[i * 4 + j] = (r[i * 4 + j] + v[j * 4 + i]) / 2.0;
                most = most.max((next[i * 4 + j] - r[i * 4 + j]).abs());
            }
        }
        r = next;
        if most < 1e-15 {
            break;
        }
    }
    Ok(r)
}

/// The place on a shape's surface nearest a point, as a triangle and the shares of its corners.
fn nearest(m: &Mesh, p: &Vec3) -> Option<(u32, Vec3)> {
    let mut best: Option<(f64, u32, Vec3)> = None;
    for (i, t) in m.shape.pos.view().tris().enumerate() {
        let (u, v, w) = (sub(t[1], t[0]), sub(t[2], t[0]), sub(p, t[0]));
        let (a, b, c, d, e) = (dot(&u, &u), dot(&u, &v), dot(&v, &v), dot(&w, &u), dot(&w, &v));
        let k = a * c - b * b;
        if k <= 1e-12 {
            continue;
        }
        // Off the triangle, held to it: near enough to say which part of the shape the point goes with.
        let (s, r) = (((c * d - b * e) / k).max(0.0), ((a * e - b * d) / k).max(0.0));
        let over = (s + r).max(1.0);
        let share = [1.0 - (s + r) / over, s / over, r / over];
        let far = distance(p, &std::array::from_fn(|j| t[0][j] * share[0] + t[1][j] * share[1] + t[2][j] * share[2]));
        if best.is_none_or(|b| far < b.0) {
            best = Some((far, i as u32, share));
        }
    }
    best.map(|b| (b.1, b.2))
}

fn at_share(m: &Mesh, (t, share): (u32, Vec3)) -> Vec3 {
    let tri = m.shape.pos.view().tri(t);
    std::array::from_fn(|j| tri[0][j] * share[0] + tri[1][j] * share[1] + tri[2][j] * share[2])
}

/// Where a place beside a shape is once the shape is of other triangles: as far off the nearest of its faces that looks the way the one beside it did.
fn facing_place(was: &Mesh, now: &Mesh, p: &Vec3) -> Option<Vec3> {
    let on = nearest(was, p)?;
    let look = |m: &Mesh, t: u32| {
        let q = m.shape.pos.view().tri(t);
        unit_div_or_x(&cross(&sub(q[1], q[0]), &sub(q[2], q[0])))
    };
    let (foot, way) = (at_share(was, on), look(was, on.0));
    let mut alike = MeshBuilder::new(0, 0);
    for f in (0..now.faces()).filter(|f| now.tris(*f).next().is_some_and(|t| dot(&look(now, t), &way) > 0.9)) {
        alike.copy_face(now, f);
    }
    let alike = alike.finish(None);
    let there = at_share(&alike, nearest(&alike, &foot)?);
    Some(std::array::from_fn(|k| p[k] + there[k] - foot[k]))
}

/// Puts everything attached to these parts back in its place, after they moved, turned or were reshaped; `before` is the ship before that.
/// A part only moved or turned gives the recorded place, with no drift; one reshaped takes what is attached along with the
/// nearest place on its surface, but whoever works at a station stays at the height over the floor they had, and so does a berth on
/// their place. One the user moved by itself has its new place recorded.
pub fn follow_uses(w: &mut Work, before: &Arc<Design>, moved: &[PartId]) -> Result<(), SohError> {
    let mut todo: Vec<(Text, RoomUse)> = w.rooms().rooms.iter().flat_map(|(k, r)| r.uses.iter().map(|u| (k.clone(), u.clone()))).collect();
    let mut went = moved.to_vec();
    // The stations that went up or down with a host of another shape, and what puts the people at them back on the floor.
    let mut stood: Vec<(PartId, Vec3)> = vec![];
    // From hosts outward, so that a screen on a console on a plinth goes by both.
    while let Some(i) = todo.iter().position(|(_, u)| (went.contains(&u.to) || went.contains(&u.part)) && !todo.iter().any(|(_, o)| o.part == u.to)).or_else(|| (!todo.is_empty()).then_some(0)) {
        let (key, u) = todo.remove(i);
        let shapes = |d: &Arc<Design>, id: PartId| d.parts.held(id).and_then(shape_of).cloned();
        let (Some(was), Some(host), Some(own)) = (shapes(before, u.to), shapes(w.design(), u.to), shapes(w.design(), u.part)) else { continue };
        if !went.contains(&u.to) && !went.contains(&u.part) {
            continue;
        }
        let (Some(turn), Some(mine)) = (corner_of(&was), corner_of(&own)) else { continue };
        let (Some(from), Some(to), Some(at)) = (frame_by(&was, turn), frame_by(&host, turn), frame_by(&own, mine)) else { continue };
        let there = if went.contains(&u.to) && !went.contains(&u.part) {
            let local = |m: &Mesh, f: &Mat4| -> Result<Vec<Vec3>, SohError> {
                let inv = invert_affine(f)?;
                Ok(m.shape.pos.view().iter().map(|p| apply_point(&inv, p)).collect())
            };
            let same = was.corners_len() == host.corners_len();
            let size = box_of(was.shape.pos.view().iter()).map_or(1.0, |b| distance(&b.min, &b.max)).max(1.0);
            let kept = same && local(&was, &from)?.iter().zip(&local(&host, &to)?).all(|(a, b)| distance(a, b) < 1e-9 * size + 1e-7);
            // Where it was on the part, by the ship: the record says the same without the rounding, unless the part has been cut into other
            // triangles since it was attached.
            let Some(old) = shapes(before, u.part).and_then(|m| frame_by(&m, mine)) else { continue };
            let by_ship = multiply(&invert_affine(&from)?, &old);
            let at_it = if by_ship.iter().zip(&u.at).all(|(a, b)| (a - b).abs() < 1e-6) { u.at } else { by_ship };
            let mut place = multiply(&to, &at_it);
            let o = [old[3], old[7], old[11]];
            if !same {
                // Of other triangles than before: it stands off the nearest face that looks the same way as far as it did.
                let Some(p) = facing_place(&was, &host, &o) else { continue };
                place = old;
                (0..3).for_each(|k| place[k * 4 + 3] = p[k]);
            } else if !kept {
                if let Some(on) = nearest(&was, &o) {
                    // Off the surface as far as before, turned as the whole shape is: a stretch turns nothing.
                    let turn = turn_between(&was, &host, &from, &to)?;
                    let off = super::extent::turned(&turn, &sub(&o, &at_share(&was, on)));
                    let p = at_share(&host, on);
                    place = multiply(&turn, &old);
                    (0..3).for_each(|k| place[k * 4 + 3] = p[k] + off[k]);
                }
            }
            let to_floor = stood.iter().find(|x| x.0 == u.to).map(|x| x.1).filter(|_| w.design().parts.held(u.part).is_some_and(|p| (BERTH_CAPT..=BERTH_TROOP).contains(&p.ty)));
            if let Some(s) = to_floor {
                (0..3).for_each(|k| place[k * 4 + 3] += s[k]);
            }
            let by = multiply(&place, &invert_affine(&at)?);
            let operator = |w: &Work| -> Result<Option<Vec3>, SohError> {
                match w.design().parts.held(u.part) {
                    Some(p) if matches!(p.ty, STATION_COMMAND..=STATION_TRANSPORTER | STATION_DESIGNER) => operator_loc(p),
                    _ => Ok(None),
                }
            };
            let was_at = operator(w)?;
            w.move_parts(&[u.part], &by)?;
            went.push(u.part);
            if let (false, Some(a), Some(b)) = (kept, was_at, operator(w)?) {
                // As far up or down as the host's own foot went, and no farther.
                let up = col(&w.room(&key)?.frame, 2);
                let foot = |m: &Mesh| m.shape.pos.view().iter().map(|p| dot(p, &up)).fold(f64::INFINITY, f64::min);
                let back = foot(&host) - foot(&was) - dot(&sub(&b, &a), &up);
                if back.abs() > 1e-9 {
                    let s = up.map(|x| x * back);
                    let mut to = Map::new();
                    to.insert("at".to_owned(), Value::List(add(&b, &s).map(Value::Num).to_vec()));
                    let (d, told) = set_operator_place(w.design(), u.part, &Value::Obj(to), &gravity_up_at, &|ty| part_type_name(ty).to_owned())?;
                    w.after(d, &told)?;
                    stood.push((u.part, s));
                }
            }
            if kept && to_floor.is_none() { continue } else { place }
        } else {
            at
        };
        // The record keeps the place it has now, by the host as it is now.
        let Some(host_now) = corner_of(&host).and_then(|c| frame_by(&host, c)) else { continue };
        let now = RoomUse { at: multiply(&invert_affine(&host_now)?, &there), ..u.clone() };
        // Moved together, it reads as it was: left alone, so that nothing changes by a rounding.
        if now.at.iter().zip(&u.at).all(|(a, b)| (a - b).abs() < 1e-7) {
            continue;
        }
        let mut r = (*w.room(&key)?).clone();
        r.uses.iter_mut().filter(|x| x.part == u.part).for_each(|x| *x = now.clone());
        w.set_room(&key, r);
    }
    Ok(())
}
