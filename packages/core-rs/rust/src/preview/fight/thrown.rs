// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What flies: shells, rockets, missiles, and bombs, which don't (DaMissile, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/damissile.cpp; a line number alone is of it, and `daatom` is in atom/entities/base/). One body is a whole
//! volley. Job 4.3 (FIGHT.md).
//!
//! **In the world's frame,** as nobody carries them along when the ship moves. As a ship's, their speed is in their own frame and turns with them; their own axis is z.
//!
//! **They go on every 33 ms, with the crew's tick,** which is the server's own (NominalTime, atom/simulation/dttick.h:52), and not every 10: where a body bursts goes by where its tick began.
//!
//! **Where one bursts,** as the game's own code was seen to do it (a recorder of the game code (not in this repository), `sides`):
//! - **Its way meets the target's bubble or hull:** it doesn't move, and bursts where it was at the start of the tick, up to a tick's way short. Tick asks first whether it is on the ground (:530-535), and whatever was blocked counts as that
//!   (daatom.h:3309-3312). The burst is then for the star or world it flies in: the ship gets what the blast reaches, and no plain hit.
//! - **It got to a place in the bubble, or within 5 m of its face,** as it does where that side is down and another holds: it bursts there, and that counts on the shield (:559-577; atom/entities/units/dacapsule.cpp:1143-1156). With no
//!   side left, the same for a place inside the hull.
//! - **In its first 50 ms** blocked doesn't count as the ground, as in the game (:530): it bursts where its way met the ship, and for the ship.
//!
//! **They fly as in space, everywhere:** no air, no pull and no ground is asked, which the list says when the fight is in air. **And as within the zone of a star or a world,** as the game has it there
//! (atom/entities/celestial/dasolarsystem.cpp:3805-3816). The rest of a solar system isn't ported.

use super::arms::{Sort, Weapon};
use super::blast::{burst, burst_alone, Burst};
use super::party::{says_hit, Party};
use super::guns::{apart2, hidden};
use super::hit::{rolls, HitReport};
use super::hurt::side_of;
use super::meet::{Bubble, On};
use super::told::{By, Came, ShotId};
use super::{Bang, Fight, Field, Who};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::geometry::rasterise::{fuzzy_eq, fuzzy_zero};
use crate::js::jsmath::acos;
use crate::js::jsnum::fround;
use crate::model::mat4::{identity, multiply, Mat4};
use crate::preview::crew::dice::Dice;
use crate::preview::frames::{Lies, Step};
use crate::preview::given::Ms;
use crate::preview::turning::turned_about;
use crate::vec3::{add, add_scaled, cross, distance, dot, length, scale, sub, unit_div_or_x, Vec3};
use std::f64::consts::PI;

pub const TICK_MS: Ms = crate::preview::given::CREW_TICK_MS;
/// A missile looks for its target so often (DaMissile::Tock, :1848-1890), and turns by 180 degrees a second at most.
pub const SEEKS_MS: Ms = 250;
/// Until then being blocked doesn't count as the ground (:530).
const YOUNG_MS: Ms = 50;
/// ShieldSurfaceNear (atom/entities/vehicles/dasc.cpp:11404-11413).
const NEAR_BUBBLE_FT: f64 = 5.0 * FEET_PER_METER;
/// ShieldCollisionSpeed (util/audef.h:1476-1479).
const COLLIDES_AT: f64 = 150.0 * FEET_PER_METER;

#[derive(Clone)]
pub struct Thrown {
    pub shot: ShotId,
    /// Who fired it: it never meets their ship, and seeks the other.
    pub by: By,
    pub sort: Sort,
    pub weapon: Weapon,
    pub lies: Lies,
    /// ft/s, in its own frame: across, across, ahead.
    pub speed: Vec3,
    /// What a missile seeks, in the target's frame; None for one that flies straight. Another target picked while it flies is sought in the old one's place.
    pub seeks: Option<Vec3>,
    /// When it looks next.
    pub looks_at: Ms,
    /// The sideways speed it left with, which a rocket keeps (m_CarrierLat, :874-879).
    pub carried: [f64; 2],
    pub made: Ms,
}

/// AngleTo of two unit ways (math/aupoint.h:562-573).
fn angle_between(a: &Vec3, b: &Vec3) -> f64 {
    let d = dot(a, b);
    if d >= 1.0 {
        0.0
    } else if d <= -1.0 {
        PI
    } else if d == 0.0 {
        PI / 2.0
    } else {
        acos(d)
    }
}

/// RotateAxis on the identity (math/aumatrix4x4.h:1147-1239).
fn turn_about(angle: f64, axis: &Vec3) -> Mat4 {
    let [x, y, z] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|e| turned_about(&e, angle, axis));
    [x[0], y[0], z[0], 0.0, x[1], y[1], z[1], 0.0, x[2], y[2], z[2], 0.0, 0.0, 0.0, 0.0, 1.0]
}

/// AuPoint::GetAlignmentTransform (math/aupoint.cpp:224-256): the shortest turn that brings `from` to `to`.
fn aligned(from: &Vec3, to: &Vec3) -> Mat4 {
    const NONE: Vec3 = [0.0; 3];
    if *from == NONE || *to == NONE {
        return identity();
    }
    let (from, to) = (unit_div_or_x(from), unit_div_or_x(to));
    let axis = cross(&to, &from);
    if from == to {
        identity()
    } else if axis != NONE {
        turn_about(-angle_between(&to, &from), &unit_div_or_x(&axis))
    } else if dot(&to, &from) < 0.0 {
        turn_about(PI, &[1.0, 0.0, 0.0])
    } else {
        identity()
    }
}

/// The first place and speed of one: `at`, `way` and `ship_speed` in the ship's frame (`Motion::speed` is), 3 ft past a turret's muzzle or at a bay's emit point; the ship's own speed is added to its own (davessel.cpp:5970-6003, :17246-17258).
/// `aim` is AuPoint::GetAlignmentTransform's from z, whose turn about the way counts for the twelve pieces of a burst. A bomb goes by no way: it lies across the ship (davessel.cpp:17219-17220).
///
/// It looks for its target 250 ms from now for the first time: Tock comes at once too, but only begins to count (:1854-1895; global/simulation/auatomticktock.h:509-512).
pub fn leave(shot: ShotId, by: By, weapon: Weapon, sort: Sort, ship: &Lies, ship_speed: &Vec3, at: &Vec3, way: &Vec3, seeks: Option<Vec3>, now: Ms) -> Result<Thrown, SohError> {
    let aim = if sort == Sort::Bomb { aligned(&[1.0, 0.0, 0.0], &[0.0, 1.0, 0.0]) } else { aligned(&[0.0, 0.0, 1.0], way) };
    let own = Lies { attitude: aim, place: [0.0; 3] }.way_in(ship_speed);
    let speed = add(&own, &[0.0, 0.0, sort.leaves_at()]);
    Ok(Thrown {
        shot,
        by,
        sort,
        weapon,
        lies: Lies { attitude: multiply(&ship.attitude, &aim), place: ship.place_out(at) },
        speed,
        seeks: seeks.filter(|_| sort.is_missile()),
        looks_at: now + SEEKS_MS,
        carried: [speed[0], speed[1]],
        made: now,
    })
}

/// Acceleration in space, ft/s² in its own frame (:861-1115): thrust ahead; a missile brakes its sideways speed by twice what it is, a rocket back to what it left with. Floats where the game has them.
fn acceleration(t: &Thrown) -> Vec3 {
    let thrust = t.sort.thrust();
    let most = fround(thrust);
    let mut out = [0.0, 0.0, thrust];
    for k in 0..2 {
        out[k] = if t.sort.is_missile() {
            (-t.speed[k] * 2.0).clamp(-most, most)
        } else if t.sort.is_rocket() {
            let over = fround(0.0 + t.speed[k] - fround(t.carried[k]));
            let brake = most.min(over.abs());
            if over > 0.0 { -brake } else { brake }
        } else {
            0.0
        };
    }
    out
}

/// Friction in space, ft/s² (:1122-1431): what has an engine grinds to a halt across when it is under 2 ft/s along x. The game works it out for y as well and then puts x's in its place.
fn friction(t: &Thrown) -> Vec3 {
    let f = if t.sort.thrust() > 0.0 && t.speed[0].abs() < 2.0 { 0.5 } else { 0.0 };
    [f, f, 0.0]
}

/// The new speed and the way of a tick, in its own frame (DaAtom::TickMovement, daatom.cpp:577-672).
fn way_of_tick(t: &mut Thrown) -> Vec3 {
    const SECONDS: f64 = TICK_MS as f64 / 1000.0;
    let slows = scale(&friction(t), SECONDS);
    let fast = add_scaled(&t.speed, &acceleration(t), SECONDS);
    t.speed = std::array::from_fn(|k| match fast[k] {
        v if v > 0.0 => (v - slows[k]).max(0.0),
        v if v < 0.0 => (v + slows[k]).min(0.0),
        v => v,
    });
    if t.speed.iter().all(|v| fuzzy_zero(*v)) {
        t.speed = [0.0; 3];
    }
    scale(&t.speed, SECONDS)
}

/// Tock (:1859-1890): around the axis across, by twice the angle to what it seeks and no more than it can turn; nothing under a degree. The turn is made at the end of the next tick, after its move (:603-615).
fn seek(t: &mut Thrown, foe: Option<&Party<'_>>, now: Ms) -> Option<Mat4> {
    const DEG2RAD: f32 = (PI / 180.0) as f32;
    if t.looks_at > now {
        return None;
    }
    t.looks_at += SEEKS_MS;
    let ahead = [0.0, 0.0, 1.0];
    let to = unit_div_or_x(&t.lies.place_in(&foe?.lies().place_out(t.seeks.as_ref()?)));
    let angle = (angle_between(&ahead, &to) * 2.0) as f32;
    let most = 180.0 * DEG2RAD * (SEEKS_MS as f32 / 1000.0);
    (angle > DEG2RAD).then(|| turn_about(angle.min(most).into(), &unit_div_or_x(&cross(&ahead, &to))))
}

/// The box of a body's model, in its own frame, ft: what a line meets of it (DaItem::EnumSightSurfaces, daitem.cpp:2317-2334 beside daatom). A bomb's is mBomb.3dsX's, and it lies on its origin.
fn body_box(sort: Sort) -> [Vec3; 2] {
    if sort == Sort::Bomb {
        return [[-2.0, -0.5, 0.0], [2.0, 0.5, 1.0]];
    }
    let [across, behind, ahead] = measures(sort);
    [[-across, -across, behind], [across, across, ahead]]
}

/// Where a line goes into a box, as a share of it; out of it for one that begins inside.
fn into_box([lo, hi]: &[Vec3; 2], from: &Vec3, to: &Vec3) -> Option<f64> {
    let (mut enters, mut leaves) = (f64::NEG_INFINITY, f64::INFINITY);
    for k in 0..3 {
        let way = to[k] - from[k];
        if way == 0.0 {
            if from[k] < lo[k] || from[k] > hi[k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((lo[k] - from[k]) / way, (hi[k] - from[k]) / way);
        (enters, leaves) = (enters.max(a.min(b)), leaves.min(a.max(b)));
    }
    let at = if enters >= 0.0 { enters } else { leaves };
    (enters <= leaves && (0.0..=1.0).contains(&at)).then_some(at)
}

/// The first body of a volley that a beam meets between two places of the world, by its place among them, and where (DaItem::SightTarget, daitem.cpp:2571-2585). A ship on the line before it has been asked by the caller, who ends the line there.
///
/// **For a turret alone:** a bay's beam, and a gunner's look at fire control, never meet one (DaItem::IsSightTarget, :1348-1367 there).
pub fn on_line(flying: &[Thrown], from: &Vec3, to: &Vec3) -> Option<(usize, Vec3)> {
    let (mut out, mut end) = (None, *to);
    for (i, t) in flying.iter().enumerate() {
        if let Some(at) = into_box(&body_box(t.sort), &t.lies.place_in(from), &t.lies.place_in(&end)) {
            end = add_scaled(from, &sub(&end, from), at);
            out = Some((i, end));
        }
    }
    out
}

/// A beam's hit on a body (DaMissile::CombatApplyDamage, :673-702), at a place of the world. The hit's dice first, as for any other, and nothing hangs on them. Then a volley of several has one less and flies on; the last bursts where the beam
/// met it. **All of a volley burst when it is of the ship that shot at it.**
///
/// Whom the burst hurts was hurt by who fired the body, as always.
pub fn shot_at(t: &mut Thrown, beam: &Weapon, by: Who, at: &Vec3, field: &mut Field<'_>) -> Result<Option<Ending>, SohError> {
    rolls(beam, &mut *field.dice);
    let count = &mut t.weapon.volley.count;
    if *count > 1.0 && by != t.by.ship() {
        *count -= 1.0;
        return Ok(None);
    }
    field.by = Some(t.by);
    let off = going_off(t, field.dice);
    let hits = match &off {
        Some(w) => burst_alone(field, w, &Burst { at: *at, to: None, body: t.lies })?,
        None => vec![],
    };
    Ok(Some(Ending { came: Came::ShotDown, off: off.is_some(), at: *at, hits, blocked: false }))
}

/// How one ended: where, in the world's frame, and what it hit there.
#[derive(Clone, PartialEq, Debug)]
pub struct Ending {
    pub came: Came,
    /// It burst: neither a dud nor one whose time was over.
    pub off: bool,
    pub at: Vec3,
    pub hits: Vec<HitReport>,
    /// Its way was blocked: the game bursts it for the star or the world it flew in, and not for what it met (`Burst::to`).
    pub blocked: bool,
}

/// Half of what a body measures across, and how far it reaches behind and ahead, ft: its model's box (DaItem::RoughExtents, daitem.cpp:240-259; mHeavyArmsAmmo.3ds, mRocketSm, mRocketLg, mMissileSm and mMissileLg.3dsN).
fn measures(sort: Sort) -> [f64; 3] {
    match sort {
        Sort::Shell => [0.08, -0.37, 0.63],
        Sort::SmallRocket => [0.31, -0.95, 0.95],
        Sort::LargeRocket => [0.68, -3.79, 3.79],
        Sort::SmallMissile => [0.15, -1.51, 1.51],
        Sort::LargeMissile => [0.53, -3.75, 3.75],
        Sort::Beam | Sort::Bomb => [0.0; 3],
    }
}

/// Whether a body at `to` touches the target's box, which has the bubble's in it while any side holds (RoughExtentsWithShields, dasc.cpp:10072-10088). Its own box is taken along the ship's axes, where the game has it aslant.
fn touches(t: &Thrown, foe: &Party<'_>, to: &Vec3, now: Ms) -> bool {
    let Some(b) = foe.shape().map(|s| &s.bubble) else { return false };
    let lies = foe.lies();
    let half = if foe.sides(now).is_some_and(|s| s.any_holds()) { b.radii } else { scale(&b.radii, 0.5) };
    let [across, behind, ahead] = measures(t.sort);
    let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|e| lies.way_in(&t.lies.way_out(&e)));
    let middle = add_scaled(&lies.place_in(to), &axes[2], (ahead + behind) / 2.0);
    let long = (ahead - behind) / 2.0;
    (0..3).all(|k| {
        let mine = across * (axes[0][k].abs() + axes[1][k].abs()) + long * axes[2][k].abs();
        (middle[k] - b.middle[k]).abs() <= half[k] + mine
    })
}

/// What blocks the way to `to` (DaMissile::CheckCollisionRelativeToAtom, :1580-1700): what of the target, and where. The ship that fired it never does, but behind its hull the target isn't seen.
///
/// The game looks along the way only where its end touches the target's box. For one so fast that it ends past that box, IsPathBlocked says (dasc.cpp:7377-7490): the bubble while any side holds, whichever is met, and then the hull. For the hull
/// it is the skin here too, where the game goes by the solids, 2 ft thicker. The game's collision for that one (atom/entities/vehicles/dasc.cpp:7377-7490) is
/// left out.
fn blocked(t: &Thrown, field: &Field<'_>, to: &Vec3) -> Result<Option<(On, Vec3)>, SohError> {
    let from = &t.lies.place;
    let who = t.by.ship().other();
    let Some(foe) = field.stands(who) else { return Ok(None) };
    if touches(t, foe, to, field.now) {
        return Ok(field.meets(from, to, None)?.filter(|m| m.0 == who).map(|(_, m, at)| (m.on, at)));
    }
    let (lies, Some(shape)) = (foe.lies(), foe.shape()) else { return Ok(None) };
    let (a, b) = (lies.place_in(from), lies.place_in(to));
    let bubble = &shape.bubble;
    if foe.sides(field.now).is_some_and(|s| s.any_holds()) && !bubble.holds(&a) && length(&t.speed) > COLLIDES_AT {
        if let Some(at) = bubble.met(&a, &b) {
            return Ok(Some((On::Side(side_of(&at, &bubble.middle)), lies.place_out(&at))));
        }
    }
    Ok(foe.skin_between(&a, &b)?.map(|m| (m.on, lies.place_out(&m.at))))
}

/// AuPoint::ToEllipsoid (math/aupoint.cpp:726-740): where the line from the middle through a place meets the bubble's face.
fn on_bubble(b: &Bubble, p: &Vec3) -> Vec3 {
    if b.radii.iter().any(|r| *r <= 0.0) {
        return [0.0; 3];
    }
    let v = sub(p, &b.middle);
    let v = unit_div_or_x(&std::array::from_fn(|k| v[k] / b.radii[k]));
    std::array::from_fn(|k| v[k] * b.radii[k] + b.middle[k])
}

/// DaCapsule::TestMissileHit (atom/entities/units/dacapsule.cpp:1143-1156): whether one bursts where it is, for the target, and on what of it. The fuse has no reach of its own: the game works one out and doesn't use it.
fn fused(foe: &Party<'_>, at: &Vec3, now: Ms) -> Result<Option<On>, SohError> {
    let p = foe.lies().place_in(at);
    let Some(b) = foe.shape().map(|s| &s.bubble) else { return Ok(None) };
    if foe.sides(now).is_some_and(|s| s.any_holds()) && (distance(&on_bubble(b, &p), &p) < NEAR_BUBBLE_FT || b.holds(&p)) {
        return Ok(Some(On::Side(side_of(&p, &b.middle))));
    }
    Ok(foe.holds(&p)?.then_some(On::Part(PartId(0))))
}

/// TestFailure (global/world/dbcommodity.cpp:1283-1310): how many of a volley go off. One die for all of them, and none at quality 255.
fn go_off(quality: u8, count: u32, dice: &mut Dice) -> u32 {
    const OF: u32 = 4_010;
    if quality == 255 {
        return count;
    }
    let good = 3_500 + u32::from(quality) * 2;
    let roll = dice.roll(1, OF, 0) as u32;
    if count == 1 {
        return u32::from(roll < good);
    }
    let sure = if count <= u32::MAX / OF { count * good / OF } else { count / OF * good };
    sure + u32::from(sure < count && roll <= good)
}

/// Those of a volley that go off, as the weapon they are; None when all are duds.
fn going_off(t: &Thrown, dice: &mut Dice) -> Option<Weapon> {
    let v = &t.weapon.volley;
    let quality = v.quality as u8;
    let count = go_off(quality, v.count as u32, dice);
    (count > 0).then(|| Weapon::of(&v.round, quality, count, 0.0, t.weapon.from_turret))
}

/// Explode (:1452-1560). `came`: what the list says it met, also where the burst is for nobody.
fn explode(t: &Thrown, field: &mut Field<'_>, b: &Burst, on: On) -> Result<Ending, SohError> {
    let Some(w) = going_off(t, field.dice) else {
        return Ok(Ending { came: Came::Dud, off: false, at: b.at, hits: vec![], blocked: b.to.is_none() });
    };
    Ok(Ending { came: Came::Met { who: t.by.ship().other(), on }, off: true, at: b.at, hits: burst(field, &w, b)?, blocked: b.to.is_none() })
}

/// One body, one tick, by itself (DaMissile::Tick, :522-671); None while it flies on. It goes on, bursts if it was blocked or is where it bursts, turns, and is gone when its time is over.
pub fn step(t: &mut Thrown, field: &mut Field<'_>) -> Result<Option<Ending>, SohError> {
    let age = field.now.saturating_sub(t.made);
    // It looked since the last tick, from where that one left it.
    let foe = t.by.ship().other();
    // A cloak hides it from a missile as from the ship that fired that (:1859-1863).
    let sees_ft = field.crewed(t.by.ship()).map_or(0.0, |(ship, _)| ship.works.sensor_range());
    let sought = field.stands(foe).filter(|p| !hidden(p, apart2(&p.lies().place, &t.lies.place), sees_ft));
    let turn = seek(t, sought, field.now);
    let by = way_of_tick(t);
    let to = t.lies.place_out(&by);
    let met = blocked(t, field, &to)?;
    if met.is_none() && !fuzzy_eq(&to, &t.lies.place) {
        t.lies.place = to;
    }
    let here = t.lies.place;
    let end = match met {
        Some((on, _)) if age > YOUNG_MS => Some((here, None, on)),
        _ => {
            let fuse = field.stands(foe).map(|f| fused(f, &here, field.now)).transpose()?.flatten();
            fuse.map(|on| (here, Some((foe, on)), on)).or(met.map(|(on, at)| (at, Some((foe, on)), on)))
        }
    };
    if let Some((at, to, on)) = end {
        return explode(t, field, &Burst { at, to, body: t.lies }, on).map(Some);
    }
    if let Some(turn) = turn {
        t.lies.go(&Step::turned(turn));
    }
    if age > t.sort.lives_ms() {
        let came = if t.sort == Sort::Bomb { Came::Stayed } else { Came::Nothing };
        return Ok(Some(Ending { came, off: false, at: here, hits: vec![], blocked: false }));
    }
    Ok(None)
}

/// The end of one into the list, and its burst to the page.
pub(super) fn ended(fight: &mut Fight, t: &Thrown, e: Ending, now: Ms) {
    if e.off {
        fight.shown.bursts.push(Bang { shot: t.shot, at: e.at, sort: t.sort, radius_ft: t.weapon.reach_ft(), came: e.came, blocked: e.blocked });
    }
    fight.told.ended(t.shot, e.came, e.hits, now);
}

/// A tick of all of them, whosever, oldest first.
pub fn tick(fight: &mut Fight, own: &mut Party<'_>, mut foe: Option<Party<'_>>, now: Ms) -> Result<(), SohError> {
    let mut flying = std::mem::take(&mut fight.thrown);
    let mut gone = vec![];
    for (i, t) in flying.iter_mut().enumerate() {
        let mut field = Field { own: Some(own.again()), foe: foe.as_mut().map(Party::again), dice: &mut fight.dice, by: Some(t.by), now };
        if let Some(e) = step(t, &mut field)? {
            // Of each that burst for a ship (damissile.cpp:1536-1556).
            if e.off && !e.blocked && matches!(e.came, Came::Met { .. }) {
                // Nobody hears the enemy's.
                if let (Who::Own, Party::Crewed(c)) = (t.by.ship(), &mut *own) {
                    let name = foe.as_ref().and_then(Party::known).map_or(String::new(), |k| k.name.clone());
                    says_hit(c.ship, name, &e.hits, now);
                }
            }
            ended(fight, t, e, now);
            gone.push(i);
        }
    }
    let mut i = 0;
    flying.retain(|_| (!gone.contains(&i), i += 1).0);
    fight.thrown = flying;
    Ok(())
}

// Worked out by hand from the lines cited above. The box has the game's own bursts.
#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::checks::rounds::round_info;

    /// So many large rockets of a ship in one body, there, flying ahead.
    pub fn flying(of: Who, count: u32, at: Vec3) -> Thrown {
        let w = Weapon::of(&round_info(298).unwrap(), 87, count, 0.0, false);
        leave(1, By::Crew(of, 0), w, Sort::LargeRocket, &Lies::at(at), &[0.0; 3], &[0.0; 3], &[0.0, 1.0, 0.0], None, 0).unwrap()
    }

    fn near(a: &Vec3, b: &Vec3, within: f64) {
        assert!(distance(a, b) < within, "{a:?} {b:?}");
    }

    fn thrown(cid: u16, ship_speed: Vec3, way: Vec3) -> Thrown {
        let sort = super::super::arms::sort_of(cid).unwrap();
        let w = Weapon::of(&round_info(cid).unwrap(), 87, 1, 0.0, true);
        leave(1, By::User, w, sort, &Lies::at([0.0, 0.0, 500.0]), &ship_speed, &[0.0, 50.0, 0.0], &way, Some([0.0; 3]), 0).unwrap()
    }

    #[test]
    fn a_shell_leaves_with_the_ships_speed_and_keeps_it() {
        let mut t = thrown(306, [100.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        near(&t.lies.place, &[0.0, 50.0, 500.0], 1e-9);
        near(&t.lies.way_out(&t.speed), &[100.0, 500.0 * FEET_PER_METER, 0.0], 1e-9);
        assert!(t.seeks.is_none());
        let by = way_of_tick(&mut t);
        near(&t.lies.way_out(&by), &[3.3, 16.5 * FEET_PER_METER, 0.0], 1e-9);
    }

    #[test]
    fn a_missile_brakes_across_and_a_rocket_doesnt() {
        for (cid, across) in [(300, 100.0 * (1.0 - 2.0 * 0.033)), (298, 100.0)] {
            let mut t = thrown(cid, [100.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
            way_of_tick(&mut t);
            near(&t.lies.way_out(&t.speed), &[across, 800.0 * FEET_PER_METER * 1.033, 0.0], 1e-3);
        }
    }

    #[test]
    fn z_is_brought_to_a_way_by_the_shortest_turn() {
        let way = |to: Vec3| aligned(&[0.0, 0.0, 1.0], &to);
        let z = |m: &Mat4| [m[2], m[6], m[10]];
        near(&z(&way([3.0, 4.0, 0.0])), &[0.6, 0.8, 0.0], 1e-12);
        near(&z(&way([0.0, 0.0, -2.0])), &[0.0, 0.0, -1.0], 1e-12);
        let t = turn_about(PI / 4.0, &[1.0, 0.0, 0.0]);
        near(&z(&t), &[0.0, -(0.5_f64.sqrt()), 0.5_f64.sqrt()], 1e-12);
    }

    #[test]
    fn a_line_meets_the_nearest_body_by_its_box() {
        // 7.6 ft long and 1.36 across, along y.
        let two = [flying(Who::Foe, 1, [0.0, 500.0, 0.0]), flying(Who::Foe, 1, [0.0, 300.0, 0.0])];
        let (which, at) = on_line(&two, &[0.0; 3], &[0.0, 1_000.0, 0.0]).unwrap();
        assert_eq!(which, 1);
        near(&at, &[0.0, 300.0 - 3.79, 0.0], 1e-9);
        // It ends at its middle, or before it.
        assert!(on_line(&two, &[0.0; 3], &[0.0, 300.0, 0.0]).is_some());
        assert!(on_line(&two, &[0.0; 3], &[0.0, 296.0, 0.0]).is_none());
        // Past it by a foot, and from the side.
        assert!(on_line(&two, &[1.0, 0.0, 0.0], &[1.0, 1_000.0, 0.0]).is_none());
        assert_eq!(on_line(&two, &[50.0, 303.0, 0.0], &[-50.0, 303.0, 0.0]).map(|x| x.0), Some(1));
        // A bomb lies on its origin.
        let bomb = Thrown { sort: Sort::Bomb, lies: Lies::at([0.0; 3]), ..flying(Who::Foe, 1, [0.0; 3]) };
        assert!(on_line(&[bomb], &[0.0, 0.0, 9.0], &[0.0; 3]).is_some());
    }

    #[test]
    fn a_volley_loses_one_a_hit_and_the_last_bursts() {
        let beam = Weapon::of(&round_info(311).unwrap(), 87, 1, 5_000.0, true);
        let shot = |t: &mut Thrown, by, throws: Vec<i32>| {
            let mut dice = Dice::given(throws.into_iter().chain([i32::MIN]).collect());
            let mut field = Field { own: None, foe: None, dice: &mut dice, by: None, now: 0 };
            let e = shot_at(t, &beam, by, &[0.0; 3], &mut field).unwrap();
            // All were thrown, and no more.
            assert_eq!(dice.roll(0, 1, 0), i32::MIN);
            e
        };
        let mut t = flying(Who::Foe, 2, [0.0; 3]);
        assert_eq!(shot(&mut t, Who::Own, vec![50, 200]), None);
        assert_eq!(t.weapon.volley.count, 1.0);
        // The dud's die after the beam's two.
        let e = shot(&mut t, Who::Own, vec![50, 200, 3_673]).unwrap();
        assert_eq!((e.came, e.off), (Came::ShotDown, true));
        assert!(!shot(&mut flying(Who::Foe, 1, [0.0; 3]), Who::Own, vec![50, 200, 3_674]).unwrap().off);
        // Their own ship's burst all at once.
        assert!(shot(&mut flying(Who::Foe, 40, [0.0; 3]), Who::Foe, vec![50, 200, 3_674]).is_some());
    }

    #[test]
    fn duds_go_by_one_die() {
        let off = |q, n, die| go_off(q, n, &mut Dice::given(vec![die]));
        assert_eq!([off(87, 1, 3_673), off(87, 1, 3_674)], [1, 0]);
        // 40 x 3,674 / 4,010 is 36.6.
        assert_eq!([off(87, 40, 3_674), off(87, 40, 3_675)], [37, 36]);
        assert_eq!(go_off(255, 40, &mut Dice::given(vec![])), 40);
    }

    #[test]
    fn the_bubble_is_near_from_both_sides() {
        let b = Bubble { middle: [0.0, 10.0, 0.0], radii: [100.0, 400.0, 50.0] };
        near(&on_bubble(&b, &[0.0, 500.0, 0.0]), &[0.0, 410.0, 0.0], 1e-9);
        near(&on_bubble(&b, &[20.0, 10.0, 0.0]), &[100.0, 10.0, 0.0], 1e-9);
    }
}
