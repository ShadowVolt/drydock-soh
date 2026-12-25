// SPDX-License-Identifier: MIT
//! Problem identity and the difference between two checks (checks/delta.ts), so an edit can report which problems it added and
//! which it resolved.

use crate::checks::problem::Problem;
use crate::format::parts::PartId;
use crate::js::jsmath::hypot3;
use crate::js::jsnum::js_round;
use crate::js::json::{stringify, string_value};
use crate::vec3::Vec3;
use crate::wire::Value;
use std::collections::HashMap;
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// What changed between two checks: problems only in the later one, only in the earlier one, and how many are in both.
#[derive(Clone)]
pub struct CheckDelta {
    pub added: Vec<Problem>,
    pub resolved: Vec<Problem>,
    pub unchanged: f64,
}

/// How far apart, in feet, a problem's points may be in two checks and it still be the same problem, when its key changed: 0.01 ft, the
/// key's own rounding step, so a nudge that crosses a rounding boundary pairs again, while a 0.1 ft move stays a resolved problem and a
/// new one.
pub const NUDGE_FT: f64 = 0.01;

fn sorted_parts(p: &Problem) -> Vec<PartId> {
    let mut parts = p.parts.clone();
    parts.sort();
    parts
}

/// A problem's identity across edits: its id, its part ids in order and its points rounded to 0.01 ft (kept in the order the check gave
/// them). A 0.001 ft nudge keeps the key unless it crosses a rounding boundary (x.xx5), and check_delta pairs those again by distance; a
/// 0.1 ft move changes it.
pub fn problem_key(p: &Problem) -> String {
    // + 0 turns -0 into 0
    let cent = |n: &f64| Value::Num(js_round(n * 100.0) / 100.0 + 0.0);
    let parts = sorted_parts(p).iter().map(|id| Value::Num(f64::from(id.0))).collect();
    let points = p.points.as_ref().map_or(Value::Null, |l| Value::List(l.iter().map(|v| Value::List(v.iter().map(cent).collect())).collect()));
    let id: Vec<u16> = p.id.encode_utf16().collect();
    stringify(&Value::List(vec![string_value(&id), Value::List(parts), points]), None)
}

/// Every point of `a` within NUDGE_FT of a point of `b`, one each, in whatever order.
fn near_points(a: &[Vec3], b: &[Vec3]) -> bool {
    let mut used = vec![false; b.len()];
    a.len() == b.len()
        && a.iter().all(|p| {
            let j = b.iter().enumerate().position(|(k, q)| !used[k] && hypot3(p[0] - q[0], p[1] - q[1], p[2] - q[2]) <= NUDGE_FT);
            j.map(|j| used[j] = true).is_some()
        })
}

/// Whether two problems of the same id and parts are the same one, its points nudged: each within NUDGE_FT (see near_points).
fn nudged(a: &Problem, b: &Problem) -> bool {
    match (&a.points, &b.points) {
        (Some(a), Some(b)) => near_points(a, b),
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// What a later check added and resolved compared with an earlier one. Problems with the same key are counted, not merged: two before and
/// one after is one resolved and one unchanged. Then each problem left over in the later check is paired with the first one left in the
/// earlier that is the same problem nudged (the same id and parts, each point within NUDGE_FT), and those count as unchanged too.
pub fn check_delta(before: &[Problem], after: &[Problem]) -> CheckDelta {
    // Of each key, how many the earlier check has left to match, and how many matched; both lists keep their own order.
    let mut open: HashMap<String, (usize, usize)> = HashMap::new();
    let keys: Vec<String> = before.iter().map(problem_key).collect();
    keys.iter().for_each(|k| open.entry(k.clone()).or_default().0 += 1);
    let mut unchanged = 0.0;
    let mut left = vec![];
    for p in after {
        match open.get_mut(&problem_key(p)).filter(|n| n.0 > 0) {
            Some(n) => {
                *n = (n.0 - 1, n.1 + 1);
                unchanged += 1.0;
            }
            None => left.push(p),
        }
    }
    let mut gone = vec![];
    for (p, k) in before.iter().zip(&keys) {
        match open.get_mut(k).filter(|n| n.1 > 0) {
            Some(n) => n.1 -= 1,
            None => gone.push(p),
        }
    }
    // The second pass: nudged problems whose key changed.
    let mut paired = vec![false; gone.len()];
    let mut alike: HashMap<(&str, Vec<PartId>), Vec<usize>> = HashMap::new();
    gone.iter().enumerate().for_each(|(k, q)| alike.entry((&q.id, sorted_parts(q))).or_default().push(k));
    let mut added = vec![];
    for p in left {
        match alike.get(&(&p.id[..], sorted_parts(p))).and_then(|l| l.iter().copied().find(|k| !paired[*k] && nudged(gone[*k], p))) {
            Some(j) => {
                paired[j] = true;
                unchanged += 1.0;
            }
            None => added.push(p.clone()),
        }
    }
    let resolved = gone.into_iter().zip(paired).filter(|(_, paired)| !paired).map(|(p, _)| p.clone()).collect();
    CheckDelta { added, resolved, unchanged }
}
