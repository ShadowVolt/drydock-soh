// SPDX-License-Identifier: MIT
//! Recorded duels: a ship of the game with its own crew who meet another (a recorder of the game code (not in this repository), whose head says what that stands on), read for the cases of the pilot, the officer and the gunners. It only reads; nothing is compared here. Text as in recorded.rs: a line each, 16 hex digits are the bits of
//! an f64, `#` begins a remark; the line of words after the head is one.
//! ```text
//! duel 1
//! by OpenShoresMain@063e763
//! ship <sha256 of the .SoH>  <file name>                      ship 0, the own one, with its crew
//! against <sha256>  <file name>                               ship 1
//! tick 33
//! about <ship> <rough radius> <radius others avoid> <bubble's middle 3> <its radii 3> <aim 3> <acceleration ft/s2> <turn rate, radians a second> <sensors' range> <longest bay's range>      at the start; shields up
//! has <ship> bay <part> <module> <units that work> <range>
//! has <ship> turret <station> <module> <round in it, 0 for none>
//! crew <who> <ship> <officer, crew or troop> <berth> <rank> <acuity> <left-handed> <turret experience> <ms a turret's shot>
//! at <ms>                                                     all that follows happens then
//! own <matrix> <speed 3> <at rest>                            ship 0 after its tick, in space; the speed in its own axes. Only when something of it changed
//! other <matrix> <speed 3> <at rest>
//! mission <ship> <order> <whom> <active> <locked on to> <alert> <alert shown> <of the structure> <of the systems> <shields 1 up 2 down 0 off>        when something of it changed. Whom: 1001 the own ship, 1002 the other
//! cloak <ship> <0 or 1>                                       its cloaking shield, when it changed; a ship starts as 0. A ship under it fires no turret
//! seat <who> <seat> <station> <system's part> <posture> <has the con> <work, nap or else>        the same
//! done <what> <value>*                                        by hand (duel.cpp `Do`); before what comes of it
//! harm <ship> <kind> <part> <hits> <hits left>                what `done structure` and `done system` took
//! thought <who> <their rate> <ms since the last>              they think now: throws, orders and shots that follow are theirs, up to the next `thought` or `at`
//! throw <who, -1 for the ship itself> <faces> <result> <file>:<line>
//! helm <who> <plant on> <drive 0 off 1 on 2 hold> <throttle> <thrust: across, ahead, up> <brakes: 1 ahead, 2 the others> <roll> <pitch> <yaw> <acceleration> <turn rate>        what the pilot's thought left; roll to yaw is what the ship is to turn yet, radians, and it does so by itself (ApplyRotation); the last two are the ship's then, with skews and damage
//! aims <who> <turned in the ship> <head> <still to turn>      radians, after a gunner's thought
//! gun <who> <station> <round> <at whom> <muzzle 3> <way 3>    in space
//! fired <0 or 1>
//! bay <who> <part> <units> <round> <at whom> <place 3> <fired>        the trigger; the shot leaves 2 to 3 s later
//! flies <body> <round> <armed by> <aimed at, 0 for nobody>
//! body <body> <count> <place 3> <speed 3>                     in space, each tick
//! gone <body>
//! struck <ship>                                               with `hit`, `dice`, `got`, `went` and `left` as in recorded.rs
//! say <kind> <words>                                          %20 a space, %23 a #, %25 a %
//! end
//! ```

use super::recorded::{read_hit, Hit, Lines};
use crate::format::errors::SohError;
use crate::model::mat4::Mat4;
use crate::vec3::Vec3;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Duel {
    /// SHA-256 and file of ship 0 and ship 1.
    pub ships: [(String, String); 2],
    pub about: Vec<About>,
    pub bays: Vec<HasBay>,
    pub turrets: Vec<HasTurret>,
    pub crew: Vec<One>,
    /// With the line each stands on, and its ms.
    pub lines: Vec<(usize, i64, Line)>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct About {
    pub radius_ft: f64,
    pub avoid_ft: f64,
    pub middle: Vec3,
    pub radii: Vec3,
    pub aim: Vec3,
    pub acceleration: f64,
    pub turn_rate: f64,
    pub sensors_ft: f64,
    pub longest_bay_ft: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct HasBay {
    pub ship: u8,
    pub part: u32,
    pub module: u16,
    pub units: u32,
    pub range_ft: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct HasTurret {
    pub ship: u8,
    pub station: u32,
    pub module: u16,
    pub round: Option<u16>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct One {
    pub ship: u8,
    pub role: String,
    pub berth: u32,
    pub rank: u8,
    pub acuity: u8,
    pub left_handed: bool,
    pub turret_xp: u32,
    pub turret_ms: u32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Helm {
    pub plant: bool,
    pub drive: u8,
    pub throttle: i8,
    /// Across, ahead, up.
    pub thrust: [i8; 3],
    /// Ahead, and the other two.
    pub brakes: [bool; 2],
    /// Roll, pitch, yaw it is to turn yet, radians.
    pub to_turn: Vec3,
    /// The ship's as they are then, with skews and damage: ft/s2, radians a second.
    pub acceleration: f64,
    pub turn_rate: f64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Mission {
    pub ship: u8,
    pub order: String,
    pub whom: u32,
    pub active: bool,
    pub locked: u32,
    pub alert: String,
    pub shown: String,
    pub of_structure: String,
    pub of_systems: String,
    pub shields: u8,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Seat {
    pub who: usize,
    pub seat: String,
    pub station: u32,
    pub part: u32,
    pub posture: String,
    pub con: bool,
    pub does: String,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Line {
    Lies { ship: u8, matrix: Mat4, speed: Vec3, at_rest: bool },
    Mission(Mission),
    Seat(Seat),
    Done(Vec<String>),
    Harm { ship: u8, kind: u8, part: u32, hits: u32, left: u32 },
    Cloak { ship: u8, on: bool },
    Thought { who: usize, rate_ms: u32, since_ms: i64 },
    /// None: the ship itself.
    Throw { who: Option<usize>, faces: u32, result: i32, place: String },
    Helm { who: usize, helm: Helm },
    Aims { who: usize, turned: f64, head: f64, to_turn: f64 },
    Gun { who: usize, station: u32, round: u16, whom: u32, muzzle: Vec3, way: Vec3, fired: bool },
    Bay { who: usize, part: u32, units: f64, round: u16, whom: u32, place: Vec3, fired: bool },
    Flies { body: u32, round: u16, armed_by: u32, aimed_at: u32 },
    Body { body: u32, count: u32, place: Vec3, speed: Vec3 },
    Gone(u32),
    Struck { ship: u8, hit: Box<Hit> },
    Say { kind: String, words: String },
}

fn plain(w: &str) -> String {
    w.replace("%20", " ").replace("%23", "#").replace("%25", "%")
}

pub fn read(text: &str) -> Result<Duel, SohError> {
    let mut r = Duel::default();
    let mut lines = Lines { of: text.lines().enumerate() };
    if lines.must("duel")?.whole::<u32>()? != 1 {
        return Err(SohError::new("A recorded duel begins with \"duel 1\"."));
    }
    let (mut whole, mut now) = (false, 0);
    // The beam of a gun strikes before the game says that it fired, so its line is filled in later.
    let mut gun = None;
    while let Some((first, mut w)) = lines.next() {
        let at = w.line;
        let line = match first {
            "end" => {
                whole = true;
                break;
            }
            "by" | "tick" => continue,
            "ship" | "against" => {
                r.ships[usize::from(first == "against")] = (w.word()?.to_owned(), plain(w.word()?));
                continue;
            }
            "at" => {
                now = w.whole()?;
                continue;
            }
            "about" => {
                w.word()?;
                r.about.push(About {
                    radius_ft: w.number()?,
                    avoid_ft: w.number()?,
                    middle: w.place()?,
                    radii: w.place()?,
                    aim: w.place()?,
                    acceleration: w.number()?,
                    turn_rate: w.number()?,
                    sensors_ft: w.number()?,
                    longest_bay_ft: w.number()?,
                });
                continue;
            }
            "has" => {
                let ship = w.whole()?;
                if w.word()? == "bay" {
                    r.bays.push(HasBay { ship, part: w.whole()?, module: w.whole()?, units: w.whole()?, range_ft: w.number()? });
                } else {
                    r.turrets.push(HasTurret { ship, station: w.whole()?, module: w.whole()?, round: Some(w.whole()?).filter(|c| *c != 0) });
                }
                continue;
            }
            "crew" => {
                w.word()?;
                r.crew.push(One {
                    ship: w.whole()?,
                    role: w.word()?.to_owned(),
                    berth: w.whole()?,
                    rank: w.whole()?,
                    acuity: w.whole()?,
                    left_handed: w.flag()?,
                    turret_xp: w.whole()?,
                    turret_ms: w.whole()?,
                });
                continue;
            }
            "own" | "other" => Line::Lies { ship: u8::from(first == "other"), matrix: w.matrix()?, speed: w.place()?, at_rest: w.flag()? },
            "mission" => Line::Mission(Mission {
                ship: w.whole()?,
                order: w.word()?.to_owned(),
                whom: w.whole()?,
                active: w.flag()?,
                locked: w.whole()?,
                alert: w.word()?.to_owned(),
                shown: w.word()?.to_owned(),
                of_structure: w.word()?.to_owned(),
                of_systems: w.word()?.to_owned(),
                shields: w.whole()?,
            }),
            "seat" => Line::Seat(Seat {
                who: w.whole()?,
                seat: w.word()?.to_owned(),
                station: w.whole()?,
                part: w.whole()?,
                posture: w.word()?.to_owned(),
                con: w.flag()?,
                does: w.word()?.to_owned(),
            }),
            "done" => Line::Done(w.of.map(str::to_owned).collect()),
            "harm" => Line::Harm { ship: w.whole()?, kind: w.whole()?, part: w.whole()?, hits: w.whole()?, left: w.whole()? },
            "cloak" => Line::Cloak { ship: w.whole()?, on: w.flag()? },
            "thought" => Line::Thought { who: w.whole()?, rate_ms: w.whole()?, since_ms: w.whole()? },
            "throw" => Line::Throw { who: usize::try_from(w.whole::<i32>()?).ok(), faces: w.whole()?, result: w.whole()?, place: w.word()?.to_owned() },
            "helm" => {
                let who = w.whole()?;
                let (plant, drive, throttle) = (w.flag()?, w.whole()?, w.whole()?);
                let thrust = [w.whole()?, w.whole()?, w.whole()?];
                let brakes: u8 = w.whole()?;
                Line::Helm {
                    who,
                    helm: Helm { plant, drive, throttle, thrust, brakes: [brakes & 1 != 0, brakes & 2 != 0], to_turn: w.place()?, acceleration: w.number()?, turn_rate: w.number()? },
                }
            }
            "aims" => Line::Aims { who: w.whole()?, turned: w.number()?, head: w.number()?, to_turn: w.number()? },
            "gun" => {
                gun = Some(r.lines.len());
                Line::Gun { who: w.whole()?, station: w.whole()?, round: w.whole()?, whom: w.whole()?, muzzle: w.place()?, way: w.place()?, fired: false }
            }
            "fired" => {
                let did = w.flag()?;
                match gun.take().and_then(|g| r.lines.get_mut(g)) {
                    Some((_, _, Line::Gun { fired, .. })) => *fired = did,
                    _ => return Err(w.wrong("\"fired\" stands after a \"gun\"")),
                }
                continue;
            }
            "bay" => Line::Bay { who: w.whole()?, part: w.whole()?, units: w.number()?, round: w.whole()?, whom: w.whole()?, place: w.place()?, fired: w.flag()? },
            "flies" => Line::Flies { body: w.whole()?, round: w.whole()?, armed_by: w.whole()?, aimed_at: w.whole()? },
            "body" => Line::Body { body: w.whole()?, count: w.whole()?, place: w.place()?, speed: w.place()? },
            "gone" => Line::Gone(w.whole()?),
            "struck" => {
                let ship = w.whole()?;
                let h = lines.must("hit")?;
                Line::Struck { ship, hit: Box::new(read_hit(h, &mut lines)?) }
            }
            "say" => Line::Say { kind: plain(w.word()?), words: w.word().map(plain).unwrap_or_default() },
            _ => return Err(w.wrong(&format!("\"{first}\" is no word of a recorded duel"))),
        };
        r.lines.push((at, now, line));
    }
    if whole { Ok(r) } else { Err(SohError::new("The recorded duel has no end: its run was cut short.")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_duel_has_its_thoughts_in_time_and_a_gun_knows_whether_it_fired() {
        let r = read(
            "duel 1\nship ab  A%20b.SoH\nagainst cd  C.SoH\ntick 33\ncrew 0 0 crew 12 1 3 0 200 5000\nat 0\nthought 0 100 101\nhelm 0 1 1 10 0 0 0 3 0 .5 -1 90 .3\nat 40\ngun 0 7 309 1002 1 2 3 0 1 0\nfired 1\n\
             say chat Yes%20sir\nend\n",
        )
        .unwrap();
        assert_eq!((r.ships[0].1.as_str(), r.crew[0].acuity), ("A b.SoH", 3));
        assert!(matches!(&r.lines[1], (_, 0, Line::Helm { helm, .. }) if helm.throttle == 10 && helm.brakes == [true, true] && helm.to_turn == [0.0, 0.5, -1.0]));
        assert!(matches!(&r.lines[2], (_, 40, Line::Gun { fired: true, whom: 1002, .. })));
        assert!(read("duel 1\n").is_err());
    }
}
