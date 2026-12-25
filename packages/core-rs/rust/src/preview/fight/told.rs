// SPDX-License-Identifier: MIT
//! The list of the fight: what each shot did, and what stopped one that never left. Facts only; the words are the page's. It names no winner.

use super::hit::HitReport;
use super::hurt::SIDES;
use super::meet::On;
use super::Who;
use crate::format::parts::PartId;
use crate::preview::given::Ms;
use std::collections::VecDeque;

/// By which a body in flight and a bay about to fire find their line in the list. From 1 up, and never given again in a run.
pub type ShotId = u32;

/// Who pulled the trigger.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum By {
    /// On the user's own ship.
    User,
    /// One of a ship's crew, by their place in its `Crew::people`.
    Crew(Who, usize),
}

impl By {
    /// The ship they fired from.
    pub fn ship(self) -> Who {
        match self {
            By::User => Who::Own,
            By::Crew(ship, _) => ship,
        }
    }
}

/// What became of it. All its hits are beside it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Came {
    /// A bay's two seconds, or a body on its way.
    Under,
    /// It met a ship there: a beam's end, or where a shell, rocket or missile burst. With no hits the burst reached nothing (blast.rs).
    Met { who: Who, on: On },
    /// The bay's roll against its chance, in whole thousandths (BayBeamHitChance): all its beams miss together.
    Missed { chance: u16 },
    /// Its line, or its way, ended with nothing met.
    Nothing,
    /// What the bay aimed at was farther than its range (atom/entities/base/daatom.cpp:6256).
    TooFar,
    /// All of the volley were duds, by their quality.
    Dud,
    /// The ship was stunned when the bay should have fired (davessel.cpp:16838).
    Stunned,
    /// A bomb in space: it stayed where it was dropped until it was gone.
    Stayed,
    /// A turret's beam that met what flew: that shot's volley has one body less.
    Stopped { flying: ShotId },
    /// The last body of its volley was shot down.
    ShotDown,
}

named! {
    /// Which of the game's own rules made this an odd hit; not shown to the user.
    pub enum Quirk {
        /// A bay's beam (davessel.cpp:16861-16869).
        Beam = "beam",
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Shot {
    pub id: ShotId,
    /// When it was fired, and when the last of it came about.
    pub at: Ms,
    pub ended: Option<Ms>,
    pub gun: PartId,
    pub by: By,
    /// The commodity id of its round (checks/rounds.rs), how many, and their quality.
    pub round: u16,
    pub count: u32,
    pub quality: u8,
    pub came: Came,
    pub quirk: Option<Quirk>,
    /// In the order they fell: one for a beam, none to a dozen or so for a blast.
    pub hits: Vec<HitReport>,
}

/// Why a gun didn't fire. The first half stops everybody, the rest the crew alone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    /// Tractor beams and harvesters do nothing to a target, and Preview leaves them out.
    NoWeapon,
    /// A bay with no target picked.
    NoTarget,
    Stunned,
    /// Cloaked, which a trigger ends, or uncloaked less than 3 s ago.
    Cloaked,
    /// The gun's system gets no power, or is shot to pieces.
    Dead,
    /// The capacitor is empty, or holds no more than the shot takes.
    NoCharge,
    /// Nothing the gun takes is chosen for it.
    NoRounds,
    /// The bay's last shot is still on its way out.
    Rearming,
    /// The gun's own points can't be read, or there is an old plan (`turret_fire::turret_facts`).
    CantTell,

    /// They were told to hold their fire.
    HoldFire,
    OutOfRange,
    /// Past 90% of the bay's range, or farther than the sensors see.
    PastSensors,
    SensorsOff,
    /// The target stands behind the plane of the turret's base.
    BehindBase,
    /// The gun still turns.
    Turning,
    /// Something else is on the line first: this part of the ship, where it is known.
    Blocked(Option<PartId>),
    /// The user sits at the ship's only bay.
    UserHasIt,
    /// Crew never drop bombs.
    Bombs,
    /// The target is gone.
    Destroyed,
    /// No officer is aboard, nor the user: then nobody fires.
    NoOfficer,
    /// They only fire back, and nothing of the other ship's has got through shield and armor in the last five minutes.
    Unhurt,
    /// The target's cloak hides it at this range.
    Hidden,
}

/// A trigger pulled in vain by the user. The crew's reasons aren't events but how things stand: `crew_fire::held`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Refused {
    pub gun: PartId,
    pub why: Why,
    pub first: Ms,
    pub last: Ms,
    pub times: u32,
}

/// So many shots are kept, the latest. One still under way is never dropped before it has ended.
const KEPT: usize = 400;
/// The same gun refused for the same reason after so long is a line of its own.
const AGAIN_MS: Ms = 3_000;

/// What came of all shots of one ship at the other there is, however many of them the list still has.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Tally {
    /// Those fired since `Told::afresh`, and those that were on their way then: they can meet the new target.
    pub shots: u32,
    pub met: u32,
    pub missed: u32,
    /// Hit points that each side of its shield took, in the order of `SIDES`.
    pub took: [f64; SIDES.len()],
}

#[derive(Clone, Debug, Default)]
pub struct Told {
    last: ShotId,
    /// By the ship that fired: the user's, and the other.
    pub tallies: [Tally; 2],
    pub shots: VecDeque<Shot>,
    pub refused: VecDeque<Refused>,
    /// One more at every change: whoever shows the list asks for it when this moved.
    pub changes: u32,
}

impl Told {
    pub fn fired(&mut self, gun: PartId, by: By, (round, count, quality): (u16, u32, u8), now: Ms) -> ShotId {
        self.last += 1;
        self.changes += 1;
        self.tallies[by.ship() as usize].shots += 1;
        self.shots.push_back(Shot { id: self.last, at: now, ended: None, gun, by, round, count, quality, came: Came::Under, quirk: None, hits: vec![] });
        while self.shots.len() > KEPT && self.shots.front().is_some_and(|s| s.ended.is_some()) {
            self.shots.pop_front();
        }
        self.last
    }
    pub fn ended(&mut self, id: ShotId, came: Came, hits: Vec<HitReport>, now: Ms) {
        if let Some(s) = self.shots.iter_mut().rev().find(|s| s.id == id) {
            let other = s.by.ship().other();
            let t = &mut self.tallies[s.by.ship() as usize];
            match came {
                Came::Met { who, .. } if who == other => t.met += 1,
                Came::Missed { .. } => t.missed += 1,
                _ => {}
            }
            for h in hits.iter().filter(|h| h.who == other) {
                if let On::Side(side) = h.on {
                    t.took[side as usize] += h.shield[0] + h.shield[1];
                }
            }
            (s.came, s.hits, s.ended) = (came, hits, Some(now));
            self.changes += 1;
        }
    }
    /// One of the game's rules made this an odd hit.
    pub fn shows(&mut self, id: ShotId, quirk: Quirk) {
        if let Some(s) = self.shots.iter_mut().rev().find(|s| s.id == id) {
            s.quirk = Some(quirk);
        }
    }
    /// Those of a ship that are still on their way.
    pub fn under(&self, ship: Who) -> u32 {
        self.shots.iter().filter(|s| s.came == Came::Under && s.by.ship() == ship).count() as u32
    }
    /// Another target, or the same made whole: what the last one took isn't counted for it. The list stays.
    pub fn afresh(&mut self) {
        self.tallies = [Who::Own, Who::Foe].map(|ship| Tally { shots: self.under(ship), ..Tally::default() });
        self.changes += 1;
    }
    /// A held trigger asks again at every tick: that is one line.
    pub fn refused(&mut self, gun: PartId, why: Why, now: Ms) {
        self.changes += 1;
        if let Some(r) = self.refused.iter_mut().rev().find(|r| r.gun == gun && r.why == why && now < r.last + AGAIN_MS) {
            (r.last, r.times) = (now, r.times + 1);
            return;
        }
        self.refused.push_back(Refused { gun, why, first: now, last: now, times: 1 });
        if self.refused.len() > KEPT {
            self.refused.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_trigger_is_one_line_and_what_flies_is_never_dropped() {
        let mut t = Told::default();
        (0..5).for_each(|k| t.refused(PartId(3), Why::NoCharge, k * 10));
        t.refused(PartId(3), Why::NoCharge, 9_000);
        assert_eq!(t.refused.iter().map(|r| r.times).collect::<Vec<_>>(), [5, 1]);
        let first = t.fired(PartId(3), By::User, (306, 1, 87), 0);
        (0..500).for_each(|_| {
            let id = t.fired(PartId(3), By::User, (306, 1, 87), 0);
            t.ended(id, Came::Nothing, vec![], 1);
        });
        assert_eq!(t.shots.front().map(|s| s.id), Some(first));
        t.ended(first, Came::Dud, vec![], 2);
        t.fired(PartId(3), By::User, (306, 1, 87), 3);
        assert_eq!(t.shots.len(), KEPT);
        assert_eq!((t.tallies[0].shots, t.under(Who::Own)), (502, 1));
    }

    #[test]
    fn a_new_target_has_taken_nothing_of_what_the_last_one_did() {
        let mut t = Told::default();
        let on = On::Side(crate::preview::works::Side::Left);
        let hit = HitReport { who: Who::Foe, on, at: None, shield: [30.0, 12.0], armor: [0.0; 2], effects: [None; 2], damage: [0.0; 2], crits: 0, went: vec![], side_down: false, stunned_ms: None, set_fire: false, set_acid: false, ended: None };
        let fire = |t: &mut Told| t.fired(PartId(3), By::User, (306, 1, 87), 0);
        let meet = |t: &mut Told, id| t.ended(id, Came::Met { who: Who::Foe, on }, vec![hit.clone()], 1);
        let [first, missed, flies] = [fire(&mut t), fire(&mut t), fire(&mut t)];
        meet(&mut t, first);
        t.ended(missed, Came::Missed { chance: 700 }, vec![], 1);
        assert_eq!(t.tallies[0], Tally { shots: 3, met: 1, missed: 1, took: [0.0, 0.0, 42.0, 0.0, 0.0, 0.0] });
        t.afresh();
        assert_eq!(t.tallies[0], Tally { shots: 1, ..Tally::default() });
        // What still flew meets the new one.
        meet(&mut t, flies);
        assert_eq!((t.tallies[0].shots, t.tallies[0].met, t.tallies[0].took[2], t.shots.len()), (1, 1, 42.0, 3));
    }
}
