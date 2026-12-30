// SPDX-License-Identifier: MIT
//! A recorded walk: what was wished at each tick and what came of it. One form for three uses: the game's own functions write it on
//! the box (a recorder of the game code (not in this repository), job 1G), Rust plays it and says where the two part, and a user's walk can be kept with a report.
//!
//! Text, one thing a line, words with one space between, LF, `#` starts a remark. A number is the 16 hex digits of an f64's bits (`%016llx` in C++),
//! so nothing is lost on the way; counts, ids and bits are decimal, and a file's numbers may be written so too, with a point (`1.5`), for one typed by hand. A matrix is its 16 numbers column by column, a place three. A name is given
//! as UTF-8 with `%20` for a space, `%23` for `#` and `%25` for a percent sign.
//! ```text
//! walk 1
//! by OpenShoresMain@063e763              or: by drydock <version>
//! ship <sha256 of the .SoH>  <file name>
//! setting ground 1                       `Setting`, and 1 when the ship has gravity inside
//! order <part id>*                       the parts as the game's hash had them in that run, for whatever takes the first of several
//! keys classic                           the game's set of keys the walk was made with (wish.rs KeySet); modern without it
//! body Default%20human
//! person <walk> <jump force> <jump under> <jump stamina> <stamina> <mass kg> <head thickness> <tilt back> <tilt ahead> <speed mod> [<seconds a beat> <neck leans> <lives in water: 0 or 1>]
//! wears <suit> <helmet closed>            1 or 0 each; without it the body wears nothing
//! measure stand <middle over feet> <eye 3> <head 3> <cross section 3> <count of neck joints> <each 3> [<follows head> <sway>]     one a pose of `Pose`, in its order; those in water may be left out, and so may those at a station
//! start <matrix> stand [outside]         the body at tick 0, still, and its pose; `outside` when the ship hasn't got them
//! tick 10                                ms, for all that follows
//! ask blocked <from> <to>                a question to the design, all doors as they stand, then its answer:
//! got 1 <at> <normal>                      got 0 | got 1 <at> <normal>
//! ask floor <at> <up>                      got 0 | got 1 <height> <normal> <gravity well: 0 or 1>
//! ask room <at>                            got <part id, 0 for none> <in the hull: 0 or 1>
//! ask up <room id> <own: 0 or 1> <up>      got <up>
//! ask ladder <at>                          got 0 | got 1 <matrix>
//! ask rotation <x> <y>                     got <angles>
//! ask sight <from> <to>                    got 0 | got 1 <at> <normal> <part id>
//! ask station <room id> <at> <up>          got <part id, 0 for none>
//! ask door <part id>                       got <state>
//! ask route <from> <to>                    got -1 | got <count>, then each joint: <place 3> <door, 0> <ladder: 0 or 1> <lift, 0> <its stop's `name_number`, 0>
//! ask eye stand <head tilt>                got <eye>, in the body's frame
//! door <part id> <state>                 set at once, between ticks
//! lift <part id> <stop>
//! step 0 <held> <turn> <look> <does>*    the wish of a tick; held: bit 0 forward, then back, left, right, up, down, run, brake, jump, crouch, brake or jump, level
//! saw 0 <matrix> <velocity> <head tilt> <pose> <bits> <fall> <room id>       after it; bits: 0 at rest, 1 blocked, 2 on ground, 3 ladder in reach, 4 gravity well, 5 outside
//! end
//! ```
//! `does`: `use prone sit keep door:<id> lock:<id> lift:<id>:<stop> lights:up lights:down light gear`.
//!
//! What stands in brackets came later. The recordings without it were made with the body the game's own tools take by default, which it never finished and no player has (AuDNA, generation 4).
//! That one has no sway and no leaning neck here, and treading water its middle is as far over its feet as its head is under it. They hold the rules of walking, not the measures of a person.
//!
//! Only `walk 1` has to be there. Without `person` and `measure` lines the body is the default human (character.rs), without `tick` a tick is 10 ms, and
//! without `start` the walk begins where the body is.
//! A `step` with no `saw` is played and not compared. The questions alone, or `measure` alone, make a recording too.

pub mod crew;
pub mod figure;

use super::asks::{Asks, Where};
use super::body::{Body, In, Measures, Pose, PoseMeasures, Worn};
use super::camera::eye;
use super::character::Character;
use super::doors::Door;
use super::crew::route::{Found, Ways};
use super::figure::measures;
use super::given::{Ms, PLAYER_TICK_MS};
use super::outside::{Flight, Setting};
use super::player::You;
use super::run::Run;
use super::states::ShipStates;
use super::turning::{place, rotation_of_plane};
use super::wish::{Does, Held, KeySet, Wish};
use crate::companion::Text;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{PartId, StateId};
use crate::model::mat4::{identity, Mat4};
use crate::vec3::Vec3;
use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Recording {
    pub by: String,
    pub ship_sha256: String,
    pub ship_name: String,
    pub setting: Setting,
    pub gravity: bool,
    /// Empty where the text has none: then the design's own.
    pub order: Vec<PartId>,
    pub body: Measures,
    pub keys: KeySet,
    pub start: Option<(Mat4, Pose, In)>,
    pub tick_ms: u32,
    /// Each with the number it has in the text, from 1; 0 for one that never was in a text.
    pub lines: Vec<(usize, Line)>,
}

#[derive(Clone, Debug)]
pub enum Line {
    Ask { ask: Ask, got: Vec<f64> },
    Door { door: PartId, state: StateId },
    Lift { lift: PartId, stop: Text },
    Step(Wish),
    Saw(Saw),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    Blocked { from: Vec3, to: Vec3 },
    Floor { at: Vec3, up: Vec3 },
    Room { at: Vec3 },
    Up { room: PartId, own: bool, up: Vec3 },
    Ladder { at: Vec3 },
    Rotation { x: Vec3, y: Vec3 },
    Sight { from: Vec3, to: Vec3 },
    Station { room: PartId, at: Vec3, up: Vec3 },
    Eye { pose: Pose, tilt: f64 },
    Door { door: PartId },
    /// For one of the crew.
    Route { from: Vec3, to: Vec3 },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Saw {
    pub at: Mat4,
    pub velocity: Vec3,
    pub head: f64,
    pub pose: Pose,
    pub at_rest: bool,
    pub blocked: bool,
    pub on_ground: bool,
    pub ladder_in_reach: bool,
    pub gravity_well: bool,
    pub outside: bool,
    pub fall: f64,
    pub room: PartId,
}

/// Where the two first part: the line, what the recording has and what came here.
#[derive(Clone, PartialEq, Debug)]
pub struct Parted {
    pub line: usize,
    pub tick: Option<u32>,
    pub what: String,
    pub theirs: f64,
    pub ours: f64,
    /// All that ours has there: its whole answer, or the body at that tick.
    pub all_of_ours: String,
}

/// How far a number may be off and still count as the same: a question's answer, and a place or speed in a walk.
pub const SAME_ANSWER: f64 = 1e-9;
pub const SAME_WALK: f64 = 1e-6;

// ------------------------------------------------------------------ in

/// The words of one line after its first, taken one by one.
struct Words<'a> {
    line: usize,
    of: std::str::SplitAsciiWhitespace<'a>,
}

impl<'a> Words<'a> {
    fn wrong(&self, what: &str) -> SohError {
        SohError::new(format!("Line {} of the recorded walk: {what}.", self.line))
    }
    fn word(&mut self) -> Result<&'a str, SohError> {
        self.of.next().ok_or_else(|| self.wrong("something is missing at its end"))
    }
    fn number(&mut self) -> Result<f64, SohError> {
        let w = self.word()?;
        self.number_of(w)
    }
    /// 16 hex digits are an f64's bits; anything else is a number as one writes it.
    fn number_of(&self, w: &str) -> Result<f64, SohError> {
        let bits = if w.len() == 16 && w.bytes().all(|b| b.is_ascii_hexdigit()) { u64::from_str_radix(w, 16).ok() } else { None };
        let x = bits.map(f64::from_bits).or_else(|| w.parse().ok());
        x.filter(|x| x.is_finite()).ok_or_else(|| self.wrong(&format!("\"{w}\" isn't a number")))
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
    fn three(&mut self) -> Result<Vec3, SohError> {
        Ok([self.number()?, self.number()?, self.number()?])
    }
    fn matrix(&mut self) -> Result<Mat4, SohError> {
        let mut m = [0.0; 16];
        for i in 0..16 {
            m[i % 4 * 4 + i / 4] = self.number()?;
        }
        Ok(m)
    }
    fn pose(&mut self) -> Result<Pose, SohError> {
        let w = self.word()?;
        Pose::from_name(w).ok_or_else(|| self.wrong(&format!("there is no pose \"{w}\"")))
    }
    fn more(&self) -> bool {
        self.of.clone().next().is_some()
    }
    fn end(&mut self) -> Result<(), SohError> {
        self.of.next().map_or(Ok(()), |w| Err(self.wrong(&format!("\"{w}\" is too much"))))
    }
}

fn plain_name(s: &str) -> String {
    s.replace("%20", " ").replace("%23", "#").replace("%25", "%")
}

fn written_name(s: &str) -> String {
    s.replace('%', "%25").replace(' ', "%20").replace('#', "%23")
}

fn read_does(w: &str, words: &Words) -> Result<Does, SohError> {
    let mut of = w.splitn(3, ':');
    let kind = of.next().unwrap_or_default();
    let mut rest = || of.next().ok_or_else(|| words.wrong(&format!("\"{w}\" doesn't say which")));
    let part = |s: &str| s.parse().map(PartId).map_err(|_| words.wrong(&format!("\"{w}\" names no part")));
    Ok(match kind {
        "use" => Does::Use,
        "prone" => Does::ProneOrStand,
        "sit" => Does::SitOrStand,
        "keep" => Does::KeepGoing,
        "light" => Does::SuitLight,
        "gear" => Does::Gear,
        "door" => Does::Door(part(rest()?)?),
        "lock" => Does::Lock(part(rest()?)?),
        "lift" => Does::Lift { lift: part(rest()?)?, stop: plain_name(rest()?).into() },
        "lights" => match rest()? {
            "up" => Does::Lights { brighter: true },
            "down" => Does::Lights { brighter: false },
            _ => return Err(words.wrong(&format!("\"{w}\" isn't lights:up or lights:down"))),
        },
        _ => return Err(words.wrong(&format!("there is nothing called \"{w}\" to do"))),
    })
}

fn read_ask(w: &mut Words) -> Result<Ask, SohError> {
    let kind = w.word()?;
    let ask = match kind {
        "blocked" => Ask::Blocked { from: w.three()?, to: w.three()? },
        "floor" => Ask::Floor { at: w.three()?, up: w.three()? },
        "room" => Ask::Room { at: w.three()? },
        "up" => Ask::Up { room: w.part()?, own: w.flag()?, up: w.three()? },
        "ladder" => Ask::Ladder { at: w.three()? },
        "rotation" => Ask::Rotation { x: w.three()?, y: w.three()? },
        "sight" => Ask::Sight { from: w.three()?, to: w.three()? },
        "station" => Ask::Station { room: w.part()?, at: w.three()?, up: w.three()? },
        "door" => Ask::Door { door: w.part()? },
        "route" => Ask::Route { from: w.three()?, to: w.three()? },
        "eye" => Ask::Eye { pose: w.pose()?, tilt: w.number()? },
        _ => return Err(w.wrong(&format!("there is no question \"{kind}\""))),
    };
    w.end()?;
    Ok(ask)
}

pub fn read(text: &str) -> Result<Recording, SohError> {
    let mut r = Recording {
        by: String::new(),
        ship_sha256: String::new(),
        ship_name: String::new(),
        setting: Setting::Ground,
        gravity: true,
        order: vec![],
        body: measures(&Character::DEFAULT_HUMAN, false),
        keys: KeySet::Modern,
        start: None,
        tick_ms: PLAYER_TICK_MS as u32,
        lines: vec![],
    };
    // An `ask` waits for its `got`.
    let mut asked: Option<Ask> = None;
    let mut measured = [false; Pose::ALL.len()];
    let mut begun = false;
    for (i, whole) in text.lines().enumerate() {
        let l = whole.split('#').next().unwrap_or_default().trim();
        let mut w = Words { line: i + 1, of: l.split_ascii_whitespace() };
        let Some(first) = w.of.next() else { continue };
        if !begun {
            if first != "walk" || w.whole::<u32>()? != 1 {
                return Err(w.wrong("a recorded walk begins with \"walk 1\""));
            }
            begun = true;
            continue;
        }
        if asked.is_some() != (first == "got") {
            return Err(w.wrong("each \"ask\" has its \"got\" in the next line"));
        }
        let line = match first {
            // To the line's end, as they are.
            "by" => {
                r.by = l[first.len()..].trim().to_owned();
                continue;
            }
            "ship" => {
                r.ship_sha256 = w.word()?.to_owned();
                r.ship_name = l[first.len()..].trim_start()[r.ship_sha256.len()..].trim().to_owned();
                continue;
            }
            "setting" => {
                let s = w.word()?;
                r.setting = Setting::from_name(s).ok_or_else(|| w.wrong(&format!("there is no setting \"{s}\"")))?;
                r.gravity = w.flag()?;
                None
            }
            "keys" => {
                let s = w.word()?;
                r.keys = KeySet::from_name(s).ok_or_else(|| w.wrong(&format!("there is no set of keys \"{s}\"")))?;
                None
            }
            "order" => {
                r.order.clear();
                while let Some(x) = w.of.next() {
                    r.order.push(PartId(x.parse().map_err(|_| w.wrong(&format!("\"{x}\" is no part's id")))?));
                }
                None
            }
            "body" => {
                r.body.name = plain_name(w.word()?);
                None
            }
            "person" => {
                let b = &mut r.body;
                b.walk_ft_s = w.number()? as f32;
                b.jump_force = w.number()? as f32;
                b.jump_under_ft_s = w.number()? as f32;
                b.jump_stamina = w.number()? as f32;
                b.stamina = w.whole()?;
                b.mass = w.number()?;
                b.head_thickness = w.number()?;
                b.head_tilt = [w.number()? as f32, w.number()? as f32];
                b.speed_mod = w.number()? as f32;
                (b.cycle_s, b.neck_leans, b.lives_in_water) = if w.more() { (w.number()? as f32, w.number()? as f32, w.flag()?) } else { (0.0, 0.0, false) };
                None
            }
            "wears" => {
                r.body.worn = Worn { suit: w.flag()?, helmet: w.flag()?, light: None };
                None
            }
            "measure" => {
                let pose = w.pose()?;
                let (middle_over_feet, eye, head, cross_section) = (w.number()? as f32, w.three()?, w.three()?, w.three()?);
                let joints: u8 = w.whole()?;
                let neck = (0..joints).map(|_| w.three()).collect::<Result<_, _>>()?;
                let (follows_head, sway) = match pose {
                    _ if w.more() => (w.number()? as f32, w.number()? as f32),
                    Pose::TreadWater => (-1.0, 0.0),
                    _ => (f32::from(u8::from(pose.origin_at_head())), 0.0),
                };
                r.body.poses[pose as usize] = PoseMeasures { middle_over_feet, follows_head, eye, head, cross_section, neck, sway };
                measured[pose as usize] = true;
                None
            }
            "start" => {
                let (at, pose) = (w.matrix()?, w.pose()?);
                r.start = Some((
                    at,
                    pose,
                    match w.of.next() {
                        None => In::Ship,
                        Some("outside") => In::World,
                        Some(x) => return Err(w.wrong(&format!("\"{x}\" is too much"))),
                    },
                ));
                None
            }
            "tick" => {
                r.tick_ms = w.whole()?;
                None
            }
            "ask" => {
                asked = Some(read_ask(&mut w)?);
                None
            }
            "got" => {
                let mut got = vec![];
                while let Some(x) = w.of.next() {
                    got.push(w.number_of(x)?);
                }
                asked.take().map(|ask| Line::Ask { ask, got })
            }
            "door" => Some(Line::Door { door: w.part()?, state: StateId(w.whole()?) }),
            "lift" => Some(Line::Lift { lift: w.part()?, stop: plain_name(w.word()?).into() }),
            "step" => {
                w.whole::<u32>()?;
                let (held, turn, look) = (Held::of_bits(w.whole()?), w.whole()?, w.whole()?);
                let mut does = vec![];
                while let Some(x) = w.of.next() {
                    does.push(read_does(x, &w)?);
                }
                Some(Line::Step(Wish { held, turn, look, does }))
            }
            "saw" => {
                w.whole::<u32>()?;
                let (at, velocity, head, pose, bits) = (w.matrix()?, w.three()?, w.number()?, w.pose()?, w.whole::<u32>()?);
                let on = |k: u32| bits >> k & 1 == 1;
                let (fall, room) = (w.number()?, w.part()?);
                Some(Line::Saw(Saw { at, velocity, head, pose, at_rest: on(0), blocked: on(1), on_ground: on(2), ladder_in_reach: on(3), gravity_well: on(4), outside: on(5), fall, room }))
            }
            "end" => break,
            _ => return Err(w.wrong(&format!("\"{first}\" begins no line"))),
        };
        w.end()?;
        r.lines.extend(line.map(|x| (i + 1, x)));
    }
    if !begun {
        return Err(SohError::new("The recorded walk is empty."));
    }
    if asked.is_some() {
        return Err(SohError::new("The recorded walk ends with a question that has no answer."));
    }
    // Half a body would be two people's.
    let group = |p: &Pose| if Pose::IN_WATER.contains(p) { 1 } else if Pose::AT_STATION.contains(p) { 2 } else if Pose::IN_FLIGHT.contains(p) { 3 } else { 0 };
    let of = |k: u8| Pose::ALL.iter().zip(measured).filter(move |(p, _)| group(p) == k).map(|(_, m)| m);
    if [0, 1, 2, 3].iter().any(|&k| of(k).any(|m| m) && of(k).any(|m| !m)) {
        return Err(SohError::new("The recorded walk measures its body in some poses and not in all of them."));
    }
    Ok(r)
}

// ------------------------------------------------------------------ out

fn hex(o: &mut String, x: f64) {
    let _ = write!(o, " {:016x}", x.to_bits());
}

fn hexes(o: &mut String, x: &[f64]) {
    x.iter().for_each(|x| hex(o, *x));
}

fn matrix(o: &mut String, m: &Mat4) {
    (0..16).for_each(|i| hex(o, m[i % 4 * 4 + i / 4]));
}

/// Which of an answer's numbers are counts, ids and flags, which are written whole.
fn is_whole(ask: &Ask, k: usize) -> bool {
    match ask {
        Ask::Room { .. } | Ask::Station { .. } | Ask::Door { .. } => true,
        Ask::Route { .. } => k == 0 || (k - 1) % 7 >= 3,
        Ask::Up { .. } | Ask::Rotation { .. } | Ask::Eye { .. } => false,
        Ask::Blocked { .. } | Ask::Ladder { .. } => k == 0,
        Ask::Floor { .. } => k == 0 || k == 5,
        Ask::Sight { .. } => k == 0 || k == 7,
    }
}

fn write_ask(o: &mut String, ask: &Ask) {
    o.push_str("ask ");
    match ask {
        Ask::Blocked { from, to } | Ask::Sight { from, to } | Ask::Route { from, to } => {
            o.push_str(match ask {
                Ask::Sight { .. } => "sight",
                Ask::Route { .. } => "route",
                _ => "blocked",
            });
            hexes(o, from);
            hexes(o, to);
        }
        Ask::Floor { at, up } => {
            o.push_str("floor");
            hexes(o, at);
            hexes(o, up);
        }
        Ask::Room { at } => {
            o.push_str("room");
            hexes(o, at);
        }
        Ask::Up { room, own, up } => {
            let _ = write!(o, "up {room} {}", u8::from(*own));
            hexes(o, up);
        }
        Ask::Ladder { at } => {
            o.push_str("ladder");
            hexes(o, at);
        }
        Ask::Rotation { x, y } => {
            o.push_str("rotation");
            hexes(o, x);
            hexes(o, y);
        }
        Ask::Station { room, at, up } => {
            let _ = write!(o, "station {room}");
            hexes(o, at);
            hexes(o, up);
        }
        Ask::Door { door } => {
            let _ = write!(o, "door {door}");
        }
        Ask::Eye { pose, tilt } => {
            let _ = write!(o, "eye {}", pose.name());
            hex(o, *tilt);
        }
    }
    o.push('\n');
}

fn write_does(o: &mut String, does: &Does) {
    let _ = match does {
        Does::Use => write!(o, " use"),
        Does::ProneOrStand => write!(o, " prone"),
        Does::SitOrStand => write!(o, " sit"),
        Does::KeepGoing => write!(o, " keep"),
        Does::SuitLight => write!(o, " light"),
        Does::Gear => write!(o, " gear"),
        Does::Door(id) => write!(o, " door:{id}"),
        Does::Lock(id) => write!(o, " lock:{id}"),
        Does::Lift { lift, stop } => write!(o, " lift:{lift}:{}", written_name(&stop.to_string())),
        Does::Lights { brighter } => write!(o, " lights:{}", if *brighter { "up" } else { "down" }),
    };
}

pub fn write(r: &Recording) -> String {
    let mut o = String::from("walk 1\n");
    let _ = writeln!(o, "by {}", r.by);
    if !r.ship_sha256.is_empty() {
        let _ = writeln!(o, "ship {}  {}", r.ship_sha256, r.ship_name);
    }
    let _ = writeln!(o, "setting {} {}", r.setting.name(), u8::from(r.gravity));
    if r.keys != KeySet::Modern {
        let _ = writeln!(o, "keys {}", r.keys.name());
    }
    if !r.order.is_empty() {
        o.push_str("order");
        r.order.iter().for_each(|id| {
            let _ = write!(o, " {id}");
        });
        o.push('\n');
    }
    let b = &r.body;
    let _ = write!(o, "body {}\nperson", written_name(&b.name));
    hexes(&mut o, &[b.walk_ft_s, b.jump_force, b.jump_under_ft_s, b.jump_stamina].map(f64::from));
    let _ = write!(o, " {}", b.stamina);
    hexes(&mut o, &[b.mass, b.head_thickness, f64::from(b.head_tilt[0]), f64::from(b.head_tilt[1]), f64::from(b.speed_mod), f64::from(b.cycle_s), f64::from(b.neck_leans)]);
    let _ = writeln!(o, " {}", u8::from(b.lives_in_water));
    if b.worn.suit || b.worn.helmet {
        let _ = writeln!(o, "wears {} {}", u8::from(b.worn.suit), u8::from(b.worn.helmet));
    }
    for (pose, m) in Pose::ALL.iter().zip(&b.poses) {
        let _ = write!(o, "measure {}", pose.name());
        hex(&mut o, f64::from(m.middle_over_feet));
        [m.eye, m.head, m.cross_section].iter().for_each(|x| hexes(&mut o, x));
        let _ = write!(o, " {}", m.neck.len());
        m.neck.iter().for_each(|x| hexes(&mut o, x));
        hexes(&mut o, &[f64::from(m.follows_head), f64::from(m.sway)]);
        o.push('\n');
    }
    if let Some((at, pose, parent)) = &r.start {
        o.push_str("start");
        matrix(&mut o, at);
        let _ = writeln!(o, " {}{}", pose.name(), if *parent == In::World { " outside" } else { "" });
    }
    let _ = writeln!(o, "tick {}", r.tick_ms);
    // A `saw` has the number of the step before it.
    let mut tick = 0u32;
    for (_, line) in &r.lines {
        match line {
            Line::Ask { ask, got } => {
                write_ask(&mut o, ask);
                o.push_str("got");
                for (k, x) in got.iter().enumerate() {
                    if is_whole(ask, k) {
                        let _ = write!(o, " {}", *x as i64);
                    } else {
                        hex(&mut o, *x);
                    }
                }
            }
            Line::Door { door, state } => {
                let _ = write!(o, "door {door} {}", state.0);
            }
            Line::Lift { lift, stop } => {
                let _ = write!(o, "lift {lift} {}", written_name(&stop.to_string()));
            }
            Line::Step(w) => {
                let _ = write!(o, "step {tick} {} {} {}", w.held.bits(), w.turn, w.look);
                w.does.iter().for_each(|d| write_does(&mut o, d));
                tick += 1;
            }
            Line::Saw(s) => {
                let _ = write!(o, "saw {}", tick.saturating_sub(1));
                matrix(&mut o, &s.at);
                hexes(&mut o, &s.velocity);
                hex(&mut o, s.head);
                let bits = [s.at_rest, s.blocked, s.on_ground, s.ladder_in_reach, s.gravity_well, s.outside].iter().enumerate().fold(0, |all, (k, on)| all | u32::from(*on) << k);
                let _ = write!(o, " {} {bits}", s.pose.name());
                hex(&mut o, s.fall);
                let _ = write!(o, " {}", s.room);
            }
        }
        o.push('\n');
    }
    o.push_str("end\n");
    o
}

// ------------------------------------------------------------------ compared

/// The design with its parts in the recording's order, those it doesn't name last. Where rooms, solids or ladders overlap the game takes the first
/// its hash has, which another run of it may have elsewhere; ours takes the first in part order. In the same order the two have to say the same.
pub fn in_its_order(r: &Recording, d: &Arc<Design>) -> Arc<Design> {
    if r.order.is_empty() {
        return d.clone();
    }
    let at: HashMap<PartId, usize> = r.order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let mut parts: Vec<_> = d.parts.iter().cloned().collect();
    parts.sort_by_key(|p| at.get(&p.id).copied().unwrap_or(usize::MAX));
    Design::made((*d.head).clone(), d.parts.after(parts.into()))
}

/// A name as a number that an f64 holds whole: FNV-1a of its UTF-8, the lowest 48 bits (a recorder of the game code (not in this repository) `NameNumber`).
pub fn name_number(name: &str) -> f64 {
    let h = name.bytes().fold(14_695_981_039_346_656_037u64, |h, b| (h ^ u64::from(b)).wrapping_mul(1_099_511_628_211));
    (h & 0xffff_ffff_ffff) as f64
}

impl Ask {
    /// The answer in full, with the part that blocks, which the text has no place for.
    fn told(&self, ask: &dyn Asks, s: &ShipStates, answer: &[f64]) -> Result<String, SohError> {
        let by = if let Ask::Blocked { from, to } = self { ask.blocked(s, from, to)?.and_then(|h| h.part) } else { None };
        Ok(by.map_or_else(|| format!("{answer:?}"), |id| format!("{answer:?} by part {id}")))
    }

    /// The answer here, in the form the text has it.
    pub fn answer(&self, ask: &dyn Asks, s: &ShipStates, of: &Arc<Measures>, ways: Option<&mut Ways>) -> Result<Vec<f64>, SohError> {
        let many = |parts: &[&[f64]]| parts.concat();
        Ok(match self {
            Ask::Blocked { from, to } => ask.blocked(s, from, to)?.map_or(vec![0.0], |h| many(&[&[1.0], &h.at, &h.normal])),
            Ask::Floor { at, up } => ask.floor(s, at, up)?.map_or(vec![0.0], |f| many(&[&[1.0, f.height], &f.normal, &[f64::from(u8::from(f.gravity_well))]])),
            Ask::Room { at } => {
                let id = match ask.room_at(s, at)? {
                    Where::Room { id, .. } => id.0,
                    _ => 0,
                };
                vec![f64::from(id), f64::from(u8::from(ask.in_hull(s, at)?))]
            }
            Ask::Up { room, own, up } => ask.up_in(s, *room, *own, up)?.to_vec(),
            Ask::Ladder { at } => ask.ladder(s, at)?.map_or(vec![0.0], |l| std::iter::once(1.0).chain((0..16).map(|i| l.stand[i % 4 * 4 + i / 4])).collect()),
            Ask::Rotation { x, y } => rotation_of_plane(x, y).to_vec(),
            Ask::Sight { from, to } => ask.sight(s, from, to)?.map_or(vec![0.0], |h| many(&[&[1.0], &h.at, &h.normal, &[h.part.map_or(0.0, |p| f64::from(p.0))]])),
            Ask::Station { room, at, up } => vec![ask.station(s, Some(*room).filter(|r| r.0 != 0), at, up)?.map_or(0.0, |p| f64::from(p.0))],
            // 0 for a door the ship hasn't got, as AuDoorStateHash::DoorState answers.
            Ask::Door { door } => vec![s.doors.get(door).map_or(0.0, |d| f64::from(d.state.0))],
            Ask::Route { from, to } => {
                let ways = ways.ok_or_else(|| SohError::new("Ways are asked for, and there is no ship to walk in."))?;
                // Each question has a tick of its own.
                ways.new_tick();
                // The game is asked for somebody no locked door stops.
                match ways.route(s, from, to, true)? {
                    Found::Way(joints) => {
                        let part = |p: Option<PartId>| p.map_or(0.0, |p| f64::from(p.0));
                        let one = |j: &super::crew::walk::Joint| {
                            let (lift, stop) = j.lift.as_ref().map_or((0.0, 0.0), |(id, stop)| (f64::from(id.0), name_number(&stop.to_string())));
                            [j.at[0], j.at[1], j.at[2], part(j.door), f64::from(u8::from(j.ladder)), lift, stop]
                        };
                        std::iter::once(joints.len() as f64).chain(joints.iter().flat_map(one)).collect()
                    }
                    Found::None { .. } | Found::Later => vec![-1.0],
                }
            }
            Ask::Eye { pose, tilt } => {
                let mut b = Body::standing(of.clone(), identity(), 0);
                b.pose = *pose;
                b.head = *tilt as f32;
                eye(&b).to_vec()
            }
        })
    }
}

fn set_door(s: &mut ShipStates, line: usize, door: PartId, state: StateId) -> Result<(), SohError> {
    let d: &mut Door = s.doors.get_mut(&door).ok_or_else(|| SohError::new(format!("Line {line} of the recorded walk names door {door}, which the ship hasn't got.")))?;
    d.state = state;
    s.changes += 1;
    Ok(())
}

fn set_lift(s: &mut ShipStates, lift: PartId, stop: &Text) {
    s.lifts.insert(lift, stop.clone());
    s.changes += 1;
}

/// The first number of the two lists that differs by more than `same`; a longer list differs where the shorter ends.
fn differ(theirs: &[f64], ours: &[f64], same: f64) -> Option<(usize, f64, f64)> {
    (0..theirs.len().max(ours.len())).find_map(|k| {
        let (a, b) = (theirs.get(k).copied(), ours.get(k).copied());
        let equal = matches!((a, b), (Some(a), Some(b)) if (a - b).abs() <= same);
        (!equal).then(|| (k, a.unwrap_or(f64::NAN), b.unwrap_or(f64::NAN)))
    })
}

/// The questions of a recording, asked here. Every one that differs. `states`: how the ship stands before the first `door` or `lift` line.
pub fn compare_answers(r: &Recording, ask: &dyn Asks, states: &ShipStates, mut ways: Option<Ways>) -> Result<Vec<Parted>, SohError> {
    let mut s = states.clone();
    let of = Arc::new(r.body.clone());
    let mut out = vec![];
    for (line, l) in &r.lines {
        match l {
            Line::Door { door, state } => set_door(&mut s, *line, *door, *state)?,
            Line::Lift { lift, stop } => set_lift(&mut s, *lift, stop),
            Line::Ask { ask: q, got } => {
                let answer = q.answer(ask, &s, &of, ways.as_mut())?;
                if let Some((k, theirs, ours)) = differ(got, &answer, SAME_ANSWER) {
                    out.push(Parted { line: *line, tick: None, what: format!("{q:?}, number {k} of {got:?}"), theirs, ours, all_of_ours: q.told(ask, &s, &answer)? });
                }
            }
            Line::Step(_) | Line::Saw(_) => {}
        }
    }
    Ok(out)
}

impl std::fmt::Display for Saw {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "at {:?} going {:?} head {} {}", place(&self.at), self.velocity, self.head, self.pose.name())?;
        let bits = [(self.at_rest, "at rest"), (self.blocked, "blocked"), (self.on_ground, "on the ground"), (self.ladder_in_reach, "ladder in reach"), (self.gravity_well, "gravity well"), (self.outside, "outside")];
        bits.iter().filter(|b| b.0).try_for_each(|b| write!(f, ", {}", b.1))?;
        write!(f, ", fall {}, room {}", self.fall, self.room)
    }
}

/// What is seen of the body now.
fn seen(run: &mut Run) -> Result<Saw, SohError> {
    run.look_round()?;
    let b = &run.you.body;
    Ok(Saw {
        at: b.at,
        velocity: b.velocity,
        head: f64::from(b.head),
        pose: b.pose,
        at_rest: b.at_rest,
        blocked: b.blocked,
        on_ground: b.on_ground(),
        ladder_in_reach: b.around.ladder_in_reach,
        gravity_well: b.around.gravity_well,
        outside: b.parent == In::World,
        fall: b.around.fall,
        room: b.room().unwrap_or(PartId(0)),
    })
}

/// The number of a `Saw` by its name, in the order they are compared: what is coarse first, as it says more.
fn numbers(s: &Saw) -> Vec<(&'static str, f64)> {
    let flag = |x: bool| f64::from(u8::from(x));
    let p = place(&s.at);
    let mut out = vec![("pose", s.pose as usize as f64), ("room", f64::from(s.room.0)), ("blocked", flag(s.blocked)), ("on the ground", flag(s.on_ground))];
    out.extend([("ladder in reach", flag(s.ladder_in_reach)), ("gravity well", flag(s.gravity_well)), ("outside", flag(s.outside)), ("at rest", flag(s.at_rest))]);
    out.extend([("x", p[0]), ("y", p[1]), ("z", p[2]), ("speed right", s.velocity[0]), ("speed ahead", s.velocity[1]), ("speed up", s.velocity[2])]);
    out.extend([("head tilt", s.head), ("fall", s.fall)]);
    out.extend([0, 1, 2, 4, 5, 6, 8, 9, 10].map(|k| ("the body's turn", s.at[k])));
    out
}

/// The recording's body, set where the recording starts.
fn begin(r: &Recording, run: &mut Run) {
    let b = &run.you.body;
    let (at, pose, parent) = r.start.unwrap_or((b.at, b.pose, b.parent));
    let mut body = Body::standing(Arc::new(r.body.clone()), at, run.now);
    body.pose = pose;
    body.parent = parent;
    run.you = You::new(body, r.keys);
    // The walks are recorded beside a star, not in the designer.
    run.own.outside.flight = Flight::Play;
    // The box ticks nobody's second: stamina goes and doesn't come back.
    run.next_body_second = Ms::MAX;
    // The ship is made in that moment.
    run.own.ship.lifts_moved = run.now;
    run.own.ship.next_second = run.now + run.own.ship.second_ms();
}

/// The steps played in `run`, compared tick by tick up to the first that parts by more than `SAME_WALK`: after that the two are on different ways.
/// The body is the recording's, set where that starts.
pub fn compare_walk(r: &Recording, run: &mut Run) -> Result<Option<Parted>, SohError> {
    if u64::from(r.tick_ms) != PLAYER_TICK_MS {
        return Err(SohError::new(format!("The recorded walk has ticks of {} ms, and Preview's are {PLAYER_TICK_MS} ms.", r.tick_ms)));
    }
    begin(r, run);
    // Nor does the box let any air out through an open hull door, and thinner air slows a runner less.
    let air = run.own.ship.air.clone();
    let mut tick = None;
    for (line, l) in &r.lines {
        match l {
            Line::Saw(theirs) => {
                let here = seen(run)?;
                let parted = numbers(theirs).into_iter().zip(numbers(&here)).find(|(a, b)| (a.1 - b.1).abs() > SAME_WALK || a.1.is_nan() != b.1.is_nan());
                if let Some(((what, theirs), (_, ours))) = parted {
                    return Ok(Some(Parted { line: *line, tick, what: what.to_owned(), theirs, ours, all_of_ours: format!("{here}, stamina {}, up {:?}, said {:?}", run.you.body.stamina, run.you.body.around.up, run.said) }));
                }
            }
            _ => {
                if play_line(run, *line, l)? {
                    run.own.ship.air.clone_from(&air);
                    tick = Some(tick.map_or(0, |t| t + 1));
                }
            }
        }
    }
    Ok(None)
}

/// Whether it was a tick.
fn play_line(run: &mut Run, line: usize, l: &Line) -> Result<bool, SohError> {
    match l {
        Line::Step(w) => {
            run.tick(w)?;
            return Ok(true);
        }
        Line::Door { door, state } => set_door(&mut run.own.ship.states, line, *door, *state)?,
        Line::Lift { lift, stop } => set_lift(&mut run.own.ship.states, *lift, stop),
        Line::Ask { .. } | Line::Saw(_) => return Ok(false),
    }
    run.you.body.stale = true;
    Ok(false)
}

/// Ten minutes of the ship's time: more at once would hold the worker for too long.
pub const PLAYED_TICKS: usize = 60_000;

/// The recording's steps, doors and lifts played in `run` from where it is, and written down again with a `saw` after each `every`th tick and after the last;
/// 0 for the last alone. The body stays the run's. Its questions are asked here and now, and get this ship's answers.
pub fn play(r: &Recording, run: &mut Run, every: u32) -> Result<Recording, SohError> {
    let ticks = r.lines.iter().filter(|l| matches!(l.1, Line::Step(_))).count();
    if u64::from(r.tick_ms) != PLAYER_TICK_MS {
        return Err(SohError::new(format!("The walk has ticks of {} ms, and Preview's are {PLAYER_TICK_MS} ms.", r.tick_ms)));
    }
    if ticks > PLAYED_TICKS {
        return Err(SohError::new(format!("The walk has {ticks} ticks, and at most {PLAYED_TICKS} are played at once.")));
    }
    run.look_round()?;
    let b = &run.you.body;
    let mut out = Recording {
        by: format!("drydock {}", env!("CARGO_PKG_VERSION")),
        ship_sha256: r.ship_sha256.clone(),
        ship_name: r.ship_name.clone(),
        setting: run.choices.setting,
        gravity: run.own.ship.gravity(&run.own.outside) != 0.0,
        order: vec![],
        body: (*b.of).clone(),
        keys: run.you.keys,
        start: Some((b.at, b.pose, b.parent)),
        tick_ms: r.tick_ms,
        lines: vec![],
    };
    let mut done = 0;
    for (line, l) in &r.lines {
        match l {
            Line::Saw(_) => {}
            Line::Ask { ask, .. } => {
                let got = ask.answer(&run.own.asks, &run.own.ship.states, &run.you.body.of, Some(&mut run.own.crew.ways))?;
                out.lines.push((0, Line::Ask { ask: *ask, got }));
            }
            _ => {
                out.lines.push((0, l.clone()));
                if play_line(run, *line, l)? {
                    done += 1;
                    if done == ticks || every > 0 && done % every as usize == 0 {
                        out.lines.push((0, Line::Saw(seen(run)?)));
                    }
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::container::unpack_file;
    use crate::format::design::decode_design;
    use crate::preview::asks::ShipAsks;
    use crate::preview::finalized::running_copy;
    use crate::preview::ship::Ship;
    use std::collections::BTreeMap;

    /// A world that answers nothing, for questions that need none.
    struct Nowhere;
    impl Asks for Nowhere {
        fn blocked(&self, _: &ShipStates, _: &Vec3, _: &Vec3) -> Result<Option<crate::preview::asks::Hit>, SohError> {
            Ok(None)
        }
        fn room_at(&self, _: &ShipStates, _: &Vec3) -> Result<Where, SohError> {
            Ok(Where::Outside)
        }
        fn up_in(&self, _: &ShipStates, _: PartId, _: bool, up: &Vec3) -> Result<Vec3, SohError> {
            Ok(*up)
        }
        fn floor(&self, _: &ShipStates, _: &Vec3, _: &Vec3) -> Result<Option<crate::preview::asks::Floor>, SohError> {
            Ok(None)
        }
        fn ladder(&self, _: &ShipStates, _: &Vec3) -> Result<Option<crate::preview::asks::Ladder>, SohError> {
            Ok(None)
        }
        fn in_hull(&self, _: &ShipStates, _: &Vec3) -> Result<bool, SohError> {
            Ok(false)
        }
    }

    /// The unfinished body of generation 4, male and female, as the game measured it: the walks in recorded/walks were made with the male one. Those of the poses in water after the others.
    const GENERATION_4: [[&str; 2]; 2] = [
        [include_str!("recorded/default-human.txt"), include_str!("recorded/default-human-in-water.txt")],
        [include_str!("recorded/default-human-female.txt"), include_str!("recorded/default-human-female-in-water.txt")],
    ];

    /// The eye goes with the head's tilt as the game's does, where the neck shares it out.
    #[test]
    fn the_eye_nods_as_the_games_does() {
        for [dry, water] in GENERATION_4 {
            for (text, asked) in [(dry, Pose::ALL.len() - Pose::IN_WATER.len() - Pose::AT_STATION.len() - Pose::IN_FLIGHT.len()), (water, Pose::IN_WATER.len())] {
                let r = read(text).unwrap();
                assert_eq!(r.lines.len(), asked * 7);
                let parted = compare_answers(&r, &Nowhere, &ShipStates::default(), None).unwrap();
                // The game tilts by matrices of an f32's angle; ours turns the point.
                assert!(parted.iter().all(|p| (p.theirs - p.ours).abs() < 1e-6), "{parted:#?}");
            }
        }
    }

    #[test]
    fn a_walk_is_read_as_it_was_written() {
        let text = "walk 1\nby hand\nship ab  The%20ship.SoH\nsetting space 0\nstep 0 1 -300 7 use lift:12:Deck%20%232 lights:up\nask blocked 0 0 0 1.5 0 0\ngot 0\ndoor 3 1\nstep 1 512 0 0\nend\n";
        let once = write(&read(text).unwrap());
        assert_eq!(once, write(&read(&once).unwrap()));
        assert!(once.contains("step 0 1 -300 7 use lift:12:Deck%20%232 lights:up\n") && once.contains("step 1 512 0 0\n") && once.contains("got 0\ndoor 3 1\n"), "{once}");
        assert!(read("walk 1\nstep 0 1 0 0 fly\n").unwrap_err().message.contains("fly"));
        assert!(read("walk 1\nask room 0 0 0\nstep 0 0 0 0\n").is_err());
    }

    /// What the game answered about real ships (a recorder of the game code (not in this repository)), asked here: every `*.walk` in the folder `DRYDOCK_WALKS` names, with the ships in
    /// `DRYDOCK_SAMPLES`. a recorder of the game code (not in this repository) says how.
    #[test]
    #[ignore = "needs DRYDOCK_WALKS and DRYDOCK_SAMPLES"]
    fn the_ship_answers_as_the_games_does() {
        let (walks, ships) = (folder("DRYDOCK_WALKS"), folder("DRYDOCK_SAMPLES"));
        let mut files: Vec<_> = std::fs::read_dir(&walks).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|x| x == "walk")).collect();
        files.sort();
        assert!(!files.is_empty(), "no walks in {}", walks.display());
        let mut wrong = 0;
        for f in files {
            let r = read(&std::fs::read_to_string(&f).unwrap()).unwrap_or_else(|e| panic!("{}: {}", f.display(), e.message));
            let t = std::time::Instant::now();
            let parted = if r.ship_name.is_empty() {
                compare_answers(&r, &Nowhere, &ShipStates::default(), None).unwrap()
            } else {
                let name = plain_name(&r.ship_name);
                let (data, _) = unpack_file(&std::fs::read(ships.join(&name)).unwrap()).unwrap();
                let copy = in_its_order(&r, &running_copy(&decode_design(&data).unwrap()).unwrap().design);
                let report = crate::checks::report::build_ship_report(&copy, &Default::default()).unwrap().unwrap();
                let ship = Ship::cold(&copy, &report).unwrap();
                compare_answers(&r, &ShipAsks::new(&copy).unwrap(), &ship.states, Some(Ways::new(&copy))).unwrap()
            };
            let kind = |what: &str| what.split([' ', '{']).next().unwrap_or_default().to_owned();
            let mut of: BTreeMap<String, (usize, usize)> = BTreeMap::new();
            r.lines.iter().for_each(|l| {
                if let Line::Ask { ask, .. } = &l.1 {
                    of.entry(kind(&format!("{ask:?}"))).or_default().0 += 1;
                }
            });
            parted.iter().for_each(|p| of.entry(kind(&p.what)).or_default().1 += 1);
            println!("{}: {:?} in {:?}", f.file_name().unwrap_or_default().to_string_lossy(), of, t.elapsed());
            for k in of.keys() {
                parted.iter().filter(|p| kind(&p.what) == *k).take(12).for_each(|p| println!("  line {}: {} ours {}", p.line, p.what, p.all_of_ours));
            }
            wrong += parted.len();
        }
        assert_eq!(wrong, 0);
    }

    /// Whole walks of the game's own person, played here: every `steps/*.walk` of the same folder. A walk is right as far as it goes the game's way.
    #[test]
    #[ignore = "needs DRYDOCK_WALKS and DRYDOCK_SAMPLES"]
    fn a_walk_goes_as_the_games_does() {
        walks_go_alike(&folder("DRYDOCK_WALKS").join("steps"));
    }

    /// A handful of them, one a kind, kept with the code (recorded/walks).
    #[test]
    #[ignore = "needs DRYDOCK_SAMPLES"]
    fn the_kept_walks_go_as_the_games_did() {
        walks_go_alike(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/preview/recorded/walks"));
    }

    /// The ship is cold as there, also while the stations work: life support holds everybody down without power (`Power::life_support`).
    /// Whole crews of the game's own people: every `crews/*.walk` of the same folder.
    #[test]
    #[ignore = "needs DRYDOCK_WALKS and DRYDOCK_SAMPLES"]
    fn a_crew_goes_as_the_games_does() {
        use crate::preview::camera::View;
        use crate::preview::run::{Choices, Entry};
        use crate::checks::geometry_checks::screen_center;
        use crate::preview::crew::{board, places::Berth};
        let (mut wrong, mut people) = (0, 0);
        for f in walks_in(&folder("DRYDOCK_WALKS").join("crews")) {
            let r = crew::read_crew(&std::fs::read_to_string(&f).unwrap()).unwrap_or_else(|e| panic!("{}: {}", f.display(), e.message));
            let (data, _) = unpack_file(&std::fs::read(folder("DRYDOCK_SAMPLES").join(crew::ship_of(&r))).unwrap()).unwrap();
            let entry = Entry { eye: [0.0; 3], toward: [0.0, 1.0, 0.0], looked_at: None, aboard: true };
            let choices = Choices { setting: r.of.setting, power_on: false, view: View::First, views: Default::default(), body: Character::DEFAULT_HUMAN, keys: r.of.keys, starlight: None };
            let (mut run, ..) = Run::enter(&in_its_order(&r.of, &decode_design(&data).unwrap()), choices, &entry).unwrap();
            // The recorder has an officer at the captain's berth as well, which here is the user's.
            let captains: Vec<Berth> = r
                .people
                .iter()
                .filter(|p| run.own.crew.places.berth(p.berth).is_none())
                .map(|p| Berth { part: p.berth, role: p.role, at: screen_center(run.own.copy.design.parts.iter().find(|x| x.id == p.berth).unwrap()).unwrap() })
                .collect();
            if !captains.is_empty() {
                println!("{}: with the captain's berth {:?}", f.display(), captains.iter().map(|b| b.part).collect::<Vec<_>>());
                run.own.crew.places.berths.extend(captains);
                run.own.crew.places.berths.sort_by_key(|b| b.part);
                run.own.crew.people = board::board(&run.own.crew.places, &Character::DEFAULT_HUMAN, &mut run.own.crew.dice).unwrap();
            }
            let (parted, came) = crew::compare_crew(&r, &mut run).unwrap();
            println!("{}: {} people, {} steps, {} parted", f.display(), r.people.len(), r.steps.len(), parted.len());
            parted.iter().for_each(|p| println!("  {:?} line {}: {} theirs {} ours {}\n    {}", p.tick, p.line, p.what, p.theirs, p.ours, p.all_of_ours));
            came.iter().for_each(|c| println!("  {c}"));
            println!("{}: {} of {} came to the same", f.display(), came.iter().filter(|c| c.alike()).count(), came.len());
            wrong += came.iter().filter(|c| !c.alike()).count();
            people += came.len();
        }
        // One who sways as they walk is near enough a thought sooner or later, and with a place just at the limit goes another way from there: 4 of Draco's 12, of 81 in all.
        println!("{} of {people} came to the same", people - wrong);
        assert!(people > 0 && wrong * 20 <= people, "{wrong} of {people}");
    }

    /// The game's bodies: every `figures/*.walk` of the same folder.
    #[test]
    #[ignore = "needs DRYDOCK_WALKS"]
    fn a_body_stands_as_the_games_does() {
        crate::figure::skin3::tests::bodies();
        let mut wrong = 0;
        for f in walks_in(&folder("DRYDOCK_WALKS").join("figures")) {
            let r = figure::read_figure(&std::fs::read_to_string(&f).unwrap()).unwrap_or_else(|e| panic!("{}: {}", f.display(), e.message));
            let parted = figure::compare_figure(&r).unwrap();
            println!("{}: {} sets of bones, {} skins, {} parted", f.display(), r.bones.len(), r.skins.len(), parted.len());
            parted.iter().take(12).for_each(|p| println!("  line {}: {} theirs {} ours {} {}", p.line, p.what, p.theirs, p.ours, p.all_of_ours));
            wrong += parted.len();
        }
        assert_eq!(wrong, 0);
    }

    fn walks_in(at: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut files: Vec<_> = std::fs::read_dir(at).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|x| x == "walk")).collect();
        files.sort();
        assert!(!files.is_empty(), "nothing in {}", at.display());
        files
    }

    fn folder(name: &str) -> std::path::PathBuf {
        std::env::var(name).unwrap_or_else(|_| panic!("{name} names no folder, so nothing was compared")).into()
    }

    fn walks_go_alike(walks: &std::path::Path) {
        use crate::preview::camera::View;
        use crate::preview::run::{Choices, Entry};
        let ships = folder("DRYDOCK_SAMPLES");
        let mut files: Vec<_> = std::fs::read_dir(walks).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|x| x == "walk")).collect();
        files.sort();
        assert!(!files.is_empty(), "no walks in {}", walks.display());
        let mut at: Option<(String, Run, Ship)> = None;
        let (mut wrong, mut ticks, mut whole) = (0, 0, 0);
        for f in &files {
            let name = f.file_name().unwrap_or_default().to_string_lossy();
            let r = read(&std::fs::read_to_string(f).unwrap()).unwrap_or_else(|e| panic!("{name}: {}", e.message));
            let world = format!("{} {}", r.setting.name(), r.ship_name);
            if at.as_ref().is_none_or(|a| a.0 != world) {
                let (data, _) = unpack_file(&std::fs::read(ships.join(plain_name(&r.ship_name))).unwrap()).unwrap();
                let eye = r.start.map_or([0.0; 3], |s| place(&s.0));
                let entry = Entry { eye, toward: [eye[0], eye[1] + 1.0, eye[2]], looked_at: None, aboard: true };
                let (run, ..) = Run::enter(&in_its_order(&r, &decode_design(&data).unwrap()), Choices { setting: r.setting, power_on: false, view: View::First, views: Default::default(), body: Character::DEFAULT_HUMAN, keys: r.keys, starlight: None }, &entry).unwrap();
                let ship = run.own.ship.clone();
                at = Some((world, run, ship));
            }
            let Some((_, run, ship)) = &mut at else { unreachable!() };
            assert_eq!(run.own.ship.gravity(&run.own.outside) != 0.0, r.gravity, "{name}: gravity aboard");
            run.own.ship = ship.clone();
            let steps = r.lines.iter().filter(|l| matches!(l.1, Line::Saw(_))).count();
            match compare_walk(&r, run).unwrap() {
                None => {
                    whole += 1;
                    ticks += steps;
                    // Not for the one by an open ramp: `play` lets the air out there, and comparing keeps it.
                    if name.starts_with("ramp") {
                        println!("{name}: not played again");
                        continue;
                    }
                    // Played (preview.play), written, read and walked once more: the same walk.
                    run.own.ship = ship.clone();
                    begin(&r, run);
                    let again = read(&write(&play(&r, run, 7).unwrap())).unwrap();
                    run.own.ship = ship.clone();
                    let parted = compare_walk(&again, run).unwrap();
                    assert!(parted.is_none(), "{name}, played: {parted:?}");
                }
                Some(p) => {
                    wrong += 1;
                    ticks += p.tick.unwrap_or(0) as usize;
                    println!("{name}: tick {:?} of {steps}, line {}: {} theirs {} ours {}", p.tick, p.line, p.what, p.theirs, p.ours);
                    println!("    ours: {}", p.all_of_ours);
                }
            }
        }
        println!("{whole} of {} walks the same to the end, {ticks} ticks the same", files.len());
        assert_eq!(wrong, 0);
    }
}
