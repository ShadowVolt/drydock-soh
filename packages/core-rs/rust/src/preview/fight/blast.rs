// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! A burst: what a shell, a rocket or a missile does where it ends (DaMissile::Explode, AttackTarget with a radius, AttackArea: OpenShoresMain@063e763 src/lib/atom/entities/vehicles/damissile.cpp:1452-1560, src/lib/atom/entities/base/daatom.cpp:6155-6256,
//! :5836-6148). Job 4.3 (FIGHT.md).
//!
//! **Hardly any burst lies on a face,** where rounding would say how much it does: a body bursts at its own place (thrown.rs), short of what it met or inside of it. Only in the first 50 ms does one burst where its way met a ship.

use super::arms::{Weapon, Which};
use super::hit::{rolls, HitReport};
use super::meet::On;
use super::{Field, Who};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::rasterise::fuzzy_eq;
use crate::js::jsnum::fround;
use crate::preview::frames::Lies;
use crate::preview::turning::made_long;
use crate::vec3::{add, distance, length, scale, Vec3};

/// The twelve ways of the pieces, in the game's order (daatom.cpp:6040-6054): the corners of a ball of twenty sides, all of length 1.
pub const PIECES: [Vec3; 12] = {
    const A: f64 = 0.525731;
    const B: f64 = 0.850651;
    [[0.0, A, B], [0.0, A, -B], [0.0, -A, B], [0.0, -A, -B], [A, B, 0.0], [A, -B, 0.0], [-A, B, 0.0], [-A, -B, 0.0], [B, 0.0, A], [-B, 0.0, A], [B, 0.0, -A], [-B, 0.0, -A]]
};

/// Where it burst, in the world's frame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Burst {
    pub at: Vec3,
    /// The ship that the plain part of a round goes to, and where on it. **None when its way was blocked:** then the game gives that part to the star or the world the body flew in, and only the dice are thrown (damissile.cpp:530-535).
    pub to: Option<(Who, On)>,
    /// Where the body is, and its turn: the pieces fly in its own frame. The line to a ship's origin ends no farther than the radius from here, and not from the burst.
    pub body: Lies,
}

/// All the hits of a burst, in the order they fall. The dud's roll is thrown before, by thrown.rs: `w` has the count that burst.
///
/// Both effects with a radius: one area of both. One with a radius: its area first, alone, and then the other as a plain hit with whole dice, wherever the burst is for a ship (three of the four shells: PiRa, PiBl, PiAc).
///
/// The ship that fired is asked like the other: its shots can hurt it here.
pub fn burst(field: &mut Field<'_>, w: &Weapon, b: &Burst) -> Result<Vec<HitReport>, SohError> {
    let mut out = vec![];
    let plain = areas(field, w, b, &mut out)?;
    match (plain, b.to) {
        (Some(plain), Some((who, on))) => out.extend(field.hit(who, &plain, on)?.map(|h| HitReport { at: Some(b.at), ..h })),
        // A star is hit too: TargetAttacked throws for it, and nothing comes of it.
        (Some(plain), None) => {
            rolls(&plain, &mut *field.dice);
        }
        (None, _) => {}
    }
    Ok(out)
}

/// The burst of one that was shot down: for nobody at all, so its area alone, and of a plain part not even the dice are thrown (`!defender.m_Atom`, daatom.cpp:6188, :6227, :6254).
pub fn burst_alone(field: &mut Field<'_>, w: &Weapon, b: &Burst) -> Result<Vec<HitReport>, SohError> {
    let mut out = vec![];
    areas(field, w, b, &mut out)?;
    Ok(out)
}

/// The effects with a radius; what is left is the plain part.
fn areas(field: &mut Field<'_>, w: &Weapon, b: &Burst, out: &mut Vec<HitReport>) -> Result<Option<Weapon>, SohError> {
    let [first, second] = w.radius_ft;
    Ok(if first > 0.0 && second > 0.0 {
        area(field, w, w.radius_ft, b, out)?;
        None
    } else if first > 0.0 {
        area(field, &w.alone(Which::First), [first, 0.0], b, out)?;
        w.volley.round.second.is_some().then(|| w.alone(Which::Second))
    } else if second > 0.0 {
        area(field, &w.alone(Which::Second), [second, 0.0], b, out)?;
        Some(w.alone(Which::First))
    } else {
        Some(w.as_piece())
    })
}

/// What of a round reaches so far: the effects with a longer radius, as a hit's own weapon (daatom.cpp:5936-6032).
fn reaching(w: &Weapon, radii: [f64; 2], far: f64) -> Option<Weapon> {
    match radii.map(|r| far < r) {
        [true, true] => Some(w.as_piece()),
        [true, false] => Some(w.alone(Which::First)),
        [false, true] => Some(w.alone(Which::Second)),
        [false, false] => None,
    }
}

/// AttackArea. For each ship near enough a line from the burst toward its origin: if it meets that ship first, one hit with whole dice. Then the twelve pieces, each as long as the radius: whatever they meet that no line of its own met gets a
/// hit with half of the dice for each. A ship whose line met it is passed over by the pieces even where the hit was out of reach.
fn area(field: &mut Field<'_>, w: &Weapon, radii: [f64; 2], b: &Burst, out: &mut Vec<HitReport>) -> Result<(), SohError> {
    // MaxRadius: of two effects the sum, a float (data/core/aucombat.h:449-459). What lies past either radius is met all the same, and nothing comes of it.
    let reach = fround(fround(radii[0]) + fround(radii[1]));
    let from = b.body.place_in(&b.at);
    let mut done = vec![];
    for who in [Who::Own, Who::Foe] {
        let ship = field.stands(who).and_then(|p| Some((p.lies().place, p.shape()?.radius_ft)));
        let Some((origin, rough)) = ship else { continue };
        let to = b.body.place_in(&origin);
        let (on, at, far) = if fuzzy_eq(&from, &to) {
            (On::Part(PartId(0)), b.at, 0.0)
        } else {
            if distance(&from, &to) > reach + rough {
                continue;
            }
            // Measured from the body, not from the burst.
            let to = if length(&to) > reach { made_long(&to, reach) } else { to };
            match field.meets(&b.at, &b.body.place_out(&to), None)? {
                Some((met, m, at)) if met == who => (m.on, at, distance(&at, &b.at)),
                _ => continue,
            }
        };
        done.push(who);
        if let Some(piece) = reaching(w, radii, far) {
            out.extend(field.hit(who, &piece, on)?.map(|h| HitReport { at: Some(at), ..h }));
        }
    }
    for way in &PIECES {
        let to = b.body.place_out(&add(&from, &scale(way, reach)));
        let Some((who, m, at)) = field.meets(&b.at, &to, None)?.filter(|x| !done.contains(&x.0)) else { continue };
        if let Some(piece) = reaching(w, radii, distance(&at, &b.at)) {
            out.extend(field.hit(who, &piece.halved(), m.on)?.map(|h| HitReport { at: Some(at), ..h }));
        }
    }
    Ok(())
}
