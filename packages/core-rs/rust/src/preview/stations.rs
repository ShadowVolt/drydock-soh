// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The user at a station, a turret's among them: sitting down, getting up, and what is before them. E does both. STATIONS.md has the decisions.
//!
//! `before` and `after` stand round the player's tick, `may_turn` in it, and `picture` makes what a frame has. **What the user does reaches the ship by three ways,** and the pointer's mode is the page's to know:
//! - a click on the panel, which only a free cursor makes, and a key of the panel, which only one that isn't free lets through: `Hands::panel`, once a step, to the panel they sit at (`work`);
//! - the helm's held keys and the mouse as a stick: `Hands::steer`, heard anew in every tick at the helm alone. Nothing is remembered here: with the cursor free the page sends none, and what was held lapses in
//!   `helm::lapse`;
//! - the wishes of one who walks: turning the head and the body, the suit's light and the like go on in a seat; `before` takes away what the game doesn't let through there.

use super::asks::Asks;
use super::around::refresh;
use super::body::{Body, In, Pose};
use super::camera::{turned_x, turned_z, Camera};
use super::crew::mind::Order;
use super::crew::places::{Turns, Work};
use super::fight::{manned, Manned, Who};
use super::duty::work_of;
use super::given::{Ms, PLAYER_TICK_MS};
use super::gunners;
use super::helm::{self, Steer};
use super::orders::at_globe;
use super::panels::fire::first_bay;
use super::panels::lower::{readings, Reading};
use super::panels::marks::Mark;
use super::panels::{Desk, Hand, Kind, Painted};
use super::motion::{move_by, set_going, Moved, World};
use super::player::set_pose;
use super::prompts::Said;
use super::run::Run;
use super::ship::Ship;
use super::turning::{place, rotation};
use super::vessel::Vessel;
use super::wish::{Does, Held, KeySet, Wish};
use super::works::Pilot;
use crate::checks::geometry_checks::{operator_loc, screen_center};
use crate::checks::report::live;
use crate::checks::turret_fire::Pose as Aim;
use crate::companion::IdMap;
use crate::figure::bones::{turned_in_seat, Posed};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{CAMERA, CONSOLE_COMMAND, CONSOLE_TRANSPORTER, TURRET};
use crate::format::parts::PartId;
use crate::geometry::rasterise::part_faces;
use crate::model::mat4::{apply_point, translation, Mat4};
use crate::render::game_models::{game_models_with, ModelKind};
use crate::render::pane::Screen;
use crate::vec3::{distance, Vec3};
use std::borrow::Cow;
use std::f64::consts::PI;
use std::sync::Arc;

/// Whether the stations work, and with them the ship's second and its flight. Turned off, E at a station says that it can't be used, the ship's second leaves the power alone, nothing flies and the crew only sit; then
/// "stations", "power" and "air" belong into `run::NOT_YET` and TEXT.preview.notYet.
pub const OPEN: bool = true;

/// What the user does at a station in a step of the page, beside their wishes: those are for one who walks, and are recorded.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Hands {
    pub steer: Steer,
    /// What the command seat they sit in is to become (`become_station`).
    pub becomes: Option<Kind>,
    /// The trigger of a turret, held: `fight::tick` hears it in every tick. Fire control's is a control of its panel.
    pub fire: bool,
    pub panel: Hand,
}

/// Where the user sits.
#[derive(Clone, PartialEq, Debug)]
pub struct Seat {
    pub station: PartId,
    /// What it shows, and works as: its own kind, or what a command seat has become. None for a turret and for what has no panel.
    pub kind: Option<Kind>,
    /// The station whose health its keys and clicks go by (ControlSysId): its own, or for a command seat that has become another what that one works, the bay's or the FTL drive's. None: they always go.
    controls: Option<PartId>,
    /// The panel's corners in the ship's frame, lower left, lower right, upper right, upper left as one sees it: what a pointer's ray meets. None without a panel to click, as at a command seat.
    pub panel: Option<[Vec3; 4]>,
}

/// Farther than this from a seat nobody was who pressed E at it: a lift took them along in the same tick. The reach itself, 3 ft to the side, 3 up and 6 down, is asked before (`Asks::station`).
const REACH_FT: f64 = 8.0;
/// A body in a seat is at the seat's own place. Farther off than this, a lift has carried it away.
const IN_SEAT_FT: f64 = 0.01;

/// EnterConsole (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:16073-16186): the crew member there gets up (KickAIStationOccupant), the body goes to the operator's place, still, in the
/// station's pose, and its surroundings are asked anew. Nothing on the way there is asked: a door that closes just then, or a lift that leaves, stops nobody who had the seat in reach. The designer's
/// station and the game table can't be used, and say so.
pub fn sit(run: &mut Run, station: PartId) -> Result<(), SohError> {
    let ty = run.own.asks.station_type(station);
    let Some(s) = run.own.crew.places.station(station).cloned().filter(|_| ty.is_some_and(works)) else {
        run.said.push(not_yet(station));
        return Ok(());
    };
    let kind = ty.and_then(Kind::of);
    if run.you.body.parent != In::Ship || distance(&place(&run.you.body.at), &s.near) > REACH_FT {
        return Ok(());
    }
    let panel = match kind {
        None | Some(Kind::Command) => None,
        Some(_) => panel_of(&run.own.copy.design, station)?,
    };
    let Run { own: Vessel { asks, ship, outside, crew, .. }, you, now, .. } = run;
    let mut w = World { ask: &*asks, ship, outside, now: *now, others: Default::default() };
    for p in crew.people.iter_mut().filter(|p| p.wants.seat == Some(station)) {
        p.wants.seat = None;
        rise(&mut w, &mut p.body, p.wants.left_handed)?;
        // WakeUp, OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:17093-17117.
        while matches!(p.wants.now(), Some(Order::Nap)) && p.wants.next().is_some() {
            p.wants.done(w.now);
        }
        p.wants.soon();
    }
    let b = &mut you.body;
    set_pose(b, s.pose, w.now);
    in_place(b, s.taken_by(&b.of), w.now);
    (ship.user_at, ship.user_as) = (Some(station), None);
    run.seat = Some(Seat { station, kind, controls: Some(station), panel });
    Ok(())
}

/// What a command seat can become, in the order of the game's buttons (EnumViewControls, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:4685-4709).
pub const CHAIR: [Kind; 7] = [Kind::Command, Kind::Engineer, Kind::FireControl, Kind::Helm, Kind::Navigation, Kind::Sensors, Kind::Shields];

named! {
    /// Why a command seat can't become it now.
    pub enum Cannot {
        /// The seat is shot to pieces: it stays what it is, and can't go back either.
        Wrecked = "wrecked",
        NoStation = "noStation",
        NoBay = "noBay",
        /// Nobody sits at a station of the kind.
        NoCrew = "noCrew",
    }
}

/// The user sits in a command seat, whatever it shows now.
fn in_command_seat(run: &Run) -> Option<PartId> {
    let id = run.own.ship.user_at?;
    run.own.asks.station_type(id).and_then(Kind::of).filter(|k| *k == Kind::Command).map(|_| id)
}

/// What keeps the command seat they sit in from becoming `kind` (CI_ConsoleCommand to CI_ConsoleWeapon, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:7077-7388): one of the crew has to
/// sit at such a station, and the seat to be whole. Neither power nor what the station is there for is asked, but for a weapon bay. The user counts as the ship's officer, and nobody's enemy.
fn cannot(run: &Run, seat: PartId, kind: Kind) -> Option<Cannot> {
    let Vessel { ship, crew, .. } = &run.own;
    if !ship.works.station_works(seat) {
        return Some(Cannot::Wrecked);
    }
    if kind == Kind::Command || ship.user_as == Some(kind) {
        return None;
    }
    let work = work_of(kind);
    if !crew.places.stations.iter().any(|s| s.work == work) {
        return Some(Cannot::NoStation);
    }
    if kind == Kind::FireControl && first_bay(ship).is_none() {
        return Some(Cannot::NoBay);
    }
    let manned = crew.people.iter().filter_map(|p| crew.places.station(p.wants.seat?)).any(|s| s.work == work);
    (!manned).then_some(Cannot::NoCrew)
}

/// SitAtConsole from a command seat to another kind of station, or back: the same seat, turned as it is, with the other panel. **The crew member there stays and leaves the work alone** (`duty::user_at`); a pilot has
/// the helm again as soon as the seat isn't the helm any longer (`who_has_the_helm`). Nothing is asked again later: it stays what it is when they get up there. Nothing happens to what can't be had, or for
/// one who sits elsewhere.
pub fn become_station(run: &mut Run, kind: Kind) -> Result<(), SohError> {
    let Some(station) = in_command_seat(run).filter(|_| CHAIR.contains(&kind)) else { return Ok(()) };
    if run.seat.as_ref().is_none_or(|s| s.kind == Some(kind)) || cannot(run, station, kind).is_some() {
        return Ok(());
    }
    let ship = &mut run.own.ship;
    let controls = match kind {
        Kind::Command => Some(station),
        Kind::Engineer | Kind::Helm => ship.works.of.warp.or(ship.works.of.wormhole),
        Kind::FireControl => first_bay(ship),
        _ => None,
    };
    ship.user_as = Some(kind).filter(|k| *k != Kind::Command);
    // A remote camera is the command station's, and goes with it.
    run.panels.left(station);
    let panel = if kind == Kind::Command { None } else { panel_of(&run.own.copy.design, station)? };
    run.seat = Some(Seat { station, kind: Some(kind), controls, panel });
    Ok(())
}

/// Whether what they do at the seat's panel gets through: not where what it controls is shot to pieces (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:4998-5004).
fn answers(ship: &Ship, seat: &Seat) -> bool {
    seat.controls.is_none_or(|id| ship.works.station_works(id))
}

/// ForcePosStop: put there, still and at rest.
fn in_place(b: &mut Body, at: Mat4, now: Ms) {
    b.at = at;
    b.toward = rotation(&b.at);
    b.velocity = [0.0; 3];
    b.at_rest = true;
    b.blocked = false;
    b.moved = now;
    b.stale = true;
}

/// CI_EnterExit at a station (daperson.cpp:5719-5740): they stand up beside it, and don't walk on by themselves.
pub fn stand(run: &mut Run) -> Result<(), SohError> {
    let left_handed = run.choices.body.left_handed;
    let Run { own: Vessel { asks, ship, outside, .. }, you, now, .. } = run;
    let mut w = World { ask: &*asks, ship, outside, now: *now, others: Default::default() };
    rise(&mut w, &mut you.body, left_handed)?;
    you.will.keep_going = false;
    ship.user_as = None;
    if let Some(station) = ship.user_at.take() {
        run.panels.left(station);
    }
    run.seat = None;
    Ok(())
}

/// ExitConsole, OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:2104-2156: up on the spot, or beside the seat on their own side, on the other, before it or behind it. Where all of these are
/// blocked they stand in the seat.
fn rise(w: &mut World<'_>, b: &mut Body, left_handed: bool) -> Result<(), SohError> {
    refresh(w.ask, w.ship, w.outside, b)?;
    let sat = f64::from(b.middle_over_feet());
    set_pose(b, Pose::Stand, w.now);
    let up = f64::from(b.middle_over_feet()) - sat;
    let side = if left_handed { -2.0 } else { 2.0 };
    for by in [[0.0, 0.0, up], [side, 0.0, up], [-side, 0.0, up], [0.0, 2.0, up], [0.0, -2.0, up]] {
        if !matches!(move_by(w, b, &by)?, Moved::Blocked { .. }) {
            break;
        }
    }
    set_going(b, w.now);
    b.stale = true;
    Ok(())
}

/// The panel's corners: a station's own four (AuScScreen::ScreenQuad, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:14907-14911), a console's upper display as render/game_models.rs places it
/// (EnumControlPanels, OpenShoresMain@063e763 src/lib/atom/parts/dpconsole.cpp:628-664), a command console's among them, which has one once it has become another station. None for a face that isn't a quad, or is none.
pub fn panel_of(d: &Arc<Design>, station: PartId) -> Result<Option<[Vec3; 4]>, SohError> {
    let Some(p) = d.parts.held(station) else { return Ok(None) };
    let corners = if (CONSOLE_COMMAND..=CONSOLE_TRANSPORTER).contains(&p.ty) {
        let models = game_models_with(d, true)?;
        let display = models.placed.iter().filter(|x| x.part == station).map(|x| (x, &models.meshes[x.mesh])).find(|x| x.1.kind == ModelKind::LargeDisplay);
        // Its two triangles are lower left, upper left, upper right, and upper right, lower right, lower left.
        display.map(|(x, m)| [0, 4, 2, 1].map(|i: usize| apply_point(&x.at, &m.tris[i])))
    } else {
        part_faces(p).filter(|m| m.faces() > 0 && m.kind(0) == 2).and_then(|m| {
            // Vertices 0 to 3 go up the left edge and down the right one: the first triangle's first two, then the second's.
            let mut tris = m.shape.pos.view().tris_of(m.tris(0));
            let ([a, b, _], [c, e, _]) = (tris.next()?, tris.next()?);
            Some([*a, *e, *c, *b])
        })
    };
    // Lower left at upper right is a screen that isn't there (OpenShoresMain@063e763 src/lib/atom/parts/dpscshield.cpp:143).
    Ok(corners.filter(|[ll, _, ur, _]| ll != ur))
}

/// What the eye is at that isn't the body's own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Through {
    Turret(PartId),
    Camera(PartId),
}

/// The camera that a command seat has on, for one who sits at it.
fn camera_on(run: &Run) -> Option<PartId> {
    run.seat.as_ref().and_then(|s| run.panels.camera(s.station, s.kind?))
}

/// The eye of one who looks through something else than their own: a turret's sight, or a camera that a command seat has on. None: their own.
fn other_eye(run: &Run) -> Result<Option<(Through, Camera)>, SohError> {
    let Some(s) = &run.seat else { return Ok(None) };
    let b = &run.you.body;
    // A camera that isn't there anymore shows nothing, and they see with their own eyes.
    if let Some((id, at)) = camera_on(run).and_then(|id| Some((id, screen_center(run.own.copy.design.parts.held(id)?)?))) {
        return Ok(Some((Through::Camera(id), remote_eye(&at, b))));
    }
    if is_turret(run, s.station) {
        return Ok(gunners::sight(&run.own.copy.design, s.station, &gunners::pose_of(b))?.map(|c| (Through::Turret(s.station), c)));
    }
    Ok(None)
}

/// A remote camera stands at its part's middle and is turned as the one who looks through it: their heading in the ship, not the part's, and their head's tilt (SetupCamera, OpenShoresMain@063e763
/// src/lib/atom/entities/actors/dacreature.cpp:3355-3374). `near` is half of the 3 ft it is given, as `Camera` has it.
fn remote_eye(at: &Vec3, b: &Body) -> Camera {
    let level = turned_z(&translation(at), rotation(&b.at)[2]);
    Camera { at: turned_x(&level, PI / 2.0 + f64::from(b.head)), near: 1.5 }
}

/// Before the player's tick: what of a wish goes through for one who sits (EnumControlInputs, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:4445-4604). E gets them up. **A panel's operator can't
/// walk, jump, crouch or lie down** and has only E to leave by. **A gunner has every key,** since a turret has no console: walking does nothing in the seat, but to crouch, sit down or lie down takes
/// them out of it where they are. Through a remote camera no door is worked.
pub fn before<'w>(run: &mut Run, wish: &'w Wish) -> Result<Cow<'w, Wish>, SohError> {
    let Some(station) = run.own.ship.user_at else { return Ok(Cow::Borrowed(wish)) };
    let (console, camera) = (!is_turret(run, station), camera_on(run).is_some());
    if wish.does.contains(&Does::Use) {
        stand(run)?;
    }
    Ok(Cow::Owned(seated(wish, console, camera)))
}

fn seated(wish: &Wish, console: bool, camera: bool) -> Wish {
    let goes = |d: &&Does| match d {
        Does::Use => false,
        Does::ProneOrStand | Does::SitOrStand | Does::KeepGoing => !console,
        Does::Door(_) | Does::Lock(_) => !camera,
        _ => true,
    };
    Wish { held: if console { Held::default() } else { wish.held }, does: wish.does.iter().filter(goes).cloned().collect(), ..wish.clone() }
}

/// Whether one can tilt the head and turn, for `player::turn_and_look`: always but in a seat without power, which doesn't turn; at a turret the head is held as well (ApplyMovement, OpenShoresMain@063e763
/// src/lib/atom/entities/actors/daperson.cpp:9813-9864). On a ship still new only the helm's and the engineer's turn. A station shot to pieces doesn't turn either. **So on a cold ship
/// the seats stand still,** and one looks up and down alone.
pub(super) fn may_turn(ask: &dyn Asks, ship: &Ship, b: &Body) -> (bool, bool) {
    if !b.pose.is_locked() {
        return (true, true);
    }
    let kind = ship.user_as.or_else(|| ship.user_at.and_then(|id| ask.station_type(id)).and_then(Kind::of));
    let turns = ship.power.on() && (!ship.power.is_new || matches!(kind, Some(Kind::Helm | Kind::Engineer))) && ship.user_at.is_none_or(|id| ship.works.station_works(id));
    (turns || !is_gunner(b), turns)
}

pub(super) fn is_gunner(b: &Body) -> bool {
    matches!(b.pose, Pose::TurretSit | Pose::TurretStand)
}

/// After the player's tick: they sit where E took them, turrets follow their gunners, and the ship flies by what they and the crew have set at its helm.
pub fn after(run: &mut Run, steer: &Steer) -> Result<(), SohError> {
    if let Some(station) = run.you.takes.take() {
        sit(run, station)?;
    }
    still_seated(run);
    who_has_the_helm(&mut run.own, run.seat.as_ref().is_some_and(|s| s.kind == Some(Kind::Helm)));
    let (now, seat) = (run.now, run.seat.clone());
    if let Some(s) = &seat {
        // At one shot to pieces no key does anything (daperson.cpp:5001).
        if s.kind == Some(Kind::Helm) && answers(&run.own.ship, s) {
            helm::hear(&mut run.own.ship, &meant(steer, run.you.keys), now);
        } else if is_turret(run, s.station) {
            gunners::follow(&mut run.own.ship, s.station, &run.you.body);
        }
    }
    turrets_follow(&mut run.own);
    run.fly(PLAYER_TICK_MS)?;
    let eye = other_eye(run)?;
    let told = &mut run.told_stations;
    let last = told.eyes;
    told.eyes = eye.map(|(through, now)| (through, [last.filter(|x| x.0 == through).map_or(now, |x| x.1[1]), now]));
    Ok(())
}

/// `Controls::pilot`, by who sits at the helm in this tick: the user, or the first of the crew (IsPilotMannedByPerson, AIPilot, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:8071-8190). So it is
/// right however one came there or left: by E, by a lift, or made to get up.
///
/// `user`: the user has it.
pub(super) fn who_has_the_helm(v: &mut Vessel, user: bool) {
    let places = &v.crew.places;
    let crew = || v.crew.people.iter().position(|p| p.wants.seat.and_then(|id| places.station(id)).is_some_and(|s| s.work == Work::Helm));
    match if user { Some(Pilot::User) } else { crew().map(Pilot::Crew) } {
        Some(pilot) => helm::takes(&mut v.ship, pilot),
        None => helm::let_go(&mut v.ship),
    }
}

/// Each turret with one of the crew in it points as they do.
pub(super) fn turrets_follow(v: &mut Vessel) {
    for p in v.crew.people.iter().filter(|p| is_gunner(&p.body)) {
        if let Some(station) = p.wants.seat {
            gunners::follow(&mut v.ship, station, &p.body);
        }
    }
}

/// The mouse is a stick with the Modern keys alone (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:5851-5855); with the Classic ones it looks round at the helm too.
fn meant(steer: &Steer, keys: KeySet) -> Steer {
    Steer { stick: if keys == KeySet::Modern { steer.stick } else { [0.0; 2] }, ..*steer }
}

/// Sees to it that seat, pose and place go together, whatever happened to the body since the last tick.
fn still_seated(run: &mut Run) {
    let Run { own: Vessel { ship, crew, .. }, you, seat, panels, now, .. } = run;
    let (b, now) = (&mut you.body, *now);
    let place_of = ship.user_at.and_then(|id| crew.places.station(id)).map(|s| s.taken_by(&b.of));
    match place_of.filter(|_| b.pose.is_locked() && b.parent == In::Ship) {
        // Another body has come into the seat (`Run::choose`), which set it going: into place again, turned as it was.
        Some(at) if !b.at_rest => {
            let [x, y, z] = place(&at);
            let mut m = b.at;
            (m[3], m[7], m[11]) = (x, y, z);
            in_place(b, m, now);
            return;
        }
        Some(at) if distance(&place(&at), &place(&b.at)) <= IN_SEAT_FT => return,
        _ => {}
    }
    // Out of it: a gunner who crouched, one whom a lift took along with its car (MovedByTurboLift), or one put back aboard as they once sat.
    if b.pose.is_locked() {
        set_pose(b, Pose::Stand, now);
        set_going(b, now);
        b.stale = true;
    }
    ship.user_as = None;
    if let Some(station) = ship.user_at.take() {
        panels.left(station);
    }
    *seat = None;
}

/// The user's pose to be drawn: in a seat that doesn't turn the head alone goes along, and the body stays straight in it.
pub(super) fn posed(run: &Run) -> Posed {
    let b = &run.you.body;
    let still = run.own.ship.user_at.and_then(|id| run.own.crew.places.station(id)).filter(|s| s.turns == Turns::Not);
    Posed { turn: still.map_or(0.0, |s| turned_in_seat(&b.at, &s.at)), ..super::crew::posed(b, run.now) }
}

fn is_turret(run: &Run, id: PartId) -> bool {
    run.own.copy.design.parts.held(id).is_some_and(|p| p.ty == TURRET)
}

/// What a frame has of the stations.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub seat: Option<Seat>,
    /// In a command seat: what it can become, and why not. Empty in any other.
    pub chair: Vec<(Kind, Option<Cannot>)>,
    /// At a command seat that shows itself: whether a remote camera is looked through. None where the ship has none.
    pub remote: Option<bool>,
    pub panel: Option<Painted>,
    /// The lower display of every console, and every mission screen.
    pub lower: Option<Screen>,
    pub mission: Option<Screen>,
    /// What the Life Support displays show, when any of it changed.
    pub readings: Option<Vec<Reading>>,
    /// The globe in whose zone the ship is, by its place in the world's: a World Map shows it.
    pub over: Option<usize>,
    pub marks: Vec<Mark>,
    /// Turrets that turned, all that aren't as drawn in the first: turn and tilt in radians, as `turretPose` takes them.
    pub turrets: Vec<(PartId, Aim)>,
    /// What shows of the ship at work, when any of it changed.
    pub shows: Option<helm::Shows>,
    /// The part of the ship that a shot of the turret the user mans would hit now; `marks` has a cross where.
    pub stopped: Option<PartId>,
}

/// What of it the last frame had.
#[derive(Clone, Debug, Default)]
pub struct ToldStations {
    turrets: IdMap<Aim>,
    shows: Option<helm::Shows>,
    readings: Option<Vec<Reading>>,
    /// What the eye is at that isn't their own, at the last tick and the one before; and whether the last frame was seen through one.
    eyes: Option<(Through, [Camera; 2])>,
    looked: bool,
    /// The last answer of `gunners::stopped_by`, and to what.
    stopped: Option<((PartId, Aim, bool), Option<(PartId, Vec3)>)>,
}

/// What the user did at the panel, once a step of the page and before its ticks. `None` is done by one who doesn't sit, and nothing at a station shot to pieces.
pub fn work(run: &mut Run, hand: &Hand) -> Result<(), SohError> {
    if !run.seat.as_ref().is_some_and(|s| answers(&run.own.ship, s)) {
        return Ok(());
    }
    if let Some((mut d, kind, panels)) = desk(run) {
        panels.work(&mut d, kind, hand)?;
    }
    Ok(())
}

/// The desk of the panel the user sits at.
fn desk(run: &mut Run) -> Option<(Desk<'_>, Kind, &mut super::panels::Panels)> {
    let hull = run.own.hull();
    let Run { own, other, fight, panels, seat, you, now, .. } = run;
    let s = seat.as_ref()?;
    let Manned { ship, outside, sees, copy, crew, gunnery, .. } = manned(Who::Own, own, other, fight)?;
    let at = copy.design.parts.held(s.station).and_then(|p| operator_loc(p).ok().flatten()).unwrap_or_else(|| place(&you.body.at));
    Some((Desk { ship, outside, hull, sees, gunnery, station: s.station, at, design: &copy.design, around: &you.body.around, crew, now: *now }, s.kind?, panels))
}

/// The picture now, with the panel painted up to it.
pub fn picture(run: &mut Run) -> Result<Picture, SohError> {
    if !OPEN {
        return Ok(Picture::default());
    }
    let mut out = Picture { seat: run.seat.clone(), ..Picture::default() };
    if let Some(id) = in_command_seat(run) {
        out.chair = CHAIR.iter().map(|kind| (*kind, cannot(run, id, *kind))).collect();
        let has = run.own.ship.user_as.is_none() && live(&run.own.copy.design).any(|p| p.ty == CAMERA);
        out.remote = has.then(|| camera_on(run).is_some());
    }
    if let Some((mut d, kind, panels)) = desk(run) {
        (out.panel, out.marks) = panels.paint(&mut d, kind)?;
    }
    {
        let (at, hull) = (place(&run.you.body.at), run.own.hull());
        let Run { own, other, fight, panels, you, now, .. } = run;
        if let Some(Manned { ship, outside, sees, copy, crew, gunnery, .. }) = manned(Who::Own, own, other, fight) {
            [out.lower, out.mission] = panels.paint_displays(&Desk { ship, outside, hull, sees, gunnery, station: PartId(0), at, design: &copy.design, around: &you.body.around, crew, now: *now });
        }
    }
    let (told, works) = (&mut run.told_stations, &run.own.ship.works);
    for (id, pose) in &works.turrets {
        if told.turrets.insert(*id, *pose) != Some(*pose) {
            out.turrets.push((*id, *pose));
        }
    }
    let shows = helm::shows(&run.own.ship, run.now);
    out.shows = Some(shows).filter(|s| told.shows.replace(*s) != Some(*s));
    let read = readings(&run.own.ship);
    if told.readings.as_ref() != Some(&read) {
        told.readings = Some(read.clone());
        out.readings = Some(read);
    }
    out.over = at_globe(&run.own.outside);
    let eyes = run.told_stations.eyes.map(|x| x.1);
    if std::mem::replace(&mut run.told_stations.looked, eyes.is_some()) || eyes.is_some() {
        run.look_through(eyes);
    }
    if let Some((part, at)) = in_the_way(run)? {
        out.stopped = Some(part);
        out.marks.extend(gunners::cross_at(at));
    }
    Ok(out)
}

/// What the shot of the turret the user mans would hit of the ship. Asked anew when the gun or the gear moved.
fn in_the_way(run: &mut Run) -> Result<Option<(PartId, Vec3)>, SohError> {
    let Some(turret) = run.seat.as_ref().map(|s| s.station).filter(|id| is_turret(run, *id)) else { return Ok(None) };
    let asked = (turret, gunners::pose_of(&run.you.body), run.own.ship.states.gear_down());
    if let Some((_, answer)) = run.told_stations.stopped.as_ref().filter(|x| x.0 == asked) {
        return Ok(*answer);
    }
    let answer = gunners::stopped_by(&run.own.copy.design, &run.own.ship, turret, &asked.1)?;
    run.told_stations.stopped = Some((asked, answer));
    Ok(answer)
}

/// The station E would take is one that works.
pub fn works(ty: u8) -> bool {
    OPEN && (Kind::of(ty).is_some() || ty == TURRET)
}

/// What E at a station that doesn't work says.
pub fn not_yet(id: PartId) -> Said {
    Said::StationNotYet(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::new_part::{new_part, PartGeometry};
    use crate::build::rooms::{add_room, RoomOptions, RoomSpec};
    use crate::checks::data::{cid, sys};
    use crate::format::build::box_faces;
    use crate::format::design::DesignType;
    use crate::format::new_design::new_design;
    use crate::given::TypeOrName;
    use crate::model::commands::add_part;
    use crate::preview::camera::{View, Views};
    use crate::preview::character::Character;
    use crate::preview::duty;
    use crate::preview::figure::measures;
    use crate::preview::outside::Setting;
    use crate::preview::run::{Choices, Entry};
    use crate::preview::works::{SysId, System};
    use crate::preview::turning::{out_of, placed};

    #[test]
    fn an_operator_cannot_walk_or_crouch_and_a_gunner_can() {
        let wish = Wish { held: Held { forward: true, crouch: true, ..Held::default() }, turn: 30, does: vec![Does::Use, Does::SitOrStand, Does::Door(PartId(4)), Does::SuitLight], ..Wish::default() };
        let left = |console, camera| {
            let w = seated(&wish, console, camera);
            assert_eq!(w.turn, 30);
            (w.held == wish.held, w.does)
        };
        assert_eq!(left(true, false), (false, vec![Does::Door(PartId(4)), Does::SuitLight]));
        assert_eq!(left(true, true), (false, vec![Does::SuitLight]));
        assert_eq!(left(false, false), (true, vec![Does::SitOrStand, Does::Door(PartId(4)), Does::SuitLight]));
    }

    #[test]
    fn a_remote_camera_looks_as_the_one_in_the_seat_does() {
        // Facing port, the head level: the camera's -z is the ship's -x, and its y is up.
        let b = Body::standing(Arc::new(measures(&Character::DEFAULT_HUMAN, true)), placed(&[1.0, 2.0, 3.0], &[0.0, 0.0, PI / 2.0]), 0);
        let c = remote_eye(&[0.0, 50.0, 20.0], &b);
        assert_eq!(place(&c.at), [0.0, 50.0, 20.0]);
        assert!(distance(&out_of(&c.at, &[0.0, 0.0, -1.0]), &[-1.0, 0.0, 0.0]) < 1e-9 && distance(&out_of(&c.at, &[0.0, 1.0, 0.0]), &[0.0, 0.0, 1.0]) < 1e-9, "{c:?}");
    }

    #[test]
    fn the_mouse_flies_with_the_modern_keys_alone() {
        let steer = Steer { ahead: true, stick: [3.0, -8.0], ..Steer::default() };
        assert_eq!(meant(&steer, KeySet::Modern), steer);
        assert_eq!(meant(&steer, KeySet::Classic), Steer { stick: [0.0; 2], ..steer });
    }

    /// A bridge with a command seat, a station of each other kind it can become, a crew of six at them, and the user in the command seat. With it the station of a kind.
    fn bridge(chair: &str) -> (Run, PartId, impl Fn(Kind) -> PartId) {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let with = |d: &Arc<Design>, ty: &str, geometry: PartGeometry| add_part(d, &new_part(d, &TypeOrName::Name(ty.into()), &geometry, None, &Default::default()).unwrap()).unwrap().0;
        let d = with(&d, "Hull", PartGeometry::Faces { faces: box_faces(&[-2.0, -2.0, -2.0], &[62.0, 32.0, 14.0]) });
        let named = RoomOptions { name: Some("Bridge".into()), ..RoomOptions::default() };
        let mut d = add_room(&d, Ok(&RoomSpec::Box { min: [0.0; 3], max: [60.0, 30.0, 12.0] }), &named).unwrap().design;
        let facing = |x: f64, y: f64| PartGeometry::AtFacing { at: [x, y, 3.0], facing: [-1.0, 0.0, 0.0], size: None, up: None };
        let all = [chair, "StationEngineer", "StationFireControl", "StationHelm", "StationNavigator", "StationSensor", "StationShield"];
        for (i, ty) in all.iter().enumerate() {
            d = with(&d, ty, facing(8.0 * i as f64 + 5.0, 8.0));
            d = with(&d, if i == 0 { "BerthCapt" } else { "BerthCrew" }, facing(8.0 * i as f64 + 5.0, 24.0));
        }
        let choices = Choices { setting: Setting::Space, power_on: false, view: View::First, views: Views::default(), body: Character::DEFAULT_HUMAN, keys: KeySet::Classic, starlight: None };
        let (mut run, ..) = Run::enter(&d, choices, &Entry { eye: [-90.0, 8.0, 40.0], toward: [0.0, 1.0, -1.0], looked_at: None, aboard: true }).unwrap();
        let ids: Vec<(Kind, PartId)> = run.own.copy.design.parts.iter().filter_map(|p| Some((Kind::of(p.ty)?, p.id))).collect();
        let of = move |kind: Kind| ids.iter().find(|x| x.0 == kind).unwrap().1;
        run.own.crew.at_stations(0);
        let seat = of(Kind::Command);
        sit(&mut run, seat).unwrap();
        assert_eq!((run.own.crew.people.iter().filter(|p| p.wants.seat.is_some()).count(), run.seat.as_ref().map(|s| s.station)), (6, Some(seat)));
        (run, seat, of)
    }
    fn shows(run: &Run) -> Option<Kind> {
        run.seat.as_ref().and_then(|s| s.kind)
    }
    fn empties(run: &mut Run, station: PartId) {
        run.own.crew.people.iter_mut().filter(|p| p.wants.seat == Some(station)).for_each(|p| p.wants.seat = None);
    }
    fn has_a_bay(run: &mut Run, bay: PartId) {
        let id = SysId { system: sys::WEAPON, which: bay };
        run.own.ship.works.systems.retain(|s| s.id != id);
        run.own.ship.works.systems.push(System { id, module: cid::ENERGY_WEAPON_BAY_MODULE, quality: 128, hits: 10, health: 10, health_max: 10, feeds: None, overclocked: false, takes: 10 });
    }

    #[test]
    fn a_command_seat_becomes_each_station_somebody_sits_at() {
        for chair in ["StationCommand", "ConsoleCommand"] {
            let (mut run, seat, of) = bridge(chair);
            let bay = of(Kind::FireControl);
            assert_eq!(cannot(&run, seat, Kind::FireControl), None);
            // A fire control station whose module is no weapon's is no bay.
            run.own.ship.works.systems.retain(|s| s.id.system != sys::WEAPON);
            assert_eq!(cannot(&run, seat, Kind::FireControl), Some(Cannot::NoBay));
            has_a_bay(&mut run, bay);
            for kind in CHAIR.into_iter().chain([Kind::Command]) {
                become_station(&mut run, kind).unwrap();
                assert_eq!((shows(&run), run.own.ship.user_at), (Some(kind), Some(seat)));
                // The crew member there keeps the seat, and counts the user as at a station of their kind.
                assert!(kind == Kind::Command || run.own.crew.people.iter().any(|p| p.wants.seat == Some(of(kind))), "{kind:?}");
                assert!(CHAIR.iter().all(|k| duty::user_at(&run.own.ship, &run.own.crew.places, work_of(*k)) == (*k == kind)), "{kind:?}");
            }
            // What the game has no key for stays as it was.
            for kind in [Kind::Power, Kind::Surgery, Kind::Transporter] {
                become_station(&mut run, kind).unwrap();
                assert_eq!(shows(&run), Some(Kind::Command));
            }
        }
    }

    #[test]
    fn a_command_seat_becomes_no_station_that_is_empty_and_keeps_one_that_empties() {
        let (mut run, seat, of) = bridge("StationCommand");
        become_station(&mut run, Kind::Sensors).unwrap();
        empties(&mut run, of(Kind::Sensors));
        assert_eq!((shows(&run), cannot(&run, seat, Kind::Sensors)), (Some(Kind::Sensors), None));
        become_station(&mut run, Kind::Command).unwrap();
        become_station(&mut run, Kind::Sensors).unwrap();
        assert_eq!((shows(&run), cannot(&run, seat, Kind::Sensors)), (Some(Kind::Command), Some(Cannot::NoCrew)));
        let shield = of(Kind::Shields);
        run.own.crew.places.stations.retain(|s| s.part != shield);
        assert_eq!(cannot(&run, seat, Kind::Shields), Some(Cannot::NoStation));
        // Getting up ends it.
        become_station(&mut run, Kind::Navigation).unwrap();
        stand(&mut run).unwrap();
        assert_eq!((run.own.ship.user_at, run.own.ship.user_as, shows(&run)), (None, None, None));
        sit(&mut run, seat).unwrap();
        assert_eq!(shows(&run), Some(Kind::Command));
        // At another station there is nothing to become.
        run.own.ship.user_at = Some(of(Kind::Helm));
        become_station(&mut run, Kind::Engineer).unwrap();
        assert_eq!(run.own.ship.user_as, None);
    }

    #[test]
    fn the_pilot_has_the_helm_again_when_the_command_seat_leaves_it() {
        let (mut run, ..) = bridge("StationCommand");
        let has = |run: &mut Run, kind| {
            become_station(run, kind).unwrap();
            let user = shows(run) == Some(Kind::Helm);
            who_has_the_helm(&mut run.own, user);
            run.own.ship.works.controls.pilot
        };
        assert_eq!(has(&mut run, Kind::Helm), Pilot::User);
        assert!(matches!(has(&mut run, Kind::Engineer), Pilot::Crew(_)));
        assert_eq!(has(&mut run, Kind::Helm), Pilot::User);
        assert!(matches!(has(&mut run, Kind::Command), Pilot::Crew(_)));
    }

    #[test]
    fn a_wrecked_command_seat_stays_what_it_is_and_fire_control_goes_by_its_bay() {
        let (mut run, seat, of) = bridge("StationCommand");
        let bay = of(Kind::FireControl);
        has_a_bay(&mut run, bay);
        let answer = |run: &Run| answers(&run.own.ship, run.seat.as_ref().unwrap());
        become_station(&mut run, Kind::FireControl).unwrap();
        run.own.ship.works.harm.wrecked.push(SysId { system: sys::COMMAND_AND_CONTROL, which: seat });
        become_station(&mut run, Kind::Command).unwrap();
        assert_eq!((shows(&run), cannot(&run, seat, Kind::Command), answer(&run)), (Some(Kind::FireControl), Some(Cannot::Wrecked), true));
        run.own.ship.works.harm.wrecked[0].which = bay;
        assert!(!answer(&run));
        become_station(&mut run, Kind::Command).unwrap();
        assert_eq!((shows(&run), answer(&run)), (Some(Kind::Command), true));
    }

    #[test]
    fn a_command_seat_as_the_helm_or_the_engineers_turns_on_a_new_ship() {
        let (mut run, ..) = bridge("StationCommand");
        run.own.ship.power.capacitor = 10.0;
        run.own.ship.power.is_new = true;
        let turns = [Kind::Command, Kind::Helm, Kind::Sensors, Kind::Engineer].map(|kind| {
            become_station(&mut run, kind).unwrap();
            may_turn(&run.own.asks, &run.own.ship, &run.you.body).1
        });
        assert_eq!(turns, [false, true, false, true]);
    }
}
