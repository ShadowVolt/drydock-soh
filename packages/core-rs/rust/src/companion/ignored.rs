// SPDX-License-Identifier: MIT
//! Which checks the user ignores on this ship (top-level `ignored`): a whole kind of finding, or one place of it.
//!
//! - In the file: `"ignored": [{ "check": "door-leaf-hits", "weight": "shows" }, { "check": "room-uncovered", "parts": [12], "weight": "breaks" }]`.
//!   Without `parts` it is the kind; with them, the place about these parts, `count` of them where one check finds several (1 when left out).
//! - A place is known by its check and its parts, never by where it is or by its words: those change with every edit beside it.
//! - A mark holds for findings no worse than when it was made, and never for what stops the ship. A place's holds for as many findings as
//!   there were: with one more, nobody can tell which is the new one, so all of them show.
//! - What can't be used is kept as it was. checks/causes.rs parts what is ignored from what is shown; nobody else decides it.

use super::given::{id_list, ids, is_id, list, num, obj, one_of, rest, str_value, word, Out};
use super::types::{Companion, Extra};
use crate::checks::problem::Weight;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Clone, PartialEq, Debug)]
pub struct IgnoreMark {
    /// The finding's id.
    pub check: String,
    /// The parts of the place, each once in order, none for a finding about no part; None for the whole kind.
    pub parts: Option<Vec<PartId>>,
    /// How many findings a place's mark is for.
    pub count: u32,
    /// The worst it holds for; never `Stops`.
    pub weight: Weight,
    /// Keys this version doesn't know, kept on write.
    pub extra: Extra,
}

const WEIGHTS: [(&str, Weight); 3] = [("breaks", Weight::Breaks), ("shows", Weight::Shows), ("detail", Weight::Detail)];

impl IgnoreMark {
    /// Whether both are about the same thing.
    pub fn same(&self, o: &IgnoreMark) -> bool {
        self.check == o.check && self.parts == o.parts
    }

    /// Whether it holds for a finding of this weight.
    pub fn holds(&self, w: Weight) -> bool {
        w != Weight::Stops && w.order() >= self.weight.order()
    }
}

/// The parts as a mark has them.
pub fn place_parts(parts: &[PartId]) -> Vec<PartId> {
    let mut out = parts.to_vec();
    out.sort_unstable();
    out.dedup();
    out
}

/// A mark as the file or a caller has it.
pub(super) fn read_mark(v: &Value) -> Option<IgnoreMark> {
    let m = obj(v)?;
    let check = match m.get("check") {
        Some(Value::Str(s)) if is_id(s) => s.clone(),
        _ => return None,
    };
    let parts = if m.get("parts").is_some() { Some(place_parts(&ids(m.get("parts"))?)) } else { None };
    let count = match m.get("count") {
        None => 1,
        n => num(n).filter(|n| n.fract() == 0.0 && (1.0..=f64::from(u32::MAX)).contains(n))? as u32,
    };
    Some(IgnoreMark { check, parts, count, weight: one_of(m.get("weight"), &WEIGHTS)?, extra: rest(m, &["check", "parts", "count", "weight"]) })
}

pub(super) fn write_mark(m: &IgnoreMark) -> Value {
    Out::over(&m.extra)
        .put("check", str_value(&m.check))
        .maybe("parts", m.parts.as_deref().map(id_list))
        .maybe("count", (m.count > 1).then(|| Value::Num(f64::from(m.count))))
        .put("weight", word(m.weight, &WEIGHTS))
        .done()
}

/// `ignored` as read: what can be used, what can't as it was, the whole when it isn't a list, and a warning for each.
#[derive(Default)]
pub(super) struct Read {
    pub marks: Option<Arc<Vec<IgnoreMark>>>,
    pub unused: Option<Vec<Value>>,
    pub value: Option<Value>,
    pub warnings: Vec<String>,
}

pub(super) fn read(v: &Value) -> Read {
    let Some(l) = list(Some(v)) else {
        return Read { value: Some(v.clone()), warnings: vec!["Left out the ignored checks: they aren't a list.".to_owned()], ..Read::default() };
    };
    let (mut marks, mut unused, mut warnings) = (vec![], vec![], vec![]);
    for (i, v) in l.iter().enumerate() {
        match read_mark(v) {
            Some(m) => marks.push(m),
            None => {
                warnings.push(format!("Left out ignored check {}: it needs the check's id and its weight, breaks, shows or detail.", i + 1));
                unused.push(v.clone());
            }
        }
    }
    Read { marks: some(marks), unused: (!unused.is_empty()).then_some(unused), value: None, warnings }
}

fn some(marks: Vec<IgnoreMark>) -> Option<Arc<Vec<IgnoreMark>>> {
    (!marks.is_empty()).then(|| Arc::new(marks))
}

/// setIgnored on `c`: what these marks are about ignored or not, or `c` itself when it is so already.
pub fn apply_set_ignored(c: &Arc<Companion>, marks: &[IgnoreMark], on: bool) -> Result<Arc<Companion>, SohError> {
    if c.unused.as_deref().is_some_and(|u| u.ignored_value.is_some()) {
        return Err(SohError::new("can't change what is ignored: this ship's ignored checks were saved in a way this version of Drydock can't read. Nothing was changed."));
    }
    let was: &[IgnoreMark] = c.ignored.as_ref().map_or(&[], |l| l);
    let mut next = was.to_vec();
    for m in marks {
        if !on {
            next.retain(|x| !x.same(m));
            continue;
        }
        if m.parts.is_none() {
            // The kind has these places in it now; bringing it back brings them back too.
            next.retain(|x| x.parts.is_none() || x.check != m.check || !m.holds(x.weight));
        }
        match next.iter_mut().find(|x| x.same(m)) {
            Some(x) => {
                x.count = m.count;
                if x.holds(m.weight) {
                    continue;
                }
                x.weight = m.weight;
            }
            None => next.push(m.clone()),
        }
    }
    Ok(if next == was { c.clone() } else { Arc::new(Companion { ignored: some(next), ..(**c).clone() }) })
}

/// The companion without the marks on places about any of these parts, which are gone: their numbers are given again.
pub fn drop_ignored(c: &Arc<Companion>, gone: &HashSet<PartId>) -> Arc<Companion> {
    let names = |m: &IgnoreMark| m.parts.iter().flatten().any(|id| gone.contains(id));
    let Some(l) = c.ignored.as_ref().filter(|l| l.iter().any(names)) else { return c.clone() };
    Arc::new(Companion { ignored: some(l.iter().filter(|m| !names(m)).cloned().collect()), ..(**c).clone() })
}

/// The same for the parts `d` doesn't have: a record given back to a ship that changed meanwhile.
pub fn drop_ignored_missing(c: &Arc<Companion>, d: &Design) -> Arc<Companion> {
    let gone = c.ignored.iter().flat_map(|l| l.iter()).flat_map(|m| m.parts.iter().flatten()).copied().filter(|id| d.parts.held(*id).is_none()).collect();
    drop_ignored(c, &gone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::empty_companion;
    use crate::companion::index::{read_companion, write_companion, ReadCompanionO};

    fn of(text: &str) -> Arc<Companion> {
        read_companion(text, &ReadCompanionO::default()).companion
    }
    fn mark(check: &str, parts: Option<&[u16]>, weight: Weight) -> IgnoreMark {
        IgnoreMark { check: check.into(), parts: parts.map(|l| l.iter().map(|id| PartId(*id)).collect()), count: 1, weight, extra: None }
    }

    /// What a newer version or a damaged file has comes back from a save; none writes nothing.
    #[test]
    fn ignored_checks_are_kept_through_a_save() {
        let c = of(r#"{ "drydock": 1, "ignored": [{ "check": "door-leaf-hits", "weight": "shows", "why": "meant" }, { "check": "a-newer-check", "parts": [9, 3, 9], "count": 2, "weight": "breaks" }, 7, { "check": "no-helm", "weight": "stops" }] }"#);
        let l = c.ignored.as_ref().unwrap();
        assert!(l.len() == 2 && l[0].parts.is_none() && l[1].parts == mark("", Some(&[3, 9]), Weight::Shows).parts && l[1].count == 2);
        let c = apply_set_ignored(&c, &[mark("no-paths", Some(&[]), Weight::Breaks)], true).unwrap();
        let again = of(&write_companion(&c, None));
        assert_eq!(again.ignored, c.ignored);
        assert_eq!(again.unused.as_ref().unwrap().ignored.as_ref().unwrap().len(), 2);
        assert!(again.ignored.as_ref().unwrap()[0].extra.is_some());

        let odd = of(r#"{ "drydock": 1, "ignored": { "x": 1 } }"#);
        assert!(apply_set_ignored(&odd, &[mark("no-paths", None, Weight::Breaks)], true).is_err());
        assert!(write_companion(&odd, None).contains("\"ignored\": {"));

        let one = apply_set_ignored(&empty_companion(), &[mark("no-paths", None, Weight::Breaks)], true).unwrap();
        let none = apply_set_ignored(&one, &[mark("no-paths", None, Weight::Detail)], false).unwrap();
        assert_eq!(write_companion(&none, None), write_companion(&empty_companion(), None));
        assert!(!write_companion(&none, None).contains("ignored"));
    }

    /// The kind takes its places with it, so bringing it back brings them all; the same again is no edit; a worse one widens the mark.
    #[test]
    fn a_kind_takes_in_its_places() {
        let set = |c: &Arc<Companion>, m: IgnoreMark, on: bool| apply_set_ignored(c, &[m], on).unwrap();
        let c = set(&empty_companion(), mark("door-low", Some(&[4]), Weight::Shows), true);
        let c = set(&c, mark("room-uncovered", Some(&[4, 5]), Weight::Breaks), true);
        let c = set(&c, mark("door-low", None, Weight::Shows), true);
        assert_eq!(c.ignored.as_ref().unwrap().len(), 2);
        assert!(Arc::ptr_eq(&c, &set(&c, mark("door-low", None, Weight::Detail), true)));
        let worse = set(&c, mark("door-low", None, Weight::Breaks), true);
        assert!(worse.ignored.as_ref().unwrap().iter().any(|m| m.check == "door-low" && m.weight == Weight::Breaks));
        let back = set(&c, mark("door-low", None, Weight::Shows), false);
        assert_eq!(**back.ignored.as_ref().unwrap(), [mark("room-uncovered", Some(&[4, 5]), Weight::Breaks)]);
        // A deleted part takes the marks that name it along; the kind stays.
        let left = drop_ignored(&c, &HashSet::from([PartId(5)]));
        assert_eq!(**left.ignored.as_ref().unwrap(), [mark("door-low", None, Weight::Shows)]);
        assert!(Arc::ptr_eq(&c, &drop_ignored(&c, &HashSet::from([PartId(6)]))));
    }
}
