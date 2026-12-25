// SPDX-License-Identifier: MIT
//! Handles: the numbers by which ops name what this instance keeps between calls. Four kinds of thing are kept: a design,
//! a companion, a state (the two together, and what every question may be asked of) and a document. All but a document
//! never change: an op that changes one gives another handle. Who frees which is in packages/core-rs/SWITCH.md.
//!
//! A handle is a place in the table and how often that place has been used, so one that was closed is told from the one
//! that took its place, and is refused in words. It crosses as `Value::Handle`; `format.load` gives a bare number.
//!
//! A host lets go of a design late, as its engine sees a small object and not what stands behind it. So only the designs
//! asked of last keep the answers worked out on them (a checked ship's are some 75 MB): see `cool`. What the checks keep
//! beside the designs goes by the same ones: see `settle`.

use crate::checks::kept;
use crate::companion::{empty_companion, Companion};
use crate::format::design::Design;
use crate::model::document::DesignDocument;
use crate::model::edit::State;
use crate::rev::Rev;
use crate::wire::{SohError, Value};
use std::cell::{Cell, RefCell};
use std::sync::{Arc, Weak};

pub enum Held {
    Design(Arc<Design>),
    State(State),
    Doc(Box<DesignDocument>),
    Companion(Arc<Companion>),
}

/// Which of the four a handle names: the byte beside its number on the wire (wire.ts HANDLE_KINDS, in this order).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Kind {
    Design = 0,
    State = 1,
    Doc = 2,
    Companion = 3,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Design, Kind::State, Kind::Doc, Kind::Companion];

    pub fn of(n: u8) -> Option<Kind> {
        Kind::ALL.get(usize::from(n)).copied()
    }

    fn name(self) -> &'static str {
        match self {
            Kind::Design => "design",
            Kind::State => "state",
            Kind::Doc => "document",
            Kind::Companion => "companion",
        }
    }
}

impl Held {
    fn kind(&self) -> Kind {
        match self {
            Held::Design(_) => Kind::Design,
            Held::State(_) => Kind::State,
            Held::Doc(_) => Kind::Doc,
            Held::Companion(_) => Kind::Companion,
        }
    }
}

/// A handle as it crosses. `rev` is the `Rev` of a design or of a companion, 0 for the others: with it the TypeScript side
/// knows a thing it has an object for (SWITCH.md, "Identity"). It is not read on the way in.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Handle {
    pub kind: Kind,
    pub n: f64,
    pub rev: f64,
}

enum Slot {
    Free,
    /// Its document is in the hands of the call that is running.
    Lent,
    Is(Held),
}

struct Place {
    uses: u32,
    /// When it was made or last asked of, by `clock`.
    asked: u64,
    held: Slot,
}

/// Places per use in a handle's number: more things than this kept at once is a leak.
const PLACES: usize = 1 << 16;

/// How many designs that nothing but their handle holds keep the answers worked out on them.
const WARM: usize = 4;

thread_local! {
    static CLOCK: Cell<u64> = const { Cell::new(0) };
    /// Since `settle`: the table changed, and something was let go.
    static CHANGED: Cell<bool> = const { Cell::new(false) };
    static CLOSED: Cell<bool> = const { Cell::new(false) };
    static TABLE: RefCell<Vec<Place>> = const { RefCell::new(Vec::new()) };
    /// The number of each companion that was asked for one.
    static COMPANIONS: RefCell<Vec<(Weak<Companion>, Rev)>> = const { RefCell::new(Vec::new()) };
}

fn number(place: usize, uses: u32) -> f64 {
    (place + 1) as f64 + f64::from(uses) * PLACES as f64
}

fn clock() -> u64 {
    CLOCK.replace(CLOCK.get() + 1)
}

/// Takes the kept answers from all but the `WARM` designs asked of last. One that a document, a state or a call holds too is
/// left alone: they share those answers. Whoever asks a cooled one again waits for them again, and gets the same.
fn cool(t: &mut [Place]) -> Vec<Arc<Design>> {
    let mut warm: Vec<&mut Place> = t.iter_mut().filter(|p| matches!(&p.held, Slot::Is(Held::Design(d)) if Arc::strong_count(d) == 1)).collect();
    if warm.len() <= WARM {
        return vec![];
    }
    warm.sort_unstable_by_key(|p| std::cmp::Reverse(p.asked));
    let mut gone = vec![];
    for p in warm.into_iter().skip(WARM) {
        if let Slot::Is(Held::Design(d)) = &mut p.held {
            if d.is_warm() {
                let bare = d.bare();
                gone.push(std::mem::replace(d, bare));
            }
        }
    }
    gone
}

/// After each call of the module: lets go of what the checks kept of designs that aren't at hand anymore. At hand are the
/// ones the documents show and the `WARM` designs and states asked of last, so the check after an edit finds all it had but
/// what the edit changed. Nothing to look at while no check ran and nothing was closed.
pub fn settle() {
    if !CHANGED.get() || !(kept::any_new() || CLOSED.get() && kept::any()) {
        return;
    }
    let at_hand = TABLE.with_borrow(|t| {
        let (mut shown, mut asked): (Vec<Arc<Design>>, Vec<(u64, &Arc<Design>)>) = (vec![], vec![]);
        for p in t {
            match &p.held {
                Slot::Is(Held::Doc(d)) => shown.push(d.design().clone()),
                Slot::Is(Held::Design(d)) => asked.push((p.asked, d)),
                Slot::Is(Held::State(s)) => asked.push((p.asked, s.design())),
                _ => {}
            }
        }
        asked.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
        shown.extend(asked.into_iter().take(WARM).map(|a| a.1.clone()));
        let mut seen = vec![];
        shown.retain(|d| !seen.contains(&d.rev) && { seen.push(d.rev); true });
        shown
    });
    kept::let_go(&at_hand);
    CHANGED.set(false);
    CLOSED.set(false);
}

fn put(held: Held) -> Result<f64, SohError> {
    CHANGED.set(true);
    let made = TABLE.with_borrow_mut(|t| {
        let free = t.iter().position(|p| matches!(p.held, Slot::Free) && p.uses < u32::MAX);
        let at = match free {
            Some(i) => i,
            None if t.len() < PLACES - 1 => {
                t.push(Place { uses: 0, asked: 0, held: Slot::Free });
                t.len() - 1
            }
            None => return Err(SohError::arg(format!("{} designs are open at once: close some", t.len()))),
        };
        t[at].uses += 1;
        t[at].asked = clock();
        t[at].held = Slot::Is(held);
        Ok((number(at, t[at].uses), cool(t)))
    });
    // What was cooled is freed out here, as it may take a while and must not hold the table.
    made.map(|(n, gone)| { if !gone.is_empty() { crate::render::own_textures::cool_pictures(); } n })
}

/// Keeps a design and gives its handle as a bare number (`format.load`, and the harness).
pub fn keep(d: Arc<Design>) -> Result<Value, SohError> {
    put(Held::Design(d)).map(Value::Num)
}

/// Keeps a thing and gives its handle.
pub fn hold(held: Held) -> Result<Value, SohError> {
    let kind = held.kind();
    let rev = match &held {
        Held::Design(d) => d.rev.as_number(),
        Held::Companion(c) => companion_rev(c).as_number(),
        _ => 0.0,
    };
    put(held).map(|n| Value::Handle(Handle { kind, n, rev }))
}

fn with<T>(v: &Value, f: impl FnOnce(&mut Slot) -> Option<T>) -> Result<T, SohError> {
    let (what, h) = match v {
        Value::Num(h) => ("design", *h),
        Value::Handle(h) => (h.kind.name(), h.n),
        _ => return Err(SohError::arg("a design is named by its handle, a number that format.load gave")),
    };
    TABLE.with_borrow_mut(|t| {
        let at = (h % PLACES as f64) as usize;
        let place = at.checked_sub(1).and_then(|i| t.get_mut(i).map(|p| (i, p)));
        match place {
            Some((i, p)) if number(i, p.uses) == h => {
                if matches!(p.held, Slot::Lent) {
                    return Err(SohError::arg(format!("the {what} with handle {h} is in the hands of the call that asks for it")));
                }
                p.asked = clock();
                f(&mut p.held).ok_or_else(|| SohError::arg(format!("the {what} with handle {h} is closed")))
            }
            Some((i, p)) if h > 0.0 && h.fract() == 0.0 && h < number(i, p.uses) => Err(SohError::arg(format!("the {what} with handle {h} is closed"))),
            _ => Err(SohError::arg(format!("no {what} has the handle {h}"))),
        }
    })
}

/// The design a handle names: a state's or a document's too.
pub fn design(v: &Value) -> Result<Arc<Design>, SohError> {
    with(v, |held| match held {
        Slot::Is(Held::Design(d)) => Some(d.clone()),
        Slot::Is(Held::State(s)) => Some(s.design().clone()),
        Slot::Is(Held::Doc(d)) => Some(d.design().clone()),
        _ => None,
    })
}

/// The companion a handle names: a state's or a document's too.
pub fn companion(v: &Value) -> Result<Arc<Companion>, SohError> {
    with(v, |held| match held {
        Slot::Is(Held::Companion(c)) => Some(c.clone()),
        Slot::Is(Held::State(s)) => Some(s.companion().clone()),
        Slot::Is(Held::Doc(d)) => Some(d.companion().clone()),
        _ => None,
    })
}

/// What a question is asked of (`On` in ops.ts): a document (the state it shows), a state, or a design, which then has
/// the empty companion.
pub fn state(v: &Value) -> Result<State, SohError> {
    with(v, |held| match held {
        Slot::Is(Held::Design(d)) => Some(State::new(d.clone(), empty_companion())),
        Slot::Is(Held::State(s)) => Some(s.clone()),
        Slot::Is(Held::Doc(d)) => Some(d.state().clone()),
        _ => None,
    })
}

/// Runs `f` on a document. It is out of the table meanwhile, so `f` may read other handles and keep new ones; one that
/// asks for this document again is refused.
pub fn with_doc<T>(v: &Value, f: impl FnOnce(&mut DesignDocument) -> Result<T, SohError>) -> Result<T, SohError> {
    let mut doc = with(v, |held| match std::mem::replace(held, Slot::Lent) {
        Slot::Is(Held::Doc(d)) => Some(d),
        other => {
            *held = other;
            None
        }
    })?;
    let out = f(&mut doc);
    let h = match v {
        Value::Handle(h) => h.n,
        Value::Num(h) => *h,
        _ => 0.0,
    };
    TABLE.with_borrow_mut(|t| t[(h % PLACES as f64) as usize - 1].held = Slot::Is(Held::Doc(doc)));
    CHANGED.set(true);
    out
}

/// Lets a thing go. Its memory is free when nothing else holds it.
pub fn close(v: &Value) -> Result<(), SohError> {
    let gone = with(v, |held| match std::mem::replace(held, Slot::Free) {
        Slot::Is(h) => Some(h),
        _ => None,
    })?;
    CHANGED.set(true);
    CLOSED.set(true);
    // Out here, as freeing a document may take a while and must not hold the table.
    drop(gone);
    Ok(())
}

/// How many of each kind are kept, in the order of `Kind`: what a host logs, to see a leak.
pub fn count() -> [u32; 4] {
    TABLE.with_borrow(|t| {
        let mut n = [0; 4];
        for p in t {
            if let Slot::Is(h) = &p.held {
                n[h.kind() as usize] += 1;
            }
        }
        n
    })
}

/// A companion's number: it has none of its own, so it gets one the first time it is asked.
pub fn companion_rev(c: &Arc<Companion>) -> Rev {
    COMPANIONS.with_borrow_mut(|l| {
        // The Weak keeps the address from being used again, so an equal address is the same companion.
        if let Some((_, rev)) = l.iter().find(|(w, _)| std::ptr::eq(w.as_ptr(), Arc::as_ptr(c))) {
            return *rev;
        }
        l.retain(|(w, _)| w.strong_count() > 0);
        let rev = Rev::mint();
        l.push((Arc::downgrade(c), rev));
        rev
    })
}

/// A state as a label: equal for the same design and the same companion object in this instance, and for no others. Undo
/// gives a state's mark back.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Mark {
    pub design: Rev,
    pub companion: Rev,
}

impl Mark {
    pub fn of(s: &State) -> Mark {
        Mark { design: s.design().rev, companion: companion_rev(s.companion()) }
    }

    /// As it crosses: "12.34". Callers compare it and never read it.
    pub fn text(self) -> String {
        format!("{}.{}", self.design.0, self.companion.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{design::DesignType, new_design::new_design};

    fn said<T>(r: Result<T, SohError>) -> String {
        r.err().map_or("taken".to_owned(), |e| format!("{}: {}", e.kind, e.message))
    }

    #[test]
    fn a_handle_names_its_design_until_it_is_closed() {
        let d = || new_design(DesignType::Spacecraft, None).unwrap();
        let (a, b) = (d(), d());
        let (ha, hb) = (keep(a.clone()).unwrap(), keep(b.clone()).unwrap());
        assert!(Arc::ptr_eq(&design(&ha).unwrap(), &a) && Arc::ptr_eq(&design(&hb).unwrap(), &b));
        assert_eq!(Arc::strong_count(&a), 2);
        assert_eq!(close(&ha), Ok(()));
        assert_eq!(Arc::strong_count(&a), 1);
        let Value::Num(n) = ha else { panic!("not a number") };
        assert_eq!(said(design(&ha)), format!("ArgError: the design with handle {n} is closed"));
        assert_eq!(said(close(&ha)), format!("ArgError: the design with handle {n} is closed"));
        // The place is used again under another number: the old one is still closed.
        let hc = keep(d()).unwrap();
        assert!(hc != ha);
        assert_eq!(said(design(&ha)), format!("ArgError: the design with handle {n} is closed"));
        assert!(design(&hc).is_ok() && design(&hb).is_ok());
        for x in [0.0, -1.0, 65536.0, 9.0, n + 0.5, f64::NAN, 1e300] {
            assert_eq!(said(design(&Value::Num(x))), format!("ArgError: no design has the handle {x}"));
        }
        assert!(said(design(&Value::Null)).contains("named by its handle"));
    }
}
