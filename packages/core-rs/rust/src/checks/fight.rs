// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! How one ship's weapons do against another (checks/fight.ts). The first half is the game's own arithmetic for a hit on a ship, statement by
//! statement: the dice, the armor, the shield, the critical hits, where the damage goes, the chance to hit and the shield's recharge. `f` stands
//! where the game holds a C++ float, `int32` where it casts one to an int, `u32_of` where it holds a quint32. The second half is Drydock's: it
//! reads the two designs, fires the bays by a simple timetable, and counts many simulated fights with its own dice. An estimate, never a
//! prediction.

use crate::checks::calc::{armor_level, c_round, calculate, nominal_power_output, truthy};
use crate::checks::combat::{combat_report, drive_gap, equipment_volume_hits, hull_gap, module_gap, plant_gap, CombatValuesHitsKey};
use crate::checks::data::{cid, quality_boost_f, sys, CUBIC_FEET_PER_CUBIC_METER};
use crate::checks::report::{build_ship_report, BuildShipReportO, ShipReport};
use crate::checks::rounds::{armor_against, round_info, ArmorAgainstMode, Round, RoundPart, WeaponEffect};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::js::jsmath::pow;
use crate::js::jsnum::{fround as f, imul, js_max, js_min, to_int32, to_uint32};
use crate::planned::Makers;
use crate::vec3::{Vec2, Vec3};
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The ship that is shot at.
#[derive(Clone)]
pub struct Target {
    /// The hull module, and the quality of the hull's armor.
    pub hull: u16,
    pub hull_q: f64,
    /// 0 to 10, a C++ float (calc.ts armorLevel).
    pub armor_level: f64,
    /// The structure's hit points: the ship is destroyed when the damage to it reaches them.
    pub structure: f64,
    /// Of those, what hull, hold and fuel have. A framework's hits are in `structure` and in none of these, as it is no system
    /// (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:3958-3964, :5819-5843), as in the game.
    /// None where nobody has said: then all of it can be shot away.
    pub systems: Option<Vec3>,
    /// The shield module, or None without shields.
    pub shield: Option<u16>,
    pub shield_q: f64,
    /// The capacitor units a full side holds: the shield's units in play, whole.
    pub side_units: f64,
    /// Feet from the design's origin to the farther corner of its hull's extents.
    pub radius_ft: f64,
}

/// What one bay fires at once: `count` rounds that hit or miss together.
#[derive(Clone)]
pub struct Volley {
    pub round: Round,
    pub quality: f64,
    pub count: f64,
    pub range_m: f64,
    /// Capacitor units; 0 for a round that isn't a beam.
    pub power_per_volley: f64,
}

/// The game's dice for one hit: `crit` and `crit2` are 1 to 100, `damage` and `damage2` what damage_dice's dice give, modifier included.
#[derive(Clone)]
pub struct Rolls {
    pub crit: f64,
    pub crit2: f64,
    pub damage: f64,
    pub damage2: f64,
}

/// The side of the shield that faces the attacker.
#[derive(Clone)]
pub struct Side {
    /// Capacitor units left.
    pub units: f64,
    /// Seconds for which the side stays scrambled and stops nothing.
    pub down: f64,
}

/// One hit. The pairs are the round's first and second effect. All but the side are hit points.
#[derive(Clone)]
pub struct Hit {
    pub shield: Vec2,
    pub armor: Vec2,
    /// What got through both; for a stun effect, the quarter of it that does damage.
    pub damage: Vec2,
    pub crits: f64,
    pub to_hull: f64,
    pub to_systems: f64,
    pub side: Side,
}

/// The faces of a damage die and what is added to its roll.
#[derive(Clone)]
pub struct Die {
    pub faces: f64,
    pub mod_: f64,
}

/// A volley with the part id of the bay that fires it.
#[derive(Clone)]
pub struct BayVolley {
    pub round: Round,
    /// The rounds' own: the game makes a shot's weapon of the ammunition in the hold, a clone of the lens or other round, and boosts the damage by
    /// that one's quality (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:16882-16898). The bay's counts for the range alone. As
    /// bay_volley makes it, the rounds are as good as the bay; FightSetup::rounds_q says otherwise.
    pub quality: f64,
    pub count: f64,
    pub range_m: f64,
    /// Capacitor units; 0 for a round that isn't a beam.
    pub power_per_volley: f64,
    pub part: PartId,
}

/// The ship that shoots: every bay that fires rounds, in part id order, and its power.
#[derive(Clone)]
pub struct Attacker {
    pub volleys: Vec<BayVolley>,
    /// Units the capacitor holds.
    pub capacitor: f64,
    /// Units a second the power plant makes past what life support, sensors, shields that are up and the maneuver drive at full use; can be
    /// below 0. FTL drives and weapons aren't in it (`calc_power_usage`).
    pub spare_per_second: f64,
    /// 0 without sensors.
    pub sensor_q: f64,
    /// Why its power can't be worked out: then nothing can be said of its beams, and the other rounds still have their direct hits.
    pub no_power: Option<String>,
}

#[derive(Clone)]
pub struct FightSetup {
    /// The distance to the target as a share of the weapons' range, 0 to 1.
    pub distance: f64,
    /// The target's speed against the attacker's, in meters a second.
    pub speed_ms: f64,
    /// The round each bay fires, by part id. A bay not named here, or given a round it can't fire, keeps its own.
    pub rounds: std::collections::BTreeMap<PartId, u16>,
    /// The quality of the rounds in the hold, which a shot's damage has. None takes each bay's own, and the estimate says so.
    pub rounds_q: Option<f64>,
    pub seed: f64,
    /// 10,000 at most.
    pub fights: f64,
}

/// When the simulated fights got to something: half of them, and nine in ten, by this; None when fewer ever did.
#[derive(Clone)]
pub struct Spread {
    pub half: Option<f64>,
    pub most: Option<f64>,
    /// The fights that never did.
    pub unfinished: f64,
}

/// Something the estimate leaves out, and which way it would move a real fight: longer, shorter, or either way.
#[derive(Clone)]
pub struct LeftOut {
    pub text: String,
    pub effect: LeftOutEffect,
}

named! {
    /// Something the estimate leaves out, and which way it would move a real fight: longer, shorter, or either way.
    pub enum LeftOutEffect {
        Longer = "longer",
        Shorter = "shorter",
        Either = "either",
    }
}

#[derive(Clone)]
pub struct FightEstimate {
    /// Volleys until the facing side first lets shots through; None for a target whose shields never stop a shot.
    pub shield_down: Option<Spread>,
    /// Volleys, misses included, until the target is destroyed. Each bay's shot is a volley of its own.
    pub destroyed: Spread,
    /// Seconds from the first bay's firing until the target is destroyed.
    pub seconds: Spread,
    /// For one volley of the first energy bay; 0 when none fires.
    pub hit_chance: f64,
    /// One direct hit by each bay that fires no beam, lowest to highest: the hit points a full side of the shield takes, and the hit points that
    /// get past the bare hull's armor. The highest on the hull is with critical hits.
    pub direct: Vec<FightEstimateDirect>,
    pub left: Vec<LeftOut>,
    /// The part ids of the energy bays that never have the power for a volley at full power; they never fire in the estimate.
    pub idle_bays: Vec<PartId>,
    /// Why there is no estimate. The spreads then hold nothing: show this in their place.
    pub cant_estimate: Option<String>,
}

#[derive(Clone)]
pub struct FightEstimateDirect {
    pub bay: PartId,
    pub round: String,
    pub on_shield: Vec2,
    pub on_hull: Vec2,
}

/// A ship read from a design, or why it can't be worked out (the original's `cantEstimate`): a sentence for the user, a draft for the owner's
/// text pass.
pub type Read<T> = Result<T, String>;

/// The dice of a volley's damage, one for each of the round's effects.
#[derive(Clone)]
pub struct DamageDice {
    pub first: Die,
    pub second: Option<Die>,
}

/// When and how the formulas were compared with the game's own code.
#[derive(Clone)]
pub struct FightChecked {
    pub date: &'static str,
    pub source: &'static str,
}

/// When and how the formulas were last compared with the game's own code; None until they are.
pub const FIGHT_CHECKED: Option<FightChecked> = Some(FightChecked {
    date: "2026-12-22",
    source: "OpenShoresMain@063e763, its own combat code run on 20,000 single hits and 703 hits in runs (preview/fight/recorded.rs)",
});

// ------------------------------------------------------------------ the game's arithmetic

/// A C++ (int) cast of a float as the game's x86-64 build does it: what doesn't fit becomes the lowest int.
fn int32(x: f64) -> f64 {
    if (-2147483648.0..2147483648.0).contains(&x) { x.trunc() } else { -2147483648.0 }
}

fn u32_of(x: f64) -> f64 {
    f64::from(to_uint32(x))
}

fn i32_of(x: f64) -> f64 {
    f64::from(to_int32(x))
}

/// source: OpenShoresMain@063e763 src/lib/util/audef.h:2459-2468 (QualityBoosted: roundf of a float product), held to `lo` and a quint16's
/// limit.
pub(crate) fn boosted(val: f64, quality: f64, lo: f64) -> f64 {
    js_min(js_max(c_round(f(val * quality_boost_f(quality))), lo), 65535.0)
}

/// source: OpenShoresMain@063e763 src/lib/data/economy/auitem.h:3677-3747 (Damage1, Damage2, DamageMod1, DamageMod2, each held to a quint16),
/// times the rounds that hit together (OpenShoresMain@063e763 src/lib/data/core/aucombat.cpp:214-222).
fn die(p: &RoundPart, quality: f64, count: f64) -> Die {
    let faces = if truthy(p.damage) { boosted(p.damage, quality, 1.0) } else { 0.0 };
    let mod_ = boosted(p.damage_mod, quality, 0.0);
    if count > 1.0 { Die { faces: f64::from(imul(faces, count)), mod_: f64::from(imul(mod_, count)) } } else { Die { faces, mod_ } }
}

/// The dice the game rolls for a volley's damage, one for each of the round's effects.
pub fn damage_dice(v: &Volley) -> DamageDice {
    dice_of(&v.round, v.quality, v.count)
}

fn dice_of(round: &Round, quality: f64, count: f64) -> DamageDice {
    DamageDice { first: die(&round.first, quality, count), second: round.second.as_ref().map(|p| die(p, quality, count)) }
}

/// source: OpenShoresMain@063e763 src/lib/util/audice.h:157-190 (Roll of one die with a modifier). `random` is the generator's 32 bits. The
/// game's 1-faced die gives 1 and its 0-faced die 0, before the modifier.
fn roll(d: &Die, random: u32) -> f64 {
    if d.faces <= 1.0 {
        return i32_of(d.faces + d.mod_);
    }
    i32_of(1.0 + js_min((d.faces * f64::from(random)) / 4294967296.0, 2147483646.0).trunc() + d.mod_)
}

/// source: OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2658-2678 (ShieldEnergyEffect, ShieldKineticEffect and
/// ShieldEffectFactor, a float).
fn shield_effect_factor(module: Option<u16>, effect: WeaponEffect) -> f64 {
    use WeaponEffect::*;
    let energy = matches!(effect, Cold | Electric | Heat | Radiation);
    let kinetic = matches!(effect, Acid | Bludgeon | Crush | Implant | Pierce | Slash | Sonic);
    match module {
        Some(cid::KINETIC_SHIELD_MODULE) if energy => 0.5,
        Some(cid::ENERGY_SHIELD_MODULE) if kinetic => 0.75,
        Some(cid::CLOAKING_SHIELD_MODULE) => f((if kinetic { 0.75 } else { 1.0 }) * f(0.7)),
        _ => 1.0,
    }
}

/// source: OpenShoresMain@063e763 src/lib/data/designs/auscreport.h:960-968 (ShieldDissipatePerDamagePoint, a float).
fn dissipate_per_point(quality: f64) -> f64 {
    f(1.0 / if truthy(quality) { f(10.0 * quality_boost_f(quality)) } else { 10.0 })
}

/// One effect of a volley against one target, as far as it doesn't depend on the dice or the shield's charge.
struct Arm {
    absorb: f64,
    block: f64,
    pierce: f64,
    strike: f64,
    shield_factor: f64,
    stun: bool,
}

struct Loaded {
    one: Arm,
    two: Option<Arm>,
    dissipate: f64,
    structure: f64,
}

/// source: OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:11511-11526 (the hull's absorb and block; the absorbed share takes
/// no quality, where the report's does). A beam arrives as a projectile, and so does a blast: AttackArea makes it one before it hits
/// (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:5962-5967). Pierce is a float share of 1 (OpenShoresMain@063e763
/// src/lib/data/economy/auitem.h:3638-3641), and only strike-through grows with the count.
fn arm(t: &Target, p: &RoundPart, quality: f64, count: f64) -> Arm {
    let hull = armor_against(t.hull, ArmorAgainstMode::Projectile, p.effect);
    let strike = boosted(p.strike_through, quality, 0.0);
    Arm {
        absorb: hull.absorb,
        block: f(f(hull.block * quality_boost_f(t.hull_q)) * f(f(t.armor_level) + 1.0)),
        pierce: f(p.armor_pierce / 100.0),
        strike: if count > 1.0 { f(strike * count) } else { strike },
        shield_factor: shield_effect_factor(t.shield, p.effect),
        stun: p.effect == WeaponEffect::Stun,
    }
}

fn load(t: &Target, quality: f64, count: f64, first: &RoundPart, second: Option<&RoundPart>) -> Loaded {
    Loaded {
        one: arm(t, first, quality, count),
        two: second.map(|p| arm(t, p, quality, count)),
        dissipate: dissipate_per_point(t.shield_q),
        structure: t.structure,
    }
}

/// A hit's figures, written in place, with the side of the shield it meets.
#[derive(Default)]
struct Outcome {
    shield1: f64,
    shield2: f64,
    armor1: f64,
    armor2: f64,
    damage1: f64,
    damage2: f64,
    crits: u8,
    /// What a stun effect got through, before it is cut to a quarter: how likely it stuns goes by this.
    stun: f64,
    to_hull: Vec2,
    to_systems: Vec2,
    units: f64,
    down: f64,
}

/// The hull's armor after a critical hit, armor pierce and strike-through (OpenShoresMain@063e763
/// src/lib/atom/entities/base/daatom.cpp:6632-6674).
fn armor_takes(a: &Arm, crit: bool, damage: f64) -> f64 {
    let (mut absorb, mut block) = if crit { (a.absorb / 2.0, a.block / 2.0) } else { (a.absorb, a.block) };
    if a.pierce > 0.0 {
        absorb = js_max(f(absorb - a.pierce), 0.0);
    }
    if a.strike > 0.0 {
        block = js_max(f(block - a.strike), 0.0);
    }
    u32_of(int32(f(f(f(damage) * absorb) + block).ceil()))
}

/// What the shield, the armor and the ship get of one effect's roll. The comparisons are the game's, of ints
/// (daatom.cpp:6676-6722).
fn shared_out(a: &Arm, block: f64, crit: bool, roll: f64) -> [f64; 3] {
    if roll.is_nan() || roll <= 0.0 {
        return [0.0; 3];
    }
    let shield = u32_of(int32(block.ceil()));
    if i32_of(shield) >= roll {
        return [roll, 0.0, 0.0];
    }
    let armor = armor_takes(a, crit, roll);
    if i32_of(shield + armor) >= roll { [shield, u32_of(roll - shield), 0.0] } else { [shield, armor, u32_of(roll - (armor + shield))] }
}

/// One hit. It reads the side from `o` and writes everything back to it.
/// source: OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:6597-6788 (TargetAttacked: what the shield, then the armor, take from each
/// effect) and OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2680-2817 (CombatArmorEffectiveness' shield block, then
/// CombatApplyDamage: stun, the shield's drain, and where the damage goes). The game's shield absorbs no share of a hit, only a block, so its
/// `aux1Absorb` of 0 is left out.
fn strike(l: &Loaded, o: &mut Outcome, damaged: f64, on_shield: bool, crits: [f64; 2], rolls: [f64; 2]) {
    let (one, two) = (&l.one, l.two.as_ref());
    // The shield's block, both effects from the charge before the hit (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2683-2697).
    let per_charge = if on_shield { f(f(o.units) / l.dissipate) } else { 0.0 };
    let block1 = f(per_charge * one.shield_factor);
    let mut block2 = two.map_or(0.0, |two| f(per_charge * two.shield_factor));

    o.crits = match (crits[0] > 95.0, two.is_some() && crits[1] > 95.0) {
        (false, _) => 0,
        (true, false) => 1,
        (true, true) => 2,
    };

    // Effect 1 (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:6650-6715).
    [o.shield1, o.armor1, o.damage1] = shared_out(one, block1, o.crits > 0, rolls[0]);

    // Effect 2 gets what effect 1 left of the shield (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:6718-6722).
    [o.shield2, o.armor2, o.damage2] = [0.0; 3];
    if let Some(two) = two {
        if on_shield && block1 > 0.0 && o.shield1 > 0.0 {
            let unused = f(1.0 - f(f(o.shield1) / block1));
            block2 = f(block2 * if unused > 0.0 { unused } else { 0.0 });
        }
        [o.shield2, o.armor2, o.damage2] = shared_out(two, block2, o.crits == 2, rolls[1]);
    }

    // A stun does a quarter of its damage, rounded up (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2704-2713).
    let quarter = |x: f64| f64::from(to_uint32(x + 3.0) >> 2);
    o.stun = 0.0;
    if one.stun && o.damage1 > 0.0 {
        o.stun += o.damage1;
        o.damage1 = quarter(o.damage1);
    }
    if two.is_some_and(|two| two.stun) && o.damage2 > 0.0 {
        o.stun += o.damage2;
        o.damage2 = quarter(o.damage2);
    }

    // The side pays for what it took (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2724-2756). Its charge is a double, the cost
    // a float.
    if o.shield1 != 0.0 || o.shield2 != 0.0 {
        let mut points = f(f(o.shield1) / one.shield_factor);
        if let Some(two) = two {
            points = f(points + f(f(o.shield2) / two.shield_factor));
        }
        let used = f(points * l.dissipate);
        if o.units > used {
            o.units -= used;
        } else {
            o.units = 0.0;
            o.down += 20.0;
        }
        if o.down > 60.0 {
            o.down = 60.0;
        }
    }

    // Without a critical hit all of it goes to the structure; with one, the share already damaged goes to systems (OpenShoresMain@063e763
    // src/lib/atom/entities/vehicles/dasc.cpp:2774-2817, with StructuralIntegrity, OpenShoresMain@063e763
    // src/lib/atom/entities/vehicles/davessel.cpp:20633-20636).
    (o.to_hull, o.to_systems) = ([0.0; 2], [0.0; 2]);
    if o.damage1 == 0.0 && o.damage2 == 0.0 {
        return;
    }
    let share = f(f(damaged) / f(l.structure));
    let systems = |damage: f64, crit: bool| if crit { u32_of(int32(f(f(damage) * share).ceil())) } else { 0.0 };
    let (systems1, systems2) = (systems(o.damage1, o.crits > 0), systems(o.damage2, o.crits == 2));
    // The systems' part is worked out in a float, as in the game (dasc.cpp:2774-2817). The rest for the structure is a 32-bit figure, taken as the
    // game takes it (hit.rs `damage`).
    o.to_hull = [u32_of(o.damage1 - systems1), u32_of(o.damage2 - systems2)];
    o.to_systems = [systems1, systems2];
}

/// One hit on the target, with the dice given. `damaged` is the structural damage it already has. `on_shield` is whether the hit meets the shield,
/// which stops_shots tells; without a shield module it never does. `rolls.crit2` counts only with a second effect and a first critical hit.
pub fn resolve_hit(t: &Target, side: &Side, damaged: f64, v: &Volley, on_shield: bool, r: &Rolls) -> Hit {
    resolve_apart(t, side, damaged, v, on_shield, r).hit
}

/// A hit with what its two effects do each, which the ship takes one after the other.
pub(crate) struct Apart {
    pub hit: Hit,
    pub to_hull: Vec2,
    pub to_systems: Vec2,
    /// The undivided damage of its stun effects.
    pub stun: f64,
}

pub(crate) fn resolve_apart(t: &Target, side: &Side, damaged: f64, v: &Volley, on_shield: bool, r: &Rolls) -> Apart {
    let mut o = Outcome { units: side.units, down: side.down, ..Outcome::default() };
    let l = load(t, v.quality, v.count, &v.round.first, v.round.second.as_ref());
    strike(&l, &mut o, damaged, on_shield && t.shield.is_some(), [r.crit, r.crit2], [r.damage, r.damage2]);
    let hit = Hit {
        shield: [o.shield1, o.shield2],
        armor: [o.armor1, o.armor2],
        damage: [o.damage1, o.damage2],
        crits: f64::from(o.crits),
        to_hull: o.to_hull[0] + o.to_hull[1],
        to_systems: o.to_systems[0] + o.to_systems[1],
        side: Side { units: o.units, down: o.down },
    };
    Apart { hit, to_hull: o.to_hull, to_systems: o.to_systems, stun: o.stun }
}

fn holds(units: f64, down: f64) -> bool {
    units > 2.0 && !truthy(down)
}

/// Whether the side stops a shot: more than 2 units, and not scrambled (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:11433).
pub fn stops_shots(side: &Side) -> bool {
    holds(side.units, side.down)
}

/// The game's MIN and MAX macros, which take the second value when the comparison fails (OpenShoresMain@063e763 src/lib/math/aumath.h:145-146).
fn game_min(x: f64, y: f64) -> f64 {
    if x < y { x } else { y }
}
fn game_max(x: f64, y: f64) -> f64 {
    if x > y { x } else { y }
}

/// The chance that a bay's beams hit, all of them together, as a C++ float. The sensor quality is the attacker's; 0, for no sensors, counts as 1.
/// The formula holds the result to 0.05 and 0.98, but its own terms never take it below 0.60.
/// source: OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:16733-16749 (BayBeamHitChance).
pub fn hit_chance(t: &Target, distance_ft: f64, range_ft: f64, speed_ft_s: f64, sensor_q: f64) -> f64 {
    let range = f(range_ft);
    let range_frac = if range > 0.0 { game_max(game_min(1.0, distance_ft / range), 0.0) } else { 0.0 };
    let small = game_max(game_min(1.0, (100.0 - t.radius_ft) / 90.0), 0.0);
    let fast = speed_ft_s / (speed_ft_s + 600.0);
    let sensor = game_max(game_min(0.15, (quality_boost_f(if truthy(sensor_q) { sensor_q } else { 1.0 }) - 1.0) * 0.1), 0.0);
    let hit = 0.95 + sensor - range_frac * (0.05 + 0.3 * game_max(fast, small));
    f(game_max(game_min(0.98, hit), 0.05))
}

/// What the shields take from the ship's capacitor in a second, a float as it is passed on: a 600th of what one side holds, 60 units at least, and
/// a tenth of that while they are up.
/// source: OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:4398-4412. Left out: the limit of what the capacitor holds.
fn charge_per_second(side_units: f64, up: bool) -> f64 {
    let mut amount = side_units / (60.0 * 10.0);
    if amount < 60.0 {
        amount = 60.0;
    }
    if up {
        amount /= 10.0;
    }
    f(amount)
}

/// The side after one second of recharge and recovery, when it is the only side that needs power: it then gets all of it. `up` is whether the
/// shields are raised, which a scrambled side doesn't change; it charges while it is down.
/// source: OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.h:4221-4259 (ShieldCharge) and OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/davessel.cpp:15024-15034 (ShieldStabilize), each once a second.
pub fn shield_second(t: &Target, side: &Side, up: bool) -> Side {
    let down = if truthy(side.down) { side.down - 1.0 } else { 0.0 };
    if t.shield.is_none() {
        return Side { units: side.units, down };
    }
    if side.units >= t.side_units {
        return Side { units: t.side_units, down };
    }
    let need = t.side_units - side.units;
    let available = charge_per_second(t.side_units, up);
    Side { units: side.units + if need > available { available } else { need }, down }
}

/// Drydock's shortcut for a whole number of shield_second's with the shields up, all at once.
pub fn shield_seconds(t: &Target, side: &Side, seconds: f64) -> Side {
    let down = js_max(side.down - seconds, 0.0);
    if t.shield.is_none() {
        return Side { units: side.units, down };
    }
    Side { units: js_min(side.units + seconds * charge_per_second(t.side_units, true), t.side_units), down }
}

// ------------------------------------------------------------------ the two ships (Drydock's own from here on, but for the figures cited)

/// The rounds each bay module fires at once for a whole number of units, and the one Drydock takes at first, which is the report's example.
/// source: OpenShoresMain@063e763 src/lib/util/audef.h:2748-2778 (BayWeaponCannons, BayWeaponEjectorRacks, BayWeaponProjectors,
/// BayWeaponLaunchers): a float division, rounded, and 1.
fn bay_kind(module: u16) -> Option<(f64, u16)> {
    match module {
        cid::BALLISTIC_WEAPON_BAY_MODULE => Some((10.0, 11)),
        cid::ENERGY_WEAPON_BAY_MODULE => Some((25.0, 311)),
        cid::WEAPON_DEPLOYMENT_BAY_MODULE => Some((100.0, 12)),
        cid::WEAPON_LAUNCHER_BAY_MODULE => Some((90.0, 68)),
        _ => None,
    }
}

fn is_beam(r: &Round) -> bool {
    r.bay == Some(cid::ENERGY_WEAPON_BAY_MODULE)
}

/// What a bay fires at full power, or None for a bay that fires no rounds. The count is the game's in play: from the bay's working units, which are
/// its hit points, so a fraction of a unit is lost (OpenShoresMain@063e763 src/lib/atom/parts/dpstationweapon.cpp:1157-1213, with the units of
/// OpenShoresMain@063e763 src/lib/atom/systems/aushipsystem.cpp:528-533). The report counts from the volume itself, and can print one more. A beam
/// takes one unit of power (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:6142-6148). The range is BayWeaponRange's, twice the
/// moon's orbit of 15,800 m times the quality boost (OpenShoresMain@063e763 src/lib/data/designs/auscdesign.h:169-173).
pub fn bay_volley(part: PartId, module: u16, quality: f64, volume_m3: f64) -> Option<BayVolley> {
    let (per, round) = bay_kind(module)?;
    let units = equipment_volume_hits(volume_m3);
    if !truthy(units) {
        return None;
    }
    let round = round_info(round)?;
    let count = c_round(f(f(units) / per)) + 1.0;
    Some(BayVolley { part, quality, count, range_m: 15800.0 * 2.0 * quality_boost_f(quality), power_per_volley: if is_beam(&round) { count } else { 0.0 }, round })
}

/// The attacker a design makes with parts of this quality, or why it can't be worked out. The words are drafts for the owner's text pass.
pub fn attacker_of(d: &Arc<Design>, quality: f64) -> Result<Read<Attacker>, SohError> {
    let Some(r) = build_ship_report(d, &BuildShipReportO { quality: Some(quality) })? else { return Ok(Err("The attacker isn't a ship.".into())) };
    Ok(attacker_from(&r))
}

/// The same from its report, which Preview has already; a gap in its power alone is `no_power`.
pub fn attacker_from(r: &ShipReport) -> Read<Attacker> {
    let c = calculate(r);
    let power = [("capacitor", module_gap(r.capacitor.module, &sys::CAPACITOR)), ("power plant", plant_gap(r)), ("maneuver drive", drive_gap(r))];
    let no_power = power.into_iter().find_map(|(what, gap)| gap.map(|gap| format!("The attacker's {what} can't be worked out: {gap}.")));
    let mut volleys = vec![];
    // An empty bay fires nothing.
    for (&part, b) in r.bays.iter().filter(|(_, b)| b.module != cid::INVALID) {
        if let Some(gap) = module_gap(b.module, &sys::WEAPON) {
            return Err(format!("The attacker's weapon bay {part} can't be worked out: {gap}."));
        }
        volleys.extend(bay_volley(part, b.module, b.quality, b.volume));
    }
    Ok(Attacker {
        volleys,
        capacitor: c.capacitor_max,
        spare_per_second: nominal_power_output(r, &c) - c.idle_power_with_shields,
        sensor_q: if truthy(r.sensor.volume) && r.sensor.module != cid::INVALID { r.sensor.quality } else { 0.0 },
        no_power,
    })
}

/// The target a design makes with parts of this quality, or why it can't be worked out. The words are drafts for the owner's text pass.
pub fn target_of(d: &Arc<Design>, quality: f64) -> Result<Read<Target>, SohError> {
    let Some(r) = build_ship_report(d, &BuildShipReportO { quality: Some(quality) })? else { return Ok(Err("The target isn't a ship.".into())) };
    Ok(target_from(&r))
}

/// The same from its report, which Preview has already.
pub fn target_from(r: &ShipReport) -> Read<Target> {
    if let Some(gap) = hull_gap(r).or_else(|| module_gap(r.hull.module, &sys::HULL)) {
        return Err(format!("The target's hit points can't be worked out: {gap}."));
    }
    let shielded = truthy(r.shield.volume);
    if let Some(gap) = shielded.then(|| module_gap(r.shield.module, &sys::SHIELD)).flatten() {
        return Err(format!("The target's shields can't be worked out: {gap}."));
    }
    // RoughHullRadius (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:5330-5338).
    let hits = combat_report(r, &calculate(r)).hits;
    let of = |k: CombatValuesHitsKey| hits.get(&k).copied().unwrap_or(0.0);
    let reach = |p: &[f64; 3]| p[0] * p[0] + p[1] * p[1] + p[2] * p[2];
    Ok(Target {
        hull: r.hull.module,
        hull_q: r.hull.quality,
        armor_level: armor_level(r.armor_volume, r.hull_volume),
        structure: of(CombatValuesHitsKey::Structure),
        systems: Some([CombatValuesHitsKey::Hull, CombatValuesHitsKey::Hold, CombatValuesHitsKey::Fuel].map(of)),
        shield: shielded.then_some(r.shield.module),
        shield_q: r.shield.quality,
        // The shield's units as a ship's system holds them, (int)ceilf (OpenShoresMain@063e763 src/lib/atom/systems/aushipsystem.cpp:505-510), which
        // is what a full side is charged to.
        side_units: f((r.shield.volume * CUBIC_FEET_PER_CUBIC_METER) / 256.0).ceil(),
        radius_ft: r.hull_extents.as_ref().map_or(0.0, |b| js_max(reach(&b.min), reach(&b.max)).sqrt()),
    })
}

// ------------------------------------------------------------------ the estimate

/// Draft for the owner's text pass.
const LEFT: [(&str, LeftOutEffect); 10] = [
    ("The target's crew can repair damage during the fight.", LeftOutEffect::Longer),
    ("Fires and acid aboard the target keep doing damage between hits.", LeftOutEffect::Shorter),
    ("Critical hits also damage systems, and damaged weapons, shields and power plants do less or stop.", LeftOutEffect::Either),
    ("The target can shoot back and damage the attacker's weapons and power.", LeftOutEffect::Longer),
    ("A ship can turn a fresh side of its shields to the attacker. Here every volley comes at the same side.", LeftOutEffect::Longer),
    ("Gunners take time to react and fire again. Here each bay fires as soon as it is ready and has the power.", LeftOutEffect::Longer),
    ("A bay fires only as many beams as there are lenses for it in the hold. Here there are always enough.", LeftOutEffect::Longer),
    (
        "Every bay fires at full power. A gunner can set a lower power to fire fewer beams at a time, which takes less from the capacitor.",
        LeftOutEffect::Either,
    ),
    ("A critical hit also destroys the target once none of its systems is undamaged, which can end a long fight sooner.", LeftOutEffect::Shorter),
    (
        "Power output drifts during a fight. Here the attacker's stays the same, and the target always has enough to recharge its shields.",
        LeftOutEffect::Either,
    ),
];
/// Draft for the owner's text pass. Shown when the quality of the rounds isn't given.
const ROUNDS_AS_BAY: (&str, LeftOutEffect) = (
    "Each bay's lenses, shells, bombs, rockets or missiles are taken to have the quality of the bay. In the game the damage depends on the quality of \
     the ones in the hold.",
    LeftOutEffect::Either,
);
const STUN: (&str, LeftOutEffect) =
    ("Stasis beams can stun the target for a few seconds, and its shields don't recharge while it is stunned.", LeftOutEffect::Shorter);
const NO_SENSORS: (&str, LeftOutEffect) =
    ("The attacker has no sensors, so its crew hold their fire. The estimate assumes a player fires the bays.", LeftOutEffect::Longer);
/// Draft for the owner's text pass. Shown only when the distance is past 90% of the range.
const CREW_RANGE: (&str, LeftOutEffect) = (
    "Crew fire a bay only within 90% of its range, and only within the range of the ship's sensors. At this distance the estimate fits a player \
     firing the bays, not the crew.",
    LeftOutEffect::Longer,
);

fn left_out((text, effect): (&str, LeftOutEffect)) -> LeftOut {
    LeftOut { text: text.to_owned(), effect }
}

/// The fewest beams a gunner can have the bay fire: power setting 0 of 0 to 40, `BayWeaponProjectors(hits) * (setting + 1)/41` in whole numbers, and 1 at
/// the least (OpenShoresMain@063e763 src/lib/atom/parts/dpstationweapon.cpp:1202-1213).
fn fewest(v: &BayVolley) -> f64 {
    js_max((v.count / 41.0).trunc(), 1.0)
}

/// `helped`: those of `ids` that would fire at a lower power. Draft for the owner's text pass.
fn idle_left(ids: &[PartId], helped: &[PartId]) -> LeftOut {
    let (who, need) = match ids {
        [rest @ .., last] if !rest.is_empty() => {
            let rest: Vec<String> = rest.iter().map(PartId::to_string).collect();
            (format!("Bays {} and {last} never fire", rest.join(", ")), "Their volleys need")
        }
        _ => (format!("Bay {} never fires", ids.first().map(PartId::to_string).unwrap_or_default()), "Its volley needs"),
    };
    let lower = match helped {
        [] => String::new(),
        _ if helped.len() == ids.len() => " A gunner can set a lower power to fire fewer beams.".to_owned(),
        [one] => format!(" At bay {one} a gunner can set a lower power to fire fewer beams."),
        [rest @ .., last] => {
            let rest: Vec<String> = rest.iter().map(PartId::to_string).collect();
            format!(" At bays {} and {last} a gunner can set a lower power to fire fewer beams.", rest.join(", "))
        }
    };
    LeftOut {
        text: format!("{who} in the estimate. {need} at least as much power as the capacitor holds, or the other bays use the power first.{lower}"),
        effect: LeftOutEffect::Shorter,
    }
}

const MAX_VOLLEYS: usize = 1000;
/// Ours: more fights than these make an answer slow and no better.
const MAX_FIGHTS: f64 = 10_000.0;
/// A fired bay's beam leaves 2 seconds later, and only then can the bay fire again (OpenShoresMain@063e763
/// src/lib/atom/entities/base/daatom.h:416-422).
const CYCLE_SECONDS: f64 = 2.0;

/// A small seeded generator (mulberry32): 32 random bits a call. Drydock's own, not the game's.
struct Generator(u32);

impl Generator {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(a | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        t ^ (t >> 14)
    }
}

/// Who fires when, the same in every fight: each bay in turn as soon as it is ready and the capacitor holds more than its volley takes
/// (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:6142-6153), from a full capacitor. Gives each volley's bay (a place in
/// `beams`) and the second it lands; it stops at MAX_VOLLEYS, or when no bay will ever have the power again. And for each bay the most the capacitor held
/// when it was that bay's turn: one that never fired would have at a power below that.
fn timetable(beams: &[BayVolley], a: &Attacker) -> (Vec<(usize, f64)>, Vec<f64>) {
    let mut out = vec![];
    let mut met = vec![0.0; beams.len()];
    let mut ready = vec![0.0; beams.len()];
    let least = beams.iter().fold(f64::INFINITY, |m, v| js_min(m, v.power_per_volley));
    let mut level = a.capacitor;
    let mut second = 0.0;
    loop {
        for (i, v) in beams.iter().enumerate() {
            met[i] = js_max(met[i], level);
            if ready[i] > second || v.power_per_volley >= level {
                continue;
            }
            level -= v.power_per_volley;
            ready[i] = second + CYCLE_SECONDS;
            out.push((i, second + CYCLE_SECONDS));
            if out.len() == MAX_VOLLEYS {
                return (out, met);
            }
        }
        // On to the next second in which something can happen: one at a time while a bay is in its cycle or holds back for another, else straight to
        // when the smallest volley has its power.
        let mut wait = 1.0;
        if level <= least {
            if a.spare_per_second <= 0.0 || a.capacitor <= least {
                return (out, met);
            }
            wait = js_max(((least - level) / a.spare_per_second).floor() + 1.0, 1.0);
            // The last of the seconds passed over, in which nobody fires.
            let passed = js_min(js_max(level + (wait - 1.0) * a.spare_per_second, 0.0), a.capacitor);
            met.iter_mut().for_each(|m| *m = js_max(*m, passed));
        }
        second += wait;
        level = js_min(js_max(level + wait * a.spare_per_second, 0.0), a.capacitor);
    }
}

/// A hit goes whole into one of the systems that have hit points left, drawn by how many (OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/dasc.cpp:18917-18954). False when none has any, which destroys the ship (:3148-3152).
fn falls_on(left: &mut Vec3, hits: f64, random: u32) -> bool {
    let all = left[0] + left[1] + left[2];
    if all <= 0.0 {
        return false;
    }
    let mut at = roll(&Die { faces: all, mod_: -1.0 }, random);
    for l in left.iter_mut() {
        if at < *l {
            *l = js_max(*l - hits, 0.0);
            break;
        }
        at -= *l;
    }
    true
}

/// The spread of the values that were reached, out of `fights`.
fn spread(mut reached: Vec<f64>, fights: f64) -> Spread {
    reached.sort_by(f64::total_cmp);
    let by = |share: f64| reached.get((share * fights).ceil() as usize - 1).copied();
    Spread { half: by(0.5), most: by(0.9), unfinished: fights - reached.len() as f64 }
}

/// One hit of a round that isn't a beam, at its lowest roll and at its highest with critical hits. A round whose two effects both have a blast, or
/// both have none, hits once with both. One with a blast beside a plain shot hits twice, the blast first (OpenShoresMain@063e763
/// src/lib/atom/entities/base/daatom.cpp:6166-6250).
fn direct_hit(t: &Target, v: &BayVolley) -> FightEstimateDirect {
    let first = &v.round.first;
    let hits: Vec<(&RoundPart, Option<&RoundPart>)> = match &v.round.second {
        Some(second) if (first.radius_ft > 0.0) != (second.radius_ft > 0.0) => {
            if first.radius_ft > 0.0 { vec![(first, None), (second, None)] } else { vec![(second, None), (first, None)] }
        }
        second => vec![(first, second.as_ref())],
    };
    let hit = |highest: bool, on_shield: bool| {
        let mut o = Outcome { units: t.side_units, ..Outcome::default() };
        let crit = if highest { 100.0 } else { 1.0 };
        let of = |p: &RoundPart| {
            let x = die(p, v.quality, v.count);
            (if highest { x.faces } else { 1.0 }) + x.mod_
        };
        let mut sum = 0.0;
        for (p1, p2) in &hits {
            if on_shield && !holds(o.units, o.down) {
                break;
            }
            strike(&load(t, v.quality, v.count, p1, *p2), &mut o, 0.0, on_shield, [crit; 2], [of(p1), p2.map_or(0.0, of)]);
            sum += if on_shield { o.shield1 + o.shield2 } else { o.damage1 + o.damage2 };
        }
        sum
    };
    FightEstimateDirect {
        bay: v.part,
        round: v.round.name.clone(),
        on_shield: if t.shield.is_some() { [hit(false, true), hit(true, true)] } else { [0.0; 2] },
        on_hull: [hit(false, false), hit(true, false)],
    }
}

/// The hits of the simulated fights whose units count for the two windows near a fight's end, and the hits in each window.
const EARLIER: usize = 700;
const LATER: usize = 900;
const WINDOW: usize = 100;

/// How the attacker's energy bays do against the target, over many simulated fights: every bay fires at one side of the shield, at a steady distance
/// and speed, until the target is destroyed or 1,000 volleys are gone. The same input gives the same answer. Shells, bombs, rockets and missiles get a
/// direct hit each instead (`direct`), because whether they arrive, and at the shield or the hull, depends on their flight.
pub fn estimate_fight(a: &Read<Attacker>, t: &Target, o: &FightSetup) -> FightEstimate {
    let asked = o.fights.trunc();
    let fights = js_min(js_max(if truthy(asked) { asked } else { 1.0 }, 1.0), MAX_FIGHTS);
    let mut volleys = a.as_ref().map(|a| a.volleys.clone()).unwrap_or_default();
    volleys.sort_by_key(|v| v.part);
    for v in &mut volleys {
        v.quality = o.rounds_q.unwrap_or(v.quality);
        let chosen = round_info(o.rounds.get(&v.part).copied().unwrap_or(v.round.cid));
        if let Some(chosen) = chosen.filter(|c| c.bay == v.round.bay) {
            v.round = chosen;
        }
    }
    let as_bay = o.rounds_q.is_none() && !volleys.is_empty();
    let (beams, others): (Vec<BayVolley>, Vec<BayVolley>) = volleys.into_iter().partition(|v| is_beam(&v.round));
    let direct: Vec<FightEstimateDirect> = others.iter().map(|v| direct_hit(t, v)).collect();
    let mut left: Vec<LeftOut> = LEFT.map(left_out).into();
    // The timetable is the same in every fight. A bay is idle when it never fires in all of it, whether its volley is more than the capacitor holds or
    // the bays before it keep the capacitor down.
    let (shots, met) = match a {
        Ok(a) if !beams.is_empty() && a.no_power.is_none() => timetable(&beams, a),
        _ => (vec![], vec![]),
    };
    let fired: HashSet<usize> = shots.iter().map(|s| s.0).collect();
    let known = a.as_ref().is_ok_and(|a| a.no_power.is_none());
    let idle_bays: Vec<PartId> = beams.iter().enumerate().filter(|(i, _)| known && !fired.contains(i)).map(|(_, v)| v.part).collect();
    // `> 0` also turns a distance or speed that isn't a number into 0.
    let distance = if o.distance > 0.0 { o.distance } else { 0.0 };
    if as_bay {
        left.push(left_out(ROUNDS_AS_BAY));
    }
    if distance > 0.9 {
        left.push(left_out(CREW_RANGE));
    }
    if beams.iter().any(|v| v.round.first.effect == WeaponEffect::Stun) {
        left.push(left_out(STUN));
    }
    if let Ok(a) = a {
        if !truthy(a.sensor_q) {
            left.push(left_out(NO_SENSORS));
        }
        if a.no_power.is_none() && !idle_bays.is_empty() && idle_bays.len() < beams.len() {
            let helped = |id: &PartId| beams.iter().zip(&met).any(|(v, met)| v.part == *id && fewest(v) < *met);
            let helped: Vec<PartId> = idle_bays.iter().copied().filter(helped).collect();
            left.push(idle_left(&idle_bays, &helped));
        }
    }

    let none = |cant_estimate: &str, hit_chance: f64| {
        let nothing = Spread { half: None, most: None, unfinished: fights };
        FightEstimate {
            shield_down: None,
            destroyed: nothing.clone(),
            seconds: nothing,
            hit_chance,
            direct: direct.clone(),
            left: left.clone(),
            idle_bays: idle_bays.clone(),
            cant_estimate: Some(cant_estimate.to_owned()),
        }
    };
    let a = match a {
        Ok(a) => a,
        Err(why) => return none(why, 0.0),
    };
    if let Some(why) = &a.no_power {
        return none(why, 0.0);
    }
    if beams.is_empty() {
        return none(
            "The attacker has no working energy weapon bay. Volleys are estimated for energy bays only, because shells, bombs, rockets and missiles take \
             time to arrive and can miss.",
            0.0,
        );
    }
    if distance > 1.0 {
        return none("The target is out of range. Beams reach no farther than the range of their bay.", 0.0);
    }
    if shots.is_empty() {
        return none(
            if beams.iter().any(|v| fewest(v) < a.capacitor) {
                "None of the attacker's energy weapon bays can fire at full power. A bay fires only when the capacitor holds more power than its volley \
                 needs, and each of these needs at least what it holds. A gunner can set a lower power to fire fewer beams, and the estimate always fires at \
                 full power."
            } else {
                "None of the attacker's energy weapon bays can fire. A bay fires only when the capacitor holds more power than its volley needs, and even \
                 at its lowest power each of these needs at least what it holds."
            },
            0.0,
        );
    }

    let range_ft: Vec<f64> = beams.iter().map(|v| f(v.range_m * FEET_PER_METER)).collect();
    let distance_ft = distance * range_ft.iter().copied().fold(f64::NEG_INFINITY, js_max);
    let speed_ft_s = if o.speed_ms > 0.0 { js_min(o.speed_ms, 1e12) * FEET_PER_METER } else { 0.0 };
    let chance: Vec<f64> = range_ft.iter().map(|range| hit_chance(t, distance_ft, *range, speed_ft_s, a.sensor_q)).collect();
    // The roll of 1,000 a volley hits with (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:17124-17125). A bay whose range is
    // shorter than the distance never does (OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:6256-6257).
    let hits_at: Vec<f64> = chance.iter().zip(&range_ft).map(|(c, range)| if distance_ft > *range { 0.0 } else { f(c * 1000.0).trunc() }).collect();
    let loaded: Vec<Loaded> = beams.iter().map(|v| load(t, v.quality, v.count, &v.round.first, v.round.second.as_ref())).collect();
    let dice: Vec<DamageDice> = beams.iter().map(|v| dice_of(&v.round, v.quality, v.count)).collect();

    let mut random = Generator(to_uint32(o.seed));
    let d1000 = Die { faces: 1000.0, mod_: 0.0 };
    let d100 = Die { faces: 100.0, mod_: 0.0 };
    let shielded = t.shield.is_some() && t.side_units > 2.0;
    let charge = charge_per_second(t.side_units, true);
    // With a framework it matters which of hull, hold and fuel a hit goes into; without one only the sum does, and no die is thrown for it.
    let framed = t.systems.filter(|s| s[0] + s[1] + s[2] < t.structure);
    let (mut down_at, mut destroyed_at, mut seconds_at) = (vec![], vec![], vec![]);
    let mut through = false;
    // The side's units after each hit, as a mean per hit in two windows near the end of each fight: to tell a drain too slow for the volley limit from a
    // side that holds steady. Misses leave a window with fewer hits, so a mean, not a sum.
    let mut drops: Vec<f64> = vec![];
    let mut x = Outcome::default();
    for _ in 0..fights as u64 {
        let (mut damaged, mut second, mut fell) = (0.0, 0.0, false);
        let mut left_of = framed;
        let mut windows = [[0.0; 2]; 2]; // units and hits of the earlier window, then of the later one
        x.units = if shielded { t.side_units } else { 0.0 };
        x.down = 0.0;
        for (n, &(i, at)) in shots.iter().enumerate() {
            // As shield_seconds has it.
            let seconds: f64 = at - second;
            second = at;
            if shielded && truthy(seconds) {
                x.units = js_min(x.units + seconds * charge, t.side_units);
                x.down = js_max(x.down - seconds, 0.0);
            }
            if roll(&d1000, random.next()) > hits_at[i] {
                continue;
            }
            let crit = roll(&d100, random.next());
            let DamageDice { first, second: other } = &dice[i];
            let crit2 = if other.is_some() && crit > 95.0 { roll(&d100, random.next()) } else { 0.0 };
            let roll1 = roll(first, random.next());
            let roll2 = other.as_ref().map_or(0.0, |d| roll(d, random.next()));
            let on_shield = shielded && holds(x.units, x.down);
            strike(&loaded[i], &mut x, damaged, on_shield, [crit, crit2], [roll1, roll2]);
            if shielded && !fell && !holds(x.units, x.down) {
                fell = true;
                down_at.push((n + 1) as f64);
            }
            through |= x.damage1 != 0.0 || x.damage2 != 0.0;
            for (window, from) in windows.iter_mut().zip([EARLIER, LATER]) {
                if shielded && (from..from + WINDOW).contains(&n) {
                    window[0] += x.units;
                    window[1] += 1.0;
                }
            }
            // Effect 2 first (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2897-2900).
            let mut ends = false;
            for hits in [x.to_hull[1], x.to_hull[0]].into_iter().filter(|h| *h > 0.0) {
                ends = left_of.as_mut().is_some_and(|left| !falls_on(left, hits, random.next()));
                // A quint32, as the game's sum (audamage.cpp:199-212). Parts that burn out (hit.rs `damage`) are Preview's alone: the estimate has
                // none.
                damaged = u32_of(damaged + hits);
                ends |= damaged >= t.structure;
                if ends {
                    break;
                }
            }
            if ends {
                destroyed_at.push((n + 1) as f64);
                seconds_at.push(second);
                break;
            }
        }
        let [earlier, later] = windows;
        if earlier[1] != 0.0 && later[1] != 0.0 {
            drops.push(earlier[0] / earlier[1] - later[0] / later[1]);
        }
    }
    if !through {
        // Still wearing down: the mean drop in units per hit between the windows, over the fights, is over 4 standard errors and over 0.1% of the side. With
        // under 2 fights there is no standard error, and the plain sentence stands.
        let mut falling = false;
        if shielded && shots.len() == MAX_VOLLEYS && drops.len() >= 2 {
            let count = drops.len() as f64;
            let mean = drops.iter().fold(0.0, |p, d| p + d) / count;
            let variance = drops.iter().fold(0.0, |p, d| p + pow(d - mean, 2.0)) / (count - 1.0);
            falling = mean > 4.0 * (variance / count).sqrt() && mean > 0.001 * t.side_units;
        }
        return none(
            if falling {
                "None of these volleys gets through in the 1,000 volleys simulated, but the shield was still wearing down when they ran out. A longer fight \
                 could get through."
            } else {
                "None of these volleys gets through. The target takes no damage in any of the simulated fights."
            },
            chance[0],
        );
    }
    FightEstimate {
        shield_down: shielded.then(|| spread(down_at, fights)),
        destroyed: spread(destroyed_at, fights),
        seconds: spread(seconds_at, fights),
        hit_chance: chance[0],
        direct,
        left,
        idle_bays,
        cant_estimate: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shot's damage is boosted by the quality of the round in the hold, not of the bay that fires it.
    #[test]
    fn a_shot_has_the_quality_of_its_round() {
        const SHELL: u16 = 11;
        let round = round_info(SHELL).unwrap();
        let volley = BayVolley { round, quality: 87.0, count: 100.0, range_m: 1000.0, power_per_volley: 0.0, part: PartId(1) };
        let a: Read<Attacker> = Ok(Attacker { volleys: vec![volley], capacitor: 0.0, spare_per_second: 0.0, sensor_q: 87.0, no_power: None });
        let t = Target { hull: 237, hull_q: 87.0, armor_level: 0.0, structure: 1e6, systems: None, shield: None, shield_q: 87.0, side_units: 0.0, radius_ft: 100.0 };
        let with = |rounds_q| estimate_fight(&a, &t, &FightSetup { distance: 0.5, speed_ms: 0.0, rounds: Default::default(), rounds_q, seed: 1.0, fights: 1.0 });
        let most = |e: &FightEstimate| e.direct[0].on_hull[1];
        let (bay, same, better) = (with(None), with(Some(87.0)), with(Some(255.0)));
        assert_eq!(most(&bay), most(&same));
        assert!(most(&better) > most(&same));
        // Left out, the bay's is taken, and the estimate says so.
        let says = |e: &FightEstimate| e.left.iter().any(|l| l.text == ROUNDS_AS_BAY.0);
        assert!(says(&bay) && !says(&same));
        // Without its power there is no estimate, and the direct hits are there.
        let dark: Read<Attacker> = a.map(|a| Attacker { no_power: Some("why".into()), ..a });
        let e = estimate_fight(&dark, &t, &FightSetup { distance: 0.5, speed_ms: 0.0, rounds: Default::default(), rounds_q: None, seed: 1.0, fights: 1e9 });
        assert_eq!((e.cant_estimate.as_deref(), e.direct.len(), e.destroyed.unfinished), (Some("why"), 1, MAX_FIGHTS));
    }

    /// The advice to lower the power is there only where the bay would fire then, and a bay that needs just what the capacitor holds isn't said to need more.
    #[test]
    fn a_lower_power_is_advised_only_where_it_helps() {
        let beams = |counts: &[f64]| -> Vec<BayVolley> {
            let round = round_info(311).unwrap();
            counts.iter().enumerate().map(|(i, &count)| BayVolley { round: round.clone(), quality: 87.0, count, range_m: 31_600.0, power_per_volley: count, part: PartId(i as u16 + 1) }).collect()
        };
        let t = Target { hull: 237, hull_q: 87.0, armor_level: 0.0, structure: 1e6, systems: None, shield: None, shield_q: 87.0, side_units: 0.0, radius_ft: 100.0 };
        let says = |counts: &[f64], capacitor, spare_per_second| {
            let a: Read<Attacker> = Ok(Attacker { volleys: beams(counts), capacitor, spare_per_second, sensor_q: 87.0, no_power: None });
            let e = estimate_fight(&a, &t, &FightSetup { distance: 0.1, speed_ms: 0.0, rounds: Default::default(), rounds_q: Some(87.0), seed: 1.0, fights: 1.0 });
            e.left.into_iter().map(|l| l.text).find(|l| l.contains("never fire")).or(e.cant_estimate.filter(|why| why.contains("bays can fire")))
        };
        let advised = |counts: &[f64], capacitor, spare| says(counts, capacitor, spare).unwrap().contains("lower power to fire fewer");
        // The first bay leaves half a unit, then 2: one beam needs more than 1.
        assert!(!advised(&[10.0, 10.0], 10.5, 0.0) && advised(&[10.0, 10.0], 12.0, 0.0));
        // It fills up again while the first waits for its 10.
        assert!(advised(&[10.0, 10.0], 10.5, 3.0));
        // Of 100 beams 2 are the fewest, which 2 units aren't enough for.
        assert!(!advised(&[100.0, 100.0], 102.0, 0.0) && advised(&[100.0, 100.0], 103.0, 0.0));
        // The third meets 1.5 units, and the second, which would take 2 at the least, meets the same.
        assert!(says(&[10.0, 100.0, 11.0], 11.5, 0.0).unwrap().contains("At bay 3 a gunner"));
        // Just as much as it holds isn't enough, and isn't more either.
        assert!(says(&[5.0, 10.0], 10.0, 0.0).unwrap().contains("needs at least as much power as"));
        // None can fire at full power; at the lowest, or not even then.
        assert!(advised(&[100.0], 3.0, 0.0) && !advised(&[100.0], 2.0, 0.0));
        assert_eq!(says(&[5.0, 4.0], 50.0, 0.0), None);
    }

    /// A hit is drawn among what is left of hull, hold and fuel.
    #[test]
    fn a_hit_finds_what_is_left_and_then_nothing() {
        let mut left = [100.0, 0.0, 50.0];
        // 150 to draw from: half of 2^32 is place 75, in the hull.
        assert!(falls_on(&mut left, 400.0, 0x8000_0000));
        assert_eq!(left, [0.0, 0.0, 50.0]);
        assert!(falls_on(&mut left, 50.0, 0));
        assert!(!falls_on(&mut left, 1.0, 0));
    }
}
