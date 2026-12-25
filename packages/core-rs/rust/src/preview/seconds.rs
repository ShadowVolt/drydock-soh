// SPDX-License-Identifier: MIT
//! Recorded seconds of a ship at work, its turns and its flights: what the game's own functions made of a design on the box (a recorder of the game code (not in this repository), whose head says what that stands on), to be played here and
//! compared. A form of its own beside recording.rs, whose rules for numbers, names and remarks it takes: text, a line each, a number as the 16 hex digits of an f64's bits, a float of the game's widened first.
//! ```text
//! seconds 1
//! by OpenShoresMain@063e763
//! ship <sha256 of the .SoH>  <file name>
//! setting space|air                      air: a world is there, wherever the ship lies
//! tick 10
//! world <radius> <density at sea level> <feet of air> <pull at sea level> <land> <sea bed>      its places are from its middle, land and bed in feet over the sea. Land where the longitude is 0 or more
//! figure <name> <number>                 what the design makes possible, by the names of works.rs `Figures` and a few for the flight alone
//! drive <part id> <units a second> <units to engage> <highest setting>                          an FTL drive
//! system <kind> <part id, 0 for none> <module> <health> <health max> <quality> <feeds: its place, -1 for none> <takes>     in the game's order, which a hash may have made: compared by kind and part
//! set fuel <units> <quality>             the switches, by the ship's own functions
//! set capacitor <units>
//! set new|moored|rest|plant|sensors <0 or 1>
//! set drive|shields <0 off, 1 on or up, 2 hold or down>
//! set throttle <-10 to 10>
//! set skew <plant> <s> <acceleration> <s> <turn x> <turn y> <s>        by so much more, for so many seconds
//! set ftl <part id> <0 off, 1 on>
//! set ftlSetting <part id> <setting>
//! set engage <part id>
//! set cloak                              on or off
//! set unlink <supplier's place>
//! set link <supplier's place> <consumer's place>
//! set overclock <place> <0 or 1>
//! set shunt <0 to 7> <0 or 1>
//! set shield <side, 0 to 5> <0 all, 1 more, 2 less, 3 nothing>
//! set balance
//! set door <part id> <state it then has>
//! wait <ms>                              the clock goes on, and nothing else
//! second <roll>*                         CycleCapacitor, CycleCloak, CycleFTLDrive, and what the game's dice gave in it
//! saw <capacitor> <trend> <fuel> <plant skew> <its s> <acceleration skew> <its s> <turn x> <turn y> <their s> <shields' charge, 6> <cloaked> <strain> <at rest> <count> [<part id> <0 off, 1 warming, 2 on> <commit> <setting>]*
//! air <count> [=<name> <pressure>]*      the rooms by name, where they aren't as before
//! takes <count> <units>*                 of each system in the game's order, likewise
//! heat <speed by the safe one> <the hull's heat, 0 to 1>        after a second in air or water
//! rate <speed 3>                         TurnRate at that speed:
//! got <rad/s>
//! turn <x> <y> <z: -1, 0 or 1> <speeds x, y, z: 0 to 255> <ms>        ApplyRotation from where the ship lies:
//! got <matrix>
//! lies <matrix>                          put there, at rest, nothing held
//! held <keys> <mouse x> <mouse y>        from the next tick on: the bits of `Steer::of_bits`, and how far the mouse goes in each tick, as `Steer::stick`
//! flew <tick> <matrix> <speed 3> <bits> <throttle> <thrust across, ahead, up> <ways x, y, z> <speeds x, y, z>        a tick of 10 ms, and the ship after it
//! around <feet over the sea> <air density> <to fall> <water depth> <up 3>        by the world, in the ship's frame, after `flew`
//! end
//! ```
//! `bits` of `flew`: at rest 1, brakes 2, brakes across 4, on the ground 8, in the air's reach 16, in water 32, under it 64, blocked 128.
//! Places in the matrix are the game's own: 1e6 ft from its system's middle, or from its world's.

use super::given::Ms;
use super::helm::Steer;
use super::outside::{Outside, Setting};
use super::ship::Ship;
use super::works::{second, Drive, FtlPower, Share, Shields, Side, Skew, SysId};
use crate::companion::Text;
use crate::format::errors::SohError;
use crate::format::parts::{PartId, StateId};
use crate::model::mat4::Mat4;
use crate::preview::crew::dice::Dice;
use crate::preview::turning::place;
use crate::vec3::{distance, length, Vec3};

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Recorded {
    pub ship_sha256: String,
    pub ship_name: String,
    pub in_air: bool,
    pub world: Option<Globe>,
    pub figures: Vec<(usize, String, f64)>,
    pub drives: Vec<(usize, FtlFigures)>,
    /// In the game's order: the places of `Line::Set` are places here.
    pub systems: Vec<(usize, Made)>,
    pub lines: Vec<(usize, Line)>,
}

/// The recording's world: feet, and ft/s² at sea level.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Globe {
    pub radius: f64,
    pub density: f64,
    pub air_ft: f64,
    pub pull: f64,
    pub land: f64,
    pub bed: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FtlFigures {
    pub drive: PartId,
    pub power: f64,
    pub to_engage: f64,
    pub most: u8,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Made {
    pub id: SysId,
    pub module: u16,
    pub health: u32,
    pub health_max: u32,
    pub quality: u8,
    pub feeds: Option<usize>,
    pub takes: u32,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Line {
    Set(Switch),
    Wait(Ms),
    Second(Vec<i32>),
    Saw(Box<State>),
    Air(Vec<(Text, u8)>),
    Takes(Vec<u32>),
    Heat { stress: f64, heat: f64 },
    Rate { speed: Vec3, got: f64 },
    Turn { ways: [i8; 3], speeds: [u8; 3], ms: Ms, got: Mat4 },
    Lies(Mat4),
    Held { keys: u32, mouse: [f32; 2] },
    Flew { tick: u32, ship: Box<Flown> },
    Around(Box<Round>),
}

/// Suppliers and consumers by their place in the recording.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Switch {
    Fuel { units: f64, quality: u8 },
    Capacitor(f64),
    New(bool),
    Moored(bool),
    Rest(bool),
    Plant(bool),
    Sensors(bool),
    Drive(Drive),
    Shields(Shields),
    Throttle(i8),
    Skew { plant: (i8, u8), acceleration: (i8, u8), turn: ([i8; 2], u8) },
    Ftl(PartId, bool),
    FtlSetting(PartId, u8),
    Engage(PartId),
    Cloak,
    Unlink(usize),
    Link(usize, usize),
    Overclock(usize, bool),
    Shunt(u8, bool),
    Shield(Side, Share),
    Balance,
    Door(PartId, u8),
}

/// The ship after a second.
#[derive(Clone, PartialEq, Debug)]
pub struct State {
    pub capacitor: f64,
    pub trend: i8,
    pub fuel: f64,
    pub plant: Skew,
    pub acceleration: Skew,
    pub turn: ([i8; 2], u8),
    pub shields: [f64; 6],
    pub cloaked: bool,
    pub strain: f64,
    pub at_rest: bool,
    /// By part id.
    pub ftl: Vec<(PartId, FtlPower, u8, u8)>,
}

/// The ship after a tick.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Flown {
    pub at: Mat4,
    pub speed: Vec3,
    pub at_rest: bool,
    pub brakes: bool,
    pub brakes_across: bool,
    pub on_ground: bool,
    pub in_air: bool,
    pub in_water: bool,
    pub under: bool,
    pub blocked: bool,
    /// As in `Controls`: `throttle`, `thrust`, `turns`, `turn_speeds`.
    pub throttle: i8,
    pub thrust: [i8; 3],
    pub turns: [i8; 3],
    pub turn_speeds: [u8; 3],
}

/// Where the world has the ship. Not compared: for whoever looks for the cause of a difference.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Round {
    pub over_sea: f64,
    pub density: f64,
    pub to_fall: f64,
    pub water_depth: f64,
    pub up: Vec3,
}

/// Where a recording and Drydock part: the line, what the game had, and what is here.
#[derive(Clone, PartialEq, Debug)]
pub struct Parted {
    pub line: usize,
    pub what: String,
    pub game: String,
    pub ours: String,
    /// How often it came, the last line it did, and how large it got where it is a number.
    pub times: u32,
    pub last: usize,
    pub most: f64,
}

impl Parted {
    fn new(line: usize, what: String, game: String, ours: String) -> Parted {
        Parted { line, what, game, ours, times: 1, last: line, most: 0.0 }
    }
}

/// How far a number may be off and still count as the same: this much of it, or this much. The game's floats are floats here too, so what is left comes from the logarithms and roots of the design's figures.
pub const SAME: f64 = 1e-6;

// ------------------------------------------------------------------ in

struct Words<'a> {
    line: usize,
    of: std::str::SplitAsciiWhitespace<'a>,
}

impl<'a> Words<'a> {
    fn wrong(&self, what: &str) -> SohError {
        SohError::new(format!("Line {} of the recorded seconds: {what}.", self.line))
    }
    fn word(&mut self) -> Result<&'a str, SohError> {
        self.of.next().ok_or_else(|| self.wrong("something is missing at its end"))
    }
    fn number(&mut self) -> Result<f64, SohError> {
        let w = self.word()?;
        let bits = if w.len() == 16 { u64::from_str_radix(w, 16).ok() } else { None };
        bits.map(f64::from_bits).or_else(|| w.parse().ok()).filter(|x| x.is_finite()).ok_or_else(|| self.wrong(&format!("\"{w}\" isn't a number")))
    }
    fn whole<T: std::str::FromStr>(&mut self) -> Result<T, SohError> {
        let w = self.word()?;
        w.parse().map_err(|_| self.wrong(&format!("\"{w}\" isn't a whole number that fits here")))
    }
    fn part(&mut self) -> Result<PartId, SohError> {
        Ok(PartId(self.whole()?))
    }
    fn flag(&mut self) -> Result<bool, SohError> {
        Ok(self.whole::<u8>()? != 0)
    }
    fn three<T>(&mut self, one: fn(&mut Self) -> Result<T, SohError>) -> Result<[T; 3], SohError> {
        Ok([one(self)?, one(self)?, one(self)?])
    }
    fn matrix(&mut self) -> Result<Mat4, SohError> {
        let mut m = [0.0; 16];
        for i in 0..16 {
            m[i % 4 * 4 + i / 4] = self.number()?;
        }
        Ok(m)
    }
    /// One of a few, by its number.
    fn one_of<T: Copy>(&mut self, all: &[T]) -> Result<T, SohError> {
        let k: usize = self.whole()?;
        all.get(k).copied().ok_or_else(|| self.wrong(&format!("{k} is more than there are")))
    }
    /// All that is left of the line.
    fn rest<T>(&mut self, one: fn(&mut Self) -> Result<T, SohError>) -> Result<Vec<T>, SohError> {
        let mut out = vec![];
        while self.of.clone().next().is_some() {
            out.push(one(self)?);
        }
        Ok(out)
    }
}

const DRIVES: [Drive; 3] = [Drive::Off, Drive::On, Drive::Hold];
const SHIELDS: [Shields; 3] = [Shields::Off, Shields::Up, Shields::Down];
const FTL: [FtlPower; 3] = [FtlPower::Off, FtlPower::Warming, FtlPower::On];
const SIDES: [Side; 6] = [Side::Front, Side::Back, Side::Left, Side::Right, Side::Top, Side::Bottom];
const SHARES: [Share; 4] = [Share::All, Share::More, Share::Less, Share::Nothing];

fn plain_name(s: &str) -> String {
    s.replace("%20", " ").replace("%23", "#").replace("%25", "%")
}

pub fn read(text: &str) -> Result<Recorded, SohError> {
    let mut r = Recorded::default();
    let mut begun = false;
    // A `rate` or a `turn` waits for its `got`.
    let mut asked: Option<Line> = None;
    for (i, whole) in text.lines().enumerate() {
        let l = whole.split('#').next().unwrap_or_default().trim();
        let mut w = Words { line: i + 1, of: l.split_ascii_whitespace() };
        let Some(first) = w.of.next() else { continue };
        if !begun {
            if first != "seconds" || w.whole::<u32>()? != 1 {
                return Err(w.wrong("recorded seconds begin with \"seconds 1\""));
            }
            begun = true;
            continue;
        }
        if asked.is_some() != (first == "got") {
            return Err(w.wrong("each \"rate\" and \"turn\" has its \"got\" in the next line"));
        }
        let line = match first {
            "by" | "end" => continue,
            "ship" => {
                r.ship_sha256 = w.word()?.to_owned();
                r.ship_name = plain_name(w.word()?);
                continue;
            }
            "setting" => {
                r.in_air = w.word()? == "air";
                continue;
            }
            "tick" => {
                if w.whole::<Ms>()? != 10 {
                    return Err(w.wrong("a tick is 10 ms"));
                }
                continue;
            }
            "world" => {
                r.world = Some(Globe { radius: w.number()?, density: w.number()?, air_ft: w.number()?, pull: w.number()?, land: w.number()?, bed: w.number()? });
                continue;
            }
            "figure" => {
                r.figures.push((w.line, w.word()?.to_owned(), w.number()?));
                continue;
            }
            "drive" => {
                r.drives.push((w.line, FtlFigures { drive: w.part()?, power: w.number()?, to_engage: w.number()?, most: w.whole()? }));
                continue;
            }
            "system" => {
                let id = SysId { system: w.whole()?, which: w.part()? };
                let made = Made { id, module: w.whole()?, health: w.whole()?, health_max: w.whole()?, quality: w.whole()?, feeds: usize::try_from(w.whole::<i64>()?).ok(), takes: w.whole()? };
                r.systems.push((w.line, made));
                continue;
            }
            "set" => Line::Set(read_switch(&mut w)?),
            "wait" => Line::Wait(w.whole()?),
            "second" => Line::Second(w.rest(Words::whole)?),
            "saw" => {
                let (capacitor, trend, fuel) = (w.number()?, w.whole()?, w.number()?);
                let mut skew = || Ok::<_, SohError>(Skew { at: w.whole()?, lasts: w.whole()? });
                let (plant, acceleration) = (skew()?, skew()?);
                let turn = ([w.whole()?, w.whole()?], w.whole()?);
                let mut shields = [0.0; 6];
                for s in &mut shields {
                    *s = w.number()?;
                }
                let (cloaked, strain, at_rest) = (w.flag()?, w.number()?, w.flag()?);
                w.whole::<usize>()?;
                let ftl = w.rest(|w| Ok((w.part()?, w.one_of(&FTL)?, w.whole()?, w.whole()?)))?;
                Line::Saw(Box::new(State { capacitor, trend, fuel, plant, acceleration, turn, shields, cloaked, strain, at_rest, ftl }))
            }
            "air" => {
                w.whole::<usize>()?;
                Line::Air(w.rest(|w| Ok((plain_name(w.word()?.trim_start_matches('=')).as_str().into(), w.whole()?)))?)
            }
            "takes" => {
                w.whole::<usize>()?;
                Line::Takes(w.rest(Words::whole)?)
            }
            "heat" => Line::Heat { stress: w.number()?, heat: w.number()? },
            "rate" => {
                asked = Some(Line::Rate { speed: w.three(Words::number)?, got: 0.0 });
                continue;
            }
            "turn" => {
                asked = Some(Line::Turn { ways: w.three(Words::whole)?, speeds: w.three(Words::whole)?, ms: w.whole()?, got: [0.0; 16] });
                continue;
            }
            "got" => match asked.take() {
                Some(Line::Rate { speed, .. }) => Line::Rate { speed, got: w.number()? },
                Some(Line::Turn { ways, speeds, ms, .. }) => Line::Turn { ways, speeds, ms, got: w.matrix()? },
                _ => return Err(w.wrong("nothing was asked")),
            },
            "lies" => Line::Lies(w.matrix()?),
            "held" => Line::Held { keys: w.whole()?, mouse: [w.number()? as f32, w.number()? as f32] },
            "flew" => Line::Flew { tick: w.whole()?, ship: Box::new(read_flown(&mut w)?) },
            "around" => Line::Around(Box::new(Round { over_sea: w.number()?, density: w.number()?, to_fall: w.number()?, water_depth: w.number()?, up: w.three(Words::number)? })),
            _ => return Err(w.wrong(&format!("there is no \"{first}\" here"))),
        };
        if let Some(more) = w.of.next() {
            return Err(w.wrong(&format!("\"{more}\" is too much")));
        }
        r.lines.push((w.line, line));
    }
    Ok(r)
}

fn read_flown(w: &mut Words) -> Result<Flown, SohError> {
    let (at, speed, bits) = (w.matrix()?, w.three(Words::number)?, w.whole::<u32>()?);
    let on = |k: u32| bits >> k & 1 == 1;
    Ok(Flown {
        at,
        speed,
        at_rest: on(0),
        brakes: on(1),
        brakes_across: on(2),
        on_ground: on(3),
        in_air: on(4),
        in_water: on(5),
        under: on(6),
        blocked: on(7),
        throttle: w.whole()?,
        thrust: w.three(Words::whole)?,
        turns: w.three(Words::whole)?,
        turn_speeds: w.three(Words::whole)?,
    })
}

fn read_switch(w: &mut Words) -> Result<Switch, SohError> {
    let what = w.word()?;
    Ok(match what {
        "fuel" => Switch::Fuel { units: w.number()?, quality: w.whole()? },
        "capacitor" => Switch::Capacitor(w.number()?),
        "new" => Switch::New(w.flag()?),
        "moored" => Switch::Moored(w.flag()?),
        "rest" => Switch::Rest(w.flag()?),
        "plant" => Switch::Plant(w.flag()?),
        "sensors" => Switch::Sensors(w.flag()?),
        "drive" => Switch::Drive(w.one_of(&DRIVES)?),
        "shields" => Switch::Shields(w.one_of(&SHIELDS)?),
        "throttle" => Switch::Throttle(w.whole()?),
        "skew" => Switch::Skew { plant: (w.whole()?, w.whole()?), acceleration: (w.whole()?, w.whole()?), turn: ([w.whole()?, w.whole()?], w.whole()?) },
        "ftl" => Switch::Ftl(w.part()?, w.flag()?),
        "ftlSetting" => Switch::FtlSetting(w.part()?, w.whole()?),
        "engage" => Switch::Engage(w.part()?),
        "cloak" => Switch::Cloak,
        "unlink" => Switch::Unlink(w.whole()?),
        "link" => Switch::Link(w.whole()?, w.whole()?),
        "overclock" => Switch::Overclock(w.whole()?, w.flag()?),
        "shunt" => Switch::Shunt(w.whole()?, w.flag()?),
        "shield" => Switch::Shield(w.one_of(&SIDES)?, w.one_of(&SHARES)?),
        "balance" => Switch::Balance,
        "door" => Switch::Door(w.part()?, w.whole()?),
        _ => return Err(w.wrong(&format!("there is no switch \"{what}\""))),
    })
}

// ------------------------------------------------------------------ played here

/// What a flight asks of ours. After each the ship is as `Flown` tells it: the matrix in the recording's own frame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fly {
    /// Put there, at rest, nothing held. The clock stands.
    Lies(Mat4),
    /// The controls are heard, then 10 ms go by; now it is `now`.
    Tick { steer: Steer, now: Ms },
    /// ApplyRotation once.
    Turn { ways: [i8; 3], speeds: [u8; 3], ms: Ms },
    /// TurnRate with this speed, which is put back; in the first number of `Flown::speed`.
    Rate(Vec3),
}

/// Who flies: works on the ship's record as Preview does, for the world of the recording.
pub type Pilot<'a> = dyn FnMut(&mut Ship, &Recorded, Fly) -> Result<Flown, SohError> + 'a;

/// What came of a recording.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Played {
    /// Each kind of difference once, in the order they came. **All after the first may only follow from it.**
    pub parted: Vec<Parted>,
    pub flights: Vec<Landed>,
}

/// How far a flight of ours is from the game's at its last tick.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Landed {
    /// The line of that tick, and how many there were.
    pub line: usize,
    pub ticks: u32,
    /// Between the two places, how far the game's flew in all, and between their distances from the middle, which over a world is the height. Feet.
    pub place: f64,
    pub flew: f64,
    pub height: f64,
    /// ft/s, by the length of the difference.
    pub speed: f64,
    /// The angle of the turn from one attitude to the other, degrees.
    pub attitude: f64,
    /// All that is held, and every flag, is the same.
    pub held_alike: bool,
}

/// A flight under way: where the game's was at the tick before, and what `Landed` counts.
struct Under {
    last: Vec3,
    ticks: u32,
    flew: f64,
    end: Option<(usize, Flown, Flown)>,
}

impl Under {
    fn begins(at: &Mat4) -> Under {
        Under { last: place(at), ticks: 0, flew: 0.0, end: None }
    }
    fn landed(&self) -> Option<Landed> {
        let (line, theirs, ours) = self.end.as_ref()?;
        let (a, b) = (place(&theirs.at), place(&ours.at));
        // The trace of one turned back by the other.
        let trace: f64 = (0..3).flat_map(|i| (0..3).map(move |k| i * 4 + k)).map(|k| theirs.at[k] * ours.at[k]).sum();
        let held = |f: &Flown| flown(&Flown { at: [0.0; 16], speed: [0.0; 3], ..*f });
        Some(Landed {
            line: *line,
            ticks: self.ticks,
            place: distance(&a, &b),
            flew: self.flew,
            height: (length(&a) - length(&b)).abs(),
            speed: distance(&theirs.speed, &ours.speed),
            attitude: ((trace - 1.0) / 2.0).clamp(-1.0, 1.0).acos().to_degrees(),
            held_alike: held(theirs) == held(ours),
        })
    }
}

/// Plays a recording on a cold ship of the same design, to its end. No difference: they agree. It goes on past one, so that a single run shows what else is wrong; of each kind, by its name, the first is told, how often it came,
/// and how large it got. Without a pilot it stops, content, where the first flight begins, and passes over the turns before it.
pub fn play(r: &Recorded, ship: &mut Ship, mut pilot: Option<&mut Pilot>) -> Result<Played, SohError> {
    let mut out = Played { parted: made_alike(r, ship), flights: vec![] };
    // Each system of the recording has its place here.
    let mut places = vec![];
    for (line, s) in &r.systems {
        match ship.works.systems.iter().position(|o| o.id == s.id) {
            Some(k) => places.push(k),
            None => out.parted.push(Parted::new(*line, format!("system {} {}", s.id.system, s.id.which), format!("{s:?}"), "not there".into())),
        }
    }
    if places.len() != r.systems.len() {
        return Ok(out);
    }
    let outside = Outside::of(if r.in_air { Setting::Air } else { Setting::Space }, None);
    let (mut now, mut steer): (Ms, Steer) = (0, Steer::default());
    let mut under: Option<Under> = None;
    // The rig tells a ship that was just put somewhere, before its first tick.
    let mut put: Option<Flown> = None;
    for (line, l) in &r.lines {
        let mut met = Met { line: *line, parted: &mut out.parted };
        let fly = match l {
            Line::Set(s) => {
                throw(ship, s, &places, &outside, now).map_err(|e| SohError::new(format!("Line {line} of the recorded seconds: {}", e.message)))?;
                None
            }
            Line::Wait(ms) => {
                now += ms;
                None
            }
            Line::Second(throws) => {
                // One throw more than the game's shows in the state after it.
                ship.works.dice = Dice::given(throws.iter().copied().chain([i32::from(i8::MIN)]).collect());
                second(ship, &outside, now)?;
                None
            }
            Line::Saw(theirs) => {
                let ours = state(ship, now);
                met.all(&seen(theirs), &seen(&ours), theirs, &ours);
                None
            }
            Line::Air(theirs) => {
                for (room, p) in theirs.iter().filter(|(room, p)| ship.air.get(room) != Some(p)) {
                    met.say(&format!("the air of \"{room}\""), 0.0, || (p.to_string(), format!("{:?}", ship.air.get(room))));
                }
                if theirs.len() != ship.air.len() {
                    met.say("how many rooms have air", 0.0, || (theirs.len().to_string(), ship.air.len().to_string()));
                }
                None
            }
            Line::Takes(theirs) => {
                let ours: Vec<u32> = places.iter().map(|k| ship.works.systems[*k].takes).collect();
                if *theirs != ours {
                    met.say("what the systems take", 0.0, || (format!("{theirs:?}"), format!("{ours:?}")));
                }
                None
            }
            Line::Held { keys, mouse } => {
                steer = Steer { stick: *mouse, ..Steer::of_bits(*keys) };
                None
            }
            Line::Lies(at) => Some((Fly::Lies(*at), None)),
            Line::Flew { ship: theirs, .. } if put.is_some() => {
                if let Some(ours) = put.take() {
                    // A turn that isn't held keeps its last strength there, which says nothing.
                    met.all(&flown(theirs), &flown(&Flown { turn_speeds: theirs.turn_speeds, ..ours }), theirs, &ours);
                }
                None
            }
            Line::Flew { ship: theirs, .. } => {
                now += 10;
                Some((Fly::Tick { steer, now }, Some(**theirs)))
            }
            Line::Turn { ways, speeds, ms, got } => Some((Fly::Turn { ways: *ways, speeds: *speeds, ms: *ms }, Some(Flown { at: *got, ..NOWHERE }))),
            Line::Rate { speed, got } => Some((Fly::Rate(*speed), Some(Flown { speed: [*got, 0.0, 0.0], ..NOWHERE }))),
            // The hull's heat is nobody's here yet: the flight's writer compares it where it is kept.
            Line::Heat { .. } | Line::Around(_) => None,
        };
        let Some((fly, theirs)) = fly else { continue };
        let Some(pilot) = pilot.as_mut() else {
            if matches!(fly, Fly::Lies(_) | Fly::Tick { .. }) {
                break;
            }
            continue;
        };
        let ours = pilot(ship, r, fly)?;
        if let Fly::Lies(at) = &fly {
            out.flights.extend(under.replace(Under::begins(at)).and_then(|u| u.landed()));
            put = Some(ours);
        }
        let Some(theirs) = theirs else { continue };
        match fly {
            Fly::Rate(_) => met.all(&[("the turn rate".to_owned(), theirs.speed[0])], &[("the turn rate".to_owned(), ours.speed[0])], &theirs, &ours),
            Fly::Turn { .. } => met.all(&matrix_of(&theirs), &matrix_of(&ours), &theirs, &ours),
            _ => {
                met.all(&flown(&theirs), &flown(&ours), &theirs, &ours);
                let u = under.get_or_insert_with(|| Under::begins(&theirs.at));
                let at = place(&theirs.at);
                u.flew += distance(&u.last, &at);
                (u.last, u.ticks, u.end) = (at, u.ticks + 1, Some((*line, theirs, ours)));
            }
        }
    }
    out.flights.extend(under.and_then(|u| u.landed()));
    Ok(out)
}

/// Where the differences of a line go.
struct Met<'a> {
    line: usize,
    parted: &'a mut Vec<Parted>,
}

impl Met<'_> {
    /// `by`: how large it is, where it is a number.
    fn say(&mut self, what: &str, by: f64, both: impl FnOnce() -> (String, String)) {
        if let Some(p) = self.parted.iter_mut().find(|p| p.what == what) {
            (p.times, p.last, p.most) = (p.times + 1, self.line, p.most.max(by));
            return;
        }
        let (game, ours) = both();
        self.parted.push(Parted { most: by, ..Parted::new(self.line, what.to_owned(), game, ours) });
    }
    /// All of two lists that aren't the same.
    fn all(&mut self, theirs: &[(String, f64)], ours: &[(String, f64)], game: &dyn std::fmt::Debug, all_of_ours: &dyn std::fmt::Debug) {
        for (a, b) in theirs.iter().zip(ours).filter(|(a, b)| !same(a.1, b.1)) {
            self.say(&a.0, (a.1 - b.1).abs(), || (format!("{}, all: {game:?}", a.1), format!("{}, all: {all_of_ours:?}", b.1)));
        }
    }
}

impl std::fmt::Display for Played {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for p in &self.parted {
            writeln!(f, "  line {}: {}, {} times to line {}, at most by {}\n    the game's {}\n    ours       {}", p.line, p.what, p.times, p.last, p.most, p.game, p.ours)?;
        }
        for l in &self.flights {
            writeln!(
                f,
                "  a flight of {} ticks to line {}: apart by {:.3} ft of {:.0} flown, {:.3} ft in height, {:.4} ft/s, {:.4} degrees; what is held {}",
                l.ticks,
                l.line,
                l.place,
                l.flew,
                l.height,
                l.speed,
                l.attitude,
                if l.held_alike { "the same" } else { "differs" }
            )?;
        }
        Ok(())
    }
}

const NOWHERE: Flown = Flown {
    at: [0.0; 16],
    speed: [0.0; 3],
    at_rest: true,
    brakes: false,
    brakes_across: false,
    on_ground: false,
    in_air: false,
    in_water: false,
    under: false,
    blocked: false,
    throttle: 0,
    thrust: [0; 3],
    turns: [0; 3],
    turn_speeds: [0; 3],
};

/// Whether the design makes the same possible here, and the systems are made alike.
fn made_alike(r: &Recorded, ship: &Ship) -> Vec<Parted> {
    let (w, f) = (&ship.works, &ship.works.of);
    let mut out = vec![];
    for (line, name, theirs) in &r.figures {
        let ours = match name.as_str() {
            "capacitor_max" => f.capacitor_max.into(),
            "fuel_burn" => f.fuel_burn.into(),
            "fuel_max" => f.fuel_max.into(),
            "solar_output" if f.solar => f.solar_output.into(),
            "life_support_power" => f.life_support_power.into(),
            "drive_power" if !f.rocket => f.drive_power.into(),
            "drive_fuel" if f.rocket => f.drive_fuel,
            "shield_power" => f.shield_power.into(),
            "shield_units" => f.shield_units,
            "sensor_power" => f.sensor_power.into(),
            "needs_engineer" => f64::from(u8::from(f.needs_engineer)),
            "turn_rate" => f.turn_rate.into(),
            "acceleration" => f.acceleration.into(),
            "cloak_power" if f.cloaks => f.cloak_power.into(),
            "cloak_lasts" if f.cloaks => f.cloak_lasts.into(),
            // The rest is for the flight, which has its own names for them: `Recorded::figure`.
            _ => continue,
        };
        if !same(*theirs, ours) {
            out.push(Parted::new(*line, name.clone(), theirs.to_string(), ours.to_string()));
        }
    }
    let one = |m: &crate::companion::IdMap<f32>, id: PartId| f64::from(m.get(&id).copied().unwrap_or(f32::NAN));
    for (line, d) in &r.drives {
        let ours = FtlFigures { drive: d.drive, power: one(&f.ftl_power, d.drive), to_engage: one(&f.ftl_to_engage, d.drive), most: f.ftl_most.get(&d.drive).copied().unwrap_or(0) };
        if !(same(d.power, ours.power) && same(d.to_engage, ours.to_engage) && d.most == ours.most) {
            out.push(Parted::new(*line, "an FTL drive".into(), format!("{d:?}"), format!("{ours:?}")));
        }
    }
    for (line, s) in &r.systems {
        let Some((k, o)) = w.systems.iter().enumerate().find(|(_, o)| o.id == s.id) else { continue };
        let feeds = |to: Option<usize>, own: usize| to.map(|t| t == own);
        let place = r.systems.iter().position(|(_, t)| t.id == s.id).unwrap_or(usize::MAX);
        let alike = (s.module, s.health, s.health_max, s.quality, s.takes, feeds(s.feeds, place)) == (o.module, o.health, o.health_max, o.quality, o.takes, feeds(o.feeds, k));
        if !alike {
            out.push(Parted::new(*line, "a system".into(), format!("{s:?}"), format!("{o:?}")));
        }
    }
    if w.systems.len() != r.systems.len() {
        out.push(Parted::new(0, "how many systems".into(), r.systems.len().to_string(), w.systems.len().to_string()));
    }
    out
}

impl Recorded {
    /// One of the figures by name: mass_lbs, max_drag, drag_coefficient, area_x, area_y, area_z and ground_height are for the flight.
    pub fn figure(&self, name: &str) -> Option<f64> {
        self.figures.iter().find(|(_, n, _)| n == name).map(|(_, _, x)| *x)
    }
}

fn throw(ship: &mut Ship, s: &Switch, places: &[usize], outside: &Outside, now: Ms) -> Result<(), SohError> {
    let place = |k: usize| places.get(k).copied().ok_or_else(|| SohError::new(format!("There is no system at place {k}.")));
    match *s {
        Switch::Fuel { units, quality } => {
            ship.works.fuel = units;
            ship.works.fuel_quality = quality;
        }
        Switch::Capacitor(units) => ship.power.capacitor = units as f32,
        Switch::New(on) => ship.power.is_new = on,
        Switch::Moored(on) => ship.works.moored = on,
        Switch::Rest(on) => {
            ship.works.motion.at_rest = on;
            ship.works.motion.moved = now;
        }
        Switch::Plant(on) => ship.turn_plant(on),
        Switch::Sensors(on) => ship.turn_sensors(on),
        Switch::Drive(to) => ship.set_drive(to),
        Switch::Shields(to) => ship.set_shields(to),
        Switch::Throttle(to) => {
            ship.works.controls.throttle = to;
            ship.works.controls.throttle_heard = now;
            // SetThrottle wakes the ship, but not at 0 (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.h:4091-4113).
            if to != 0 {
                ship.works.motion.at_rest = false;
                ship.works.motion.moved = now;
            }
        }
        Switch::Skew { plant, acceleration, turn } => {
            ship.skew_plant(plant.0, plant.1);
            ship.skew_acceleration(acceleration.0, acceleration.1);
            ship.skew_turns(turn.0, turn.1);
        }
        Switch::Ftl(drive, on) => ship.turn_ftl(drive, on, now),
        Switch::FtlSetting(drive, to) => ship.set_ftl(drive, to),
        Switch::Engage(drive) => ship.engage_ftl(drive, now),
        Switch::Cloak => ship.toggle_cloak(outside, now),
        Switch::Unlink(from) => ship.disconnect(place(from)?),
        Switch::Link(from, to) => ship.connect(place(from)?, place(to)?),
        Switch::Overclock(at, on) => ship.overclock(place(at)?, on),
        Switch::Shunt(k, on) => ship.set_shunt(k, on),
        Switch::Shield(side, share) => ship.give_shield(side, share),
        Switch::Balance => ship.balance_shields(),
        Switch::Door(door, state) => {
            let d = ship.states.doors.get_mut(&door).ok_or_else(|| SohError::new(format!("The ship hasn't got door {door}.")))?;
            d.state = StateId(state);
            ship.states.changes += 1;
        }
    }
    Ok(())
}

fn state(ship: &Ship, now: Ms) -> State {
    let w = &ship.works;
    State {
        capacitor: ship.power.capacitor.into(),
        trend: w.trend,
        fuel: w.fuel,
        plant: w.plant_skew,
        acceleration: w.acceleration_skew,
        turn: (w.turn_skew, w.turn_skew_lasts),
        shields: w.shield_charge,
        cloaked: w.cloaked,
        strain: w.strain.now(now).into(),
        at_rest: w.motion.at_rest,
        ftl: w.ftl.iter().map(|(id, f)| (*id, f.power, f.commit, f.setting)).collect(),
    }
}

type Named = Vec<(String, f64)>;

fn seen(s: &State) -> Named {
    let mut out: Named = vec![
        ("the capacitor".into(), s.capacitor),
        ("the fuel".into(), s.fuel),
        ("the trend".into(), s.trend.into()),
        ("the plant's skew".into(), s.plant.at.into()),
        ("the plant's time".into(), s.plant.lasts.into()),
        ("the acceleration's skew".into(), s.acceleration.at.into()),
        ("the acceleration's time".into(), s.acceleration.lasts.into()),
        ("the turn's skew x".into(), s.turn.0[0].into()),
        ("the turn's skew y".into(), s.turn.0[1].into()),
        ("the turn's time".into(), s.turn.1.into()),
        ("cloaked".into(), u8::from(s.cloaked).into()),
        ("the cloak's strain".into(), s.strain),
        ("at rest".into(), u8::from(s.at_rest).into()),
        ("how many FTL drives".into(), s.ftl.len() as f64),
    ];
    out.extend(s.shields.iter().zip(SIDES).map(|(c, side)| (format!("shield {side:?}"), *c)));
    for (id, power, commit, setting) in &s.ftl {
        let at = FTL.iter().position(|p| p == power).unwrap_or(0) as f64;
        out.extend([(format!("FTL drive {id}'s power"), at), (format!("FTL drive {id}'s commit"), (*commit).into()), (format!("FTL drive {id}'s setting"), (*setting).into())]);
    }
    out
}

fn matrix_of(f: &Flown) -> Named {
    (0..16).map(|k| (format!("the matrix at {k}"), f.at[k])).collect()
}

/// What is held before what comes of it.
fn flown(f: &Flown) -> Named {
    let flags = [("at rest", f.at_rest), ("brakes", f.brakes), ("brakes across", f.brakes_across), ("on the ground", f.on_ground), ("in air", f.in_air), ("in water", f.in_water), ("under water", f.under), ("blocked", f.blocked)];
    let mut out: Named = vec![("the throttle".into(), f.throttle.into())];
    out.extend((0..3).map(|k| (format!("thrust {k}"), f.thrust[k].into())));
    out.extend((0..3).map(|k| (format!("the way of turn {k}"), f.turns[k].into())));
    // Of a way that isn't turned it says nothing.
    out.extend((0..3).map(|k| (format!("the speed of turn {k}"), if f.turns[k] == 0 { 0.0 } else { f.turn_speeds[k].into() })));
    out.extend((0..3).map(|k| (format!("speed {k}"), f.speed[k])));
    out.extend(matrix_of(f));
    out.extend(flags.map(|(n, on)| (n.to_owned(), u8::from(on).into())));
    out
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= SAME * a.abs().max(1.0)
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::container::unpack_file;
    use crate::format::design::decode_design;
    use crate::preview::finalized::running_copy;

    /// Every kind of line, as the rig writes it.
    const LINES: &str = "seconds 1
by OpenShoresMain@063e763
ship ab12  AEC%20Draco.SoH
setting space
tick 10
figure capacitor_max 4059000000000000
figure mass_lbs 100
drive 7 1.5 40 9
system 6 0 1200 10 10 128 0 10
system 2 0 1201 20 20 128 -1 0   # disconnected
set skew 1 2 -3 4 5 -6 7
set link 1 0
wait 1000
second -2 0 1 2
saw 9 1 1000 1 2 -3 4 5 -6 7 0 0 0 0 0 0 0 0 1 1 7 2 30 4
air 2 =Lock%20%231 88 = 100
takes 2 10 0
rate 0 5280 0
got 0.25
lies 1 0 0 0 0 1 0 0 0 0 1 0 5 6 7 1
held 65 0.5 -2
flew 1 1 0 0 0 0 1 0 0 0 0 1 0 5 6 7 1 0 0.5 0 131 3 0 10 -7 1 0 -1 100 0 50
end
";

    #[test]
    fn it_reads_what_the_rig_writes() {
        let r = read(LINES).unwrap();
        assert_eq!((r.ship_name.as_str(), r.figure("capacitor_max"), r.figure("mass_lbs")), ("AEC Draco.SoH", Some(100.0), Some(100.0)));
        assert_eq!((r.systems.len(), r.systems[1].1.feeds, r.drives[0].1.most), (2, None, 9));
        let lines: Vec<&Line> = r.lines.iter().map(|l| &l.1).collect();
        assert_eq!(lines[0], &Line::Set(Switch::Skew { plant: (1, 2), acceleration: (-3, 4), turn: ([5, -6], 7) }));
        assert_eq!(lines[3], &Line::Second(vec![-2, 0, 1, 2]));
        assert!(matches!(lines[4], Line::Saw(s) if s.ftl == [(PartId(7), FtlPower::On, 30, 4)] && s.at_rest && s.turn == ([5, -6], 7)), "{:?}", lines[4]);
        assert_eq!(lines[5], &Line::Air(vec![("Lock #1".into(), 88), ("".into(), 100)]));
        assert_eq!(lines[7], &Line::Rate { speed: [0.0, 5280.0, 0.0], got: 0.25 });
        let Line::Flew { tick: 1, ship } = lines[10] else { panic!("{:?}", lines[10]) };
        assert_eq!((ship.at[3], ship.at[7], ship.at[11]), (5.0, 6.0, 7.0));
        assert!(ship.at_rest && ship.brakes && ship.blocked && !ship.on_ground);
        assert_eq!((ship.thrust, ship.turns, ship.turn_speeds), ([0, 10, -7], [1, 0, -1], [100, 0, 50]));
        assert!(read("seconds 1\nrate 0 0 0\nend\n").is_err() && read("seconds 1\nset sail 1\n").is_err());
    }

    #[test]
    fn a_difference_is_told_once_a_kind_and_a_flight_by_its_end() {
        let mut parted = vec![];
        for (line, off) in [(3, 1.0), (4, 5.0), (9, 2.0)] {
            Met { line, parted: &mut parted }.all(&[("speed 1".into(), 10.0), ("at rest".into(), 0.0)], &[("speed 1".into(), 10.0 + off), ("at rest".into(), 0.0)], &"", &"");
        }
        assert_eq!(parted.iter().map(|p| (p.what.as_str(), p.line, p.times, p.last, p.most)).collect::<Vec<_>>(), [("speed 1", 3, 3, 9, 5.0)]);

        let at = |x: f64, y: f64| {
            let mut m = crate::model::mat4::identity();
            (m[3], m[7]) = (x, y);
            Flown { at: m, ..NOWHERE }
        };
        let mut turned = at(300.0, 404.0);
        (turned.at[0], turned.at[1], turned.at[4], turned.at[5]) = (0.0, -1.0, 1.0, 0.0);
        let end = Under { last: [300.0, 400.0, 0.0], ticks: 7, flew: 500.0, end: Some((12, at(300.0, 400.0), turned)) }.landed().unwrap();
        assert_eq!((end.line, end.ticks, end.place, end.flew, end.held_alike), (12, 7, 4.0, 500.0, true));
        assert!((end.attitude - 90.0).abs() < 1e-9 && end.height > 3.0 && end.height < 4.0, "{end:?}");
    }

    /// The game's own seconds (a recorder of the game code (not in this repository), "The ship at work"): every `seconds/*.walk` in the folder `DRYDOCK_WALKS` names, with the ships in `DRYDOCK_SAMPLES`. Up to the first flight in each.
    #[test]
    #[ignore = "needs DRYDOCK_WALKS and DRYDOCK_SAMPLES"]
    fn the_ships_seconds_go_as_the_games_do() {
        let folder = |name: &str| std::path::PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} names no folder, so nothing was compared")));
        let mut files: Vec<_> = std::fs::read_dir(folder("DRYDOCK_WALKS").join("seconds")).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|x| x == "walk")).collect();
        files.sort();
        assert!(!files.is_empty(), "there are no recorded seconds");
        let mut wrong = 0;
        for f in files {
            let r = read(&std::fs::read_to_string(&f).unwrap()).unwrap_or_else(|e| panic!("{}: {}", f.display(), e.message));
            let (data, _) = unpack_file(&std::fs::read(folder("DRYDOCK_SAMPLES").join(&r.ship_name)).unwrap()).unwrap();
            let copy = running_copy(&decode_design(&data).unwrap()).unwrap().design;
            let report = crate::checks::report::build_ship_report(&copy, &Default::default()).unwrap().unwrap();
            let played = play(&r, &mut Ship::cold(&copy, &report).unwrap(), None).unwrap();
            let seconds = r.lines.iter().take_while(|l| !matches!(l.1, Line::Lies(_) | Line::Flew { .. })).filter(|l| matches!(l.1, Line::Second(_))).count();
            println!("{}: {seconds} seconds before a flight, {} parted\n{played}", f.display(), played.parted.len());
            wrong += played.parted.len();
        }
        assert_eq!(wrong, 0);
    }
}
