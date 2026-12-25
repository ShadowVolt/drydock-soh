// SPDX-License-Identifier: MIT
//! The kept results of the checks, in one form: an answer about a subject (a door, a room, or the whole design as `WHOLE`) holds until a
//! part of a kind it read changes. The part list's index has a change number for each kind (model/index.rs), handed on from list to list,
//! so an edit of a kind an answer never read is passed over in one comparison.
//!
//! A check names the kinds it does **not** read, so a kind forgotten costs time and never a wrong answer. Voids and barriers can be tied to
//! a part of any kind, whose state says whether they count: while one is tied to a part of a kind left out, or to an id no part has, every
//! kind counts as read.

use crate::checks::geometry_checks::number_setting;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{BARRIER, ENVIRONMENT_VOID, HULL_VOID, ROOM_VOID};
use crate::format::parts::PartId;
use crate::model::index::{Kind, QuickMap, Reads, KINDS};
use crate::rev::Rev;
use std::collections::HashSet;
use std::hash::Hash;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};

/// The subject of an answer about the whole design.
pub const WHOLE: Rev = Rev(0);

const ALL: [Kind; KINDS] = [
    Kind::Hull,
    Kind::Room,
    Kind::Window,
    Kind::Door,
    Kind::Gear,
    Kind::Lift,
    Kind::Barrier,
    Kind::Void,
    Kind::Zone,
    Kind::Mesh,
    Kind::Path,
    Kind::Station,
    Kind::Crew,
    Kind::Turret,
    Kind::Light,
    Kind::Other,
];

/// The change number of an answer that depends on its subject alone.
pub const ALWAYS: Rev = Rev(0);

/// The change number of everything in a design but the kinds in `unread`.
pub fn changed(d: &Design, unread: &[Kind]) -> Rev {
    let index = d.parts.index();
    let mut tied = [ROOM_VOID, HULL_VOID, ENVIRONMENT_VOID, BARRIER].into_iter().flat_map(|t| index.of_type(t)).filter_map(|i| {
        let to = PartId(number_setting(d.parts.get(*i as usize)?, "assoc_part")? as u16);
        (to != PartId(0)).then(|| d.parts.held(to).map(|p| Kind::of(p.ty)))
    });
    if tied.any(|kind| kind.is_none_or(|k| unread.contains(&k))) {
        return index.newest(Reads::of(&ALL));
    }
    let read: Vec<Kind> = ALL.into_iter().filter(|k| !unread.contains(k)).collect();
    index.newest(Reads::of(&read))
}

/// What an answer is about: the `Rev` of a part or of a mesh's shape, or `WHOLE`, with what else was asked.
pub trait Subject: Copy + Eq + Hash + Send + 'static {
    fn rev(&self) -> Rev;
}
impl Subject for Rev {
    fn rev(&self) -> Rev {
        *self
    }
}
impl Subject for (Rev, u8) {
    fn rev(&self) -> Rev {
        self.0
    }
}
impl Subject for (Rev, u64) {
    fn rev(&self) -> Rev {
        self.0
    }
}

type Answers<K, T> = QuickMap<(K, Rev), T>;

/// A check's kept answers, a `static` beside it: by the subject (its `Rev`, or that with what else was asked) and the change number of what
/// it read. At most twice `most` are held, and the ones nobody asked for lately go first. Those about parts that no design at hand has go
/// before that (`let_go`): an answer may hold a whole part, so a count alone bounds nothing.
pub struct Kept<T, K = Rev> {
    most: usize,
    /// The answers asked for lately, and the ones before them.
    held: Mutex<Option<[Answers<K, T>; 2]>>,
}

impl<T: Clone + Send + 'static, K: Subject> Kept<T, K> {
    pub const fn new(most: usize) -> Self {
        Kept { most, held: Mutex::new(None) }
    }

    /// The answer kept for a subject, or the one `make` gives, which is kept. A refusal is not.
    pub fn get_or(&'static self, subject: K, changed: Rev, make: impl FnOnce() -> Result<T, SohError>) -> Result<T, SohError> {
        // The lock is let go while `make` runs: it may ask for kept answers itself.
        if let Some(v) = self.get(subject, changed) {
            return Ok(v);
        }
        let v = make()?;
        self.put(subject, changed, v.clone());
        Ok(v)
    }

    /// The answer kept for a subject, if it is.
    pub fn get(&'static self, subject: K, changed: Rev) -> Option<T> {
        let key = (subject, changed);
        let (v, lately) = self.with(|[new, old]| new.get(&key).cloned().map(|v| (v, true)).or_else(|| old.remove(&key).map(|v| (v, false))))?;
        if !lately {
            self.put(subject, changed, v.clone());
        }
        Some(v)
    }

    pub fn put(&'static self, subject: K, changed: Rev, value: T) {
        NEW.store(true, Relaxed);
        self.with(|[new, old]| {
            if new.len() >= self.most {
                *old = std::mem::take(new);
            }
            new.insert((subject, changed), value);
        });
    }

    fn with<R>(&'static self, f: impl FnOnce(&mut [Answers<K, T>; 2]) -> R) -> R {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if held.is_none() {
            LISTS.lock().unwrap_or_else(PoisonError::into_inner).push(self);
        }
        f(held.get_or_insert_with(Default::default))
    }
}

// ------------------------------------------------------------------ letting go

/// Every list that was ever asked, and whether an answer came into one since `let_go`.
static LISTS: Mutex<Vec<&'static dyn List>> = Mutex::new(Vec::new());
static NEW: AtomicBool = AtomicBool::new(false);

type Revs = HashSet<Rev, std::hash::BuildHasherDefault<crate::model::index::Quick>>;

/// What the designs at hand have: their parts and the shapes of those, and the change numbers of their kinds.
#[derive(Default)]
struct AtHand {
    subjects: Revs,
    changed: Revs,
}

trait List: Sync {
    fn keep_only(&self, at_hand: &AtHand);
    fn is_empty(&self) -> bool;
}

impl<T: Send, K: Subject> List for Kept<T, K> {
    fn keep_only(&self, at_hand: &AtHand) {
        for answers in self.held.lock().unwrap_or_else(PoisonError::into_inner).iter_mut().flatten() {
            answers.retain(|(subject, changed), _| at_hand.subjects.contains(&subject.rev()) && at_hand.changed.contains(changed));
        }
    }

    fn is_empty(&self) -> bool {
        self.held.lock().unwrap_or_else(PoisonError::into_inner).iter().flatten().all(|a| a.is_empty())
    }
}

/// The lists, apart from their lock: a list locks itself first when it adds itself.
fn lists() -> Vec<&'static dyn List> {
    LISTS.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Whether an answer was kept since the last `let_go`.
pub fn any_new() -> bool {
    NEW.load(Relaxed)
}

pub fn any() -> bool {
    !lists().iter().all(|l| l.is_empty())
}

/// Lets go of every answer that none of these designs can ask for: those about a part or a shape none of them has, and those made for a
/// change number none of them has. What the check after an edit asks for stays, as the edited design has all but the parts that changed.
pub fn let_go(designs: &[Arc<Design>]) {
    let mut at_hand = AtHand::default();
    if !designs.is_empty() {
        at_hand.subjects.insert(WHOLE);
        at_hand.changed.insert(ALWAYS);
    }
    for d in designs {
        for p in d.parts.iter() {
            // Designs that follow one another share nearly all their parts.
            if at_hand.subjects.insert(p.rev) {
                at_hand.subjects.extend(p.meshes().map(|m| m.shape.rev));
            }
        }
        let index = d.parts.index();
        at_hand.changed.extend(ALL.map(|k| index.newest(Reads::of(&[k]))));
    }
    lists().iter().for_each(|l| l.keep_only(&at_hand));
    NEW.store(false, Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{design::DesignType, new_design::new_design};

    #[test]
    fn an_answer_goes_with_the_last_design_that_could_ask_for_it() {
        static KEPT: Kept<u32> = Kept::new(8);
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let now = changed(&d, &[]);
        let gone = Rev::mint();
        let fill = || [(WHOLE, now), (WHOLE, ALWAYS), (WHOLE, gone), (gone, ALWAYS)].into_iter().for_each(|(s, c)| KEPT.put(s, c, 1));
        fill();
        List::keep_only(&KEPT, &AtHand { subjects: [WHOLE].into_iter().collect(), changed: [ALWAYS, now].into_iter().collect() });
        assert_eq!((KEPT.get(WHOLE, now), KEPT.get(WHOLE, ALWAYS), KEPT.get(WHOLE, gone), KEPT.get(gone, ALWAYS)), (Some(1), Some(1), None, None));
        List::keep_only(&KEPT, &AtHand::default());
        assert!(List::is_empty(&KEPT));
    }
}
