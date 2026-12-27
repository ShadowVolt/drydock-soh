// SPDX-License-Identifier: MIT
//! The join check: what an edit left wrong where its parts meet others (geometry/joins/ finds it). Told to Claude after each change, and of the whole ship by its `check`.
//! It is no check of the app's list: nothing here goes into `CheckResult`.
//!
//! **Quick.** After an edit only the pairs with a part that changed its shape are looked at, and of those none whose two parts moved together. The faults of two parts are kept
//! by the change numbers of their shapes (`Kept`, kept.rs), so what was there before the edit is a lookup, and paint changes nothing. A ship of 45,000 triangles mustn't make
//! an edit feel slow: one question looks at so much and no more (`WORK`), and says how many pairs are left. The same question again goes on from there, so whoever asks has the
//! clock (packages/tools/src/join-words.ts).
//!
//! **Once.** A fault and its image across the ship, on linked copies or mirrored twins that an edit changed together, are one fault with `also` for the others.

use crate::checks::kept::{Kept, Subject, ALWAYS};
use crate::companion::{LinkGroup, Rec};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::joins::drawn::{face_of, hiders_of, hiders_print, Drawn};
use crate::geometry::joins::faults::{faults_between, seen_outside, JoinFault, JoinFaultKind};
use crate::geometry::joins::solid::{solids_of, Solid, Solids};
use crate::geometry::walls::{in_box, point_tri_distance, Skin};
use crate::js::jsnum::js_round;
use crate::mesh::Mesh;
use crate::model::edit::State;
use crate::model::index::{is_omitted, Box3, BoxTree, Kind, Reads};
use crate::model::mat4::{apply_point, identity, invert_affine, multiply, Mat4};
use crate::model::transform::reversed;
use crate::rev::Rev;
use crate::vec3::{cross, distance, dot, length, mirror_x, sub, Bounds, Vec3};
use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// A fault this near to where one was is that one, and a part's twin is this near to its mirror image.
const NEAR_FT: f64 = 0.5;
/// Two places that differ by rounding alone.
const SAME_FT: f64 = 0.002;
/// The faces this near a fault's place are those it is of.
const AT_FT: f64 = 0.01;
/// How much one question looks at before it leaves the rest, in triangles: of two parts, those of the one with fewer, as the other's are found by its tree.
const WORK: usize = 20_000;

/// A fault as it is told.
#[derive(Clone, Debug)]
pub struct JoinTold {
    pub fault: JoinFault,
    /// The same fault elsewhere: on the other side of the ship, or at a linked copy. Its two parts there, and the place.
    pub also: Vec<JoinAlso>,
}

#[derive(Clone, Debug)]
pub struct JoinAlso {
    pub part: PartId,
    pub of: PartId,
    pub at: Vec3,
}

/// What the join check has to say.
#[derive(Clone, Debug, Default)]
pub struct JoinsTold {
    /// After an edit, the faults that weren't there before; else all of them. The largest first.
    pub added: Vec<JoinTold>,
    /// How many of those there before the edit are gone, and how many are still there, of the pairs the edit had a part in. 0 for a whole ship.
    pub resolved: u32,
    pub known: u32,
    /// Pairs of parts not looked at yet: nothing here says anything of them. The same question again goes on with them.
    pub left: u32,
    /// Parts whose joins aren't looked at at all, as they aren't closed: the Hull parts of a whole ship, those an edit opened, or of two asked for
    /// each that isn't a closed Hull part or isn't drawn.
    pub skipped: Vec<PartId>,
}

/// The faults of a ship's joins that can be seen from outside, between parts that are drawn. With `before`, those that the change from it to `now` made: a fault that only
/// moved with its two parts, or one no larger than one that was there, within 0.5 ft of it, isn't new. Nothing for a change that moved no solid's surface. `only`: of these two parts alone.
pub fn joins_told(now: &State, before: Option<&State>, only: Option<[PartId; 2]>) -> Result<JoinsTold, SohError> {
    look(now, before, only, WORK)
}

fn look(now: &State, before: Option<&State>, only: Option<[PartId; 2]>, work: usize) -> Result<JoinsTold, SohError> {
    let hulls = |s: &State| s.design().parts.index().newest(Reads::of(&[Kind::Hull]));
    if before.is_some_and(|b| hulls(b) == hulls(now)) {
        return Ok(JoinsTold::default());
    }
    let ship = Ship::of(now)?;
    let was = before.map(Ship::of).transpose()?;
    let mut looks = match (&was, only) {
        (Some(w), _) => after_edit(w, &ship, now.design()),
        (None, Some([a, b])) => vec![Look { was: None, now: ship.two((a.min(b), a.max(b))) }],
        (None, None) => ship.meeting(|_| true).into_iter().map(|ids| Look { was: None, now: ship.two(ids) }).collect(),
    };
    looks.retain(|l| l.sides().next().is_some());
    let skipped = match (&was, only) {
        (Some(w), _) => ship.open.iter().copied().filter(|id| w.solid(*id).is_some()).collect(),
        (None, Some(two)) => two.into_iter().filter(|id| ship.solid(*id).is_none()).collect(),
        (None, None) => ship.open.clone(),
    };
    // The parts there before come first: a fault at a part made anew may be the one its forerunner had.
    looks.sort_by_key(|l| (l.was.is_none(), l.sides().map(effort).sum::<usize>()));
    let (mut spent, mut left) = (0, 0);
    let (mut old, mut new) = (vec![], vec![]);
    for l in &looks {
        let sides = [(was.as_ref(), &l.was), (Some(&ship), &l.now)].map(|(s, two)| s.zip(two.as_ref()));
        if spent >= work && !sides.iter().flatten().all(|(s, two)| s.is_known(two)) {
            left += 1;
            continue;
        }
        for (side, all) in sides.into_iter().zip([&mut old, &mut new]) {
            if let Some((s, two)) = side {
                s.faults(two, all, &mut spent)?;
            }
        }
    }
    let (known, added) = {
        let there = Places::of(&old);
        new.iter().partition::<Vec<&JoinFault>, _>(|f| there.any(f, was_there))
    };
    let gone = {
        let there = Places::of(&new);
        old.iter().filter(|o| !there.any(o, |f, o| was_there(o, f))).collect()
    };
    let resolved = was.as_ref().map_or(0, |w| once(gone, w).len() as u32);
    Ok(JoinsTold { added: once(added, &ship), resolved, known: once(known, &ship).len() as u32, left, skipped })
}

// ------------------------------------------------------------------ which pairs

/// A ship's solids, and its linked copies.
struct Ship<'a> {
    on: &'a State,
    drawn: Drawn<'a>,
    /// The closed Hull parts that are drawn.
    solids: Vec<Solid>,
    by_id: HashMap<PartId, usize>,
    /// Those that are drawn and not closed.
    open: Vec<PartId>,
    links: Arc<Rec<LinkGroup>>,
    hiders: OnceCell<Vec<Skin>>,
    /// The number of `hiders`.
    among: u64,
}

/// Two parts by their numbers, the lower one first.
type Ids = (PartId, PartId);

/// Two parts to look at, as they were and as they are; None where they don't meet.
struct Look<'a> {
    was: Option<[&'a Solid; 2]>,
    now: Option<[&'a Solid; 2]>,
}

impl<'a> Look<'a> {
    fn sides(&self) -> impl Iterator<Item = &[&'a Solid; 2]> {
        self.was.iter().chain(&self.now)
    }
}

impl<'a> Ship<'a> {
    fn of(on: &'a State) -> Result<Ship<'a>, SohError> {
        let drawn = Drawn::of(on.design());
        let (solids, open): (Vec<Solid>, Vec<Solid>) = solids_of(on, Solids::Hulls)?.into_iter().filter(|s| drawn.any(&s.mesh)).partition(|s| s.closed);
        let by_id = solids.iter().enumerate().map(|(i, s)| (s.part, i)).collect();
        Ok(Ship { on, drawn, solids, by_id, open: open.iter().map(|s| s.part).collect(), links: on.companion().links.clone(), hiders: OnceCell::new(), among: hiders_print(on) })
    }

    fn is_known(&self, two: &[&Solid; 2]) -> bool {
        let pair = Pair::of(two);
        KEPT.get(pair, ALWAYS).is_some_and(|f| f.is_empty() || SEEN.get((pair, self.among), ALWAYS).is_some())
    }

    /// Adds the faults of two parts that can be seen, and to `spent` what it took to find them.
    fn faults(&self, two: &[&Solid; 2], out: &mut Vec<JoinFault>, spent: &mut usize) -> Result<(), SohError> {
        let pair = Pair::of(two);
        let all = KEPT.get_or(pair, ALWAYS, || {
            *spent += effort(two);
            Ok(faults_between(two[0], two[1]).into())
        })?;
        if all.is_empty() {
            return Ok(());
        }
        let seen = SEEN.get_or((pair, self.among), ALWAYS, || {
            let hiders = self.hiders.get_or_init(|| hiders_of(self.on));
            *spent += all.len() * (50 + hiders.len() / 4);
            Ok(all.iter().map(|f| two.iter().all(|s| self.shows(s, &f.at)) && seen_outside(f, hiders)).collect())
        })?;
        out.extend(all.iter().zip(seen.iter()).filter(|x| *x.1).map(|x| x.0.clone()));
        Ok(())
    }

    /// Whether a part's faces at a place on it are drawn, or one of them.
    fn shows(&self, s: &Solid, at: &Vec3) -> bool {
        let (mut some, mut shown) = (false, false);
        s.near(Bounds { min: *at, max: *at }, AT_FT, |i| {
            let [a, b, c] = s.tri(i);
            if !shown && point_tri_distance(at, &a, &b, &c) <= AT_FT {
                some = true;
                shown = self.drawn.face(&s.mesh, face_of(&s.mesh, i));
            }
        });
        shown || !some
    }

    fn solid(&self, id: PartId) -> Option<&Solid> {
        self.solids.get(*self.by_id.get(&id)?)
    }

    fn two(&self, (a, b): Ids) -> Option<[&Solid; 2]> {
        Some([self.solid(a)?, self.solid(b)?])
    }

    /// The pairs whose boxes meet, with one of the parts asked for in each.
    fn meeting(&self, asked: impl Fn(PartId) -> bool) -> BTreeSet<Ids> {
        let tree = BoxTree::new((0..).zip(&self.solids).map(|(i, s)| (Box3::around(&s.box_), i)).collect());
        let (mut out, mut near) = (BTreeSet::new(), vec![]);
        for s in self.solids.iter().filter(|s| asked(s.part)) {
            near.clear();
            tree.meeting(&Box3::around(&s.box_), &mut near);
            let others = near.iter().filter_map(|i| self.solids.get(*i as usize)).map(|o| o.part).filter(|o| *o != s.part);
            out.extend(others.map(|o| (s.part.min(o), s.part.max(o))));
        }
        out
    }

    /// Whether part `b` lies where part `a` has its image across the ship's middle; a part across the middle may be its own.
    fn mirrored(&self, a: PartId, b: PartId) -> bool {
        self.two((a, b)).is_some_and(|[a, b]| {
            let (lo, hi) = (mirror_x(&a.box_.max), mirror_x(&a.box_.min));
            let image = Bounds { min: [lo[0], a.box_.min[1], a.box_.min[2]], max: [hi[0], a.box_.max[1], a.box_.max[2]] };
            (0..3).all(|k| (image.min[k] - b.box_.min[k]).abs() <= NEAR_FT && (image.max[k] - b.box_.max[k]).abs() <= NEAR_FT)
        })
    }

    /// What takes part `a` to its linked copy `b`; None for two that aren't linked.
    fn copied(&self, a: PartId, b: PartId) -> Option<Mat4> {
        let group = self.links.values().find(|g| a != b && g.parts.iter().any(|p| p.id == a))?;
        let at = |id: PartId| group.parts.iter().find(|p| p.id == id).map(|p| p.matrix);
        Some(multiply(&at(b)?, &invert_affine(&at(a)?).ok()?))
    }
}

/// The pairs an edit may have made or mended something at.
fn after_edit<'a>(was: &'a Ship<'_>, ship: &'a Ship<'_>, now: &Design) -> Vec<Look<'a>> {
    let mut changed: HashSet<PartId> = ship.solids.iter().map(|s| s.part).filter(|id| was.solid(*id).is_none()).collect();
    // How each part that changed was moved, when it was moved whole.
    let mut moved: HashMap<PartId, Mat4> = HashMap::new();
    for s in &was.solids {
        let is = ship.solid(s.part);
        if is.is_some_and(|n| n.mesh.shape.rev == s.mesh.shape.rev) {
            continue;
        }
        changed.insert(s.part);
        if let Some(m) = is.and_then(|n| motion(&s.mesh, &n.mesh)) {
            moved.insert(s.part, m);
        }
    }
    let moved_by = |id: PartId| if changed.contains(&id) { moved.get(&id).copied() } else { Some(identity()) };
    let together = |[a, b]: [&Solid; 2]| {
        let (Some(m), Some(n)) = (moved_by(a.part), moved_by(b.part)) else { return false };
        corners(&a.box_).chain(corners(&b.box_)).all(|p| distance(&apply_point(&m, &p), &apply_point(&n, &p)) < SAME_FT)
    };
    // In the ship still, but no solid anymore (it has a hole now, say): what was wrong there isn't mended, only out of sight.
    let lost = |id: PartId| ship.solid(id).is_none() && now.parts.held(id).is_some_and(|p| !is_omitted(p));
    let (before, after) = (was.meeting(|id| changed.contains(&id)), ship.meeting(|id| changed.contains(&id)));
    let look = |ids: &Ids| {
        let l = Look { was: before.get(ids).and_then(|x| was.two(*x)), now: after.get(ids).and_then(|x| ship.two(*x)) };
        let as_it_was = l.was.is_some_and(together);
        (!as_it_was && !lost(ids.0) && !lost(ids.1)).then_some(l)
    };
    before.union(&after).filter_map(look).collect()
}

fn corners(b: &Bounds) -> impl Iterator<Item = Vec3> {
    let b = *b;
    (0..8).map(move |i| std::array::from_fn(|k| if i >> k & 1 == 0 { b.min[k] } else { b.max[k] }))
}

/// How an edit moved, turned, scaled or mirrored a part as a whole; None when it did more to its shape than that.
fn motion(was: &Mesh, now: &Mesh) -> Option<Mat4> {
    let (p, q) = (was.shape.pos.view(), now.shape.pos.view());
    if was.shape.topo != now.shape.topo || p.iter().len() != q.iter().len() {
        return None;
    }
    // Four corners far apart, and where they went; then every other one must have gone along.
    let a = *p.iter().next()?;
    let farthest = |off: &dyn Fn(&Vec3) -> f64| (0u32..).zip(p.iter()).map(|(i, x)| (i, off(x))).max_by(|x, y| x.1.total_cmp(&y.1)).map(|x| x.0);
    let b = farthest(&|x| distance(x, &a))?;
    let along = sub(p.at(b), &a);
    let c = farthest(&|x| length(&cross(&along, &sub(x, &a))))?;
    let square = cross(&along, &sub(p.at(c), &a));
    let d = farthest(&|x| dot(&square, &sub(x, &a)).abs())?;
    let frame = |at: &dyn Fn(u32) -> Vec3| -> Mat4 {
        let o = at(0);
        let [x, y, z] = [b, c, d].map(|i| sub(&at(i), &o));
        [x[0], y[0], z[0], o[0], x[1], y[1], z[1], o[1], x[2], y[2], z[2], o[2], 0.0, 0.0, 0.0, 1.0]
    };
    let back = invert_affine(&frame(&|i| *p.at(i))).ok()?;
    // A mirror turns each triangle's corners round as well.
    [|i| i, reversed].into_iter().find_map(|to: fn(u32) -> u32| {
        let m = multiply(&frame(&|i| *q.at(to(i))), &back);
        (0u32..).zip(p.iter()).all(|(i, x)| distance(&apply_point(&m, x), q.at(to(i))) < SAME_FT).then_some(m)
    })
}

// ------------------------------------------------------------------ their faults, kept

/// Two parts by their shapes, and by their numbers, which a fault names: two parts may share a shape.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Pair {
    shapes: (Rev, Rev),
    ids: Ids,
}

impl Pair {
    fn of([a, b]: &[&Solid; 2]) -> Pair {
        Pair { shapes: (a.mesh.shape.rev, b.mesh.shape.rev), ids: (a.part, b.part) }
    }
}

impl Subject for Pair {
    /// The one made last: an edit leaves it behind sooner than the other.
    fn rev(&self) -> Rev {
        self.shapes.0.max(self.shapes.1)
    }
}

static KEPT: Kept<Arc<[JoinFault]>, Pair> = Kept::new(8192);

/// Which of them can be seen, among all that may hide them (drawn.rs `hiders_print`).
static SEEN: Kept<Arc<[bool]>, (Pair, u64)> = Kept::new(8192);

impl Subject for (Pair, u64) {
    fn rev(&self) -> Rev {
        self.0.rev()
    }
}

/// What it takes to look at two parts, as `WORK` counts it. Never 0.
fn effort(two: &[&Solid; 2]) -> usize {
    two.iter().map(|s| s.mesh.corners_len() / 3).min().unwrap_or(0) + 50
}

// ------------------------------------------------------------------ the same fault

/// Whether `a` is no larger than `b`, or not by much.
fn no_larger(a: &JoinFault, b: &JoinFault) -> bool {
    a.size_ft.iter().zip(&b.size_ft).all(|(a, b)| *a <= b * 1.25 + 0.25)
}

/// Whether `now` is what is left of a fault there was. Between the same two parts it may have shrunk; elsewhere (a part was made anew under another number) it must be as it was.
fn was_there(old: &JoinFault, now: &JoinFault) -> bool {
    let ids = |f: &JoinFault| (f.part.min(f.of), f.part.max(f.of));
    let place = if ids(old) == ids(now) { in_box(old.box_, &now.at, Some(NEAR_FT)) } else { distance(&old.at, &now.at) <= NEAR_FT && no_larger(old, now) };
    old.kind == now.kind && place && no_larger(now, old)
}

/// Faults by their place, on either side of the ship, and by their two parts.
struct Places<'a> {
    all: Vec<&'a JoinFault>,
    near: HashMap<[i64; 3], Vec<usize>>,
    by_ids: HashMap<Ids, Vec<usize>>,
}

impl<'a> Places<'a> {
    fn cell(at: &Vec3) -> [i64; 3] {
        // Twice as wide as the farthest that two places of one fault are apart.
        [at[0].abs(), at[1], at[2]].map(|x| (x / (2.0 * NEAR_FT)).floor() as i64)
    }

    fn ids(f: &JoinFault) -> Ids {
        (f.part.min(f.of), f.part.max(f.of))
    }

    fn of(all: &'a [JoinFault]) -> Places<'a> {
        let mut out = Places { all: vec![], near: HashMap::new(), by_ids: HashMap::new() };
        all.iter().for_each(|f| out.add(f));
        out
    }

    fn add(&mut self, f: &'a JoinFault) {
        let k = self.all.len();
        self.all.push(f);
        self.near.entry(Places::cell(&f.at)).or_default().push(k);
        self.by_ids.entry(Places::ids(f)).or_default().push(k);
    }

    /// The faults near a place or its mirror image, by their numbers.
    fn around(&self, at: &Vec3) -> impl Iterator<Item = usize> + '_ {
        let c = Places::cell(at);
        let cells = (0..27).map(move |i| [c[0] + i % 3 - 1, c[1] + i / 3 % 3 - 1, c[2] + i / 9 - 1]);
        cells.filter_map(|c| self.near.get(&c)).flatten().copied()
    }

    /// Whether `is` holds for one that lies near `f` or is of the same two parts.
    fn any(&self, f: &JoinFault, is: impl Fn(&JoinFault, &JoinFault) -> bool) -> bool {
        self.by_ids.get(&Places::ids(f)).into_iter().flatten().copied().chain(self.around(&f.at)).any(|k| is(self.all[k], f))
    }
}

/// The faults, the largest first, each with its images instead of beside them.
fn once(mut found: Vec<&JoinFault>, ship: &Ship) -> Vec<JoinTold> {
    // In tenths of a foot, so that rounding doesn't choose which of two sides is told as the first.
    let size = |f: &JoinFault| f.size_ft.map(|x| js_round(x * 10.0));
    found.sort_by(|a, b| {
        let larger = size(b).iter().zip(&size(a)).map(|(b, a)| b.total_cmp(a)).find(|o| o.is_ne());
        larger.unwrap_or_else(|| (a.part, a.of).cmp(&(b.part, b.of)))
    });
    let linked: HashSet<PartId> = ship.links.values().flat_map(|g| g.parts.iter().map(|p| p.id)).collect();
    let is_linked = |f: &JoinFault| linked.contains(&f.part) || linked.contains(&f.of);
    let mut out: Vec<JoinTold> = vec![];
    // Those told, by their place; and those a linked part has, which may have an image anywhere.
    let (mut told, mut copies) = (Places::of(&[]), vec![]);
    for f in found {
        let mut maybe: Vec<usize> = told.around(&f.at).chain(copies.iter().copied().filter(|_| is_linked(f))).collect();
        maybe.sort_unstable();
        match maybe.into_iter().find_map(|i| Some((i, image(told.all[i], f, ship)?))) {
            Some((i, also)) => out[i].also.push(also),
            None => {
                if is_linked(f) {
                    copies.push(out.len());
                }
                told.add(f);
                out.push(JoinTold { fault: f.clone(), also: vec![] });
            }
        }
    }
    out
}

/// `f` as the fault `of` at another place: across the ship's middle, or at a linked copy of one of its two parts.
fn image(of: &JoinFault, f: &JoinFault, ship: &Ship) -> Option<JoinAlso> {
    if of.kind != f.kind || !no_larger(of, f) || !no_larger(f, of) {
        return None;
    }
    let near = |p: Vec3| distance(&p, &f.at) <= NEAR_FT;
    let is = |part: PartId, other: PartId| {
        near(mirror_x(&of.at)) && ship.mirrored(of.part, part) && ship.mirrored(of.of, other)
            || [(of.part, part), (of.of, other)].into_iter().any(|(a, b)| ship.copied(a, b).is_some_and(|m| near(apply_point(&m, &of.at))))
    };
    // Of two in one plane the lower number is first, so the two may stand the other way round here.
    let turned = f.kind == JoinFaultKind::SamePlane && !is(f.part, f.of);
    let (part, other) = if turned { (f.of, f.part) } else { (f.part, f.of) };
    is(part, other).then_some(JoinAlso { part, of: other, at: f.at })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::links::link_copies;
    use crate::companion::{empty_companion, Companion};
    use crate::format::build::box_faces;
    use crate::format::part_types::HULL;
    use crate::format::parts::{Part, PartBody};
    use crate::mesh::MeshBuilder;
    use crate::model::mat4::{rotation, scaling, translation};
    use crate::model::testing::{design, plain};
    use crate::model::transform::transform_faces;

    fn hull(id: u16, mesh: Arc<Mesh>) -> Arc<Part> {
        Arc::new(plain(id, HULL, 0x11, PartBody::List { mesh, suffix: [].into() }))
    }
    fn block(id: u16, min: Vec3, max: Vec3) -> Arc<Part> {
        hull(id, box_faces(&min, &max))
    }
    /// The same part with its faces moved.
    fn by(p: &Arc<Part>, id: u16, m: &Mat4) -> Arc<Part> {
        hull(id, transform_faces(p.meshes().next().unwrap(), m).unwrap_or_else(|e| panic!("{}", e.message)))
    }
    fn ship(parts: &[Arc<Part>]) -> State {
        State::new(design(parts.to_vec()), empty_companion())
    }
    /// Asked until nothing is left, as join-words.ts does.
    fn told(now: &State, before: Option<&State>) -> JoinsTold {
        let mut asked = (0..1000).map(|_| joins_told(now, before, None).unwrap_or_else(|e| panic!("{}", e.message)));
        asked.find(|t| t.left == 0).unwrap_or_else(|| panic!("never done"))
    }
    /// How many pairs a question would have to look at.
    fn pairs(now: &State, before: &State) -> u32 {
        look(now, Some(before), None, 0).unwrap_or_else(|e| panic!("{}", e.message)).left
    }
    fn counts(t: &JoinsTold) -> (usize, u32, u32, u32) {
        (t.added.len(), t.resolved, t.known, t.left)
    }

    /// A slab with its top at z 4, and a bar let into its side whose top is in the same plane over x 28 to 30, y 2 to 8.
    fn slab() -> Arc<Part> {
        block(1, [20.0, 0.0, 0.0], [30.0, 10.0, 4.0])
    }
    fn bar(top: f64) -> Arc<Part> {
        block(2, [28.0, 2.0, 1.0], [34.0, 8.0, top])
    }

    fn fault(kind: JoinFaultKind, ids: (u16, u16), at: Vec3, size_ft: [f64; 3]) -> JoinFault {
        let half = size_ft[0] / 2.0;
        let box_ = Bounds { min: [at[0] - half, at[1] - 0.1, at[2] - 0.1], max: [at[0] + half, at[1] + 0.1, at[2] + 0.1] };
        JoinFault { kind, part: PartId(ids.0), of: PartId(ids.1), at, size_ft, box_, count: 1 }
    }

    #[test]
    fn an_edit_that_makes_a_fault_tells_it_once() {
        let far = block(3, [20.0, 90.0, 0.0], [30.0, 95.0, 4.0]);
        let good = ship(&[slab(), bar(3.0), far.clone()]);
        let bad = ship(&[slab(), bar(4.0), far.clone()]);
        let t = told(&bad, Some(&good));
        assert_eq!(counts(&t), (1, 0, 0, 0));
        let f = &t.added[0].fault;
        assert_eq!((f.kind, f.part, f.of), (JoinFaultKind::SamePlane, PartId(1), PartId(2)));
        assert!(distance(&f.at, &[29.0, 5.0, 4.0]) < 1.0 && t.added[0].also.is_empty(), "{f:?}");
        // The next edit, of a part far away: no pair to look at.
        let parts = |s: &State| s.design().parts.iter().cloned().collect::<Vec<_>>();
        let mut next = parts(&bad);
        next[2] = by(&far, 3, &translation(&[0.0, 5.0, 0.0]));
        let next = ship(&next);
        assert_eq!((pairs(&next, &bad), counts(&told(&next, Some(&bad)))), (0, (0, 0, 0, 0)));
        // Mended, and undone.
        assert_eq!(counts(&told(&good, Some(&bad))), (0, 1, 0, 0));
        assert_eq!(counts(&told(&bad, Some(&good))), (1, 0, 0, 0));
        // The whole ship.
        assert_eq!((counts(&told(&bad, None)), counts(&told(&good, None))), ((1, 0, 0, 0), (0, 0, 0, 0)));
    }

    #[test]
    fn two_parts_that_move_together_are_not_looked_at() {
        let turned = multiply(&translation(&[3.0, -7.0, 2.0]), &rotation(&[0.0, 0.0, 1.0], 30.0).unwrap_or_else(|e| panic!("{}", e.message)));
        let bad = [slab(), bar(4.0)];
        for m in [translation(&[0.0, 12.0, 0.0]), turned, scaling(&[2.0, 2.0, 2.0]), scaling(&[-1.0, 1.0, 1.0])] {
            let moved = ship(&[by(&bad[0], 1, &m), by(&bad[1], 2, &m)]);
            assert_eq!(pairs(&moved, &ship(&bad)), 0);
        }
        // One of the two alone, a little and far.
        let slid = |y: f64| ship(&[bad[0].clone(), by(&bad[1], 2, &translation(&[0.0, y, 0.0]))]);
        assert_eq!(counts(&told(&slid(0.25), Some(&ship(&bad)))), (0, 0, 1, 0));
        assert_eq!(counts(&told(&slid(50.0), Some(&ship(&bad)))), (0, 1, 0, 0));
    }

    #[test]
    fn a_part_made_anew_under_another_number_brings_no_new_fault() {
        let again = block(7, [28.0, 2.0, 1.0], [34.0, 8.0, 4.0]);
        assert_eq!(counts(&told(&ship(&[slab(), again]), Some(&ship(&[slab(), bar(4.0)])))), (0, 0, 1, 0));
    }

    #[test]
    fn a_part_that_can_no_longer_be_looked_at_mends_nothing() {
        let bar = bar(4.0);
        let whole = bar.meshes().next().unwrap();
        let mut open = MeshBuilder::new(whole.corners_len() / 3, whole.faces() as usize);
        open.copy_faces(whole, 1..whole.faces());
        let now = ship(&[slab(), hull(2, open.finish(Some(whole)))]);
        assert_eq!(counts(&told(&now, Some(&ship(&[slab(), bar])))), (0, 0, 0, 0));
    }

    /// The same faces with these attributes.
    fn painted(p: &Arc<Part>, attr: crate::format::geometry::FaceAttr) -> Arc<Part> {
        let m = p.meshes().next().unwrap();
        let mut b = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
        for f in 0..m.faces() {
            for t in m.tris(f) {
                m.shape.pos.view().tri(t).into_iter().for_each(|c| b.corner(*c, [0.0, 0.0, 1.0], [0.0; 2], &[0]));
            }
            b.face(m.kind(f), &crate::format::geometry::encode_face_attr(&attr), &[], None);
        }
        hull(p.id.0, b.finish(None))
    }

    #[test]
    fn a_part_that_isnt_drawn_has_no_fault_and_hides_none() {
        use crate::format::geometry::FaceAttr;
        use crate::format::header::Stored;
        use crate::texture::image::{Image, PngOptions};
        let gone = |o: f32| FaceAttr { opacity: Some(o), ..FaceAttr::default() };
        let of = |parts: &[Arc<Part>]| counts(&told(&ship(parts), None)).0;
        assert_eq!(of(&[slab(), painted(&bar(4.0), gone(1.0))]), 1);
        assert_eq!(of(&[slab(), painted(&bar(4.0), gone(0.0))]), 0);
        // A lid over the place hides it, but not one that isn't drawn or is glass.
        let lid = block(3, [15.0, -5.0, 3.5], [40.0, 15.0, 6.0]);
        assert_eq!([of(&[slab(), bar(4.0), lid.clone()]), of(&[slab(), bar(4.0), painted(&lid, gone(0.0))]), of(&[slab(), bar(4.0), painted(&lid, gone(0.5))])], [0, 1, 1]);
        // The same with a picture that is clear all over.
        let clear = Image::new(4.0, 4.0, None).and_then(|i| i.to_png(&PngOptions::default())).unwrap_or_else(|e| panic!("{}", e.message));
        let d = design(vec![slab(), painted(&bar(4.0), FaceAttr { tex_index: Some(6), ..FaceAttr::default() })]);
        let mut header = (*d.head.header).clone();
        let count = |d: &Arc<Design>| counts(&told(&State::new(d.clone(), empty_companion()), None)).0;
        assert_eq!(count(&d), 1);
        header.slots[6].image = Some(Stored::new(&clear));
        let d = Design::made(crate::format::design::DesignHead { header: Arc::new(header), ..(*d.head).clone() }, d.parts.clone());
        assert_eq!(count(&d), 0);
    }

    #[test]
    fn an_open_part_is_named_and_hides_what_is_under_it() {
        // A lid without its underside, and one without its end at x 40, through which one looks in at the fault.
        let lid = block(3, [15.0, -5.0, 3.5], [40.0, 15.0, 6.0]);
        let whole = lid.meshes().next().unwrap();
        for (axis, at, seen) in [(2, 3.5, 0), (0, 40.0, 1)] {
            let mut open = MeshBuilder::new(whole.corners_len() / 3, whole.faces() as usize);
            for f in (0..whole.faces()).filter(|f| !whole.shape.pos.view().iter_of(whole.corners(*f)).all(|p| p[axis] == at)) {
                open.copy_face(whole, f);
            }
            let open = open.finish(Some(whole));
            assert_eq!(open.faces() + 1, whole.faces());
            let t = told(&ship(&[slab(), bar(4.0), hull(3, open)]), None);
            assert_eq!((t.added.len(), t.skipped), (seen, vec![PartId(3)]), "open at {at}");
        }
    }

    #[test]
    fn two_parts_can_be_asked_for_alone() {
        let parts = [slab(), bar(4.0), block(3, [22.0, 20.0, 0.0], [32.0, 30.0, 4.0]), block(4, [30.0, 22.0, 1.0], [40.0, 28.0, 4.0])];
        let on = ship(&parts);
        let of = |a: u16, b: u16| joins_told(&on, None, Some([PartId(a), PartId(b)])).unwrap_or_else(|e| panic!("{}", e.message));
        assert_eq!((of(4, 3).added.len(), of(1, 2).added.len(), of(1, 3).added.len()), (1, 1, 0));
        assert_eq!((of(1, 9).skipped, of(4, 3).left), (vec![PartId(9)], 0));
    }

    #[test]
    fn a_twin_and_a_linked_copy_are_told_with_the_first() {
        let port = scaling(&[-1.0, 1.0, 1.0]);
        let good = ship(&[]);
        let twins = ship(&[slab(), bar(4.0), by(&slab(), 5, &port), by(&bar(4.0), 3, &port)]);
        let t = told(&twins, Some(&good));
        assert_eq!(counts(&t), (1, 0, 0, 0));
        let [also] = &t.added[0].also[..] else { panic!("{t:?}") };
        // Bar 3 has the lower number here, and still stands where the first fault has its bar.
        assert_eq!((also.part, also.of), (PartId(5), PartId(3)));
        assert!(distance(&also.at, &mirror_x(&t.added[0].fault.at)) < 0.01);
        // Two pairs further aft: linked copies of the bar say that they are the same, two bars drawn alike are two faults.
        let aft = translation(&[1.0, -40.0, 3.0]);
        let parts = [slab(), bar(4.0), by(&slab(), 5, &aft), by(&bar(4.0), 6, &aft)];
        let links = link_copies(&empty_companion().links, PartId(2), &[(PartId(6), aft)]);
        let linked = State::new(design(parts.to_vec()), Arc::new(Companion { links, ..(*empty_companion()).clone() }));
        let t = told(&linked, Some(&good));
        assert_eq!((counts(&t), t.added[0].also.len()), ((1, 0, 0, 0), 1));
        assert_eq!(told(&ship(&parts), Some(&good)).added.len(), 2);
    }

    #[test]
    fn a_ship_of_many_parts_side_by_side_has_nothing_to_tell() {
        let at = |i: u16| [f64::from(i % 20) * 4.0, f64::from(i / 20) * 4.0, 0.0];
        let tiles: Vec<_> = (0..300).map(|i| block(i + 1, at(i), [at(i)[0] + 4.0, at(i)[1] + 4.0, 4.0])).collect();
        assert_eq!(told(&ship(&tiles), None).added.len(), 0);
    }

    #[test]
    fn paint_and_names_look_at_no_pair() {
        let was = ship(&[slab(), bar(4.0)]);
        // A part made anew round the same shape, as paint makes it.
        let mesh = |p: &Arc<Part>| p.meshes().next().unwrap().clone();
        let painted = ship(&[hull(1, mesh(&was.design().parts.iter().next().unwrap().clone())), was.design().parts.iter().nth(1).unwrap().clone()]);
        assert_eq!(pairs(&painted, &was), 0);
        let named = State::new(was.design().clone(), Arc::new((*empty_companion()).clone()));
        assert_eq!(pairs(&named, &was), 0);
    }

    #[test]
    fn what_is_left_is_counted_and_the_next_question_goes_on() {
        let now = ship(&[slab(), bar(4.0)]);
        let nothing = look(&now, None, None, 0).unwrap_or_else(|e| panic!("{}", e.message));
        assert_eq!(counts(&nothing), (0, 0, 0, 1));
        // Another test may let go of what is kept, so one of a few tries has to find it.
        assert!((0..5).any(|_| told(&now, None).left == 0 && look(&now, None, None, 0).is_ok_and(|t| counts(&t) == (1, 0, 0, 0))));
        // One pair at least is looked at, however little is allowed: here one of three.
        let three = ship(&[slab(), bar(4.0), block(3, [22.0, 2.0, 1.0], [32.0, 8.0, 3.0])]);
        let first = look(&three, None, None, 1).unwrap_or_else(|e| panic!("{}", e.message));
        assert_eq!(first.left, 2);
    }

    #[test]
    fn a_fault_is_the_one_that_was_there_by_its_place_and_size() {
        use JoinFaultKind::{Teeth, Tongue};
        let old = fault(Tongue, (1, 2), [10.0, 0.0, 0.0], [6.0, 0.5, 0.5]);
        let is = |kind, ids, x: f64, long: f64| was_there(&old, &fault(kind, ids, [x, 0.0, 0.0], [long, 0.5, 0.5]));
        assert!(is(Tongue, (1, 2), 10.4, 6.2) && is(Tongue, (2, 1), 12.0, 2.0), "the same, and what is left of it");
        assert!(!is(Tongue, (1, 2), 10.0, 9.0) && !is(Tongue, (1, 2), 14.0, 6.0) && !is(Teeth, (1, 2), 10.0, 6.0), "larger, elsewhere, another kind");
        assert!(is(Tongue, (1, 9), 10.4, 6.2) && !is(Tongue, (1, 9), 12.0, 2.0), "another part in its place");
    }

    #[test]
    fn the_largest_comes_first() {
        let none = ship(&[]);
        let s = Ship::of(&none).unwrap_or_else(|e| panic!("{}", e.message));
        let of = |long: f64, part: u16| fault(JoinFaultKind::Tongue, (part, 9), [long * 10.0, 5.0, 0.0], [long, 0.5, 0.5]);
        let found = [of(2.0, 3), of(7.0, 4), of(7.0, 1)];
        let order: Vec<u16> = once(found.iter().collect(), &s).iter().map(|t| t.fault.part.0).collect();
        assert_eq!(order, [1, 4, 3]);
    }

    #[test]
    fn a_whole_move_is_told_from_a_change_of_shape() {
        let was = box_faces(&[100.0, 200.0, 5.0], &[104.0, 260.0, 9.0]);
        let m = multiply(&translation(&[-31.0, 8.0, 2.5]), &rotation(&[0.0, 1.0, 0.0], 37.0).unwrap_or_else(|e| panic!("{}", e.message)));
        let now = transform_faces(&was, &m).unwrap_or_else(|e| panic!("{}", e.message));
        let found = motion(&was, &now).unwrap_or_else(|| panic!("no motion"));
        assert!(distance(&apply_point(&found, &[100.0, 200.0, 5.0]), &apply_point(&m, &[100.0, 200.0, 5.0])) < SAME_FT);
        assert!(motion(&was, &was).is_some_and(|m| distance(&apply_point(&m, &[1.0, 2.0, 3.0]), &[1.0, 2.0, 3.0]) < SAME_FT));
        let mut c = crate::mesh::Columns::of(&was);
        c.pos = c.pos.set([(0, [100.0, 200.0, 5.5])]);
        assert!(motion(&was, &c.finish(Some(&was))).is_none());
    }
}
