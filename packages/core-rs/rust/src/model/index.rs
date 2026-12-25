// SPDX-License-Identifier: MIT
//! What a part list knows about its parts, handed on from list to list (data-layout.md, section 9): the live parts of
//! each type by place, and a change number for each kind of part. It holds numbers, never a part, so a list that is gone
//! is not kept alive by it. The box trees (Unit 2A) say which parts have a box that meets another one: a tree only
//! narrows the choice, and whoever asks runs the exact test on each part it gives.
//!
//! `runs` is the comparison behind it, and behind an undo step: where two lists differ, by their parts' numbers.

use crate::format::part_types::*;
use crate::format::parts::{Part, PartId, PartList, BIT_OMIT};
use crate::geometry::rasterise::fold_box;
use crate::geometry::rays::face_list_extents;
use crate::geometry::voids::VoidList;
use crate::rev::Rev;
use crate::vec3::{each, Bounds};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::ops::Range;
use std::sync::{Arc, OnceLock};

/// A quick hash for numbers that are already spread: `Rev`s, addresses, keys. Not for what a file or a caller gives.
#[derive(Default)]
pub struct Quick(u64);

impl Hasher for Quick {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, b: &[u8]) {
        b.iter().for_each(|x| self.write_u64(u64::from(*x)));
    }
    fn write_u64(&mut self, x: u64) {
        let h = (self.0.rotate_left(5) ^ x).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = h ^ h >> 32;
    }
    fn write_usize(&mut self, x: usize) {
        self.write_u64(x as u64);
    }
}

pub type QuickMap<K, V> = HashMap<K, V, BuildHasherDefault<Quick>>;

/// The places where list `b` differs from list `a`, as pairs of ranges in order. What lies between them is the same, by
/// key: a longest rising sequence of matches, so something that moved is in two pairs. A key that comes twice in `a` is
/// matched with its first place not yet taken.
pub fn runs<K: Copy + Eq + Hash>(a: &[K], b: &[K]) -> Vec<(Range<usize>, Range<usize>)> {
    let lo = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let hi = a[lo..].iter().rev().zip(b[lo..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (ha, hb) = (a.len() - hi, b.len() - hi);
    if lo == ha || lo == hb {
        // Nothing left on one side: all of the other is new, or gone.
        return if lo == ha && lo == hb { vec![] } else { vec![(lo..ha, lo..hb)] };
    }
    // Between the shared ends, each place of `b` with one of `a`: a key's first place, and from each place the next.
    let mut first: QuickMap<K, usize> = QuickMap::default();
    let mut next = vec![usize::MAX; ha - lo];
    for i in (0..ha - lo).rev() {
        if let Some(n) = first.insert(a[lo + i], i) {
            next[i] = n;
        }
    }
    let mut take = |k: &K| {
        let p = first.get_mut(k)?;
        let i = *p;
        if i == usize::MAX {
            return None;
        }
        *p = next[i];
        Some(lo + i)
    };
    let pairs: Vec<(usize, usize)> = (lo..hb).filter_map(|j| Some((take(&b[j])?, j))).collect();
    // The longest rising run of places in `a`: `best[n]` ends the one of length n + 1 that ends lowest.
    let (mut best, mut link): (Vec<usize>, Vec<usize>) = (vec![], vec![usize::MAX; pairs.len()]);
    for (k, p) in pairs.iter().enumerate() {
        let at = best.partition_point(|&q| pairs[q].0 < p.0);
        if at > 0 {
            link[k] = best[at - 1];
        }
        if at == best.len() {
            best.push(k);
        } else {
            best[at] = k;
        }
    }
    let mut kept = vec![(ha, hb)];
    let mut k = best.last().copied().unwrap_or(usize::MAX);
    while k != usize::MAX {
        kept.push(pairs[k]);
        k = link[k];
    }
    let (mut out, mut i, mut j) = (vec![], lo, lo);
    for &(ki, kj) in kept.iter().rev() {
        if ki > i || kj > j {
            out.push((i..ki, j..kj));
        }
        (i, j) = (ki + 1, kj + 1);
    }
    out
}

// ------------------------------------------------------------------ kinds of part

/// What a check can say it reads. Every part has one, by its type.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Kind {
    Hull,
    Room,
    Window,
    Door,
    Gear,
    Lift,
    Barrier,
    Void,
    Zone,
    Mesh,
    Path,
    Station,
    Crew,
    Turret,
    Light,
    Other,
}

pub const KINDS: usize = 16;

impl Kind {
    pub fn of(ty: u8) -> Kind {
        match ty {
            HULL => Kind::Hull,
            ROOM => Kind::Room,
            WINDOW => Kind::Window,
            DOOR => Kind::Door,
            LANDING_GEAR => Kind::Gear,
            LIFT => Kind::Lift,
            BARRIER => Kind::Barrier,
            ENVIRONMENT_VOID | HULL_VOID | ROOM_VOID => Kind::Void,
            BUILD_ZONE => Kind::Zone,
            MESH => Kind::Mesh,
            PATH_WALK | PATH_LADDER => Kind::Path,
            STATION_COMMAND..=CONSOLE_TRANSPORTER | STATION_DESIGNER => Kind::Station,
            TROOP_POST | BERTH_CAPT..=BERTH_TROOP | CITIZEN_POST | LIVESTOCK_POST | BERTH_NAME => Kind::Crew,
            TURRET => Kind::Turret,
            HEADLIGHT_LENS..=STROBE_LENS | LIGHT_BULB | LIGHT_LENS => Kind::Light,
            _ => Kind::Other,
        }
    }
}

/// The kinds a check reads, a bit each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Reads(u32);

impl Reads {
    pub const fn of(kinds: &[Kind]) -> Reads {
        let (mut bits, mut i) = (0, 0);
        while i < kinds.len() {
            bits |= 1 << kinds[i] as u32;
            i += 1;
        }
        Reads(bits)
    }
}

// ------------------------------------------------------------------ boxes

/// A box in f32, never smaller than what it was made round; everything when a number is NaN, so such a part is always
/// asked.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Box3 {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
}

impl Box3 {
    const NONE: Box3 = Box3 { lo: [f32::INFINITY; 3], hi: [f32::NEG_INFINITY; 3] };
    pub const EVERYTHING: Box3 = Box3 { lo: [f32::NEG_INFINITY; 3], hi: [f32::INFINITY; 3] };

    pub fn around(b: &Bounds) -> Box3 {
        if (0..3).any(|k| b.min[k].is_nan() || b.max[k].is_nan()) {
            return Box3::EVERYTHING;
        }
        let down = |x: f64| {
            let y = x as f32;
            if f64::from(y) > x { y.next_down() } else { y }
        };
        Box3 { lo: each(b.min, down), hi: each(b.max, |x| -down(-x)) }
    }

    /// Whether they meet, touching included.
    #[inline(always)]
    pub fn meets(&self, o: &Box3) -> bool {
        (0..3).all(|k| self.lo[k] <= o.hi[k] && self.hi[k] >= o.lo[k])
    }

    fn with(self, o: &Box3) -> Box3 {
        Box3 { lo: std::array::from_fn(|k| self.lo[k].min(o.lo[k])), hi: std::array::from_fn(|k| self.hi[k].max(o.hi[k])) }
    }
}

const LEAF: usize = 8;
/// The place of a box whose part is no longer there.
const GONE: u32 = u32::MAX;

/// Boxes in leaves of 8, sorted by x, then y, then z in tiles, and a box round every 8 above that.
struct Tree {
    boxes: Box<[Box3]>,
    levels: Box<[Box<[Box3]>]>,
}

/// Which numbers (places in a part list, or whatever its maker numbers) have a box that meets another. One may have
/// several boxes, or none.
#[derive(Clone)]
pub struct BoxTree {
    tree: Arc<Tree>,
    /// Whose each box is, or GONE.
    place: Arc<[u32]>,
    /// The boxes added since the tree was made.
    loose: Arc<[(Box3, u32)]>,
}

impl BoxTree {
    pub fn new(mut all: Vec<(Box3, u32)>) -> BoxTree {
        fn sort(v: &mut [(Box3, u32)], a: usize, tiles: usize) {
            let mid = |b: &Box3| b.lo[a].max(-f32::MAX) * 0.5 + b.hi[a].min(f32::MAX) * 0.5;
            v.sort_unstable_by(|x, y| mid(&x.0).total_cmp(&mid(&y.0)).then(x.1.cmp(&y.1)));
            if a < 2 && !v.is_empty() {
                let step = v.len().div_ceil(tiles).next_multiple_of(LEAF);
                v.chunks_mut(step).for_each(|c| sort(c, a + 1, tiles));
            }
        }
        let tiles = (1..).find(|t: &usize| t * t * t * LEAF >= all.len()).unwrap_or(1);
        sort(&mut all, 0, tiles);
        let boxes: Box<[Box3]> = all.iter().map(|x| x.0).collect();
        let mut levels: Vec<Box<[Box3]>> = vec![];
        loop {
            let below = levels.last().map_or(&boxes[..], |l| l);
            if below.len() <= LEAF {
                break;
            }
            let level = below.chunks(LEAF).map(|c| c.iter().fold(Box3::NONE, |a, b| a.with(b))).collect();
            levels.push(level);
        }
        BoxTree { place: all.iter().map(|x| x.1).collect(), tree: Arc::new(Tree { boxes, levels: levels.into() }), loose: Arc::from([]) }
    }

    /// The numbers with a box that meets this one, each once, ascending: in part order for places.
    pub fn meeting(&self, q: &Box3, out: &mut Vec<u32>) {
        fn go(t: &BoxTree, level: usize, r: Range<usize>, q: &Box3, out: &mut Vec<u32>) {
            let Some(l) = level.checked_sub(1) else {
                // A plain loop: `extend` with a filter is a call into another codegen unit for each leaf.
                for i in r {
                    if t.place[i] != GONE && t.tree.boxes[i].meets(q) {
                        out.push(t.place[i]);
                    }
                }
                return;
            };
            let below = if l == 0 { t.tree.boxes.len() } else { t.tree.levels[l - 1].len() };
            for i in r {
                if t.tree.levels[l][i].meets(q) {
                    go(t, l, i * LEAF..((i + 1) * LEAF).min(below), q, out);
                }
            }
        }
        out.clear();
        let top = self.tree.levels.last().map_or(self.tree.boxes.len(), |l| l.len());
        go(self, self.tree.levels.len(), 0..top, q, out);
        out.extend(self.loose.iter().filter(|x| x.0.meets(q)).map(|x| x.1));
        out.sort_unstable();
        out.dedup();
        #[cfg(feature = "harness")]
        self.check(q, out);
    }

    /// The harness asks every box too, and compares.
    #[cfg(feature = "harness")]
    fn check(&self, q: &Box3, out: &[u32]) {
        let boxes = self.tree.boxes.iter().zip(self.place.iter().copied()).filter(|x| x.1 != GONE);
        let mut all: Vec<u32> = boxes.chain(self.loose.iter().map(|x| (&x.0, x.1))).filter(|x| x.0.meets(q)).map(|x| x.1).collect();
        all.sort_unstable();
        all.dedup();
        assert!(all == out, "a box tree missed a box");
    }

    /// The tree for the next list. `new` has the boxes of the parts `moves` doesn't carry over.
    fn next(&self, moves: &Moves, new: Vec<(Box3, u32)>) -> BoxTree {
        let holds = |g: &u32| self.place.contains(g) || self.loose.iter().any(|x| x.1 == *g);
        if moves.same_places && new.is_empty() && !moves.gone.iter().any(holds) {
            return self.clone();
        }
        let place: Arc<[u32]> = self.place.iter().map(|&p| moves.of(p)).collect();
        let loose: Vec<_> = self.loose.iter().map(|x| (x.0, moves.of(x.1))).filter(|x| x.1 != GONE).chain(new).collect();
        let dead = place.iter().filter(|&&p| p == GONE).count();
        if loose.len() + dead > 64.max(place.len() / 8) {
            let kept = self.tree.boxes.iter().copied().zip(place.iter().copied()).filter(|x| x.1 != GONE);
            return BoxTree::new(kept.chain(loose).collect());
        }
        BoxTree { tree: self.tree.clone(), place, loose: loose.into() }
    }
}

/// Where each part of the list before is now.
struct Moves {
    to: Box<[u32]>,
    gone: Vec<u32>,
    same_places: bool,
}

impl Moves {
    fn new(runs: &[(Range<usize>, Range<usize>)], old: usize) -> Moves {
        let mut to = vec![GONE; old];
        let (mut i, mut j) = (0, 0);
        for (x, y) in runs.iter().cloned().chain([(old..old, 0..0)]) {
            while i < x.start {
                to[i] = j as u32;
                (i, j) = (i + 1, j + 1);
            }
            (i, j) = (x.end, y.end);
        }
        Moves { to: to.into(), gone: runs.iter().flat_map(|r| r.0.clone()).map(|i| i as u32).collect(), same_places: runs.iter().all(|r| r.0 == r.1) }
    }

    fn of(&self, p: u32) -> u32 {
        if p == GONE { GONE } else { self.to[p as usize] }
    }
}

/// An answer kept from list to list while no kind of part it reads changes. It names parts by id, never by place.
pub struct Kept<T> {
    newest: Rev,
    value: Arc<T>,
}

impl<T> Kept<T> {
    /// The answer for a list with this newest number, handed on when it is the same.
    fn hand_on(from: &OnceLock<Kept<T>>, newest: Rev) -> OnceLock<Kept<T>> {
        let to = OnceLock::new();
        if let Some(k) = from.get().filter(|k| k.newest == newest) {
            let _ = to.set(Kept { newest, value: k.value.clone() });
        }
        to
    }
}

/// The box of all corners of all a part's meshes, in every state; None for a part without any. A NaN makes it
/// everything.
fn part_box(p: &Part) -> Option<Box3> {
    let mut all: Option<Box3> = None;
    for m in p.meshes().filter(|m| m.corners_len() > 0) {
        let odd = || m.shape.pos.view().iter().flatten().any(|x| x.is_nan());
        let b = match face_list_extents(m) {
            Some(b) if !odd() => Box3::around(&b),
            _ => Box3::EVERYTHING,
        };
        all = Some(all.map_or(b, |a| a.with(&b)));
    }
    all
}

// ------------------------------------------------------------------ the index

#[derive(Clone, Copy, PartialEq)]
struct Row {
    rev: Rev,
    id: PartId,
    ty: u8,
    live: bool,
}

/// The live parts' places, type by type, in part order.
struct ByType {
    start: Box<[u32; 257]>,
    of: Box<[u32]>,
}

pub struct DesignIndex {
    rows: Box<[Row]>,
    /// Two parts share an id.
    twice: bool,
    changed: [Rev; KINDS],
    by_type: Arc<ByType>,
    /// Any live part, by its own box.
    parts: OnceLock<BoxTree>,
    /// The parts that can fold into a hull (geometry/rasterise.rs).
    folds: OnceLock<BoxTree>,
    /// The voids (geometry/voids.rs), with a tree of their own. (What is solid depends on the state: movement.rs has a tree
    /// a model.)
    voids: OnceLock<Kept<VoidList>>,
}

/// The kinds a void test reads of the voids themselves.
const VOID_KINDS: Reads = Reads::of(&[Kind::Void, Kind::Lift]);

/// The jigs and sketches, whose IsOmitted overrides always answer true (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.h:3855, 3953, 10465, 10564, 10668, 11456).
fn always_omitted(ty: u8) -> bool {
    matches!(ty, DOOR_JIG | WINDOW_JIG | SKETCH | LAUNCH_TUBE_JIG | CUTTING_JIG | DECAL_JIG)
}

/// IsOmitted(): the omit bit (BIT_Omit, OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:2491-2494), or always for a
/// jig or sketch.
pub fn is_omitted(p: &Part) -> bool {
    always_omitted(p.ty) || p.header.bits & BIT_OMIT != 0
}

fn newest(changed: &[Rev; KINDS], reads: Reads) -> Rev {
    (0..KINDS).filter(|k| reads.0 >> k & 1 == 1).map(|k| changed[k]).max().unwrap_or(Rev(0))
}

fn types(rows: &[Row]) -> Arc<ByType> {
    let mut start = Box::new([0u32; 257]);
    let live = || rows.iter().enumerate().filter(|(_, r)| r.live);
    live().for_each(|(_, r)| start[r.ty as usize + 1] += 1);
    for t in 0..256 {
        start[t + 1] += start[t];
    }
    let (mut at, mut of) = (*start, vec![0; start[256] as usize]);
    for (i, r) in live() {
        of[at[r.ty as usize] as usize] = i as u32;
        at[r.ty as usize] += 1;
    }
    Arc::new(ByType { start, of: of.into() })
}

impl DesignIndex {
    /// The index of a list, from that of a list it came from when there is one.
    pub(crate) fn new(items: &[Arc<Part>], base: Option<&DesignIndex>) -> DesignIndex {
        let mut rows: Box<[Row]> = items.iter().map(|p| Row { rev: p.rev, id: p.id, ty: p.ty, live: !is_omitted(p) }).collect();
        let mut seen = vec![0u64; 1024];
        let mut twice = false;
        for r in &rows {
            let (word, bit) = (r.id.0 as usize / 64, 1 << (r.id.0 % 64));
            twice |= seen[word] & bit != 0;
            seen[word] |= bit;
        }
        // The part that counts is the last of its id, in every place that part has.
        if twice {
            let last: HashMap<PartId, Rev> = rows.iter().map(|r| (r.id, r.rev)).collect();
            rows.iter_mut().for_each(|r| r.live &= last[&r.id] == r.rev);
        }
        // With a doubled id, which parts count can change far from the edit: nothing is handed on.
        let Some(b) = base.filter(|b| !b.twice && !twice) else {
            let (parts, folds, voids) = Default::default();
            return DesignIndex { by_type: types(&rows), rows, twice, changed: [Rev::mint(); KINDS], parts, folds, voids };
        };
        let revs = |rows: &[Row]| rows.iter().map(|r| r.rev).collect::<Vec<_>>();
        let runs = runs(&revs(&b.rows), &revs(&rows));
        let mut changed = b.changed;
        if !runs.is_empty() {
            let now = Rev::mint();
            for (gone, new) in &runs {
                b.rows[gone.clone()].iter().chain(&rows[new.clone()]).for_each(|r| changed[Kind::of(r.ty) as usize] = now);
            }
        }
        let same_types = runs.iter().all(|(gone, new)| gone == new && gone.clone().all(|i| (b.rows[i].ty, b.rows[i].live) == (rows[i].ty, rows[i].live)));
        let moves = Moves::new(&runs, b.rows.len());
        let hand_on = |from: &OnceLock<BoxTree>, of: &dyn Fn(u32) -> Option<Box3>| {
            let to = OnceLock::new();
            if let Some(t) = from.get() {
                let new = runs.iter().flat_map(|r| r.1.clone()).filter_map(|i| Some((of(i as u32)?, i as u32))).collect();
                let _ = to.set(t.next(&moves, new));
            }
            to
        };
        let parts = hand_on(&b.parts, &|i| rows[i as usize].live.then(|| part_box(&items[i as usize])).flatten());
        let folds = hand_on(&b.folds, &|i| fold_box(&items[i as usize]));
        let voids = Kept::hand_on(&b.voids, newest(&changed, VOID_KINDS));
        DesignIndex { by_type: if same_types { b.by_type.clone() } else { types(&rows) }, rows, twice, changed, parts, folds, voids }
    }

    /// The live parts of a type, by place, in part order.
    pub fn of_type(&self, ty: u8) -> &[u32] {
        let t = &self.by_type;
        &t.of[t.start[ty as usize] as usize..t.start[ty as usize + 1] as usize]
    }

    /// A number that is equal for two lists of one history only when no part of these kinds differs between them, nor
    /// their order.
    pub fn newest(&self, reads: Reads) -> Rev {
        newest(&self.changed, reads)
    }

    /// Whether the part at a place is the last with its id, omitted or not.
    fn is_held(&self, place: u32, parts: &PartList) -> bool {
        !self.twice || parts.get(place as usize).is_some_and(|p| parts.held(p.id).is_some_and(|q| q.rev == p.rev))
    }

    /// Any live part, by the box of all its corners in every state. `parts` is the list this index is of, as for the
    /// others. A part without corners is never given.
    pub fn parts(&self, parts: &PartList) -> &BoxTree {
        self.parts.get_or_init(|| {
            let live = parts.iter().enumerate().filter(|(i, _)| self.rows[*i].live);
            BoxTree::new(live.filter_map(|(i, p)| Some((part_box(p)?, i as u32))).collect())
        })
    }

    /// The parts that can fold into a hull, by the box of the vertices the fold tests.
    pub fn folds(&self, parts: &PartList) -> &BoxTree {
        self.folds.get_or_init(|| {
            let held = parts.iter().enumerate().filter(|(i, _)| self.is_held(*i as u32, parts));
            BoxTree::new(held.filter_map(|(i, p)| Some((fold_box(p)?, i as u32))).collect())
        })
    }

    /// The voids that count, in part order.
    pub fn voids(&self, make: impl FnOnce() -> VoidList) -> &Arc<VoidList> {
        &self.voids.get_or_init(|| Kept { newest: self.newest(VOID_KINDS), value: Arc::new(make()) }).value
    }


    /// Whether the part at a place counts: it isn't omitted, and is the last with its id.
    pub fn is_live(&self, place: u32) -> bool {
        self.rows[place as usize].live
    }

    /// Whether two parts share an id.
    pub fn has_doubles(&self) -> bool {
        self.twice
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::parts::tests::part;
    use crate::format::parts::{read_part, PartList};
    use crate::format::binary::Reader;

    /// `a` with the runs put in is `b`, by keys, and the runs are in order and apart.
    fn holds(a: &[u32], b: &[u32]) -> Vec<(Range<usize>, Range<usize>)> {
        let runs = runs(a, b);
        let (mut i, mut out) = (0, vec![]);
        for (x, y) in &runs {
            assert!(x.start >= i && x.len() + y.len() > 0, "{a:?} {b:?}: {runs:?}");
            out.extend_from_slice(&a[i..x.start]);
            assert_eq!(out.len(), y.start);
            out.extend_from_slice(&b[y.clone()]);
            i = x.end;
        }
        out.extend_from_slice(&a[i..]);
        assert_eq!(out, b);
        runs
    }

    #[test]
    fn what_differs_between_two_lists_is_found_and_no_more() {
        assert_eq!(holds(&[1, 2, 3], &[1, 2, 3]), []);
        assert_eq!(holds(&[], &[]), []);
        assert_eq!(holds(&[1, 2, 3], &[1, 9, 3]), [(1..2, 1..2)]);
        assert_eq!(holds(&[1, 2, 3], &[1, 3]), [(1..2, 1..1)]);
        assert_eq!(holds(&[1, 3], &[1, 2, 3, 4]), [(1..1, 1..2), (2..2, 3..4)]);
        // One that moved past the others is in two runs, not they.
        assert_eq!(holds(&[1, 2, 3, 4, 5], &[2, 3, 4, 5, 1]), [(0..1, 0..0), (5..5, 4..5)]);
        assert_eq!(holds(&[1, 1, 2], &[1, 2, 1]).len(), 2);
        // Every pair of short lists over three keys.
        let lists: Vec<Vec<u32>> = (0..4u32).flat_map(|n| (0..3u32.pow(n)).map(move |mut x| (0..n).map(|_| { let k = x % 3; x /= 3; k }).collect())).collect();
        lists.iter().for_each(|a| lists.iter().for_each(|b| { holds(a, b); }));
    }

    fn made(id: u16, ty: u8, bits: u8) -> Arc<Part> {
        let mut p = read_part(&mut Reader::new(&part(ty, 0x11, &[0; 90])), PartId(id), ty).unwrap();
        p.header.bits = bits;
        Arc::new(p)
    }

    #[test]
    fn the_live_parts_of_a_type_are_those_the_game_would_keep() {
        let twice = made(5, 4, 0);
        let l = PartList::new([made(1, 4, 0), made(2, 4, 4), made(3, 2, 0), made(5, 4, 0), twice.clone(), made(6, 1, 1), twice].into());
        let i = l.index();
        // Omitted parts, jigs, and the earlier of two parts with one id don't count; one part in two places does twice.
        assert_eq!((i.of_type(4), i.of_type(2), i.of_type(1), i.of_type(9)), (&[0, 4, 6][..], &[][..], &[5][..], &[][..]));
        assert!(i.has_doubles() && i.is_live(0) && !i.is_live(1) && !i.is_live(3));
    }

    #[test]
    fn an_edit_moves_the_numbers_of_the_kinds_it_touches_alone() {
        const HULLS: Reads = Reads::of(&[Kind::Hull]);
        const DOORS: Reads = Reads::of(&[Kind::Door, Kind::Gear]);
        let l = PartList::new([made(1, 4, 0), made(2, 1, 0), made(3, 72, 0), made(4, 4, 0)].into());
        let n = |l: &PartList, r: Reads| l.index().newest(r);
        // A list nobody asks passes on what it was given.
        let moved = l.with_replaced(&[(1, made(2, 1, 0))]);
        assert!(n(&l, HULLS) == l.index().newest(HULLS));
        let after = l.with_replaced(&[(1, made(2, 1, 0))]).with_replaced(&[(2, made(3, 72, 0))]);
        assert!(n(&after, HULLS) == n(&l, HULLS) && n(&after, DOORS) == n(&l, DOORS));
        assert!(n(&after, Reads::of(&[Kind::Mesh])) > n(&l, Reads::of(&[Kind::Mesh])) && n(&after, Reads::of(&[Kind::Hull, Kind::Void])) > n(&l, HULLS));
        // `moved` was made before the list had an index, so it starts from nothing.
        assert!(n(&moved, HULLS) != n(&l, HULLS));
        // Two hulls that change places are a change of hulls; a new type leaves the old kind and joins the new.
        let swapped = l.after([3, 1, 2, 0].map(|i| l.get(i).unwrap().clone()).into());
        assert!(n(&swapped, HULLS) > n(&l, HULLS) && n(&swapped, Reads::of(&[Kind::Mesh])) == n(&l, Reads::of(&[Kind::Mesh])));
        assert_eq!(swapped.index().of_type(4), [0, 3]);
        let door = l.with_replaced(&[(0, made(1, 6, 0))]);
        assert!(n(&door, HULLS) == n(&door, DOORS) && n(&door, DOORS) > n(&l, DOORS));
        assert_eq!((door.index().of_type(4), door.index().of_type(6)), (&[3][..], &[0][..]));
        // Hidden by the omit bit: the places change though the type doesn't.
        assert_eq!(l.with_replaced(&[(0, made(1, 4, 4))]).index().of_type(4), [3]);
    }

    #[test]
    fn every_kind_has_the_types_the_layout_names() {
        let of = |k: Kind| (0..=255u8).filter(|t| Kind::of(*t) == k).collect::<Vec<_>>();
        assert_eq!(of(Kind::Void), [40, 71, 72]);
        assert_eq!(of(Kind::Station), [&(20..=39).collect::<Vec<_>>()[..], &[86]].concat());
        assert_eq!(of(Kind::Crew), [42, 46, 47, 48, 49, 50, 83, 84, 88]);
        assert_eq!(of(Kind::Light), [53, 54, 55, 56, 63, 87]);
        assert_eq!((of(Kind::Path), of(Kind::Zone), of(Kind::Barrier)), (vec![73, 74], vec![89], vec![77]));
    }
}
