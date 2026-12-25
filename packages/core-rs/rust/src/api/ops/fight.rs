// SPDX-License-Identifier: MIT
//! The ops of Preview's fight (preview/FIGHT.md): the target, the guns' rounds, the list, and the fight estimate for the two ships there are. They are asked of a run like the rest of preview.rs, whose frame has the fight's part (`fight_out`).

use super::preview::{asked_in, flying, shows, FlyingOut, FrameOut};
use crate::preview::crew::places::Work;
use super::{ops, On};
use crate::api::plain_out::{plain, Plain};
use crate::checks::fight::{attacker_from, estimate_fight, FightEstimate, FightSetup};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::view::{num, object, text};
use crate::ops::Ops;
use crate::preview::fight::arms::Sort;
use crate::preview::fight::crew_fire::Bears;
use crate::preview::fight::enemy::Behaves;
use crate::preview::fight::foe::Place;
use crate::preview::fight::hit::{Condition, HitReport};
use crate::preview::fight::hurt::{Ended, Hurt, Sides, SIDES};
use crate::preview::fight::meet::On as Struck;
use crate::preview::fight::told::{By, Came, Refused, Shot, Why};
use crate::preview::fight::{self, GunRow, Looks, Picture, Who};
use crate::preview::vessel::Vessel;
use crate::preview::works::{Side, SysId};
use crate::vec3::Vec3;
use crate::wire::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops,
        "preview.target" => target,
        "preview.changeTarget" => change_target,
        "preview.guns" => guns,
        "preview.fight" => fight_list,
        "preview.estimate" => estimate,
    );
}

pub struct PlaceIn {
    pub range_m: f64,
    pub bearing: f64,
}
/// `on`: the other ship's design, which the caller drops when this has answered. The run keeps nothing of it for a target that stands still, and its running copy, which shares its parts, for one with a crew. `quality`: of all its parts, 1 to 255; null for its own.
pub struct TargetAsk {
    pub run: u32,
    pub on: On,
    pub name: String,
    pub quality: Option<u32>,
    pub place: PlaceIn,
    /// What it does, one of `Behaves`; null, and while `fight::ENEMY` is off always, for standing still.
    pub behaves: Option<String>,
    /// The user's ship is made ready with it (`Vessel::make_ready`), for a fight that begins with the run; null: it stays as it is.
    pub ready: Option<bool>,
}
/// `refused`: words for the user, and then nothing changed.
pub struct TargetOut {
    pub refused: Option<String>,
    pub frame: FrameOut,
}
/// `does`: 'place' (with `place`), 'mend' both ships, or 'remove' the target.
pub struct ChangeTargetAsk {
    pub run: u32,
    pub does: String,
    pub place: Option<PlaceIn>,
}
/// Each of them null to leave it as it is. `rounds`: gun, round, gun, round.
pub struct GunsAsk {
    pub run: u32,
    pub quality: Option<u32>,
    pub rounds: Option<Arc<[u32]>>,
    pub hold_fire: Option<bool>,
    pub skill_ms: Option<u32>,
}
/// `guns`: `PreviewGun` of ops.ts.
pub struct GunsOut {
    pub quality: u32,
    pub hold_fire: bool,
    pub skill_ms: u32,
    pub guns: Vec<Value>,
}
pub struct FightAsk {
    pub run: u32,
}
/// So many shots of each ship go out, the latest: the page shows no more, and with many guns the list is asked several times a second. `tally` has them all.
const SHOTS_OUT: usize = 40;
/// `shots`, `tally`, `refused`, `held`, `bears` and `ships` as ops.ts has them; the latest shot last.
pub struct FightListOut {
    pub now: f64,
    pub shots: Vec<Value>,
    /// Of the user's ship, and of the enemy.
    pub tally: TallyOut,
    pub enemy_tally: TallyOut,
    /// `PreviewEnemyReport`; null for a target without a crew.
    pub enemy: Option<Value>,
    pub refused: Vec<Value>,
    pub held: Vec<Value>,
    pub bears: Vec<Value>,
    /// The user's ship and the target; null for one that isn't there or can't be hurt.
    pub ships: Vec<Value>,
}
/// `took`: by side, in the order of `sides` in `ships`.
pub struct TallyOut {
    pub shots: u32,
    pub met: u32,
    pub missed: u32,
    pub under: u32,
    pub took: Vec<f64>,
}
/// `FightSetup`, but for the distance in meters: the run knows how far its bays reach.
pub struct EstimateAsk {
    pub run: u32,
    pub range_m: f64,
    pub speed_ms: f64,
    pub rounds: BTreeMap<PartId, u16>,
    pub rounds_q: Option<f64>,
    pub seed: f64,
    pub fights: f64,
}
/// `checked`: whether the formulas were compared with the game's code (`checks::fight::FIGHT_CHECKED`): its date.
pub struct EstimateOut {
    pub estimate: Option<FightEstimate>,
    pub checked: Option<String>,
}

/// `fight::Picture`. `rays`: 6 numbers each, from and to; `ray_rounds`: round and count. `flies`: 6 each, place and way (ft/s); `flying`: shot, count and sort (0 shell, 1 small and 2 large rocket, 3 small and 4 large missile, 5 bomb).
/// `ray_looks`: 2 each, the effect's number in the game and the beam's strength. `burst_looks`: 6 each, two effects with their reach in ft (0 and 0 for none), the strength, and 1 on a bubble. `splashes`, what a beam did where it ended and each hit of a blast where it met a ship: 7 each, place, effect,
/// strength, 0 the user's ship or 1 the target, 1 on a bubble. `flies_at`: the ship's time the places in `flies` are of. `stands`, when it changed: the target's matrix from its frame to the world's, its aim point, radius, bubble (middle and radii) and strength
/// of its end, null without one; and of the user's ship aim point and radius, null until something shows there. `sides`, when they changed: 12 numbers, the user's ship's six and the target's, front, back, left, right, top, bottom: a side's share of
/// its charge, 2 more while it is scrambled, and -1 where no shield is up.
/// `bursts`: 4 each, place and radius; `burst_shots`: shot, sort and what it met (0 the user's ship, 1 the target, 2 nothing). All places in the world's frame. `looks` and `conditions` as ops.ts has them.
pub struct FightOut {
    pub rays: Arc<[f64]>,
    pub ray_rounds: Arc<[u32]>,
    pub flies: Arc<[f64]>,
    pub flying: Arc<[u32]>,
    pub bursts: Arc<[f64]>,
    pub burst_shots: Arc<[u32]>,
    pub conditions: Vec<Value>,
    pub looks: Option<Vec<Value>>,
    pub changes: Option<u32>,
    pub ray_looks: Arc<[f64]>,
    pub burst_looks: Arc<[f64]>,
    pub splashes: Arc<[f64]>,
    pub flies_at: f64,
    pub stands: Option<StandsOut>,
    pub sides: Option<Arc<[f64]>>,
    pub enemy: Option<EnemyOut>,
    pub lost: Option<f64>,
    pub cleared: Option<f64>,
    pub left: Option<f64>,
}
/// `enemy::EnemyAt`, with every frame while the target has a crew. `turrets` and `gear`: part ids of those that changed; `aims`: turn and tilt of each, radians; `gear_states` one each. `shows` as the user's ship has it.
pub struct EnemyOut {
    pub flying: FlyingOut,
    pub turrets: Arc<[u32]>,
    pub aims: Arc<[f64]>,
    pub gear: Arc<[u32]>,
    pub gear_states: Arc<[u32]>,
    pub shows: Option<Value>,
    pub hidden: bool,
}
pub struct StandingOut {
    pub lies: Arc<[f64]>,
    pub aim: Vec3,
    pub radius: f64,
    pub middle: Vec3,
    pub radii: Vec3,
    pub gain: f64,
}
pub struct OwnStandingOut {
    pub aim: Vec3,
    pub radius: f64,
}
pub struct StandsOut {
    pub target: Option<StandingOut>,
    pub own: Option<OwnStandingOut>,
}
plain! {
    PlaceIn { range_m, bearing }
    TargetAsk { run, on, name, quality, place, behaves, ready }
    TargetOut { refused, frame }
    ChangeTargetAsk { run, does, place }
    GunsAsk { run, quality, rounds, hold_fire, skill_ms }
    GunsOut { quality, hold_fire, skill_ms, guns }
    FightAsk { run }
    FightListOut { now, shots, tally, enemy_tally, enemy, refused, held, bears, ships }
    TallyOut { shots, met, missed, under, took }
    EstimateAsk { run, range_m, speed_ms, rounds, rounds_q, seed, fights }
    EstimateOut { estimate, checked }
    FightOut { rays, ray_rounds, flies, flying, bursts, burst_shots, conditions, looks, changes, ray_looks, burst_looks, splashes, flies_at, stands, sides, enemy, lost, cleared, left }
    EnemyOut { flying, turrets, aims, gear, gear_states, shows, hidden }
    StandingOut { lies, aim, radius, middle, radii, gain }
    OwnStandingOut { aim, radius }
    StandsOut { target, own }
}

fn place(p: &PlaceIn) -> Result<Place, SohError> {
    if !(p.range_m.is_finite() && p.range_m >= 0.0 && p.bearing.is_finite()) {
        return Err(SohError::arg("a target's place is a range in meters and a bearing in degrees"));
    }
    Ok(Place { range_m: p.range_m, bearing: p.bearing })
}
pub(super) fn quality(q: Option<u32>) -> Result<Option<u8>, SohError> {
    q.map(|q| u8::try_from(q).ok().filter(|q| *q > 0).ok_or_else(|| SohError::arg("a quality is 1 to 255"))).transpose()
}

fn target(a: TargetAsk) -> Result<TargetOut, SohError> {
    let (at, q) = (place(&a.place)?, quality(a.quality)?);
    let behaves = a.behaves.map_or(Some(Behaves::StandsStill), |b| Behaves::ALL.iter().copied().find(|x| x.name() == b)).ok_or_else(|| SohError::arg("a target doesn't behave like that"))?;
    let (refused, frame) = asked_in(a.run, |run| {
        let refused = run.pick_target(a.on.0.design(), a.name, q, &at, behaves)?.err();
        if refused.is_none() && a.ready == Some(true) {
            run.own.make_ready(run.now);
        }
        Ok((refused, run.step(&[])?))
    })?;
    Ok(TargetOut { refused, frame })
}
fn change_target(a: ChangeTargetAsk) -> Result<FrameOut, SohError> {
    let at = a.place.as_ref().map(place).transpose()?;
    let ((), frame) = asked_in(a.run, |run| {
        match (a.does.as_str(), &at) {
            ("place", Some(at)) => run.place_target(at),
            ("mend", _) => run.mend_ships()?,
            ("remove", _) => run.remove_target(),
            _ => return Err(SohError::arg("preview.changeTarget does 'place' with a place, 'mend' or 'remove'")),
        }
        Ok(((), run.step(&[])?))
    })?;
    Ok(frame)
}
fn guns(a: GunsAsk) -> Result<GunsOut, SohError> {
    let q = quality(a.quality)?;
    let rounds = a.rounds.as_deref().unwrap_or(&[]);
    if !rounds.len().is_multiple_of(2) {
        return Err(SohError::arg("the rounds are a gun and a round each"));
    }
    super::preview::in_run_alone(a.run, |run| {
        let Vessel { ship, guns: f, .. } = &mut run.own;
        f.loads.quality = q.unwrap_or(f.loads.quality);
        f.hold_fire = a.hold_fire.unwrap_or(f.hold_fire);
        // Half a second is the game's best, five its slowest.
        f.skill_ms = a.skill_ms.map_or(f.skill_ms, |ms| u64::from(ms).clamp(500, 5_000));
        for pair in rounds.chunks_exact(2) {
            let (gun, round) = (PartId(pair[0] as u16), pair[1] as u16);
            let module = ship.works.systems.iter().find(|s| s.id.which == gun && s.id.system == fight::arms::system_of_gun(&f.loads, gun)).map(|s| s.module);
            if let Some(module) = module {
                f.loads.put(gun, module, round);
            }
        }
        Ok(GunsOut { quality: f.loads.quality.into(), hold_fire: f.hold_fire, skill_ms: f.skill_ms as u32, guns: f.rows(ship).iter().map(gun_out).collect() })
    })
}
fn fight_list(a: FightAsk) -> Result<FightListOut, SohError> {
    super::preview::in_run_alone(a.run, |run| {
        let held = fight::held(run)?;
        let bears = fight::bears(run)?;
        let hidden = run.is_enemy_hidden();
        let f = &run.fight;
        let own = run.own.can.as_ref().map(|o| ship_out(&o.hurt, &run.own.ship.works.shield_charge, run.own.ship.works.shield_units(), None));
        let foe = run.other.as_ref().and_then(|x| {
            let ((charge, full), known) = (x.charge(), x.known()?);
            Some(ship_out(x.hurt()?, &charge, full, Some((&known.name, known.kind, x.lies().place))))
        });
        Ok(FightListOut {
            now: run.now as f64,
            shots: latest(f).into_iter().map(shot).collect(),
            tally: tally(f, Who::Own),
            enemy_tally: tally(f, Who::Foe),
            enemy: if let Some(fight::Other::Crewed(e)) = &run.other { Some(report(&fight::enemy::report(e, hidden))) } else { None },
            refused: f.told.refused.iter().map(refused).collect(),
            held: held.into_iter().map(|(who, w)| object([("who", (who as u32).out()), ("why", why(w))])).collect(),
            bears: bears.iter().map(bears_out).collect(),
            ships: [own, foe].into_iter().map(|s| s.unwrap_or(Value::Null)).collect(),
        })
    })
}
/// The last of each ship, in the order they were fired.
fn latest(f: &fight::Fight) -> Vec<&Shot> {
    let mut left = [SHOTS_OUT; 2];
    let mut out: Vec<&Shot> = f.told.shots.iter().rev().filter(|s| {
        let n = &mut left[s.by.ship() as usize];
        let goes = *n > 0;
        *n = n.saturating_sub(1);
        goes
    }).collect();
    out.reverse();
    out
}
/// `PreviewEnemyReport`.
fn report(r: &fight::enemy::Report) -> Value {
    // What has no part in a fight isn't in a report (`enemy::report`).
    let work = |w: Work| Some(text(match w {
        Work::Command => "command",
        Work::Engineer => "engineer",
        Work::FireControl => "fireControl",
        Work::Helm => "helm",
        Work::Navigator => "navigator",
        Work::PowerRelay => "powerRelay",
        Work::Sensor => "sensor",
        Work::Shield => "shield",
        Work::Turret => "turret",
        Work::Medic | Work::Transporter | Work::Guard => return None,
    }));
    object([
        ("posture", text(r.posture.name())),
        ("alert", text(r.alert.name())),
        ("officer", r.officer.out()),
        ("unmanned", Value::List(r.unmanned.iter().filter_map(|(w, n)| Some(object([("work", work(*w)?), ("count", n.out())]))).collect())),
        ("attacks", r.attacks.out()),
        ("hidden", r.hidden.out()),
        ("cloaked", r.cloaked.out()),
    ])
}
fn tally(f: &fight::Fight, ship: Who) -> TallyOut {
    let t = &f.told.tallies[ship as usize];
    TallyOut { shots: t.shots, met: t.met, missed: t.missed, under: f.told.under(ship), took: t.took.to_vec() }
}
/// The user's ship against the target, by the estimate's own reading of each. It counts whole ships, whatever has happened to them.
fn estimate(a: EstimateAsk) -> Result<EstimateOut, SohError> {
    super::preview::in_run_alone(a.run, |run| {
        let none = EstimateOut { estimate: None, checked: None };
        let Some(hurt) = run.other.as_ref().and_then(fight::Other::hurt) else { return Ok(none) };
        // As the ship flies now, with the volumes and the quality it was tuned to; that of its rounds is `rounds_q`.
        let attacker = attacker_from(&run.own.report);
        // Without a bay there is no range, and the estimate says why there is none.
        let reach = attacker.iter().flat_map(|a| &a.volleys).map(|v| v.range_m).fold(0.0, f64::max);
        let setup = FightSetup { distance: if reach > 0.0 { a.range_m / reach } else { 0.0 }, speed_ms: a.speed_ms, rounds: a.rounds, rounds_q: a.rounds_q, seed: a.seed, fights: a.fights };
        Ok(EstimateOut { estimate: Some(estimate_fight(&attacker, &hurt.of, &setup)), checked: crate::checks::fight::FIGHT_CHECKED.map(|c| c.date.to_owned()) })
    })
}

// ------------------------------------------------------------------ out

/// The fight's part of a frame; None while there is nothing of it.
pub(super) fn fight_out(p: &Picture) -> Option<FightOut> {
    if p.changes.is_none() && p.looks.is_none() && p.enemy.is_none() && p.lost.is_none() && p.cleared.is_none() && p.left.is_none() && p.stands.is_none() && p.sides.is_none() && p.flies.is_empty() && p.shown.rays.is_empty() && p.shown.bursts.is_empty() && p.shown.conditions.is_empty() {
        return None;
    }
    let s = &p.shown;
    let sort = |s: Sort| match s {
        Sort::Shell | Sort::Beam => 0,
        Sort::SmallRocket => 1,
        Sort::LargeRocket => 2,
        Sort::SmallMissile => 3,
        Sort::LargeMissile => 4,
        Sort::Bomb => 5,
    };
    let met = |c: &Came| match c {
        Came::Met { who: Who::Own, .. } => 0,
        Came::Met { who: Who::Foe, .. } => 1,
        _ => 2,
    };
    let two = |a: &Vec3, b: &Vec3| [a[0], a[1], a[2], b[0], b[1], b[2]];
    Some(FightOut {
        rays: s.rays.iter().flat_map(|r| two(&r.from, &r.to)).collect(),
        ray_rounds: s.rays.iter().flat_map(|r| [u32::from(r.round), r.count]).collect(),
        flies: p.flies.iter().flat_map(|f| two(&f.at, &f.way)).collect(),
        flying: p.flies.iter().flat_map(|f| [f.shot, f.count, sort(f.sort)]).collect(),
        bursts: s.bursts.iter().flat_map(|b| [b.at[0], b.at[1], b.at[2], b.radius_ft]).collect(),
        burst_shots: s.bursts.iter().flat_map(|b| [b.shot, sort(b.sort), met(&b.came)]).collect(),
        conditions: s.conditions.iter().map(condition).collect(),
        looks: p.looks.as_ref().map(|l| l.iter().map(looks).collect()),
        changes: p.changes,
        ray_looks: p.ray_looks.iter().flat_map(|(e, gain)| [f64::from(*e), *gain]).collect(),
        burst_looks: p.burst_looks.iter().flat_map(|b| [f64::from(b.blasts[0].0), b.blasts[0].1, f64::from(b.blasts[1].0), b.blasts[1].1, b.gain, f64::from(u8::from(b.on_shield))]).collect(),
        splashes: p.splashes.iter().flat_map(|s| [s.at[0], s.at[1], s.at[2], f64::from(s.effect), s.gain, f64::from(u8::from(s.who == Who::Foe)), f64::from(u8::from(s.on_shield))]).collect(),
        flies_at: p.flies_at as f64,
        enemy: p.enemy.as_ref().map(|e| EnemyOut {
            flying: flying(&e.flying),
            turrets: e.turrets.iter().map(|(id, _)| u32::from(id.0)).collect(),
            aims: e.turrets.iter().flat_map(|(_, a)| [a.turn, a.tilt]).collect(),
            gear: e.gear.iter().map(|(id, _)| u32::from(id.0)).collect(),
            gear_states: e.gear.iter().map(|(_, s)| u32::from(s.0)).collect(),
            shows: e.shows.as_ref().map(shows),
            hidden: e.hidden,
        }),
        lost: p.lost.map(|t| t as f64),
        cleared: p.cleared.map(|t| t as f64),
        left: p.left.map(|t| t as f64),
        stands: p.stands.as_ref().map(|s| StandsOut {
            target: s.target.as_ref().map(|t| StandingOut { lies: t.lies.matrix().to_vec().into(), aim: t.aim, radius: t.radius_ft, middle: t.bubble.middle, radii: t.bubble.radii, gain: t.gain }),
            own: s.own.map(|(aim, radius)| OwnStandingOut { aim, radius }),
        }),
        sides: p.sides.as_ref().map(|two| two.iter().flat_map(|s| s.as_ref().map_or([-1.0; 6], |s| std::array::from_fn(|k| s.charge[k] + if s.down[k] > 0 { 2.0 } else { 0.0 }))).collect()),
    })
}

fn looks(l: &Looks) -> Value {
    object([("smokes", l.smokes.out()), ("burns", l.burns.out()), ("acid", l.acid.out()), ("stunned", l.stunned.out()), ("gone", l.gone.out())])
}
fn who(w: Who) -> Value {
    text(if w == Who::Own { "own" } else { "target" })
}
fn side(s: Side) -> Value {
    text(match s {
        Side::Front => "front",
        Side::Back => "back",
        Side::Left => "left",
        Side::Right => "right",
        Side::Top => "top",
        Side::Bottom => "bottom",
    })
}
fn system((id, hits): &(SysId, u32)) -> Value {
    object([("system", u32::from(id.system).out()), ("part", (id.which != PartId(0)).then_some(id.which).out()), ("hits", hits.out())])
}
fn ended(e: Option<Ended>) -> Value {
    e.map_or(Value::Null, |e| text(if e == Ended::Structure { "structure" } else { "noSystemLeft" }))
}
/// `PreviewCondition`.
fn condition(c: &Condition) -> Value {
    object([("ship", who(c.who)), ("acid", c.acid.out()), ("went", system(&c.went)), ("ended", ended(c.ended))])
}
/// The side or the part that was met.
fn on(o: Struck) -> [(&'static str, Value); 2] {
    match o {
        Struck::Side(s) => [("side", side(s)), ("part", Value::Null)],
        Struck::Part(p) => [("side", Value::Null), ("part", p.out())],
    }
}
/// `PreviewHit`.
fn hit(h: &HitReport) -> Value {
    let [side, part] = on(h.on);
    object([
        ("ship", who(h.who)),
        side,
        part,
        ("shield", h.shield.out()),
        ("armor", h.armor.out()),
        ("damage", h.damage.out()),
        ("crits", u32::from(h.crits).out()),
        ("went", Value::List(h.went.iter().map(system).collect())),
        ("sideDown", h.side_down.out()),
        ("stunnedMs", h.stunned_ms.map(|ms| ms as f64).out()),
        ("setFire", h.set_fire.out()),
        ("setAcid", h.set_acid.out()),
        ("ended", ended(h.ended)),
    ])
}
fn by(b: By) -> Value {
    match b {
        By::User => Value::Null,
        By::Crew(_, who) => (who as u32).out(),
    }
}
/// `PreviewShot`.
fn shot(s: &Shot) -> Value {
    let plain = |kind: &'static str| object([("kind", text(kind))]);
    let came = match s.came {
        Came::Under => plain("under"),
        Came::Met { who: w, on: o } => {
            let [side, part] = on(o);
            object([("kind", text("met")), ("ship", who(w)), side, part])
        }
        Came::Missed { chance } => object([("kind", text("missed")), ("chance", num(f64::from(chance) / 1000.0))]),
        Came::Nothing => plain("nothing"),
        Came::TooFar => plain("tooFar"),
        Came::Dud => plain("dud"),
        Came::Stunned => plain("stunned"),
        Came::Stayed => plain("stayed"),
        Came::Stopped { flying } => object([("kind", text("stopped")), ("flying", flying.out())]),
        Came::ShotDown => plain("shotDown"),
    };
    object([
        ("id", s.id.out()),
        ("at", num(s.at as f64)),
        ("ended", s.ended.map(|t| t as f64).out()),
        ("gun", s.gun.out()),
        ("by", by(s.by)),
        ("ship", who(s.by.ship())),
        ("quirk", s.quirk.map_or(Value::Null, |q| text(q.name()))),
        ("round", u32::from(s.round).out()),
        ("count", s.count.out()),
        ("quality", u32::from(s.quality).out()),
        ("came", came),
        ("hits", Value::List(s.hits.iter().map(hit).collect())),
    ])
}
/// `PreviewWhy`.
fn why(w: Why) -> Value {
    let (kind, part) = match w {
        Why::NoWeapon => ("noWeapon", None),
        Why::NoTarget => ("noTarget", None),
        Why::Stunned => ("stunned", None),
        Why::Cloaked => ("cloaked", None),
        Why::Dead => ("dead", None),
        Why::NoCharge => ("noCharge", None),
        Why::NoRounds => ("noRounds", None),
        Why::Rearming => ("rearming", None),
        Why::CantTell => ("cantTell", None),
        Why::HoldFire => ("holdFire", None),
        Why::OutOfRange => ("outOfRange", None),
        Why::PastSensors => ("pastSensors", None),
        Why::SensorsOff => ("sensorsOff", None),
        Why::BehindBase => ("behindBase", None),
        Why::Turning => ("turning", None),
        Why::Blocked(part) => ("blocked", part),
        Why::UserHasIt => ("userHasIt", None),
        Why::Bombs => ("bombs", None),
        Why::Destroyed => ("destroyed", None),
        Why::NoOfficer => ("noOfficer", None),
        Why::Unhurt => ("unhurt", None),
        Why::Hidden => ("hidden", None),
    };
    object([("kind", text(kind)), ("part", part.out())])
}
/// `PreviewRefused`.
fn refused(r: &Refused) -> Value {
    object([("gun", r.gun.out()), ("why", why(r.why)), ("first", num(r.first as f64)), ("last", num(r.last as f64)), ("times", r.times.out())])
}
/// `PreviewBears`.
fn bears_out(b: &Bears) -> Value {
    let (user, who) = match b.manned {
        Some(By::User) => (true, None),
        Some(By::Crew(_, who)) => (false, Some(who as u32)),
        None => (false, None),
    };
    object([("gun", b.gun.out()), ("user", user.out()), ("who", who.out()), ("why", b.why.map_or(Value::Null, why))])
}
/// `PreviewGun`.
fn gun_out(g: &GunRow) -> Value {
    object([
        ("gun", g.gun.out()),
        ("turret", g.is_turret.out()),
        ("module", u32::from(g.module).out()),
        ("round", g.round.map(u32::from).out()),
        ("takes", Value::List(g.takes.iter().map(|c| u32::from(*c).out()).collect())),
        ("left", g.left.out()),
    ])
}
/// `PreviewShipHurt`.
fn ship_out(h: &Hurt, charge: &[f64; 6], full: f64, named: Option<(&String, &'static str, Vec3)>) -> Value {
    let stops = Sides { charge: *charge, down: h.down };
    let sides = SIDES.map(|s| object([("side", side(s)), ("charge", num(charge[s as usize])), ("down", u32::from(h.down[s as usize]).out()), ("stops", stops.holds(s).out())]));
    object([
        ("name", named.map(|n| n.0.clone()).out()),
        ("kind", named.map(|n| n.1.to_owned()).out()),
        ("at", named.map(|n| n.2).out()),
        ("structure", h.structure().out()),
        ("structureHurt", h.structural().out()),
        ("sideFull", num(full)),
        ("sides", Value::List(sides.into())),
        ("systems", Value::List(h.systems.iter().map(|s| object([("system", u32::from(s.id.system).out()), ("part", (s.id.which != PartId(0)).then_some(s.id.which).out()), ("most", s.most.out()), ("hurt", s.hurt.out())])).collect())),
        ("onFire", h.on_fire.out()),
        ("acid", h.acid.is_some().out()),
        ("ended", ended(h.ended.map(|e| e.0))),
    ])
}
