// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The two ships of a fight as each is asked and hit, whoever fires: `Party` is one of them, borrowed; `Field` both, for a line and a hit; `Gunnery` what the people of one have in hand to fire at the other. ../VESSEL.md has the decisions.
//!
//! **Nothing here goes by who the user is** but two rules: the user's own ship is never gone, and of two ships at one place it is asked first.

use super::foe::Foe;
use super::hit::{self, Condition, HitReport, Struck};
use super::hurt::{Hurt, Sides};
use super::meet::{met, Met, On, Shape};
use super::told::By;
use super::{Fight, Guns, Who};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::preview::asks::Asks;
use crate::preview::crew::dice::Dice;
use crate::preview::frames::Lies;
use crate::preview::given::Ms;
use crate::preview::orders::{Did, Word};
use crate::preview::sees;
use crate::preview::ship::Ship;
use crate::vec3::Vec3;

/// A ship with a crew as something that can be hit. The charge of its shield and its systems' health are in `Ship::works`.
pub struct Hittable {
    pub hurt: Hurt,
    pub shape: Shape,
    /// When the other ship last did it harm: what got through shield and armor (IsDamagedBy, OpenShoresMain@063e763 src/lib/atom/systems/auunitdamage.h:47-49; written down by dasc.cpp:2769, :2823). **A hit that did nothing doesn't count.**
    pub harmed_at: Option<Ms>,
}

impl Hittable {
    pub fn new(hurt: Hurt, shape: Shape) -> Hittable {
        Hittable { hurt, shape, harmed_at: None }
    }
    /// So long one who was harmed remembers by whom (auunitdamage.h:47-49).
    pub const REMEMBERS_MS: Ms = 5 * 60_000;
    /// IsDamagedBy, of the only other ship there is.
    pub fn was_harmed(&self, now: Ms) -> bool {
        self.harmed_at.is_some_and(|t| now.saturating_sub(t) < Hittable::REMEMBERS_MS)
    }
}

/// What the other ship's instruments and its crew's words have of a ship, all from its design.
#[derive(Clone, PartialEq, Debug)]
pub struct Known {
    /// What the user calls it (its file), and its design's own name.
    pub name: String,
    pub class: String,
    /// "Station", "Spaceship" or "Starship" (dasc.cpp:10318-10343).
    pub kind: &'static str,
    pub quality: u8,
    pub mass_kg: f64,
    /// Whole m³.
    pub volume: u32,
    /// TargetLocation, in its own frame: where bays, crew and missiles aim, and where it smokes from. **Turrets' missiles aim at its origin instead** (FindClosestMissileTarget, davessel.cpp:14559-14586).
    pub aim: Vec3,
}

impl Known {
    /// As a blip names it (`sees::Target::screen_name`).
    pub fn screen_name(&self) -> String {
        sees::screen_name(&self.name, self.quality)
    }
    /// Its blip is at the aim point, and its hit points are the structure's alone (SensorScan, dasc.cpp:10219-10343).
    pub fn seen(&self, lies: &Lies, hurt: &Hurt) -> sees::Target {
        let most = hurt.structure();
        sees::Target {
            name: self.name.clone(),
            class: self.class.clone(),
            kind: self.kind.to_owned(),
            quality: self.quality,
            mass_kg: self.mass_kg,
            at: lies.place_out(&self.aim),
            volume: self.volume,
            hits: most.saturating_sub(hurt.structural()),
            hits_max: most,
        }
    }
}

/// A ship that works.
pub struct Crewed<'a> {
    pub ship: &'a mut Ship,
    pub asks: &'a dyn Asks,
    /// None for one whose hit points can't be worked out: then no line meets it and nothing hurts it.
    pub can: Option<&'a mut Hittable>,
    /// None for the user's ship while nobody else has eyes.
    pub known: Option<&'a Known>,
}

/// One of the two ships.
pub enum Party<'a> {
    Crewed(Crewed<'a>),
    /// The target that stands still with nobody aboard (foe.rs).
    Still(&'a mut Foe),
}

impl Party<'_> {
    /// The same for a shorter while.
    pub fn again(&mut self) -> Party<'_> {
        match self {
            Party::Crewed(c) => Party::Crewed(Crewed { ship: &mut *c.ship, asks: c.asks, can: c.can.as_deref_mut(), known: c.known }),
            Party::Still(f) => Party::Still(f),
        }
    }
    pub fn lies(&self) -> Lies {
        match self {
            Party::Crewed(c) => c.ship.works.motion.lies(),
            Party::Still(f) => f.lies,
        }
    }
    /// ft/s in the world's frame. A still target's is none.
    pub fn way(&self) -> Vec3 {
        match self {
            Party::Crewed(c) if !c.ship.works.motion.at_rest => c.ship.works.motion.lies().way_out(&c.ship.works.motion.speed),
            _ => [0.0; 3],
        }
    }
    pub fn hurt(&self) -> Option<&Hurt> {
        match self {
            Party::Crewed(c) => c.can.as_ref().map(|c| &c.hurt),
            Party::Still(f) => Some(&f.hurt),
        }
    }
    pub fn shape(&self) -> Option<&Shape> {
        match self {
            Party::Crewed(c) => c.can.as_ref().map(|c| &c.shape),
            Party::Still(f) => Some(&f.shape),
        }
    }
    /// Its sides while its shields are up and working; None without.
    pub fn sides(&self, now: Ms) -> Option<Sides> {
        match self {
            Party::Crewed(c) => {
                let can = c.can.as_ref().filter(|_| c.ship.shields_up(now))?;
                Some(Sides { charge: c.ship.works.shield_charge, down: can.hurt.down })
            }
            Party::Still(f) => f.sides(),
        }
    }
    pub fn known(&self) -> Option<&Known> {
        match self {
            Party::Crewed(c) => c.known,
            Party::Still(f) => Some(&f.known),
        }
    }
    pub fn is_cloaked(&self) -> bool {
        matches!(self, Party::Crewed(c) if c.ship.works.cloaked)
    }
    /// Whether it was destroyed. **The user's own ship never is:** past its end it flies on with what it has.
    pub fn is_gone(&self, who: Who) -> bool {
        who == Who::Foe && self.hurt().is_some_and(|h| h.ended.is_some())
    }

    /// What a line of the world's frame meets of it first, and where, in **its own** frame.
    pub fn meets(&self, from: &Vec3, to: &Vec3, now: Ms) -> Result<Option<Met>, SohError> {
        let lies = self.lies();
        self.met(self.sides(now).as_ref(), &lies.place_in(from), &lies.place_in(to))
    }
    /// The first face of the ship itself between two places of its own frame, whatever its shield does.
    pub fn skin_between(&self, from: &Vec3, to: &Vec3) -> Result<Option<Met>, SohError> {
        self.met(None, from, to)
    }
    fn met(&self, sides: Option<&Sides>, from: &Vec3, to: &Vec3) -> Result<Option<Met>, SohError> {
        match self {
            Party::Crewed(c) => match &c.can {
                Some(can) => met(&can.shape, sides, from, to, |a, b| c.asks.sight(&c.ship.states, a, b)),
                None => Ok(None),
            },
            Party::Still(f) => met(&f.shape, sides, from, to, |a, b| f.sight(a, b)),
        }
    }
    /// IsInOrOnHull (atom/entities/vehicles/dasc.cpp:7304-7323), of a place in its own frame.
    pub fn holds(&self, p: &Vec3) -> Result<bool, SohError> {
        match self {
            Party::Crewed(c) => c.asks.in_hull(&c.ship.states, p),
            Party::Still(f) => Ok(f.holds(p)),
        }
    }

    /// Where it is aimed at, in its own frame. The origin of one of whom nothing is known, which nobody aims at.
    pub fn aim(&self) -> Vec3 {
        match self {
            Party::Crewed(c) => c.known.map_or([0.0; 3], |k| k.aim),
            Party::Still(f) => f.known.aim,
        }
    }
    /// The same in the world's frame.
    pub fn aimed_at(&self) -> Vec3 {
        self.lies().place_out(&self.aim())
    }
}

/// Both ships as a line meets them and a hit finds them. **Places are the world's** (world.rs); what is on a ship is in its own frame.
pub struct Field<'a> {
    /// The user's ship.
    pub own: Option<Party<'a>>,
    /// The other one.
    pub foe: Option<Party<'a>>,
    /// One stream for all hits of a run, thrown in the order hit.rs names.
    pub dice: &'a mut Dice,
    /// Whose shot it is; None for a question alone, and for fire and acid.
    pub by: Option<By>,
    pub now: Ms,
}

impl<'a> Field<'a> {
    /// `mine`: the ship of `me`.
    pub fn of(me: Who, mine: Party<'a>, other: Option<Party<'a>>, dice: &'a mut Dice, by: Option<By>, now: Ms) -> Field<'a> {
        let (own, foe) = if me == Who::Own { (Some(mine), other) } else { (other, Some(mine)) };
        Field { own, foe, dice, by, now }
    }
}

impl Field<'_> {
    pub fn party(&self, who: Who) -> Option<&Party<'_>> {
        match who {
            Who::Own => self.own.as_ref(),
            Who::Foe => self.foe.as_ref(),
        }
    }
    /// One that is there to be aimed at and hit: not one that was destroyed.
    pub fn stands(&self, who: Who) -> Option<&Party<'_>> {
        self.party(who).filter(|p| !p.is_gone(who))
    }
    /// How a ship lies. Whoever asks has it from one who is aboard, so it is there.
    pub fn lies(&self, who: Who) -> Lies {
        self.party(who).map_or(Lies::at([0.0; 3]), Party::lies)
    }
    /// A ship that works, with what is asked of its shape.
    pub fn crewed(&self, who: Who) -> Option<(&Ship, &dyn Asks)> {
        match self.party(who) {
            Some(Party::Crewed(c)) => Some((&*c.ship, c.asks)),
            _ => None,
        }
    }

    /// SightTarget over all there is: the first of the two ships on a line, what of it, and where in the world. `but`: a ship that isn't asked, as the one that fires isn't by a bay.
    pub fn meets(&self, from: &Vec3, to: &Vec3, but: Option<Who>) -> Result<Option<(Who, Met, Vec3)>, SohError> {
        let mut out = None;
        let mut end = *to;
        // A hit shortens the line for the other, as in the game. Of two ships at one place the first asked stays.
        for who in [Who::Own, Who::Foe] {
            let Some(party) = self.stands(who).filter(|_| but != Some(who)) else { continue };
            if let Some(m) = party.meets(from, &end, self.now)? {
                end = party.lies().place_out(&m.at);
                out = Some((who, m, end));
            }
        }
        Ok(out)
    }

    /// A ship as a hit finds it; None for one that isn't there, or can't be hurt anymore.
    pub fn struck(&mut self, who: Who) -> Option<(Struck<'_>, &mut Dice)> {
        let party = if who == Who::Own { &mut self.own } else { &mut self.foe };
        let struck = match party.as_mut().filter(|p| !p.is_gone(who))? {
            Party::Crewed(c) => Struck { who, hurt: &mut c.can.as_mut()?.hurt, charge: &mut c.ship.works.shield_charge },
            Party::Still(f) => Struck { who, hurt: &mut f.hurt, charge: &mut f.charge },
        };
        Some((struck, &mut *self.dice))
    }

    /// **The way every hit comes about.** One on a ship that works reaches its systems at once.
    pub fn hit(&mut self, who: Who, w: &super::Weapon, on: On) -> Result<Option<HitReport>, SohError> {
        let now = self.now;
        let Some((mut struck, dice)) = self.struck(who) else { return Ok(None) };
        let told = hit::hit(&mut struck, w, on, dice, now)?;
        self.carry(who)?;
        // Every shot of a ship counts as the ship's, the user's own too: the user is its captain, and a captain counts as one of the crew with a berth or without (IsCrewOrTroop, OpenShoresMain@063e763 src/lib/atom/core/auroster.h:107-124, asked at
        // src/lib/atom/entities/vehicles/davessel.cpp:5894 for turrets and :6285 for bays; what flies is the ship's always, :6001, :17255).
        if told.damage != [0.0; 2] && self.by.is_some_and(|b| b.ship() != who) {
            let party = if who == Who::Own { &mut self.own } else { &mut self.foe };
            if let Some(Party::Crewed(Crewed { can: Some(can), .. })) = party {
                can.harmed_at = Some(now);
            }
        }
        Ok(Some(told))
    }

    /// Fire and acid, when due.
    pub fn conditions(&mut self, who: Who) -> Result<Vec<Condition>, SohError> {
        let now = self.now;
        let Some((mut struck, dice)) = self.struck(who).filter(|s| s.0.hurt.conditions_at <= now) else { return Ok(vec![]) };
        let out = hit::conditions(&mut struck, dice, now)?;
        // Also when nothing burned: acid that is gone ends the alert it gave.
        self.carry(who)?;
        Ok(out)
    }

    fn carry(&mut self, who: Who) -> Result<(), SohError> {
        match if who == Who::Own { &mut self.own } else { &mut self.foe } {
            Some(Party::Crewed(Crewed { ship, can: Some(can), .. })) => hit::carry(ship, &can.hurt),
            _ => Ok(()),
        }
    }
}

/// AuCommDamageInflicted: the ship tells its crew what one shot did to the other (vehicles/davessel.cpp:5911-5923, :17152-17170; damissile.cpp:1545-1556). Nothing when it hit nothing.
///
/// The hits of a burst are taken together: in the game one that reaches the target by its splinters alone is told as "Hit" without a figure.
pub fn says_hit(ship: &mut Ship, target: String, hits: &[HitReport], now: Ms) {
    let theirs = || hits.iter().filter(|h| h.who == Who::Foe);
    if theirs().next().is_none() {
        return;
    }
    let mut did: Vec<Did> = vec![];
    for h in theirs() {
        for (k, effect) in h.effects.iter().enumerate() {
            let Some(effect) = *effect else { continue };
            let at = did.iter().position(|d| d.effect == effect).unwrap_or_else(|| {
                did.push(Did { effect, damage: 0.0, absorbed: 0.0 });
                did.len() - 1
            });
            did[at].damage += h.damage[k];
            did[at].absorbed += h.shield[k] + h.armor[k];
        }
    }
    let crits = theirs().map(|h| h.crits).max().unwrap_or(0);
    ship.works.mission.ship_says(Word::Hit { target, crits, did, destroyed: theirs().any(|h| h.ended.is_some()) }, now);
}

/// What the people of one ship have in hand to fire at the other, beside their `Ship` itself, which their `World` has.
pub struct Gunnery<'a> {
    /// Which ship they are of.
    pub me: Who,
    pub guns: &'a mut Guns,
    /// Their ship as something that can be hit.
    pub can: Option<&'a mut Hittable>,
    pub known: Option<&'a Known>,
    pub other: Option<Party<'a>>,
    pub fight: &'a mut Fight,
}

impl Gunnery<'_> {
    /// **The other ship has a crew of its own.** The rules of a fight between two crews hold then alone: postures and who commands, bodies that can be shot down, the cloak by order and range, another ship to fly round, what the crew say of an enemy. Before a target that stands still, and with none, all is as it was
    /// before there were enemies, to every tick and throw: there a target that was picked stands for the order to attack it.
    pub fn against_a_crew(&self) -> bool {
        matches!(self.other, Some(Party::Crewed(_)))
    }
    /// The other ship, while it is there to be fired at.
    pub fn target(&self) -> Option<&Party<'_>> {
        self.other.as_ref().filter(|p| !p.is_gone(self.me.other()))
    }
    /// What the crew call it as they fire: its name alone, as nobody has an empire here.
    pub fn target_name(&self) -> String {
        self.other.as_ref().and_then(Party::known).map_or(String::new(), |k| k.name.clone())
    }
    /// !WeaponBayCanFire: its last shot hasn't left.
    pub fn is_rearming(&self, bay: PartId) -> bool {
        self.guns.waiting.iter().any(|p| p.bay == bay)
    }
    /// `ship` and `asks` are their own ship's.
    pub fn field<'b>(&'b mut self, ship: &'b mut Ship, asks: &'b dyn Asks, by: Option<By>, now: Ms) -> Field<'b> {
        let mine = Party::Crewed(Crewed { ship, asks, can: self.can.as_deref_mut(), known: self.known });
        Field::of(self.me, mine, self.other.as_mut().map(Party::again), &mut self.fight.dice, by, now)
    }
}
