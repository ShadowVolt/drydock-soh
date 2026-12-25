// SPDX-License-Identifier: MIT
//! Recorded fights: what the game's own functions did when a round met a ship (a recorder of the game code (not in this repository), whose head says what that stands on), read for the cases of hit.rs, blast.rs, thrown.rs and hurt.rs. It reads them;
//! single hits, runs of hits and the shield's seconds are compared in its cases. Text, a line each, numbers and names as in preview/recording.rs: 16 hex digits are the bits of an f64, `#` begins a remark. Sides of a shield are 0 to 5: front, back, left, right, top, bottom.
//! ```text
//! fight 1
//! by OpenShoresMain@063e763
//! ship <sha256 of the .SoH>  <file name>
//! tick 33
//! bubble <middle 3> <radii 3> <the ship's rough radius>       `meet::Shape`
//! aim <place 3>                                               TargetLocation
//! toughness <hull module> <its quality> <armor level> <structure's hits> <shield module, 0 for none> <its quality> <units of a full side> <units a point of damage takes>      again with its systems wherever the ship was fitted otherwise
//! system <structural: 0 or 1> <kind> <part, 0 for none> <module> <hits>       in the order of the game's hash, by which a system is drawn while all are whole. A new `toughness` begins the list anew
//! lies <matrix>                                               the ship, for all that follows
//! sides <charge 6> <seconds down 6>                           before the next burst, hit or second. The ship is whole then, but for `hurt`
//! hurt <n> (<kind> <part> <hits>)*                            damage it has before the hit
//! case <round> <quality> <count> <pieces> <from a turret>     a hit by itself: 0 both effects, 1 the first alone, 2 the second alone, 3 both halved
//! burst <round> <quality> <count> <what> <there> <place 3> <matrix> <n> (<faces> <throw>)* <hits>      a body's end, or a beam's
//! hit <side, or -1 for the hull> <at 3> <from 3> <the weapon's id> <effect> <faces> <more> <effect> <faces> <more>       in the ship's frame; the second effect 0 when there is none
//! dice <n> (<faces> <throw>)*                                 of this hit, in order; what a throw adds is in it; 0 faces is 32 bits as they come
//! got <critical> <shield, armor, through: first effect> <the same: second>         before a stun is quartered
//! went <n> (<kind> <part> <hits>)*                            to which systems, in order
//! left <damage to the structure> <that side's charge> <its seconds down> <ms of stun left> <on fire> <acid> <destroyed>        after the hit
//! rest <n> (<faces> <throw>)*                                 thrown after a burst's last hit: a plain effect that went to the star
//! run <framework in 100> <count>                              hits one after another on the hull with no mending between; only the first runs have their hits
//! ended <framework in 100> <hits it took> <structure's hits> <those of hull, fuel and hold> <damage at the end>
//! second <units there are>                                    ShieldStabilize and ShieldCharge on `sides`; the next `sides` is what came of it
//! took <units>
//! bay <its range> <its units> <the sensors' quality>          of the ship that fires the beams below
//! beam <lens> <quality> <units> <ms> <what> <where its line ended 3> <target> <shooter> <target's matrix> <shooter's matrix> <emitter 3> <aim 3> <n> (<faces> <throw>)* <hits>      a bay's beam: the two ships at the trigger, a matrix and a way each, then where they lay when it left, `ms` later
//! end
//! ```
//! Of a beam the line's end, the emitter and the aim are in the shooter's frame, the ways in space, ft/s. `what`: a side of the shield, -1 the hull, -6 nothing of the target, and then the hit is recorded at the old aim and on the hull. No hits: the die, d1000, was above the chance.
//! `what`: -5 its way was blocked and it burst for the star or world it flew in, -4 a dud, -3 burst by its own collision and for nobody, -2 nothing met; for the ship -1 on the hull, else in the shield at that side.
//! `there`: 1 when the burst is where the body lies. The matrix is the body's when it burst, its own axis z; the dice of the burst line are the dud's roll.
//! `case`, `counts`, `bursts`, `shares`, `from`, `ticks`, `masses`, `passed` and `beams` with other words are the summaries wave-3/fight-box/sum.py shows; the reader passes over them (a `case` of two words is one).

use crate::format::errors::SohError;
use crate::model::mat4::Mat4;
use crate::vec3::Vec3;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Fights {
    pub ship_sha256: String,
    pub ship_name: String,
    pub middle: Vec3,
    pub radii: Vec3,
    pub radius_ft: f64,
    pub aim: Vec3,
    /// With the line each stands on.
    pub lines: Vec<(usize, Line)>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Line {
    Ship(Fitted),
    Lies(Mat4),
    Sides(Sides),
    Hurt(Vec<Harm>),
    Case(Case),
    /// Its hits are in it, and what was thrown after them.
    Burst(Burst),
    /// A hit by itself, after `Case`, or of a `Run`.
    Hit(Hit),
    Run { framework: u32, count: u32 },
    Ended { framework: u32, hits: u32, structure: u32, systems: u32, damage: u32 },
    Second { there_are: f64, took: f64 },
    Bay { range_ft: f64, units: f64, sensor_q: u8 },
    Beam(Box<Beam>),
}

/// A bay's beam whose target may have moved since the trigger.
#[derive(Clone, PartialEq, Debug)]
pub struct Beam {
    pub lens: u16,
    pub quality: u8,
    pub units: f64,
    /// From the trigger to the beam.
    pub ms: u32,
    pub what: i8,
    pub ended: Vec3,
    /// The target and the ship that fires, at the trigger, each with its way in space.
    pub first: [(Mat4, Vec3); 2],
    /// Where they lie when the beam leaves.
    pub then: [Mat4; 2],
    pub emitter: Vec3,
    pub aim: Vec3,
    pub chance: Vec<Throw>,
    pub hits: Vec<Hit>,
}

/// The ship as it was fitted for what follows.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Fitted {
    pub hull: u16,
    pub hull_q: u8,
    pub armor_level: f64,
    pub structure: u32,
    pub shield: Option<u16>,
    pub shield_q: u8,
    pub side_units: f64,
    pub units_a_point: f64,
    pub systems: Vec<Drawable>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Drawable {
    pub structural: bool,
    pub kind: u8,
    pub part: u32,
    pub module: u16,
    pub hits: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sides {
    pub charge: [f64; 6],
    pub down: [u8; 6],
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Harm {
    pub kind: u8,
    pub part: u32,
    pub hits: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Case {
    pub round: u16,
    pub quality: u8,
    pub count: u32,
    pub pieces: u8,
    pub from_turret: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Throw {
    pub faces: u32,
    pub result: i32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Burst {
    pub round: u16,
    pub quality: u8,
    pub count: u32,
    pub what: i8,
    pub there: bool,
    pub at: Vec3,
    pub body: Mat4,
    pub dud: Vec<Throw>,
    pub hits: Vec<Hit>,
    pub rest: Vec<Throw>,
}

/// An effect of the weapon as the hit had it: its number in the game, and its die.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Effect {
    pub effect: u8,
    pub faces: i32,
    pub more: i32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Hit {
    /// None for the hull.
    pub side: Option<u8>,
    pub at: Vec3,
    pub from: Vec3,
    pub weapon: u16,
    pub effects: [Effect; 2],
    pub dice: Vec<Throw>,
    pub crits: u8,
    /// Shield, armor and what got through, of each effect.
    pub got: [[u32; 3]; 2],
    pub went: Vec<Harm>,
    pub structure_damage: u32,
    pub charge: f64,
    pub down: u8,
    pub stun_ms: i64,
    pub on_fire: bool,
    pub acid: bool,
    pub destroyed: bool,
}

pub(super) struct Words<'a> {
    pub(super) line: usize,
    pub(super) of: std::str::SplitAsciiWhitespace<'a>,
}

impl<'a> Words<'a> {
    pub(super) fn wrong(&self, what: &str) -> SohError {
        SohError::new(format!("Line {} of the recorded fight: {what}.", self.line))
    }
    pub(super) fn word(&mut self) -> Result<&'a str, SohError> {
        self.of.next().ok_or_else(|| self.wrong("something is missing at its end"))
    }
    pub(super) fn number(&mut self) -> Result<f64, SohError> {
        let w = self.word()?;
        let bits = if w.len() == 16 { u64::from_str_radix(w, 16).ok() } else { None };
        bits.map(f64::from_bits).or_else(|| w.parse().ok()).filter(|x| x.is_finite()).ok_or_else(|| self.wrong(&format!("\"{w}\" isn't a number")))
    }
    pub(super) fn whole<T: std::str::FromStr>(&mut self) -> Result<T, SohError> {
        let w = self.word()?;
        w.parse().map_err(|_| self.wrong(&format!("\"{w}\" isn't a whole number that fits here")))
    }
    pub(super) fn flag(&mut self) -> Result<bool, SohError> {
        Ok(self.whole::<u8>()? != 0)
    }
    pub(super) fn place(&mut self) -> Result<Vec3, SohError> {
        Ok([self.number()?, self.number()?, self.number()?])
    }
    /// Column by column in the file, as in preview/seconds.rs.
    pub(super) fn matrix(&mut self) -> Result<Mat4, SohError> {
        let mut m = [0.0; 16];
        for i in 0..16 {
            m[i % 4 * 4 + i / 4] = self.number()?;
        }
        Ok(m)
    }
    pub(super) fn many<T>(&mut self, one: impl Fn(&mut Self) -> Result<T, SohError>) -> Result<Vec<T>, SohError> {
        let n: usize = self.whole()?;
        (0..n).map(|_| one(self)).collect()
    }
    pub(super) fn throws(&mut self) -> Result<Vec<Throw>, SohError> {
        self.many(|w| Ok(Throw { faces: w.whole()?, result: w.whole()? }))
    }
    pub(super) fn harms(&mut self) -> Result<Vec<Harm>, SohError> {
        self.many(|w| Ok(Harm { kind: w.whole()?, part: w.whole()?, hits: w.whole()? }))
    }
    pub(super) fn effect(&mut self) -> Result<Effect, SohError> {
        Ok(Effect { effect: self.whole()?, faces: self.whole()?, more: self.whole()? })
    }
    pub(super) fn three(&mut self) -> Result<[u32; 3], SohError> {
        Ok([self.whole()?, self.whole()?, self.whole()?])
    }
}

pub(super) struct Lines<'a> {
    pub(super) of: std::iter::Enumerate<std::str::Lines<'a>>,
}

impl<'a> Lines<'a> {
    /// The next line that says anything: its first word, and the others.
    pub(super) fn next(&mut self) -> Option<(&'a str, Words<'a>)> {
        self.of.by_ref().find_map(|(i, l)| {
            let mut w = Words { line: i + 1, of: l.split('#').next().unwrap_or_default().split_ascii_whitespace() };
            Some((w.of.next()?, w))
        })
    }
    pub(super) fn must(&mut self, first: &str) -> Result<Words<'a>, SohError> {
        match self.next() {
            Some((f, w)) if f == first => Ok(w),
            Some((f, w)) => Err(w.wrong(&format!("\"{first}\" should stand here and not \"{f}\""))),
            None => Err(SohError::new(format!("The recorded fight ends where \"{first}\" should follow."))),
        }
    }
}

pub(super) fn read_hit(mut w: Words<'_>, lines: &mut Lines<'_>) -> Result<Hit, SohError> {
    let side = u8::try_from(w.whole::<i8>()?).ok();
    // A collision has the number -32 for its weapon: no round has it, however it is read.
    let (at, from, weapon, effects) = (w.place()?, w.place()?, w.whole::<i32>()? as u16, [w.effect()?, w.effect()?]);
    let dice = lines.must("dice")?.throws()?;
    let mut g = lines.must("got")?;
    let (crits, got) = (g.whole()?, [g.three()?, g.three()?]);
    let went = lines.must("went")?.harms()?;
    let mut l = lines.must("left")?;
    Ok(Hit {
        side,
        at,
        from,
        weapon,
        effects,
        dice,
        crits,
        got,
        went,
        structure_damage: l.whole()?,
        charge: l.number()?,
        down: l.whole()?,
        stun_ms: l.whole()?,
        on_fire: l.flag()?,
        acid: l.flag()?,
        destroyed: l.flag()?,
    })
}

fn read_burst(mut w: Words<'_>, lines: &mut Lines<'_>) -> Result<Burst, SohError> {
    let (round, quality, count, what, there) = (w.whole()?, w.whole()?, w.whole()?, w.whole()?, w.flag()?);
    let (at, body, dud) = (w.place()?, w.matrix()?, w.throws()?);
    let hits = (0..w.whole::<usize>()?).map(|_| lines.must("hit").and_then(|h| read_hit(h, lines))).collect::<Result<_, _>>()?;
    let rest = lines.must("rest")?.throws()?;
    Ok(Burst { round, quality, count, what, there, at, body, dud, hits, rest })
}

fn read_beam(mut w: Words<'_>, lines: &mut Lines<'_>) -> Result<Beam, SohError> {
    Ok(Beam {
        lens: w.whole()?,
        quality: w.whole()?,
        units: w.number()?,
        ms: w.whole()?,
        what: w.whole()?,
        ended: w.place()?,
        first: [(w.matrix()?, w.place()?), (w.matrix()?, w.place()?)],
        then: [w.matrix()?, w.matrix()?],
        emitter: w.place()?,
        aim: w.place()?,
        chance: w.throws()?,
        hits: (0..w.whole::<usize>()?).map(|_| lines.must("hit").and_then(|h| read_hit(h, lines))).collect::<Result<_, _>>()?,
    })
}

pub fn read(text: &str) -> Result<Fights, SohError> {
    let mut r = Fights::default();
    let mut lines = Lines { of: text.lines().enumerate() };
    if lines.must("fight")?.whole::<u32>()? != 1 {
        return Err(SohError::new("A recorded fight begins with \"fight 1\"."));
    }
    let mut whole = false;
    while let Some((first, mut w)) = lines.next() {
        let at = w.line;
        let line = match first {
            "end" => {
                whole = true;
                break;
            }
            "ship" => {
                r.ship_sha256 = w.word()?.to_owned();
                r.ship_name = w.word()?.replace("%20", " ").replace("%23", "#").replace("%25", "%");
                continue;
            }
            "tick" => {
                if w.whole::<u32>()? != 33 {
                    return Err(w.wrong("a tick is 33 ms"));
                }
                continue;
            }
            "bubble" => {
                (r.middle, r.radii, r.radius_ft) = (w.place()?, w.place()?, w.number()?);
                continue;
            }
            "aim" => {
                r.aim = w.place()?;
                continue;
            }
            "system" => {
                let s = Drawable { structural: w.flag()?, kind: w.whole()?, part: w.whole()?, module: w.whole()?, hits: w.whole()? };
                match r.lines.last_mut() {
                    Some((_, Line::Ship(f))) => f.systems.push(s),
                    _ => return Err(w.wrong("a system stands after the ship's toughness")),
                }
                continue;
            }
            "toughness" => {
                let (hull, hull_q, armor_level, structure) = (w.whole()?, w.whole()?, w.number()?, w.whole()?);
                let shield = Some(w.whole()?).filter(|m| *m != 0);
                Line::Ship(Fitted { hull, hull_q, armor_level, structure, shield, shield_q: w.whole()?, side_units: w.number()?, units_a_point: w.number()?, systems: vec![] })
            }
            "lies" => Line::Lies(w.matrix()?),
            "sides" => {
                let mut s = Sides { charge: [0.0; 6], down: [0; 6] };
                for c in &mut s.charge {
                    *c = w.number()?;
                }
                for d in &mut s.down {
                    *d = w.whole()?;
                }
                Line::Sides(s)
            }
            "hurt" => Line::Hurt(w.harms()?),
            // One of two words begins a table of counts.
            "case" if w.of.clone().count() == 5 => Line::Case(Case { round: w.whole()?, quality: w.whole()?, count: w.whole()?, pieces: w.whole()?, from_turret: w.flag()? }),
            "burst" => Line::Burst(read_burst(w, &mut lines)?),
            "hit" => Line::Hit(read_hit(w, &mut lines)?),
            "run" => Line::Run { framework: w.whole()?, count: w.whole()? },
            "ended" => Line::Ended { framework: w.whole()?, hits: w.whole()?, structure: w.whole()?, systems: w.whole()?, damage: w.whole()? },
            "second" => Line::Second { there_are: w.number()?, took: lines.must("took")?.number()? },
            "bay" => Line::Bay { range_ft: w.number()?, units: w.number()?, sensor_q: w.whole()? },
            "beam" => Line::Beam(Box::new(read_beam(w, &mut lines)?)),
            "by" | "beams" | "case" | "counts" | "bursts" | "shares" | "from" | "ticks" | "masses" | "passed" => continue,
            _ => return Err(w.wrong(&format!("\"{first}\" is no word of a recorded fight"))),
        };
        r.lines.push((at, line));
    }
    if whole { Ok(r) } else { Err(SohError::new("The recorded fight has no end: its run was cut short.")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fight::Target;
    use crate::checks::report::build_ship_report;
    use crate::checks::rounds::{round_info, WeaponEffect};
    use crate::format::parts::PartId;
    use crate::format::container::unpack_file;
    use crate::format::design::decode_design;
    use crate::preview::asks::ShipAsks;
    use crate::preview::crew::dice::Dice;
    use crate::preview::fight::arms::{Weapon, Which};
    use crate::preview::fight::hit::{hit, Struck};
    use crate::preview::fight::hurt::{is_structural, Harmable, Hurt, Stun, CONDITIONS_MS};
    use crate::preview::fight::meet::On;
    use crate::preview::fight::blast::{self, burst};
    use crate::preview::fight::foe::Foe;
    use crate::preview::fight::party::Crewed;
    use crate::preview::fight::{Field, Party, Who};
    use crate::preview::finalized::running_copy;
    use crate::preview::frames::Lies;
    use crate::preview::ship::Ship;
    use crate::preview::works::{charge_sides, Side, SysId};

    const SIDES: [Side; 6] = [Side::Front, Side::Back, Side::Left, Side::Right, Side::Top, Side::Bottom];
    /// The ways three systems can stand in the game's hash: hull, hold and fuel.
    const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];

    /// The ship as it was fitted, whole. Hull, hold and fuel first.
    fn whole(f: &Fitted, radius_ft: f64) -> Hurt {
        let of = Target {
            hull: f.hull,
            hull_q: f.hull_q.into(),
            armor_level: f.armor_level,
            structure: f.structure.into(),
            systems: None,
            shield: f.shield,
            shield_q: f.shield_q.into(),
            side_units: f.side_units,
            radius_ft,
        };
        let mut systems: Vec<_> = f.systems.iter().map(|s| Harmable { id: SysId { system: s.kind, which: PartId(s.part as u16) }, most: s.hits, hurt: 0, burned: 0 }).collect();
        systems.sort_by_key(|s| !is_structural(s.id));
        Hurt { of, systems, down: [0; 6], stun: Stun::default(), on_fire: false, acid: None, conditions_at: CONDITIONS_MS, ended: None }
    }

    /// Whether ours throws the die the game had, as faces and what is added.
    fn throws(w: &Weapon, theirs: &Hit) -> bool {
        let ours = [Some(&w.dice.first), w.dice.second.as_ref()].map(|d| d.map_or((0, 0), |d| (d.faces as i32, d.mod_ as i32)));
        ours == theirs.effects.map(|e| (e.faces, e.more))
    }

    /// One hit with the game's dice, on a copy of the ship; what of it isn't the game's.
    fn differs(theirs: &Hit, w: &Weapon, hurt: &mut Hurt, charge: &mut [f64; 6]) -> Vec<String> {
        const NOW: u64 = 1_000;
        let mut out = vec![];
        let mut say = |what: &str, game: String, ours: String| {
            if game != ours {
                out.push(format!("{what}: the game's {game}, ours {ours}"));
            }
        };
        // Whether one of its kind is gone already: then the hash may have the others in another order, and the name of the one drawn says nothing.
        let gone = |structural: bool| hurt.systems.iter().any(|s| is_structural(s.id) == structural && s.left() == 0);
        let unsure = gone(false);
        let mut dice = Dice::given(theirs.dice.iter().map(|t| t.result).chain([i32::MIN]).collect());
        let on = theirs.side.map_or(On::Part(PartId(0)), |s| On::Side(SIDES[usize::from(s)]));
        let told = hit(&mut Struck { who: Who::Foe, hurt, charge }, w, on, &mut dice, NOW).unwrap();
        say("throws left", i32::MIN.to_string(), dice.roll(0, 1, 0).to_string());
        say("critical hits", theirs.crits.to_string(), told.crits.to_string());
        let effects = [Some(w.volley.round.first.effect), w.volley.round.second.as_ref().map(|p| p.effect)];
        for k in 0..2 {
            // Of a stun the game's is told before it is quartered.
            let share = if effects[k] == Some(WeaponEffect::Stun) { 4.0 } else { 1.0 };
            for (what, game, ours, slack) in [("shield", theirs.got[k][0], told.shield[k], 1.0), ("armor", theirs.got[k][1], told.armor[k], 1.0), ("through", theirs.got[k][2], told.damage[k] * share, share)] {
                if (f64::from(game) - ours).abs() >= slack {
                    say(&format!("effect {}, {what}", k + 1), game.to_string(), ours.to_string());
                }
            }
        }
        let name = |kind: u8, part: u32| if unsure && !is_structural(SysId { system: kind, which: PartId(0) }) { "some system".to_owned() } else { format!("{kind} {part}") };
        say(
            "where it went",
            theirs.went.iter().map(|h| format!("{} by {}", name(h.kind, h.part), h.hits)).collect::<Vec<_>>().join(", "),
            told.went.iter().map(|(id, hits)| format!("{} by {hits}", name(id.system, id.which.0.into()))).collect::<Vec<_>>().join(", "),
        );
        say("damage to the structure", theirs.structure_damage.to_string(), hurt.structural().to_string());
        say("destroyed", theirs.destroyed.to_string(), hurt.ended.is_some().to_string());
        if let Some(k) = theirs.side.map(usize::from) {
            if (theirs.charge - charge[k]).abs() > 1e-6 * theirs.charge.abs().max(1.0) {
                say("the side's charge", theirs.charge.to_string(), charge[k].to_string());
            }
            say("its seconds down", theirs.down.to_string(), hurt.down[k].to_string());
        }
        if !theirs.destroyed {
            say("stun, ms", theirs.stun_ms.to_string(), told.stunned_ms.unwrap_or(0).to_string());
            say("on fire", theirs.on_fire.to_string(), hurt.on_fire.to_string());
            say("acid", theirs.acid.to_string(), hurt.acid.is_some().to_string());
        }
        out
    }

    /// A hit of `rounded`: the recorder gave the game its damage and one critical hit by hand and threw no dice for them (fight.cpp `Rounded`). Ours gets there by the dice that come to the same, with a round that no armor stops; from "through" on
    /// all is compared.
    fn compare_given(theirs: &Hit, w: &Weapon, hurt: &mut Hurt, charge: &mut [f64; 6]) -> Vec<String> {
        let by_hand = [Throw { faces: 100, result: 100 }, Throw { faces: 1, result: theirs.got[0][2] as i32 }];
        let given = Hit { dice: by_hand.into_iter().chain(theirs.dice.iter().copied()).collect(), ..theirs.clone() };
        let mut w = w.as_piece();
        (w.volley.round.first.armor_pierce, w.volley.round.first.strike_through) = (100.0, 1e9);
        compare(&given, &w, hurt, charge)
    }

    /// The same in every order that hull, hold and fuel can stand in once one of them is gone; the ship goes on as the one that agrees.
    fn compare(theirs: &Hit, w: &Weapon, hurt: &mut Hurt, charge: &mut [f64; 6]) -> Vec<String> {
        let orders = if hurt.systems.iter().take(3).any(|s| s.left() == 0) { &ORDERS[..] } else { &ORDERS[..1] };
        let mut first = None;
        for order in orders {
            let (mut h, mut c) = (hurt.clone(), *charge);
            for (to, from) in order.iter().enumerate() {
                h.systems[to] = hurt.systems[*from];
            }
            let wrong = differs(theirs, w, &mut h, &mut c);
            if wrong.is_empty() {
                (*hurt, *charge) = (h, c);
                return wrong;
            }
            first.get_or_insert((wrong, h, c));
        }
        let (wrong, h, c) = first.unwrap();
        (*hurt, *charge) = (h, c);
        wrong
    }

    /// The game's own hits, with its dice (a recorder of the game code (not in this repository), `hits`, `rounded`, `framework`, `seconds`): every `fights/*.fight` in the folder `DRYDOCK_WALKS` names. Bursts are passed over.
    #[test]
    #[ignore = "needs DRYDOCK_WALKS"]
    fn the_hits_go_as_the_games_do() {
        let folder = std::path::PathBuf::from(std::env::var("DRYDOCK_WALKS").expect("DRYDOCK_WALKS names no folder, so nothing was compared")).join("fights");
        let mut files: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|x| x == "fight")).collect();
        files.sort();
        let (mut compared, mut apart) = (0, 0);
        for f in files {
            let r = read(&std::fs::read_to_string(&f).unwrap()).unwrap_or_else(|e| panic!("{}: {}", f.display(), e.message));
            let (mut hits, mut seconds, mut wrong) = (0, 0, vec![]);
            let mut ship = whole(&Fitted::default(), 0.0);
            let (mut fitted, mut sides, mut case, mut run) = (Fitted::default(), None::<Sides>, None::<Case>, None::<u32>);
            let mut comes: Option<Sides> = None;
            let mut charge = [0.0; 6];
            let by_hand = f.to_string_lossy().contains("rounded");
            for (line, l) in &r.lines {
                let mut say = |what: Vec<String>| {
                    if !what.is_empty() {
                        wrong.push(format!("line {line}: {}", what.join("; ")));
                    }
                };
                match l {
                    Line::Ship(f) => (fitted, ship) = (f.clone(), whole(f, r.radius_ft)),
                    Line::Sides(s) => {
                        if let Some(ours) = comes.take() {
                            let far = (0..6).any(|k| (ours.charge[k] - s.charge[k]).abs() > 1e-9 * fitted.side_units.max(1.0));
                            say(if far || ours.down != s.down { vec![format!("the sides: the game's {s:?}, ours {ours:?}")] } else { vec![] });
                        }
                        (ship, charge, sides) = (whole(&fitted, r.radius_ft), s.charge, Some(*s));
                        ship.down = s.down;
                    }
                    Line::Hurt(harms) => {
                        for h in harms {
                            let id = SysId { system: h.kind, which: PartId(h.part as u16) };
                            ship.systems.iter_mut().find(|s| s.id == id).unwrap_or_else(|| panic!("line {line}: no system {id:?}")).hurt = h.hits;
                        }
                    }
                    // A bay's beams are compared by themselves.
                    Line::Bay { .. } | Line::Beam(_) => {}
                    Line::Case(c) => (case, run) = (Some(*c), None),
                    Line::Run { count, .. } => (ship, charge, case, run) = (whole(&fitted, r.radius_ft), [0.0; 6], None, Some(*count)),
                    Line::Hit(h) => {
                        let weapon = |quality: u8, count: u32, turret: bool| Weapon::of(&round_info(h.weapon).unwrap(), quality, count, 0.0, turret);
                        let w = match (case, run) {
                            (Some(c), _) => {
                                let w = Weapon::of(&round_info(c.round).unwrap(), c.quality, c.count, 0.0, c.from_turret);
                                match c.pieces {
                                    1 => w.alone(Which::First),
                                    2 => w.alone(Which::Second),
                                    3 => w.as_piece().halved(),
                                    _ => w.as_piece(),
                                }
                            }
                            // A run doesn't tell the quality: it is the one with the game's dice.
                            (None, Some(count)) => match (1..=255).map(|q| weapon(q, count, false)).find(|w| throws(w, h)) {
                                Some(w) => w.as_piece(),
                                None => {
                                    say(vec!["no quality gives the dice of this run".to_owned()]);
                                    continue;
                                }
                            },
                            _ => continue,
                        };
                        hits += 1;
                        let mut what = if throws(&w, h) { vec![] } else { vec![format!("the dice: the game's {:?}, ours of {} faces and {} more first", h.effects, w.dice.first.faces, w.dice.first.mod_)] };
                        what.extend(if by_hand { compare_given(h, &w, &mut ship, &mut charge) } else { compare(h, &w, &mut ship, &mut charge) });
                        say(what);
                    }
                    Line::Second { there_are, took } => {
                        seconds += 1;
                        let Some(mut s) = sides else { continue };
                        // ShieldStabilize, then ShieldCharge.
                        ship.stabilize();
                        let ours = charge_sides(&mut s.charge, fitted.side_units, *there_are as f32);
                        s.down = ship.down;
                        say(if (ours - took).abs() > 1e-6 * took.abs().max(1.0) { vec![format!("the units taken: the game's {took}, ours {ours}")] } else { vec![] });
                        comes = Some(s);
                    }
                    Line::Lies(_) | Line::Burst(_) | Line::Ended { .. } => {}
                }
            }
            println!("{}: {hits} hits, {seconds} seconds, {} apart", f.display(), wrong.len());
            wrong.iter().take(12).for_each(|w| println!("  {w}"));
            (compared, apart) = (compared + hits + seconds, apart + wrong.len());
        }
        assert!(compared > 0, "there are no recorded hits in {}", folder.display());
        assert_eq!(apart, 0);
    }

    /// The game's own bursts, and its beams' ends, each put where it was, with its dice: whom it gives a hit, on which side, whole or in halves, and how much of it (`bursts/*.fight` of the same folder, the ships in `DRYDOCK_SAMPLES`). A dud and a
    /// body that met nothing do nothing on either side. Which system took it is the hits' case.
    #[test]
    #[ignore = "needs DRYDOCK_WALKS and DRYDOCK_SAMPLES"]
    fn the_bursts_go_as_the_games_do() {
        let folder = |name: &str| std::path::PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name} names no folder, so nothing was compared")));
        let mut files: Vec<_> = std::fs::read_dir(folder("DRYDOCK_WALKS").join("bursts")).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|x| x == "fight")).collect();
        files.sort();
        let lies = |m: &Mat4| {
            let (mut attitude, place) = (*m, [m[3], m[7], m[11]]);
            (attitude[3], attitude[7], attitude[11]) = (0.0, 0.0, 0.0);
            Lies { attitude, place }
        };
        let (mut compared, mut apart) = (0, 0);
        let mut at: Option<(String, Ship, ShipAsks, Foe, Dice)> = None;
        for f in files {
            let r = read(&std::fs::read_to_string(&f).unwrap()).unwrap_or_else(|e| panic!("{}: {}", f.display(), e.message));
            if at.as_ref().is_none_or(|a| a.0 != r.ship_name) {
                let (data, _) = unpack_file(&std::fs::read(folder("DRYDOCK_SAMPLES").join(&r.ship_name)).unwrap()).unwrap();
                let copy = running_copy(&decode_design(&data).unwrap()).unwrap().design;
                let report = build_ship_report(&copy, &Default::default()).unwrap().unwrap();
                let foe = Foe::of_design(&copy, r.ship_name.clone(), None, Lies::at([0.0; 3])).unwrap().unwrap();
                at = Some((r.ship_name.clone(), Ship::cold(&copy, &report).unwrap(), ShipAsks::new(&copy).unwrap(), foe, Dice::seeded(1)));
            }
            let Some((_, ship, asks, foe, dice)) = &mut at else { unreachable!() };
            let mut fitted = Fitted::default();
            let told_after = ["-bursts", "-last", "-young"].iter().any(|n| f.to_string_lossy().contains(n));
            // By round, whether some side is down, and whether it met the shield: how many gave nothing, one whole hit, halves; the game's and ours.
            let mut shares: std::collections::BTreeMap<(u16, bool, bool), [[u32; 3]; 2]> = Default::default();
            let (mut bursts, mut left_out, mut on_the_face, mut wrong) = (0, 0, 0, vec![]);
            let mut down = false;
            for (line, l) in &r.lines {
                match l {
                    Line::Ship(f) => fitted = f.clone(),
                    Line::Lies(m) => foe.lies = lies(m),
                    Line::Sides(s) => {
                        foe.hurt = whole(&fitted, r.radius_ft);
                        (foe.hurt.down, foe.charge) = (s.down, s.charge);
                        down = s.down.iter().any(|d| *d > 0);
                    }
                    // Burst by its own collision, whose hit and dice are among the blast's: ours has no collisions (thrown.rs `blocked`).
                    Line::Burst(b) if b.what == -3 => left_out += 1,
                    Line::Burst(b) if b.what != -4 && b.what != -2 => {
                        bursts += 1;
                        // `bursts`, `last` and `young` tell the sides as the burst left them. Before it all were full or all down, so one that a hit met was full.
                        for k in b.hits.iter().filter(|_| told_after).filter_map(|h| h.side).map(usize::from) {
                            (foe.charge[k], foe.hurt.down[k]) = (fitted.side_units, 0);
                        }
                        let on = match b.what {
                            0..=5 => Some(On::Side(SIDES[b.what as usize])),
                            -1 => Some(On::Part(PartId(0))),
                            _ => None,
                        };
                        let w = Weapon::of(&round_info(b.round).unwrap(), b.quality, b.count, 0.0, false);
                        let throws: Vec<i32> = b.hits.iter().flat_map(|h| &h.dice).chain(&b.rest).map(|t| t.result).chain([i32::MIN]).collect();
                        let side = |o: &On| if let On::Side(s) = o { SIDES.iter().position(|x| x == s).map(|k| k as u8) } else { None };
                        let sum = |x: &[f64; 2]| x[0] + x[1];
                        let theirs: Vec<(Option<u8>, f64)> = b.hits.iter().map(|h| (h.side, f64::from(h.got.iter().map(|g| g[0] + g[1]).sum::<u32>()))).collect();
                        let before = (foe.hurt.clone(), foe.charge);
                        let mut at_from = |along: f64| {
                            (foe.hurt, foe.charge) = before.clone();
                            *dice = Dice::given(throws.clone());
                            let mut body = lies(&b.body);
                            let by = body.way_out(&[0.0, 0.0, along]);
                            body.place = crate::vec3::add(&body.place, &by);
                            let mut field = Field { own: Some(Party::Crewed(Crewed { ship: &mut *ship, asks: &*asks, can: None, known: None })), foe: Some(Party::Still(&mut *foe)), dice: &mut *dice, by: None, now: 1_000 };
                            let ours = burst(&mut field, &w, &blast::Burst { at: crate::vec3::add(&b.at, &by), to: on.map(|o| (Who::Foe, o)), body }).unwrap();
                            let told: Vec<(Option<u8>, f64)> = ours.iter().map(|h| (side(&h.on), sum(&h.shield) + sum(&h.armor))).collect();
                            let left = dice.roll(0, 1, 0);
                            let alike = theirs.len() == told.len() && theirs.iter().zip(&told).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() < 2.0) && left == i32::MIN;
                            (ours, told, left, alike)
                        };
                        let (ours, told, left, alike) = at_from(0.0);
                        // On the very face the last bits of the place decide, and those are the recorder's own reckoning: a hair before it or behind it is as right.
                        if !alike && [-1e-6, 1e-6].into_iter().any(|x| at_from(x).3) {
                            on_the_face += 1;
                            continue;
                        }
                        // A half has half of the dice of the whole.
                        let full = f64::from(w.dice.first.faces as i32);
                        let kind = |n: usize, faces: Option<i32>| if n == 0 { 0 } else if n == 1 && faces.is_none_or(|f| f64::from(f) > full * 0.75) { 1 } else { 2 };
                        let row = shares.entry((b.round, down, b.what >= 0 || b.hits.iter().any(|h| h.side.is_some()))).or_default();
                        row[0][kind(b.hits.len(), b.hits.first().map(|h| h.effects[0].faces))] += 1;
                        row[1][kind(ours.len(), b.hits.first().map(|h| h.effects[0].faces))] += 1;
                        if !alike {
                            wrong.push(format!("line {line}: round {} for {}, at {:?} from the ship: the game's {theirs:?}, ours {told:?}{}", b.round, b.what, foe.lies.place_in(&b.at), if left == i32::MIN { "" } else { ", and the dice don't come out" }));
                        }
                    }
                    _ => {}
                }
            }
            println!("{}: {bursts} bursts, {} apart, {on_the_face} right a hair beside the face, {left_out} by a collision left out", f.display(), wrong.len());
            wrong.iter().take(8).for_each(|w| println!("  {w}"));
            shares.iter().filter(|(_, [a, b])| a != b).for_each(|((round, down, shield), [a, b])| println!("  round {round}, a side down {down}, the shield met {shield}: nothing, whole, halves: the game's {a:?}, ours {b:?}"));
            (compared, apart) = (compared + bursts, apart + wrong.len());
        }
        println!("{compared} bursts compared, {apart} apart");
        assert!(compared > 0, "there are no recorded bursts");
        assert_eq!(apart, 0);
    }

    #[test]
    fn a_burst_has_its_hits_and_a_hit_its_dice() {
        let body = ["1", "0", "0", "0", "0", "1", "0", "0", "0", "0", "1", "0", "5", "6", "7", "1"].join(" ");
        let text = format!(
            "fight 1\nship ab  A%20b.SoH\ntick 33\ntoughness 237 50 .5 100 0 1 0 .1\nsystem 1 4 0 237 90\ncase 306 1\nsides 0 9 9 9 9 9 20 0 0 0 0 0\nburst 306 255 1 0 1 5 6 7 {body} 1 4010 12 1\n\
             hit 0 1 2 3 1 2 3 306 13 178 73 0 0 0\ndice 2 100 27 178 113\ngot 0 0 29 84 0 0 0\nwent 1 4 0 84\nleft 84 0 20 0 0 0 0\nrest 0\nend\n"
        );
        let r = read(&text).unwrap();
        assert_eq!(r.ship_name, "A b.SoH");
        assert!(matches!(&r.lines[0].1, Line::Ship(f) if f.shield.is_none() && f.systems.len() == 1));
        let Line::Burst(b) = &r.lines[2].1 else { panic!("no burst") };
        assert_eq!((b.dud[0].result, b.hits[0].side, b.hits[0].got[0], b.hits[0].went[0].hits), (12, Some(0), [0, 29, 84], 84));
        assert_eq!([b.body[3], b.body[7], b.body[11]], [5.0, 6.0, 7.0]);
        assert!(read("fight 1\n").is_err());
    }
}
