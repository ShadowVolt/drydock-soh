// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! One hit on a ship, and what it goes on doing: stun, fire, acid. **The one function all shots end in is `hit`.** Shield, armor, critical hits and what goes to the structure are `checks::fight::resolve_hit`'s, the estimate's own;
//! here are the dice it wants, the system that takes the damage, and what follows. Job 4.2 (FIGHT.md). Cites are OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp unless they name another.

use super::arms::{Weapon, Which};
use super::hurt::{is_structural, Acid, Ended, Hurt, CONDITIONS_MS};
use super::meet::On;
use super::Who;
use crate::checks::data::{cid, sys};
use crate::checks::fight::{resolve_apart, Die, Rolls, Side};
use crate::checks::rounds::WeaponEffect;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::preview::crew::dice::Dice;
use crate::preview::given::Ms;
use crate::preview::ship::Ship;
use crate::preview::works::{Harm, SysId};
use crate::render::game_screens::Alert;
use crate::vec3::{Vec2, Vec3};

/// The ship that is hit: its damage and the charge of its shield's sides, wherever it keeps that.
pub struct Struck<'a> {
    pub who: Who,
    pub hurt: &'a mut Hurt,
    pub charge: &'a mut [f64; 6],
}

/// What a hit did, all in hit points; the pairs are the round's first and second effect.
#[derive(Clone, PartialEq, Debug)]
pub struct HitReport {
    pub who: Who,
    /// The side of the shield, or the part, it met. The damage doesn't go by the part.
    pub on: On,
    /// Where a burst's hit met it, in the world's frame, for the picture; None for a beam's, which ends there.
    pub at: Option<Vec3>,
    pub shield: Vec2,
    pub armor: Vec2,
    /// Which effects these are: a blast may have one of a round's two alone, as the first.
    pub effects: [Option<WeaponEffect>; 2],
    /// What got through both; of a stun, the quarter that harms.
    pub damage: Vec2,
    pub crits: u8,
    /// Which systems took it, and how much each. 4,294,967,295 is the game's -1 (`damage`).
    pub went: Vec<(SysId, u32)>,
    /// The side is down by it.
    pub side_down: bool,
    /// For how long it is stunned from now on, when this hit did that.
    pub stunned_ms: Option<Ms>,
    pub set_fire: bool,
    pub set_acid: bool,
    /// It is the hit that destroys it.
    pub ended: Option<Ended>,
}

/// TargetAttacked and CombatApplyDamage for one hit (atom/entities/base/daatom.cpp:6598-6788, dasc:2701-3103). `on` a side means that the shield was hit; `w` is a hit's own weapon, without a radius (`Weapon::as_piece`, `alone`).
///
/// **The dice, in this order, or no recording can be compared:** `rolls`' two to four; stun (1,000), if a stun effect got through; then for effect 2 and after it effect 1, structure before systems, each with something to give: the system
/// (`drawn`), the burned part (100, only for 10 hits and more), and 1 of 100 for leaking fuel or lost cargo where fuel or hold was drawn and the ship still stands; at last fire (100), where it can catch fire. What leaks and lost cargo change
/// is left out, and their die is thrown all the same; cargo that is lost throws one more for each thing (davessel.cpp:10499-10542), so record with an empty hold.
///
/// The hit that destroys a ship ends there, with the rest of its damage undone. One after `Hurt::ended` still counts on the user's ship, and there is none on the target's.
pub fn hit(struck: &mut Struck<'_>, w: &Weapon, on: On, dice: &mut Dice, now: Ms) -> Result<HitReport, SohError> {
    let Struck { who, hurt, charge } = struck;
    let rolls = rolls(w, dice);
    let side = match on {
        On::Side(s) => Some(s as usize),
        On::Part(_) => None,
    };
    let before = side.map_or(Side { units: 0.0, down: 0.0 }, |k| Side { units: charge[k], down: hurt.down[k].into() });
    // Past its end a ship is no longer in the game: it is taken as just at its end, or a critical hit would do more to systems than the hit has.
    let damaged = if hurt.ended.is_some() { hurt.structural().min(hurt.structure()) } else { hurt.structural() };
    let did = resolve_apart(&hurt.of, &before, damaged.into(), &w.volley, side.is_some(), &rolls);
    let h = did.hit;
    let mut out = HitReport {
        who: *who,
        on,
        at: None,
        shield: h.shield,
        effects: [Some(w.volley.round.first.effect), w.volley.round.second.as_ref().map(|p| p.effect)],
        armor: h.armor,
        damage: h.damage,
        crits: h.crits as u8,
        went: vec![],
        side_down: false,
        stunned_ms: None,
        set_fire: false,
        set_acid: false,
        ended: None,
    };

    if did.stun > 0.0 && dice.roll(1, 1_000, 0) <= stuns_in_1000(did.stun as i32) && hurt.stun.add(1.0 + did.stun as f32 / 100.0, now) {
        // Six seconds in all are the most there can be.
        out.stunned_ms = (1..=6_000).find(|ms| !hurt.stun.is_on(now + ms));
    }

    let shielded = h.shield != [0.0; 2];
    if let Some(k) = side.filter(|_| shielded) {
        charge[k] = h.side.units;
        hurt.down[k] = h.side.down as u8;
        out.side_down = h.side.down > before.down;
    }
    if h.damage == [0.0; 2] {
        return Ok(out);
    }

    for (structural, hits) in [(true, did.to_hull[1]), (false, did.to_systems[1]), (true, did.to_hull[0]), (false, did.to_systems[0])] {
        if hits > 0.0 {
            let (went, ended) = damage(hurt, structural, hits as u32, dice, now);
            out.went.extend(went);
            if ended.is_some() {
                out.ended = ended;
                return Ok(out);
            }
        }
    }
    if shielded {
        return Ok(out);
    }

    // Fire and acid (dasc:3052-3101).
    if !hurt.on_fire && nearly_gone(hurt) {
        out.set_fire = true;
        hurt.on_fire = true;
    }
    let round = &w.volley.round;
    let acid = [round.first.effect == WeaponEffect::Acid, round.second.as_ref().is_some_and(|p| p.effect == WeaponEffect::Acid)];
    if hurt.acid.is_none() && ((acid[0] && h.damage[0] > 0.0) || (acid[1] && h.damage[1] > 0.0)) {
        // The first effect's, if that is acid, even when only the second got through.
        let strength = if acid[0] { h.damage[0] } else { h.damage[1] };
        out.set_acid = true;
        hurt.acid = Some(Acid { strength: strength.min(255.0) as u8, quality: w.volley.quality as u8, since: now });
    }
    let burns = (h.damage[0] > 0.0 && w.sets_fire(Which::First)) || (h.damage[1] > 0.0 && w.sets_fire(Which::Second));
    if burns && !hurt.on_fire && dice.roll(1, 100, 0) <= burns_in_100(hurt) {
        out.set_fire = true;
        hurt.on_fire = true;
    }
    Ok(out)
}

/// Critical (100), the second only after a first and with a second effect, the damage of the first, the damage of the second (daatom.cpp:6626-6656, :6680, :6745).
pub(super) fn rolls(w: &Weapon, dice: &mut Dice) -> Rolls {
    // A die without faces is thrown like any other and gives 0 (util/audice.h:157-190).
    let damage = |d: &Die, dice: &mut Dice| {
        let got = dice.roll(1, d.faces as u32, d.mod_ as i32);
        f64::from(if d.faces == 0.0 { d.mod_ as i32 } else { got })
    };
    let crit = dice.roll(1, 100, 0).into();
    let crit2 = if crit > 95.0 && w.dice.second.is_some() { dice.roll(1, 100, 0).into() } else { 0.0 };
    let first = damage(&w.dice.first, dice);
    let second = w.dice.second.as_ref().map_or(0.0, |d| damage(d, dice));
    Rolls { crit, crit2, damage: first, damage2: second }
}

/// How likely a hit stuns, of the undivided damage, in an int as in the game (dasc:2716).
fn stuns_in_1000(damage: i32) -> i32 {
    damage.wrapping_mul(1_000) / damage.saturating_add(300)
}

/// DamageSystem with AuDamage::AddDamage (dasc:3105-3172, data/core/audamage.cpp:132-139, :171-197): where a part of a hit went, and whether it destroyed the ship. It goes whole into one system, past its end too.
///
/// A part that burns out takes 10 of the hits. The plain ones stop at 2^32 - 1; their sum with the parts, and the structure's, are 32-bit sums, as in the game (audamage.cpp:171-197).
/// A hit of -1 (`strike` in checks/fight.rs) is added the same way.
fn damage(hurt: &mut Hurt, structural: bool, hits: u32, dice: &mut Dice, now: Ms) -> (Option<(SysId, u32)>, Option<Ended>) {
    // The user's own ship goes on past its end, and has only one.
    let over = hurt.ended.is_some();
    let Some(k) = drawn(hurt, structural, dice) else {
        if over {
            return (None, None);
        }
        hurt.ended = Some((Ended::NoSystemLeft, now));
        return (None, Some(Ended::NoSystemLeft));
    };
    let share = hits / 10;
    // Every system has a module, so every one has parts that burn (AuShipSystemArray::SystemModule, atom/systems/aushipsystem.cpp:281-323).
    let burns = share > 0 && dice.roll(1, 100, 0) as u32 <= share;
    let s = &mut hurt.systems[k];
    let plain = s.hurt.wrapping_sub(s.burned.wrapping_mul(10)).saturating_add(if burns { hits - 10 } else { hits });
    s.burned += u32::from(burns);
    s.hurt = plain.wrapping_add(s.burned.wrapping_mul(10));
    let id = s.id;
    if !over && hurt.structural() >= hurt.structure() {
        hurt.ended = Some((Ended::Structure, now));
        return (Some((id, hits)), Some(Ended::Structure));
    }
    if matches!(id.system, sys::FUEL | sys::HOLD) {
        dice.roll(1, 100, 0);
    }
    (Some((id, hits)), None)
}

/// SelectStructuralSystemToDamage and SelectNonstructuralSystemToDamage (dasc:18882-18956): one that isn't gone yet, weighed by the hit points it has left. Its place in `Hurt::systems`; None when all are gone, which ends the ship.
/// The game throws `Random` of 32 bits in place of a die once more than 2^31 hit points are left; here it is the die still. At the volume cap, with full armor and the best hull, a ship has some 700 million.
fn drawn(hurt: &Hurt, structural: bool, dice: &mut Dice) -> Option<usize> {
    let can = || hurt.systems.iter().enumerate().filter(|(_, s)| is_structural(s.id) == structural && s.left() > 0);
    let all = can().fold(0_u32, |sum, (_, s)| sum.saturating_add(s.left()));
    if all == 0 {
        return None;
    }
    let at = dice.roll(1, all, -1) as u32;
    let mut sum = 0_u32;
    can().find(|(_, s)| {
        sum = sum.saturating_add(s.left());
        at < sum
    })
    .map(|(k, _)| k)
}

/// From 90% damage on a ship burns by itself (dasc:3055-3066).
fn nearly_gone(hurt: &Hurt) -> bool {
    hurt.structural() as f32 / hurt.structure() as f32 >= 0.9
}

/// FireProbability (davessel.cpp:19507-19540), in 100, by the hull and how much of the structure is gone.
///
/// The product is a quint32, as in the game (davessel.cpp:19507-19540).
fn burns_in_100(hurt: &Hurt) -> i32 {
    let most = hurt.structure();
    if most == 0 {
        return 0;
    }
    let (least, more) = match hurt.of.hull {
        cid::METAL_HULL_MODULE => (2, 68_u32),
        cid::MAGMIUM_HULL_MODULE => (1, 59),
        cid::VULCIUM_HULL_MODULE => (0, 50),
        cid::ADAMANTINE_HULL_MODULE => (0, 40),
        _ => return 0,
    };
    least + (more.wrapping_mul(hurt.structural()) / most) as i32
}

/// Fire and acid, when they are due (`Hurt::conditions_at`, every 10 s; DaUnit::TickConditions, atom/entities/units/daunit.cpp:1424-1473): 1 to 20 for a fire, which goes on for good; for acid by its strength, which fades
/// (atom/core/aucondition.cpp:1200-1230, :1384-1415; .h:697-716). They go past shield and armor, straight to `drawn`. **Acid sets a fire on a ship that is 90% gone,** as any damage does; nothing else comes of them.
///
/// The game goes by which began first, which `Hurt` doesn't have. Here acid is first, as it is where one hit brings both; in the round in which it is gone the game then passes over the one behind it.
pub fn conditions(struck: &mut Struck<'_>, dice: &mut Dice, now: Ms) -> Result<Vec<Condition>, SohError> {
    let Struck { who, hurt, .. } = struck;
    let who = *who;
    hurt.conditions_at = now + CONDITIONS_MS;
    // A fire that acid sets now has its first round with the next.
    let burning = hurt.on_fire;
    let mut out = vec![];
    if let Some(a) = hurt.acid {
        let alive = (now.saturating_sub(a.since) / 1_000).min(100_000) as i32;
        let (strength, lasts) = (i32::from(a.strength), (i32::from(a.strength) + 1) * (i32::from(a.quality) + 1));
        if alive >= lasts {
            hurt.acid = None;
            return Ok(out);
        }
        // Corrosiveness.
        let eats = if strength == 0 { 0 } else { (strength * (lasts - alive) / lasts + 9) / 10 };
        let hits = dice.roll(1, eats as u32 + 1, -1);
        if hits > 0 {
            out.push(burned(who, hurt, true, hits as u32, dice, now));
            if who == Who::Foe && hurt.ended.is_some() {
                return Ok(out);
            }
            hurt.on_fire |= out[0].ended.is_none() && nearly_gone(hurt);
        }
    }
    if burning {
        let hits = dice.roll(1, 20, 0) as u32;
        out.push(burned(who, hurt, false, hits, dice, now));
    }
    Ok(out)
}

fn burned(who: Who, hurt: &mut Hurt, acid: bool, hits: u32, dice: &mut Dice, now: Ms) -> Condition {
    let (went, ended) = damage(hurt, true, hits, dice, now);
    Condition { who, acid, went: went.unwrap_or((SysId { system: sys::HULL, which: PartId(0) }, 0)), ended }
}

/// A round of fire or acid.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Condition {
    pub who: Who,
    pub acid: bool,
    /// The hull with 0 when nothing of the structure was left to take it.
    pub went: (SysId, u32),
    pub ended: Option<Ended>,
}

/// The user's own ship works with what it has left (DamageStateChanged, davessel.h:977-988, with UpdateSystemsHealth, dasc:11484, davessel.cpp:7236): works.rs `Ship::harmed` does it, by `Hurt::left_of` and what the alert goes by. Called
/// after every hit on it. Nothing here ends the run, whatever is left.
pub fn carry(ship: &mut Ship, hurt: &Hurt) -> Result<(), SohError> {
    let harm = Harm {
        structure: alert_of_structure(hurt),
        systems: alert_of_systems(hurt),
        burns_or_corrodes: hurt.on_fire || hurt.acid.is_some(),
        stun: hurt.stun,
        wrecked: hurt.systems.iter().filter(|s| s.left() == 0).map(|s| s.id).collect(),
    };
    ship.harmed(|id| hurt.left_of(id), harm);
    Ok(())
}

/// Percent (util/audef.h:917-921).
fn percent(n: u32, of: u32) -> i32 {
    (n as f32 / of as f32 * 100.0).round() as i32
}

/// AlertConditionOfStructure (davessel.cpp:11461-11491).
fn alert_of_structure(hurt: &Hurt) -> Alert {
    let most = hurt.structure();
    let left = most.saturating_sub(hurt.structural());
    match if most == 0 { 0 } else { percent(left, most) } {
        ..=10 => Alert::Red,
        11..=49 => Alert::Yellow,
        _ => Alert::Green,
    }
}

/// AlertConditionOfSystems (davessel.cpp:11494-11514) but for the air, by the worst of all but hull, hold and fuel (DamageReportPercent, dasc:18975-19012): red for one that is gone, yellow past half.
fn alert_of_systems(hurt: &Hurt) -> Alert {
    let worst = hurt.systems.iter().filter(|s| !is_structural(s.id)).map(|s| if s.left() == 0 { 100 } else { percent(s.hurt, s.most).min(99) }).max();
    match worst.unwrap_or(0) {
        100.. => Alert::Red,
        51..=99 => Alert::Yellow,
        _ => Alert::Green,
    }
}

// Worked out by hand from the lines cited above. The box has the game's own hits.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fight::Target;
    use crate::checks::rounds::round_info;
    use crate::preview::fight::hurt::{Harmable, Stun};
    use crate::preview::works::Side as Facing;

    /// 1,000 in the hull, 100 in the fuel, 500 in a framework, and one turret of 1. No armor.
    fn hurt() -> Hurt {
        let of = Target { hull: cid::METAL_HULL_MODULE, hull_q: 87.0, armor_level: 0.0, structure: 1_600.0, systems: Some([1_000.0, 0.0, 100.0]), shield: Some(cid::ENERGY_SHIELD_MODULE), shield_q: 87.0, side_units: 50.0, radius_ft: 100.0 };
        let one = |system, part, most| Harmable { id: SysId { system, which: PartId(part) }, most, hurt: 0, burned: 0 };
        let systems = vec![one(sys::HULL, 0, 1_000), one(sys::FUEL, 0, 100), one(sys::TURRET, 9, 1)];
        Hurt { of, systems, down: [0; 6], stun: Stun::default(), on_fire: false, acid: None, conditions_at: CONDITIONS_MS, ended: None }
    }

    #[test]
    fn a_hit_goes_whole_into_one_system() {
        let mut h = hurt();
        // Place 1,050 of 1,100 is in the fuel; a part burns; no leak.
        let mut dice = Dice::given(vec![1_050, 5, 50, 0, 7]);
        assert_eq!(damage(&mut h, true, 300, &mut dice, 0), (Some((SysId { system: sys::FUEL, which: PartId(0) }, 300)), None));
        assert_eq!((h.systems[1].hurt, h.systems[1].burned), (300, 1));
        assert_eq!(damage(&mut h, true, 1_000, &mut dice, 0).1, None);
        // 1,300 of 1,600, and nothing is left to draw.
        assert_eq!(damage(&mut h, true, 1, &mut dice, 5), (None, Some(Ended::NoSystemLeft)));
        assert_eq!(h.ended, Some((Ended::NoSystemLeft, 5)));
    }

    #[test]
    fn a_hit_of_minus_one_is_added_as_the_game_adds_it() {
        let mut h = hurt();
        h.systems[0].hurt = 990;
        assert_eq!(damage(&mut h, true, u32::MAX, &mut Dice::given(vec![0, 100]), 0).1, None);
        assert_eq!((h.systems[0].hurt, h.systems[0].burned), (9, 1));
    }

    #[test]
    fn a_stun_chance_is_the_games() {
        assert_eq!([stuns_in_1000(300), stuns_in_1000(2_147_483), stuns_in_1000(2_147_484)], [500, 999, -999]);
    }

    #[test]
    fn a_side_pays_for_a_hit_and_nothing_burns_behind_it() {
        let mut h = hurt();
        let mut charge = [50.0; 6];
        let w = Weapon::of(&round_info(311).unwrap(), 87, 1, 0.0, false).as_piece();
        // No critical hit; 1,500 points, of which the side stops 500 and the bare hull 160; the hull, and no part burns.
        let mut dice = Dice::given(vec![50, 1_500, 0, 100]);
        let told = hit(&mut Struck { who: Who::Foe, hurt: &mut h, charge: &mut charge }, &w, On::Side(Facing::Top), &mut dice, 0).unwrap();
        assert!(told.side_down && !told.set_fire);
        assert_eq!((told.shield, told.armor, told.went[0].1), ([500.0, 0.0], [160.0, 0.0], 840));
        assert_eq!((charge[Facing::Top as usize], charge[Facing::Left as usize], h.down[Facing::Top as usize]), (0.0, 50.0, 20));
    }

    #[test]
    fn acid_fades_and_sets_a_fire_near_the_end() {
        let mut h = hurt();
        h.systems[0].hurt = 1_000;
        h.systems[1].hurt = 90;
        h.of.structure = 1_200.0;
        h.acid = Some(Acid { strength: 9, quality: 0, since: 0 });
        let mut charge = [0.0; 6];
        let mut struck = Struck { who: Who::Foe, hurt: &mut h, charge: &mut charge };
        let came = conditions(&mut struck, &mut Dice::given(vec![1, 0, 50]), 5_000).unwrap();
        assert_eq!((came.len(), came[0].went.1, came[0].acid), (1, 1, true));
        assert!(struck.hurt.on_fire);
        assert!(conditions(&mut struck, &mut Dice::given(vec![]), 15_000).unwrap().is_empty() && struck.hurt.acid.is_none());
    }
}
