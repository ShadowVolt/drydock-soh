// SPDX-License-Identifier: MIT
//! The fewest joints and legs that serve one room: Drydock's own choice, apart from the
//! game's rule for how people walk, which comes in through `Ground`. No parts and no design here, points alone.
//!
//! Prior art: a connected dominating set (Guha and Khuller): every spot sees a joint, and the joints are one network. With a few
//! tens of candidates every set of one and of two is tried first, which beats the greedy choice; larger rooms are linked by the
//! shortest chains and then covered greedily. Pitfall: fewest legs alone sends people round, so sets are compared by their trips.

use super::walker::RUN_FROM_FT;
use crate::format::errors::SohError;
use crate::vec3::{add_scaled, clamp, distance, dot, sub, Vec3};
use std::cmp::Ordering;
use std::collections::HashMap;

/// What a place on the floor sees of a joint.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sees {
    No,
    /// In sight, but over a drop: someone here would head for it and fall.
    AcrossDrop,
    Walks,
}

/// The game's rules, as the planner asks them.
pub trait Ground {
    /// Whether people can walk a leg, both ways.
    fn leg(&mut self, a: &Vec3, b: &Vec3) -> Result<bool, SohError>;
    /// Whether someone at a joint can walk straight to spot `spot` and arrive there.
    fn serves(&mut self, joint: &Vec3, spot: usize) -> Result<bool, SohError>;
    fn sees(&mut self, floor: &Vec3, joint: &Vec3) -> Result<Sees, SohError>;
}

#[derive(Clone, Default)]
pub struct Ask {
    /// Joints that can't move, and the legs laid by hand between them.
    pub fixed: Vec<Vec3>,
    pub laid: Vec<[u32; 2]>,
    /// Seats, berths and the like, each of which has to be served.
    pub spots: Vec<Vec3>,
    /// Places people stand on, spread over the floor. The spots are looked from too: crew there go to the nearest joint in sight.
    pub floor: Vec<Vec3>,
    /// Where another joint may go, the best kind first.
    pub candidates: Vec<Vec3>,
}

#[derive(Clone, Default, Debug)]
pub struct Plan {
    /// The fixed joints first, as asked.
    pub joints: Vec<Vec3>,
    /// The new legs; those laid by hand are left out.
    pub legs: Vec<[u32; 2]>,
    /// Spots no joint serves.
    pub unserved: Vec<usize>,
    /// Two fixed joints no way in the room joins, one pair for each part of the room left apart.
    pub apart: Vec<[u32; 2]>,
}

/// A joint this near another one is reached with it.
const APART_FT: f64 = super::walker::REACHED_FT;
/// Legs for each joint, at most: past the ones that join the room, each has to save people a joint.
const LEGS_PER_JOINT: usize = 2;
/// Sets of two compared by their trips; the rest are told apart by their candidates' order.
const MOST_PAIRS: usize = 200;
/// Joints added only so that people anywhere on the floor see one.
const MOST_FOR_FLOOR: usize = 8;
/// Past this many joints no leg is added to save another.
const MOST_WEIGHED: usize = 48;

/// How good a set is, less being better: joints on a trip, legs walked and not run, right angles (negated), length.
type Score = [f64; 4];

fn better(a: &Score, b: &Score) -> bool {
    for (x, y) in a.iter().zip(b) {
        match x.total_cmp(y) {
            _ if (x - y).abs() < 1e-9 => {}
            o => return o == Ordering::Less,
        }
    }
    false
}

struct Planner<'g, G: Ground> {
    g: &'g mut G,
    ask: &'g Ask,
    /// The fixed joints, then the candidates.
    at: Vec<Vec3>,
    legs: HashMap<(u32, u32), bool>,
    serves: HashMap<(u32, u32), bool>,
}

fn root(parent: &mut [u32], mut x: u32) -> u32 {
    while parent[x as usize] != x {
        parent[x as usize] = parent[parent[x as usize] as usize];
        x = parent[x as usize];
    }
    x
}

impl<G: Ground> Planner<'_, G> {
    fn leg(&mut self, a: u32, b: u32) -> Result<bool, SohError> {
        let key = (a.min(b), a.max(b));
        if let Some(x) = self.legs.get(&key) {
            return Ok(*x);
        }
        let x = a != b && self.g.leg(&self.at[key.0 as usize], &self.at[key.1 as usize])?;
        self.legs.insert(key, x);
        Ok(x)
    }

    fn serves(&mut self, joint: u32, spot: usize) -> Result<bool, SohError> {
        let key = (joint, spot as u32);
        if let Some(x) = self.serves.get(&key) {
            return Ok(*x);
        }
        let x = self.g.serves(&self.at[joint as usize], spot)?;
        self.serves.insert(key, x);
        Ok(x)
    }

    fn fixed(&self) -> u32 {
        self.ask.fixed.len() as u32
    }

    /// Which joints of a set are one network, each by the place of the first in it.
    fn networks(&mut self, set: &[u32]) -> Result<Vec<u32>, SohError> {
        let mut parent: Vec<u32> = (0..set.len() as u32).collect();
        for [a, b] in &self.ask.laid {
            let (a, b) = (root(&mut parent, *a), root(&mut parent, *b));
            parent[a.max(b) as usize] = a.min(b);
        }
        for i in 0..set.len() {
            for j in 0..i {
                let (a, b) = (root(&mut parent, i as u32), root(&mut parent, j as u32));
                if a != b && self.leg(set[i], set[j])? {
                    parent[a.max(b) as usize] = a.min(b);
                }
            }
        }
        Ok((0..set.len() as u32).map(|i| root(&mut parent, i)).collect())
    }

    fn unserved(&mut self, set: &[u32]) -> Result<Vec<usize>, SohError> {
        let mut out = vec![];
        'spot: for s in 0..self.ask.spots.len() {
            for j in set {
                if self.serves(*j, s)? {
                    continue 'spot;
                }
            }
            out.push(s);
        }
        Ok(out)
    }

    /// Whether a set does as well as asked: no more networks than `networks`, and no spot unserved but those.
    fn does(&mut self, set: &[u32], networks: usize, unserved: &[usize]) -> Result<bool, SohError> {
        if self.unserved(set)?.iter().any(|s| !unserved.contains(s)) {
            return Ok(false);
        }
        let of = self.networks(set)?;
        Ok(of.iter().enumerate().filter(|(i, n)| *i as u32 == **n).count() <= networks.max(1))
    }

    /// The legs of a set, and how good they are. First a tree that joins what can be joined, from the joint that sees the
    /// most; then legs that save the most joints on trips, while there may be more. No leg passes by another joint: a second
    /// path along a line of joints isn't known to work in the game.
    fn legs_of(&mut self, set: &[u32]) -> Result<(Vec<[u32; 2]>, Score), SohError> {
        let n = set.len();
        let at: Vec<Vec3> = set.iter().map(|i| self.at[*i as usize]).collect();
        let mut may = vec![vec![false; n]; n];
        for i in 0..n {
            for j in 0..i {
                let yes = self.leg(set[i], set[j])? && !(0..n).any(|k| k != i && k != j && passes(&at[i], &at[j], &at[k]));
                (may[i][j], may[j][i]) = (yes, yes);
            }
        }
        let mut joined = vec![vec![false; n]; n];
        for [a, b] in &self.ask.laid {
            (joined[*a as usize][*b as usize], joined[*b as usize][*a as usize]) = (true, true);
        }
        let mut legs: Vec<[u32; 2]> = vec![];
        let mut order: Vec<usize> = (0..n).collect();
        let seen = |i: usize| may[i].iter().filter(|x| **x).count();
        order.sort_by_key(|i| std::cmp::Reverse(seen(*i)));
        let mut reached = vec![false; n];
        for first in order {
            if reached[first] {
                continue;
            }
            reached[first] = true;
            let mut layer = vec![first];
            while !layer.is_empty() {
                // By hand first: what is joined already needs no leg.
                let mut next = vec![];
                let mut i = 0;
                while i < layer.len() {
                    for j in 0..n {
                        if joined[layer[i]][j] && !reached[j] {
                            reached[j] = true;
                            layer.push(j);
                        }
                    }
                    i += 1;
                }
                for j in 0..n {
                    if reached[j] {
                        continue;
                    }
                    let near = layer.iter().copied().filter(|i| may[*i][j]).min_by(|a, b| self.worth(&at, *a, j).total_cmp(&self.worth(&at, *b, j)));
                    if let Some(i) = near {
                        next.push((i, j));
                    }
                }
                for (i, j) in &next {
                    reached[*j] = true;
                    (joined[*i][*j], joined[*j][*i]) = (true, true);
                    legs.push([*i as u32, *j as u32]);
                }
                layer = next.into_iter().map(|x| x.1).collect();
            }
        }
        // Trips end at the fixed joints and at the spots' own.
        let mut ends: Vec<f64> = (0..n).map(|i| f64::from(u8::from(set[i] < self.fixed()))).collect();
        for s in 0..self.ask.spots.len() {
            let mut near: Option<(f64, usize)> = None;
            for i in 0..n {
                if self.serves(set[i], s)? {
                    let far = distance(&at[i], &self.ask.spots[s]);
                    if near.is_none_or(|x| far < x.0) {
                        near = Some((far, i));
                    }
                }
            }
            if let Some((_, i)) = near {
                ends[i] += 1.0;
            }
        }
        let mut hops = hops(&joined);
        while n <= MOST_WEIGHED && legs.len() < LEGS_PER_JOINT * n {
            let mut best: Option<(f64, f64, usize, usize)> = None;
            for i in 0..n {
                for j in (0..i).filter(|j| may[i][*j] && !joined[i][*j] && hops[i][*j].is_finite()) {
                    let mut saves = 0.0;
                    for a in (0..n).filter(|a| ends[*a] > 0.0) {
                        for b in (0..a).filter(|b| ends[*b] > 0.0) {
                            let by = (hops[a][i] + 1.0 + hops[j][b]).min(hops[a][j] + 1.0 + hops[i][b]);
                            saves += ends[a] * ends[b] * (hops[a][b] - by).max(0.0);
                        }
                    }
                    let far = distance(&at[i], &at[j]);
                    if saves > 0.0 && best.is_none_or(|b| saves > b.0 || saves == b.0 && far < b.1) {
                        best = Some((saves, far, i, j));
                    }
                }
            }
            let Some((_, _, i, j)) = best else { break };
            (joined[i][j], joined[j][i]) = (true, true);
            legs.push([j as u32, i as u32]);
            hops = self::hops(&joined);
        }
        let (mut trips, mut joints) = (0.0, 0.0);
        for a in 0..n {
            for b in (0..a).filter(|b| hops[a][*b].is_finite()) {
                trips += ends[a] * ends[b];
                joints += ends[a] * ends[b] * hops[a][b];
            }
        }
        let way = |l: &[u32; 2]| sub(&at[l[1] as usize], &at[l[0] as usize]);
        let mut square = 0.0;
        for (i, a) in legs.iter().enumerate() {
            for b in legs[..i].iter().filter(|b| b.iter().any(|x| a.contains(x))) {
                square += f64::from(u8::from(is_square(&way(a), &way(b))));
            }
        }
        let long: Vec<f64> = legs.iter().map(|l| distance(&at[l[0] as usize], &at[l[1] as usize])).collect();
        let short = long.iter().filter(|l| **l < RUN_FROM_FT).count() as f64;
        Ok((legs, [if trips > 0.0 { joints / trips } else { 0.0 }, short, -square, long.iter().sum()]))
    }

    /// Which of two joints another had better hang on: one a run away before one a walk away, then the nearer.
    fn worth(&self, at: &[Vec3], i: usize, j: usize) -> f64 {
        let far = distance(&at[i], &at[j]);
        if far < RUN_FROM_FT { far + 1e6 } else { far }
    }

    /// The best of some sets of new joints.
    fn best_of(&mut self, base: &[u32], sets: impl IntoIterator<Item = Vec<u32>>) -> Result<Option<Vec<u32>>, SohError> {
        let mut best: Option<(Score, Vec<u32>)> = None;
        for add in sets {
            let set = [base, &add].concat();
            let score = self.legs_of(&set)?.1;
            if best.as_ref().is_none_or(|b| better(&score, &b.0)) {
                best = Some((score, set));
            }
        }
        Ok(best.map(|b| b.1))
    }

    /// The shortest chain of candidates from a network of the set to a goal, the goal's own joint left out when it is in the set.
    fn chain(&mut self, set: &[u32], from: &[u32], is_goal: &mut dyn FnMut(&mut Self, u32) -> Result<bool, SohError>) -> Result<Option<Vec<u32>>, SohError> {
        let all: Vec<u32> = (self.fixed()..self.at.len() as u32).filter(|c| !set.contains(c)).collect();
        let mut came: HashMap<u32, Option<u32>> = HashMap::new();
        let mut layer = from.to_vec();
        while !layer.is_empty() {
            let mut next = vec![];
            for c in all.iter().copied() {
                if came.contains_key(&c) {
                    continue;
                }
                for j in &layer {
                    if self.leg(*j, c)? {
                        came.insert(c, all.contains(j).then_some(*j));
                        next.push(c);
                        break;
                    }
                }
            }
            for c in &next {
                if is_goal(self, *c)? {
                    let (mut out, mut at) = (vec![*c], *c);
                    while let Some(Some(b)) = came.get(&at) {
                        out.push(*b);
                        at = *b;
                    }
                    return Ok(Some(out));
                }
            }
            layer = next;
        }
        Ok(None)
    }

    /// Links the networks and serves the spots by the shortest chains, then drops what isn't needed.
    fn grown(&mut self) -> Result<Vec<u32>, SohError> {
        let mut set: Vec<u32> = (0..self.fixed()).collect();
        if set.is_empty() {
            // With no way in there is nothing to join: the candidate that serves the most.
            let mut best = (0, 0);
            for c in 0..self.at.len() as u32 {
                let mut n = 0;
                for s in 0..self.ask.spots.len() {
                    n += usize::from(self.serves(c, s)?);
                }
                if n > best.0 {
                    best = (n, c);
                }
            }
            if best.0 == 0 {
                return Ok(set);
            }
            set.push(best.1);
        }
        // From each network in turn to any other.
        let mut done: Vec<u32> = vec![];
        loop {
            let of = self.networks(&set)?;
            let Some(net) = of.iter().copied().find(|n| !done.contains(n)) else { break };
            let (mine, others): (Vec<usize>, Vec<usize>) = (0..set.len()).partition(|i| of[*i] == net);
            let (mine, others): (Vec<u32>, Vec<u32>) = (mine.iter().map(|i| set[*i]).collect(), others.iter().map(|i| set[*i]).collect());
            let mut meets = |p: &mut Self, c: u32| {
                for o in &others {
                    if p.leg(c, *o)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            };
            match if others.is_empty() { None } else { self.chain(&set, &mine, &mut meets)? } {
                Some(more) => set.extend(more),
                None => done.push(net),
            }
        }
        for s in self.unserved(&set)? {
            // One added for an earlier spot may serve this one too.
            if !self.unserved(&set)?.contains(&s) {
                continue;
            }
            let all = set.clone();
            if let Some(more) = self.chain(&set, &all, &mut |p, c| p.serves(c, s))? {
                set.extend(more);
            }
        }
        self.pruned(set)
    }

    fn pruned(&mut self, mut set: Vec<u32>) -> Result<Vec<u32>, SohError> {
        let of = self.networks(&set)?;
        let networks = of.iter().enumerate().filter(|(i, n)| *i as u32 == **n).count();
        let unserved = self.unserved(&set)?;
        let mut i = set.len();
        while i > self.fixed() as usize && set.len() > 1 {
            i -= 1;
            let mut less = set.clone();
            less.remove(i);
            if self.does(&less, networks, &unserved)? {
                set = less;
            }
        }
        // Each one slid to where trips are better, with the same work done.
        for i in self.fixed() as usize..set.len() {
            let mut best = self.legs_of(&set)?.1;
            for c in self.fixed()..self.at.len() as u32 {
                let mut other = set.clone();
                other[i] = c;
                if set.contains(&c) || !self.does(&other, networks, &unserved)? {
                    continue;
                }
                let score = self.legs_of(&other)?.1;
                if better(&score, &best) {
                    (best, set) = (score, other);
                }
            }
        }
        Ok(set)
    }

    /// Joints so that the nearest one in sight from every place on the floor is one people can walk to.
    fn for_floor(&mut self, set: &mut Vec<u32>) -> Result<(), SohError> {
        let ask = self.ask;
        let floor: Vec<Vec3> = ask.spots.iter().chain(&ask.floor).copied().collect();
        // A spot weighs as much as the two places a joint has to be worth.
        let weight = |i: usize| if i < ask.spots.len() { 2 } else { 1 };
        let mut now: Vec<(f64, bool)> = vec![(f64::INFINITY, false); floor.len()];
        let mut seen: HashMap<(u32, usize), Sees> = HashMap::new();
        let mut look = |p: &mut Self, j: u32, i: usize| -> Result<Sees, SohError> {
            if let Some(x) = seen.get(&(j, i)) {
                return Ok(*x);
            }
            let x = p.g.sees(&floor[i], &p.at[j as usize])?;
            seen.insert((j, i), x);
            Ok(x)
        };
        for j in set.iter() {
            for (i, f) in floor.iter().enumerate() {
                let far = distance(f, &self.at[*j as usize]);
                if far < now[i].0 {
                    match look(self, *j, i)? {
                        Sees::No => {}
                        x => now[i] = (far, x == Sees::Walks),
                    }
                }
            }
        }
        for _ in 0..MOST_FOR_FLOOR {
            if now.iter().all(|x| x.1) {
                break;
            }
            let mut best: Option<(i64, u32, Vec<(f64, bool)>)> = None;
            for c in self.fixed()..self.at.len() as u32 {
                let mut then = now.clone();
                let mut gain = 0;
                for (i, f) in floor.iter().enumerate() {
                    let far = distance(f, &self.at[c as usize]);
                    if far < now[i].0 && !set.contains(&c) {
                        match look(self, c, i)? {
                            Sees::No => {}
                            x => {
                                then[i] = (far, x == Sees::Walks);
                                gain += weight(i) * (i64::from(then[i].1) - i64::from(now[i].1));
                            }
                        }
                    }
                }
                // One place alone, behind a chair, isn't worth a joint.
                if gain < 2 || best.as_ref().is_some_and(|b| gain <= b.0) {
                    continue;
                }
                let mut joins = false;
                for j in set.iter() {
                    joins = joins || self.leg(*j, c)?;
                }
                if joins {
                    best = Some((gain, c, then));
                }
            }
            let Some((_, c, then)) = best else { break };
            set.push(c);
            now = then;
        }
        Ok(())
    }
}

/// Whether a leg goes by a joint so near that people walk through it.
fn passes(a: &Vec3, b: &Vec3, k: &Vec3) -> bool {
    let (way, off) = (sub(b, a), sub(k, a));
    let long = dot(&way, &way);
    let t = if long > 0.0 { clamp(dot(&off, &way) / long, 0.0, 1.0) } else { 0.0 };
    t > 0.0 && t < 1.0 && distance(k, &add_scaled(a, &way, t)) < APART_FT / 2.0
}

/// Whether two directions are square to each other, within 5 degrees.
pub fn is_square(a: &Vec3, b: &Vec3) -> bool {
    dot(a, b).abs() < 0.0872 * (dot(a, a) * dot(b, b)).sqrt()
}

/// How many legs between each two joints; infinite where there is no way.
fn hops(joined: &[Vec<bool>]) -> Vec<Vec<f64>> {
    let n = joined.len();
    (0..n)
        .map(|from| {
            let mut far = vec![f64::INFINITY; n];
            far[from] = 0.0;
            let mut line = vec![from];
            let mut i = 0;
            while i < line.len() {
                let a = line[i];
                for b in 0..n {
                    if joined[a][b] && far[b].is_infinite() {
                        far[b] = far[a] + 1.0;
                        line.push(b);
                    }
                }
                i += 1;
            }
            far
        })
        .collect()
}

/// Plans a room.
pub fn plan(g: &mut impl Ground, ask: &Ask) -> Result<Plan, SohError> {
    let mut at = ask.fixed.clone();
    for c in &ask.candidates {
        if at.iter().all(|p| distance(p, c) >= APART_FT) {
            at.push(*c);
        }
    }
    let fixed: Vec<u32> = (0..ask.fixed.len() as u32).collect();
    let mut p = Planner { g, ask, at, legs: HashMap::new(), serves: HashMap::new() };
    let mut set = if p.does(&fixed, 1, &[])? {
        fixed.clone()
    } else {
        let more: Vec<u32> = (p.fixed()..p.at.len() as u32).collect();
        // What each does by itself: the networks of the fixed joints it meets, and the spots left that it serves.
        let of = p.networks(&fixed)?;
        let nets: Vec<u32> = of.iter().enumerate().filter(|(i, n)| *i as u32 == **n).map(|x| *x.1).collect();
        let left = p.unserved(&fixed)?;
        let mut does: Vec<(Vec<bool>, Vec<bool>)> = vec![];
        for c in &more {
            let mut meets = vec![false; nets.len()];
            for (j, net) in fixed.iter().zip(&of) {
                let k = nets.iter().position(|n| n == net).unwrap_or(0);
                meets[k] = meets[k] || p.leg(*c, *j)?;
            }
            let serves = left.iter().map(|s| p.serves(*c, *s)).collect::<Result<_, _>>()?;
            does.push((meets, serves));
        }
        let whole = |l: &[bool]| l.iter().all(|x| *x);
        let ones: Vec<Vec<u32>> = more.iter().zip(&does).filter(|(_, d)| whole(&d.0) && whole(&d.1)).map(|(c, _)| vec![*c]).collect();
        let mut twos = vec![];
        if ones.is_empty() {
            'pairs: for i in 0..more.len() {
                for j in 0..i {
                    let both = |a: &[bool], b: &[bool]| a.iter().zip(b).all(|(x, y)| *x || *y);
                    if !both(&does[i].0, &does[j].0) || !both(&does[i].1, &does[j].1) {
                        continue;
                    }
                    let share = does[i].0.iter().zip(&does[j].0).any(|(x, y)| *x && *y);
                    if share || p.leg(more[i], more[j])? {
                        twos.push(vec![more[j], more[i]]);
                        if twos.len() >= MOST_PAIRS {
                            break 'pairs;
                        }
                    }
                }
            }
        }
        match p.best_of(&fixed, if ones.is_empty() { twos } else { ones })? {
            Some(set) => set,
            None => p.grown()?,
        }
    };
    // A room nobody can get into, with nothing in it, needs no paths.
    if !set.is_empty() {
        p.for_floor(&mut set)?;
    }
    let mut legs = p.legs_of(&set)?.0;
    if legs.is_empty() && set.len() == 1 && p.fixed() == 0 {
        // A joint is a path's end: a room by itself gets one leg, the longest there is.
        let mut far: Vec<u32> = (0..p.at.len() as u32).filter(|c| *c != set[0]).collect();
        let from = p.at[set[0] as usize];
        far.sort_by(|a, b| distance(&from, &p.at[*b as usize]).total_cmp(&distance(&from, &p.at[*a as usize])));
        for c in far {
            if p.leg(set[0], c)? {
                set.push(c);
                legs.push([0, 1]);
                break;
            }
        }
    }
    let of = p.networks(&set)?;
    let apart = (1..ask.fixed.len()).filter(|i| of[*i] == *i as u32).map(|i| [0, i as u32]).collect();
    let unserved = p.unserved(&set)?;
    Ok(Plan { joints: set.iter().map(|i| p.at[*i as usize]).collect(), legs, unserved, apart })
}

/// Whether legs that are there still do: each can be walked, every fixed joint is joined as `plan` found it could be, and every
/// spot `plan` serves is served.
pub fn still_passes(g: &mut impl Ground, ask: &Ask, joints: &[Vec3], legs: &[[u32; 2]], plan: &Plan) -> Result<bool, SohError> {
    for l in legs {
        if !g.leg(&joints[l[0] as usize], &joints[l[1] as usize])? {
            return Ok(false);
        }
    }
    let mut parent: Vec<u32> = (0..joints.len() as u32).collect();
    for [a, b] in legs.iter().chain(&ask.laid) {
        let (a, b) = (root(&mut parent, *a), root(&mut parent, *b));
        parent[a.max(b) as usize] = a.min(b);
    }
    let networks = (0..joints.len() as u32).filter(|i| root(&mut parent, *i) == *i).count();
    if networks > plan.apart.len() + 1 {
        return Ok(false);
    }
    for s in (0..ask.spots.len()).filter(|s| !plan.unserved.contains(s)) {
        let mut served = false;
        for j in joints {
            served = served || g.serves(j, s)?;
        }
        if !served {
            return Ok(false);
        }
    }
    Ok(true)
}
