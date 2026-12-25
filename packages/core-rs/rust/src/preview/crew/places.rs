// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Job 1: the stations, berths and rooms of the ship, worked out once.

use super::dice::Dice;
use super::{Person, Role, Taken};
use crate::build::crew_spots::{gunner_screen, level_frame, point_at, quad_frame, suffix_of};
use crate::checks::geometry_checks::{operator_loc, room_void_containing_loc, room_void_gravity_up, screen_center};
use crate::checks::operators::SEAT_HEIGHT_FT;
use crate::checks::report::{group_name_of, live};
use crate::companion::Text;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::*;
use crate::format::parts::{station_layout, Part, PartId};
use crate::geometry::paths::path_segment_ends;
use crate::geometry::rays::find_nearest_face;
use crate::geometry::state::{flight_state, DOOR_OPEN};
use crate::geometry::voids::{face_list_data, tie_of, void_data};
use crate::js::jsmath::{atan2, cos, sin};
use crate::model::body_common::body_version;
use crate::model::mat4::Mat4;
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::decode_turret;
use crate::preview::asks::{Asks, Where};
use crate::preview::body::{Body, Measures, Pose};
use crate::preview::given::Ms;
use crate::preview::states::ShipStates;
use crate::preview::turning::{moved_within, placed};
use crate::vec3::{add, add_scaled, cross, distance, dot, same_point, scale, sub, unit_div_or_x, Vec3};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Turns {
    /// The two Stationary postures: a player there turns only the head. The crew's AnimateTurn doesn't ask, and turns them too (OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:2421).
    Not,
    Level,
    /// SitSwivel3D.
    AllWays,
}

/// What is done at a station, which the crew's thoughts there go by.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Work {
    Command,
    Engineer,
    FireControl,
    Helm,
    Medic,
    Navigator,
    PowerRelay,
    Sensor,
    Shield,
    Transporter,
    Turret,
    /// A troop post. Troops take one only when no turret is left.
    Guard,
}

#[derive(Clone, Debug)]
pub struct Station {
    pub part: PartId,
    pub takes: Role,
    pub work: Work,
    /// OperatorLoc, which the choice sorts by.
    pub near: Vec3,
    /// OpM, x right, y ahead, z up, with the gravity of the station's room (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:15960-15996). checks/crew_reach.rs has its origin and z.
    pub at: Mat4,
    pub pose: Pose,
    pub turns: Turns,
    /// Occupant_Prone, which a troop post can have: a body that sits, half its thickness up (OpPose, OpenShoresMain@063e763 src/lib/data/designs/austation.cpp:641-652).
    lies: bool,
}

impl Station {
    /// Where the body of one who takes it is: OpM moved by ConsolePoseOffset (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:6469-6640): standing, up by their middle.
    pub fn taken_by(&self, of: &Measures) -> Mat4 {
        let up = match self.pose {
            Pose::StationStand | Pose::TurretStand => middle_standing(of),
            // Sitting on the ground the middle is half the torso's thickness up (figure.rs `middle`).
            _ if self.lies => f64::from(of.poses[Pose::SitOnGround as usize].middle_over_feet),
            _ => return self.at,
        };
        moved_within(&self.at, &[0.0, 0.0, up])
    }
}

/// CGHeightStanding.
pub fn middle_standing(of: &Measures) -> f64 {
    f64::from(of.poses[Pose::Stand as usize].middle_over_feet)
}

/// `at`: BerthLocation. Its room is asked when it is wanted, as the game does.
#[derive(Clone, Debug)]
pub struct Berth {
    pub part: PartId,
    pub role: Role,
    pub at: Vec3,
}

pub struct Places {
    design: Arc<Design>,
    /// Both by part number. A captain's berth isn't among them: that one is the user's.
    pub stations: Vec<Station>,
    pub berths: Vec<Berth>,
    /// Where passengers go: every room void not tied to a door or gear.
    rooms: Vec<Arc<Part>>,
}

/// Up from the berth's face as one is put there (BoardCrew, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:6770).
const SPAWN_RISE_FT: f64 = 0.1;
/// Further than this nobody heads for a station that another is bound for (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2154).
const SHARED_WITHIN_FT: f64 = 10.0;
/// HOLD_Pharmacy of HOLD_ACCESS (OpenShoresMain@063e763 src/lib/util/audef.h:413-426), which makes a room the sick bay.
const PHARMACY: u8 = 8;

impl Places {
    pub fn of(copy: &Arc<Design>) -> Result<Places, SohError> {
        let mut out = Places { design: copy.clone(), stations: vec![], berths: vec![], rooms: vec![] };
        for p in live(copy) {
            let role = match p.ty {
                BERTH_OFFICER => Role::Officer,
                BERTH_CREW => Role::Crew,
                BERTH_TROOP => Role::Troop,
                BERTH_PASSENGER => Role::Passenger,
                ROOM_VOID => {
                    if tie_of(p).0 == PartId(0) {
                        out.rooms.push(p.clone());
                    }
                    continue;
                }
                _ => {
                    out.stations.extend(station_of(copy, p)?);
                    continue;
                }
            };
            out.berths.extend(screen_center(p).map(|at| Berth { part: p.id, role, at }));
        }
        out.berths.sort_by_key(|b| b.part);
        out.stations.sort_by_key(|s| s.part);
        Ok(out)
    }

    pub fn station(&self, id: PartId) -> Option<&Station> {
        self.stations.iter().find(|s| s.part == id)
    }
    pub fn berth(&self, id: PartId) -> Option<&Berth> {
        self.berths.iter().find(|b| b.part == id)
    }

    /// FloorLocInsideDoor: the end that lies in a room of the first path tied to the door's Open state (PathLocInsideDoor, OpenShoresMain@063e763 src/lib/data/designs/auscdesign.cpp:3041-3064). As in the
    /// game, without such an end it is the last one that was tried, and without such a path the ship's origin.
    pub fn inside_door(&self, ask: &dyn Asks, s: &ShipStates, door: PartId) -> Result<Vec3, SohError> {
        let mut at = [0.0; 3];
        for p in live(&self.design).filter(|p| tie_of(p) == (door, DOOR_OPEN)) {
            for end in path_segment_ends(p)?.into_iter().flatten() {
                at = end;
                if matches!(ask.room_at(s, &at)?, Where::Room { .. }) {
                    return Ok(at);
                }
            }
        }
        Ok(at)
    }

    /// The rooms one can be sent to, by name, each once (ListRoomNames; voids that come and go with a door or gear aren't among them).
    pub fn room_names(&self) -> Vec<Text> {
        let mut out: Vec<Text> = vec![];
        for r in self.rooms.iter().filter(|r| thrown_for(r).is_some()) {
            let name = group_name_of(r).map_or_else(|| "".into(), |n| Text::from_units(&n));
            if !out.contains(&name) {
                out.push(name);
            }
        }
        out
    }

    /// Somewhere in the room of that name (dasc.cpp:17239); None without such a room, or where there is no floor to stand on in it.
    pub fn place_in(&self, room: &Text, dice: &mut Dice) -> Result<Option<Vec3>, SohError> {
        for r in self.rooms.iter().filter(|r| group_name_of(r).map_or_else(|| "".into(), |n| Text::from_units(&n)) == *room) {
            if let Some(at) = self.place_at_random(r, dice)? {
                return Ok(Some(at));
            }
        }
        Ok(None)
    }

    /// Whether this room is the sick bay, which passengers leave at once (InsideRoomType, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:6771).
    pub fn is_sick_bay(&self, room: PartId) -> bool {
        let access = self.design.parts.held(room).filter(|p| p.ty == ROOM_VOID).and_then(|p| setting_of(p, "access"));
        matches!(access, Some(SettingValue::Num(x)) if *x as u8 & 0x0f == PHARMACY)
    }

    /// ColonistVoidLocation: a place at random just over the floor of a room at random (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2646-2656; RandomRoomVoidLocation,
    /// OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:6529-6569). The game means to ask who has access to the room, but its question is always answered yes
    /// (`personnelAccess | access`, :24015-24021), so passengers go everywhere, and its second search, for rooms open to everyone, is the first once more.
    pub fn room_at_random(&self, dice: &mut Dice) -> Result<Option<(Text, Vec3)>, SohError> {
        if self.rooms.is_empty() {
            return Ok(None);
        }
        // Each `do … while(tries--)` goes round once more than its number.
        for _ in 0..2 * 11 {
            let room = &self.rooms[(dice.roll(1, self.rooms.len() as u32, -1).max(0) as usize).min(self.rooms.len() - 1)];
            if let Some(at) = self.place_at_random(room, dice)? {
                return Ok(Some((group_name_of(room).map_or_else(|| "".into(), |n| Text::from_units(&n)), at)));
            }
        }
        Ok(None)
    }

    /// AuScRoomVoid::RandomVoidLocation, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:23962-23995.
    fn place_at_random(&self, room: &Arc<Part>, dice: &mut Dice) -> Result<Option<Vec3>, SohError> {
        let Some(void) = void_data(room) else { return Ok(None) };
        let Some(faces) = void.all_places().first() else { return Ok(None) };
        let Some((min, size)) = thrown_for(room) else { return Ok(None) };
        let up = match setting_of(room, "gravity_up") {
            Some(SettingValue::Vec3(u)) if !same_point(u, &[0.0; 3]) => *u,
            _ => [0.0, 0.0, 1.0],
        };
        for _ in 0..21 {
            // In a list the game throws for x, y and z in this order.
            let at = [0, 1, 2].map(|k| min[k] + f64::from(dice.roll(1, (size[k] - 1) as u32, 0)));
            // The room is tied to nothing, so no state matters.
            if void.holds(&self.design, &at, flight_state())? {
                let floor = find_nearest_face(faces, &at, &scale(&up, -1.0)).map_or([0.0; 3], |f| f.loc);
                return Ok(Some(add_scaled(&at, &up, -(distance(&floor, &at) - 0.1))));
            }
        }
        Ok(None)
    }

    /// Where the game puts one who boards, turned by `angle` about the ship's z: not by the room's gravity, as they right themselves (BoardCrew, OpenShoresMain@063e763
    /// src/lib/atom/entities/vehicles/davessel.cpp:6764-6777).
    pub fn at_berth(b: &Berth, angle: f64) -> Mat4 {
        placed(&add(&b.at, &[0.0, 0.0, SPAWN_RISE_FT]), &[0.0, 0.0, angle])
    }

    /// The body standing at its berth, still, aboard, its surroundings to be asked anew.
    pub fn stand_at_berth(&self, p: &mut Person, now: Ms) {
        let Some(berth) = self.berth(p.berth) else { return };
        let b = &mut p.body;
        *b = Body { stamina: b.stamina, light_on: b.light_on, ..Body::standing(b.of.clone(), Places::at_berth(berth, 0.0), now) };
        p.wants.seat = None;
    }
}

/// The box a place in the room is thrown in: its least corner, and its size in whole feet. None under two feet any way, where the game finds no place.
fn thrown_for(room: &Arc<Part>) -> Option<(Vec3, [i32; 3])> {
    let b = face_list_data(void_data(room)?.all_places().first()?).bounds();
    let size: [i32; 3] = std::array::from_fn(|k| (b.max[k] - b.min[k]) as i32);
    size.iter().all(|x| *x >= 2).then_some((b.min, size))
}

/// The nearest station of theirs that nobody sits at and that isn't shot to pieces (`works`), and that nobody is bound for unless it is within 10 ft (ClosestUnoccupiedCommandStation, -CrewStation and -TroopStation,
/// OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2121-2368, :2467-2571). Troops look at the turrets first and at the posts when none is left. Of two as near, the lower part
/// number: the game takes its hash's last.
///
/// The game sorts the crew by skill where no person has the command (:2320). Here the user has it.
pub fn closest_free<'s>(stations: &'s [Station], role: Role, from: &Vec3, taken: &Taken, works: &dyn Fn(PartId) -> bool) -> Option<&'s Station> {
    let nearest = |guard: bool| {
        let mut best: Option<(&Station, f64)> = None;
        for s in stations.iter().filter(|s| s.takes == role && (s.work == Work::Guard) == guard && !taken.seated.contains(&s.part) && works(s.part)) {
            let way = sub(from, &s.near);
            let far = dot(&way, &way);
            if far > SHARED_WITHIN_FT * SHARED_WITHIN_FT && taken.bound.contains(&s.part) {
                continue;
            }
            if best.is_none_or(|b| far < b.1) {
                best = Some((s, far));
            }
        }
        best.map(|b| b.0)
    };
    nearest(false).or_else(|| nearest(true))
}

/// What the crew do at a part, and whose it is.
fn work_at(ty: u8) -> Option<(Role, Work)> {
    Some(match ty {
        STATION_COMMAND | CONSOLE_COMMAND => (Role::Officer, Work::Command),
        STATION_ENGINEER | CONSOLE_ENGINEER => (Role::Crew, Work::Engineer),
        STATION_FIRE_CONTROL | CONSOLE_FIRE_CONTROL => (Role::Crew, Work::FireControl),
        STATION_HELM | CONSOLE_HELM => (Role::Crew, Work::Helm),
        STATION_MEDIC | CONSOLE_MEDIC => (Role::Crew, Work::Medic),
        STATION_NAVIGATOR | CONSOLE_NAVIGATOR => (Role::Crew, Work::Navigator),
        STATION_POWER_RELAY | CONSOLE_POWER_RELAY => (Role::Crew, Work::PowerRelay),
        STATION_SENSOR | CONSOLE_SENSOR => (Role::Crew, Work::Sensor),
        STATION_SHIELD | CONSOLE_SHIELD => (Role::Crew, Work::Shield),
        STATION_TRANSPORTER | CONSOLE_TRANSPORTER => (Role::Crew, Work::Transporter),
        TURRET => (Role::Troop, Work::Turret),
        TROOP_POST => (Role::Troop, Work::Guard),
        _ => return None,
    })
}

/// The part's OperatorStation. None for one whose place can't be read, and for a turret without a gunner screen, where the game puts them at the ship's origin (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:21320-21324).
pub(crate) fn station_of(d: &Arc<Design>, p: &Arc<Part>) -> Result<Option<Station>, SohError> {
    let Some((takes, work)) = work_at(p.ty) else { return Ok(None) };
    let made = |near, at, (sits, turns): (bool, Turns), lies| {
        let pose = match (work == Work::Turret, sits) {
            (false, true) => Pose::StationSit,
            (false, false) => Pose::StationStand,
            (true, true) => Pose::TurretSit,
            (true, false) => Pose::TurretStand,
        };
        Some(Station { part: p.id, takes, work, near, at, pose, turns, lies })
    };
    // The gravity of the room the design's report has it in (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2345-2357).
    let up = |at: &Vec3| room_void_gravity_up(d, room_void_containing_loc(d, at, 0.5)?);
    Ok(match work {
        Work::Turret => {
            let Some(screen) = gunner_screen(p)? else { return Ok(None) };
            let t = decode_turret(p)?;
            let at = t.gunner_location;
            // GunnerPos keeps the low three bits.
            made(at, level(&at, &screen, &up(&at)?, t.gunner_facing.as_ref()), posture(t.gunner_position & 0x07), false)
        }
        Work::Guard => {
            // AuScPost::OperatorStation, :18391-18424. Post_Sit and Post_Stand turn, whatever the posture (OpenShoresMain@063e763 src/lib/data/designs/austation.cpp:641-652).
            let Some(q) = quad_frame(p) else { return Ok(None) };
            let kind = suffix_of(p).first().copied().unwrap_or(0);
            made(q.o, framed(&q.o, &q.x, &q.y, &q.z), (matches!(kind, 1 | 3 | 4), Turns::Level), kind == 4)
        }
        _ if matches!(p.ty, CONSOLE_COMMAND..=CONSOLE_TRANSPORTER) => {
            // AuScConsole::OperatorStation, :17343-17349: by its face alone, whatever pulls there. OperatorLoc is the face's middle, under the seat.
            let Some(q) = quad_frame(p) else { return Ok(None) };
            made(q.o, framed(&add_scaled(&q.o, &q.z, SEAT_HEIGHT_FT), &q.x, &q.y, &q.z), (true, Turns::Level), false)
        }
        _ => {
            let b = suffix_of(p);
            let (Some(at), Some(screen), Some(s)) = (operator_loc(p)?, screen_center(p), station_layout(p.ty, body_version(p), b)) else { return Ok(None) };
            let (sits, turns) = posture(s.posture.and_then(|k| b.get(k)).copied().unwrap_or(0) & 0x7f);
            // SitSwivel3D is Sit at all but a turret (OpPose, OpenShoresMain@063e763 src/lib/data/designs/austation.cpp:360-525).
            let turns = if turns == Turns::AllWays { Turns::Level } else { turns };
            made(at, level(&at, &screen, &up(&at)?, point_at(b, s.facing)?.as_ref()), (sits, turns), false)
        }
    })
}

/// OPERATOR_POSITION and GUNNER_POSITION: Sit, SitSwivel3D, SitStationary, Stand, StandStationary (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h). Any other is Sit.
fn posture(n: u8) -> (bool, Turns) {
    match n {
        1 => (true, Turns::AllWays),
        2 => (true, Turns::Not),
        3 => (false, Turns::Level),
        4 => (false, Turns::Not),
        _ => (true, Turns::Level),
    }
}

/// One at `o` who looks at `target`, level with the pull there (`up`), then turned about their own up toward `facing` where one is stored (AuScStation::OperatorStation, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:15960-15984; AuScTurret's, :21320-21350).
fn level(o: &Vec3, target: &Vec3, up: &Vec3, facing: Option<&Vec3>) -> Mat4 {
    let (x, y) = level_frame(o, target, up);
    let z = unit_div_or_x(&cross(&x, &y));
    let Some(f) = facing.filter(|f| !same_point(f, o)) else { return framed(o, &x, &y, &z) };
    // RotateZ by a quarter less than this angle, which brings y onto the facing.
    let f = unit_div_or_x(&sub(f, o));
    let a = atan2(dot(&f, &y), dot(&f, &x));
    let (c, s) = (cos(a), sin(a));
    framed(o, &add(&scale(&x, s), &scale(&y, -c)), &add(&scale(&x, c), &scale(&y, s)), &z)
}

/// A matrix from its place and its three ways.
fn framed(o: &Vec3, x: &Vec3, y: &Vec3, z: &Vec3) -> Mat4 {
    [x[0], y[0], z[0], o[0], x[1], y[1], z[1], o[1], x[2], y[2], z[2], o[2], 0.0, 0.0, 0.0, 1.0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::character::Character;
    use crate::preview::figure::measures;
    use crate::preview::turning::{out_of, place};

    fn near(a: &Vec3, b: &Vec3) -> bool {
        distance(a, b) < 1e-9
    }

    #[test]
    fn a_place_in_a_room_whose_floor_is_a_wall_is_level_with_its_pull() {
        // Up is the ship's x. The screen is ahead along y and a little up; the stored facing is along the ship's z.
        let (o, up) = ([5.0, 0.0, 2.0], [1.0, 0.0, 0.0]);
        let m = level(&o, &[6.0, 4.0, 2.0], &up, None);
        assert!(near(&out_of(&m, &[0.0, 1.0, 0.0]), &[0.0, 1.0, 0.0]) && near(&out_of(&m, &[0.0, 0.0, 1.0]), &up), "{m:?}");
        let m = level(&o, &[6.0, 4.0, 2.0], &up, Some(&[5.0, 0.0, 9.0]));
        assert!(near(&out_of(&m, &[0.0, 1.0, 0.0]), &[0.0, 0.0, 1.0]) && near(&out_of(&m, &[0.0, 0.0, 1.0]), &up), "{m:?}");
        // Right-handed still, and one who stands there has the middle up along the room's up.
        assert!(near(&out_of(&m, &[1.0, 0.0, 0.0]), &cross(&[0.0, 0.0, 1.0], &up)), "{m:?}");
        let of = measures(&Character::DEFAULT_HUMAN, true);
        let s = Station { pose: Pose::StationStand, at: m, ..station(1, Role::Crew, Work::Helm, 0.0) };
        assert!(near(&place(&s.taken_by(&of)), &[5.0 + middle_standing(&of), 0.0, 2.0]));
    }

    fn station(id: u16, takes: Role, work: Work, x: f64) -> Station {
        Station { part: PartId(id), takes, work, near: [x, 0.0, 0.0], at: placed(&[x, 0.0, 0.0], &[0.0; 3]), pose: Pose::StationSit, turns: Turns::Level, lies: false }
    }

    #[test]
    fn a_new_crew_sits_down_at_once_and_who_finds_no_place_stays_at_their_berth() {
        use crate::format::design::DesignType;
        use crate::format::new_design::new_design;
        use crate::preview::crew::Crew;
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let stations = vec![station(1, Role::Crew, Work::Helm, 9.0), station(2, Role::Crew, Work::Sensor, 30.0), station(3, Role::Troop, Work::Turret, 50.0)];
        let berth = |id: u16, role, x| Berth { part: PartId(id), role, at: [x, 0.0, 0.0] };
        let berths = vec![berth(10, Role::Crew, 0.0), berth(11, Role::Crew, 8.0), berth(12, Role::Crew, 29.0), berth(13, Role::Troop, 0.0), berth(14, Role::Passenger, 0.0)];
        let places = Places { design: d.clone(), stations, berths, rooms: vec![] };
        let mut crew = Crew::boarded(&d, places, &Character::DEFAULT_HUMAN, Dice::seeded(1)).unwrap();
        // Again after a while, as when both ships are mended.
        for now in [0, 5_000] {
            crew.at_stations(now);
            let seats: Vec<Option<u16>> = crew.people.iter().map(|p| p.wants.seat.map(|s| s.0)).collect();
            assert_eq!(seats, [Some(1), Some(2), None, Some(3), None]);
            assert!(crew.people[..4].iter().all(|p| p.wants.think_at > now));
        }
        assert!(near(&place(&crew.people[2].body.at), &[29.0, 0.0, SPAWN_RISE_FT]));
    }

    #[test]
    fn two_share_a_way_to_a_station_within_ten_feet_alone_and_troops_take_posts_last() {
        let all = [station(1, Role::Crew, Work::Helm, 9.0), station(2, Role::Crew, Work::Sensor, 30.0), station(3, Role::Troop, Work::Guard, 1.0), station(4, Role::Troop, Work::Turret, 50.0)];
        let pick = |role, seated: &[u16], bound: &[u16]| {
            let ids = |x: &[u16]| x.iter().map(|n| PartId(*n)).collect();
            closest_free(&all, role, &[0.0; 3], &Taken { seated: ids(seated), bound: ids(bound), ahead: 0 }, &|_| true).map(|s| s.part.0)
        };
        assert_eq!([pick(Role::Crew, &[], &[1]), pick(Role::Crew, &[1], &[]), pick(Role::Crew, &[1], &[2])], [Some(1), Some(2), None]);
        assert_eq!([pick(Role::Troop, &[], &[]), pick(Role::Troop, &[4], &[]), pick(Role::Officer, &[], &[])], [Some(4), Some(3), None]);
    }
}
