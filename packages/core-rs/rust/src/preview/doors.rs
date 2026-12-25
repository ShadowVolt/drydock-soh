// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The doors of a running ship: what state each is in, what opens and closes it, and who may.
//! A door is there or not, at once; the leaf's way is only a picture, which the page draws (the client's AnimateRenderStates,
//! OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:17515-17600: one stored state every 50 ms).

use super::body::Body;
use super::given::Ms;
use super::lifts::{call_lift, lifts_of};
use super::motion::set_at_rest;
use super::ship::Ship;
use super::states::ShipStates;
use crate::checks::report::{door_facts_and_lifts, live};
use crate::companion::{IdMap, Text};
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::{DOOR, ROOM_VOID};
use crate::format::parts::{Part, PartId, StateId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::rasterise::state_mesh;
use crate::geometry::state::{stored_state, DOOR_CLOSED, DOOR_LOCKED_CLOSED, DOOR_LOCKED_OPEN, DOOR_OPEN, DOOR_STUCK_OPEN};
use crate::geometry::voids::tie_of;
use crate::model::mat4::{apply_point, invert_affine, Mat4};
use crate::model::state_parts::{decode_door, is_decor_access, DoorBody, DOOR_AUTOMATIC, DOOR_DECOR_AUTOMATIC};
use crate::vec3::{box_of, distance2_to_segment, Vec3};
use std::sync::Arc;

/// AuScDoor::StuckClosed (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:4535-4553).
const DOOR_STUCK_CLOSED: StateId = StateId(11);
/// AuScDoor::DOORBIT_InitLocked (:4528-4533).
const DOORBIT_INIT_LOCKED: u8 = 0x01;
/// How near a way passes a switch to open an automatic door: 2 m (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:7426).
const OPENS_WITHIN_FT: f64 = FEET_PER_METER * 2.0;
/// A door closes by itself once more than 5 whole seconds have gone since it opened, so after 6 (`ElapsedSec() <= 5`, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:12496, :12517).
const CLOSES_AFTER_S: Ms = 5;
/// Somebody this near a switch in plan, and with it between their feet and this far over their middle, keeps the door open (:12531).
const KEEPS_OPEN_FT: f64 = 5.0;
const KEEPS_OPEN_UP_FT: f64 = 4.0;

/// AuScDoorState (OpenShoresMain@063e763 src/lib/data/designs/auscreporthelpers.h:30-240).
#[derive(Clone, PartialEq, Debug)]
pub struct Door {
    /// AuScDoor::STATES: closed, open, stuck or locked either way (geometry/state.rs has the names).
    pub state: StateId,
    /// IsHullDoor: a hull door, a hull lift door or a launcher's.
    pub hull: bool,
    /// The room voids tied to its Open state (AuScParts::IsOpenDoorVoid, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:8730-8738): who stands in one keeps it from closing.
    pub doorway: Arc<[PartId]>,
    pub decor: bool,
    /// Set never to open by itself (access Standard).
    pub manual: bool,
    /// The lift it opens on.
    pub lift: Option<PartId>,
    /// The lift's stop it stands at; empty for no lift door.
    pub stop: Text,
    /// m_OpLoc1 and m_OpLoc2 as DoorOpLocs gives them: where a switch isn't stored, the place the game puts it.
    pub switches: [Vec3; 2],
    /// m_DoorOpenTimes: when it was last opened by passing or by hand. A lift's arrival sets none.
    pub opened: Option<Ms>,
}

/// Someone aboard, as doors and lifts look at them. The player now, the crew too in stage 2.
#[derive(Clone, Debug)]
pub struct Aboard {
    pub at: Mat4,
    /// The body's middle over its feet.
    pub middle_over_feet: f32,
    /// ShipRoomId: the void or lift they are in.
    pub room: Option<PartId>,
    /// KeepsAutomaticDoorsOpen: false when seated (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:9271-9277).
    pub keeps_doors_open: bool,
}

impl Aboard {
    /// A body aboard as doors and lifts see it. `b.around` must be fresh.
    pub fn of(b: &Body) -> Aboard {
        Aboard { at: b.at, middle_over_feet: b.middle_over_feet(), room: b.room(), keeps_doors_open: !b.pose.is_locked() }
    }

    /// Puts the body where a lift took it: stopped, at rest, its surroundings to be asked anew (ForcePosStop, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:9429-9435, and
    /// InvalidateEnvironment; OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:17312-17319). Whether it was taken along.
    pub fn carry(&self, b: &mut Body, now: Ms) -> bool {
        if self.at == b.at {
            return false;
        }
        b.at = self.at;
        b.moved = now;
        set_at_rest(b);
        b.stale = true;
        true
    }
}

/// What came of pressing a door's button. The page has the words.
#[derive(Clone, PartialEq, Debug)]
pub enum Pressed {
    Opened,
    Closed,
    Unjammed,
    /// CloseDoor found somebody in a void tied to the door's Open state: it stays open and the game says nothing.
    HeldOpen,
    Lift(super::lifts::Called),
    /// "The door is locked." Not met while the user is the commander (the owner's O2).
    Locked,
    WillNotOpen,
    WillNotClose,
    NoSuchDoor,
}

/// Every door's record as the ship is made, before `close_all` (AuScParts::DoorStates, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7177-7242). A door whose bytes don't decode has none.
pub fn doors_of(copy: &Arc<Design>) -> Result<IdMap<Door>, SohError> {
    let lifts = lifts_of(copy)?;
    // IsOpenDoorVoid compares the tied state itself: Open and no other.
    let doorways: Vec<(PartId, PartId)> = live(copy).filter(|p| p.ty == ROOM_VOID).map(|p| (p, tie_of(p))).filter(|(_, tie)| tie.1 == DOOR_OPEN).map(|(p, tie)| (tie.0, p.id)).collect();
    let facts: IdMap<_> = door_facts_and_lifts(copy)?.into_iter().map(|(f, lift)| (f.part, (f, lift))).collect();
    let mut out = IdMap::new();
    for p in live(copy).filter(|p| p.ty == DOOR) {
        let Some(body) = guarded(|| decode_door(p).map(Some), None)? else { continue };
        let decor = is_decor_access(body.access);
        let (hull, launcher, lift) = facts.get(&p.id).map_or((false, false, None), |(f, lift)| (f.hull, f.launcher, *lift));
        let hull = hull || launcher;
        // DoorStopName: the stop that has this door, which another door of the same name may have taken.
        let stop = lift.and_then(|id| lifts.iter().find(|l| l.id == id)?.stops.iter().find(|s| s.door == Some(p.id)));
        let mut door = Door {
            state: stored_state(p)?.unwrap_or(DOOR_CLOSED),
            hull,
            doorway: doorways.iter().filter(|(door, _)| *door == p.id).map(|(_, room)| *room).collect(),
            decor,
            manual: if decor { body.access != DOOR_DECOR_AUTOMATIC } else { !hull && lift.is_none() && body.access != DOOR_AUTOMATIC },
            lift,
            stop: stop.map_or_else(|| "".into(), |s| s.name.clone()),
            switches: switches_of(p, body),
            opened: None,
        };
        door.set_lock(body.door_bits & DOORBIT_INIT_LOCKED != 0);
        out.insert(p.id, door);
    }
    Ok(out)
}

/// AuScDoor::DoorOpLocs, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12075-12104: with neither set, both are in the middle of the box round the closed leaf; one unset beside
/// one set is at the origin.
pub(crate) fn switches_of(p: &Part, body: &DoorBody) -> [Vec3; 2] {
    let set = body.switches.map(|s| s.unwrap_or([0.0; 3]));
    if set != [[0.0; 3]; 2] {
        return set;
    }
    let closed = state_mesh(p, DOOR_CLOSED).and_then(|m| box_of(m.shape.pos.view().iter()));
    closed.map_or(set, |b| [[0, 1, 2].map(|k| (b.min[k] + b.max[k]) / 2.0); 2])
}

impl Door {
    /// OpenShoresMain@063e763 src/lib/data/designs/auscreporthelpers.cpp:120-123.
    pub fn is_open(&self) -> bool {
        matches!(self.state, DOOR_OPEN | DOOR_STUCK_OPEN | DOOR_LOCKED_OPEN)
    }
    /// :125-128. Not the opposite of `is_open`: the states on the way are neither.
    pub fn is_closed(&self) -> bool {
        matches!(self.state, DOOR_CLOSED | DOOR_STUCK_CLOSED | DOOR_LOCKED_CLOSED)
    }
    /// :80-83
    pub fn is_jammed(&self) -> bool {
        matches!(self.state, DOOR_STUCK_OPEN | DOOR_STUCK_CLOSED)
    }
    /// :85-88
    pub fn is_locked(&self) -> bool {
        matches!(self.state, DOOR_LOCKED_CLOSED | DOOR_LOCKED_OPEN)
    }
    /// :75-78. A locked door still closes itself while it is open.
    pub fn is_automatic(&self) -> bool {
        !self.hull && self.lift.is_none() && !self.manual && (self.is_open() || !self.is_locked())
    }
    /// AuScDoorState::Open. A locked door opens too, and stays locked.
    pub fn open(&mut self) {
        self.state = match self.state {
            DOOR_CLOSED | DOOR_STUCK_CLOSED | DOOR_STUCK_OPEN => DOOR_OPEN,
            DOOR_LOCKED_CLOSED => DOOR_LOCKED_OPEN,
            s => s,
        };
    }
    /// AuScDoorState::Close.
    pub fn close(&mut self) {
        self.state = match self.state {
            DOOR_OPEN | DOOR_STUCK_OPEN | DOOR_STUCK_CLOSED => DOOR_CLOSED,
            DOOR_LOCKED_OPEN => DOOR_LOCKED_CLOSED,
            s => s,
        };
    }
    /// :90-118; whether anything changed.
    pub fn set_lock(&mut self, locked: bool) -> bool {
        let to = match (locked, self.state) {
            (true, DOOR_CLOSED) => DOOR_LOCKED_CLOSED,
            (true, DOOR_OPEN) => DOOR_LOCKED_OPEN,
            (false, DOOR_LOCKED_CLOSED) => DOOR_CLOSED,
            (false, DOOR_LOCKED_OPEN) => DOOR_OPEN,
            _ => return false,
        };
        self.state = to;
        true
    }

    /// Whether somebody stands in its doorway (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2043-2061).
    pub(super) fn is_held(&self, people: &[Aboard]) -> bool {
        people.iter().any(|a| a.keeps_doors_open && a.room.is_some_and(|r| self.doorway.contains(&r)))
    }

    /// Whether more than this many whole seconds have gone since it opened (AuTime::ElapsedSec cuts the rest off, OpenShoresMain@063e763 src/lib/util/autime.h:323, :557-560).
    fn open_over(&self, seconds: Ms, now: Ms) -> Option<bool> {
        self.opened.map(|t| now.saturating_sub(t) / 1000 > seconds)
    }
}

/// Opens every automatic door a move passes within 2 m of either switch of, whatever is between (AuDoorStateHash::OpenAutomaticDoors,
/// OpenShoresMain@063e763 src/lib/data/designs/auscreporthelpers.cpp:724-750; called first of all by DaSc::IsPathBlocked, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:7421-7437, so a ladder or a pose tested by a path opens
/// doors as well). Not for somebody seated.
pub fn open_automatic(s: &mut ShipStates, from: &Vec3, to: &Vec3, now: Ms) {
    let near = |at: &Vec3| distance2_to_segment(at, from, to) <= OPENS_WITHIN_FT * OPENS_WITHIN_FT;
    for door in s.doors.values_mut() {
        if door.is_automatic() && !door.is_open() && !door.is_jammed() && door.switches.iter().any(near) {
            door.open();
            door.opened = Some(now);
            s.changes += 1;
        }
    }
}

/// Each of the ship's seconds: closes the automatic doors that nobody is near (DaSc::CloseAutomaticDoors, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:12460-12550). One with no time of its
/// opening closes at once; the time goes when any other door closes 5 s after it (`close_door`), so a door may stay open for 5 s or for 6.
pub fn close_automatic(ship: &mut Ship, people: &[Aboard], now: Ms) -> Result<(), SohError> {
    let around: Vec<(Mat4, f64)> = people.iter().filter(|a| a.keeps_doors_open).map(|a| Ok((invert_affine(&a.at)?, f64::from(a.middle_over_feet)))).collect::<Result<_, SohError>>()?;
    let stands_by = |switch: &Vec3| {
        around.iter().any(|(into, feet)| {
            let [x, y, z] = apply_point(into, switch);
            z > -feet && z < KEEPS_OPEN_UP_FT && x * x + y * y < KEEPS_OPEN_FT * KEEPS_OPEN_FT
        })
    };
    let due = |d: &Door| d.is_automatic() && d.is_open() && !d.is_jammed() && d.open_over(CLOSES_AFTER_S, now) != Some(false) && !d.switches.iter().any(stands_by);
    let closing: Vec<PartId> = ship.states.doors.iter().filter(|(_, d)| due(d)).map(|(id, _)| *id).collect();
    for id in closing {
        close_door(ship, id, people, now);
    }
    Ok(())
}

/// DaSc::CloseDoor, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2038-2078: not while somebody is in a room void tied to the door's Open state. Whether it is let close.
pub fn close_door(ship: &mut Ship, door: PartId, people: &[Aboard], now: Ms) -> bool {
    if ship.states.doors.get(&door).is_some_and(|d| d.is_open() && d.is_held(people)) {
        return false;
    }
    if let Some(d) = ship.states.doors.get_mut(&door).filter(|d| !d.is_closed()) {
        d.close();
        d.opened = None;
        ship.states.changes += 1;
    }
    // "Remove door open times that have expired": of every door, and after 5 s, where closing asks for 6.
    ship.states.doors.values_mut().filter(|d| d.open_over(4, now) == Some(true)).for_each(|d| d.opened = None);
    true
}

/// The button of a door: a jammed one comes free, an open one closes, a lift's calls the lift, any other opens
/// (DaSc::ToggleDoorState, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:19021-19097, OpenDoor, :8448-8474). `people` is changed when the lift takes them along.
///
/// CanOpenDoor (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:19095-19119) always says yes to the ship's commander, aboard or beside it, so it isn't asked.
pub fn press_door(ship: &mut Ship, door: PartId, people: &mut [Aboard], now: Ms) -> Result<Pressed, SohError> {
    let Some(d) = ship.states.doors.get_mut(&door) else { return Ok(Pressed::NoSuchDoor) };
    if d.is_jammed() {
        // UnjamDoor, OpenShoresMain@063e763 src/lib/data/designs/auscreporthelpers.cpp:538-556: each way it ends as it stood.
        if d.is_open() {
            d.open();
        } else {
            d.close();
        }
        ship.states.changes += 1;
        return Ok(Pressed::Unjammed);
    }
    if d.is_open() {
        return Ok(if close_door(ship, door, people, now) { Pressed::Closed } else { Pressed::HeldOpen });
    }
    if let Some(lift) = d.lift {
        let stop = d.stop.clone();
        return Ok(Pressed::Lift(call_lift(ship, lift, &stop, people, now)?));
    }
    d.open();
    d.opened = Some(now);
    ship.states.changes += 1;
    Ok(if d.is_open() { Pressed::Opened } else { Pressed::WillNotOpen })
}

/// The lock beside it (DaSc::ToggleDoorLock, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:16929-16990): whether it is locked now. None when the door's state takes no lock (jammed), or for no door.
pub fn press_lock(ship: &mut Ship, door: PartId) -> Result<Option<bool>, SohError> {
    let Some(d) = ship.states.doors.get_mut(&door) else { return Ok(None) };
    let to = !d.is_locked();
    Ok(d.set_lock(to).then(|| {
        ship.states.changes += 1;
        to
    }))
}
