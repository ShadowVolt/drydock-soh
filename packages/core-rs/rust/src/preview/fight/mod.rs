// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The fight: the user's ship and another fire at each other, or the other stands still and is fired at. ../FIGHT.md has the decisions of the one that stands still, ../VESSEL.md those of two ships with crews, who writes what, and what the box has to answer.
//!
//! **Who holds what.** Each ship's guns, its damage and what its instruments see are its own (`Vessel`, or `Foe` for a target that stands still). `Run::fight` is what is about both: the dice of all hits, what flies, the list (`told`) and what the page draws (`shown`).
//! A shot comes from `guns` or `bays`, asks `Field::meets` what is on its way, and ends in `Field::hit`; what flies in between is `thrown`. All of them ask whose shot it is and never who the user is (party.rs).
//!
//! **In a tick** (`tick`, after the ship has flown and the guns have followed): the user's trigger. With the crew's tick, after they thought, for they fire in their thoughts: `thrown::tick`. In a ship's second, after its power (`second`): fire and acid, the scrambled sides, its bays; and that of a target that stands
//! still at the same moment as the user's, which in the game has another beat.

pub mod arms;
pub mod bays;
pub mod blast;
pub mod crew_fire;
#[cfg(test)]
pub mod duels;
pub mod enemy;
pub mod foe;
pub mod guns;
pub mod hit;
pub mod hurt;
pub mod meet;
pub mod party;
#[cfg(test)]
pub mod recorded;
pub mod thrown;
pub mod told;

use super::asks::ShipAsks;
use super::body::In;
use super::crew::dice::Dice;
use super::crew::{Crew, Role};
use super::finalized::RunningCopy;
use super::frames::Lies;
use super::given::{Ms, CREW_TICK_MS};
use super::outside::Outside;
use super::run::Run;
use super::sees::Sees;
use super::ship::Ship;
use super::stations;
use super::vessel::Vessel;
use super::world::Sway;
use crate::checks::report::ShipReport;
use crate::checks::rounds::{round_info, WeaponEffect};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::vec3::Vec3;
use arms::{Loads, Sort, Weapon};
use bays::Pulled;
use enemy::Enemy;
use foe::{Foe, Place};
use hit::Condition;
use hurt::{Hurt, Sides};
use meet::{Bubble, On, Shape};
pub use party::{Field, Gunnery, Party};
use party::Known;
use std::sync::Arc;
use thrown::Thrown;
use told::{By, Came, ShotId, Told, Why};

/// Whether anybody can fire; it needs `stations::OPEN`. Turned off, a trigger does nothing, the crew only sit at their guns, and `preview.target` refuses; then "firing" belongs into `run::NOT_YET` and TEXT.preview.notYet.
pub const OPEN: bool = true;

/// **The other ship may have a crew of its own that thinks, flies and fires** (VESSEL.md). Off, `Run::pick_target` takes a target that stands still alone, `ShipOrder::Attack` is refused, and nothing that stops by name is reached.
pub const ENEMY: bool = true;

/// Which of the two ships.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Who {
    /// The user's.
    Own,
    Foe,
}

impl Who {
    pub fn other(self) -> Who {
        if self == Who::Own { Who::Foe } else { Who::Own }
    }
}

/// The ship the user fights: one there is.
pub enum Other {
    /// It stands still with nobody aboard.
    Still(Box<Foe>),
    Crewed(Box<Enemy>),
}

impl Other {
    pub fn party(&mut self) -> Party<'_> {
        match self {
            Other::Still(f) => Party::Still(f),
            Other::Crewed(e) => e.vessel.party(),
        }
    }
    pub fn known(&self) -> Option<&Known> {
        match self {
            Other::Still(f) => Some(&f.known),
            Other::Crewed(e) => e.vessel.known.as_ref(),
        }
    }
    pub fn hurt(&self) -> Option<&Hurt> {
        match self {
            Other::Still(f) => Some(&f.hurt),
            Other::Crewed(e) => e.vessel.can.as_ref().map(|c| &c.hurt),
        }
    }
    pub fn shape(&self) -> Option<&Shape> {
        match self {
            Other::Still(f) => Some(&f.shape),
            Other::Crewed(e) => e.vessel.can.as_ref().map(|c| &c.shape),
        }
    }
    pub fn lies(&self) -> Lies {
        match self {
            Other::Still(f) => f.lies,
            Other::Crewed(e) => e.vessel.ship.works.motion.lies(),
        }
    }
    /// It was destroyed.
    pub fn is_gone(&self) -> bool {
        self.hurt().is_some_and(|h| h.ended.is_some())
    }
    /// What its sides hold and can hold; None while no shield is up.
    pub fn sides(&self, now: Ms) -> Option<(Sides, f64)> {
        match self {
            Other::Still(f) => Some((f.sides()?, f.full_side())),
            Other::Crewed(e) => {
                let v = &e.vessel;
                let can = v.can.as_ref().filter(|_| v.ship.shields_up(now))?;
                Some((Sides { charge: v.ship.works.shield_charge, down: can.hurt.down }, v.ship.works.shield_units()))
            }
        }
    }
    /// The charge of its sides whether they are up or not, and what each can hold.
    pub fn charge(&self) -> ([f64; 6], f64) {
        match self {
            Other::Still(f) => (f.charge, f.full_side()),
            Other::Crewed(e) => (e.vessel.ship.works.shield_charge, e.vessel.ship.works.shield_units()),
        }
    }
    /// Another place, and still there.
    fn put(&mut self, lies: Lies, world: &Outside) {
        match self {
            Other::Still(f) => f.lies = lies,
            Other::Crewed(e) => e.put(lies, world),
        }
    }
}

/// What a ship fires, and how its crew do.
pub struct Guns {
    /// The running copy: where they are.
    pub copy: Arc<Design>,
    pub loads: Loads,
    /// How long a gunner of the crew takes between two shots of a turret: one figure for all, for the user to change. In the game from 5 s when new to it to half a second.
    pub skill_ms: Ms,
    /// The crew hold their fire. The user's own triggers don't ask.
    pub hold_fire: bool,
    /// Bays whose shot is still to leave, by when they were pulled.
    pub waiting: Vec<Pulled>,
}

/// What of the fight is about both ships.
pub struct Fight {
    /// Of all hits in a run: one stream, thrown in the order hit.rs names. The crews and the ships' works have their own.
    pub dice: Dice,
    /// Where the user last wanted the target, for another start.
    place: Option<Place>,
    pub thrown: Vec<Thrown>,
    pub told: Told,
    pub shown: Shown,
    /// When the user's ship would have been lost to a ship with a crew: the fight stands still until `Run::mend_ships` (`enemy::lost`). Never set by a target that stands still.
    pub lost: Option<Ms>,
    /// When both ships were put out in open space for the enemy there is (`Run::to_open_space`); None if they weren't.
    pub cleared: Option<Ms>,
    /// When another start took an enemy with a crew away (`Run::fight_moved`), until the next target is picked or removed.
    pub left: Option<Ms>,
    /// What the last frame had: the list's count, and what showed of the ships.
    told_changes: Option<u32>,
    told_looks: Option<[Looks; 2]>,
    told_stands: Option<Stands>,
    told_sides: Option<[Option<Sides>; 2]>,
    /// The user's own aim point, from the first time something shows there.
    own_aim: Option<Vec3>,
}

/// ours: some 1,250 experience.
const SKILL_MS: Ms = 2_000;

impl Guns {
    pub fn new(copy: &Arc<Design>, r: &ShipReport) -> Guns {
        Guns { copy: copy.clone(), loads: Loads::first(r), skill_ms: SKILL_MS, hold_fire: false, waiting: vec![] }
    }
}

impl Default for Fight {
    fn default() -> Fight {
        Fight::new()
    }
}

impl Fight {
    pub fn new() -> Fight {
        Fight { dice: Dice::seeded(3), place: None, thrown: vec![], told: Told::default(), shown: Shown::default(), lost: None, cleared: None, left: None, told_changes: None, told_looks: None, told_stands: None, told_sides: None, own_aim: None }
    }
}

/// A ship with a crew, borrowed for them to work in: `ship`, `asks` and `outside` are their `World`, `gunnery` what they have to fire at the other.
pub struct Manned<'a> {
    pub ship: &'a mut Ship,
    pub asks: &'a ShipAsks,
    pub outside: &'a Outside,
    pub sees: &'a Sees,
    pub copy: &'a RunningCopy,
    pub crew: &'a mut Crew,
    pub gunnery: Gunnery<'a>,
}

/// **The one way to act for a ship while the other is at hand.** None for one that isn't there or has no crew.
pub fn manned<'a>(who: Who, own: &'a mut Vessel, other: &'a mut Option<Other>, fight: &'a mut Fight) -> Option<Manned<'a>> {
    let (v, target) = match (who, other) {
        (Who::Own, other) => (own, other.as_mut().map(Other::party)),
        (Who::Foe, Some(Other::Crewed(e))) => (&mut e.vessel, Some(own.party())),
        _ => return None,
    };
    let Vessel { copy, asks, ship, outside, sees, crew, guns, can, known, .. } = v;
    Some(Manned { ship, asks, outside, sees, copy, crew, gunnery: Gunnery { me: who, guns, can: can.as_mut(), known: known.as_ref(), other: target, fight } })
}

// ------------------------------------------------------------------ the clock

/// A tick of the user's: a turret's trigger, held or not.
pub fn tick(run: &mut Run, trigger: bool) -> Result<(), SohError> {
    if !OPEN || run.fight.lost.is_some() {
        return Ok(());
    }
    let turret = run.seat.as_ref().filter(|s| trigger && s.kind.is_none()).map(|s| s.station);
    if let Some(turret) = turret {
        let Run { fight, own, other, now, .. } = run;
        let Some(mut m) = manned(Who::Own, own, other, fight) else { return Ok(()) };
        if let Err(why) = guns::fire(&mut m.gunnery, m.ship, m.asks, turret, By::User, *now)? {
            fight.told.refused(turret, why, *now);
        }
        enemy::lost(run);
    }
    Ok(())
}

/// With the crews' tick, after both.
pub fn fly(run: &mut Run) -> Result<(), SohError> {
    if !OPEN {
        return Ok(());
    }
    if !run.fight.thrown.is_empty() {
        let Run { fight, own, other, now, .. } = run;
        thrown::tick(fight, &mut own.party(), other.as_mut().map(Other::party), *now)?;
        run.look();
    }
    // The crews fired in their thoughts, too.
    enemy::lost(run);
    Ok(())
}

/// A ship's second, after its power (DaVessel::Tock, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:15036-15100, :16103-16108). A target that stands still has its own with the user's.
pub fn second(run: &mut Run, who: Who) -> Result<(), SohError> {
    if !OPEN {
        return Ok(());
    }
    if run.fight.lost.is_some() {
        // Neither fire nor acid goes on, and a bay the user pulled fires at nothing.
        run.end_waiting();
        return Ok(());
    }
    let Run { fight, own, other, now, .. } = run;
    let now = *now;
    let with_still = who == Who::Own && matches!(other, Some(Other::Still(_)));
    {
        let Some(mut m) = manned(who, own, other, fight) else { return Ok(()) };
        let mut came = m.gunnery.field(m.ship, m.asks, None, now).conditions(who)?;
        if with_still {
            came.extend(m.gunnery.field(m.ship, m.asks, None, now).conditions(Who::Foe)?);
        }
        m.gunnery.fight.shown.conditions.extend(came);
        if let Some(can) = &mut m.gunnery.can {
            can.hurt.stabilize();
        }
    }
    if let Some(Other::Still(foe)) = other.as_mut().filter(|f| with_still && !f.is_gone()) {
        foe.charge_second(now);
        foe.hurt.stabilize();
    }
    if let Some(mut m) = manned(who, own, other, fight) {
        bays::second(&mut m.gunnery, m.ship, m.asks, now)?;
    }
    run.look();
    enemy::lost(run);
    Ok(())
}

impl Run {
    /// Each ship as the other's instruments have it: gone once it is destroyed, as its blip is. A cloak takes the enemy off the user's too, or leaves a contact without a name (SensorScan, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:10280-10308).
    pub fn look(&mut self) {
        let hidden = self.is_enemy_hidden();
        let Run { own, other, .. } = self;
        let there = other.as_ref().filter(|o| !o.is_gone() && !hidden);
        own.sees.target = there.and_then(|o| Some(o.known()?.seen(&o.lies(), o.hurt()?)));
        if let (Some(Other::Crewed(e)), Some(t)) = (&*other, &mut own.sees.target) {
            if e.vessel.ship.works.cloaked {
                (t.name, t.class) = (crate::preview::attack::UNKNOWN.to_owned(), String::new());
            }
        }
        if let Some(Other::Crewed(e)) = other {
            e.vessel.sees.target = own.known.as_ref().zip(own.can.as_ref()).map(|(k, c)| k.seen(&own.ship.works.motion.lies(), &c.hurt));
        }
    }

    /// Whether the enemy's cloak hides it from the user's ship, as it does from its crew. In the game its hull isn't drawn then either (CloakViewFor, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:20148-20166).
    pub fn is_enemy_hidden(&mut self) -> bool {
        let Run { own, other: Some(other), .. } = self else { return false };
        let (from, sees_ft) = (own.ship.works.motion.place, own.ship.works.sensor_range());
        let p = other.party();
        guns::hidden(&p, guns::apart2(&p.lies().place, &from), sees_ft)
    }

    /// The target at its place, from the ship as it lies now.
    fn put_target(&mut self) {
        let Run { own, other, fight, .. } = self;
        let reach = own.can.as_ref().map_or(0.0, |o| o.shape.radius_ft);
        if let Some((foe, place)) = other.as_mut().zip(fight.place) {
            let theirs = foe.shape().map_or(0.0, |s| s.radius_ft);
            foe.put(foe::lies_at(&place, &own.ship.works.motion.lies(), &own.outside.world, [reach, theirs]), &own.outside);
        }
    }

    /// Bays that wait have fired at nothing, on either ship.
    fn end_waiting(&mut self) {
        let mut all = std::mem::take(&mut self.own.guns.waiting);
        if let Some(Other::Crewed(e)) = &mut self.other {
            all.append(&mut e.vessel.guns.waiting);
        }
        for p in all {
            self.fight.told.ended(p.shot, Came::Nothing, vec![], self.now);
        }
    }

    /// The ship was put at a start, in another world or in the same: once it lies there. What was on its way is left behind, and the target stands where the user last wanted it, as seen from the new place. It stays picked, and as damaged as it was.
    ///
    /// **An enemy with a crew is taken away,** as if the user had removed it: every start lies in a globe's sway, where nobody hunts. `Fight::left` says so.
    pub(super) fn fight_moved(&mut self) {
        self.leave_behind();
        if matches!(self.other, Some(Other::Crewed(_))) {
            self.remove_target();
            self.fight.left = Some(self.now);
            self.fight.told.changes += 1;
            return;
        }
        self.put_target();
        self.look();
    }

    /// What was on its way, in a bay or in flight, comes to nothing.
    fn leave_behind(&mut self) {
        self.end_waiting();
        for t in std::mem::take(&mut self.fight.thrown) {
            self.fight.told.ended(t.shot, Came::Nothing, vec![], self.now);
        }
    }
}

// ------------------------------------------------------------------ choosing the target

impl Run {
    /// Another ship as the target, whole, in the place of the one there was; a refusal is in words for the user, and leaves the old one. What is still under way goes on.
    ///
    /// `behaves`: what it does. All but standing still have it run with a crew of its own, and are refused while `ENEMY` is off.
    pub fn pick_target(&mut self, d: &Arc<Design>, name: String, quality: Option<u8>, place: &Place, behaves: enemy::Behaves) -> Result<Result<(), String>, SohError> {
        if !OPEN || (!ENEMY && behaves != enemy::Behaves::StandsStill) {
            return Ok(Err("Firing at a target isn't there yet.".into()));
        }
        let other = match behaves.posture() {
            None => Foe::of_design(d, name, quality, Lies::at([0.0; 3]))?.map(|f| Other::Still(Box::new(f))),
            Some(posture) => Enemy::of_design(d, name, quality, posture, self)?.map(|e| Other::Crewed(Box::new(e))),
        };
        let other = match other {
            Ok(other) => other,
            Err(why) => return Ok(Err(why)),
        };
        // Those that wait on the old one's bays go with it.
        self.unpick();
        if matches!(other, Other::Crewed(_)) && self.own.is_destroyed() {
            // A new fight, and not one that is lost as it begins.
            self.own.mend(self.now)?;
        }
        self.other = Some(other);
        self.to_open_space(place);
        self.place_target(place);
        self.fight.told.afresh();
        Ok(Ok(()))
    }

    /// Every start lies in Home's sway, where the game has nobody hunt. So for an enemy with a crew the user's ship is put out of it, unless both ships would be in open space already. Whoever flies back into a globe's sway has the game's rules there.
    fn to_open_space(&mut self, place: &Place) {
        let Some(other) = self.other.as_ref().filter(|o| matches!(o, Other::Crewed(_))) else { return };
        let (world, lies) = (self.own.outside.world, self.own.ship.works.motion.lies());
        let reach = [self.own.can.as_ref().map(|o| &o.shape), other.shape()].map(|s| s.map_or(0.0, |s| s.radius_ft));
        let theirs = foe::lies_at(place, &lies, &world, reach);
        let globe = [lies.place, theirs.place].iter().find_map(|at| if let Sway::Globe(k) = world.rules(at) { Some(k) } else { None });
        if let Some(k) = globe {
            self.leave_behind();
            self.put_ship(enemy::open_space(&world, k, place.range_m * FEET_PER_METER));
            self.fight.cleared = Some(self.now);
        }
    }

    /// The target there is, elsewhere: from the ship as it lies now. **A bay that waits has its aim anew,** as this is no way the target went by itself (`bays::beam`).
    pub fn place_target(&mut self, place: &Place) {
        self.fight.place = Some(*place);
        self.put_target();
        let Run { own, other, .. } = self;
        if let Some(other) = other {
            let aim = own.ship.works.motion.lies().place_in(&other.party().aimed_at());
            own.guns.waiting.iter_mut().for_each(|p| p.aim = aim);
            if let Other::Crewed(e) = other {
                let aim = e.vessel.ship.works.motion.lies().place_in(&own.party().aimed_at());
                e.vessel.guns.waiting.iter_mut().for_each(|p| p.aim = aim);
            }
        }
        self.look();
    }

    /// Both ships whole again with every side of their shields full, and the target back if it was destroyed. One with a crew is as it was made, but where it is now. A fight that was lost goes on.
    pub fn mend_ships(&mut self) -> Result<(), SohError> {
        let now = self.now;
        match &mut self.other {
            Some(Other::Still(foe)) => foe.mend(now),
            Some(Other::Crewed(e)) => {
                e.vessel.mend(now)?;
                e.make_ready(now);
            }
            None => {}
        }
        self.own.mend(now)?;
        self.fight.lost = None;
        self.fight.told.afresh();
        self.look();
        Ok(())
    }

    pub fn remove_target(&mut self) {
        self.unpick();
        self.other = None;
        self.look();
    }

    /// Nothing is locked on to or aimed at anymore, and a bay that waits has lost its target (davessel.cpp:16795-16804). A fight that was lost was with the old one, and the crew haven't seen the next.
    fn unpick(&mut self) {
        (self.fight.lost, self.fight.cleared, self.fight.left) = (None, None, None);
        self.own.ship.works.mission.watch = Default::default();
        self.own.ship.unlock();
        self.own.ship.works.bays.values_mut().for_each(|b| b.aimed = false);
        self.end_waiting();
    }
}

// ------------------------------------------------------------------ what a frame has of it

/// A beam: it is seen for a moment, from the gun to where it ended, in the world's frame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Ray {
    pub shot: ShotId,
    pub from: Vec3,
    pub to: Vec3,
    /// Its lens, by which it is colored.
    pub round: u16,
    pub count: u32,
}
/// A burst, in the world's frame. `came` has what it met.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bang {
    pub shot: ShotId,
    pub at: Vec3,
    pub sort: Sort,
    pub radius_ft: f64,
    pub came: Came,
    /// It burst for the star or the world it flew in (thrown.rs `Ending`): its own light isn't on the bubble then, but that of its hits is.
    pub blocked: bool,
}

/// What happened since the last frame that the page draws.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    pub rays: Vec<Ray>,
    pub bursts: Vec<Bang>,
    /// Fire and acid that did damage: they are in no shot's line.
    pub conditions: Vec<Condition>,
}

/// How a ship looks for what was done to it (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:9660-9692).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Looks {
    /// Past half damage, or on fire: gray smoke from the aim point. Fire has flames too.
    pub smokes: bool,
    pub burns: bool,
    pub acid: bool,
    pub stunned: bool,
    /// The target's alone: it isn't there anymore.
    pub gone: bool,
}

/// One that flies, as the page draws it: where it is at the last crew's tick and how it goes on, both in the world's frame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Flies {
    pub shot: ShotId,
    pub sort: Sort,
    pub count: u32,
    pub at: Vec3,
    /// ft/s.
    pub way: Vec3,
}

/// A round's two effects as its burst shows them: the effect's number in the game (`effect_number`) and how far it reaches, ft; 0 and 0 for none. One that reaches nowhere isn't shown (DaMissile::Explode, damissile.cpp:1495-1498).
pub type Blasts = [(u8, f64); 2];

/// A burst as it looks. What it did is in the list.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BurstLooks {
    pub blasts: Blasts,
    /// The effect's strength (damissile.cpp:1478): the reach by the number of bodies, over 5.
    pub gain: f64,
    /// It was on a bubble and for the ship, so the bubble lights up there.
    pub on_shield: bool,
}

/// What a hit looks like where it met a ship, one for each of the round's effects that did anything (DaAtom::AttackTarget, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:6381-6409): a beam's where it ends, and each of a blast's by itself.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Splash {
    pub at: Vec3,
    pub who: Who,
    pub on_shield: bool,
    pub effect: u8,
    pub gain: f64,
}

/// How the target stands, and what the page needs of it that its drawing doesn't have.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Standing {
    pub lies: Lies,
    /// In its own frame: it smokes from there.
    pub aim: Vec3,
    pub radius_ft: f64,
    pub bubble: Bubble,
    /// 1 + DesignHitsTotal, by which its end is as large as it is (DestroyShip, davessel.cpp:17630-17660).
    pub gain: f64,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stands {
    pub target: Option<Standing>,
    /// The user's own ship: its aim point once something shows there, and its radius.
    pub own: Option<(Vec3, f64)>,
}

/// WEAPONEFFECT (OpenShoresMain@063e763 src/lib/graphics/augleffects.h:129-147).
fn effect_number(e: WeaponEffect) -> u8 {
    match e {
        WeaponEffect::Acid => 1,
        WeaponEffect::Suffocate => 2,
        WeaponEffect::Stun => 3,
        WeaponEffect::Poison => 4,
        WeaponEffect::Radiation => 5,
        WeaponEffect::Disease => 6,
        WeaponEffect::Electric => 7,
        WeaponEffect::Bludgeon => 8,
        WeaponEffect::Cold => 9,
        WeaponEffect::Crush => 10,
        WeaponEffect::Sonic => 11,
        WeaponEffect::Heat => 12,
        WeaponEffect::Pierce => 13,
        WeaponEffect::Implant => 14,
        WeaponEffect::Slash => 15,
    }
}

/// How a shot's burst looks, by its line in the list. All of its bodies count, as the list doesn't say how many were duds; but of a volley shot down only the last bursts.
fn burst_looks(told: &Told, b: &Bang) -> BurstLooks {
    let on_shield = !b.blocked && matches!(b.came, Came::Met { on: On::Side(_), .. });
    let of = told.shots.iter().rev().find(|s| s.id == b.shot).and_then(|s| Some((round_info(s.round)?, s)));
    let Some((round, s)) = of else { return BurstLooks { blasts: [(0, 0.0); 2], gain: b.radius_ft / 5.0, on_shield } };
    let count = if b.came == Came::ShotDown { 1 } else { s.count };
    let [r1, r2] = Weapon::of(&round, s.quality, s.count, 0.0, false).radius_ft;
    let blast = |e: Option<WeaponEffect>, ft: f64| e.filter(|_| ft > 0.0).map_or((0, 0.0), |e| (effect_number(e), ft));
    BurstLooks { blasts: [blast(Some(round.first.effect), r1), blast(round.second.as_ref().map(|p| p.effect), r2)], gain: r1.max(r2) * f64::from(count) / 5.0, on_shield }
}

/// The number of a lens's effect, and the beam's strength (davessel.cpp:16978): a turret's is one lens, and 1 by the same rule.
fn ray_looks(r: &Ray) -> (u8, f64) {
    (round_info(r.round).map_or(0, |x| effect_number(x.first.effect)), 0.9 + f64::from(r.count).sqrt() / 10.0)
}

/// What a shot did, each hit where it met a ship; `end`: where the shot ended, for a hit that has no place of its own.
fn splashes(told: &Told, shot: ShotId, end: Vec3) -> Vec<Splash> {
    let Some(s) = told.shots.iter().rev().find(|s| s.id == shot) else { return vec![] };
    let Some(round) = round_info(s.round) else { return vec![] };
    let effects = [Some(round.first.effect), round.second.as_ref().map(|p| p.effect)];
    let mut out = vec![];
    for h in &s.hits {
        let on_shield = matches!(h.on, On::Side(_));
        for (k, e) in effects.iter().enumerate() {
            let Some(e) = e else { continue };
            // On a shield it is always the electric one, by all that came.
            let (effect, gain) = if on_shield { (WeaponEffect::Electric, (h.shield[k] + h.armor[k] + h.damage[k]) / 1000.0) } else { (*e, h.damage[k] / 100.0) };
            if gain > 0.0 {
                out.push(Splash { at: h.at.unwrap_or(end), who: h.who, on_shield, effect: effect_number(effect), gain });
            }
        }
    }
    out
}

/// The fight's part of a frame.
#[derive(Clone, Debug, Default)]
pub struct Picture {
    pub shown: Shown,
    /// The other ship, when it has a crew.
    pub enemy: Option<enemy::EnemyAt>,
    /// When the user's ship would have been lost, for as long as the fight stands still for it.
    pub lost: Option<Ms>,
    /// `Fight::cleared`, in every frame while that enemy is there.
    pub cleared: Option<Ms>,
    /// `Fight::left`, in every frame until there is another target.
    pub left: Option<Ms>,
    /// By place in `shown.rays` and `shown.bursts`.
    pub ray_looks: Vec<(u8, f64)>,
    pub burst_looks: Vec<BurstLooks>,
    pub splashes: Vec<Splash>,
    /// All that fly now.
    pub flies: Vec<Flies>,
    /// The ship's time their places are of: the last crew's tick.
    pub flies_at: Ms,
    /// How the two stand, when that changed.
    pub stands: Option<Stands>,
    /// Their shields as far as they are up, each side's charge as a share of what it holds, when that changed: the user's ship and the target.
    pub sides: Option<[Option<Sides>; 2]>,
    /// The user's ship and the target, when either changed.
    pub looks: Option<[Looks; 2]>,
    /// `Told::changes`, when it moved: the page asks for the list if it shows it.
    pub changes: Option<u32>,
}

fn looks(h: Option<&Hurt>, now: Ms, can_go: bool) -> Looks {
    h.map_or(Looks::default(), |h| Looks { smokes: h.smolders() || h.on_fire, burns: h.on_fire, acid: h.acid.is_some(), stunned: h.stun.is_on(now), gone: can_go && h.ended.is_some() })
}

/// Takes what was shown, so that each thing goes out once.
pub fn picture(run: &mut Run) -> Picture {
    if !OPEN || !stations::OPEN {
        return Picture::default();
    }
    let now = run.now;
    let enemy = enemy::seen(run);
    let flies_at = run.next_crew.saturating_sub(CREW_TICK_MS);
    let Run { own: vessel, other, .. } = &*run;
    let own_full = vessel.ship.works.shield_units();
    let own_sides = vessel.ship.shields_up(now).then_some(vessel.ship.works.shield_charge);
    let can = vessel.can.as_ref();
    let copy = vessel.guns.copy.clone();
    let looks = [looks(can.map(|o| &o.hurt), now, false), looks(other.as_ref().and_then(Other::hurt), now, true)];
    let flies = run.fight.thrown.iter().map(|t| Flies { shot: t.shot, sort: t.sort, count: t.weapon.volley.count as u32, at: t.lies.place, way: t.lies.way_out(&t.speed) }).collect();
    let mut own_aim = run.fight.own_aim;
    if own_aim.is_none() && looks[0] != Looks::default() {
        // One that can't be worked out is the origin: smoke stops nobody's run.
        own_aim = Some(foe::target_loc(&copy).unwrap_or([0.0; 3]));
    }
    let stands = Stands {
        target: other.as_ref().and_then(|x| {
            let (hurt, shape) = (x.hurt()?, x.shape()?);
            let systems: f64 = hurt.systems.iter().filter(|s| !hurt::is_structural(s.id)).map(|s| f64::from(s.most)).sum();
            Some(Standing { lies: x.lies(), aim: x.known()?.aim, radius_ft: shape.radius_ft, bubble: shape.bubble, gain: 1.0 + f64::from(hurt.structure()) + systems })
        }),
        own: own_aim.zip(can).map(|(aim, o)| (aim, o.shape.radius_ft)),
    };
    // In hundredths, as a side charges all the time.
    let share = |charge: &[f64; 6], full: f64| charge.map(|c| if full > 0.0 { (c / full * 100.0).round() / 100.0 } else { 0.0 });
    // Whenever its shields are up, as the page draws its bubble by this: a ship that nothing hurts has no side down.
    let own = own_sides.map(|c| Sides { charge: share(&c, own_full), down: can.map_or([0; 6], |o| o.hurt.down.map(|d| d.min(1))) });
    let foe = other.as_ref().filter(|x| !x.is_gone()).and_then(|x| x.sides(now)).map(|(s, full)| Sides { charge: share(&s.charge, full), down: s.down.map(|d| d.min(1)) });
    let sides = [own, foe];
    let f = &mut run.fight;
    f.own_aim = own_aim;
    let shown = std::mem::take(&mut f.shown);
    Picture {
        enemy,
        lost: f.lost,
        cleared: f.cleared,
        left: f.left,
        ray_looks: shown.rays.iter().map(ray_looks).collect(),
        burst_looks: shown.bursts.iter().map(|b| burst_looks(&f.told, b)).collect(),
        splashes: shown.rays.iter().map(|r| (r.shot, r.to)).chain(shown.bursts.iter().map(|b| (b.shot, b.at))).flat_map(|(shot, end)| splashes(&f.told, shot, end)).collect(),
        shown,
        flies,
        flies_at,
        stands: Some(stands).filter(|s| f.told_stands.replace(*s) != Some(*s)),
        sides: Some(sides).filter(|s| f.told_sides.replace(*s) != Some(*s)),
        looks: Some(looks).filter(|l| f.told_looks.replace(*l) != Some(*l)),
        changes: Some(f.told.changes).filter(|c| f.told_changes.replace(*c) != Some(*c)),
    }
}

/// The list's third part: who of the crew holds fire, and why.
pub fn held(run: &mut Run) -> Result<Vec<(usize, Why)>, SohError> {
    look_at(run, |look, field| look.held(field))
}

/// Which guns bear on the target, each with who sits at it and why it doesn't; none without a target.
pub fn bears(run: &mut Run) -> Result<Vec<crew_fire::Bears>, SohError> {
    look_at(run, |look, field| look.bears(field))
}

fn look_at<T>(run: &mut Run, f: impl FnOnce(&crew_fire::Look<'_>, &Field<'_>) -> Result<Vec<T>, SohError>) -> Result<Vec<T>, SohError> {
    if !OPEN || run.other.is_none() {
        return Ok(vec![]);
    }
    let Run { fight, own, other, you, now, .. } = run;
    let Some(Manned { ship, asks, outside, crew, gunnery: g, .. }) = manned(Who::Own, own, other, fight) else { return Ok(vec![]) };
    let commanded = you.body.parent == In::Ship || crew.people.iter().any(|p| p.role == Role::Officer);
    let (order, stunned) = (crew_fire::order_in_force(&g), guns::stunned(&g, *now));
    let look = crew_fire::Look { me: g.me, copy: &g.guns.copy, loads: &g.guns.loads, order, stunned, in_air: outside.in_atmosphere, commanded, places: &crew.places, people: &crew.people };
    let mine = Party::Crewed(party::Crewed { ship, asks, can: g.can, known: g.known });
    f(&look, &Field::of(g.me, mine, g.other, &mut g.fight.dice, None, *now))
}

/// A gun of the user's ship, for the page's choice of rounds.
#[derive(Clone, PartialEq, Debug)]
pub struct GunRow {
    pub gun: PartId,
    pub is_turret: bool,
    pub module: u16,
    /// None for a bay that fires nothing.
    pub round: Option<u16>,
    /// The commodity ids it takes.
    pub takes: Vec<u16>,
    /// Of a turret's load.
    pub left: Option<u32>,
}

impl Guns {
    pub fn rows(&self, ship: &Ship) -> Vec<GunRow> {
        use crate::checks::data::sys;
        let guns = ship.works.systems.iter().filter(|s| matches!(s.id.system, sys::WEAPON | sys::TURRET));
        guns.map(|s| GunRow {
            gun: s.id.which,
            is_turret: s.id.system == sys::TURRET,
            module: s.module,
            round: self.loads.rounds.get(&s.id.which).copied(),
            takes: arms::taken_by(s.module).iter().map(|r| r.cid).collect(),
            left: self.loads.turrets.get(&s.id.which).map(|b| b.left),
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::data::{cid, sys};
    use crate::format::build::box_faces;
    use crate::format::design::DesignType;
    use crate::format::new_design::new_design;
    use crate::format::part_types::{HULL, STATION_SENSOR, STATION_SHIELD};
    use crate::format::parts::{Part, PartBody, PartList};
    use crate::model::testing::listed;
    use crate::checks::rounds::WeaponEffect;
    use crate::preview::camera::View;
    use crate::preview::character::Character;
    use crate::preview::orders::{Did, Word};
    use crate::preview::outside::{Outside, Setting};
    use crate::preview::wish::KeySet;
    use crate::build::new_part::{new_part, PartGeometry};
    use crate::build::part_modules::set_part_module;
    use crate::build::rooms::{add_room, RoomOptions, RoomSpec};
    use crate::format::props::{decode_props, with_props, DesignProps, ScTail};
    use crate::given::TypeOrName;
    use crate::model::commands::add_part;
    use crate::preview::works::{Drive, Shields, SysId, System};
    use crate::preview::run::{Choices, Entry};
    use crate::vec3::distance;

    /// A hull 60 ft long and nothing in it, with the user outside in space, and another like it 1,000 m ahead.
    fn run() -> Run {
        let hull = Part { body: PartBody::List { mesh: box_faces(&[-15.0, -30.0, -10.0], &[15.0, 30.0, 10.0]), suffix: [].into() }, ..listed(HULL, 0, &[]) };
        let d = new_design(DesignType::Spacecraft, None).unwrap().with_parts(PartList::new(vec![Arc::new(hull)].into()));
        let choices = Choices { setting: Setting::Space, power_on: true, view: View::First, views: Default::default(), body: Character::DEFAULT_HUMAN, keys: KeySet::Classic, starlight: None };
        let entry = Entry { eye: [-60.0, 0.0, 0.0], toward: [1.0, 0.0, 0.0], looked_at: None, aboard: false };
        let mut run = Run::enter(&d, choices, &entry).unwrap().0;
        run.pick_target(&d, "Other".into(), None, &Place { range_m: 1_000.0, bearing: 0.0 }, enemy::Behaves::StandsStill).unwrap().unwrap();
        run
    }
    /// A bay's shot on its way out, aimed at the target as it lies.
    fn pulled(run: &mut Run) -> ShotId {
        let shot = run.fight.told.fired(PartId(9), By::User, (311, 1, 87), run.now);
        let foe = run.other.as_mut().unwrap().party();
        let (at, on_target) = (foe.aimed_at(), foe.aim());
        let aim = run.own.ship.works.motion.lies().place_in(&at);
        run.own.guns.waiting.push(Pulled { shot, bay: PartId(9), by: By::User, round: 311, count: 1, quality: 87, from: [0.0; 3], aim, on_target, at: run.now });
        shot
    }
    /// What the line of the bay that waits meets first.
    fn meets(run: &mut Run) -> Option<On> {
        let p = run.own.guns.waiting[0].clone();
        let Run { fight, own, other, now, .. } = run;
        let mut m = manned(Who::Own, own, other, fight).unwrap();
        let field = m.gunnery.field(m.ship, m.asks, None, *now);
        let lies = field.lies(Who::Own);
        field.meets(&lies.place_out(&p.from), &lies.place_out(&p.aim), Some(Who::Own)).unwrap().map(|m| m.1.on)
    }

    #[test]
    fn a_bay_that_waits_follows_a_target_that_is_moved() {
        let mut run = run();
        pulled(&mut run);
        let before = meets(&mut run);
        assert!(before.is_some());
        for place in [Place { range_m: 2_000.0, bearing: 0.0 }, Place { range_m: 2_000.0, bearing: 90.0 }] {
            run.place_target(&place);
            assert!(meets(&mut run).is_some(), "{place:?}");
        }
    }

    /// The hull of `run` twice, the other with a crew, which it has no berth for.
    fn against_a_crew() -> Run {
        let mut run = run();
        let d = run.own.copy.design.clone();
        let place = Place { range_m: 1_000.0, bearing: 180.0 };
        let e = Enemy::of_design(&d, "Other".into(), None, super::super::orders::Posture::Berserk, &mut run).unwrap().unwrap();
        run.unpick();
        run.other = Some(Other::Crewed(Box::new(e)));
        run.to_open_space(&place);
        run.place_target(&place);
        run
    }

    #[test]
    fn an_enemy_with_a_crew_is_met_in_open_space_and_only_put_there_once() {
        let mut run = against_a_crew();
        let w = run.own.outside.world;
        let (own, other) = (run.own.ship.works.motion.lies(), run.other.as_ref().unwrap().lies());
        assert!([own.place, other.place].iter().all(|at| matches!(w.rules(at), Sway::Star(_)) && w.sun_reaches(at)));
        // Level by the way up there, and the other right astern.
        let at = own.place_in(&other.place);
        assert!(distance(&at, &[0.0, -1_000.0 * FEET_PER_METER, 0.0]) < 1.0, "{at:?}");
        assert!(run.own.outside.up[2] > 0.999_999 && run.own.outside.setting == Setting::Space);
        assert_eq!(run.fight.cleared, Some(run.now));
        run.to_open_space(&Place { range_m: 1_000.0, bearing: 180.0 });
        assert_eq!(run.own.ship.works.motion.place, own.place);
        run.remove_target();
        assert_eq!((run.fight.cleared, run.fight.left, run.own.ship.works.motion.place), (None, None, own.place));
    }

    #[test]
    fn another_start_takes_an_enemy_with_a_crew_away_and_says_so_until_the_next_target() {
        let mut run = against_a_crew();
        let shot = pulled(&mut run);
        run.fight_moved();
        assert!(run.other.is_none() && run.own.sees.target.is_none() && run.fight.cleared.is_none());
        assert!(run.fight.told.shots.iter().any(|s| s.id == shot && s.came == Came::Nothing));
        assert_eq!(run.fight.left, Some(run.now));
        let d = run.own.copy.design.clone();
        run.pick_target(&d, "Other".into(), None, &Place { range_m: 1_000.0, bearing: 0.0 }, enemy::Behaves::StandsStill).unwrap().unwrap();
        assert_eq!(run.fight.left, None);
    }

    #[test]
    fn the_fight_stops_where_the_users_ship_would_be_lost_and_goes_on_once_both_are_mended() {
        let mut run = against_a_crew();
        enemy::lost(&mut run);
        assert_eq!(run.fight.lost, None);
        let shot = pulled(&mut run);
        run.own.can.as_mut().unwrap().hurt.ended = Some((hurt::Ended::Structure, run.now));
        enemy_of(&mut run).ship.works.motion.speed = [0.0, 394.0, 0.0];
        let at = enemy_of(&mut run).ship.works.motion.place;
        enemy::lost(&mut run);
        assert!(run.fight.lost.is_some() && run.own.guns.waiting.is_empty());
        // One on its way is held where it was, as what flies is.
        (0..100).for_each(|_| enemy::fly(&mut run));
        let held = &enemy_of(&mut run).ship.works.motion;
        assert_eq!((held.place, held.speed), (at, [0.0; 3]));
        assert!(run.fight.told.shots.iter().any(|s| s.id == shot && s.came == Came::Nothing));
        run.mend_ships().unwrap();
        assert!(run.fight.lost.is_none() && !run.own.is_destroyed());
    }

    fn enemy_of(run: &mut Run) -> &mut Vessel {
        let Some(Other::Crewed(e)) = &mut run.other else { panic!("no crew") };
        &mut e.vessel
    }

    #[test]
    fn a_beam_the_user_fires_is_the_ships_and_an_enemy_remembers_it() {
        let mut run = against_a_crew();
        run.own.ship.works.systems.push(System { id: SysId { system: sys::WEAPON, which: PartId(9) }, module: cid::ENERGY_WEAPON_BAY_MODULE, quality: 200, hits: 60, health: 60, health_max: 60, feeds: None, overclocked: false, takes: 60 });
        for _ in 0..200 {
            let shot = pulled(&mut run);
            run.now += 3_000;
            second(&mut run, Who::Own).unwrap();
            let harmed = run.fight.told.shots.iter().find(|s| s.id == shot).is_some_and(|s| s.hits.iter().any(|h| h.damage != [0.0; 2]));
            let now = run.now;
            assert_eq!(enemy_of(&mut run).can.as_ref().unwrap().harmed_at, harmed.then_some(now));
            if harmed {
                return;
            }
        }
        panic!("no beam did harm");
    }

    #[test]
    fn the_ship_tells_what_left_a_bay_and_what_a_shot_did_to_the_other() {
        let mut run = run();
        let shot = pulled(&mut run);
        (run.own.guns.waiting[0].round, run.own.guns.waiting[0].shot) = (300, shot);
        run.now += 3_000;
        second(&mut run, Who::Own).unwrap();
        let said = |run: &mut Run| std::mem::take(&mut run.own.ship.works.mission.said).into_iter().map(|l| (l.who, l.what)).collect::<Vec<_>>();
        assert_eq!(said(&mut run), [(None, Word::Away { target: "Other".into(), round: 300, count: 1, sort: arms::Sort::LargeMissile })]);
        let on = On::Side(crate::preview::works::Side::Left);
        let effects = [Some(WeaponEffect::Heat), Some(WeaponEffect::Pierce)];
        let hit = hit::HitReport { who: Who::Foe, on, at: None, shield: [30.0, 0.0], armor: [10.0, 0.0], effects, damage: [120.0, 4.0], crits: 1, went: vec![], side_down: false, stunned_ms: None, set_fire: false, set_acid: false, ended: None };
        // What reached the user's own ship is not the other's.
        let mine = hit::HitReport { who: Who::Own, ..hit.clone() };
        party::says_hit(&mut run.own.ship, "Other".into(), std::slice::from_ref(&mine), run.now);
        assert_eq!(said(&mut run), []);
        party::says_hit(&mut run.own.ship, "Other".into(), &[hit.clone(), mine, hit], run.now);
        let did = vec![Did { effect: WeaponEffect::Heat, damage: 240.0, absorbed: 80.0 }, Did { effect: WeaponEffect::Pierce, damage: 8.0, absorbed: 0.0 }];
        assert_eq!(said(&mut run), [(None, Word::Hit { target: "Other".into(), crits: 1, did, destroyed: false })]);
    }

    #[test]
    fn acid_that_is_gone_ends_the_red_alert() {
        let mut run = against_a_crew();
        let can = run.own.can.as_mut().unwrap();
        can.hurt.acid = Some(hurt::Acid { strength: 1, quality: 1, since: run.now });
        hit::carry(&mut run.own.ship, &can.hurt).unwrap();
        assert!(run.own.ship.works.harm.burns_or_corrodes);
        run.now += 60_000;
        second(&mut run, Who::Own).unwrap();
        assert!(run.own.can.as_ref().unwrap().hurt.acid.is_none() && !run.own.ship.works.harm.burns_or_corrodes);
    }

    #[test]
    fn a_cloak_takes_the_enemy_off_the_users_scopes_and_nearer_leaves_a_contact_without_a_name() {
        let mut run = against_a_crew();
        let seen = |run: &mut Run, range_m: f64| {
            run.place_target(&Place { range_m, bearing: 0.0 });
            (run.is_enemy_hidden(), enemy::seen(run).unwrap().hidden, run.own.sees.target.as_ref().map(|t| t.name.clone()))
        };
        assert_eq!(seen(&mut run, 1_000.0), (false, false, Some("Other".into())));
        // Without sensors 2,000 ft.
        enemy_of(&mut run).ship.works.cloaked = true;
        assert_eq!(seen(&mut run, 1_000.0), (true, true, None));
        assert_eq!(seen(&mut run, 500.0), (false, false, Some("Unidentified Contact".into())));
    }

    /// A bridge with an officer's seat, a sensor and a shield station and a berth for each, in a ship with a plant, a drive, a capacitor, fuel and shields.
    fn a_bridge() -> Arc<Design> {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let with = |d: &Arc<Design>, ty: &str, geometry: PartGeometry| add_part(d, &new_part(d, &TypeOrName::Name(ty.into()), &geometry, None, &Default::default()).unwrap()).unwrap().0;
        let d = with(&d, "Hull", PartGeometry::Faces { faces: box_faces(&[-2.0, -2.0, -2.0], &[62.0, 32.0, 14.0]) });
        let named = RoomOptions { name: Some("Bridge".into()), ..RoomOptions::default() };
        let mut d = add_room(&d, Ok(&RoomSpec::Box { min: [0.0; 3], max: [60.0, 30.0, 12.0] }), &named).unwrap().design;
        let facing = |x: f64, y: f64| PartGeometry::AtFacing { at: [x, y, 3.0], facing: [-1.0, 0.0, 0.0], size: None, up: None };
        for (i, ty) in ["StationCommand", "StationSensor", "StationShield"].iter().enumerate() {
            d = with(&d, ty, facing(8.0 * i as f64 + 5.0, 8.0));
            d = with(&d, if i == 0 { "BerthOfficer" } else { "BerthCrew" }, facing(8.0 * i as f64 + 5.0, 24.0));
        }
        // A shield or a sensor volume wants its station's module.
        for (ty, module) in [(STATION_SENSOR, cid::SENSOR_MODULE), (STATION_SHIELD, cid::ENERGY_SHIELD_MODULE)] {
            let id = d.parts.iter().find(|p| p.ty == ty).unwrap().id;
            d = set_part_module(&d, id, module.into()).unwrap().0;
        }
        let Some(DesignProps::Spacecraft(pre, tail)) = decode_props(&d.head).unwrap() else { panic!("no ship") };
        let tail = ScTail { capacitor: 400, fuel: 500, maneuver_drive: 600, power_plant: 300, sensors: 200, shields: 200, ..tail };
        with_props(&d, &DesignProps::Spacecraft(pre, tail)).unwrap()
    }

    #[test]
    fn the_users_ship_made_ready_is_as_ready_as_the_enemy() {
        let d = a_bridge();
        let choices = Choices { setting: Setting::Space, power_on: false, view: View::First, views: Default::default(), body: Character::DEFAULT_HUMAN, keys: KeySet::Classic, starlight: None };
        let mut run = Run::enter(&d, choices, &Entry { eye: [-90.0, 8.0, 40.0], toward: [0.0, 1.0, -1.0], looked_at: None, aboard: true }).unwrap().0;
        run.pick_target(&d, "Other".into(), None, &Place { range_m: 1_000.0, bearing: 0.0 }, enemy::Behaves::Attacks).unwrap().unwrap();
        let is = |v: &super::super::vessel::Vessel| {
            let (p, w) = (&v.ship.power, &v.ship.works);
            // Who takes which seat goes by each crew's own dice; which seats are taken doesn't.
            let mut seats: Vec<_> = v.crew.people.iter().filter_map(|p| p.wants.seat).collect();
            seats.sort();
            (p.capacitor, p.plant_on, p.is_new, w.drive, w.fuel, w.shield_charge, w.shields, seats)
        };
        let Some(Other::Crewed(e)) = &run.other else { panic!("no enemy") };
        let enemy = is(&e.vessel);
        // All that making ready is about, so that equal isn't equally cold.
        assert!(enemy.0 > 0.0 && enemy.1 && enemy.3 != Drive::Off && enemy.6 == Shields::Up && enemy.7.len() == 3, "{enemy:?}");
        assert_ne!(is(&run.own), enemy);
        run.own.make_ready(run.now);
        assert_eq!(is(&run.own), enemy);
    }

    #[test]
    fn mending_fills_both_shields_and_counts_afresh() {
        let mut run = run();
        let system = SysId { system: sys::SHIELD, which: PartId(0) };
        run.own.ship.works.systems.retain(|s| s.id != system);
        run.own.ship.works.systems.push(System { id: system, module: cid::ENERGY_SHIELD_MODULE, quality: 87, hits: 60, health: 60, health_max: 60, feeds: None, overclocked: false, takes: 60 });
        let shot = pulled(&mut run);
        run.fight.told.ended(shot, Came::Missed { chance: 700 }, vec![], run.now);
        run.mend_ships().unwrap();
        assert_eq!(run.own.ship.works.shield_charge, [60.0; 6]);
        assert_eq!(run.fight.told.tallies, [told::Tally::default(); 2]);
    }

    #[test]
    fn at_another_start_the_target_is_where_it_was_wanted_and_nothing_is_on_its_way() {
        let mut run = run();
        let shot = pulled(&mut run);
        run.own.outside = Outside::of(Setting::Ground, Some(-10.0));
        run.own.ship.works.motion = run.own.outside.rests();
        run.fight_moved();
        assert!(run.own.guns.waiting.is_empty() && run.fight.thrown.is_empty());
        assert!(run.fight.told.shots.iter().any(|s| s.id == shot && s.ended.is_some() && s.came == Came::Nothing));
        // It is raised over the ground, by no more than its size and the 100 ft.
        let far = distance(&run.other.as_ref().unwrap().lies().place, &run.own.ship.works.motion.place);
        assert!((far - 1_000.0 * FEET_PER_METER).abs() < 200.0, "{far}");
        assert!(run.own.sees.target.is_some());
    }
}
